//! What goes behind a song: some seconds, without sound, of its official video in YouTube, which Deezer has none of.

use std::cmp::Reverse;
use std::time::Duration;

use reqwest::{StatusCode, Url};
use serde_json::{Value, json};

mod audio;
mod family;
pub(crate) use family::Families;

use crate::models::Track;
use crate::parse::{list, text};
use crate::{BROWSER, Engine, Error, Result, mp4};

const MUSIC: (&str, &str, &str) = ("https://music.youtube.com", "WEB_REMIX", "1.20261201.01.00");
const SITE: (&str, &str, &str) = ("https://www.youtube.com", "WEB", "2.20261201.01.00");
/// The one that gets addresses which open as they are.
const PLAYER_NAME: &str = "VISIONOS";
const PLAYER_VERSION: &str = "1.02";
const PLAYER_BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
/// What a search is narrowed to: videos.
const VIDEOS: &str = "EgWKAQIQAWoMEA4QChADEAQQCRAF";
/// How long what goes behind a song is.
const CLIP: f64 = 8.0;
/// How many of those that may be the one are looked at.
const LOOKS: usize = 3;
/// What says that a video is another thing than the song's: its words or a picture over the audio, or a copy of somebody.
const NOT_IT: [&str; 12] =
    ["lyric", "letra", "subtitul", "sub español", "traduc", "slowed", "sped up", "speed up", "reverb", "nightcore", "karaoke", "audio"];

struct Video {
    id: String,
    name: String,
    artist: String,
    seen: u64,
}

fn missing(what: &str) -> Error {
    Error::Data(format!("YouTube has no {what} there"))
}

impl Engine {
    /// The name YouTube gives this device, which keeps it until the app closes.
    async fn visitor(&self) -> Result<String> {
        let mut name = self.visitor.lock().await;
        if name.is_empty() {
            let answer = self.http.get("https://www.youtube.com/sw.js_data").header("User-Agent", PLAYER_BROWSER).send().await?;
            let answer = answer.error_for_status()?.text().await?;
            // It begins with a mark that keeps it from being run.
            let data: Value = serde_json::from_str(&answer[answer.find('[').unwrap_or(0)..])?;
            *name = text(&data[0][2][0][0][13]).ok_or_else(|| Error::Data("YouTube did not take this device".into()))?;
        }
        Ok(name.clone())
    }

    /// Asks what one of its sites asks.
    async fn ask(&self, (site, name, version): (&str, &str, &str), operation: &str, mut body: Value) -> Result<Value> {
        let visitor = self.visitor().await?;
        // In English, which is how the views are read.
        body["context"]["client"] = json!({ "clientName": name, "clientVersion": version, "hl": "en", "visitorData": visitor });
        let ask = self.http.post(format!("{site}/youtubei/v1/{operation}?prettyPrint=false"));
        let ask = ask.header("User-Agent", BROWSER).header("Origin", site).header("X-Goog-Visitor-Id", visitor);
        Ok(ask.json(&body).send().await?.error_for_status()?.json().await?)
    }

    /// Apple's moving cover of a song of theirs, for a screen held upright. [`Engine::clip`] opens it too.
    pub async fn motion(&self, track: &Track) -> Result<Option<String>> {
        if !track.uri.starts_with(crate::apple::SCHEME) {
            return self.film(track).await;
        }
        self.apple.film(track).await
    }

    /// The official video of a song, if it has one.
    pub async fn film(&self, track: &Track) -> Result<Option<String>> {
        let artist = track.artist.split(',').next().unwrap_or_default().trim();
        let answer = self.ask(MUSIC, "search", json!({ "query": format!("{artist} {}", track.name), "params": VIDEOS })).await?;
        let rows = every(&answer, &["musicResponsiveListItemRenderer"]);
        let official = rows.into_iter().filter(|row| every(row, &["musicVideoType"]).iter().any(|kind| **kind == "MUSIC_VIDEO_TYPE_OMV"));
        for video in closest(track, official.filter_map(video).collect()).into_iter().take(LOOKS) {
            // YouTube Music also gives the artist what others upload with the song: only the page of the video says whose it is.
            if is_theirs(track, &self.ask(SITE, "next", json!({ "videoId": video.id })).await?) {
                return Ok(Some(video.id));
            }
        }
        Ok(None)
    }

    /// Some seconds of a video, without sound.
    pub async fn clip(&self, video: &str) -> Result<Vec<u8>> {
        if let Some(album) = video.strip_prefix(crate::apple::MOTION) {
            return self.apple.clip(album).await;
        }
        let mut last = missing("video");
        for file in self.files(video).await?.iter().take(2) {
            match self.clip_from(file).await {
                Err(error) => last = error,
                clip => return clip,
            }
        }
        Err(last)
    }

    async fn clip_from(&self, file: &File) -> Result<Vec<u8>> {
        let head = self.part(file, 0, file.index_end).await?;
        let pieces = mp4::pieces(&head).filter(|pieces| !pieces.is_empty()).ok_or_else(|| missing("index"))?;
        let length = pieces.last().map_or(0.0, |last| last.end);
        // Past its titles, and before its end.
        let from = pieces.iter().position(|piece| piece.start >= length / 3.0).unwrap_or(0);
        let some = &pieces[from..];
        let to = some.iter().position(|piece| piece.end - some[0].start >= CLIP).unwrap_or(some.len() - 1);
        let bytes = self.part(file, some[0].from, some[to].to).await?;
        mp4::cut(&head, &bytes, some[to].end - some[0].start).ok_or_else(|| Error::Data("this video is not known".into()))
    }

    async fn files(&self, video: &str) -> Result<Vec<File>> {
        let visitor = self.visitor().await?;
        let body = json!({
            "context": { "client": { "clientName": PLAYER_NAME, "clientVersion": PLAYER_VERSION, "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
                "osName": "visionOS", "osVersion": "26.5.23O471", "userAgent": PLAYER_BROWSER, "hl": self.config.language, "visitorData": visitor } },
            "videoId": video, "contentCheckOk": true, "racyCheckOk": true,
        });
        let ask = self.http.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false").header("User-Agent", PLAYER_BROWSER);
        let ask = ask.header("X-YouTube-Client-Name", "101").header("X-YouTube-Client-Version", PLAYER_VERSION);
        let answer = ask.header("X-Goog-Visitor-Id", &visitor).timeout(Duration::from_secs(8)).json(&body).send().await?;
        files(&answer.error_for_status()?.json().await?, video)
    }

    async fn part(&self, file: &File, from: u64, to: u64) -> Result<Vec<u8>> {
        if from > to || to - from >= 32 << 20 {
            return Err(missing("valid file range"));
        }
        let ask = |http: &reqwest::Client| http.get(&file.url).header("Range", format!("bytes={from}-{to}")).timeout(Duration::from_secs(15));
        let mut answer = self.families.send(&file.url, ask).await?;
        if answer.status() != StatusCode::PARTIAL_CONTENT {
            return Err(Error::Http { status: answer.status().as_u16(), body: "YouTube did not give the file range".into() });
        }
        let expected = (to - from + 1) as usize;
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
}

/// A file of the picture alone, in pieces.
struct File {
    url: String,
    index_end: u64,
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

/// Only from where YouTube keeps its files.
fn is_its_own(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else { return false };
    let host = url.host_str().unwrap_or_default();
    let plain = url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none();
    plain && (host == "googlevideo.com" || host.ends_with(".googlevideo.com"))
}

/// Those of a video that every system decodes, the largest first.
fn files(answer: &Value, video: &str) -> Result<Vec<File>> {
    let status = &answer["playabilityStatus"];
    if status["status"] != "OK" {
        return Err(Error::Data(format!("YouTube cannot play this video: {}", status["reason"].as_str().unwrap_or("unavailable"))));
    }
    if answer["videoDetails"]["videoId"].as_str().is_some_and(|found| found != video) {
        return Err(Error::Data("YouTube answered for another video".into()));
    }
    let formats = list(&answer["streamingData"]["adaptiveFormats"]).iter();
    let mut files: Vec<_> = formats
        .filter_map(|format| {
            format["mimeType"].as_str().filter(|mime| mime.starts_with("video/mp4") && mime.contains("avc1"))?;
            let side = number(&format["width"])?.min(number(&format["height"])?);
            let index_end = number(&format["indexRange"]["end"]).filter(|end| *end < 1 << 20)?;
            let url = text(&format["url"]).filter(|url| is_its_own(url))?;
            (1..=1080).contains(&side).then_some((side, File { url, index_end }))
        })
        .collect();
    files.sort_by_key(|(side, _)| Reverse(*side));
    Ok(files.into_iter().map(|(_, file)| file).collect())
}

fn letters(text: &str) -> String {
    text.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn first(artists: &str) -> String {
    letters(artists.split(',').next().unwrap_or_default())
}

/// Those with the name of the song and of its artist, the most seen first.
fn closest(track: &Track, mut videos: Vec<Video>) -> Vec<Video> {
    // Without who else sings, and without what it says of itself.
    let plain = |name: &str| {
        let lower = name.to_ascii_lowercase();
        let end = ["(", "[", " ft.", " feat"].iter().filter_map(|mark| lower.find(mark)).filter(|at| *at > 0).min();
        name[..end.unwrap_or(name.len())].to_owned()
    };
    let (name, artist) = (letters(&plain(&track.name)), first(&track.artist));
    if name.is_empty() || artist.is_empty() {
        return Vec::new();
    }
    videos.retain(|video| {
        let by = first(&video.artist);
        (by == artist || by == format!("{artist}vevo")) && plain(&video.name).split(['-', '–', '|']).any(|part| letters(part) == name)
    });
    videos.sort_by_key(|video| Reverse(video.seen));
    videos
}

/// Whether the artist uploaded it, or somebody that YouTube has checked, such as their label, and it is a video of the song.
fn is_theirs(track: &Track, page: &Value) -> bool {
    let (titles, owners) = (every(page, &["videoPrimaryInfoRenderer"]), every(page, &["videoOwnerRenderer"]));
    let (Some(title), Some(owner)) = (titles.first(), owners.first()) else { return false };
    let title = joined(&title["title"]).to_lowercase();
    let name = track.name.to_lowercase();
    let checked = every(&owner["badges"], &["style"]).iter().any(|style| style.as_str().is_some_and(|style| style.starts_with("BADGE_STYLE_TYPE_VERIFIED")));
    (checked || letters(&joined(&owner["title"])) == first(&track.artist)) && !NOT_IT.iter().any(|mark| title.contains(mark) && !name.contains(mark))
}

/// 1.2M views as a number.
fn count(text: &str) -> Option<u64> {
    let number = text.strip_suffix(" views")?;
    let by = match number.chars().last()? {
        'K' => 1e3,
        'M' => 1e6,
        'B' => 1e9,
        _ => 1.0,
    };
    Some((number.trim_end_matches(['K', 'M', 'B']).replace(',', "").parse::<f64>().ok()? * by) as u64)
}

/// Everything that has one of these names, in order, however deep it is.
fn every<'a>(value: &'a Value, names: &[&str]) -> Vec<&'a Value> {
    fn look<'a>(value: &'a Value, names: &[&str], found: &mut Vec<&'a Value>) {
        match value {
            Value::Array(values) => values.iter().for_each(|value| look(value, names, found)),
            Value::Object(fields) => {
                for (name, value) in fields {
                    if names.contains(&name.as_str()) { found.push(value) } else { look(value, names, found) }
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    look(value, names, &mut found);
    found
}

/// A text, which comes in runs.
fn joined(value: &Value) -> String {
    list(&value["runs"]).iter().filter_map(|run| run["text"].as_str()).collect()
}

/// A row of a search. One that YouTube no longer has does not say which it is.
fn video(row: &Value) -> Option<Video> {
    let column = |at: usize| &row["flexColumns"][at]["musicResponsiveListItemFlexColumnRenderer"]["text"];
    // Who made it, how many have seen it and how long it is, with a dot between them.
    let about = joined(column(1));
    Some(Video {
        id: text(&row["playlistItemData"]["videoId"])?,
        name: joined(column(0)),
        artist: about.split(" • ").next().unwrap_or_default().replace(" & ", ", "),
        seen: about.split(" • ").find_map(count).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(name: &str, artist: &str) -> Track {
        Track { name: name.into(), artist: artist.into(), ..Track::default() }
    }

    fn texts(text: &str) -> Value {
        json!({ "runs": [{ "text": text }] })
    }

    #[test]
    fn the_most_seen_with_the_name_and_the_artist_go_first() {
        let row = |(name, about): (&str, &str)| {
            let column = |text| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": texts(text) } });
            video(&json!({ "playlistItemData": { "videoId": about }, "flexColumns": [column(name), column(about)] })).unwrap()
        };
        let videos = [
            ("Paper Moon", "Ana • 45K views • 3:01"),
            ("Ana - Paper Moon ft. Luis (Official Video)", "AnaVEVO • 1.2B views • 3:04"),
            ("Paper Moon Rising", "Ana • 3B views • 3:00"),
            ("Paper Moon", "Someone • 9B views • 3:00"),
        ];
        let found = |name, artist| closest(&track(name, artist), videos.into_iter().map(row).collect()).iter().map(|video| video.seen).collect::<Vec<_>>();
        assert_eq!(found("Paper Moon (feat. Luis)", "Ana, Luis"), [1_200_000_000, 45_000]);
        assert!(found("?", "Ana").is_empty() && found("Moon", "Ana").is_empty());
        assert_eq!(["743 views", "1,204 views", "2016"].map(count), [Some(743), Some(1204), None]);
    }

    #[test]
    fn a_video_of_a_fan_is_not_the_songs_whoever_youtube_music_says_it_is_by() {
        let page = |title: &str, owner: &str, badge: &str| {
            json!({ "contents": [{ "videoPrimaryInfoRenderer": { "title": texts(title) } }, { "videoSecondaryInfoRenderer": { "owner": { "videoOwnerRenderer": {
                "title": texts(owner), "badges": [{ "metadataBadgeRenderer": { "style": badge } }] } } } }] })
        };
        let (checked, artist) = ("BADGE_STYLE_TYPE_VERIFIED", "BADGE_STYLE_TYPE_VERIFIED_ARTIST");
        let song = track("Sienna", "The Marías");
        assert!(is_theirs(&song, &page("The Marías - Sienna (Official Video)", "The Marías", artist)));
        assert!(is_theirs(&song, &page("The Marías - Sienna", "Their Label", checked)) && is_theirs(&song, &page("Sienna", "The Marías", "")));
        assert!(!is_theirs(&song, &page("The Marías - Sienna", "somebody", "")));
        assert!(!is_theirs(&song, &page("The Marías - Sienna (Lyrics)", "7clouds", checked)));
        assert!(!is_theirs(&song, &page("The Marías - Sienna (Official Audio)", "The Marías", artist)));
        // Unless it is how the song is named.
        assert!(is_theirs(&track("Audio", "LSD"), &page("LSD - Audio (Official Video)", "LSD", artist)));
        assert!(!is_theirs(&song, &json!({})));
    }

    #[test]
    fn only_files_of_youtube_that_can_be_cut_count_and_the_largest_goes_first() {
        let file = |url: &str, side: u64, end: Value| json!({ "mimeType": "video/mp4; codecs=\"avc1.42\"", "url": url, "width": side, "height": side * 2, "indexRange": { "end": end } });
        let mut answer = json!({ "playabilityStatus": { "status": "OK" }, "videoDetails": { "videoId": "v" }, "streamingData": { "adaptiveFormats": [
            file("https://cdn.googlevideo.com/small", 360, "90".into()),
            file("https://cdn.googlevideo.com/large", 720, 100.into()),
            file("https://cdn.googlevideo.com/huge", 2160, "100".into()),
            file("https://cdn.googlevideo.com/whole", 720, Value::Null),
            file("https://cdn.googlevideo.com.other.example/a", 720, "100".into()),
            file("https://user@cdn.googlevideo.com/a", 720, "100".into()),
            file("http://cdn.googlevideo.com/a", 720, "100".into()),
            { "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://cdn.googlevideo.com/sound", "indexRange": { "end": "100" } }
        ] } });
        let found: Vec<_> = files(&answer, "v").unwrap().into_iter().map(|file| (file.url, file.index_end)).collect();
        assert_eq!(found, [("https://cdn.googlevideo.com/large".into(), 100), ("https://cdn.googlevideo.com/small".into(), 90)]);
        assert!(files(&answer, "another").is_err());
        answer["playabilityStatus"] = json!({ "status": "LOGIN_REQUIRED", "reason": "denied" });
        assert!(files(&answer, "v").is_err_and(|error| error.to_string().contains("denied")));
    }
}
