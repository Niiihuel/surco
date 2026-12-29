//! What anyone can read: search, pages, albums, playlists, artists, lyrics and the songs that follow a song.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde_json::{Value, json};

use super::{SCHEME, SPCLIENT, Spotify, parse};
use crate::models::{Category, Found, Item, Kind, LyricLine, Lyrics, Section, Sheet, Track};
use crate::parse::{counted, list, text};
use crate::service::news;
use crate::{Error, Result};

/// Stops a list whose pages never end.
const MOST_TRACKS: usize = 10_000;
/// The category that has what is new in music.
const NEW: &str = "spotify:page:0JQ5DAqbMKFSi39LMRT0Cy";

fn missing(what: &str) -> Error {
    Error::Data(format!("Spotify has no such {what}"))
}

impl Spotify {
    pub async fn search(&self, words: &str) -> Result<Found> {
        let words = words.trim();
        if words.is_empty() {
            return Ok(Found::default());
        }
        let ask = json!({ "query": words, "limit": 50, "offset": 0, "numberOfTopResults": 50, "includeArtistHasConcertsField": false,
            "includeAudiobooks": false, "includeAuthors": false, "includePreReleases": false, "includeAlbumPreReleases": false,
            "includeEpisodeContentRatingsV2": true, "isPrefix": null, "sectionFilters": ["GENERIC", "VIDEO_CONTENT"] });
        let value = self.query("searchTopResultsList", ask).await?;
        let hits = list(&value["data"]["searchV2"]["topResultsV2"]["itemsV2"]).iter();
        let items: Vec<Item> = hits.filter_map(|hit| parse::item(&hit["item"]["data"])).collect();
        // They come with the best one first, whatever it is.
        Ok(Found { queries: Vec::new(), best: items.first().cloned().into_iter().collect(), items })
    }

    async fn search_tracks(&self, words: &str) -> Result<Vec<Track>> {
        Ok(self.search(words).await?.items.into_iter().filter_map(|item| item.track).collect())
    }

    pub async fn page(&self, name: &str) -> Result<Vec<Section>> {
        if name == "new" {
            return Ok(self.sheet(NEW).await?.sections);
        }
        // shortcut: its shelves go by the hour of whoever listens, send the system's zone if that is missed.
        let ask = json!({ "includeHomeChapterVideoCards": false, "homeEndUserIntegration": "INTEGRATION_WEB_PLAYER", "timeZone": "UTC",
            "sp_t": "", "facet": "", "sectionItemsLimit": 10, "includeEpisodeContentRatingsV2": true });
        Ok(parse::sections(&self.query("home", ask).await?["data"]["home"]["sectionContainer"]["sections"]))
    }

    pub async fn browse(&self) -> Result<Vec<Category>> {
        let value = self.query("browseAll", json!({ "pagePagination": { "offset": 0, "limit": 10 },
            "sectionPagination": { "offset": 0, "limit": 99 }, "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER" })).await?;
        Ok(parse::categories(&value["data"]["browseStart"]["sections"]))
    }

    pub async fn sheet(&self, address: &str) -> Result<Sheet> {
        match parse::kind(address) {
            Some(Kind::Album) => self.album(address).await,
            Some(Kind::Playlist) => self.playlist(address).await,
            Some(Kind::Artist) => self.artist(address).await,
            None if address.starts_with("spotify:page:") => {
                let value = self.query("browsePage", json!({ "uri": address, "pagePagination": { "offset": 0, "limit": 10 },
                    "sectionPagination": { "offset": 0, "limit": 10 }, "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER", "includeEpisodeContentRatingsV2": true })).await?;
                let page = &value["data"]["browse"];
                let name = text(&page["header"]["title"]["transformedLabel"]).ok_or_else(|| missing("page"))?;
                Ok(Sheet { name, sections: parse::sections(&page["sections"]), ..Sheet::default() })
            }
            _ => Err(missing("page")),
        }
    }

    /// An album with every one of its tracks.
    async fn album(&self, uri: &str) -> Result<Sheet> {
        let (mut album, mut read): (Option<Sheet>, usize) = (None, 0);
        loop {
            let value = self.query("getAlbum", json!({ "uri": uri, "locale": "", "offset": read, "limit": 50 })).await?;
            let data = &value["data"]["albumUnion"];
            let album = match &mut album {
                Some(album) => album,
                None => {
                    let head = parse::item(data).ok_or_else(|| missing("album"))?;
                    let year = data["date"]["year"].as_u64().map(|year| year.to_string()).or_else(|| Some(data["date"]["isoString"].as_str()?.get(..4)?.to_owned()));
                    album.insert(Sheet { name: head.name, owner: head.subtitle, cover_url: head.cover_url, detail: year.unwrap_or_default(), ..Sheet::default() })
                }
            };
            // An album's own tracks do not repeat its name and cover.
            let rows = list(&data["tracksV2"]["items"]);
            read += rows.len();
            album.tracks.extend(rows.iter().filter_map(|row| parse::track(&row["track"])).map(|track| Track {
                album: album.name.clone(),
                album_uri: Some(uri.to_owned()),
                cover_url: album.cover_url.clone(),
                ..track
            }));
            let total = data["tracksV2"]["totalCount"].as_u64().unwrap_or(0) as usize;
            if rows.is_empty() || read >= total.min(MOST_TRACKS) {
                return Ok(std::mem::take(album));
            }
        }
    }

    async fn playlist_page(&self, uri: &str, offset: usize) -> Result<Value> {
        let mut value = self
            .query("fetchPlaylist", json!({ "uri": uri, "offset": offset, "limit": 100, "enableWatchFeedEntrypoint": false, "includeEpisodeContentRatingsV2": true }))
            .await?;
        let data = value["data"]["playlistV2"].take();
        if data["content"]["items"].is_array() { Ok(data) } else { Err(missing("playlist")) }
    }

    /// A playlist with every one of its songs. A page that fails fails the whole list, so a short one is never taken for the
    /// whole.
    async fn playlist(&self, uri: &str) -> Result<Sheet> {
        let first = self.playlist_page(uri, 0).await?;
        let cover_url = parse::image(&first["images"]["items"][0]["sources"]);
        let mut playlist = Sheet {
            name: text(&first["name"]).unwrap_or_default(),
            owner: text(&first["ownerV2"]["data"]["name"]).unwrap_or_default(),
            description: text(&first["description"]).and_then(|html| parse::plain(&html)),
            cover_url: cover_url.clone(),
            ..Sheet::default()
        };
        let (mut page, mut read) = (first, 0);
        loop {
            let rows = list(&page["content"]["items"]);
            read += rows.len();
            playlist.tracks.extend(rows.iter().filter_map(|row| parse::track(&row["itemV2"]["data"])).map(|mut track| {
                track.cover_url = track.cover_url.or_else(|| cover_url.clone());
                track
            }));
            let total = page["content"]["totalCount"].as_u64().unwrap_or(0) as usize;
            if rows.is_empty() || read >= total.min(MOST_TRACKS) {
                playlist.detail = counted(playlist.tracks.len());
                return Ok(playlist);
            }
            page = self.playlist_page(uri, read).await?;
        }
    }

    /// The uids under which a track is in a playlist: one for each time it was added.
    pub(super) async fn playlist_uids(&self, uri: &str, track_uri: &str) -> Result<Vec<String>> {
        let (mut uids, mut read) = (Vec::new(), 0);
        loop {
            let page = self.playlist_page(uri, read).await?;
            let rows = list(&page["content"]["items"]);
            read += rows.len();
            uids.extend(rows.iter().filter(|row| row["itemV2"]["data"]["uri"] == track_uri).filter_map(|row| text(&row["uid"])));
            if rows.is_empty() || read >= page["content"]["totalCount"].as_u64().unwrap_or(0) as usize {
                return Ok(uids);
            }
        }
    }

    /// Everything that an artist put out, the newest first.
    async fn releases(&self, artist: &str, most: usize) -> Result<Value> {
        self.query("queryArtistDiscographyAll", json!({ "uri": artist, "offset": 0, "limit": most, "order": "DATE_DESC" })).await
    }

    async fn artist(&self, uri: &str) -> Result<Sheet> {
        let about = self.query("queryArtistOverview", json!({ "uri": uri, "locale": "", "preReleaseV2": false }));
        let (about, all) = tokio::join!(about, self.releases(uri, 100));
        let about = about?;
        let data = &about["data"]["artistUnion"];
        let name = text(&data["profile"]["name"]).ok_or_else(|| missing("artist"))?;
        let mut releases: Vec<Item> = all.iter().flat_map(released).filter_map(parse::release).collect();
        if releases.is_empty() {
            // The page of the artist has a handful of them.
            let shelves = ["popularReleasesAlbums", "albums", "singles", "compilations"];
            releases = shelves.iter().flat_map(|shelf| list(&data["discography"][shelf]["items"])).filter_map(parse::release).collect();
        }
        let mut seen = HashSet::new();
        releases.retain(|release| seen.insert(release.uri.clone()));
        let related = &data["relatedContent"];
        let shelf = |title: &str, items: Vec<Item>| Section { title: title.into(), items };
        // Each row is the item, or has it inside.
        let items = |rows: &Value| list(rows).iter().filter_map(|row| parse::item(&row["data"]).or_else(|| parse::release(row))).collect::<Vec<_>>();
        let playlists = [&data["profile"]["playlistsV2"]["items"], &related["featuringV2"]["items"], &related["discoveredOnV2"]["items"]];
        Ok(Sheet {
            name,
            cover_url: parse::image(&data["visuals"]["avatarImage"]["sources"]),
            tracks: list(&data["discography"]["topTracks"]["items"]).iter().filter_map(|row| parse::track(&row["track"])).collect(),
            sections: vec![
                shelf("Albums", releases),
                shelf("Playlists", playlists.into_iter().flat_map(items).collect()),
                shelf("Appears On", items(&related["appearsOn"]["items"])),
                shelf("Similar Artists", list(&related["relatedArtists"]["items"]).iter().filter_map(parse::item).collect()),
            ],
            ..Sheet::default()
        })
    }

    pub async fn new_albums(&self) -> Result<Vec<Item>> {
        Ok(news(self.library().await?, |artist, today| async move { Ok(new_albums(&self.releases(&artist, 5).await?, today)) }).await)
    }

    /// The songs behind some addresses, in the order asked.
    pub async fn tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        let mut tracks = Vec::new();
        for some in uris.chunks(50) {
            let value = self.query("decorateContextTracks", json!({ "uris": some })).await?;
            tracks.extend(list(&value["data"]["tracks"]).iter().filter_map(parse::track));
        }
        let places: HashMap<_, _> = uris.iter().enumerate().map(|(at, uri)| (uri.as_str(), at)).collect();
        tracks.sort_by_key(|track| places.get(track.uri.as_str()).copied());
        Ok(tracks)
    }

    /// The playlist that Spotify makes from a song or an artist, or from the first song of anything else.
    pub async fn radio(&self, seed: &str) -> Result<Sheet> {
        let first = match parse::kind(seed) {
            Some(Kind::Track | Kind::Artist) => None,
            _ => Some(self.sheet(seed).await?.tracks.into_iter().next().ok_or_else(|| missing("radio"))?.uri),
        };
        let answer = self.read(&mix(first.as_deref().unwrap_or(seed))).await?;
        self.playlist(&playlist_in(&answer).ok_or_else(|| missing("radio"))?).await
    }

    /// The songs of an answer that names them, or that names a playlist made of them.
    async fn station(&self, url: &str, seed: &str) -> Result<Vec<Track>> {
        let answer = self.read(url).await?;
        let mut uris = parse::track_uris(&answer);
        uris.retain(|uri| uri != seed);
        uris.truncate(50);
        if !uris.is_empty() {
            return self.tracks(&uris).await;
        }
        let Some(uri) = playlist_in(&answer) else { return Ok(Vec::new()) };
        let mut tracks = self.playlist(&uri).await?.tracks;
        tracks.truncate(50);
        Ok(tracks)
    }

    /// What Spotify plays after a song that was started on its own, without `skip`: its autoplay
    /// station, or its radio, or else songs of the same album and artist.
    pub async fn autoplay(&self, track: &Track, skip: &HashSet<String>) -> Result<Vec<Track>> {
        let mut seen: HashSet<String> = skip.iter().cloned().chain([track.uri.clone()]).collect();
        // Another version of the same song is not what comes next.
        let mut fits = |next: &Track| next.playable && !next.name.eq_ignore_ascii_case(&track.name) && seen.insert(next.uri.clone());
        for url in [
            format!("{SPCLIENT}/context-resolve/v1/spotify:station:track:{}", track.id),
            format!("{SPCLIENT}/radio-apollo/v3/stations/{}?autoplay=true", track.uri),
            mix(&track.uri),
        ] {
            // One that fails gives way to the next.
            let next: Vec<Track> = self.station(&url, &track.uri).await.unwrap_or_default().into_iter().filter(&mut fits).collect();
            if !next.is_empty() {
                return Ok(next);
            }
        }

        let artist = track.artist.split(',').next().unwrap_or_default().trim();
        let mut pools = Vec::new();
        if let Some(album) = &track.album_uri {
            pools.push(self.album(album).await.map(|album| album.tracks).unwrap_or_default());
        }
        if !artist.is_empty() {
            pools.push(self.search_tracks(&format!("artist:\"{artist}\"")).await.unwrap_or_default());
        }
        pools.push(self.search_tracks(&format!("{} {artist}", track.name)).await?);
        // One of each pool in turn, three of an artist at most.
        let longest = pools.iter().map(Vec::len).max().unwrap_or(0);
        let mut of_artist = HashMap::new();
        let few = |next: &Track| {
            let count = of_artist.entry(next.artist.clone()).or_insert(0);
            *count += 1;
            *count <= 3
        };
        Ok((0..longest).flat_map(|at| pools.iter().filter_map(move |pool| pool.get(at)).cloned()).filter(fits).filter(few).take(20).collect())
    }

    pub async fn lyrics(&self, track: &Track) -> Result<Lyrics> {
        self.signed()?;
        let url = format!("{SPCLIENT}/color-lyrics/v2/track/{}?format=json&vocalRemoval=false&market=from_token", track.id);
        let value: Value = serde_json::from_str(&self.read(&url).await?)?;
        lyrics(&value["lyrics"]).ok_or_else(|| Error::Data("no lyrics".into()))
    }
}

fn mix(seed: &str) -> String {
    format!("{SPCLIENT}/inspiredby-mix/v2/seed_to_playlist/{seed}?response-format=json")
}

/// The first playlist an answer names.
fn playlist_in(answer: &str) -> Option<String> {
    let at = answer.find(&format!("{SCHEME}playlist:"))?;
    Some(answer[at..].chars().take_while(|letter| letter.is_ascii_alphanumeric() || *letter == ':').collect())
}

fn released(answer: &Value) -> &[Value] {
    list(&answer["data"]["artistUnion"]["discography"]["all"]["items"])
}

/// The albums of an artist, and neither singles nor compilations, each with the day it came out.
fn new_albums(answer: &Value, today: NaiveDate) -> Vec<(NaiveDate, Item)> {
    let new = |row: &Value| {
        let album = &row["releases"]["items"][0];
        let day = NaiveDate::parse_from_str(album["date"]["isoString"].as_str()?.get(..10)?, "%Y-%m-%d").ok()?;
        let artist = text(&answer["data"]["artistUnion"]["profile"]["name"]);
        let item = parse::item(album)?;
        (album["type"] == "ALBUM" && crate::service::is_new(day, today)).then(|| (day, Item { subtitle: artist.unwrap_or(item.subtitle), ..item }))
    };
    released(answer).iter().filter_map(new).collect()
}

/// Nothing where there are no words.
fn lyrics(answer: &Value) -> Option<Lyrics> {
    // Times come as text.
    let time = |value: &Value| value.as_str().and_then(|text| text.parse().ok()).unwrap_or(0);
    let line = |line: &Value| LyricLine {
        start_ms: time(&line["startTimeMs"]),
        end_ms: time(&line["endTimeMs"]),
        words: text(&line["words"]).filter(|words| words != "♪").unwrap_or_default(),
    };
    let lines: Vec<_> = list(&answer["lines"]).iter().map(line).collect();
    lines.iter().any(|line| !line.words.is_empty()).then(|| Lyrics { synced: answer["syncType"] == "LINE_SYNCED", lines })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::id;

    #[test]
    fn only_the_albums_of_the_last_days_are_news() {
        let release = |uri: &str, kind: &str, day: &str| json!({ "releases": { "items": [{ "uri": uri, "name": uri, "type": kind, "date": { "isoString": format!("{day}T00:00:00Z") } }] } });
        let answer = json!({ "data": { "artistUnion": { "discography": { "all": { "items": [
            release("spotify:album:soon", "ALBUM", "2026-07-01"), release("spotify:album:new", "ALBUM", "2026-06-10"),
            release("spotify:album:one", "SINGLE", "2026-06-10"), release("spotify:album:old", "ALBUM", "2025-06-10")] } } } } });
        let found = new_albums(&answer, NaiveDate::from_ymd_opt(2026, 6, 12).unwrap());
        assert_eq!(found.iter().map(|(_, album)| id(&album.uri)).collect::<Vec<_>>(), ["new"]);
    }

    #[test]
    fn lyrics_have_times_only_where_spotify_gives_them() {
        let line = |at: &str, words: &str| json!({ "startTimeMs": at, "endTimeMs": "0", "words": words });
        let found = lyrics(&json!({ "syncType": "LINE_SYNCED", "lines": [line("1200", "Uno"), line("3000", "♪")] })).unwrap();
        assert!(found.synced && found.lines[1].words.is_empty());
        assert_eq!((found.lines[0].start_ms, found.lines[0].words.as_str()), (1200, "Uno"));
        assert!(!lyrics(&json!({ "syncType": "UNSYNCED", "lines": [line("0", "Uno")] })).unwrap().synced);
        assert!(lyrics(&json!({ "lines": [line("0", "")] })).is_none());
    }
}
