//! Playback cache for native audio of Deezer, Spotify and Apple Music.
//!
//! Desktop songs play through [`crate::local_audio::LocalOutput`] from a bounded cache in `data_dir`, so
//! the hidden browser does not have to open for playback; on phones Spotify uses its own web player and
//! only explicit downloads pull librespot files. Deezer in pure Rust Blowfish on every platform, Spotify
//! in Widevine AAC where a desktop CDM is available (librespot on desktop otherwise), Apple Music in
//! Widevine AAC where a desktop CDM or `.wvd` is available.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use aes::Aes128;
use aes::cipher::KeyIvInit;
use ctr::Ctr128BE;
use reqwest::Response;
use tokio::io::AsyncWriteExt;

use crate::downloads::{AUDIO_AESIV, Cipher, OGG_HEADER, deezer_key};
use crate::models::Track;
use crate::service_multi::bare_track_id;
use crate::spotify::libre::EncryptedBody;
use crate::{Engine, Error, Quality, Result, Service};

const KEEP_FILES: usize = 32;
const AUDIO_EXTS: [&str; 4] = ["m4a", "mp3", "flac", "ogg"];

static IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

struct Flight {
    key: String,
}

impl Drop for Flight {
    fn drop(&mut self) {
        if let Ok(mut set) = IN_FLIGHT.lock() {
            set.remove(&self.key);
        }
    }
}

impl Engine {
    pub(crate) fn native_playback_enabled(&self, service: Service) -> bool {
        match service {
            Service::Tidal | Service::Qobuz => true,
            Service::Deezer => self.account(Service::Deezer, |account| !account.login.is_empty()),
            // On phones Spotify plays in its own web page (browser DRM at 1x), never by pulling whole
            // librespot Ogg files to disk for listening; explicit downloads still use librespot/Widevine.
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            Service::Spotify => self.spotify.signed_in(),
            #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
            Service::Spotify => false,
            Service::AppleMusic => {
                let signed_in = self.apple.signed_in();
                #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
                let can_open = true;
                #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
                let can_open = !self.wvd_path().trim().is_empty();
                signed_in && can_open
            }
        }
    }

    pub(crate) fn can_play_natively(&self, track: &Track) -> bool {
        let Some(service) = track_service(track) else { return false };
        self.native_playback_enabled(service) && bare_track_id(service, &track.uri).is_some()
    }

    pub(crate) fn cached_playback_file(&self, track: &Track) -> Option<PathBuf> {
        let service = track_service(track)?;
        let prefix = cache_prefix(service, track, self.quality_of(service));
        let dir = self.play_cache_dir();
        for ext in AUDIO_EXTS {
            let path = dir.join(format!("{prefix}.{ext}"));
            if path.is_file() {
                return Some(path);
            }
        }
        None
    }

    /// Opens a service track for `LocalOutput`: straight from the disk cache when present,
    /// progressively from the Widevine session where native CDM exists, or via full cached fetch.
    pub(crate) async fn open_native_playback(
        &self,
        track: &Track,
    ) -> Result<(crate::local_audio::BoxedSource, Option<u64>)> {
        if let Some(path) = self.cached_playback_file(track) {
            return crate::local_audio::open_source(&path).map_err(Error::Data);
        }
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        {
            match track_service(track) {
                Some(Service::Spotify) if self.spotify.signed_in() => {
                    let quality = self.quality_of(Service::Spotify);
                    match self.spotify.widevine_aac_session(track, quality).await {
                        Ok((data, cdm)) => {
                            return self.open_spotify_progressive(track, quality, data, cdm);
                        }
                        Err(error) => {
                            log::warn!("Spotify progressive Widevine session failed for {}; trying Vorbis: {error}", track.id);
                        }
                    }
                }
                Some(Service::AppleMusic) if self.apple.signed_in() => {
                    let (assembled, cdm, usable) = self.apple.widevine_aac_session(track).await?;
                    return self.open_apple_progressive(track, assembled, cdm, &usable);
                }
                _ => {}
            }
        }
        if track_service(track) == Some(Service::Spotify) {
            let quality = self.quality_of(Service::Spotify);
            let dir = self.play_cache_dir();
            tokio::fs::create_dir_all(&dir).await?;
            let prefix = cache_prefix(Service::Spotify, track, quality);
            let path = self.cache_spotify_libre(track, quality, &dir, &prefix).await?;
            return crate::local_audio::open_source(&path).map_err(Error::Data);
        }
        let path = self.prepare_native_playback(track).await?;
        crate::local_audio::open_source(&path).map_err(Error::Data)
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    fn open_spotify_progressive(
        &self,
        track: &Track,
        quality: Quality,
        data: Vec<u8>,
        cdm: crate::spotify::native_cdm::NativeCdm,
    ) -> Result<(crate::local_audio::BoxedSource, Option<u64>)> {
        use crate::cdm_progress::VaultSample;
        use crate::spotify::native_cdm::CdmSampleTask;

        let Some((ranges, items)) = crate::spotify::mp4::cdm_sample_plan(&data)? else {
            return crate::local_audio::open_decoder(std::io::Cursor::new(data.clone()), Some(data.len() as u64), Some("m4a"))
                .map_err(Error::Data);
        };
        let samples = items
            .into_iter()
            .map(|i| VaultSample::Cdm(CdmSampleTask {
                data: i.data,
                kid: i.key_id,
                iv: i.iv,
                subs: i.subs,
                cbcs: i.cbcs.then_some((i.pattern.0 as u32, i.pattern.1 as u32)),
            }))
            .collect();
        let dir = self.play_cache_dir();
        std::fs::create_dir_all(&dir)?;
        let prefix = cache_prefix(Service::Spotify, track, quality);
        let (source, duration) = crate::cdm_progress::open_progressive(data, ranges, samples, cdm, move |bytes| {
            store_finished_mp4(&dir, &prefix, bytes);
        })
        .map_err(Error::Data)?;
        Ok((source, duration))
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    fn open_apple_progressive(
        &self,
        track: &Track,
        data: Vec<u8>,
        cdm: crate::spotify::native_cdm::NativeCdm,
        usable: &[[u8; 16]],
    ) -> Result<(crate::local_audio::BoxedSource, Option<u64>)> {
        use crate::apple::widevine_dl::{apple_sample_cdm_jobs, decrypt_preview_sample};
        use crate::cdm_progress::VaultSample;

        let Some((ranges, items)) = crate::spotify::mp4::cdm_sample_plan(&data)? else {
            return crate::local_audio::open_decoder(std::io::Cursor::new(data.clone()), Some(data.len() as u64), Some("m4a"))
                .map_err(Error::Data);
        };
        let cdm_jobs = apple_sample_cdm_jobs(&items, usable)?;
        let mut samples = Vec::with_capacity(items.len());
        for (item, job) in items.into_iter().zip(cdm_jobs) {
            match job {
                Some(task) => samples.push(VaultSample::Cdm(task)),
                None => samples.push(VaultSample::Plain(decrypt_preview_sample(&item.data, &item.iv)?)),
            }
        }
        let dir = self.play_cache_dir();
        std::fs::create_dir_all(&dir)?;
        let prefix = cache_prefix(Service::AppleMusic, track, self.quality_of(Service::AppleMusic));
        let (source, duration) = crate::cdm_progress::open_progressive(data, ranges, samples, cdm, move |bytes| {
            store_finished_mp4(&dir, &prefix, bytes);
        })
        .map_err(Error::Data)?;
        Ok((source, duration))
    }

    pub(crate) async fn prepare_native_playback(&self, track: &Track) -> Result<PathBuf> {
        let service = track_service(track)
            .filter(|service| matches!(service, Service::Deezer | Service::Spotify | Service::AppleMusic))
            .ok_or_else(|| Error::Data("This service does not use the native playback cache".into()))?;
        if let Some(path) = self.cached_playback_file(track) {
            return Ok(path);
        }
        let quality = self.quality_of(service);
        let prefix = cache_prefix(service, track, quality);

        let flight = loop {
            if let Ok(mut set) = IN_FLIGHT.lock() {
                if set.insert(prefix.clone()) {
                    break Flight { key: prefix.clone() };
                }
            }
            for _ in 0..200 {
                tokio::time::sleep(Duration::from_millis(150)).await;
                if let Some(path) = self.cached_playback_file(track) {
                    return Ok(path);
                }
                if !IN_FLIGHT.lock().is_ok_and(|set| set.contains(&prefix)) {
                    break;
                }
            }
        };
        let _flight = flight;

        if let Some(path) = self.cached_playback_file(track) {
            return Ok(path);
        }
        let dir = self.play_cache_dir();
        tokio::fs::create_dir_all(&dir).await?;
        match service {
            Service::Deezer => self.cache_deezer(track, quality, &dir, &prefix).await,
            Service::Spotify => self.cache_spotify(track, quality, &dir, &prefix).await,
            Service::AppleMusic => self.cache_apple(track, &dir, &prefix).await,
            Service::Tidal | Service::Qobuz => Err(Error::Data("Streaming service outside cache".into())),
        }
    }

    fn play_cache_dir(&self) -> PathBuf {
        self.config.data_dir.join("play-cache")
    }

    async fn cache_deezer(&self, track: &Track, quality: Quality, dir: &Path, prefix: &str) -> Result<PathBuf> {
        let (response, expected, encoding, _details) = self.deezer.download(&track.id, quality).await?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(Error::Data(format!("Deezer answered {}", response.status())));
        }
        let no_store = response
            .headers()
            .get_all("cache-control")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .any(|part| part.trim().eq_ignore_ascii_case("no-store"));
        if no_store {
            return Err(Error::Data("Deezer has no native stream for this song.".into()));
        }
        let ext = if encoding == "FLAC" { "flac" } else { "mp3" };
        let cipher = Cipher::Deezer { key: deezer_key(&track.id), carry: Vec::new(), blocks: 0 };
        self.write_stream_cache(dir, prefix, ext, response, expected, cipher).await
    }

    async fn cache_spotify(&self, track: &Track, quality: Quality, dir: &Path, prefix: &str) -> Result<PathBuf> {
        let widevine = cfg!(any(target_os = "linux", target_os = "windows", target_os = "macos")) || !self.wvd_path().trim().is_empty();
        if widevine {
            match self.spotify.download_aac(track.id.clone(), quality, (0, 1, 0)).await {
                Ok(got) => match got.body {
                    EncryptedBody::Bytes(bytes) if !bytes.is_empty() => {
                        return self.write_bytes_cache(dir, prefix, "m4a", &bytes).await;
                    }
                    _ => log::warn!("Spotify Widevine AAC gave an unexpected body for {}; trying Vorbis", track.id),
                },
                Err(error) => log::warn!("Spotify Widevine AAC did not come for {}; trying Vorbis: {error}", track.id),
            }
        }
        self.cache_spotify_libre(track, quality, dir, prefix).await
    }

    async fn cache_spotify_libre(&self, track: &Track, quality: Quality, dir: &Path, prefix: &str) -> Result<PathBuf> {
        let got = self.spotify.download(track, quality).await?;
        match got.body {
            EncryptedBody::Bytes(bytes) if !bytes.is_empty() => self.write_bytes_cache(dir, prefix, "m4a", &bytes).await,
            EncryptedBody::Bytes(_) => Err(Error::Data("Spotify gave an empty song".into())),
            EncryptedBody::Stream(response) => {
                let cipher = Cipher::Spotify {
                    cipher: Ctr128BE::<Aes128>::new_from_slices(&got.key, &AUDIO_AESIV)
                        .map_err(|_| Error::Data("the key of the song does not open it".into()))?,
                    header: OGG_HEADER,
                };
                self.write_stream_cache(dir, prefix, "ogg", response, 0, cipher).await
            }
        }
    }

    async fn cache_apple(&self, track: &Track, dir: &Path, prefix: &str) -> Result<PathBuf> {
        let bytes = self.apple.widevine_aac_mp4(track).await?;
        self.write_bytes_cache(dir, prefix, "m4a", &bytes).await
    }

    async fn write_bytes_cache(&self, dir: &Path, prefix: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf> {
        if bytes.is_empty() {
            return Err(Error::Data("The service gave an empty song".into()));
        }
        let tmp = dir.join(format!("{prefix}.tmp-{:x}", fastrand::u64(..)));
        if let Err(error) = tokio::fs::write(&tmp, bytes).await {
            return Err(Error::Io(error));
        }
        self.publish_cache(dir, &tmp, prefix, ext).await
    }

    async fn write_stream_cache(
        &self,
        dir: &Path,
        prefix: &str,
        ext: &str,
        mut response: Response,
        expected: u64,
        mut cipher: Cipher,
    ) -> Result<PathBuf> {
        let tmp = dir.join(format!("{prefix}.tmp-{:x}", fastrand::u64(..)));
        let result: Result<u64> = async {
            let mut file = tokio::fs::File::create(&tmp).await?;
            let mut read = 0u64;
            while let Some(piece) = response.chunk().await? {
                read += piece.len() as u64;
                file.write_all(&cipher.take(&piece)).await?;
            }
            file.write_all(&cipher.rest()).await?;
            file.flush().await?;
            drop(file);
            if read == 0 || (expected > 0 && expected != read) {
                return Err(Error::Data("Incomplete download".into()));
            }
            Ok(read)
        }
        .await;
        if let Err(error) = result {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(error);
        }
        self.publish_cache(dir, &tmp, prefix, ext).await
    }

    async fn publish_cache(&self, dir: &Path, tmp: &Path, prefix: &str, ext: &str) -> Result<PathBuf> {
        let final_path = dir.join(format!("{prefix}.{ext}"));
        if let Err(error) = tokio::fs::rename(tmp, &final_path).await {
            let _ = tokio::fs::remove_file(tmp).await;
            return Err(Error::Io(error));
        }
        for other in AUDIO_EXTS {
            if other != ext {
                let _ = tokio::fs::remove_file(dir.join(format!("{prefix}.{other}"))).await;
            }
        }
        let cleanup_dir = dir.to_path_buf();
        tokio::task::spawn_blocking(move || prune_cache(&cleanup_dir, KEEP_FILES));
        Ok(final_path)
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
fn store_finished_mp4(dir: &Path, prefix: &str, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let tmp = dir.join(format!("{prefix}.tmp-{:x}", fastrand::u64(..)));
    let final_path = dir.join(format!("{prefix}.m4a"));
    match std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &final_path)) {
        Ok(()) => {
            for other in AUDIO_EXTS {
                if other != "m4a" {
                    let _ = std::fs::remove_file(dir.join(format!("{prefix}.{other}")));
                }
            }
            prune_cache(dir, KEEP_FILES);
        }
        Err(error) => {
            let _ = std::fs::remove_file(&tmp);
            log::warn!("play-cache could not store finished MP4: {error}");
        }
    }
}

fn track_service(track: &Track) -> Option<Service> {
    Service::ALL.into_iter().find(|service| bare_track_id(*service, &track.uri).is_some())
}

fn cache_prefix(service: Service, track: &Track, quality: Quality) -> String {
    let id: String = track
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    format!("{}-{id}-{quality:?}", service.folder())
}

fn prune_cache(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let now = SystemTime::now();
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else { continue };
        if name.contains(".tmp-") {
            if let Ok(meta) = entry.metadata()
                && meta.modified().ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age > Duration::from_secs(3600))
            {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| AUDIO_EXTS.contains(&ext)) {
            continue;
        }
        let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        files.push((modified, path));
    }
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|(modified, _)| *modified);
    let excess = files.len() - keep;
    for (_, path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;
    use std::sync::Arc;

    fn engine_at(dir: &Path) -> Arc<Engine> {
        Engine::new(crate::Config { data_dir: dir.to_path_buf(), language: "en".into() }).unwrap()
    }

    #[test]
    fn native_playback_follows_sign_in_and_apple_key_source() {
        let dir = std::env::temp_dir().join(format!("surco-playcache-{:x}", fastrand::u64(..)));
        let engine = engine_at(&dir);
        let track = Track { id: "123".into(), uri: "deezer:track:123".into(), ..Track::default() };
        assert!(!engine.can_play_natively(&track));
        assert!(!engine.native_stream_active());
        engine.change(Service::Deezer, |account| account.login = "arl".into()).unwrap();
        assert!(engine.can_play_natively(&track));
        assert!(engine.native_stream_active());
        let other = Track { id: "x".into(), uri: "spotify:track:x".into(), ..Track::default() };
        assert!(!engine.can_play_natively(&other));
        assert!(engine.native_stream_active());
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            engine.change(Service::AppleMusic, |account| account.login = "token".into()).unwrap();
            let apple = Track { id: "9".into(), uri: "apple-music:track:9".into(), ..Track::default() };
            assert!(!engine.can_play_natively(&apple));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cache_lookup_skips_partial_files_and_prune_keeps_newest() {
        let dir = std::env::temp_dir().join(format!("surco-playprune-{:x}", fastrand::u64(..)));
        let engine = engine_at(&dir);
        let cache = engine.play_cache_dir();
        std::fs::create_dir_all(&cache).unwrap();
        let track = Track { id: "42".into(), uri: "deezer:track:42".into(), ..Track::default() };
        let prefix = cache_prefix(Service::Deezer, &track, Quality::High);
        std::fs::write(cache.join(format!("{prefix}.tmp-123")), b"part").unwrap();
        assert!(engine.cached_playback_file(&track).is_none());

        let now = SystemTime::now();
        for i in 0..10u64 {
            let path = cache.join(format!("old-{i}.mp3"));
            std::fs::write(&path, b"audio").unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_times(FileTimes::new().set_modified(now - Duration::from_secs(1000 - i * 10))).unwrap();
        }
        prune_cache(&cache, 4);
        let left: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "mp3")).collect();
        assert_eq!(left.len(), 4);
        assert!(left.iter().all(|p| !p.to_string_lossy().contains("old-0.")));
        let _ = std::fs::remove_dir_all(dir);
    }
}


