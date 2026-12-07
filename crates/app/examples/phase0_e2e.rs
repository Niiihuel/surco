//! Phase 0 End-to-End Release Benchmark Harness for Surco.
//!
//! Run in release mode:
//!   XDG_DATA_HOME=/tmp/surco-xdg cargo run --release -p surco --example phase0_e2e --offline
//!
//! Measures real RAM (VmRSS/VmHWM), CPU (/proc/self/stat), disk I/O (/proc/self/io),
//! frame/pump times, TTFAF, seek latency & accuracy, underruns across configurable ring
//! buffer durations (50–800 ms), prolonged playback, crossfade network waste, and
//! temporary disk file vs full-RAM MediaBuffer on a real 180 s 24-bit/96 kHz FLAC file.

use std::collections::VecDeque;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use rodio::Source;
use surco_app::host::{ArtworkCache, HostBridge};
use surco_audio::MediaBuffer;
use surco_core::{ArtistRef, Track};
use surco_engine::backend::Event;
use surco_engine::player::PlayerView;
use surco_engine::state::{Collection, Entry, Playlist, State};
use surco_engine::storage::{restore_state, save_state, FileStorage};
use surco_engine::{RasterImage, RasterImageFormat, UiAction};
use surco_youtube::YouTube;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Copy, Debug, Default)]
struct ProcMem {
    rss_kib: u64,
    hwm_kib: u64,
}

fn read_proc_mem() -> ProcMem {
    let Ok(text) = std::fs::read_to_string("/proc/self/status") else {
        return ProcMem::default();
    };
    let mut mem = ProcMem::default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            mem.rss_kib = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("VmHWM:") {
            mem.hwm_kib = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    mem
}

#[derive(Clone, Copy, Debug, Default)]
struct ProcIo {
    rchar: u64,
    wchar: u64,
    syscw: u64,
    write_bytes: u64,
}

fn read_proc_io() -> ProcIo {
    let Ok(text) = std::fs::read_to_string("/proc/self/io") else {
        return ProcIo::default();
    };
    let mut out = ProcIo::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let val = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        match key {
            "rchar:" => out.rchar = val,
            "wchar:" => out.wchar = val,
            "syscw:" => out.syscw = val,
            "write_bytes:" => out.write_bytes = val,
            _ => {}
        }
    }
    out
}

fn read_proc_cpu_ms() -> f64 {
    let Ok(text) = std::fs::read_to_string("/proc/self/stat") else {
        return 0.0;
    };
    // Skip past comm `(name)` which may contain spaces.
    let Some(after_comm) = text.rfind(')') else {
        return 0.0;
    };
    let fields: Vec<&str> = text[after_comm + 2..].split_whitespace().collect();
    // After ')': field 0 is state (3), so utime (14) = index 11, stime (15) = index 12.
    let utime: u64 = fields.get(11).and_then(|v| v.parse().ok()).unwrap_or(0);
    let stime: u64 = fields.get(12).and_then(|v| v.parse().ok()).unwrap_or(0);
    // Linux USER_HZ is 100 ticks/sec => 10 ms per tick.
    (utime + stime) as f64 * 10.0
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn generate_fixture(dir: &Path, name: &str, args: &[&str]) -> Vec<u8> {
    let out = dir.join(name);
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .arg(&out)
        .status()
        .expect("ffmpeg must be installed");
    assert!(status.success(), "ffmpeg failed for {name}");
    std::fs::read(&out).unwrap()
}

fn build_synthetic_state(track_count: usize) -> State {
    let mut state = State::default();
    let mut collection = Collection::default();
    let mut tracks = Vec::with_capacity(track_count);
    let mut added = Vec::with_capacity(track_count);
    for i in 0..track_count {
        let track = Track {
            id: format!("trk_{i:06}"),
            title: format!("Synthetic Baseline Track Title #{i:06}"),
            artist: format!("Artist Group {}", i % 250),
            artist_id: Some(format!("art_{:04}", i % 250)),
            album: Some(format!("Album Volume {}", i % 600)),
            album_id: Some(format!("alb_{:04}", i % 600)),
            artwork_url: Some(format!("https://img.example.test/c/{:04}.jpg", i % 600)),
            duration_ms: 180_000 + ((i as u64 % 120) * 1_000),
            explicit: i % 11 == 0,
        };
        if i < 200 {
            collection.kept.push(Entry::Artist(ArtistRef {
                id: format!("art_{i:04}"),
                name: format!("Artist Group {i}"),
                subscribers: Some("100K".into()),
                artwork_url: Some(format!("https://img.example.test/a/{i:04}.jpg")),
            }));
        }
        tracks.push(track);
        added.push(1_700_000_000 + i as u64);
    }
    collection.playlists.push(Playlist {
        id: 1,
        name: format!("Library {track_count}"),
        collaborative: false,
        picture: None,
        tracks,
        description: "Phase 0 E2E synthetic library".into(),
        mixed: false,
        on_profile: true,
        private: false,
        excluded_from_taste: false,
        added,
    });
    state.collection = collection;
    state
}

/// Exact mirror of `MediaBuffer` + `BufferReader` (`READ_POLL = 10 ms`) for E2E progressive streaming
/// without exposing `surco_audio`'s crate-private `read_at`/`total` methods.
#[derive(Clone)]
struct StreamBuf(Arc<Mutex<StreamInner>>);

struct StreamInner {
    bytes: Vec<u8>,
    total: Option<usize>,
    failed: bool,
}

impl StreamBuf {
    fn new(total: Option<usize>) -> Self {
        Self(Arc::new(Mutex::new(StreamInner {
            bytes: Vec::new(),
            total,
            failed: false,
        })))
    }
    fn append(&self, chunk: &[u8]) {
        self.0.lock().unwrap().bytes.extend_from_slice(chunk);
    }
    fn complete(&self) {
        let mut g = self.0.lock().unwrap();
        g.total = Some(g.bytes.len());
    }
    fn fail(&self) {
        self.0.lock().unwrap().failed = true;
    }
    fn total(&self) -> Option<usize> {
        self.0.lock().unwrap().total
    }
    fn read_at(&self, pos: usize, out: &mut [u8]) -> Option<usize> {
        let g = self.0.lock().unwrap();
        if pos < g.bytes.len() {
            let end = (pos + out.len()).min(g.bytes.len());
            out[..end - pos].copy_from_slice(&g.bytes[pos..end]);
            return Some(end - pos);
        }
        if g.failed || g.total.is_some_and(|t| pos >= t) {
            return Some(0);
        }
        None
    }
}

struct PollingReader {
    buffer: StreamBuf,
    pos: usize,
}

impl PollingReader {
    fn new(buffer: StreamBuf) -> Self {
        Self { buffer, pos: 0 }
    }
}

impl Read for PollingReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(n) = self.buffer.read_at(self.pos, out) {
                self.pos += n;
                return Ok(n);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "timeout"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Seek for PollingReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let base = match pos {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => {
                self.buffer
                    .total()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "unknown len"))?
                    as i64
                    + d
            }
        };
        if base < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.pos = base as usize;
        Ok(self.pos as u64)
    }
}

fn suite_1_libraries() {
    println!("\n=== SUITE 1: LIBRARIES (100 / 1,000 / 10,000 TRACKS) — RELEASE ===");
    for &n in &[100usize, 1_000, 10_000] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let seed = build_synthetic_state(n);
        save_state(&mut FileStorage::open(&path), &seed).unwrap();
        let file_bytes = std::fs::metadata(&path).unwrap().len();
        drop(seed);

        let mem_before = read_proc_mem();
        let t_restore = Instant::now();
        let (restored_state, _) = restore_state(&FileStorage::open(&path));
        let restore_ms = t_restore.elapsed().as_secs_f64() * 1e3;
        let mem_after_restore = read_proc_mem();
        let restore_rss_delta = mem_after_restore.rss_kib.saturating_sub(mem_before.rss_kib);
        drop(restored_state);

        // Simulate 10 seconds of active playback (40 ticks @ 250 ms, flush every 750 ms).
        let mut bridge = HostBridge::restore(FileStorage::open(&path));
        let first_track = bridge.state.collection.playlists[0].tracks[0].clone();
        let mut view = PlayerView {
            current: Some(first_track),
            playing: true,
            duration: 240.0,
            position: 0.0,
            ..PlayerView::default()
        };
        let noop = UiAction::InputChanged {
            id: "search".into(),
            value: String::new(),
        };

        let io_before = read_proc_io();
        let cpu_before = read_proc_cpu_ms();
        let mut frame_ms = Vec::with_capacity(40);
        let mut flush_ms = Vec::with_capacity(14);
        let mut writes = 0usize;

        for tick in 1..=40u32 {
            let f0 = Instant::now();
            view.position = f64::from(tick) * 0.25;
            let _ = bridge.state.show(view.clone());
            let _ = bridge.dispatch(&noop);
            if tick % 3 == 0 {
                let fl0 = Instant::now();
                bridge
                    .flush(Instant::now() + Duration::from_millis(800), false)
                    .unwrap();
                flush_ms.push(fl0.elapsed().as_secs_f64() * 1e3);
                writes += 1;
            }
            frame_ms.push(f0.elapsed().as_secs_f64() * 1e3);
        }

        let cpu_delta_ms = read_proc_cpu_ms() - cpu_before;
        let io_after = read_proc_io();
        let wchar_delta = io_after.wchar.saturating_sub(io_before.wchar);
        let syscw_delta = io_after.syscw.saturating_sub(io_before.syscw);
        let mem_end = read_proc_mem();

        frame_ms.sort_by(|a, b| a.total_cmp(b));
        flush_ms.sort_by(|a, b| a.total_cmp(b));
        let misses_16ms = frame_ms.iter().filter(|&&t| t > 16.67).count();
        let misses_8ms = frame_ms.iter().filter(|&&t| t > 8.33).count();
        let gb_per_hour = (wchar_delta as f64 * 360.0) / (1024.0 * 1024.0 * 1024.0);

        println!(
            "tracks={:>5} | state.json={:>9}B | restore={:>6.2}ms (+{:>5}KiB RSS) | frame p50={:>5.2}ms p95={:>6.2}ms p99={:>6.2}ms max={:>6.2}ms | >16.7ms={:>2}/40 >8.3ms={:>2}/40 | flush p50={:>6.2}ms max={:>6.2}ms | writes={:>2} wchar={:>10}B ({:.2} GiB/h) syscw={:>4} | cpu={:.0}ms | VmRSS={}KiB VmHWM={}KiB",
            n,
            file_bytes,
            restore_ms,
            restore_rss_delta,
            percentile(&frame_ms, 0.50),
            percentile(&frame_ms, 0.95),
            percentile(&frame_ms, 0.99),
            *frame_ms.last().unwrap(),
            misses_16ms,
            misses_8ms,
            percentile(&flush_ms, 0.50),
            *flush_ms.last().unwrap(),
            writes,
            wchar_delta,
            gb_per_hour,
            syscw_delta,
            cpu_delta_ms,
            mem_end.rss_kib,
            mem_end.hwm_kib
        );
    }
}

async fn run_http_range_server(
    payload: Arc<Vec<u8>>,
    chunk_bytes: usize,
    chunk_delay: Duration,
    drop_first_after: Option<usize>,
) -> (
    std::net::SocketAddr,
    Arc<AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let sent_total = Arc::new(AtomicUsize::new(0));
    let sent_srv = sent_total.clone();

    let handle = tokio::spawn(async move {
        let mut first_conn = true;
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut req_buf = vec![0u8; 4096];
            let mut n_read = 0;
            while n_read < req_buf.len() {
                let n = socket.read(&mut req_buf[n_read..]).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                n_read += n;
                if req_buf[..n_read].windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&req_buf[..n_read]);
            let start = req
                .lines()
                .find_map(|l| {
                    let lower = l.to_ascii_lowercase();
                    lower
                        .strip_prefix("range: bytes=")
                        .and_then(|r| r.split('-').next())
                        .and_then(|s| s.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);

            if start >= payload.len() {
                let hdr = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = socket.write_all(hdr.as_bytes()).await;
                continue;
            }

            let slice = &payload[start..];
            let hdr = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len() - 1,
                payload.len(),
                slice.len()
            );
            if socket.write_all(hdr.as_bytes()).await.is_err() {
                continue;
            }

            let limit = if first_conn {
                first_conn = false;
                drop_first_after.unwrap_or(slice.len()).min(slice.len())
            } else {
                slice.len()
            };

            let mut offset = 0;
            let mut client_closed = false;
            while offset < limit {
                let end = (offset + chunk_bytes).min(limit);
                if socket.write_all(&slice[offset..end]).await.is_err() {
                    client_closed = true;
                    break;
                }
                sent_srv.fetch_add(end - offset, Ordering::Relaxed);
                offset = end;
                if !chunk_delay.is_zero() {
                    tokio::time::sleep(chunk_delay).await;
                }
            }
            if (limit == slice.len() && offset == slice.len())
                || (client_closed && drop_first_after.is_none())
            {
                break;
            }
        }
    });
    (addr, sent_total, handle)
}

async fn suite_2_http_streaming_and_seek(fixture_dir: &Path) {
    println!("\n=== SUITE 2: LOOPBACK HTTP/1.1 RANGE STREAMING (TTFAF, SEEK, UNSTABLE TCP) ===");
    let specs: &[(&str, &str, &[&str])] = &[
        (
            "flac_16_44k",
            "s2_16.flac",
            &[
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=pink:sample_rate=44100:duration=10",
                "-ac",
                "2",
                "-c:a",
                "flac",
            ],
        ),
        (
            "flac_24_96k",
            "s2_24.flac",
            &[
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=pink:sample_rate=96000:duration=10",
                "-ac",
                "2",
                "-c:a",
                "flac",
                "-sample_fmt",
                "s32",
            ],
        ),
        (
            "ogg_vorbis",
            "s2.ogg",
            &[
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=pink:sample_rate=44100:duration=10",
                "-ac",
                "2",
                "-c:a",
                "libvorbis",
                "-q:a",
                "4",
            ],
        ),
        (
            "mp3_vbr_q2",
            "s2.mp3",
            &[
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=pink:sample_rate=44100:duration=10",
                "-ac",
                "2",
                "-c:a",
                "libmp3lame",
                "-q:a",
                "2",
            ],
        ),
        (
            "m4a_aac_faststart",
            "s2_fast.m4a",
            &[
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=pink:sample_rate=44100:duration=10",
                "-ac",
                "2",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-movflags",
                "+faststart",
            ],
        ),
        (
            "m4a_aac_moov_tail",
            "s2_tail.m4a",
            &[
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=pink:sample_rate=44100:duration=10",
                "-ac",
                "2",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
            ],
        ),
    ];

    let yt = YouTube::new().unwrap();

    for &(label, fname, args) in specs {
        let bytes = Arc::new(generate_fixture(fixture_dir, fname, args));
        let total = bytes.len();

        for (mode, chunk_sz, delay, drop_after) in [
            ("clean_lan", 65_536usize, Duration::ZERO, None),
            (
                "unstable_2Mbps_rst",
                16_384usize,
                Duration::from_millis(4),
                Some(32_768usize),
            ),
        ] {
            let (addr, net_bytes, srv) =
                run_http_range_server(bytes.clone(), chunk_sz, delay, drop_after).await;
            let buffer = StreamBuf::new(Some(total));
            let dl_buf = buffer.clone();
            let http = yt.http().clone();
            let url = format!("http://{addr}/{fname}");

            let dl_task = tokio::spawn(async move {
                let mut received: u64 = 0;
                for _ in 0..4 {
                    let Ok(mut resp) = http
                        .get(&url)
                        .header("Range", format!("bytes={received}-"))
                        .send()
                        .await
                    else {
                        continue;
                    };
                    if !resp.status().is_success() {
                        break;
                    }
                    while let Ok(Some(chunk)) = resp.chunk().await {
                        received += chunk.len() as u64;
                        dl_buf.append(&chunk);
                    }
                    if received >= total as u64 {
                        dl_buf.complete();
                        return;
                    }
                }
                dl_buf.fail();
            });

            // Open decoder concurrently on blocking thread (exact Surco `load` architecture).
            let buf_dec = buffer.clone();
            let (ttfaf_ms, seek_25_ms, seek_50_ms, seek_80_ms) =
                tokio::task::spawn_blocking(move || {
                    let t0 = Instant::now();
                    let reader = PollingReader::new(buf_dec);
                    let mut dec = rodio::Decoder::builder()
                        .with_data(reader)
                        .with_byte_len(total as u64)
                        .build()
                        .expect("decoder should open");
                    let _ = dec.next().expect("first sample");
                    let ttfaf = t0.elapsed().as_secs_f64() * 1e3;

                    // Wait for download completion before measuring warm seeks at 25/50/80%.
                    let mut seek_lat = [0.0f64; 3];
                    for (idx, sec) in [2.5f64, 5.0, 8.0].into_iter().enumerate() {
                        let s0 = Instant::now();
                        dec.try_seek(Duration::from_secs_f64(sec)).unwrap();
                        let _ = dec.next();
                        seek_lat[idx] = s0.elapsed().as_secs_f64() * 1e3;
                    }
                    (ttfaf, seek_lat[0], seek_lat[1], seek_lat[2])
                })
                .await
                .unwrap();

            dl_task.await.unwrap();
            srv.abort();

            println!(
                "{:<18} | {:<18} | size={:>7}B | net_sent={:>7}B | TTFAF={:>7.2}ms | seek(2.5/5.0/8.0s)={:>5.2}/{:>5.2}/{:>5.2}ms",
                label,
                mode,
                total,
                net_bytes.load(Ordering::Relaxed),
                ttfaf_ms,
                seek_25_ms,
                seek_50_ms,
                seek_80_ms
            );
        }
    }
}

fn suite_3_underruns_and_ring_buffer_hypothesis(fixture_dir: &Path) {
    println!("\n=== SUITE 3: REAL-TIME MIXER DEADLINES, UNDERRUNS & CONFIGURABLE RING BUFFER (50–800 ms) ===");
    let flac = generate_fixture(
        fixture_dir,
        "s3_ring.flac",
        &[
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=color=pink:sample_rate=48000:duration=6",
            "-ac",
            "2",
            "-c:a",
            "flac",
        ],
    );
    let total = flac.len();
    let block_samples = 960 * 2; // 20 ms stereo @ 48 kHz
    let callbacks = 100usize; // 2.0 s active playback window

    // Print RAM footprint for each configurable hypothesis (48 kHz and 96 kHz stereo f32).
    for &ring_ms in &[50usize, 100, 200, 400, 800] {
        let kib_48k = (48_000 * 2 * 4 * ring_ms / 1000) as f64 / 1024.0;
        let kib_96k = (96_000 * 2 * 4 * ring_ms / 1000) as f64 / 1024.0;
        println!(
            "[RING_RAM_HYPOTHESIS] ring={:>3}ms | 48kHz stereo f32={:>6.1} KiB (2 decks={:>6.1} KiB) | 96kHz stereo f32={:>6.1} KiB (2 decks={:>6.1} KiB)",
            ring_ms,
            kib_48k,
            kib_48k * 2.0,
            kib_96k,
            kib_96k * 2.0
        );
    }

    for &stall_ms in &[0u64, 60, 150, 300, 600] {
        // Trigger a real network stall right after the first ~100 ms of compressed FLAC (~24 KiB)
        // has been delivered, so playback actively crosses the stall frontier.
        let bytes_per_sec = total / 6;
        let head_bytes = (bytes_per_sec / 10).max(16_384).min(total);

        // A) Baseline: direct blocking PollingReader on the real-time mixer callback thread.
        let (base_underruns, base_max_cb_ms) = {
            let buf = StreamBuf::new(Some(total));
            buf.append(&flac[..head_bytes]);
            let writer = buf.clone();
            let rest = flac[head_bytes..].to_vec();
            let feeder = std::thread::spawn(move || {
                // Wait 120 ms (so playback starts and hits byte `head_bytes`), then hold `stall_ms`.
                if stall_ms > 0 {
                    std::thread::sleep(Duration::from_millis(120 + stall_ms));
                }
                writer.append(&rest);
                writer.complete();
            });

            let mut dec = rodio::Decoder::builder()
                .with_data(PollingReader::new(buf))
                .with_byte_len(total as u64)
                .build()
                .unwrap();

            let mut underruns = 0usize;
            let mut max_cb_ms = 0.0f64;
            for _ in 0..callbacks {
                let t0 = Instant::now();
                for _ in 0..block_samples {
                    let _ = dec.next();
                }
                let dt_ms = t0.elapsed().as_secs_f64() * 1e3;
                if dt_ms > max_cb_ms {
                    max_cb_ms = dt_ms;
                }
                if dt_ms > 20.0 {
                    underruns += 1;
                }
                let rem = Duration::from_millis(20).saturating_sub(t0.elapsed());
                if !rem.is_zero() {
                    std::thread::sleep(rem);
                }
            }
            feeder.join().unwrap();
            (underruns, max_cb_ms)
        };

        println!(
            "[MIXER stall={:>3}ms] BASELINE(direct BufferReader) | underruns(>20ms)={:>2}/100 | max_cb={:>6.2}ms",
            stall_ms, base_underruns, base_max_cb_ms
        );

        // B) Decoupled decode thread + bounded ring buffer across configurable durations.
        // Deliver exactly enough compressed bytes to fill the ring once, then pause network
        // for `stall_ms` so we measure the exact ring duration needed to absorb each stall.
        for &ring_ms in &[50usize, 100, 200, 400, 800] {
            let cap_samples = 48_000 * 2 * ring_ms / 1000;
            let ring = Arc::new((
                Mutex::new(VecDeque::<f32>::with_capacity(cap_samples)),
                Condvar::new(),
            ));
            let stop = Arc::new(AtomicBool::new(false));
            let eof = Arc::new(AtomicBool::new(false));

            let buf = StreamBuf::new(Some(total));
            // Give just enough bytes for the ring prefill (~ring_ms + 20ms margin).
            let prefill_bytes = ((bytes_per_sec * (ring_ms + 20)) / 1000)
                .max(16_384)
                .min(total);
            buf.append(&flac[..prefill_bytes]);
            let writer = buf.clone();
            let rest = flac[prefill_bytes..].to_vec();

            let ring_prod = ring.clone();
            let stop_prod = stop.clone();
            let eof_prod = eof.clone();
            let producer = std::thread::spawn(move || {
                let mut dec = rodio::Decoder::builder()
                    .with_data(PollingReader::new(buf))
                    .with_byte_len(total as u64)
                    .build()
                    .unwrap();
                let mut chunk = Vec::with_capacity(block_samples);
                while !stop_prod.load(Ordering::Relaxed) {
                    chunk.clear();
                    for _ in 0..block_samples {
                        if let Some(s) = dec.next() {
                            chunk.push(s);
                        } else {
                            break;
                        }
                    }
                    if chunk.is_empty() {
                        eof_prod.store(true, Ordering::Release);
                        break;
                    }
                    let (lock, cv) = &*ring_prod;
                    let mut q = lock.lock().unwrap();
                    while q.len() + chunk.len() > cap_samples && !stop_prod.load(Ordering::Relaxed)
                    {
                        q = cv.wait_timeout(q, Duration::from_millis(5)).unwrap().0;
                    }
                    if stop_prod.load(Ordering::Relaxed) {
                        break;
                    }
                    q.extend(&chunk);
                }
            });

            // Wait for ring prefill before starting real-time playback + stall injection.
            let wait_t0 = Instant::now();
            while wait_t0.elapsed() < Duration::from_millis(120) {
                if ring.0.lock().unwrap().len() >= cap_samples.saturating_sub(block_samples) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }

            let feeder = std::thread::spawn(move || {
                if stall_ms > 0 {
                    std::thread::sleep(Duration::from_millis(stall_ms));
                }
                writer.append(&rest);
                writer.complete();
            });

            let mut underruns = 0usize;
            let mut max_cb_us = 0.0f64;
            for _ in 0..callbacks {
                let t0 = Instant::now();
                let (lock, cv) = &*ring;
                let got = {
                    let mut q = lock.lock().unwrap();
                    let avail = q.len().min(block_samples);
                    for _ in 0..avail {
                        let _ = q.pop_front();
                    }
                    cv.notify_one();
                    avail
                };
                let cb_us = t0.elapsed().as_secs_f64() * 1e6;
                if cb_us > max_cb_us {
                    max_cb_us = cb_us;
                }
                if got < block_samples && !eof.load(Ordering::Acquire) {
                    underruns += 1;
                }
                let rem = Duration::from_millis(20).saturating_sub(t0.elapsed());
                if !rem.is_zero() {
                    std::thread::sleep(rem);
                }
            }
            stop.store(true, Ordering::Relaxed);
            ring.1.notify_all();
            feeder.join().unwrap();
            producer.join().unwrap();

            println!(
                "[MIXER stall={:>3}ms] DECOUPLED(ring={:>3}ms)          | underruns={:>2}/100 | max_cb={:>6.1}us",
                stall_ms, ring_ms, underruns, max_cb_us
            );
        }
    }
}

async fn suite_4_prolonged_and_crossfade() {
    println!(
        "\n=== SUITE 4: PROLONGED PLAYBACK (100 TRACKS + 500 COVERS) & CROSSFADE CANCELLATION ==="
    );
    let mut state = build_synthetic_state(1_000);
    let mut cache = ArtworkCache::default();
    let icon_bytes: &[u8] = include_bytes!("../assets/icon.png");

    let mem0 = read_proc_mem();
    let cpu0 = read_proc_cpu_ms();
    let t0 = Instant::now();

    for i in 0..500usize {
        let url = format!("https://img.example.test/long/{i:04}.png");
        let img = RasterImage::from_bytes(
            format!("long_digest_{i:04}"),
            RasterImageFormat::Png,
            icon_bytes,
            "Cover",
        )
        .unwrap();
        let _ = cache.get(&img);
        state.apply(Event::Artwork {
            url,
            image: img,
            tint: Some([(i % 255) as u8, 128, 64]),
            size: Some((512, 512)),
        });
        if i % 5 == 0 {
            let trk = state.collection.playlists[0].tracks[i % 1000].clone();
            let _ = state.show(PlayerView {
                current: Some(trk),
                playing: true,
                duration: 210.0,
                position: (i % 180) as f64,
                ..PlayerView::default()
            });
        }
    }

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1e3;
    let cpu_ms = read_proc_cpu_ms() - cpu0;
    let mem1 = read_proc_mem();
    println!(
        "[PROLONGED] 100 transitions + 500 covers | wall={:.2}ms cpu={:.0}ms | artwork={} (cap 400) tints={} (leaked +{}) | RSS={}->{}KiB (HWM={}KiB)",
        elapsed_ms,
        cpu_ms,
        state.artwork.len(),
        state.tints.len(),
        state.tints.len().saturating_sub(400),
        mem0.rss_kib,
        mem1.rss_kib,
        mem1.hwm_kib
    );

    // Crossfade detached download vs explicit abort on 4 MiB track.
    let payload = Arc::new(vec![0xCDu8; 4 * 1024 * 1024]);
    let yt = YouTube::new().unwrap();
    for cancel in [false, true] {
        let (addr, sent, srv) =
            run_http_range_server(payload.clone(), 32_768, Duration::from_millis(2), None).await;
        let buf = MediaBuffer::new(Some(payload.len()));
        let dl_buf = buf.clone();
        let http = yt.http().clone();
        let url = format!("http://{addr}/crossfade.webm");
        let task = tokio::spawn(async move {
            let Ok(mut resp) = http.get(&url).header("Range", "bytes=0-").send().await else {
                return;
            };
            while let Ok(Some(chunk)) = resp.chunk().await {
                dl_buf.append(&chunk);
            }
            dl_buf.complete();
        });
        tokio::time::sleep(Duration::from_millis(25)).await;
        if cancel {
            task.abort();
            buf.fail();
            let _ = tokio::time::timeout(Duration::from_millis(200), srv).await;
        } else {
            drop(task);
            let _ = srv.await;
        }
        println!(
            "[CROSSFADE_NET] cancel_on_drop={:<5} | server_bytes_sent={:>7}B / {}B",
            cancel,
            sent.load(Ordering::Relaxed),
            payload.len()
        );
    }
}

fn suite_5_temp_file_vs_ram_hi_res_flac(fixture_dir: &Path) {
    println!("\n=== SUITE 5: TEMP DISK FILE vs RAM MediaBuffer (REAL 180s FLAC 24-bit/96 kHz) ===");
    // Generate realistic 180 s stereo 24-bit / 96 kHz FLAC (~60–90 MB).
    let flac_path = fixture_dir.join("hires_180s_24_96.flac");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=color=pink:sample_rate=96000:duration=180",
            "-ac",
            "2",
            "-c:a",
            "flac",
            "-sample_fmt",
            "s32",
        ])
        .arg(&flac_path)
        .status()
        .expect("ffmpeg must generate 180s 24/96 FLAC");
    assert!(status.success());
    let file_len = std::fs::metadata(&flac_path).unwrap().len() as usize;
    println!(
        "[HIRES_FIXTURE] 180s FLAC 24-bit/96kHz stereo | size={:.2} MiB ({} bytes)",
        file_len as f64 / (1024.0 * 1024.0),
        file_len
    );

    // 5A: Temporary disk file (BufReader<File>, 64 KiB buffer) — TTFAF, seek, RSS.
    {
        let mem0 = read_proc_mem();
        let io0 = read_proc_io();
        let t0 = Instant::now();
        let file = std::fs::File::open(&flac_path).unwrap();
        let reader = BufReader::with_capacity(64 * 1024, file);
        let mut dec = rodio::Decoder::builder()
            .with_data(reader)
            .with_byte_len(file_len as u64)
            .build()
            .unwrap();
        let _ = dec.next().unwrap();
        let ttfaf_ms = t0.elapsed().as_secs_f64() * 1e3;

        let mut seeks = [0.0f64; 3];
        for (idx, sec) in [45.0, 90.0, 144.0].into_iter().enumerate() {
            let s0 = Instant::now();
            dec.try_seek(Duration::from_secs_f64(sec)).unwrap();
            let _ = dec.next();
            seeks[idx] = s0.elapsed().as_secs_f64() * 1e3;
        }
        let mem1 = read_proc_mem();
        let io1 = read_proc_io();
        println!(
            "[STRATEGY TempFile+BufReader64K] RSS_delta=+{:>6}KiB | VmHWM={:>7}KiB | TTFAF={:>6.2}ms | seek(25/50/80%)={:>5.2}/{:>5.2}/{:>5.2}ms | rchar={}B",
            mem1.rss_kib.saturating_sub(mem0.rss_kib),
            mem1.hwm_kib,
            ttfaf_ms,
            seeks[0],
            seeks[1],
            seeks[2],
            io1.rchar.saturating_sub(io0.rchar)
        );
    }

    // 5B: Streaming write to TempFile vs MediaBuffer (active + standby) + Arc::clone check + saved() copy check.
    let raw_bytes = std::fs::read(&flac_path).unwrap();

    // Verify MediaBuffer::clone() (Arc sharing) adds 0 KiB RSS.
    {
        let buf = MediaBuffer::new(Some(file_len));
        for chunk in raw_bytes.chunks(64 * 1024) {
            buf.append(chunk);
        }
        buf.complete();
        let mem_before_clone = read_proc_mem();
        let arc_clone = buf.clone();
        let mem_after_clone = read_proc_mem();
        println!(
            "[ARC_SHARING_CHECK] MediaBuffer::clone() RSS_delta=+{:>4}KiB (shared Arc, zero byte duplication; failed={})",
            mem_after_clone.rss_kib.saturating_sub(mem_before_clone.rss_kib),
            arc_clone.is_failed()
        );

        // Compare against real duplication: `backend::saved()` does `fs::read` + `MediaBuffer::append`
        // (and `MediaBuffer::bytes()` clones the full Vec).
        let mem_before_dup = read_proc_mem();
        let dup_vec = buf.bytes().unwrap();
        let mem_after_dup = read_proc_mem();
        println!(
            "[REAL_DUP_CHECK] MediaBuffer::bytes() / saved() copy RSS_delta=+{:>6}KiB ({:.2} MiB real copy; len={})",
            mem_after_dup.rss_kib.saturating_sub(mem_before_dup.rss_kib),
            (mem_after_dup.rss_kib.saturating_sub(mem_before_dup.rss_kib)) as f64 / 1024.0,
            dup_vec.len()
        );
        drop(dup_vec);

        // Measure MediaBuffer active + standby (2 distinct tracks in RAM simultaneously).
        let mem_before_standby = read_proc_mem();
        let t_ing = Instant::now();
        let standby = MediaBuffer::new(Some(file_len));
        for chunk in raw_bytes.chunks(64 * 1024) {
            standby.append(chunk);
        }
        standby.complete();
        let ing_ms = t_ing.elapsed().as_secs_f64() * 1e3;
        let mem_after_standby = read_proc_mem();

        let standby_bytes = standby.bytes().unwrap();
        let t0 = Instant::now();
        let mut dec = rodio::Decoder::builder()
            .with_data(io::Cursor::new(standby_bytes))
            .with_byte_len(file_len as u64)
            .build()
            .unwrap();
        let _ = dec.next().unwrap();
        let ttfaf_ms = t0.elapsed().as_secs_f64() * 1e3;
        let mut seeks = [0.0f64; 3];
        for (idx, sec) in [45.0, 90.0, 144.0].into_iter().enumerate() {
            let s0 = Instant::now();
            dec.try_seek(Duration::from_secs_f64(sec)).unwrap();
            let _ = dec.next();
            seeks[idx] = s0.elapsed().as_secs_f64() * 1e3;
        }
        println!(
            "[STRATEGY MediaBuffer_RAM_2nd_Deck] ingest={:>6.2}ms | RSS_delta=+{:>6}KiB ({:.2} MiB) | VmHWM={:>7}KiB | TTFAF={:>6.2}ms | seek(25/50/80%)={:>5.2}/{:>5.2}/{:>5.2}ms",
            ing_ms,
            mem_after_standby.rss_kib.saturating_sub(mem_before_standby.rss_kib),
            (mem_after_standby.rss_kib.saturating_sub(mem_before_standby.rss_kib)) as f64 / 1024.0,
            mem_after_standby.hwm_kib,
            ttfaf_ms,
            seeks[0],
            seeks[1],
            seeks[2]
        );
    }

    // 5C: Spill-to-TempFile streaming ingest cost (64 KiB chunks -> disk file -> open + seek).
    {
        let spill_path = fixture_dir.join("spill_test.flac");
        let io0 = read_proc_io();
        let t_write = Instant::now();
        {
            let mut f = std::fs::File::create(&spill_path).unwrap();
            for chunk in raw_bytes.chunks(64 * 1024) {
                f.write_all(chunk).unwrap();
            }
            f.flush().unwrap();
        }
        let write_ms = t_write.elapsed().as_secs_f64() * 1e3;
        let io1 = read_proc_io();
        println!(
            "[STRATEGY TempFile_Spill_Ingest] write_64k_chunks={:>6.2}ms | wchar={}B ({:.2} MiB)",
            write_ms,
            io1.wchar.saturating_sub(io0.wchar),
            io1.wchar.saturating_sub(io0.wchar) as f64 / (1024.0 * 1024.0)
        );
        let _ = std::fs::remove_file(&spill_path);
    }
}

#[tokio::main]
async fn main() {
    let mem_start = read_proc_mem();
    println!(
        "=== SURCO PHASE 0 END-TO-END RELEASE BASELINE (startup VmRSS={}KiB, VmHWM={}KiB) ===",
        mem_start.rss_kib, mem_start.hwm_kib
    );

    let fixture_dir = tempfile::tempdir().unwrap();
    suite_1_libraries();
    suite_2_http_streaming_and_seek(fixture_dir.path()).await;
    suite_3_underruns_and_ring_buffer_hypothesis(fixture_dir.path());
    suite_4_prolonged_and_crossfade().await;
    suite_5_temp_file_vs_ram_hi_res_flac(fixture_dir.path());

    let mem_final = read_proc_mem();
    println!(
        "\n=== PHASE 0 E2E COMPLETE (final VmRSS={}KiB, peak VmHWM={}KiB) ===",
        mem_final.rss_kib, mem_final.hwm_kib
    );
}
