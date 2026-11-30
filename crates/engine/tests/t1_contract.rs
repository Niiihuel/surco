use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use surco_engine::{
    motion::{ScalarSpring, ScalarTransition},
    paths,
    state::State,
    storage::{restore_state, save_state, FileStorage},
    RasterImage, RasterImageFormat, SurfaceFrame,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("surco-t1-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Self(d)
    }

    fn state_file(&self) -> PathBuf {
        self.0.join("state.json")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn all_keys_and_failed_flush() {
    let dir = TempDir::new("save");
    let p = dir.state_file();
    let mut a = State::default();
    let track = surco_core::Track {
        id: "a".into(),
        title: "title".into(),
        artist: "artist".into(),
        artist_id: None,
        album: None,
        album_id: None,
        artwork_url: None,
        duration_ms: 180000,
        explicit: false,
    };
    a.show(surco_engine::player::PlayerView {
        current: Some(track.clone()),
        position: 37.0,
        ..Default::default()
    });
    a.collection.liked.push(track);
    a.settings.mono = true;
    a.volume = 0.31;
    a.restore_sides(false, false);
    a.left_width = 240.0;
    a.right_width = 320.0;
    a.equalizer.preamp_db = 1.5;
    a.output = Some("speakers".into());
    a.scrobbling.listenbrainz = Some(surco_engine::scrobble::ListenBrainz {
        user: "test".into(),
        token: "fixture".into(),
        waiting: vec![],
    });
    a.profile.name = "local".into();

    let mut st = FileStorage::open(&p);
    save_state(&mut st, &a).unwrap();

    let keys = [
        "volume",
        "collection",
        "settings",
        "library-open",
        "panel-open",
        "left-width",
        "right-width",
        "equalizer",
        "output",
        "profile",
        "session",
        "scrobbling",
    ];
    let reopened = FileStorage::open(&p);
    assert!(keys.iter().all(|k| reopened.get_string(k).is_some()));
    let (b, session) = restore_state(&reopened);
    assert_eq!(session, a.session());
    assert_eq!(b.collection, a.collection);
    assert_eq!(b.scrobbling, a.scrobbling);
    assert!(b.settings.mono && !b.library_open && !b.panel_open);
    assert_eq!(
        (b.volume, b.left_width, b.right_width, b.equalizer.preamp_db),
        (0.31, 240.0, 320.0, 1.5)
    );
    assert_eq!(b.output, a.output);
    assert_eq!(b.profile.name, a.profile.name);

    let before = fs::read(&p).unwrap();
    fs::create_dir(p.with_extension("json.tmp")).unwrap();
    a.volume = 0.72;
    assert!(save_state(&mut st, &a).is_err());
    assert_eq!(fs::read(&p).unwrap(), before);
}

#[test]
fn malformed_json_is_quarantined_unchanged() {
    let dir = TempDir::new("malformed");
    let p = dir.state_file();
    fs::write(&p, b"{").unwrap();
    let _ = FileStorage::open(&p);
    assert!(!p.exists());
    assert_eq!(fs::read(p.with_extension("json.corrupt")).unwrap(), b"{");
}

#[test]
fn invalid_utf8_is_quarantined_unchanged() {
    let dir = TempDir::new("utf8");
    let p = dir.state_file();
    fs::write(&p, [0xff]).unwrap();
    let _ = FileStorage::open(&p);
    assert!(!p.exists(), "invalid UTF-8 left at the live path");
    assert_eq!(fs::read(p.with_extension("json.corrupt")).unwrap(), [0xff]);
}

#[test]
fn existing_app_ron_is_restored() {
    let dir = TempDir::new("legacy");
    let p = dir.state_file();
    fs::write(p.with_file_name("app.ron"), r#"{"volume":"0.31"}"#).unwrap();
    assert_eq!(restore_state(&FileStorage::open(&p)).0.volume, 0.31);
}

#[test]
fn frame_and_motion_bounds() {
    let d = paths::data_dir("surco").unwrap();
    assert!(d.is_dir());
    assert_eq!(
        SurfaceFrame::from_rgba([1, 1], &[1, 2, 3, 4], 2.0)
            .unwrap()
            .rgba(),
        &[1, 2, 3, 4]
    );
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(SurfaceFrame::from_rgba([1, 1], &[1, 2, 3, 4], scale).is_none());
    }
    assert!(SurfaceFrame::from_rgba([usize::MAX, 2], &[], 1.0).is_none());
    assert!(SurfaceFrame::from_rgba([1, 1], &[1, 2, 3], 1.0).is_none());

    let t = Instant::now();
    let dur = Duration::from_millis(200);
    let mut tr = ScalarTransition::new(0.0, t);
    tr.retarget_with_motion(8.0, t, dur, false);
    let mid = t + dur / 2;
    assert_eq!(tr.value(mid), 7.0);
    tr.retarget_with_motion(0.0, mid, dur, false);
    assert_eq!(tr.value(mid), 7.0);
    assert_eq!(tr.value(mid + dur), 0.0);

    let mut spring = ScalarSpring::new(3.0, t);
    spring.release(3.0, -12.0, 0.0, t);
    assert_eq!(spring.value(t), 3.0);
    assert_eq!(spring.velocity(t), -12.0);
    assert!(!spring.is_active(t + Duration::from_secs(2)));
}

#[test]
fn raster_length_agrees_with_payload() {
    assert!(RasterImage::from_bytes("x".into(), RasterImageFormat::Png, &b""[..], "").is_none());
    assert!(RasterImage::new("x".into(), RasterImageFormat::Png, 1, "".into(), "").is_none());
    assert!(RasterImage::new("x".into(), RasterImageFormat::Png, 2, "AA==".into(), "").is_none());
}
