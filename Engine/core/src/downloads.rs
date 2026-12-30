//! The songs that stay here play on their own, without the player of the service, without an account and without a
//! network. Spotify's come from librespot the way zotify asks; Deezer's, the way deezer-downloader asks. What lands
//! on the disk is the audio as the service itself keeps it, opened while it arrives, with its tags written in.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aes::Aes128;
use aes::cipher::{KeyIvInit, StreamCipher};
use blowfish::Blowfish;
use cbc::cipher::{BlockModeDecrypt, KeyInit as _, block_padding::NoPadding, InnerIvInit};
use ctr::Ctr128BE;
use md5::{Digest, Md5};
use reqwest::Response;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt as _;
use tokio::sync::watch;

use crate::models::Track;
use crate::service::Quality;
use crate::{Engine, Error, Result, Service};

const PART: &str = "audio.part";
const METADATA: &str = "metadata.json";
/// Written beside the audio, and only renamed over the real one once the new file is in place.
const META_PART: &str = "metadata.part";
/// The names the audio can take on the disk, beside the one that was written of it. Deezer hands out
/// MP3 or FLAC, Spotify Ogg Vorbis, and an older version kept its locked files under other names.
const NAMES: [&str; 4] = ["audio.ogg", "audio.mp3", "audio.flac", "audio.m4a"];
/// Spotify's own page of the Ogg file, where its loudness is. What plays starts after it.
pub(crate) const OGG_HEADER: u64 = 0xA7;
/// The keystream of Spotify's files, which zotify asks the same way.
pub(crate) const AUDIO_AESIV: [u8; 16] =
    [0x72, 0xe0, 0x67, 0xfb, 0xdd, 0xcb, 0xcf, 0x77, 0xeb, 0xe8, 0xbc, 0x64, 0x3f, 0x63, 0x0d, 0x93];
/// What opens one of Deezer's stripes: every third block of 2048 bytes, and each one alone.
const STRIPE: usize = 2048;
const STRIPE_IV: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

impl Service {
    fn track_id(self, uri: &str) -> Option<&str> {
        let id = uri.strip_prefix(self.folder())?.strip_prefix(":track:")?;
        self.valid_id(id).then_some(id)
    }

    fn valid_id(self, id: &str) -> bool {
        !id.is_empty() && match self {
            Self::Spotify => id.bytes().all(|byte| byte.is_ascii_alphanumeric()),
            Self::Deezer => !id.starts_with('0') && id.bytes().all(|byte| byte.is_ascii_digit()),
            Self::AppleMusic => id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')),
            Self::Tidal | Self::Qobuz => id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        }
    }

    /// The liked songs, one song or a fixed collection belonging to this service.
    pub fn download_address(self, uri: &str) -> bool {
        if uri == "liked" {
            return true;
        }
        let Some((service, rest)) = uri.split_once(':') else { return false };
        service == self.folder() && rest.split_once(':').is_some_and(|(kind, id)| {
            matches!(kind, "track" | "album" | "playlist") && self.valid_id(id)
        })
    }
}

/// What is written beside the audio.
#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    track: Track,
    /// What was asked for, though the song may not have it. An older version did not say.
    #[serde(default)]
    quality: Option<Quality>,
    /// The name of the audio file here.
    #[serde(default)]
    file: String,
}

/// What the tags of the file say, beside what the song itself says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Details {
    /// Its place in the album.
    pub track: u32,
    /// The disc of the album it is on.
    pub disc: u32,
    /// The year the album came out.
    pub year: u32,
}

/// What turns the body of an answer into audio, as it arrives.
pub(crate) enum Cipher {
    /// Spotify's AES over the whole file, whose first bytes are its own Ogg page.
    Spotify { cipher: Ctr128BE<Aes128>, header: u64 },
    /// Deezer's Blowfish over every third block of 2048 bytes, each one alone. What is left over of
    /// a stripe waits for the next piece, and a last stripe that never fills is written as it came.
    Deezer { key: [u8; 16], carry: Vec<u8>, blocks: u64 },
    /// Already-decrypted body (Apple Music `.m4a`).
    Clear,
}

impl Cipher {
    /// What this piece of the body becomes.
    pub(crate) fn take(&mut self, piece: &[u8]) -> Vec<u8> {
        match self {
            Self::Spotify { cipher, header } => {
                let mut audio = piece.to_vec();
                cipher.apply_keystream(&mut audio);
                let skip = (*header as usize).min(audio.len());
                *header -= skip as u64;
                audio.split_off(skip)
            }
            Self::Deezer { key, carry, blocks } => {
                carry.extend_from_slice(piece);
                let mut audio = Vec::new();
                while carry.len() >= STRIPE {
                    // Only a whole stripe opens, as deezer-downloader writes it.
                    if *blocks % 3 == 0 {
                        open_stripe(key, &mut carry[..STRIPE]);
                    }
                    audio.extend_from_slice(&carry[..STRIPE]);
                    *blocks += 1;
                    carry.drain(..STRIPE);
                }
                audio
            }
            Self::Clear => piece.to_vec(),
        }
    }

    /// What waits no more, as it came: a last stripe that never filled is not one to open.
    pub(crate) fn rest(&mut self) -> Vec<u8> {
        match self {
            Self::Spotify { .. } => Vec::new(),
            Self::Deezer { carry, .. } => std::mem::take(carry),
            Self::Clear => Vec::new(),
        }
    }
}

/// One of Deezer's stripes, opened in its place. Each one is a chain of its own.
fn open_stripe(key: &[u8; 16], stripe: &mut [u8]) {
    let Ok(cipher) = Blowfish::new_from_slice(key) else { return };
    match cbc::Decryptor::<Blowfish>::inner_iv_init(cipher, &STRIPE_IV.into()).decrypt_padded::<NoPadding>(stripe) {
        Ok(_) => {}
        Err(error) => log::warn!("a stripe of Deezer's song did not open: {error}"),
    }
}

/// A profile id that can be one folder. Deezer's are numbers. Spotify's can also have `_`, `.` and `-`.
fn account_folder(service: Service, id: &str) -> bool {
    match service {
        Service::Deezer => service.valid_id(id),
        Service::Spotify | Service::AppleMusic | Service::Tidal | Service::Qobuz => {
            !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
        }
    }
}

/// The key that opens a song of Deezer, as deezer-downloader makes it of the song's number.
pub(crate) fn deezer_key(sng_id: &str) -> [u8; 16] {
    const MATERIAL: &[u8; 16] = b"g4el58wc0zvf9na1";
    let digest = Md5::digest(sng_id.as_bytes());
    let hex: Vec<u8> = digest.iter().flat_map(|byte| [byte >> 4, byte & 0xf]).map(|half| if half < 10 { b'0' + half } else { b'a' + half - 10 }).collect();
    core::array::from_fn(|i| hex[i] ^ hex[i + 16] ^ MATERIAL[i])
}

/// The body a song comes from: a stream to open while it arrives, or bytes already opened.
enum Body {
    Http(Response),
    Bytes(Vec<u8>),
}

/// Where a song comes from.
struct Source {
    answer: Body,
    /// How long the whole answer says that it is, when it says.
    expected: Option<u64>,
    /// The name the audio takes on the disk.
    file: &'static str,
    cipher: Cipher,
    details: Details,
    /// The words of the song, known before the body came.
    lyrics: Option<String>,
}

#[derive(PartialEq)]
struct Library {
    service: Service,
    root: PathBuf,
}

impl Library {
    fn dir(&self, id: &str) -> Option<PathBuf> {
        self.service.valid_id(id).then(|| self.root.join(id))
    }

    /// The audio that is here, and where it is. Its name is the one that was written of it, or one
    /// that this version knows; a file of another kind, like a locked one of an older version, is
    /// never taken for this one's.
    fn found(&self, id: &str) -> Option<(PathBuf, std::fs::Metadata)> {
        let dir = self.dir(id)?;
        let file = self.kept(id)?.file;
        // A named file that is missing is not some other format left beside it. An older download
        // that never wrote the name still answers to whichever of these is here.
        let names: Vec<&str> = if file.is_empty() { NAMES.to_vec() } else { vec![file.as_str()] };
        for name in names {
            if name.is_empty() {
                continue;
            }
            let path = dir.join(name);
            let Ok(file) = path.metadata() else { continue };
            if file.is_file() && file.len() > 0 {
                return Some((path, file));
            }
        }
        None
    }

    fn audio(&self, id: &str) -> Option<std::fs::Metadata> {
        self.found(id).map(|(_, file)| file)
    }

    fn kept(&self, id: &str) -> Option<Kept> {
        serde_json::from_slice(&std::fs::read(self.dir(id)?.join(METADATA)).ok()?).ok()
    }

    /// Whether it is here as it would be downloaded now.
    fn has(&self, id: &str, quality: Quality) -> bool {
        self.audio(id).is_some() && self.kept(id).is_some_and(|kept| kept.quality == Some(quality))
    }

    /// The last one first. A broken entry cannot point at a different directory for deletion.
    fn songs(&self) -> Vec<Track> {
        let folders = std::fs::read_dir(&self.root).into_iter().flatten().flatten();
        let mut songs: Vec<_> = folders.filter_map(|folder| {
            if !folder.file_type().ok()?.is_dir() {
                return None;
            }
            let dir = folder.path();
            let id = dir.file_name()?.to_str()?;
            let when = self.audio(id)?.modified().ok()?;
            let track = self.kept(id)?.track;
            if track.id != id || self.service.track_id(&track.uri)? != id {
                return None;
            }
            Some((when, track))
        }).collect();
        songs.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
        songs.into_iter().map(|(_, track)| track).collect()
    }
}

impl Engine {
    /// The player of the service is not needed for what is here. Deezer only lets accounts whose
    /// web session says so.
    pub fn can_download(&self) -> bool {
        self.signed_in() && match self.service() {
            Service::Spotify => true,
            Service::Deezer => self.deezer.can_download(),
            Service::AppleMusic => self.apple.can_download(),
            Service::Tidal | Service::Qobuz => true,
        }
    }

    fn download_library(&self) -> Option<Library> {
        self.store.read(|saved| {
            let service = saved.service;
            let account = saved.account(service);
            let id = account.profile.as_ref()?.id.as_str();
            if account.login.is_empty() || !account_folder(service, id) {
                return None;
            }
            let mut root = self.config.data_dir.join("downloads");
            root.push(format!("{}-{id}", service.folder()));
            Some(Library { service, root })
        })
    }

    pub fn is_downloaded(&self, id: &str) -> bool {
        self.download_library().and_then(|library| library.audio(id)).is_some()
    }

    pub fn downloaded(&self) -> Vec<Track> {
        let service = self.service();
        self.download_library()
            .filter(|library| library.service == service)
            .map(|library| library.songs())
            .unwrap_or_default()
    }

    /// Every change to the queue or to the list of completed downloads.
    pub fn downloading(&self) -> watch::Receiver<Vec<Arc<Track>>> {
        self.downloads.subscribe()
    }

    pub fn waiting(&self) -> Vec<Track> {
        self.downloads.borrow().iter().map(|song| (**song).clone()).collect()
    }

    /// How far a song on its way is, from 0 to 1. None when it is not downloading.
    pub fn download_progress(&self, uri: &str) -> Option<f32> {
        self.progress.lock().unwrap_or_else(|error| error.into_inner()).get(uri).copied()
    }

    /// Every change of how far a download is.
    pub fn progressed(&self) -> watch::Receiver<u64> {
        self.progressed.subscribe()
    }

    fn note_progress(&self, uri: &str, value: f32) {
        let value = value.clamp(0.0, 1.0);
        let mut map = self.progress.lock().unwrap_or_else(|error| error.into_inner());
        if map.get(uri).is_some_and(|old| (*old - value).abs() < 0.005) {
            return;
        }
        map.insert(uri.to_owned(), value);
        drop(map);
        self.progressed.send_modify(|tick| *tick = tick.wrapping_add(1));
    }

    fn forget_progress(&self, uri: &str) {
        let mut map = self.progress.lock().unwrap_or_else(|error| error.into_inner());
        if map.remove(uri).is_some() {
            drop(map);
            self.progressed.send_modify(|tick| *tick = tick.wrapping_add(1));
        }
    }

    /// The song itself, when the file that plays on its own is here.
    pub(crate) fn download_copy(&self, song: &Track) -> Option<Track> {
        let library = self.download_library()?;
        let id = library.service.track_id(&song.uri)?;
        library.found(id)?;
        Some(song.clone())
    }

    /// The file that a song plays from: one of the user's, or one that is here of the service.
    pub(crate) fn audio_path(&self, uri: &str) -> Option<PathBuf> {
        if crate::local::owns(uri) {
            return self.local_path(uri);
        }
        let library = self.download_library()?;
        let id = library.service.track_id(uri)?;
        library.found(id).map(|(path, _)| path)
    }

    async fn fetch(&self, service: Service, track: Arc<Track>, quality: Quality) -> Result<Source> {
        let (audio, lyrics) = tokio::join!(self.fetch_audio(service, track.clone(), quality), engine_lyrics(self, &track));
        let mut source = audio?;
        source.lyrics = lyrics;
        Ok(source)
    }

    async fn fetch_audio(&self, service: Service, track: Arc<Track>, quality: Quality) -> Result<Source> {
        let track_id = track.id.clone();
        match service {
            Service::Spotify => {
                let got = self.spotify.download(&track, quality).await?;
                let details = Details { track: got.track_number, disc: got.disc_number, year: got.year };
                match got.body {
                    crate::spotify::libre::EncryptedBody::Bytes(bytes) => {
                        let expected = Some(bytes.len() as u64);
                        Ok(Source {
                            answer: Body::Bytes(bytes),
                            expected,
                            file: "audio.m4a",
                            cipher: Cipher::Clear,
                            details,
                            lyrics: None,
                        })
                    }
                    crate::spotify::libre::EncryptedBody::Stream(answer) => Ok(Source {
                        answer: Body::Http(answer),
                        expected: None,
                        file: "audio.ogg",
                        cipher: Cipher::Spotify {
                            cipher: Ctr128BE::<Aes128>::new_from_slices(&got.key, &AUDIO_AESIV).map_err(|_| Error::Data("the key of the song does not open it".into()))?,
                            header: OGG_HEADER,
                        },
                        details,
                        lyrics: None,
                        }),
                }
            }
            Service::Deezer => {
                let (answer, bytes, encoding, details) = self.deezer.download(&track_id, quality).await?;
                Ok(Source {
                    answer: Body::Http(answer),
                    expected: Some(bytes),
                    file: if encoding == "FLAC" { "audio.flac" } else { "audio.mp3" },
                    cipher: Cipher::Deezer { key: deezer_key(&track_id), carry: Vec::new(), blocks: 0 },
                    details,
                    lyrics: None,
                })
            }
            Service::AppleMusic => self.apple_download_source(&track, quality).await,
            Service::Tidal => {
                let (bytes, ext, (track_number, disc_number, year)) = self.tidal_api().download(&track).await?;
                let expected = Some(bytes.len() as u64);
                Ok(Source {
                    answer: Body::Bytes(bytes),
                    expected,
                    file: if ext == "flac" { "audio.flac" } else { "audio.m4a" },
                    cipher: Cipher::Clear,
                    details: Details { track: track_number, disc: disc_number, year },
                    lyrics: None,
                })
            }
            Service::Qobuz => {
                let (answer, ext, (track_number, disc_number, year)) = self.qobuz_api().download(&track_id).await?;
                Ok(Source {
                    answer: Body::Http(answer),
                    expected: None,
                    file: if ext == "mp3" { "audio.mp3" } else { "audio.flac" },
                    cipher: Cipher::Clear,
                    details: Details { track: track_number, disc: disc_number, year },
                    lyrics: None,
                })
            }
        }
    }

    async fn apple_download_source(&self, track: &Track, quality: Quality) -> Result<Source> {
        #[cfg(target_os = "ios")]
        {
            let _ = quality;
            return self.youtube_apple_source(track).await;
        }

        #[cfg(target_os = "android")]
        {
            match self.apple.download_track(track, quality).await {
                Ok(got) => Ok(Source {
                    answer: Body::Http(got.answer),
                    expected: None,
                    file: got.file,
                    cipher: Cipher::Clear,
                    details: got.details,
                    lyrics: None,
                }),
                Err(error) => {
                    log::warn!("Apple native download failed for {}; falling back to YouTube Music audio: {error}", track.id);
                    self.youtube_apple_source(track).await
                }
            }
        }

        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            let got = self.apple.download_track(track, quality).await?;
            Ok(Source {
                answer: Body::Http(got.answer),
                expected: None,
                file: got.file,
                cipher: Cipher::Clear,
                details: got.details,
                lyrics: None,
            })
        }
    }

    #[cfg(any(target_os = "ios", target_os = "android"))]
    async fn youtube_apple_source(&self, track: &Track) -> Result<Source> {
        let bytes = self.youtube_music_audio(track).await.map_err(|error| {
            log::warn!("YouTube Music audio download failed for {}: {error}", track.id);
            Error::Data("Could not download this song from YouTube Music. Check your internet connection and try again.".into())
        })?;
        let expected = bytes.len() as u64;
        let details = self.apple.track_details(&track.id).await.unwrap_or(Details { track: 0, disc: 1, year: 0 });
        Ok(Source {
            answer: Body::Bytes(bytes),
            expected: Some(expected),
            file: "audio.m4a",
            cipher: Cipher::Clear,
            details,
            lyrics: None,
        })
    }

    /// Keeps playable songs from the chosen service, one at a time.
    pub async fn download(&self, tracks: Vec<Track>) -> Result<usize> {
        self.save_downloads(tracks).await
    }

    pub async fn save_downloads(&self, tracks: Vec<Track>) -> Result<usize> {
        let session = self.moves();
        let service = self.service();
        let mut seen = HashSet::new();
        let remote: Vec<_> = tracks.into_iter()
            .filter(|track| service.track_id(&track.uri) == Some(&track.id) && seen.insert(track.uri.clone()))
            .collect();
        if remote.is_empty() || session.has_changed().unwrap_or(true) {
            return Ok(0);
        }
        self.download_from(remote, |service, track, quality| self.fetch(service, track, quality)).await
    }

    fn enqueue(&self, library: &Library, tracks: Vec<Track>) -> Vec<Arc<Track>> {
        let mut own = Vec::new();
        self.downloads.send_if_modified(|wanted| {
            if self.download_library().as_ref() != Some(library) {
                return false;
            }
            let quality = self.quality_of(library.service);
            let mut seen: HashSet<_> = wanted.iter().map(|track| track.uri.clone()).collect();
            for track in tracks {
                if !track.playable || library.service.track_id(&track.uri) != Some(&track.id)
                    || !seen.insert(track.uri.clone()) || library.has(&track.id, quality)
                {
                    continue;
                }
                // Cancelling and immediately asking again makes a new job even for the same song.
                let track = Arc::new(track);
                self.note_progress(&track.uri, 0.0);
                wanted.push(track.clone());
                own.push(track);
            }
            !own.is_empty()
        });
        own
    }

    async fn download_from<F: Future<Output = Result<Source>>>(
        &self,
        tracks: Vec<Track>,
        source: impl Fn(Service, Arc<Track>, Quality) -> F,
    ) -> Result<usize> {
        let library = self.download_library().ok_or_else(|| Error::Auth("Sign in to see your library".into()))?;
        let own = self.enqueue(&library, tracks);
        let mut waiting = self.downloading();
        let (mut count, mut refused) = (0, None);
        let total_jobs = own.len();
        for at in 0..total_jobs {
            let track = own[at].clone();
            let same = |other: &Arc<Track>| Arc::ptr_eq(other, &track);
            let _turn = self.turn.lock().await;
            if !waiting.borrow().iter().any(same) {
                self.forget_progress(&track.uri);
                continue;
            }
            let dir = library.root.join(&track.id);
            let fetch = |quality: Quality| {
                let source = &source;
                let dir = dir.as_path();
                let track = track.clone();
                async move {
                    let got = source(library.service, track.clone(), quality).await?;
                    let kept = Kept { track: (*track).clone(), quality: Some(quality), file: got.file.to_owned() };
                    save(self, got.answer, got.expected, &kept, dir, got.cipher, got.details, got.lyrics).await?;
                    Ok::<&'static str, Error>(got.file)
                }
            };
            let transfer = async {
                let quality = self.quality_of(library.service);
                let mut attempt = fetch(quality).await;
                if matches!(&attempt, Err(Error::Network(_) | Error::Http { status: 403 | 500..=599, .. })) {
                    // A broken connection or an expired address gets one fresh request.
                    attempt = fetch(quality).await;
                }
                attempt
            };
            let mut result = tokio::select! {
                biased;
                _ = waiting.wait_for(|songs| !songs.iter().any(same)) => None,
                transfer = transfer => Some(transfer),
            };
            // Only the final rename is synchronous. Publish under the cancellation lock so
            // a cancelled download can never come back afterwards.
            self.downloads.send_if_modified(|wanted| {
                let Some(index) = wanted.iter().position(same) else {
                    result = None;
                    return false;
                };
                if self.download_library().as_ref() != Some(&library) {
                    result = None;
                } else if let Some(Ok(name)) = &result
                    && let Err(error) = publish(&dir, name)
                {
                    result = Some(Err(error));
                }
                wanted.remove(index);
                true
            });
            self.forget_progress(&track.uri);
            if !matches!(result, Some(Ok(_))) {
                let _ = tokio::fs::remove_file(dir.join(PART)).await;
                let _ = tokio::fs::remove_file(dir.join(META_PART)).await;
            }
            match result {
                Some(Ok(_)) => count += 1,
                Some(Err(error @ (Error::Data(_) | Error::Http { status: 403 | 404, .. }))) => refused = Some(error),
                Some(Err(error)) => {
                    self.downloads.send_modify(|wanted| {
                        let cancelled: HashSet<_> = own[at + 1..].iter().map(Arc::as_ptr).collect();
                        wanted.retain(|job| !cancelled.contains(&Arc::as_ptr(job)));
                    });
                    for job in &own[at + 1..] {
                        self.forget_progress(&job.uri);
                    }
                    return Err(error);
                }
                // Cancelled while it waited, or the service was changed meanwhile.
                None => {}
            }
        }
        match refused {
            Some(error) if count == 0 => Err(error),
            _ => Ok(count),
        }
    }

    /// Only the explicit "downloads" action may remove everything, and only for this library.
    pub fn remove_download(&self, address: &str) -> Result<()> {
        let service = self.service();
        let id = match address {
            "downloads" => None,
            uri => Some(service.track_id(uri).ok_or_else(|| Error::Data("Invalid download address".into()))?),
        };
        self.downloads.send_modify(|wanted| {
            wanted.retain(|track| {
                let keep = service.track_id(&track.uri).is_none() || id.is_some_and(|id| id != track.id);
                if !keep {
                    self.forget_progress(&track.uri);
                }
                keep
            });
        });
        let Some(library) = self.download_library().filter(|library| library.service == service) else { return Ok(()) };
        let songs = match id {
            Some(id) => vec![id.to_owned()],
            None => library.songs().into_iter().map(|track| track.id).collect(),
        };
        let gone = songs.iter().filter(|id| library.audio(id).is_some()).filter_map(|id| library.dir(id)).try_for_each(std::fs::remove_dir_all);
        self.downloads.send_modify(|_| {});
        Ok(gone?)
    }
}

/// The words of a song, as plain text. One that has none, or that cannot be asked for, says nothing.
async fn engine_lyrics(engine: &Engine, track: &Track) -> Option<String> {
    engine.lyrics(track).await.ok().map(|lyrics| lyrics.lines.iter().map(|line| line.words.as_str()).collect::<Vec<_>>().join("\n"))
}

async fn save(
    engine: &Engine,
    mut answer: Body,
    expected: Option<u64>,
    kept: &Kept,
    dir: &Path,
    mut cipher: Cipher,
    details: Details,
    lyrics: Option<String>,
) -> Result<()> {
    let (status, size) = match &answer {
        Body::Http(response) => (response.status(), response.content_length()),
        Body::Bytes(bytes) => (reqwest::StatusCode::OK, Some(bytes.len() as u64)),
    };
    if status != 200 || expected.zip(size).is_some_and(|(expected, size)| expected != size) {
        return Err(Error::Data("Incomplete download".into()));
    }
    if expected.is_some() {
        if let Body::Http(response) = &answer {
            let no_store = response.headers().get_all("cache-control").iter().filter_map(|v| v.to_str().ok())
                .flat_map(|value| value.split(',')).any(|part| part.trim().eq_ignore_ascii_case("no-store"));
            if no_store {
                return Err(Error::Data("Deezer has no download for this song.".into()));
            }
        }
    }
    let whole = expected.or(size);
    tokio::fs::create_dir_all(dir).await?;
    let mut file = tokio::fs::File::create(dir.join(PART)).await?;
    let mut read = 0;
    match &mut answer {
        Body::Http(response) => {
            while let Some(piece) = response.chunk().await? {
                read += piece.len() as u64;
                if whole.is_some_and(|size| read > size) {
                    return Err(Error::Data("Incomplete download".into()));
                }
                file.write_all(&cipher.take(&piece)).await?;
                if let Some(whole) = whole.filter(|size| *size > 0) {
                    engine.note_progress(&kept.track.uri, read as f32 / whole as f32);
                }
            }
        }
        Body::Bytes(bytes) => {
            let bytes = std::mem::take(bytes);
            read = bytes.len() as u64;
            if whole.is_some_and(|size| read > size) {
                return Err(Error::Data("Incomplete download".into()));
            }
            file.write_all(&cipher.take(&bytes)).await?;
        }
    }
    file.write_all(&cipher.rest()).await?;
    if read == 0 || whole.is_some_and(|whole| whole != read) {
        return Err(Error::Network("Incomplete download".into()));
    }
    file.sync_all().await?;
    drop(file);
    engine.note_progress(&kept.track.uri, 1.0);
    // The cover is asked for over the network. The song that was already here stays until this one
    // is published, so cancelling here does not take it.
    tag(engine, &dir.join(PART), kept, details, lyrics).await;
    tokio::fs::write(dir.join(META_PART), serde_json::to_vec(kept)?).await?;
    Ok(())
}

/// Puts the new audio and what is said of it in place, then removes a file of another format.
/// The previous song is still the one on disk until both renames have happened.
fn publish(dir: &Path, name: &str) -> Result<()> {
    std::fs::rename(dir.join(PART), dir.join(name))?;
    std::fs::rename(dir.join(META_PART), dir.join(METADATA))?;
    for other in NAMES {
        if other == name {
            continue;
        }
        match std::fs::remove_file(dir.join(other)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

/// The tags of the file: the song, and its cover and its lyrics where it has them. One that does not
/// take its tags is still the song that it was.
async fn tag(engine: &Engine, path: &Path, kept: &Kept, details: Details, lyrics: Option<String>) {
    let track = kept.track.clone();
    let cover = if cover_address(&track).is_empty() { None } else { engine.picture(&cover_address(&track)).await.ok() };
    let path = path.to_owned();
    let done = tokio::task::spawn_blocking(move || tags::write(&path, &track, details, cover, lyrics)).await;
    if let Err(error) = done.unwrap_or(Err(Error::Data("the tags were not written".into()))) {
        log::warn!("the tags of a download did not go in: {error}");
    }
}

/// The biggest picture that the service says where it is.
fn cover_address(track: &Track) -> String {
    track.cover_url.as_deref().unwrap_or_default().replace("500x500", "1000x1000")
}

/// Writing tags with lofty, the way zotify writes them with mutagen.
mod tags {
    use std::path::Path;

    use lofty::config::{ParseOptions, WriteOptions};
    use lofty::file::{BoundTaggedFile, FileType, TaggedFileExt};
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::{Accessor, ItemKey, Tag, TagType};

    use super::Details;
    use crate::models::Track;
    use crate::{Error, Result};

    pub(super) fn write(path: &Path, track: &Track, details: Details, cover: Option<Vec<u8>>, lyrics: Option<String>) -> Result<()> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
        // The properties of the file do not matter here, and the least of them can do without them.
        let mut bound = BoundTaggedFile::read_from(file, ParseOptions::new().read_properties(false))
            .map_err(|error| Error::Data(error.to_string()))?;
        // MP3 carries its tags in ID3; FLAC and Ogg Vorbis say it the same way.
        let kind = match bound.file_type() {
            FileType::Mpeg => TagType::Id3v2,
            FileType::Mp4 => TagType::Mp4Ilst,
            _ => TagType::VorbisComments,
        };
        if bound.tag_mut(kind).is_none() {
            bound.insert_tag(Tag::new(kind));
        }
        let Some(tag) = bound.tag_mut(kind) else { return Err(Error::Data("the file takes no tags".into())) };
        tag.set_title(track.name.clone());
        tag.set_artist(track.artist.clone());
        tag.set_album(track.album.clone());
        if details.track > 0 {
            tag.set_track(details.track);
        }
        if details.disc > 0 {
            tag.set_disk(details.disc);
        }
        if details.year > 0 {
            tag.insert_text(ItemKey::RecordingDate, details.year.to_string());
        }
        if let Some(lyrics) = lyrics.filter(|lyrics| !lyrics.is_empty()) {
            tag.insert_text(ItemKey::Lyrics, lyrics);
        }
        if let Some(bytes) = cover {
            let mime = match bytes.as_slice() {
                [0x89, b'P', b'N', b'G', ..] => MimeType::Png,
                _ => MimeType::Jpeg,
            };
            tag.push_picture(Picture::unchecked(bytes).mime_type(mime).pic_type(PictureType::CoverFront).build());
        }
        bound.save(WriteOptions::default()).map_err(|error| Error::Data(error.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::sync::Notify;

    use super::*;
    use crate::models::Profile;

    fn engine() -> Arc<Engine> {
        let data_dir = std::env::temp_dir().join(format!("surco-downloads-{:x}", fastrand::u64(..)));
        Engine::new(crate::Config { data_dir, language: "en".into() }).unwrap()
    }

    fn sign_in(engine: &Engine, id: &str) {
        let profile = Profile { id: id.into(), name: "Test".into(), avatar_url: None };
        engine.enter(Service::Deezer, "example".into(), profile).unwrap();
    }

    fn song(service: Service, id: &str) -> Track {
        Track { id: id.into(), uri: format!("{}:track:{id}", service.folder()), playable: true, ..Track::default() }
    }

    /// A local HTTP response. Neither a login nor a media server is involved.
    async fn response(headers: &str, bytes: &str) -> Response {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/test", server.local_addr().unwrap());
        let reply = async {
            let (mut socket, _) = server.accept().await.unwrap();
            assert!(socket.read(&mut [0; 4096]).await.unwrap() > 0);
            let data = format!("HTTP/1.1 {headers}\r\nConnection: close\r\n\r\n{bytes}");
            socket.write_all(data.as_bytes()).await.unwrap();
        };
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (_, response) = tokio::join!(reply, client.get(address).send());
        response.unwrap()
    }

    async fn source(headers: &str, bytes: &str, size: u64) -> Source {
        Source {
            answer: Body::Http(response(headers, bytes).await),
            expected: Some(size),
            file: "audio.mp3",
            cipher: Cipher::Deezer { key: deezer_key("42"), carry: Vec::new(), blocks: 0 },
            details: Details { track: 3, disc: 1, year: 2026 },
            lyrics: None,
        }
    }

    async fn complete(service: Service, _: Arc<Track>, _: Quality) -> Result<Source> {
        assert_eq!(service, Service::Deezer);
        Ok(source("200 OK\r\nContent-Length: 10", "0123456789", 10).await)
    }

    #[tokio::test]
    async fn an_imported_file_stays_in_local_library_and_never_enters_downloads() {
        let engine = engine();
        let dir = engine.config.data_dir.clone();
        let path = dir.join("user.wav");
        let bytes = crate::local::tests::tagged_wav(4000, "South Wind", "Sol", "Summer");
        std::fs::write(&path, &bytes).unwrap();
        engine.import_local(std::slice::from_ref(&path)).unwrap();
        let matched = Track {
            name: "South Wind".into(), artist: "Sol".into(), album: "Summer".into(), duration_ms: 4270,
            ..song(Service::Deezer, "123")
        };
        let local_uri = engine.local_tracks()[0].uri.clone();
        assert_eq!(engine.local_copy(&matched).map(|t| t.uri), Some(local_uri.clone()));
        assert!(engine.downloaded().is_empty());
        assert!(engine.audio_path(&matched.uri).is_none());
        assert!(matches!(engine.download(vec![matched]).await, Err(Error::Auth(_))));
        assert!(engine.downloaded().is_empty());
        drop(engine);

        let engine = Engine::new(crate::Config { data_dir: dir, language: "en".into() }).unwrap();
        assert!(engine.downloaded().is_empty());
        assert_eq!(engine.local_tracks().len(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_dir_all(engine.config.data_dir.clone()).unwrap();
    }

    #[tokio::test]
    async fn existing_downloads_stay_in_place_and_partial_or_locked_files_are_not_songs() {
        let engine = engine();
        engine.choose_service(Service::Spotify).unwrap();
        let song = |id: &str| song(Service::Spotify, id);
        assert!(engine.download_library().is_none());
        assert!(matches!(engine.download(vec![song("c"), song("d")]).await, Err(Error::Auth(_))));
        let profile = Profile { id: "ada".into(), name: "Test".into(), avatar_url: None };
        engine.enter(Service::Spotify, "cookies".into(), profile).unwrap();
        let library = engine.download_library().unwrap();
        for (id, file) in [("a", "audio.ogg"), ("b", "audio.bin"), ("c", "")] {
            let dir = library.dir(id).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            let kept = Kept { track: song(id), quality: Some(Quality::High), file: file.into() };
            std::fs::write(dir.join(METADATA), serde_json::to_vec(&kept).unwrap()).unwrap();
        }
        let root = library.root.clone();
        std::fs::write(root.join("a/audio.ogg"), "0123456789").unwrap();
        std::fs::write(root.join("b/audio.part"), "0123456789").unwrap();
        std::fs::write(root.join("c/audio.ogg"), "").unwrap();
        assert_eq!(engine.downloaded(), [song("a")]);
        assert!(engine.audio_path("spotify:track:a").is_some());
        assert!(engine.audio_path("spotify:track:b").is_none());
        assert!(library.dir("../a").is_none() && library.dir("").is_none());
        let other = Track { id: "1".into(), uri: "deezer:track:1".into(), playable: true, ..Track::default() };
        assert_eq!(engine.download(vec![song("a"), other]).await.unwrap(), 0);
        assert!(engine.waiting().is_empty());
        for address in ["spotify:track:../a", "deezer:track:1", "liked", "", "downloads:foo"] {
            assert!(engine.remove_download(address).is_err());
        }
        assert!(engine.is_downloaded("a"));
        engine.remove_download("downloads").unwrap();
        assert!(engine.downloaded().is_empty());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn a_mixed_list_keeps_one_playable_copy_and_never_crosses_services_or_deezer_accounts() {
        let engine = engine();
        let track = song(Service::Deezer, "42");
        assert!(matches!(engine.download(vec![track.clone()]).await, Err(Error::Auth(_))));
        sign_in(&engine, "123");
        let other = song(Service::Spotify, "42");
        let songs = vec![
            track.clone(), track.clone(), other.clone(), song(Service::Deezer, "-1"),
            Track { playable: false, ..song(Service::Deezer, "5") },
            Track { id: "../bad".into(), ..track.clone() },
        ];
        assert_eq!(engine.download_from(songs, complete).await.unwrap(), 1);
        assert_eq!(engine.downloaded(), std::slice::from_ref(&track));
        // It plays from its own file, which the player opens where it is.
        assert_eq!(engine.audio_path("deezer:track:42"), Some(engine.download_library().unwrap().dir("42").unwrap().join("audio.mp3")));
        assert!(engine.download_copy(&track).is_some() && engine.download_copy(&other).is_none());
        assert!(engine.audio_path("spotify:track:42").is_none());
        assert!(engine.waiting().is_empty());

        engine.choose_service(Service::Spotify).unwrap();
        assert!(engine.downloaded().is_empty());
        let spotify = |id: &str| Profile { id: id.into(), name: "Test".into(), avatar_url: None };
        engine.enter(Service::Spotify, "cookies".into(), spotify("ada")).unwrap();
        let dir = engine.download_library().unwrap().dir("42").unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("audio.ogg"), "spotify").unwrap();
        std::fs::write(dir.join(METADATA), serde_json::to_vec(&other).unwrap()).unwrap();
        assert!(engine.remove_download("deezer:track:42").is_err());
        assert_eq!(engine.downloaded(), std::slice::from_ref(&other));
        // Another account, and nobody, does not see or play what this one kept.
        engine.enter(Service::Spotify, "cookies".into(), spotify("bea")).unwrap();
        assert!(engine.downloaded().is_empty() && engine.audio_path("spotify:track:42").is_none());
        engine.sign_out().await.unwrap();
        assert!(engine.downloaded().is_empty());
        engine.enter(Service::Spotify, "cookies".into(), spotify("ada")).unwrap();
        assert_eq!(engine.downloaded(), std::slice::from_ref(&other));

        engine.choose_service(Service::Deezer).unwrap();
        engine.sign_out().await.unwrap();
        assert!(engine.downloaded().is_empty());
        sign_in(&engine, "456");
        assert!(!engine.is_downloaded("42"));
        engine.remove_download("downloads").unwrap();
        sign_in(&engine, "123");
        assert_eq!(engine.downloaded(), [track]);
        engine.remove_download("deezer:track:42").unwrap();
        assert!(engine.downloaded().is_empty());
        engine.choose_service(Service::Spotify).unwrap();
        assert_eq!(engine.downloaded(), [other]);
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn no_partial_response_or_forbidden_cache_is_published() {
        let engine = engine();
        sign_in(&engine, "1");
        for headers in ["206 Partial Content", "200 OK\r\nCache-Control: private, No-Store", "200 OK\r\nContent-Length: 3", "200 OK"] {
            let tracks = vec![song(Service::Deezer, "42")];
            let result = engine.download_from(tracks, |_, _, _| async {
                let size = if headers.contains("No-Store") { 3 } else { 10 };
                Ok(source(headers, "123", size).await)
            }).await;
            assert!(result.is_err());
            assert!(!engine.is_downloaded("42"));
            assert!(engine.waiting().is_empty());
            assert!(!engine.download_library().unwrap().dir("42").unwrap().join(PART).exists());
        }
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn a_cut_transfer_retries_once_and_an_unavailable_song_does_not_stop_the_playlist() {
        let engine = engine();
        sign_in(&engine, "1");
        let attempts = AtomicUsize::default();
        let tracks = vec![song(Service::Deezer, "1"), song(Service::Deezer, "2")];
        let count = engine.download_from(tracks, |service, track, quality| {
            let attempts = &attempts;
            async move {
                if track.id == "1" {
                    return Err(Error::Data("unavailable".into()));
                }
                if attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                    return Ok(source("200 OK", "cut", 10).await);
                }
                complete(service, track, quality).await
            }
        }).await.unwrap();
        assert_eq!((count, attempts.load(Ordering::Relaxed)), (1, 2));
        assert_eq!(engine.downloaded(), [song(Service::Deezer, "2")]);
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn another_quality_downloads_again_and_the_audio_of_two_is_never_mixed() {
        let engine = engine();
        sign_in(&engine, "1");
        let tracks = || vec![song(Service::Deezer, "42")];
        let asked = std::sync::Mutex::new(Vec::new());
        let download = |file: &'static str, bytes: &'static str| engine.download_from(tracks(), {
            let asked = &asked;
            move |_, _, quality| async move {
                asked.lock().unwrap().push(quality);
                Ok(Source {
                    answer: Body::Http(response("200 OK", bytes).await),
                    expected: Some(bytes.len() as u64),
                    file,
                    cipher: Cipher::Deezer { key: deezer_key("42"), carry: Vec::new(), blocks: 0 },
                    details: Details { track: 3, disc: 1, year: 2026 },
                    lyrics: None,
                })
            }
        });
        assert_eq!(download("audio.mp3", "first").await.unwrap(), 1);
        assert_eq!(download("audio.mp3", "again").await.unwrap(), 0);
        engine.set_quality(Quality::Lossless).unwrap();
        assert_eq!(download("audio.flac", "lossless").await.unwrap(), 1);
        assert_eq!(*asked.lock().unwrap(), [Quality::High, Quality::Lossless]);
        // The one that is here now is the one that plays.
        let dir = engine.download_library().unwrap().dir("42").unwrap();
        assert_eq!(engine.audio_path("deezer:track:42").unwrap().file_name().unwrap(), "audio.flac");
        assert!(!dir.join("audio.mp3").exists());
        assert_eq!(engine.downloaded(), tracks());

        // Each service has its own, which stays after a restart.
        engine.choose_service(Service::Spotify).unwrap();
        assert_eq!(engine.quality(), Quality::High);
        engine.set_quality(Quality::Standard).unwrap();
        let config = crate::Config { data_dir: engine.config.data_dir.clone(), language: "en".into() };
        let after = Engine::new(config).unwrap();
        assert_eq!((after.quality(), after.quality_of(Service::Deezer)), (Quality::Standard, Quality::Lossless));
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn leaving_while_the_cover_loads_keeps_the_song_and_a_new_format_replaces_the_old_file() {
        let engine = engine();
        sign_in(&engine, "1");
        let track = song(Service::Deezer, "42");
        let audio = |file: &'static str, bytes: &'static str| async move {
            Ok(Source {
                answer: Body::Http(response("200 OK", bytes).await),
                expected: Some(bytes.len() as u64),
                file,
                cipher: Cipher::Deezer { key: deezer_key("42"), carry: Vec::new(), blocks: 0 },
                details: Details { track: 1, disc: 1, year: 2020 },
                lyrics: None,
            })
        };
        assert_eq!(engine.download_from(vec![track.clone()], |_, _, _| audio("audio.mp3", "0123456789")).await.unwrap(), 1);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cover = format!("http://{}/cover.jpg", listener.local_addr().unwrap());
        let arrived = std::sync::Arc::new(Notify::new());
        let told = arrived.clone();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut [0; 2048]).await;
            told.notify_one();
            std::future::pending::<()>().await;
        });
        let mut again = track.clone();
        again.cover_url = Some(cover);
        engine.set_quality(Quality::Lossless).unwrap();
        let stalled = engine.download_from(vec![again], |_, _, _| audio("audio.flac", "abcdefghij"));
        let leave = async {
            arrived.notified().await;
            engine.choose_service(Service::Spotify).unwrap();
        };
        let (count, _) = tokio::time::timeout(Duration::from_secs(3), async { tokio::join!(stalled, leave) }).await.unwrap();
        assert_eq!(count.unwrap(), 0);
        engine.choose_service(Service::Deezer).unwrap();
        let path = engine.audio_path("deezer:track:42").unwrap();
        assert_eq!((path.file_name().unwrap(), std::fs::read(&path).unwrap().as_slice()), (std::ffi::OsStr::new("audio.mp3"), b"0123456789".as_slice()));
        let dir = engine.download_library().unwrap().dir("42").unwrap();
        assert!(!dir.join("audio.flac").exists() && !dir.join(PART).exists() && !dir.join(META_PART).exists());

        assert_eq!(engine.download_from(vec![track], |_, _, _| audio("audio.flac", "lossless!")).await.unwrap(), 1);
        assert_eq!(engine.audio_path("deezer:track:42").unwrap().file_name().unwrap(), "audio.flac");
        assert!(!dir.join("audio.mp3").exists());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn cancelling_a_stalled_job_does_not_cancel_its_replacement() {
        let engine = engine();
        sign_in(&engine, "1");
        let started = Notify::new();
        let tracks = vec![song(Service::Deezer, "42")];
        let stalled = engine.download_from(tracks.clone(), |_, _, _| async {
            started.notify_one();
            std::future::pending().await
        });
        let replace = async {
            started.notified().await;
            assert_eq!(engine.waiting(), tracks);
            engine.remove_download("deezer:track:42").unwrap();
            engine.download_from(tracks, complete).await
        };
        let (first, second) = tokio::time::timeout(Duration::from_secs(3), async { tokio::join!(stalled, replace) }).await.unwrap();
        assert_eq!((first.unwrap(), second.unwrap()), (0, 1));
        assert!(engine.is_downloaded("42") && engine.waiting().is_empty());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn changing_service_cancels_a_batch_even_if_the_server_is_stalled() {
        let engine = engine();
        sign_in(&engine, "1");
        let tracks = vec![song(Service::Deezer, "42"), song(Service::Deezer, "43")];
        let stalled = engine.download_from(tracks, |_, _, _| async {
            engine.choose_service(Service::Spotify).unwrap();
            std::future::pending().await
        });
        assert_eq!(tokio::time::timeout(Duration::from_secs(1), stalled).await.unwrap().unwrap(), 0);
        assert!(engine.waiting().is_empty());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[test]
    fn the_key_of_a_song_is_the_one_that_deezer_downloader_makes() {
        assert_eq!(deezer_key("1938461"), [97, 97, 48, 109, 99, 59, 119, 48, 61, 120, 125, 54, 109, 108, 52, 55]);
    }

    #[test]
    fn one_stripe_of_three_opens_and_the_rest_stays() {
        let plain: Vec<u8> = (0..STRIPE as u32).map(|i| ((i * 7 + 3) % 256) as u8).collect();
        let key = deezer_key("1938461");
        // The closed stripe, as the answer of Deezer's storage sends it. The first bytes are the
        // ones that a Blowfish of this key and this chain makes.
        let mut closed = plain.clone();
        {
            use cbc::cipher::{BlockModeEncrypt as _, block_padding::NoPadding};
            let cipher = Blowfish::new_from_slice(&key).unwrap();
            let whole = closed.len();
            cbc::Encryptor::<Blowfish>::inner_iv_init(cipher, &STRIPE_IV.into()).encrypt_padded::<NoPadding>(&mut closed, whole).unwrap();
        }
        // The first bytes are the ones that a Blowfish of this key and this chain makes.
        assert_eq!(&closed[..24], &[172, 74, 0, 4, 244, 10, 36, 232, 229, 128, 223, 140, 193, 37, 27, 237, 195, 73, 213, 70, 110, 157, 164, 54]);
        let stripe = closed.clone();
        open_stripe(&key, &mut closed);
        assert_eq!(closed, plain);

        // Three stripes as the file has them: the first is closed, the second and the third are not.
        let mut body = stripe.clone();
        body.extend(plain.iter().copied());
        body.extend(plain.iter().copied());
        let mut cipher = Cipher::Deezer { key, carry: Vec::new(), blocks: 0 };
        assert_eq!(cipher.take(&body[..STRIPE]), plain);
        assert_eq!(cipher.take(&body[STRIPE..2 * STRIPE]), plain);
        assert_eq!(cipher.take(&body[2 * STRIPE..]), plain);

        // A stripe that arrives in pieces opens only when it is whole.
        let mut cipher = Cipher::Deezer { key, carry: Vec::new(), blocks: 0 };
        let mut out = cipher.take(&body[..1000]);
        out.extend(cipher.take(&body[1000..2048]));
        out.extend(cipher.take(&body[2048..3096]));
        out.extend(cipher.take(&body[3096..4096]));
        out.extend(cipher.take(&body[4096..]));
        assert_eq!(out, [plain.as_slice(), plain.as_slice(), plain.as_slice()].concat());
        // What is left of a last unfinished stripe stays as it came.
        assert_eq!(cipher.take(&plain[..100]), Vec::<u8>::new());
        assert_eq!(cipher.rest(), plain[..100].to_vec());
    }

    #[test]
    fn the_keystream_is_the_one_librespot_uses() {
        // The keystream of the first bytes of a file, of a key made for this: what librespot opens,
        // and what it closes again, is the same twice.
        let key: [u8; 16] = core::array::from_fn(|i| i as u8);
        let mut audio: Vec<u8> = (0..48u8).collect();
        use aes::cipher::StreamCipher as _;
        Ctr128BE::<Aes128>::new_from_slices(&key, &AUDIO_AESIV).unwrap().apply_keystream(&mut audio);
        assert_eq!(audio, [190, 179, 94, 237, 1, 210, 17, 175, 57, 236, 103, 110, 117, 70, 165, 162, 216, 117, 65, 193, 107, 46, 255, 245, 38, 224, 127, 126, 232, 250, 92, 218, 104, 135, 45, 169, 68, 67, 201, 114, 222, 59, 15, 25, 215, 30, 38, 245]);

        // The audio of a body begins after Spotify's own page, and a piece that ends before it says so.
        let whole: Vec<u8> = (0..(OGG_HEADER + 48)).map(|i| (i % 256) as u8).collect();
        let mut closed = whole.clone();
        Ctr128BE::<Aes128>::new_from_slices(&key, &AUDIO_AESIV).unwrap().apply_keystream(&mut closed);
        let mut cipher = Cipher::Spotify { cipher: Ctr128BE::<Aes128>::new_from_slices(&key, &AUDIO_AESIV).unwrap(), header: OGG_HEADER };
        let mut out = cipher.take(&closed[..10]);
        out.extend(cipher.take(&closed[10..]));
        out.extend(cipher.take(&[]));
        assert_eq!(out, whole[OGG_HEADER as usize..].to_vec());
    }

    #[test]
    fn the_tags_go_into_the_file_and_come_back_out() {
        // The least of an Ogg Vorbis: one page, with the packet that says what it is.
        fn page(seq: u32, kind: u8, packet: &[u8]) -> Vec<u8> {
            let mut bytes = b"OggS".to_vec();
            bytes.extend([0, kind]);
            bytes.extend_from_slice(&0u64.to_le_bytes());
            bytes.extend_from_slice(&7u32.to_le_bytes());
            bytes.extend_from_slice(&seq.to_le_bytes());
            // A place for the checksum, which the end takes.
            bytes.extend_from_slice(&[0; 4]);
            bytes.push(1);
            bytes.push(packet.len() as u8);
            bytes.extend_from_slice(packet);
            // The checksum of an Ogg page, over all of it but its own place, in little ends.
            let mut table = [0u32; 256];
            for (at, place) in table.iter_mut().enumerate() {
                let mut value = (at as u32) << 24;
                for _ in 0..8 {
                    value = if value & 0x8000_0000 != 0 { (value << 1) ^ 0x04c1_1db7 } else { value << 1 };
                }
                *place = value;
            }
            // Header checksum field is at offset 22, kept zero while the rest of the page is summed.
            let at = 22;
            let mut crc = 0u32;
            for byte in &bytes {
                crc = (crc << 8) ^ table[((crc >> 24) as u8 ^ byte) as usize];
            }
            bytes[at..at + 4].copy_from_slice(&crc.to_le_bytes());
            bytes
        }

        let ident = {
            let mut packet = b"\x01vorbis".to_vec();
            packet.extend(0u32.to_le_bytes());
            packet.push(2);
            packet.extend(44_100u32.to_le_bytes());
            packet.extend([0; 12]);
            packet.push(0x66);
            packet.push(1);
            packet
        };
        // The comments, before anybody wrote any, and the least that says how the audio is.
        let comments = {
            let mut packet = b"\x03vorbis".to_vec();
            packet.extend(0u32.to_le_bytes());
            packet.extend(0u32.to_le_bytes());
            packet.push(1);
            packet
        };
        let setup = {
            let mut packet = b"\x05vorbis".to_vec();
            packet.push(1);
            packet
        };
        let file = std::env::temp_dir().join(format!("surco-tags-{:x}.ogg", fastrand::u64(..)));
        std::fs::write(&file, [page(0, 2, &ident), page(1, 0, &comments), page(2, 4, &setup)].concat()).unwrap();
        let track = Track {
            name: "South Wind".into(), artist: "Sol".into(), album: "Summer".into(),
            cover_url: None, ..Track::default()
        };
        let cover = vec![0xff, 0xd8, 0xff, 0xdb, 1, 2, 3];
        tags::write(&file, &track, Details { track: 3, disc: 2, year: 2026 }, Some(cover), Some("over the water\nthe wind".into())).unwrap();
        let read = lofty::read_from_path(&file).unwrap();
        use lofty::file::TaggedFileExt as _;
        let tag = read.primary_tag().unwrap();
        use lofty::tag::{Accessor as _, ItemKey};
        assert_eq!((tag.title().as_deref(), tag.artist().as_deref(), tag.album().as_deref()), (Some("South Wind"), Some("Sol"), Some("Summer")));
        assert_eq!(tag.track(), Some(3));
        assert_eq!(tag.disk(), Some(2));
        assert_eq!(tag.date().map(|date| date.year), Some(2026));
        assert_eq!(tag.get_string(ItemKey::Lyrics).map(|lyrics| lyrics.to_string()), Some("over the water\nthe wind".into()));
        assert_eq!(tag.pictures().len(), 1);
        std::fs::remove_file(&file).unwrap();
    }
}


