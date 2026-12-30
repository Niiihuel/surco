//! Tidal's catalog, library, OAuth PKCE sessions, lyrics and audio manifests.

mod crypto;
mod dash;
mod mapping;
mod mp4;

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose;
use chrono::{Datelike, NaiveDate};
use futures_util::{StreamExt, stream};
use reqwest::{Method, StatusCode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use crate::models::{
    Category, Found, Item, Kind, LibraryEntry, Lyrics, Profile, Section, Sheet, StreamSpec, Track,
};
use crate::parse::{counted, list, text};
use crate::service::Quality;
use crate::{Error, Result};

pub(crate) const SCHEME: &str = "tidal:";

const API_V1: &str = "https://api.tidal.com/v1";
const OPENAPI_V2: &str = "https://openapi.tidal.com/v2";
const TOKEN_URL: &str = "https://auth.tidal.com/v1/oauth2/token";
const REDIRECT_URI: &str = "https://tidal.com/android/login/auth";
const LOGIN_CLIENT_ID: &str = "6BDSRdpK9hqEBTgU";
const SCOPE: &str = "r_usr w_usr w_sub";

const REFRESH_CLIENT_ID: &str = "lw3vR6GE1vtNBsjv";
const REFRESH_SECRET: &str = "Y8tIpqKJxs9BEIwYr0I9bSbMWDsogXJx9LaN3mCHwD4=";
const CATALOG_CLIENT_ID: &str = "N6Wz7fZO8PTt8Q5e";
const CATALOG_SECRET: &str = "APESJMjvIY0fxS7QFiYqVMq0IECbcz7aon9A4pyGZ28=";

const REFRESH_MARGIN_SECS: i64 = 300;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Session {
    pub(crate) access_token: String,
    pub(crate) refresh_token: String,
    pub(crate) expires_at: i64,
    pub(crate) user_id: String,
    pub(crate) country_code: String,
}

impl Session {
    /// Reads a stored `Session` JSON login, including legacy `expiry_time` / `expires_in` shapes.
    pub(crate) fn from_login(login: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(login.trim()).ok()?;
        session_from_json(&value, now_unix())
    }
}

/// Tidal client with interior caches of the freshest session, client-credentials token and country.
/// Token refreshes are cached here; callers can persist them with [`Tidal::session_snapshot`].
pub(crate) struct Tidal {
    http: reqwest::Client,
    session: Mutex<Option<Session>>,
    client_token: Mutex<Option<(String, i64)>>,
    country: Mutex<String>,
}

struct AccountInfo {
    user_id: String,
    country_code: String,
    username: Option<String>,
    avatar_url: Option<String>,
}

enum ResolvedManifest {
    Direct {
        url: String,
        ext: &'static str,
        key_id: Option<String>,
    },
    Dash(dash::DashPlan),
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn pct_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 8);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

fn pct_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn s256_challenge(verifier: &str) -> String {
    general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn b64url_decode(segment: &str) -> Option<Vec<u8>> {
    general_purpose::URL_SAFE_NO_PAD
        .decode(segment)
        .ok()
        .or_else(|| {
            let mut padded = segment.trim_end_matches('=').to_owned();
            while padded.len() % 4 != 0 {
                padded.push('=');
            }
            general_purpose::URL_SAFE.decode(padded).ok()
        })
}

fn jwt_claims(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = b64url_decode(payload)?;
    serde_json::from_slice(&bytes).ok()
}

fn epoch_seconds(value: &Value) -> Option<i64> {
    let raw = value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse::<f64>().ok()))?;
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let mut seconds = raw as i64;
    if seconds > 100_000_000_000 {
        seconds /= 1000;
    }
    Some(seconds)
}

fn session_from_json(value: &Value, now: i64) -> Option<Session> {
    let access_token = text(&value["access_token"])?;
    let claims = jwt_claims(&access_token);
    let expires_at = value
        .get("expires_at")
        .and_then(epoch_seconds)
        .or_else(|| {
            value.get("expiry_time").and_then(|v| {
                epoch_seconds(v).or_else(|| {
                    v.as_str().and_then(|s| {
                        chrono::DateTime::parse_from_rfc3339(s)
                            .ok()
                            .map(|dt| dt.timestamp())
                    })
                })
            })
        })
        .or_else(|| {
            value
                .get("expires_in")
                .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
                .map(|secs| now + secs as i64)
        })
        .or_else(|| claims.as_ref().and_then(|c| epoch_seconds(&c["exp"])))
        .unwrap_or(now + 3600);
    let user_id = mapping::json_id(&value["user_id"])
        .or_else(|| mapping::json_id(&value["userId"]))
        .or_else(|| claims.as_ref().and_then(|c| mapping::json_id(&c["uid"])))
        .unwrap_or_default();
    let country_code = text(&value["country_code"])
        .or_else(|| text(&value["countryCode"]))
        .or_else(|| claims.as_ref().and_then(|c| text(&c["cc"])))
        .unwrap_or_else(|| "US".into());
    Some(Session {
        access_token,
        refresh_token: text(&value["refresh_token"]).unwrap_or_default(),
        expires_at,
        user_id,
        country_code,
    })
}

fn sessions_info(value: &Value) -> AccountInfo {
    AccountInfo {
        user_id: mapping::json_id(&value["userId"])
            .or_else(|| mapping::json_id(&value["id"]))
            .unwrap_or_default(),
        country_code: text(&value["countryCode"])
            .or_else(|| text(&value["country"]))
            .unwrap_or_default(),
        username: text(&value["username"]).or_else(|| text(&value["profileName"])),
        avatar_url: text(&value["avatarUrl"])
            .or_else(|| text(&value["avatar"]))
            .filter(|u| u.starts_with("http")),
    }
}

fn openapi_info(value: &Value) -> AccountInfo {
    let data = &value["data"];
    let attrs = &data["attributes"];
    AccountInfo {
        user_id: text(&data["id"])
            .or_else(|| mapping::json_id(&data["id"]))
            .unwrap_or_default(),
        country_code: text(&attrs["country"])
            .or_else(|| text(&attrs["countryCode"]))
            .unwrap_or_default(),
        username: text(&attrs["username"])
            .or_else(|| text(&attrs["fullName"]))
            .or_else(|| text(&attrs["name"])),
        avatar_url: text(&attrs["avatarUrl"])
            .or_else(|| text(&attrs["profilePicture"]))
            .filter(|u| u.starts_with("http")),
    }
}

fn same_identity(a: &Session, b: &Session) -> bool {
    (!a.access_token.is_empty() && a.access_token == b.access_token)
        || (!a.refresh_token.is_empty() && a.refresh_token == b.refresh_token)
        || (!a.user_id.is_empty() && a.user_id == b.user_id)
}

fn is_fresh(session: &Session) -> bool {
    !session.access_token.is_empty() && session.expires_at > now_unix() + REFRESH_MARGIN_SECS
}

fn form_encode(input: &str) -> String {
    pct_encode(input).replace("%20", "+")
}

fn form_body(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn form_body_static(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn qpairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn api_url(path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        path.to_owned()
    } else if path.starts_with("/v1/") {
        format!("https://api.tidal.com{path}")
    } else {
        format!("{API_V1}/{}", path.trim_start_matches('/'))
    }
}

fn http_error(status: StatusCode, body: &str) -> Error {
    if status == StatusCode::UNAUTHORIZED {
        return Error::Auth("Tidal refused the session (HTTP 401)".into());
    }
    let clean: String = body
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect();
    Error::Http {
        status: status.as_u16(),
        body: clean,
    }
}

async fn response_json(resp: reqwest::Response) -> Result<Value> {
    let status = resp.status();
    let bytes = resp.bytes().await?;
    if !status.is_success() {
        return Err(http_error(status, &String::from_utf8_lossy(&bytes)));
    }
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn address_parts(address: &str) -> Option<(&str, &str)> {
    let rest = address.strip_prefix(SCHEME).unwrap_or(address);
    let (kind, id) = rest.split_once(':')?;
    if id.is_empty()
        || id.chars().any(char::is_whitespace)
        || id.contains('/')
        || id.contains('?')
        || id.contains('#')
    {
        return None;
    }
    Some((kind, id))
}

fn track_id_of(uri: &str) -> Option<String> {
    if let Some((kind, id)) = address_parts(uri) {
        return (kind == "track").then(|| id.to_owned());
    }
    let bare = uri.trim();
    (!bare.is_empty() && !bare.contains(':') && !bare.chars().any(char::is_whitespace))
        .then(|| bare.to_owned())
}

fn safe_segment(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn tiers(quality: Quality) -> &'static [&'static str] {
    match quality {
        Quality::Lossless => &["HI_RES_LOSSLESS", "LOSSLESS", "HIGH"],
        Quality::High => &["HIGH", "LOW"],
        Quality::Standard => &["LOW", "HIGH"],
    }
}

fn parse_manifest(manifest: &str, mime: &str, prefer_flac: bool) -> Result<ResolvedManifest> {
    let trimmed = manifest.trim_start();
    if mime.to_ascii_lowercase().contains("dash") || trimmed.starts_with('<') {
        return dash::parse_dash(manifest, prefer_flac).map(ResolvedManifest::Dash);
    }
    let value: Value = serde_json::from_str(manifest)?;
    let codecs = value["codecs"].as_str().unwrap_or("").to_ascii_lowercase();
    let ext = if codecs == "flac" { "flac" } else { "m4a" };
    let url = list(&value["urls"])
        .first()
        .and_then(|u| text(u))
        .ok_or_else(|| Error::Data("Tidal manifest has no stream URL".into()))?;
    let encryption = value["encryptionType"].as_str().unwrap_or("");
    let key_id = if encryption.is_empty() || encryption == "NONE" {
        None
    } else {
        Some(
            text(&value["keyId"])
                .or_else(|| text(&value["encryptionKey"]))
                .ok_or_else(|| Error::Data("Encrypted Tidal manifest has no keyId".into()))?,
        )
    };
    Ok(ResolvedManifest::Direct { url, ext, key_id })
}

fn suggestion_queries(value: &Value, _words: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |s: Option<String>| {
        if let Some(term) = s.map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
            if seen.insert(term.clone()) && found.len() < 5 {
                found.push(term);
            }
        }
    };
    let mut pools: Vec<&[Value]> = Vec::new();
    if let Some(items) = value.as_array() {
        pools.push(items.as_slice());
    }
    pools.push(list(&value["items"]));
    pools.push(list(&value["suggestions"]));
    for group in list(&value["groups"]) {
        pools.push(list(&group["items"]));
    }
    for pool in pools {
        for entry in pool {
            push(
                text(entry)
                    .or_else(|| text(&entry["title"]))
                    .or_else(|| text(&entry["query"]))
                    .or_else(|| text(&entry["suggestion"])),
            );
        }
    }
    found
}

impl Tidal {
    pub(crate) fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            session: Mutex::new(None),
            client_token: Mutex::new(None),
            country: Mutex::new("US".into()),
        }
    }

    /// Builds the OAuth PKCE S256 authorize URL and its matching verifier (`(url, verifier)`).
    pub(crate) fn pkce_authorize_url() -> (String, String) {
        let mut random = [0u8; 32];
        fastrand::fill(&mut random);
        let verifier = general_purpose::URL_SAFE_NO_PAD.encode(random);
        let challenge = s256_challenge(&verifier);
        let url = format!(
            "https://login.tidal.com/authorize?response_type=code&redirect_uri={}&client_id={LOGIN_CLIENT_ID}&scope=r_usr%2Bw_usr%2Bw_sub&code_challenge_method=S256&code_challenge={}&appMode=android&lang=en_US",
            pct_encode(REDIRECT_URI),
            pct_encode(&challenge)
        );
        (url, verifier)
    }

    /// Extracts and percent-decodes a non-empty `code` query or fragment parameter.
    pub(crate) fn parse_redirect_code(url: &str) -> Option<String> {
        let mut parts = Vec::new();
        if let Some((_, tail)) = url.split_once('?') {
            parts.push(tail.split('#').next().unwrap_or(tail));
        }
        if let Some((_, fragment)) = url.split_once('#') {
            parts.push(fragment);
            if let Some((_, after_query)) = fragment.split_once('?') {
                parts.push(after_query);
            }
        }
        for part in parts {
            for pair in part.split('&') {
                let Some((key, value)) = pair.split_once('=') else {
                    continue;
                };
                if pct_decode(key) == "code" {
                    let code = pct_decode(value);
                    if !code.is_empty() {
                        return Some(code);
                    }
                }
            }
        }
        None
    }

    pub(crate) async fn exchange_code(&self, code: &str, verifier: &str) -> Result<Session> {
        let resp = self
            .http
            .post(TOKEN_URL)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_body_static(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", LOGIN_CLIENT_ID),
                ("redirect_uri", REDIRECT_URI),
                ("scope", SCOPE),
                ("code_verifier", verifier),
            ]))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(Error::Auth(format!(
                "Tidal code exchange failed (HTTP {})",
                status.as_u16()
            )));
        }
        let value: Value = resp.json().await?;
        let mut session = session_from_json(&value, now_unix())
            .ok_or_else(|| Error::Auth("Tidal code exchange returned no access token".into()))?;
        if let Some(info) = self.fetch_account_info(&session.access_token).await {
            if !info.user_id.is_empty() {
                session.user_id = info.user_id;
            }
            if !info.country_code.is_empty() {
                session.country_code = info.country_code;
            }
        }
        self.remember(&session).await;
        Ok(session)
    }

    /// Imports a token JSON object or a raw access/JWT token string.
    pub(crate) async fn import_token(&self, text_input: &str) -> Result<Session> {
        let trimmed = text_input.trim();
        if trimmed.is_empty() {
            return Err(Error::Auth("Empty Tidal token".into()));
        }
        let now = now_unix();
        let mut session = match serde_json::from_str::<Value>(trimmed) {
            Ok(Value::String(raw)) => session_from_raw_token(&raw, now)?,
            Ok(value) if value.is_object() => session_from_json(&value, now)
                .ok_or_else(|| Error::Auth("Token JSON has no access_token".into()))?,
            _ => session_from_raw_token(trimmed, now)?,
        };
        if let Some(info) = self.fetch_account_info(&session.access_token).await {
            if !info.user_id.is_empty() {
                session.user_id = info.user_id;
            }
            if !info.country_code.is_empty() {
                session.country_code = info.country_code;
            }
        }
        if session.country_code.is_empty() {
            session.country_code = "US".into();
        }
        self.remember(&session).await;
        Ok(session)
    }

    /// Returns a fresh session, refreshing via the refresh-token grant when needed.
    pub(crate) async fn ensure_fresh(&self, session: &Session) -> Result<Session> {
        if is_fresh(session) {
            return Ok(session.clone());
        }
        self.refresh_force(session).await
    }

    /// The freshest session known to this client (including any rotated tokens from refreshes).
    pub(crate) async fn session_snapshot(&self) -> Option<Session> {
        self.session.lock().await.clone()
    }

    pub(crate) async fn sign_in_session(&self, session: &Session) -> Result<Profile> {
        let fresh = self.effective(session).await?;
        let resp = self
            .send_api(&fresh, Method::GET, &api_url("sessions"), &[], None, &[])
            .await?;
        let body: Value = response_json(resp).await?;
        let info = sessions_info(&body);
        let mut username = info.username;
        let mut avatar = info.avatar_url;
        if username.is_none() {
            if let Ok(me) = self
                .http
                .get(format!("{OPENAPI_V2}/users/me"))
                .bearer_auth(&fresh.access_token)
                .send()
                .await
            {
                if me.status().is_success() {
                    if let Ok(json) = me.json::<Value>().await {
                        let extra = openapi_info(&json);
                        username = extra.username;
                        avatar = avatar.or(extra.avatar_url);
                    }
                }
            }
        }
        let user_id = if info.user_id.is_empty() {
            fresh.user_id.clone()
        } else {
            info.user_id
        };
        if user_id.is_empty() {
            return Err(Error::Auth("Tidal did not identify this user".into()));
        }
        let mut updated = fresh.clone();
        updated.user_id = user_id.clone();
        if !info.country_code.is_empty() {
            updated.country_code = info.country_code;
        }
        if updated.country_code.is_empty() {
            updated.country_code = "US".into();
        }
        self.remember(&updated).await;
        Ok(Profile {
            id: user_id.clone(),
            name: username.unwrap_or_else(|| format!("Tidal user {user_id}")),
            avatar_url: avatar,
        })
    }

    pub(crate) async fn profile(&self, session: &Session) -> Result<Profile> {
        self.sign_in_session(session).await
    }

    pub(crate) async fn search(&self, session: &Session, words: &str) -> Result<Found> {
        let words = words.trim();
        if words.is_empty() {
            return Ok(Found::default());
        }
        let page_query = qpairs(&[
            ("query", words),
            ("limit", "25"),
            ("types", "TRACKS,ALBUMS,ARTISTS,PLAYLISTS"),
        ]);
        let suggest_query = qpairs(&[("query", words), ("limit", "5")]);
        let (page, suggestions) = tokio::join!(
            self.catalog_get(session, "search", &page_query),
            self.catalog_get(session, "search/suggestions", &suggest_query)
        );
        let page = page?;
        let queries = suggestions
            .ok()
            .map(|s| suggestion_queries(&s, words))
            .unwrap_or_default();
        let mut items = Vec::new();
        for (key, hint) in [
            ("tracks", "TRACK"),
            ("albums", "ALBUM"),
            ("artists", "ARTIST"),
            ("playlists", "PLAYLIST"),
        ] {
            items.extend(
                list(&page[key]["items"])
                    .iter()
                    .filter_map(|entry| mapping::item(entry, hint)),
            );
        }
        Ok(Found {
            queries,
            best: Vec::new(),
            items,
        })
    }

    pub(crate) async fn page(&self, session: &Session, name: &str) -> Result<Vec<Section>> {
        let params = qpairs(&[
            ("deviceType", "PHONE"),
            ("locale", "en_US"),
            ("platform", "ANDROID"),
        ]);
        match name {
            "home" => {
                for page_name in ["pages/home", "pages/search_explore"] {
                    if let Ok(body) = self.catalog_get(session, page_name, &params).await {
                        let sections = mapping::pages_sections(&body);
                        if !sections.is_empty() {
                            return Ok(sections);
                        }
                    }
                }
                let found = self.search(session, "popular music").await?;
                if found.items.is_empty() {
                    return Err(Error::Data("Tidal home page returned no music".into()));
                }
                Ok(vec![Section {
                    title: "Featured".into(),
                    items: found.items,
                }])
            }
            "new" => {
                let albums = self.new_albums(session).await.unwrap_or_default();
                if !albums.is_empty() {
                    return Ok(vec![Section {
                        title: "New releases".into(),
                        items: albums,
                    }]);
                }
                let body = self
                    .catalog_get(session, "pages/search_explore", &params)
                    .await?;
                Ok(mapping::pages_sections(&body))
            }
            _ => Err(Error::Data(format!("Tidal has no page `{name}`"))),
        }
    }

    pub(crate) async fn browse(&self, session: &Session) -> Result<Vec<Category>> {
        let params = qpairs(&[
            ("deviceType", "PHONE"),
            ("locale", "en_US"),
            ("platform", "ANDROID"),
        ]);
        let body = self
            .catalog_get(session, "pages/search_explore", &params)
            .await?;
        let categories = mapping::page_categories(&body);
        if categories.is_empty() {
            Err(Error::Data("Tidal genre categories are unavailable".into()))
        } else {
            Ok(categories)
        }
    }

    pub(crate) async fn new_albums(&self, session: &Session) -> Result<Vec<Item>> {
        let mut seen = HashSet::new();
        let mut albums = Vec::new();
        let params = qpairs(&[
            ("deviceType", "PHONE"),
            ("locale", "en_US"),
            ("platform", "ANDROID"),
        ]);
        for page_name in ["pages/home", "pages/search_explore"] {
            if let Ok(body) = self.catalog_get(session, page_name, &params).await {
                for section in mapping::pages_sections(&body) {
                    if section.title.to_lowercase().contains("new")
                        || section.title.to_lowercase().contains("release")
                    {
                        for item in section.items {
                            if item.kind == Kind::Album && seen.insert(item.uri.clone()) {
                                albums.push(item);
                            }
                        }
                    }
                }
            }
        }
        if !albums.is_empty() {
            return Ok(albums);
        }

        if let Ok(user_id) = self.require_user_id(session).await {
            let fav_path = format!("users/{user_id}/favorites/artists");
            if let Ok(artists) = self.paged_user_collection(session, &fav_path).await {
                let ids: Vec<String> = artists
                    .iter()
                    .take(12)
                    .filter_map(|row| mapping::json_id(&mapping::unwrap_item(row)["id"]))
                    .collect();
                let results = stream::iter(ids.into_iter().map(|id| async move {
                    let path = format!("artists/{id}/albums");
                    self.catalog_get(session, &path, &qpairs(&[("limit", "20")]))
                        .await
                }))
                .buffered(4)
                .collect::<Vec<_>>()
                .await;
                let today =
                    chrono::DateTime::from_timestamp(now_unix(), 0).map(|dt| dt.date_naive());
                let mut dated: Vec<(NaiveDate, Item)> = Vec::new();
                for body in results.into_iter().flatten() {
                    for row in mapping::rows(&body) {
                        let value = mapping::unwrap_item(row);
                        let day = text(&value["releaseDate"])
                            .and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok());
                        if let Some(item) = mapping::item(value, "ALBUM") {
                            if let (Some(day), Some(today)) = (day, today) {
                                if (0..30).contains(&(today - day).num_days())
                                    && seen.insert(item.uri.clone())
                                {
                                    dated.push((day, item));
                                }
                            }
                        }
                    }
                }
                dated.sort_by_key(|(day, _)| std::cmp::Reverse(*day));
                albums.extend(dated.into_iter().map(|(_, item)| item));
                if !albums.is_empty() {
                    return Ok(albums);
                }
            }
        }

        let year = chrono::DateTime::from_timestamp(now_unix(), 0).map_or(2026, |dt| dt.year());
        let found = self.search(session, &format!("album {year}")).await?;
        for item in found.items {
            if item.kind == Kind::Album && seen.insert(item.uri.clone()) {
                albums.push(item);
            }
        }
        if albums.is_empty() {
            Err(Error::Data("Tidal returned no new albums".into()))
        } else {
            Ok(albums)
        }
    }

    pub(crate) async fn sheet(&self, session: &Session, address: &str) -> Result<Sheet> {
        if let Some(path) = address
            .strip_prefix(SCHEME)
            .and_then(|r| r.strip_prefix("path:"))
        {
            if path.contains("..") || path.chars().any(char::is_whitespace) {
                return Err(Error::Data("Invalid Tidal category path".into()));
            }
            let params = qpairs(&[
                ("deviceType", "PHONE"),
                ("locale", "en_US"),
                ("platform", "ANDROID"),
            ]);
            let body = self.catalog_get(session, path, &params).await?;
            let mut sections = mapping::pages_sections(&body);
            if sections.is_empty() {
                let items: Vec<Item> = mapping::rows(&body)
                    .iter()
                    .filter_map(|row| mapping::item(mapping::unwrap_item(row), ""))
                    .collect();
                if !items.is_empty() {
                    sections.push(Section {
                        title: "Music".into(),
                        items,
                    });
                }
            }
            let name = text(&body["title"])
                .or_else(|| {
                    path.split(['?', '/'])
                        .filter(|part| !part.is_empty())
                        .last()
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| "Tidal".into());
            return Ok(Sheet {
                name,
                sections,
                ..Sheet::default()
            });
        }
        let Some((kind, id)) = address_parts(address) else {
            return Err(Error::Data("Invalid Tidal address".into()));
        };
        if !safe_segment(id) {
            return Err(Error::Data("Invalid Tidal id".into()));
        }
        match kind {
            "track" => {
                let body = self
                    .catalog_get(session, &format!("tracks/{id}"), &[])
                    .await?;
                let song = mapping::track(&body)
                    .ok_or_else(|| Error::Data("Tidal returned an unreadable track".into()))?;
                Ok(Sheet {
                    name: song.name.clone(),
                    owner: song.artist.clone(),
                    detail: counted(1),
                    cover_url: song.cover_url.clone(),
                    tracks: vec![song],
                    ..Sheet::default()
                })
            }
            "album" => {
                let track_query = qpairs(&[("limit", "500"), ("offset", "0")]);
                let album_path = format!("albums/{id}");
                let tracks_path = format!("albums/{id}/tracks");
                let (album, tracks_body) = tokio::try_join!(
                    self.catalog_get(session, &album_path, &[]),
                    self.catalog_get(session, &tracks_path, &track_query)
                )?;
                let tracks = mapping::tracks_from(&tracks_body);
                let card = mapping::item(&album, "ALBUM");
                Ok(Sheet {
                    name: card.as_ref().map_or_else(String::new, |c| c.name.clone()),
                    owner: card
                        .as_ref()
                        .map_or_else(String::new, |c| c.subtitle.clone()),
                    detail: counted(tracks.len()),
                    cover_url: card.and_then(|c| c.cover_url),
                    description: text(&album["description"]),
                    tracks,
                    ..Sheet::default()
                })
            }
            "playlist" => {
                let track_query = qpairs(&[("limit", "500"), ("offset", "0")]);
                let meta = self
                    .catalog_get(session, &format!("playlists/{id}"), &[])
                    .await?;
                let tracks_body = match self
                    .catalog_get(session, &format!("playlists/{id}/tracks"), &track_query)
                    .await
                {
                    Ok(body) => body,
                    Err(_) => {
                        self.catalog_get(session, &format!("playlists/{id}/items"), &track_query)
                            .await?
                    }
                };
                let tracks = mapping::tracks_from(&tracks_body);
                let card = mapping::item(&meta, "PLAYLIST");
                Ok(Sheet {
                    name: card.as_ref().map_or_else(String::new, |c| c.name.clone()),
                    owner: card
                        .as_ref()
                        .map_or_else(String::new, |c| c.subtitle.clone()),
                    detail: counted(tracks.len()),
                    cover_url: card.and_then(|c| c.cover_url),
                    description: text(&meta["description"]),
                    tracks,
                    ..Sheet::default()
                })
            }
            "artist" => {
                let top_query = qpairs(&[("limit", "50")]);
                let album_query = qpairs(&[("limit", "50"), ("offset", "0")]);
                let artist_path = format!("artists/{id}");
                let top_path = format!("artists/{id}/toptracks");
                let albums_path = format!("artists/{id}/albums");
                let (artist, top, albums) = tokio::join!(
                    self.catalog_get(session, &artist_path, &[]),
                    self.catalog_get(session, &top_path, &top_query),
                    self.catalog_get(session, &albums_path, &album_query)
                );
                let artist = artist?;
                let tracks = top
                    .ok()
                    .map(|t| mapping::tracks_from(&t))
                    .unwrap_or_default();
                let items: Vec<Item> = albums
                    .ok()
                    .map(|body| {
                        mapping::rows(&body)
                            .iter()
                            .filter_map(|row| mapping::item(mapping::unwrap_item(row), "ALBUM"))
                            .collect()
                    })
                    .unwrap_or_default();
                let sections = if items.is_empty() {
                    Vec::new()
                } else {
                    vec![Section {
                        title: "Albums".into(),
                        items,
                    }]
                };
                Ok(Sheet {
                    name: text(&artist["name"])
                        .or_else(|| text(&artist["title"]))
                        .unwrap_or_default(),
                    cover_url: mapping::item(&artist, "ARTIST").and_then(|c| c.cover_url),
                    detail: counted(tracks.len()),
                    tracks,
                    sections,
                    ..Sheet::default()
                })
            }
            _ => Err(Error::Data(format!("Unsupported Tidal address `{kind}`"))),
        }
    }

    /// Resolves full `tidal:track:{id}` URIs (or bare ids) in order, skipping songs Tidal does not return.
    pub(crate) async fn tracks(&self, session: &Session, uris: &[String]) -> Result<Vec<Track>> {
        let indexed: Vec<(usize, String)> = uris
            .iter()
            .enumerate()
            .filter_map(|(i, uri)| {
                track_id_of(uri)
                    .filter(|id| safe_segment(id))
                    .map(|id| (i, id))
            })
            .collect();
        let results = stream::iter(indexed.into_iter().map(|(index, id)| async move {
            let fetched = self
                .catalog_get(session, &format!("tracks/{id}"), &[])
                .await
                .ok()
                .and_then(|body| mapping::track(&body));
            (index, fetched)
        }))
        .buffered(4)
        .collect::<Vec<_>>()
        .await;
        let mut slots: Vec<Option<Track>> = vec![None; uris.len()];
        for (index, found) in results {
            if let Some(slot) = slots.get_mut(index) {
                *slot = found;
            }
        }
        Ok(slots.into_iter().flatten().collect())
    }

    pub(crate) async fn radio(&self, session: &Session, seed: &str) -> Result<Sheet> {
        let (kind, id) = if let Some(rest) = seed.strip_prefix(SCHEME) {
            rest.split_once(':')
                .map_or(("track", rest), |(k, i)| (k, i))
        } else {
            ("track", seed)
        };
        if !safe_segment(id) || !matches!(kind, "track" | "artist") {
            return Err(Error::Data(
                "Tidal radio supports track or artist seeds".into(),
            ));
        }
        let path = format!("{kind}s/{id}/radio");
        let direct = self
            .catalog_get(session, &path, &qpairs(&[("limit", "50")]))
            .await
            .ok()
            .map(|body| mapping::tracks_from(&body))
            .unwrap_or_default();
        let seed_uri = format!("{SCHEME}{kind}:{id}");
        let mut seen = HashSet::from([seed_uri.clone()]);
        let mut tracks: Vec<Track> = direct
            .into_iter()
            .filter(|t| seen.insert(t.uri.clone()))
            .collect();
        let name = if kind == "track" {
            if let Ok(body) = self
                .catalog_get(session, &format!("tracks/{id}"), &[])
                .await
            {
                let song = mapping::track(&body);
                if tracks.is_empty() {
                    if let Some(artist_uri) = song.as_ref().and_then(|t| t.artist_uri.clone()) {
                        let artist_id = artist_uri.rsplit(':').next().unwrap_or("");
                        if let Ok(top) = self
                            .catalog_get(
                                session,
                                &format!("artists/{artist_id}/toptracks"),
                                &qpairs(&[("limit", "50")]),
                            )
                            .await
                        {
                            for t in mapping::tracks_from(&top) {
                                if t.id != id && seen.insert(t.uri.clone()) {
                                    tracks.push(t);
                                }
                            }
                        }
                    }
                }
                if let Some(album_id) = song
                    .as_ref()
                    .and_then(|t| t.album_uri.clone())
                    .and_then(|uri| uri.rsplit(':').next().map(str::to_owned))
                {
                    if tracks.len() < 10 {
                        if let Ok(album_tracks) = self
                            .catalog_get(
                                session,
                                &format!("albums/{album_id}/tracks"),
                                &qpairs(&[("limit", "50")]),
                            )
                            .await
                        {
                            for t in mapping::tracks_from(&album_tracks) {
                                if t.id != id && seen.insert(t.uri.clone()) {
                                    tracks.push(t);
                                }
                            }
                        }
                    }
                }
                song.map_or_else(
                    || format!("Track {id} radio"),
                    |t| format!("{} radio", t.name),
                )
            } else {
                format!("Track {id} radio")
            }
        } else {
            if tracks.is_empty() {
                if let Ok(top) = self
                    .catalog_get(
                        session,
                        &format!("artists/{id}/toptracks"),
                        &qpairs(&[("limit", "50")]),
                    )
                    .await
                {
                    for t in mapping::tracks_from(&top) {
                        if seen.insert(t.uri.clone()) {
                            tracks.push(t);
                        }
                    }
                }
            }
            self.catalog_get(session, &format!("artists/{id}"), &[])
                .await
                .ok()
                .and_then(|body| text(&body["name"]))
                .map_or_else(|| format!("Artist {id} radio"), |n| format!("{n} radio"))
        };
        if tracks.is_empty() {
            return Err(Error::Data("Tidal returned no radio tracks".into()));
        }
        Ok(Sheet {
            name,
            detail: counted(tracks.len()),
            tracks,
            ..Sheet::default()
        })
    }

    pub(crate) async fn library(&self, session: &Session) -> Result<Vec<LibraryEntry>> {
        let user_id = self.require_user_id(session).await?;
        let albums_path = format!("users/{user_id}/favorites/albums");
        let artists_path = format!("users/{user_id}/favorites/artists");
        let playlists_path = format!("users/{user_id}/favorites/playlists");
        let (albums, artists, playlists) = tokio::try_join!(
            self.paged_user_collection(session, &albums_path),
            self.paged_user_collection(session, &artists_path),
            self.paged_user_collection(session, &playlists_path)
        )?;
        let mut out = Vec::new();
        for (rows, kind) in [
            (albums, "ALBUM"),
            (artists, "ARTIST"),
            (playlists, "PLAYLIST"),
        ] {
            out.extend(
                rows.iter()
                    .filter_map(|row| mapping::library_entry(row, kind, &user_id)),
            );
        }
        let mut seen: HashSet<String> = out.iter().map(|entry| entry.item.uri.clone()).collect();
        if let Ok(owned) = self
            .paged_user_collection(session, &format!("users/{user_id}/playlists"))
            .await
        {
            for row in owned {
                if let Some(mut entry) = mapping::library_entry(&row, "PLAYLIST", &user_id) {
                    entry.editable = true;
                    if seen.insert(entry.item.uri.clone()) {
                        out.push(entry);
                    }
                }
            }
        }
        Ok(out)
    }

    pub(crate) async fn liked(&self, session: &Session) -> Result<Vec<Track>> {
        let user_id = self.require_user_id(session).await?;
        let rows = self
            .paged_user_collection(session, &format!("users/{user_id}/favorites/tracks"))
            .await?;
        Ok(rows
            .iter()
            .filter_map(|row| mapping::track(mapping::unwrap_item(row)))
            .collect())
    }

    pub(crate) async fn save(&self, session: &Session, uri: &str, on: bool) -> Result<()> {
        let (kind, owned_id) = match address_parts(uri) {
            Some((kind, id)) => (kind, id.to_owned()),
            None => match track_id_of(uri) {
                Some(track_id) => ("track", track_id),
                None => return Err(Error::Data("Invalid Tidal URI to save".into())),
            },
        };
        let id = owned_id.as_str();
        if !safe_segment(id) {
            return Err(Error::Data("Invalid Tidal id to save".into()));
        }
        let uid = self.require_user_id(session).await?;
        let (collection, param) = match kind {
            "track" => ("tracks", "trackIds"),
            "album" => ("albums", "albumIds"),
            "artist" => ("artists", "artistIds"),
            "playlist" => ("playlists", "uuids"),
            _ => return Err(Error::Data("Unsupported Tidal favorite kind".into())),
        };
        let base = format!("users/{uid}/favorites/{collection}");
        if on {
            let form = if kind == "playlist" {
                qpairs(&[(param, id)])
            } else {
                qpairs(&[(param, id), ("onArtifactNotFound", "FAIL")])
            };
            self.api_mutation(session, Method::POST, &base, &form)
                .await?;
        } else {
            self.api_mutation(session, Method::DELETE, &format!("{base}/{id}"), &[])
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn create_playlist(
        &self,
        session: &Session,
        name: &str,
        description: &str,
        _public: bool,
    ) -> Result<String> {
        let uid = self.require_user_id(session).await?;
        let form = qpairs(&[("title", name), ("description", description)]);
        let body = self
            .api_mutation(
                session,
                Method::POST,
                &format!("users/{uid}/playlists"),
                &form,
            )
            .await?;
        let uuid = text(&body["uuid"])
            .or_else(|| mapping::json_id(&body["id"]))
            .ok_or_else(|| Error::Data("Tidal create playlist returned no uuid".into()))?;
        Ok(format!("{SCHEME}playlist:{uuid}"))
    }

    pub(crate) async fn rename_playlist(
        &self,
        session: &Session,
        playlist: &str,
        name: &str,
        description: &str,
    ) -> Result<()> {
        let id = playlist_id(playlist)?;
        let form = qpairs(&[("title", name), ("description", description)]);
        self.api_mutation(session, Method::POST, &format!("playlists/{id}"), &form)
            .await
            .map(|_| ())
    }

    pub(crate) async fn add_to_playlist(
        &self,
        session: &Session,
        playlist: &str,
        tracks: &[String],
    ) -> Result<()> {
        let id = playlist_id(playlist)?;
        let ids: Vec<String> = tracks
            .iter()
            .filter_map(|uri| track_id_of(uri))
            .filter(|id| safe_segment(id))
            .collect();
        for chunk in ids.chunks(100) {
            let joined = chunk.join(",");
            let form = qpairs(&[
                ("trackIds", &joined),
                ("onArtifactNotFound", "FAIL"),
                ("onDupes", "ADD"),
            ]);
            self.api_mutation(
                session,
                Method::POST,
                &format!("playlists/{id}/items"),
                &form,
            )
            .await?;
        }
        Ok(())
    }

    pub(crate) async fn remove_from_playlist(
        &self,
        session: &Session,
        playlist: &str,
        track: &str,
    ) -> Result<()> {
        let id = playlist_id(playlist)?;
        let target =
            track_id_of(track).ok_or_else(|| Error::Data("Invalid track to remove".into()))?;
        let mut positions = Vec::new();
        let mut offset = 0usize;
        let limit = 100usize;
        let mut use_items = false;
        loop {
            let offset_text = offset.to_string();
            let query = qpairs(&[("limit", "100"), ("offset", &offset_text)]);
            let endpoint = if use_items {
                format!("playlists/{id}/items")
            } else {
                format!("playlists/{id}/tracks")
            };
            let page = match self.catalog_get(session, &endpoint, &query).await {
                Ok(body) => body,
                Err(e) if !use_items && offset == 0 => {
                    use_items = true;
                    self.catalog_get(session, &format!("playlists/{id}/items"), &query)
                        .await
                        .map_err(|_| e)?
                }
                Err(e) => return Err(e),
            };
            let batch = mapping::rows(&page);
            for (i, row) in batch.iter().enumerate() {
                let inner = mapping::unwrap_item(row);
                if mapping::json_id(&inner["id"]).is_some_and(|tid| tid == target) {
                    positions.push(offset + i);
                }
            }
            let total = page["totalNumberOfItems"].as_u64().unwrap_or(0) as usize;
            offset += batch.len();
            if batch.len() < limit || (total > 0 && offset >= total) || offset >= 20_000 {
                break;
            }
        }
        positions.sort_unstable_by(|a, b| b.cmp(a));
        for position in positions {
            self.api_mutation(
                session,
                Method::DELETE,
                &format!("playlists/{id}/items/{position}"),
                &[],
            )
            .await?;
        }
        Ok(())
    }

    pub(crate) async fn delete_playlist(&self, session: &Session, playlist: &str) -> Result<()> {
        let id = playlist_id(playlist)?;
        self.api_mutation(session, Method::DELETE, &format!("playlists/{id}"), &[])
            .await
            .map(|_| ())
    }

    pub(crate) async fn lyrics(&self, session: &Session, track: &Track) -> Result<Lyrics> {
        let id = track_id_of(&track.uri)
            .or_else(|| safe_segment(&track.id).then(|| track.id.clone()))
            .ok_or_else(|| Error::Data("Track has no Tidal id".into()))?;
        let current = self.effective(session).await?;
        if current.access_token.is_empty() {
            return Err(Error::Auth("Sign in to Tidal to read lyrics".into()));
        }
        let query = qpairs(&[("countryCode", &country_or_us(&current.country_code))]);
        let urls = [
            format!("{API_V1}/tracks/{id}/lyrics"),
            format!("https://api.tidalhifi.com/v1/tracks/{id}/lyrics"),
        ];
        for url in urls {
            if let Ok(resp) = self
                .send_api(
                    &current,
                    Method::GET,
                    &url,
                    &query,
                    None,
                    &[("X-Tidal-Token", REFRESH_CLIENT_ID)],
                )
                .await
            {
                if resp.status().is_success() {
                    if let Ok(body) = response_json(resp).await {
                        if let Some(lyrics) = mapping::lyrics_from(&body, track.duration_ms)
                            .filter(|l| !l.lines.is_empty())
                        {
                            return Ok(lyrics);
                        }
                    }
                }
            }
        }
        Err(Error::Data("Tidal has no lyrics for this track".into()))
    }

    pub(crate) async fn download(
        &self,
        session: &Session,
        track: &Track,
        quality: Quality,
    ) -> Result<(Vec<u8>, &'static str, (u32, u32, u32))> {
        let id = if !track.id.is_empty() {
            track.id.clone()
        } else {
            track_id_of(&track.uri).ok_or_else(|| Error::Data("Track has no Tidal id".into()))?
        };
        let current = self.effective(session).await?;
        if current.access_token.is_empty() {
            return Err(Error::Auth("Sign in to Tidal to download tracks".into()));
        }
        let meta = self
            .catalog_get(session, &format!("tracks/{id}"), &[])
            .await
            .ok()
            .map(|body| mapping::track_meta_triplet(&body))
            .unwrap_or((0, 1, 0));
        let mut last_err = Error::Data("Tidal has no playable manifest for this track".into());
        for &tier in tiers(quality) {
            let (json, manifest_text) = match self.fetch_manifest(&current, &id, tier).await {
                Ok(got) => got,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            let mime = json["manifestMimeType"].as_str().unwrap_or("");
            let prefer_flac = tier.contains("LOSSLESS");
            let resolved = match parse_manifest(&manifest_text, mime, prefer_flac) {
                Ok(r) => r,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            match resolved {
                ResolvedManifest::Direct { url, ext, key_id } => {
                    match self.fetch_cdn_bytes(&url, &current.access_token).await {
                        Ok(bytes) => match key_id {
                            None => return Ok((bytes, ext, meta)),
                            Some(key) => match crypto::decrypt_track(&bytes, &key) {
                                Ok(plain) => return Ok((plain, ext, meta)),
                                Err(e) => last_err = e,
                            },
                        },
                        Err(e) => last_err = e,
                    }
                }
                ResolvedManifest::Dash(plan) => {
                    let mut combined = Vec::new();
                    let mut failed = None;
                    for url in plan.all_urls() {
                        match self.fetch_cdn_bytes(&url, &current.access_token).await {
                            Ok(part) => combined.extend_from_slice(&part),
                            Err(e) => {
                                failed = Some(e);
                                break;
                            }
                        }
                    }
                    if let Some(e) = failed {
                        last_err = e;
                        continue;
                    }
                    if plan.flac {
                        if let Some(flac) = mp4::fmp4_to_flac(&combined) {
                            return Ok((flac, "flac", meta));
                        }
                    }
                    return Ok((combined, "m4a", meta));
                }
            }
        }
        Err(last_err)
    }

    pub(crate) async fn stream(
        &self,
        session: &Session,
        track: &Track,
        quality: Quality,
    ) -> Result<StreamSpec> {
        let id = if !track.id.is_empty() {
            track.id.clone()
        } else {
            track_id_of(&track.uri).ok_or_else(|| Error::Data("Track has no Tidal id".into()))?
        };
        let current = self.effective(session).await?;
        if current.access_token.is_empty() {
            return Err(Error::Auth("Sign in to Tidal to stream tracks".into()));
        }
        let headers = vec![(
            "Authorization".to_string(),
            format!("Bearer {}", current.access_token),
        )];
        let mut last_err = Error::Data("Tidal has no streamable manifest for this track".into());
        for &tier in tiers(quality) {
            let (json, manifest_text) = match self.fetch_manifest(&current, &id, tier).await {
                Ok(got) => got,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            let mime = json["manifestMimeType"].as_str().unwrap_or("");
            let prefer_flac = tier.contains("LOSSLESS");
            match parse_manifest(&manifest_text, mime, prefer_flac) {
                Ok(ResolvedManifest::Direct {
                    url,
                    ext,
                    key_id: None,
                }) => {
                    return Ok(StreamSpec {
                        urls: vec![url],
                        headers,
                        ext: ext.to_string(),
                    });
                }
                Ok(ResolvedManifest::Direct { .. }) => {
                    last_err =
                        Error::Data("Encrypted Tidal streams cannot be played directly".into());
                }
                Ok(ResolvedManifest::Dash(plan)) => {
                    let urls = plan.all_urls();
                    if urls.is_empty() {
                        last_err = Error::Data("Tidal DASH manifest had no segments".into());
                        continue;
                    }
                    return Ok(StreamSpec {
                        urls,
                        headers,
                        ext: "m4a".into(),
                    });
                }
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }

    async fn remember(&self, session: &Session) {
        if !session.country_code.is_empty() {
            let mut country = self.country.lock().await;
            *country = session.country_code.clone();
        }
        let mut slot = self.session.lock().await;
        *slot = Some(session.clone());
    }

    async fn refresh_force(&self, session: &Session) -> Result<Session> {
        {
            let cached = self.session.lock().await;
            if let Some(c) = cached.as_ref() {
                if is_fresh(c)
                    && same_identity(c, session)
                    && c.access_token != session.access_token
                {
                    return Ok(c.clone());
                }
            }
        }
        if session.refresh_token.is_empty() {
            return Err(Error::Auth("Tidal session expired; sign in again".into()));
        }
        let basic =
            general_purpose::STANDARD.encode(format!("{REFRESH_CLIENT_ID}:{REFRESH_SECRET}"));
        let resp = self
            .http
            .post(TOKEN_URL)
            .header("Authorization", format!("Basic {basic}"))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_body_static(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", session.refresh_token.as_str()),
                ("client_id", REFRESH_CLIENT_ID),
                ("scope", SCOPE),
            ]))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(Error::Auth(format!(
                "Tidal token refresh failed (HTTP {})",
                status.as_u16()
            )));
        }
        let value: Value = resp.json().await?;
        let access_token = text(&value["access_token"])
            .ok_or_else(|| Error::Auth("Tidal refresh returned no access token".into()))?;
        let expires_in = value["expires_in"].as_f64().unwrap_or(3600.0) as i64;
        let claims = jwt_claims(&access_token);
        let refreshed = Session {
            access_token,
            refresh_token: text(&value["refresh_token"])
                .unwrap_or_else(|| session.refresh_token.clone()),
            expires_at: now_unix() + expires_in.max(60),
            user_id: if session.user_id.is_empty() {
                claims
                    .as_ref()
                    .and_then(|c| mapping::json_id(&c["uid"]))
                    .unwrap_or_default()
            } else {
                session.user_id.clone()
            },
            country_code: if session.country_code.is_empty() || session.country_code == "US" {
                claims
                    .as_ref()
                    .and_then(|c| text(&c["cc"]))
                    .unwrap_or_else(|| session.country_code.clone())
            } else {
                session.country_code.clone()
            },
        };
        self.remember(&refreshed).await;
        Ok(refreshed)
    }

    async fn effective(&self, session: &Session) -> Result<Session> {
        {
            let cached = self.session.lock().await;
            if let Some(c) = cached.as_ref() {
                if is_fresh(c)
                    && same_identity(c, session)
                    && (c.access_token != session.access_token || session.access_token.is_empty())
                {
                    return Ok(c.clone());
                }
            }
        }
        if is_fresh(session) {
            self.remember(session).await;
            return Ok(session.clone());
        }
        self.ensure_fresh(session).await
    }

    async fn fetch_account_info(&self, token: &str) -> Option<AccountInfo> {
        let mut info = AccountInfo {
            user_id: String::new(),
            country_code: String::new(),
            username: None,
            avatar_url: None,
        };
        if let Ok(resp) = self
            .http
            .get(format!("{API_V1}/sessions"))
            .bearer_auth(token)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<Value>().await {
                    info = sessions_info(&json);
                }
            }
        }
        if info.user_id.is_empty() || info.country_code.is_empty() || info.username.is_none() {
            if let Ok(resp) = self
                .http
                .get(format!("{OPENAPI_V2}/users/me"))
                .bearer_auth(token)
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(json) = resp.json::<Value>().await {
                        let extra = openapi_info(&json);
                        if info.user_id.is_empty() {
                            info.user_id = extra.user_id;
                        }
                        if info.country_code.is_empty() {
                            info.country_code = extra.country_code;
                        }
                        if info.username.is_none() {
                            info.username = extra.username;
                        }
                        if info.avatar_url.is_none() {
                            info.avatar_url = extra.avatar_url;
                        }
                    }
                }
            }
        }
        if info.user_id.is_empty() && info.country_code.is_empty() {
            None
        } else {
            Some(info)
        }
    }

    async fn country_for(&self, session: &Session) -> String {
        if !session.country_code.is_empty() {
            return session.country_code.clone();
        }
        let cached = self.country.lock().await.clone();
        country_or_us(&cached)
    }

    async fn send_api(
        &self,
        session: &Session,
        method: Method,
        url: &str,
        query: &[(String, String)],
        form: Option<&[(String, String)]>,
        headers: &[(&str, &str)],
    ) -> Result<reqwest::Response> {
        let current = self.effective(session).await?;
        if current.access_token.is_empty() {
            return Err(Error::Auth("Sign in to Tidal first".into()));
        }
        let build = |token: &str| {
            let mut req = self.http.request(method.clone(), url).bearer_auth(token);
            if !query.is_empty() {
                req = req.query(query);
            }
            if let Some(fields) = form {
                req = req
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .body(form_body(fields));
            }
            for (key, value) in headers {
                req = req.header(*key, *value);
            }
            req
        };
        let first = build(&current.access_token).send().await?;
        if first.status() != StatusCode::UNAUTHORIZED {
            return Ok(first);
        }
        let refreshed = self.refresh_force(&current).await?;
        Ok(build(&refreshed.access_token).send().await?)
    }

    async fn client_credentials_token(&self) -> Result<String> {
        let now = now_unix();
        if let Some((token, exp)) = self.client_token.lock().await.as_ref() {
            if *exp > now + 60 {
                return Ok(token.clone());
            }
        }
        let basic =
            general_purpose::STANDARD.encode(format!("{CATALOG_CLIENT_ID}:{CATALOG_SECRET}"));
        let resp = self
            .http
            .post(TOKEN_URL)
            .header("Authorization", format!("Basic {basic}"))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_body_static(&[
                ("grant_type", "client_credentials"),
                ("client_id", CATALOG_CLIENT_ID),
            ]))
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(Error::Http {
                status: status.as_u16(),
                body: "Tidal client token refused".into(),
            });
        }
        let value: Value = resp.json().await?;
        let token = text(&value["access_token"])
            .ok_or_else(|| Error::Auth("Tidal returned no client token".into()))?;
        let expires_in = value["expires_in"].as_i64().unwrap_or(3600).max(60);
        *self.client_token.lock().await = Some((token.clone(), now + expires_in));
        Ok(token)
    }

    async fn catalog_get(
        &self,
        session: &Session,
        path: &str,
        params: &[(String, String)],
    ) -> Result<Value> {
        let mut query = params.to_vec();
        if !query.iter().any(|(k, _)| k == "countryCode") {
            let cc = self.country_for(session).await;
            query.push(("countryCode".into(), cc));
        }
        let url = api_url(path);
        if !session.access_token.is_empty() || !session.refresh_token.is_empty() {
            match self
                .send_api(session, Method::GET, &url, &query, None, &[])
                .await
            {
                Ok(resp) if resp.status().is_success() => return response_json(resp).await,
                Ok(resp) => {
                    let status = resp.status();
                    if status != StatusCode::FORBIDDEN && status != StatusCode::UNAUTHORIZED {
                        return response_json(resp).await;
                    }
                }
                Err(e) if matches!(&e, Error::Network(_) | Error::Io(_)) => return Err(e),
                Err(_) => {}
            }
        }
        for attempt in 0..2 {
            let token = self.client_credentials_token().await?;
            let resp = self
                .http
                .get(&url)
                .query(&query)
                .bearer_auth(&token)
                .send()
                .await?;
            if resp.status() == StatusCode::UNAUTHORIZED || resp.status() == StatusCode::FORBIDDEN {
                if attempt == 0 {
                    *self.client_token.lock().await = None;
                    continue;
                }
            }
            return response_json(resp).await;
        }
        Err(Error::Auth("Tidal catalog token was refused".into()))
    }

    async fn api_mutation(
        &self,
        session: &Session,
        method: Method,
        path: &str,
        form: &[(String, String)],
    ) -> Result<Value> {
        let url = api_url(path);
        let resp = self
            .send_api(
                session,
                method,
                &url,
                &[],
                (!form.is_empty()).then_some(form),
                &[],
            )
            .await?;
        response_json(resp).await
    }

    async fn paged_user_collection(&self, session: &Session, path: &str) -> Result<Vec<Value>> {
        let mut all = Vec::new();
        let mut offset = 0usize;
        loop {
            let offset_text = offset.to_string();
            let query = qpairs(&[("limit", "100"), ("offset", &offset_text)]);
            let resp = self
                .send_api(session, Method::GET, &api_url(path), &query, None, &[])
                .await?;
            let page = response_json(resp).await?;
            let batch = list(&page["items"]);
            let got = batch.len();
            all.extend(batch.iter().cloned());
            let total = page["totalNumberOfItems"].as_u64().unwrap_or(0) as usize;
            offset += got;
            if got < 100 || (total > 0 && offset >= total) || offset >= 10_000 {
                break;
            }
        }
        Ok(all)
    }

    async fn require_user_id(&self, session: &Session) -> Result<String> {
        let current = self.effective(session).await?;
        if !current.user_id.is_empty() {
            return Ok(current.user_id);
        }
        if let Some(info) = self.fetch_account_info(&current.access_token).await {
            if !info.user_id.is_empty() {
                let mut updated = current;
                updated.user_id = info.user_id;
                if !info.country_code.is_empty() {
                    updated.country_code = info.country_code;
                }
                self.remember(&updated).await;
                return Ok(updated.user_id);
            }
        }
        Err(Error::Auth("Tidal user id is unknown".into()))
    }

    async fn fetch_manifest(
        &self,
        session: &Session,
        id: &str,
        tier: &str,
    ) -> Result<(Value, String)> {
        let query = qpairs(&[
            ("countryCode", &self.country_for(session).await),
            ("limit", "100"),
            ("audioquality", tier),
            ("playbackmode", "STREAM"),
            ("assetpresentation", "FULL"),
        ]);
        let url = format!("{API_V1}/tracks/{id}/playbackinfopostpaywall");
        let resp = self
            .send_api(session, Method::GET, &url, &query, None, &[])
            .await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;
        if !status.is_success() {
            return Err(http_error(status, &String::from_utf8_lossy(&bytes)));
        }
        let json: Value = serde_json::from_slice(&bytes)?;
        let encoded = text(&json["manifest"])
            .ok_or_else(|| Error::Data("Tidal playback answer has no manifest".into()))?;
        let decoded = general_purpose::STANDARD
            .decode(&encoded)
            .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(&encoded))
            .map_err(|_| Error::Data("Invalid base64 in Tidal manifest".into()))?;
        let manifest_text = String::from_utf8(decoded)
            .map_err(|_| Error::Data("Tidal manifest is not UTF-8".into()))?;
        Ok((json, manifest_text))
    }

    async fn fetch_cdn_bytes(&self, url: &str, token: &str) -> Result<Vec<u8>> {
        let resp = self.http.get(url).bearer_auth(token).send().await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;
        if !status.is_success() {
            return Err(http_error(status, &String::from_utf8_lossy(&bytes)));
        }
        Ok(bytes.to_vec())
    }
}

fn session_from_raw_token(raw: &str, now: i64) -> Result<Session> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(char::is_whitespace) {
        return Err(Error::Auth("Invalid Tidal access token".into()));
    }
    let claims = jwt_claims(raw);
    Ok(Session {
        access_token: raw.to_owned(),
        refresh_token: String::new(),
        expires_at: claims
            .as_ref()
            .and_then(|c| epoch_seconds(&c["exp"]))
            .unwrap_or(now + 3600),
        user_id: claims
            .as_ref()
            .and_then(|c| mapping::json_id(&c["uid"]))
            .unwrap_or_default(),
        country_code: claims
            .as_ref()
            .and_then(|c| text(&c["cc"]))
            .unwrap_or_else(|| "US".into()),
    })
}

fn country_or_us(cc: &str) -> String {
    if cc.is_empty() {
        "US".into()
    } else {
        cc.to_owned()
    }
}

fn playlist_id(playlist: &str) -> Result<String> {
    let raw = playlist
        .strip_prefix(SCHEME)
        .and_then(|r| r.strip_prefix("playlist:"))
        .unwrap_or(playlist);
    if safe_segment(raw) {
        Ok(raw.to_owned())
    } else {
        Err(Error::Data("Invalid Tidal playlist id".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn percent_encoding_is_rfc3986_and_round_trips() {
        assert_eq!(
            pct_encode("https://tidal.com/android/login/auth"),
            "https%3A%2F%2Ftidal.com%2Fandroid%2Flogin%2Fauth"
        );
        assert_eq!(pct_encode("r_usr w_usr+w_sub"), "r_usr%20w_usr%2Bw_sub");
        assert_eq!(pct_encode("AZaz09-._~"), "AZaz09-._~");
        let tricky = "Café & beats? x=1+2/ü";
        assert_eq!(pct_decode(&pct_encode(tricky)), tricky);
        assert_eq!(pct_decode("a+b%2Bc%ZZ"), "a b+c%ZZ");
    }

    #[test]
    fn pkce_matches_rfc7636_vector_and_builds_authorize_url() {
        assert_eq!(
            s256_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let (url, verifier) = Tidal::pkce_authorize_url();
        assert_ne!(Tidal::pkce_authorize_url().1, verifier);
        assert_eq!(
            general_purpose::URL_SAFE_NO_PAD
                .decode(&verifier)
                .unwrap()
                .len(),
            32
        );
        assert!(url.starts_with("https://login.tidal.com/authorize?response_type=code&redirect_uri=https%3A%2F%2Ftidal.com%2Fandroid%2Flogin%2Fauth&client_id=6BDSRdpK9hqEBTgU&scope=r_usr%2Bw_usr%2Bw_sub&code_challenge_method=S256&code_challenge="));
        assert!(url.contains(&format!(
            "&code_challenge={}&appMode=android&lang=en_US",
            s256_challenge(&verifier)
        )));
    }

    #[test]
    fn redirect_code_handles_query_fragment_and_percent_encoding() {
        assert_eq!(
            Tidal::parse_redirect_code(
                "https://tidal.com/android/login/auth?code=abc%2B123&state=s"
            )
            .as_deref(),
            Some("abc+123")
        );
        assert_eq!(
            Tidal::parse_redirect_code(
                "https://tidal.com/android/login/auth?state=s#code=frag%20code"
            )
            .as_deref(),
            Some("frag code")
        );
        assert_eq!(
            Tidal::parse_redirect_code(
                "https://tidal.com/android/login/auth#state=x&code=zz&foo=bar"
            )
            .as_deref(),
            Some("zz")
        );
        assert_eq!(
            Tidal::parse_redirect_code("https://tidal.com/android/login/auth?code=&state=s"),
            None
        );
        assert_eq!(
            Tidal::parse_redirect_code("https://tidal.com/android/login/auth?other=1"),
            None
        );
    }

    #[test]
    fn session_json_jwt_claims_and_legacy_expiry_shapes() {
        let payload = json!({ "exp": 1_900_000_000i64, "uid": 987654, "cc": "AR" });
        let jwt = format!(
            "{}.{}.sig",
            general_purpose::URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256"}"#),
            general_purpose::URL_SAFE_NO_PAD.encode(payload.to_string())
        );

        let from_jwt = session_from_raw_token(&jwt, 1_000).unwrap();
        assert_eq!(from_jwt.user_id, "987654");
        assert_eq!(from_jwt.country_code, "AR");
        assert_eq!(from_jwt.expires_at, 1_900_000_000);

        let legacy =
            json!({ "access_token": jwt, "refresh_token": "r1", "expiry_time": 1_850_000_000i64 });
        let parsed = Session::from_login(&legacy.to_string()).unwrap();
        assert_eq!(parsed.expires_at, 1_850_000_000);
        assert_eq!(parsed.user_id, "987654");
        assert_eq!(parsed.country_code, "AR");
        assert_eq!(
            serde_json::from_str::<Session>(&serde_json::to_string(&parsed).unwrap()).unwrap(),
            parsed
        );

        let rel = Session::from_login(&json!({ "access_token": "opaque-token", "expires_in": 600, "user_id": "12", "country_code": "BR" }).to_string()).unwrap();
        assert_eq!(rel.expires_at, now_unix() + 600);
        assert_eq!(rel.user_id, "12");
        assert_eq!(rel.country_code, "BR");

        assert!(Session::from_login("not json token").is_none());
        assert!(Session::from_login(&json!({ "refresh_token": "only" }).to_string()).is_none());
    }

    #[test]
    fn quality_ladders_and_manifest_parsing_cover_direct_and_dash() {
        assert_eq!(
            tiers(Quality::Lossless),
            &["HI_RES_LOSSLESS", "LOSSLESS", "HIGH"]
        );
        assert_eq!(tiers(Quality::High), &["HIGH", "LOW"]);
        assert_eq!(tiers(Quality::Standard), &["LOW", "HIGH"]);

        let clear = json!({ "codecs": "flac", "encryptionType": "NONE", "urls": ["https://cdn.test/a.flac"] }).to_string();
        match parse_manifest(&clear, "application/json", true).unwrap() {
            ResolvedManifest::Direct { url, ext, key_id } => {
                assert_eq!(url, "https://cdn.test/a.flac");
                assert_eq!(ext, "flac");
                assert!(key_id.is_none());
            }
            _ => panic!("expected direct manifest"),
        }
        let encrypted = json!({ "codecs": "flac", "encryptionType": "AES128", "keyId": "abc", "urls": ["https://cdn.test/e.bin"] }).to_string();
        match parse_manifest(&encrypted, "application/json", true).unwrap() {
            ResolvedManifest::Direct { key_id, ext, .. } => {
                assert_eq!(ext, "flac");
                assert_eq!(key_id.as_deref(), Some("abc"));
            }
            _ => panic!("expected direct manifest"),
        }
        let missing_key = json!({ "codecs": "flac", "encryptionType": "AES128", "urls": ["https://cdn.test/e.bin"] }).to_string();
        assert!(parse_manifest(&missing_key, "application/json", true).is_err());
        let m4a = json!({ "codecs": "mp4a.40.2", "urls": ["https://cdn.test/a.m4a"] }).to_string();
        match parse_manifest(&m4a, "application/json", false).unwrap() {
            ResolvedManifest::Direct { ext, .. } => assert_eq!(ext, "m4a"),
            _ => panic!("expected m4a"),
        }
        let dash = "<MPD><Period><AdaptationSet><Representation id=\"a\" bandwidth=\"1\" codecs=\"flac\"><SegmentTemplate initialization=\"i\" media=\"m\"/></Representation></AdaptationSet></Period></MPD>";
        assert!(matches!(
            parse_manifest(dash, "application/dash+xml", true),
            Ok(ResolvedManifest::Dash(_))
        ));
    }

    #[test]
    fn uri_helpers_suggestions_and_safety_checks() {
        assert_eq!(track_id_of("tidal:track:123"), Some("123".into()));
        assert_eq!(track_id_of("456"), Some("456".into()));
        assert_eq!(track_id_of("tidal:album:789"), None);
        assert_eq!(
            playlist_id("tidal:playlist:00000000-1111-2222-3333-444444444444").unwrap(),
            "00000000-1111-2222-3333-444444444444"
        );
        assert!(playlist_id("../bad").is_err());
        assert_eq!(address_parts("tidal:track:42"), Some(("track", "42")));

        let suggestions = json!({ "items": ["Midnight City", "midnight city", { "query": "M83" }], "groups": [{ "items": [{ "title": "Someone Else" }] }] });
        assert_eq!(
            suggestion_queries(&suggestions, ""),
            vec!["midnight city", "m83", "someone else"]
        );
    }
    #[test]
    fn oauth_basic_headers_match_protocol_credentials() {
        let refresh =
            general_purpose::STANDARD.encode(format!("{REFRESH_CLIENT_ID}:{REFRESH_SECRET}"));
        assert_eq!(
            refresh,
            "bHczdlI2R0UxdnROQnNqdjpZOHRJcHFLSnhzOUJFSXdZcjBJOWJTYk1XRHNvZ1hKeDlMYU4zbUNId0Q0PQ=="
        );
        let catalog =
            general_purpose::STANDARD.encode(format!("{CATALOG_CLIENT_ID}:{CATALOG_SECRET}"));
        assert_eq!(
            catalog,
            "TjZXejdmWk84UFR0OFE1ZTpBUEVTSk1qdklZMGZ4UzdRRmlZcVZNcTBJRUNiY3o3YW9uOUE0cHlHWjI4PQ=="
        );
    }

    #[test]
    fn form_bodies_and_encryption_key_fallback_encode_exactly() {
        assert_eq!(
            form_body_static(&[("scope", "r_usr w_usr w_sub"), ("refresh_token", "a+b/c=")]),
            "scope=r_usr+w_usr+w_sub&refresh_token=a%2Bb%2Fc%3D"
        );
        let fields = qpairs(&[("a b", "1+2")]);
        assert_eq!(form_body(&fields), "a+b=1%2B2");
        let manifest = json!({ "codecs": "flac", "encryptionType": "AES128", "encryptionKey": "keydata", "urls": ["https://cdn.test/x"] }).to_string();
        match parse_manifest(&manifest, "application/json", true).unwrap() {
            ResolvedManifest::Direct { key_id, .. } => {
                assert_eq!(key_id.as_deref(), Some("keydata"))
            }
            _ => panic!("expected direct"),
        }
    }

    fn assert_send<T: Send>(_: T) {}

    #[test]
    fn every_contract_method_resolves_and_futures_are_send() {
        fn from_login_typecheck(login: &str) -> Option<Session> {
            Session::from_login(login)
        }
        fn pkce_typecheck() -> (String, String) {
            Tidal::pkce_authorize_url()
        }
        fn redirect_typecheck(url: &str) -> Option<String> {
            Tidal::parse_redirect_code(url)
        }
        assert_eq!(from_login_typecheck("{}"), None);
        assert_eq!(pkce_typecheck().1.len(), 43);
        assert_eq!(
            redirect_typecheck("https://tidal.com/?code=k").as_deref(),
            Some("k")
        );
        assert_eq!(SCHEME, "tidal:");

        let t = Tidal::new(reqwest::Client::new());
        let s = Session::default();
        let tr = Track::default();
        assert_send(t.exchange_code("c", "v"));
        assert_send(t.import_token("tok"));
        assert_send(t.ensure_fresh(&s));
        assert_send(t.session_snapshot());
        assert_send(t.sign_in_session(&s));
        assert_send(t.profile(&s));
        assert_send(t.search(&s, "q"));
        assert_send(t.page(&s, "home"));
        assert_send(t.browse(&s));
        assert_send(t.new_albums(&s));
        assert_send(t.sheet(&s, "tidal:track:1"));
        assert_send(t.tracks(&s, &[]));
        assert_send(t.radio(&s, "tidal:track:1"));
        assert_send(t.library(&s));
        assert_send(t.liked(&s));
        assert_send(t.save(&s, "tidal:track:1", true));
        assert_send(t.create_playlist(&s, "n", "d", true));
        assert_send(t.rename_playlist(&s, "tidal:playlist:u", "n", "d"));
        assert_send(t.add_to_playlist(&s, "u", &[]));
        assert_send(t.remove_from_playlist(&s, "u", "1"));
        assert_send(t.delete_playlist(&s, "u"));
        assert_send(t.lyrics(&s, &tr));
        assert_send(t.download(&s, &tr, Quality::Lossless));
        assert_send(t.stream(&s, &tr, Quality::High));
    }
}
