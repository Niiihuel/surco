//! Native offline audio playback for local files (`local:` URIs) and dual-output routing
//! between local playback and Deezer's web player ([`crate::deck::Deck`]).
//!
//! Supported formats across all platforms: FLAC, MP3, M4A/AAC, ALAC, Ogg Vorbis, Ogg/WebM Opus,
//! WAV, AIFF, CAF. The audio device is opened lazily on the first local track and released when
//! switching back to Deezer so the two outputs never contend for the system audio device.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::stream::{DeviceSinkBuilder, MixerDeviceSink};
use rodio::{ChannelCount, Decoder, Player as RodioPlayer, SampleRate, Source};
use symphonia::core::codecs::{CODEC_TYPE_NULL, CODEC_TYPE_OPUS};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crate::Engine;
use crate::local;
use crate::models::Track;
use crate::player::{AudioEvent, AudioOutput};

/// Opus always decodes at 48 kHz (RFC 6716).
const OPUS_SAMPLE_RATE: u32 = 48_000;
/// Maximum Opus frame duration is 120 ms (5760 samples per channel at 48 kHz).
const OPUS_MAX_FRAME_SAMPLES: usize = 5_760;

/// Position poll cadence while playing normally, and faster near the end for snappy handover.
const TICK: Duration = Duration::from_millis(250);
const END_TICK: Duration = Duration::from_millis(50);
const END_WINDOW_MS: u64 = 1_000;
const POSITION_STEP_MS: u64 = 400;

type BoxedSource = Box<dyn Source + Send>;

/// Decodes Opus packets demuxed by Symphonia (Ogg/Opus or WebM/Matroska) via `libopus`.
struct OpusSource {
    format: Box<dyn FormatReader>,
    track_id: u32,
    decoder: opus::Decoder,
    channels: u16,
    /// Remaining pre-skip samples (per channel) to discard after start or seek.
    skip_frames: usize,
    total_duration: Option<Duration>,
    buffer: VecDeque<f32>,
    pcm: Vec<f32>,
    ended: bool,
}

impl OpusSource {
    fn open(mut format: Box<dyn FormatReader>, track_id: u32) -> Result<Self, String> {
        let track = format
            .tracks()
            .iter()
            .find(|track| track.id == track_id)
            .ok_or_else(|| "opus track missing".to_owned())?;
        let params = &track.codec_params;

        // OpusHead (RFC 7845): byte 9 = channel count, bytes 10..12 = little-endian pre-skip.
        let (raw_channels, pre_skip) = match params.extra_data.as_deref() {
            Some(head) if head.len() >= 12 && &head[..8] == b"OpusHead" => {
                (u16::from(head[9]), usize::from(u16::from_le_bytes([head[10], head[11]])))
            }
            _ => (
                params.channels.map_or(2, |ch| ch.count() as u16),
                params.delay.unwrap_or(0) as usize,
            ),
        };
        let (channels, opus_channels) = if raw_channels == 1 {
            (1_u16, opus::Channels::Mono)
        } else {
            (2_u16, opus::Channels::Stereo)
        };
        let decoder = opus::Decoder::new(OPUS_SAMPLE_RATE, opus_channels)
            .map_err(|err| format!("opus decoder failed: {err}"))?;

        let delay = u64::from(params.delay.unwrap_or(pre_skip as u32));
        let total_duration = params.n_frames.map(|frames| {
            let playable = frames.saturating_sub(delay);
            Duration::from_millis(playable.saturating_mul(1000) / u64::from(OPUS_SAMPLE_RATE))
        });

        // Reset to start of stream in case probing moved past packet 0.
        let _ = format.seek(SeekMode::Coarse, SeekTo::Time { time: Time::new(0, 0.0), track_id: Some(track_id) });

        Ok(Self {
            format,
            track_id,
            decoder,
            channels,
            skip_frames: pre_skip,
            total_duration,
            buffer: VecDeque::new(),
            pcm: vec![0.0; OPUS_MAX_FRAME_SAMPLES * usize::from(channels)],
            ended: false,
        })
    }

    fn refill(&mut self) -> bool {
        if self.ended {
            return false;
        }
        loop {
            match self.format.next_packet() {
                Ok(packet) => {
                    if packet.track_id() != self.track_id {
                        continue;
                    }
                    let Ok(frames) = self.decoder.decode_float(packet.buf(), &mut self.pcm, false) else {
                        continue;
                    };
                    if frames == 0 {
                        continue;
                    }
                    let skip = self.skip_frames.min(frames);
                    self.skip_frames -= skip;
                    let start = skip * usize::from(self.channels);
                    let end = frames * usize::from(self.channels);
                    if start < end {
                        self.buffer.extend(&self.pcm[start..end]);
                        return true;
                    }
                }
                Err(SymphoniaError::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
                    self.ended = true;
                    return false;
                }
                Err(SymphoniaError::ResetRequired) => {
                    let _ = self.decoder.reset_state();
                }
                Err(_) => {
                    self.ended = true;
                    return false;
                }
            }
        }
    }
}

impl Iterator for OpusSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(sample) = self.buffer.pop_front() {
            return Some(sample);
        }
        self.refill().then(|| self.buffer.pop_front()).flatten()
    }
}

impl Source for OpusSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::new(self.channels).unwrap_or(NonZero::<u16>::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(OPUS_SAMPLE_RATE).unwrap_or(NonZero::<u32>::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total_duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let time = Time::new(pos.as_secs(), f64::from(pos.subsec_nanos()) / 1e9);
        self.format
            .seek(SeekMode::Coarse, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|_| SeekError::NotSupported { underlying_source: "OpusSource" })?;
        let _ = self.decoder.reset_state();
        self.buffer.clear();
        self.skip_frames = 0;
        self.ended = false;
        Ok(())
    }
}

/// Opens a local audio file for playback using Symphonia + Rodio (with `OpusSource` for Opus).
pub fn open_source(path: &Path) -> Result<(BoxedSource, Option<u64>), String> {
    let mut file = File::open(path).map_err(|err| format!("Could not open audio file: {err}"))?;
    let byte_len = file.metadata().map_err(|err| err.to_string())?.len();
    let ext = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);

    // Probe container first to detect Opus (which symphonia demuxes but does not decode itself).
    let probe_file = file.try_clone().map_err(|err| err.to_string())?;
    let mss = MediaSourceStream::new(Box::new(probe_file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = &ext {
        hint.with_extension(ext);
    }
    if let Ok(probed) =
        symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        && let Some(track) = probed.format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        && track.codec_params.codec == CODEC_TYPE_OPUS
    {
        let track_id = track.id;
        let source = OpusSource::open(probed.format, track_id)?;
        let duration_ms = source.total_duration().map(|d| d.as_millis() as u64);
        return Ok((Box::new(source), duration_ms));
    }

    file.seek(SeekFrom::Start(0)).map_err(|err| err.to_string())?;
    let mut builder = Decoder::builder()
        .with_data(BufReader::new(file))
        .with_byte_len(byte_len)
        .with_seekable(true)
        .with_gapless(true);
    if let Some(ext) = &ext {
        builder = builder.with_hint(ext);
    }
    let decoder = builder.build().map_err(|err| format!("Unsupported or corrupted audio file: {err}"))?;
    let duration_ms = decoder.total_duration().map(|d| d.as_millis() as u64);
    Ok((Box::new(decoder), duration_ms))
}

enum Command {
    Load { path: PathBuf, position_ms: u64, play: bool, fallback_duration_ms: u64 },
    Preload { path: PathBuf, fallback_duration_ms: u64 },
    ClearPreload,
    Play,
    Pause,
    Seek(u64),
    Volume(f32),
    Release,
}

struct DeckSlot {
    player: RodioPlayer,
    duration_ms: Option<u64>,
    playing: bool,
    last_pos_ms: u64,
}

/// Native offline audio output running on a dedicated thread.
pub struct LocalOutput {
    engine: Arc<Engine>,
    tx: std_mpsc::Sender<Command>,
}

impl LocalOutput {
    pub fn new(engine: Arc<Engine>) -> (Self, mpsc::UnboundedReceiver<AudioEvent>) {
        let (tx, rx) = std_mpsc::channel();
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let _ = std::thread::Builder::new().name("surco-local-audio".into()).spawn(move || worker(rx, events_tx));
        (Self { engine, tx }, events_rx)
    }

    /// Whether a file of this song opens here: one of the user's, or one of the service's downloads.
    fn can_play(&self, track: &Track) -> bool {
        self.engine.audio_path(&track.uri).is_some()
    }

    /// Stops local playback and releases the system audio output device.
    pub fn release(&self) {
        let _ = self.tx.send(Command::Release);
    }

    fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }
}

impl AudioOutput for LocalOutput {
    fn load(&self, track: &Track, position_ms: u64, play: bool) {
        match self.engine.audio_path(&track.uri) {
            Some(path) => self.send(Command::Load {
                path,
                position_ms,
                play,
                fallback_duration_ms: track.duration_ms,
            }),
            None => self.send(Command::Load {
                path: PathBuf::new(),
                position_ms,
                play,
                fallback_duration_ms: track.duration_ms,
            }),
        }
    }

    fn preload(&self, track: &Track) {
        if let Some(path) = self.engine.audio_path(&track.uri) {
            self.send(Command::Preload { path, fallback_duration_ms: track.duration_ms });
        }
    }

    fn clear_preload(&self) {
        self.send(Command::ClearPreload);
    }

    fn play(&self) {
        self.send(Command::Play);
    }

    fn pause(&self) {
        self.send(Command::Pause);
    }

    fn seek(&self, position_ms: u64) {
        self.send(Command::Seek(position_ms));
    }

    fn set_volume(&self, volume: f32) {
        self.send(Command::Volume(volume.clamp(0.0, 1.0)));
    }
}

struct WorkerState {
    sink: Option<MixerDeviceSink>,
    active: Option<DeckSlot>,
    standby: Option<DeckSlot>,
    volume: f32,
    events: mpsc::UnboundedSender<AudioEvent>,
}

impl WorkerState {
    fn ensure_sink(&mut self) -> Result<&MixerDeviceSink, String> {
        if self.sink.is_none() {
            let mut sink = DeviceSinkBuilder::open_default_sink()
                .map_err(|err| format!("Could not open audio output: {err}"))?;
            sink.log_on_drop(false);
            self.sink = Some(sink);
        }
        self.sink.as_ref().ok_or_else(|| "Audio output unavailable".into())
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Load { path, position_ms, play, fallback_duration_ms } => {
                self.active = None;
                self.standby = None;
                if path.as_os_str().is_empty() {
                    let _ = self.events.send(AudioEvent::Failed("Local audio file not found".into()));
                    return;
                }
                let (source, probed_duration) = match open_source(&path) {
                    Ok(opened) => opened,
                    Err(err) => {
                        let _ = self.events.send(AudioEvent::Failed(err));
                        return;
                    }
                };
                let sink = match self.ensure_sink() {
                    Ok(sink) => sink,
                    Err(err) => {
                        let _ = self.events.send(AudioEvent::Failed(err));
                        return;
                    }
                };
                let player = RodioPlayer::connect_new(sink.mixer());
                player.set_volume(self.volume);
                player.pause();
                player.append(source);
                if position_ms > 0 {
                    let _ = player.try_seek(Duration::from_millis(position_ms));
                }
                if play {
                    player.play();
                }
                let duration_ms = probed_duration.filter(|d| *d > 0).or((fallback_duration_ms > 0).then_some(fallback_duration_ms));
                self.active = Some(DeckSlot { player, duration_ms, playing: play, last_pos_ms: position_ms });
                let _ = self.events.send(AudioEvent::Ready { duration_ms });
                let _ = self.events.send(if play { AudioEvent::Playing } else { AudioEvent::Paused });
                let _ = self.events.send(AudioEvent::Position(position_ms));
            }
            Command::Preload { path, fallback_duration_ms } => {
                self.standby = None;
                let Some(sink) = &self.sink else { return };
                match open_source(&path) {
                    Ok((source, probed_duration)) => {
                        let player = RodioPlayer::connect_new(sink.mixer());
                        player.set_volume(self.volume);
                        player.pause();
                        player.append(source);
                        let duration_ms =
                            probed_duration.filter(|d| *d > 0).or((fallback_duration_ms > 0).then_some(fallback_duration_ms));
                        self.standby = Some(DeckSlot { player, duration_ms, playing: false, last_pos_ms: 0 });
                    }
                    Err(err) => log::warn!("local preload failed: {err}"),
                }
            }
            Command::ClearPreload => {
                self.standby = None;
            }
            Command::Play => {
                if let Some(slot) = &mut self.active {
                    slot.player.play();
                    slot.playing = true;
                    let _ = self.events.send(AudioEvent::Playing);
                }
            }
            Command::Pause => {
                if let Some(slot) = &mut self.active {
                    slot.player.pause();
                    slot.playing = false;
                    let _ = self.events.send(AudioEvent::Paused);
                }
            }
            Command::Seek(position_ms) => {
                if let Some(slot) = &mut self.active {
                    if let Err(err) = slot.player.try_seek(Duration::from_millis(position_ms)) {
                        log::warn!("local seek failed: {err}");
                    } else {
                        slot.last_pos_ms = position_ms;
                        let _ = self.events.send(AudioEvent::Position(position_ms));
                    }
                }
            }
            Command::Volume(volume) => {
                self.volume = volume;
                if let Some(slot) = &self.active {
                    slot.player.set_volume(volume);
                }
                if let Some(slot) = &self.standby {
                    slot.player.set_volume(volume);
                }
            }
            Command::Release => {
                self.active = None;
                self.standby = None;
                self.sink = None;
            }
        }
    }

    fn tick(&mut self) {
        let Some(slot) = &mut self.active else { return };
        if !slot.playing {
            return;
        }
        if slot.player.empty() {
            if let Some(mut next) = self.standby.take() {
                next.player.set_volume(self.volume);
                next.player.play();
                next.playing = true;
                let duration_ms = next.duration_ms;
                self.active = Some(next);
                let _ = self.events.send(AudioEvent::Advanced);
                let _ = self.events.send(AudioEvent::Ready { duration_ms });
                let _ = self.events.send(AudioEvent::Playing);
                let _ = self.events.send(AudioEvent::Position(0));
            } else {
                self.active = None;
                let _ = self.events.send(AudioEvent::Ended);
            }
            return;
        }
        let mut pos_ms = slot.player.get_pos().as_millis() as u64;
        if let Some(duration) = slot.duration_ms {
            pos_ms = pos_ms.min(duration);
        }
        if pos_ms.abs_diff(slot.last_pos_ms) >= POSITION_STEP_MS {
            slot.last_pos_ms = pos_ms;
            let _ = self.events.send(AudioEvent::Position(pos_ms));
        }
    }

    fn poll_timeout(&self) -> Option<Duration> {
        let slot = self.active.as_ref()?;
        if !slot.playing {
            return None;
        }
        if let Some(duration) = slot.duration_ms {
            let pos = slot.player.get_pos().as_millis() as u64;
            if duration.saturating_sub(pos) <= END_WINDOW_MS {
                return Some(END_TICK);
            }
        }
        Some(TICK)
    }
}

fn worker(rx: std_mpsc::Receiver<Command>, events: mpsc::UnboundedSender<AudioEvent>) {
    let mut state = WorkerState { sink: None, active: None, standby: None, volume: 1.0, events };
    loop {
        let cmd = match state.poll_timeout() {
            Some(wait) => match rx.recv_timeout(wait) {
                Ok(cmd) => Some(cmd),
                Err(std_mpsc::RecvTimeoutError::Timeout) => None,
                Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => return,
            },
        };
        if let Some(cmd) = cmd {
            state.handle(cmd);
        }
        state.tick();
    }
}

const ACTIVE_NONE: u8 = 0;
const ACTIVE_REMOTE: u8 = 1;
const ACTIVE_LOCAL: u8 = 2;

/// Routes `local:` tracks to [`LocalOutput`] and everything else (the service) to the remote output (`R`).
pub struct HybridOutput<R: AudioOutput> {
    remote: R,
    local: LocalOutput,
    active: Arc<AtomicU8>,
    forwarder: AbortHandle,
}

impl<R: AudioOutput> HybridOutput<R> {
    /// Whether the native output opens a file of this song: one of the user's, or one that the
    /// service's downloads left here.
    fn local(&self, track: &Track) -> bool {
        local::owns(&track.uri) || self.local.can_play(track)
    }

    pub fn new(
        remote: R,
        mut remote_events: mpsc::UnboundedReceiver<AudioEvent>,
        local: LocalOutput,
        mut local_events: mpsc::UnboundedReceiver<AudioEvent>,
    ) -> (Self, mpsc::UnboundedReceiver<AudioEvent>) {
        let active = Arc::new(AtomicU8::new(ACTIVE_NONE));
        let (tx, rx) = mpsc::unbounded_channel();
        let active_clone = active.clone();
        let forwarder = tokio::spawn(async move {
            let mut remote_open = true;
            let mut local_open = true;
            while remote_open || local_open {
                tokio::select! {
                    event = remote_events.recv(), if remote_open => match event {
                        Some(event) => {
                            let is_media_key = matches!(event, AudioEvent::Next | AudioEvent::Previous);
                            if (is_media_key || active_clone.load(Ordering::SeqCst) == ACTIVE_REMOTE) && tx.send(event).is_err() {
                                return;
                            }
                        }
                        None => remote_open = false,
                    },
                    event = local_events.recv(), if local_open => match event {
                        Some(event) => {
                            let is_media_key = matches!(event, AudioEvent::Next | AudioEvent::Previous);
                            if (is_media_key || active_clone.load(Ordering::SeqCst) == ACTIVE_LOCAL) && tx.send(event).is_err() {
                                return;
                            }
                        }
                        None => local_open = false,
                    },
                }
            }
        })
        .abort_handle();
        (Self { remote, local, active, forwarder }, rx)
    }
}

impl<R: AudioOutput> Drop for HybridOutput<R> {
    fn drop(&mut self) {
        self.forwarder.abort();
    }
}

impl<R: AudioOutput> AudioOutput for HybridOutput<R> {
    fn prepare(&self) {
        self.remote.prepare();
    }

    fn is_open(&self) -> bool {
        self.active.load(Ordering::SeqCst) == ACTIVE_LOCAL || self.remote.is_open()
    }

    fn load(&self, track: &Track, position_ms: u64, play: bool) {
        if self.local(track) {
            let prev = self.active.swap(ACTIVE_LOCAL, Ordering::SeqCst);
            if prev == ACTIVE_REMOTE {
                self.remote.clear_preload();
                self.remote.pause();
            }
            self.local.load(track, position_ms, play);
        } else {
            let prev = self.active.swap(ACTIVE_REMOTE, Ordering::SeqCst);
            if prev == ACTIVE_LOCAL {
                self.local.release();
            }
            self.remote.load(track, position_ms, play);
        }
    }

    fn preload(&self, track: &Track) {
        match (self.active.load(Ordering::SeqCst), self.local(track)) {
            (ACTIVE_LOCAL, true) => self.local.preload(track),
            (ACTIVE_REMOTE, false) => self.remote.preload(track),
            // Cross-backend transition: clear preload so `Ended` triggers `Player::next()` cleanly.
            (ACTIVE_LOCAL, false) => self.local.clear_preload(),
            (ACTIVE_REMOTE, true) => self.remote.clear_preload(),
            _ => {}
        }
    }

    fn clear_preload(&self) {
        match self.active.load(Ordering::SeqCst) {
            ACTIVE_LOCAL => self.local.clear_preload(),
            ACTIVE_REMOTE => self.remote.clear_preload(),
            _ => {}
        }
    }

    fn play(&self) {
        match self.active.load(Ordering::SeqCst) {
            ACTIVE_LOCAL => self.local.play(),
            ACTIVE_REMOTE => self.remote.play(),
            _ => {}
        }
    }

    fn pause(&self) {
        match self.active.load(Ordering::SeqCst) {
            ACTIVE_LOCAL => self.local.pause(),
            ACTIVE_REMOTE => self.remote.pause(),
            _ => {}
        }
    }

    fn seek(&self, position_ms: u64) {
        match self.active.load(Ordering::SeqCst) {
            ACTIVE_LOCAL => self.local.seek(position_ms),
            ACTIVE_REMOTE => self.remote.seek(position_ms),
            _ => {}
        }
    }

    fn set_volume(&self, volume: f32) {
        self.remote.set_volume(volume);
        self.local.set_volume(volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;
    use std::sync::Mutex;

    #[test]
    fn decodes_a_local_wav_file_and_reports_duration_and_samples() {
        let dir = std::env::temp_dir().join(format!("stopify-decode-{:x}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tone.wav");
        std::fs::write(&file, crate::local::tests::make_wav(300)).unwrap();

        let (mut source, duration_ms) = open_source(&file).unwrap();
        assert!(duration_ms.is_some_and(|ms| (280..=320).contains(&ms)));
        assert_eq!(source.channels().get(), 1);
        assert_eq!(source.sample_rate().get(), 8_000);
        // Seeking to 100 ms succeeds and still yields audio samples.
        assert!(source.try_seek(Duration::from_millis(100)).is_ok());
        assert!(source.next().is_some());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[derive(Clone, Default)]
    struct MockRemote(Arc<Mutex<Vec<String>>>);

    impl AudioOutput for MockRemote {
        fn is_open(&self) -> bool {
            false
        }
        fn load(&self, track: &Track, _: u64, _: bool) {
            self.0.lock().unwrap().push(format!("load:{}", track.uri));
        }
        fn preload(&self, track: &Track) {
            self.0.lock().unwrap().push(format!("preload:{}", track.uri));
        }
        fn clear_preload(&self) {
            self.0.lock().unwrap().push("clear".into());
        }
        fn play(&self) {
            self.0.lock().unwrap().push("play".into());
        }
        fn pause(&self) {
            self.0.lock().unwrap().push("pause".into());
        }
        fn seek(&self, ms: u64) {
            self.0.lock().unwrap().push(format!("seek:{ms}"));
        }
        fn set_volume(&self, _: f32) {}
    }

    #[tokio::test]
    async fn hybrid_router_switches_between_deezer_and_local_and_filters_stale_events() {
        let dir = std::env::temp_dir().join(format!("stopify-hybrid-{:x}", fastrand::u64(..)));
        let engine = Engine::new(Config { data_dir: dir.clone(), language: "en".into() }).unwrap();
        let remote = MockRemote::default();
        let (remote_tx, remote_rx) = mpsc::unbounded_channel();
        let (local_out, local_rx) = LocalOutput::new(engine);
        let (hybrid, mut events) = HybridOutput::new(remote.clone(), remote_rx, local_out, local_rx);

        let deezer_track = Track { uri: "deezer:track:1".into(), id: "1".into(), ..Track::default() };
        let local_track = Track { uri: "local:track:abc".into(), id: "abc".into(), ..Track::default() };

        hybrid.load(&deezer_track, 0, true);
        assert!(!hybrid.is_open());
        remote_tx.send(AudioEvent::Playing).unwrap();
        assert_eq!(events.recv().await, Some(AudioEvent::Playing));

        // Preloading a local track while remote is active clears remote preload instead of sending local URI to remote.
        hybrid.preload(&local_track);
        assert!(remote.0.lock().unwrap().last().is_some_and(|call| call == "clear"));

        // Switching to a local track pauses remote and filters out subsequent remote events.
        hybrid.load(&local_track, 0, true);
        assert!(hybrid.is_open());
        assert!(remote.0.lock().unwrap().iter().any(|call| call == "pause"));
        remote_tx.send(AudioEvent::Paused).unwrap();
        // Missing local path emits Failed from local backend, never the stale remote Paused.
        let next = tokio::time::timeout(Duration::from_secs(2), events.recv()).await.unwrap();
        assert!(matches!(next, Some(AudioEvent::Failed(_))));

        std::fs::remove_dir_all(dir).unwrap();
    }
}
