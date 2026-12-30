//! The engine of the music, the same on Android, iOS, Linux and macOS.
//!
//! It signs in to Deezer, Spotify, Apple Music, Tidal or Qobuz, reads the catalog and the library, and keeps the queue.
//! Downloads ([`downloads`]) and local files play on the engine's own audio output without a browser. On desktop, Deezer,
//! Spotify and Apple Music also play natively through a playback cache ([`play_cache`]), and Tidal and Qobuz through native
//! HTTP/DASH streams; a browser is only asked to play where native playback is not available, and to sign in.
//!
//! Every method must be called inside a Tokio runtime.

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod chromium;
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod cdm_progress;
pub mod deck;
mod apple;
mod deezer;
mod downloads;
mod film;
pub mod local;
pub mod local_audio;
pub mod models;
mod mp4;
mod parse;
mod patience;
mod play_cache;
pub mod player;
mod qobuz;
mod queue;
mod service;
mod service_multi;
mod spotify;
mod store;
mod tidal;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

pub use service::{Quality, Service, Site};

/// The services' sites are asked as a browser of a computer does.
const BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/155.0.0.0 Safari/537.36";
/// The folder of the browser that signs in.
const SIGN_IN: &str = "sign-in";

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// The session is missing, expired or refused: ask the user to sign in.
    Auth(String),
    /// Whoever was asked answered with an error.
    Http { status: u16, body: String },
    /// No answer.
    Network(String),
    /// The answer is not what this version understands.
    Data(String),
    /// The disk.
    Io(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auth(text) | Self::Network(text) | Self::Data(text) => f.write_str(text),
            Self::Http { status, body } => write!(f, "HTTP {status}: {body}"),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        // Addresses can carry a token.
        let error = error.without_url();
        match error.status() {
            Some(status) => Self::Http { status: status.as_u16(), body: String::new() },
            None if error.is_decode() => Self::Data(error.to_string()),
            None => Self::Network(error.to_string()),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Data(error.to_string())
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct Config {
    /// The app's private folder.
    pub data_dir: PathBuf,
    /// Labels and shelves come in this language, such as `es`.
    pub language: String,
}

/// What both services use.
pub struct Shared {
    config: Config,
    http: reqwest::Client,
    patience: patience::Patience,
    store: store::Store,
    moves: watch::Sender<()>,
    known: watch::Sender<()>,
    /// An account or service change cancels the queue along with the browser session.
    downloads: watch::Sender<Vec<Arc<models::Track>>>,
    /// PKCE verifier for an in-app Tidal web login, held until the redirect arrives.
    tidal_verifier: Mutex<Option<String>>,
    /// How far each song on its way is, from 0 to 1.
    progress: Mutex<HashMap<String, f32>>,
    /// Bumps when a download's share of its file changes.
    progressed: watch::Sender<u64>,
}

pub struct Engine {
    shared: Arc<Shared>,
    deezer: deezer::Deezer,
    apple: apple::AppleMusic,
    spotify: Arc<spotify::Spotify>,
    lyrics: Mutex<HashMap<String, Arc<models::Lyrics>>>,
    /// The name YouTube gives this device. Held while it does, so callers queue behind it.
    visitor: tokio::sync::Mutex<String>,
    /// Reads the videos.
    families: film::Families,
    /// Serializes changes to user-imported files without blocking playback or account reads.
    local_files: local::Files,
    /// Only one song writes to disk at a time.
    turn: tokio::sync::Mutex<()>,
    tidal: tidal::Tidal,
    qobuz: qobuz::Qobuz,
}

impl std::ops::Deref for Engine {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

/// Checks certificates against the authorities of the system. Android's own check downloads the list of
/// all that an authority revoked, which can be ten megabytes, before the first answer.
#[cfg(target_os = "android")]
fn tls() -> Result<rustls::ClientConfig> {
    use rustls::pki_types::{CertificateDer, pem::PemObject as _};
    let mut roots = rustls::RootCertStore::empty();
    // Updated apart from the system since Android 14.
    for folder in ["/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts"] {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        roots.add_parsable_certificates(files.filter_map(|file| CertificateDer::from_pem_file(file.path()).ok()));
        if !roots.is_empty() {
            break;
        }
    }
    if roots.is_empty() {
        return Err(Error::Network("this phone has no certificate authorities".into()));
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions();
    Ok(builder.map_err(|error| Error::Network(error.to_string()))?.with_root_certificates(roots).with_no_client_auth())
}

impl Engine {
    /// Reads the saved state. Nothing is sent until the first request.
    pub fn new(config: Config) -> Result<Arc<Self>> {
        let client = || reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(20));
        #[cfg(target_os = "android")]
        let client = {
            let tls = tls()?;
            move || client().tls_backend_preconfigured(tls.clone())
        };
        let shared = Arc::new(Shared {
            http: client().build()?,
            patience: patience::Patience::default(),
            store: store::Store::open(&config.data_dir)?,
            moves: watch::Sender::default(),
            known: watch::Sender::default(),
            downloads: watch::Sender::default(),
            progress: Mutex::default(),
            progressed: watch::Sender::default(),
            tidal_verifier: Mutex::default(),
            config,
        });
        let tidal_http = client().build()?;
        let qobuz_http = client().build()?;
        Ok(Arc::new(Self {
            // Neither a licence nor a signed download request should follow a redirect.
            deezer: deezer::Deezer::new(shared.clone(), client().redirect(reqwest::redirect::Policy::none()).build()?),
            apple: apple::AppleMusic::new(shared.clone()),
            spotify: spotify::Spotify::new(shared.clone()),
            families: film::Families::new(client)?,
            lyrics: Mutex::default(),
            visitor: tokio::sync::Mutex::default(),
            local_files: local::Files::new(&shared.config.data_dir),
            turn: tokio::sync::Mutex::default(),
            tidal: tidal::Tidal::new(tidal_http),
            qobuz: qobuz::Qobuz::new(qobuz_http),
            shared,
        }))
    }

    /// For what the app reads by itself.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// The bytes of a cover or an avatar.
    pub async fn picture(&self, url: &str) -> Result<Vec<u8>> {
        if local::is_cover(url) {
            return self.local_cover(url);
        }
        let mut answer = self.http.get(url).send().await?.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = answer.chunk().await? {
            if bytes.len() + chunk.len() > 8 << 20 {
                return Err(Error::Data("it is too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}
