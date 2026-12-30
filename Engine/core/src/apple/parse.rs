//! Reading Apple Music API JSON into the engine's models.

use chrono::NaiveDate;
use serde_json::Value;

use crate::models::{Item, Kind, LibraryEntry, Section, Sheet, Track};
use crate::parse::{list, text};
use crate::service::is_new;
use crate::{Error, Result};

use super::SCHEME;

pub(crate) fn artwork(url: Option<&str>) -> Option<String> {
    url.map(|url| url.replace("{w}x{h}", "600x600").replace("{f}", "jpg"))
}

fn kind_of(type_name: &str) -> Option<Kind> {
    match type_name {
        "songs" | "library-songs" => Some(Kind::Track),
        "albums" | "library-albums" => Some(Kind::Album),
        "artists" | "library-artists" => Some(Kind::Artist),
        "playlists" | "library-playlists" => Some(Kind::Playlist),
        _ => None,
    }
}

fn uri(kind: &str, id: &str) -> String {
    let key = match kind {
        "songs" => "track",
        "albums" => "album",
        "artists" => "artist",
        "playlists" => "playlist",
        "library-songs" => "track",
        "library-albums" => "album",
        "library-playlists" => "playlist",
        "library-artists" => "artist",
        _ => kind,
    };
    format!("{SCHEME}{key}:{id}")
}

pub(crate) fn track(node: &Value) -> Option<Track> {
    let id = text(&node["id"])?;
    let attrs = &node["attributes"];
    let album_id = list(&node["relationships"]["albums"]["data"]).first().and_then(|album| text(&album["id"]));
    let artist_id = list(&node["relationships"]["artists"]["data"]).first().and_then(|artist| text(&artist["id"]));
    Some(Track {
        id: id.clone(),
        uri: uri("songs", &id),
        name: text(&attrs["name"])?,
        artist: text(&attrs["artistName"]).unwrap_or_default(),
        album: text(&attrs["albumName"]).unwrap_or_default(),
        cover_url: artwork(attrs["artwork"]["url"].as_str()),
        duration_ms: attrs["durationInMillis"].as_u64().unwrap_or(0),
        playable: true,
        album_uri: album_id.map(|id| uri("albums", &id)),
        artist_uri: artist_id.map(|id| uri("artists", &id)),
        played_at: 0,
        explicit: attrs["contentRating"].as_str() == Some("explicit"),
    })
}

pub(crate) fn item(node: &Value) -> Option<Item> {
    let id = text(&node["id"])?;
    let kind_name = node["type"].as_str()?;
    let kind = kind_of(kind_name)?;
    let attrs = &node["attributes"];
    let track_card = if kind == Kind::Track { track(node) } else { None };
    Some(Item {
        uri: uri(kind_name, &id),
        name: text(&attrs["name"])?,
        subtitle: match kind {
            Kind::Track => text(&attrs["artistName"]).unwrap_or_default(),
            Kind::Album | Kind::Playlist => text(&attrs["artistName"])
                .or_else(|| text(&attrs["curatorName"]))
                .unwrap_or_default(),
            Kind::Artist => text(&attrs["genreNames"][0]).unwrap_or_default(),
        },
        cover_url: artwork(attrs["artwork"]["url"].as_str()),
        kind,
        track: track_card,
        explicit: attrs["contentRating"].as_str() == Some("explicit"),
    })
}

pub(crate) fn library_entry(node: &Value, added_at: u64) -> Option<LibraryEntry> {
    let item = item(node)?;
    let editable = matches!(item.kind, Kind::Playlist);
    Some(LibraryEntry { item, editable, added_at })
}

pub(crate) fn section(title: &str, nodes: &[Value]) -> Section {
    Section { title: title.into(), items: nodes.iter().filter_map(item).collect() }
}

pub(crate) fn album_sheet(name: &str, attrs: &Value, songs: Vec<Track>) -> Sheet {
    let year = text(&attrs["releaseDate"]).and_then(|day| day.get(..4).map(str::to_owned)).unwrap_or_default();
    Sheet {
        name: name.into(),
        owner: text(&attrs["artistName"]).unwrap_or_default(),
        detail: year,
        cover_url: artwork(attrs["artwork"]["url"].as_str()),
        tracks: songs,
        ..Sheet::default()
    }
}

pub(crate) fn new_albums(node: &Value, today: NaiveDate) -> Vec<Item> {
    list(node).iter().filter_map(|album| {
        let day = text(&album["attributes"]["releaseDate"])?;
        let date = NaiveDate::parse_from_str(&day, "%Y-%m-%d").ok()?;
        is_new(date, today).then(|| item(album)).flatten()
    }).collect()
}

pub(crate) fn missing(what: &str) -> Error {
    Error::Data(format!("Apple Music has no such {what}"))
}

pub(crate) fn sheet_parts(address: &str) -> Result<(&str, &str)> {
    address
        .strip_prefix(SCHEME)
        .and_then(|rest| rest.split_once(':'))
        .filter(|(kind, id)| !id.is_empty() && matches!(*kind, "album" | "playlist" | "artist" | "track"))
        .ok_or_else(|| missing("page"))
}