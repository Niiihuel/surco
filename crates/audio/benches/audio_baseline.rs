use std::io::{Cursor, Write};
use std::process::Command;

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use surco_audio::equalizer::{self, EqualizerValues};
use surco_audio::MediaBuffer;

fn generate_ffmpeg_fixture(name: &str, args: &[&str]) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("surco-bench-audio-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let out = dir.join(name);
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .arg(&out)
        .status()
        .expect("ffmpeg must be installed for audio_baseline bench");
    assert!(status.success(), "ffmpeg failed for {name}");
    let bytes = std::fs::read(&out).unwrap();
    let _ = std::fs::remove_file(&out);
    bytes
}

fn bench_equalizer_response(c: &mut Criterion) {
    let eq = EqualizerValues {
        preamp_db: -2.0,
        bands_db: [3.0, 2.0, 1.0, 0.5, -1.0, 1.5, 2.5, 3.0, 1.0, -0.5],
    };
    let freqs: Vec<f32> = (0..100)
        .map(|i| 20.0 * (1000.0_f32).powf(i as f32 / 99.0))
        .collect();

    c.bench_function("equalizer_response_db_100pts", |b| {
        b.iter(|| {
            let mut sum = 0.0f32;
            for &hz in &freqs {
                sum += equalizer::response_db(&eq, hz, 48_000.0);
            }
            std::hint::black_box(sum)
        });
    });
}

fn bench_media_buffer_vs_temp_file(c: &mut Criterion) {
    let mut group = c.benchmark_group("ingest_chunked_64k");
    let chunk = vec![0x5Au8; 64 * 1024];

    for (label, total_bytes) in [("4MiB_opus", 4 * 1024 * 1024usize), ("32MiB_cd_flac", 32 * 1024 * 1024usize)] {
        group.throughput(Throughput::Bytes(total_bytes as u64));
        let chunks = total_bytes / chunk.len();

        group.bench_with_input(BenchmarkId::new("MediaBuffer_current", label), &chunks, |b, &n| {
            b.iter(|| {
                let buf = MediaBuffer::new(Some(total_bytes));
                for _ in 0..n {
                    buf.append(&chunk);
                }
                buf.complete();
                std::hint::black_box(buf.is_failed())
            });
        });

        group.bench_with_input(BenchmarkId::new("Vec_with_capacity", label), &chunks, |b, &n| {
            b.iter(|| {
                let mut v = Vec::with_capacity(total_bytes);
                for _ in 0..n {
                    v.extend_from_slice(&chunk);
                }
                std::hint::black_box(v.len())
            });
        });

        group.bench_with_input(BenchmarkId::new("TempFile_write", label), &chunks, |b, &n| {
            let path = std::env::temp_dir().join(format!("surco-bench-spill-{label}.bin"));
            b.iter(|| {
                let mut f = std::fs::File::create(&path).unwrap();
                for _ in 0..n {
                    f.write_all(&chunk).unwrap();
                }
                std::hint::black_box(f.metadata().unwrap().len())
            });
            let _ = std::fs::remove_file(&path);
        });
    }
    group.finish();
}

fn bench_decode_real_formats(c: &mut Criterion) {
    let mut group = c.benchmark_group("decode_2s_symphonia_rodio");
    let specs: &[(&str, &str, &[&str])] = &[
        (
            "flac_16_44k",
            "f16.flac",
            &["-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=2", "-ac", "2", "-c:a", "flac"],
        ),
        (
            "flac_24_96k",
            "f24.flac",
            &["-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=96000:duration=2", "-ac", "2", "-c:a", "flac", "-sample_fmt", "s32"],
        ),
        (
            "ogg_vorbis_44k",
            "v.ogg",
            &["-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=2", "-ac", "2", "-c:a", "libvorbis", "-q:a", "4"],
        ),
        (
            "mp3_cbr_192k",
            "m.mp3",
            &["-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=2", "-ac", "2", "-c:a", "libmp3lame", "-b:a", "192k"],
        ),
        (
            "m4a_aac_128k",
            "a.m4a",
            &["-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=2", "-ac", "2", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"],
        ),
        (
            "m4a_alac_44k",
            "alac.m4a",
            &["-f", "lavfi", "-i", "anoisesrc=color=pink:sample_rate=44100:duration=2", "-ac", "2", "-c:a", "alac"],
        ),
    ];

    for (label, fname, args) in specs {
        let bytes = generate_ffmpeg_fixture(fname, args);
        let byte_len = bytes.len() as u64;
        group.throughput(Throughput::Bytes(byte_len));
        group.bench_with_input(BenchmarkId::from_parameter(label), &bytes, |b, data| {
            b.iter(|| {
                let dec = rodio::Decoder::builder()
                    .with_data(Cursor::new(data.clone()))
                    .with_byte_len(byte_len)
                    .build()
                    .unwrap();
                let mut count = 0usize;
                let mut acc = 0.0f32;
                for s in dec {
                    acc += s;
                    count += 1;
                }
                std::hint::black_box((count, acc))
            });
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_equalizer_response,
    bench_media_buffer_vs_temp_file,
    bench_decode_real_formats
);
criterion_main!(benches);
