//! The moving cover that Apple's own apps show behind the songs of some albums. It is not locked. It is tall, for a
//! phone held upright: a wider window has the video of the song.

use super::{AppleMusic, hls};
use crate::models::Track;
use crate::parse::{list, text};
use crate::{Error, Result};

/// What the name of one of these videos begins with, among those of the other services.
pub(crate) const MOTION: &str = "apple-";
/// No wider than what a screen of 1080 lines shows.
const WIDEST: u32 = 1080;

impl AppleMusic {
    /// The video of a song's album, if it has one.
    pub(crate) async fn film(&self, track: &Track) -> Result<Option<String>> {
        let album = match track.album_uri.as_deref().map(crate::parse::id).filter(|album| in_catalog(album)) {
            Some(album) => album.to_owned(),
            None => {
                let song = if in_catalog(&track.id) {
                    track.id.clone()
                } else {
                    // One of the library has a number of its own, and none if the listener uploaded it.
                    let page = self.library_get(&format!("library/songs/{}/catalog", track.id), &[]).await?;
                    let Some(song) = text(&page["data"][0]["id"]) else { return Ok(None) };
                    song
                };
                let song = self.catalog_get(&format!("songs/{song}"), &[("include", "albums")]).await?;
                match text(&list(&song["data"][0]["relationships"]["albums"]["data"]).first().cloned().unwrap_or_default()["id"]) {
                    Some(album) => album,
                    None => return Ok(None),
                }
            }
        };
        Ok(self.motion(&album).await?.map(|_| format!("{MOTION}{album}")))
    }

    async fn motion(&self, album: &str) -> Result<Option<String>> {
        let page = self.catalog_get(&format!("albums/{album}"), &[("extend", "editorialVideo")]).await?;
        Ok(text(&page["data"][0]["attributes"]["editorialVideo"]["motionDetailTall"]["video"]))
    }

    /// The whole of it, which lasts some seconds.
    pub(crate) async fn clip(&self, album: &str) -> Result<Vec<u8>> {
        let gone = || Error::Data("Apple Music has no video there".into());
        let master = self.motion(album).await?.ok_or_else(gone)?;
        let list_of = variant(&hls::fetch_text(&self.http, &master).await?).ok_or_else(gone)?;
        let url = file(&list_of, &hls::fetch_text(&self.http, &list_of).await?).ok_or_else(gone)?;
        let answer = self.http.get(url).send().await?.error_for_status()?;
        Ok(answer.bytes().await?.to_vec())
    }
}

/// Those of the library begin with a letter and a dot.
fn in_catalog(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// The list of the widest H.264 of a master list, which every device opens. The lightest of those as wide.
fn variant(master: &str) -> Option<String> {
    let mut best: Option<(u32, &str)> = None;
    let mut lines = master.lines();
    while let Some(line) = lines.next() {
        if !line.starts_with("#EXT-X-STREAM-INF:") || !line.contains("avc1.") {
            continue;
        }
        let width = line.split("RESOLUTION=").nth(1).and_then(|size| size.split('x').next()?.parse::<u32>().ok());
        let (Some(width), Some(address)) = (width, lines.next()) else { continue };
        if width <= WIDEST && best.is_none_or(|(most, _)| width > most) {
            best = Some((width, address));
        }
    }
    best.map(|(_, address)| address.to_owned())
}

/// The one file that all the pieces of a list are in.
fn file(list: &str, body: &str) -> Option<String> {
    let name = body.lines().find(|line| !line.is_empty() && !line.starts_with('#'))?;
    Some(reqwest::Url::parse(list).ok()?.join(name).ok()?.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_of_the_library() {
        assert!(in_catalog("1838810949"));
        assert!(["i.abc123", "l.abc123", ""].iter().all(|id| !in_catalog(id)));
    }

    #[test]
    fn takes_the_widest_h264_and_its_file() {
        let master = "#EXT-X-STREAM-INF:CODECS=\"avc1.64\",RESOLUTION=486x486\nsmall\n\
            #EXT-X-STREAM-INF:CODECS=\"hvc1.2\",RESOLUTION=1080x1080\nhevc\n\
            #EXT-X-STREAM-INF:CODECS=\"avc1.64\",RESOLUTION=1080x1080\nlight\n\
            #EXT-X-STREAM-INF:CODECS=\"avc1.64\",RESOLUTION=1080x1080\nheavy\n\
            #EXT-X-STREAM-INF:CODECS=\"avc1.64\",RESOLUTION=2160x2160\nhuge\n";
        assert_eq!(variant(master).as_deref(), Some("light"));
        let body = "#EXTM3U\n#EXT-X-MAP:URI=\"a.mp4\"\n#EXTINF:5,\na.mp4\n";
        assert_eq!(file("https://x.test/p/list.m3u8", body).as_deref(), Some("https://x.test/p/a.mp4"));
    }
}
