//! Offline tests use locally generated WAV tones and invented catalog metadata.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::tests::{tagged_wav, temp_engine};
use super::{Engine, Track, is_audio_file, m3u};
use crate::{Config, Service};

struct Fixture {
    engine: Arc<Engine>,
    dir: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let (engine, dir) = temp_engine("lists");
        // The library keeps real paths, and a Mac's temporary folder is behind a link.
        #[cfg(unix)]
        let dir = fs::canonicalize(dir).unwrap();
        Self { engine, dir }
    }

    fn audio(&self, relative: &str, title: &str) -> PathBuf {
        let file = self.dir.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, tagged_wav(2620, title, "Sur", "Mapa")).unwrap();
        file
    }

    fn reopen(&mut self) {
        self.engine = Engine::new(Config { data_dir: self.dir.clone(), language: "es".into() }).unwrap();
    }

    fn offline_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<_> = fs::read_dir(self.engine.offline_dir()).unwrap().map(|e| e.unwrap().path()).collect();
        files.sort();
        files
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn song(uri: &str, title: &str) -> Track {
    Track {
        id: uri.rsplit(':').next().unwrap().into(),
        uri: uri.into(),
        name: title.into(),
        artist: "Sur".into(),
        album: "Mapa".into(),
        duration_ms: 3000,
        playable: true,
        ..Track::default()
    }
}

fn names(engine: &Engine, uri: &str) -> Vec<String> {
    let tracks = engine.local_sheet(uri).unwrap().tracks;
    assert!(tracks.iter().all(|t| t.playable && t.uri.starts_with("local:track:")));
    tracks.into_iter().map(|t| t.name).collect()
}

#[test]
fn both_playlist_formats_keep_order_repeats_and_exact_paths() {
    let mut f = Fixture::new();
    f.audio("music/a/01.wav", "Norte");
    f.audio("music/b/01.wav", "Río");
    f.audio("outside.wav", "Unselected");
    let music = f.dir.join("music");
    fs::write(music.join("a/00 Viaje.m3u8"), "01.wav\n../b/01.wav\n01.wav\n").unwrap();
    fs::write(
        music.join("test.M3U"),
        "\u{feff}#EXTM3U\r\n#PLAYLIST:Rutas\r\n#EXTINF:2, false title\r\nb\\01.wav\r\n\
         # Missing track 2\r\n# None\r\n./a/01.wav\r\n../outside.wav\r\n\
         https://example.invalid/a/01.wav\r\n//server/share/01.wav\r\nunknown.wav\n",
    )
    .unwrap();
    let files = [music.clone(), music.join("a/01.wav")];
    assert_eq!(f.engine.import_local(&files).unwrap(), 2);
    assert_eq!(f.engine.import_local(&files).unwrap(), 0);
    let lists = f.engine.local_playlists();
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0].name, "00 Viaje");
    assert_eq!(names(&f.engine, &lists[0].uri), ["Norte", "Río", "Norte"]);
    assert_eq!(lists[1].name, "Rutas");
    assert_eq!(names(&f.engine, &lists[1].uri), ["Río", "Norte"]);
    assert_eq!(f.engine.local_search("RUTAS").0, lists[1..]);
    f.reopen();
    assert_eq!(f.engine.local_playlists(), lists);
    fs::write(music.join("test.M3U"), "a/01.wav\n").unwrap();
    assert_eq!(f.engine.rescan_local().unwrap(), 2);
    assert_eq!(names(&f.engine, &lists[1].uri), ["Norte"]);
    f.engine.remove_local(&lists[0].uri).unwrap();
    assert!(music.join("a/00 Viaje.m3u8").is_file());
    assert_eq!(f.engine.rescan_local().unwrap(), 2);
    assert_eq!(f.engine.local_playlists().len(), 1);
    assert!(f.engine.local_sheet(&lists[0].uri).is_err());
    assert_eq!(f.engine.import_local(&[music.join("a/00 Viaje.m3u8")]).unwrap(), 0);
    assert_eq!(f.engine.local_playlists().len(), 2);
    let first = f.engine.local_sheet(&lists[1].uri).unwrap().tracks.remove(0);
    f.engine.remove_local(&first.uri).unwrap();
    assert_eq!(names(&f.engine, &lists[0].uri), ["Río"]);
    assert_eq!(f.engine.rescan_local().unwrap(), 1);
    assert!(f.engine.local_sheet(&lists[1].uri).is_err());
}

#[test]
fn a_playlist_never_grants_access_to_additional_files_or_streams() {
    let f = Fixture::new();
    let audio = f.audio("behind.wav", "Prueba");
    let list = f.dir.join("demo.m3u8");
    let import = || f.engine.import_local(std::slice::from_ref(&list));
    fs::write(&list, "behind.wav\n").unwrap();
    assert!(import().is_err());
    assert!(f.engine.local_tracks().is_empty());
    f.engine.import_local(std::slice::from_ref(&audio)).unwrap();
    for input in [
        b"#EXTM3U\nbehind.wav\n#EXT-X-ENDLIST\n".as_slice(),
        b"behind.wav\0\n",
        b"\xff\xfe\n",
        b"file://behind.wav\nhttps://example.invalid/test.wav\n",
        b"#EXTM3U\n#EXTINF:2, Prueba\n",
    ] {
        fs::write(&list, input).unwrap();
        assert!(import().is_err());
    }
    assert!(f.engine.local_playlists().is_empty());
    fs::write(&list, format!("{}\n", audio.display())).unwrap();
    assert_eq!(import().unwrap(), 0);
    assert_eq!(f.engine.local_playlists()[0].subtitle, "1 song");
    fs::remove_file(&list).unwrap();
    f.engine.rescan_local().unwrap();
    assert!(f.engine.local_playlists().is_empty());
}

#[tokio::test]
async fn saved_playlists_survive_disconnect_restart_rescan_and_service_change() {
    let mut f = Fixture::new();
    let source = f.audio("drive/01.wav", "Norte");
    let bytes = fs::read(&source).unwrap();
    let managed = f.audio("local/área/01.wav", "Río");
    fs::write(source.with_extension("lrc"), "[00:00.10]Local").unwrap();
    fs::write(f.dir.join("drive/cover.png"), b"cover").unwrap();
    let drive = f.dir.join("drive");
    let files = [drive.clone(), managed.clone()];
    f.engine.import_local(&files).unwrap();
    let one = song("deezer:track:1", "Norte");
    let two = song("deezer:track:2", "Río");
    let original = f.engine.local_copy(&one).unwrap();
    f.engine.set_local_favorite(&original.uri, true).unwrap();
    let songs = [two, song("deezer:track:3", "Ausente"), one.clone(), one.clone()];
    let saved = f.engine.save_local_music("deezer:playlist:8", "Río\n#EXT-X-ENDLIST", &songs).unwrap();
    assert_eq!((saved.available, saved.total), (3, 4));
    assert_eq!(names(&f.engine, &saved.uri), ["Río", "Norte", "Norte"]);
    let files_before = f.offline_files();
    assert_eq!(files_before.len(), 2);
    let list = files_before.iter().find(|p| m3u::is_playlist(p)).unwrap();
    let text = fs::read_to_string(list).unwrap();
    assert!(text.starts_with("#EXTM3U\n#PLAYLIST:Río #EXT-X-ENDLIST\n"));
    assert!(text.contains("#EXTINF:2, Sur - Río\n../local/área/01.wav\n"));
    assert!(!text.contains(f.dir.to_str().unwrap()));
    assert_eq!(f.engine.import_local(&files).unwrap(), 0);
    assert_eq!(f.engine.rescan_local().unwrap(), 2);
    let same = f.engine.save_local_music("deezer:playlist:8", "Viaje", &songs).unwrap();
    assert_eq!(same.uri, saved.uri);
    assert_eq!(f.offline_files(), files_before);
    assert_eq!(fs::read(&source).unwrap(), bytes);
    fs::rename(&drive, f.dir.join("disconnected")).unwrap();
    f.engine.choose_service(Service::Spotify).unwrap();
    f.reopen();
    assert!(!f.engine.signed_in());
    assert_eq!(f.engine.rescan_local().unwrap(), 2);
    let sheet = f.engine.sheet(&saved.uri).await.unwrap();
    assert_eq!(sheet.name, "Viaje");
    assert_eq!(sheet.tracks[1], original);
    assert!(f.engine.is_local_favorite(&original.uri));
    assert_eq!(f.engine.local_cover(sheet.cover_url.as_deref().unwrap()).unwrap(), b"cover");
    assert_eq!(f.engine.local_lyrics(&original).unwrap().lines[0].words, "Local");
    let copy = f.engine.local_path(&original.uri).unwrap();
    assert_ne!(copy, source);
    assert_eq!(fs::read(&copy).unwrap(), bytes);
    {
        let (mut decoded, duration) = crate::local_audio::open_source(&copy).unwrap();
        assert_eq!(duration, Some(2620));
        assert!(decoded.next().is_some());
    }
    let also = song("spotify:track:A1", "Norte");
    assert_eq!(f.engine.local_copy(&also), Some(original.clone()));
    let album = f.engine.save_local_music("spotify:album:A", "Mapa", &[also]).unwrap();
    assert_ne!(album.uri, saved.uri);
    assert_eq!(f.offline_files().iter().filter(|p| is_audio_file(p)).count(), 1);
    f.engine.remove_local(&saved.uri).unwrap();
    assert!(copy.is_file() && managed.is_file() && !list.exists());
    assert_eq!(names(&f.engine, &album.uri), ["Norte"]);
    f.engine.remove_local(&original.uri).unwrap();
    assert!(!copy.exists());
    assert!(f.offline_files().is_empty());
    assert_eq!(f.engine.rescan_local().unwrap(), 1);
    assert!(f.engine.local_playlists().is_empty());
}

#[test]
fn a_single_copy_preserves_original_files_and_exclusions() {
    let f = Fixture::new();
    let source = f.audio("drive/one.wav", "Norte");
    f.engine.import_local(&[f.dir.join("drive")]).unwrap();
    let song = f.engine.local_tracks().pop().unwrap();
    assert!(f.engine.external_file(&song.uri));
    let kept = f.engine.save_local_music(&song.uri, &song.name, std::slice::from_ref(&song)).unwrap();
    assert_eq!(kept.uri, song.uri);
    assert!(!f.engine.external_file(&song.uri));
    let copy = f.engine.local_path(&song.uri).unwrap();
    assert_ne!(copy, source);
    assert_eq!(fs::read(&copy).unwrap(), fs::read(&source).unwrap());
    assert!(f.engine.local_playlists().is_empty());
    f.engine.remove_local(&song.uri).unwrap();
    assert!(source.is_file() && !copy.exists());
    assert_eq!(f.engine.rescan_local().unwrap(), 0);
    assert_eq!(f.engine.import_local(&[source]).unwrap(), 1);
}

#[test]
fn reimporting_after_losing_a_copy_repairs_the_same_recording() {
    let f = Fixture::new();
    let source = f.audio("drive/A.wav", "A");
    let import = || f.engine.import_local(std::slice::from_ref(&source)).unwrap();
    assert_eq!(import(), 1);
    let songs = f.engine.local_tracks();
    let uri = &songs[0].uri;
    f.engine.set_local_favorite(uri, true).unwrap();
    f.engine.save_local_music(uri, "A", &songs).unwrap();
    fs::remove_file(f.engine.local_path(uri).unwrap()).unwrap();
    assert_eq!(import(), 0);
    assert_eq!(f.engine.local_tracks(), songs);
    assert_eq!(f.engine.local_path(uri).unwrap(), fs::canonicalize(source).unwrap());
    assert!(f.engine.external_file(uri) && f.engine.is_local_favorite(uri));
}

#[test]
fn removing_a_song_rewrites_only_private_playlists_and_rolls_back_together() {
    let f = Fixture::new();
    let source = f.audio("drive/a.wav", "A");
    f.audio("drive/b.wav", "B");
    let list = f.dir.join("drive/route.m3u8");
    let original = "a.wav\nb.wav\na.wav\n";
    fs::write(&list, original).unwrap();
    f.engine.import_local(&[f.dir.join("drive")]).unwrap();
    let imported = &f.engine.local_playlists()[0].uri;
    let tracks = f.engine.local_sheet(imported).unwrap().tracks;
    for address in ["spotify:album:123", "deezer:playlist:123"] {
        f.engine.save_local_music(address, "Route", &tracks).unwrap();
    }
    let lists: Vec<_> = f.offline_files().into_iter().filter(|p| m3u::is_playlist(p)).collect();
    assert_eq!(lists.len(), 2);
    let private = || lists.iter().map(|p| fs::read_to_string(p).unwrap()).collect::<Vec<_>>();
    let before = private();
    let obstacle = f.dir.join("state.tmp");
    fs::create_dir(&obstacle).unwrap();
    assert!(f.engine.remove_local(&tracks[0].uri).is_err());
    assert_eq!(private(), before);
    fs::remove_dir(&obstacle).unwrap();
    f.engine.remove_local(&tracks[0].uri).unwrap();
    for text in private() {
        assert!(!text.contains("Sur - A"));
        assert_eq!(text.matches("#EXTINF:").count(), 1);
    }
    assert!(source.exists());
    assert_eq!(fs::read_to_string(list).unwrap(), original);
    assert_eq!(f.engine.rescan_local().unwrap(), 1);
    assert_eq!(f.engine.local_playlists().len(), 3);
    for list in f.engine.local_playlists() {
        assert_eq!(names(&f.engine, &list.uri), ["B"]);
    }
}

#[cfg(unix)]
#[test]
fn a_link_to_an_external_folder_never_makes_the_files_private() {
    let f = Fixture::new();
    let source = f.audio("drive/a.wav", "A");
    f.engine.import_local(std::slice::from_ref(&source)).unwrap();
    let songs = f.engine.local_tracks();
    std::os::unix::fs::symlink(f.dir.join("drive"), f.engine.offline_dir()).unwrap();
    assert!(f.engine.save_local_music("liked", "A", &songs).is_err());
    assert!(f.engine.remove_local(&songs[0].uri).is_err());
    assert!(f.engine.rescan_local().is_err());
    assert!(source.is_file());
    assert_eq!(fs::read_dir(f.dir.join("drive")).unwrap().count(), 1);
}

#[test]
fn saving_concurrently_with_a_rescan_writes_only_one_copy() {
    let f = Fixture::new();
    let source = f.audio("drive/a.wav", "A");
    f.engine.import_local(&[source]).unwrap();
    let songs = f.engine.local_tracks();
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| f.engine.save_local_music("liked", "A", &songs).unwrap());
            threads.spawn(|| assert_eq!(f.engine.rescan_local().unwrap(), 1));
        }
    });
    assert_eq!(f.engine.local_tracks(), songs);
    assert_eq!(f.engine.local_playlists().len(), 1);
    assert_eq!(f.offline_files().len(), 2);
}

#[test]
fn ambiguous_changed_and_missing_files_are_never_copied() {
    let f = Fixture::new();
    let one = f.audio("drive/1.wav", "Norte");
    f.audio("drive/2.wav", "Norte");
    let three = f.audio("drive/3.wav", "Sur");
    f.engine.import_local(&[f.dir.join("drive")]).unwrap();
    let song = song("spotify:track:1", "Norte");
    let save = || f.engine.save_local_music(&song.uri, &song.name, std::slice::from_ref(&song));
    assert!(save().is_err());
    fs::remove_file(one).unwrap();
    fs::write(three, b"changed").unwrap();
    let current = f.engine.local_tracks();
    assert!(f.engine.save_local_music("radio:station", "", &current).is_err());
    assert!(f.engine.save_local_music(&song.uri, "", &current).is_err());
    assert!(f.engine.save_local_music("liked", "Favoritos", &[]).is_err());
    assert!(!f.engine.offline_dir().exists());
    let result = f.engine.save_local_music("liked", "Favoritos", &current).unwrap();
    assert_eq!((result.available, result.total), (1, 3));
    assert_eq!(names(&f.engine, &result.uri), ["Norte"]);
}

#[test]
fn failed_index_commit_restores_the_previous_playlist_and_leaves_no_partials() {
    let mut f = Fixture::new();
    let second = f.audio("drive/b.wav", "B");
    f.audio("drive/a.wav", "A");
    f.engine.import_local(&[f.dir.join("drive")]).unwrap();
    let save = |name: &str| f.engine.save_local_music("liked", name, &[song("spotify:track:1", name)]);
    let first = save("A").unwrap();
    let before = f.offline_files();
    let list = before.iter().find(|p| m3u::is_playlist(p)).unwrap();
    let content = fs::read(list).unwrap();
    let obstacle = f.dir.join("state.tmp");
    fs::create_dir(&obstacle).unwrap();
    assert!(save("B").is_err());
    assert!(f.engine.remove_local(&first.uri).is_err());
    assert_eq!(names(&f.engine, &first.uri), ["A"]);
    assert_eq!(fs::read(list).unwrap(), content);
    assert_eq!(f.offline_files(), before);
    assert!(second.exists());
    fs::remove_dir(obstacle).unwrap();
    f.reopen();
    assert_eq!(names(&f.engine, &first.uri), ["A"]);
}

#[test]
fn copying_a_local_album_and_playlist_preserves_both_addresses() {
    let mut f = Fixture::new();
    let drive = f.dir.join("drive");
    f.audio("drive/a.wav", "A");
    f.audio("drive/b.wav", "B");
    fs::write(drive.join("Viaje.m3u8"), "b.wav\na.wav\nb.wav\n").unwrap();
    f.engine.import_local(std::slice::from_ref(&drive)).unwrap();
    let album = f.engine.local_albums().remove(0).uri;
    let playlist = f.engine.local_playlists().remove(0).uri;
    assert!(f.engine.external_file(&playlist));
    for address in [&album, &playlist, &playlist] {
        let sheet = f.engine.local_sheet(address).unwrap();
        let saved = f.engine.save_local_music(address, &sheet.name, &sheet.tracks).unwrap();
        assert_eq!(&saved.uri, address);
        assert_eq!(saved.available, sheet.tracks.len());
    }
    assert!(!f.engine.external_file(&playlist));
    assert_eq!(f.offline_files().len(), 3);
    f.engine.import_local(std::slice::from_ref(&drive)).unwrap();
    assert_eq!(f.engine.local_playlists().len(), 1);
    let absent = f.dir.join("absent");
    fs::rename(&drive, &absent).unwrap();
    f.reopen();
    assert_eq!(f.engine.rescan_local().unwrap(), 2);
    assert_eq!(names(&f.engine, &playlist), ["B", "A", "B"]);
    assert_eq!(names(&f.engine, &album), ["A", "B"]);
    fs::rename(&absent, &drive).unwrap();
    f.engine.import_local(std::slice::from_ref(&drive)).unwrap();
    f.engine.remove_local(&playlist).unwrap();
    assert_eq!(f.engine.rescan_local().unwrap(), 2);
    assert!(drive.join("Viaje.m3u8").is_file() && f.engine.local_playlists().is_empty());
}

#[test]
fn legacy_local_state_needs_no_playlist_or_origin_fields() {
    let library: super::Library = serde_json::from_str(r#"{"tracks":[{"path":"a.wav"}]}"#).unwrap();
    assert!(library.playlists.is_empty());
    assert!(library.tracks[0].origin.is_none());
    let state = serde_json::to_string(&library).unwrap();
    assert!(!state.contains("playlists") && !state.contains("origin"));
    assert!(m3u::is_playlist(Path::new("X.M3U8")));
}
