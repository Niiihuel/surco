//! Spotify's public catalog, read the way its web player reads it: anonymous, metadata only.
//!
//! Nothing here logs in or plays audio. Every id this crate hands out is `sp:` and Spotify's
//! base62 id, so it never collides with YouTube's.

mod hashes;
mod parse;
mod session;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use surco_core::{Album, Artist, Found, Track};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

/// Prefixed to every id this crate hands out.
pub const PREFIX: &str = "sp:";

/// The web player answers a browser, and nothing else, with the catalog.
const BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
const QUERY_URL: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
const ALBUM_PAGE: usize = 50;
const PLAYLIST_PAGE: usize = 100;
/// Hashes are looked up again in the player's code at most this often.
const REDISCOVER_EVERY: Duration = Duration::from_secs(600);

pub struct Spotify {
    http: reqwest::Client,
    session: tokio::sync::Mutex<Option<session::Session>>,
    hashes: tokio::sync::RwLock<HashMap<&'static str, String>>,
    /// When the hashes were last looked up again; held while they are, so callers queue behind it.
    rediscovered: tokio::sync::Mutex<Option<Instant>>,
}

/// Whether an id came from this crate.
pub fn is_spotify(id: &str) -> bool {
    id.starts_with(PREFIX)
}

/// The id without its prefix, which Spotify's own requests take.
pub fn bare(id: &str) -> &str {
    id.strip_prefix(PREFIX).unwrap_or(id)
}

impl Spotify {
    /// Nothing is sent until the first request.
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            session: tokio::sync::Mutex::new(None),
            hashes: tokio::sync::RwLock::new(hashes::DEFAULT.into_iter().map(|(op, hash)| (op, hash.to_owned())).collect()),
            rediscovered: tokio::sync::Mutex::new(None),
        }
    }

    /// The tracks, albums and artists a query matches, each in the catalog's order.
    pub async fn search(&self, query: &str) -> Result<Found> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Found::default());
        }
        let value = self
            .query(
                "searchDesktop",
                json!({ "searchTerm": query, "offset": 0, "limit": 10, "numberOfTopResults": 5, "includeAudiobooks": false,
                    "includeArtistHasConcertsField": false, "includePreReleases": true, "includeLocalConcertsField": false,
                    "includeAuthors": false }),
            )
            .await?;
        Ok(parse::search(&value))
    }

    /// Top tracks, albums, singles and related artists. The whole discography is asked for only
    /// when the overview has no albums or singles.
    pub async fn artist(&self, id: &str) -> Result<Artist> {
        let variables = json!({ "uri": spotify_uri("artist", id), "locale": "", "preReleaseV2": false });
        let value = self.query("queryArtistOverview", variables).await?;
        let mut artist = parse::artist(&value).ok_or("Spotify artist not readable")?;
        if artist.albums.is_empty() && artist.singles.is_empty() {
            let variables = json!({ "uri": spotify_uri("artist", id), "offset": 0, "limit": 50, "order": "DATE_DESC" });
            let more = self.query("queryArtistDiscographyAll", variables).await?;
            // shortcut: this list holds singles too, so they show as albums; split them on their type when that matters.
            artist.albums = parse::discography(&more["data"]["artistUnion"]["discography"]["all"]);
        }
        Ok(artist)
    }

    /// Every track of an album, read a page at a time.
    pub async fn album(&self, id: &str) -> Result<Album> {
        let variables = |from: usize| json!({ "uri": spotify_uri("album", id), "locale": "", "offset": from, "limit": ALBUM_PAGE });
        let (mut album, total) = parse::album(&self.query("getAlbum", variables(0)).await?).ok_or("Spotify album not readable")?;
        for from in (ALBUM_PAGE..total).step_by(ALBUM_PAGE) {
            let (page, _) = parse::album(&self.query("getAlbum", variables(from)).await?).ok_or("Spotify album not readable")?;
            album.tracks.extend(page.tracks);
        }
        Ok(album)
    }

    pub async fn track(&self, id: &str) -> Result<Track> {
        let value = self.query("getTrack", json!({ "uri": spotify_uri("track", id) })).await?;
        Ok(parse::track(&value).ok_or("Spotify track not readable")?)
    }

    /// A playlist's name and every one of its tracks, a page at a time.
    pub async fn playlist(&self, id: &str) -> Result<(String, Vec<Track>)> {
        let variables = |from: usize| json!({ "uri": spotify_uri("playlist", id), "offset": from, "limit": PLAYLIST_PAGE, "enableWatchFeedEntrypoint": false });
        let (name, mut tracks, total) = parse::playlist(&self.query("fetchPlaylist", variables(0)).await?).ok_or("Spotify playlist not readable")?;
        for from in (PLAYLIST_PAGE..total).step_by(PLAYLIST_PAGE) {
            let (_, page, _) = parse::playlist(&self.query("fetchPlaylist", variables(from)).await?).ok_or("Spotify playlist not readable")?;
            tracks.extend(page);
        }
        Ok((name, tracks))
    }

    /// One query. A refused session is replaced once, and a query Spotify no longer knows by its
    /// hash is sent again after the hashes are looked up again. Each is retried at most once.
    async fn query(&self, operation: &'static str, variables: Value) -> Result<Value> {
        let (mut session_again, mut hash_again) = (true, true);
        loop {
            let session = self.credentials().await?;
            let hash = self.hashes.read().await.get(operation).cloned().ok_or("unknown Spotify operation")?;
            let body = json!({ "operationName": operation, "variables": variables,
                "extensions": { "persistedQuery": { "version": 1, "sha256Hash": hash } } });
            let response = self
                .http
                .post(QUERY_URL)
                .bearer_auth(&session.access)
                .header("client-token", session.client.as_str())
                .header("app-platform", "WebPlayer")
                .header("User-Agent", BROWSER)
                .header("Origin", "https://open.spotify.com")
                .header("Referer", "https://open.spotify.com/")
                .json(&body)
                .send()
                .await?;
            let status = response.status();
            let text = response.text().await?;
            if status == reqwest::StatusCode::UNAUTHORIZED && session_again {
                *self.session.lock().await = None;
                session_again = false;
                continue;
            }
            if stale_hash(status, &text) && hash_again {
                let _ = self.rediscover().await;
                hash_again = false;
                continue;
            }
            if !status.is_success() {
                return Err(format!("Spotify {operation}: HTTP {status}").into());
            }
            let value: Value = serde_json::from_str(&text)?;
            if value["data"].is_null() {
                return Err(format!("Spotify {operation}: no data").into());
            }
            return Ok(value);
        }
    }

    /// The session in use, or a new one when there is none or it is about to end.
    async fn credentials(&self) -> Result<session::Session> {
        let mut slot = self.session.lock().await;
        if let Some(current) = slot.as_ref().filter(|current| current.fresh()) {
            return Ok(current.clone());
        }
        let fresh = session::create(&self.http).await?;
        *slot = Some(fresh.clone());
        Ok(fresh)
    }

    /// Looks the operations' hashes up again in the web player's own code, for when a deploy has
    /// rotated them. Callers queue behind the one doing it, and it runs at most once per interval.
    async fn rediscover(&self) -> Result<()> {
        let mut last = self.rediscovered.lock().await;
        if last.is_some_and(|at| at.elapsed() < REDISCOVER_EVERY) {
            return Ok(());
        }
        *last = Some(Instant::now());
        let page = self.text("https://open.spotify.com/").await?;
        let main = self.text(&hashes::build(&page).ok_or("Spotify web player not found")?).await?;
        let mut code = vec![main];
        for url in hashes::chunks(&code[0]) {
            // A chunk that cannot be read leaves its operations as they were.
            if let Ok(text) = self.text(&url).await {
                code.push(text);
            }
        }
        let mut map = self.hashes.write().await;
        for text in &code {
            for (operation, _) in hashes::DEFAULT {
                if let Some(hash) = hashes::find(text, operation) {
                    map.insert(operation, hash);
                }
            }
        }
        Ok(())
    }

    async fn text(&self, url: &str) -> Result<String> {
        Ok(self.http.get(url).header("User-Agent", BROWSER).send().await?.error_for_status()?.text().await?)
    }
}

/// Whether Spotify refused the query's hash: rotated away (412 "Invalid query hash"), or naming
/// another operation now.
fn stale_hash(status: reqwest::StatusCode, text: &str) -> bool {
    status == reqwest::StatusCode::PRECONDITION_FAILED
        || ["Invalid query hash", "PersistedQueryNotFound", "GRAPHQL_UNKNOWN_OPERATION_NAME"]
            .iter()
            .any(|sign| text.contains(sign))
}

fn spotify_uri(kind: &str, id: &str) -> String {
    format!("spotify:{kind}:{}", bare(id))
}

#[cfg(test)]
mod live {
    use super::*;

    /// A stale built-in hash is found again in the web player's code, and the search goes on.
    #[tokio::test]
    #[ignore = "network"]
    async fn a_rotated_hash_is_rediscovered() {
        let spotify = Spotify::new(reqwest::Client::new());
        spotify.hashes.write().await.insert("searchDesktop", "0".repeat(64));
        let found = spotify.search("cerati").await.expect("search after rediscovery");
        assert!(!found.tracks.is_empty());
        assert_ne!(spotify.hashes.read().await["searchDesktop"], "0".repeat(64));
    }
}
