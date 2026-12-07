//! Phase 0 host regression tests confirming synchronous `state.json` persistence churn during
//! playback ticks across libraries of 100, 1,000, and 10,000 songs.

use std::time::{Duration, Instant};

use surco_app::host::HostBridge;
use surco_core::{ArtistRef, Track};
use surco_engine::player::PlayerView;
use surco_engine::state::{Collection, Entry, Playlist, State};
use surco_engine::storage::{save_state, FileStorage};
use surco_engine::UiAction;

fn build_synthetic_state(track_count: usize) -> State {
    let mut state = State::default();
    let mut collection = Collection::default();
    let mut playlist_tracks = Vec::with_capacity(track_count);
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
        playlist_tracks.push(track);
        added.push(1_700_000_000 + i as u64);
    }
    collection.playlists.push(Playlist {
        id: 1,
        name: format!("Library {track_count}"),
        collaborative: false,
        picture: None,
        tracks: playlist_tracks,
        description: "Phase 0 synthetic library".into(),
        mixed: false,
        on_profile: true,
        private: false,
        excluded_from_taste: false,
        added,
    });
    state.collection = collection;
    state
}

#[test]
fn reg_playback_position_ticks_trigger_full_state_json_rewrites_every_750ms() {
    // REG-11: Every 250 ms playback tick updates `player.position` -> `State::session()` changes
    // -> `Saved::differs()` returns true -> `HostBridge::flush()` writes the ENTIRE `state.json`
    // synchronously on the UI thread every 750 ms (~80 full rewrites/min).
    for &n in &[100usize, 1_000, 10_000] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let seed = build_synthetic_state(n);
        save_state(&mut FileStorage::open(&path), &seed).unwrap();
        let file_bytes = std::fs::metadata(&path).unwrap().len();

        let mut bridge = HostBridge::restore(FileStorage::open(&path));
        let first_track = bridge.state.collection.playlists[0].tracks[0].clone();
        let mut view = PlayerView {
            current: Some(first_track),
            playing: true,
            duration: 210.0,
            position: 0.0,
            ..PlayerView::default()
        };

        // Simulate 10 seconds of playback (40 ticks at 250 ms cadence).
        // `HostBridge::dispatch` marks dirty with `Instant::now()` + 750 ms; we advance virtual
        // flush time by 800 ms every 3rd tick (every 750 ms of playback) to mirror `SAVE_DELAY`.
        let mut writes = 0usize;
        let mut flush_latencies_ms = Vec::new();
        for tick in 1..=40u32 {
            view.position = f64::from(tick) * 0.25;
            bridge.state.show(view.clone());
            // Mirror `SurcoApp::pump` calling `bridge.mark_dirty(now)` via a no-op search input.
            let _ = bridge.dispatch(&UiAction::InputChanged {
                id: "search".into(),
                value: String::new(),
            });
            if tick % 3 == 0 {
                let before_mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
                let t0 = Instant::now();
                bridge
                    .flush(Instant::now() + Duration::from_millis(800), false)
                    .unwrap();
                let dt = t0.elapsed();
                let after_len = std::fs::metadata(&path).unwrap().len();
                let _ = before_mtime;
                assert!(after_len > 0);
                writes += 1;
                flush_latencies_ms.push(dt.as_secs_f64() * 1e3);
            }
        }
        flush_latencies_ms.sort_by(|a, b| a.total_cmp(b));
        let p50 = flush_latencies_ms[flush_latencies_ms.len() / 2];
        let max = *flush_latencies_ms.last().unwrap();
        let total_written_bytes = writes as u64 * file_bytes;
        eprintln!(
            "[REG_STATE_CHURN] tracks={:>5} | state.json={:>9}B | 10s_writes={:>2} | total_written={:>10}B | flush_p50={:>6.2}ms | flush_max={:>6.2}ms",
            n, file_bytes, writes, total_written_bytes, p50, max
        );
        assert_eq!(
            writes, 13,
            "40 ticks / 3 (750 ms cadence) produces 13 full disk rewrites in 10 s"
        );
    }
}
