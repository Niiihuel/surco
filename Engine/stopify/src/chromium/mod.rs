//! Sound on a computer: a Chromium without a window, which has the Widevine module that Spotify's songs need.
//!
//! It opens one page of ours and gets the audio and the licences through a server on this machine,
//! so the account's tokens never enter the browser.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crate::connect::Source;
use crate::media::{BANDS, MOST_FRAMES, MOST_GAIN};
use crate::models::Track;
use crate::player::{AudioEvent, AudioOutput};
use crate::{Engine, Error, Result};

mod clip;
mod login;
pub use login::sign_in;

const PAGE: &str = include_str!("page.html");
/// The longest piece of audio given at once.
const MOST: u64 = 32 << 20;

#[cfg(target_os = "windows")]
const BROWSERS: &[&str] = &[
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
];
#[cfg(target_os = "macos")]
const BROWSERS: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const BROWSERS: &[&str] = &["google-chrome-stable", "google-chrome", "chromium", "chromium-browser", "brave", "microsoft-edge-stable"];

struct Shared {
    http: reqwest::Client,
    families: crate::youtube::Families,
    /// The path only our page knows.
    secret: String,
    /// Songs the page may ask for.
    sources: Mutex<HashMap<u64, Source>>,
    current: AtomicU64,
    clips: Mutex<HashMap<u64, clip::Cutting>>,
    /// Waits for the page of the browser launched last.
    waiting: Mutex<Option<mpsc::UnboundedReceiver<Value>>>,
    events: mpsc::UnboundedSender<AudioEvent>,
}

struct Browser {
    child: Option<Child>,
    commands: mpsc::UnboundedSender<Value>,
}

pub struct Chromium {
    shared: Arc<Shared>,
    program: PathBuf,
    profile: PathBuf,
    browser: Mutex<Browser>,
    volume: Mutex<f32>,
    gains: Mutex<[f32; BANDS.len()]>,
    ids: AtomicU64,
    server: AbortHandle,
}

impl Chromium {
    /// Finds the browser, which starts with the first song. The events go to [`crate::Player::on_audio`].
    pub async fn new(engine: &Engine) -> Result<(Self, mpsc::UnboundedReceiver<AudioEvent>)> {
        let program = find().ok_or_else(|| Error::Data("install Chromium or Chrome to play here".into()))?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let profile = engine.config.data_dir.join("chromium");
        // `RandomState` has keys from the system's random source.
        let word = || std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), port);
        let secret = format!("{:016x}{:016x}", word(), word());
        prepare(&profile, &format!("http://127.0.0.1:{port}/{secret}/"))?;
        let (events, heard) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            http: engine.http.clone(),
            families: engine.families.clone(),
            secret,
            sources: Mutex::default(),
            current: AtomicU64::new(0),
            clips: Mutex::default(),
            waiting: Mutex::default(),
            events,
        });
        let server = tokio::spawn(serve(listener, shared.clone())).abort_handle();
        let browser = Mutex::new(Browser { child: None, commands: mpsc::unbounded_channel().0 });
        Ok((Self { shared, program, profile, browser, volume: Mutex::new(1.0), gains: Mutex::default(), ids: AtomicU64::new(1), server }, heard))
    }

    /// Raises and lowers each of [`BANDS`], in decibels, for what plays and all that follows.
    pub fn set_equalizer(&self, gains: [f32; BANDS.len()]) {
        // NaN is no JSON number, so it would reach the page as nothing.
        let gains = gains.map(|gain| if gain.is_finite() { gain.clamp(-MOST_GAIN, MOST_GAIN) } else { 0.0 });
        *self.gains.lock().unwrap() = gains;
        self.send(json!({ "do": "shape", "gains": gains }));
    }

    fn send(&self, command: Value) {
        // Without a page there is nothing to pause or move.
        let _ = self.browser.lock().unwrap().commands.send(command);
    }

    /// Launches the browser if it is not there.
    fn wake(&self) -> std::io::Result<()> {
        let mut browser = self.browser.lock().unwrap();
        if let Some(child) = &mut browser.child
            && child.try_wait()?.is_none()
            && !browser.commands.is_closed()
        {
            return Ok(());
        }
        if let Some(mut old) = browser.child.take() {
            let _ = old.kill();
            old.wait()?;
        }
        let (commands, waiting) = mpsc::unbounded_channel();
        *self.shared.waiting.lock().unwrap() = Some(waiting);
        let _ = commands.send(json!({ "do": "volume", "volume": *self.volume.lock().unwrap() }));
        let _ = commands.send(json!({ "do": "shape", "gains": *self.gains.lock().unwrap() }));
        let mut profile = std::ffi::OsString::from("--user-data-dir=");
        profile.push(&self.profile);
        let start = reqwest::Url::from_file_path(self.profile.join("start.html")).map_err(|()| std::io::Error::other("the data folder is not a full path"))?;
        let child = std::process::Command::new(&self.program)
            .arg(profile)
            .args(["--headless=new", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-sync"])
            .args(["--autoplay-policy=no-user-gesture-required", "--disable-background-timer-throttling", "--password-store=basic"])
            .arg(start.as_str())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        *browser = Browser { child: Some(child), commands };
        Ok(())
    }

    fn add(&self, source: Source) -> u64 {
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        self.shared.sources.lock().unwrap().insert(id, source);
        id
    }
}

impl AudioOutput for Chromium {
    fn load(&self, source: Source, track: &Track, position_ms: u64, play: bool) {
        self.shared.sources.lock().unwrap().clear();
        let locked = !source.license_url.is_empty();
        let id = self.add(source);
        self.shared.current.store(id, Ordering::SeqCst);
        if let Err(error) = self.wake() {
            let _ = self.shared.events.send(AudioEvent::Failed(format!("the browser did not start: {error}")));
            return;
        }
        self.send(json!({ "do": "load", "id": id, "position": position_ms, "play": play, "locked": locked, "about": about(track) }));
    }

    fn preload(&self, source: Source, track: &Track) {
        let locked = !source.license_url.is_empty();
        let id = self.add(source);
        self.send(json!({ "do": "preload", "id": id, "position": 0, "play": false, "locked": locked, "about": about(track) }));
    }

    fn clear_preload(&self) {
        self.send(json!({ "do": "clear" }));
    }

    fn play(&self) {
        self.send(json!({ "do": "play" }));
    }

    fn pause(&self) {
        self.send(json!({ "do": "pause" }));
    }

    fn seek(&self, position_ms: u64) {
        self.send(json!({ "do": "seek", "position": position_ms }));
    }

    fn set_volume(&self, volume: f32) {
        *self.volume.lock().unwrap() = volume;
        self.send(json!({ "do": "volume", "volume": volume }));
    }
}

impl Drop for Chromium {
    fn drop(&mut self) {
        self.server.abort();
        if let Some(mut child) = self.browser.lock().unwrap().child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn about(track: &Track) -> Value {
    let artwork: Vec<Value> = track.cover_url.iter().map(|url| json!({ "src": url })).collect();
    json!({ "title": track.name, "artist": track.artist, "album": track.album, "artwork": artwork })
}

/// Whether this computer has a browser that can play.
pub fn available() -> bool {
    find().is_some()
}

fn find() -> Option<PathBuf> {
    let folders: Vec<PathBuf> = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    // Joined to a folder, a full path stays as it is.
    BROWSERS.iter().find_map(|name| folders.iter().map(|folder| folder.join(name)).find(|path| path.is_file()))
}

/// A folder no other user can look into.
fn private(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// Our own profile: the user's stays out of this.
fn prepare(profile: &Path, address: &str) -> std::io::Result<()> {
    private(profile)?;
    // The address is secret, and other users can read a program's arguments.
    std::fs::write(profile.join("start.html"), format!("<!doctype html><meta http-equiv=refresh content='0;url={address}'>"))?;
    #[cfg(target_os = "linux")]
    if let Some(home) = std::env::home_dir() {
        // Chromium installs Widevine per profile, and this file says where: use the one it already has.
        const HINT: &str = "WidevineCdm/latest-component-updated-widevine-cdm";
        let known = ["chromium", "BraveSoftware/Brave-Browser"].map(|browser| home.join(".config").join(browser).join(HINT));
        if let Some(hint) = known.iter().find(|hint| hint.is_file()) {
            std::fs::create_dir_all(profile.join("WidevineCdm"))?;
            std::fs::copy(hint, profile.join(HINT))?;
        }
    }
    Ok(())
}

async fn serve(listener: TcpListener, shared: Arc<Shared>) {
    loop {
        match listener.accept().await {
            Ok((socket, _)) => {
                let shared = shared.clone();
                tokio::spawn(async move {
                    if let Err(error) = shared.answer(socket).await {
                        log::debug!("audio page: {error}");
                    }
                });
            }
            Err(error) => {
                log::warn!("audio page: {error}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
    }
}

struct Request {
    method: String,
    path: String,
    range: Option<(u64, u64)>,
    body: Vec<u8>,
}

impl Request {
    async fn read(socket: &mut TcpStream) -> Result<Self> {
        let bad = || Error::Data("not a request of the page".into());
        let mut data = Vec::new();
        let end = loop {
            if let Some(end) = data.windows(4).position(|four| four == b"\r\n\r\n") {
                break end;
            }
            if data.len() > 16 << 10 || socket.read_buf(&mut data).await? == 0 {
                return Err(bad());
            }
        };
        let mut body = data.split_off(end + 4);
        let head = String::from_utf8(data).map_err(|_| bad())?;
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or_default().split(' ');
        let (method, path) = (first.next().unwrap_or_default().to_owned(), first.next().ok_or_else(bad)?.to_owned());
        let (mut range, mut length) = (None, 0);
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().map_err(|_| bad())?;
            } else if name.eq_ignore_ascii_case("range") {
                let (from, to) = value.strip_prefix("bytes=").and_then(|range| range.split_once('-')).ok_or_else(bad)?;
                range = Some((from.parse().map_err(|_| bad())?, to.parse().map_err(|_| bad())?));
            }
        }
        if length > 1 << 20 {
            return Err(bad());
        }
        while body.len() < length {
            if socket.read_buf(&mut body).await? == 0 {
                return Err(bad());
            }
        }
        Ok(Self { method, path, range, body })
    }
}

async fn reply(socket: &mut TcpStream, status: u16, kind: &str, body: &[u8]) -> Result<()> {
    let head = format!(
        "HTTP/1.1 {status} -\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body).await?;
    Ok(socket.shutdown().await?)
}

impl Shared {
    async fn answer(&self, mut socket: TcpStream) -> Result<()> {
        let request = Request::read(&mut socket).await?;
        let path = request.path.strip_prefix('/').and_then(|path| path.strip_prefix(self.secret.as_str()));
        let source = |id: &str| id.parse().ok().and_then(|id: u64| self.sources.lock().unwrap().get(&id).cloned());
        const BYTES: &str = "application/octet-stream";
        match (request.method.as_str(), path) {
            ("GET", Some("/")) => reply(&mut socket, 200, "text/html; charset=utf-8", PAGE.as_bytes()).await,
            ("GET", Some("/commands")) => self.command(socket).await,
            ("POST", Some("/event")) => {
                self.hear(&serde_json::from_slice(&request.body)?);
                reply(&mut socket, 200, BYTES, b"").await
            }
            ("GET", Some(path)) if let Some(source) = path.strip_prefix("/audio/").and_then(source) => match self.audio(&source, request.range).await {
                Ok(bytes) => reply(&mut socket, 206, BYTES, &bytes).await,
                Err(error) => {
                    log::warn!("audio: {error}");
                    // The page asks again for what the network lost, but an address that is refused is good no more.
                    let status = if matches!(error, Error::Http { .. }) { 410 } else { 502 };
                    reply(&mut socket, status, BYTES, b"").await
                }
            },
            ("GET", Some(path)) if let Some(id) = path.strip_prefix("/clip/").and_then(|id| id.parse::<u64>().ok()) => {
                let video = self.clips.lock().unwrap().get_mut(&id).map(|cutting| std::mem::take(&mut cutting.video));
                reply(&mut socket, if video.is_some() { 200 } else { 404 }, "video/mp4", &video.unwrap_or_default()).await
            }
            ("POST", Some(path)) if let Some(id) = path.strip_prefix("/frame/").and_then(|id| id.parse::<u64>().ok()) => {
                let known = match self.clips.lock().unwrap().get_mut(&id) {
                    Some(cutting) if cutting.frames.len() < MOST_FRAMES => {
                        cutting.frames.push(request.body);
                        true
                    }
                    _ => false,
                };
                reply(&mut socket, if known { 200 } else { 404 }, BYTES, b"").await
            }
            ("POST", Some(path)) if let Some(id) = path.strip_prefix("/clipped/").and_then(|id| id.parse::<u64>().ok()) => {
                let done = self.clips.lock().unwrap().get_mut(&id).and_then(|cutting| cutting.done.take());
                let why = String::from_utf8_lossy(&request.body).into_owned();
                if let Some(done) = done {
                    let _ = done.send((!why.is_empty()).then_some(why));
                }
                reply(&mut socket, 200, BYTES, b"").await
            }
            ("POST", Some(path)) if let Some(source) = path.strip_prefix("/license/").and_then(source) => {
                let mut ask = self.http.post(source.license_url).header("content-type", BYTES).body(request.body);
                for (name, value) in &source.license_headers {
                    ask = ask.header(*name, value);
                }
                let answer = ask.send().await?;
                let status = answer.status().as_u16();
                reply(&mut socket, status, BYTES, &answer.bytes().await?).await
            }
            _ => reply(&mut socket, 404, BYTES, b"").await,
        }
    }

    /// Gives the page the player's commands for as long as it is open.
    async fn command(&self, mut socket: TcpStream) -> Result<()> {
        let Some(mut commands) = self.waiting.lock().unwrap().take() else {
            return reply(&mut socket, 409, "text/plain", b"").await;
        };
        socket.write_all(b"HTTP/1.1 200 -\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\r\n").await?;
        let mut rest = [0; 64];
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => socket.write_all(format!("data: {command}\n\n").as_bytes()).await?,
                    // Another browser takes its place.
                    None => return Ok(()),
                },
                // The page never writes here, so this ends when it is gone.
                read = socket.read(&mut rest) => if !matches!(read, Ok(1..)) {
                    let _ = self.events.send(AudioEvent::Failed("the browser that plays the audio closed".into()));
                    return Ok(());
                },
            }
        }
    }

    fn hear(&self, event: &Value) {
        let (Some(id), Some(name)) = (event["id"].as_u64(), event["name"].as_str()) else { return };
        if name == "advanced" {
            self.current.store(id, Ordering::SeqCst);
            self.sources.lock().unwrap().retain(|known, _| *known >= id);
        } else if id != self.current.load(Ordering::SeqCst) {
            // Said by a song that was replaced meanwhile.
            return;
        }
        let number = event["value"].as_u64();
        let event = match name {
            "buffering" => AudioEvent::Buffering,
            "ready" => AudioEvent::Ready { duration_ms: number },
            "playing" => AudioEvent::Playing,
            "paused" => AudioEvent::Paused,
            "position" => AudioEvent::Position(number.unwrap_or(0)),
            "advanced" => AudioEvent::Advanced,
            "ended" => AudioEvent::Ended,
            "next" => AudioEvent::Next,
            "previous" => AudioEvent::Previous,
            _ => AudioEvent::Failed(event["value"].as_str().unwrap_or("the browser could not play this").to_owned()),
        };
        let _ = self.events.send(event);
    }

    async fn audio(&self, source: &Source, range: Option<(u64, u64)>) -> Result<Vec<u8>> {
        let (from, to) = range.filter(|(from, to)| from <= to && to - from < MOST).ok_or_else(|| Error::Data("a piece of audio without a size".into()))?;
        let url: reqwest::Url = source.url.parse().map_err(|_| Error::Data("the audio has no address".into()))?;
        if url.scheme() == "file" {
            let path = url.to_file_path().map_err(|()| Error::Data("the download has no path".into()))?;
            let mut file = tokio::fs::File::open(path).await?;
            file.seek(std::io::SeekFrom::Start(from)).await?;
            let mut bytes = Vec::new();
            file.take(to - from + 1).read_to_end(&mut bytes).await?;
            return Ok(bytes);
        }
        let answer = self.families.send(&source.url, |http| http.get(url.clone()).header("range", format!("bytes={from}-{to}"))).await?;
        // Whoever ignores the range would send all of it.
        if answer.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(Error::Http { status: answer.status().as_u16(), body: String::new() });
        }
        Ok(answer.bytes().await?.to_vec())
    }
}

#[cfg(test)]
mod tests;
