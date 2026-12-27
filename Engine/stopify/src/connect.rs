//! Spotify Connect: this app as a device, what the others play, and commands both ways.
//!
//! Spotify only says which file a song is to a registered device it has told to play it, so
//! finding a song's audio goes through here too.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};
use tokio::task::AbortHandle;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest as _};

use crate::models::Track;
use crate::mp4::{self, Piece};
use crate::parse::{list, text};
use crate::{BROWSER, Engine, Error, ORIGIN, Result, now_ms, random_id, youtube};

const HOST: &str = "https://gae2-spclient.spotify.com";
/// Apple's phones have FairPlay in place of Widevine: other files, and other keys.
const FAIRPLAY: bool = cfg!(target_os = "ios");
const LICENSE_URL: &str = if FAIRPLAY {
    "https://gae2-spclient.spotify.com/fairplay-license/v1/audio/license?assetId=hex"
} else {
    "https://gae2-spclient.spotify.com/widevine-license/v1/audio/license"
};
/// What Spotify calls the audio's files, and the number of their format.
const FILES: &str = if FAIRPLAY { "file_ids_mp4_cbcs" } else { "file_ids_mp4" };
const FORMAT: u8 = if FAIRPLAY { 14 } else { 10 };
const SDK: &str = "harmony:4.80.0-3cdf02c91";
/// The header with the socket's id, in the socket's answer or in its first message.
const CONNECTION_IDS: [&str; 2] = ["spotify-connection-id", "x-spotify-connection-id"];
const PING_EVERY: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// `smartphone`, `computer`, `speaker`...
    pub kind: String,
    /// 0 to 1.
    pub volume: f32,
    pub can_change_volume: bool,
    pub active: bool,
    /// This app.
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub playing: bool,
    pub duration_ms: u64,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// The addresses of the songs that follow.
    pub next: Vec<String>,
    /// Where it was at `at`: [`NowPlaying::position_ms`] says where it is.
    pub position_ms: u64,
    /// Epoch milliseconds.
    pub at: u64,
}

impl NowPlaying {
    pub fn position_ms(&self) -> u64 {
        let position = if self.playing { self.position_ms + now_ms().saturating_sub(self.at) } else { self.position_ms };
        if self.duration_ms > 0 { position.min(self.duration_ms) } else { position }
    }
}

/// Every device of the account, and what the active one plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cluster {
    pub devices: Vec<Device>,
    pub now: Option<NowPlaying>,
}

impl Cluster {
    /// The device that plays, when it is not this one.
    pub fn elsewhere(&self) -> Option<&Device> {
        self.devices.iter().find(|device| device.active && !device.own)
    }

    fn parse(cluster: &Value, own: &str) -> Self {
        let active = cluster["active_device_id"].as_str().unwrap_or_default();
        let mut devices: Vec<Device> = cluster["devices"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, device)| {
                let id = device["device_id"].as_str().unwrap_or(key).to_owned();
                Device {
                    name: text(&device["name"]).unwrap_or_default(),
                    kind: device["device_type"].as_str().unwrap_or("unknown").to_lowercase(),
                    volume: device["volume"].as_u64().unwrap_or(65_535).min(65_535) as f32 / 65_535.0,
                    can_change_volume: device["capabilities"]["can_change_volume"].as_bool().unwrap_or(true),
                    active: id == active,
                    own: id == own,
                    id,
                }
            })
            .collect();
        devices.sort_by(|a, b| b.own.cmp(&a.own).then_with(|| a.name.cmp(&b.name)));

        let player = &cluster["player_state"];
        // Numbers come as text here.
        let number = |value: &Value| value.as_u64().or_else(|| value.as_str()?.parse().ok()).unwrap_or(0);
        let now = text(&player["track"]["uri"]).map(|uri| {
            let (about, options) = (&player["track"]["metadata"], &player["options"]);
            let paused = player["is_paused"].as_bool().unwrap_or(false);
            NowPlaying {
                uri,
                title: text(&about["title"]).unwrap_or_default(),
                artist: text(&about["artist_name"]).unwrap_or_default(),
                cover_url: ["image_xlarge_url", "image_large_url", "image_url"].iter().find_map(|name| text(&about[*name])),
                playing: !paused && player["is_playing"].as_bool().unwrap_or(true),
                position_ms: number(&player["position_as_of_timestamp"]),
                duration_ms: number(&player["duration"]),
                at: Some(number(&player["timestamp"])).filter(|at| *at > 0).unwrap_or_else(now_ms),
                // Between songs there are marks, such as the end of the list.
                next: list(&player["next_tracks"]).iter().filter_map(|track| text(&track["uri"])).filter(|uri| uri.contains(":track:")).take(50).collect(),
                shuffle: options["shuffling_context"].as_bool().unwrap_or(false),
                repeat: match (options["repeating_track"].as_bool(), options["repeating_context"].as_bool()) {
                    (Some(true), _) => Repeat::Track,
                    (_, Some(true)) => Repeat::Context,
                    _ => Repeat::Off,
                },
            }
        });
        Self { devices, now }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    Context,
    Track,
}

/// What one device asks of another.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// A song, or a playlist or album from one of its songs.
    Play { context: String, track: Option<String>, position_ms: u64 },
    Pause,
    Resume,
    Next,
    Previous,
    Seek(u64),
    /// 0 to 1.
    Volume(f32),
    Shuffle(bool),
    Repeat(Repeat),
    Enqueue(String),
}

impl Command {
    /// A command another device sent here. The ones that change nothing here are left out.
    fn parse(message: &Value) -> Option<Self> {
        let command = &message["command"];
        let volume = |value: &Value| value.as_u64().filter(|volume| *volume <= 65_535).map(|volume| Self::Volume(volume as f32 / 65_535.0));
        let Some(endpoint) = command["endpoint"].as_str() else { return volume(&message["volume"]) };
        let options = &command["options"];
        match endpoint {
            "pause" => Some(Self::Pause),
            "resume" | "transfer" => Some(Self::Resume),
            "skip_next" => Some(Self::Next),
            "skip_prev" => Some(Self::Previous),
            "seek_to" => options["seek_to"].as_u64().or(command["value"].as_u64()).or(message["value"].as_u64()).map(Self::Seek),
            "set_volume" => volume(&command["volume"]).or_else(|| volume(&message["volume"])),
            "play" => {
                let track = text(&options["skip_to"]["track_uri"]);
                let context = text(&command["context"]["uri"]).or_else(|| track.clone())?;
                Some(Self::Play { context, track, position_ms: options["seek_to"].as_u64().unwrap_or(0) })
            }
            _ => None,
        }
    }

    fn body(&self) -> Value {
        let mut command = match self {
            Self::Play { context, track, position_ms } => {
                let mut options = json!({ "license": "tft", "skip_to": {}, "player_options_override": {} });
                if let Some(track) = track {
                    options["skip_to"]["track_uri"] = track.as_str().into();
                }
                if *position_ms > 0 {
                    options["seek_to"] = (*position_ms).into();
                }
                json!({ "endpoint": "play", "options": options,
                    "context": { "uri": context, "url": format!("context://{context}"), "metadata": {} },
                    "play_origin": { "feature_identifier": "stopify", "feature_version": "web-player" } })
            }
            Self::Pause => json!({ "endpoint": "pause" }),
            Self::Resume => json!({ "endpoint": "resume" }),
            Self::Next => json!({ "endpoint": "skip_next" }),
            Self::Previous => json!({ "endpoint": "skip_prev" }),
            Self::Seek(position) => json!({ "endpoint": "seek_to", "value": position }),
            Self::Shuffle(on) => json!({ "endpoint": "set_shuffling_context", "value": on }),
            Self::Enqueue(uri) => json!({ "endpoint": "add_to_queue", "track": { "uri": uri } }),
            Self::Volume(_) | Self::Repeat(_) => unreachable!("sent another way by Engine::command"),
        };
        command["logging_params"] = json!({ "command_id": random_id() });
        json!({ "command": command })
    }
}

/// The states Spotify has for this device: what it plays, and what it moves to next.
#[derive(Default)]
struct Machine {
    id: String,
    state: String,
    /// The song `state` is of.
    track: String,
    /// The state a song's end leads to, and its song.
    next: Option<(String, String)>,
    seq: u64,
    /// Each song's audio file, by address.
    files: HashMap<String, String>,
}

impl Machine {
    /// Takes in a machine Spotify sent. `playing` is the song this device is on, when it is known.
    fn apply(&mut self, message: &Value, playing: Option<&str>) {
        let machine = &message["state_machine"];
        if !machine.is_object() {
            return;
        }
        let tracks = list(&machine["tracks"]);
        // Where a song is not sold Spotify plays another edition of it, which here is the song that was asked for.
        let asked = |track: &Value| text(&track["metadata"]["linked_from_uri"]).or_else(|| text(&track["metadata"]["uri"]));
        let uri = |state: &Value| asked(tracks.get(state["track"].as_u64()? as usize)?);
        for track in tracks {
            if let (Some(uri), Some(file)) = (asked(track), text(&track["manifest"][FILES][0]["file_id"])) {
                self.files.insert(uri, file);
            }
        }
        if let Some(id) = text(&machine["state_machine_id"]) {
            self.id = id;
        }
        let states = list(&machine["states"]);
        let pointed = message["updated_state_ref"]["state_index"].as_u64().and_then(|at| states.get(at as usize));
        let on = |state: &&Value| playing.is_none_or(|playing| uri(state).as_deref() == Some(playing));
        let state = pointed
            .filter(on)
            .or_else(|| playing.and_then(|_| states.iter().find(on)))
            .or_else(|| states.iter().find(|state| state["transitions"]["advance"].is_object()))
            .or(pointed)
            .or(states.first());
        let Some(state) = state else { return };
        if let Some(id) = text(&state["state_id"]) {
            self.state = id;
            self.track = uri(state).unwrap_or_default();
        }
        let next = state["transitions"]["advance"]["state_index"].as_u64().and_then(|at| states.get(at as usize));
        self.next = next.and_then(|next| Some((text(&next["state_id"])?, uri(next)?)));
    }
}

pub struct State {
    cluster: watch::Sender<Cluster>,
    commands: broadcast::Sender<Command>,
    /// The socket's id, once this device is registered under it.
    connection: watch::Sender<Option<String>>,
    machine: watch::Sender<Machine>,
    task: Mutex<Option<AbortHandle>>,
    /// This device's, from 0 to 65 535: what the others see when it goes online.
    volume: AtomicU16,
    /// Held while Spotify is asked for a file: a second question would replace the first's answer.
    asking: tokio::sync::Mutex<()>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cluster: watch::Sender::default(),
            commands: broadcast::Sender::new(16),
            connection: watch::Sender::default(),
            machine: watch::Sender::default(),
            task: Mutex::default(),
            volume: AtomicU16::new(u16::MAX),
            asking: tokio::sync::Mutex::default(),
        }
    }
}

/// Where a song's audio is, and what its key is asked with.
#[derive(Clone, Debug)]
pub struct Source {
    /// An `https:` address that works for some hours, or a downloaded file's `file:` one.
    pub url: String,
    /// Takes the DRM module's request by POST and answers with the licence. Empty when nothing locks the audio.
    pub license_url: &'static str,
    /// Goes with the licence request.
    pub license_headers: Vec<(&'static str, String)>,
    /// The song as an HLS list, which is how Apple's player opens one that is in pieces.
    pub playlist: Option<String>,
}

/// The points of a song Spotify is told about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Moment {
    Loading,
    Started,
    /// Thirty seconds heard: the song goes into the account's history.
    Counted,
    Paused,
    Resumed,
    Finished,
}

impl Engine {
    /// The account's devices and what plays on them, once online.
    pub fn cluster(&self) -> watch::Receiver<Cluster> {
        self.connect.cluster.subscribe()
    }

    pub(crate) fn set_own_volume(&self, volume: f32) {
        self.connect.volume.store((volume * 65_535.0) as u16, Ordering::Relaxed);
    }

    pub(crate) fn commands(&self) -> broadcast::Receiver<Command> {
        self.connect.commands.subscribe()
    }

    /// Start even when the first request may fail offline. Only actual playback has to wait for the device.
    pub fn connect_in_background(self: &Arc<Self>) {
        if self.signed_in() && !self.on_youtube() {
            self.start_connect();
        }
    }

    fn start_connect(self: &Arc<Self>) {
        let mut task = self.connect.task.lock().unwrap();
        if task.as_ref().is_none_or(AbortHandle::is_finished) {
            *task = Some(tokio::spawn(self.clone().stay_online()).abort_handle());
        }
    }

    /// Shows this app as a Connect device and keeps it so until [`Engine::disconnect`].
    pub async fn go_online(self: &Arc<Self>) -> Result<()> {
        if self.connect.connection.borrow().is_some() {
            return Ok(());
        }
        if self.session().await?.anonymous {
            return Err(self.nobody());
        }
        let mut connection = self.connect.connection.subscribe();
        self.start_connect();
        match tokio::time::timeout(Duration::from_secs(15), connection.wait_for(Option::is_some)).await {
            Ok(Ok(_)) => Ok(()),
            _ => Err(Error::Network("Spotify Connect did not answer".into())),
        }
    }

    /// Why there is no account.
    fn nobody(&self) -> Error {
        Error::Auth(if *self.ended.borrow() { crate::LOGIN_ENDED } else { "sign in to play" }.into())
    }

    /// Stops being a Connect device.
    pub fn disconnect(&self) {
        if let Some(task) = self.connect.task.lock().unwrap().take() {
            task.abort();
        }
        self.connect.connection.send_replace(None);
        self.connect.cluster.send_replace(Cluster::default());
        self.connect.machine.send_replace(Machine::default());
    }

    async fn stay_online(self: Arc<Self>) {
        let mut pause = Duration::from_secs(1);
        loop {
            let started = Instant::now();
            let error = match self.session().await {
                Err(error) => error,
                Ok(session) if session.anonymous => self.nobody(),
                Ok(session) => tokio::select! {
                    Err(error) = self.listen(&session) => error,
                    () = self.keep_login() => self.nobody(),
                },
            };
            self.connect.connection.send_replace(None);
            log::warn!("Connect socket: {error}");
            if matches!(error, Error::Auth(_)) {
                self.connect.cluster.send_replace(Cluster::default());
                self.connect.machine.send_replace(Machine::default());
                return;
            }
            if started.elapsed() > Duration::from_secs(60) {
                pause = Duration::from_secs(1);
            }
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(Duration::from_secs(30));
        }
    }

    /// Runs only while Connect is on. A quiet player may go hours without a catalog request.
    async fn keep_login(&self) {
        loop {
            let delay = match self.session().await {
                Ok(session) if !session.anonymous => session.refresh_in(now_ms()).max(1_000),
                Ok(_) | Err(Error::Auth(_)) => return,
                Err(_) => 30_000,
            };
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
    }

    /// One life of the socket.
    async fn listen(&self, session: &crate::session::Session) -> Result<std::convert::Infallible> {
        let lost = |error: tungstenite::Error| Error::Network(error.to_string());
        let mut request = format!("wss://dealer.spotify.com/?access_token={}", session.access).into_client_request().map_err(lost)?;
        for (name, value) in [("User-Agent", BROWSER), ("Origin", ORIGIN)] {
            request.headers_mut().insert(name, tungstenite::http::HeaderValue::from_static(value));
        }
        let tls = tokio_tungstenite::Connector::Rustls(Arc::new(crate::tls()?));
        let mut socket = match tokio_tungstenite::connect_async_tls_with_config(request, None, false, Some(tls)).await {
            Ok((socket, answer)) => {
                let id = CONNECTION_IDS.iter().find_map(|name| answer.headers().get(*name)?.to_str().ok());
                if let Some(id) = id {
                    self.register(id).await?;
                }
                socket
            }
            Err(tungstenite::Error::Http(answer)) => {
                if answer.status().as_u16() == 401 {
                    self.expire(session).await;
                }
                return Err(Error::Network(format!("refused with HTTP {}", answer.status())));
            }
            Err(error) => return Err(lost(error)),
        };
        let mut ping = tokio::time::interval(PING_EVERY);
        let mut heard = Instant::now();
        loop {
            tokio::select! {
                _ = ping.tick() => {
                    // Each ping is answered, so this long a silence is a dead connection.
                    if heard.elapsed() > PING_EVERY * 3 {
                        return Err(Error::Network("no answer".into()));
                    }
                    socket.send(r#"{"type":"ping"}"#.into()).await.map_err(lost)?;
                }
                message = socket.next() => {
                    let message = message.ok_or_else(|| Error::Network("closed".into()))?.map_err(lost)?;
                    heard = Instant::now();
                    if let Ok(message) = message.to_text()
                        && let Ok(message) = serde_json::from_str::<Value>(message)
                    {
                        let id = message["headers"].as_object().into_iter().flatten().find(|(name, _)| CONNECTION_IDS.contains(&name.to_lowercase().as_str()));
                        if let Some(id) = id.and_then(|(_, id)| id.as_str()) {
                            self.register(id).await?;
                        }
                        self.take_in(&message);
                    }
                }
            }
        }
    }

    fn take_in(&self, message: &Value) {
        let cluster = message["uri"].as_str().is_some_and(|uri| uri.starts_with("hm://connect-state/v1/cluster"));
        for payload in payloads(message) {
            // What other devices play is not this one's matter while its music is of YouTube.
            if cluster && payload["cluster"].is_object() && !self.on_youtube() {
                self.connect.cluster.send_replace(Cluster::parse(&payload["cluster"], &self.device_id()));
            }
            if payload["state_machine"].is_object() {
                self.connect.machine.send_modify(|machine| machine.apply(&payload, None));
            }
            if let Some(command) = Command::parse(&payload) {
                // Nobody listens when there is no player.
                let _ = self.connect.commands.send(command);
            }
        }
    }

    async fn register(&self, connection: &str) -> Result<()> {
        if !self.config.plays {
            return self.watch(connection).await;
        }
        let (device, name) = (self.device_id(), &self.config.device_name);
        let volume = self.connect.volume.load(Ordering::Relaxed);
        let body = json!({
            "device": {
                "brand": "spotify", "model": "web_player", "name": name, "device_id": device, "device_type": "computer", "metadata": {},
                "platform_identifier": "web_player osx 10.15.7;chrome 155.0.0.0;desktop", "client_version": SDK,
                "is_group": false, "is_public": true, "correlation_id": random_id(),
                "capabilities": {
                    "change_volume": true, "enable_play_token": true, "supports_file_media_type": true, "play_token_lost_behavior": "pause",
                    "disable_connect": false, "audio_podcasts": true, "video_playback": true, "manifest_formats": if FAIRPLAY { vec![FILES] } else { vec![FILES, "file_ids_mp4_dual"] },
                    "supports_preferred_media_type": true, "supports_playback_offsets": true, "supports_playback_speed": true
                }
            },
            "outro_endcontent_snooping": false, "connection_id": connection, "client_version": SDK, "volume": volume
        });
        let answer: Value = self.send(|http| http.post(format!("{HOST}/track-playback/v1/devices")).json(&body)).await?.json().await?;
        if let Some(seq) = answer["initial_seq_num"].as_u64() {
            self.connect.machine.send_modify(|machine| machine.seq = seq);
        }
        self.watch(connection).await
    }

    /// Makes the list of devices start coming. It is one more device to Spotify, hidden, or the others
    /// would show this app twice.
    async fn watch(&self, connection: &str) -> Result<()> {
        let url = format!("{HOST}/connect-state/v1/devices/hobs_{}", self.device_id());
        let body = json!({ "member_type": "CONNECT_STATE", "device": { "device_info": {
            "capabilities": { "can_be_player": false, "hidden": true, "needs_full_player_state": true } } } });
        self.send(|http| http.put(&url).header("x-spotify-connection-id", connection).json(&body)).await?;
        self.connect.connection.send_replace(Some(connection.to_owned()));
        Ok(())
    }

    async fn connect_call(self: &Arc<Self>, method: reqwest::Method, path: &str, body: &Value) -> Result<()> {
        self.go_online().await?;
        let connection = self.connect.connection.borrow().clone().unwrap_or_default();
        let url = format!("{HOST}/connect-state/v1/{path}");
        self.send(|http| http.request(method.clone(), &url).header("x-spotify-connection-id", &connection).json(body)).await.map(drop)
    }

    /// Asks another device for something.
    pub async fn command(self: &Arc<Self>, device: &str, command: &Command) -> Result<()> {
        let path = format!("player/command/from/{}/to/{device}", self.device_id());
        match command {
            Command::Volume(volume) => {
                let body = json!({ "volume": (volume.clamp(0.0, 1.0) * 65_535.0) as u32 });
                self.connect_call(reqwest::Method::PUT, &format!("connect/volume/from/{}/to/{device}", self.device_id()), &body).await
            }
            Command::Repeat(repeat) => {
                for (endpoint, on) in [("set_repeating_context", *repeat == Repeat::Context), ("set_repeating_track", *repeat == Repeat::Track)] {
                    let body = json!({ "command": { "endpoint": endpoint, "value": on, "logging_params": { "command_id": random_id() } } });
                    self.connect_call(reqwest::Method::POST, &path, &body).await?;
                }
                Ok(())
            }
            command => self.connect_call(reqwest::Method::POST, &path, &command.body()).await,
        }
    }

    /// Moves what plays to another device.
    pub async fn transfer(self: &Arc<Self>, device: &str, playing: bool) -> Result<()> {
        let body = json!({ "transfer_options": { "restore_paused": if playing { "resume" } else { "restore" } }, "command_id": random_id() });
        self.connect_call(reqwest::Method::POST, &format!("connect/transfer/from/{}/to/{device}", self.device_id()), &body).await
    }

    /// Tells Spotify this device plays `uri`, whose answer comes by the socket.
    async fn claim(self: &Arc<Self>, uri: &str) -> Result<()> {
        let play = Command::Play { context: uri.to_owned(), track: None, position_ms: 0 };
        let own = self.device_id();
        match self.command(&own, &play).await {
            // Spotify forgot this device: come back as a new one.
            Err(Error::Http { status: 404 | 410, .. }) => {
                self.disconnect();
                self.command(&own, &play).await
            }
            result => result,
        }
    }

    /// Forgets which song Spotify has this device on, so the next one claims playback again.
    pub(crate) fn unclaim(&self) {
        self.connect.machine.send_modify(|machine| {
            machine.track.clear();
            machine.next = None;
        });
    }

    async fn file(self: &Arc<Self>, uri: &str) -> Result<String> {
        let known = || self.connect.machine.borrow().files.get(uri).cloned();
        if let Some(file) = known() {
            return Ok(file);
        }
        let _asking = self.connect.asking.lock().await;
        if let Some(file) = known() {
            return Ok(file);
        }
        self.claim(uri).await?;
        let mut machine = self.connect.machine.subscribe();
        match tokio::time::timeout(Duration::from_secs(15), machine.wait_for(|machine| machine.files.contains_key(uri))).await {
            Ok(Ok(machine)) => Ok(machine.files[uri].clone()),
            _ => Err(Error::Data("Spotify gave no audio for this".into())),
        }
    }

    /// Where a song's audio is: its download, or Spotify's servers.
    pub async fn source(self: &Arc<Self>, track: &Track) -> Result<Source> {
        if youtube::owns(&track.uri) {
            return self.youtube_source(track).await;
        }
        // shortcut: Apple's player opens a protected song only over HTTP, so there it never comes from the disk;
        // serve the downloads on this device's own address when the phone is to keep songs.
        let url = match self.downloaded(&track.id).filter(|_| !FAIRPLAY) {
            Some(path) => reqwest::Url::from_file_path(&path).map_err(|()| Error::Data(format!("not a full path: {}", path.display())))?.into(),
            None => self.remote_url(track).await?,
        };
        let playlist = if FAIRPLAY { Some(self.divided(&self.file(&track.uri).await?, &url).await?) } else { None };
        let session = self.session().await?;
        let license_headers = vec![
            ("authorization", format!("Bearer {}", session.access)),
            ("client-token", session.client),
            ("app-platform", "WebPlayer".to_owned()),
            ("spotify-app-version", crate::APP_VERSION.to_owned()),
            ("origin", ORIGIN.to_owned()),
            ("referer", format!("{ORIGIN}/")),
            ("user-agent", BROWSER.to_owned()),
        ];
        Ok(Source { url, license_url: LICENSE_URL, license_headers, playlist })
    }

    async fn divided(&self, file: &str, url: &str) -> Result<String> {
        let table = self.http.get(format!("https://seektables.spotifycdn.com/v1/seektable/{file}")).send().await?;
        let table: Value = table.error_for_status()?.json().await?;
        playlist(file, url, &table).ok_or_else(|| Error::Data("Spotify did not say how this audio is divided".into()))
    }

    pub(crate) async fn remote_url(self: &Arc<Self>, track: &Track) -> Result<String> {
        let file = self.file(&track.uri).await?;
        let url = format!("{HOST}/storage-resolve/v2/files/audio/interactive/{FORMAT}/{file}?version=10000000&product=9&platform=39&alt=json");
        let answer: Value = self.send(|http| http.get(&url)).await?.json().await?;
        text(&answer["cdnurl"][0]).ok_or_else(|| Error::Data("Spotify gave no address for this audio".into()))
    }

    /// Tells Spotify where this device is in a song, which is what other devices show and what
    /// goes into the history. Only what happened is sent: no made-up playback measurements.
    pub(crate) async fn report(self: &Arc<Self>, track: &Track, position_ms: u64, moment: Moment) -> Result<()> {
        if youtube::owns(&track.uri) {
            return Ok(());
        }
        self.go_online().await?;
        if moment == Moment::Loading {
            let mut on_track = false;
            self.connect.machine.send_modify(|machine| {
                if let Some((state, _)) = machine.next.take_if(|(_, uri)| *uri == track.uri) {
                    machine.state = state;
                    machine.track = track.uri.clone();
                }
                on_track = machine.track == track.uri;
            });
            if !on_track {
                self.claim(&track.uri).await?;
                let mut machine = self.connect.machine.subscribe();
                let _ = tokio::time::timeout(Duration::from_secs(5), machine.wait_for(|machine| machine.track == track.uri)).await;
            }
        }
        let mut reference = None;
        self.connect.machine.send_modify(|machine| {
            if machine.track == track.uri && !machine.id.is_empty() {
                machine.seq += 1;
                reference = Some((machine.id.clone(), machine.state.clone(), machine.seq));
            }
        });
        // Spotify already has this device on another song.
        let Some((machine, state, seq)) = reference else { return Ok(()) };
        let still = matches!(moment, Moment::Loading | Moment::Paused);
        let mut body = json!({
            "seq_num": seq,
            "state_ref": { "state_machine_id": machine, "state_id": state, "paused": moment == Moment::Paused },
            "sub_state": { "playback_speed": u8::from(!still), "position": position_ms, "duration": track.duration_ms,
                "media_type": "AUDIO", "bitrate": 128_000, "audio_quality": "HIGH", "format": FORMAT, "is_video_on": false },
            "debug_source": match moment {
                Moment::Loading => "before_track_load",
                Moment::Started => "started_playing",
                Moment::Counted => "played_threshold_reached",
                Moment::Paused => "pause",
                Moment::Resumed => "resume",
                Moment::Finished => "track_data_finalized",
            }
        });
        if moment != Moment::Loading {
            body["previous_position"] = position_ms.into();
        }
        let url = format!("{HOST}/track-playback/v1/devices/{}/state", self.device_id());
        match self.send(|http| http.put(&url).json(&body)).await {
            Ok(answer) => {
                if let Ok(answer) = answer.json::<Value>().await {
                    self.connect.machine.send_modify(|machine| machine.apply(&answer, Some(&track.uri)));
                }
                Ok(())
            }
            Err(error) => {
                // The sequence is off: registering again brings the right one.
                let connection = self.connect.connection.borrow().clone();
                if let (Error::Http { status: 400 | 502, .. }, Some(connection)) = (&error, connection) {
                    self.register(&connection).await?;
                }
                Err(error)
            }
        }
    }
}

/// A song's pieces as an HLS list, from Spotify's table of them. Its key goes by the file's id.
fn playlist(file: &str, url: &str, table: &Value) -> Option<String> {
    let (mut at, scale) = (table["offset"].as_u64()?, table["timescale"].as_f64().filter(|scale| *scale > 0.0)?);
    let (mut pieces, mut start) = (Vec::new(), 0.0);
    for piece in list(&table["segments"]) {
        let (size, end) = (piece["size"].as_u64()?, start + piece["duration"].as_f64()? / scale);
        pieces.push(Piece { from: at, to: (at + size).checked_sub(1)?, start, end });
        (at, start) = (at + size, end);
    }
    let key = format!("#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://{file}\",KEYFORMAT=\"com.apple.streamingkeydelivery\",KEYFORMATVERSIONS=\"1\"\n");
    (!pieces.is_empty()).then(|| mp4::playlist(url, &pieces, &key))
}

/// A message's payloads: objects, JSON as text, or JSON in base64.
fn payloads(message: &Value) -> Vec<Value> {
    use base64::Engine as _;
    list(&message["payloads"])
        .iter()
        .filter_map(|payload| match payload {
            Value::Object(_) => Some(payload.clone()),
            Value::String(text) => serde_json::from_str(text)
                .or_else(|_| serde_json::from_slice(&base64::prelude::BASE64_STANDARD.decode(text).unwrap_or_default()))
                .ok(),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_a_saved_spotify_account_starts_a_background_connection() {
        let data_dir = std::env::temp_dir().join(format!("stopify-background-{:x}", fastrand::u64(..)));
        let engine = Engine::new(crate::Config { data_dir, device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: false }).unwrap();
        let started = || engine.connect.task.lock().unwrap().is_some();
        engine.connect_in_background();
        assert!(!started());

        // Block the first renewal so this never needs a network connection.
        let pending = engine.session.lock().await;
        engine.store.update(|saved| saved.cookies = "sp_dc=synthetic_login_123456789".into()).unwrap();
        engine.connect_in_background();
        assert!(started());
        engine.set_youtube(true).unwrap();
        engine.connect_in_background();
        assert!(!started());
        engine.set_youtube(false).unwrap();
        engine.connect_in_background();
        assert!(started());
        drop(pending);
        engine.sign_out().await.unwrap();
        engine.connect_in_background();
        assert!(!started());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    fn machine() -> Value {
        json!({ "state_machine": { "state_machine_id": "m",
            "tracks": [
                { "metadata": { "uri": "a" }, "manifest": { "file_ids_mp4": [{ "file_id": "fa" }] } },
                { "metadata": {} },
                { "metadata": { "uri": "b" }, "manifest": { "file_ids_mp4": [{ "file_id": "fb" }] } }],
            "states": [
                { "state_id": "s0", "track": 0, "transitions": { "advance": { "state_index": 1 } } },
                { "state_id": "s1", "track": 2, "transitions": {} }] } })
    }

    #[test]
    fn the_machine_follows_the_song_that_plays() {
        let mut state = Machine::default();
        state.apply(&machine(), Some("a"));
        assert_eq!((state.id.as_str(), state.state.as_str(), state.track.as_str()), ("m", "s0", "a"));
        assert_eq!(state.next, Some(("s1".into(), "b".into())));
        assert_eq!((state.files["a"].as_str(), state.files["b"].as_str()), ("fa", "fb"));

        // Spotify points at one state, but this device is on the other song.
        let mut pointed = machine();
        pointed["updated_state_ref"] = json!({ "state_index": 0 });
        state.apply(&pointed, Some("b"));
        assert_eq!((state.state.as_str(), state.track.as_str(), &state.next), ("s1", "b", &None));

        state.apply(&json!({ "cluster": {} }), None);
        assert_eq!(state.state, "s1");
    }

    #[test]
    fn another_edition_of_a_song_is_the_song_that_was_asked_for() {
        let mut linked = machine();
        linked["state_machine"]["tracks"][0]["metadata"] = json!({ "uri": "other", "linked_from_uri": "a" });
        let mut state = Machine::default();
        state.apply(&linked, Some("a"));
        assert_eq!((state.track.as_str(), state.files["a"].as_str()), ("a", "fa"));
        assert!(!state.files.contains_key("other"));
    }

    #[test]
    fn a_song_is_listed_piece_by_piece() {
        let table = json!({ "offset": 100, "timescale": 10, "segments": [{ "size": 50, "duration": 95 }, { "size": 7, "duration": 20 }] });
        let list = playlist("f1", "https://a/f1?x=1", &table).unwrap();
        assert!(list.contains("#EXT-X-TARGETDURATION:10\n") && list.contains("URI=\"skd://f1\""));
        assert!(list.contains("#EXT-X-MAP:URI=\"https://a/f1?x=1\",BYTERANGE=\"100@0\"\n"));
        assert!(list.ends_with(
            "#EXTINF:9.500000,\n#EXT-X-BYTERANGE:50@100\nhttps://a/f1?x=1\n#EXTINF:2.000000,\n#EXT-X-BYTERANGE:7@150\nhttps://a/f1?x=1\n#EXT-X-ENDLIST\n"
        ));
        assert_eq!(playlist("f1", "https://a", &json!({ "offset": 1, "timescale": 10, "segments": [] })), None);
    }

    #[test]
    fn a_cluster_tells_who_plays_and_where() {
        let cluster = Cluster::parse(
            &json!({ "active_device_id": "tv", "devices": {
                    "me": { "device_id": "me", "name": "Z", "device_type": "COMPUTER" },
                    "tv": { "device_id": "tv", "name": "A", "device_type": "TV", "volume": 0, "capabilities": { "can_change_volume": false } } },
                "player_state": { "is_playing": true, "is_paused": true, "position_as_of_timestamp": "1500", "duration": "9000", "timestamp": "5",
                    "next_tracks": [{ "uri": "spotify:track:y" }, { "uri": "spotify:delimiter" }], "track": { "uri": "spotify:track:x", "metadata": { "title": "T", "image_url": "i" } }, "options": { "repeating_context": true } } }),
            "me",
        );
        assert!(cluster.devices[0].own);
        let elsewhere = cluster.elsewhere().unwrap();
        assert_eq!((elsewhere.id.as_str(), elsewhere.volume, elsewhere.can_change_volume), ("tv", 0.0, false));
        let now = cluster.now.unwrap();
        assert_eq!(now.next, ["spotify:track:y"]);
        assert_eq!((now.playing, now.position_ms(), now.repeat, now.cover_url.as_deref()), (false, 1500, Repeat::Context, Some("i")));
    }

    #[test]
    fn commands_are_read_from_every_payload_shape() {
        use base64::Engine as _;
        let encoded = base64::prelude::BASE64_STANDARD.encode(r#"{"command":{"endpoint":"seek_to","value":7}}"#);
        let message = json!({ "payloads": [{ "command": { "endpoint": "pause" } }, encoded, "{\"volume\":65535}", "junk", 3,
            { "command": { "endpoint": "play", "context": { "uri": "spotify:album:a" }, "options": { "skip_to": { "track_uri": "spotify:track:t" }, "seek_to": 4 } } }] });
        let commands: Vec<Command> = payloads(&message).iter().filter_map(Command::parse).collect();
        let play = Command::Play { context: "spotify:album:a".into(), track: Some("spotify:track:t".into()), position_ms: 4 };
        assert_eq!(commands, [Command::Pause, Command::Seek(7), Command::Volume(1.0), play]);
    }
}
