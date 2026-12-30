//! Offline local music library: scans user-selected audio files and folders, reads tags,
//! durations, embedded or folder cover art, and optional sidecar/embedded lyrics.
//!
//! Everything uses the `local:` URI scheme so local songs, albums, artists and covers coexist
//! cleanly in the queue, library and search alongside Deezer, and work with no network or account.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use symphonia::core::codecs::CODEC_TYPE_NULL;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey, StandardVisualKey, Value};
use symphonia::core::probe::Hint;

use crate::models::{Item, Kind, LyricLine, Lyrics, Section, Sheet, Track};
use crate::parse::id;
use crate::{Engine, Error, Result, now_ms};

pub const SCHEME: &str = "local:";
pub const COVER_PREFIX: &str = "local:cover:";
/// Managed subfolder inside `data_dir` where mobile imports are copied so they survive restarts.
pub const MANAGED_DIR: &str = "local";
const COVERS_DIR: &str = "local-covers";
/// Maximum recursion depth when walking a user-selected directory.
const MAX_DEPTH: usize = 16;
/// Maximum cover image size accepted (matches `Engine::picture`).
const MAX_COVER_BYTES: usize = 8 << 20;
/// Maximum file size for fallback packet-by-packet duration scanning when container metadata lacks `n_frames`.
const MAX_DURATION_SCAN_BYTES: u64 = 128 << 20;

const EXTENSIONS: [&str; 14] = [
    "flac", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "wav", "aif", "aiff", "webm", "mka", "caf",
];

const COVER_NAMES: [&str; 5] = ["cover", "folder", "front", "album", "artwork"];
const COVER_EXTS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// Whether an address belongs to the offline local library.
pub fn owns(uri: &str) -> bool {
    uri.starts_with(SCHEME)
}

/// Whether a picture URL points to a cached local cover.
pub fn is_cover(url: &str) -> bool {
    url.starts_with(COVER_PREFIX)
}

/// Whether a filesystem path has a supported audio extension.
pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|known| ext.eq_ignore_ascii_case(known)))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalTrack {
    pub track: Track,
    pub path: String,
    pub album_artist: String,
    pub track_number: u32,
    pub disc_number: u32,
    pub year: String,
    pub size: u64,
    pub modified_ms: u64,
    pub added_at: u64,
    pub cover_id: Option<String>,
    pub lyrics: Option<String>,
}

/// Persisted offline library index.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// User-imported directories and individual file paths.
    pub roots: Vec<String>,
    /// Indexed audio files.
    pub tracks: Vec<LocalTrack>,
    /// Favorited local track IDs.
    pub favorites: BTreeSet<String>,
    /// Canonical paths explicitly removed from the library so rescanning a watched folder does not re-add them.
    pub excluded: BTreeSet<String>,
    /// Rebuilt once after a scan, even when a playlist has thousands of songs.
    #[serde(skip)]
    recordings: OnceLock<HashMap<(String, String), Vec<usize>>>,
}

// Some RIFF INFO fields include their terminating NUL, also in older library indexes.
fn tag_text(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\0' || c.is_whitespace())
}

// Keep version names, guest artists and punctuation. A live take is a different recording.
fn normalized(text: &str) -> String {
    tag_text(text).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

impl Library {
    fn recording(&self, title: &str, artist: &str, album: &str, duration: u64) -> Option<&LocalTrack> {
        if self.tracks.is_empty() || tag_text(title).is_empty() || tag_text(artist).is_empty() || duration == 0 {
            return None;
        }
        let index = self.recordings.get_or_init(|| {
            let mut index = HashMap::new();
            for (at, entry) in self.tracks.iter().enumerate() {
                let key = (normalized(&entry.track.name), normalized(&entry.track.artist));
                index.entry(key).or_insert_with(Vec::new).push(at);
            }
            index
        });
        let candidates = index.get(&(normalized(title), normalized(artist)))?;
        let album = normalized(album);
        let mut same = candidates.iter().filter_map(|&at| self.tracks.get(at)).filter(|entry| {
            let song = &entry.track;
            // The catalog can round a duration to whole seconds.
            song.duration_ms > 0 && song.duration_ms.abs_diff(duration) <= 1500
                && (album.is_empty() || song.album.is_empty() || normalized(&song.album) == album)
        });
        let only = same.next()?;
        same.next().is_none().then_some(only)
    }
}

/// Deterministic 24-character lowercase hex identifier (two salted 64-bit FNV-1a passes).
fn hash_bytes(bytes: &[u8]) -> String {
    const OFFSET_A: u64 = 0xcbf2_9ce4_8422_2325;
    const OFFSET_B: u64 = 0x8422_2325_cbf2_9ce4;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut a = OFFSET_A;
    let mut b = OFFSET_B;
    for &byte in bytes {
        a ^= u64::from(byte);
        a = a.wrapping_mul(PRIME);
        b ^= u64::from(byte.wrapping_add(0x5a));
        b = b.wrapping_mul(PRIME);
    }
    format!("{a:016x}{:08x}", (b >> 32) as u32)
}

fn hash_text(text: &str) -> String {
    hash_bytes(text.as_bytes())
}

fn canonical_string(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
}

fn modified_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn parse_leading_u32(text: &str) -> Option<u32> {
    let digits: String = text.trim().chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| digits.parse().ok()).flatten()
}

fn parse_year(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.len() >= 4 && trimmed.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        let year = &trimmed[..4];
        if year != "0000" {
            return Some(year.to_owned());
        }
    }
    None
}

fn primary_artist(artist: &str) -> &str {
    artist.split([',', ';']).next().map(str::trim).unwrap_or_default()
}

fn album_uri(album_artist: &str, album: &str) -> Option<String> {
    let album = album.trim();
    if album.is_empty() {
        return None;
    }
    let key = format!("album:{}\0{}", album_artist.trim().to_lowercase(), album.to_lowercase());
    Some(format!("{SCHEME}album:{}", hash_text(&key)))
}

fn artist_uri(artist: &str) -> Option<String> {
    let artist = primary_artist(artist);
    if artist.is_empty() {
        return None;
    }
    Some(format!("{SCHEME}artist:{}", hash_text(&format!("artist:{}", artist.to_lowercase()))))
}

#[derive(Default)]
struct Tags {
    title: Option<String>,
    artist: Option<String>,
    album_artist: Option<String>,
    album: Option<String>,
    track_number: Option<u32>,
    disc_number: Option<u32>,
    year: Option<String>,
    lyrics: Option<String>,
    cover: Option<Vec<u8>>,
    cover_is_front: bool,
}

impl Tags {
    fn absorb(&mut self, revision: &MetadataRevision) {
        for tag in revision.tags() {
            let value = match &tag.value {
                Value::String(text) => tag_text(text).to_owned(),
                Value::UnsignedInt(num) => num.to_string(),
                Value::SignedInt(num) => num.to_string(),
                _ => continue,
            };
            if value.is_empty() {
                continue;
            }
            match tag.std_key {
                Some(StandardTagKey::TrackTitle) => self.title = Some(value),
                Some(StandardTagKey::Artist) => self.artist = Some(value),
                Some(StandardTagKey::AlbumArtist) => self.album_artist = Some(value),
                Some(StandardTagKey::Album) => self.album = Some(value),
                Some(StandardTagKey::TrackNumber) => self.track_number = parse_leading_u32(&value),
                Some(StandardTagKey::DiscNumber) => self.disc_number = parse_leading_u32(&value),
                Some(StandardTagKey::Date | StandardTagKey::OriginalDate | StandardTagKey::ReleaseDate) => {
                    if let Some(year) = parse_year(&value) {
                        self.year = Some(year);
                    }
                }
                Some(StandardTagKey::Lyrics) => self.lyrics = Some(value),
                _ => {
                    let key = tag.key.to_ascii_lowercase();
                    if self.lyrics.is_none() && (key == "lyrics" || key == "unsyncedlyrics" || key == "uslt" || key == "©lyr") {
                        self.lyrics = Some(value);
                    }
                }
            }
        }
        for visual in revision.visuals() {
            if visual.data.is_empty() || visual.data.len() > MAX_COVER_BYTES {
                continue;
            }
            let is_front = visual.usage == Some(StandardVisualKey::FrontCover);
            if self.cover.is_none() || (is_front && !self.cover_is_front) {
                self.cover = Some(visual.data.to_vec());
                self.cover_is_front = is_front;
            }
        }
    }
}

/// Looks for a standard folder cover image beside the audio file.
fn sibling_cover(audio_path: &Path) -> Option<Vec<u8>> {
    let dir = audio_path.parent()?;
    let entries = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(usize, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else { continue };
        if !COVER_EXTS.iter().any(|known| ext.eq_ignore_ascii_case(known)) {
            continue;
        }
        if let Some(rank) = COVER_NAMES.iter().position(|name| stem.eq_ignore_ascii_case(name))
            && best.as_ref().is_none_or(|(prev, _)| rank < *prev)
        {
            best = Some((rank, path));
        }
    }
    let (_, path) = best?;
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_COVER_BYTES as u64 {
        return None;
    }
    std::fs::read(path).ok()
}

fn save_cover(covers_dir: &Path, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    let cover_id = hash_bytes(bytes);
    if std::fs::create_dir_all(covers_dir).is_err() {
        return None;
    }
    let target = covers_dir.join(format!("{cover_id}.img"));
    if target.is_file() {
        return Some(cover_id);
    }
    let part = covers_dir.join(format!("{cover_id}.tmp"));
    std::fs::write(&part, bytes).ok()?;
    std::fs::rename(&part, &target).ok()?;
    Some(cover_id)
}

/// Computes duration in milliseconds from track codec parameters, falling back to packet duration summation.
fn duration_ms(
    format: &mut dyn symphonia::core::formats::FormatReader,
    track_id: u32,
    params: &symphonia::core::codecs::CodecParameters,
    file_size: u64,
) -> u64 {
    let delay = u64::from(params.delay.unwrap_or(0));
    if let Some(n_frames) = params.n_frames {
        let playable_frames = n_frames.saturating_sub(delay);
        if let Some(time_base) = params.time_base {
            let time = time_base.calc_time(playable_frames);
            return time.seconds.saturating_mul(1000).saturating_add((time.frac * 1000.0).round() as u64);
        }
        if let Some(rate) = params.sample_rate.filter(|rate| *rate > 0) {
            return playable_frames.saturating_mul(1000) / u64::from(rate);
        }
    }
    if file_size > MAX_DURATION_SCAN_BYTES {
        return 0;
    }
    let mut total_units = 0_u64;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() == track_id {
            total_units = total_units.saturating_add(packet.dur());
        }
    }
    let playable = total_units.saturating_sub(delay);
    if let Some(time_base) = params.time_base {
        let time = time_base.calc_time(playable);
        return time.seconds.saturating_mul(1000).saturating_add((time.frac * 1000.0).round() as u64);
    }
    params
        .sample_rate
        .filter(|rate| *rate > 0)
        .map_or(0, |rate| playable.saturating_mul(1000) / u64::from(rate))
}

/// Cleans common leading track-number prefixes like `"01 - Song"` or `"03. Song"` when falling back to a filename.
fn fallback_title(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Unknown").trim();
    let bytes = stem.as_bytes();
    let digits = bytes.iter().take_while(|byte| byte.is_ascii_digit()).count();
    if (1..=3).contains(&digits) && digits < stem.len() {
        let rest = stem[digits..].trim_start();
        for sep in [" - ", " – ", ". ", "- ", "_ "] {
            if let Some(stripped) = rest.strip_prefix(sep).map(str::trim).filter(|s| !s.is_empty()) {
                return stripped.to_owned();
            }
        }
    }
    if stem.is_empty() { "Unknown".into() } else { stem.to_owned() }
}

/// Reads metadata, duration, and cover art from one audio file. Returns `None` if unreadable or not audio.
pub fn probe_file(path: &Path, covers_dir: &Path, added_at: u64) -> Option<LocalTrack> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }
    let mut probed =
        symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).ok()?;
    let audio_track = probed.format.tracks().iter().find(|track| track.codec_params.codec != CODEC_TYPE_NULL)?;
    let (track_id, params) = (audio_track.id, audio_track.codec_params.clone());

    let mut tags = Tags::default();
    if let Some(mut pre) = probed.metadata.get()
        && let Some(rev) = pre.skip_to_latest()
    {
        tags.absorb(rev);
    }
    if let Some(rev) = probed.format.metadata().skip_to_latest() {
        tags.absorb(rev);
    }
    let dur_ms = duration_ms(probed.format.as_mut(), track_id, &params, meta.len());

    let cover_bytes = tags.cover.or_else(|| sibling_cover(path));
    let cover_id = cover_bytes.as_deref().and_then(|bytes| save_cover(covers_dir, bytes));

    let canonical = canonical_string(path);
    let track_id_hex = hash_text(&canonical);
    let name = tags.title.unwrap_or_else(|| fallback_title(path));
    let artist = tags.artist.or_else(|| tags.album_artist.clone()).unwrap_or_default();
    let album = tags.album.unwrap_or_default();
    let album_artist = tags.album_artist.unwrap_or_else(|| primary_artist(&artist).to_owned());
    let cover_url = cover_id.as_ref().map(|id| format!("{COVER_PREFIX}{id}"));

    let track = Track {
        id: track_id_hex.clone(),
        uri: format!("{SCHEME}track:{track_id_hex}"),
        name,
        artist: artist.clone(),
        album: album.clone(),
        cover_url,
        duration_ms: dur_ms,
        playable: true,
        album_uri: album_uri(&album_artist, &album),
        artist_uri: artist_uri(&artist),
        played_at: 0,
        ..Track::default()
    };

    Some(LocalTrack {
        track,
        path: canonical,
        album_artist,
        track_number: tags.track_number.unwrap_or(0),
        disc_number: tags.disc_number.unwrap_or(0),
        year: tags.year.unwrap_or_default(),
        size: meta.len(),
        modified_ms: modified_ms(&meta),
        added_at,
        cover_id,
        lyrics: tags.lyrics,
    })
}

/// Collects supported audio files from a file or directory tree without following symlink cycles.
fn collect_audio_files(root: &Path, out: &mut Vec<PathBuf>) {
    fn walk(dir: &Path, depth: usize, visited: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
        if depth > MAX_DEPTH {
            return;
        }
        let Ok(canon) = std::fs::canonicalize(dir) else { return };
        if !visited.insert(canon) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        children.sort();
        for path in children {
            if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with('.')) {
                continue;
            }
            if path.is_dir() {
                walk(&path, depth + 1, visited, out);
            } else if path.is_file() && is_audio_file(&path) {
                out.push(path);
            }
        }
    }

    if root.is_file() {
        if is_audio_file(root) {
            out.push(root.to_path_buf());
        }
    } else if root.is_dir() {
        walk(root, 0, &mut HashSet::new(), out);
    }
}

/// Parses synced LRC (`[mm:ss.xx]`) or plain text lyrics into [`Lyrics`].
pub fn parse_lyrics(raw: &str) -> Option<Lyrics> {
    let mut timed = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some((tag, after_close)) = after_open.split_once(']') else { break };
            if let Some(ms) = parse_lrc_timestamp(tag) {
                stamps.push(ms);
                rest = after_close;
            } else {
                // Metadata tag like [ar:Artist] or [ti:Title] on its own line.
                rest = after_close;
                stamps.clear();
                break;
            }
        }
        let words = rest.trim();
        for start_ms in stamps {
            timed.push(LyricLine { start_ms, end_ms: 0, words: words.to_owned() });
        }
    }
    if !timed.is_empty() {
        timed.sort_by_key(|line| line.start_ms);
        for index in 0..timed.len() {
            if let Some(next) = timed.get(index + 1) {
                timed[index].end_ms = next.start_ms;
            }
        }
        // Drop empty instrumental markers if all lines would otherwise be empty.
        if timed.iter().any(|line| !line.words.is_empty()) {
            return Some(Lyrics { synced: true, lines: timed });
        }
    }
    let plain: Vec<LyricLine> = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| LyricLine { start_ms: 0, end_ms: 0, words: line.to_owned() })
        .collect();
    (!plain.is_empty()).then_some(Lyrics { synced: false, lines: plain })
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (mins, secs_part) = tag.trim().split_once(':')?;
    let mins: u64 = mins.parse().ok()?;
    let (secs, millis) = match secs_part.split_once(['.', ':']) {
        Some((s, frac)) => {
            let s: u64 = s.parse().ok()?;
            let ms = match frac.len() {
                1 => frac.parse::<u64>().ok()? * 100,
                2 => frac.parse::<u64>().ok()? * 10,
                3 => frac.parse::<u64>().ok()?,
                n if n > 3 => frac[..3].parse::<u64>().ok()?,
                _ => return None,
            };
            (s, ms)
        }
        None => (secs_part.parse::<u64>().ok()?, 0),
    };
    Some(mins.saturating_mul(60_000).saturating_add(secs.saturating_mul(1000)).saturating_add(millis))
}

/// Checks for a sidecar `.lrc` file next to the audio file, then falls back to embedded lyrics.
fn read_track_lyrics(local: &LocalTrack) -> Option<Lyrics> {
    let lrc_path = Path::new(&local.path).with_extension("lrc");
    if let Ok(text) = std::fs::read_to_string(&lrc_path)
        && let Some(parsed) = parse_lyrics(&text)
    {
        return Some(parsed);
    }
    local.lyrics.as_deref().and_then(parse_lyrics)
}

fn counted(songs: usize) -> String {
    format!("{songs} {}", if songs == 1 { "song" } else { "songs" })
}

fn sort_album_tracks(tracks: &mut [&LocalTrack]) {
    tracks.sort_by(|a, b| {
        (a.disc_number, a.track_number, a.track.name.to_lowercase(), &a.path).cmp(&(
            b.disc_number,
            b.track_number,
            b.track.name.to_lowercase(),
            &b.path,
        ))
    });
}

impl Engine {
    fn covers_dir(&self) -> PathBuf {
        self.config.data_dir.join(COVERS_DIR)
    }

    pub fn managed_local_dir(&self) -> PathBuf {
        self.config.data_dir.join(MANAGED_DIR)
    }

    /// Imports one or more files or folders into the offline local library. Returns how many
    /// new songs were added.
    pub fn import_local(&self, paths: &[PathBuf]) -> Result<usize> {
        let mut requested_roots = Vec::new();
        let mut discovered = Vec::new();
        for path in paths {
            if !path.exists() {
                continue;
            }
            requested_roots.push(canonical_string(path));
            collect_audio_files(path, &mut discovered);
        }
        if discovered.is_empty() {
            return Err(Error::Data("No supported audio files found there".into()));
        }

        let covers_dir = self.covers_dir();
        let now = now_ms();
        let existing: HashMap<String, LocalTrack> =
            self.store.read(|saved| saved.local.tracks.iter().map(|entry| (entry.path.clone(), entry.clone())).collect());

        let mut added = 0_usize;
        let mut updated: Vec<LocalTrack> = Vec::new();
        let mut imported_paths: HashSet<String> = HashSet::new();

        for file_path in discovered {
            let canon = canonical_string(&file_path);
            if !imported_paths.insert(canon.clone()) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&file_path) else { continue };
            let (size, mtime) = (meta.len(), modified_ms(&meta));
            if let Some(prev) = existing.get(&canon)
                && prev.size == size
                && prev.modified_ms == mtime
            {
                continue;
            }
            let added_at = existing.get(&canon).map_or(now, |prev| prev.added_at);
            if let Some(entry) = probe_file(&file_path, &covers_dir, added_at) {
                if !existing.contains_key(&canon) {
                    added += 1;
                }
                updated.push(entry);
            }
        }

        if added == 0 && updated.is_empty() && requested_roots.is_empty() {
            return Err(Error::Data("No supported audio files found there".into()));
        }

        let managed = canonical_string(&self.managed_local_dir());
        self.store.update(|saved| {
            saved.local.recordings.take();
            for root in requested_roots {
                // Files inside the managed dir are already scanned automatically via `managed_local_dir`.
                if root != managed && !root.starts_with(&format!("{managed}{}", std::path::MAIN_SEPARATOR))
                    && !saved.local.roots.contains(&root)
                {
                    saved.local.roots.push(root);
                }
            }
            // Explicit re-import clears exclusion for those paths.
            for path in &imported_paths {
                saved.local.excluded.remove(path);
            }
            let mut by_path: HashMap<String, usize> =
                saved.local.tracks.iter().enumerate().map(|(i, t)| (t.path.clone(), i)).collect();
            for entry in updated {
                if let Some(&idx) = by_path.get(&entry.path) {
                    saved.local.tracks[idx] = entry;
                } else {
                    by_path.insert(entry.path.clone(), saved.local.tracks.len());
                    saved.local.tracks.push(entry);
                }
            }
        })?;
        self.downloads.send_modify(|_| {});
        Ok(added)
    }

    /// Re-scans all imported roots and the app's managed local folder, refreshing modified files
    /// and pruning files that no longer exist. Returns total local tracks indexed.
    pub fn rescan_local(&self) -> Result<usize> {
        let (mut roots, existing, excluded) = self.store.read(|saved| {
            let existing: HashMap<String, LocalTrack> =
                saved.local.tracks.iter().map(|entry| (entry.path.clone(), entry.clone())).collect();
            (saved.local.roots.clone(), existing, saved.local.excluded.clone())
        });
        let managed = self.managed_local_dir();
        if managed.is_dir() {
            roots.push(canonical_string(&managed));
        }

        let mut discovered = Vec::new();
        for root in &roots {
            collect_audio_files(Path::new(root), &mut discovered);
        }

        let covers_dir = self.covers_dir();
        let now = now_ms();
        let mut seen = HashSet::new();
        let mut next_tracks = Vec::new();

        for file_path in discovered {
            let canon = canonical_string(&file_path);
            if excluded.contains(&canon) || !seen.insert(canon.clone()) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&file_path) else { continue };
            let (size, mtime) = (meta.len(), modified_ms(&meta));
            if let Some(prev) = existing.get(&canon)
                && prev.size == size
                && prev.modified_ms == mtime
            {
                next_tracks.push(prev.clone());
                continue;
            }
            let added_at = existing.get(&canon).map_or(now, |prev| prev.added_at);
            if let Some(entry) = probe_file(&file_path, &covers_dir, added_at) {
                next_tracks.push(entry);
            }
        }

        let count = next_tracks.len();
        self.store.update(|saved| {
            saved.local.recordings.take();
            saved.local.roots.retain(|root| Path::new(root).exists());
            let alive_ids: HashSet<String> = next_tracks.iter().map(|t| t.track.id.clone()).collect();
            saved.local.favorites.retain(|fav| alive_ids.contains(fav));
            saved.local.tracks = next_tracks;
        })?;
        self.downloads.send_modify(|_| {});
        Ok(count)
    }

    /// Removes a local track, album, or artist from the local library index.
    /// Deletes the underlying audio file ONLY if it lives inside the app's managed `local/` copy directory.
    pub fn remove_local(&self, uri: &str) -> Result<()> {
        let managed = canonical_string(&self.managed_local_dir());
        let managed_prefix = format!("{managed}{}", std::path::MAIN_SEPARATOR);
        let removed_paths = self.store.update(|saved| {
            saved.local.recordings.take();
            let mut removed = Vec::new();
            saved.local.tracks.retain(|entry| {
                let matches = entry.track.uri == uri
                    || entry.track.album_uri.as_deref() == Some(uri)
                    || entry.track.artist_uri.as_deref() == Some(uri);
                if matches {
                    saved.local.favorites.remove(&entry.track.id);
                    removed.push(entry.path.clone());
                }
                !matches
            });
            for path in &removed {
                if !path.starts_with(&managed_prefix) {
                    saved.local.excluded.insert(path.clone());
                }
                saved.local.roots.retain(|root| root != path);
            }
            removed
        })?;
        for path in removed_paths {
            if path.starts_with(&managed_prefix) {
                let _ = std::fs::remove_file(&path);
            }
        }
        self.downloads.send_modify(|_| {});
        Ok(())
    }

    pub fn has_local(&self) -> bool {
        self.store.read(|saved| !saved.local.tracks.is_empty())
    }

    /// All local songs, newest added first (and album order within the same import batch).
    pub fn local_tracks(&self) -> Vec<Track> {
        self.store.read(|saved| {
            let mut list: Vec<&LocalTrack> = saved.local.tracks.iter().collect();
            list.sort_by(|a, b| {
                b.added_at
                    .cmp(&a.added_at)
                    .then_with(|| a.album_artist.to_lowercase().cmp(&b.album_artist.to_lowercase()))
                    .then_with(|| a.track.album.to_lowercase().cmp(&b.track.album.to_lowercase()))
                    .then_with(|| (a.disc_number, a.track_number, a.track.name.to_lowercase()).cmp(&(
                        b.disc_number,
                        b.track_number,
                        b.track.name.to_lowercase(),
                    )))
            });
            list.into_iter().map(|entry| entry.track.clone()).collect()
        })
    }

    /// Local albums grouped by `(album_artist, album)`, newest added first.
    pub fn local_albums(&self) -> Vec<Item> {
        self.store.read(|saved| {
            let mut groups: HashMap<&str, (u64, &LocalTrack)> = HashMap::new();
            for entry in &saved.local.tracks {
                let Some(uri) = entry.track.album_uri.as_deref() else { continue };
                groups
                    .entry(uri)
                    .and_modify(|(latest, chosen)| {
                        *latest = (*latest).max(entry.added_at);
                        if chosen.track.cover_url.is_none() && entry.track.cover_url.is_some() {
                            *chosen = entry;
                        }
                    })
                    .or_insert((entry.added_at, entry));
            }
            let mut albums: Vec<(u64, Item)> = groups
                .into_iter()
                .map(|(uri, (added, entry))| {
                    (
                        added,
                        Item {
                            uri: uri.to_owned(),
                            name: entry.track.album.clone(),
                            subtitle: if entry.album_artist.is_empty() {
                                entry.track.artist.clone()
                            } else {
                                entry.album_artist.clone()
                            },
                            cover_url: entry.track.cover_url.clone(),
                            kind: Kind::Album,
                            track: None,
                            explicit: false,
                        },
                    )
                })
                .collect();
            albums.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
            albums.into_iter().map(|(_, item)| item).collect()
        })
    }

    /// Local artists grouped by primary artist, sorted alphabetically.
    pub fn local_artists(&self) -> Vec<Item> {
        self.store.read(|saved| {
            let mut groups: BTreeMap<String, Item> = BTreeMap::new();
            for entry in &saved.local.tracks {
                let Some(uri) = entry.track.artist_uri.as_deref() else { continue };
                let name = primary_artist(&entry.track.artist);
                if name.is_empty() {
                    continue;
                }
                let key = name.to_lowercase();
                groups
                    .entry(key)
                    .and_modify(|item| {
                        if item.cover_url.is_none() && entry.track.cover_url.is_some() {
                            item.cover_url = entry.track.cover_url.clone();
                        }
                    })
                    .or_insert_with(|| Item {
                        uri: uri.to_owned(),
                        name: name.to_owned(),
                        subtitle: String::new(),
                        cover_url: entry.track.cover_url.clone(),
                        kind: Kind::Artist,
                        track: None,
                        explicit: false,
                    });
            }
            groups.into_values().collect()
        })
    }

    /// Detail sheet for a `local:album:<id>` or `local:artist:<id>`.
    pub fn local_sheet(&self, address: &str) -> Result<Sheet> {
        let (kind, _) = address.strip_prefix(SCHEME).and_then(|rest| rest.split_once(':')).unwrap_or_default();
        self.store.read(|saved| match kind {
            "album" => {
                let mut rows: Vec<&LocalTrack> =
                    saved.local.tracks.iter().filter(|entry| entry.track.album_uri.as_deref() == Some(address)).collect();
                if rows.is_empty() {
                    return Err(Error::Data("Local album not found".into()));
                }
                sort_album_tracks(&mut rows);
                let first = rows[0];
                let cover_url = rows.iter().find_map(|entry| entry.track.cover_url.clone());
                let year = rows.iter().find_map(|entry| (!entry.year.is_empty()).then(|| entry.year.clone())).unwrap_or_default();
                let owner = if first.album_artist.is_empty() { first.track.artist.clone() } else { first.album_artist.clone() };
                Ok(Sheet {
                    name: first.track.album.clone(),
                    owner,
                    detail: if year.is_empty() { counted(rows.len()) } else { year },
                    cover_url,
                    tracks: rows.into_iter().map(|entry| entry.track.clone()).collect(),
                    ..Sheet::default()
                })
            }
            "artist" => {
                let mut rows: Vec<&LocalTrack> =
                    saved.local.tracks.iter().filter(|entry| entry.track.artist_uri.as_deref() == Some(address)).collect();
                if rows.is_empty() {
                    return Err(Error::Data("Local artist not found".into()));
                }
                sort_album_tracks(&mut rows);
                let name = primary_artist(&rows[0].track.artist).to_owned();
                let cover_url = rows.iter().find_map(|entry| entry.track.cover_url.clone());
                let mut seen_albums = HashSet::new();
                let albums: Vec<Item> = rows
                    .iter()
                    .filter_map(|entry| {
                        let uri = entry.track.album_uri.as_ref()?;
                        if !seen_albums.insert(uri.clone()) {
                            return None;
                        }
                        Some(Item {
                            uri: uri.clone(),
                            name: entry.track.album.clone(),
                            subtitle: if entry.year.is_empty() { name.clone() } else { entry.year.clone() },
                            cover_url: entry.track.cover_url.clone(),
                            kind: Kind::Album,
                            track: None,
                            explicit: false,
                        })
                    })
                    .collect();
                let sections = if albums.is_empty() {
                    Vec::new()
                } else {
                    vec![Section { title: "Albums".into(), items: albums }]
                };
                Ok(Sheet {
                    name,
                    cover_url,
                    tracks: rows.into_iter().map(|entry| entry.track.clone()).collect(),
                    sections,
                    ..Sheet::default()
                })
            }
            _ => Err(Error::Data("Local page not found".into())),
        })
    }

    pub fn local_track(&self, uri: &str) -> Option<Track> {
        self.store.read(|saved| saved.local.tracks.iter().find(|entry| entry.track.uri == uri).map(|entry| entry.track.clone()))
    }

    /// Only an unambiguous, unchanged file the user imported can stand in for a catalog song.
    pub fn matching_file(&self, title: &str, artist: &str, album: &str, duration: u64) -> Option<Track> {
        let (track, path, size, modified) = self.store.read(|saved| {
            let entry = saved.local.recording(title, artist, album, duration)?;
            Some((entry.track.clone(), entry.path.clone(), entry.size, entry.modified_ms))
        })?;
        let file = std::fs::metadata(path).ok()?;
        (file.is_file() && size > 0 && file.len() == size && modified_ms(&file) == modified).then_some(track)
    }

    pub fn local_copy(&self, song: &Track) -> Option<Track> {
        if !song.uri.starts_with("spotify:track:") && !song.uri.starts_with("deezer:track:") {
            return None;
        }
        self.matching_file(&song.name, &song.artist, &song.album, song.duration_ms)
    }

    pub fn local_path(&self, uri: &str) -> Option<PathBuf> {
        self.store.read(|saved| saved.local.tracks.iter().find(|entry| entry.track.uri == uri).map(|entry| PathBuf::from(&entry.path)))
    }

    pub fn local_lyrics(&self, track: &Track) -> Option<Lyrics> {
        let entry = self.store.read(|saved| saved.local.tracks.iter().find(|entry| entry.track.uri == track.uri).cloned())?;
        read_track_lyrics(&entry)
    }

    /// Reads cached bytes for a `local:cover:<id>` URL without touching the network.
    pub fn local_cover(&self, url: &str) -> Result<Vec<u8>> {
        let cover_id = url.strip_prefix(COVER_PREFIX).unwrap_or_default();
        if cover_id.is_empty() || !cover_id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(Error::Data("Invalid local cover".into()));
        }
        let path = self.covers_dir().join(format!("{cover_id}.img"));
        if let Ok(bytes) = std::fs::read(&path) {
            return Ok(bytes);
        }
        // Cache file was cleared: re-extract on demand from any matching track.
        let source = self.store.read(|saved| {
            saved.local.tracks.iter().find(|entry| entry.cover_id.as_deref() == Some(cover_id)).map(|entry| PathBuf::from(&entry.path))
        });
        if let Some(audio) = source
            && let Some(probed) = probe_file(&audio, &self.covers_dir(), 0)
            && probed.cover_id.as_deref() == Some(cover_id)
            && let Ok(bytes) = std::fs::read(&path)
        {
            return Ok(bytes);
        }
        Err(Error::Data("Local cover not found".into()))
    }

    pub fn is_local_favorite(&self, uri: &str) -> bool {
        self.store.read(|saved| saved.local.favorites.contains(id(uri)))
    }

    pub fn set_local_favorite(&self, uri: &str, on: bool) -> Result<()> {
        self.store.update(|saved| {
            if on {
                saved.local.favorites.insert(id(uri).to_owned());
            } else {
                saved.local.favorites.remove(id(uri));
            }
        })?;
        Ok(())
    }

    pub fn local_liked(&self) -> Vec<Track> {
        self.store.read(|saved| {
            saved
                .local
                .tracks
                .iter()
                .filter(|entry| saved.local.favorites.contains(&entry.track.id))
                .map(|entry| entry.track.clone())
                .collect()
        })
    }

    /// Searches local songs, albums, and artists case-insensitively.
    pub fn local_search(&self, words: &str) -> (Vec<Item>, Vec<Track>) {
        let needle = words.trim().to_lowercase();
        if needle.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let matches = |a: &str, b: &str| a.to_lowercase().contains(&needle) || b.to_lowercase().contains(&needle);
        let songs: Vec<Track> = self
            .local_tracks()
            .into_iter()
            .filter(|track| matches(&track.name, &track.artist) || track.album.to_lowercase().contains(&needle))
            .collect();
        let mut items: Vec<Item> = self
            .local_albums()
            .into_iter()
            .filter(|item| matches(&item.name, &item.subtitle))
            .collect();
        items.extend(self.local_artists().into_iter().filter(|item| matches(&item.name, "")));
        (items, songs)
    }

    /// Offline autoplay suggestions for local tracks: same artist first, then other local tracks.
    pub fn local_autoplay(&self, seed: &Track, skip: &HashSet<String>) -> Vec<Track> {
        let seed_artist = primary_artist(&seed.artist).to_lowercase();
        let mut same_artist = Vec::new();
        let mut others = Vec::new();
        for track in self.local_tracks() {
            if track.uri == seed.uri || skip.contains(&track.uri) {
                continue;
            }
            if !seed_artist.is_empty() && primary_artist(&track.artist).to_lowercase() == seed_artist {
                same_artist.push(track);
            } else {
                others.push(track);
            }
        }
        fastrand::shuffle(&mut same_artist);
        fastrand::shuffle(&mut others);
        same_artist.extend(others);
        same_artist.truncate(20);
        same_artist
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::Config;

    /// Builds a valid minimal 16-bit mono PCM WAV file of `duration_ms` milliseconds at 8 kHz.
    pub(crate) fn make_wav(duration_ms: u32) -> Vec<u8> {
        let sample_rate: u32 = 8_000;
        let num_samples = sample_rate * duration_ms / 1000;
        let data_size = num_samples * 2;
        let mut wav = Vec::with_capacity(44 + data_size as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_size).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1_u16.to_le_bytes()); // mono
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        wav.extend_from_slice(&2_u16.to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());
        for i in 0..num_samples {
            let sample = ((i as f32 * 0.25).sin() * 12_000.0) as i16;
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    /// The scanner gets the same metadata as the catalog, from a generated test tone.
    pub(crate) fn tagged_wav(duration_ms: u32, title: &str, artist: &str, album: &str) -> Vec<u8> {
        let mut wav = make_wav(duration_ms);
        let mut info = b"LIST\0\0\0\0INFO".to_vec();
        for (name, value) in [(b"INAM", title), (b"IART", artist), (b"IPRD", album)] {
            info.extend_from_slice(name);
            info.extend_from_slice(&(value.len() as u32 + 1).to_le_bytes());
            info.extend_from_slice(value.as_bytes());
            info.push(0);
            if info.len() % 2 == 1 {
                info.push(0);
            }
        }
        let length = info.len() as u32 - 8;
        info[4..8].copy_from_slice(&length.to_le_bytes());
        wav.splice(36..36, info);
        let length = wav.len() as u32 - 8;
        wav[4..8].copy_from_slice(&length.to_le_bytes());
        wav
    }

    #[test]
    fn a_catalog_match_needs_one_unchanged_file_of_the_same_recording() {
        let (engine, dir) = temp_engine("match");
        let one = dir.join("one.wav");
        let two = dir.join("two.wav");
        let file = tagged_wav(6000, "South Wind", "Sol", "Summer");
        std::fs::write(&one, &file).unwrap();
        engine.import_local(std::slice::from_ref(&one)).unwrap();
        let found = || engine.matching_file(" SOUTH   wind ", "SOL", "summer", 5700);
        assert_eq!(found().unwrap().uri, engine.local_tracks()[0].uri);
        assert_eq!(found().unwrap().artist, "Sol");
        assert_eq!(normalized("Sol\0 "), "sol");
        for (title, artist, album, duration) in [
            ("South Wind (Live)", "Sol", "Summer", 6000), ("South Wind", "", "Summer", 6000),
            ("South Wind", "Sol", "Winter", 6000), ("South Wind", "Sol", "Summer", 0),
            ("South Wind", "Sol", "Summer", 8000), ("South Wind", "Luna", "Summer", 6000),
        ] {
            assert!(engine.matching_file(title, artist, album, duration).is_none());
        }
        std::fs::write(&two, &file).unwrap();
        engine.import_local(std::slice::from_ref(&two)).unwrap();
        assert!(found().is_none());
        std::fs::remove_file(&two).unwrap();
        engine.rescan_local().unwrap();
        assert!(found().is_some());
        std::fs::write(&one, b"changed").unwrap();
        assert!(found().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn temp_engine(name: &str) -> (std::sync::Arc<Engine>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("stopify-local-{name}-{:x}", fastrand::u64(..)));
        let engine = Engine::new(Config { data_dir: dir.clone(), language: "en".into() }).unwrap();
        (engine, dir)
    }

    #[test]
    fn imports_scans_deduplicates_covers_and_removes_without_deleting_external_files() {
        let (engine, dir) = temp_engine("import");
        let music_dir = dir.join("user-music");
        std::fs::create_dir_all(&music_dir).unwrap();
        let wav_path = music_dir.join("01 - Morning Tide.wav");
        std::fs::write(&wav_path, make_wav(500)).unwrap();
        // Folder cover picked up automatically beside the audio file.
        let cover_bytes = b"\x89PNG\r\n\x1a\nfake-cover-data";
        std::fs::write(music_dir.join("cover.png"), cover_bytes).unwrap();
        // Sidecar synced lyrics.
        std::fs::write(music_dir.join("01 - Morning Tide.lrc"), "[00:01.50]First line\n[00:04.00]Second line\n").unwrap();

        let added = engine.import_local(&[music_dir.clone()]).unwrap();
        assert_eq!(added, 1);
        let tracks = engine.local_tracks();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].name, "Morning Tide");
        assert!(tracks[0].uri.starts_with("local:track:"));
        assert!(tracks[0].duration_ms >= 480 && tracks[0].duration_ms <= 520);
        let cover_url = tracks[0].cover_url.as_deref().unwrap();
        assert!(is_cover(cover_url));
        assert_eq!(engine.local_cover(cover_url).unwrap(), cover_bytes);

        let lyrics = engine.local_lyrics(&tracks[0]).unwrap();
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!((lyrics.lines[0].start_ms, lyrics.lines[0].end_ms, lyrics.lines[0].words.as_str()), (1500, 4000, "First line"));

        // Favorites work completely offline.
        engine.set_local_favorite(&tracks[0].uri, true).unwrap();
        assert!(engine.is_local_favorite(&tracks[0].uri));
        assert_eq!(engine.local_liked().len(), 1);

        // Removing an external file removes it from the index, preserves the original file, and stays excluded on rescan.
        engine.remove_local(&tracks[0].uri).unwrap();
        assert!(wav_path.is_file());
        assert!(engine.local_tracks().is_empty());
        assert_eq!(engine.rescan_local().unwrap(), 0);

        // Managed copy in `data_dir/local/` IS deleted when removed.
        let managed = engine.managed_local_dir();
        std::fs::create_dir_all(&managed).unwrap();
        let copy = managed.join("Managed.wav");
        std::fs::write(&copy, make_wav(250)).unwrap();
        assert_eq!(engine.rescan_local().unwrap(), 1);
        let managed_uri = engine.local_tracks()[0].uri.clone();
        engine.remove_local(&managed_uri).unwrap();
        assert!(!copy.exists());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parses_synced_lrc_with_multiple_timestamps_and_plain_lyrics() {
        let synced = parse_lyrics("[ti:Test]\n[00:10.5][01:02.250]Chorus\n[00:20.00]Verse").unwrap();
        assert!(synced.synced);
        let rows: Vec<_> = synced.lines.iter().map(|line| (line.start_ms, line.end_ms, line.words.as_str())).collect();
        assert_eq!(rows, [(10_500, 20_000, "Chorus"), (20_000, 62_250, "Verse"), (62_250, 0, "Chorus")]);

        let plain = parse_lyrics("Line one\n\nLine two").unwrap();
        assert!(!plain.synced);
        assert_eq!(plain.lines.len(), 2);
        assert!(parse_lyrics("   \n\t").is_none());
    }

    #[test]
    fn cleans_leading_track_numbers_in_fallback_titles() {
        assert_eq!(fallback_title(Path::new("/music/01 - Dawn.flac")), "Dawn");
        assert_eq!(fallback_title(Path::new("/music/12. Dusk.mp3")), "Dusk");
        assert_eq!(fallback_title(Path::new("/music/1984.mp3")), "1984");
    }
}
