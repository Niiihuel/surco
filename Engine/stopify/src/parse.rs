//! Spotify's answers into this crate's types. A `Value` index that is not there reads as null,
//! so a missing part gives an empty field instead of an error.

use serde_json::Value;

use crate::models::{Category, Home, Item, Kind, LibraryEntry, Look, Person, Section, Track, Translation};

pub fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn id(uri: &str) -> &str {
    uri.rsplit(':').next().unwrap_or(uri)
}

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
        .or_else(|| image(&data["podcastV2"]["data"]["coverArt"]["sources"]))
        .or_else(|| image(&data["visualIdentityTrait"]["squareCoverImage"]["image"]["data"]["sources"]))
        .or_else(|| image(&data["visualIdentity"]["squareCoverImage"]["image"]["data"]["sources"]))
        .or_else(|| image(&data["image"]["sources"]))
}

fn names(artists: &Value) -> String {
    let names: Vec<_> = list(&artists["items"]).iter().filter_map(|artist| text(&artist["profile"]["name"]).or_else(|| text(&artist["name"]))).collect();
    names.join(", ")
}

/// A song or an episode, from a search, an album, a playlist, the library or an artist's page.
pub fn track(data: &Value) -> Option<Track> {
    let uri = text(&data["uri"]).or_else(|| text(&data["_uri"]))?;
    let show = &data["podcastV2"]["data"];
    let episode = uri.starts_with("spotify:episode:");
    if !episode && !uri.starts_with("spotify:track:") {
        return None;
    }
    let artists = if data["artists"]["items"].is_array() { &data["artists"] } else { &data["firstArtist"] };
    let album = if episode { show } else { &data["albumOfTrack"] };
    Some(Track {
        id: id(&uri).to_owned(),
        name: text(&data["name"]).unwrap_or_default(),
        artist: if episode { text(&show["name"]).unwrap_or_default() } else { names(artists) },
        album: text(&album["name"]).unwrap_or_default(),
        cover_url: cover(data),
        duration_ms: data["duration"]["totalMilliseconds"].as_u64().or(data["trackDuration"]["totalMilliseconds"].as_u64()).unwrap_or(0),
        playable: data["playability"]["playable"].as_bool().unwrap_or(true),
        album_uri: text(&album["uri"]),
        artist_uri: text(&artists["items"][0]["uri"]),
        played_at: 0,
        plays: data["playcount"].as_str().and_then(|count| count.parse().ok()),
        uri,
    })
}

pub fn kind(uri: &str) -> Option<Kind> {
    // Old links read `spotify:user:<name>:playlist:<id>`, so the word can be anywhere.
    [
        (":track:", Kind::Track),
        (":episode:", Kind::Episode),
        (":chapter:", Kind::Episode),
        (":album:", Kind::Album),
        (":artist:", Kind::Artist),
        (":show:", Kind::Show),
        (":audiobook:", Kind::Audiobook),
        (":playlist:", Kind::Playlist),
        (":folder:", Kind::Folder),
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
        Kind::Episode => text(&data["podcastV2"]["data"]["name"]).unwrap_or_default(),
        Kind::Show => text(&data["publisher"]["name"]).unwrap_or_default(),
        Kind::Audiobook => text(&data["authorsV2"][0]["name"]).or_else(|| text(&data["authors"]["items"][0]["name"])).unwrap_or_default(),
        Kind::Playlist => text(&data["description"]).and_then(|html| plain(&html)).or_else(|| text(&data["ownerV2"]["data"]["name"])).unwrap_or_default(),
        Kind::Artist | Kind::Folder => String::new(),
    };
    let wide = list(&data["attributes"]).iter().find(|attribute| attribute["key"] == "header_image_url_desktop");
    let wide_url = wide.and_then(|wide| text(&wide["value"])).or_else(|| still(&data["visualIdentity"])).filter(|url| url.starts_with("https://"));
    Some(Item { cover_url: cover(data), wide_url, uri, name, subtitle, kind, track })
}

/// A picture of its video.
fn still(identity: &Value) -> Option<String> {
    image(&identity["sixteenByNineCoverImage"]["image"]["data"]["sources"])
}

/// An entity described by traits, as the recents list and home's lists send them.
pub fn trait_item(entity: &Value) -> Option<Item> {
    let data = &entity["data"];
    let uri = text(&entity["_uri"]).or_else(|| text(&data["uri"]))?;
    let (identity, kind) = (&data["identityTrait"], kind(&uri)?);
    let name = text(&identity["name"])?;
    let artist = names(&identity["contributors"]);
    let cover_url = cover(data).or_else(|| text(&data["visualIdentityTrait"]["squareCoverImage"]["originalInstances"][0]["flatFile"]["cdnUrl"]));
    let track = matches!(kind, Kind::Track | Kind::Episode).then(|| Track {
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
    Some(Item { uri, name, subtitle, cover_url, wide_url: None, kind, track })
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

pub fn home(value: &Value) -> Home {
    let home = &value["data"]["home"];
    let filter = |chip: &Value| Some((text(&chip["label"]["transformedLabel"])?, text(&chip["id"])?));
    let filters = list(&home["homeChips"]).iter().filter_map(filter).collect();
    Home { filters, greeting: text(&home["greeting"]["transformedLabel"]).unwrap_or_default(), sections: sections(&home["sectionContainer"]["sections"]) }
}

/// The shelves of home or of a category, without the empty ones.
pub fn sections(value: &Value) -> Vec<Section> {
    list(&value["items"])
        .iter()
        .filter_map(|section| {
            let items: Vec<Item> = list(&section["sectionItems"]["items"])
                .iter()
                .flat_map(|entry| {
                    let (content, data) = (&entry["content"], &entry["content"]["data"]);
                    match content["__typename"].as_str() {
                        Some("ListResponseWrapper") => list(&data["items"]["items"]).iter().filter_map(|row| trait_item(&row["entity"])).collect(),
                        Some("PromotionResponseWrapper") => promotion(data).into_iter().collect(),
                        _ => {
                            let wide = still(&entry["entity"]["data"]["visualIdentityTrait"]).filter(|url| url.starts_with("https://"));
                            item(data).map(|item| Item { wide_url: item.wide_url.or(wide), ..item }).into_iter().collect::<Vec<_>>()
                        }
                    }
                })
                .collect();
            let data = &section["data"];
            let look = match data["__typename"].as_str() {
                Some("HomeShortsSectionData") => Look::Tiles,
                Some("HomeFeedBaselineSectionData") => Look::Feature,
                _ => Look::Shelf,
            };
            let title = text(&data["title"]["transformedLabel"]).or((look != Look::Shelf).then(String::new))?;
            (!items.is_empty()).then(|| Section { title, subtitle: text(&data["subtitle"]["transformedLabel"]), look, items })
        })
        .collect()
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
        wide_url: None,
        track: None,
        uri,
    })
}

pub fn translation(entry: &Value) -> Option<Translation> {
    // One that says nothing keeps its place.
    let lines = list(&entry["lines"]).iter().map(|line| line.as_str().unwrap_or_default().to_owned()).collect();
    Some(Translation { language: text(&entry["language"])?, lines })
}

/// Who can add songs to a playlist, its owner first. Nobody when that is only the owner.
pub fn people(playlist: &Value) -> Vec<Person> {
    let adds = |member: &&Value| member["permissionLevel"] == "CONTRIBUTOR";
    let mut members: Vec<&Value> = list(&playlist["members"]["items"]).iter().filter(adds).collect();
    members.sort_by_key(|member| member["isOwner"] != true);
    let person = |member: &Value| {
        let user = &member["user"]["data"];
        Some(Person { name: text(&user["name"])?, avatar_url: image(&user["avatar"]["sources"]) })
    };
    let people: Vec<Person> = members.into_iter().filter_map(person).collect();
    if people.len() > 1 { people } else { Vec::new() }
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
        Some(Item { uri: uri.clone(), name, subtitle: String::new(), cover_url: None, wide_url: None, kind: kind(&uri)?, track: None })
    })?;
    if item.kind == Kind::Playlist {
        item.subtitle = text(&data["ownerV2"]["data"]["name"]).unwrap_or_default();
    }
    item.uri = uri;
    Some(LibraryEntry {
        item,
        owner_uri: text(&data["ownerV2"]["data"]["uri"]),
        editable: data["currentUserCapabilities"]["canEditItems"].as_bool().unwrap_or(false),
        track_count: data["count"].as_u64().unwrap_or(0),
        added_at: millis(&row["addedAt"]["isoString"]),
        pinned: row["pinned"].as_bool().unwrap_or(false),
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
            "playability": { "playable": false },
            "artists": { "items": [{ "uri": "spotify:artist:1", "profile": { "name": "Soda" } }, { "profile": { "name": "Otro" } }] },
            "albumOfTrack": { "uri": "spotify:album:9", "name": "Signos", "coverArt": { "sources": [
                { "url": "s", "width": 64 }, { "url": "l", "width": 640 }, { "url": "m", "width": 300 }] } }
        }))
        .unwrap();
        assert_eq!((found.id.as_str(), found.artist.as_str(), found.duration_ms, found.playable), ("abc", "Soda, Otro", 1234, false));
        assert_eq!((found.cover_url.as_deref(), found.album_uri.as_deref()), (Some("l"), Some("spotify:album:9")));
        assert_eq!(track(&json!({ "uri": "spotify:local:x", "name": "local" })), None);
    }

    #[test]
    fn an_episode_reads_its_show_as_artist() {
        let found = track(&json!({ "uri": "spotify:episode:e", "name": "Uno", "podcastV2": { "data": { "uri": "spotify:show:s", "name": "Radio", "coverArt": { "sources": [{ "url": "c" }] } } } })).unwrap();
        assert!(found.is_episode());
        assert_eq!((found.artist.as_str(), found.cover_url.as_deref(), found.album_uri.as_deref()), ("Radio", Some("c"), Some("spotify:show:s")));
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
    fn tiles_and_features_need_no_title_and_shelves_do() {
        let section = |kind: &str| json!({ "data": { "__typename": kind }, "sectionItems": { "items": [{ "content": { "data": {
            "uri": "spotify:playlist:1", "name": "Uno", "attributes": [{ "key": "header_image_url_desktop", "value": "https://w" }] } } }] } });
        let found = sections(&json!({ "items": [section("HomeGenericSectionData"), section("HomeShortsSectionData"), section("HomeFeedBaselineSectionData")] }));
        assert_eq!(found.iter().map(|section| section.look).collect::<Vec<_>>(), [Look::Tiles, Look::Feature]);
        assert_eq!(found[0].items[0].wide_url.as_deref(), Some("https://w"));

        let still = json!({ "sixteenByNineCoverImage": { "image": { "data": { "sources": [{ "maxWidth": 640, "url": "https://s" }, { "maxWidth": 1280, "url": "https://l" }] } } } });
        let episode = json!({ "data": { "__typename": "HomeFeedBaselineSectionData" }, "sectionItems": { "items": [{
            "content": { "data": { "uri": "spotify:episode:1", "name": "Uno" } }, "entity": { "data": { "visualIdentityTrait": still } } }] } });
        assert_eq!(sections(&json!({ "items": [episode] }))[0].items[0].wide_url.as_deref(), Some("https://l"));
    }

    #[test]
    fn a_playlist_is_shared_only_when_others_can_add_songs() {
        let member = |name: &str, level: &str, owner: bool| json!({ "isOwner": owner, "permissionLevel": level, "user": { "data": { "name": name } } });
        let of = |members: &[Value]| people(&json!({ "members": { "items": members } })).into_iter().map(|person| person.name).collect::<Vec<_>>();
        assert!(of(&[member("Ana", "CONTRIBUTOR", true), member("Leo", "VIEWER", false)]).is_empty());
        assert_eq!(of(&[member("Leo", "CONTRIBUTOR", false), member("Ana", "CONTRIBUTOR", true)]), ["Ana", "Leo"]);
    }

    #[test]
    fn library_skips_liked_songs_and_keeps_folders() {
        assert!(library_entry(&json!({ "item": { "__typename": "LibraryPseudoPlaylistResponseWrapper", "_uri": "spotify:collection:tracks", "data": { "name": "Liked" } } })).is_none());
        let folder = library_entry(&json!({ "pinned": true, "addedAt": { "isoString": "2026-01-01T00:00:00Z" },
            "item": { "_uri": "spotify:user:me:folder:1", "data": { "name": "Rock" } } }))
        .unwrap();
        assert_eq!((folder.item.kind, folder.pinned, folder.added_at), (Kind::Folder, true, 1_767_225_600_000));
    }

    #[test]
    fn plain_text_and_track_uris() {
        assert_eq!(plain("<p>A &amp; B</p><br>  C").as_deref(), Some("A & B C"));
        assert_eq!(plain("<br>"), None);
        let uri = "spotify:track:0123456789012345678901";
        assert_eq!(track_uris(&format!("[\"{uri}\",\"{uri}\",\"spotify:track:short\"]")), [uri]);
    }
}
