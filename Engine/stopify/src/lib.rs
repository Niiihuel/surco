//! Stopify's engine, the same on Android, iOS, Linux, macOS and Windows.
//!
//! It signs in, reads the catalog and the library, speaks Spotify Connect, keeps the queue and
//! downloads. It never decrypts audio: a [`player::AudioOutput`] of each platform gets the address
//! of the encrypted file and plays it with that system's own DRM module. On computers that is
//! [`chromium::Chromium`].
//!
//! Every method must be called inside a Tokio runtime.

mod catalog;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod chromium;
pub mod connect;
pub mod device;
pub mod downloads;
mod hashes;
mod library;
pub mod media;
pub mod models;
mod mp4;
mod parse;
pub mod player;
mod queue;
mod session;
mod store;
pub mod youtube;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use tokio::sync::watch;

use session::Session;

/// Spotify answers its web player, and nothing else, on these addresses.
const BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/155.0.0.0 Safari/537.36";
const APP_VERSION: &str = "1.3.6.121.g2b2ea800fe12";
/// What is told when Spotify refuses the saved login.
pub const LOGIN_ENDED: &str = "Spotify ended this login. Sign in again.";
/// The folder of the browser that signs in.
const SIGN_IN: &str = "sign-in";
const ORIGIN: &str = "https://open.spotify.com";
const QUERY_URL: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
/// How long what anybody sees stands for a login that was refused, before that login is tried again.
const REFUSED_MS: u64 = 10 * 60_000;
/// Hashes are looked up again in the player's code at most this often.
const REDISCOVER_EVERY: Duration = Duration::from_secs(600);

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// The session is missing, expired or refused: ask the user to sign in.
    Auth(String),
    /// The service says this song cannot be played. Repeating a load will give the same answer.
    Unavailable(String),
    /// Spotify answered with an error.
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
            Self::Auth(text) | Self::Unavailable(text) | Self::Network(text) | Self::Data(text) => f.write_str(text),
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
    /// The app's private folder: the state file and the downloads go in it.
    pub data_dir: PathBuf,
    /// The name other devices show in their Connect menu.
    pub device_name: String,
    /// Spotify's labels and shelves come in this language, such as `es`.
    pub language: String,
    /// IANA name, such as `America/Argentina/Buenos_Aires`: home greets by it.
    pub time_zone: String,
    /// Whether this app has an audio output. Without one it only controls the other devices, and
    /// they do not list it.
    pub plays: bool,
}

pub struct Engine {
    /// Itself, for what goes on without whoever asked for it.
    me: Weak<Self>,
    config: Config,
    http: reqwest::Client,
    store: store::Store,
    session: tokio::sync::Mutex<Option<Session>>,
    /// Spotify refused the saved login the last time it was asked.
    ended: watch::Sender<bool>,
    hashes: tokio::sync::RwLock<HashMap<&'static str, String>>,
    /// When the hashes were last looked up again; held while they are, so callers queue behind it.
    rediscovered: tokio::sync::Mutex<Option<Instant>>,
    lyrics: Mutex<HashMap<String, Arc<models::Lyrics>>>,
    canvases: Mutex<HashMap<String, Option<String>>>,
    connect: connect::State,
    /// Held while YouTube names this device, so callers queue behind it.
    visit: tokio::sync::Mutex<()>,
    streams: youtube::Streams,
    /// Reads audio and video.
    families: youtube::Families,
}

/// Checks certificates as the system does.
#[cfg(not(target_os = "android"))]
fn tls() -> Result<rustls::ClientConfig> {
    use rustls_platform_verifier::ConfigVerifierExt as _;
    rustls::ClientConfig::with_platform_verifier().map_err(|error| Error::Network(error.to_string()))
}

/// Checks certificates against the authorities of the system. Android's own check downloads the list of
/// all that an authority revoked, ten megabytes for Spotify's, before the first answer.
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
        let http = client().build()?;
        let families = youtube::Families::new(client)?;
        let store = store::Store::open(&config.data_dir)?;
        let session = store.read(|saved| saved.session.clone());
        Ok(Arc::new_cyclic(|me| Self {
            me: me.clone(),
            config,
            http,
            store,
            session: tokio::sync::Mutex::new(session),
            ended: watch::Sender::default(),
            hashes: tokio::sync::RwLock::new(hashes::DEFAULT.into_iter().map(|(name, hash)| (name, hash.to_owned())).collect()),
            rediscovered: tokio::sync::Mutex::new(None),
            lyrics: Mutex::default(),
            canvases: Mutex::default(),
            connect: connect::State::default(),
            visit: tokio::sync::Mutex::default(),
            streams: youtube::Streams::default(),
            families,
        }))
    }

    /// Signs in with the cookies of a browser session: a `Cookie` header, a `cookies.txt` export
    /// or the bare `sp_dc` value. Nothing changes when Spotify refuses them.
    pub async fn sign_in(&self, cookies: &str) -> Result<()> {
        let mut cookies = session::parse_cookies(cookies).ok_or_else(|| Error::Auth("no sp_dc cookie in that text".into()))?;
        let mut slot = self.session.lock().await;
        // The browser no longer has this login: a network that fails for a moment must not cost the user another.
        let mut attempt = 0;
        let fresh = loop {
            attempt += 1;
            match session::create(&self.http, &self.store, &mut cookies, false).await {
                Err(error) if attempt < 3 && !matches!(error, Error::Auth(_)) => log::warn!("signing in again: {error}"),
                result => break result?,
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        };
        self.disconnect();
        self.store.update(|saved| {
            saved.cookies = cookies;
            saved.session = Some(fresh.clone());
        })?;
        *slot = Some(fresh);
        self.ended.send_replace(false);
        drop(slot);
        // After a login that ended, somebody else may come in: what the other one had here goes.
        if let Some(before) = self.store.read(|saved| saved.profile.clone())
            && self.profile().await.is_ok_and(|now| now.id != before.id)
        {
            self.store.update(|saved| (saved.favorites, saved.history) = Default::default())?;
        }
        Ok(())
    }

    /// Takes the tokens a web view saw open.spotify.com use, for when Spotify refuses the direct way.
    pub async fn set_tokens(&self, access: &str, client: &str, expires_ms: u64) -> Result<()> {
        let session = Session { access: access.to_owned(), client: client.to_owned(), expires_ms, anonymous: false, retry_ms: expires_ms };
        let mut slot = self.session.lock().await;
        self.store.update(|saved| saved.session = Some(session.clone()))?;
        *slot = Some(session);
        self.ended.send_replace(false);
        Ok(())
    }

    pub fn signed_in(&self) -> bool {
        !*self.ended.borrow() && self.store.read(|saved| !saved.cookies.is_empty() || saved.session.as_ref().is_some_and(|session| !session.anonymous))
    }

    /// Whether Spotify refused the saved login: until somebody signs in, or Spotify takes it again, there is no account.
    pub fn login_ended(&self) -> watch::Receiver<bool> {
        self.ended.subscribe()
    }

    /// Forgets the account and everything of it but the downloads. What was kept without it stays.
    pub async fn sign_out(&self) -> Result<()> {
        self.disconnect();
        let mut slot = self.session.lock().await;
        self.store.update(|saved| *saved = store::Saved { device_id: std::mem::take(&mut saved.device_id), device: std::mem::take(&mut saved.device), secret: saved.secret.take(), ..Default::default() })?;
        *slot = None;
        self.ended.send_replace(false);
        // The browser that signed in, which may know other accounts of the user.
        match std::fs::remove_dir_all(self.config.data_dir.join(SIGN_IN)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// This app among the devices of the account.
    pub fn device_id(&self) -> String {
        self.store.read(|saved| saved.device_id.clone())
    }

    fn arc(&self) -> Arc<Self> {
        self.me.upgrade().expect("only Engine::new makes one")
    }

    /// The session in use, or a new one when there is none or it is about to end.
    async fn session(&self) -> Result<Session> {
        let me = self.arc();
        self.renewed(move |mut cookies| {
            let me = me.clone();
            async move { session::create(&me.http, &me.store, &mut cookies, true).await }
        })
        .await
    }

    /// Another song or a lost connection ends whoever asks, but never a renewal: Spotify may have changed the login already,
    /// and only its answer has the new one.
    async fn renewed<F: Future<Output = Result<Session>> + Send>(&self, issue: impl Fn(String) -> F + Send + Sync + 'static) -> Result<Session> {
        if let Some(current) = self.session.lock().await.as_ref().filter(|current| current.refresh_in(now_ms()) > 0) {
            return Ok(current.clone());
        }
        let me = self.arc();
        apart(async move { me.session_with(issue).await }).await
    }

    async fn session_with<F: Future<Output = Result<Session>>>(&self, issue: impl Fn(String) -> F) -> Result<Session> {
        // The timer, Connect, the queue and the catalog must never rotate the same cookie independently.
        let mut slot = self.session.lock().await;
        if let Some(current) = slot.as_ref().filter(|current| current.refresh_in(now_ms()) > 0) {
            return Ok(current.clone());
        }
        let cookies = || self.store.read(|saved| saved.cookies.clone());
        let saved = cookies();
        let signed = !saved.is_empty();
        // Tokens a web view gave have no cookies to renew them: only the app can bring new ones.
        if !signed && let Some(old) = slot.as_ref().filter(|old| !old.anonymous) {
            return if old.expires_ms > now_ms() { Ok(old.clone()) } else { Err(Error::Auth("the session ended; bring new tokens".into())) };
        }
        let ended = *self.ended.borrow();
        let mut fresh = issue(saved).await;
        // A failed early renewal leaves the current token usable up to its real expiry.
        let now = now_ms();
        if fresh.is_err()
            && let Some(current) = slot.as_mut().filter(|current| current.expires_ms > now)
        {
            current.retry_ms = now + 30_000;
            return Ok(current.clone());
        }
        // A single anonymous response or 401 can be temporary. Confirm with the latest cookies.
        if signed && !ended && matches!(fresh, Err(Error::Auth(_))) {
            tokio::time::sleep(Duration::from_secs(1)).await;
            fresh = issue(cookies()).await;
        }
        let refused = signed && fresh.as_ref().is_err_and(|error| ended || matches!(error, Error::Auth(_)));
        if !refused {
            let fresh = fresh?;
            self.store.keep(|saved| saved.session = Some(fresh.clone()));
            *slot = Some(fresh.clone());
            self.ended.send_if_modified(std::mem::take);
            return Ok(fresh);
        }
        self.ended.send_if_modified(|ended| !std::mem::replace(ended, true));
        // What Spotify shows to anybody. The login stays saved, and is tried again after a while: if it was good, the user has
        // nothing to do.
        let mut nobody = issue(String::new()).await?;
        nobody.expires_ms = nobody.expires_ms.min(now_ms() + REFUSED_MS);
        *slot = Some(nobody.clone());
        Ok(nobody)
    }

    /// Ends `refused`, unless someone already replaced it.
    async fn expire(&self, refused: &Session) {
        if let Some(current) = self.session.lock().await.as_mut().filter(|current| current.access == refused.access) {
            current.expires_ms = 0;
        }
    }

    fn sign(&self, request: RequestBuilder, session: &Session) -> RequestBuilder {
        request
            .bearer_auth(&session.access)
            .header("client-token", &session.client)
            .header("app-platform", "WebPlayer")
            .header("spotify-app-version", APP_VERSION)
            .header("Accept-Language", &self.config.language)
            .header("User-Agent", BROWSER)
            .header("Origin", ORIGIN)
            .header("Referer", "https://open.spotify.com/")
    }

    /// Sends a request as the web player does. A refused session is replaced once.
    async fn send(&self, build: impl Fn(&reqwest::Client) -> RequestBuilder) -> Result<Response> {
        let mut again = true;
        loop {
            let session = self.session().await?;
            let response = self.sign(build(&self.http), &session).send().await?;
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED && again {
                self.expire(&session).await;
                again = false;
                continue;
            }
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                return Err(Error::Http { status: status.as_u16(), body: body.chars().take(300).collect() });
            }
            return Ok(response);
        }
    }

    /// One GraphQL operation. When Spotify no longer knows it by its hash, the hashes are looked
    /// up again and it is sent once more.
    async fn query(&self, operation: &'static str, variables: Value) -> Result<Value> {
        let mut again = true;
        loop {
            let hash = self.hashes.read().await[operation].clone();
            let body = json!({ "operationName": operation, "variables": variables,
                "extensions": { "persistedQuery": { "version": 1, "sha256Hash": hash } } });
            let text = match self.send(|http| http.post(QUERY_URL).header("Accept", "application/json").json(&body)).await {
                Ok(response) => response.text().await?,
                Err(Error::Http { status, body }) if again && (status == 412 || stale_hash(&body)) => {
                    again = false;
                    self.rediscover().await?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            if stale_hash(&text) && again {
                again = false;
                self.rediscover().await?;
                continue;
            }
            let value: Value = serde_json::from_str(&text)?;
            if value["data"].is_null() {
                let reason = value["errors"][0]["message"].as_str().unwrap_or("no data");
                return Err(Error::Data(format!("{operation}: {reason}")));
            }
            return Ok(value);
        }
    }

    /// A change to the account. A GraphQL error next to the data means it was not made.
    async fn mutate(&self, operation: &'static str, variables: Value) -> Result<()> {
        let value = self.query(operation, variables).await?;
        match value["errors"][0]["message"].as_str() {
            Some(reason) => Err(Error::Data(format!("{operation}: {reason}"))),
            None => Ok(()),
        }
    }

    /// Looks the operations' hashes up again in the web player's own code. Callers queue behind
    /// the one doing it, and it runs at most once per interval.
    async fn rediscover(&self) -> Result<()> {
        let mut last = self.rediscovered.lock().await;
        if last.is_some_and(|at| at.elapsed() < REDISCOVER_EVERY) {
            return Ok(());
        }
        let page = self.page("https://open.spotify.com/").await?;
        let main = self.page(&hashes::build(&page).ok_or_else(|| Error::Data("Spotify's web player not found".into()))?).await?;
        let mut code = vec![main];
        for url in hashes::chunks(&code[0]) {
            // A chunk that cannot be read leaves its operations as they were.
            if let Ok(text) = self.page(&url).await {
                code.push(text);
            }
        }
        let mut map = self.hashes.write().await;
        for (operation, _) in hashes::DEFAULT {
            if let Some(hash) = code.iter().find_map(|text| hashes::find(text, operation)) {
                map.insert(operation, hash);
            }
        }
        *last = Some(Instant::now());
        Ok(())
    }

    /// For what the app reads by itself.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// The bytes of a cover or an avatar.
    pub async fn picture(&self, url: &str) -> Result<Vec<u8>> {
        self.bytes(url, 8 << 20).await
    }

    /// The file of a video at an address that [`Engine::canvas`] gave.
    pub async fn video(&self, url: &str) -> Result<Vec<u8>> {
        if !url.starts_with("https://") {
            return Err(Error::Data("the video's address is not safe".into()));
        }
        self.bytes(url, 32 << 20).await
    }

    async fn bytes(&self, url: &str, most: usize) -> Result<Vec<u8>> {
        let mut answer = self.http.get(url).send().await?.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = answer.chunk().await? {
            if bytes.len() + chunk.len() > most {
                return Err(Error::Data("it is too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    async fn page(&self, url: &str) -> Result<String> {
        Ok(self.http.get(url).header("User-Agent", BROWSER).send().await?.error_for_status()?.text().await?)
    }
}

/// Goes on to its end, even if whoever waits for it leaves.
async fn apart<T: Send + 'static>(work: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
    tokio::spawn(work).await.unwrap_or_else(|error| Err(Error::Network(error.to_string())))
}

fn stale_hash(text: &str) -> bool {
    ["Invalid query hash", "PersistedQueryNotFound", "GRAPHQL_UNKNOWN_OPERATION_NAME"].iter().any(|sign| text.contains(sign))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

/// 32 hex digits, for the ids Spotify wants on each command.
fn random_id() -> String {
    format!("{:032x}", fastrand::u128(..))
}
