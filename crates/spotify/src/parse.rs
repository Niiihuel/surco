//! Turns the web player's answers into the catalog's types. A missing piece leaves its field
//! empty; a missing name or id drops the entry.

use serde_json::Value;
use surco_core::{Album, AlbumRef, Artist, ArtistRef, Found, Track};

use crate::PREFIX;

pub fn search(value: &Value) -> Found {
    let search = &value["data"]["searchV2"];
    Found {
        artists: items(&search["artists"])
            .filter(|item| item["data"]["__typename"] == "Artist")
            .filter_map(|item| artist_ref(&item["data"]))
            .collect(),
        albums: items(&search["albumsV2"]).filter_map(|item| album_ref(&item["data"])).collect(),
        tracks: items(&search["tracksV2"])
            .filter(|item| item["item"]["data"]["__typename"] == "Track")
            .filter_map(|item| song(&item["item"]["data"], &item["item"]["data"]["albumOfTrack"]))
            .collect(),
    }
}

/// The artist's songs, albums, singles and related artists, from its overview.
pub fn artist(value: &Value) -> Option<Artist> {
    let artist = &value["data"]["artistUnion"];
    let lists = &artist["discography"];
    Some(Artist {
        id: spid(artist)?,
        name: artist["profile"]["name"].as_str()?.to_owned(),
        subscribers: None,
        artwork_url: art(&artist["visuals"]["avatarImage"]["sources"]),
        songs: items(&lists["topTracks"])
            .filter_map(|item| song(&item["track"], &item["track"]["albumOfTrack"]))
            .collect(),
        albums: discography(&lists["albums"]),
        singles: discography(&lists["singles"]),
        videos: Vec::new(),
        related: items(&artist["relatedContent"]["relatedArtists"]).filter_map(artist_ref).collect(),
    })
}

/// An album, and the tracks on this page of it, with how many tracks it has in all.
pub fn album(value: &Value) -> Option<(Album, usize)> {
    let album = &value["data"]["albumUnion"];
    let tracks = &album["tracksV2"];
    let total = tracks["totalCount"].as_u64()? as usize;
    let credits = credits(album);
    Some((
        Album {
            id: spid(album)?,
            title: album["name"].as_str()?.to_owned(),
            artist: names(&credits),
            artist_id: credits.first().and_then(|artist| spid(artist)),
            year: year(&album["date"]),
            artwork_url: art(&album["coverArt"]["sources"]),
            tracks: items(tracks).filter_map(|item| song(&item["track"], album)).collect(),
        },
        total,
    ))
}

pub fn track(value: &Value) -> Option<Track> {
    let track = &value["data"]["trackUnion"];
    song(track, &track["albumOfTrack"])
}

/// A playlist's name, its tracks on this page of it, and how many entries it has in all.
pub fn playlist(value: &Value) -> Option<(String, Vec<Track>, usize)> {
    let playlist = &value["data"]["playlistV2"];
    let content = &playlist["content"];
    let tracks = items(content)
        .map(|item| &item["itemV2"]["data"])
        .filter(|data| data["__typename"] == "Track")
        .filter_map(|data| song(data, &data["albumOfTrack"]))
        .collect();
    let total = content["totalCount"].as_u64()? as usize;
    Some((playlist["name"].as_str()?.to_owned(), tracks, total))
}

/// The albums and singles in one of an artist's discography lists.
pub fn discography(list: &Value) -> Vec<AlbumRef> {
    items(list)
        .flat_map(|item| items(&item["releases"]))
        .filter_map(album_ref)
        .collect()
}

/// The entries of a list the query wraps as `{ items: [...] }`.
fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list["items"].as_array().into_iter().flatten()
}

/// The artists a track or album is credited to, under whichever key the query names them by.
fn credits(value: &Value) -> Vec<&Value> {
    ["artists", "firstArtist", "otherArtists"]
        .into_iter()
        .flat_map(|key| items(&value[key]))
        .collect()
}

fn names(credits: &[&Value]) -> String {
    credits
        .iter()
        .filter_map(|artist| artist["profile"]["name"].as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn song(data: &Value, album: &Value) -> Option<Track> {
    let credits = credits(data);
    Some(Track {
        id: spid(data)?,
        title: data["name"].as_str()?.to_owned(),
        artist: names(&credits),
        artist_id: credits.first().and_then(|artist| spid(artist)),
        album: album["name"].as_str().map(str::to_owned),
        album_id: spid(album),
        artwork_url: art(&album["coverArt"]["sources"]),
        duration_ms: data["duration"]["totalMilliseconds"]
            .as_u64()
            .or(data["trackDuration"]["totalMilliseconds"].as_u64())
            .unwrap_or(0),
        explicit: data["contentRating"]["label"] == "EXPLICIT",
    })
}

fn album_ref(value: &Value) -> Option<AlbumRef> {
    Some(AlbumRef {
        id: spid(value)?,
        title: value["name"].as_str()?.to_owned(),
        artist: credits(value).first().and_then(|artist| artist["profile"]["name"].as_str()).map(str::to_owned),
        year: year(&value["date"]),
        artwork_url: art(&value["coverArt"]["sources"]),
    })
}

fn artist_ref(value: &Value) -> Option<ArtistRef> {
    Some(ArtistRef {
        id: spid(value)?,
        name: value["profile"]["name"].as_str()?.to_owned(),
        subscribers: None,
        artwork_url: art(&value["visuals"]["avatarImage"]["sources"]),
    })
}

/// The id this crate hands out for a catalog entry: the prefix and the id in its uri.
fn spid(value: &Value) -> Option<String> {
    let id = value["uri"].as_str().and_then(|uri| uri.rsplit(':').next()).or_else(|| value["id"].as_str())?;
    Some(format!("{PREFIX}{id}"))
}

/// The address of the widest picture among a list of sources.
fn art(sources: &Value) -> Option<String> {
    sources
        .as_array()?
        .iter()
        .max_by_key(|source| source["width"].as_u64().unwrap_or(0))?["url"]
        .as_str()
        .map(str::to_owned)
}

fn year(date: &Value) -> String {
    date["year"]
        .as_u64()
        .map(|year| year.to_string())
        .or_else(|| date["isoString"].as_str()?.get(..4).map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn search_reads_artists_albums_and_tracks_under_prefixed_ids() {
        let found = search(&fixture(include_str!("../tests/fixtures/searchDesktop.json")));
        assert!(!found.artists.is_empty() && !found.albums.is_empty() && !found.tracks.is_empty());
        let ids = found.artists.iter().map(|a| &a.id).chain(found.albums.iter().map(|a| &a.id)).chain(found.tracks.iter().map(|t| &t.id));
        assert!(ids.clone().all(|id| id.starts_with("sp:")));
        assert!(found.artists[0].artwork_url.as_deref().is_some_and(|url| url.starts_with("https://")));
    }

    #[test]
    fn artist_overview_reads_name_songs_and_albums() {
        let artist = artist(&fixture(include_str!("../tests/fixtures/queryArtistOverview.json"))).unwrap();
        assert_eq!(artist.id, "sp:1QOmebWGB6FdFtW7Bo3F0W");
        assert_eq!(artist.name, "Gustavo Cerati");
        assert!(artist.songs.len() >= 5);
        assert!(!artist.albums.is_empty() && !artist.singles.is_empty());
        assert!(!artist.related.is_empty());
    }

    #[test]
    fn album_reads_its_tracks_with_durations() {
        let (album, total) = album(&fixture(include_str!("../tests/fixtures/getAlbum.json"))).unwrap();
        assert_eq!(album.title, "By the Way (Deluxe Edition)");
        assert_eq!(album.artist, "Red Hot Chili Peppers");
        assert_eq!(album.year, "2002");
        assert_eq!(total, 18);
        assert!(!album.tracks.is_empty());
        assert!(album.tracks.iter().all(|track| track.duration_ms > 0 && track.album_id.as_deref() == Some(album.id.as_str())));
    }

    #[test]
    fn track_reads_its_title() {
        let track = track(&fixture(include_str!("../tests/fixtures/getTrack.json"))).unwrap();
        assert_eq!(track.title, "Jailhouse Rock");
        assert_eq!(track.artist, "Elvis Presley");
        assert_eq!(track.duration_ms, 149_232);
    }

    #[test]
    fn playlist_reads_its_name_and_tracks() {
        let (name, tracks, total) = playlist(&fixture(include_str!("../tests/fixtures/fetchPlaylist.json"))).unwrap();
        assert_eq!(name, "Today\u{2019}s Top Hits");
        assert!(tracks.len() >= 20);
        assert_eq!(total, 50);
    }
}
