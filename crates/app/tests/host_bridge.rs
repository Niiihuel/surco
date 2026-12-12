use std::{sync::Arc, time::Instant};
use surco_app::host::{ArtworkCache, HostBridge};
use surco_core::{ArtistRef, Track};
use surco_engine::{
    backend::Command,
    state::{Entry, State},
    storage::{save_state, FileStorage},
    RasterImage, RasterImageFormat, UiAction,
};

#[test]
fn startup_configures_playback_before_requests() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let art = "https://example.test/cover.png".to_owned();
    let artist = ArtistRef {
        id: "artist".into(),
        name: "Artist".into(),
        subscribers: None,
        artwork_url: Some(art.clone()),
    };
    let track = Track {
        id: "track".into(),
        title: "Track".into(),
        artist: artist.name.clone(),
        artist_id: Some(artist.id.clone()),
        album: None,
        album_id: None,
        artwork_url: None,
        duration_ms: 60_000,
        explicit: false,
    };
    let mut state = State::default();
    state.volume = 0.25;
    state.settings.video_quality = surco_engine::state::VideoQuality::High;
    state.output = Some("Test speakers".into());
    state.collection.kept.push(Entry::Artist(artist));
    state.player.current = Some(track.clone());
    state.player.position = 12.0;
    save_state(&mut FileStorage::open(&path), &state).unwrap();

    let mut bridge = HostBridge::restore(FileStorage::open(&path));
    let commands = bridge.startup_commands();
    assert!(matches!(
        commands.as_slice(),
        [
            Command::Volume(0.25),
            Command::Equalizer(_),
            Command::Autoplay(_),
            Command::Crossfade(_),
            Command::Quality(_),
            Command::Catalog(_),
            Command::VideoHeight(720),
            Command::Mono(_),
            Command::Normalize(_),
            Command::SponsorBlock(_),
            Command::SkipSilence(_),
            ..
        ]
    ));
    assert!(matches!(&commands[11], Command::Output(Some(device)) if device == "Test speakers"));
    assert!(
        matches!(&commands[12], Command::Session { tracks, position } if tracks == &[track] && *position == 12.0)
    );
    assert!(commands
        .iter()
        .any(|cmd| matches!(cmd, Command::FetchArtwork(url) if url == &art)));
    assert!(commands
        .iter()
        .any(|cmd| matches!(cmd, Command::Discover(_))));
    assert!(commands
        .iter()
        .any(|cmd| matches!(cmd, Command::News(ids) if ids == &["artist"])));
    assert!(commands
        .iter()
        .any(|cmd| matches!(cmd, Command::CheckUpdate)));
}

#[test]
fn volume_dispatch_forwards_and_persists_without_saving_search_input() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let mut bridge = HostBridge::restore(FileStorage::open(&path));
    assert!(bridge
        .dispatch(&UiAction::InputChanged {
            id: "search".into(),
            value: "music".into()
        })
        .is_empty());
    bridge.flush(Instant::now(), true).unwrap();
    assert!(!path.exists());
    assert!(
        matches!(bridge.dispatch(&UiAction::SliderChanged { id: "volume".into(), fraction: 0.42, committed: true }).as_slice(), [Command::Volume(v)] if *v == 0.42)
    );
    bridge.flush(Instant::now(), false).unwrap();
    assert!(!path.exists());
    bridge.flush(Instant::now(), true).unwrap();
    assert_eq!(
        HostBridge::restore(FileStorage::open(&path)).state.volume,
        0.42
    );
}

#[test]
fn artwork_preserves_encoded_bytes_and_reuses_same_digest() {
    let bytes: &[u8] = include_bytes!("../assets/icon.png");
    let raster =
        RasterImage::from_bytes("test-cover".into(), RasterImageFormat::Png, bytes, "Cover")
            .unwrap();
    let mut cache = ArtworkCache::default();
    let image = cache.get(&raster);
    assert_eq!(image.bytes, bytes);
    assert!(Arc::ptr_eq(&image, &cache.get(&raster)));
}
