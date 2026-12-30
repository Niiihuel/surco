//! Spotify, asked as its web player asks: the catalog for anybody, and the library of whoever signed in.
//!
//! Native audio comes in two ways: Widevine AAC through the CDM (the system's module on desktop, no `.wvd`
//! needed, also used for progressive native playback), or [`Spotify::download`] through [`libre`](self::libre)
//! with the account's librespot session and its AES key (pure Rust on every platform). The web player's
//! browser page in [`crate::deck`] remains only as a remote fallback where native playback is unavailable.

mod catalog;
mod hashes;
mod library;
pub(crate) mod libre;
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) mod native_cdm;
pub(crate) mod mp4;
pub(crate) mod widevine;
mod oauth;
mod parse;
mod session;

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::parse::{list, text};
use crate::service::{Quality, Service};
use crate::{BROWSER, Error, Result, Shared, now_ms};
use session::Session;

/// What goes into [`PAGE`], and plays there.
pub const SCRIPT: &str = include_str!("../spotify.js");
/// A page of the site without anything of its own in it: what is asked from there is answered as to the web player.
pub const PAGE: &str = "https://open.spotify.com/robots.txt";

const SCHEME: &str = "spotify:";
const ORIGIN: &str = "https://open.spotify.com";
const QUERY: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
const SPCLIENT: &str = "https://spclient.wg.spotify.com";
/// Where the audio is asked for, and what opens it.
const AUDIO: &str = "https://gae2-spclient.spotify.com";
/// The web player that this passes for.
const APP_VERSION: &str = "1.3.6.121.g2b2ea800fe12";
/// The least there is between two times that the hashes are looked up.
const REDISCOVER_EVERY: Duration = Duration::from_secs(10 * 60);
/// How long whoever has a login that Spotify refused is a guest, before it is tried again.
const REFUSED_MS: u64 = 10 * 60 * 1000;
/// What Spotify calls 256 kbit/s, the most that its web player gives and only for Premium, and 128: for Widevine, and for an
/// iPhone's FairPlay.
const FORMATS: [[u64; 2]; 2] = [[11, 10], [15, 14]];

pub struct Spotify {
    /// Itself, for what goes on without whoever asked for it.
    me: Weak<Self>,
    shared: Arc<Shared>,
    /// Held while it is renewed, so callers queue behind it.
    session: tokio::sync::Mutex<Option<Session>>,
    /// Spotify refused the saved login the last time it was asked.
    ended: watch::Sender<bool>,
    hashes: tokio::sync::RwLock<HashMap<&'static str, String>>,
    /// When the hashes were last looked up again; held while they are, so callers queue behind it.
    rediscovered: tokio::sync::Mutex<Option<Instant>>,
    /// Whether an account is Premium, by the session that it was asked with.
    premium: tokio::sync::Mutex<(String, bool)>,
    /// librespot's session of the downloads, made of the access token that the web player has.
    librespot: tokio::sync::Mutex<Option<libre::Libre>>,
    /// Spreads back-to-back librespot track pulls so albums are not machine-gun key+CDN bursts.
    libre_pace: tokio::sync::Mutex<std::time::Instant>,
    /// Once Spotify refuses Ogg audio keys in a session, later downloads go straight to Widevine AAC where it works.
    ogg_keys_refused: std::sync::atomic::AtomicBool,
}

impl std::ops::Deref for Spotify {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

impl Spotify {
    pub fn new(shared: Arc<Shared>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            shared,
            session: tokio::sync::Mutex::default(),
            ended: watch::Sender::default(),
            hashes: tokio::sync::RwLock::new(hashes::DEFAULT.into_iter().map(|(name, hash)| (name, hash.to_owned())).collect()),
            rediscovered: tokio::sync::Mutex::default(),
            premium: tokio::sync::Mutex::default(),
            librespot: tokio::sync::Mutex::default(),
            libre_pace: tokio::sync::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(30)),
            ogg_keys_refused: std::sync::atomic::AtomicBool::new(false),
        })
    }

    fn login(&self) -> String {
        self.account(Service::Spotify, |account| account.login.clone())
    }

    /// Whether Spotify takes the login, as far as is known.
    pub fn signed_in(&self) -> bool {
        !*self.ended.borrow() && !self.login().is_empty()
    }

    /// With the cookies of Spotify's site: `sp_dc`, and those of its device if they are there.
    pub async fn sign_in(&self, cookies: &str) -> Result<()> {
        let mut cookies = session::login(cookies).ok_or_else(|| Error::Auth("no sp_dc cookie in that text".into()))?;
        // The browser no longer has this login: a network that fails for a moment must not cost the user another.
        let mut attempt = 0;
        let before = loop {
            attempt += 1;
            let mut slot = self.session.lock().await;
            match session::create(self, &mut cookies, false).await {
                Ok(fresh) => break slot.replace(fresh),
                Err(error) if attempt == 3 || matches!(error, Error::Auth(_)) => return Err(error),
                Err(error) => log::warn!("signing in to Spotify again: {error}"),
            }
            drop(slot);
            tokio::time::sleep(Duration::from_secs(1)).await;
        };
        match self.who().await {
            Ok(profile) => self.shared.enter(Service::Spotify, cookies, profile)?,
            Err(error) => {
                *self.session.lock().await = before;
                return Err(error);
            }
        }
        self.ogg_keys_refused.store(false, std::sync::atomic::Ordering::Relaxed);
        self.ended.send_replace(false);
        Ok(())
    }

    pub async fn sign_out(&self) -> Result<()> {
        let mut slot = self.session.lock().await;
        *slot = None;
        *self.librespot.lock().await = None;
        libre::clear_saved_credentials(&self.config.data_dir);
        self.ogg_keys_refused.store(false, std::sync::atomic::Ordering::Relaxed);
        self.ended.send_replace(false);
        self.leave(Service::Spotify)
    }

    /// The session in use, or a new one when there is none or it is about to end.
    async fn session(&self) -> Result<Session> {
        let me = self.me.upgrade().expect("only Spotify::new makes one");
        self.renewed(move |mut cookies| {
            let me = me.clone();
            async move { session::create(&me, &mut cookies, true).await }
        })
        .await
    }

    /// Another song or a lost connection ends whoever asks, but never a renewal: Spotify may have changed the login already,
    /// and only its answer has the new one.
    async fn renewed<F: Future<Output = Result<Session>> + Send>(&self, issue: impl Fn(String) -> F + Send + Sync + 'static) -> Result<Session> {
        if let Some(current) = self.session.lock().await.as_ref().filter(|current| current.refresh_in(now_ms()) > 0) {
            return Ok(current.clone());
        }
        let me = self.me.upgrade().expect("only Spotify::new makes one");
        let renewal = tokio::spawn(async move { me.session_with(issue).await });
        renewal.await.unwrap_or_else(|error| Err(Error::Network(error.to_string())))
    }

    async fn session_with<F: Future<Output = Result<Session>>>(&self, issue: impl Fn(String) -> F) -> Result<Session> {
        let mut slot = self.session.lock().await;
        if let Some(current) = slot.as_ref().filter(|current| current.refresh_in(now_ms()) > 0) {
            return Ok(current.clone());
        }
        let login = self.login();
        let signed = !login.is_empty();
        let ended = *self.ended.borrow();
        let mut fresh = issue(login).await;
        // A failed early renewal leaves the current token usable up to its real expiry.
        let now = now_ms();
        if fresh.is_err()
            && let Some(current) = slot.as_mut().filter(|current| current.expires_ms > now)
        {
            current.retry_ms = now + 30_000;
            return Ok(current.clone());
        }
        // One refusal can be temporary: it is confirmed with the latest cookies.
        if signed && !ended && matches!(fresh, Err(Error::Auth(_))) {
            tokio::time::sleep(Duration::from_secs(1)).await;
            fresh = issue(self.login()).await;
        }
        let refused = signed && matches!(fresh, Err(Error::Auth(_)));
        if !refused {
            let fresh = fresh?;
            *slot = Some(fresh.clone());
            if self.ended.send_if_modified(std::mem::take) {
                self.moved();
            }
            return Ok(fresh);
        }
        if self.ended.send_if_modified(|ended| !std::mem::replace(ended, true)) {
            log::warn!("Spotify refused the login");
            self.moved();
        }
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

    /// Sends a request as the web player does. A refused session is replaced once.
    async fn send(&self, build: impl Fn(&reqwest::Client) -> RequestBuilder) -> Result<Response> {
        let mut again = true;
        loop {
            let session = self.session().await?;
            let request = session.headers().into_iter().fold(build(&self.http), |request, (name, value)| request.header(name, value));
            let request = request
                .header("Accept-Language", &self.config.language)
                .header("User-Agent", BROWSER)
                .header("Origin", ORIGIN)
                .header("Referer", format!("{ORIGIN}/"));
            let response = self.patience.send(request).await?;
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

    async fn read(&self, url: &str) -> Result<String> {
        Ok(self.send(|http| http.get(url).header("Accept", "application/json")).await?.text().await?)
    }

    /// One GraphQL operation. When Spotify no longer knows it by its hash, the hashes are looked
    /// up again and it is sent once more.
    async fn query(&self, operation: &'static str, variables: Value) -> Result<Value> {
        let mut again = true;
        loop {
            let hash = self.hashes.read().await[operation].clone();
            let body = json!({ "operationName": operation, "variables": variables,
                "extensions": { "persistedQuery": { "version": 1, "sha256Hash": hash } } });
            let answer = match self.send(|http| http.post(QUERY).header("Accept", "application/json").json(&body)).await {
                Err(Error::Http { status, body }) if status == 412 || hashes::stale(&body) => Err(Error::Http { status, body }),
                Err(error) => return Err(error),
                Ok(response) => Ok(response.text().await?),
            };
            if again && answer.as_ref().map_or(true, |text| hashes::stale(text)) {
                again = false;
                self.rediscover().await?;
                continue;
            }
            let value: Value = serde_json::from_str(&answer?)?;
            if value["data"].is_null() {
                let reason = value["errors"][0]["message"].as_str().unwrap_or("no data");
                return Err(Error::Data(format!("{operation}: {reason}")));
            }
            return Ok(value);
        }
    }

    /// A change to the account. A GraphQL error next to the data means it was not made.
    async fn mutate(&self, operation: &'static str, variables: Value) -> Result<()> {
        self.signed()?;
        let value = self.query(operation, variables).await?;
        match value["errors"][0]["message"].as_str() {
            Some(reason) => Err(Error::Data(format!("{operation}: {reason}"))),
            None => Ok(()),
        }
    }

    /// What is only of an account says so before it asks anything.
    fn signed(&self) -> Result<()> {
        if self.signed_in() { Ok(()) } else { Err(Error::Auth("Sign in to see your library".into())) }
    }

    /// Looks the operations' hashes up again in the web player's own code. Callers queue behind
    /// the one doing it, and it runs at most once per interval.
    async fn rediscover(&self) -> Result<()> {
        let mut last = self.rediscovered.lock().await;
        if last.is_some_and(|at| at.elapsed() < REDISCOVER_EVERY) {
            return Ok(());
        }
        let read = async |url: &str| -> Result<String> {
            Ok(self.http.get(url).header("User-Agent", BROWSER).send().await?.error_for_status()?.text().await?)
        };
        let page = read(&format!("{ORIGIN}/")).await?;
        let main = read(&hashes::build(&page).ok_or_else(|| Error::Data("Spotify's web player not found".into()))?).await?;
        let mut code = vec![main];
        for url in hashes::chunks(&code[0]) {
            // A chunk that cannot be read leaves its operations as they were.
            if let Ok(text) = read(&url).await {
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

    /// Whether the account can hear the best quality. When it is not known, it is the one for everybody.
    async fn premium(&self) -> bool {
        let Ok(Session { access, .. }) = self.session().await else { return false };
        let mut known = self.premium.lock().await;
        if known.0 != access {
            match self.read(&format!("{SPCLIENT}/melody/v1/product_state")).await.and_then(|text| Ok(serde_json::from_str::<Value>(&text)?)) {
                Ok(state) => *known = (access, state["product"] == "premium"),
                Err(error) => {
                    log::warn!("the kind of Spotify account: {error}");
                    return false;
                }
            }
        }
        known.1
    }

    /// Where the audio of a song is, and what the browser asks for the licence that opens it with.
    pub async fn source(&self, song: &str, most: Quality) -> Result<Value> {
        if !self.signed_in() {
            return Err(Error::Auth("Sign in to Spotify to play its songs".into()));
        }
        let apple = cfg!(target_os = "ios");
        let uri = format!("{SCHEME}track:{song}");
        let url = format!("{SPCLIENT}/track-playback/v1/media/{uri}?manifestFileFormat=file_ids_mp4&manifestFileFormat=file_ids_mp4_cbcs");
        let (media, premium) = tokio::join!(self.read(&url), self.premium());
        let media: Value = serde_json::from_str(&media?)?;
        let (format, file) = file(&media["media"], &uri, apple, premium && most > Quality::Standard).ok_or_else(|| Error::Data("Spotify has no audio of this song here".into()))?;
        let url = format!("{AUDIO}/storage-resolve/v2/files/audio/interactive/{format}/{file}?version=10000000&product=9&platform=39&alt=json");
        let places: Value = serde_json::from_str(&self.read(&url).await?)?;
        let place = list(&places["cdnurl"]).iter().filter_map(text).find(|url| url.starts_with("https://"));
        let place = place.ok_or_else(|| Error::Data("Spotify gave no address for this audio".into()))?;
        let license = if apple { "fairplay-license/v1/audio/license?assetId=hex" } else { "widevine-license/v1/audio/license" };
        // The page is the one that asks, and it says by itself what page it is.
        let headers: HashMap<_, _> = self.session().await?.headers().into_iter().collect();
        let best = FORMATS[usize::from(apple)][0] == format;
        Ok(json!({ "file": file, "format": if best { "AAC_256" } else { "AAC_128" }, "url": place, "license": format!("{AUDIO}/{license}"), "headers": headers,
            "certificate": apple.then(|| format!("{AUDIO}/fairplay-license/v1/application-certificate")) }))
    }

    /// A song the web player's way, in AAC: the file its manifest names, opened with a Widevine
    /// license obtained with the user's own device file. This is the way left when the desktop key
    /// is refused by librespot. On Linux, Windows and macOS it uses the system's Widevine CDM without needing a `.wvd`;
    /// elsewhere, or as fallback, a `.wvd` device file. The MP4 is cleaned of DRM boxes so it plays anywhere.
    pub(crate) fn download_aac<'a>(&'a self, song: String, most: Quality, numbers: (u32, u32, u32)) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<libre::Encrypted>> + Send + 'a>> {
        Box::pin(async move {
            self.download_aac_inner(song, most, numbers).await
        })
    }

    async fn aac_source_plan(&self, song: &str, most: Quality) -> Result<(Value, String, Vec<u8>)> {
        use base64::Engine as _;

        let placed = self.source(song, most).await?;
        let file = placed["file"].as_str().ok_or_else(|| Error::Data("Spotify has no audio of this song here".into()))?;
        let place = placed["url"].as_str().ok_or_else(|| Error::Data("Spotify gave no address for this audio".into()))?.to_owned();

        let seek: Value = self.http.get(format!("https://seektables.scdn.co/seektable/{file}.json"))
            .header("Accept", "*/*")
            .header("Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .header("User-Agent", BROWSER)
            .send().await?.error_for_status()?.json().await?;
        let pssh = seek["pssh"].as_str().or_else(|| seek["widevine_pssh"].as_str())
            .ok_or_else(|| Error::Data("Spotify's seek table has no Widevine PSSH for this song".into()))?;
        let pssh_raw = base64::engine::general_purpose::STANDARD.decode(pssh.trim())
            .map_err(|_| Error::Data("Spotify's seek table PSSH does not decode".into()))?;
        Ok((placed, place, pssh_raw))
    }

    async fn download_aac_inner(&self, song: String, most: Quality, numbers: (u32, u32, u32)) -> Result<libre::Encrypted> {
        let (placed, place, pssh_raw) = self.aac_source_plan(&song, most).await?;
        let place = place.as_str();

        let plain = {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            {
                let native = native_cdm::NativeCdm::shared().map_err(|error| error.to_string());
                match native {
                    Ok(cdm) => match self.open_aac_with_system_cdm(&cdm, &placed, place, &pssh_raw).await {
                        Ok(bytes) => Ok(bytes),
                        Err(error) => {
                            log::warn!("Spotify system Widevine download failed for {song}: {error}");
                            Err(error)
                        }
                    },
                    Err(reason) => Err(Error::Data(reason)),
                }
            }
            #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
            {
                Err(Error::Data("Spotify refused this song's download key. Downloads using the browser's Widevine module without a .wvd are available on desktop (Linux, Windows and macOS).".into()))
            }
        };

        let plain = match plain {
            Ok(bytes) => Ok(bytes),
            Err(native_error) => {
                // Fall back to a user-provided `.wvd` device if one is available.
                let path = self.wvd_path();
                if path.trim().is_empty() {
                    return Err(native_error);
                }
                self.open_aac_with_wvd(&placed, place, &pssh_raw, &path).await
            }
        }?;

        Ok(libre::Encrypted {
            body: libre::EncryptedBody::Bytes(plain),
            key: [0; 16],
            track_number: numbers.0,
            disc_number: numbers.1,
            year: numbers.2,
        })
    }

    async fn send_widevine_license(&self, placed: &Value, challenge: Vec<u8>) -> Result<Vec<u8>> {
        let license_url = placed["license"].as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{AUDIO}/widevine-license/v1/audio/license"));
        let mut license = self.http.post(license_url)
            .header("Content-Type", "application/octet-stream")
            .header("Accept", "*/*")
            .header("Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .header("User-Agent", BROWSER);
        if let Some(headers) = placed["headers"].as_object() {
            for (name, value) in headers {
                if let Some(value) = value.as_str() {
                    license = license.header(name.as_str(), value);
                }
            }
        }
        let answer = license.body(challenge).send().await?;
        let status = answer.status();
        let body = answer.bytes().await?;
        if !status.is_success() {
            let detail = String::from_utf8_lossy(&body).chars().take(200).collect::<String>();
            return Err(Error::Http { status: status.as_u16(), body: detail });
        }
        Ok(body.to_vec())
    }

    async fn encrypted_aac_bytes(&self, place: &str) -> Result<Vec<u8>> {
        let answer = self.http.get(place).send().await?;
        let status = answer.status();
        let bytes = answer.bytes().await?;
        if !status.is_success() {
            return Err(Error::Http { status: status.as_u16(), body: String::new() });
        }
        Ok(bytes.to_vec())
    }

    /// Encrypted Widevine AAC MP4 plus the CDM instance holding its session keys, for playback
    /// that decrypts samples progressively. On desktop the system Widevine CDM needs no `.wvd`.
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) async fn widevine_aac_session(&self, track: &crate::models::Track, most: Quality) -> Result<(Vec<u8>, native_cdm::NativeCdm)> {
        let (placed, place, pssh_raw) = self.aac_source_plan(&track.id, most).await?;
        let cdm = tokio::task::spawn_blocking(native_cdm::NativeCdm::shared)
            .await
            .map_err(|error| Error::Data(error.to_string()))??;
        let pssh_box = native_cdm::ensure_pssh_box(&pssh_raw);
        let challenge = tokio::task::spawn_blocking({
            let worker_cdm = cdm.clone();
            move || worker_cdm.challenge(&pssh_box)
        })
        .await
        .map_err(|error| Error::Data(error.to_string()))??;
        let (license, encrypted) = tokio::try_join!(
            self.send_widevine_license(&placed, challenge),
            self.encrypted_aac_bytes(place.as_str()),
        )?;
        tokio::task::spawn_blocking({
            let worker_cdm = cdm.clone();
            move || worker_cdm.update(&license)
        })
        .await
        .map_err(|error| Error::Data(error.to_string()))??;
        Ok((encrypted, cdm))
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    async fn open_aac_with_system_cdm(&self, cdm: &native_cdm::NativeCdm, placed: &Value, place: &str, pssh_raw: &[u8]) -> Result<Vec<u8>> {
        let pssh_box = native_cdm::ensure_pssh_box(pssh_raw);
        let challenge = tokio::task::spawn_blocking({
            let worker_cdm = cdm.clone();
            move || worker_cdm.challenge(&pssh_box)
        })
        .await
        .map_err(|error| Error::Data(error.to_string()))??;
        let (license, encrypted) = tokio::try_join!(
            self.send_widevine_license(placed, challenge),
            self.encrypted_aac_bytes(place),
        )?;
        tokio::task::spawn_blocking({
            let worker_cdm = cdm.clone();
            move || worker_cdm.update(&license)
        })
        .await
        .map_err(|error| Error::Data(error.to_string()))??;

        let cdm_owned = cdm.clone();
        tokio::task::spawn_blocking(move || {
            mp4::decrypt_mp4_cdm_batch(&encrypted, |items| {
                let tasks = items.into_iter().map(|t| native_cdm::CdmSampleTask {
                    data: t.data,
                    kid: t.key_id,
                    iv: t.iv,
                    subs: t.subs,
                    cbcs: if t.cbcs { Some((t.pattern.0 as u32, t.pattern.1 as u32)) } else { None },
                }).collect();
                cdm_owned.decrypt_batch(tasks)
            })
        })
        .await
        .map_err(|error| Error::Data(error.to_string()))?
    }

    async fn open_aac_with_wvd(&self, placed: &Value, place: &str, pssh_raw: &[u8], path: &str) -> Result<Vec<u8>> {
        let device = widevine::Device::from_wvd(
            &tokio::fs::read(path).await.map_err(|error| Error::Data(format!("the Widevine device file could not be read: {error}")))?,
        )?;
        let unix = now_ms() / 1000;
        let request_id = widevine::make_request_id(device.is_android(), unix);
        let (challenge, asked) = widevine::build_challenge(&device, &widevine::pssh_init_data(pssh_raw), &request_id, unix)?;
        let license = self.send_widevine_license(placed, challenge).await?;
        let keys = widevine::parse_license(&device, &asked, &license)?;
        if !keys.iter().any(|key| key.key_type == 2) && keys.is_empty() {
            return Err(Error::Data("the license answer held no content key".into()));
        }
        let encrypted = self.encrypted_aac_bytes(place).await?;
        let plain = mp4::decrypt_mp4(&encrypted, &|kid| {
            keys.iter().find(|key| key.id.as_slice() == kid.as_slice())
                .and_then(|key| key.key.as_slice().try_into().ok())
        })?;
        mp4::clean_mp4(&plain)
    }
}

/// The format and the name of the file to play among those of an answer.
fn file(media: &Value, uri: &str, apple: bool, best: bool) -> Option<(u64, String)> {
    // A song that is not in this country can come as the one that takes its place, by its own address.
    let item = [&media[uri]].into_iter().chain(media.as_object()?.values()).map(|media| &media["item"]).find(|item| item.is_object())?;
    let files = &item["manifest"][if apple { "file_ids_mp4_cbcs" } else { "file_ids_mp4" }];
    FORMATS[usize::from(apple)].into_iter().skip(usize::from(!best)).find_map(|wanted| {
        let file = list(files).iter().find(|file| file["format"].as_u64().or_else(|| file["format"].as_str()?.parse().ok()) == Some(wanted));
        // It goes in an address.
        let name = text(&file?["file_id"]).filter(|name| name.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
        Some((wanted, name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_the_one_that_this_system_opens_also_of_a_song_that_takes_the_place_of_another() {
        let file_of = |format: Value, id: &str| json!({ "file_id": id, "format": format });
        let media = json!({ "spotify:track:other": { "item": { "manifest": {
            "file_ids_mp4": [file_of(json!("11"), "aa"), file_of(json!("10"), "bb")], "file_ids_mp4_cbcs": [file_of(json!(14), "cc")] } } } });
        assert_eq!(file(&media, "spotify:track:asked", false, false), Some((10, "bb".into())));
        assert_eq!(file(&media, "spotify:track:asked", false, true), Some((11, "aa".into())));
        // Without the best one, the other.
        assert_eq!(file(&media, "spotify:track:asked", true, true), Some((14, "cc".into())));
        let wrong = json!({ "spotify:track:asked": { "item": { "manifest": { "file_ids_mp4": [file_of(json!(10), "../x")] } } } });
        assert_eq!(file(&wrong, "spotify:track:asked", false, false), None);
        assert_eq!(file(&json!({ "spotify:track:asked": {} }), "spotify:track:asked", false, true), None);
        assert_eq!(file(&Value::Null, "", false, true), None);
    }
}
