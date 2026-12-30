//! Catalog pages anyone can read with the developer token.

use std::collections::HashSet;

use serde_json::Value;

use super::parse::{self, album_sheet, missing, new_albums, section, track};
use super::AppleMusic;
use crate::models::{Category, Found, Item, LyricLine, Lyrics, Section, Sheet, Track};
use crate::parse::{counted, list, text};
use crate::{Error, Result};

impl AppleMusic {
    pub async fn search(&self, words: &str) -> Result<Found> {
        let words = words.trim();
        if words.is_empty() {
            return Ok(Found::default());
        }
        let asked = [("term", words), ("types", "songs,albums,artists,playlists"), ("limit", "25"), ("with", "topResults")];
        let begun = [("term", words), ("kinds", "terms"), ("limit", "5")];
        let (page, suggested) = tokio::join!(self.catalog_get("search", &asked), self.catalog_get("search/suggestions", &begun));
        let page = page?;
        // Without them the search is still whole.
        let suggested = suggested.unwrap_or_default();
        let queries = list(&suggested["results"]["suggestions"]).iter().filter_map(|one| text(&one["searchTerm"])).collect();
        let root = &page["results"];
        let mut items = Vec::new();
        for key in ["songs", "albums", "artists", "playlists"] {
            items.extend(list(&root[key]["data"]).iter().filter_map(parse::item));
        }
        let best = list(&root["topResults"]["data"]).iter().filter_map(parse::item).collect();
        Ok(Found { queries, best, items })
    }

    pub async fn page(&self, name: &str) -> Result<Vec<Section>> {
        match name {
            "home" => {
                let charts = self
                    .catalog_get("charts", &[("types", "songs,albums,playlists"), ("limit", "15")])
                    .await?;
                Ok(shelves(&charts))
            }
            "new" => {
                let charts = self.catalog_get("charts", &[("types", "albums"), ("limit", "30")]).await?;
                let albums: Vec<Value> = charted(&charts).flat_map(|chart| list(&chart["data"])).cloned().collect();
                Ok(vec![section("New & noteworthy", &albums)])
            }
            _ => Err(Error::Data("Apple Music has no such page".into())),
        }
    }

    /// The categories that Apple's own search offers, each with its picture and its color.
    pub async fn browse(&self) -> Result<Vec<Category>> {
        let page = self.recommendations("search-landing").await?;
        let mut seen = HashSet::new();
        Ok(list(&page["data"])
            .iter()
            .flat_map(|shelf| list(&shelf["relationships"]["contents"]["data"]))
            .filter(|node| node["type"] == "apple-curators")
            .filter_map(|node| {
                let id = text(&node["id"]).filter(|id| seen.insert(id.clone()))?;
                let attrs = &node["attributes"];
                Some(Category {
                    uri: format!("{}page:curator-{id}", super::SCHEME),
                    name: text(&attrs["shortName"]).or_else(|| text(&attrs["name"]))?,
                    cover_url: parse::artwork(attrs["artwork"]["url"].as_str()),
                    color: attrs["artwork"]["bgColor"].as_str().and_then(|hex| u32::from_str_radix(hex, 16).ok()).unwrap_or(0xfa_57_3c),
                })
            })
            .collect())
    }

    pub async fn sheet(&self, address: &str) -> Result<Sheet> {
        if let Some(rest) = address.strip_prefix(super::SCHEME).and_then(|r| r.strip_prefix("page:curator-")) {
            return self.curator_page(rest).await;
        }
        let (kind, id) = parse::sheet_parts(address)?;
        if ["l.", "p.", "r."].iter().any(|own| id.starts_with(own)) {
            return self.library_sheet(kind, id).await;
        }
        match kind {
            "track" => {
                let page = self.catalog_get(&format!("songs/{id}"), &[("include", "albums")]).await?;
                let node = list(&page["data"]).first().ok_or_else(|| missing("song"))?;
                let song = track(node).ok_or_else(|| missing("song"))?;
                Ok(Sheet { name: song.name.clone(), tracks: vec![song], ..Sheet::default() })
            }
            "album" => self.album(id).await,
            "playlist" => self.playlist(id).await,
            "artist" => self.artist(id).await,
            _ => Err(missing("page")),
        }
    }

    async fn curator_page(&self, id: &str) -> Result<Sheet> {
        let page = self.catalog_get(&format!("apple-curators/{id}"), &[("include", "playlists")]).await?;
        let node = list(&page["data"]).first().ok_or_else(|| missing("category"))?;
        let attrs = &node["attributes"];
        Ok(Sheet {
            name: text(&attrs["shortName"]).or_else(|| text(&attrs["name"])).unwrap_or_default(),
            sections: vec![section("Playlists", list(&node["relationships"]["playlists"]["data"]))],
            ..Sheet::default()
        })
    }

    async fn album(&self, id: &str) -> Result<Sheet> {
        let page = self
            .catalog_get(
                &format!("albums/{id}"),
                &[
                    ("include", "tracks"),
                    ("fields[albums]", "artistName,artwork,name,releaseDate,url"),
                    ("fields[songs]", "artistName,artwork,durationInMillis,name,url,albumName"),
                ],
            )
            .await?;
        let node = list(&page["data"]).first().ok_or_else(|| missing("album"))?;
        let attrs = &node["attributes"];
        let mut songs: Vec<Track> = list(&node["relationships"]["tracks"]["data"]).iter().filter_map(track).collect();
        if node["relationships"]["tracks"]["next"].as_str().is_some() {
            let more = self.all_catalog(&format!("albums/{id}/tracks"), 300).await?;
            songs = more.iter().filter_map(track).collect();
        }
        Ok(album_sheet(&text(&attrs["name"]).unwrap_or_default(), attrs, songs))
    }

    async fn playlist(&self, id: &str) -> Result<Sheet> {
        let page = self.catalog_get(&format!("playlists/{id}"), &[("include", "tracks")]).await?;
        let node = list(&page["data"]).first().ok_or_else(|| missing("playlist"))?;
        let attrs = &node["attributes"];
        let mut songs: Vec<Track> = list(&node["relationships"]["tracks"]["data"]).iter().filter_map(track).collect();
        if node["relationships"]["tracks"]["next"].as_str().is_some() {
            let more = self.all_catalog(&format!("playlists/{id}/tracks"), 100).await?;
            songs = more.iter().filter_map(track).collect();
        }
        let own = parse::item(node);
        Ok(Sheet {
            name: text(&attrs["name"]).unwrap_or_default(),
            owner: text(&attrs["curatorName"]).unwrap_or_default(),
            detail: counted(songs.len()),
            description: text(&attrs["description"]["standard"]),
            cover_url: own.as_ref().and_then(|item| item.cover_url.clone()),
            tracks: songs,
            ..Sheet::default()
        })
    }

    async fn artist(&self, id: &str) -> Result<Sheet> {
        let page = self.catalog_get(&format!("artists/{id}"), &[("views", "top-songs,full-albums,featured-playlists")]).await?;
        let node = list(&page["data"]).first().ok_or_else(|| missing("artist"))?;
        let attrs = &node["attributes"];
        let top: Vec<_> = list(&node["views"]["top-songs"]["data"]).iter().filter_map(track).collect();
        let shelves = ["full-albums", "featured-playlists"]
            .iter()
            .filter_map(|view| {
                let block = &node["views"][view];
                let title = text(&block["attributes"]["title"])?;
                Some(section(&title, list(&block["data"])))
            })
            .collect();
        Ok(Sheet {
            name: text(&attrs["name"]).unwrap_or_default(),
            cover_url: parse::item(node).and_then(|item| item.cover_url),
            tracks: top,
            sections: shelves,
            ..Sheet::default()
        })
    }

    pub async fn tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        let ids: Vec<_> = uris
            .iter()
            .filter_map(|uri| uri.strip_prefix(super::SCHEME).and_then(|rest| rest.strip_prefix("track:")))
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // amp-api ignores `filter[id]` and answers 400 "No filters supplied"; it wants `ids`.
        let asked = ids.join(",");
        let page = self.catalog_get("songs", &[("ids", asked.as_str()), ("include", "albums")]).await?;
        let by_id: std::collections::HashMap<_, _> = list(&page["data"]).iter().filter_map(|node| track(node).map(|song| (song.id.clone(), song))).collect();
        Ok(ids.iter().filter_map(|id| by_id.get(*id).cloned()).collect())
    }

    pub async fn radio(&self, seed: &str) -> Result<Sheet> {
        if let Ok((kind, id)) = parse::sheet_parts(seed) {
            match kind {
                "track" => return self.track_radio(id).await,
                "artist" => return self.artist_radio(id).await,
                "album" => return self.album(id).await,
                "playlist" => return self.playlist(id).await,
                _ => {}
            }
        }
        Err(Error::Data("Apple Music has no radio there".into()))
    }

    async fn track_radio(&self, id: &str) -> Result<Sheet> {
        let page = self.catalog_get(&format!("songs/{id}"), &[("include", "albums")]).await?;
        let node = list(&page["data"]).first().ok_or_else(|| missing("song"))?;
        let album_id = list(&node["relationships"]["albums"]["data"]).first().and_then(|album| text(&album["id"])).unwrap_or_default();
        let mut sheet = self.album(&album_id).await?;
        if let Some(track) = track(node) {
            sheet.tracks.retain(|song| song.id != track.id);
            sheet.tracks.insert(0, track);
        }
        sheet.name = format!("{} radio", sheet.name);
        Ok(sheet)
    }

    async fn artist_radio(&self, id: &str) -> Result<Sheet> {
        // Apple gives no more than 20 of these at a time.
        let songs = self.all_catalog(&format!("artists/{id}/songs"), 20).await?;
        let tracks: Vec<_> = songs.iter().filter_map(track).collect();
        let name = self
            .catalog_get(&format!("artists/{id}"), &[])
            .await?
            .pointer("/data/0/attributes/name")
            .and_then(|value| value.as_str())
            .unwrap_or("Artist")
            .to_owned();
        Ok(Sheet { name: format!("{name} radio"), tracks, ..Sheet::default() })
    }

    pub async fn autoplay(&self, track: &Track, skip: &HashSet<String>) -> Result<Vec<Track>> {
        let seed = track.album_uri.as_deref().or(track.artist_uri.as_deref()).unwrap_or(&track.uri);
        let sheet = self.radio(seed).await?;
        Ok(sheet.tracks.into_iter().filter(|song| song.uri != track.uri && !skip.contains(&song.uri)).collect())
    }

    pub async fn lyrics(&self, track: &crate::models::Track) -> Result<Lyrics> {
        let ttml = self.lyrics_ttml(&track.id).await?;
        let lyrics = parse_ttml(&ttml);
        if lyrics.lines.is_empty() {
            return Err(Error::Data("Apple Music has no lyrics for this song".into()));
        }
        Ok(lyrics)
    }

    pub async fn new_albums(&self) -> Result<Vec<Item>> {
        let today = chrono::DateTime::from_timestamp_millis(crate::now_ms() as i64).unwrap_or_default().date_naive();
        let charts = self.catalog_get("charts", &[("types", "albums"), ("limit", "40")]).await?;
        let albums: Vec<Value> = charted(&charts).flat_map(|chart| list(&chart["data"])).cloned().collect();
        let mut seen = HashSet::new();
        Ok(new_albums(&serde_json::Value::Array(albums), today)
            .into_iter()
            .filter(|item| seen.insert(item.uri.clone()))
            .collect())
    }
}

/// `results` of a charts answer is an object with a list of charts for each type.
fn charted(page: &Value) -> impl Iterator<Item = &Value> {
    ["songs", "albums", "playlists"].into_iter().flat_map(move |kind| list(&page["results"][kind]))
}

fn shelves(page: &Value) -> Vec<Section> {
    charted(page).filter_map(|chart| Some(section(&text(&chart["name"])?, list(&chart["data"])))).collect()
}

fn parse_ttml(ttml: &str) -> Lyrics {
    let mut timed: Vec<(u64, Option<u64>, String)> = Vec::new();
    let mut plain: Vec<String> = Vec::new();
    for (tag, body) in paragraphs(ttml) {
        let words = inner_words(&body);
        if words.is_empty() {
            continue;
        }
        let begin = attribute(&tag, "begin").and_then(|value| parse_time_ms(&value));
        let end = attribute(&tag, "end").and_then(|value| parse_time_ms(&value));
        match begin {
            Some(start_ms) => timed.push((start_ms, end, words)),
            None => plain.push(words),
        }
    }
    if !timed.is_empty() {
        let lines = timed
            .iter()
            .enumerate()
            .map(|(index, (start_ms, end, words))| LyricLine {
                start_ms: *start_ms,
                end_ms: end.or_else(|| timed.get(index + 1).map(|next| next.0)).unwrap_or(start_ms + 3000),
                words: words.clone(),
            })
            .collect();
        return Lyrics { synced: true, lines };
    }
    Lyrics {
        synced: false,
        lines: plain.into_iter().map(|words| LyricLine { start_ms: 0, end_ms: 0, words }).collect(),
    }
}

fn paragraphs(ttml: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = ttml;
    while let Some(at) = rest.find("<p") {
        let after = &rest[at + 2..];
        let boundary = after.as_bytes().first().is_none_or(|byte| byte.is_ascii_whitespace() || *byte == b'>' || *byte == b'/');
        if !boundary {
            rest = &after[..];
            continue;
        }
        let Some(close_open) = after.find('>') else { break };
        let tag = after[..close_open].to_owned();
        let tail = &after[close_open + 1..];
        if tag.trim_end().ends_with('/') {
            rest = tail;
            continue;
        }
        let Some(end) = tail.find("</p>") else { break };
        found.push((tag, tail[..end].to_owned()));
        rest = &tail[end + 4..];
    }
    found
}

fn attribute(tag: &str, wanted: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'<') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'/' && bytes[i] != b'>' {
            i += 1;
        }
        let name = &tag[start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            if i == start {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let quote = *bytes.get(i)?;
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        i += 1;
        let value_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        if name == wanted {
            return Some(tag[value_start..i].to_owned());
        }
        i += 1;
    }
    None
}

fn parse_time_ms(value: &str) -> Option<u64> {
    let value = value.trim();
    if let Some(millis) = value.strip_suffix("ms") {
        let millis: f64 = millis.trim().parse().ok()?;
        return (millis.is_finite() && millis >= 0.0).then(|| millis.round() as u64);
    }
    let value = value.strip_suffix('s').unwrap_or(value);
    let parts: Vec<&str> = value.split(':').collect();
    let seconds: f64 = match parts.as_slice() {
        [seconds] => seconds.trim().parse().ok()?,
        [minutes, seconds] => minutes.trim().parse::<f64>().ok()? * 60.0 + seconds.trim().parse::<f64>().ok()?,
        [hours, minutes, seconds] => {
            hours.trim().parse::<f64>().ok()? * 3600.0
                + minutes.trim().parse::<f64>().ok()? * 60.0
                + seconds.trim().parse::<f64>().ok()?
        }
        _ => return None,
    };
    (seconds.is_finite() && seconds >= 0.0).then(|| (seconds * 1000.0).round() as u64)
}

/// Text inside a `<p>` without its tags. Syllable spans (`begin=...`) join directly; adjacent untimed spans get a space.
fn inner_words(body: &str) -> String {
    let mut stack: Vec<bool> = Vec::new();
    let mut out = String::new();
    let mut last_close: Option<bool> = None;
    let mut gap: Option<(bool, bool)> = None;
    let mut last_space = true;
    let mut rest = body;
    while !rest.is_empty() {
        if let Some(lt) = rest.find('<') {
            if lt > 0 {
                push_text(&mut out, &rest[..lt], &mut gap, &mut last_space);
                last_close = None;
            }
            let Some(gt) = rest[lt..].find('>').map(|offset| lt + offset) else { break };
            let tag = rest[lt + 1..gt].trim();
            if tag == "/span" {
                last_close = Some(stack.pop().unwrap_or(false));
            } else if tag.starts_with("span") && tag[4..].as_bytes().first().is_none_or(|b| b.is_ascii_whitespace()) {
                let timed = attribute(tag, "begin").is_some();
                stack.push(timed);
                if let Some(previous) = last_close.take() {
                    gap = Some((previous, timed));
                }
            } else {
                if tag.starts_with("br") {
                    out.push(' ');
                    last_space = true;
                }
                last_close = None;
                gap = None;
            }
            rest = &rest[gt + 1..];
        } else {
            push_text(&mut out, rest, &mut gap, &mut last_space);
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn push_text(out: &mut String, raw: &str, gap: &mut Option<(bool, bool)>, last_space: &mut bool) {
    let text = decode_entities(raw);
    if text.is_empty() {
        return;
    }
    if let Some((prev_timed, timed)) = gap.take()
        && !(prev_timed && timed)
        && !*last_space
        && !text.starts_with(char::is_whitespace)
    {
        out.push(' ');
    }
    *last_space = text.ends_with(char::is_whitespace);
    out.push_str(&text);
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = text[i + 1..].find(';').map(|offset| i + 1 + offset)
                && semi - i <= 16
            {
                let entity = &text[i + 1..semi];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => entity
                        .strip_prefix("#x")
                        .or_else(|| entity.strip_prefix("#X"))
                        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                        .or_else(|| entity.strip_prefix('#').and_then(|num| num.parse::<u32>().ok()))
                        .and_then(char::from_u32),
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i = semi + 1;
                    continue;
                }
            }
        }
        let ch = text[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_charts() {
        let page = serde_json::json!({"results": {"songs": [{"name": "Top Songs", "data": [
            {"id": "1", "type": "songs", "attributes": {"name": "A"}}
        ]}]}});
        let shelves = shelves(&page);
        assert_eq!((shelves.len(), shelves[0].title.as_str(), shelves[0].items.len()), (1, "Top Songs", 1));
    }

    #[test]
    fn ttml_times_come_in_seconds_minutes_and_hours() {
        assert_eq!(parse_time_ms("12.345"), Some(12345));
        assert_eq!(parse_time_ms("5s"), Some(5000));
        assert_eq!(parse_time_ms("150ms"), Some(150));
        assert_eq!(parse_time_ms("01:02.500"), Some(62500));
        assert_eq!(parse_time_ms("01:01:02.25"), Some(3662250));
        assert_eq!(parse_time_ms("bad"), None);
    }

    #[test]
    fn syllables_join_without_spaces_and_entities_decode() {
        let ttml = r#"<tt><body><div>
            <p end="00:00:03.000" begin="00:00:01.250"> <span begin="1.25">Hel</span><span begin="1.5">lo</span> &amp; <span>world</span><span>wide</span>&#33; </p>
            <p begin="4.0">Tom &lt;3 &quot;you&quot; &#x1F600;</p>
            <p begin="9.0">   </p>
        </div></body></tt>"#;
        let lyrics = parse_ttml(ttml);
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].words, "Hello & world wide!");
        assert_eq!((lyrics.lines[0].start_ms, lyrics.lines[0].end_ms), (1250, 3000));
        assert_eq!(lyrics.lines[1].words, "Tom <3 \"you\" 😀");
        assert_eq!((lyrics.lines[1].start_ms, lyrics.lines[1].end_ms), (4000, 7000));
    }

    #[test]
    fn untimed_lyrics_fall_back_to_plain_lines() {
        let lyrics = parse_ttml("<tt><body><p>First line</p><p></p><p>Second &amp; last</p></body></tt>");
        assert!(!lyrics.synced);
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[1].words, "Second & last");
        assert_eq!((lyrics.lines[0].start_ms, lyrics.lines[0].end_ms), (0, 0));
        assert!(parse_ttml("<tt><body></body></tt>").lines.is_empty());
    }
}