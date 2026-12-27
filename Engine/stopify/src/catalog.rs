//! What anyone can read: search, home, albums, playlists, artists, podcasts, lyrics, canvas and
//! the songs that follow a song.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::models::{Album, Artist, Category, Home, Item, Kind, LyricLine, Lyrics, Playlist, Show, Track};
use crate::parse::{self, image, list, text};
use crate::{Engine, Error, Result, youtube};

const SPCLIENT: &str = "https://spclient.wg.spotify.com";
/// Stops a list whose pages never end.
const MOST_TRACKS: usize = 10_000;

fn missing(what: &str) -> Error {
    Error::Data(format!("{what} not found"))
}

impl Engine {
    /// The top results of every kind, or of one. `Kind::Show` brings episodes too.
    pub async fn search(&self, query: &str, only: Option<Kind>) -> Result<Vec<Item>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let value = self
            .query(
                "searchTopResultsList",
                json!({ "query": query, "limit": 50, "offset": 0, "numberOfTopResults": 50, "includeArtistHasConcertsField": false,
                    "includeAudiobooks": true, "includeAuthors": true, "includePreReleases": true, "includeAlbumPreReleases": false,
                    "includeEpisodeContentRatingsV2": true, "isPrefix": null, "sectionFilters": ["GENERIC", "VIDEO_CONTENT"] }),
            )
            .await?;
        Ok(list(&value["data"]["searchV2"]["topResultsV2"]["itemsV2"])
            .iter()
            .filter_map(|hit| parse::item(&hit["item"]["data"]))
            .filter(|item| only.is_none_or(|only| item.kind == only || (only == Kind::Show && item.kind == Kind::Episode)))
            .collect())
    }

    async fn search_tracks(&self, query: &str) -> Result<Vec<Track>> {
        Ok(self.search(query, Some(Kind::Track)).await?.into_iter().filter_map(|item| item.track).collect())
    }

    /// What Spotify offers first. `filter` is the id of one of [`Home::filters`], or nothing for all of it.
    pub async fn home(&self, filter: &str) -> Result<Home> {
        let value = self
            .query(
                "home",
                // With it, what has a video comes with a wide picture of it.
                json!({ "includeHomeChapterVideoCards": true, "homeEndUserIntegration": "INTEGRATION_WEB_PLAYER",
                    "timeZone": self.config.time_zone, "sp_t": "", "facet": filter, "sectionItemsLimit": 10, "includeEpisodeContentRatingsV2": true }),
            )
            .await?;
        Ok(parse::home(&value))
    }

    /// The moods, genres and charts music can be looked for in.
    pub async fn browse(&self) -> Result<Vec<Category>> {
        let value = self.query("browseAll", json!({ "pagePagination": { "offset": 0, "limit": 10 },
            "sectionPagination": { "offset": 0, "limit": 99 }, "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER" })).await?;
        Ok(parse::categories(&value["data"]["browseStart"]["sections"]))
    }

    /// What a category has, with its name in place of the greeting.
    pub async fn category(&self, uri: &str) -> Result<Home> {
        let value = self.query("browsePage", json!({ "uri": uri, "pagePagination": { "offset": 0, "limit": 10 },
            "sectionPagination": { "offset": 0, "limit": 10 }, "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER", "includeEpisodeContentRatingsV2": true })).await?;
        let page = &value["data"]["browse"];
        let greeting = text(&page["header"]["title"]["transformedLabel"]).ok_or_else(|| missing("category"))?;
        Ok(Home { filters: Vec::new(), greeting, sections: parse::sections(&page["sections"]) })
    }

    /// The playlist Spotify makes from a song or an artist.
    pub async fn radio(&self, seed: &str) -> Result<Playlist> {
        let answer = self.raw(&format!("{SPCLIENT}/inspiredby-mix/v2/seed_to_playlist/{seed}?response-format=json")).await?;
        self.playlist(&playlist_in(&answer).ok_or_else(|| missing("radio"))?).await
    }

    /// An album with every one of its tracks.
    pub async fn album(&self, uri: &str) -> Result<Album> {
        let (mut album, mut read): (Option<Album>, usize) = (None, 0);
        loop {
            let value = self.query("getAlbum", json!({ "uri": uri, "locale": "", "offset": read, "limit": 50 })).await?;
            let data = &value["data"]["albumUnion"];
            let album = match &mut album {
                Some(album) => album,
                None => {
                    let head = parse::item(data).ok_or_else(|| missing("album"))?;
                    let year = data["date"]["year"].as_u64().or_else(|| data["date"]["isoString"].as_str()?.get(..4)?.parse().ok());
                    album.insert(Album { uri: uri.to_owned(), name: head.name, artist: head.subtitle, cover_url: head.cover_url, year, tracks: Vec::new() })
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
                return Ok(album.clone());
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

    /// A playlist with every one of its songs and episodes. A page that fails fails the whole list,
    /// so a short one is never taken for the whole.
    pub async fn playlist(&self, uri: &str) -> Result<Playlist> {
        let first = self.playlist_page(uri, 0).await?;
        let cover_url = image(&first["images"]["items"][0]["sources"]);
        let mut playlist = Playlist {
            uri: uri.to_owned(),
            name: text(&first["name"]).unwrap_or_default(),
            owner: text(&first["ownerV2"]["data"]["name"]).unwrap_or_default(),
            owner_uri: text(&first["ownerV2"]["data"]["uri"]),
            description: text(&first["description"]).and_then(|html| parse::plain(&html)),
            cover_url: cover_url.clone(),
            people: parse::people(&first),
            open: first["basePermission"] == "CONTRIBUTOR",
            tracks: Vec::new(),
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
                return Ok(playlist);
            }
            page = self.playlist_page(uri, read).await?;
        }
    }

    /// The uids under which a track is in a playlist: one for each time it was added.
    pub(crate) async fn playlist_uids(&self, uri: &str, track_uri: &str) -> Result<Vec<String>> {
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

    pub async fn artist(&self, uri: &str) -> Result<Artist> {
        let value = self.query("queryArtistOverview", json!({ "uri": uri, "locale": "", "preReleaseV2": false })).await?;
        let data = &value["data"]["artistUnion"];
        let name = text(&data["profile"]["name"]).ok_or_else(|| missing("artist"))?;
        // The overview only carries a handful of releases; the full list is a separate request.
        let all = self.query("queryArtistDiscographyAll", json!({ "uri": uri, "offset": 0, "limit": 100, "order": "DATE_DESC" })).await;
        let mut releases: Vec<Item> = all.iter().flat_map(|all| list(&all["data"]["artistUnion"]["discography"]["all"]["items"])).filter_map(parse::release).collect();
        if releases.is_empty() {
            let shelves = ["popularReleasesAlbums", "albums", "singles", "compilations"];
            releases = shelves.iter().flat_map(|shelf| list(&data["discography"][shelf]["items"])).filter_map(parse::release).collect();
        }
        let mut seen = HashSet::new();
        releases.retain(|release| seen.insert(release.uri.clone()));
        Ok(Artist {
            uri: uri.to_owned(),
            name,
            avatar_url: image(&data["visuals"]["avatarImage"]["sources"]),
            header_url: image(&data["headerImage"]["data"]["sources"]),
            monthly_listeners: data["stats"]["monthlyListeners"].as_u64(),
            verified: data["onPlatformReputationTrait"]["verification"]["isVerified"].as_bool().unwrap_or(false),
            biography: text(&data["profile"]["biography"]["text"]).and_then(|html| parse::plain(&html)),
            top_tracks: list(&data["discography"]["topTracks"]["items"]).iter().filter_map(|row| parse::track(&row["track"])).collect(),
            releases,
            appears_on: list(&data["relatedContent"]["appearsOn"]["items"]).iter().filter_map(parse::release).collect(),
            related: list(&data["relatedContent"]["relatedArtists"]["items"]).iter().filter_map(parse::item).collect(),
        })
    }

    pub async fn show(&self, uri: &str) -> Result<Show> {
        let value = self.query("queryShowMetadataV2", json!({ "uri": uri, "includeContentCapabilityTrait": true, "includeEpisodeContentRatingsV2": true })).await?;
        let data = &value["data"]["podcastUnionV2"];
        Ok(Show {
            uri: uri.to_owned(),
            name: text(&data["name"]).ok_or_else(|| missing("show"))?,
            publisher: text(&data["publisher"]["name"]).unwrap_or_default(),
            description: text(&data["htmlDescription"]).or_else(|| text(&data["description"])).and_then(|html| parse::plain(&html)),
            cover_url: image(&data["coverArt"]["sources"]),
            topics: list(&data["topics"]["items"]).iter().filter_map(|topic| text(&topic["title"])).collect(),
        })
    }

    /// Fifty episodes from `offset`, and how many there are in all.
    pub async fn episodes(&self, show: &Show, offset: usize) -> Result<(Vec<Track>, usize)> {
        let value = self.query("queryPodcastEpisodes", json!({ "uri": show.uri, "offset": offset, "limit": 50, "includeEpisodeContentRatingsV2": true })).await?;
        let data = &value["data"]["podcastUnionV2"]["episodesV2"];
        let episodes = list(&data["items"]).iter().filter_map(|row| parse::track(&row["entity"]["data"])).map(|episode| Track {
            artist: show.name.clone(),
            album: show.name.clone(),
            album_uri: Some(show.uri.clone()),
            cover_url: episode.cover_url.or_else(|| show.cover_url.clone()),
            ..episode
        });
        Ok((episodes.collect(), data["totalCount"].as_u64().unwrap_or(0) as usize))
    }

    /// The songs behind up to fifty addresses, in the order asked.
    pub async fn tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        let uris = &uris[..uris.len().min(50)];
        if uris.is_empty() {
            return Ok(Vec::new());
        }
        if youtube::owns(&uris[0]) {
            return self.youtube_tracks(uris).await;
        }
        let value = self.query("decorateContextTracks", json!({ "uris": uris })).await?;
        let mut tracks: Vec<Track> = list(&value["data"]["tracks"]).iter().filter_map(parse::track).collect();
        tracks.sort_by_key(|track| uris.iter().position(|uri| *uri == track.uri));
        Ok(tracks)
    }

    async fn raw(&self, url: &str) -> Result<String> {
        Ok(self.send(|http| http.get(url).header("Accept", "application/json")).await?.text().await?)
    }

    /// The songs of an answer that names them, or that names a playlist made of them.
    async fn station(&self, url: &str, seed: &str) -> Result<Vec<Track>> {
        let answer = self.raw(url).await?;
        let mut uris = parse::track_uris(&answer);
        uris.retain(|uri| uri != seed);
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
        if track.is_episode() {
            return Ok(Vec::new());
        }
        if youtube::owns(&track.uri) {
            return self.youtube_autoplay(track, skip).await;
        }
        let mut seen: HashSet<String> = skip.iter().cloned().chain([track.uri.clone()]).collect();
        // Another version of the same song is not what comes next.
        let mut fits = |next: &Track| next.playable && !next.name.eq_ignore_ascii_case(&track.name) && seen.insert(next.uri.clone());
        for url in [
            format!("{SPCLIENT}/context-resolve/v1/spotify:station:track:{}", track.id),
            format!("{SPCLIENT}/radio-apollo/v3/stations/{}?autoplay=true", track.uri),
            format!("{SPCLIENT}/inspiredby-mix/v2/seed_to_playlist/{}?response-format=json", track.uri),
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

    /// A few songs that would go well in a playlist, others each time: what follows one of its songs or, while it has
    /// none, one that was heard.
    pub async fn suggestions(&self, playlist: &str) -> Result<Vec<Track>> {
        let own = self.playlist(playlist).await?.tracks;
        let heard = if own.is_empty() { self.sync_history().await? } else { own.clone() };
        self.like_these(own, heard).await
    }

    /// The same for the songs of any playlist, `own`, from one of those of `heard`.
    pub async fn like_these(&self, own: Vec<Track>, heard: Vec<Track>) -> Result<Vec<Track>> {
        let Some(seed) = fastrand::choice(heard.iter().filter(|track| !track.is_episode()).collect::<Vec<_>>()) else {
            return Ok(Vec::new());
        };
        let skip = own.into_iter().map(|track| track.uri).collect();
        let mut next = self.autoplay(seed, &skip).await?;
        next.truncate(6);
        Ok(next)
    }

    /// The lyrics of a song, with the colours of its cover. Kept while the app runs.
    pub async fn lyrics(&self, track: &Track) -> Result<Arc<Lyrics>> {
        if let Some(lyrics) = self.lyrics.lock().unwrap().get(&track.id) {
            return Ok(lyrics.clone());
        }
        if youtube::owns(&track.uri) {
            let lyrics = Arc::new(self.youtube_lyrics(track).await?);
            self.lyrics.lock().unwrap().insert(track.id.clone(), lyrics.clone());
            return Ok(lyrics);
        }
        let mut url = reqwest::Url::parse(&format!("{SPCLIENT}/color-lyrics/v2/track/{}", track.id)).map_err(|error| Error::Data(error.to_string()))?;
        if let Some(cover) = &track.cover_url {
            // The cover's address is one segment, so its slashes are escaped.
            url.path_segments_mut().expect("an https address has a path").extend(["image", cover]);
        }
        let query = [("format", "json"), ("vocalRemoval", "false"), ("market", "from_token")];
        let value: Value = self.send(|http| http.get(url.clone()).query(&query).header("Accept", "application/json")).await?.json().await?;
        let (lyrics, colors) = (&value["lyrics"], &value["colors"]);
        // Times come as text.
        let time = |value: &Value| value.as_str().and_then(|text| text.parse().ok()).unwrap_or(0);
        let color = |name: &str, or: i32| colors[name].as_i64().map_or(or, |color| color as i32);
        let lyrics = Arc::new(Lyrics {
            synced: lyrics["syncType"] == "LINE_SYNCED",
            lines: list(&lyrics["lines"])
                .iter()
                .map(|line| LyricLine { start_ms: time(&line["startTimeMs"]), end_ms: time(&line["endTimeMs"]), words: text(&line["words"]).unwrap_or_default() })
                .collect(),
            translations: list(&lyrics["alternatives"]).iter().filter_map(parse::translation).collect(),
            background: color("background", -16_744_529),
            text: color("text", -16_777_216),
            highlight: color("highlightText", -1),
            provider: text(&lyrics["providerDisplayName"]).unwrap_or_default(),
        });
        self.lyrics.lock().unwrap().insert(track.id.clone(), lyrics.clone());
        Ok(lyrics)
    }

    /// The looping video some songs have behind them.
    pub async fn canvas(&self, track: &Track) -> Result<Option<String>> {
        if let Some(url) = self.canvases.lock().unwrap().get(&track.id) {
            return Ok(url.clone());
        }
        // Spotify gives none without an account. The phones ask the first way and the web player the second.
        let mut url = self.phone_canvas(track).await.unwrap_or_default();
        if url.is_none() {
            let value = self.query("canvas", json!({ "trackUri": track.uri })).await?;
            url = text(&value["data"]["trackUnion"]["canvas"]["url"]);
        }
        self.canvases.lock().unwrap().insert(track.id.clone(), url.clone());
        Ok(url)
    }

    async fn phone_canvas(&self, track: &Track) -> Result<Option<String>> {
        // EntityCanvazRequest { repeated Entity { string entity_uri = 1 } = 1 }
        let body = field(1, &field(1, track.uri.as_bytes()));
        let answer = self
            .send(|http| {
                http.post(format!("{SPCLIENT}/canvaz-cache/v0/canvases"))
                    .header("Accept", "application/protobuf")
                    .header("Content-Type", "application/protobuf")
                    .body(body.clone())
            })
            .await?
            .bytes()
            .await?;
        // EntityCanvazResponse { repeated Canvaz { string url = 2 } = 1 }
        Ok(find(&answer, 1).and_then(|canvas| find(canvas, 2)).and_then(|url| String::from_utf8(url.to_vec()).ok()))
    }
}

/// The first playlist an answer names.
fn playlist_in(answer: &str) -> Option<String> {
    let at = answer.find("spotify:playlist:")?;
    Some(answer[at..].chars().take_while(|letter| letter.is_ascii_alphanumeric() || *letter == ':').collect())
}

/// A protobuf field of bytes.
fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![number << 3 | 2];
    let mut length = bytes.len();
    while length > 0x7f {
        out.push(length as u8 | 0x80);
        length >>= 7;
    }
    out.push(length as u8);
    out.extend(bytes);
    out
}

/// The first field of bytes with this number in a protobuf message.
fn find(mut message: &[u8], number: u64) -> Option<&[u8]> {
    fn varint(from: &mut &[u8]) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = from.split_first()?;
            *from = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    while !message.is_empty() {
        let tag = varint(&mut message)?;
        let length = match tag & 7 {
            0 => {
                varint(&mut message)?;
                0
            }
            1 => 8,
            2 => usize::try_from(varint(&mut message)?).ok()?,
            5 => 4,
            _ => return None,
        };
        let (bytes, rest) = message.split_at_checked(length)?;
        if tag == number << 3 | 2 {
            return Some(bytes);
        }
        message = rest;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protobuf_fields_are_written_and_found_and_cut_ones_refused() {
        let long = "x".repeat(300);
        let mut message = vec![0x18, 0x96, 0x01]; // field 3, a number
        message.extend(field(2, long.as_bytes()));
        assert_eq!(find(&message, 2), Some(long.as_bytes()));
        assert_eq!(find(&message, 1), None);
        assert_eq!(find(&message[..100], 2), None);
        assert_eq!(find(&[0x12, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f], 2), None);
    }
}
