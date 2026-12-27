//! The player: takes what the user asks, drives the platform's audio and tells Spotify.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::AbortHandle;

use crate::connect::{Command, Moment, NowPlaying, Repeat, Source};
use crate::models::Track;
use crate::queue::Queue;
use crate::{Engine, Error, Result};

/// How long before the end the next song is loaded.
const PRELOAD_MS: u64 = 30_000;
/// What has to be heard of a song that broke and was loaded again before that is done once more.
const MENDED_MS: u64 = 10_000;
/// A song still loading after this is tried again.
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
/// Spotify can still name the device that played before for this long after one starts here.
const TAKEOVER_GRACE: Duration = Duration::from_secs(6);

/// The platform's audio, with its DRM module: ExoPlayer on Android, for one.
///
/// It tells what happens through [`Player::on_audio`], and must not call it from inside these.
pub trait AudioOutput: Send + Sync + 'static {
    /// Replaces whatever is there with this song, from `position_ms`, and plays it once it can if
    /// `play`. Every later event is of this song.
    fn load(&self, source: Source, track: &Track, position_ms: u64, play: bool);
    /// Has a song ready to follow the current one without a gap.
    fn preload(&self, source: Source, track: &Track);
    fn clear_preload(&self);
    fn play(&self);
    fn pause(&self);
    fn seek(&self, position_ms: u64);
    /// 0 to 1.
    fn set_volume(&self, volume: f32);
}

/// So that the app can keep it too, for what else it does.
impl<T: AudioOutput + ?Sized> AudioOutput for Arc<T> {
    fn load(&self, source: Source, track: &Track, position_ms: u64, play: bool) {
        (**self).load(source, track, position_ms, play);
    }
    fn preload(&self, source: Source, track: &Track) {
        (**self).preload(source, track);
    }
    fn clear_preload(&self) {
        (**self).clear_preload();
    }
    fn play(&self) {
        (**self).play();
    }
    fn pause(&self) {
        (**self).pause();
    }
    fn seek(&self, position_ms: u64) {
        (**self).seek(position_ms);
    }
    fn set_volume(&self, volume: f32) {
        (**self).set_volume(volume);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AudioEvent {
    Buffering,
    /// The song can play; its length, when the audio tells it.
    Ready { duration_ms: Option<u64> },
    Playing,
    Paused,
    /// Sent about twice a second while it plays.
    Position(u64),
    /// The preloaded song started by itself.
    Advanced,
    /// The song ended and nothing was preloaded.
    Ended,
    Failed(String),
    /// The desktop's media keys.
    Next,
    Previous,
}

#[derive(Clone, Debug, Default)]
pub struct PlayerState {
    pub track: Option<Track>,
    /// It sounds, or will as soon as it has loaded.
    pub playing: bool,
    pub buffering: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub error: Option<String>,
    pub upcoming: Vec<Track>,
    /// 0 to 1, whoever set it.
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: bool,
    pub autoplay: bool,
}

#[derive(Default)]
struct Tasks {
    load: Option<AbortHandle>,
    preload: Option<AbortHandle>,
    fill: Option<AbortHandle>,
}

enum Phase {
    /// The output still has the song before, whose events no longer matter.
    Waiting,
    /// A failed attempt goes back to the loader. Only its final failure belongs in PlayerState.
    Loading(oneshot::Sender<Option<String>>),
    On,
}

struct Progress {
    phase: Phase,
    /// It broke while it was heard, and was loaded again from there.
    mended: bool,
    /// Milliseconds really heard of this song: a jump forward does not count.
    heard: u64,
    last: u64,
    started: Instant,
}

pub struct Player {
    engine: Arc<Engine>,
    output: Box<dyn AudioOutput>,
    state: watch::Sender<PlayerState>,
    queue: Mutex<Queue>,
    tasks: Mutex<Tasks>,
    progress: Mutex<Progress>,
    /// Sent one at a time and in order, as each answer changes what the next one says.
    reports: mpsc::UnboundedSender<(Track, u64, Moment)>,
}

impl Player {
    pub fn new(engine: Arc<Engine>, output: impl AudioOutput) -> Arc<Self> {
        let (reports, mut pending) = mpsc::unbounded_channel::<(Track, u64, Moment)>();
        let reporter = engine.clone();
        tokio::spawn(async move {
            while let Some((track, position, moment)) = pending.recv().await {
                if let Err(error) = reporter.report(&track, position, moment).await {
                    log::warn!("{moment:?} not reported: {error}");
                }
            }
        });
        let mut queue = Queue::default();
        queue.autoplay = true;
        let player = Arc::new(Self {
            output: Box::new(output),
            state: watch::Sender::new(PlayerState { volume: 1.0, autoplay: true, ..PlayerState::default() }),
            queue: Mutex::new(queue),
            tasks: Mutex::default(),
            progress: Mutex::new(Progress { phase: Phase::Waiting, mended: false, heard: 0, last: 0, started: Instant::now() }),
            reports,
            engine,
        });
        tokio::spawn(Self::obey(Arc::downgrade(&player), player.engine.commands()));
        tokio::spawn(Self::yield_to_others(Arc::downgrade(&player), player.engine.cluster()));
        player
    }

    pub fn state(&self) -> watch::Receiver<PlayerState> {
        self.state.subscribe()
    }

    // What the user asks. While another device plays, the ones it understands go to it.

    /// Plays a song on its own; similar ones follow.
    pub fn play_track(self: &Arc<Self>, track: Track) {
        self.queue.lock().unwrap().choose(track.clone());
        self.start(track, 0);
    }

    /// Plays an album, a playlist or any list from one of its songs, or in random order.
    pub fn play_list(self: &Arc<Self>, tracks: Vec<Track>, start: Option<usize>) {
        let first = self.queue.lock().unwrap().set(tracks, start);
        if let Some(first) = first {
            self.start(first, 0);
        }
    }

    pub fn toggle(self: &Arc<Self>) {
        let elsewhere = self.elsewhere();
        let playing = elsewhere.as_ref().map_or_else(|| self.state.borrow().playing, |(_, now)| now.as_ref().is_some_and(|now| now.playing));
        if playing { self.pause() } else { self.resume() }
    }

    pub fn pause(self: &Arc<Self>) {
        if !self.tell(Command::Pause) {
            self.want(false);
        }
    }

    pub fn resume(self: &Arc<Self>) {
        if self.tell(Command::Resume) {
            return;
        }
        // A song that failed to load has nothing to go on with.
        let failed = {
            let state = self.state.borrow();
            state.track.clone().filter(|_| state.error.is_some()).map(|track| (track, state.position_ms))
        };
        match failed {
            Some((track, position)) => self.start(track, position),
            None => self.want(true),
        }
    }

    fn want(&self, play: bool) {
        let (on, waiting) = {
            let progress = self.progress.lock().unwrap();
            (matches!(progress.phase, Phase::On), matches!(progress.phase, Phase::Waiting))
        };
        if !on {
            self.state.send_modify(|state| state.playing = play);
        }
        if !waiting {
            if play { self.output.play() } else { self.output.pause() }
        }
    }

    pub fn next(self: &Arc<Self>) {
        if !self.tell(Command::Next) {
            self.advance();
        }
    }

    /// The previous song, or the start of this one when it is past its third second.
    pub fn previous(self: &Arc<Self>) {
        if self.tell(Command::Previous) {
            return;
        }
        let back = if self.state.borrow().position_ms > 3000 { None } else { self.queue.lock().unwrap().back() };
        match back {
            Some(track) => self.start(track, 0),
            None => self.seek(0),
        }
    }

    pub fn seek(self: &Arc<Self>, position_ms: u64) {
        if !self.tell(Command::Seek(position_ms)) {
            self.jump(position_ms);
        }
    }

    pub fn set_volume(self: &Arc<Self>, volume: f32) {
        if !self.tell(Command::Volume(volume)) {
            self.sound_at(volume);
        }
    }

    fn sound_at(&self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        self.output.set_volume(volume);
        self.engine.set_own_volume(volume);
        self.state.send_modify(|state| state.volume = volume);
    }

    pub fn set_shuffle(self: &Arc<Self>, on: bool) {
        if !self.tell(Command::Shuffle(on)) {
            self.edit(|queue| queue.set_shuffle(on));
        }
    }

    /// Repeats the current song.
    pub fn set_repeat(self: &Arc<Self>, on: bool) {
        if !self.tell(Command::Repeat(if on { Repeat::Track } else { Repeat::Off })) {
            self.edit(|queue| queue.repeat = on);
        }
    }

    /// Whether similar songs follow when the queue runs out.
    pub fn set_autoplay(self: &Arc<Self>, on: bool) {
        self.edit(|queue| queue.autoplay = on);
    }

    pub fn play_next(self: &Arc<Self>, track: Track) {
        self.edit(|queue| queue.play_next(track));
    }

    pub fn enqueue(self: &Arc<Self>, track: Track) {
        if !self.tell(Command::Enqueue(track.uri.clone())) {
            self.edit(|queue| queue.enqueue(track));
        }
    }

    /// Plays the song at this place of `upcoming`, leaving out those before it.
    pub fn skip_to(self: &Arc<Self>, at: usize) {
        let track = self.queue.lock().unwrap().skip_to(at);
        if let Some(track) = track {
            self.start(track, 0);
        }
    }

    /// Takes out the song at this place of `upcoming`.
    pub fn remove_upcoming(self: &Arc<Self>, at: usize) {
        self.edit(|queue| queue.remove(at));
    }

    pub fn move_upcoming(self: &Arc<Self>, from: usize, to: usize) {
        self.edit(|queue| queue.move_to(from, to));
    }

    /// Moves playback to a device of [`Engine::cluster`], this one included.
    pub async fn play_on(self: &Arc<Self>, device: &str) -> Result<()> {
        let elsewhere = self.elsewhere();
        if device != self.engine.device_id() {
            let playing = elsewhere.as_ref().map_or_else(|| self.state.borrow().playing, |(_, now)| now.as_ref().is_some_and(|now| now.playing));
            self.engine.transfer(device, playing).await?;
            self.engine.unclaim();
            self.want(false);
            return Ok(());
        }
        let Some((other, now)) = elsewhere else { return Ok(()) };
        let Some(now) = now else { return Ok(()) };
        let position = now.position_ms();
        if now.playing {
            self.engine.command(&other, &Command::Pause).await?;
        }
        let track = self.look_up(&now.uri).await.unwrap_or_else(|_| Track {
            id: crate::parse::id(&now.uri).to_owned(),
            uri: now.uri,
            name: now.title,
            artist: now.artist,
            cover_url: now.cover_url,
            duration_ms: now.duration_ms,
            playable: true,
            ..Track::default()
        });
        self.engine.unclaim();
        self.queue.lock().unwrap().choose(track.clone());
        self.start(track, position);
        Ok(())
    }

    // What the platform's audio tells.

    pub fn on_audio(self: &Arc<Self>, event: AudioEvent) {
        let attempt = {
            let mut progress = self.progress.lock().unwrap();
            match (&progress.phase, &event) {
                (Phase::Waiting, _) => return,
                (Phase::Loading(_), AudioEvent::Ready { .. }) => Some(std::mem::replace(&mut progress.phase, Phase::On)),
                (Phase::Loading(_), AudioEvent::Failed(_)) => Some(std::mem::replace(&mut progress.phase, Phase::Waiting)),
                _ => None,
            }
        };
        match event {
            AudioEvent::Buffering => self.state.send_modify(|state| state.buffering = true),
            AudioEvent::Ready { duration_ms } => {
                self.state.send_modify(|state| {
                    state.buffering = false;
                    state.duration_ms = duration_ms.unwrap_or(state.duration_ms);
                });
                if let Some(Phase::Loading(done)) = attempt {
                    let _ = done.send(None);
                }
            }
            AudioEvent::Playing => self.set_playing(true),
            AudioEvent::Paused => self.set_playing(false),
            AudioEvent::Position(position) => self.moved(position),
            AudioEvent::Next => self.next(),
            AudioEvent::Previous => self.previous(),
            AudioEvent::Failed(error) => {
                if let Some(track) = self.state.borrow().track.as_ref().filter(|track| crate::youtube::owns(&track.uri)) {
                    self.engine.streams.forget(&track.id);
                }
                if let Some(Phase::Loading(done)) = attempt {
                    let _ = done.send(Some(error));
                } else if !self.mend() {
                    self.state.send_modify(|state| (state.playing, state.buffering, state.error) = (false, false, Some(error)));
                }
            }
            AudioEvent::Ended => {
                self.finished();
                let (repeat, current) = {
                    let queue = self.queue.lock().unwrap();
                    (queue.repeat, queue.current.clone())
                };
                match current.filter(|_| repeat) {
                    Some(track) => self.start(track, 0),
                    None => {
                        self.state.send_modify(|state| state.playing = false);
                        self.advance();
                    }
                }
            }
            AudioEvent::Advanced => {
                self.finished();
                let next = self.queue.lock().unwrap().advance();
                if let Some(track) = next {
                    self.tasks.lock().unwrap().preload = None;
                    self.show(&track, 0, Phase::On);
                    self.begun(track);
                }
            }
        }
    }

    /// Loads the song again from where it was, with a new address: the old one may have expired during a long pause, or the
    /// network changed. Not over and over: before the next time some of it has to be heard.
    fn mend(self: &Arc<Self>) -> bool {
        let can = {
            let progress = self.progress.lock().unwrap();
            !progress.mended || progress.heard >= MENDED_MS
        };
        let state = self.state.borrow().clone();
        let Some(track) = state.track.filter(|_| can && state.playing) else { return false };
        self.start(track, state.position_ms);
        self.progress.lock().unwrap().mended = true;
        true
    }

    fn set_playing(&self, playing: bool) {
        let was = self.state.send_replace_playing(playing);
        let state = self.state.borrow();
        // The start of a song is reported when it loads.
        if let Some(track) = state.track.clone().filter(|_| was != playing && self.progress.lock().unwrap().heard > 0) {
            let moment = if playing { Moment::Resumed } else { Moment::Paused };
            let _ = self.reports.send((track, state.position_ms, moment));
        }
    }

    fn moved(self: &Arc<Self>, position: u64) {
        self.state.send_modify(|state| state.position_ms = position);
        let (before, heard) = {
            let mut progress = self.progress.lock().unwrap();
            let step = position.saturating_sub(progress.last);
            let before = progress.heard;
            progress.last = position;
            if step <= 2000 {
                progress.heard += step;
            }
            (before, progress.heard)
        };
        let (track, duration) = {
            let state = self.state.borrow();
            (state.track.clone(), state.duration_ms)
        };
        let Some(track) = track else { return };
        for (point, moment) in [(1000, Moment::Started), (30_000, Moment::Counted)] {
            if before < point && point <= heard {
                let _ = self.reports.send((track.clone(), position, moment));
            }
        }
        if duration > 0 && position + PRELOAD_MS >= duration {
            self.preload();
        }
    }

    fn finished(&self) {
        let state = self.state.borrow();
        if let Some(track) = state.track.clone() {
            let _ = self.reports.send((track, state.duration_ms, Moment::Finished));
        }
    }

    // How a song starts.

    fn advance(self: &Arc<Self>) {
        let next = self.queue.lock().unwrap().advance();
        if let Some(track) = next {
            return self.start(track, 0);
        }
        let player = self.clone();
        tokio::spawn(async move {
            player.fill().await;
            let next = player.queue.lock().unwrap().advance();
            if let Some(track) = next {
                player.start(track, 0);
            }
        });
    }

    fn start(self: &Arc<Self>, track: Track, position_ms: u64) {
        self.drop_preload();
        // Only the last song asked for goes on loading. The old one is stopped before the new one shows.
        let mut tasks = self.tasks.lock().unwrap();
        if let Some(old) = tasks.load.take() {
            old.abort();
        }
        self.show(&track, position_ms, Phase::Waiting);
        self.output.pause();
        tasks.load = Some(tokio::spawn(self.clone().load(track)).abort_handle());
    }

    fn show(&self, track: &Track, position_ms: u64, phase: Phase) {
        let buffering = !matches!(phase, Phase::On);
        *self.progress.lock().unwrap() = Progress { phase, mended: false, heard: 0, last: position_ms, started: Instant::now() };
        let queue = self.queue.lock().unwrap();
        self.state.send_modify(|state| {
            state.track = Some(track.clone());
            state.buffering = buffering;
            state.playing = true;
            state.position_ms = position_ms;
            state.duration_ms = track.duration_ms;
            state.error = None;
            state.upcoming = queue.upcoming();
        });
    }

    async fn load(self: Arc<Self>, track: Track) {
        let mut failure = String::new();
        let youtube = crate::youtube::owns(&track.uri);
        let attempts = if youtube { 2 } else { 3 };
        for attempt in 0..attempts {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(600)).await;
            }
            let source = match self.engine.source(&track).await {
                Ok(source) => source,
                Err(error) => {
                    failure = error.to_string();
                    if matches!(error, Error::Auth(_)) || (youtube && !crate::youtube::retryable(&error)) {
                        break;
                    }
                    continue;
                }
            };
            self.state.send_modify(|state| (state.buffering, state.error) = (true, None));
            // Read now, as the user may have paused or moved meanwhile.
            let (play, from) = {
                let state = self.state.borrow();
                (state.playing, state.position_ms)
            };
            let (done, result) = oneshot::channel();
            self.progress.lock().unwrap().phase = Phase::Loading(done);
            self.output.load(source, &track, from, play);
            failure = match tokio::time::timeout(LOAD_TIMEOUT, result).await {
                Ok(Ok(None)) => return self.begun(track),
                Ok(Ok(Some(error))) => error,
                // The user picked another song.
                Ok(Err(_)) => return,
                Err(_) => {
                    self.progress.lock().unwrap().phase = Phase::Waiting;
                    if youtube {
                        self.engine.streams.forget(&track.id);
                    }
                    "the song took too long to load".into()
                }
            };
        }
        self.output.pause();
        self.state.send_modify(|state| (state.playing, state.buffering, state.error) = (false, false, Some(failure)));
    }

    /// A song is on: it goes into the history, Spotify is told and the queue is kept full.
    fn begun(self: &Arc<Self>, track: Track) {
        if let Err(error) = self.engine.record_play(&track) {
            log::warn!("history not saved: {error}");
        }
        let _ = self.reports.send((track, 0, Moment::Loading));
        self.keep_full();
    }

    fn jump(&self, position_ms: u64) {
        let waiting = {
            let mut progress = self.progress.lock().unwrap();
            progress.last = position_ms;
            matches!(progress.phase, Phase::Waiting)
        };
        self.state.send_modify(|state| state.position_ms = position_ms);
        if !waiting {
            self.output.seek(position_ms);
        }
    }

    // The queue.

    fn edit(self: &Arc<Self>, change: impl FnOnce(&mut Queue)) {
        change(&mut self.queue.lock().unwrap());
        // The next song may be another now.
        self.drop_preload();
        self.publish();
        self.keep_full();
    }

    fn publish(&self) {
        let queue = self.queue.lock().unwrap();
        self.state.send_modify(|state| {
            state.upcoming = queue.upcoming();
            (state.shuffle, state.repeat, state.autoplay) = (queue.shuffle, queue.repeat, queue.autoplay);
        });
    }

    fn keep_full(self: &Arc<Self>) {
        let player = self.clone();
        let task = tokio::spawn(async move { player.fill().await }).abort_handle();
        if let Some(old) = self.tasks.lock().unwrap().fill.replace(task) {
            old.abort();
        }
    }

    /// Adds similar songs when few are left.
    async fn fill(&self) {
        let (track, skip) = {
            let queue = self.queue.lock().unwrap();
            let Some(track) = queue.low().cloned() else { return };
            let recent = self.engine.history();
            let skip: HashSet<String> = queue.around().chain(recent.iter().take(30)).map(|track| track.uri.clone()).collect();
            (track, skip)
        };
        match self.engine.autoplay(&track, &skip).await {
            Ok(tracks) => {
                let mut queue = self.queue.lock().unwrap();
                if queue.low() == Some(&track) {
                    queue.add_auto(tracks);
                    drop(queue);
                    self.publish();
                }
            }
            Err(error) => log::warn!("no similar songs: {error}"),
        }
    }

    fn preload(self: &Arc<Self>) {
        let mut tasks = self.tasks.lock().unwrap();
        if tasks.preload.is_some() || self.elsewhere().is_some() {
            return;
        }
        let mut queue = self.queue.lock().unwrap();
        if queue.repeat {
            return;
        }
        let Some(track) = queue.next().cloned() else { return };
        let player = self.clone();
        tasks.preload = Some(
            tokio::spawn(async move {
                match player.engine.source(&track).await {
                    Ok(source) => player.output.preload(source, &track),
                    // It is loaded again when its turn comes.
                    Err(error) => log::warn!("next song not ready: {error}"),
                }
            })
            .abort_handle(),
        );
    }

    fn drop_preload(&self) {
        if let Some(task) = self.tasks.lock().unwrap().preload.take() {
            task.abort();
            self.output.clear_preload();
        }
    }

    // The other devices.

    /// The device that plays, when it is another, and what it plays.
    fn elsewhere(&self) -> Option<(String, Option<NowPlaying>)> {
        let cluster = self.engine.cluster();
        let cluster = cluster.borrow();
        cluster.elsewhere().map(|device| (device.id.clone(), cluster.now.clone()))
    }

    /// Sends a command to the device that plays. False when that is this one.
    fn tell(self: &Arc<Self>, command: Command) -> bool {
        let Some((device, _)) = self.elsewhere() else { return false };
        let engine = self.engine.clone();
        tokio::spawn(async move {
            if let Err(error) = engine.command(&device, &command).await {
                log::warn!("{command:?} not sent: {error}");
            }
        });
        true
    }

    async fn look_up(&self, uri: &str) -> Result<Track> {
        self.engine.tracks(&[uri.to_owned()]).await?.pop().ok_or_else(|| Error::Data("song not found".into()))
    }

    /// Stops here when another device starts, so two never play at once.
    async fn yield_to_others(player: Weak<Self>, mut cluster: watch::Receiver<crate::connect::Cluster>) {
        while cluster.changed().await.is_ok() {
            let other = cluster.borrow_and_update().elsewhere().is_some();
            let Some(player) = player.upgrade() else { return };
            let settled = player.progress.lock().unwrap().started.elapsed() > TAKEOVER_GRACE;
            if other && settled && player.state.borrow().playing {
                player.want(false);
            }
        }
    }

    /// Does what other devices ask of this one.
    async fn obey(player: Weak<Self>, mut commands: broadcast::Receiver<Command>) {
        loop {
            let command = match commands.recv().await {
                Ok(command) => command,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            let Some(player) = player.upgrade() else { return };
            match command {
                Command::Pause => player.want(false),
                Command::Resume => player.want(true),
                Command::Next => player.advance(),
                Command::Previous => {
                    // Taken out first: `start` locks the queue too.
                    let back = player.queue.lock().unwrap().back();
                    match back {
                        Some(track) => player.start(track, 0),
                        None => player.jump(0),
                    }
                }
                Command::Seek(position) => player.jump(position),
                Command::Volume(volume) => player.sound_at(volume),
                Command::Play { context, track, position_ms } => {
                    if let Err(error) = player.play_context(&context, track.as_deref(), position_ms).await {
                        log::warn!("could not play what another device asked: {error}");
                    }
                }
                // Not sent to a device like this one.
                Command::Shuffle(_) | Command::Repeat(_) | Command::Enqueue(_) => {}
            }
        }
    }

    async fn play_context(self: &Arc<Self>, context: &str, track: Option<&str>, position_ms: u64) -> Result<()> {
        let tracks = if context.contains(":album:") {
            self.engine.album(context).await?.tracks
        } else if context.contains(":playlist:") {
            self.engine.playlist(context).await?.tracks
        } else {
            vec![self.look_up(track.unwrap_or(context)).await?]
        };
        self.engine.unclaim();
        let start = track.and_then(|uri| tracks.iter().position(|track| track.uri == uri)).unwrap_or(0);
        let first = self.queue.lock().unwrap().set(tracks, Some(start));
        if let Some(first) = first {
            self.start(first, position_ms);
        }
        Ok(())
    }
}

trait SetPlaying {
    fn send_replace_playing(&self, playing: bool) -> bool;
}

impl SetPlaying for watch::Sender<PlayerState> {
    /// Gives whether it played before.
    fn send_replace_playing(&self, playing: bool) -> bool {
        let mut was = false;
        self.send_modify(|state| {
            was = std::mem::replace(&mut state.playing, playing);
            state.buffering &= !playing;
        });
        was
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes down what the player asks of it.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Vec<String>>>);

    impl Fake {
        fn note(&self, call: String) {
            self.0.lock().unwrap().push(call);
        }

        async fn until(&self, call: &str) {
            let seen = async {
                while !self.0.lock().unwrap().iter().any(|seen| seen == call) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            let result = tokio::time::timeout(Duration::from_secs(5), seen).await;
            assert!(result.is_ok(), "no {call} in {:?}", self.0.lock().unwrap());
        }
    }

    impl AudioOutput for Fake {
        fn load(&self, source: Source, track: &Track, position_ms: u64, play: bool) {
            assert!(source.url.starts_with("file://") && source.url.ends_with("audio.mp4"));
            self.note(format!("load {} {position_ms} {play}", track.id));
        }
        fn preload(&self, _: Source, track: &Track) {
            self.note(format!("preload {}", track.id));
        }
        fn clear_preload(&self) {
            self.note("clear".into());
        }
        fn play(&self) {
            self.note("play".into());
        }
        fn pause(&self) {
            self.note("pause".into());
        }
        fn seek(&self, position_ms: u64) {
            self.note(format!("seek {position_ms}"));
        }
        fn set_volume(&self, _: f32) {}
    }

    /// A player whose songs `a`, `b` and `c` are downloaded, so nothing goes to the network.
    fn player(name: &str) -> (Arc<Player>, Fake, Vec<Track>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("stopify-player-{name}-{}", std::process::id()));
        let tracks: Vec<Track> = ["a", "b", "c"]
            .iter()
            .map(|id| Track { id: (*id).into(), uri: format!("spotify:track:{id}"), name: (*id).into(), duration_ms: 100_000, playable: true, ..Track::default() })
            .collect();
        for track in &tracks {
            let folder = dir.join("downloads").join(&track.id);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("audio.mp4"), "x").unwrap();
        }
        let config = crate::Config { data_dir: dir.clone(), device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: true };
        let engine = Engine::new(config).unwrap();
        // Anonymous, so reports end before the network too.
        let session = crate::session::Session { access: "a".into(), client: "c".into(), expires_ms: u64::MAX, anonymous: true, retry_ms: 0 };
        *engine.session.try_lock().unwrap() = Some(session);
        let fake = Fake::default();
        let player = Player::new(engine, fake.clone());
        player.set_autoplay(false);
        (player, fake, tracks, dir)
    }

    async fn ready(player: &Arc<Player>) {
        player.on_audio(AudioEvent::Ready { duration_ms: Some(100_000) });
        let id = player.state().borrow().track.as_ref().unwrap().id.clone();
        tokio::time::timeout(Duration::from_secs(5), async {
            while player.engine.history().first().is_none_or(|track| track.id != id) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }).await.unwrap();
    }

    async fn on(player: &Arc<Player>) {
        ready(player).await;
        player.on_audio(AudioEvent::Playing);
    }

    #[tokio::test]
    async fn a_list_plays_through_with_the_next_song_preloaded() {
        let (player, fake, tracks, dir) = player("list");
        player.play_list(tracks, Some(0));
        fake.until("load a 0 true").await;
        on(&player).await;
        assert!(player.state().borrow().playing && !player.state().borrow().buffering);
        player.on_audio(AudioEvent::Position(500));
        assert!(!fake.0.lock().unwrap().iter().any(|call| call.starts_with("preload")));
        player.on_audio(AudioEvent::Position(75_000));
        // A jump is not listening.
        assert_eq!(player.progress.lock().unwrap().heard, 500);
        fake.until("preload b").await;
        player.on_audio(AudioEvent::Advanced);
        assert_eq!(player.state().borrow().track.as_ref().unwrap().id, "b");

        // Changing what follows throws the preloaded song away.
        player.on_audio(AudioEvent::Position(75_000));
        fake.until("preload c").await;
        player.remove_upcoming(0);
        fake.until("clear").await;
        assert!(player.state().borrow().upcoming.is_empty());
        assert_eq!(player.engine.history().iter().map(|track| track.id.as_str()).collect::<String>(), "ba");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn pausing_and_seeking_while_a_song_loads_count_and_the_old_song_does_not() {
        let (player, fake, tracks, dir) = player("loading");
        player.play_track(tracks[0].clone());
        fake.until("load a 0 true").await;
        on(&player).await;
        player.play_track(tracks[1].clone());
        // Nothing else has run yet: the output still has the old song.
        player.on_audio(AudioEvent::Position(90_000));
        player.on_audio(AudioEvent::Ended);
        player.seek(7000);
        player.pause();
        fake.until("load b 7000 false").await;
        assert_eq!(player.state().borrow().track.as_ref().unwrap().id, "b");
        assert!(!player.state().borrow().playing);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_retry_keeps_the_users_seek_and_pause_and_only_a_terminal_failure_is_visible() {
        let (player, fake, tracks, dir) = player("retry");
        player.play_track(tracks[0].clone());
        fake.until("load a 0 true").await;
        player.on_audio(AudioEvent::Failed("temporary".into()));
        player.pause();
        player.seek(7000);
        fake.until("load a 7000 false").await;
        let state = player.state().borrow().clone();
        assert!(state.buffering && !state.playing && state.error.is_none());
        ready(&player).await;
        assert!(!player.state().borrow().playing);
        player.on_audio(AudioEvent::Failed("stopped".into()));
        let state = player.state().borrow().clone();
        assert!(!state.buffering && !state.playing);
        assert_eq!(state.error.as_deref(), Some("stopped"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_song_that_breaks_goes_on_from_where_it_was_but_not_over_and_over() {
        let (player, fake, tracks, dir) = player("mended");
        player.play_track(tracks[0].clone());
        fake.until("load a 0 true").await;
        on(&player).await;
        player.on_audio(AudioEvent::Position(1500));
        player.on_audio(AudioEvent::Failed("the address expired".into()));
        let state = player.state().borrow().clone();
        assert!(state.playing && state.buffering && state.error.is_none());
        fake.until("load a 1500 true").await;
        on(&player).await;
        // It breaks again at once: that is told.
        player.on_audio(AudioEvent::Failed("broken".into()));
        let state = player.state().borrow().clone();
        assert!(!state.playing && state.error.as_deref() == Some("broken"));
        // Once heard for a while, it is another time.
        player.resume();
        while !matches!(player.progress.lock().unwrap().phase, Phase::Loading(_)) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        on(&player).await;
        player.progress.lock().unwrap().mended = true;
        (1..=6).for_each(|step| player.on_audio(AudioEvent::Position(1500 + step * 2000)));
        player.on_audio(AudioEvent::Failed("lost".into()));
        assert!(player.state().borrow().error.is_none());
        fake.until("load a 13500 true").await;
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_song_that_fails_is_tried_three_times_and_can_be_tried_again() {
        let (player, fake, tracks, dir) = player("failing");
        player.play_track(tracks[0].clone());
        let loads = || fake.0.lock().unwrap().iter().filter(|call| *call == "load a 0 true").count();
        for attempt in 1..=3 {
            while loads() < attempt {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            player.on_audio(AudioEvent::Failed("no".into()));
            let state = player.state().borrow().clone();
            assert!(state.buffering && state.playing && state.error.is_none());
        }
        let mut state = player.state();
        let last = tokio::time::timeout(Duration::from_secs(2), state.wait_for(|state| !state.playing)).await.unwrap().unwrap().error.clone();
        assert_eq!(last.as_deref(), Some("no"));
        player.resume();
        while loads() < 4 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
