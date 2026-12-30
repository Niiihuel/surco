//! Adapters that give Tidal and Qobuz the same method shape as Deezer, Spotify and Apple Music,
//! keeping each session's JSON (tokens or app credentials) in `Account.login`.

use std::collections::HashSet;

use crate::models::{Category, Found, Item, LibraryEntry, Lyrics, Profile, Section, Sheet, StreamSpec, Track};
use crate::{Engine, Error, Result, Service, qobuz, tidal};

pub(crate) struct TidalApi<'a> {
    engine: &'a Engine,
}

pub(crate) struct QobuzApi<'a> {
    engine: &'a Engine,
}

impl Engine {
    pub(crate) fn tidal_api(&self) -> TidalApi<'_> {
        TidalApi { engine: self }
    }

    pub(crate) fn qobuz_api(&self) -> QobuzApi<'_> {
        QobuzApi { engine: self }
    }

    /// The URL an embedded web view should open for an interactive service login.
    /// For Tidal it mints a PKCE pair and keeps the verifier for the redirect callback.
    pub fn web_login_url(&self) -> String {
        match self.service() {
            Service::Tidal => {
                let (url, verifier) = tidal::Tidal::pkce_authorize_url();
                *self.tidal_verifier.lock().unwrap_or_else(|e| e.into_inner()) = Some(verifier);
                url
            }
            Service::Qobuz => "https://play.qobuz.com/login".into(),
            Service::AppleMusic => "https://music.apple.com/browse".into(),
            Service::Deezer | Service::Spotify => String::new(),
        }
    }

    pub(crate) fn tidal_session(&self) -> Result<tidal::Session> {
        let login = self.account(Service::Tidal, |account| account.login.clone());
        tidal::Session::from_login(&login).filter(|s| !s.access_token.is_empty()).ok_or_else(|| Error::Auth("Sign in to Tidal first".into()))
    }

    pub(crate) fn qobuz_session(&self) -> Result<qobuz::Session> {
        let login = self.account(Service::Qobuz, |account| account.login.clone());
        qobuz::Session::from_login(&login).ok_or_else(|| Error::Auth("Sign in to Qobuz first".into()))
    }
}

impl TidalApi<'_> {
    async fn fresh(&self) -> Result<tidal::Session> {
        let session = self.engine.tidal_session()?;
        let fresh = self.engine.tidal.ensure_fresh(&session).await?;
        self.save_session(&fresh);
        Ok(fresh)
    }

    /// Public catalog calls can run signed out (the client then uses a client-credentials token).
    fn any_session(&self) -> tidal::Session {
        self.engine.tidal_session().unwrap_or_default()
    }

    fn save_session(&self, session: &tidal::Session) {
        if session.access_token.is_empty() {
            return;
        }
        let Ok(json) = serde_json::to_string(session) else { return };
        let current = self.engine.tidal_session().ok();
        if current.as_ref().is_none_or(|old| {
            old.user_id == session.user_id || old.access_token == session.access_token || session.user_id.is_empty()
        }) {
            let _ = self.engine.store.update(|saved| saved.tidal.login = json);
        }
    }

    async fn snapshot(&self) {
        if let Some(snapshot) = self.engine.tidal.session_snapshot().await {
            self.save_session(&snapshot);
        }
    }

    pub(crate) async fn sign_in(&self, login: &str) -> Result<()> {
        let text = login.trim();
        let session = if let Some(session) = tidal::Session::from_login(text) {
            session
        } else if let Some(code) = tidal::Tidal::parse_redirect_code(text) {
            let verifier = self
                .engine
                .tidal_verifier
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .ok_or_else(|| Error::Auth("The Tidal sign-in page expired. Try again.".into()))?;
            self.engine.tidal.exchange_code(&code, &verifier).await?
        } else {
            self.engine.tidal.import_token(text).await?
        };
        let profile = self.engine.tidal.sign_in_session(&session).await?;
        let mut kept = self.engine.tidal.session_snapshot().await.unwrap_or(session);
        if kept.user_id.is_empty() {
            kept.user_id = profile.id.clone();
        }
        let json = serde_json::to_string(&kept)?;
        self.engine.enter(Service::Tidal, json, profile)
    }

    pub(crate) async fn sign_out(&self) -> Result<()> {
        self.engine.leave(Service::Tidal)
    }

    pub(crate) async fn profile(&self) -> Result<Profile> {
        let session = self.fresh().await?;
        let profile = self.engine.tidal.profile(&session).await?;
        self.snapshot().await;
        Ok(profile)
    }

    pub(crate) async fn page(&self, name: &str) -> Result<Vec<Section>> {
        let session = self.any_session();
        let out = self.engine.tidal.page(&session, name).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn browse(&self) -> Result<Vec<Category>> {
        let session = self.any_session();
        let out = self.engine.tidal.browse(&session).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn new_albums(&self) -> Result<Vec<Item>> {
        let session = self.any_session();
        let out = self.engine.tidal.new_albums(&session).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn search(&self, words: &str) -> Result<Found> {
        let session = self.any_session();
        let out = self.engine.tidal.search(&session, words).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn radio(&self, seed: &str) -> Result<Sheet> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.radio(&session, seed).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn library(&self) -> Result<Vec<LibraryEntry>> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.library(&session).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn liked(&self) -> Result<Vec<Track>> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.liked(&session).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn recent(&self) -> Result<Vec<Track>> {
        Ok(self.engine.account(Service::Tidal, |account| account.history.clone()))
    }

    pub(crate) async fn save(&self, uri: &str, on: bool) -> Result<()> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.save(&session, uri, on).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn create_playlist(&self, name: &str, description: &str, public: bool) -> Result<String> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.create_playlist(&session, name, description, public).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn rename_playlist(&self, playlist: &str, name: &str, description: &str) -> Result<()> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.rename_playlist(&session, playlist, name, description).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn add_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.add_to_playlist(&session, playlist, tracks).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn remove_from_playlist(&self, playlist: &str, track: &str) -> Result<()> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.remove_from_playlist(&session, playlist, track).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn delete_playlist(&self, playlist: &str) -> Result<()> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.delete_playlist(&session, playlist).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn sheet(&self, address: &str) -> Result<Sheet> {
        let session = self.any_session();
        let out = self.engine.tidal.sheet(&session, address).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        let session = self.any_session();
        let out = self.engine.tidal.tracks(&session, uris).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn autoplay(&self, track: &Track, skip: &HashSet<String>) -> Result<Vec<Track>> {
        let sheet = self.radio(&track.uri).await?;
        Ok(sheet.tracks.into_iter().filter(|song| song.uri != track.uri && !skip.contains(&song.uri)).collect())
    }

    pub(crate) async fn lyrics(&self, track: &Track) -> Result<Lyrics> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.lyrics(&session, track).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn stream_spec(&self, track: &Track) -> Result<StreamSpec> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.stream(&session, track, self.engine.quality_of(Service::Tidal)).await;
        self.snapshot().await;
        out
    }

    pub(crate) async fn download(&self, track: &Track) -> Result<(Vec<u8>, &'static str, (u32, u32, u32))> {
        let session = self.fresh().await?;
        let out = self.engine.tidal.download(&session, track, self.engine.quality_of(Service::Tidal)).await;
        self.snapshot().await;
        out
    }
}

impl QobuzApi<'_> {
    fn session(&self) -> Result<qobuz::Session> {
        self.engine.qobuz_session()
    }

    fn any_session(&self) -> qobuz::Session {
        self.session().unwrap_or_else(|_| qobuz::Session::public())
    }

    pub(crate) async fn sign_in(&self, login: &str) -> Result<()> {
        let text = login.trim();
        let session = qobuz::Session::from_login(text).or_else(|| {
            let parts: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
            match parts.as_slice() {
                [user_id, token] => Some(qobuz::Session { user_id: (*user_id).into(), token: (*token).into(), ..Default::default() }),
                [user_id, token, app_id] => {
                    Some(qobuz::Session { user_id: (*user_id).into(), token: (*token).into(), app_id: (*app_id).into(), secret: String::new() })
                }
                _ => None,
            }
        }).ok_or_else(|| Error::Auth("Qobuz did not give its sign-in token".into()))?;
        let (resolved, profile) = self.engine.qobuz.verify_session(&session).await?;
        let json = serde_json::to_string(&resolved)?;
        self.engine.enter(Service::Qobuz, json, profile)
    }

    pub(crate) async fn sign_out(&self) -> Result<()> {
        self.engine.leave(Service::Qobuz)
    }

    pub(crate) async fn profile(&self) -> Result<Profile> {
        self.engine.qobuz.profile(&self.session()?).await
    }

    pub(crate) async fn page(&self, name: &str) -> Result<Vec<Section>> {
        self.engine.qobuz.page(&self.any_session(), name).await
    }

    pub(crate) async fn browse(&self) -> Result<Vec<Category>> {
        self.engine.qobuz.browse(&self.any_session()).await
    }

    pub(crate) async fn new_albums(&self) -> Result<Vec<Item>> {
        self.engine.qobuz.new_albums(&self.any_session()).await
    }

    pub(crate) async fn search(&self, words: &str) -> Result<Found> {
        self.engine.qobuz.search(&self.any_session(), words).await
    }

    pub(crate) async fn radio(&self, seed: &str) -> Result<Sheet> {
        let session = self.session().unwrap_or_else(|_| qobuz::Session::public());
        self.engine.qobuz.radio(&session, seed).await
    }

    pub(crate) async fn library(&self) -> Result<Vec<LibraryEntry>> {
        self.engine.qobuz.library(&self.session()?).await
    }

    pub(crate) async fn liked(&self) -> Result<Vec<Track>> {
        self.engine.qobuz.liked(&self.session()?).await
    }

    pub(crate) async fn recent(&self) -> Result<Vec<Track>> {
        Ok(self.engine.account(Service::Qobuz, |account| account.history.clone()))
    }

    pub(crate) async fn save(&self, uri: &str, on: bool) -> Result<()> {
        self.engine.qobuz.save(&self.session()?, uri, on).await
    }

    pub(crate) async fn create_playlist(&self, name: &str, description: &str, public: bool) -> Result<String> {
        self.engine.qobuz.create_playlist(&self.session()?, name, description, public).await
    }

    pub(crate) async fn rename_playlist(&self, playlist: &str, name: &str, description: &str) -> Result<()> {
        self.engine.qobuz.rename_playlist(&self.session()?, playlist, name, description).await
    }

    pub(crate) async fn add_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        self.engine.qobuz.add_to_playlist(&self.session()?, playlist, tracks).await
    }

    pub(crate) async fn remove_from_playlist(&self, playlist: &str, track: &str) -> Result<()> {
        self.engine.qobuz.remove_from_playlist(&self.session()?, playlist, track).await
    }

    pub(crate) async fn delete_playlist(&self, playlist: &str) -> Result<()> {
        self.engine.qobuz.delete_playlist(&self.session()?, playlist).await
    }

    pub(crate) async fn sheet(&self, address: &str) -> Result<Sheet> {
        self.engine.qobuz.sheet(&self.any_session(), address).await
    }

    pub(crate) async fn tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        self.engine.qobuz.tracks(&self.any_session(), uris).await
    }

    pub(crate) async fn autoplay(&self, track: &Track, skip: &HashSet<String>) -> Result<Vec<Track>> {
        let seed = track.artist_uri.as_deref().unwrap_or(&track.uri);
        let sheet = self.radio(seed).await?;
        Ok(sheet.tracks.into_iter().filter(|song| song.uri != track.uri && !skip.contains(&song.uri)).collect())
    }

    pub(crate) async fn lyrics(&self, track: &Track) -> Result<Lyrics> {
        self.engine.qobuz.lyrics(track).await
    }

    pub(crate) async fn stream_spec(&self, id: &str) -> Result<StreamSpec> {
        self.engine.qobuz.stream(&self.session()?, id, self.engine.quality_of(Service::Qobuz)).await
    }

    pub(crate) async fn download(&self, id: &str) -> Result<(reqwest::Response, &'static str, (u32, u32, u32))> {
        self.engine.qobuz.download(&self.session()?, id, self.engine.quality_of(Service::Qobuz)).await
    }
}

/// Bare song id out of `tidal:track:123` or `qobuz:track:abc`, or the bare id itself.
pub(crate) fn bare_track_id<'a>(service: Service, uri: &'a str) -> Option<&'a str> {
    let folder = service.folder();
    let rest = uri.strip_prefix(folder)?.strip_prefix(":track:")?;
    Some(rest)
}
