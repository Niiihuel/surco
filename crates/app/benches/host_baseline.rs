use std::time::{Duration, Instant};

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use surco_app::host::{ArtworkCache, HostBridge};
use surco_core::{ArtistRef, Track};
use surco_engine::player::PlayerView;
use surco_engine::state::{Collection, Entry, Playlist, State};
use surco_engine::storage::{restore_state, save_state, FileStorage};
use surco_engine::{RasterImage, RasterImageFormat, UiAction};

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
        description: "Criterion synthetic library".into(),
        mixed: false,
        on_profile: true,
        private: false,
        excluded_from_taste: false,
        added,
    });
    state.collection = collection;
    state
}

fn bench_state_persistence_and_host(c: &mut Criterion) {
    let sizes = [100usize, 1_000, 10_000];
    let fixtures: Vec<(usize, tempfile::TempDir, std::path::PathBuf, State)> = sizes
        .iter()
        .map(|&n| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("state.json");
            let seed = build_synthetic_state(n);
            save_state(&mut FileStorage::open(&path), &seed).unwrap();
            (n, dir, path, seed)
        })
        .collect();

    {
        let mut group = c.benchmark_group("restore_state_startup");
        for (n, _dir, path, _seed) in &fixtures {
            group.bench_with_input(BenchmarkId::from_parameter(n), path, |b, p| {
                b.iter(|| {
                    let storage = FileStorage::open(p);
                    std::hint::black_box(restore_state(&storage))
                });
            });
        }
        group.finish();
    }

    {
        let mut group = c.benchmark_group("save_state_disk");
        for (n, _dir, path, seed) in &fixtures {
            let mut storage = FileStorage::open(path);
            group.bench_with_input(BenchmarkId::from_parameter(n), n, |b, _| {
                b.iter(|| {
                    save_state(&mut storage, seed).unwrap();
                });
            });
        }
        group.finish();
    }

    {
        let mut group = c.benchmark_group("host_bridge_dispatch_noop_dirty_check");
        let action = UiAction::InputChanged {
            id: "search".into(),
            value: String::new(),
        };
        for (n, _dir, path, _seed) in &fixtures {
            let mut bridge = HostBridge::restore(FileStorage::open(path));
            group.bench_with_input(BenchmarkId::from_parameter(n), n, |b, _| {
                b.iter(|| std::hint::black_box(bridge.dispatch(&action)));
            });
        }
        group.finish();
    }

    {
        let mut group = c.benchmark_group("host_bridge_flush_full_sync");
        let action = UiAction::InputChanged {
            id: "search".into(),
            value: String::new(),
        };
        for (n, _dir, path, _seed) in &fixtures {
            let mut bridge = HostBridge::restore(FileStorage::open(path));
            let first_track = bridge.state.collection.playlists[0].tracks[0].clone();
            let mut tick_pos = 0.0f64;
            group.bench_with_input(BenchmarkId::from_parameter(n), n, |b, _| {
                b.iter(|| {
                    tick_pos += 0.25;
                    bridge.state.player.current = Some(first_track.clone());
                    bridge.state.player.position = tick_pos;
                    let _ = bridge.dispatch(&action);
                    bridge
                        .flush(Instant::now() + Duration::from_millis(800), false)
                        .unwrap();
                });
            });
        }
        group.finish();
    }

    {
        let mut group = c.benchmark_group("state_show_player_tick_and_session");
        for (n, _dir, _path, _seed) in &fixtures {
            let mut state_tick = build_synthetic_state(*n);
            let mut view = PlayerView {
                current: Some(state_tick.collection.playlists[0].tracks[0].clone()),
                playing: true,
                duration: 210.0,
                position: 0.0,
                ..PlayerView::default()
            };
            group.bench_with_input(BenchmarkId::from_parameter(n), n, |b, _| {
                b.iter(|| {
                    view.position += 0.25;
                    let cmds = state_tick.show(view.clone());
                    let sess = state_tick.session();
                    std::hint::black_box((cmds.len(), sess.is_some()))
                });
            });
        }
        group.finish();
    }
}

fn bench_artwork_cache(c: &mut Criterion) {
    let icon_bytes: &[u8] = include_bytes!("../assets/icon.png");
    let mut cache = ArtworkCache::default();
    let mut items = Vec::with_capacity(256);
    for i in 0..256usize {
        let r = RasterImage::from_bytes(
            format!("digest_{i:04}"),
            RasterImageFormat::Png,
            icon_bytes,
            "Cover",
        )
        .unwrap();
        let _ = cache.get(&r);
        items.push(r);
    }
    let tail_item = items[0].clone(); // oldest in MRU VecDeque -> index 255 linear scan
    let head_item = items[255].clone();

    c.bench_function("artwork_cache_256_hit_head", |b| {
        b.iter(|| std::hint::black_box(cache.get(&head_item)));
    });
    c.bench_function("artwork_cache_256_hit_tail_linear", |b| {
        b.iter(|| {
            let _ = cache.get(&tail_item);
            // Push head back to front so tail stays near the back on alternating calls
            std::hint::black_box(cache.get(&head_item))
        });
    });

    let mut miss_i = 10_000usize;
    c.bench_function("artwork_cache_256_miss_vec_copy", |b| {
        b.iter(|| {
            miss_i += 1;
            let r = RasterImage::from_bytes(
                format!("miss_{miss_i}"),
                RasterImageFormat::Png,
                icon_bytes,
                "Cover",
            )
            .unwrap();
            std::hint::black_box(cache.get(&r))
        });
    });
}

criterion_group!(
    benches,
    bench_state_persistence_and_host,
    bench_artwork_cache
);
criterion_main!(benches);
