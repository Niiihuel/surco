//! Spotify's answers into this crate's types. A `Value` index that is not there reads as null,
//! so a missing part gives an empty field instead of an error.

use serde_json::Value;

use crate::models::{Category, Item, Kind, LibraryEntry, Section, Track};
use crate::parse::{id, list, text};

/// Epoch milliseconds of an RFC 3339 time; 0 when it is not one.
pub fn millis(value: &Value) -> u64 {
    value
        .as_str()
        .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
        .map_or(0, |time| time.timestamp_millis().max(0) as u64)
}

/// The widest image of a `sources` list, which Spotify does not keep in order.
pub fn image(sources: &Value) -> Option<String> {
    list(sources)
        .iter()
        .filter_map(|source| Some((source["width"].as_u64().or(source["maxWidth"].as_u64()).unwrap_or(0), text(&source["url"])?)))
        // The first of equals, as `max_by_key` alone would give the last.
        .reduce(|best, next| if next.0 > best.0 { next } else { best })
        .map(|(_, url)| url)
}

/// The cover of any entity, wherever its kind keeps it.
fn cover(data: &Value) -> Option<String> {
    image(&data["coverArt"]["sources"])
        .or_else(|| image(&data["visuals"]["avatarImage"]["sources"]))
        .or_else(|| image(&data["images"]["items"][0]["sources"]))
        .or_else(|| image(&data["albumOfTrack"]["coverArt"]["sources"]))
        .or_else(|| image(&data["visualIdentityTrait"]["squareCoverImage"]["image"]["data"]["sources"]))
        .or_else(|| image(&data["visualIdentity"]["squareCoverImage"]["image"]["data"]["sources"]))
        .or_else(|| image(&data["image"]["sources"]))
}

fn names(artists: &Value) -> String {
    let names: Vec<_> = list(&artists["items"]).iter().filter_map(|artist| text(&artist["profile"]["name"]).or_else(|| text(&artist["name"]))).collect();
    names.join(", ")
}

fn explicit(data: &Value) -> bool {
    data["contentRating"]["label"] == "EXPLICIT"
}

/// A song, from a search, an album, a playlist, the library or an artist's page.
pub fn track(data: &Value) -> Option<Track> {
    let uri = text(&data["uri"]).or_else(|| text(&data["_uri"])).filter(|uri| uri.starts_with("spotify:track:"))?;
    let artists = if data["artists"]["items"].is_array() { &data["artists"] } else { &data["firstArtist"] };
    let album = &data["albumOfTrack"];
    Some(Track {
        id: id(&uri).to_owned(),
        name: text(&data["name"]).unwrap_or_default(),
        artist: names(artists),
        album: text(&album["name"]).unwrap_or_default(),
        cover_url: cover(data),
        duration_ms: data["duration"]["totalMilliseconds"].as_u64().or(data["trackDuration"]["totalMilliseconds"].as_u64()).unwrap_or(0),
        playable: data["playability"]["playable"].as_bool().unwrap_or(true),
        album_uri: text(&album["uri"]),
        artist_uri: text(&artists["items"][0]["uri"]),
        played_at: 0,
        explicit: explicit(data),
        uri,
    })
}

/// What it is, if it is music.
pub fn kind(uri: &str) -> Option<Kind> {
    // Old links read `spotify:user:<name>:playlist:<id>`, so the word can be anywhere.
    [
        (":track:", Kind::Track),
        (":album:", Kind::Album),
        (":artist:", Kind::Artist),
        (":playlist:", Kind::Playlist),
    ]
    .into_iter()
    .find(|(word, _)| uri.contains(word))
    .map(|(_, kind)| kind)
}

/// Any entity as a card.
pub fn item(data: &Value) -> Option<Item> {
    let uri = text(&data["uri"]).or_else(|| text(&data["_uri"]))?;
    let kind = kind(&uri)?;
    let name = text(&data["name"]).or_else(|| text(&data["profile"]["name"]))?;
    let track = track(data);
    let subtitle = match kind {
        Kind::Track | Kind::Album => names(&data["artists"]),
        Kind::Playlist => text(&data["description"]).and_then(|html| plain(&html)).or_else(|| text(&data["ownerV2"]["data"]["name"])).unwrap_or_default(),
        Kind::Artist => String::new(),
    };
    Some(Item { cover_url: cover(data), explicit: explicit(data), uri, name, subtitle, kind, track })
}

/// An entity described by traits, as the recents list and home's lists send them.
pub fn trait_item(entity: &Value) -> Option<Item> {
    let data = &entity["data"];
    let uri = text(&entity["_uri"]).or_else(|| text(&data["uri"]))?;
    let (identity, kind) = (&data["identityTrait"], kind(&uri)?);
    let name = text(&identity["name"])?;
    let artist = names(&identity["contributors"]);
    let cover_url = cover(data).or_else(|| text(&data["visualIdentityTrait"]["squareCoverImage"]["originalInstances"][0]["flatFile"]["cdnUrl"]));
    let track = (kind == Kind::Track).then(|| Track {
        id: id(&uri).to_owned(),
        uri: uri.clone(),
        name: name.clone(),
        artist: artist.clone(),
        album: text(&identity["contentHierarchyParent"]["identityTrait"]["name"]).unwrap_or_default(),
        cover_url: cover_url.clone(),
        duration_ms: data["consumptionExperienceTrait"]["duration"]["seconds"].as_u64().unwrap_or(0) * 1000,
        playable: true,
        ..Track::default()
    });
    let subtitle = text(&identity["description"]).unwrap_or(artist);
    Some(Item { uri, name, subtitle, cover_url, kind, track, explicit: false })
}

/// An album, single or compilation of a discography.
pub fn release(data: &Value) -> Option<Item> {
    let data = data["releases"]["items"].get(0).unwrap_or(data);
    let mut item = item(data)?;
    let year = text(&data["date"]["isoString"]).and_then(|date| date.get(..4).map(str::to_owned)).or_else(|| Some(data["date"]["year"].as_u64()?.to_string()));
    // `ALBUM`, `SINGLE`, `EP`...
    let kind = text(&data["type"]).map(|kind| match kind.split_at_checked(1) {
        Some((first, rest)) if kind.len() > 2 => first.to_owned() + &rest.to_lowercase(),
        _ => kind,
    });
    item.subtitle = [year, kind].into_iter().flatten().collect::<Vec<_>>().join(" • ");
    Some(item)
}

/// The shelves of home or of a category, without the empty ones.
pub fn sections(value: &Value) -> Vec<Section> {
    let shelf = |section: &Value| {
        let rows = list(&section["sectionItems"]["items"]).iter().flat_map(|entry| {
            let (content, data) = (&entry["content"], &entry["content"]["data"]);
            match content["__typename"].as_str() {
                Some("ListResponseWrapper") => list(&data["items"]["items"]).iter().filter_map(|row| trait_item(&row["entity"])).collect(),
                Some("PromotionResponseWrapper") => Vec::from_iter(promotion(data)),
                _ => Vec::from_iter(item(data)),
            }
        });
        let (items, data) = (rows.collect::<Vec<_>>(), &section["data"]);
        // The one of what is at hand has no title.
        let title = text(&data["title"]["transformedLabel"]).or_else(|| (data["__typename"] == "HomeShortsSectionData").then(|| "Quick Access".into()))?;
        (!items.is_empty()).then_some(Section { title, items })
    };
    list(&value["items"]).iter().filter_map(shelf).collect()
}

pub fn categories(sections: &Value) -> Vec<Category> {
    let cards = list(&sections["items"]).iter().flat_map(|section| list(&section["sectionItems"]["items"]));
    let category = |entry: &Value| {
        let card = &entry["content"]["data"]["data"]["cardRepresentation"];
        // Others are links to parts of Spotify's own app.
        let uri = text(&entry["uri"]).filter(|uri| uri.starts_with("spotify:page:"))?;
        let color = card["backgroundColor"]["hex"].as_str().and_then(|hex| u32::from_str_radix(hex.strip_prefix('#')?, 16).ok());
        Some(Category { uri, name: text(&card["title"]["transformedLabel"])?, cover_url: image(&card["artwork"]["sources"]), color: color.unwrap_or(0x53_53_53) })
    };
    cards.filter_map(category).collect()
}

fn promotion(data: &Value) -> Option<Item> {
    let uri = text(&data["target"])?;
    Some(Item {
        kind: kind(&uri)?,
        name: text(&data["titleTranslation"]["transformedLabel"]).or_else(|| text(&data["name"]))?,
        subtitle: text(&data["bodyTranslation"]["transformedLabel"]).unwrap_or_default(),
        cover_url: image(&data["background"]["image"]["data"]["sources"]),
        explicit: false,
        track: None,
        uri,
    })
}

pub fn library_entry(row: &Value) -> Option<LibraryEntry> {
    let (wrapper, data) = (&row["item"], &row["item"]["data"]);
    // Liked Songs, which has its own request.
    if wrapper["__typename"] == "LibraryPseudoPlaylistResponseWrapper" {
        return None;
    }
    let uri = text(&wrapper["_uri"]).or_else(|| text(&wrapper["uri"])).or_else(|| text(&data["uri"]))?;
    let mut item = item(data).or_else(|| {
        let name = text(&data["name"])?;
        Some(Item { uri: uri.clone(), name, subtitle: String::new(), cover_url: None, kind: kind(&uri)?, track: None, explicit: false })
    })?;
    if item.kind == Kind::Playlist {
        item.subtitle = text(&data["ownerV2"]["data"]["name"]).unwrap_or_default();
    }
    item.uri = uri;
    Some(LibraryEntry {
        item,
        editable: data["currentUserCapabilities"]["canEditItems"].as_bool().unwrap_or(false),
        added_at: millis(&row["addedAt"]["isoString"]),
    })
}

/// Text without its HTML tags and the few entities Spotify sends.
pub fn plain(html: &str) -> Option<String> {
    let mut out = String::with_capacity(html.len());
    let mut tag = false;
    for letter in html.chars() {
        match letter {
            '<' => tag = true,
            '>' if tag => {
                tag = false;
                out.push(' ');
            }
            _ if !tag => out.push(letter),
            _ => {}
        }
    }
    let out = out.replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&#x2F;", "/").replace("&amp;", "&");
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    (!out.is_empty()).then_some(out)
}

/// Every distinct `spotify:track:<22>` of a text, in order.
pub fn track_uris(text: &str) -> Vec<String> {
    const START: &str = "spotify:track:";
    let mut uris = Vec::new();
    for (at, _) in text.match_indices(START) {
        let id = text[at + START.len()..].bytes().take_while(u8::is_ascii_alphanumeric).count();
        let uri = &text[at..at + START.len() + id];
        if id == 22 && !uris.iter().any(|seen| seen == uri) {
            uris.push(uri.to_owned());
        }
    }
    uris
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_track_takes_the_widest_cover_and_every_artist() {
        let found = track(&json!({
            "uri": "spotify:track:abc", "name": "Persiana", "duration": { "totalMilliseconds": 1234 },
            "playability": { "playable": false }, "contentRating": { "label": "EXPLICIT" },
            "artists": { "items": [{ "uri": "spotify:artist:1", "profile": { "name": "Soda" } }, { "profile": { "name": "Otro" } }] },
            "albumOfTrack": { "uri": "spotify:album:9", "name": "Signos", "coverArt": { "sources": [
                { "url": "s", "width": 64 }, { "url": "l", "width": 640 }, { "url": "m", "width": 300 }] } }
        }))
        .unwrap();
        assert_eq!((found.id.as_str(), found.artist.as_str(), found.duration_ms, found.playable), ("abc", "Soda, Otro", 1234, false));
        assert!(found.explicit);
        assert_eq!((found.cover_url.as_deref(), found.album_uri.as_deref()), (Some("l"), Some("spotify:album:9")));
        assert_eq!(track(&json!({ "uri": "spotify:local:x", "name": "local" })), None);
        assert_eq!(track(&json!({ "uri": "spotify:episode:e", "name": "Uno" })), None);
    }

    #[test]
    fn only_pages_are_categories_and_a_wrong_color_is_gray() {
        let card = |uri: &str, color: &str| json!({ "uri": uri, "content": { "data": { "data": { "cardRepresentation": {
            "title": { "transformedLabel": "Rock" }, "backgroundColor": { "hex": color }, "artwork": { "sources": [{ "url": "r" }] } } } } } });
        let cards = [card("spotify:page:1", "#dc148c"), card("spotify:xlink:2", "#fff"), card("spotify:page:3", "?")];
        let found = categories(&json!({ "items": [{ "sectionItems": { "items": cards } }] }));
        assert_eq!(found.iter().map(|one| (one.uri.as_str(), one.color)).collect::<Vec<_>>(), [("spotify:page:1", 0xdc_14_8c), ("spotify:page:3", 0x53_53_53)]);
        assert_eq!(found[0].cover_url.as_deref(), Some("r"));
    }

    #[test]
    fn a_shelf_has_a_title_and_music() {
        let section = |kind: &str, title: Value, uri: &str| json!({ "data": { "__typename": kind, "title": { "transformedLabel": title } },
            "sectionItems": { "items": [{ "content": { "data": { "uri": uri, "name": "Uno" } } }] } });
        let list = "spotify:playlist:1";
        let found = sections(&json!({ "items": [
            section("HomeGenericSectionData", json!("Mixes"), list), section("HomeGenericSectionData", Value::Null, list),
            section("HomeShortsSectionData", Value::Null, list), section("HomeGenericSectionData", json!("Shows"), "spotify:show:1")] }));
        assert_eq!(found.iter().map(|section| section.title.as_str()).collect::<Vec<_>>(), ["Mixes", "Quick Access"]);
    }

    #[test]
    fn library_skips_liked_songs_and_folders_and_tells_what_can_be_changed() {
        assert!(library_entry(&json!({ "item": { "__typename": "LibraryPseudoPlaylistResponseWrapper", "_uri": "spotify:collection:tracks", "data": { "name": "Liked" } } })).is_none());
        let entry = |uri: &str| library_entry(&json!({ "addedAt": { "isoString": "2026-01-01T00:00:00Z" },
            "item": { "_uri": uri, "data": { "name": "Rock", "currentUserCapabilities": { "canEditItems": true } } } }));
        assert!(entry("spotify:user:me:folder:1").is_none());
        let list = entry("spotify:playlist:1").unwrap();
        assert_eq!((list.item.kind, list.editable, list.added_at), (Kind::Playlist, true, 1_767_225_600_000));
    }

    #[test]
    fn plain_text_and_track_uris() {
        assert_eq!(plain("<p>A &amp; B</p><br>  C").as_deref(), Some("A & B C"));
        assert_eq!(plain("<br>"), None);
        let uri = "spotify:track:0123456789012345678901";
        assert_eq!(track_uris(&format!("[\"{uri}\",\"{uri}\",\"spotify:track:short\"]")), [uri]);
    }
}
