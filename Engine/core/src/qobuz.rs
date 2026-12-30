//! Qobuz, over the HTTP API its web client uses.
//!
//! Catalog calls go with a public app id, or with the signed-in session's own app id and token. Audio URLs need a
//! `track/getFileUrl` MD5 signature, whose secret is recovered from the web player's bundle and kept in memory.

use std::collections::{HashMap, HashSet};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use md5::{Digest, Md5};
use serde_json::{Value, json};

use crate::models::{Category, Found, Item, Kind, LibraryEntry, LyricLine, Lyrics, Profile, Section, Sheet, StreamSpec, Track};
use crate::parse::{counted, id as last_part, list, text};
use crate::{BROWSER, Error, Quality, Result};

pub(crate) const SCHEME: &str = "qobuz:";

const API: &str = "https://www.qobuz.com/api.json/0.2";
const PLAY: &str = "https://play.qobuz.com";
const PUBLIC_APP_ID: &str = "312369995";
const AUTH_AGAIN: &str = "Sign in to Qobuz again";
const NO_LYRICS: &str = "No lyrics found";
const PROBE_TRACK: &str = "19512574";
const PROBE_FORMAT: u32 = 27;
const PAGE: u32 = 500;
const MAX_PAGES: usize = 20;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub(crate) struct Session {
    pub user_id: String,
    #[serde(alias = "user_auth_token", alias = "userAuthToken")]
    pub token: String,
    #[serde(default)]
    pub app_id: String,
    #[serde(default)]
    pub secret: String,
}

impl Session {
    /// A session that can only read the public catalog.
    pub(crate) fn public() -> Self {
        Self { app_id: PUBLIC_APP_ID.into(), ..Self::default() }
    }

    /// Reads a pasted or saved JSON session.
    pub(crate) fn from_login(login: &str) -> Option<Self> {
        serde_json::from_str::<Self>(login.trim()).ok().filter(|s| !s.token.trim().is_empty())
    }
}

pub(crate) struct Qobuz {
    http: reqwest::Client,
    secrets: tokio::sync::Mutex<HashMap<String, String>>,
}

impl Qobuz {
    pub(crate) fn new(http: reqwest::Client) -> Self {
        Self { http, secrets: tokio::sync::Mutex::default() }
    }

    /// Confirms the token, fills `app_id` and `secret`, and returns who the account is.
    pub(crate) async fn verify_session(&self, session: &Session) -> Result<(Session, Profile)> {
        if session.token.trim().is_empty() {
            return Err(Error::Auth("Sign in to Qobuz".into()));
        }
        let (app_id, secret) = self.secret_for(session).await?;
        let mut resolved = session.clone();
        resolved.token = session.token.trim().to_owned();
        resolved.app_id = app_id;
        resolved.secret = secret;
        let profile = self.profile(&resolved).await?;
        if resolved.user_id.is_empty() {
            resolved.user_id = profile.id.clone();
        }
        Ok((resolved, profile))
    }

    pub(crate) async fn profile(&self, session: &Session) -> Result<Profile> {
        let mut params = Vec::new();
        if !session.user_id.is_empty() {
            params.push(("user_id", session.user_id.as_str()));
        }
        let body = self.get(session, "user/get", &params).await?;
        let id = word(&body["id"]).unwrap_or_else(|| session.user_id.clone());
        let name = text(&body["name"])
            .or_else(|| text(&body["display_name"]))
            .or_else(|| text(&body["login"]))
            .or_else(|| text(&body["firstname"]))
            .unwrap_or_else(|| id.clone());
        if id.is_empty() {
            return Err(Error::Data("Qobuz did not name the account".into()));
        }
        let avatar_url = picture(&body["avatar"]).or_else(|| picture(&body["image"]));
        Ok(Profile { id, name, avatar_url })
    }

    pub(crate) async fn search(&self, session: &Session, words: &str) -> Result<Found> {
        let words = words.trim();
        if words.is_empty() {
            return Ok(Found::default());
        }
        let params = [("query", words), ("limit", "25"), ("offset", "0")];
        let (tracks, albums, artists, playlists) = tokio::join!(
            self.get(session, "track/search", &params),
            self.get(session, "album/search", &params),
            self.get(session, "artist/search", &params),
            self.get(session, "playlist/search", &params),
        );
        let mut first_error = None;
        let mut best = Vec::new();
        let mut all = Vec::new();
        for (answer, kind, key) in [
            (tracks, None, "tracks"),
            (albums, Some(Kind::Album), "albums"),
            (artists, Some(Kind::Artist), "artists"),
            (playlists, Some(Kind::Playlist), "playlists"),
        ] {
            let rows = match answer {
                Ok(body) => items_of(&body, key).to_vec(),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                    Vec::new()
                }
            };
            match kind {
                None => all.extend(rows.iter().filter_map(track).map(track_card)),
                Some(Kind::Artist) => {
                    let mapped: Vec<Item> = rows.iter().filter_map(artist_item).collect();
                    if let Some(hit) = mapped.iter().find(|item| item.name.eq_ignore_ascii_case(words)) {
                        best.push(hit.clone());
                    }
                    all.extend(mapped);
                }
                Some(kind) => all.extend(rows.iter().filter_map(|row| card_for(kind, row))),
            }
        }
        if all.is_empty() && best.is_empty() {
            if let Some(error) = first_error {
                return Err(error);
            }
        }
        Ok(Found { queries: Vec::new(), best, items: all })
    }

    pub(crate) async fn page(&self, session: &Session, name: &str) -> Result<Vec<Section>> {
        match name {
            "home" => {
                if let Ok(body) = self.get(session, "discover/index", &[("genre_ids", "")]).await {
                    let sections = discover_sections(&body);
                    if !sections.is_empty() {
                        return Ok(sections);
                    }
                }
                self.featured_shelves(session, None).await
            }
            "new" => self.new_release_shelves(session).await,
            _ => {
                let genre = name.strip_prefix("genre:").or_else(|| name.strip_prefix("cat:"));
                if let Some(genre) = genre {
                    return self.genre_shelves(session, genre).await;
                }
                Err(Error::Data("Qobuz has no such page".into()))
            }
        }
    }

    pub(crate) async fn browse(&self, session: &Session) -> Result<Vec<Category>> {
        let body = self.get(session, "genre/list", &[]).await?;
        let genres = genres_from(&body);
        if genres.is_empty() {
            return Err(Error::Data("Qobuz sent no genres".into()));
        }
        Ok(genres)
    }

    pub(crate) async fn new_albums(&self, session: &Session) -> Result<Vec<Item>> {
        let body = match self
            .get(session, "album/getFeatured", &[("type", "new-releases"), ("limit", "50")])
            .await
        {
            Ok(body) => body,
            Err(first) => self
                .get(session, "album/getFeatured", &[("type", "new-releases-full"), ("limit", "50")])
                .await
                .map_err(|_| first)?,
        };
        let mut seen = HashSet::new();
        Ok(list(&body["albums"]["items"])
            .iter()
            .filter_map(album_item)
            .filter(|item| seen.insert(item.uri.clone()))
            .collect())
    }

    pub(crate) async fn sheet(&self, session: &Session, address: &str) -> Result<Sheet> {
        let (kind, id) = address_parts(address);
        match kind {
            "track" => {
                let song = self.one_track(session, id).await?.ok_or_else(|| Error::Data("Qobuz has no such song".into()))?;
                Ok(Sheet {
                    name: song.name.clone(),
                    owner: song.artist.clone(),
                    cover_url: song.cover_url.clone(),
                    tracks: vec![song],
                    ..Sheet::default()
                })
            }
            "album" => {
                let (first, rows) = self.paged(session, "album/get", vec![("album_id".into(), id.into())], "tracks").await?;
                if first["id"].is_null() && first["title"].is_null() {
                    return Err(Error::Data("Qobuz has no such album".into()));
                }
                Ok(album_sheet(&first, &rows))
            }
            "playlist" => {
                let (first, rows) = self
                    .paged(session, "playlist/get", vec![("playlist_id".into(), id.into()), ("extra".into(), "tracks".into())], "tracks")
                    .await?;
                if first["id"].is_null() && first["name"].is_null() {
                    return Err(Error::Data("Qobuz has no such playlist".into()));
                }
                Ok(playlist_sheet(&first, &rows))
            }
            "artist" => {
                let body = match self
                    .get(session, "artist/page", &[("artist_id", id), ("limit", "100")])
                    .await
                {
                    Ok(body) => body,
                    Err(_) => self.get(session, "artist/get", &[("artist_id", id), ("extra", "albums")]).await?,
                };
                let mut album_rows = Vec::new();
                for group in list(&body["releases"]) {
                    if group["items"].is_array() {
                        album_rows.extend(list(&group["items"]).iter().cloned());
                    } else if !group["id"].is_null() {
                        album_rows.push(group.clone());
                    }
                }
                if album_rows.is_empty() {
                    album_rows = items_of(&body, "albums").to_vec();
                }
                Ok(artist_sheet(&body, &album_rows))
            }
            "genre" | "cat" => {
                let sections = self.genre_shelves(session, id).await?;
                Ok(Sheet { name: "Genre".into(), sections, ..Sheet::default() })
            }
            "page" => Ok(Sheet { sections: self.page(session, id).await?, ..Sheet::default() }),
            _ => Err(Error::Data("Qobuz does not open this address".into())),
        }
    }

    /// Songs in the order they were asked for.
    pub(crate) async fn tracks(&self, session: &Session, uris: &[String]) -> Result<Vec<Track>> {
        let mut songs = Vec::new();
        let mut first_error = None;
        for chunk in uris.chunks(16) {
            let asked = chunk.iter().map(|uri| self.one_track(session, local_id(uri)));
            for answer in futures_util::future::join_all(asked).await {
                match answer {
                    Ok(Some(song)) => songs.push(song),
                    Ok(None) => {}
                    Err(error) => {
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                }
            }
        }
        if songs.is_empty() {
            if let Some(error) = first_error {
                return Err(error);
            }
        }
        Ok(songs)
    }

    pub(crate) async fn radio(&self, session: &Session, seed: &str) -> Result<Sheet> {
        let (kind, id) = address_parts(seed);
        let kind = if kind.is_empty() { "track" } else { kind };
        let mut title = None;
        let mut songs = Vec::new();
        match kind {
            "artist" => {
                if let Ok(body) = self.get(session, "radio/artist", &[("artist_id", id)]).await {
                    title = text(&body["title"]);
                    songs = list(&body["tracks"]["items"]).iter().filter_map(track).collect();
                }
                if songs.is_empty() {
                    let page = self.get(session, "artist/page", &[("artist_id", id), ("limit", "50")]).await?;
                    let artist = artist_name(&page["name"]).unwrap_or_else(|| text(&page["name"]).unwrap_or_default());
                    title.get_or_insert_with(|| format!("{artist} Radio"));
                    songs = artist_tracks(&page);
                }
            }
            "album" => {
                if let Ok(body) = self.get(session, "radio/album", &[("album_id", id)]).await {
                    title = text(&body["title"]);
                    songs = list(&body["tracks"]["items"]).iter().filter_map(track).collect();
                }
                if songs.is_empty() {
                    let album = self.get(session, "album/get", &[("album_id", id)]).await?;
                    title.get_or_insert_with(|| format!("{} Radio", text(&album["title"]).unwrap_or_default()));
                    songs = album_rows_tracks(&album, &album["tracks"]["items"]);
                }
            }
            _ => {
                let seed_track = self.one_track(session, id).await?.ok_or_else(|| Error::Data("Qobuz has no such seed song".into()))?;
                let full = self.get(session, "track/get", &[("track_id", id)]).await?;
                let album_id = word(&full["album"]["id"]);
                let artist_id = word(&full["performer"]["id"])
                    .or_else(|| word(&full["album"]["artist"]["id"]));
                if let Some(album_id) = &album_id {
                    if let Ok(body) = self.get(session, "radio/album", &[("album_id", album_id)]).await {
                        title = text(&body["title"]);
                        songs = list(&body["tracks"]["items"]).iter().filter_map(track).collect();
                    }
                }
                if songs.is_empty() {
                    if let Some(artist_id) = &artist_id {
                        if let Ok(body) = self.get(session, "radio/artist", &[("artist_id", artist_id)]).await {
                            title = text(&body["title"]);
                            songs = list(&body["tracks"]["items"]).iter().filter_map(track).collect();
                        }
                    }
                }
                title.get_or_insert_with(|| format!("{} Radio", seed_track.artist));
                if songs.is_empty() {
                    songs.push(seed_track);
                    if let Some(artist_id) = &artist_id {
                        if let Ok(page) = self.get(session, "artist/page", &[("artist_id", artist_id), ("limit", "50")]).await {
                            songs.extend(artist_tracks(&page));
                        }
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        let tracks: Vec<Track> = songs.into_iter().filter(|song| seen.insert(song.uri.clone())).collect();
        if tracks.is_empty() {
            return Err(Error::Data("Qobuz has no radio for this".into()));
        }
        let name = title.unwrap_or_else(|| "Qobuz Radio".into());
        let cover_url = tracks.first().and_then(|song| song.cover_url.clone());
        Ok(Sheet { name, owner: "Qobuz".into(), detail: counted(tracks.len()), cover_url, tracks, ..Sheet::default() })
    }

    pub(crate) async fn library(&self, session: &Session) -> Result<Vec<LibraryEntry>> {
        let (albums, artists, playlists) = tokio::join!(
            self.get(session, "favorite/getUserFavorites", &[("type", "albums"), ("limit", "1000"), ("offset", "0")]),
            self.get(session, "favorite/getUserFavorites", &[("type", "artists"), ("limit", "1000"), ("offset", "0")]),
            self.get(session, "playlist/getUserPlaylists", &[("limit", "500"), ("offset", "0")]),
        );
        let mut entries = Vec::new();
        for row in items_of(&albums?, "albums") {
            if let Some(item) = album_item(row) {
                entries.push(LibraryEntry { item, editable: false, added_at: added_at(row) });
            }
        }
        for row in items_of(&artists?, "artists") {
            if let Some(item) = artist_item(row) {
                entries.push(LibraryEntry { item, editable: false, added_at: added_at(row) });
            }
        }
        for row in items_of(&playlists?, "playlists") {
            if let Some(item) = playlist_item(row) {
                let owner = word(&row["owner"]["id"]).or_else(|| word(&row["user_id"]));
                let editable = match owner.as_deref() {
                    Some(owner) if !session.user_id.is_empty() => {
                        owner == session.user_id || row["is_collaborative"].as_bool().unwrap_or(false)
                    }
                    _ => true,
                };
                entries.push(LibraryEntry { item, editable, added_at: added_at(row) });
            }
        }
        Ok(entries)
    }

    pub(crate) async fn liked(&self, session: &Session) -> Result<Vec<Track>> {
        let (_, rows) = self.paged(session, "favorite/getUserFavorites", vec![("type".into(), "tracks".into())], "tracks").await?;
        let mut dated: Vec<(u64, Track)> = rows
            .iter()
            .filter_map(|row| {
                let node = if row["track"].is_object() { &row["track"] } else { row };
                track(node).map(|song| (added_at(row), song))
            })
            .collect();
        dated.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
        Ok(dated.into_iter().map(|(_, song)| song).collect())
    }

    pub(crate) async fn save(&self, session: &Session, uri: &str, on: bool) -> Result<()> {
        let (kind, id) = address_parts(uri);
        if kind == "playlist" {
            let endpoint = if on { "playlist/subscribe" } else { "playlist/unsubscribe" };
            self.post(session, endpoint, &[("playlist_id", id)]).await.map(drop)
        } else {
            let key = match kind {
                "track" => "track_ids",
                "album" => "album_ids",
                "artist" => "artist_ids",
                _ => return Err(Error::Data("Qobuz cannot keep this in a library".into())),
            };
            let endpoint = if on { "favorite/create" } else { "favorite/delete" };
            self.get(session, endpoint, &[(key, id)]).await.map(drop)
        }
    }

    pub(crate) async fn create_playlist(&self, session: &Session, name: &str, description: &str, public: bool) -> Result<String> {
        let public = if public { "true" } else { "false" };
        let made = self
            .post(
                session,
                "playlist/create",
                &[("name", name), ("description", description), ("is_public", public), ("is_collaborative", "false")],
            )
            .await?;
        let id = word(&made["id"]).ok_or_else(|| Error::Data("Qobuz did not return a playlist id".into()))?;
        Ok(format!("{SCHEME}playlist:{id}"))
    }

    pub(crate) async fn rename_playlist(&self, session: &Session, playlist: &str, name: &str, description: &str) -> Result<()> {
        self.post(session, "playlist/update", &[("playlist_id", local_id(playlist)), ("name", name), ("description", description)])
            .await
            .map(drop)
    }

    pub(crate) async fn add_to_playlist(&self, session: &Session, playlist: &str, tracks: &[String]) -> Result<()> {
        if tracks.is_empty() {
            return Ok(());
        }
        let ids = tracks.iter().map(|uri| local_id(uri)).collect::<Vec<_>>().join(",");
        self.post(
            session,
            "playlist/addTracks",
            &[("playlist_id", local_id(playlist)), ("track_ids", ids.as_str()), ("no_duplicate", "true")],
        )
        .await
        .map(drop)
    }

    /// Qobuz removes by playlist entry id (`playlist_track_id`), which is looked up on the playlist's pages.
    pub(crate) async fn remove_from_playlist(&self, session: &Session, playlist: &str, track: &str) -> Result<()> {
        let wanted = local_id(track);
        let (_, rows) = self
            .paged(session, "playlist/get", vec![("playlist_id".into(), local_id(playlist).into()), ("extra".into(), "tracks".into())], "tracks")
            .await?;
        let entries: Vec<String> = rows
            .iter()
            .filter(|row| word(&row["id"]).as_deref() == Some(wanted))
            .filter_map(|row| word(&row["playlist_track_id"]))
            .collect();
        if entries.is_empty() {
            return Err(Error::Data("That song is not on this Qobuz playlist".into()));
        }
        self.post(
            session,
            "playlist/deleteTracks",
            &[("playlist_id", local_id(playlist)), ("playlist_track_ids", entries.join(",").as_str())],
        )
        .await
        .map(drop)
    }

    pub(crate) async fn delete_playlist(&self, session: &Session, playlist: &str) -> Result<()> {
        self.post(session, "playlist/delete", &[("playlist_id", local_id(playlist))]).await.map(drop)
    }

    pub(crate) async fn lyrics(&self, track: &Track) -> Result<Lyrics> {
        let artist = track.artist.split(',').next().unwrap_or(track.artist.as_str()).trim();
        let secs = ((track.duration_ms as f64) / 1000.0).round() as u64;
        let mut params = vec![("artist_name", artist), ("track_name", track.name.as_str())];
        if !track.album.is_empty() {
            params.push(("album_name", track.album.as_str()));
        }
        let duration;
        if track.duration_ms > 0 {
            duration = secs.to_string();
            params.push(("duration", duration.as_str()));
        }
        let reply = self.http.get("https://lrclib.net/api/get").header("User-Agent", BROWSER).query(&params).send().await?;
        if reply.status().as_u16() == 404 {
            return Err(Error::Data(NO_LYRICS.into()));
        }
        let value = json_reply(reply).await?;
        lrclib_lyrics(&value).ok_or_else(|| Error::Data(NO_LYRICS.into()))
    }

    /// Opens the audio from Qobuz's CDN and returns the body, its extension, and (track, disc, year).
    pub(crate) async fn download(
        &self,
        session: &Session,
        track_id: &str,
        quality: Quality,
    ) -> Result<(reqwest::Response, &'static str, (u32, u32, u32))> {
        let id = local_id(track_id);
        let (url, format_id) = self.file_url_for(session, id, quality).await?;
        let meta = self.get(session, "track/get", &[("track_id", id)]).await.unwrap_or(Value::Null);
        let track_no = meta["track_number"].as_u64().unwrap_or(0) as u32;
        let disc_no = meta["media_number"].as_u64().unwrap_or(1) as u32;
        let year = text(&meta["album"]["release_date_original"])
            .or_else(|| text(&meta["release_date_original"]))
            .and_then(|date| date.get(..4)?.parse::<u32>().ok())
            .unwrap_or(0);
        let reply = self.http.get(&url).header("User-Agent", BROWSER).send().await?;
        if !reply.status().is_success() {
            let status = reply.status().as_u16();
            let body = reply.text().await.unwrap_or_default();
            return Err(Error::Http { status, body: clipped(&body) });
        }
        Ok((reply, ext_for(format_id), (track_no, disc_no, year)))
    }

    pub(crate) async fn stream(&self, session: &Session, track_id: &str, quality: Quality) -> Result<StreamSpec> {
        let (url, format_id) = self.file_url_for(session, local_id(track_id), quality).await?;
        Ok(StreamSpec { urls: vec![url], headers: Vec::new(), ext: ext_for(format_id).into() })
    }

    async fn one_track(&self, session: &Session, id: &str) -> Result<Option<Track>> {
        let body = self.get(session, "track/get", &[("track_id", id)]).await?;
        Ok(track(&body))
    }

    async fn get(&self, session: &Session, endpoint: &str, params: &[(&str, &str)]) -> Result<Value> {
        let app_id = session_app_id(session);
        let mut query = Vec::with_capacity(params.len() + 1);
        query.push(("app_id", app_id));
        query.extend_from_slice(params);
        let mut ask = self.http.get(format!("{API}/{endpoint}")).header("User-Agent", BROWSER).header("X-App-Id", app_id);
        if !session.token.is_empty() {
            ask = ask.header("X-User-Auth-Token", &session.token);
        }
        json_reply(ask.query(&query).send().await?).await
    }

    async fn post(&self, session: &Session, endpoint: &str, form: &[(&str, &str)]) -> Result<Value> {
        let app_id = session_app_id(session);
        let mut ask = self
            .http
            .post(format!("{API}/{endpoint}"))
            .header("User-Agent", BROWSER)
            .header("X-App-Id", app_id)
            .query(&[("app_id", app_id)]);
        if !session.token.is_empty() {
            ask = ask.header("X-User-Auth-Token", &session.token);
        }
        json_reply(ask.query(form).send().await?).await
    }

    async fn paged(&self, session: &Session, endpoint: &str, base: Vec<(String, String)>, key: &str) -> Result<(Value, Vec<Value>)> {
        let mut first = Value::Null;
        let mut rows = Vec::new();
        for page in 0..MAX_PAGES {
            let offset = (page as u32) * PAGE;
            let mut params: Vec<(&str, &str)> = base.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let limit = PAGE.to_string();
            let offset_text = offset.to_string();
            params.push(("limit", &limit));
            params.push(("offset", &offset_text));
            let body = self.get(session, endpoint, &params).await?;
            if page == 0 {
                first = body.clone();
            }
            let batch = items_of(&body, key);
            let total = body[key]["total"].as_u64().unwrap_or(0) as usize;
            let added = batch.len();
            rows.extend_from_slice(batch);
            if added == 0 || rows.len() >= total {
                break;
            }
        }
        Ok((first, rows))
    }

    async fn one_url(&self, session: &Session, track_id: &str, format_id: u32, secret: &str) -> Result<Value> {
        let ts = (crate::now_ms() / 1000).to_string();
        let fid = format_id.to_string();
        let sig = file_signature(track_id, format_id, &ts, secret);
        self.get(
            session,
            "track/getFileUrl",
            &[("request_ts", ts.as_str()), ("request_sig", sig.as_str()), ("track_id", track_id), ("format_id", fid.as_str()), ("intent", "stream")],
        )
        .await
    }

    async fn file_url_for(&self, session: &Session, track_id: &str, quality: Quality) -> Result<(String, u32)> {
        let (app_id, secret) = self.secret_for(session).await?;
        let mut auth = session.clone();
        auth.app_id = app_id;
        let mut attempts: Vec<(u32, Value)> = Vec::new();
        let mut last_error = None;
        let mut restriction = None;
        for &format_id in formats_for(quality) {
            match self.one_url(&auth, track_id, format_id, &secret).await {
                Ok(value) => {
                    if let Some(reason) = restriction_reason(&value) {
                        restriction = Some(reason);
                    }
                    attempts.push((format_id, value));
                    if let Some(found) = choose_stream(&attempts) {
                        return Ok(found);
                    }
                }
                Err(error @ Error::Auth(_)) => return Err(error),
                Err(error) => last_error = Some(error),
            }
        }
        if let Some(reason) = restriction {
            return Err(Error::Data(reason));
        }
        Err(last_error.unwrap_or_else(|| Error::Data("Qobuz gave no playable audio URL".into())))
    }

    async fn secret_for(&self, session: &Session) -> Result<(String, String)> {
        if !session.app_id.is_empty() && !session.secret.is_empty() {
            self.secrets.lock().await.insert(session.app_id.clone(), session.secret.clone());
            return Ok((session.app_id.clone(), session.secret.clone()));
        }
        if !session.app_id.is_empty() {
            if let Some(secret) = self.secrets.lock().await.get(&session.app_id).cloned() {
                return Ok((session.app_id.clone(), secret));
            }
        }
        let creds = self.bundle_credentials().await?;
        if creds.secrets.is_empty() {
            return Err(Error::Data("Qobuz's web bundle did not yield a signing secret".into()));
        }
        let mut app_ids = Vec::new();
        if !session.app_id.is_empty() {
            app_ids.push(session.app_id.clone());
        }
        for id in creds.app_ids {
            if !app_ids.contains(&id) {
                app_ids.push(id);
            }
        }
        let mut saw_owner = false;
        let mut unreachable = None;
        for app_id in &app_ids {
            if !session.token.is_empty() {
                match self.probe_app(app_id, session).await {
                    Ok(AppProbe::OwnsToken) => saw_owner = true,
                    Ok(_) => continue,
                    Err(error) => {
                        unreachable = Some(error);
                        continue;
                    }
                }
            } else {
                saw_owner = true;
            }
            let mut candidates = Vec::new();
            if let Some(cached) = self.secrets.lock().await.get(app_id).cloned() {
                candidates.push(cached);
            }
            for secret in &creds.secrets {
                if !candidates.contains(secret) {
                    candidates.push(secret.clone());
                }
            }
            for secret in candidates {
                match self.probe_secret(app_id, &secret).await {
                    SecretProbe::Signs => {
                        self.secrets.lock().await.insert(app_id.clone(), secret.clone());
                        return Ok((app_id.clone(), secret));
                    }
                    SecretProbe::ClockSkew => {
                        return Err(Error::Data("Qobuz rejected the signature timestamp; check this device's clock".into()));
                    }
                    SecretProbe::BadSignature | SecretProbe::Unreachable => {}
                }
            }
        }
        if let Some(error) = unreachable.filter(|_| !saw_owner) {
            return Err(error);
        }
        Err(if session.token.is_empty() || saw_owner {
            Error::Data("No Qobuz signing secret matched this app".into())
        } else {
            Error::Auth("Qobuz did not accept this login".into())
        })
    }

    async fn bundle_credentials(&self) -> Result<BundleCreds> {
        let login = self.http.get(format!("{PLAY}/login")).header("User-Agent", BROWSER).send().await?;
        let html = reply_text(login).await?;
        let marker = "src=\"/resources/";
        let start = html.find(marker).ok_or_else(|| Error::Data("Qobuz's login page did not link a bundle".into()))?;
        let tail = &html[start + 5..];
        let end = tail.find(".js\"").ok_or_else(|| Error::Data("Qobuz's bundle link was incomplete".into()))?;
        let path = &tail[..end + 3];
        let bundle_url = format!("{PLAY}{path}");
        let reply = self.http.get(&bundle_url).header("User-Agent", BROWSER).send().await?;
        let script = reply_text(reply).await?;
        Ok(parse_bundle(&script))
    }

    async fn probe_app(&self, app_id: &str, session: &Session) -> Result<AppProbe> {
        let mut ask = self
            .http
            .get(format!("{API}/user/get"))
            .header("User-Agent", BROWSER)
            .header("X-App-Id", app_id)
            .header("X-User-Auth-Token", &session.token)
            .query(&[("app_id", app_id)]);
        if !session.user_id.is_empty() {
            ask = ask.query(&[("user_id", session.user_id.as_str())]);
        }
        let reply = ask.send().await?;
        Ok(match reply.status().as_u16() {
            200..=299 => AppProbe::OwnsToken,
            400 => AppProbe::DeadAppId,
            _ => AppProbe::NotForToken,
        })
    }

    async fn probe_secret(&self, app_id: &str, secret: &str) -> SecretProbe {
        let ts = (crate::now_ms() / 1000).to_string();
        let fid = PROBE_FORMAT.to_string();
        let sig = file_signature(PROBE_TRACK, PROBE_FORMAT, &ts, secret);
        let reply = self
            .http
            .get(format!("{API}/track/getFileUrl"))
            .header("User-Agent", BROWSER)
            .header("X-App-Id", app_id)
            .query(&[
                ("request_ts", ts.as_str()),
                ("request_sig", sig.as_str()),
                ("track_id", PROBE_TRACK),
                ("format_id", fid.as_str()),
                ("intent", "stream"),
                ("app_id", app_id),
            ])
            .send()
            .await;
        let reply = match reply {
            Ok(reply) => reply,
            Err(_) => return SecretProbe::Unreachable,
        };
        let status = reply.status().as_u16();
        if status == 401 {
            return SecretProbe::Signs;
        }
        let body = reply.text().await.unwrap_or_default();
        if body.contains("request_ts") {
            SecretProbe::ClockSkew
        } else if status == 400 {
            SecretProbe::BadSignature
        } else {
            SecretProbe::Signs
        }
    }

    async fn featured_shelves(&self, session: &Session, genre: Option<&str>) -> Result<Vec<Section>> {
        let limit = "50";
        let mut shelves = Vec::new();
        let mut first_error = None;
        for (title, kind) in [("New Releases", "new-releases"), ("Editor Picks", "editor-picks"), ("Press Awards", "press-awards")] {
            let mut params = vec![("type", kind), ("limit", limit)];
            if let Some(genre) = genre {
                params.push(("genre_ids", genre));
            }
            match self.get(session, "album/getFeatured", &params).await {
                Ok(body) => {
                    let items: Vec<Item> = items_of(&body, "albums").iter().filter_map(album_item).collect();
                    if !items.is_empty() {
                        shelves.push(Section { title: title.into(), items });
                    }
                }
                Err(error) => if first_error.is_none() { first_error = Some(error) },
            }
        }
        let mut playlist_params = vec![("type", "editor-picks"), ("limit", limit)];
        if let Some(genre) = genre {
            playlist_params.push(("genre_ids", genre));
        }
        match self.get(session, "playlist/getFeatured", &playlist_params).await {
            Ok(body) => {
                let items: Vec<Item> = items_of(&body, "playlists").iter().filter_map(playlist_item).collect();
                if !items.is_empty() {
                    shelves.push(Section { title: "Playlists".into(), items });
                }
            }
            Err(error) => if first_error.is_none() { first_error = Some(error) },
        }
        if shelves.is_empty() {
            if let Some(error) = first_error {
                return Err(error);
            }
        }
        Ok(shelves)
    }

    async fn new_release_shelves(&self, session: &Session) -> Result<Vec<Section>> {
        let mut shelves = Vec::new();
        let mut first_error = None;
        for (title, kind) in [("New Releases", "new-releases"), ("Recent Releases", "recent-releases"), ("Editor Picks", "editor-picks")] {
            match self.get(session, "album/getFeatured", &[("type", kind), ("limit", "50")]).await {
                Ok(body) => {
                    let items: Vec<Item> = items_of(&body, "albums").iter().filter_map(album_item).collect();
                    if !items.is_empty() {
                        shelves.push(Section { title: title.into(), items });
                    }
                }
                Err(error) => if first_error.is_none() { first_error = Some(error) },
            }
        }
        if shelves.is_empty() {
            if let Some(error) = first_error {
                return Err(error);
            }
        }
        Ok(shelves)
    }

    async fn genre_shelves(&self, session: &Session, genre: &str) -> Result<Vec<Section>> {
        self.featured_shelves(session, Some(genre)).await
    }
}

enum AppProbe {
    OwnsToken,
    DeadAppId,
    NotForToken,
}

enum SecretProbe {
    Signs,
    BadSignature,
    ClockSkew,
    Unreachable,
}

#[derive(Debug, Default, PartialEq)]
struct BundleCreds {
    app_ids: Vec<String>,
    secrets: Vec<String>,
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn file_signature(track_id: &str, format_id: u32, ts: &str, secret: &str) -> String {
    let payload = format!("trackgetFileUrlformat_id{format_id}intentstreamtrack_id{track_id}{ts}{secret}");
    hex_lower(&Md5::digest(payload.as_bytes()))
}

fn formats_for(quality: Quality) -> &'static [u32] {
    match quality {
        Quality::Lossless => &[27, 7, 6, 5],
        Quality::High => &[6, 5],
        Quality::Standard => &[5],
    }
}

fn ext_for(format_id: u32) -> &'static str {
    if format_id == 5 { "mp3" } else { "flac" }
}

fn stream_url(answer: &Value) -> Option<&str> {
    answer["url"].as_str().filter(|url| !url.is_empty())
}

fn choose_stream(attempts: &[(u32, Value)]) -> Option<(String, u32)> {
    attempts.iter().find_map(|(format_id, answer)| stream_url(answer).map(|url| (url.to_owned(), *format_id)))
}

fn restriction_reason(answer: &Value) -> Option<String> {
    let first = list(&answer["restrictions"]).first()?;
    if let Some(code) = text(&first["code"]) {
        let mut words = String::new();
        for (i, ch) in code.chars().enumerate() {
            if i > 0 && ch.is_ascii_uppercase() {
                words.push(' ');
            }
            words.extend(ch.to_lowercase());
        }
        Some(format!("Qobuz restricted this format: {words}"))
    } else {
        text(&first["message"]).map(|message| format!("Qobuz: {message}"))
    }
}

async fn json_reply(reply: reqwest::Response) -> Result<Value> {
    let status = reply.status().as_u16();
    if status == 401 {
        return Err(Error::Auth(AUTH_AGAIN.into()));
    }
    if !(200..300).contains(&status) {
        let body = reply.text().await.unwrap_or_default();
        return Err(Error::Http { status, body: clipped(&body) });
    }
    let bytes = reply.bytes().await?;
    Ok(serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn reply_text(reply: reqwest::Response) -> Result<String> {
    let status = reply.status().as_u16();
    if !(200..300).contains(&status) {
        let body = reply.text().await.unwrap_or_default();
        return Err(Error::Http { status, body: clipped(&body) });
    }
    Ok(reply.text().await?)
}

fn clipped(body: &str) -> String {
    body.chars().take(300).collect()
}

fn session_app_id(session: &Session) -> &str {
    if session.app_id.is_empty() { PUBLIC_APP_ID } else { &session.app_id }
}

fn local_id(uri: &str) -> &str {
    last_part(uri.trim().trim_end_matches('/'))
}

fn address_parts(address: &str) -> (&str, &str) {
    let rest = address
        .strip_prefix(SCHEME)
        .or_else(|| address.find(".com/").map(|at| &address[at + 5..]))
        .unwrap_or(address);
    let sep = if rest.contains(':') { ':' } else { '/' };
    let (kind, tail) = rest.split_once(sep).unwrap_or(("", rest));
    let id = tail.rsplit([':', '/']).next().unwrap_or(tail);
    (kind, id)
}

fn word(value: &Value) -> Option<String> {
    text(value).or_else(|| value.as_u64().map(|n| n.to_string())).or_else(|| value.as_i64().map(|n| n.to_string()))
}

fn picture(node: &Value) -> Option<String> {
    text(node).or_else(|| text(&node["large"])).or_else(|| text(&node["small"])).or_else(|| text(&node["thumbnail"]))
}

fn playlist_cover(node: &Value) -> Option<String> {
    picture(&node["image"])
        .or_else(|| list(&node["images300"]).first().and_then(text))
        .or_else(|| list(&node["image_rectangle"]).first().and_then(text))
        .or_else(|| list(&node["images"]).first().and_then(text))
}

fn items_of<'a>(body: &'a Value, key: &str) -> &'a [Value] {
    list(&body[key]["items"])
}

fn added_at(row: &Value) -> u64 {
    let secs = row["date_added"].as_u64().or_else(|| row["created_at"].as_u64()).unwrap_or(0);
    if secs > 10_000_000_000 { secs } else { secs.saturating_mul(1000) }
}

fn track(data: &Value) -> Option<Track> {
    let id = word(&data["id"])?;
    let name = text(&data["title"]).or_else(|| text(&data["name"]))?;
    let artist = text(&data["performer"]["name"])
        .or_else(|| text(&data["artist"]["name"]))
        .or_else(|| text(&data["album"]["artist"]["name"]))
        .unwrap_or_default();
    let artist_id = word(&data["performer"]["id"])
        .or_else(|| word(&data["artist"]["id"]))
        .or_else(|| word(&data["album"]["artist"]["id"]));
    let album_id = word(&data["album"]["id"]);
    let seconds = data["duration"].as_u64().or_else(|| data["duration"].as_f64().map(|n| n.max(0.0) as u64)).unwrap_or(0);
    let playable = data["streamable"].as_bool().or_else(|| data["hire_streamable"].as_bool()).unwrap_or(true);
    let cover_url = picture(&data["album"]["image"]).or_else(|| picture(&data["image"]));
    Some(Track {
        uri: format!("{SCHEME}track:{id}"),
        id,
        name,
        artist,
        album: text(&data["album"]["title"]).unwrap_or_default(),
        cover_url,
        duration_ms: seconds.saturating_mul(1000),
        playable,
        album_uri: album_id.map(|id| format!("{SCHEME}album:{id}")),
        artist_uri: artist_id.map(|id| format!("{SCHEME}artist:{id}")),
        played_at: 0,
        explicit: data["parental_warning"].as_bool().unwrap_or(false),
    })
}

fn track_card(track: Track) -> Item {
    Item {
        uri: track.uri.clone(),
        name: track.name.clone(),
        subtitle: track.artist.clone(),
        cover_url: track.cover_url.clone(),
        kind: Kind::Track,
        explicit: track.explicit,
        track: Some(track),
    }
}

fn album_item(data: &Value) -> Option<Item> {
    let id = word(&data["id"])?;
    let name = text(&data["title"]).or_else(|| text(&data["name"]))?;
    let subtitle = text(&data["artist"]["name"]).or_else(|| list(&data["artists"]).first().and_then(|a| text(&a["name"]))).unwrap_or_default();
    Some(Item {
        uri: format!("{SCHEME}album:{id}"),
        name,
        subtitle,
        cover_url: picture(&data["image"]),
        kind: Kind::Album,
        track: None,
        explicit: data["parental_warning"].as_bool().unwrap_or(false),
    })
}

fn artist_name(value: &Value) -> Option<String> {
    text(value).or_else(|| text(&value["display"]))
}

fn artist_item(data: &Value) -> Option<Item> {
    Some(Item {
        uri: format!("{SCHEME}artist:{}", word(&data["id"])?),
        name: artist_name(&data["name"])?,
        subtitle: String::new(),
        cover_url: picture(&data["image"]).or_else(|| picture(&data["picture"])),
        kind: Kind::Artist,
        track: None,
        explicit: false,
    })
}

fn playlist_item(data: &Value) -> Option<Item> {
    Some(Item {
        uri: format!("{SCHEME}playlist:{}", word(&data["id"])?),
        name: text(&data["name"]).or_else(|| text(&data["title"]))?,
        subtitle: text(&data["owner"]["name"]).or_else(|| text(&data["owner"])).or_else(|| text(&data["user"]["login"])).unwrap_or_default(),
        cover_url: playlist_cover(data),
        kind: Kind::Playlist,
        track: None,
        explicit: false,
    })
}

fn card_for(kind: Kind, data: &Value) -> Option<Item> {
    match kind {
        Kind::Track => track(data).map(track_card),
        Kind::Album => album_item(data),
        Kind::Artist => artist_item(data),
        Kind::Playlist => playlist_item(data),
    }
}

fn album_rows_tracks(album: &Value, rows: &Value) -> Vec<Track> {
    list(rows)
        .iter()
        .map(|row| {
            let mut merged = row.clone();
            if let Some(map) = merged.as_object_mut() {
                if map.get("album").is_none_or(Value::is_null) {
                    map.insert(
                        "album".into(),
                        json!({ "id": album["id"], "title": album["title"], "image": album["image"], "artist": album["artist"] }),
                    );
                }
            }
            track(&merged)
        })
        .filter_map(|song| song)
        .collect()
}

fn album_sheet(body: &Value, rows: &[Value]) -> Sheet {
    let tracks = album_rows_tracks(body, &Value::Array(rows.to_vec()));
    let year = text(&body["release_date_original"]).and_then(|date| date.get(..4).map(str::to_owned)).unwrap_or_default();
    let cover_url = picture(&body["image"]).or_else(|| tracks.first().and_then(|song| song.cover_url.clone()));
    Sheet {
        name: text(&body["title"]).unwrap_or_default(),
        owner: text(&body["artist"]["name"]).unwrap_or_default(),
        detail: if year.is_empty() { counted(tracks.len()) } else { year },
        description: text(&body["description"]),
        cover_url,
        tracks,
        sections: Vec::new(),
    }
}

fn playlist_sheet(body: &Value, rows: &[Value]) -> Sheet {
    let tracks: Vec<Track> = rows.iter().filter_map(track).collect();
    let cover_url = playlist_cover(body).or_else(|| tracks.first().and_then(|song| song.cover_url.clone()));
    Sheet {
        name: text(&body["name"]).or_else(|| text(&body["title"])).unwrap_or_default(),
        owner: text(&body["owner"]["name"]).or_else(|| text(&body["user"]["login"])).unwrap_or_default(),
        detail: counted(tracks.len()),
        description: text(&body["description"]),
        cover_url,
        tracks,
        sections: Vec::new(),
    }
}

fn artist_tracks(body: &Value) -> Vec<Track> {
    let block = &body["top_tracks"];
    if block["items"].is_array() { list(&block["items"]) } else { list(block) }.iter().filter_map(track).collect()
}

fn artist_sheet(body: &Value, album_rows: &[Value]) -> Sheet {
    let mut seen = HashSet::new();
    let albums: Vec<Item> = album_rows.iter().filter_map(album_item).filter(|item| seen.insert(item.uri.clone())).collect();
    let mut sections = Vec::new();
    if !albums.is_empty() {
        sections.push(Section { title: "Albums".into(), items: albums });
    }
    let name = artist_name(&body["name"]).unwrap_or_default();
    let cover_url = picture(&body["image"]).or_else(|| picture(&body["picture"]));
    Sheet { name, owner: String::new(), detail: String::new(), description: text(&body["biography"]).or_else(|| text(&body["description"])), cover_url, tracks: artist_tracks(body), sections }
}

fn discover_sections(body: &Value) -> Vec<Section> {
    const KEYS: [(&str, &str, Kind); 8] = [
        ("new_releases", "New Releases", Kind::Album),
        ("recent_releases", "Recent Releases", Kind::Album),
        ("album_of_the_week", "Album of the Week", Kind::Album),
        ("qobuzissims", "Qobuzissims", Kind::Album),
        ("ideal_discography", "Ideal Discography", Kind::Album),
        ("most_streamed", "Most Streamed", Kind::Album),
        ("press_awards", "Press Awards", Kind::Album),
        ("playlists", "Playlists", Kind::Playlist),
    ];
    KEYS
        .iter()
        .filter_map(|(key, title, kind)| {
            let items: Vec<Item> = list(&body["containers"][*key]["data"]["items"]).iter().filter_map(|row| card_for(*kind, row)).collect();
            (!items.is_empty()).then(|| Section { title: (*title).to_owned(), items })
        })
        .collect()
}

fn genres_from(body: &Value) -> Vec<Category> {
    items_of(body, "genres")
        .iter()
        .filter_map(|row| {
            let id = word(&row["id"])?;
            Some(Category { uri: format!("{SCHEME}genre:{id}"), name: text(&row["name"])?, cover_url: picture(&row["image"]), color: 0 })
        })
        .collect()
}

fn lrclib_lyrics(body: &Value) -> Option<Lyrics> {
    if let Some(synced) = text(&body["syncedLyrics"]).filter(|s| !s.trim().is_empty()) {
        let lines = parse_lrc(&synced);
        if !lines.is_empty() {
            return Some(Lyrics { synced: true, lines });
        }
    }
    let plain = text(&body["plainLyrics"]).filter(|s| !s.trim().is_empty())?;
    let lines: Vec<LyricLine> = plain
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|words| LyricLine { start_ms: 0, end_ms: 0, words: words.to_owned() })
        .collect();
    (!lines.is_empty()).then_some(Lyrics { synced: false, lines })
}

fn stamp_ms(tag: &str) -> Option<u64> {
    let (minutes, seconds) = tag.split_once(':')?;
    if minutes.is_empty() || !minutes.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = minutes.parse().ok()?;
    let (whole, frac) = seconds.split_once('.').map_or((seconds, ""), |pair| pair);
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let millis: u64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        _ => frac[..3].parse::<u64>().ok()?,
    };
    Some(minutes * 60_000 + whole * 1_000 + millis)
}

fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim_start();
        let mut stamps = Vec::new();
        while let Some(tail) = rest.strip_prefix('[') {
            let Some(close) = tail.find(']') else { break };
            if let Some(ms) = stamp_ms(&tail[..close]) {
                stamps.push(ms);
            }
            rest = tail[close + 1..].trim_start();
        }
        if stamps.is_empty() || rest.is_empty() {
            continue;
        }
        for start_ms in stamps {
            lines.push(LyricLine { start_ms, end_ms: start_ms, words: rest.to_owned() });
        }
    }
    lines.sort_by_key(|line| line.start_ms);
    for i in 0..lines.len() {
        if let Some(next) = lines.get(i + 1) {
            lines[i].end_ms = next.start_ms.max(lines[i].start_ms);
        }
    }
    lines
}

fn parse_bundle(bundle: &str) -> BundleCreds {
    let mut app_ids = Vec::new();
    let production_marker = "production:{api:{appId:\"";
    if let Some(at) = bundle.find(production_marker) {
        let start = at + production_marker.len();
        let digits: String = bundle[start..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() == 9 {
            app_ids.push(digits);
        }
    }
    let app_marker = "appId:\"";
    let mut cursor = 0;
    while let Some(at) = bundle[cursor..].find(app_marker) {
        let start = cursor + at + app_marker.len();
        let Some(len) = bundle[start..].find('"') else { break };
        let value = &bundle[start..start + len];
        if value.len() == 9 && value.bytes().all(|b| b.is_ascii_digit()) && !app_ids.contains(&value.to_owned()) {
            app_ids.push(value.to_owned());
        }
        cursor = start + len + 1;
    }

    let mut buckets: Vec<(String, Vec<String>)> = Vec::new();
    let mut order: Vec<String> = Vec::new();
    let seed_marker = ".initialSeed(\"";
    let tz_marker = ",window.utimezone.";
    cursor = 0;
    while let Some(at) = bundle[cursor..].find(seed_marker) {
        let start = cursor + at + seed_marker.len();
        let Some(len) = bundle[start..].find('"') else { break };
        let seed = &bundle[start..start + len];
        let after_quote = start + len + 1;
        let valid_seed = !seed.is_empty() && seed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'=');
        if valid_seed {
            if let Some(tz_tail) = bundle.get(after_quote..).and_then(|s| s.strip_prefix(tz_marker)) {
                let tz: String = tz_tail.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_lowercase();
                if !tz.is_empty() {
                    if !order.contains(&tz) {
                        order.push(tz.clone());
                    }
                    match buckets.iter_mut().find(|(key, _)| *key == tz) {
                        Some((_, parts)) => parts.push(seed.to_owned()),
                        None => buckets.push((tz, vec![seed.to_owned()])),
                    }
                }
            }
        }
        cursor = after_quote;
    }
    let mut secrets = Vec::new();
    if order.len() < 2 {
        return BundleCreds { app_ids, secrets };
    }
    order.swap(0, 1);

    let name_marker = "name:\"";
    cursor = 0;
    while let Some(at) = bundle[cursor..].find(name_marker) {
        let start = cursor + at + name_marker.len();
        let Some(len) = bundle[start..].find('"') else { break };
        let label = &bundle[start..start + len];
        let after_name = start + len + 1;
        let after_object = bundle[after_name..].find('}').map_or(bundle.len(), |end| after_name + end);
        if let Some((_, zone)) = label.split_once('/') {
            let zone_key = zone.to_ascii_lowercase();
            if order.contains(&zone_key) {
                let window = &bundle[after_name..after_object];
                if let (Some(info), Some(extras)) = (field_between(window, "info:\""), field_between(window, "extras:\"")) {
                    if let Some((_, parts)) = buckets.iter_mut().find(|(key, _)| *key == zone_key) {
                        parts.push(info);
                        parts.push(extras);
                    }
                }
            }
        }
        cursor = after_object.max(after_name + 1).min(bundle.len());
    }

    for zone in &order {
        let Some((_, parts)) = buckets.iter().find(|(key, _)| key == zone) else { continue };
        let joined = parts.concat();
        if joined.len() < 44 {
            continue;
        }
        let encoded = &joined[..joined.len() - 44];
        let decoded = STANDARD.decode(encoded).ok().or_else(|| {
            let padding = (4 - encoded.len() % 4) % 4;
            STANDARD.decode(format!("{encoded}{}", "=".repeat(padding))).ok()
        });
        if let Some(secret) = decoded.and_then(|bytes| String::from_utf8(bytes).ok()).filter(|s| !s.is_empty()) {
            if !secrets.contains(&secret) {
                secrets.push(secret);
            }
        }
    }

    let secret_marker = "appSecret:\"";
    cursor = 0;
    while let Some(at) = bundle[cursor..].find(secret_marker) {
        let start = cursor + at + secret_marker.len();
        let Some(len) = bundle[start..].find('"') else { break };
        let candidate = &bundle[start..start + len];
        if candidate.len() >= 16 && candidate.bytes().all(|b| b.is_ascii_hexdigit()) && !secrets.contains(&candidate.to_owned()) {
            secrets.push(candidate.to_owned());
        }
        cursor = start + len + 1;
    }

    BundleCreds { app_ids, secrets }
}

fn field_between(text: &str, marker: &str) -> Option<String> {
    let start = text.find(marker)? + marker.len();
    let end = text.get(start..)?.find('"')? + start;
    Some(text[start..end].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_matches_known_md5_hex() {
        assert_eq!(file_signature("19512574", 27, "1700000000", "sekrit"), "99756394e24e54f09b4da44db05188bf");
        assert_eq!(file_signature("42", 5, "1700000123", "abc"), "9a97539621a6b57ee08fe72ef9b8492f");
    }

    #[test]
    fn session_aliases_and_public_session() {
        let public = Session::public();
        assert_eq!(public.app_id, "312369995");
        assert!(public.token.is_empty() && public.secret.is_empty() && public.user_id.is_empty());
        for field in ["token", "user_auth_token", "userAuthToken"] {
            let json = format!(r#"{{"user_id":"77","{field}":"tok","app_id":"123"}}"#);
            let session = Session::from_login(&json).unwrap();
            assert_eq!((session.user_id.as_str(), session.token.as_str(), session.app_id.as_str(), session.secret.as_str()), ("77", "tok", "123", ""));
            assert_eq!(Session::from_login(&serde_json::to_string(&session).unwrap()).unwrap(), session);
        }
        assert!(Session::from_login("not json").is_none());
        assert!(Session::from_login(r#"{"user_id":"1","token":""}"#).is_none());
    }

    #[test]
    fn ladder_and_choose_pick_first_usable_url() {
        assert_eq!(formats_for(Quality::Lossless), [27, 7, 6, 5]);
        assert_eq!(formats_for(Quality::High), [6, 5]);
        assert_eq!(formats_for(Quality::Standard), [5]);
        let attempts = vec![
            (27, json!({ "url": "", "restrictions": [{ "code": "RestrictedByGeography" }] })),
            (7, json!({ "url": "https://cdn.example/7.flac" })),
            (6, json!({ "url": "https://cdn.example/6.flac" })),
        ];
        assert_eq!(choose_stream(&attempts), Some(("https://cdn.example/7.flac".into(), 7)));
        assert_eq!(ext_for(7), "flac");
        assert_eq!(ext_for(5), "mp3");
        assert_eq!(restriction_reason(&attempts[0].1).as_deref(), Some("Qobuz restricted this format: restricted by geography"));
        assert_eq!(choose_stream(&attempts[..1]), None);
    }

    fn bucket_segments(secret_bytes: &[u8], padded: bool) -> (String, String, String) {
        let mut encoded = STANDARD.encode(secret_bytes);
        if !padded {
            while encoded.ends_with('=') {
                encoded.pop();
            }
        }
        let filler = "Z".repeat(44);
        let whole = format!("{encoded}{filler}");
        let a = whole.len() / 3;
        let b = whole.len() * 2 / 3;
        (whole[..a].to_owned(), whole[a..b].to_owned(), whole[b..].to_owned())
    }

    #[test]
    fn bundle_parser_recovers_swapped_buckets_and_strips_44_char_tail() {
        let secret_berlin = b"berlin-secret-01234567890123456";
        assert_eq!(secret_berlin.len(), 31);
        let secret_london = "0123456789abcdef0123456789abcdef";
        let (s1, i1, e1) = bucket_segments(secret_berlin, false);
        let (s2, i2, e2) = bucket_segments(secret_london.as_bytes(), true);
        let bundle = format!(
            r#"x.initialSeed("{s1}",window.utimezone.berlin)
               y.initialSeed("{s2}",window.utimezone.london)
               z.initialSeed("ignored",window.other.london)
               production:{{api:{{appId:"950096963",x:1}}}} appId:"814460817" appId:"12345" appId:"814460817"
               name:"Europe/Berlin",info:"{i1}",extras:"{e1}"}}name:"Europe/London",info:"{i2}",extras:"{e2}"}}
               name:"Other/Paris",info:"AAAA",extras:"BBBB"}} appSecret:"abcdef0123456789abcdef0123456789""#
        );
        let creds = parse_bundle(&bundle);
        assert_eq!(creds.app_ids, ["950096963", "814460817"]);
        assert_eq!(
            creds.secrets[..2],
            [secret_london.to_owned(), String::from_utf8(secret_berlin.to_vec()).unwrap()]
        );
        assert!(creds.secrets.contains(&"abcdef0123456789abcdef0123456789".to_owned()));
        assert!(parse_bundle("var x = 1;").secrets.is_empty());
    }

    #[test]
    fn json_shapes_map_to_tracks_cards_and_sheets() {
        let row = json!({
            "id": 12345, "title": "Song", "duration": 201, "streamable": true, "parental_warning": true,
            "performer": { "id": "99", "name": "Singer" }, "album": {
                "id": "abc-album", "title": "Record", "artist": { "name": "Album Artist" },
                "image": { "small": "https://img/s.jpg", "large": "https://img/l.jpg" }
            }
        });
        let song = track(&row).unwrap();
        assert_eq!((song.id.as_str(), song.uri.as_str(), song.name.as_str(), song.artist.as_str()), ("12345", "qobuz:track:12345", "Song", "Singer"));
        assert_eq!((song.album_uri.as_deref(), song.artist_uri.as_deref()), (Some("qobuz:album:abc-album"), Some("qobuz:artist:99")));
        assert_eq!((song.duration_ms, song.playable, song.explicit), (201_000, true, true));
        assert_eq!(song.cover_url.as_deref(), Some("https://img/l.jpg"));

        let album = json!({
            "id": "abc-album", "title": "Record", "release_date_original": "2024-03-01",
            "artist": { "id": 5, "name": "Album Artist" }, "image": "https://img/cover.jpg",
            "tracks": { "total": 2, "items": [
                { "id": "t1", "title": "One", "duration": 100 },
                { "id": "t2", "title": "Two", "duration": 120, "streamable": false }
            ] }
        });
        assert_eq!(album_item(&album).unwrap().uri, "qobuz:album:abc-album");
        let sheet = album_sheet(&album, list(&album["tracks"]["items"]));
        assert_eq!((sheet.name.as_str(), sheet.owner.as_str(), sheet.detail.as_str()), ("Record", "Album Artist", "2024"));
        assert_eq!((sheet.tracks.len(), sheet.tracks[0].album.as_str(), sheet.tracks[1].playable), (2, "Record", false));

        let playlist = json!({ "id": 77, "name": "Mix", "description": "d", "owner": { "name": "Owner" }, "images300": ["https://img/p.jpg"],
            "tracks": { "items": [ { "id": "x", "title": "P", "album": { "title": "A", "image": "https://img/a.jpg" } } ] } });
        let ps = playlist_sheet(&playlist, list(&playlist["tracks"]["items"]));
        assert_eq!((ps.name.as_str(), ps.owner.as_str(), ps.cover_url.as_deref()), ("Mix", "Owner", Some("https://img/p.jpg")));
        assert_eq!(playlist_item(&playlist).unwrap().uri, "qobuz:playlist:77");

        let artist = json!({ "id": 5, "name": { "display": "Named" }, "image": { "large": "https://img/art.jpg" } });
        assert_eq!((artist_item(&artist).unwrap().name.as_str()), "Named");
        let artist_body = json!({ "name": "Band", "top_tracks": { "items": [ { "id": 9, "title": "Hit" } ] } });
        let asheet = artist_sheet(&artist_body, &[album.clone(), album]);
        assert_eq!((asheet.tracks.len(), asheet.sections.len(), asheet.sections[0].items.len()), (1, 1, 1));
    }

    #[test]
    fn lrc_parsing_and_lrclib_selection() {
        let lrc = "[ar:Somebody]\n[offset:+200]\n[01:02.5] later\n[00:02] plain stamp [not a tag]\n[00:01.25][00:00.750] chorus\n[10:00.1234]end";
        let lines = parse_lrc(lrc);
        assert_eq!(lines.iter().map(|l| l.start_ms).collect::<Vec<_>>(), [750, 1250, 2000, 62500, 600123]);
        assert_eq!((lines[0].words.as_str(), lines[1].words.as_str()), ("chorus", "chorus"));
        assert_eq!((lines[0].end_ms, lines[1].end_ms, lines[2].end_ms), (1250, 2000, 62500));
        assert_eq!(lines.last().unwrap().words, "end");

        let synced = lrclib_lyrics(&json!({ "syncedLyrics": "[00:01.00] Hi\n[00:03.00] There", "plainLyrics": "ignored" })).unwrap();
        assert!(synced.synced && synced.lines.len() == 2 && synced.lines[0].end_ms == 3000);
        let plain = lrclib_lyrics(&json!({ "plainLyrics": "  First\r\n\r\nSecond  " })).unwrap();
        assert!(!plain.synced && plain.lines.len() == 2 && plain.lines[1].words == "Second");
        assert!(lrclib_lyrics(&json!({})).is_none());
    }

    #[test]
    fn addresses_and_genres() {
        assert_eq!(address_parts("qobuz:track:123"), ("track", "123"));
        assert_eq!(address_parts("123"), ("", "123"));
        assert_eq!(address_parts("https://play.qobuz.com/album/abc"), ("album", "abc"));
        assert_eq!(local_id("qobuz:track:55"), "55");
        let cats = genres_from(&json!({ "genres": { "items": [{ "id": 3, "name": "Jazz" }] } }));
        assert_eq!((cats.len(), cats[0].uri.as_str(), cats[0].name.as_str()), (1, "qobuz:genre:3", "Jazz"));
        let _ = Qobuz::new(reqwest::Client::builder().timeout(std::time::Duration::from_secs(1)).build().unwrap());
    }
}
