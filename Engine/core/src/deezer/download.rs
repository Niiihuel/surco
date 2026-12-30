//! A download has the quality that was chosen, or the next one below that the account and the song have.
//! Only the encrypted body goes to the disk of [`crate::downloads`], where it opens; the licence, track
//! token and signed URLs stay here. What its tags say comes with it.

use std::sync::Arc;

use reqwest::{Response, Url};
use serde_json::{Value, json};

use super::{Deezer, list, number, text, word};
use crate::downloads::Details;
use crate::service::Quality;
use crate::{BROWSER, Error, Result};

const MEDIA: &str = "https://media.deezer.com";
const LOCKED: &str = "BF_CBC_STRIPE";
const NOT_ALLOWED: &str = "Deezer does not allow downloads for this account.";
const UNAVAILABLE: &str = "Deezer has no download for this song.";

/// The best first.
const FORMATS: [(Quality, &str); 3] = [(Quality::Lossless, "FLAC"), (Quality::High, "MP3_320"), (Quality::Standard, "MP3_128")];

pub(super) struct Access {
    licence: String,
    formats: Vec<(Quality, &'static str)>,
}

impl Access {
    /// What deezer-downloader needs: a licence from `getUserData`, and which encodings the account has.
    pub(super) fn from_user(results: &Value) -> Option<Self> {
        let options = &results["USER"]["OPTIONS"];
        let licence = text(&options["license_token"])?;
        if licence.trim().is_empty() {
            return None;
        }
        if let Some(url) = results["URL_MEDIA"].as_str()
            && url.trim_end_matches('/') != MEDIA
        {
            return None;
        }
        let formats = formats_for_account(options)?;
        (!formats.is_empty()).then_some(Self { licence, formats })
    }

    /// The best first.
    fn formats(&self, most: Quality) -> impl Iterator<Item = &'static str> {
        self.formats.iter().filter(move |(quality, _)| *quality <= most).map(|(_, format)| *format)
    }

    fn request(&self, song: &Value, most: Quality) -> Result<Value> {
        let token = text(&song["TRACK_TOKEN"]).ok_or_else(unavailable)?;
        if song["RIGHTS"]["STREAM_SUB_AVAILABLE"] == false {
            return Err(unavailable());
        }
        let formats: Vec<_> = self.formats(most)
            .filter(|format| number(&song[format!("FILESIZE_{format}")]) > 0)
            .map(|format| json!({ "format": format, "cipher": LOCKED }))
            .collect();
        if formats.is_empty() {
            return Err(unavailable());
        }
        Ok(json!({
            "license_token": self.licence, "track_tokens": [token],
            "media": [{ "type": "FULL", "formats": formats }]
        }))
    }
}

fn unavailable() -> Error {
    Error::Data(UNAVAILABLE.into())
}

/// Formats the account may ask for, the way deezer-downloader reads `web_sound_quality`
/// and the web player reads `audio_qualities.wifi_download`.
fn formats_for_account(options: &Value) -> Option<Vec<(Quality, &'static str)>> {
    if let Some(qualities) = options["audio_qualities"]["wifi_download"].as_array() {
        let formats: Vec<_> = FORMATS
            .into_iter()
            .filter(|(quality, _)| qualities.iter().any(|q| q == quality.name()))
            .collect();
        if !formats.is_empty() {
            return Some(formats);
        }
    }
    let sound = &options["web_sound_quality"];
    if sound.is_object() {
        let mut formats = Vec::new();
        if sound["lossless"] == true {
            formats.extend([(Quality::Lossless, "FLAC"), (Quality::High, "MP3_320")]);
        } else if sound["high"] == true {
            formats.push((Quality::High, "MP3_320"));
        }
        formats.push((Quality::Standard, "MP3_128"));
        return Some(formats);
    }
    // Licence alone: try the ladder and let each song's file sizes decide.
    Some(FORMATS.to_vec())
}

/// A regional substitute has its own token, rights and file sizes.
fn recording<'a>(songs: &'a Value, id: &str) -> Result<&'a Value> {
    let song = &songs["data"][0];
    if word(&song["SNG_ID"]).as_deref() != Some(id) {
        return Err(unavailable());
    }
    Ok(if word(&song["FALLBACK"]["SNG_ID"]).is_some() { &song["FALLBACK"] } else { song })
}

/// The year the album came out, wherever the answer says.
fn year(song: &Value) -> u32 {
    [&song["ALBUM"], &song["ALB"], song].into_iter().find_map(|album| {
        ["ORIGINAL_RELEASE_DATE", "DIGITAL_RELEASE_DATE", "DATE_INT"].into_iter().find_map(|key| {
            let whole = if album[key].is_string() { text(&album[key]).unwrap_or_default() } else { number(&album[key]).to_string() };
            whole.get(..4).and_then(|year| year.parse().ok()).filter(|year| *year != 0)
        })
    }).unwrap_or(0)
}

/// What the tags of the file say, beside what the song itself says.
fn details(song: &Value) -> Details {
    Details {
        track: number(&song["TRACK_NUMBER"]).min(u32::MAX as u64) as u32,
        disc: number(&song["DISC_NUMBER"]).min(u32::MAX as u64) as u32,
        year: year(song),
    }
}

fn cdn(address: &Value) -> Option<Url> {
    let url = Url::parse(address.as_str()?).ok()?;
    (url.scheme() == "https" && url.host_str()?.ends_with(".dzcdn.net") && url.port().is_none()
        && url.username().is_empty() && url.password().is_none()).then_some(url)
}

/// A preview, an unencrypted source or a different encoding must never count as a download.
fn source(answer: &Value, song: &Value, access: &Access, most: Quality, now: u64) -> Result<(Url, u64, &'static str)> {
    let media = &answer["data"][0]["media"];
    list(media).iter().find_map(|medium| {
        let format = medium["format"].as_str()?;
        let name = access.formats(most).find(|known| *known == format)?;
        if medium["media_type"] != "FULL" || medium["cipher"]["type"] != LOCKED
            || number(&medium["nbf"]) > now || (!medium["exp"].is_null() && number(&medium["exp"]) <= now)
        {
            return None;
        }
        let size = number(&song[format!("FILESIZE_{format}")]);
        let url = list(&medium["sources"]).iter().find_map(|source| cdn(&source["url"]))?;
        (size > 0).then_some((url, size, name))
    }).ok_or_else(unavailable)
}

impl Deezer {
    /// The encrypted body of a song, how long it is, which encoding it is, and what its tags say.
    pub(crate) async fn download<'a>(&'a self, id: &'a str, most: Quality) -> Result<(Response, u64, &'static str, Details)> {
        let mut renewed = false;
        loop {
            let access = self.user().await?.downloads.ok_or_else(|| Error::Auth(NOT_ALLOWED.into()))?;
            let songs = self.gate("song.getListData", &[], json!({ "sng_ids": [id] })).await?;
            let song = recording(&songs, id)?;
            let request = self.media.post(format!("{MEDIA}/v1/get_url")).header("User-Agent", BROWSER).json(&access.request(song, most)?);
            let reply = self.patience.send(request).await?;
            let status = reply.status().as_u16();
            let answer = match status {
                200 => reply.json::<Value>().await?,
                400 | 401 | 403 => reply.json().await.unwrap_or_default(),
                _ => return Err(Error::Http { status, body: String::new() }),
            };
            let code = number(&answer["errors"][0]["code"]);
            if (1000..=1002).contains(&code) || matches!(status, 401 | 403) {
                // Refresh an expired licence only once. An explicit refusal ends the batch.
                let mut slot = self.visit.lock().await;
                let current = slot.as_mut().and_then(|visit| visit.user.as_mut());
                if let Some(user) = current.filter(|user| user.downloads.as_ref().is_some_and(|old| Arc::ptr_eq(old, &access))) {
                    user.downloads = None;
                    self.update_downloads(None);
                    if code == 1001 && !renewed {
                        *slot = None;
                    }
                }
                if code != 1001 || renewed {
                    return Err(Error::Auth(NOT_ALLOWED.into()));
                }
                renewed = true;
                continue;
            }
            if status != 200 {
                return Err(unavailable());
            }
            let (url, size, format) = source(&answer, song, &access, most, crate::now_ms() / 1000)?;
            let request = self.media.get(url).header("User-Agent", BROWSER).header("Accept-Encoding", "identity");
            let response = self.patience.send(request).await?.error_for_status()?;
            return Ok((response, size, format, details(song)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Value {
        json!({
            "URL_MEDIA": MEDIA,
            "USER": {
                "OPTIONS": {
                    "web_streaming": true, "web_offline": true, "license_token": "example",
                    "audio_qualities": { "wifi_download": ["standard", "high", "lossless"] }
                }
            }
        })
    }

    fn song() -> Value {
        json!({
            "SNG_ID": "7", "TRACK_TOKEN": "seven", "RIGHTS": { "STREAM_SUB_AVAILABLE": true },
            "FILESIZE_MP3_128": "120", "FILESIZE_MP3_320": 300, "FILESIZE_FLAC": "1000"
        })
    }

    #[test]
    fn without_a_licence_or_with_the_wrong_media_host_nothing_is_asked_for() {
        assert!(Access::from_user(&Value::Null).is_none());
        let mut user = session();
        for token in [json!(" "), Value::Null] {
            user["USER"]["OPTIONS"]["license_token"] = token;
            assert!(Access::from_user(&user).is_none());
        }
        user = session();
        user["URL_MEDIA"] = json!("https://media.deezer.com.example.org");
        assert!(Access::from_user(&user).is_none());
    }

    #[test]
    fn web_sound_quality_works_like_deezer_downloader() {
        let mut user = session();
        user["USER"]["OPTIONS"].as_object_mut().unwrap().remove("audio_qualities");
        user["USER"]["OPTIONS"]["web_sound_quality"] = json!({ "lossless": true });
        let ladder = |access: &Access| access.formats(Quality::Lossless).collect::<Vec<_>>();
        assert_eq!(ladder(&Access::from_user(&user).unwrap()), ["FLAC", "MP3_320", "MP3_128"]);
        user["USER"]["OPTIONS"]["web_sound_quality"] = json!({ "high": true });
        assert_eq!(ladder(&Access::from_user(&user).unwrap()), ["MP3_320", "MP3_128"]);
        user["USER"]["OPTIONS"]["web_sound_quality"] = json!({});
        assert_eq!(ladder(&Access::from_user(&user).unwrap()), ["MP3_128"]);
    }

    #[test]
    fn only_the_formats_of_the_account_available_for_the_song_are_requested() {
        let mut user = session();
        let mut song = song();
        let access = Access::from_user(&user).unwrap();
        let formats = |access: &Access, most| access.formats(most).collect::<Vec<_>>();
        assert_eq!(formats(&access, Quality::Lossless), ["FLAC", "MP3_320", "MP3_128"]);
        assert_eq!(formats(&access, Quality::High), ["MP3_320", "MP3_128"]);
        assert_eq!(formats(&access, Quality::Standard), ["MP3_128"]);
        user["USER"]["OPTIONS"]["audio_qualities"]["wifi_download"] = json!(["standard"]);
        assert_eq!(formats(&Access::from_user(&user).unwrap(), Quality::Lossless), ["MP3_128"]);

        song["FILESIZE_FLAC"] = json!("0");
        song["FILESIZE_MP3_128"] = Value::Null;
        assert_eq!(access.request(&song, Quality::Lossless).unwrap(), json!({
            "license_token": "example", "track_tokens": ["seven"],
            "media": [{ "type": "FULL", "formats": [{ "format": "MP3_320", "cipher": LOCKED }] }]
        }));
        song["FILESIZE_MP3_320"] = json!(0);
        assert!(access.request(&song, Quality::Lossless).is_err());
    }

    #[test]
    fn a_substitute_has_its_own_rights_token_and_length() {
        let access = Access::from_user(&session()).unwrap();
        let mut original = song();
        original["RIGHTS"]["STREAM_SUB_AVAILABLE"] = json!(false);
        assert!(access.request(&original, Quality::Lossless).is_err());
        original["FALLBACK"] = json!({"SNG_ID": 8, "TRACK_TOKEN": "eight", "FILESIZE_MP3_128": "42"});
        let songs = json!({"data": [original]});
        assert!(recording(&songs, "9").is_err());
        let mut substitute = recording(&songs, "7").unwrap().clone();
        let request = access.request(&substitute, Quality::Lossless).unwrap();
        assert_eq!(request["track_tokens"], json!(["eight"]));
        assert_eq!(request["media"][0]["formats"], json!([{ "format": "MP3_128", "cipher": LOCKED }]));
        substitute["RIGHTS"] = Value::Null;
        substitute["TRACK_TOKEN"] = Value::Null;
        assert!(access.request(&substitute, Quality::Lossless).is_err());
    }

    #[test]
    fn only_a_current_full_encrypted_response_can_be_stored() {
        let access = Access::from_user(&session()).unwrap();
        let song = song();
        let good = "https://test.dzcdn.net/example";
        let medium = json!({
            "media_type": "FULL", "cipher": { "type": LOCKED }, "format": "MP3_320", "nbf": 7, "exp": "10",
            "sources": [{ "url": "http://test.dzcdn.net/example" }, { "url": good }]
        });
        let read = |medium: &Value, now| source(&json!({"data": [{"media": [medium]}]}), &song, &access, Quality::High, now);
        assert_eq!(read(&medium, 7).unwrap(), (Url::parse(good).unwrap(), 300, "MP3_320"));
        assert!(read(&medium, 6).is_err() && read(&medium, 10).is_err());
        for (key, value) in [
            ("media_type", json!("PREVIEW")), ("cipher", json!({"type": "NONE"})),
            ("format", json!("OTHER")), ("format", json!("FLAC")), ("sources", json!([])),
        ] {
            let mut wrong = medium.clone();
            wrong[key] = value;
            assert!(read(&wrong, 8).is_err(), "{key}");
        }
        for url in ["https://dzcdn.net.example.org", "https://test.dzcdn.net:9000", "https://user@test.dzcdn.net", "file:///example"] {
            assert!(cdn(&json!(url)).is_none(), "{url}");
        }
    }

    #[test]
    fn the_details_of_the_song_say_what_the_file_is_of() {
        let song = json!({
            "TRACK_NUMBER": "7", "DISC_NUMBER": 2, "ALBUM": { "ORIGINAL_RELEASE_DATE": "2016-11-25" }
        });
        assert_eq!(details(&song), Details { track: 7, disc: 2, year: 2016 });
        // Wherever the answer says it, and not of a year that never was.
        let older = json!({
            "TRACK_NUMBER": 3, "ALB": { "DATE_INT": 20201120 }, "ALBUM": { "ORIGINAL_RELEASE_DATE": "0000-00-00" }
        });
        assert_eq!(details(&older), Details { track: 3, disc: 0, year: 2020 });
        assert_eq!(details(&json!({})), Details { track: 0, disc: 0, year: 0 });
    }
}
