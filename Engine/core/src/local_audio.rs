//! Native audio playback for local files (`local:` URIs), native service streams (`tidal:` /
//! `qobuz:` URIs) and cached native audio from Deezer, Spotify and Apple Music, plus dual-output
//! routing with the remote web player ([`crate::deck::Deck`]).
//!
//! Supported formats across all platforms: FLAC, MP3, M4A/AAC, ALAC, Ogg Vorbis, Ogg/WebM Opus,
//! WAV, AIFF, CAF. The audio device is opened lazily on the first native track and released when
//! switching back to a browser track so the two outputs never contend for the system audio device.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_LENGTH, CONTENT_RANGE, RANGE};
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
use crate::models::{StreamSpec, Track};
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

pub(crate) type BoxedSource = Box<dyn Source + Send>;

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
    open_decoder(BufReader::new(file), Some(byte_len), ext.as_deref())
}

pub(crate) fn open_decoder<R: Read + Seek + Send + Sync + 'static>(
    data: R,
    byte_len: Option<u64>,
    ext: Option<&str>,
) -> Result<(BoxedSource, Option<u64>), String> {
    let mut builder = Decoder::builder()
        .with_data(data)
        .with_seekable(byte_len.is_some())
        .with_gapless(true);
    if let Some(len) = byte_len {
        builder = builder.with_byte_len(len);
    }
    if let Some(ext) = ext.filter(|e| !e.is_empty()) {
        builder = builder.with_hint(ext);
    }
    let decoder = builder.build().map_err(|err| format!("Unsupported or corrupted audio file: {err}"))?;
    let duration_ms = decoder.total_duration().map(|d| d.as_millis() as u64);
    Ok((Box::new(decoder), duration_ms))
}

const BLOCK_SIZE: u64 = 256 * 1024;
const MAX_BLOCK_SIZE: u64 = 2 * 1024 * 1024;
const MAX_CACHED_SEGMENTS: usize = 8;
const MAX_SEGMENT_CACHE_BYTES: usize = 32 * 1024 * 1024;

enum StreamOrigin {
    Single { url: String, len: Option<u64> },
    Segments { urls: Vec<String>, offsets: Vec<u64>, total: u64 },
}

struct MediaReader {
    client: Client,
    headers: HeaderMap,
    origin: StreamOrigin,
    pos: u64,
    cache_start: u64,
    cache: Vec<u8>,
    seg_cache: VecDeque<(usize, Arc<Vec<u8>>)>,
    seg_cache_bytes: usize,
}

fn build_headers(pairs: &[(String, String)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        if let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value)) {
            map.insert(name, value);
        }
    }
    map
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|err| format!("Could not create HTTP client: {err}"))
}

fn content_range_total(value: &reqwest::header::HeaderValue) -> Option<u64> {
    let text = value.to_str().ok()?;
    let total = text.trim().strip_prefix("bytes")?.trim().rsplit_once('/')?.1.trim();
    if total == "*" { None } else { total.parse().ok() }
}

fn header_len(resp: &reqwest::blocking::Response, name: reqwest::header::HeaderName) -> Option<u64> {
    resp.headers().get(name).and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse().ok())
}

fn remote_len(client: &Client, url: &str, headers: &HeaderMap) -> Result<Option<u64>, String> {
    let head = client.head(url).headers(headers.clone()).send();
    if let Ok(resp) = head
        && resp.status().is_success()
        && let Some(len) = header_len(&resp, CONTENT_LENGTH)
    {
        return Ok(Some(len));
    }

    let resp = client
        .get(url)
        .headers(headers.clone())
        .header(RANGE, "bytes=0-0")
        .send()
        .map_err(|err| format!("Stream probe failed: {err}"))?;
    if resp.status() == StatusCode::PARTIAL_CONTENT
        && let Some(total) = resp.headers().get(CONTENT_RANGE).and_then(content_range_total)
    {
        return Ok(Some(total));
    }
    if resp.status().is_success() {
        return Ok(header_len(&resp, CONTENT_LENGTH));
    }
    Err(format!("Stream probe returned HTTP {}", resp.status()))
}

fn segment_len(client: &Client, url: &str, headers: &HeaderMap) -> Result<u64, String> {
    remote_len(client, url, headers)?.ok_or_else(|| "Stream segment length unknown".into())
}

fn io_err(err: impl ToString) -> io::Error {
    io::Error::other(err.to_string())
}

impl MediaReader {
    fn single(client: Client, headers: HeaderMap, url: String, len: Option<u64>) -> Self {
        Self {
            client,
            headers,
            origin: StreamOrigin::Single { url, len },
            pos: 0,
            cache_start: 0,
            cache: Vec::new(),
            seg_cache: VecDeque::new(),
            seg_cache_bytes: 0,
        }
    }

    fn segments(client: Client, headers: HeaderMap, urls: Vec<String>, lengths: Vec<u64>) -> Self {
        let mut offsets = Vec::with_capacity(urls.len());
        let mut total = 0_u64;
        for len in lengths {
            offsets.push(total);
            total = total.saturating_add(len);
        }
        Self {
            client,
            headers,
            origin: StreamOrigin::Segments { urls, offsets, total },
            pos: 0,
            cache_start: 0,
            cache: Vec::new(),
            seg_cache: VecDeque::new(),
            seg_cache_bytes: 0,
        }
    }

    fn known_len(&self) -> Option<u64> {
        match &self.origin {
            StreamOrigin::Single { len, .. } => *len,
            StreamOrigin::Segments { total, .. } => Some(*total),
        }
    }

    fn fill_single_block(&mut self, buf_len: usize) -> io::Result<()> {
        let StreamOrigin::Single { url, len } = &self.origin else { return Ok(()) };
        let pos = self.pos;
        if let Some(len) = len
            && pos >= *len
        {
            return Ok(());
        }
        let want = (buf_len as u64).max(BLOCK_SIZE).min(MAX_BLOCK_SIZE);
        let end_excl = match len {
            Some(len) => (pos.saturating_add(want)).min(*len),
            None => pos.saturating_add(want),
        };
        if end_excl <= pos {
            return Ok(());
        }

        let mut resp = self
            .client
            .get(url)
            .headers(self.headers.clone())
            .header(RANGE, format!("bytes={}-{}", pos, end_excl - 1))
            .send()
            .map_err(io_err)?;
        let status = resp.status();
        let mut data = Vec::new();
        if status == StatusCode::PARTIAL_CONTENT {
            (&mut resp).take(end_excl - pos).read_to_end(&mut data).map_err(io_err)?;
        } else if status == StatusCode::OK {
            if pos > 0 {
                let copied = io::copy(&mut (&mut resp).take(pos), &mut io::sink()).map_err(io_err)?;
                if copied < pos {
                    return Ok(());
                }
            }
            (&mut resp).take(end_excl - pos).read_to_end(&mut data).map_err(io_err)?;
        } else {
            return Err(io_err(format!("Audio range request returned HTTP {status}")));
        }
        self.cache_start = pos;
        self.cache = data;
        Ok(())
    }

    fn segment_bytes(&mut self, idx: usize) -> io::Result<Arc<Vec<u8>>> {
        if let Some(pos) = self.seg_cache.iter().position(|(i, _)| *i == idx) {
            let entry = self.seg_cache.remove(pos).expect("segment cache index valid");
            let data = Arc::clone(&entry.1);
            self.seg_cache.push_back(entry);
            return Ok(data);
        }
        let StreamOrigin::Segments { urls, .. } = &self.origin else {
            return Err(io_err("segment reader requested on single URL"));
        };
        let url = &urls[idx];
        let mut resp = self.client.get(url).headers(self.headers.clone()).send().map_err(io_err)?;
        if !resp.status().is_success() {
            return Err(io_err(format!("Segment request returned HTTP {}", resp.status())));
        }
        let mut data = Vec::new();
        resp.read_to_end(&mut data).map_err(io_err)?;
        let arc = Arc::new(data);
        if arc.len() <= MAX_SEGMENT_CACHE_BYTES {
            while self.seg_cache.len() >= MAX_CACHED_SEGMENTS
                || (self.seg_cache_bytes + arc.len() > MAX_SEGMENT_CACHE_BYTES && !self.seg_cache.is_empty())
            {
                if let Some((_, old)) = self.seg_cache.pop_front() {
                    self.seg_cache_bytes = self.seg_cache_bytes.saturating_sub(old.len());
                }
            }
            self.seg_cache_bytes += arc.len();
            self.seg_cache.push_back((idx, Arc::clone(&arc)));
        }
        Ok(arc)
    }
}

impl Read for MediaReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match &self.origin {
            StreamOrigin::Single { len, .. } => {
                if len.is_some_and(|l| self.pos >= l) {
                    return Ok(0);
                }
                let avail_end = match len {
                    Some(len) => (*len).min(self.cache_start + self.cache.len() as u64),
                    None => self.cache_start + self.cache.len() as u64,
                };
                if self.pos >= self.cache_start && self.pos < avail_end {
                    let start = (self.pos - self.cache_start) as usize;
                    let n = buf.len().min((avail_end - self.pos) as usize);
                    buf[..n].copy_from_slice(&self.cache[start..start + n]);
                    self.pos += n as u64;
                    return Ok(n);
                }
                self.fill_single_block(buf.len())?;
                if self.cache.is_empty() || self.pos >= self.cache_start + self.cache.len() as u64 {
                    return Ok(0);
                }
                let start = (self.pos - self.cache_start) as usize;
                let n = buf.len().min(self.cache.len() - start);
                buf[..n].copy_from_slice(&self.cache[start..start + n]);
                self.pos += n as u64;
                Ok(n)
            }
            StreamOrigin::Segments { .. } => {
                let mut written = 0_usize;
                loop {
                    let StreamOrigin::Segments { offsets, total, .. } = &self.origin else { return Ok(written) };
                    if written >= buf.len() || self.pos >= *total {
                        return Ok(written);
                    }
                    let mut idx = offsets.partition_point(|&o| o <= self.pos).saturating_sub(1);
                    while idx + 1 < offsets.len() && self.pos >= seg_end(offsets, *total, idx) {
                        idx += 1;
                    }
                    let seg_start = offsets[idx];
                    let end = seg_end(offsets, *total, idx);
                    if self.pos >= end {
                        return Ok(written);
                    }
                    let off = (self.pos - seg_start) as usize;
                    let max_copy = (buf.len() - written).min((end - self.pos) as usize);

                    let bytes = self.segment_bytes(idx)?;
                    if off >= bytes.len() {
                        self.pos = end;
                        continue;
                    }
                    let n = max_copy.min(bytes.len() - off);
                    buf[written..written + n].copy_from_slice(&bytes[off..off + n]);
                    written += n;
                    self.pos += n as u64;
                }
            }
        }
    }
}

fn seg_end(offsets: &[u64], total: u64, idx: usize) -> u64 {
    offsets.get(idx + 1).copied().unwrap_or(total)
}

impl Seek for MediaReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let base: i128 = match from {
            SeekFrom::Start(pos) => pos as i128,
            SeekFrom::Current(delta) => self.pos as i128 + delta as i128,
            SeekFrom::End(delta) => match self.known_len() {
                Some(len) => len as i128 + delta as i128,
                None => {
                    return Err(io::Error::new(io::ErrorKind::Unsupported, "SeekFrom::End requires known length"));
                }
            },
        };
        let max = self.known_len().map_or(i128::MAX, i128::from);
        self.pos = base.clamp(0, max) as u64;
        Ok(self.pos)
    }
}

fn open_stream(spec: &StreamSpec) -> Result<(BoxedSource, Option<u64>), String> {
    let reader = MediaReader::from_spec(spec)?;
    let byte_len = reader.known_len();
    let ext = spec.ext.to_ascii_lowercase();
    open_decoder(reader, byte_len, Some(&ext))
}

impl MediaReader {
    fn from_spec(spec: &StreamSpec) -> Result<Self, String> {
        if spec.urls.is_empty() {
            return Err("Stream URL list is empty".into());
        }
        let client = build_http_client()?;
        let headers = build_headers(&spec.headers);

        if spec.urls.len() == 1 {
            let len = remote_len(&client, &spec.urls[0], &headers)?;
            return Ok(Self::single(client, headers, spec.urls[0].clone(), len));
        }

        let mut lengths = vec![0_u64; spec.urls.len()];
        for (batch_idx, batch) in spec.urls.chunks(16).enumerate() {
            std::thread::scope(|scope| -> Result<(), String> {
                let mut handles = Vec::with_capacity(batch.len());
                for url in batch {
                    let client = &client;
                    let headers = &headers;
                    handles.push(scope.spawn(move || segment_len(client, url, headers)));
                }
                for (i, handle) in handles.into_iter().enumerate() {
                    lengths[batch_idx * 16 + i] = handle.join().map_err(|_| "Segment probe thread panicked".to_owned())??;
                }
                Ok(())
            })?;
        }

        Ok(Self::segments(client, headers, spec.urls.clone(), lengths))
    }
}

#[derive(Clone)]
enum SourceTarget {
    File(PathBuf),
    Stream(Track),
    Native(Track),
}

enum Command {
    Load { target: SourceTarget, position_ms: u64, play: bool, fallback_duration_ms: u64 },
    Preload { target: SourceTarget, fallback_duration_ms: u64 },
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
        let handle = tokio::runtime::Handle::current();
        let worker_engine = Arc::clone(&engine);
        let _ = std::thread::Builder::new()
            .name("surco-local-audio".into())
            .spawn(move || worker(rx, events_tx, worker_engine, handle));
        (Self { engine, tx }, events_rx)
    }

    fn native_track(uri: &str) -> bool {
        uri.starts_with("tidal:") || uri.starts_with("qobuz:")
    }

    /// Whether this song opens here: a local file, a download, or a service track played natively.
    fn can_play(&self, track: &Track) -> bool {
        self.engine.audio_path(&track.uri).is_some() || self.engine.can_play_natively(track)
    }

    fn target(&self, track: &Track) -> SourceTarget {
        match self.engine.audio_path(&track.uri) {
            Some(path) => SourceTarget::File(path),
            None if Self::native_track(&track.uri) => SourceTarget::Stream(track.clone()),
            None if self.engine.can_play_natively(track) => SourceTarget::Native(track.clone()),
            None => SourceTarget::File(PathBuf::new()),
        }
    }

    fn native_stream_active(&self) -> bool {
        self.engine.native_stream_active()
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
        self.send(Command::Load {
            target: self.target(track),
            position_ms,
            play,
            fallback_duration_ms: track.duration_ms,
        });
    }

    fn preload(&self, track: &Track) {
        let target = self.target(track);
        if let SourceTarget::File(p) = &target
            && p.as_os_str().is_empty()
        {
            return;
        }
        self.send(Command::Preload { target, fallback_duration_ms: track.duration_ms });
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
    engine: Arc<Engine>,
    runtime: tokio::runtime::Handle,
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

    fn open_target(&self, target: SourceTarget) -> Result<(BoxedSource, Option<u64>), String> {
        match target {
            SourceTarget::File(path) => {
                if path.as_os_str().is_empty() {
                    return Err("Local audio file not found".into());
                }
                open_source(&path)
            }
            SourceTarget::Stream(track) => {
                let spec = self
                    .runtime
                    .block_on(self.engine.remote_stream_spec(&track.uri))
                    .map_err(|err| format!("Stream lookup failed: {err}"))?
                    .ok_or_else(|| "Native stream unavailable for track".to_owned())?;
                open_stream(&spec)
            }
            SourceTarget::Native(track) => self
                .runtime
                .block_on(self.engine.open_native_playback(&track))
                .map_err(|err| format!("Playback fetch failed: {err}")),
        }
    }

    fn build_slot(
        &mut self,
        source: BoxedSource,
        probed_duration: Option<u64>,
        position_ms: u64,
        play: bool,
        fallback_duration_ms: u64,
    ) -> Result<DeckSlot, String> {
        let sink = self.ensure_sink()?;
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
        Ok(DeckSlot { player, duration_ms, playing: play, last_pos_ms: position_ms })
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Load { target, position_ms, play, fallback_duration_ms } => {
                self.active = None;
                self.standby = None;
                let (source, probed_duration) = match self.open_target(target) {
                    Ok(opened) => opened,
                    Err(err) => {
                        let _ = self.events.send(AudioEvent::Failed(err));
                        return;
                    }
                };
                let slot = match self.build_slot(source, probed_duration, position_ms, play, fallback_duration_ms) {
                    Ok(slot) => slot,
                    Err(err) => {
                        let _ = self.events.send(AudioEvent::Failed(err));
                        return;
                    }
                };
                let duration_ms = slot.duration_ms;
                self.active = Some(slot);
                let _ = self.events.send(AudioEvent::Ready { duration_ms });
                let _ = self.events.send(if play { AudioEvent::Playing } else { AudioEvent::Paused });
                let _ = self.events.send(AudioEvent::Position(position_ms));
            }
            Command::Preload { target, fallback_duration_ms } => {
                self.standby = None;
                if self.sink.is_none() {
                    return;
                }
                if let SourceTarget::Native(track) = &target {
                    if let Some(path) = self.engine.cached_playback_file(track) {
                        if let Ok((source, probed_duration)) = self.open_target(SourceTarget::File(path))
                            && let Ok(slot) = self.build_slot(source, probed_duration, 0, false, fallback_duration_ms)
                        {
                            self.standby = Some(slot);
                        }
                    } else if track.uri.starts_with("deezer:") {
                        // Deezer's Blowfish opens outside the CDM; Widevine sessions belong to one song at a time.
                        let engine = self.engine.clone();
                        let runtime = self.runtime.clone();
                        let track = track.clone();
                        std::thread::spawn(move || {
                            if let Err(err) = runtime.block_on(engine.prepare_native_playback(&track)) {
                                log::debug!("playback cache warm failed: {err}");
                            }
                        });
                    }
                    return;
                }
                match self.open_target(target) {
                    Ok((source, probed_duration)) => {
                        match self.build_slot(source, probed_duration, 0, false, fallback_duration_ms) {
                            Ok(slot) => self.standby = Some(slot),
                            Err(err) => log::warn!("local preload failed: {err}"),
                        }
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

fn worker(
    rx: std_mpsc::Receiver<Command>,
    events: mpsc::UnboundedSender<AudioEvent>,
    engine: Arc<Engine>,
    runtime: tokio::runtime::Handle,
) {
    let mut state = WorkerState { engine, runtime, sink: None, active: None, standby: None, volume: 1.0, events };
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

/// Routes tracks that open natively (local files, downloads, native streams and the playback cache)
/// to [`LocalOutput`] and everything else to the remote browser output (`R`).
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
        if !self.local.native_stream_active() {
            self.remote.prepare();
        }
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
        let dir = std::env::temp_dir().join(format!("surco-decode-{:x}", fastrand::u64(..)));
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
        let dir = std::env::temp_dir().join(format!("surco-hybrid-{:x}", fastrand::u64(..)));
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

    use std::collections::HashMap;
    use std::io::{BufRead, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicBool;

    struct TestHttpServer {
        base: String,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl TestHttpServer {
        fn start(routes: HashMap<String, Vec<u8>>, ignore_range: bool) -> Self {
            Self::start_with(routes, ignore_range, false)
        }

        fn start_with(routes: HashMap<String, Vec<u8>>, ignore_range: bool, reject_head: bool) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let routes = Arc::new(routes);
            let stop = Arc::new(AtomicBool::new(false));
            let log = Arc::new(Mutex::new(Vec::new()));

            let stop_flag = Arc::clone(&stop);
            let log_clone = Arc::clone(&log);
            let thread = std::thread::spawn(move || {
                while !stop_flag.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let routes = Arc::clone(&routes);
                            let log = Arc::clone(&log_clone);
                            std::thread::spawn(move || serve_http_conn(stream, &routes, ignore_range, reject_head, &log));
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self { base, stop, thread: Some(thread), log }
        }
    }

    impl Drop for TestHttpServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn serve_http_conn(
        mut stream: TcpStream,
        routes: &HashMap<String, Vec<u8>>,
        ignore_range: bool,
        reject_head: bool,
        log: &Mutex<Vec<String>>,
    ) {
        // On a Mac it is as the listener is, and would not wait for what was not sent yet.
        stream.set_nonblocking(false).unwrap();
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let Ok(mut reader) = stream.try_clone().map(BufReader::new) else { return };
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_owned();
        let path = parts.next().unwrap_or("").to_owned();
        let mut range_header = None;
        let mut auth_header = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                match name.trim().to_ascii_lowercase().as_str() {
                    "range" => range_header = Some(value.trim().to_owned()),
                    "authorization" => auth_header = Some(value.trim().to_owned()),
                    _ => {}
                }
            }
        }
        log.lock().unwrap().push(format!("{method} {path} range={range_header:?} auth={auth_header:?}"));

        if reject_head && method == "HEAD" {
            let _ = stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        }

        let Some(data) = routes.get(path.as_str()) else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        };

        let mut status = "200 OK";
        let mut body: &[u8] = data;
        let mut content_range = None;
        if !ignore_range
            && let Some(range) = range_header
            && let Some((start, end)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-'))
            && let (Ok(start), Ok(end)) = (start.parse::<usize>(), end.parse::<usize>())
        {
            if start >= data.len() {
                let _ = stream.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            }
            let end = end.min(data.len() - 1);
            status = "206 Partial Content";
            body = &data[start..=end];
            content_range = Some(format!("bytes {start}-{end}/{}", data.len()));
        }

        let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
        if let Some(cr) = content_range {
            head.push_str(&format!("Content-Range: {cr}\r\n"));
        }
        head.push_str("\r\n");
        if stream.write_all(head.as_bytes()).is_err() {
            return;
        }
        if method != "HEAD" {
            let _ = stream.write_all(body);
        }
        let _ = stream.flush();
    }

    fn write_temp_wav(bytes: &[u8]) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("surco-stream-{:x}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ref.wav");
        std::fs::write(&file, bytes).unwrap();
        (dir, file)
    }

    fn assert_seek_samples_match(local: &mut BoxedSource, remote: &mut BoxedSource, ms: u64) {
        local.try_seek(Duration::from_millis(ms)).unwrap();
        remote.try_seek(Duration::from_millis(ms)).unwrap();
        for i in 0..512 {
            let a = local.next();
            let b = remote.next();
            if i < 16 || a.is_some() {
                assert_eq!(a, b, "sample {i} mismatch after seeking to {ms} ms");
            }
        }
    }

    #[test]
    fn single_url_stream_decodes_and_seeks_over_http_ranges() {
        let wav = crate::local::tests::make_wav(20_000);
        let mut routes = HashMap::new();
        routes.insert("/tone.wav".to_owned(), wav);
        let server = TestHttpServer::start(routes, false);

        let spec = StreamSpec {
            urls: vec![format!("{}/tone.wav", server.base)],
            headers: vec![
                ("Authorization".into(), "Bearer tidal-token".into()),
                ("invalid\nheader".into(), "ignored".into()),
            ],
            ext: "wav".into(),
        };
        let (mut remote, duration_ms) = open_stream(&spec).unwrap();
        assert!(duration_ms.is_some_and(|ms| (19_990..=20_010).contains(&ms)));

        let (dir, file) = write_temp_wav(&crate::local::tests::make_wav(20_000));
        let (mut local, _) = open_source(&file).unwrap();
        for ms in [0, 900, 3_333, 18_900] {
            assert_seek_samples_match(&mut local, &mut remote, ms);
        }

        let log = server.log.lock().unwrap();
        assert!(log.iter().any(|line| line.contains("range=Some(\"bytes=") && line.contains("Bearer tidal-token")));
        drop(log);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn multi_segment_stream_matches_concatenated_bytes_and_seek_samples() {
        let wav = crate::local::tests::make_wav(4_000);
        let cuts = [0, 7, 501, 13_331, 13_332, 40_001, 55_555, wav.len()];
        let mut routes = HashMap::new();
        let mut urls = Vec::new();
        for (i, pair) in cuts.windows(2).enumerate() {
            let path = format!("/seg{i}");
            routes.insert(path.clone(), wav[pair[0]..pair[1]].to_vec());
            urls.push(format!("http://SEG_PLACEHOLDER{path}"));
        }
        let server = TestHttpServer::start(routes, false);
        for url in &mut urls {
            *url = url.replace("http://SEG_PLACEHOLDER", &server.base);
        }

        let mut reader = MediaReader::from_spec(&StreamSpec {
            urls: urls.clone(),
            headers: Vec::new(),
            ext: "wav".into(),
        })
        .unwrap();
        assert_eq!(reader.known_len(), Some(wav.len() as u64));

        reader.seek(SeekFrom::Start(13_328)).unwrap();
        let mut across = vec![0_u8; 32];
        reader.read_exact(&mut across).unwrap();
        assert_eq!(&across[..], &wav[13_328..13_360]);

        let tail_pos = reader.seek(SeekFrom::End(-1_500)).unwrap();
        assert_eq!(tail_pos, wav.len() as u64 - 1_500);
        let mut tail = vec![0_u8; 1_500];
        reader.read_exact(&mut tail).unwrap();
        assert_eq!(&tail[..], &wav[wav.len() - 1_500..]);

        let spec = StreamSpec { urls, headers: Vec::new(), ext: "wav".into() };
        let (mut remote, duration_ms) = open_stream(&spec).unwrap();
        assert!(duration_ms.is_some_and(|ms| (3_990..=4_010).contains(&ms)));

        let (dir, file) = write_temp_wav(&wav);
        let (mut local, _) = open_source(&file).unwrap();
        for ms in [0, 5, 210, 777, 2_100, 3_800] {
            assert_seek_samples_match(&mut local, &mut remote, ms);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn server_ignoring_range_falls_back_to_bounded_skip_without_corrupting_audio() {
        let wav = crate::local::tests::make_wav(20_000);
        let mut routes = HashMap::new();
        routes.insert("/tone".to_owned(), wav.clone());
        let server = TestHttpServer::start(routes, true);

        let spec = StreamSpec {
            urls: vec![format!("{}/tone", server.base)],
            headers: Vec::new(),
            ext: "wav".into(),
        };
        let (mut remote, _) = open_stream(&spec).unwrap();
        let (dir, file) = write_temp_wav(&wav);
        let (mut local, _) = open_source(&file).unwrap();

        for ms in [16_000, 2_000, 19_000] {
            assert_seek_samples_match(&mut local, &mut remote, ms);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stream_length_probe_falls_back_to_content_range_when_head_is_rejected() {
        let wav = crate::local::tests::make_wav(3_000);
        let mut routes = HashMap::new();
        routes.insert("/tone".to_owned(), wav);
        let server = TestHttpServer::start_with(routes, false, true);

        let spec = StreamSpec {
            urls: vec![format!("{}/tone", server.base)],
            headers: Vec::new(),
            ext: "wav".into(),
        };
        let reader = MediaReader::from_spec(&spec).unwrap();
        assert_eq!(reader.known_len(), Some(48_044));

        let (mut remote, duration_ms) = open_stream(&spec).unwrap();
        assert!(duration_ms.is_some_and(|ms| (2_990..=3_010).contains(&ms)));
        remote.try_seek(Duration::from_millis(1_500)).unwrap();
        assert!(remote.next().is_some());

        let log = server.log.lock().unwrap();
        assert!(log.iter().any(|line| line.starts_with("HEAD ")));
        assert!(log.iter().any(|line| line.contains("range=Some(\"bytes=0-0\")")));
    }
}
