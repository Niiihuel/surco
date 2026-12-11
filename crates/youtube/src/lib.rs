//! YouTube Music as a catalog and as a source of audio.
//!
//! Search goes through `ytmapi-rs`. Streams come from our own InnerTube `player` request
//! (see [`stream`]): no crate tried on 2026-10-12 returned URLs that play past the first minute.

mod stream;
mod search;
mod playback;

use std::collections::HashSet;

use futures_util::future::join_all;
use futures_util::TryStreamExt;
use surco_core::search as ranking;
use surco_core::{Album, AlbumRef, Artist, ArtistRef, Found, Track};
use ytmapi_rs::auth::noauth::NoAuthToken;
use ytmapi_rs::common::{AlbumID, ArtistChannelID, Explicit, PlaylistID, Thumbnail, VideoID, YoutubeID};
use ytmapi_rs::parse::{
    ParsedSongArtist, PlaylistItem, SearchResultAlbum, SearchResultArtist, SearchResultSong,
    SearchResultVideo, SearchResults,
};
use ytmapi_rs::query::GetPlaylistTracksQuery;
use ytmapi_rs::query::search::{
    AlbumsFilter, ArtistsFilter, BasicSearch, SearchQuery, SpellingMode, VideosFilter,
};

pub use stream::{Audio, Stream, Video};
pub use playback::Playback;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

type Music = ytmapi_rs::YtMusic<NoAuthToken>;

pub struct YouTube {
    /// Built on first use: it asks the service who we are, and the app has to open and play
    /// what it already holds without a network.
    music: tokio::sync::OnceCell<Music>,
    http: reqwest::Client,
}

impl YouTube {
    /// Anonymous: nothing here needs an account. Nothing is sent until the first request.
    pub fn new() -> Result<Self> {
        // Over HTTP/2 the service answers with a reset hyper rejects (the catalog since
        // 2026-10-31, the player's sw.js_data since 2026-12-01), so nothing plays; HTTP/1.1 works.
        Ok(Self { music: tokio::sync::OnceCell::new(), http: reqwest::Client::builder().http1_only().build()? })
    }

    async fn music(&self) -> Result<&Music> {
        let client = || Ok::<_, Error>(ytmapi_rs::client::Client::new_from_reqwest_client(reqwest::Client::builder().http1_only().build()?));
        self.music.get_or_try_init(|| async { Ok(ytmapi_rs::YtMusicBuilder::new_with_client(client()?).build().await?) }).await
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Plain words attached to this exact video's lyrics tab, with provider attribution.
    pub async fn lyrics(&self, id: &str) -> Result<(String, String)> {
        if !lyrics_video_id(id) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Lyrics require a YouTube video id").into());
        }
        let music = self.music().await?;
        let lyrics_id = music.get_lyrics_id(VideoID::from_raw(id)).await?;
        let found = music.get_lyrics(lyrics_id).await?;
        Ok((found.lyrics, found.source))
    }

    /// A stretch of what an address serves, from one byte to another, both included.
    pub async fn bytes(&self, url: &str, from: u64, to: u64) -> Result<Vec<u8>> {
        let invalid_range = || std::io::Error::new(std::io::ErrorKind::InvalidData, "Unexpected video byte range");
        let length = to.checked_sub(from).and_then(|span| span.checked_add(1)).ok_or_else(invalid_range)?;
        let range = format!("{from}-{to}");
        let mut response = self.http.get(url).header(reqwest::header::RANGE, format!("bytes={range}"))
            .send().await?.error_for_status()?;
        let received = response.headers().get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("bytes "))
            .and_then(|value| value.split_once('/').map(|(range, _)| range));
        if response.status() != reqwest::StatusCode::PARTIAL_CONTENT
            || received != Some(range.as_str())
            || response.content_length().is_some_and(|size| size != length)
        {
            return Err(invalid_range().into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if bytes.len() as u64 + chunk.len() as u64 > length {
                return Err(invalid_range().into());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() as u64 != length {
            return Err(invalid_range().into());
        }
        Ok(bytes)
    }

    /// Spotify-inspired multi-stage search: combines filtered songs/artists/albums with
    /// unfiltered Top Results and live autocomplete completions so partial prefixes (`"zell"` ->
    /// `"Zelly"`), typos, and messy queries always surface the best matches and never hit a
    /// dead end when online.
    pub async fn search(&self, query: &str) -> Result<Found> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Found::default());
        }
        let music = self.music().await?;

        // Stage 1: Filtered songs/artists/albums + unfiltered BasicSearch (Top Result hints) +
        // autocomplete suggestions in one concurrent round-trip.
        let mut pass = self.primary_search_pass(music, query).await;

        // Stage 2: Enrich partial prefixes (`"zell"` -> `"zelly"`), typos, and sparse results
        // using top autocomplete completions and matching artist names harvested from tracks.
        let best_artist_score = pass
            .found
            .artists
            .iter()
            .map(|a| ranking::match_score(query, &a.name))
            .fold(0.0_f32, f32::max);
        let best_track_score = pass
            .found
            .tracks
            .iter()
            .map(|t| ranking::match_score(query, &t.title).max(ranking::match_score(query, &t.artist)))
            .fold(0.0_f32, f32::max);

        let top_suggestions = ranking::best_suggestions(query, &pass.suggestions, 2);
        let should_expand = !top_suggestions.is_empty()
            && (best_artist_score < 850.0
                || query.chars().count() <= 16
                || pass.found.tracks.len() < 4
                || best_track_score < 750.0);

        let mut tried: HashSet<String> = HashSet::new();
        tried.insert(ranking::fold(query));

        let extra_queries: Vec<String> = if should_expand {
            top_suggestions
                .into_iter()
                .filter(|s| tried.insert(ranking::fold(s)))
                .collect()
        } else {
            Vec::new()
        };

        let existing_artists: HashSet<String> =
            pass.found.artists.iter().map(|a| ranking::fold(&a.name)).collect();
        let mut missing_artists: Vec<String> = Vec::new();
        let mut queued_artist_folds: HashSet<String> = HashSet::new();
        for track in &pass.found.tracks {
            let primary = primary_artist_name(&track.artist);
            let f = ranking::fold(primary);
            if !f.is_empty()
                && !existing_artists.contains(&f)
                && !tried.contains(&f)
                && ranking::match_score(query, primary) >= 520.0
                && queued_artist_folds.insert(f)
            {
                missing_artists.push(primary.to_owned());
                if missing_artists.len() >= 2 {
                    break;
                }
            }
        }

        if !extra_queries.is_empty() || !missing_artists.is_empty() {
            let (expanded, resolved_artists) = tokio::join!(
                join_all(extra_queries.iter().map(|s| async move {
                    let (songs, artists, albums) = tokio::join!(
                        search::songs(music, s),
                        music.search_artists(
                            SearchQuery::new_filtered(s.as_str(), ArtistsFilter)
                                .with_spelling_mode(SpellingMode::WithSuggestions),
                        ),
                        music.search_albums(
                            SearchQuery::new_filtered(s.as_str(), AlbumsFilter)
                                .with_spelling_mode(SpellingMode::WithSuggestions),
                        ),
                    );
                    (songs, artists, albums)
                })),
                join_all(missing_artists.iter().map(|name| async move {
                    music
                        .search_artists(
                            SearchQuery::new_filtered(name.as_str(), ArtistsFilter)
                                .with_spelling_mode(SpellingMode::WithSuggestions),
                        )
                        .await
                })),
            );
            for (songs, artists, albums) in expanded {
                if let Ok(rows) = songs {
                    pass.any_ok = true;
                    pass.found.tracks.extend(rows.into_iter().map(found_song));
                }
                if let Ok(rows) = artists {
                    pass.any_ok = true;
                    pass.found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
                }
                if let Ok(rows) = albums {
                    pass.any_ok = true;
                    pass.found.albums.extend(rows.into_iter().map(found_album));
                }
            }
            for artists in resolved_artists {
                if let Ok(rows) = artists {
                    pass.any_ok = true;
                    pass.found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
                }
            }
        }

        // If official songs are sparse, bring in playable videos from the unfiltered search.
        if pass.found.tracks.len() < 6 && !pass.videos.is_empty() {
            pass.found.tracks.extend(pass.videos.drain(..));
        }

        // Stage 3: Zero-dead-end progressive recovery when nothing matched yet.
        if is_found_empty(&pass.found) {
            if let Ok(videos) = music
                .search_videos(
                    SearchQuery::new_filtered(query, VideosFilter)
                        .with_spelling_mode(SpellingMode::WithSuggestions),
                )
                .await
            {
                pass.any_ok = true;
                pass.found.tracks.extend(videos.into_iter().filter_map(found_video));
            }
        }

        if is_found_empty(&pass.found) {
            let mut fallbacks: Vec<String> = Vec::new();
            for s in &pass.suggestions {
                if tried.insert(ranking::fold(s)) {
                    fallbacks.push(s.clone());
                }
            }
            for f in ranking::fallback_queries(query) {
                if tried.insert(ranking::fold(&f)) {
                    fallbacks.push(f);
                }
            }
            let comp = ranking::compact(query);
            if comp.chars().count() >= 6 {
                let prefix: String = comp.chars().take(4).collect();
                if tried.insert(prefix.clone()) {
                    fallbacks.push(prefix);
                }
            }

            for candidate in fallbacks.into_iter().take(3) {
                let (songs, artists, albums, videos) = tokio::join!(
                    search::songs(music, &candidate),
                    music.search_artists(
                        SearchQuery::new_filtered(candidate.as_str(), ArtistsFilter)
                            .with_spelling_mode(SpellingMode::WithSuggestions),
                    ),
                    music.search_albums(
                        SearchQuery::new_filtered(candidate.as_str(), AlbumsFilter)
                            .with_spelling_mode(SpellingMode::WithSuggestions),
                    ),
                    music.search_videos(
                        SearchQuery::new_filtered(candidate.as_str(), VideosFilter)
                            .with_spelling_mode(SpellingMode::WithSuggestions),
                    ),
                );
                if let Ok(rows) = songs {
                    pass.any_ok = true;
                    pass.found.tracks.extend(rows.into_iter().map(found_song));
                }
                if let Ok(rows) = artists {
                    pass.any_ok = true;
                    pass.found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
                }
                if let Ok(rows) = albums {
                    pass.any_ok = true;
                    pass.found.albums.extend(rows.into_iter().map(found_album));
                }
                if pass.found.tracks.is_empty() {
                    if let Ok(rows) = videos {
                        pass.any_ok = true;
                        pass.found.tracks.extend(rows.into_iter().filter_map(found_video));
                    }
                }
                if !is_found_empty(&pass.found) {
                    break;
                }
            }
        }

        // Last-resort safety net: if the network responded normally (not offline) yet the raw
        // input matched nothing in the entire catalog, offer popular tracks/artists rather than
        // stranding the user on a dead-end "no results" screen.
        if is_found_empty(&pass.found) && pass.any_ok {
            let (songs, artists) = tokio::join!(
                search::songs(music, "top hits"),
                music.search_artists(
                    SearchQuery::new_filtered("popular music", ArtistsFilter)
                        .with_spelling_mode(SpellingMode::WithSuggestions),
                ),
            );
            if let Ok(rows) = songs {
                pass.found.tracks.extend(rows.into_iter().map(found_song));
            }
            if let Ok(rows) = artists {
                pass.found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
            }
        }

        if is_found_empty(&pass.found) && !pass.any_ok {
            return Err(pass.last_err.unwrap_or_else(|| "search failed".into()));
        }

        ranking::rank_found(query, &mut pass.found, &pass.top_hints);
        Ok(pass.found)
    }

    async fn primary_search_pass(&self, music: &Music, query: &str) -> SearchPass {
        let (songs, artists, albums, basic, suggestions) = tokio::join!(
            search::songs(music, query),
            music.search_artists(
                SearchQuery::new_filtered(query, ArtistsFilter)
                    .with_spelling_mode(SpellingMode::WithSuggestions),
            ),
            music.search_albums(
                SearchQuery::new_filtered(query, AlbumsFilter)
                    .with_spelling_mode(SpellingMode::WithSuggestions),
            ),
            music.query(
                SearchQuery::<BasicSearch>::from(query)
                    .with_spelling_mode(SpellingMode::WithSuggestions),
            ),
            music.get_search_suggestions(query),
        );

        let mut pass = SearchPass::default();
        match songs {
            Ok(rows) => {
                pass.any_ok = true;
                pass.found.tracks.extend(rows.into_iter().map(found_song));
            }
            Err(err) => pass.last_err = Some(err),
        }
        match artists {
            Ok(rows) => {
                pass.any_ok = true;
                pass.found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
            }
            Err(err) if pass.last_err.is_none() => pass.last_err = Some(err.into()),
            Err(_) => {}
        }
        match albums {
            Ok(rows) => {
                pass.any_ok = true;
                pass.found.albums.extend(rows.into_iter().map(found_album));
            }
            Err(err) if pass.last_err.is_none() => pass.last_err = Some(err.into()),
            Err(_) => {}
        }
        match basic {
            Ok(results) => {
                pass.any_ok = true;
                merge_basic(&mut pass.found, &mut pass.top_hints, &mut pass.videos, results);
            }
            Err(err) if pass.last_err.is_none() => pass.last_err = Some(err.into()),
            Err(_) => {}
        }
        if let Ok(rows) = suggestions {
            pass.any_ok = true;
            pass.suggestions = rows.into_iter().map(|s| s.get_text()).collect();
        }
        pass
    }

    /// Lightweight artist lookup used to seed the onboarding genre pool quickly.
    pub async fn search_artists_pool(&self, query: &str) -> Result<Vec<ArtistRef>> {
        let music = self.music().await?;
        let (artists, basic) = tokio::join!(
            music.search_artists(
                SearchQuery::new_filtered(query, ArtistsFilter)
                    .with_spelling_mode(SpellingMode::WithSuggestions),
            ),
            music.query(
                SearchQuery::<BasicSearch>::from(query)
                    .with_spelling_mode(SpellingMode::WithSuggestions),
            ),
        );
        let mut found = Found::default();
        let mut top_hints = Vec::new();
        let mut videos = Vec::new();
        if let Ok(rows) = artists {
            found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
        }
        if let Ok(results) = basic {
            merge_basic(&mut found, &mut top_hints, &mut videos, results);
        }
        found.tracks.clear();
        found.albums.clear();
        ranking::rank_found(query, &mut found, &top_hints);
        found.artists.retain(|artist| !named_for_genre(&artist.name, query));
        Ok(found.artists)
    }

    /// Prefix-aware, typo-tolerant artist search for the onboarding artist picker and artist
    /// lookups (`"zell"` surfaces both `"Zell"` and `"Zelly"` immediately).
    pub async fn search_artists_smart(&self, query: &str) -> Result<Vec<ArtistRef>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let music = self.music().await?;
        let (artists, basic, suggestions) = tokio::join!(
            music.search_artists(
                SearchQuery::new_filtered(query, ArtistsFilter)
                    .with_spelling_mode(SpellingMode::WithSuggestions),
            ),
            music.query(
                SearchQuery::<BasicSearch>::from(query)
                    .with_spelling_mode(SpellingMode::WithSuggestions),
            ),
            music.get_search_suggestions(query),
        );

        let mut found = Found::default();
        let mut top_hints = Vec::new();
        let mut videos = Vec::new();
        let mut song_artists = Vec::new();
        if let Ok(rows) = artists {
            found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
        }
        if let Ok(results) = basic {
            for song in &results.songs {
                song_artists.push(song.artist.clone());
            }
            for top in &results.top_results {
                if let Some(artist) = &top.artist {
                    song_artists.push(artist.clone());
                }
            }
            merge_basic(&mut found, &mut top_hints, &mut videos, results);
        }
        let suggestion_texts: Vec<String> =
            suggestions.unwrap_or_default().into_iter().map(|s| s.get_text()).collect();

        let mut tried: HashSet<String> = HashSet::new();
        tried.insert(ranking::fold(query));
        let mut extra: Vec<String> = ranking::best_suggestions(query, &suggestion_texts, 3)
            .into_iter()
            .filter(|s| tried.insert(ranking::fold(s)))
            .collect();

        let existing: HashSet<String> = found.artists.iter().map(|a| ranking::fold(&a.name)).collect();
        for name in song_artists {
            let primary = primary_artist_name(&name);
            let f = ranking::fold(primary);
            if !f.is_empty()
                && !existing.contains(&f)
                && ranking::match_score(query, primary) >= 400.0
                && tried.insert(f)
            {
                extra.push(primary.to_owned());
                if extra.len() >= 5 {
                    break;
                }
            }
        }

        if !extra.is_empty() {
            let results = join_all(extra.iter().map(|candidate| async move {
                music
                    .search_artists(
                        SearchQuery::new_filtered(candidate.as_str(), ArtistsFilter)
                            .with_spelling_mode(SpellingMode::WithSuggestions),
                    )
                    .await
            }))
            .await;
            for res in results {
                if let Ok(rows) = res {
                    found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
                }
            }
        }

        if found.artists.is_empty() {
            for fallback in ranking::fallback_queries(query).into_iter().take(2) {
                if let Ok(rows) = music
                    .search_artists(
                        SearchQuery::new_filtered(fallback.as_str(), ArtistsFilter)
                            .with_spelling_mode(SpellingMode::WithSuggestions),
                    )
                    .await
                {
                    found.artists.extend(rows.into_iter().map(found_artist).filter(is_real_artist));
                }
                if !found.artists.is_empty() {
                    break;
                }
            }
        }

        found.tracks.clear();
        found.albums.clear();
        ranking::rank_found(query, &mut found, &top_hints);
        Ok(found.artists)
    }

    /// The songs alone for one query: a song another app names, looked for by that name.
    pub async fn songs(&self, query: &str) -> Result<Vec<Track>> {
        let songs = search::songs(self.music().await?, query).await?;
        Ok(songs.into_iter().map(found_song).collect())
    }

    /// Songs for the literal spelling of an artist and title.
    pub async fn songs_exact(&self, query: &str) -> Result<Vec<Track>> {
        let songs = search::songs_with_spelling(self.music().await?, query, ytmapi_rs::query::search::SpellingMode::ExactMatch).await?;
        Ok(songs.into_iter().map(found_song).collect())
    }

    /// Public music videos for an import that found no catalog song.
    pub async fn videos(&self, query: &str) -> Result<Vec<Track>> {
        let videos = search::videos(self.music().await?, query).await?;
        Ok(videos.into_iter().filter_map(found_video).collect())
    }

    /// One of the service's playlists by its id: its name, and what it lists in order.
    pub async fn playlist_named(&self, id: &str) -> Result<(String, Vec<Track>)> {
        let id = playlist_browse_id(id);
        let tracks = self.playlist(PlaylistID::from_raw(&id)).await?;
        let name = match album_playlist_name(&id, &tracks) {
            Some(name) => name.to_owned(),
            None => self.music().await?.get_playlist_details(PlaylistID::from_raw(&id)).await?.title,
        };
        Ok((name, tracks))
    }

    /// The id of the artist a name most likely means, for a track that names its artist
    /// without linking to it.
    pub async fn find_artist(&self, name: &str) -> Result<Option<String>> {
        let artists = self.music().await?.search_artists(name).await?;
        Ok(artists.into_iter().next().map(|artist| artist.browse_id.get_raw().to_owned()))
    }

    /// The artist of exactly this name, as a list shows them. A name the catalog only knows
    /// as an uploader's channel finds nobody.
    pub async fn artist_named(&self, name: &str) -> Result<Option<ArtistRef>> {
        let artists = self.music().await?.search_artists(name).await?;
        let wanted = surco_core::discover::plain(name);
        Ok(artists.into_iter().find(|artist| surco_core::discover::plain(&artist.artist) == wanted).map(|artist| ArtistRef {
            id: artist.browse_id.get_raw().to_owned(),
            name: artist.artist,
            subscribers: artist.subscribers,
            artwork_url: artwork(artist.thumbnails),
        }))
    }

    /// An artist as their own page presents them, and what it says of them.
    pub async fn about(&self, id: &str) -> Result<(ArtistRef, Option<String>)> {
        let (known, description, _) = self.about_with_videos(id).await?;
        Ok((known, description))
    }

    /// The artist, their description and their music videos, from the one page.
    pub async fn about_with_videos(&self, id: &str) -> Result<(ArtistRef, Option<String>, Vec<Track>)> {
        let artist = self.music().await?.get_artist(ArtistChannelID::from_raw(id)).await?;
        let mut videos = artist_videos(artist.top_releases.videos, id);
        if videos.is_empty() {
            // Some artist pages list no videos; their own channel's, as a search finds them, stand in.
            videos = self.videos_by(&artist.name, id).await.unwrap_or_default();
        }
        let known = ArtistRef { id: id.to_owned(), name: artist.name, subscribers: artist.subscribers, artwork_url: artwork(artist.thumbnails) };
        Ok((known, artist.description, videos))
    }

    /// The music videos a search for `name` finds on that artist's own channel.
    async fn videos_by(&self, name: &str, id: &str) -> Result<Vec<Track>> {
        let found = self.music().await?.search_videos(name).await?;
        Ok(found
            .into_iter()
            .filter_map(|video| match video {
                SearchResultVideo::Video { title, channel_name, video_id, thumbnails, .. } if own_channel(name, &channel_name) => Some(Track {
                    id: video_id.get_raw().to_owned(),
                    title,
                    artist: channel_name,
                    artist_id: Some(id.to_owned()),
                    album_id: None,
                    album: None,
                    artwork_url: artwork(thumbnails),
                    duration_ms: 0,
                    explicit: false,
                }),
                _ => None,
            })
            .collect())
    }

    /// An artist's albums, each naming them: the page without the songs, which cost a
    /// second request.
    pub async fn albums_of(&self, id: &str) -> Result<Vec<AlbumRef>> {
        Ok(self.releases(id).await?.0)
    }

    /// An artist's albums and their singles, as their page lists them, each naming them.
    pub async fn releases(&self, id: &str) -> Result<(Vec<AlbumRef>, Vec<AlbumRef>)> {
        let artist = self.music().await?.get_artist(ArtistChannelID::from_raw(id)).await?;
        let named = |albums: Option<ytmapi_rs::parse::GetArtistAlbums>| -> Vec<AlbumRef> {
            let albums = albums.map(|albums| albums.results).unwrap_or_default();
            albums
                .into_iter()
                .map(|album| AlbumRef {
                    id: album.album_id.get_raw().to_owned(),
                    title: album.title,
                    artist: Some(artist.name.clone()),
                    year: album.year,
                    artwork_url: artwork(album.thumbnails),
                })
                .collect()
        };
        Ok((named(artist.top_releases.albums), named(artist.top_releases.singles)))
    }

    pub async fn artist(&self, id: &str) -> Result<Artist> {
        let artist = self.music().await?.get_artist(ArtistChannelID::from_raw(id)).await?;
        let releases = artist.top_releases;
        let release = |album: ytmapi_rs::parse::AlbumResult| AlbumRef {
            id: album.album_id.get_raw().to_owned(),
            title: album.title,
            artist: None,
            year: album.year,
            artwork_url: artwork(album.thumbnails),
        };
        let songs = match releases.songs {
            Some(songs) => {
                // The artist page lists its songs with neither cover nor duration; the playlist
                // behind "all songs" has both, and more of them.
                let full = self.playlist(songs.browse_id).await.unwrap_or_default();
                if full.is_empty() {
                    songs
                        .results
                        .into_iter()
                        .map(|song| Track {
                            id: song.video_id.get_raw().to_owned(),
                            title: song.title,
                            artist: names(&song.artists),
                            artist_id: Some(id.to_owned()),
                            album_id: Some(song.album.id.get_raw().to_owned()),
                            album: Some(song.album.name),
                            artwork_url: None,
                            duration_ms: 0,
                            explicit: song.explicit == Explicit::IsExplicit,
                        })
                        .collect()
                } else {
                    full
                }
            }
            None => Vec::new(),
        };
        Ok(Artist {
            id: id.to_owned(),
            name: artist.name,
            subscribers: artist.subscribers,
            artwork_url: artwork(artist.thumbnails),
            songs,
            albums: releases.albums.map(|albums| albums.results.into_iter().map(release).collect()).unwrap_or_default(),
            singles: releases.singles.map(|singles| singles.results.into_iter().map(release).collect()).unwrap_or_default(),
            videos: artist_videos(releases.videos, id),
            // The related list carries no thumbnails, so these have no artwork.
            related: releases
                .related
                .map(|related| {
                    related
                        .results
                        .into_iter()
                        .map(|artist| ArtistRef {
                            id: artist.browse_id.get_raw().to_owned(),
                            name: artist.title,
                            subscribers: Some(artist.subscribers),
                            artwork_url: None,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    pub async fn album(&self, id: &str) -> Result<Album> {
        let album = self.music().await?.get_album(AlbumID::from_raw(id)).await?;
        let artist = names(&album.artists);
        let artist_id = album.artists.iter().find_map(|artist| artist.id.as_ref()).map(|id| id.get_raw().to_owned());
        let artwork_url = artwork(album.thumbnails);
        let tracks = album
            .tracks
            .into_iter()
            .map(|song| Track {
                id: song.video_id.get_raw().to_owned(),
                title: song.title,
                artist: artist.clone(),
                artist_id: artist_id.clone(),
                album: Some(album.title.clone()),
                album_id: Some(id.to_owned()),
                artwork_url: artwork_url.clone(),
                duration_ms: duration_ms(&song.duration),
                explicit: song.explicit == Explicit::IsExplicit,
            })
            .collect();
        Ok(Album { id: id.to_owned(), title: album.title, artist, artist_id, year: album.year, artwork_url, tracks })
    }

    async fn playlist(&self, id: PlaylistID<'_>) -> Result<Vec<Track>> {
        let query = GetPlaylistTracksQuery::new(id);
        let items = self.music().await?.stream(&query).try_concat().await?;
        Ok(items
            .into_iter()
            .filter_map(|item| match item {
                PlaylistItem::Song(song) if song.is_available => Some(Track {
                    id: song.video_id.get_raw().to_owned(),
                    title: song.title,
                    artist: names(&song.artists),
                    artist_id: song.artists.iter().find_map(|artist| artist.id.as_ref()).map(|id| id.get_raw().to_owned()),
                    album_id: Some(song.album.id.get_raw().to_owned()),
                    album: Some(song.album.name),
                    artwork_url: artwork(song.thumbnails),
                    duration_ms: duration_ms(&song.duration),
                    explicit: song.explicit == Explicit::IsExplicit,
                }),
                // A list its owner made may hold a video where the catalog has no song.
                PlaylistItem::Video(video) if video.is_available => Some(Track {
                    id: video.video_id.get_raw().to_owned(),
                    title: video.title,
                    artist: video.channel_name,
                    artist_id: None,
                    album: None,
                    album_id: None,
                    artwork_url: artwork(video.thumbnails),
                    duration_ms: duration_ms(&video.duration),
                    explicit: false,
                }),
                _ => None,
            })
            .collect())
    }

    /// What YouTube Music would play after this track: more of its artist and album, with
    /// other artists in between. The track itself usually comes first.
    pub async fn radio(&self, video_id: &str) -> Result<Vec<Track>> {
        let tracks = self.music().await?.get_watch_playlist_from_video_id(VideoID::from_raw(video_id)).await?;
        Ok(tracks
            .into_iter()
            .map(|track| Track {
                id: track.video_id.get_raw().to_owned(),
                title: track.title,
                artist: track.author,
                artist_id: None,
                album: None,
                album_id: None,
                artwork_url: artwork(track.thumbnails),
                duration_ms: duration_ms(&track.duration),
                explicit: false,
            })
            .collect())
    }

    /// A track by its id alone, as a shared link names it.
    pub async fn song(&self, video_id: &str) -> Result<Track> {
        // The radio of a track opens with the track itself.
        let track = self.radio(video_id).await?.into_iter().find(|track| track.id == video_id);
        Ok(track.ok_or("the catalog does not know this track")?)
    }

    /// The id of a song's own video: the first one the catalog finds for it that its artist
    /// published under the song's name. A song listed in the catalog is a still picture
    /// over its audio; this is the video made for it, when there is one.
    pub async fn video_for(&self, artist: &str, title: &str) -> Result<Option<String>> {
        let videos = self.music().await?.search_videos(format!("{artist} {title}").as_str()).await?;
        Ok(videos.into_iter().find_map(|video| match video {
            SearchResultVideo::Video { title: name, channel_name, video_id, .. } if official(artist, title, &channel_name, &name) => {
                Some(video_id.get_raw().to_owned())
            }
            _ => None,
        }))
    }

    /// Playable audio for a video id. The URLs expire; resolve again rather than keep them.
    pub async fn stream(&self, video_id: &str) -> Result<Stream> {
        stream::resolve(&self.http, video_id).await
    }
}

fn playlist_browse_id(id: &str) -> String {
    // Public links carry playlist IDs; the browse endpoint needs its VL prefix.
    format!("VL{}", id.strip_prefix("VL").unwrap_or(id))
}

fn album_playlist_name<'a>(id: &str, tracks: &'a [Track]) -> Option<&'a str> {
    // Auto album playlists have no header; their tracks carry the album's name.
    id.strip_prefix("VLOLAK5uy_")?;
    tracks.first()?.album.as_deref()
}

fn lyrics_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[derive(Default)]
struct SearchPass {
    found: Found,
    top_hints: Vec<String>,
    videos: Vec<Track>,
    suggestions: Vec<String>,
    any_ok: bool,
    last_err: Option<Error>,
}

fn is_found_empty(found: &Found) -> bool {
    found.tracks.is_empty() && found.artists.is_empty() && found.albums.is_empty()
}

/// The catalog sometimes lists its own mixes and playlists among artists; skip those.
fn is_real_artist(artist: &ArtistRef) -> bool {
    let name = artist.name.to_lowercase();
    !name.ends_with(" mix") && !name.contains("playlist")
}

/// Words a channel that gathers songs goes by, never an act's own name.
const GATHERING_WORDS: [&str; 14] = [
    "hits", "mix", "playlist", "oficial", "official", "exitos", "kids", "ninos", "radio",
    "compilation", "compilado", "enganchados", "lyrics", "letra",
];

/// A channel named after the genre searched for ("Rock Nacional" for "Rock argentino"), a
/// year's list ("Fusión Latina 2025") or a compilation ("Reggaeton Niños"): the artists
/// filter returns them too, and a genre's picker wants acts.
fn named_for_genre(name: &str, genre: &str) -> bool {
    let genre = ranking::tokens(genre);
    ranking::tokens(name).iter().any(|word| {
        // "Cumbias Sonideras" for "Cumbia": the plural is the genre's name too.
        let single = word.strip_suffix('s').unwrap_or(word);
        (word.len() >= 3 && (genre.contains(word) || genre.iter().any(|g| g == single)))
            || (word.len() == 4 && word.chars().all(|c| c.is_ascii_digit()))
            || GATHERING_WORDS.contains(&word.as_str())
    })
}

/// First credited artist in a collaboration string like `"Zelly, Bad Bunny & Friends"`.
fn primary_artist_name(raw: &str) -> &str {
    raw.split([',', '&', '•']).next().unwrap_or(raw).trim()
}

fn found_artist(artist: SearchResultArtist) -> ArtistRef {
    ArtistRef {
        id: artist.browse_id.get_raw().to_owned(),
        name: artist.artist,
        subscribers: artist.subscribers,
        artwork_url: artwork(artist.thumbnails),
    }
}

fn found_album(album: SearchResultAlbum) -> AlbumRef {
    AlbumRef {
        id: album.album_id.get_raw().to_owned(),
        title: album.title,
        artist: Some(album.artist),
        year: album.year,
        artwork_url: artwork(album.thumbnails),
    }
}

fn found_video(video: SearchResultVideo) -> Option<Track> {
    match video {
        SearchResultVideo::Video { title, channel_name, video_id, length, thumbnails, .. } => {
            Some(Track {
                id: video_id.get_raw().to_owned(),
                title,
                artist: channel_name,
                artist_id: None,
                album_id: None,
                album: None,
                artwork_url: artwork(thumbnails),
                duration_ms: duration_ms(&length),
                explicit: false,
            })
        }
        SearchResultVideo::VideoEpisode { .. } => None,
    }
}

fn merge_basic(
    found: &mut Found,
    top_hints: &mut Vec<String>,
    videos: &mut Vec<Track>,
    basic: SearchResults,
) {
    for top in basic.top_results {
        if !top.result_name.trim().is_empty() {
            top_hints.push(top.result_name);
        }
    }
    found.artists.extend(basic.artists.into_iter().map(found_artist).filter(is_real_artist));
    found.tracks.extend(basic.songs.into_iter().map(found_song));
    found.albums.extend(basic.albums.into_iter().map(found_album));
    videos.extend(basic.videos.into_iter().filter_map(found_video));
}

fn found_song(song: SearchResultSong) -> Track {
    Track {
        id: song.video_id.get_raw().to_owned(),
        title: song.title,
        artist: song.artist,
        // Song results carry the artist as a name only.
        artist_id: None,
        album_id: song.album.as_ref().map(|album| album.id.get_raw().to_owned()),
        album: song.album.map(|album| album.name),
        artwork_url: artwork(song.thumbnails),
        duration_ms: duration_ms(&song.duration),
        explicit: song.explicit == Explicit::IsExplicit,
    }
}

/// Whether `channel` is `artist`'s own, "Joji" and "JojiVEVO" alike.
fn own_channel(artist: &str, channel: &str) -> bool {
    let plain = |text: &str| text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let channel = plain(channel);
    let artist = plain(artist);
    !artist.is_empty() && channel.strip_suffix("vevo").unwrap_or(&channel) == artist
}

/// Whether the video `name` on `channel` is `artist`'s own video of the song `title`.
fn official(artist: &str, title: &str, channel: &str, name: &str) -> bool {
    // "TheWeekndVEVO" and "The Weeknd" are the same publisher.
    let plain = |text: &str| text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let channel = plain(channel);
    let channel = channel.strip_suffix("vevo").unwrap_or(&channel);
    // A song by several lists them; the first is whose channel it is on.
    let artist = plain(artist.split([',', '&']).next().unwrap_or(artist));
    !artist.is_empty() && channel == artist && plain(name).contains(&plain(title))
}

/// The largest rendition on offer.
fn artwork(thumbnails: Vec<Thumbnail>) -> Option<String> {
    thumbnails.into_iter().max_by_key(|thumbnail| thumbnail.width).map(|thumbnail| thumbnail.url)
}

fn names(artists: &[ParsedSongArtist]) -> String {
    artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// `4:51` or `1:02:03` in milliseconds; 0 when the text is something else.
fn duration_ms(text: &str) -> u64 {
    let mut seconds = 0u64;
    for part in text.trim().split(':') {
        match part.parse::<u64>() {
            Ok(n) => seconds = seconds * 60 + n,
            Err(_) => return 0,
        }
    }
    seconds * 1000
}


/// An artist page's music videos, each as a track whose id is the video's.
fn artist_videos(videos: Option<ytmapi_rs::parse::GetArtistVideos>, id: &str) -> Vec<Track> {
    videos
        .map(|videos| {
            videos
                .results
                .into_iter()
                .filter_map(|video| match video {
                    SearchResultVideo::Video { title, channel_name, video_id, thumbnails, .. } => Some(Track {
                        id: video_id.get_raw().to_owned(),
                        title,
                        artist: channel_name,
                        artist_id: Some(id.to_owned()),
                        album_id: None,
                        album: None,
                        artwork_url: artwork(thumbnails),
                        duration_ms: 0,
                        explicit: false,
                    }),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_genres_pool_keeps_acts_and_drops_channels_named_for_it() {
        for (name, genre) in [
            ("Rock Nacional", "Rock argentino"),
            ("Fusión Latina 2025", "Pop latino"),
            ("Trap Argentino Oficial", "Trap argentino"),
            ("reggaeton latino", "Reggaetón"),
            ("Reggaeton Niños", "Cumbia"),
            ("Éxitos del Rock", "Indie latino"),
            ("Cumbias Sonideras", "Cumbia"),
        ] {
            assert!(super::named_for_genre(name, genre), "{name} for {genre}");
        }
        for (name, genre) in [
            ("Soda Stereo", "Rock argentino"),
            ("Shakira", "Pop latino"),
            ("Bizarrap", "Trap argentino"),
            ("Siddhartha", "Indie latino"),
            ("Blink-182", "Rock"),
        ] {
            assert!(!super::named_for_genre(name, genre), "{name} for {genre}");
        }
    }

    #[tokio::test]
    async fn video_ranges_reject_a_full_file_response() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/video", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for response in [
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-3/6\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbcd",
                "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = String::new();
                let mut lines = BufReader::new(&stream);
                loop {
                    let mut line = String::new();
                    if lines.read_line(&mut line).unwrap() == 0 || line == "\r\n" { break; }
                    request.push_str(&line);
                }
                assert!(request.to_ascii_lowercase().contains("range: bytes=1-3\r\n"));
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        let youtube = super::YouTube::new().unwrap();
        assert_eq!(youtube.bytes(&url, 1, 3).await.unwrap(), b"bcd");
        assert!(youtube.bytes(&url, 1, 3).await.is_err());
        server.join().unwrap();
    }

    use super::{album_playlist_name, duration_ms, official, own_channel, playlist_browse_id, lyrics_video_id, YouTube};

    #[test]
    fn an_artists_own_channel_is_theirs_with_or_without_vevo() {
        assert!(own_channel("Joji", "Joji"));
        assert!(own_channel("The Weeknd", "TheWeekndVEVO"));
        assert!(!own_channel("Joji", "88rising"));
        assert!(!own_channel("", "Joji"));
    }

    #[test]
    fn lyrics_accept_only_video_ids_and_never_urls_other_catalog_ids_or_local_keys() {
        for valid in ["eVRbaYq5Aw4", "dQw4w9WgXcQ", "abC_1234-xy"] {
            assert!(lyrics_video_id(valid));
        }
        for invalid in ["", "song", "spotify:track:abc", "0VjIjW4GlUZAMYd2vXMi3b", "https://youtu.be/eVRbaYq5Aw4", "abcdefghijk/", "ábcdefghij"] {
            assert!(!lyrics_video_id(invalid), "not a video id: {invalid}");
        }
    }

    #[tokio::test]
    async fn invalid_lyric_ids_are_rejected_before_initializing_any_network_client() {
        let youtube = YouTube::new().unwrap();
        for id in ["", "song", "spotify:track:abc"] {
            let error = youtube.lyrics(id).await.unwrap_err();
            assert_eq!(error.downcast_ref::<std::io::Error>().unwrap().kind(), std::io::ErrorKind::InvalidInput);
        }
        assert!(youtube.music.get().is_none(), "no anonymous config download for other catalogs/local keys");
    }

    use surco_core::Track;

    #[test]
    fn public_playlist_ids_are_browse_ids_without_a_second_prefix() {
        assert_eq!(playlist_browse_id("PLcU2QLIBn7eo"), "VLPLcU2QLIBn7eo");
        assert_eq!(playlist_browse_id("VLPLcU2QLIBn7eo"), "VLPLcU2QLIBn7eo");
        assert_eq!(playlist_browse_id("OLAK5uy_album"), "VLOLAK5uy_album");
    }

    #[test]
    fn only_auto_album_playlists_get_their_name_from_a_tracks_album() {
        let mut track = Track {
            id: "song".into(), title: "K.".into(), artist: "Cigarettes After Sex".into(),
            album: Some("Cigarettes After Sex".into()), album_id: None, artist_id: None,
            artwork_url: None, duration_ms: 320_000,
            explicit: false,
        };
        assert_eq!(album_playlist_name("VLOLAK5uy_album", std::slice::from_ref(&track)), Some("Cigarettes After Sex"));
        assert_eq!(album_playlist_name("VLPLcU2QLIBn7eo", std::slice::from_ref(&track)), None);
        assert_eq!(album_playlist_name("VLOLAK5uy_album", &[]), None);
        track.album = None;
        assert_eq!(album_playlist_name("VLOLAK5uy_album", &[track]), None);
    }

    #[test]
    fn a_songs_video_is_the_one_its_own_artist_published_under_its_name() {
        assert!(official("The Weeknd", "Blinding Lights", "The Weeknd", "Blinding Lights (Official Video)"));
        assert!(official("The Weeknd, Daft Punk", "Starboy", "TheWeekndVEVO", "The Weeknd - Starboy ft. Daft Punk"));
        assert!(!official("The Weeknd", "Blinding Lights", "Jared Halley", "The Weeknd - Blinding Lights (HYBRID ACAPELLA)"));
        assert!(!official("The Weeknd", "Blinding Lights", "The Weeknd", "Save Your Tears (Official Video)"));
        assert!(!official("", "x", "", "x"));
    }

    #[test]
    fn durations_are_read_from_clock_text() {
        assert_eq!(duration_ms("4:51"), 291_000);
        assert_eq!(duration_ms("1:02:03"), 3_723_000);
        assert_eq!(duration_ms(" 0:07 "), 7_000);
        assert_eq!(duration_ms(""), 0);
        assert_eq!(duration_ms("live"), 0);
    }

    #[tokio::test]
    #[ignore = "live network check against YouTube Music"]
    async fn live_search_handles_prefix_typos_and_gibberish() {
        let yt = YouTube::new().unwrap();
        let zell = yt.search("zell").await.unwrap();
        let zell_artists: Vec<&str> = zell.artists.iter().take(6).map(|a| a.name.as_str()).collect();
        let zell_tracks: Vec<String> = zell.tracks.iter().take(5).map(|t| format!("{} — {}", t.title, t.artist)).collect();
        let top = surco_core::search::pick_top_result("zell", &zell);
        println!("SEARCH 'zell' top={top:?}\n  artists={zell_artists:?}\n  tracks={zell_tracks:?}");
        assert!(!zell.artists.is_empty(), "zell should find artists");
        assert!(
            zell.artists.iter().any(|a| a.name.to_lowercase().contains("zell")),
            "zell should include matching Zell/Zelly artist: {zell_artists:?}"
        );

        let ob = yt.search_artists_smart("zell").await.unwrap();
        let ob_names: Vec<&str> = ob.iter().take(6).map(|a| a.name.as_str()).collect();
        println!("ONBOARDING 'zell' artists={ob_names:?}");
        assert!(ob.iter().any(|a| a.name.to_lowercase().contains("zell")));

        let typo = yt.search("mettalca").await.unwrap();
        let typo_artists: Vec<&str> = typo.artists.iter().take(4).map(|a| a.name.as_str()).collect();
        println!("TYPO 'mettalca' artists={typo_artists:?}");
        assert!(!typo.tracks.is_empty() || !typo.artists.is_empty());

        let gibberish = yt.search("xqzwvkp999888").await.unwrap();
        println!(
            "GIBBERISH tracks={} artists={} albums={}",
            gibberish.tracks.len(),
            gibberish.artists.len(),
            gibberish.albums.len()
        );
        assert!(
            !gibberish.tracks.is_empty() || !gibberish.artists.is_empty() || !gibberish.albums.is_empty(),
            "online search should never return a dead-end empty screen"
        );
    }
}
