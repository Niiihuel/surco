//! Mapping Tidal v1 JSON payloads and lyrics into Surco's catalog models.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, NaiveDateTime};
use serde_json::Value;

use crate::models::{Category, Item, Kind, LibraryEntry, LyricLine, Lyrics, Section, Track};
use crate::parse::{list, text};

pub(super) fn json_id(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty() && trimmed != "0").then(|| trimmed.to_owned());
    }
    value
        .as_u64()
        .filter(|n| *n != 0)
        .map(|n| n.to_string())
        .or_else(|| value.as_i64().filter(|n| *n > 0).map(|n| n.to_string()))
}

fn cover_url(value: &Value) -> Option<String> {
    let raw = text(value)?;
    if raw.starts_with("https://") || raw.starts_with("http://") {
        return Some(raw);
    }
    let path = if raw.len() == 32 && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!(
            "{}/{}/{}/{}/{}",
            &raw[0..8],
            &raw[8..12],
            &raw[12..16],
            &raw[16..20],
            &raw[20..32]
        )
    } else {
        raw.replace('-', "/")
    };
    Some(format!(
        "https://resources.tidal.com/images/{}/640x640.jpg",
        path.trim_matches('/')
    ))
}

fn first_artist_id(value: &Value) -> Option<String> {
    json_id(&value["artist"]["id"])
        .or_else(|| {
            list(&value["artists"])
                .iter()
                .find(|a| a["main"] == true)
                .and_then(|a| json_id(&a["id"]))
        })
        .or_else(|| {
            list(&value["artists"])
                .first()
                .and_then(|a| json_id(&a["id"]))
        })
}

fn artist_label(value: &Value) -> String {
    if let Some(name) = text(&value["artist"]["name"]) {
        return name;
    }
    let names: Vec<String> = list(&value["artists"])
        .iter()
        .filter_map(|a| text(&a["name"]))
        .collect();
    names.join(", ")
}

pub(super) fn track(value: &Value) -> Option<Track> {
    let id = json_id(&value["id"])?;
    let name = text(&value["title"]).or_else(|| text(&value["name"]))?;
    let album_value = &value["album"];
    let album_name = text(&album_value["title"])
        .or_else(|| album_value.as_str().map(str::to_owned))
        .unwrap_or_default();
    let album_id = json_id(&album_value["id"]).or_else(|| json_id(&value["albumId"]));
    let cover = cover_url(&album_value["cover"])
        .or_else(|| cover_url(&album_value["imageCover"]))
        .or_else(|| cover_url(&value["cover"]))
        .or_else(|| cover_url(&value["imageCover"]));
    let duration_ms = value["duration"]
        .as_f64()
        .filter(|d| d.is_finite() && *d > 0.0)
        .map_or(0, |d| (d * 1000.0).round() as u64);
    let explicit = value["explicit"]
        .as_bool()
        .unwrap_or_else(|| value["explicit"].as_u64() == Some(1));
    Some(Track {
        uri: format!("{}track:{id}", super::SCHEME),
        id,
        name,
        artist: artist_label(value),
        album: album_name,
        cover_url: cover,
        duration_ms,
        playable: value["allowStreaming"].as_bool().unwrap_or(true),
        album_uri: album_id.map(|id| format!("{}album:{id}", super::SCHEME)),
        artist_uri: first_artist_id(value).map(|id| format!("{}artist:{id}", super::SCHEME)),
        explicit,
        ..Track::default()
    })
}

fn track_item(value: &Value) -> Option<Item> {
    let song = track(value)?;
    Some(Item {
        uri: song.uri.clone(),
        name: song.name.clone(),
        subtitle: song.artist.clone(),
        cover_url: song.cover_url.clone(),
        kind: Kind::Track,
        track: Some(song.clone()),
        explicit: song.explicit,
    })
}

fn album_item(value: &Value) -> Option<Item> {
    let id = json_id(&value["id"])?;
    let name = text(&value["title"]).or_else(|| text(&value["name"]))?;
    let explicit = value["explicit"]
        .as_bool()
        .unwrap_or_else(|| value["explicit"].as_u64() == Some(1));
    Some(Item {
        uri: format!("{}album:{id}", super::SCHEME),
        name,
        subtitle: artist_label(value),
        cover_url: cover_url(&value["cover"]).or_else(|| cover_url(&value["imageCover"])),
        kind: Kind::Album,
        track: None,
        explicit,
    })
}

fn artist_item(value: &Value) -> Option<Item> {
    let id = json_id(&value["id"])?;
    let name = text(&value["name"]).or_else(|| text(&value["title"]))?;
    Some(Item {
        uri: format!("{}artist:{id}", super::SCHEME),
        name,
        subtitle: String::new(),
        cover_url: cover_url(&value["picture"])
            .or_else(|| cover_url(&value["image"]))
            .or_else(|| cover_url(&value["cover"])),
        kind: Kind::Artist,
        track: None,
        explicit: false,
    })
}

fn playlist_item(value: &Value) -> Option<Item> {
    let id = text(&value["uuid"]).or_else(|| json_id(&value["id"]))?;
    let name = text(&value["title"]).or_else(|| text(&value["name"]))?;
    let owner = text(&value["creator"]["name"])
        .or_else(|| text(&value["creator"]["profileName"]))
        .unwrap_or_default();
    Some(Item {
        uri: format!("{}playlist:{id}", super::SCHEME),
        name,
        subtitle: owner,
        cover_url: cover_url(&value["squareImage"])
            .or_else(|| cover_url(&value["image"]))
            .or_else(|| cover_url(&value["cover"])),
        kind: Kind::Playlist,
        track: None,
        explicit: false,
    })
}

/// Classifies a catalog card, using a module/collection hint (`TRACK_LIST`, `ALBUM`, …) when shape alone is ambiguous.
pub(super) fn item(value: &Value, hint: &str) -> Option<Item> {
    let data = if value.get("title").is_none()
        && value.get("name").is_none()
        && value.get("uuid").is_none()
    {
        unwrap_item(value)
    } else {
        value
    };
    let upper = hint.to_ascii_uppercase();
    let mapped = if upper.contains("TRACK") && !upper.contains("TRACKS,ARTIST") {
        track_item(data)
    } else if upper.contains("ALBUM") {
        album_item(data)
    } else if upper.contains("ARTIST") {
        artist_item(data)
    } else if upper.contains("PLAYLIST") {
        playlist_item(data)
    } else {
        None
    };
    mapped.or_else(|| {
        if data.get("uuid").is_some()
            || (data.get("squareImage").is_some() && data.get("numberOfTracks").is_some())
        {
            playlist_item(data)
        } else if data.get("duration").is_some() || data.get("trackNumber").is_some() {
            track_item(data)
        } else if data.get("title").is_some()
            && (data.get("artist").is_some()
                || data.get("cover").is_some()
                || data.get("releaseDate").is_some())
        {
            album_item(data)
        } else if data.get("name").is_some() {
            artist_item(data)
        } else {
            None
        }
    })
}

pub(super) fn rows(value: &Value) -> &[Value] {
    value
        .as_array()
        .map_or_else(|| list(&value["items"]), Vec::as_slice)
}

pub(super) fn unwrap_item(value: &Value) -> &Value {
    value
        .get("item")
        .filter(|inner| inner.is_object())
        .unwrap_or(value)
}

pub(super) fn tracks_from(value: &Value) -> Vec<Track> {
    rows(value)
        .iter()
        .filter_map(|row| track(unwrap_item(row)))
        .collect()
}

fn timestamp_ms(value: &Value) -> u64 {
    if let Some(number) = value.as_f64().filter(|n| n.is_finite() && *n > 0.0) {
        return if number > 10_000_000_000.0 {
            number as u64
        } else {
            (number * 1000.0).round() as u64
        };
    }
    let Some(s) = value.as_str() else { return 0 };
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return dt.timestamp_millis().max(0) as u64;
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(s, format) {
            return dt.and_utc().timestamp_millis().max(0) as u64;
        }
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map_or(0, |d| d.and_utc().timestamp_millis().max(0) as u64)
}

pub(super) fn library_entry(value: &Value, kind: &str, user_id: &str) -> Option<LibraryEntry> {
    let card = item(value, kind)?;
    let data = unwrap_item(value);
    let added_at = ["dateAdded", "created", "createdDate"]
        .iter()
        .map(|key| timestamp_ms(&value[*key]))
        .find(|t| *t > 0)
        .unwrap_or(0);
    let editable = card.kind == Kind::Playlist
        && !user_id.is_empty()
        && json_id(&data["creator"]["id"]).is_some_and(|id| id == user_id);
    Some(LibraryEntry {
        item: card,
        editable,
        added_at,
    })
}

pub(super) fn track_meta_triplet(value: &Value) -> (u32, u32, u32) {
    let track_number = value["trackNumber"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    let disc = value["volumeNumber"]
        .as_u64()
        .filter(|n| *n > 0)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1);
    let year = text(&value["album"]["releaseDate"])
        .or_else(|| text(&value["releaseDate"]))
        .and_then(|date| date.get(..4)?.parse::<u32>().ok())
        .unwrap_or(0);
    (track_number, disc, year)
}

fn lrc_timestamp_ms(tag: &str) -> Option<u64> {
    let (mins, secs_part) = tag.trim().split_once(':')?;
    let mins: u64 = mins.parse().ok()?;
    let (secs, frac) = match secs_part.split_once(['.', ':']) {
        Some((s, f)) => (s.parse::<u64>().ok()?, f),
        None => (secs_part.parse::<u64>().ok()?, ""),
    };
    let millis = match frac.len() {
        0 => 0,
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        _ => frac.get(..3)?.parse::<u64>().ok()?,
    };
    Some((mins * 60 + secs) * 1000 + millis)
}

fn strip_word_timestamps(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close_rel) = rest[open + 1..].find('>') else {
            rest = &rest[open..];
            break;
        };
        let tag = &rest[open + 1..open + 1 + close_rel];
        if lrc_timestamp_ms(tag).is_none() {
            out.push('<');
            rest = &rest[open + 1..];
        } else {
            rest = &rest[open + 1 + close_rel + 1..];
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn parse_lrc(raw: &str, duration_ms: u64) -> Option<Lyrics> {
    let mut timed = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim_start();
        let mut stamps = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some((tag, after_close)) = after_open.split_once(']') else {
                break;
            };
            if let Some(ms) = lrc_timestamp_ms(tag) {
                stamps.push(ms);
                rest = after_close;
            } else {
                stamps.clear();
                break;
            }
        }
        if stamps.is_empty() {
            continue;
        }
        let words = strip_word_timestamps(rest.trim()).trim().to_owned();
        for start_ms in stamps {
            timed.push(LyricLine {
                start_ms,
                end_ms: 0,
                words: words.clone(),
            });
        }
    }
    if timed.is_empty() || !timed.iter().any(|line| !line.words.is_empty()) {
        return None;
    }
    timed.sort_by_key(|line| line.start_ms);
    for index in 0..timed.len() {
        timed[index].end_ms = match timed.get(index + 1) {
            Some(next) => next.start_ms.max(timed[index].start_ms),
            None => duration_ms.max(timed[index].start_ms + 1000),
        };
    }
    Some(Lyrics {
        synced: true,
        lines: timed,
    })
}

pub(super) fn lyrics_from(value: &Value, duration_ms: u64) -> Option<Lyrics> {
    if let Some(subtitles) = text(&value["subtitles"]) {
        if let Some(lyrics) = parse_lrc(&subtitles, duration_ms) {
            return Some(lyrics);
        }
    }
    let plain = text(&value["lyrics"])?;
    let lines: Vec<LyricLine> = plain
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|words| LyricLine {
            start_ms: 0,
            end_ms: 0,
            words: words.to_owned(),
        })
        .collect();
    (!lines.is_empty()).then_some(Lyrics {
        synced: false,
        lines,
    })
}

fn modules(value: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    for row in list(&value["rows"]) {
        out.extend(list(&row["modules"]));
    }
    if out.is_empty() {
        out.extend(list(&value["modules"]));
    }
    out
}

pub(super) fn pages_sections(value: &Value) -> Vec<Section> {
    let mut out = Vec::new();
    for module in modules(value) {
        let kind = text(&module["type"]).unwrap_or_default();
        if kind.starts_with("PAGE_LINKS") {
            continue;
        }
        let raw_items = module
            .pointer("/pagedList/items")
            .unwrap_or(&module["items"]);
        let items: Vec<Item> = list(raw_items)
            .iter()
            .filter_map(|entry| item(entry, &kind))
            .collect();
        if !items.is_empty() {
            out.push(Section {
                title: text(&module["title"]).unwrap_or_else(|| "Featured".into()),
                items,
            });
        }
    }
    out
}

pub(super) fn page_categories(value: &Value) -> Vec<Category> {
    const PALETTE: [u32; 6] = [0x4f6bed, 0xd64550, 0x2e8b57, 0x8e5ea2, 0xd9822b, 0x2b7a78];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for module in modules(value) {
        let raw_items = module
            .pointer("/pagedList/items")
            .unwrap_or(&module["items"]);
        for entry in list(raw_items) {
            let Some(api_path) = text(&entry["apiPath"]) else {
                continue;
            };
            let Some(name) = text(&entry["title"]).or_else(|| text(&entry["name"])) else {
                continue;
            };
            let uri = format!("{}path:{}", super::SCHEME, api_path.trim_start_matches('/'));
            if !seen.insert(uri.clone()) {
                continue;
            }
            let hash = name.bytes().fold(0usize, |acc, b| {
                acc.wrapping_mul(31).wrapping_add(b as usize)
            });
            out.push(Category {
                uri,
                name,
                cover_url: text(&entry["icon"]).filter(|icon| icon.starts_with("http")),
                color: PALETTE[hash % PALETTE.len()],
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_bundle_tracks_with_ids_covers_artists_and_durations() {
        let value = json!({
            "id": 123456,
            "title": "Neon Sky",
            "duration": 214,
            "explicit": true,
            "allowStreaming": false,
            "artist": { "id": 99, "name": "Solo Artist" },
            "artists": [{ "id": 99, "name": "Solo Artist" }, { "id": 77, "name": "Guest" }],
            "album": {
                "id": "555",
                "title": "Night Drive",
                "releaseDate": "2024-03-09",
                "cover": "550e8400-e29b-41d4-a716-446655440000"
            },
            "trackNumber": 4,
            "volumeNumber": 2
        });
        let song = track(&value).unwrap();
        assert_eq!(song.uri, "tidal:track:123456");
        assert_eq!(song.artist, "Solo Artist");
        assert_eq!(song.album_uri.as_deref(), Some("tidal:album:555"));
        assert_eq!(song.artist_uri.as_deref(), Some("tidal:artist:99"));
        assert_eq!(song.duration_ms, 214_000);
        assert_eq!(
            song.cover_url.as_deref(),
            Some(
                "https://resources.tidal.com/images/550e8400/e29b/41d4/a716/446655440000/640x640.jpg"
            )
        );
        assert!(!song.playable && song.explicit);
        assert_eq!(track_meta_triplet(&value), (4, 2, 2024));

        let plain = json!({ "id": "77", "title": "No Cover", "artists": [{ "id": "1", "name": "A" }, { "name": "B" }] });
        let song2 = track(&plain).unwrap();
        assert!(song2.cover_url.is_none() && song2.playable && !song2.explicit);
        assert_eq!(song2.artist, "A, B");
        assert_eq!(track_meta_triplet(&plain), (0, 1, 0));
        assert_eq!(
            cover_url(&json!("550e8400e29b41d4a716446655440000")).unwrap(),
            "https://resources.tidal.com/images/550e8400/e29b/41d4/a716/446655440000/640x640.jpg"
        );
    }

    #[test]
    fn maps_album_artist_playlist_and_library_wrappers() {
        let playlist = json!({
            "uuid": "a1b2c3d4-1111-2222-3333-444455556666",
            "title": "Evening Mix",
            "description": "Slow songs",
            "squareImage": "01234567-89ab-cdef-0123-456789abcdef",
            "creator": { "id": "42", "name": "Nihuel" },
            "dateAdded": "2025-05-06T12:00:00Z"
        });
        let card = item(&playlist, "PLAYLIST").unwrap();
        assert_eq!(
            card.uri,
            "tidal:playlist:a1b2c3d4-1111-2222-3333-444455556666"
        );
        assert_eq!(card.subtitle, "Nihuel");
        assert_eq!(card.kind, Kind::Playlist);
        let entry = library_entry(
            &json!({ "item": playlist, "dateAdded": 1_700_000_000i64 }),
            "PLAYLIST",
            "42",
        )
        .unwrap();
        assert!(entry.editable);
        assert_eq!(entry.added_at, 1_700_000_000_000);

        let wrapped = json!({ "items": [{ "item": { "id": 10, "title": "One", "artist": { "name": "X" } } }] });
        assert_eq!(tracks_from(&wrapped).len(), 1);
        let artist = item(
            &json!({ "id": 3, "name": "Band", "picture": "abcd-ef" }),
            "ARTIST",
        )
        .unwrap();
        assert_eq!(artist.uri, "tidal:artist:3");
        assert_eq!(artist.kind, Kind::Artist);
    }

    #[test]
    fn parses_lrc_timestamps_multitags_and_plain_fallback() {
        let raw = "[ar:Someone]\n[ti:Song]\n[00:01.05][00:05.25]Hello <00:01.20>world 5 < 6\n[01:02.123]Bye\n[00:03.5]Repeat";
        let lyrics = parse_lrc(raw, 120_000).unwrap();
        assert!(lyrics.synced);
        let starts: Vec<u64> = lyrics.lines.iter().map(|l| l.start_ms).collect();
        assert_eq!(starts, vec![1_050, 3_500, 5_250, 62_123]);
        assert_eq!(lyrics.lines[0].end_ms, 3_500);
        assert_eq!(lyrics.lines[0].words, "Hello world 5 < 6");
        assert_eq!(lyrics.lines[3].end_ms, 120_000);

        let from_json = lyrics_from(&json!({ "subtitles": raw }), 120_000).unwrap();
        assert!(from_json.synced);
        let plain = lyrics_from(&json!({ "lyrics": "First line\n\n  Second line  " }), 0).unwrap();
        assert!(!plain.synced);
        assert_eq!(plain.lines.len(), 2);
        assert_eq!(plain.lines[1].words, "Second line");
        assert!(lyrics_from(&json!({}), 0).is_none());
    }

    #[test]
    fn page_sections_and_categories_skip_links_and_unknown_cards() {
        let body = json!({
            "rows": [{ "modules": [
                { "title": "Genres", "type": "PAGE_LINKS", "pagedList": { "items": [{ "title": "Rock", "apiPath": "/pages/genre?genreId=ROCK" }] } },
                { "title": "New Albums", "type": "ALBUM_LIST", "pagedList": { "items": [
                    { "id": 8, "title": "LP", "artist": { "name": "Band" } },
                    { "weird": true }
                ] } },
                { "title": "Broken", "type": "TRACK_LIST", "pagedList": { "items": [] } }
            ] }]
        });
        let sections = pages_sections(&body);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].title, "New Albums");
        assert_eq!(sections[0].items.len(), 1);
        let cats = page_categories(&body);
        assert_eq!(cats.len(), 1);
        assert_eq!(cats[0].name, "Rock");
        assert_eq!(cats[0].uri, "tidal:path:pages/genre?genreId=ROCK");
    }
}
