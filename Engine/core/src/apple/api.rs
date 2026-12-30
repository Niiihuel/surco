//! Calls to amp-api.music.apple.com.

use reqwest::StatusCode;
use serde_json::Value;

use super::token::DeveloperToken;
use super::AppleMusic;
use crate::{BROWSER, Error, Result};

const ORIGIN: &str = "https://music.apple.com";
const API: &str = "https://amp-api.music.apple.com/v1";

pub(crate) fn user_token(login: &str) -> &str {
    login.strip_prefix("media-user-token=").unwrap_or(login)
}

fn page_ttml(page: &Value) -> Option<&str> {
    let attrs = &page["data"][0]["attributes"];
    if let Some(ttml) = attrs["ttml"].as_str().filter(|ttml| !ttml.trim().is_empty()) {
        return Some(ttml);
    }
    match &attrs["ttmlLocalizations"] {
        Value::String(text) if !text.trim().is_empty() => Some(text.as_str()),
        Value::Array(list) => list.iter().find_map(|entry| entry["ttml"].as_str()).filter(|ttml| !ttml.trim().is_empty()),
        Value::Object(map) => map.values().find_map(Value::as_str).filter(|ttml| !ttml.trim().is_empty()),
        _ => None,
    }
}

impl AppleMusic {
    pub(crate) fn storefront(&self) -> String {
        let from_store = self.store.read(|saved| saved.apple_storefront.clone());
        if !from_store.is_empty() {
            return from_store;
        }
        match self.config.language.as_str() {
            "es" => "es".into(),
            "pt" => "br".into(),
            "ja" => "jp".into(),
            "fr" => "fr".into(),
            "de" => "de".into(),
            _ => "us".into(),
        }
    }

    pub(crate) async fn developer_token(&self) -> Result<String> {
        let mut cache = self.developer.lock().await;
        DeveloperToken::get(&self.http, &mut *cache).await
    }

    fn catalog_url(&self, path: &str) -> String {
        format!("{API}/catalog/{}/{}", self.storefront(), path.trim_start_matches('/'))
    }

    fn library_url(&self, path: &str) -> String {
        format!("{API}/me/{}", path.trim_start_matches('/'))
    }

    async fn request(&self, url: String, user: bool, query: &[(&str, &str)]) -> Result<Value> {
        let token = self.developer_token().await?;
        let mut ask = self.http.get(&url).header("Authorization", format!("Bearer {token}")).header("Origin", ORIGIN).header("User-Agent", BROWSER);
        if user {
            let stored = self.account(super::super::service::Service::AppleMusic, |account| account.login.clone());
            let login = user_token(&stored);
            if login.is_empty() {
                return Err(Error::Auth("Sign in to see your library".into()));
            }
            ask = ask.header("Music-User-Token", login);
        }
        let language = self.config.language.clone();
        // Without asking, a song does not say which its artist and its album are, to go to them.
        let mut built = ask.query(&[("l", language.as_str()), ("include[songs]", "artists,albums"), ("include[library-songs]", "artists,albums")]);
        if !query.is_empty() {
            built = built.query(query);
        }
        let answer = built.send().await?;
        let status = answer.status();
        let body = answer.text().await.unwrap_or_default();
        if status == StatusCode::UNAUTHORIZED {
            return Err(Error::Auth("Sign in to Apple Music again".into()));
        }
        if !status.is_success() {
            return Err(Error::Http { status: status.as_u16(), body });
        }
        serde_json::from_str(&body).map_err(|error| Error::Data(error.to_string()))
    }

    /// What Apple suggests in the store of a country, outside its catalog.
    pub(crate) async fn recommendations(&self, name: &str) -> Result<Value> {
        let url = format!("{API}/recommendations/{}", self.storefront());
        self.request(url, false, &[("name", name), ("platform", "web")]).await
    }

    pub(crate) async fn catalog_get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.request(self.catalog_url(path), false, query).await
    }

    /// The TTML of a song's lyrics, syllable-timed when Apple has them and line-timed otherwise.
    pub(crate) async fn lyrics_ttml(&self, id: &str) -> Result<String> {
        let plain = format!("songs/{id}/lyrics");
        let attempts = [
            (format!("songs/{id}/syllable-lyrics"), Vec::new()),
            (plain, vec![("l[lyrics]", "en-US"), ("extend", "ttmlLocalizations"), ("l[script]", "en-Latn")]),
        ];
        let mut last = Error::Data("Apple Music has no lyrics for this song".into());
        for (path, query) in attempts {
            match self.lyrics_request(&self.catalog_url(&path), &query).await {
                Ok(page) => {
                    if let Some(ttml) = page_ttml(&page) {
                        return Ok(ttml.to_owned());
                    }
                    last = Error::Data("Apple Music has no lyrics for this song".into());
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    async fn lyrics_request(&self, url: &str, query: &[(&str, &str)]) -> Result<Value> {
        let token = self.developer_token().await?;
        let mut ask = self
            .http
            .get(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Origin", ORIGIN)
            .header("User-Agent", BROWSER);
        let stored = self.account(super::super::service::Service::AppleMusic, |account| account.login.clone());
        let user = user_token(&stored);
        if !user.is_empty() {
            ask = ask.header("Media-User-Token", user).header("cookie", format!("media-user-token={user}"));
        }
        let answer = ask.query(query).send().await?;
        let status = answer.status();
        let body = answer.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(Error::Http { status: status.as_u16(), body });
        }
        serde_json::from_str(&body).map_err(|error| Error::Data(error.to_string()))
    }

    pub(crate) async fn library_get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.request(self.library_url(path), true, query).await
    }

    pub(crate) async fn library_post(&self, path: &str, body: Value) -> Result<()> {
        let token = self.developer_token().await?;
        let stored = self.account(super::super::service::Service::AppleMusic, |account| account.login.clone());
        let login = user_token(&stored);
        let url = self.library_url(path);
        self.http
            .post(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Music-User-Token", login)
            .header("Origin", ORIGIN)
            .header("User-Agent", BROWSER)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub(crate) async fn library_delete(&self, path: &str, query: &[(&str, &str)]) -> Result<()> {
        let token = self.developer_token().await?;
        let stored = self.account(super::super::service::Service::AppleMusic, |account| account.login.clone());
        let login = user_token(&stored);
        let url = self.library_url(path);
        self.http
            .delete(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Music-User-Token", login)
            .header("Origin", ORIGIN)
            .header("User-Agent", BROWSER)
            .query(query)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub(crate) async fn all_catalog(&self, path: &str, page_size: usize) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        let mut offset = 0;
        loop {
            let limit = page_size.to_string();
            let at = offset.to_string();
            let page = self.catalog_get(path, &[("limit", limit.as_str()), ("offset", at.as_str())]).await?;
            let chunk = crate::parse::list(&page["data"]);
            if chunk.is_empty() {
                break;
            }
            offset += chunk.len();
            items.extend(chunk.iter().cloned());
            if page["next"].is_null() {
                break;
            }
        }
        Ok(items)
    }
}