//! Deezer, asked as its own site asks: the catalog for anybody, and the library of whoever signed in.
//!
//! The audio is not here. Deezer ciphers it with a key that only its own player has, so [`crate::deck`] has that player
//! play it, and nothing reads it.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::NaiveDate;
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::models::{Category, Found, Item, Kind, LibraryEntry, LyricLine, Lyrics, Profile, Section, Sheet, Track};
use crate::parse::{id, list, text};
use crate::{BROWSER, Engine, Error, Result, now_ms};

pub const SCHEME: &str = "deezer:";
/// What is told when Deezer refuses the saved login.
pub const LOGIN_ENDED: &str = "Deezer ended this login. Sign in again.";
const GATE: &str = "https://www.deezer.com/ajax/gw-light.php";
/// Where the site puts the picture that a user chooses.
const UPLOAD: &str = "https://upload.deezer.com/";
/// Its catalog for everyone, which asks for no account.
const CATALOG: &str = "https://api.deezer.com";
/// All of a list, in one answer.
const MOST: usize = 10_000;
const HISTORY: usize = 100;
/// The version of the pages this knows, and what it shows of each kind of shelf.
const PAGES: &str = "2.5";
const SHELVES: [&str; 7] = ["filterable-grid", "grid", "horizontal-grid", "horizontal-list", "large-card", "long-card-horizontal-grid", "slideshow"];
/// Where the artists are chosen, as Deezer calls it: by somebody who already has an account.
const CHOOSING: &str = "improve";
/// For how many days an album is new.
const NEW: i64 = 14;
/// Of how many artists the new albums are looked for, and of how many at the same time.
// shortcut: those who follow more artists hear only of the last ones they added, raise it if Deezer takes more requests.
const FOLLOWED: usize = 200;
/// How many searches are proposed for some words.
const QUERIES: usize = 3;
/// Who makes the playlist of an artist.
const EDITOR: &str = "Deezer Artist Editor";
const TOGETHER: usize = 4;
const CARDS: [&str; 7] = ["album", "artist", "channel", "flow", "playlist", "smarttracklist", "track"];

/// What is kept of whoever signed in.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// The cookie of its site with that name, which lasts for months. Empty without an account.
    pub arl: String,
    pub profile: Option<Profile>,
    /// Track ids.
    pub favorites: BTreeSet<String>,
    /// Newest first.
    pub history: Vec<Track>,
}

impl Account {
    fn heard(&mut self, track: Track) {
        self.history.retain(|played| played.uri != track.uri);
        self.history.insert(0, track);
        self.history.truncate(HISTORY);
    }
}

pub struct State {
    /// Held while Deezer opens one, so callers queue behind it.
    visit: tokio::sync::Mutex<Option<Visit>>,
    arl: watch::Sender<String>,
    /// The address of the user's picture. Empty without one.
    avatar: watch::Sender<String>,
}

impl State {
    pub fn new(saved: &Account) -> Self {
        let avatar = saved.profile.as_ref().and_then(|profile| profile.avatar_url.clone()).unwrap_or_default();
        Self { visit: tokio::sync::Mutex::default(), arl: watch::Sender::new(saved.arl.clone()), avatar: watch::Sender::new(avatar) }
    }
}

/// What Deezer gives a browser that opens its site. Its token is only good with its cookies.
#[derive(Clone)]
struct Visit {
    token: String,
    cookies: String,
    /// What an upload goes with.
    session: String,
    referer: String,
    /// Nobody without a login, or with one that ended.
    user: Option<User>,
}

#[derive(Clone)]
struct User {
    profile: Profile,
    /// The playlist that its liked songs also are.
    loved: String,
}

/// An id, which comes as a text or as a number. 0 is none.
fn word(value: &Value) -> Option<String> {
    text(value).or_else(|| value.as_i64().map(|number| number.to_string())).filter(|id| id != "0")
}

/// The kind of a picture that Deezer takes, by how it begins.
fn image_type(picture: &[u8]) -> Option<&'static str> {
    if picture.starts_with(b"\xff\xd8\xff") {
        return Some("jpeg");
    }
    picture.starts_with(b"\x89PNG\r\n\x1a\n").then_some("png")
}

fn number(value: &Value) -> u64 {
    word(value).and_then(|digits| digits.parse().ok()).unwrap_or(0)
}

/// `kind` is `cover`, `artist`, `playlist`, `user` or `misc`.
fn picture(kind: &str, name: &Value) -> Option<String> {
    Some(format!("https://cdn-images.dzcdn.net/images/{kind}/{}/500x500-000000-80-0-0.jpg", text(name)?))
}

/// Epoch milliseconds of a time such as `2026-12-18 14:18:26`.
fn millis(value: &Value) -> u64 {
    let time = value.as_str().and_then(|text| chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").ok());
    time.map_or(0, |time| time.and_utc().timestamp_millis().max(0) as u64)
}

fn track(data: &Value) -> Option<Track> {
    let id = word(&data["SNG_ID"])?;
    let title = text(&data["SNG_TITLE"])?;
    // Such as "(Live)", apart from the title.
    let name = match text(&data["VERSION"]).filter(|version| !title.contains(version.as_str())) {
        Some(version) if version.starts_with(['(', '[', '-']) => format!("{title} {version}"),
        Some(version) => format!("{title} ({version})"),
        None => title,
    };
    let artists: Vec<_> = list(&data["ARTISTS"]).iter().filter_map(|artist| artist["ART_NAME"].as_str()).collect();
    let rights = &data["RIGHTS"];
    // Where a song is not in this country, the one that Deezer plays in its place comes with it.
    let playable = rights.is_null()
        || ["STREAM_ADS_AVAILABLE", "STREAM_SUB_AVAILABLE"].iter().any(|right| rights[*right] == true)
        || word(&data["FALLBACK"]["SNG_ID"]).is_some();
    Some(Track {
        uri: format!("{SCHEME}track:{id}"),
        id,
        name,
        artist: if artists.is_empty() { text(&data["ART_NAME"]).unwrap_or_default() } else { artists.join(", ") },
        artist_uri: word(&data["ART_ID"]).map(|id| format!("{SCHEME}artist:{id}")),
        album: text(&data["ALB_TITLE"]).unwrap_or_default(),
        album_uri: word(&data["ALB_ID"]).map(|id| format!("{SCHEME}album:{id}")),
        cover_url: picture("cover", &data["ALB_PICTURE"]),
        duration_ms: number(&data["DURATION"]) * 1000,
        playable,
        explicit: number(&data["EXPLICIT_LYRICS"]) == 1,
        ..Track::default()
    })
}

fn tracks(songs: &Value) -> Vec<Track> {
    list(&songs["data"]).iter().filter_map(track).collect()
}

fn item(data: &Value) -> Option<Item> {
    let (kind, what, name, cover_url, subtitle) = match data["__TYPE__"].as_str()? {
        "song" => return track(data).map(Item::from),
        "artist" => (Kind::Artist, "artist:", &data["ART_NAME"], picture("artist", &data["ART_PICTURE"]), &Value::Null),
        "album" => (Kind::Album, "album:", &data["ALB_TITLE"], picture("cover", &data["ALB_PICTURE"]), &data["ART_NAME"]),
        "playlist" => {
            let cover = picture(data["PICTURE_TYPE"].as_str().unwrap_or("playlist"), &data["PLAYLIST_PICTURE"]);
            (Kind::Playlist, "playlist:", &data["TITLE"], cover, &data["PARENT_USERNAME"])
        }
        _ => return None,
    };
    let id = word(&data[match kind { Kind::Artist => "ART_ID", Kind::Album => "ALB_ID", _ => "PLAYLIST_ID" }])?;
    let subtitle = text(subtitle).unwrap_or_default();
    // All of it or a part.
    let explicit = matches!(number(&data["EXPLICIT_ALBUM_CONTENT"]["EXPLICIT_LYRICS_STATUS"]), 1 | 4);
    Some(Item { uri: format!("{SCHEME}{what}{id}"), name: text(name)?, subtitle, cover_url, kind, track: None, explicit })
}

/// The albums of an artist that came out in the days before this one, each with its own. Not what was put out again, nor
/// what is only announced.
fn new_albums(rows: &Value, today: NaiveDate) -> Vec<(NaiveDate, Item)> {
    let day = |value: &Value| NaiveDate::parse_from_str(value.as_str()?, "%Y-%m-%d").ok();
    let new = |album: &Value| {
        let (first, here) = (day(&album["ORIGINAL_RELEASE_DATE"])?, day(&album["DIGITAL_RELEASE_DATE"])?);
        let is_new = here <= today && (today - first).num_days() < NEW;
        // Neither singles, which have other types, nor those of others where the artist only sings.
        (is_new && number(&album["TYPE"]) == 1 && number(&album["ROLE_ID"]) == 0).then(|| Some((here, item(album)?)))?
    };
    list(&rows["data"]).iter().filter_map(new).collect()
}

fn items(rows: &Value) -> Vec<Item> {
    list(&rows["data"]).iter().filter_map(item).collect()
}

/// What Deezer is sure that was meant, and the playlist that it makes for each artist, if it is one. Anybody can call theirs
/// the same.
fn sure(words: &str, page: &Value, playlists: &Value) -> Vec<Item> {
    let top = list(&page["TOP_RESULT"]).iter().find_map(item);
    // It does not always say so of an artist whose name is all that was written.
    let same = || items(&page["ARTIST"]).into_iter().next().filter(|artist| artist.name.to_lowercase() == words.to_lowercase());
    let mut all: Vec<_> = top.or_else(same).into_iter().collect();
    if let Some(name) = all.first().filter(|top| top.kind == Kind::Artist).map(|top| format!("100% {}", top.name).to_lowercase()) {
        all.extend(items(playlists).into_iter().find(|list| list.subtitle == EDITOR && list.name.to_lowercase() == name));
    }
    all
}

/// The first of what Deezer proposes to search, with what goes on with the words before what only looks like them.
fn queries(words: &str, answer: &Value) -> Vec<String> {
    let words = words.to_lowercase();
    let mut all: Vec<String> = Vec::new();
    for query in list(&answer["SUGGESTION"]).iter().filter_map(|query| query["QUERY"].as_str()) {
        // An artist and one of their songs come with a dash between them.
        let query = query.to_lowercase().replace(" – ", " ");
        if !all.contains(&query) {
            all.push(query);
        }
    }
    all.sort_by_key(|query| !query.starts_with(&words));
    all.truncate(QUERIES);
    all
}

/// What a page has on a shelf. Those made for the user are only known by their card.
fn card(card: &Value) -> Option<Item> {
    let made = match card["type"].as_str()? {
        "flow" => "flow",
        "smarttracklist" => "mix",
        _ => {
            let item = item(&card["data"])?;
            let about = text(&card["description"]).filter(|_| item.subtitle.is_empty() && item.kind == Kind::Playlist);
            return Some(Item { subtitle: about.unwrap_or_else(|| item.subtitle.clone()), ..item });
        }
    };
    let name = text(&card["title"])?;
    let first = &card["pictures"][0];
    Some(Item {
        uri: format!("{SCHEME}{made}:{}", word(&card["id"])?),
        subtitle: text(&card["subtitle"]).filter(|about| *about != name).unwrap_or_default(),
        cover_url: picture(first["type"].as_str().unwrap_or("cover"), &first["md5"]),
        kind: Kind::Playlist,
        track: None,
        explicit: false,
        name,
    })
}

/// The artists that Deezer offers to choose from.
fn offered(artists: &Value) -> Vec<Item> {
    let artist = |data: &Value| {
        let art = &data["ART_PICTURE"];
        Some(Item {
            uri: format!("{SCHEME}artist:{}", word(&data["ART_ID"])?),
            name: text(&data["ART_NAME"])?,
            subtitle: String::new(),
            cover_url: picture(art["type"].as_str().unwrap_or("artist"), &art["md5"]),
            kind: Kind::Artist,
            track: None,
            explicit: false,
        })
    };
    list(artists).iter().filter_map(artist).collect()
}

/// How the genres of the catalog are told from those that Deezer offers.
const OPEN: &str = "open-";

/// The genres that Deezer offers and then the rest of its catalog, each name once. The one of id 0 is all of them.
fn with_catalog(mut offered: Vec<(String, String)>, catalog: &[Value]) -> Vec<(String, String)> {
    for genre in catalog {
        let (Some(id), Some(name)) = (word(&genre["id"]), text(&genre["name"])) else { continue };
        if id != "0" && !offered.iter().any(|(_, known)| known.to_lowercase() == name.to_lowercase()) {
            offered.push((format!("{OPEN}{id}"), name));
        }
    }
    offered
}

/// Artists as the catalog writes them.
fn cataloged(artists: &[Value]) -> Vec<Item> {
    let artist = |data: &Value| {
        Some(Item {
            uri: format!("{SCHEME}artist:{}", word(&data["id"])?),
            name: text(&data["name"])?,
            subtitle: String::new(),
            cover_url: text(&data["picture_big"]),
            kind: Kind::Artist,
            track: None,
            explicit: false,
        })
    };
    artists.iter().filter_map(artist).collect()
}

fn sections(page: &Value) -> Vec<Section> {
    let sections = list(&page["sections"]).iter().map(|shelf| Section {
        title: text(&shelf["title"]).unwrap_or_default(),
        items: list(&shelf["items"]).iter().filter_map(card).collect(),
    });
    sections.filter(|section| !section.items.is_empty()).collect()
}

fn category(card: &Value) -> Option<Category> {
    let linked = [&card["pictures"][0], &card["image_linked_item"]].into_iter().find(|picture| picture["md5"].is_string());
    let color = card["background_color"].as_str().and_then(|color| u32::from_str_radix(color.strip_prefix('#')?, 16).ok());
    Some(Category {
        uri: format!("{SCHEME}page:{}", text(&card["data"]["slug"])?),
        name: text(&card["title"])?,
        cover_url: linked.and_then(|linked| picture(linked["type"].as_str()?, &linked["md5"])),
        color: color.unwrap_or(0),
    })
}

fn lyrics(answer: &Value) -> Option<Lyrics> {
    let timed = list(&answer["LYRICS_SYNC_JSON"]).iter().filter(|line| line["milliseconds"].is_string() || line["milliseconds"].is_u64());
    // A pause is a line without words, and without a time.
    let mut lines: Vec<_> = timed
        .map(|line| {
            let start_ms = number(&line["milliseconds"]);
            LyricLine { start_ms, end_ms: start_ms + number(&line["duration"]), words: text(&line["line"]).unwrap_or_default() }
        })
        .collect();
    let synced = !lines.is_empty();
    if !synced {
        let plain = answer["LYRICS_TEXT"].as_str()?.lines().map(str::trim).filter(|line| !line.is_empty());
        lines = plain.map(|line| LyricLine { start_ms: 0, end_ms: 0, words: line.to_owned() }).collect();
    }
    Some(Lyrics { synced, lines })
}

/// The song that Deezer's operations on playlists take, and a place that they do not look at.
fn entry(uri: &str) -> Value {
    json!([id(uri), 0])
}

fn counted(songs: usize) -> String {
    format!("{songs} {}", if songs == 1 { "song" } else { "songs" })
}

impl From<Track> for Item {
    fn from(track: Track) -> Self {
        Self {
            uri: track.uri.clone(),
            name: track.name.clone(),
            subtitle: track.artist.clone(),
            cover_url: track.cover_url.clone(),
            kind: Kind::Track,
            explicit: track.explicit,
            track: Some(track),
        }
    }
}

impl Engine {
    /// One operation as Deezer's site sends it. `more` goes in the address.
    async fn knock(&self, visit: &Visit, operation: &str, more: &[(&str, &str)], body: &Value) -> Result<reqwest::Response> {
        let ask = self.http.post(GATE).query(&[("method", operation), ("input", "3"), ("api_version", "1.0"), ("api_token", &visit.token)]);
        let ask = ask.query(more).header("User-Agent", BROWSER).header("Accept-Language", &self.config.language);
        Ok(ask.header("Cookie", &visit.cookies).json(body).send().await?.error_for_status()?)
    }

    async fn enter(&self, arl: &str) -> Result<Visit> {
        let cookies = if arl.is_empty() { String::new() } else { format!("arl={arl}") };
        let mut visit = Visit { token: String::new(), cookies, session: String::new(), referer: String::new(), user: None };
        let answer = self.knock(&visit, "deezer.getUserData", &[], &json!({})).await?;
        let given = answer.headers().get_all("set-cookie").iter().filter_map(|cookie| cookie.to_str().ok()?.split(';').next());
        if let Some(session) = given.filter(|cookie| cookie.starts_with("sid=")).last() {
            visit.cookies = format!("{session}; {}", visit.cookies);
        }
        let answer: Value = answer.json().await?;
        let user = &answer["results"]["USER"];
        visit.token = text(&answer["results"]["checkForm"]).ok_or_else(|| Error::Data("Deezer did not open".into()))?;
        visit.session = text(&answer["results"]["SESSION_ID"]).unwrap_or_default();
        visit.referer = text(&answer["results"]["SETTING_REFERER_UPLOAD"]).unwrap_or_default();
        visit.user = word(&user["USER_ID"]).map(|id| User {
            profile: Profile { name: text(&user["BLOG_NAME"]).unwrap_or_else(|| id.clone()), avatar_url: picture("user", &user["USER_PICTURE"]), id },
            loved: word(&user["LOVEDTRACKS_ID"]).unwrap_or_default(),
        });
        Ok(visit)
    }

    /// The visit in use, or a new one with the saved login.
    async fn visit(&self) -> Result<Visit> {
        let mut slot = self.account.visit.lock().await;
        if let Some(visit) = slot.as_ref() {
            return Ok(visit.clone());
        }
        let arl = self.store.read(|saved| saved.deezer.arl.clone());
        let mut visit = self.enter(&arl).await?;
        if !arl.is_empty() && visit.user.is_none() {
            // One answer can be wrong, and another login costs the user.
            tokio::time::sleep(Duration::from_secs(1)).await;
            visit = self.enter(&arl).await?;
            if visit.user.is_none() {
                self.store.update(|saved| saved.deezer.arl.clear())?;
                self.account.arl.send_replace(String::new());
                return Err(Error::Auth(LOGIN_ENDED.into()));
            }
        }
        if let Some(user) = &visit.user {
            // It can be changed elsewhere, and is only kept for the next time.
            if let Err(error) = self.know(user.profile.clone()) {
                log::warn!("the account was not kept: {error}");
            }
        }
        *slot = Some(visit.clone());
        Ok(visit)
    }

    /// Keeps who the user is, whose picture is shown at once.
    fn know(&self, profile: Profile) -> Result<()> {
        let avatar = profile.avatar_url.clone().unwrap_or_default();
        if self.store.read(|saved| saved.deezer.profile.as_ref() != Some(&profile)) {
            self.store.update(|saved| saved.deezer.profile = Some(profile))?;
        }
        self.account.avatar.send_if_modified(|last| std::mem::replace(last, avatar.clone()) != avatar);
        Ok(())
    }

    /// The answer to one operation. A visit that ended is replaced once.
    async fn gate(&self, operation: &str, more: &[(&str, &str)], body: Value) -> Result<Value> {
        let mut again = true;
        loop {
            let visit = self.visit().await?;
            let mut answer: Value = self.knock(&visit, operation, more, &body).await?.json().await?;
            // An empty list when there is none.
            let Some((name, reason)) = answer["error"].as_object().and_then(|error| error.iter().next()) else {
                return Ok(answer["results"].take());
            };
            let ended = name == "VALID_TOKEN_REQUIRED" || (name == "NEED_USER_AUTH_REQUIRED" && visit.user.is_some());
            if again && ended {
                again = false;
                self.account.visit.lock().await.take_if(|current| current.token == visit.token);
                continue;
            }
            if name == "NEED_USER_AUTH_REQUIRED" {
                return Err(Error::Auth("Sign in to see your library".into()));
            }
            return Err(Error::Data(format!("Deezer: {}", reason.as_str().unwrap_or(name))));
        }
    }

    async fn user(&self) -> Result<User> {
        self.visit().await?.user.ok_or_else(|| Error::Auth("Sign in to see your library".into()))
    }

    /// Signs in with the `arl` cookie of Deezer's site. Nothing changes when Deezer refuses it.
    pub async fn sign_in(&self, arl: &str) -> Result<()> {
        // It goes in a header.
        if arl.is_empty() || !arl.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(Error::Auth("no arl cookie in that text".into()));
        }
        let mut slot = self.account.visit.lock().await;
        // The browser no longer has this login: a network that fails for a moment must not cost the user another.
        let mut attempt = 0;
        let visit = loop {
            attempt += 1;
            match self.enter(arl).await {
                Err(error) if attempt < 3 => log::warn!("signing in to Deezer again: {error}"),
                result => break result?,
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        };
        let profile = visit.user.as_ref().ok_or_else(|| Error::Auth("Deezer did not take this login".into()))?.profile.clone();
        self.store.update(|saved| {
            // Somebody else may come in: what the other one had here goes.
            if saved.deezer.profile.as_ref().is_none_or(|before| before.id != profile.id) {
                saved.deezer = Account::default();
            }
            saved.deezer.arl = arl.to_owned();
        })?;
        self.know(profile)?;
        *slot = Some(visit);
        self.account.arl.send_replace(arl.to_owned());
        Ok(())
    }

    /// Forgets the account and everything of it. The browser that plays it closes.
    pub async fn sign_out(&self) -> Result<()> {
        let mut slot = self.account.visit.lock().await;
        self.store.update(|saved| saved.deezer = Account::default())?;
        *slot = None;
        self.account.arl.send_replace(String::new());
        self.account.avatar.send_replace(String::new());
        self.forget_browser()
    }

    /// The login that plays, which is empty while there is none.
    pub fn login(&self) -> watch::Receiver<String> {
        self.account.arl.subscribe()
    }

    pub fn signed_in(&self) -> bool {
        !self.account.arl.borrow().is_empty()
    }

    /// Who is signed in. The last answer is kept for when there is no network.
    pub async fn profile(&self) -> Result<Profile> {
        match self.user().await {
            Err(Error::Network(text)) => self.store.read(|saved| saved.deezer.profile.clone()).ok_or(Error::Network(text)),
            user => Ok(user?.profile),
        }
    }

    /// The address of the picture of whoever is signed in. Empty without one.
    pub fn avatar(&self) -> watch::Receiver<String> {
        self.account.avatar.subscribe()
    }

    /// Puts a picture in the account, where everyone sees it, as Deezer's site does.
    pub async fn set_avatar(&self, picture: &[u8]) -> Result<()> {
        let kind = image_type(picture).ok_or_else(|| Error::Data("Choose a JPEG or PNG picture".into()))?;
        // The session of a visit ends long before its login.
        *self.account.visit.lock().await = None;
        let visit = self.visit().await?;
        let mut profile = visit.user.ok_or_else(|| Error::Auth("Sign in to see your library".into()))?.profile;
        let name = format!("picture.{kind}");
        let edge = format!("surco{:032x}", fastrand::u128(..));
        let mut form = format!(
            "--{edge}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: image/{kind}\r\n\r\n"
        )
        .into_bytes();
        form.extend_from_slice(picture);
        form.extend_from_slice(format!("\r\n--{edge}--\r\n").as_bytes());
        let place = [("sid", visit.session.as_str()), ("id", &profile.id), ("resize", "1"), ("directory", "user"), ("type", "picture")];
        let ask = self.http.post(UPLOAD).query(&place).query(&[("referer", visit.referer.as_str()), ("file", &name), ("app_name", "Deezer")]);
        let ask = ask.header("User-Agent", BROWSER).header("Content-Type", format!("multipart/form-data; boundary={edge}")).body(form);
        let answer: Value = ask.send().await?.error_for_status()?.json().await?;
        if let Some((name, reason)) = answer["error"].as_object().and_then(|error| error.iter().next()) {
            return Err(Error::Data(format!("Deezer: {}", reason.as_str().unwrap_or(name))));
        }
        // It has another address now, which is the answer or what the next visit tells.
        *self.account.visit.lock().await = None;
        match self::picture("user", &answer["results"]) {
            Some(address) => {
                profile.avatar_url = Some(address);
                self.know(profile)
            }
            None => self.visit().await.map(drop),
        }
    }

    /// Deezer has no page for the language of one place, such as `es-419`.
    fn tongue(&self) -> &str {
        self.config.language.split('-').next().unwrap_or_default()
    }

    async fn shelves(&self, page: &str) -> Result<Value> {
        let support: serde_json::Map<_, _> = SHELVES.iter().map(|shelf| ((*shelf).to_owned(), json!(CARDS))).collect();
        let input = json!({ "PAGE": page, "VERSION": PAGES, "SUPPORT": support, "LANG": self.tongue(), "OPTIONS": [] });
        self.gate("page.get", &[("gateway_input", &input.to_string())], json!({})).await
    }

    /// One of its pages: `home`, `new` or the one of a [`Category`].
    pub async fn page(&self, name: &str) -> Result<Vec<Section>> {
        Ok(sections(&self.shelves(&format!("channels/{name}")).await?))
    }

    /// The moods and genres music can be looked for in. Those of podcasts are on another shelf.
    pub async fn browse(&self) -> Result<Vec<Category>> {
        let page = self.shelves("channels/explore").await?;
        Ok(list(&page["sections"][0]["items"]).iter().filter_map(category).collect())
    }

    async fn catalog(&self, what: &str) -> Result<Vec<Value>> {
        let ask = self.http.get(format!("{CATALOG}/{what}")).header("Accept-Language", &self.config.language);
        let answer: Value = ask.send().await?.error_for_status()?.json().await?;
        Ok(list(&answer).to_vec())
    }

    /// The artists that Deezer offers to whoever signed in to choose from: those of a genre, or of all with an empty one.
    pub async fn artists(&self, genre: &str) -> Result<Vec<Item>> {
        if let Some(genre) = genre.strip_prefix(OPEN) {
            return Ok(cataloged(&self.catalog(&format!("genre/{genre}/artists")).await?));
        }
        let (operation, body) = if genre.is_empty() {
            ("onboarding.getTopArtists", json!({ "CONTEXT": CHOOSING }))
        } else {
            ("onboarding.getTopArtistsByGenre", json!({ "CONTEXT": CHOOSING, "GENRE_ID": genre }))
        };
        Ok(offered(&self.gate(operation, &[], body).await?))
    }

    /// The genres of those artists, each with its id and its name.
    pub async fn genres(&self) -> Result<Vec<(String, String)>> {
        let (genres, catalog) =
            tokio::join!(self.gate("onboarding.getTopGenres", &[], json!({ "CONTEXT": CHOOSING })), self.catalog("genre"));
        let offered = genres.unwrap_or_default();
        let offered = list(&offered).iter().filter_map(|genre| Some((word(&genre["GENRE_ID"])?, text(&genre["GENRE_NAME"])?)));
        // Any of the two is enough.
        Ok(with_catalog(offered.collect(), &catalog.unwrap_or_default()))
    }

    /// The artists that are like the first of these, but the others.
    pub async fn similar(&self, shown: &[&str]) -> Result<Vec<Item>> {
        let body = json!({ "CONTEXT": CHOOSING, "ART_ID": shown.first(), "EXCLUDED_ARTISTS": shown });
        Ok(offered(&self.gate("onboarding.getRelatedArtists", &[], body).await?))
    }

    /// The new albums of the artists of the library, the last one first.
    pub async fn new_albums(&self) -> Result<Vec<Item>> {
        let mut artists = self.library().await?;
        artists.retain(|entry| entry.item.kind == Kind::Artist);
        artists.sort_by_key(|entry| std::cmp::Reverse(entry.added_at));
        let today = chrono::DateTime::from_timestamp_millis(now_ms() as i64).unwrap_or_default().date_naive();
        let of = async |artist: LibraryEntry| {
            // The albums come before the singles, and the newest first.
            let body = json!({ "ART_ID": id(&artist.item.uri), "filter_role_id": [0], "nb": 3, "nb_songs": 0, "start": 0 });
            self.gate("album.getDiscography", &[], body).await.map(|rows| new_albums(&rows, today))
        };
        // One that fails is only one that is not told.
        let found = stream::iter(artists.into_iter().take(FOLLOWED).map(of)).buffer_unordered(TOGETHER);
        let mut albums: Vec<_> = found.filter_map(async |albums| albums.ok()).collect::<Vec<_>>().await.concat();
        albums.sort_by(|one, other| other.0.cmp(&one.0));
        let mut seen = HashSet::new();
        Ok(albums.into_iter().map(|(_, album)| album).filter(|album| seen.insert(album.uri.clone())).collect())
    }

    /// Puts the artists that somebody likes in the library, and has Deezer recommend by them.
    pub async fn choose(&self, artists: &[&str]) -> Result<()> {
        for artist in artists {
            self.save(artist, true).await?;
        }
        let names: Vec<_> = artists.iter().map(|artist| id(artist)).collect();
        // It learns from the library too, so they are not chosen again for this.
        if let Err(error) = self.gate("onboarding.setArtists", &[], json!({ "CONTEXT": CHOOSING, "SELECTED_ARTISTS": names })).await {
            log::warn!("Deezer does not recommend by the artists yet: {error}");
        }
        Ok(())
    }

    pub async fn search(&self, words: &str) -> Result<Found> {
        let words = words.trim();
        if words.is_empty() {
            return Ok(Found::default());
        }
        let page = json!({ "query": words, "start": 0, "nb": 40, "suggest": true, "artist_suggest": false, "top_tracks": false });
        let chosen = json!({ "QUERY": format!("100% {words}"), "FILTER": "ALL", "OUTPUT": "PLAYLIST", "START": 0, "NB": 40 });
        let (page, more, chosen) = tokio::join!(
            self.gate("deezer.pageSearch", &[], page),
            self.gate("search.getSuggestedQueries", &[], json!({ "QUERY": words })),
            self.gate("search.music", &[], chosen)
        );
        let page = page?;
        Ok(Found {
            // What was found is as good without them.
            queries: more.map(|more| queries(words, &more)).unwrap_or_default(),
            best: sure(words, &page, &chosen.unwrap_or_default()),
            // The songs whose lyrics have the words go after those that are called so.
            items: ["TRACK", "LYRICS", "ARTIST", "ALBUM", "PLAYLIST"].iter().flat_map(|kind| items(&page[*kind])).collect(),
        })
    }

    /// Whatever an address of Deezer opens, but a song.
    pub async fn sheet(&self, address: &str) -> Result<Sheet> {
        let (kind, name) = address.strip_prefix(SCHEME).and_then(|rest| rest.split_once(':')).unwrap_or_default();
        let language = self.tongue();
        match kind {
            "album" => {
                let page = self.gate("deezer.pageAlbum", &[], json!({ "alb_id": name, "lang": language, "tab": 0, "header": true })).await?;
                let data = &page["DATA"];
                let date = text(&data["ORIGINAL_RELEASE_DATE"]).or_else(|| text(&data["DIGITAL_RELEASE_DATE"])).unwrap_or_default();
                Ok(Sheet {
                    name: text(&data["ALB_TITLE"]).unwrap_or_default(),
                    owner: text(&data["ART_NAME"]).unwrap_or_default(),
                    detail: date.get(..4).filter(|year| *year != "0000").unwrap_or_default().to_owned(),
                    cover_url: picture("cover", &data["ALB_PICTURE"]),
                    tracks: tracks(&page["SONGS"]),
                    ..Sheet::default()
                })
            }
            "playlist" => {
                let page = self.playlist(name, MOST).await?;
                let data = &page["DATA"];
                let tracks = tracks(&page["SONGS"]);
                let own = item(data);
                Ok(Sheet {
                    name: text(&data["TITLE"]).unwrap_or_default(),
                    owner: text(&data["PARENT_USERNAME"]).unwrap_or_default(),
                    detail: counted(tracks.len()),
                    description: text(&data["DESCRIPTION"]),
                    cover_url: own.and_then(|own| own.cover_url),
                    tracks,
                    ..Sheet::default()
                })
            }
            "artist" => {
                let all = json!({ "ART_ID": name, "discography_mode": "all", "nb": 500, "nb_songs": 0, "start": 0 });
                let page = json!({ "art_id": name, "lang": language, "tab": 0 });
                let (page, all) = tokio::join!(self.gate("deezer.pageArtist", &[], page), self.gate("album.getDiscography", &[], all));
                let page = page?;
                // The page has the first ones of them.
                let all = all.unwrap_or_else(|_| page["ALBUMS"].clone());
                let (own, others): (Vec<_>, Vec<_>) = list(&all["data"]).iter().partition(|album| number(&album["ROLE_ID"]) == 0);
                let shelf = |title: &str, items: Vec<Item>| Section { title: title.into(), items };
                let of = |albums: Vec<&Value>| albums.into_iter().filter_map(item).collect();
                Ok(Sheet {
                    name: text(&page["DATA"]["ART_NAME"]).unwrap_or_default(),
                    cover_url: picture("artist", &page["DATA"]["ART_PICTURE"]),
                    tracks: tracks(&page["TOP"]),
                    sections: vec![
                        shelf("Albums", of(own)),
                        shelf("Playlists", items(&page["SELECTED_PLAYLIST"]).into_iter().chain(items(&page["RELATED_PLAYLIST"])).collect()),
                        shelf("Appears On", of(others)),
                        shelf("Similar Artists", items(&page["RELATED_ARTISTS"])),
                    ],
                    ..Sheet::default()
                })
            }
            "mix" => {
                let page = self.gate("deezer.pageSmartTracklist", &[], json!({ "smarttracklist_id": name, "lang": language })).await?;
                let (data, tracks) = (&page["DATA"], tracks(&page["SONGS"]));
                Ok(Sheet {
                    name: text(&data["TITLE"]).unwrap_or_default(),
                    owner: "Deezer".into(),
                    detail: counted(tracks.len()),
                    description: text(&data["DESCRIPTION"]),
                    cover_url: picture(data["COVER"]["TYPE"].as_str().unwrap_or("cover"), &data["COVER"]["MD5"]).or_else(|| tracks.first()?.cover_url.clone()),
                    tracks,
                    ..Sheet::default()
                })
            }
            "flow" => {
                let mut of = json!({ "user_id": self.user().await?.profile.id });
                if name != "default" {
                    of["config_id"] = name.into();
                }
                Ok(self.station("Flow", tracks(&self.gate("radio.getUserRadio", &[], of).await?)))
            }
            "page" => Ok(Sheet { sections: self.page(name).await?, ..Sheet::default() }),
            _ => Err(Error::Data("Deezer has no page there".into())),
        }
    }

    async fn playlist(&self, name: &str, songs: usize) -> Result<Value> {
        let body = json!({ "playlist_id": name, "lang": self.tongue(), "nb": songs, "start": 0, "tab": 0, "tags": true, "header": true });
        self.gate("deezer.pagePlaylist", &[], body).await
    }

    fn station(&self, name: &str, tracks: Vec<Track>) -> Sheet {
        let cover_url = tracks.first().and_then(|first| first.cover_url.clone());
        Sheet { name: name.into(), owner: "Deezer".into(), detail: counted(tracks.len()), cover_url, tracks, ..Sheet::default() }
    }

    /// The songs that go with one, that one first.
    async fn mix(&self, song: &str) -> Result<Vec<Track>> {
        Ok(tracks(&self.gate("song.getSearchTrackMix", &[], json!({ "sng_id": song, "start_with_input_track": true })).await?))
    }

    /// The radio of a song, of an artist, or of the first song of anything else.
    pub async fn radio(&self, seed: &str) -> Result<Sheet> {
        let (tracks, of): (_, fn(&Track) -> &str) = if seed.contains(":track:") {
            (self.mix(id(seed)).await?, |first| &first.name)
        } else if seed.contains(":artist:") {
            let radio = self.gate("smart.getSmartRadio", &[], json!({ "art_id": id(seed) })).await?;
            (tracks(&radio), |first| first.artist.split(',').next().unwrap_or_default())
        } else {
            let first = self.sheet(seed).await?.tracks.into_iter().next().ok_or_else(|| Error::Data("Deezer has no radio there".into()))?;
            (self.mix(&first.id).await?, |first| &first.name)
        };
        let name = tracks.first().map(|first| format!("{} Radio", of(first))).ok_or_else(|| Error::Data("Deezer has no radio there".into()))?;
        Ok(self.station(&name, tracks))
    }

    /// What plays after a song that was started on its own, without `skip`.
    pub async fn autoplay(&self, track: &Track, skip: &HashSet<String>) -> Result<Vec<Track>> {
        let mut seen: HashSet<String> = skip.iter().cloned().chain([track.uri.clone()]).collect();
        let mut songs = self.mix(&track.id).await?;
        // Another version of the same song is not what comes next.
        songs.retain(|next| next.playable && !next.name.eq_ignore_ascii_case(&track.name) && seen.insert(next.uri.clone()));
        Ok(songs)
    }

    /// A few songs that would go well with those of a playlist, `own`, others each time: what follows one of `heard`.
    pub async fn like_these(&self, own: Vec<Track>, heard: &[Track]) -> Result<Vec<Track>> {
        let Some(seed) = fastrand::choice(heard) else { return Ok(Vec::new()) };
        let skip = own.into_iter().map(|track| track.uri).collect();
        let mut next = self.autoplay(seed, &skip).await?;
        next.truncate(6);
        Ok(next)
    }

    /// The songs behind some addresses.
    pub async fn tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        let songs: Vec<_> = uris.iter().map(|uri| id(uri)).collect();
        Ok(tracks(&self.gate("song.getListData", &[], json!({ "sng_ids": songs })).await?))
    }

    /// The lyrics of a song. Kept while the app runs.
    pub async fn lyrics(&self, track: &Track) -> Result<Arc<Lyrics>> {
        if let Some(lyrics) = self.lyrics.lock().unwrap().get(&track.id) {
            return Ok(lyrics.clone());
        }
        let answer = self.gate("song.getLyrics", &[], json!({ "sng_id": track.id })).await?;
        let lyrics = Arc::new(lyrics(&answer).ok_or_else(|| Error::Data("no lyrics".into()))?);
        self.lyrics.lock().unwrap().insert(track.id.clone(), lyrics.clone());
        Ok(lyrics)
    }

    /// Playlists, albums and artists. The playlist of the liked songs has a page of its own.
    pub async fn library(&self) -> Result<Vec<LibraryEntry>> {
        let user = self.user().await?;
        let of = async |tab: &str| {
            let page = self.gate("deezer.pageProfile", &[], json!({ "user_id": user.profile.id, "tab": tab, "nb": MOST })).await?;
            // An answer without them is a failure, and not an empty library.
            page["TAB"][tab]["data"].as_array().cloned().ok_or_else(|| Error::Data("Deezer did not send the library".into()))
        };
        let (playlists, albums, artists) = tokio::join!(of("playlists"), of("albums"), of("artists"));
        let rows = [playlists?, albums?, artists?].concat();
        let entries = rows.iter().filter(|row| word(&row["PLAYLIST_ID"]).is_none_or(|id| id != user.loved)).filter_map(|row| {
            let owner = word(&row["PARENT_USER_ID"]);
            Some(LibraryEntry {
                item: item(row)?,
                // Those that others can add to have a status of their own.
                editable: owner.as_ref() == Some(&user.profile.id) || (owner.is_some() && number(&row["STATUS"]) == 2),
                added_at: ["DATE_FAVORITE", "DATE_ADD"].iter().map(|date| millis(&row[*date])).find(|time| *time > 0).unwrap_or(0),
            })
        });
        Ok(entries.collect())
    }

    /// Every liked song, newest first.
    pub async fn liked(&self) -> Result<Vec<Track>> {
        let user = self.user().await?;
        let answer = self.gate("favorite_song.getList", &[], json!({ "user_id": user.profile.id, "start": 0, "nb": MOST })).await?;
        let mut rows = answer["data"].as_array().cloned().ok_or_else(|| Error::Data("Deezer did not send the library".into()))?;
        rows.sort_by_key(|row| std::cmp::Reverse(number(&row["DATE_ADD"])));
        let tracks: Vec<_> = rows.iter().filter_map(track).collect();
        self.store.update(|saved| saved.deezer.favorites = tracks.iter().map(|track| track.id.clone()).collect())?;
        Ok(tracks)
    }

    /// What was played on any device, newest first.
    pub async fn recent(&self) -> Result<Vec<Track>> {
        let answer = self.gate("user.getSongsHistory", &[], json!({ "start": 0, "nb": HISTORY })).await?;
        let mut seen = HashSet::new();
        // What sounds here may not be there yet.
        let here = self.store.read(|saved| saved.deezer.history.first().cloned());
        Ok(here.into_iter().chain(tracks(&answer)).filter(|track| seen.insert(track.uri.clone())).collect())
    }

    /// Whether a song is liked, by the last this device knows.
    pub fn is_favorite(&self, uri: &str) -> bool {
        self.store.read(|saved| saved.deezer.favorites.contains(id(uri)))
    }

    /// Likes a song or takes the like back. This device only remembers it once Deezer has.
    pub async fn set_favorite(&self, uri: &str, on: bool) -> Result<()> {
        self.save(uri, on).await?;
        self.store.update(|saved| if on { saved.deezer.favorites.insert(id(uri).to_owned()) } else { saved.deezer.favorites.remove(id(uri)) })?;
        Ok(())
    }

    /// Puts a song, an album, a playlist or an artist in the library, or takes it out.
    pub async fn save(&self, uri: &str, on: bool) -> Result<()> {
        let name = id(uri);
        let about = json!({ "id": name, "t": "" });
        let (operation, body) = match uri.strip_prefix(SCHEME).and_then(|rest| rest.split(':').next()) {
            Some("track") => (["song.removeFavorites", "song.addFavorites"], json!({ "IDS": [name], "CTXT": about })),
            Some("album") => (["album.deleteFavorite", "album.addFavorite"], json!({ "ALB_ID": name, "CTXT": about })),
            Some("artist") => (["artist.deleteFavorite", "artist.addFavorite"], json!({ "ART_ID": name, "CTXT": about })),
            Some("playlist") => {
                let which = if on { "PARENT_PLAYLIST_ID" } else { "PLAYLIST_ID" };
                (["playlist.deleteFavorite", "playlist.addFavorite"], json!({ which: name, "CTXT": about }))
            }
            _ => return Err(Error::Data("Deezer cannot keep this".into())),
        };
        self.change(operation[usize::from(on)], body).await.map(drop)
    }

    /// A change to the account, which answers `false` when it was not made.
    async fn change(&self, operation: &str, body: Value) -> Result<Value> {
        match self.gate(operation, &[], body).await? {
            Value::Bool(false) => Err(Error::Data(format!("Deezer did not do it: {operation}"))),
            answer => Ok(answer),
        }
    }

    /// Makes a playlist. Gives its address.
    pub async fn create_playlist(&self, name: &str, description: &str, public: bool) -> Result<String> {
        let body = json!({ "title": name, "description": description, "songs": [], "status": u8::from(!public) });
        let made = word(&self.change("playlist.create", body).await?).ok_or_else(|| Error::Data("Deezer did not make the playlist".into()))?;
        Ok(format!("{SCHEME}playlist:{made}"))
    }

    pub async fn rename_playlist(&self, playlist: &str, name: &str, description: &str) -> Result<()> {
        // Who can see it goes in the same change, and stays as it was.
        let status = self.playlist(id(playlist), 1).await?["DATA"]["STATUS"].take();
        let body = json!({ "playlist_id": id(playlist), "title": name, "description": description, "status": number(&status) });
        self.change("playlist.update", body).await.map(drop)
    }

    pub async fn add_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        let songs: Vec<_> = tracks.iter().map(|uri| entry(uri)).collect();
        self.change("playlist.addSongs", json!({ "playlist_id": id(playlist), "songs": songs, "offset": -1 })).await.map(drop)
    }

    pub async fn remove_from_playlist(&self, playlist: &str, track: &str) -> Result<()> {
        self.change("playlist.deleteSongs", json!({ "playlist_id": id(playlist), "songs": [entry(track)] })).await.map(drop)
    }

    pub async fn delete_playlist(&self, playlist: &str) -> Result<()> {
        self.change("playlist.delete", json!({ "playlist_id": id(playlist) })).await.map(drop)
    }

    /// What was played here, newest first.
    pub fn history(&self) -> Vec<Track> {
        self.store.read(|saved| saved.deezer.history.clone())
    }

    pub(crate) fn record_play(&self, track: &Track) -> Result<()> {
        let track = Track { played_at: now_ms(), ..track.clone() };
        Ok(self.store.update(|saved| saved.deezer.heard(track))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_jpeg_or_a_png_goes_to_the_account() {
        assert_eq!(image_type(b"\xff\xd8\xff\xe0\0\x10JFIF"), Some("jpeg"));
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\n\0"), Some("png"));
        assert_eq!(image_type(b"GIF89a"), None);
        assert_eq!(image_type(b""), None);
    }

    #[test]
    fn the_searches_that_go_on_with_the_words_are_proposed_first() {
        let answer = |all: &[&str]| json!({ "SUGGESTION": all.iter().map(|query| json!({ "QUERY": query })).collect::<Vec<_>>() });
        let some = answer(&["Calum", "Mira Vale – Colder", "Cold Harbour – Tide", "COLD", "cold harbour – tide", "Colina"]);
        assert_eq!(queries("Col", &some), ["cold harbour tide", "cold", "colina"]);
        assert!(queries("Col", &Value::Null).is_empty());
    }

    #[test]
    fn an_artist_comes_with_the_playlist_that_deezer_makes_and_not_with_that_of_anybody() {
        let list = |id: u32, name: &str, owner: &str| json!({ "__TYPE__": "playlist", "PLAYLIST_ID": id, "TITLE": name, "PARENT_USERNAME": owner });
        let lists = json!({ "data": [list(1, "100% Kestrel", "somebody"), list(2, "100% Other", EDITOR), list(3, "100% kestrel", EDITOR)] });
        let artist = json!({ "__TYPE__": "artist", "ART_ID": 9, "ART_NAME": "Kestrel" });
        let names = |words, page| sure(words, &page, &lists).into_iter().map(|item| item.uri).collect::<Vec<_>>();
        assert_eq!(names("kes", json!({ "TOP_RESULT": [artist] })), ["deezer:artist:9", "deezer:playlist:3"]);
        assert_eq!(names("kestrel", json!({ "TOP_RESULT": [], "ARTIST": { "data": [artist] } })), ["deezer:artist:9", "deezer:playlist:3"]);
        assert!(names("kes", json!({ "ARTIST": { "data": [artist] } })).is_empty());
        let album = json!({ "__TYPE__": "album", "ALB_ID": 5, "ALB_TITLE": "Kestrel" });
        assert_eq!(names("kestrel", json!({ "TOP_RESULT": [album] })), ["deezer:album:5"]);
    }

    #[test]
    fn an_album_is_new_for_two_weeks_and_not_before_it_is_out_nor_when_it_comes_again() {
        let album = |id: u32, first: &str, here: &str, kind: &str, role: &str| {
            json!({ "__TYPE__": "album", "ALB_ID": id, "ALB_TITLE": "Mar", "ART_NAME": "Zoé", "ORIGINAL_RELEASE_DATE": first,
                "DIGITAL_RELEASE_DATE": here, "TYPE": kind, "ROLE_ID": role })
        };
        let rows = json!({ "data": [
            album(1, "2026-06-10", "2026-06-10", "1", "0"),
            // Announced, too old, again, a single, of others and without a day.
            album(2, "2026-06-13", "2026-06-13", "1", "0"),
            album(3, "2026-05-29", "2026-05-29", "1", "0"),
            album(4, "2019-01-01", "2026-06-10", "1", "0"),
            album(5, "2026-06-10", "2026-06-10", "0", "0"),
            album(6, "2026-06-10", "2026-06-10", "1", "5"),
            album(7, "", "0000-00-00", "1", "0"),
            // Its day was the one before where it was made.
            album(8, "2026-06-11", "2026-06-12", "1", "0"),
        ] });
        let new = new_albums(&rows, NaiveDate::from_ymd_opt(2026, 6, 12).unwrap());
        let names: Vec<_> = new.iter().map(|(_, album)| album.uri.as_str()).collect();
        assert_eq!(names, ["deezer:album:1", "deezer:album:8"]);
    }

    #[test]
    fn a_song_has_all_its_artists_and_its_version_and_says_whether_it_can_play() {
        let song = json!({ "SNG_ID": "13", "SNG_TITLE": "Ana", "VERSION": "(Live)", "ART_ID": "4", "ART_NAME": "Zoé", "ALB_ID": 12, "ALB_TITLE": "Mar",
            "ARTISTS": [{ "ART_NAME": "Zoé" }, { "ART_NAME": "Luis" }], "ALB_PICTURE": "c8", "DURATION": "213", "RIGHTS": { "STREAM_SUB_AVAILABLE": true } });
        let read = track(&song).unwrap();
        assert_eq!((read.uri.as_str(), read.name.as_str(), read.artist.as_str()), ("deezer:track:13", "Ana (Live)", "Zoé, Luis"));
        assert_eq!((read.album_uri.as_deref(), read.artist_uri.as_deref()), (Some("deezer:album:12"), Some("deezer:artist:4")));
        assert_eq!((read.duration_ms, read.playable), (213_000, true));
        assert_eq!(track(&json!({ "SNG_ID": 1, "SNG_TITLE": "Ana", "VERSION": "Remaster" })).unwrap().name, "Ana (Remaster)");
        assert!(read.cover_url.unwrap().ends_with("/cover/c8/500x500-000000-80-0-0.jpg"));
        let with = |rights: Value, other: Value| {
            let mut song = song.clone();
            (song["RIGHTS"], song["FALLBACK"]) = (rights, other);
            track(&song).unwrap().playable
        };
        // An empty list is how it writes nothing.
        assert!(!with(json!([]), Value::Null) && !with(json!({}), json!({})));
        assert!(with(json!({}), json!({ "SNG_ID": "14" })));
    }

    #[test]
    fn a_page_keeps_what_opens_and_leaves_out_what_does_not() {
        let page = json!({ "sections": [
            { "title": "Yours", "items": [
                { "type": "flow", "id": "default", "title": "Flow", "subtitle": "Flow", "pictures": [{ "md5": "e6", "type": "cover" }] },
                { "type": "smarttracklist", "id": "daily-1", "title": "Daily", "subtitle": "With Zoé", "data": {} },
                { "type": "playlist", "id": "9", "description": "Loud", "data": { "__TYPE__": "playlist", "PLAYLIST_ID": "9", "TITLE": "Rock", "PLAYLIST_PICTURE": "19", "PICTURE_TYPE": "playlist" } },
                { "type": "show", "id": "3", "data": { "__TYPE__": "show" } }] },
            { "title": "Podcasts", "items": [{ "type": "show", "id": "3", "data": { "__TYPE__": "show" } }] }] });
        let read = sections(&page);
        assert_eq!(read.len(), 1);
        let about: Vec<_> = read[0].items.iter().map(|item| (item.uri.as_str(), item.subtitle.as_str())).collect();
        assert_eq!(about, [("deezer:flow:default", ""), ("deezer:mix:daily-1", "With Zoé"), ("deezer:playlist:9", "Loud")]);
    }

    #[test]
    fn an_artist_to_choose_has_its_picture_or_none() {
        let artists = json!([{ "ART_ID": "27", "ART_NAME": "Zoé", "ART_PICTURE": { "md5": "a1", "type": "artist" } },
            { "ART_ID": 28, "ART_NAME": "Luis" }, { "ART_ID": "29" }]);
        let read = offered(&artists);
        assert_eq!(read.iter().map(|item| item.uri.as_str()).collect::<Vec<_>>(), ["deezer:artist:27", "deezer:artist:28"]);
        assert!(read[0].cover_url.as_ref().unwrap().contains("/artist/a1/") && read[1].cover_url.is_none());
    }

    #[test]
    fn the_genres_of_the_catalog_follow_those_offered_once() {
        let offered = vec![("7".to_owned(), "Rock".to_owned())];
        let catalog = json!([{ "id": 0, "name": "Todos" }, { "id": 152, "name": "rock" }, { "id": 71, "name": "Cumbia" }, { "id": 9 }]);
        let genres = with_catalog(offered, list(&catalog));
        assert_eq!(genres.iter().map(|(id, name)| format!("{id} {name}")).collect::<Vec<_>>(), ["7 Rock", "open-71 Cumbia"]);
        let artists = json!([{ "id": 27, "name": "Zoé", "picture_big": "https://a/b.jpg" }, { "name": "Luis" }]);
        let read = cataloged(list(&artists));
        assert_eq!((read.len(), read[0].uri.as_str(), read[0].cover_url.as_deref()), (1, "deezer:artist:27", Some("https://a/b.jpg")));
    }

    #[test]
    fn what_is_played_again_goes_first_and_once() {
        let mut account = Account::default();
        ["a", "b", "a"].iter().for_each(|uri| account.heard(Track { uri: (*uri).into(), ..Track::default() }));
        assert_eq!(account.history.iter().map(|track| track.uri.as_str()).collect::<String>(), "ab");
    }

    #[test]
    fn lyrics_have_times_only_where_deezer_gives_them() {
        let timed = lyrics(&json!({ "LYRICS_SYNC_JSON": [{ "milliseconds": "1230", "duration": "3000", "line": "Ella" }, { "line": "" }], "LYRICS_TEXT": "Ella" })).unwrap();
        assert!(timed.synced && timed.lines.len() == 1);
        assert_eq!((timed.lines[0].start_ms, timed.lines[0].end_ms), (1230, 4230));
        let plain = lyrics(&json!({ "LYRICS_TEXT": "Ella\r\n\r\nusó" })).unwrap();
        assert_eq!((plain.synced, plain.lines.len()), (false, 2));
        assert!(lyrics(&json!({})).is_none());
    }
}
