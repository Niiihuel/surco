//! Progressive Widevine playback for protected MP4 files.
//!
//! `ContentDecryptionModule::Decrypt` must run serialized on the CDM instance's own thread and
//! costs a round trip per sample, so decrypting a whole song before playing takes ~13 s. Here the
//! player reads through [`VaultReader`] while a single background thread decrypts small batches
//! through the CDM's message channel at ~16x real time: playback opens once the samples a read
//! touches are done (~0.1-0.3 s), seeks jump ahead in priority, dropping the reader cancels the
//! job within one batch, and once every sample is open the cleaned `.m4a` is handed to `on_complete`
//! (which publishes it into the playback cache).

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::local_audio::{BoxedSource, open_decoder};
use crate::spotify::mp4::clean_mp4;
use crate::spotify::native_cdm::{CdmSampleTask, NativeCdm};

const CHUNK_SAMPLES: usize = 96;
const READ_WAIT_TIMEOUT: Duration = Duration::from_secs(45);

pub(crate) enum VaultSample {
    Plain(Vec<u8>),
    Cdm(CdmSampleTask),
}

struct State {
    data: Vec<u8>,
    done: Vec<bool>,
    pending: usize,
    jump_to: Option<usize>,
    error: Option<String>,
}

struct Shared {
    state: Mutex<State>,
    cv: Condvar,
    cancel: AtomicBool,
}

pub(crate) fn open_progressive(
    raw_data: Vec<u8>,
    ranges: Vec<(usize, usize)>,
    samples: Vec<VaultSample>,
    cdm: NativeCdm,
    on_complete: impl FnOnce(&[u8]) + Send + 'static,
) -> Result<(BoxedSource, Option<u64>), String> {
    // clean_mp4 keeps byte length and every sample offset, and turns enca/senc into plain boxes.
    let mut data = clean_mp4(&raw_data).map_err(|e| e.to_string())?;
    if ranges.is_empty() || ranges.len() != samples.len() {
        return Err("Protected MP4 has no sample plan".into());
    }
    for &(start, len) in &ranges {
        if start.checked_add(len).is_none_or(|end| end > data.len()) {
            return Err("Protected MP4 sample outside file bounds".into());
        }
    }

    let mut done = vec![false; ranges.len()];
    let mut jobs = Vec::with_capacity(ranges.len());
    let mut pending = 0usize;
    for (i, ((start, len), sample)) in ranges.iter().zip(samples).enumerate() {
        match sample {
            VaultSample::Plain(bytes) => {
                if bytes.len() != *len {
                    return Err("Plain sample size does not match its MP4 slot".into());
                }
                data[*start..start + len].copy_from_slice(&bytes);
                done[i] = true;
                jobs.push(None);
            }
            VaultSample::Cdm(task) => {
                jobs.push(Some(task));
                pending += 1;
            }
        }
    }

    let len = data.len() as u64;
    if pending == 0 {
        on_complete(&data);
        return open_decoder(std::io::Cursor::new(data), Some(len), Some("m4a"));
    }

    let shared = Arc::new(Shared {
        state: Mutex::new(State { data, done, pending, jump_to: None, error: None }),
        cv: Condvar::new(),
        cancel: AtomicBool::new(false),
    });
    let ranges = Arc::new(ranges);
    let bg_shared = shared.clone();
    let bg_ranges = ranges.clone();
    thread::Builder::new()
        .name("surco-cdm-progress".into())
        .spawn(move || run_decryptor(bg_shared, bg_ranges, jobs, cdm, Box::new(on_complete)))
        .map_err(|err| format!("Could not start CDM decrypt thread: {err}"))?;

    let reader = VaultReader { shared, ranges, pos: 0, len };
    open_decoder(reader, Some(len), Some("m4a"))
}

fn run_decryptor(
    shared: Arc<Shared>,
    ranges: Arc<Vec<(usize, usize)>>,
    mut jobs: Vec<Option<CdmSampleTask>>,
    cdm: NativeCdm,
    on_complete: Box<dyn FnOnce(&[u8]) + Send>,
) {
    let n = ranges.len();
    let mut cursor = 0usize;
    loop {
        if shared.cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut indices: Vec<usize> = Vec::new();
        {
            let Ok(mut state) = shared.state.lock() else { return };
            if state.error.is_some() {
                return;
            }
            if state.pending == 0 {
                let finished = state.data.clone();
                drop(state);
                shared.cv.notify_all();
                on_complete(&finished);
                return;
            }
            let from = state.jump_to.take().unwrap_or(cursor).min(n);
            for step in 0..n {
                let idx = (from + step) % n;
                if !state.done[idx] {
                    indices.push(idx);
                    if indices.len() >= CHUNK_SAMPLES {
                        break;
                    }
                }
            }
        }
        if indices.is_empty() {
            return;
        }
        let tasks: Vec<CdmSampleTask> = indices.iter().filter_map(|&i| jobs[i].take()).collect();
        if tasks.len() != indices.len() {
            if let Ok(mut state) = shared.state.lock() {
                state.error = Some("Missing sample task in CDM decryptor".into());
            }
            shared.cv.notify_all();
            return;
        }
        let answer = cdm.decrypt_batch(tasks);
        {
            let Ok(mut state) = shared.state.lock() else { return };
            match answer {
                Ok(plain) if plain.len() == indices.len() => {
                    for (&idx, bytes) in indices.iter().zip(plain) {
                        let (start, len) = ranges[idx];
                        if bytes.len() != len {
                            state.error = Some("CDM decrypted sample of unexpected size".into());
                            break;
                        }
                        state.data[start..start + len].copy_from_slice(&bytes);
                        if !state.done[idx] {
                            state.done[idx] = true;
                            state.pending -= 1;
                        }
                    }
                    cursor = (indices.last().copied().unwrap_or(0) + 1) % n;
                }
                Ok(_) => state.error = Some("CDM returned a different sample count".into()),
                Err(err) => state.error = Some(format!("{err}")),
            }
            if state.error.is_some() {
                drop(state);
                shared.cv.notify_all();
                return;
            }
        }
        shared.cv.notify_all();
    }
}

struct VaultReader {
    shared: Arc<Shared>,
    ranges: Arc<Vec<(usize, usize)>>,
    pos: u64,
    len: u64,
}

impl Drop for VaultReader {
    fn drop(&mut self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }
}

impl Read for VaultReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.pos >= self.len {
            return Ok(0);
        }
        let start_pos = self.pos as usize;
        let end_pos = (self.pos + out.len() as u64).min(self.len) as usize;

        let begun = Instant::now();
        let mut state = self.shared.state.lock().map_err(|_| io::Error::other("CDM vault poisoned"))?;
        loop {
            if let Some(err) = &state.error {
                return Err(io::Error::other(err.clone()));
            }
            // First still-encrypted sample at or after the read position, inside this read.
            let next_undone = self
                .ranges
                .iter()
                .enumerate()
                .find(|(i, (s, l))| *s + *l > start_pos && *s < end_pos && !state.done[*i])
                .map(|(i, (s, _))| (i, *s));
            match next_undone {
                None => {
                    out[..end_pos - start_pos].copy_from_slice(&state.data[start_pos..end_pos]);
                    self.pos = end_pos as u64;
                    return Ok(end_pos - start_pos);
                }
                Some((_, u_start)) if u_start > start_pos => {
                    // Everything before the first pending sample is clear: return it right away.
                    let ready_end = u_start.min(end_pos);
                    out[..ready_end - start_pos].copy_from_slice(&state.data[start_pos..ready_end]);
                    self.pos = ready_end as u64;
                    return Ok(ready_end - start_pos);
                }
                Some((idx, _)) => {
                    // The cursor itself sits in a sample that is still being decrypted.
                    state.jump_to = Some(idx);
                    self.shared.cv.notify_all();
                    if begun.elapsed() > READ_WAIT_TIMEOUT {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "Timed out waiting for CDM sample"));
                    }
                    let (guard, _) = self
                        .shared
                        .cv
                        .wait_timeout(state, Duration::from_millis(60))
                        .map_err(|_| io::Error::other("CDM vault poisoned"))?;
                    state = guard;
                }
            }
        }
    }
}

impl Seek for VaultReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let target = match from {
            SeekFrom::Start(p) => p as i128,
            SeekFrom::End(d) => self.len as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if target < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Negative seek"));
        }
        self.pos = (target as u64).min(self.len);
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader_with(done: Vec<bool>) -> VaultReader {
        let ranges = vec![(0usize, 40usize), (40, 40), (80, 40), (120, 40)];
        let len = 160u64;
        let data: Vec<u8> = (0..160u8).collect();
        let pending = done.iter().filter(|d| !**d).count();
        VaultReader {
            shared: Arc::new(Shared {
                state: Mutex::new(State { data, done, pending, jump_to: None, error: None }),
                cv: Condvar::new(),
                cancel: AtomicBool::new(false),
            }),
            ranges: Arc::new(ranges),
            pos: 0,
            len,
        }
    }

    #[test]
    fn short_reads_return_clear_prefix_without_waiting_for_later_samples() {
        let mut reader = reader_with(vec![true, false, true, true]);
        let mut buf = [0u8; 120];
        let n = reader.read(&mut buf).unwrap();
        assert_eq!(n, 40);
        assert_eq!(&buf[..40], &(0u8..40).collect::<Vec<_>>()[..]);
        assert!(reader.shared.state.lock().unwrap().jump_to.is_none());
    }

    #[test]
    fn read_inside_pending_sample_waits_until_sample_is_marked_done() {
        let mut reader = reader_with(vec![true, false, true, true]);
        reader.seek(SeekFrom::Start(45)).unwrap();
        let shared = reader.shared.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            {
                let mut state = shared.state.lock().unwrap();
                state.done[1] = true;
                state.pending -= 1;
            }
            shared.cv.notify_all();
        });
        let mut buf = [0u8; 40];
        let n = reader.read(&mut buf).unwrap();
        handle.join().unwrap();
        assert_eq!(n, 40);
        assert_eq!(buf[0], 45);
        let shared_after = reader.shared.clone();
        assert!(!shared_after.cancel.load(Ordering::Relaxed));
        drop(reader);
        assert!(shared_after.cancel.load(Ordering::Relaxed));
    }
}

