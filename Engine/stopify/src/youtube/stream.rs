//! Choosing a playable file is separate from reading the YouTube Music catalog.

use std::cmp::Reverse;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::{StatusCode, Url};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use super::{Families, PLAYER_BROWSER, PLAYER_NAME, PLAYER_VERSION, REFUSED, missing};
use crate::connect::Source;
use crate::models::Track;
use crate::{Engine, Error, Result, apart, mp4, now_ms};

const MAX_ENTRIES: usize = 24;
const MAX_AGE_MS: u64 = 10 * 60_000;
const UNAVAILABLE_MS: u64 = 3 * 60_000;
const EXPIRY_MARGIN_MS: u64 = 60_000;
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(12);
const PROBE_BYTES: u64 = 4096;

/// Authorization, rate limits and explicit restrictions apply to the whole request.
pub(crate) fn retryable(error: &Error) -> bool {
    !matches!(error, Error::Unavailable(_) | Error::Auth(_) | Error::Http { status: 401 | 403 | 429 | 451, .. })
}

struct Entry {
    result: std::result::Result<Source, String>,
    until: u64,
}

type Slot = Arc<OnceCell<Entry>>;

/// Only verified addresses and explicit unavailability are remembered, never the audio or a network failure.
#[derive(Default)]
pub(crate) struct Streams(Mutex<VecDeque<(String, Slot)>>);

impl Streams {
    fn slot(&self, video: &str, now: u64) -> Slot {
        let mut entries = self.0.lock().unwrap();
        entries.retain(|(_, slot)| slot.get().is_none_or(|entry| entry.until > now));
        if let Some((_, slot)) = entries.iter().find(|(id, _)| id == video) {
            return slot.clone();
        }
        if entries.len() == MAX_ENTRIES {
            entries.pop_front();
        }
        let slot = Arc::new(OnceCell::new());
        entries.push_back((video.to_owned(), slot.clone()));
        slot
    }

    pub(crate) fn forget(&self, video: &str) {
        self.0.lock().unwrap().retain(|(id, _)| id != video);
    }

    /// One request per video, including when preload and play arrive together.
    async fn resolve(&self, video: &str, load: impl Future<Output = Result<(Source, u64)>>) -> Result<Source> {
        let slot = self.slot(video, now_ms());
        let entry = slot
            .get_or_try_init(|| async {
                match tokio::time::timeout(RESOLVE_TIMEOUT, load).await {
                    Ok(Ok((source, until))) => Ok(Entry { result: Ok(source), until }),
                    Ok(Err(Error::Unavailable(reason))) => Ok(Entry { result: Err(reason), until: now_ms() + UNAVAILABLE_MS }),
                    Ok(Err(error)) => Err(error),
                    Err(_) => Err(Error::Network("YouTube took too long to find the audio".into())),
                }
            })
            .await?;
        entry.result.clone().map_err(Error::Unavailable)
    }
}

pub(super) struct Files {
    audio: Vec<File>,
    pub(super) video: Vec<File>,
}

pub(super) struct File {
    url: String,
    length: Option<u64>,
    index_end: Option<u64>,
    until: u64,
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

impl File {
    fn read(format: &Value, now: u64, expires: u64) -> Option<Self> {
        let raw = format["url"].as_str()?;
        let url = Url::parse(raw).ok()?;
        let host = url.host_str()?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || !(host == "googlevideo.com" || host.ends_with(".googlevideo.com"))
            || raw.contains(['\r', '\n', '"'])
        {
            return None;
        }
        let mut expires = expires;
        let mut length = number(&format["contentLength"]);
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "expire" => expires = expires.min(value.parse::<u64>().ok()?.checked_mul(1000)?),
                "clen" if length.is_none() => length = value.parse().ok(),
                _ => {}
            }
        }
        let until = (now + MAX_AGE_MS).min(expires.saturating_sub(EXPIRY_MARGIN_MS));
        if until <= now || length == Some(0) {
            return None;
        }
        Some(Self { url: raw.into(), length, index_end: number(&format["indexRange"]["end"]), until })
    }
}

/// The desktop MediaSource and the iOS playlist both need fragmented MP4. Android can also open WebM.
fn audio_rank(format: &Value, android: bool) -> Option<(bool, u8, Reverse<u64>)> {
    let default = &format["audioTrack"]["audioIsDefault"];
    if default == false {
        return None;
    }
    let mime = format["mimeType"].as_str().unwrap_or_default();
    let mut parts = mime.split(';').map(str::trim);
    let container = parts.next().unwrap_or_default();
    let codec = parts.find_map(|part| part.strip_prefix("codecs=")).map(|value| value.trim_matches('"')).unwrap_or_default();
    let main = format["itag"] == 140;
    let rank = if (main && mime.is_empty()) || (container == "audio/mp4" && (codec == "mp4a.40.2" || (main && codec.is_empty()))) {
        u8::from(!main)
    } else if android && container == "audio/webm" && codec == "opus" {
        2
    } else {
        return None;
    };
    Some((default != true, rank, Reverse(number(&format["bitrate"]).unwrap_or(0))))
}

fn formats(answer: &Value, video_id: &str, now: u64) -> Result<Files> {
    let status = &answer["playabilityStatus"];
    if status["status"] != "OK" {
        let reason = status["reason"].as_str().unwrap_or("unavailable");
        let message = format!("YouTube cannot play this song: {reason}");
        return Err(match status["status"].as_str() {
            Some("UNPLAYABLE" | "LOGIN_REQUIRED" | "AGE_CHECK_REQUIRED" | "CONTENT_CHECK_REQUIRED" | "LIVE_STREAM_OFFLINE") => Error::Unavailable(message),
            _ => Error::Data(message),
        });
    }
    if answer["videoDetails"]["videoId"].as_str().is_some_and(|found| found != video_id) {
        return Err(Error::Data("YouTube answered for another song".into()));
    }
    let data = &answer["streamingData"];
    let expires = number(&data["expiresInSeconds"]).map_or(u64::MAX, |seconds| now.saturating_add(seconds.saturating_mul(1000)));
    let mut audio = Vec::new();
    let mut video = Vec::new();
    for format in crate::parse::list(&data["adaptiveFormats"]) {
        let mime = format["mimeType"].as_str().unwrap_or_default();
        let side = number(&format["width"]).unwrap_or(0).min(number(&format["height"]).unwrap_or(0));
        if let Some(rank) = audio_rank(format, cfg!(target_os = "android")) {
            if let Some(file) = File::read(format, now, expires) {
                audio.push((rank, file));
            }
        } else if mime.starts_with("video/mp4")
            && mime.contains("avc1")
            && (1..=1080).contains(&side)
            && let Some(file) = File::read(format, now, expires).filter(|file| file.index_end.is_some())
        {
            video.push((Reverse(side), file));
        }
    }
    audio.sort_by_key(|(rank, _)| *rank);
    video.sort_by_key(|(rank, _)| *rank);
    Ok(Files { audio: audio.into_iter().map(|(_, file)| file).collect(), video: video.into_iter().map(|(_, file)| file).collect() })
}

impl Engine {
    pub(super) async fn files(&self, video: &str) -> Result<Files> {
        let visitor = self.visitor(None).await?;
        let body = json!({
            "context": { "client": { "clientName": PLAYER_NAME, "clientVersion": PLAYER_VERSION, "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
                "osName": "visionOS", "osVersion": "26.5.23O471", "userAgent": PLAYER_BROWSER, "hl": self.config.language, "visitorData": visitor } },
            "videoId": video, "contentCheckOk": true, "racyCheckOk": true,
        });
        let ask = self.http.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false").header("User-Agent", PLAYER_BROWSER);
        let ask = ask.header("X-YouTube-Client-Name", "101").header("X-YouTube-Client-Version", PLAYER_VERSION);
        let answer = ask.header("X-Goog-Visitor-Id", &visitor).timeout(Duration::from_secs(8)).json(&body).send().await?;
        let answer = answer.error_for_status()?.json().await?;
        formats(&answer, video, now_ms())
    }

    pub(crate) async fn youtube_source(&self, track: &Track) -> Result<Source> {
        let (me, video) = (self.arc(), track.id.clone());
        // The song that was getting ready to follow is often the one chosen next: that ends its wait, but not this search.
        let found = apart(async move { me.streams.resolve(&video, me.whole_audio(&video)).await }).await;
        // Said outside of `resolve`, which would remember it of the song.
        found.map_err(|error| match error {
            Error::Http { status: 401 | 403 | 429, .. } => Error::Unavailable(REFUSED.into()),
            error => error,
        })
    }

    /// Some of the names YouTube gives get only the beginning of most files, whichever way they are asked for.
    async fn whole_audio(&self, video: &str) -> Result<(Source, u64)> {
        let visitor = self.visitor(None).await?;
        match self.choose_audio(self.files(video).await?).await {
            Err(refused @ Error::Http { status: 403, .. }) => {
                if self.visitor(Some(&visitor)).await.is_err() {
                    return Err(refused);
                }
                self.choose_audio(self.files(video).await?).await
            }
            result => result,
        }
    }

    async fn choose_audio(&self, files: Files) -> Result<(Source, u64)> {
        let mut last = missing("compatible audio");
        for file in files.audio.into_iter().take(3) {
            match self.audio_file(&file).await {
                Ok(source) => return Ok((source, file.until)),
                Err(error) if !retryable(&error) => return Err(error),
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    /// Some addresses serve only the beginning. Verify the tail of the chosen audio, even if video was listed first.
    async fn audio_file(&self, file: &File) -> Result<Source> {
        let range = match file.length {
            Some(length) => format!("bytes={}-{}", length.saturating_sub(PROBE_BYTES), length - 1),
            None => format!("bytes=-{PROBE_BYTES}"),
        };
        read_range(&self.families, &file.url, &range, None, file.length, Duration::from_secs(4)).await?;
        let playlist = if cfg!(target_os = "ios") { Some(mp4::playlist(&file.url, &self.index(file).await?.1, "")) } else { None };
        Ok(Source { url: file.url.clone(), license_url: "", license_headers: Vec::new(), playlist })
    }

    pub(super) async fn index(&self, file: &File) -> Result<(Vec<u8>, Vec<mp4::Piece>)> {
        let end = file.index_end.filter(|end| *end < 1 << 20).ok_or_else(|| missing("usable index"))?;
        let head = self.part(file, 0, end).await?;
        let pieces = mp4::pieces(&head).ok_or_else(|| missing("index"))?;
        Ok((head, pieces))
    }

    pub(super) async fn part(&self, file: &File, from: u64, to: u64) -> Result<Vec<u8>> {
        if from > to || to - from >= 32 << 20 {
            return Err(missing("valid file range"));
        }
        let range = format!("bytes={from}-{to}");
        read_range(&self.families, &file.url, &range, Some((from, to)), file.length, Duration::from_secs(15)).await
    }
}

/// Check both the declared interval and the bytes actually received. Never buffer an unbounded reply.
async fn read_range(families: &Families, url: &str, range: &str, interval: Option<(u64, u64)>, length: Option<u64>, timeout: Duration) -> Result<Vec<u8>> {
    let mut answer = families.send(url, |http| http.get(url).header("Range", range).timeout(timeout)).await?;
    if answer.status() != StatusCode::PARTIAL_CONTENT {
        return Err(Error::Http { status: answer.status().as_u16(), body: "YouTube did not give the file range".into() });
    }
    let header = answer.headers().get("content-range").and_then(|value| value.to_str().ok());
    let expected = header.and_then(|header| range_size(header, interval, length)).ok_or_else(|| missing("matching file range"))?;
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        if chunk.len() > expected - bytes.len() {
            return Err(missing("matching file size"));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.len() != expected {
        return Err(Error::Network("YouTube cut the file short".into()));
    }
    Ok(bytes)
}

fn range_size(header: &str, interval: Option<(u64, u64)>, length: Option<u64>) -> Option<usize> {
    let (bytes, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let total = total.parse::<u64>().ok()?;
    let (from, to) = bytes.split_once('-')?;
    let received = (from.parse::<u64>().ok()?, to.parse::<u64>().ok()?);
    let expected = interval.unwrap_or((total.saturating_sub(PROBE_BYTES), total.checked_sub(1)?));
    if length.is_some_and(|length| length != total) || received != expected || expected.1 >= total {
        return None;
    }
    usize::try_from(expected.1.checked_sub(expected.0)? + 1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn response(files: Value) -> Value {
        json!({ "playabilityStatus": { "status": "OK" }, "videoDetails": { "videoId": "song" }, "streamingData": { "adaptiveFormats": files } })
    }

    fn source(url: &str) -> Result<(Source, u64)> {
        Ok((Source { url: url.into(), license_url: "", license_headers: Vec::new(), playlist: None }, now_ms() + MAX_AGE_MS))
    }

    #[test]
    fn only_android_can_fall_back_to_webm_after_aac() {
        let aac = json!({ "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"" });
        let opus = json!({ "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 160000 });
        assert!(audio_rank(&opus, false).is_none());
        assert!(audio_rank(&aac, true).unwrap() < audio_rank(&opus, true).unwrap());
    }

    #[test]
    fn a_video_listed_first_and_a_dub_are_never_the_audio_probe() {
        let answer = response(json!([
            { "mimeType": "video/mp4; codecs=\"avc1.42\"", "url": "https://cdn.googlevideo.com/video", "width": 960, "height": 540, "indexRange": { "end": "100" } },
            { "itag": 140, "url": "https://cdn.googlevideo.com/dub", "audioTrack": { "audioIsDefault": false } },
            { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://cdn.googlevideo.com/webm" },
            { "itag": 141, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://cdn.googlevideo.com/alternative" },
            { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://cdn.googlevideo.com/main?clen=4000000" }
        ]));
        let files = formats(&answer, "song", 0).unwrap();
        assert_eq!(files.audio.len(), if cfg!(target_os = "android") { 3 } else { 2 });
        assert_eq!(files.audio[0].length, Some(4_000_000));
        assert!(files.audio[1].url.ends_with("/alternative"));
        assert_eq!(files.video[0].index_end, Some(100));
        assert!(matches!(formats(&answer, "different", 0), Err(Error::Data(_))));
    }

    #[test]
    fn addresses_are_limited_by_both_expiries_and_only_the_media_host_is_accepted() {
        let mut answer = response(json!([
            { "itag": 140, "url": "https://cdn.googlevideo.com/a?expire=180" },
            { "itag": 140, "url": "https://cdn.googlevideo.com/b?expire=900" },
            { "itag": 140, "url": "https://cdn.googlevideo.com/c?expire=61" },
            { "itag": 140, "url": "https://cdn.googlevideo.com.other.example/foo" },
            { "itag": 140, "url": "https://user@cdn.googlevideo.com/foo" },
            { "itag": 140, "url": "http://cdn.googlevideo.com/foo" },
            { "itag": 140, "url": "https://cdn.googlevideo.com/zero", "contentLength": "0" },
            { "itag": 140, "signatureCipher": "not a direct address" }
        ]));
        answer["streamingData"]["expiresInSeconds"] = "300".into();
        let files = formats(&answer, "song", 1000).unwrap();
        assert_eq!(files.audio.iter().map(|file| file.until).collect::<Vec<_>>(), [120_000, 241_000]);
    }

    #[test]
    fn explicit_restrictions_and_temporary_failures_are_different() {
        for state in ["LOGIN_REQUIRED", "UNPLAYABLE", "AGE_CHECK_REQUIRED", "LIVE_STREAM_OFFLINE"] {
            let answer = json!({ "playabilityStatus": { "status": state, "reason": "denied" } });
            assert!(matches!(formats(&answer, "song", 0), Err(Error::Unavailable(reason)) if reason.contains("denied")));
        }
        assert!(matches!(formats(&json!({}), "song", 0), Err(Error::Data(_))));
    }

    #[test]
    fn only_the_requested_interval_and_total_size_count() {
        assert_eq!(range_size("bytes 0-3/4", None, None), Some(4));
        assert_eq!(range_size("bytes 4096-8191/8192", None, Some(8192)), Some(4096));
        assert_eq!(range_size("bytes 0-4095/8192", None, Some(8192)), None);
        assert_eq!(range_size("bytes 0-4095/4096", None, Some(8192)), None);
        assert_eq!(range_size("bytes 4-7/10", Some((4, 7)), None), Some(4));
        assert_eq!(range_size("bytes 4-7/7", Some((4, 7)), None), None);
        assert_eq!(range_size("bytes 0-0/0", None, None), None);
    }

    #[tokio::test]
    async fn concurrent_loads_share_the_result_until_expiry_or_playback_failure() {
        let streams = Streams::default();
        let calls = Cell::new(0);
        let load = || async {
            calls.set(calls.get() + 1);
            tokio::time::sleep(Duration::from_millis(5)).await;
            source("first")
        };
        let (one, two) = tokio::join!(streams.resolve("v", load()), streams.resolve("v", load()));
        assert_eq!((one.unwrap().url, two.unwrap().url), ("first".into(), "first".into()));
        assert_eq!(calls.get(), 1);
        streams.forget("v");
        assert_eq!(streams.resolve("v", async { source("new") }).await.unwrap().url, "new");
        let _ = streams.slot("v", now_ms() + MAX_AGE_MS);
        assert_eq!(streams.resolve("v", async { source("newer") }).await.unwrap().url, "newer");
        for id in 0..MAX_ENTRIES + 2 {
            streams.resolve(&id.to_string(), async { source("other") }).await.unwrap();
        }
        assert_eq!(streams.0.lock().unwrap().len(), MAX_ENTRIES);
    }

    #[tokio::test]
    async fn unavailability_is_short_lived_and_a_transient_error_is_immediately_retryable() {
        let streams = Streams::default();
        let unavailable = async { Err(Error::Unavailable("private".into())) };
        assert!(matches!(streams.resolve("a", unavailable).await, Err(Error::Unavailable(_))));
        assert!(matches!(streams.resolve("a", async { panic!("must not ask again") }).await, Err(Error::Unavailable(_))));
        let _ = streams.slot("a", now_ms() + UNAVAILABLE_MS);
        assert!(streams.resolve("a", async { source("available") }).await.is_ok());
        let interrupted = async { Err(Error::Network("offline".into())) };
        assert!(matches!(streams.resolve("b", interrupted).await, Err(Error::Network(_))));
        assert!(streams.resolve("b", async { source("online") }).await.is_ok());
    }

    #[tokio::test]
    async fn a_cancelled_preload_neither_blocks_other_tracks_nor_poisons_this_one() {
        let streams = Streams::default();
        let preload = streams.resolve("a", std::future::pending());
        let play = streams.resolve("b", async { source("other") });
        let (cancelled, other) = tokio::join!(tokio::time::timeout(Duration::from_millis(10), preload), play);
        assert!(cancelled.is_err());
        assert_eq!(other.unwrap().url, "other");
        assert_eq!(streams.resolve("a", async { source("next") }).await.unwrap().url, "next");
    }

    #[tokio::test]
    async fn a_name_that_was_changed_already_or_a_short_while_ago_is_not_changed_again() {
        let data_dir = std::env::temp_dir().join(format!("stopify-visitor-{:x}", fastrand::u64(..)));
        let engine = Engine::new(crate::Config { data_dir, device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: false }).unwrap();
        engine.store.update(|saved| (saved.device.visitor, saved.device.renewed_at) = ("new".into(), now_ms())).unwrap();
        assert_eq!(engine.visitor(None).await.unwrap(), "new");
        assert_eq!(engine.visitor(Some("old")).await.unwrap(), "new");
        assert!(matches!(engine.visitor(Some("new")).await, Err(Error::Unavailable(why)) if why == REFUSED));
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn playback_checks_real_bytes_of_the_chosen_audio_and_stops_at_a_refusal() {
        let data_dir = std::env::temp_dir().join(format!("stopify-stream-{:x}", fastrand::u64(..)));
        let engine = Engine::new(crate::Config { data_dir, device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: false }).unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for (path, status, body) in [
                ("short", "206 Partial Content", "abc"),
                ("ignored", "200 OK", "abcd"),
                ("good", "206 Partial Content", "abcd"),
                ("refused", "403 Forbidden", ""),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await.unwrap());
                }
                let request = String::from_utf8(request).unwrap().to_lowercase();
                assert!(request.starts_with(&format!("get /{path} ")));
                assert!(request.contains("\r\nrange: bytes=0-3\r\n"));
                let reply = format!("HTTP/1.1 {status}\r\nContent-Range: bytes 0-3/4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let file = |path| File { url: format!("http://{address}/{path}"), length: Some(4), index_end: None, until: now_ms() + MAX_AGE_MS };
        let files = Files { audio: vec![file("short"), file("ignored"), file("good")], video: vec![file("video")] };
        let (chosen, _) = engine.choose_audio(files).await.unwrap();
        assert!(chosen.url.ends_with("/good"));
        let denied = Files { audio: vec![file("refused"), file("never")], video: vec![] };
        assert!(matches!(engine.choose_audio(denied).await, Err(Error::Http { status: 403, .. })));
        server.await.unwrap();
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }
}
