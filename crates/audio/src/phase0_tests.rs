//! Phase 0 baseline verification tests: format compatibility, seek accuracy,
//! `BufferReader` polling/cancellation latency, and `MediaBuffer` allocation semantics.
//!
//! These tests observe and lock down current production behavior without modifying it.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use rodio::Source;

use crate::audio::BufferReader;
use crate::opus_source::{self, OpusSource};
use crate::MediaBuffer;

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn generate_fixture(dir: &Path, name: &str, args: &[&str]) -> Vec<u8> {
    let out = dir.join(name);
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .arg(&out);
    let output = cmd.output().expect("ffmpeg should execute");
    assert!(
        output.status.success(),
        "ffmpeg failed for {name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read(&out).expect("fixture bytes should be readable")
}

struct FormatOutcome {
    label: &'static str,
    #[allow(dead_code)]
    declared_mime: &'static str,
    sniffed_mime: Option<&'static str>,
    routed_to_opus: bool,
    open_ok: bool,
    open_error: Option<String>,
    duration_sec: Option<f64>,
    seek_ok: bool,
    seek_error: Option<String>,
    remaining_after_seek_sec: Option<f64>,
    sample_rate: Option<u32>,
    channels: Option<u16>,
    bytes: usize,
}

/// Runs a fixture through Surco's exact production dispatch path (`audio.rs:424-460`).
fn probe_through_surco_path(
    label: &'static str,
    declared_mime: &'static str,
    bytes: Vec<u8>,
    seek_target: Duration,
) -> FormatOutcome {
    let len = bytes.len();
    let buffer = MediaBuffer::new(Some(len));
    buffer.append(&bytes);
    buffer.complete();

    let mut reader = BufferReader::new(buffer.clone());
    let sniffed = opus_source::sniff_container_mime(&mut reader).ok().flatten();
    let effective_mime = sniffed.unwrap_or(declared_mime);
    let routed_to_opus = opus_source::is_opus(effective_mime);

    let opened: Result<Box<dyn Source + Send>, String> = if routed_to_opus {
        OpusSource::new(Box::new(reader), effective_mime)
            .map(|src| Box::new(src) as Box<dyn Source + Send>)
    } else {
        let builder = rodio::Decoder::builder().with_data(reader);
        match buffer.total() {
            Some(total) => builder.with_byte_len(total as u64),
            None => builder,
        }
        .build()
        .map(|src| Box::new(src) as Box<dyn Source + Send>)
        .map_err(|e| format!("audio decode failed: {e}"))
    };

    match opened {
        Err(err) => FormatOutcome {
            label,
            declared_mime,
            sniffed_mime: sniffed,
            routed_to_opus,
            open_ok: false,
            open_error: Some(err),
            duration_sec: None,
            seek_ok: false,
            seek_error: None,
            remaining_after_seek_sec: None,
            sample_rate: None,
            channels: None,
            bytes: len,
        },
        Ok(mut src) => {
            let sr = src.sample_rate().get();
            let ch = src.channels().get();
            let duration_sec = src.total_duration().map(|d| d.as_secs_f64());
            let (seek_ok, seek_error, remaining_after_seek_sec) = match src.try_seek(seek_target) {
                Ok(()) => {
                    let count = src.by_ref().count();
                    let rem = count as f64 / (sr as f64 * ch as f64);
                    (true, None, Some(rem))
                }
                Err(e) => (false, Some(format!("{e:?}")), None),
            };
            FormatOutcome {
                label,
                declared_mime,
                sniffed_mime: sniffed,
                routed_to_opus,
                open_ok: true,
                open_error: None,
                duration_sec,
                seek_ok,
                seek_error,
                remaining_after_seek_sec,
                sample_rate: Some(sr),
                channels: Some(ch),
                bytes: len,
            }
        }
    }
}

#[test]
fn format_compatibility_and_seek_accuracy_matrix() {
    if !ffmpeg_available() {
        eprintln!("SKIP: ffmpeg not available");
        return;
    }

    let dir = std::env::temp_dir().join(format!("surco-phase0-formats-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let stereo_48k = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2", "-ac", "2"];
    let stereo_44k = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100:duration=2", "-ac", "2"];
    let stereo_96k = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=96000:duration=2", "-ac", "2"];
    let surround_48k = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2", "-ac", "6"];

    let cases: Vec<(&'static str, &'static str, Vec<u8>)> = vec![
        (
            "webm_opus_48k",
            "audio/webm; codecs=\"opus\"",
            generate_fixture(&dir, "t.webm", &[stereo_48k.as_slice(), &["-c:a", "libopus", "-b:a", "128k"]].concat()),
        ),
        (
            "ogg_opus_48k",
            "audio/ogg",
            generate_fixture(&dir, "t_opus.ogg", &[stereo_48k.as_slice(), &["-c:a", "libopus", "-b:a", "128k"]].concat()),
        ),
        (
            "ogg_opus_5_1_surround",
            "audio/ogg",
            generate_fixture(&dir, "t_opus_51.ogg", &[surround_48k.as_slice(), &["-c:a", "libopus", "-b:a", "256k"]].concat()),
        ),
        (
            "ogg_vorbis_44k",
            "audio/ogg",
            generate_fixture(&dir, "t_vorbis.ogg", &[stereo_44k.as_slice(), &["-c:a", "libvorbis", "-q:a", "5"]].concat()),
        ),
        (
            "mka_vorbis_non_opus",
            "audio/matroska",
            generate_fixture(&dir, "t_vorbis.mka", &[stereo_44k.as_slice(), &["-c:a", "libvorbis", "-q:a", "5"]].concat()),
        ),
        (
            "mka_flac_non_opus",
            "audio/matroska",
            generate_fixture(&dir, "t_flac.mka", &[stereo_44k.as_slice(), &["-c:a", "flac"]].concat()),
        ),
        (
            "flac_16_44k",
            "audio/flac",
            generate_fixture(&dir, "t_16.flac", &[stereo_44k.as_slice(), &["-c:a", "flac", "-sample_fmt", "s16"]].concat()),
        ),
        (
            "flac_24_96k",
            "audio/flac",
            generate_fixture(&dir, "t_24_96.flac", &[stereo_96k.as_slice(), &["-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"]].concat()),
        ),
        (
            "mp3_cbr_192k",
            "audio/mpeg",
            generate_fixture(&dir, "t_cbr.mp3", &[stereo_44k.as_slice(), &["-c:a", "libmp3lame", "-b:a", "192k"]].concat()),
        ),
        (
            "mp3_vbr_q2",
            "audio/mpeg",
            generate_fixture(&dir, "t_vbr.mp3", &[stereo_44k.as_slice(), &["-c:a", "libmp3lame", "-q:a", "2"]].concat()),
        ),
        (
            "m4a_aac_faststart",
            "audio/mp4",
            generate_fixture(&dir, "t_fast.m4a", &[stereo_44k.as_slice(), &["-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]].concat()),
        ),
        (
            "m4a_aac_moov_tail",
            "audio/mp4",
            generate_fixture(&dir, "t_tail.m4a", &[stereo_44k.as_slice(), &["-c:a", "aac", "-b:a", "160k"]].concat()),
        ),
        (
            "m4a_alac_lossless",
            "audio/mp4",
            generate_fixture(&dir, "t_alac.m4a", &[stereo_44k.as_slice(), &["-c:a", "alac"]].concat()),
        ),
        (
            "wav_pcm_16_44k",
            "audio/wav",
            generate_fixture(&dir, "t_16.wav", &[stereo_44k.as_slice(), &["-c:a", "pcm_s16le"]].concat()),
        ),
        (
            "wav_pcm_24_96k",
            "audio/wav",
            generate_fixture(&dir, "t_24_96.wav", &[stereo_96k.as_slice(), &["-c:a", "pcm_s24le"]].concat()),
        ),
    ];

    let target = Duration::from_secs(1);
    let mut outcomes = Vec::new();
    for (label, mime, bytes) in cases {
        let o = probe_through_surco_path(label, mime, bytes, target);
        eprintln!(
            "[FORMAT] {:22} | bytes={:7} | sniff={:24} | opus={} | open={:5} | dur={:6} | seek={:5} | rem={:6} | sr={:?} ch={:?} | err={:?} seek_err={:?}",
            o.label,
            o.bytes,
            o.sniffed_mime.unwrap_or("None"),
            o.routed_to_opus,
            o.open_ok,
            o.duration_sec.map(|d| format!("{d:.3}s")).unwrap_or_else(|| "-".into()),
            o.seek_ok,
            o.remaining_after_seek_sec.map(|d| format!("{d:.3}s")).unwrap_or_else(|| "-".into()),
            o.sample_rate,
            o.channels,
            o.open_error,
            o.seek_error,
        );
        outcomes.push(o);
    }

    let _ = std::fs::remove_dir_all(&dir);

    let by = |name: &str| outcomes.iter().find(|o| o.label == name).unwrap();

    // Standard supported formats open cleanly.
    for ok_fmt in [
        "webm_opus_48k",
        "ogg_opus_48k",
        "ogg_vorbis_44k",
        "flac_16_44k",
        "flac_24_96k",
        "mp3_cbr_192k",
        "mp3_vbr_q2",
        "m4a_aac_faststart",
        "m4a_aac_moov_tail",
        "m4a_alac_lossless",
        "wav_pcm_16_44k",
        "wav_pcm_24_96k",
    ] {
        assert!(by(ok_fmt).open_ok, "{ok_fmt} should open: {:?}", by(ok_fmt).open_error);
    }

    // Confirmed baseline regressions (documented in REGRESSIONS.md):
    // REG-01: Matroska containing Vorbis or FLAC is unconditionally routed to OpusSource and fails.
    assert!(by("mka_vorbis_non_opus").routed_to_opus);
    assert!(!by("mka_vorbis_non_opus").open_ok);
    assert!(by("mka_flac_non_opus").routed_to_opus);
    assert!(!by("mka_flac_non_opus").open_ok);

    // REG-02: Surround (>2ch) Opus is rejected by OpusSource.
    assert!(by("ogg_opus_5_1_surround").routed_to_opus);
    assert!(!by("ogg_opus_5_1_surround").open_ok);
}

#[test]
fn buffer_reader_polling_latency_and_cancellation() {
    // REG-03: BufferReader sleeps in fixed READ_POLL (10 ms) intervals with no Condvar.
    let buffer = MediaBuffer::new(Some(16));
    let writer = buffer.clone();
    let producer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1));
        writer.append(&[0xAA; 16]);
        writer.complete();
    });

    let mut reader = BufferReader::new(buffer);
    let start = Instant::now();
    let mut out = [0u8; 16];
    let n = reader.read(&mut out).unwrap();
    let elapsed = start.elapsed();
    producer.join().unwrap();

    eprintln!("[READ_POLL] bytes arrived after 1ms, BufferReader woke in {:?}", elapsed);
    assert_eq!(n, 16);
    assert!(
        elapsed >= Duration::from_millis(8),
        "expected READ_POLL (~10ms) sleep floor even when data arrives at 1ms, got {:?}",
        elapsed
    );

    // Seeking past available bytes succeeds immediately, then read blocks until fail().
    let buffer2 = MediaBuffer::new(Some(1_000_000));
    let failer = buffer2.clone();
    let mut reader2 = BufferReader::new(buffer2);
    assert_eq!(reader2.seek(SeekFrom::Start(800_000)).unwrap(), 800_000);
    let cancel_thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1));
        failer.fail();
    });
    let cancel_start = Instant::now();
    let mut buf = [0u8; 64];
    let eof = reader2.read(&mut buf).unwrap();
    let cancel_elapsed = cancel_start.elapsed();
    cancel_thread.join().unwrap();
    eprintln!("[CANCEL] fail() called at 1ms, BufferReader returned EOF in {:?}", cancel_elapsed);
    assert_eq!(eof, 0);
}

#[test]
fn media_buffer_arc_sharing_vs_real_duplication() {
    // MediaBuffer::clone() shares the underlying Arc<Mutex<Inner>> (no byte duplication).
    let buf = MediaBuffer::new(Some(65_536));
    let shared_clone = buf.clone();
    buf.append(&vec![7u8; 65_536]);
    buf.complete();
    assert_eq!(shared_clone.total(), Some(65_536));

    // MediaBuffer::bytes() performs a full Vec<u8> copy (distinct allocation).
    let copy1 = buf.bytes().unwrap();
    let copy2 = shared_clone.bytes().unwrap();
    assert_eq!(copy1.len(), 65_536);
    assert_ne!(copy1.as_ptr(), copy2.as_ptr(), "bytes() creates independent heap allocations");
}

#[test]
fn progressive_streaming_open_ttfaf_across_containers() {
    if !ffmpeg_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("surco-phase0-prog-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Use anoisesrc (10 s) so every compressed format exceeds the 16 KiB initial head slice.
    let fixtures: Vec<(&str, &str, Vec<u8>)> = vec![
        (
            "webm_opus_cues_tail",
            "audio/webm; codecs=\"opus\"",
            generate_fixture(
                &dir,
                "prog_tail.webm",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=48000:duration=10",
                    "-ac", "2", "-c:a", "libopus", "-b:a", "128k",
                ],
            ),
        ),
        (
            "webm_opus_cues_front",
            "audio/webm; codecs=\"opus\"",
            generate_fixture(
                &dir,
                "prog_front.webm",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=48000:duration=10",
                    "-ac", "2", "-c:a", "libopus", "-b:a", "128k", "-cues_to_front", "1",
                ],
            ),
        ),
        (
            "ogg_opus",
            "audio/opus",
            generate_fixture(
                &dir,
                "prog.opus",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=48000:duration=10",
                    "-ac", "2", "-c:a", "libopus", "-b:a", "128k",
                ],
            ),
        ),
        (
            "ogg_vorbis",
            "audio/ogg",
            generate_fixture(
                &dir,
                "prog.ogg",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=10",
                    "-ac", "2", "-c:a", "libvorbis", "-q:a", "4",
                ],
            ),
        ),
        (
            "flac_16_44k",
            "audio/flac",
            generate_fixture(
                &dir,
                "prog.flac",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=10",
                    "-ac", "2", "-c:a", "flac",
                ],
            ),
        ),
        (
            "mp3_cbr_192k",
            "audio/mpeg",
            generate_fixture(
                &dir,
                "prog.mp3",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=10",
                    "-ac", "2", "-c:a", "libmp3lame", "-b:a", "192k",
                ],
            ),
        ),
        (
            "m4a_aac_faststart",
            "audio/mp4",
            generate_fixture(
                &dir,
                "fast.m4a",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=10",
                    "-ac", "2", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart",
                ],
            ),
        ),
        (
            "m4a_aac_moov_tail",
            "audio/mp4",
            generate_fixture(
                &dir,
                "tail.m4a",
                &[
                    "-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=10",
                    "-ac", "2", "-c:a", "aac", "-b:a", "128k",
                ],
            ),
        ),
    ];
    let _ = std::fs::remove_dir_all(&dir);

    let mut results = Vec::new();
    for (label, mime, bytes) in fixtures {
        let total = bytes.len();
        assert!(total > 32_768, "{label} fixture must exceed initial head slice, got {total}");
        let buffer = MediaBuffer::new(Some(total));
        // Feed first 16 KiB immediately; deliver remainder after 80 ms to test progressive open.
        let split = 16_384;
        buffer.append(&bytes[..split]);
        let writer = buffer.clone();
        let rest = bytes[split..].to_vec();
        let feeder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            writer.append(&rest);
            writer.complete();
        });

        let mut reader = BufferReader::new(buffer.clone());
        let t0 = Instant::now();
        let sniffed = opus_source::sniff_container_mime(&mut reader).ok().flatten();
        let effective = sniffed.unwrap_or(mime);
        let first_ok = if opus_source::is_opus(effective) {
            OpusSource::new(Box::new(reader), effective)
                .ok()
                .and_then(|mut s| s.next())
                .is_some()
        } else {
            rodio::Decoder::builder()
                .with_data(reader)
                .with_byte_len(total as u64)
                .build()
                .ok()
                .and_then(|mut s| s.next())
                .is_some()
        };
        let ttfaf = t0.elapsed();
        feeder.join().unwrap();
        let blocked_for_eof = ttfaf >= Duration::from_millis(75);
        eprintln!(
            "[PROG_STREAM] {:<20} | total={:>7}B | head={:>5}B | TTFAF={:>8.2}ms | blocked_until_eof={}",
            label,
            total,
            split,
            ttfaf.as_secs_f64() * 1e3,
            blocked_for_eof
        );
        assert!(first_ok, "{label} should yield first sample");
        results.push((label, ttfaf, blocked_for_eof));
    }

    // Confirmed baseline behavior:
    // - FLAC, MP3, and WebM with cues-to-front open progressively (< 60 ms).
    // - REG-04: Because BufferReader reports is_seekable()=true on sequential downloads,
    //   Symphonia seeks to EOF during open() on WebM (cues-at-tail), Ogg (Opus/Vorbis),
    //   and M4A (EVEN with +faststart!), blocking TTFAF until 100% of the file arrives.
    let by = |name: &str| results.iter().find(|(l, _, _)| *l == name).unwrap();
    assert!(!by("flac_16_44k").2, "flac should open progressively");
    assert!(!by("mp3_cbr_192k").2, "mp3 should open progressively");
    assert!(by("m4a_aac_moov_tail").2, "m4a moov-at-tail blocks until EOF");
    assert!(by("m4a_aac_faststart").2, "m4a faststart also blocks until EOF under current BufferReader");
}

#[test]
#[ignore = "run in --release for DSP throughput baseline"]
fn dsp_chain_release_benchmark() {
    use crate::equalizer::{self, EqualizedSource, EqualizerValues};
    use crate::silence::Quiet;
    use rodio::{ChannelCount, SampleRate};
    use std::num::NonZero;

    struct SineMem {
        samples: Vec<f32>,
        idx: usize,
        sr: u32,
        ch: u16,
    }
    impl Iterator for SineMem {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            let s = *self.samples.get(self.idx)?;
            self.idx += 1;
            Some(s)
        }
    }
    impl Source for SineMem {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            NonZero::new(self.ch).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            NonZero::new(self.sr).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    let prev = equalizer::values();
    let active_eq = EqualizerValues {
        preamp_db: -2.0,
        bands_db: [3.0, 2.0, 1.0, 0.5, -1.0, 1.5, 2.5, 3.0, 1.0, -0.5],
    };

    for (label, sr, eq) in [
        ("48kHz_stereo_FLAT_full_chain", 48_000u32, EqualizerValues::FLAT),
        ("48kHz_stereo_10band_EQ_full_chain", 48_000u32, active_eq),
        ("96kHz_stereo_FLAT_full_chain", 96_000u32, EqualizerValues::FLAT),
        ("96kHz_stereo_10band_EQ_full_chain", 96_000u32, active_eq),
    ] {
        equalizer::set_values(eq);
        // 10 seconds of stereo audio
        let total_samples = (sr as usize) * 2 * 10;
        let samples: Vec<f32> = (0..total_samples)
            .map(|i| ((i as f32) * 0.01).sin() * 0.5)
            .collect();
        let src = SineMem { samples, idx: 0, sr, ch: 2 };
        let (quiet, _heard) = Quiet::new(src, true);
        let chain = EqualizedSource::new(quiet, 0.85).limit(rodio::source::LimitSettings::new());

        let t0 = Instant::now();
        let mut acc = 0.0f64;
        for s in chain {
            acc += s as f64;
        }
        let elapsed = t0.elapsed();
        let ns_per_sample = elapsed.as_nanos() as f64 / total_samples as f64;
        let cpu_pct_realtime = (elapsed.as_secs_f64() / 10.0) * 100.0;
        let cost_20ms_block_us = (elapsed.as_secs_f64() / 500.0) * 1e6;
        eprintln!(
            "[DSP] {:<36} | 10s={:>8.3}ms | {:>6.2} ns/sample | 20ms-block={:>6.1}us | RT-CPU={:>5.3}% | acc={:.1}",
            label,
            elapsed.as_secs_f64() * 1e3,
            ns_per_sample,
            cost_20ms_block_us,
            cpu_pct_realtime,
            acc
        );
    }
    equalizer::set_values(prev);
}
