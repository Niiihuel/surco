//! A song's audio from YouTube Music's own track entries (`ATV`, the `Artist - Topic` audio uploads the
//! labels supply), so offline downloads work where no CDM or FairPlay route does without keys. Reuses
//! `film`'s InnerTube search, `VISIONOS` unciphered player URLs and IP-family download client.

use std::time::Duration;

use serde_json::{Value, json};

use super::{MUSIC, PLAYER_BROWSER, PLAYER_NAME, PLAYER_VERSION, every, first, is_its_own, joined, letters, number};
use crate::models::Track;
use crate::parse::{list, text};
use crate::{Engine, Error, Result};

/// How many matching candidates are asked for their files at most.
const LOOKS: usize = 6;
/// What makes a row another recording than the album track, unless the song itself is named so.
const NOT_IT: [&str; 11] = [
    "live", "cover", "tribute", "karaoke", "slowed", "sped up", "speed up", "nightcore", "reverb", "lyric", "letra",
];

struct Candidate {
    id: String,
    title: String,
    artists: Vec<String>,
    atv: bool,
}

struct AudioStream {
    url: String,
    content_length: Option<u64>,
}

impl Engine {
    pub(crate) async fn youtube_music_audio(&self, track: &Track) -> Result<Vec<u8>> {
        let query = format!("{} {}", track.artist.split(',').next().unwrap_or_default().trim(), track.name);
        let answer = self.ask(MUSIC, "search", json!({ "query": query })).await?;
        let mut ranked: Vec<(i64, Candidate)> = every(&answer, &["musicResponsiveListItemRenderer"])
            .into_iter()
            .filter_map(candidate)
            .filter_map(|c| score(track, &c).map(|s| (s, c)))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0));

        let mut last = Error::Data("YouTube Music has no matching song track for this download".into());
        for (_, candidate) in ranked.into_iter().take(LOOKS) {
            match self.youtube_audio_of(track, &candidate.id).await {
                Ok(bytes) => return Ok(bytes),
                Err(error) => {
                    log::warn!("YouTube Music candidate {} did not download for {}: {error}", candidate.id, track.id);
                    last = error;
                }
            }
        }
        Err(last)
    }

    async fn youtube_audio_of(&self, track: &Track, video: &str) -> Result<Vec<u8>> {
        let visitor = self.visitor().await?;
        let body = json!({
            "context": { "client": { "clientName": PLAYER_NAME, "clientVersion": PLAYER_VERSION, "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
                "osName": "visionOS", "osVersion": "26.5.23O471", "userAgent": PLAYER_BROWSER, "hl": self.config.language, "visitorData": visitor } },
            "videoId": video, "contentCheckOk": true, "racyCheckOk": true,
        });
        let ask = self.http.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false").header("User-Agent", PLAYER_BROWSER);
        let ask = ask.header("X-YouTube-Client-Name", "101").header("X-YouTube-Client-Version", PLAYER_VERSION);
        let answer: Value = ask.header("X-Goog-Visitor-Id", &visitor).timeout(Duration::from_secs(12)).json(&body).send().await?
            .error_for_status()?.json().await?;
        let stream = audio_stream(&answer, track, video)?;

        // googlevideo throttles plain full GETs to ~30 KB/s but answers Range requests at full speed.
        const CHUNK: u64 = 2 << 20;
        let bytes = if let Some(total) = stream.content_length.filter(|total| *total > 0) {
            let mut out = Vec::with_capacity(total as usize);
            let mut start = 0u64;
            while start < total {
                let end = (start + CHUNK - 1).min(total - 1);
                let want = (end - start + 1) as usize;
                let answer = self.families.send(&stream.url, |http| {
                    http.get(&stream.url)
                        .header("User-Agent", PLAYER_BROWSER)
                        .header("Range", format!("bytes={start}-{end}"))
                        .timeout(Duration::from_secs(30))
                }).await?.error_for_status()?;
                let status = answer.status();
                let part = answer.bytes().await?;
                if status == reqwest::StatusCode::OK && start == 0 && part.len() as u64 > want as u64 {
                    return self.check_mp4_bytes(part.to_vec(), Some(total));
                }
                if part.len() != want {
                    return Err(Error::Network(format!("YouTube Music range gave {} of {want} bytes", part.len())));
                }
                out.extend_from_slice(&part);
                start += CHUNK;
            }
            out
        } else {
            let answer = self.families.send(&stream.url, |http| {
                http.get(&stream.url).header("User-Agent", PLAYER_BROWSER).timeout(Duration::from_secs(60))
            }).await?.error_for_status()?;
            answer.bytes().await?.to_vec()
        };
        self.check_mp4_bytes(bytes, stream.content_length)
    }

    fn check_mp4_bytes(&self, bytes: Vec<u8>, expected: Option<u64>) -> Result<Vec<u8>> {
        if bytes.len() < 1024 {
            return Err(Error::Data("YouTube Music audio file is too small to be a song".into()));
        }
        if !matches!(bytes.get(4..8), Some(b"ftyp") | Some(b"styp")) {
            return Err(Error::Data("YouTube Music audio is not an MP4 file".into()));
        }
        if let Some(want) = expected.filter(|want| *want > 0)
            && bytes.len() as u64 != want
        {
            return Err(Error::Network(format!("YouTube Music audio cut short at {} of {want} bytes", bytes.len())));
        }
        Ok(bytes)
    }
}

fn plain(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let end = ["(", "[", " ft.", " feat"].iter().filter_map(|mark| lower.find(mark)).filter(|at| *at > 0).min();
    name[..end.unwrap_or(name.len())].trim().to_owned()
}

/// Match with non-alphanumeric boundaries so "live" rejects a live cut but not "Alive".
fn has_mark(text: &str, mark: &str) -> bool {
    let mut start = 0;
    while let Some(rel) = text[start..].find(mark) {
        let at = start + rel;
        let end = at + mark.len();
        let before_ok = at == 0 || !text[..at].chars().next_back().unwrap().is_alphanumeric();
        let after_ok = end >= text.len() || !text[end..].chars().next().unwrap().is_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = at + 1;
    }
    false
}

fn candidate(row: &Value) -> Option<Candidate> {
    let id = text(&row["playlistItemData"]["videoId"]).or_else(|| text(&row["videoId"]))?;
    if id.is_empty() {
        return None;
    }
    let columns = list(&row["flexColumns"]);
    let title = joined(&columns.first()?["musicResponsiveListItemFlexColumnRenderer"]["text"]);
    if title.is_empty() {
        return None;
    }
    let about_text = columns.get(1).map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"]);
    let mut artists: Vec<String> = Vec::new();
    if let Some(about) = about_text {
        for run in list(&about["runs"]) {
            let ep = &run["navigationEndpoint"]["browseEndpoint"];
            let page = &ep["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"];
            if page.as_str() == Some("MUSIC_PAGE_TYPE_ARTIST") || (ep.is_object() && !run["text"].as_str().is_some_and(|t| t.starts_with(" •"))) {
                if let Some(name) = text(&run["text"]) {
                    if !name.trim().is_empty() && !artists.contains(&name) {
                        artists.push(name);
                    }
                }
            }
        }
        if artists.is_empty() {
            let about_s = joined(about);
            for part in about_s.split(" • ") {
                let part = part.trim();
                if !part.is_empty() && !matches!(part, "Song" | "Video" | "Album" | "Artist") && !part.contains("views") && !part.contains("plays") && !part.contains(':') {
                    artists.push(part.to_owned());
                }
            }
        }
    }
    let types = every(row, &["musicVideoType"]);
    let atv = types.iter().any(|v| v.as_str() == Some("MUSIC_VIDEO_TYPE_ATV"));
    let omv = types.iter().any(|v| v.as_str() == Some("MUSIC_VIDEO_TYPE_OMV"));
    if !atv && !omv {
        return None;
    }
    Some(Candidate { id, title, artists, atv })
}

fn score(track: &Track, c: &Candidate) -> Option<i64> {
    let want_artist = first(&track.artist);
    if want_artist.is_empty() {
        return None;
    }
    let artist_exact = c.artists.iter().any(|a| letters(&a.replace(" - Topic", "")) == want_artist);
    let artist_hit = artist_exact || c.artists.iter().any(|a| {
        let got = letters(&a.replace(" - Topic", ""));
        got.len() >= 3 && want_artist.len() >= 3 && (got.contains(&want_artist) || want_artist.contains(&got))
    });
    if !artist_hit {
        return None;
    }
    let want_name = letters(&track.name);
    let row_name = letters(&c.title);
    let base_match = letters(&plain(&c.title)) == letters(&plain(&track.name));
    if want_name.is_empty() || (row_name != want_name && !base_match) {
        return None;
    }
    let title_lower = c.title.to_lowercase();
    let want_lower = track.name.to_lowercase();
    if NOT_IT.iter().any(|mark| has_mark(&title_lower, mark) && !has_mark(&want_lower, mark)) {
        return None;
    }
    let mut s: i64 = 0;
    if c.atv { s += 1 << 20; }
    if row_name == want_name { s += 1 << 16; }
    if artist_exact { s += 1 << 12; }
    Some(s)
}

fn duration_close(track_ms: u64, stream_ms: u64) -> bool {
    if track_ms == 0 || stream_ms == 0 {
        return true;
    }
    track_ms.abs_diff(stream_ms) <= 4_000u64.max(track_ms / 50)
}

fn audio_stream(answer: &Value, track: &Track, video: &str) -> Result<AudioStream> {
    let status = &answer["playabilityStatus"];
    if status["status"] != "OK" {
        return Err(Error::Data(format!("YouTube cannot play it: {}", status["reason"].as_str().unwrap_or("unavailable"))));
    }
    if answer["videoDetails"]["videoId"].as_str().is_some_and(|found| found != video) {
        return Err(Error::Data("YouTube answered for another video".into()));
    }
    let fallback_ms = answer["videoDetails"]["lengthSeconds"].as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .map(|s| s * 1000)
        .or_else(|| number(&answer["videoDetails"]["lengthSeconds"]).map(|s| s * 1000));

    let mut streams: Vec<(u64, u64, Option<u64>, String)> = Vec::new();
    for format in list(&answer["streamingData"]["adaptiveFormats"]) {
        let Some(mime) = format["mimeType"].as_str() else { continue };
        if !mime.starts_with("audio/mp4") || !mime.contains("mp4a.40.2") {
            continue;
        }
        let Some(url) = text(&format["url"]).filter(|url| is_its_own(url)) else { continue };
        let bitrate = number(&format["bitrate"]).unwrap_or(0);
        let approx_ms = number(&format["approxDurationMs"]);
        streams.push((bitrate, approx_ms.unwrap_or(0), number(&format["contentLength"]), url));
    }
    if let Some(fallback_ms) = fallback_ms {
        if streams.iter().all(|(_, ms, _, _)| *ms == 0) && !duration_close(track.duration_ms, fallback_ms) {
            return Err(Error::Data("YouTube song duration does not match".into()));
        }
    }
    if let Some((_, ms, _, _)) = streams.first() {
        let ms = if *ms > 0 { *ms } else { fallback_ms.unwrap_or(0) };
        if !duration_close(track.duration_ms, ms) {
            return Err(Error::Data(format!("YouTube song duration {ms}ms differs from expected {}ms", track.duration_ms)));
        }
    }
    streams.sort_by_key(|(bitrate, _, _, _)| std::cmp::Reverse(*bitrate));
    streams.into_iter().next().map(|(_, _, content_length, url)| AudioStream { url, content_length })
        .ok_or_else(|| Error::Data("YouTube video has no direct AAC audio file".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(name: &str, artist: &str, ms: u64) -> Track {
        Track { name: name.into(), artist: artist.into(), duration_ms: ms, ..Track::default() }
    }

    fn row(id: &str, title: &str, about_runs: Value, meta_type: &str) -> Value {
        json!({
            "playlistItemData": { "videoId": id },
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                    { "text": title, "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": { "watchEndpointMusicConfig": { "musicVideoType": meta_type } } } } }
                ] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": about_runs } } }
            ]
        })
    }

    fn artist_runs(label: &str, artist: &str) -> Value {
        json!([
            { "text": label },
            { "text": " • " },
            { "text": artist, "navigationEndpoint": { "browseEndpoint": {
                "browseId": "UCx", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } }
            } } }
        ])
    }

    #[test]
    fn an_atv_song_matches_its_artist_and_rejects_other_artists_and_live_versions() {
        let aurora = row("BRpS93I8_Jk", "Runaway", artist_runs("Song", "AURORA"), "MUSIC_VIDEO_TYPE_ATV");
        let c = candidate(&aurora).unwrap();
        assert_eq!(c.id, "BRpS93I8_Jk");
        assert_eq!(c.title, "Runaway");
        assert_eq!(c.artists, vec!["AURORA"]);
        assert!(c.atv && score(&track("Runaway", "AURORA", 251_000), &c).is_some());

        // Another artist's identically named song does not match.
        assert!(score(&track("Runaway", "Bon Jovi", 270_000), &c).is_none());
        // Live or karaoke versions are out unless the song itself is called that.
        for bad in ["Runaway (Live on KEXP)", "Runaway - Karaoke", "Runaway (Sped Up)"] {
            let r = candidate(&row("x", bad, artist_runs("Song", "AURORA"), "MUSIC_VIDEO_TYPE_ATV")).unwrap();
            assert!(score(&track("Runaway", "AURORA", 251_000), &r).is_none(), "{bad}");
        }
        // "Alive" is not rejected for containing "live".
        let alive = candidate(&row("y", "Alive", artist_runs("Song", "Sia"), "MUSIC_VIDEO_TYPE_ATV")).unwrap();
        assert!(score(&track("Alive", "Sia", 270_000), &alive).is_some());

        // ATV beats an official video of the same title.
        let omv = candidate(&row("z", "Runaway", artist_runs("Video", "AURORA"), "MUSIC_VIDEO_TYPE_OMV")).unwrap();
        assert!(score(&track("Runaway", "AURORA", 251_000), &c).unwrap() > score(&track("Runaway", "AURORA", 251_000), &omv).unwrap());
    }

    #[test]
    fn duration_and_aac_lc_format_checks_are_strict() {
        assert!(duration_close(251_000, 251_359));
        assert!(!duration_close(251_000, 268_000));
        let mut answer = json!({
            "playabilityStatus": { "status": "OK" },
            "videoDetails": { "videoId": "v", "lengthSeconds": "251" },
            "streamingData": { "adaptiveFormats": [
                { "itag": 139, "mimeType": "audio/mp4; codecs=\"mp4a.40.5\"", "bitrate": 50494, "approxDurationMs": "251359", "url": "https://cdn.googlevideo.com/he" },
                { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 131609, "approxDurationMs": "251359", "contentLength": "4000000", "url": "https://cdn.googlevideo.com/lc" },
                { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 145680, "url": "https://cdn.googlevideo.com/opus" }
            ] }
        });
        let chosen = audio_stream(&answer, &track("Runaway", "AURORA", 251_000), "v").unwrap();
        assert_eq!(chosen.url, "https://cdn.googlevideo.com/lc");
        assert_eq!(chosen.content_length, Some(4_000_000));

        answer["playabilityStatus"]["status"] = "LOGIN_REQUIRED".into();
        assert!(audio_stream(&answer, &track("Runaway", "AURORA", 251_000), "v").is_err());
        answer["playabilityStatus"]["status"] = "OK".into();
        assert!(audio_stream(&answer, &track("Runaway", "AURORA", 200_000), "v").is_err());
    }

    #[tokio::test]
    #[ignore = "hits live YouTube Music"]
    async fn live_youtube_music_downloads_match_artist_and_title() {
        let dir = std::env::temp_dir().join(format!("surco-yt-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let engine = Engine::new(crate::Config { data_dir: dir.clone(), language: "es".into() }).unwrap();
        for (i, (name, artist, ms)) in [
            ("Runaway", "AURORA", 251_000),
            ("Runaway", "Bon Jovi", 231_000),
            ("Tití Me Preguntó", "Bad Bunny", 244_000),
        ].into_iter().enumerate() {
            let t = track(name, artist, ms);
            let bytes = engine.youtube_music_audio(&t).await.unwrap();
            assert_eq!(&bytes[4..8], b"ftyp");
            assert!(bytes.len() > 1_000_000);
            let out = dir.join(format!("{i}.m4a"));
            std::fs::write(&out, &bytes).unwrap();
            eprintln!("downloaded {} - {} -> {}", artist, name, out.display());
        }
        eprintln!("OUT_DIR={}", dir.display());
    }
}
