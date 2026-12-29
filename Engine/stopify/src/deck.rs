//! What plays: Deezer's own web player, with the login of the user.
//!
//! Its audio is ciphered with a key that only that player has, so it is that player who plays it. This says what, and hears
//! how it goes. Where the site opens is a [`Browser`] of each system.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;

use crate::Result;
use crate::models::Track;
use crate::player::{AudioEvent, AudioOutput, OPEN_TIMEOUT};

/// What goes into the site before its own code. It says how it goes to a function of the browser, `surcoTell`, in a text.
pub const SCRIPT: &str = include_str!("deck.js");
/// A page of the site that is there for anybody, and is light.
pub const PAGE: &str = "https://www.deezer.com/en/channels/explore";

/// How long the browser is waited for.
const PATIENCE: Duration = Duration::from_secs(15);

/// Where the site opens: a Chromium without a window on a computer, and a web view that nobody sees on a phone.
pub trait Browser: Send + 'static {
    /// Opens [`PAGE`] with [`SCRIPT`] in it, and with this login in the cookie `arl` if it is not empty. Gives what the script
    /// says from then on, until the page is gone.
    fn open(&mut self, login: &str) -> impl Future<Output = Result<mpsc::UnboundedReceiver<String>>> + Send;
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
    pub fn new(browser: impl Browser, login: watch::Receiver<String>) -> (Self, mpsc::UnboundedReceiver<AudioEvent>) {
        let ((orders, asked), (events, heard)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        let open = Arc::<AtomicBool>::default();
        let stage = Stage { browser, login, events, said: None, born: Instant::now(), open: open.clone(), song: None, volume: 1.0 };
        (Self { orders, loads: AtomicU64::new(1), open, task: tokio::spawn(stage.run(asked)).abort_handle() }, heard)
    }

    fn give(&self, order: Order) {
        // It only ends with this.
        let _ = self.orders.send(order);
    }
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
        self.give(Order::Load(json!({ "id": track.id, "load": load, "position": position_ms, "play": play })));
    }

    fn preload(&self, track: &Track) {
        self.give(Order::Do("preload", json!({ "id": track.id })));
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
    login: watch::Receiver<String>,
    events: mpsc::UnboundedSender<AudioEvent>,
    /// What the page says, while there is one, and since when.
    said: Option<mpsc::UnboundedReceiver<String>>,
    born: Instant,
    /// The page has its player.
    open: Arc<AtomicBool>,
    /// What plays, with where it is: a page that opens again goes on from there.
    song: Option<Value>,
    volume: f32,
}

impl<B: Browser> Stage<B> {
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
                changed = self.login.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    // Of another account, or of none: what played waits to be asked again.
                    self.close();
                    self.browser.forget();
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
                self.song = Some(song);
                self.start().await;
            }
            Order::Do(what, how) => {
                let Some(song) = &mut self.song else { return };
                match what {
                    "play" | "pause" => song["play"] = json!(what == "play"),
                    "seek" => song["position"] = how["position"].clone(),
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
            let login = self.login.borrow_and_update().clone();
            match tokio::time::timeout(PATIENCE, self.browser.open(&login)).await {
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
        if self.open.load(Ordering::Relaxed)
            && let Err(error) = self.browser.run(&format!("surco.{what}({how})"))
        {
            log::warn!("Deezer's player did not hear {what}: {error}");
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
        let event = match said["name"].as_str().unwrap_or_default() {
            "buffering" => AudioEvent::Buffering,
            "ready" => AudioEvent::Ready { duration_ms: number },
            "playing" => AudioEvent::Playing,
            "paused" => AudioEvent::Paused,
            "position" => {
                song["position"] = json!(number.unwrap_or(0));
                AudioEvent::Position(number.unwrap_or(0))
            }
            "advanced" => {
                (song["id"], song["position"]) = (said["value"].clone(), json!(0));
                AudioEvent::Advanced
            }
            "ended" => AudioEvent::Ended,
            "stalled" => return self.fail("Deezer did not resume playback"),
            "failed" => AudioEvent::Failed("Deezer did not play it".into()),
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

    struct Page {
        closed: bool,
    }

    impl Browser for Page {
        async fn open(&mut self, _: &str) -> Result<mpsc::UnboundedReceiver<String>> {
            unreachable!("the page is already open")
        }

        fn run(&mut self, _: &str) -> Result<()> {
            unreachable!("only listening for events")
        }

        fn close(&mut self) {
            self.closed = true;
        }
    }

    #[tokio::test]
    async fn a_slow_page_goes_on_opening_when_the_song_is_tried_again() {
        let mut stage = Stage {
            browser: Page { closed: false },
            login: watch::channel(String::new()).1,
            events: mpsc::unbounded_channel().0,
            said: Some(mpsc::unbounded_channel().1),
            born: Instant::now() - Duration::from_secs(60),
            open: Arc::default(),
            song: None,
            volume: 1.0,
        };
        stage.obey(Order::Load(json!({ "load": 2 }))).await;
        assert!(!stage.browser.closed && stage.said.is_some());
    }

    #[test]
    fn only_the_current_load_can_interrupt_playback_or_restart_the_page() {
        let (events, mut heard) = mpsc::unbounded_channel();
        let mut stage = Stage {
            browser: Page { closed: false },
            login: watch::channel(String::new()).1,
            events,
            said: Some(mpsc::unbounded_channel().1),
            born: Instant::now(),
            open: Arc::new(true.into()),
            song: Some(json!({ "load": 2, "position": 7000 })),
            volume: 0.4,
        };
        stage.hear(r#"{"load":1,"name":"buffering"}"#);
        stage.hear(r#"{"load":1,"name":"stalled"}"#);
        assert!(heard.try_recv().is_err());
        assert!(!stage.browser.closed);

        stage.hear(r#"{"load":2,"name":"buffering"}"#);
        assert_eq!(heard.try_recv().unwrap(), AudioEvent::Buffering);
        stage.hear(r#"{"load":2,"name":"stalled"}"#);
        assert!(matches!(heard.try_recv().unwrap(), AudioEvent::Failed(_)));
        assert!(stage.browser.closed && !stage.open.load(Ordering::Relaxed) && stage.said.is_none());
        assert_eq!(stage.song.unwrap()["position"], 7000);
    }
}
