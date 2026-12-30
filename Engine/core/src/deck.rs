//! Fallback remote browser player for tracks that native output does not open (for example previews
//! without sign-in or services without a native path). Its [`Browser`] is only started when `prepare`
//! or `load` is actually asked of it, never during native playback.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;

use crate::models::Track;
use crate::player::{AudioEvent, AudioOutput, OPEN_TIMEOUT};
use crate::service::format_label;
use crate::{Engine, Result, Service, Site};

/// What goes into Deezer's site before its own code. It says how it goes to a function of the browser, `surcoTell`, in a text.
pub const SCRIPT: &str = include_str!("deck.js");
/// A page of the site that is there for anybody, and is light.
pub const PAGE: &str = "https://www.deezer.com/en/channels/explore";

/// How long the browser is waited for.
const PATIENCE: Duration = Duration::from_secs(15);

/// Where the site opens: a Chromium without a window on a computer, and a web view that nobody sees on a phone.
pub trait Browser: Send + 'static {
    /// Opens the page of a site with its script in it, and with its login in the cookie `arl` of Deezer if it is not empty.
    /// Gives what the script says from then on, until the page is gone.
    fn open(&mut self, site: &Site) -> impl Future<Output = Result<mpsc::UnboundedReceiver<String>>> + Send;
    /// Runs some code in the page.
    fn run(&mut self, code: &str) -> Result<()>;
    fn close(&mut self);
    /// Whoever was signed in is not any more, and nothing of theirs stays.
    fn forget(&mut self) {}
}

enum Order {
    /// Opens the page.
    Prepare,
    Load(Value),
    /// What only matters while a page is open.
    Do(&'static str, Value),
    Volume(f32),
}

/// It opens with the first song, or before it if it is told to.
pub struct Deck {
    orders: mpsc::UnboundedSender<Order>,
    loads: AtomicU64,
    open: Arc<AtomicBool>,
    task: AbortHandle,
}

impl Deck {
    /// The events go to [`crate::player::Player::on_audio`].
    pub fn new(browser: impl Browser, engine: Arc<Engine>) -> (Self, mpsc::UnboundedReceiver<AudioEvent>) {
        let ((orders, asked), (events, heard)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        let stage = Stage::new(browser, engine, events);
        let open = stage.open.clone();
        (Self { orders, loads: AtomicU64::new(1), open, task: tokio::spawn(stage.run(asked)).abort_handle() }, heard)
    }

    fn give(&self, order: Order) {
        // It only ends with this.
        let _ = self.orders.send(order);
    }
}

/// What the system shows of a song, where the page tells it: as the metadata of the browser's media session.
fn about(track: &Track) -> Value {
    let artwork: Vec<_> = track.cover_url.iter().map(|cover| json!({ "src": cover })).collect();
    json!({ "title": track.name, "artist": track.artist, "album": track.album, "artwork": artwork })
}

impl AudioOutput for Deck {
    fn prepare(&self) {
        self.give(Order::Prepare);
    }

    fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }

    fn load(&self, track: &Track, position_ms: u64, play: bool) {
        let load = self.loads.fetch_add(1, Ordering::Relaxed);
        self.give(Order::Load(json!({ "id": track.id, "load": load, "position": position_ms, "play": play, "duration": track.duration_ms, "about": about(track) })));
    }

    fn preload(&self, track: &Track) {
        self.give(Order::Do("preload", json!({ "id": track.id, "about": about(track) })));
    }

    fn clear_preload(&self) {
        self.give(Order::Do("clear", json!({})));
    }

    fn play(&self) {
        self.give(Order::Do("play", json!({})));
    }

    fn pause(&self) {
        self.give(Order::Do("pause", json!({})));
    }

    fn seek(&self, position_ms: u64) {
        self.give(Order::Do("seek", json!({ "position": position_ms })));
    }

    fn set_volume(&self, volume: f32) {
        self.give(Order::Volume(volume));
    }
}

impl Drop for Deck {
    fn drop(&mut self) {
        // The browser goes with the task.
        self.task.abort();
    }
}

struct Stage<B> {
    browser: B,
    engine: Arc<Engine>,
    moves: watch::Receiver<()>,
    /// Whose page it is.
    service: Service,
    events: mpsc::UnboundedSender<AudioEvent>,
    /// What the page says, while there is one, and since when.
    said: Option<mpsc::UnboundedReceiver<String>>,
    born: Instant,
    /// The page has its player.
    open: Arc<AtomicBool>,
    /// What plays, with where it is: a page that opens again goes on from there.
    song: Option<Value>,
    /// The one that was given to follow it.
    next: Option<Value>,
    /// What the page asked of some songs: where they are, and pieces of those that are on the disk.
    asked: FuturesUnordered<BoxFuture<'static, (&'static str, Value)>>,
    volume: f32,
}

impl<B: Browser> Stage<B> {
    fn new(browser: B, engine: Arc<Engine>, events: mpsc::UnboundedSender<AudioEvent>) -> Self {
        Self {
            browser,
            moves: engine.moves(),
            service: engine.service(),
            engine,
            events,
            said: None,
            born: Instant::now(),
            open: Arc::default(),
            song: None,
            next: None,
            asked: FuturesUnordered::new(),
            volume: 1.0,
        }
    }

    async fn run(mut self, mut orders: mpsc::UnboundedReceiver<Order>) {
        loop {
            tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => self.obey(order).await,
                    None => return,
                },
                message = async {
                    match &mut self.said {
                        Some(said) => said.recv().await,
                        None => std::future::pending().await,
                    }
                } => match message {
                    Some(message) => self.hear(&message),
                    None => self.fail("the browser that plays the audio closed"),
                },
                Some((what, answer)) = self.asked.next() => self.tell(what, &answer),
                // The engine stays while this does.
                _ = self.moves.changed() => {
                    // Of another account, or of none: what played waits to be asked again.
                    self.close();
                    self.browser.forget();
                    if self.engine.service() != self.service {
                        self.song = None;
                    }
                    if let Some(song) = &mut self.song {
                        song["play"] = json!(false);
                        let _ = self.events.send(AudioEvent::Paused);
                    }
                }
            }
        }
    }

    fn close(&mut self) {
        self.said = None;
        self.next = None;
        self.asked.clear();
        self.open.store(false, Ordering::Relaxed);
        self.browser.close();
    }

    fn fail(&mut self, why: &str) {
        self.close();
        if self.song.is_some() {
            let _ = self.events.send(AudioEvent::Failed(why.into()));
        }
    }

    async fn obey(&mut self, order: Order) {
        match order {
            Order::Prepare if self.said.is_none() => self.start().await,
            Order::Prepare => {}
            Order::Load(song) => {
                self.asked.clear();
                self.next = None;
                self.song = Some(song);
                self.start().await;
            }
            Order::Do(what, how) => {
                let Some(song) = &mut self.song else { return };
                match what {
                    "play" | "pause" => song["play"] = json!(what == "play"),
                    "seek" => song["position"] = how["position"].clone(),
                    "preload" => self.next = Some(how.clone()),
                    "clear" => self.next = None,
                    _ => {}
                }
                if what == "play" && self.said.is_none() {
                    return self.start().await;
                }
                self.tell(what, &how);
            }
            Order::Volume(volume) => {
                self.volume = volume;
                self.tell("volume", &json!({ "volume": volume }));
            }
        }
    }

    /// What plays, in a page that opens for it if there is none.
    async fn start(&mut self) {
        // One that never opened, as without a network, would not do it now. Any other goes on: to open it again would be to
        // begin from nothing.
        if !self.open.load(Ordering::Relaxed) && self.said.is_some() && self.born.elapsed() > OPEN_TIMEOUT {
            self.close();
        }
        if self.said.is_none() {
            self.moves.mark_unchanged();
            let site = self.engine.site();
            self.service = site.service;
            match tokio::time::timeout(PATIENCE, self.browser.open(&site)).await {
                Ok(Ok(said)) => (self.said, self.born) = (Some(said), Instant::now()),
                Ok(Err(error)) => self.fail(&error.to_string()),
                Err(_) => self.fail("the browser did not start"),
            }
        }
        self.begin();
    }

    fn begin(&mut self) {
        if let Some(song) = self.song.clone() {
            self.tell("load", &song);
        }
    }

    /// Once the page is open, which gets the song that is asked for by then.
    fn tell(&mut self, what: &str, how: &Value) {
        if !self.open.load(Ordering::Relaxed) {
            return;
        }
        let mut more;
        let how = if self.service == Service::Deezer && matches!(what, "load" | "preload") {
            // What the account can hear, which the player of Deezer lowers by itself.
            more = how.clone();
            more["quality"] = self.engine.quality_of(Service::Deezer).name().into();
            &more
        } else if self.service == Service::AppleMusic && what == "load" {
            // The songs are of the store of a country, and are not found in another.
            more = how.clone();
            more["storefront"] = self.engine.apple.storefront().into();
            // MusicKit keeps the user token in its own storage, not in the cookie the site reads.
            let login = self.engine.account(Service::AppleMusic, |account| account.login.clone());
            more["token"] = login.strip_prefix("media-user-token=").unwrap_or(&login).to_owned().into();
            &more
        } else {
            how
        };
        if let Err(error) = self.browser.run(&format!("surco.{what}({how})")) {
            log::warn!("the player did not hear {what}: {error}");
        }
    }

    fn hear(&mut self, said: &str) {
        let said: Value = serde_json::from_str(said).unwrap_or_default();
        let number = said["value"].as_u64();
        if said["name"] == "open" {
            self.open.store(true, Ordering::Relaxed);
            self.tell("volume", &json!({ "volume": self.volume }));
            return self.begin();
        }
        // Said by a song that was replaced meanwhile.
        let Some(song) = self.song.as_mut().filter(|song| song["load"] == said["load"]) else { return };
        let known = |id: &Value| id.is_string() && (song["id"] == *id || self.next.as_ref().is_some_and(|next| next["id"] == *id));
        let event = match said["name"].as_str().unwrap_or_default() {
            "buffering" => AudioEvent::Buffering,
            "ready" => AudioEvent::Ready { duration_ms: number },
            "format" => AudioEvent::Format(format_label(said["value"].as_str().unwrap_or_default())),
            "playing" => AudioEvent::Playing,
            "paused" => AudioEvent::Paused,
            "position" => {
                song["position"] = json!(number.unwrap_or(0));
                AudioEvent::Position(number.unwrap_or(0))
            }
            "source" if self.service == Service::Spotify && known(&said["value"]) => {
                let (engine, id) = (self.engine.clone(), said["value"].as_str().unwrap_or_default().to_owned());
                return self.asked.push(Box::pin(async move {
                    let mut source = engine.source(&id).await.unwrap_or_else(|error| json!({ "error": error.to_string() }));
                    source["id"] = json!(id);
                    ("source", source)
                }));
            }
            "advanced" if self.next.as_ref().is_some_and(|next| next["id"] == said["value"]) => {
                let about = self.next.take().map(|mut next| next["about"].take()).unwrap_or_default();
                (song["id"], song["position"], song["about"]) = (said["value"].clone(), json!(0), about);
                AudioEvent::Advanced
            }
            "ended" => AudioEvent::Ended,
            "stalled" => return self.fail(&format!("{} did not resume playback", self.service.name())),
            "failed" => {
                log::warn!("a song failed: {}", said["value"]);
                // Only what is for the user comes as a text.
                let why = said["value"].as_str().map(str::to_owned);
                AudioEvent::Failed(why.unwrap_or_else(|| format!("{} did not play it", self.service.name())))
            }
            "next" => AudioEvent::Next,
            "previous" => AudioEvent::Previous,
            _ => return,
        };
        let _ = self.events.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Page {
        closed: bool,
        told: Vec<String>,
    }

    impl Browser for Page {
        async fn open(&mut self, _: &Site) -> Result<mpsc::UnboundedReceiver<String>> {
            unreachable!("the page is already open")
        }

        fn run(&mut self, code: &str) -> Result<()> {
            self.told.push(code.into());
            Ok(())
        }

        fn close(&mut self) {
            self.closed = true;
        }
    }

    /// With a page that is open.
    fn stage(service: Service) -> (Stage<Page>, mpsc::UnboundedReceiver<AudioEvent>) {
        let data_dir = std::env::temp_dir().join(format!("surco-deck-{:x}", fastrand::u64(..)));
        let engine = Engine::new(crate::Config { data_dir: data_dir.clone(), language: "en".into() }).unwrap();
        engine.choose_service(service).unwrap();
        std::fs::remove_dir_all(data_dir).unwrap();
        let (events, heard) = mpsc::unbounded_channel();
        let mut stage = Stage::new(Page::default(), engine, events);
        stage.said = Some(mpsc::unbounded_channel().1);
        stage.open = Arc::new(true.into());
        (stage, heard)
    }

    #[tokio::test]
    async fn a_slow_page_goes_on_opening_when_the_song_is_tried_again() {
        let (mut stage, _) = stage(Service::Deezer);
        stage.open = Arc::default();
        stage.born = Instant::now() - Duration::from_secs(60);
        stage.obey(Order::Load(json!({ "load": 2 }))).await;
        assert!(!stage.browser.closed && stage.said.is_some() && stage.browser.told.is_empty());
    }

    #[test]
    fn only_the_current_load_can_interrupt_playback_or_restart_the_page() {
        let (mut stage, mut heard) = stage(Service::Deezer);
        stage.song = Some(json!({ "load": 2, "position": 7000 }));
        stage.hear(r#"{"load":1,"name":"buffering"}"#);
        stage.hear(r#"{"load":1,"name":"stalled"}"#);
        assert!(heard.try_recv().is_err());
        assert!(!stage.browser.closed);

        stage.hear(r#"{"load":2,"name":"buffering"}"#);
        assert_eq!(heard.try_recv().unwrap(), AudioEvent::Buffering);
        stage.hear(r#"{"load":2,"name":"stalled"}"#);
        assert_eq!(heard.try_recv().unwrap(), AudioEvent::Failed("Deezer did not resume playback".into()));
        assert!(stage.browser.closed && !stage.open.load(Ordering::Relaxed) && stage.said.is_none());
        assert_eq!(stage.song.unwrap()["position"], 7000);
    }

    #[tokio::test]
    async fn only_spotify_asks_for_its_source_and_only_of_the_songs_in_the_player() {
        let (mut stage, _) = stage(Service::Deezer);
        stage.song = Some(json!({ "load": 1, "id": "8" }));
        stage.hear(r#"{"load":1,"name":"source","value":"8"}"#);
        stage.hear(r#"{"load":1,"name":"source","value":"9"}"#);
        stage.obey(Order::Do("preload", json!({ "id": "9" }))).await;
        stage.hear(r#"{"load":1,"name":"source","value":"9"}"#);
        // Deezer's player finds its places by itself.
        assert!(stage.asked.is_empty());
        assert_eq!(stage.browser.told.iter().filter(|told| told.starts_with("source")).count(), 0);
    }

    #[tokio::test]
    async fn the_page_is_told_why_a_song_has_no_audio_and_the_one_that_follows_takes_its_place() {
        let (mut stage, mut heard) = stage(Service::Spotify);
        stage.song = Some(json!({ "load": 1, "id": "a", "about": "A" }));
        stage.obey(Order::Do("preload", json!({ "id": "b", "about": "B" }))).await;
        // Nobody signed in.
        stage.hear(r#"{"load":1,"name":"source","value":"b"}"#);
        let (what, source) = stage.asked.next().await.unwrap();
        assert!(what == "source" && source["id"] == "b" && source["error"].is_string());
        stage.hear(r#"{"load":1,"name":"failed","value":{"error":"TypeError"}}"#);
        assert_eq!(heard.try_recv().unwrap(), AudioEvent::Failed("Spotify did not play it".into()));

        stage.hear(r#"{"load":1,"name":"advanced","value":"b"}"#);
        let song = stage.song.unwrap();
        assert_eq!((&song["id"], &song["about"]), (&json!("b"), &json!("B")));
    }
}
