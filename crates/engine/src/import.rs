//! Bringing playlists in from other apps and files: reading them where they live,
//! previewing what they contain, and finding their songs in the catalog.

use std::future::Future;

use futures_util::future::join_all;
use serde_json::Value;
use surco_core::csv::{self, CsvError};
use surco_core::transfer::{self, Source, Wanted};
use surco_core::Track;
use surco_youtube::YouTube;

use crate::i18n::t;

/// The pages read here answer a browser, and nothing else, with the list.
const BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
/// How many songs are looked for at a time: each is a search, and the catalog counts them.
const AT_A_TIME: usize = 4;
/// Upper bound on follow-up pages from external APIs so a looping next URL cannot run forever.
const MAX_PAGES: usize = 50;
/// Tracks requested per page from Last.fm's `user.getLovedTracks`.
const LASTFM_LIMIT: usize = 200;

/// What makes a list's name and its songs out of the page that shows it.
type Reader = fn(&str) -> Option<(String, Vec<Wanted>)>;

/// A playlist read from an external source, ready to review before matching.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingList {
    pub name: String,
    pub wanted: Vec<Wanted>,
    /// Already-resolved catalog tracks when the source is YouTube Music itself.
    pub ready: Option<Vec<Track>>,
    /// Whether the user kept this playlist turned on for import.
    pub selected: bool,
}

impl PendingList {
    pub fn song_count(&self) -> usize {
        self.ready.as_ref().map_or(self.wanted.len(), Vec::len)
    }
}

/// One completed playlist after matching against the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedList {
    pub name: String,
    pub tracks: Vec<Track>,
    pub missed: Vec<String>,
}

/// What the backend reads in step 2 before matching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadRequest {
    Link(String),
    LastFm { user: String, api_key: String },
}

/// Reads an external source (link or Last.fm username) into previewable playlists without
/// matching against YouTube Music yet.
pub async fn read(youtube: &YouTube, request: &ReadRequest) -> Result<Vec<PendingList>, String> {
    match request {
        ReadRequest::Link(link) => Ok(vec![read_link(youtube, link).await?]),
        ReadRequest::LastFm { user, api_key } => {
            Ok(vec![read_lastfm(youtube, user, api_key).await?])
        }
    }
}

/// Reads a single playlist or album link into a `PendingList`.
pub async fn read_link(youtube: &YouTube, link: &str) -> Result<PendingList, String> {
    let source =
        transfer::source(link).ok_or_else(|| t!("state-import-unknown-link").into_owned())?;
    let source = match source {
        Source::DeezerShort(short) => resolve_deezer_short(youtube, &short).await?,
        other => other,
    };
    match source {
        Source::YouTube(id) => {
            let (name, tracks) = youtube
                .playlist_named(&id)
                .await
                .map_err(|_| t!("state-import-unreadable-playlist").into_owned())?;
            if tracks.is_empty() {
                return Err(t!("state-import-empty-playlist").into_owned());
            }
            Ok(PendingList {
                name,
                wanted: Vec::new(),
                ready: Some(tracks),
                selected: true,
            })
        }
        Source::Deezer(kind, id) => read_deezer(youtube, kind, &id).await,
        Source::DeezerShort(_) => Err(t!("state-import-unknown-link").into_owned()),
        Source::Spotify(kind, id) => {
            let page = fetch_text(
                youtube,
                &format!("https://open.spotify.com/embed/{kind}/{id}"),
            )
            .await?;
            let (name, mut wanted) =
                spotify(&page).ok_or_else(|| t!("state-import-unreadable-list").into_owned())?;
            // Spotify's page stops at a hundred songs: a playlist that fills it may go on.
            if kind == "playlist" && wanted.len() >= SPOTIFY_PAGE {
                if let Some(whole) = spotify_whole(youtube, &id)
                    .await
                    .filter(|whole| whole.len() > wanted.len())
                {
                    wanted = whole;
                }
            }
            if wanted.is_empty() {
                return Err(t!("state-import-empty-playlist").into_owned());
            }
            Ok(PendingList {
                name,
                wanted,
                ready: None,
                selected: true,
            })
        }
        Source::Apple(address) => {
            let page = fetch_text(youtube, &address).await?;
            let read: Reader = apple;
            let (name, wanted) =
                read(&page).ok_or_else(|| t!("state-import-unreadable-list").into_owned())?;
            if wanted.is_empty() {
                return Err(t!("state-import-empty-playlist").into_owned());
            }
            Ok(PendingList {
                name,
                wanted,
                ready: None,
                selected: true,
            })
        }
    }
}

/// Parses CSV file bytes (Exportify, TuneMyMusic, or generic CSV) into previewable playlists.
pub fn read_csv(bytes: &[u8], file_name: Option<&str>) -> Result<Vec<PendingList>, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| t!("state-import-csv-unreadable").into_owned())?;
    let fallback = file_name
        .and_then(|name| {
            let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
            let stem = stem
                .strip_suffix(".csv")
                .or_else(|| stem.strip_suffix(".CSV"))
                .unwrap_or(stem);
            let clean = stem.replace('_', " ");
            let clean = clean.trim();
            (!clean.is_empty()).then(|| clean.to_owned())
        })
        .unwrap_or_else(|| t!("state-import-csv-default-name").into_owned());
    let parsed = csv::parse_playlists(text, &fallback).map_err(|error| match error {
        CsvError::Empty | CsvError::NoTracks => t!("state-import-csv-empty").into_owned(),
        CsvError::MissingTitleColumn => t!("state-import-csv-unreadable").into_owned(),
    })?;
    Ok(parsed
        .into_iter()
        .map(|list| PendingList {
            name: list.name,
            wanted: list.tracks,
            ready: None,
            selected: true,
        })
        .collect())
}

/// Matches every selected `PendingList` against YouTube Music, reporting overall progress.
pub async fn match_lists(
    youtube: &YouTube,
    lists: &[PendingList],
    told: &(dyn Fn(usize, usize) + Sync),
) -> Result<Vec<ImportedList>, String> {
    let total_wanted: usize = lists
        .iter()
        .filter(|list| list.ready.is_none())
        .map(|list| list.wanted.len())
        .sum();
    let mut done_so_far = 0usize;
    let mut first_round = true;
    let mut out = Vec::with_capacity(lists.len());

    for list in lists {
        if let Some(ready) = &list.ready {
            if !ready.is_empty() {
                out.push(ImportedList {
                    name: list.name.clone(),
                    tracks: ready.clone(),
                    missed: Vec::new(),
                });
            }
            continue;
        }
        let (mut tracks, mut missed): (Vec<Track>, Vec<String>) = Default::default();
        for some in list.wanted.chunks(AT_A_TIME) {
            told(done_so_far, total_wanted);
            let found = join_all(some.iter().map(|song| find(youtube, song))).await;
            // A catalog that answers none of the first songs will not answer the rest: said now,
            // rather than after minutes of asking for each of them.
            if first_round && found.iter().all(Result::is_err) {
                return Err(t!("state-import-catalog-unreachable").into_owned());
            }
            first_round = false;
            done_so_far += some.len();
            for (song, found) in some.iter().zip(found) {
                match found {
                    // Two songs that turn out to be the same one are it once.
                    Ok(Some(track)) if tracks.iter().all(|taken| taken.id != track.id) => {
                        tracks.push(track)
                    }
                    Ok(Some(_)) => {}
                    Ok(None) | Err(()) => missed.push(format_missed(song)),
                }
            }
        }
        if !tracks.is_empty() || !missed.is_empty() {
            out.push(ImportedList {
                name: list.name.clone(),
                tracks,
                missed,
            });
        }
    }
    if total_wanted > 0 {
        told(total_wanted, total_wanted);
    }
    if out.iter().all(|list| list.tracks.is_empty()) {
        return Err(t!("state-import-nothing-found").into_owned());
    }
    Ok(out)
}

fn format_missed(song: &Wanted) -> String {
    if song.artist.trim().is_empty() {
        song.title.clone()
    } else {
        format!("{} — {}", song.artist, song.title)
    }
}

/// The list a link names, as the catalog has it: its name, its songs in order, and the
/// ones the catalog does not have, by whose they are and their name. `told` hears how
/// many of its songs have been looked for, out of how many: a long list takes minutes.
pub async fn list(
    youtube: &YouTube,
    link: &str,
    told: &(dyn Fn(usize, usize) + Sync),
) -> Result<(String, Vec<Track>, Vec<String>), String> {
    let pending = read_link(youtube, link).await?;
    let mut imported = match_lists(youtube, &[pending], told).await?;
    let first = imported
        .pop()
        .ok_or_else(|| t!("state-import-nothing-found").into_owned())?;
    Ok((first.name, first.tracks, first.missed))
}

async fn fetch_text(youtube: &YouTube, url: &str) -> Result<String, String> {
    youtube
        .http()
        .get(url)
        .header("User-Agent", BROWSER)
        .send()
        .await
        .map_err(|_| t!("state-import-network-error").into_owned())?
        .text()
        .await
        .map_err(|_| t!("state-import-network-error").into_owned())
}

async fn fetch_json(youtube: &YouTube, url: &str) -> Result<Value, String> {
    youtube
        .http()
        .get(url)
        .header("User-Agent", BROWSER)
        .send()
        .await
        .map_err(|_| t!("state-import-network-error").into_owned())?
        .json()
        .await
        .map_err(|_| t!("state-import-unreadable-list").into_owned())
}

/// Follows a `deezer.page.link` or `link.deezer.com` redirect to find the canonical playlist or album.
async fn resolve_deezer_short(youtube: &YouTube, short_url: &str) -> Result<Source, String> {
    let response = youtube
        .http()
        .get(short_url)
        .header("User-Agent", BROWSER)
        .send()
        .await
        .map_err(|_| t!("state-import-network-error").into_owned())?;
    match transfer::source(response.url().as_str()) {
        Some(source @ Source::Deezer(..)) => Ok(source),
        _ => Err(t!("state-import-unknown-link").into_owned()),
    }
}

/// Reads a public Deezer playlist or album through Deezer's unauthenticated API, following paging.
async fn read_deezer(youtube: &YouTube, kind: &str, id: &str) -> Result<PendingList, String> {
    let first: Value = fetch_json(youtube, &format!("https://api.deezer.com/{kind}/{id}")).await?;
    let default_album = kind == "album";
    let parsed = deezer_list(&first, default_album)
        .ok_or_else(|| t!("state-import-unreadable-list").into_owned())?;
    let album_fallback = default_album.then_some(parsed.name.as_str());
    let mut wanted = parsed.tracks;
    let mut next = parsed.next.or_else(|| {
        let total = parsed.nb_tracks?;
        let tracklist = parsed.tracklist.as_deref()?;
        (total > wanted.len()).then(|| format!("{tracklist}?index={}&limit=100", wanted.len()))
    });
    for _ in 0..MAX_PAGES {
        let Some(url) = next.take() else { break };
        let Ok(page) = fetch_json(youtube, &url).await else {
            break;
        };
        let Some((more, following)) = deezer_page(&page, album_fallback) else {
            break;
        };
        if more.is_empty() {
            break;
        }
        wanted.extend(more);
        next = following;
    }
    if wanted.is_empty() {
        return Err(t!("state-import-empty-playlist").into_owned());
    }
    Ok(PendingList {
        name: parsed.name,
        wanted,
        ready: None,
        selected: true,
    })
}

struct DeezerParsed {
    name: String,
    tracks: Vec<Wanted>,
    next: Option<String>,
    nb_tracks: Option<usize>,
    tracklist: Option<String>,
}

/// Pure parser for `https://api.deezer.com/playlist/{id}` and `/album/{id}` responses.
fn deezer_list(json: &Value, is_album: bool) -> Option<DeezerParsed> {
    if json.get("error").is_some() {
        return None;
    }
    let name = json["title"].as_str()?.trim().to_owned();
    if name.is_empty() {
        return None;
    }
    let default_album = is_album.then_some(name.as_str());
    let tracks_obj = &json["tracks"];
    let data = tracks_obj["data"].as_array()?;
    let tracks = deezer_tracks(data, default_album);
    let next = tracks_obj["next"].as_str().map(str::to_owned);
    let nb_tracks = json["nb_tracks"].as_u64().map(|n| n as usize);
    let tracklist = json["tracklist"].as_str().map(str::to_owned);
    Some(DeezerParsed {
        name,
        tracks,
        next,
        nb_tracks,
        tracklist,
    })
}

/// Pure parser for follow-up pages from Deezer's `tracks.next` or `/tracks` endpoint.
fn deezer_page(json: &Value, default_album: Option<&str>) -> Option<(Vec<Wanted>, Option<String>)> {
    if json.get("error").is_some() {
        return None;
    }
    let data = json["data"].as_array()?;
    let tracks = deezer_tracks(data, default_album);
    let next = json["next"].as_str().map(str::to_owned);
    Some((tracks, next))
}

fn deezer_tracks(items: &[Value], default_album: Option<&str>) -> Vec<Wanted> {
    items
        .iter()
        .filter_map(|item| {
            let title = item["title"].as_str()?.trim();
            if title.is_empty() {
                return None;
            }
            let artist = item["artist"]["name"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned();
            let duration_ms = item["duration"].as_u64().unwrap_or(0).saturating_mul(1000);
            let album = item["album"]["title"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .or(default_album)
                .map(str::to_owned);
            let isrc = item["isrc"]
                .as_str()
                .map(str::trim)
                .filter(|code| !code.is_empty())
                .map(str::to_owned);
            Some(Wanted {
                title: title.to_owned(),
                artist,
                duration_ms,
                album,
                isrc,
            })
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
enum LastFmError {
    UnknownUser,
    InvalidKey,
    Private,
    Unreadable,
}

/// Reads a Last.fm user's public loved tracks via `user.getLovedTracks`.
async fn read_lastfm(youtube: &YouTube, user: &str, api_key: &str) -> Result<PendingList, String> {
    let user = user.trim();
    let api_key = api_key.trim();
    if user.is_empty() {
        return Err(t!("state-import-lastfm-unknown-user").into_owned());
    }
    if api_key.is_empty() {
        return Err(t!("state-import-lastfm-bad-key").into_owned());
    }
    let mut wanted = Vec::new();
    let mut total_pages = 1usize;
    for page in 1..=MAX_PAGES {
        if page > total_pages {
            break;
        }
        let response = youtube
            .http()
            .get(crate::scrobble::LASTFM)
            .query(&[
                ("method", "user.getLovedTracks"),
                ("user", user),
                ("api_key", api_key),
                ("format", "json"),
                ("limit", &LASTFM_LIMIT.to_string()),
                ("page", &page.to_string()),
            ])
            .send()
            .await
            .map_err(|_| t!("state-import-network-error").into_owned())?;
        let json: Value = response
            .json()
            .await
            .map_err(|_| t!("state-import-unreadable-list").into_owned())?;
        let (songs, pages) = lastfm_loved_page(&json).map_err(|error| match error {
            LastFmError::UnknownUser => t!("state-import-lastfm-unknown-user").into_owned(),
            LastFmError::InvalidKey => t!("state-import-lastfm-bad-key").into_owned(),
            LastFmError::Private => t!("state-import-unreadable-list").into_owned(),
            LastFmError::Unreadable => t!("state-import-unreadable-list").into_owned(),
        })?;
        total_pages = pages.min(MAX_PAGES);
        if songs.is_empty() {
            break;
        }
        wanted.extend(songs);
    }
    if wanted.is_empty() {
        return Err(t!("state-import-lastfm-empty").into_owned());
    }
    Ok(PendingList {
        name: t!("state-import-lastfm-playlist", user = user).into_owned(),
        wanted,
        ready: None,
        selected: true,
    })
}

/// Pure parser for a single page of Last.fm's `user.getLovedTracks` JSON response.
fn lastfm_loved_page(json: &Value) -> Result<(Vec<Wanted>, usize), LastFmError> {
    if let Some(code) = json.get("error").and_then(Value::as_u64) {
        return Err(match code {
            6 => LastFmError::UnknownUser,
            10 | 26 => LastFmError::InvalidKey,
            17 => LastFmError::Private,
            _ => LastFmError::Unreadable,
        });
    }
    let loved = json.get("lovedtracks").ok_or(LastFmError::Unreadable)?;
    let total_pages = loved
        .get("@attr")
        .and_then(|attr| attr.get("totalPages"))
        .and_then(|v| {
            v.as_str()
                .and_then(|s| s.parse::<usize>().ok())
                .or_else(|| v.as_u64().map(|n| n as usize))
        })
        .unwrap_or(1);
    let parse_track = |item: &Value| {
        let title = item["name"].as_str()?.trim();
        if title.is_empty() {
            return None;
        }
        let artist = item["artist"]["name"]
            .as_str()
            .or_else(|| item["artist"]["#text"].as_str())
            .unwrap_or_default()
            .trim()
            .to_owned();
        Some(Wanted {
            title: title.to_owned(),
            artist,
            duration_ms: 0,
            album: None,
            isrc: None,
        })
    };
    let tracks = match loved.get("track") {
        Some(Value::Array(items)) => items.iter().filter_map(parse_track).collect(),
        Some(single @ Value::Object(_)) => parse_track(single).into_iter().collect(),
        _ => Vec::new(),
    };
    Ok((tracks, total_pages))
}

/// The song wanted, as the catalog has it: ISRC lookup first when present, then the best
/// answer to every way of asking unless one is sure enough to stop at; then the same asked
/// without spelling suggestions; and last, a video that names it exactly.
async fn find(youtube: &YouTube, song: &Wanted) -> Result<Option<Track>, ()> {
    find_with(
        song,
        |query| async move {
            match youtube.songs(&query).await {
                Ok(answers) => Ok(answers),
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    youtube.songs(&query).await.map_err(|_| ())
                }
            }
        },
        |query| async move { youtube.songs_exact(&query).await.map_err(|_| ()) },
        |query| async move { youtube.videos(&query).await.map_err(|_| ()) },
    )
    .await
}

/// Pure async matcher driven by search closures so the ISRC and fallback rules can be tested offline.
async fn find_with<FS, FE, FV, FutS, FutE, FutV>(
    song: &Wanted,
    mut search_songs: FS,
    mut search_exact: FE,
    mut search_videos: FV,
) -> Result<Option<Track>, ()>
where
    FS: FnMut(String) -> FutS,
    FE: FnMut(String) -> FutE,
    FV: FnMut(String) -> FutV,
    FutS: Future<Output = Result<Vec<Track>, ()>>,
    FutE: Future<Output = Result<Vec<Track>, ()>>,
    FutV: Future<Output = Result<Vec<Track>, ()>>,
{
    let mut answered = false;
    let mut kept: Option<(f32, Track)> = None;
    if let Some(isrc) = song.clean_isrc() {
        if let Ok(answers) = search_songs(isrc).await {
            answered = true;
            // An ISRC hit that passes CLOSE_ENOUGH is strong evidence: accept it right away.
            if let Some((_, track)) = transfer::best(song, &answers) {
                return Ok(Some(track.clone()));
            }
        }
    }
    let queries = song.queries();
    for query in &queries {
        let Ok(answers) = search_songs(query.clone()).await else {
            continue;
        };
        answered = true;
        if keep(&mut kept, song, &answers) {
            break;
        }
    }
    if kept.is_none() {
        for query in song.exact_queries() {
            let Ok(answers) = search_exact(query).await else {
                continue;
            };
            answered = true;
            if keep(&mut kept, song, &answers) {
                break;
            }
        }
    }
    if let Some((_, track)) = kept {
        return Ok(Some(track));
    }
    if song.duration_ms > 0 && !song.artist.trim().is_empty() {
        if let Ok(answers) = search_videos(queries[0].clone()).await {
            return Ok(transfer::best_video(song, &answers).map(|(_, track)| track.clone()));
        }
    }
    if answered {
        Ok(None)
    } else {
        Err(())
    }
}

/// Keeps the best of `answers` when it beats what was kept; true once it is sure enough to stop.
fn keep(kept: &mut Option<(f32, Track)>, song: &Wanted, answers: &[Track]) -> bool {
    let Some((score, track)) = transfer::best(song, answers) else {
        return false;
    };
    if kept.as_ref().is_none_or(|(best, _)| score > *best) {
        *kept = Some((score, track.clone()));
    }
    score >= transfer::SURE
}

/// Where the secret Spotify's web player proves itself with is kept, by its version, by
/// people who follow its changes.
const SPOTIFY_SECRETS: &str =
    "https://raw.githubusercontent.com/xyloflake/spot-secrets-go/main/secrets/secretDict.json";
/// The name the web player's service knows the question for a playlist's songs by.
const SPOTIFY_PLAYLIST_QUESTION: &str =
    "86dde7b9d9356e2369414647cf6950cfed96e778e129cfdfc99aea6c1613b3b0";
/// How many songs Spotify's page shows, and its service hands over at a time.
const SPOTIFY_PAGE: usize = 100;

/// All the songs of a Spotify playlist, past the hundred its page shows: asked of its web
/// player's own service, the way the player asks. Spotify promises none of this and
/// changes every part of it: where a step fails, what was read until then stands.
async fn spotify_whole(youtube: &YouTube, id: &str) -> Option<Vec<Wanted>> {
    use serde_json::json;
    let http = youtube.http();
    let get = |address: &str| http.get(address).header("User-Agent", BROWSER);
    let secrets: Value = get(SPOTIFY_SECRETS).send().await.ok()?.json().await.ok()?;
    let (version, secret) = secrets
        .as_object()?
        .iter()
        .filter_map(|(version, secret)| Some((version.parse::<u32>().ok()?, secret)))
        .max_by_key(|(version, _)| *version)?;
    // The code is made of the secret, each number of it turned by its place, and of the
    // time: Spotify's own, which a clock set wrong does not tell.
    let key: String = secret
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(place, number)| {
            Some((number.as_u64()? ^ (place as u64 % 33 + 9)).to_string())
        })
        .collect();
    let front = get("https://open.spotify.com/").send().await.ok()?;
    let theirs = front
        .headers()
        .get("date")
        .and_then(|date| chrono::DateTime::parse_from_rfc2822(date.to_str().ok()?).ok());
    let code = totp(
        key.as_bytes(),
        theirs.map_or_else(|| chrono::Utc::now().timestamp(), |date| date.timestamp()) as u64,
    );
    let token = format!("https://open.spotify.com/api/token?reason=init&productType=web-player&totp={code}&totpServer={code}&totpVer={version}");
    let token: Value = get(&token)
        .header("Referer", "https://open.spotify.com/")
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let (access, client) = (token["accessToken"].as_str()?, token["clientId"].as_str()?);
    let device = format!("{:032x}", fastrand::u128(..));
    let device = format!(
        "{}-{}-{}-{}-{}",
        &device[..8],
        &device[8..12],
        &device[12..16],
        &device[16..20],
        &device[20..]
    );
    let player = json!({ "client_data": { "client_version": "1.2.99", "client_id": client, "js_sdk_data": {
        "device_brand": "unknown", "device_model": "unknown", "os": "windows", "os_version": "NT 10.0", "device_id": device, "device_type": "computer" } } });
    let granted = http
        .post("https://clienttoken.spotify.com/v1/clienttoken")
        .header("User-Agent", BROWSER)
        .header("Accept", "application/json")
        .json(&player);
    let granted: Value = granted.send().await.ok()?.json().await.ok()?;
    let client_token = granted["granted_token"]["token"].as_str()?;

    let mut songs = Vec::new();
    for from in (0..).step_by(SPOTIFY_PAGE) {
        let question = json!({ "operationName": "fetchPlaylist",
            "variables": { "uri": format!("spotify:playlist:{id}"), "offset": from, "limit": SPOTIFY_PAGE, "enableWatchFeedEntrypoint": false, "includeEpisodeContentRatingsV2": true },
            "extensions": { "persistedQuery": { "version": 1, "sha256Hash": SPOTIFY_PLAYLIST_QUESTION } } });
        let asked = http
            .post("https://api-partner.spotify.com/pathfinder/v1/query")
            .bearer_auth(access)
            .header("client-token", client_token)
            .header("app-platform", "WebPlayer");
        let asked = asked
            .header("User-Agent", BROWSER)
            .header("Origin", "https://open.spotify.com")
            .header("Referer", "https://open.spotify.com/")
            .json(&question);
        let answer: Option<Value> = async { asked.send().await.ok()?.json().await.ok() }.await;
        let Some(page) = answer
            .as_ref()
            .and_then(|answer| answer["data"]["playlistV2"]["content"].as_object())
        else {
            break;
        };
        let items = page
            .get("items")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        songs.extend(spotify_whole_items(items));
        if items.is_empty()
            || from + SPOTIFY_PAGE
                >= page.get("totalCount").and_then(Value::as_u64).unwrap_or(0) as usize
        {
            break;
        }
    }
    Some(songs)
}

/// Extracts tracks (including album title) from Spotify's pathfinder `playlistV2.content.items`.
fn spotify_whole_items(items: &[Value]) -> Vec<Wanted> {
    items
        .iter()
        .filter_map(|item| {
            let song = &item["itemV2"]["data"];
            let title = song["name"]
                .as_str()
                .filter(|_| song["__typename"] == "Track")?
                .to_owned();
            let artist = song["artists"]["items"]
                .as_array()?
                .iter()
                .filter_map(|artist| artist["profile"]["name"].as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let duration_ms = song["trackDuration"]["totalMilliseconds"]
                .as_u64()
                .unwrap_or(0);
            let album = song["albumOfTrack"]["name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned);
            Some(Wanted {
                title,
                artist,
                duration_ms,
                album,
                isrc: None,
            })
        })
        .collect()
}

/// The six digits a secret and a moment make: RFC 6238's, with SHA-1 and steps of thirty seconds.
fn totp(key: &[u8], seconds: u64) -> String {
    use sha1::{Digest, Sha1};
    // HMAC, by hand: the key over a block, turned one way inside the hash and another outside it.
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        block[..20].copy_from_slice(&Sha1::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha1::new()
        .chain_update(block.map(|byte| byte ^ 0x36))
        .chain_update((seconds / 30).to_be_bytes())
        .finalize();
    let hash = Sha1::new()
        .chain_update(block.map(|byte| byte ^ 0x5c))
        .chain_update(inner)
        .finalize();
    let at = usize::from(hash[19] & 0xf);
    let number = u32::from_be_bytes([hash[at] & 0x7f, hash[at + 1], hash[at + 2], hash[at + 3]]);
    format!("{:06}", number % 1_000_000)
}

/// The name and the songs of the list a page of Apple Music shows. The page carries its
/// name for search engines and its songs for its own script.
fn apple(page: &str) -> Option<(String, Vec<Wanted>)> {
    let script = |opening: &str| {
        Some(
            page.split_once(opening)?
                .1
                .split_once('>')?
                .1
                .split_once("</script>")?
                .0,
        )
    };
    let said = |opening: &str| serde_json::from_str::<Value>(script(opening)?).ok();
    let (name, is_album) = if let Some(name) =
        said("<script id=schema:music-playlist").and_then(|v| v["name"].as_str().map(str::to_owned))
    {
        (name, false)
    } else {
        let name = said("<script id=schema:music-album")?["name"]
            .as_str()?
            .to_owned();
        (name, true)
    };
    let mut songs = Vec::new();
    let default_album = is_album.then_some(name.as_str());
    songs_in(
        &said(r#"id="serialized-server-data""#)?,
        default_album,
        &mut songs,
    );
    Some((name, songs))
}

/// Every song in what a page carries, wherever it is in it: what has a title, an artist
/// and a length.
fn songs_in(value: &Value, default_album: Option<&str>, songs: &mut Vec<Wanted>) {
    match value {
        Value::Object(fields) => match (
            fields.get("title").and_then(Value::as_str),
            fields.get("artistName").and_then(Value::as_str),
            fields.get("duration").and_then(Value::as_u64),
        ) {
            (Some(title), Some(artist), Some(duration_ms)) => {
                let album = fields
                    .get("albumName")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .or(default_album)
                    .map(str::to_owned);
                songs.push(Wanted {
                    title: title.to_owned(),
                    artist: artist.to_owned(),
                    duration_ms,
                    album,
                    isrc: None,
                });
            }
            _ => fields
                .values()
                .for_each(|inner| songs_in(inner, default_album, songs)),
        },
        Value::Array(items) => items
            .iter()
            .for_each(|inner| songs_in(inner, default_album, songs)),
        _ => {}
    }
}

/// The name and the songs of the list a page of Spotify's embedded player shows. The page
/// carries them as JSON for its own script; it lists a hundred songs at the most.
fn spotify(page: &str) -> Option<(String, Vec<Wanted>)> {
    let (_, data) = page.split_once(r#"<script id="__NEXT_DATA__""#)?;
    let data = data.split_once('>')?.1.split_once("</script>")?.0;
    let data: Value = serde_json::from_str(data).ok()?;
    let list = &data["props"]["pageProps"]["state"]["data"]["entity"];
    let name = list["name"].as_str()?.to_owned();
    let default_album = (list["type"].as_str() == Some("album")).then_some(name.as_str());
    let songs: Vec<Wanted> = list["trackList"]
        .as_array()?
        .iter()
        .filter_map(|song| {
            Some(Wanted {
                title: song["title"].as_str()?.to_owned(),
                // Its artists come as one text, a hard space after each comma.
                artist: song["subtitle"]
                    .as_str()
                    .unwrap_or_default()
                    .replace('\u{a0}', " "),
                duration_ms: song["duration"].as_u64().unwrap_or(0),
                album: default_album.map(str::to_owned),
                isrc: None,
            })
        })
        .collect();
    Some((name, songs))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn track(id: &str, title: &str, artist: &str, seconds: u64) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: seconds * 1000,
            explicit: false,
        }
    }

    #[tokio::test]
    #[ignore = "reads public YouTube Music lists over the network"]
    async fn public_youtube_music_album_and_playlist_links_import() {
        let youtube = YouTube::new().unwrap();
        let album =
            "https://music.youtube.com/playlist?list=OLAK5uy_khL-3qIv3An2R3B0mBXdO7vgCo3P-GA5c";
        let (name, tracks, missed) = list(&youtube, album, &|_, _| ()).await.unwrap();
        assert_eq!(name, "Cigarettes After Sex");
        assert_eq!(tracks.len(), 10);
        assert!(missed.is_empty());
        assert_eq!(tracks.first().unwrap().title, "K.");
        assert_eq!(tracks.last().unwrap().title, "Young & Dumb");

        let playlist = "https://music.youtube.com/playlist?list=PLcU2QLIBn7eo";
        let (name, tracks, missed) = list(&youtube, playlist, &|_, _| ()).await.unwrap();
        assert_eq!(name, "睡前");
        assert!(!tracks.is_empty());
        assert!(missed.is_empty());
    }

    #[tokio::test]
    #[ignore = "reads a public YouTube Music playlist with multiple pages over the network"]
    async fn public_youtube_music_playlist_imports_past_its_first_page() {
        let youtube = YouTube::new().unwrap();
        let (name, tracks, _) = list(
            &youtube,
            "https://music.youtube.com/playlist?list=PLFDRC9rgfQf8",
            &|_, _| (),
        )
        .await
        .unwrap();
        assert_eq!(name, "SjK 1000 Songs");
        assert!(tracks.len() > 100, "only {} tracks imported", tracks.len());
    }

    #[tokio::test]
    #[ignore = "reads a public Spotify playlist of more than a hundred songs over the network"]
    async fn a_spotify_playlist_is_read_past_the_hundred_songs_its_page_shows() {
        let youtube = YouTube::new().unwrap();
        let whole = spotify_whole(&youtube, "37i9dQZF1DX4UtSsGT1Sbe")
            .await
            .unwrap();
        assert!(whole.len() > 100, "only {} songs read", whole.len());
        assert!(whole
            .iter()
            .all(|song| !song.title.is_empty() && !song.artist.is_empty() && song.duration_ms > 0));
    }

    #[test]
    fn a_code_is_made_of_a_secret_and_a_moment_as_the_standard_has_it() {
        // RFC 6238's own examples, their last six digits.
        assert_eq!(totp(b"12345678901234567890", 59), "287082");
        assert_eq!(totp(b"12345678901234567890", 1_111_111_109), "081804");
        assert_eq!(totp(&[b'k'; 80], 59).len(), 6);
    }

    #[test]
    fn spotifys_page_for_embedded_players_names_the_list_and_its_songs() {
        let page = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Viaje",
            "trackList":[{"title":"Global Warming (feat. Sensato)","subtitle":"Pitbull, Sensato","duration":85400},{"title":"Sin autor"},{"subtitle":"sin título"}]}}}}}}</script></html>"#;
        let song = |title: &str, artist: &str, duration_ms| Wanted {
            title: title.into(),
            artist: artist.into(),
            duration_ms,
            album: None,
            isrc: None,
        };
        assert_eq!(
            spotify(page),
            Some((
                "Viaje".into(),
                vec![
                    song("Global Warming (feat. Sensato)", "Pitbull, Sensato", 85400),
                    song("Sin autor", "", 0)
                ]
            ))
        );
        assert_eq!(spotify("<html>Update your browser</html>"), None);
        assert_eq!(
            spotify(r#"<script id="__NEXT_DATA__">{"props":{}}</script>"#),
            None
        );
    }

    #[test]
    fn spotify_whole_extracts_album_titles() {
        let items: Value = serde_json::json!([
            {
                "itemV2": {
                    "data": {
                        "__typename": "Track",
                        "name": "One More Time",
                        "artists": { "items": [{ "profile": { "name": "Daft Punk" } }] },
                        "trackDuration": { "totalMilliseconds": 320000 },
                        "albumOfTrack": { "name": "Discovery" }
                    }
                }
            },
            {
                "itemV2": { "data": { "__typename": "Episode", "name": "Skip me" } }
            }
        ]);
        let parsed = spotify_whole_items(items.as_array().unwrap());
        assert_eq!(
            parsed,
            vec![Wanted {
                title: "One More Time".into(),
                artist: "Daft Punk".into(),
                duration_ms: 320_000,
                album: Some("Discovery".into()),
                isrc: None,
            }]
        );
    }

    #[test]
    fn apple_musics_page_names_the_list_and_carries_its_songs_wherever_they_are() {
        let page = r#"<script id=schema:music-album type="application/ld+json">{"name":"Música de Fondo"}</script>
            <script type="application/json" id="serialized-server-data">[{"data":{"title":"not a song","sections":[{"items":[
            {"title":"Sombras","artistName":"Zoé","duration":252322},{"title":"Soñé","artistName":"Zoé","duration":226627}]}]}}]</script>"#;
        let song = |title: &str, duration_ms| Wanted {
            title: title.into(),
            artist: "Zoé".into(),
            duration_ms,
            album: Some("Música de Fondo".into()),
            isrc: None,
        };
        assert_eq!(
            apple(page),
            Some((
                "Música de Fondo".into(),
                vec![song("Sombras", 252322), song("Soñé", 226627)]
            ))
        );
        assert_eq!(apple("<html></html>"), None);
    }

    #[test]
    fn deezer_parser_reads_playlist_album_isrc_and_paging() {
        let playlist = serde_json::json!({
            "title": "En mode 60",
            "nb_tracks": 50,
            "tracklist": "https://api.deezer.com/playlist/908622995/tracks",
            "tracks": {
                "data": [{
                    "title": "Hey Jude (Remastered 2015)",
                    "duration": 429,
                    "isrc": "GBUM71505902",
                    "artist": { "name": "The Beatles" },
                    "album": { "title": "1 (Remastered 2015)" }
                }],
                "next": "https://api.deezer.com/playlist/908622995/tracks?index=1"
            }
        });
        let parsed = deezer_list(&playlist, false).unwrap();
        assert_eq!(parsed.name, "En mode 60");
        assert_eq!(
            parsed.next.as_deref(),
            Some("https://api.deezer.com/playlist/908622995/tracks?index=1")
        );
        assert_eq!(
            parsed.tracks,
            vec![Wanted {
                title: "Hey Jude (Remastered 2015)".into(),
                artist: "The Beatles".into(),
                duration_ms: 429_000,
                album: Some("1 (Remastered 2015)".into()),
                isrc: Some("GBUM71505902".into()),
            }]
        );

        let page2 = serde_json::json!({
            "data": [{
                "title": "What a Wonderful World",
                "duration": 140,
                "isrc": "ES6601404373",
                "artist": { "name": "Louis Armstrong" },
                "album": { "title": "Georgia on My Mind" }
            }]
        });
        let (more, next) = deezer_page(&page2, None).unwrap();
        assert_eq!(more.len(), 1);
        assert_eq!(more[0].isrc.as_deref(), Some("ES6601404373"));
        assert_eq!(next, None);

        let err = serde_json::json!({ "error": { "type": "DataException", "code": 800 } });
        assert!(deezer_list(&err, false).is_none());
    }

    #[test]
    fn lastfm_parser_reads_loved_tracks_pages_and_errors() {
        let json = serde_json::json!({
            "lovedtracks": {
                "track": [
                    { "name": "Creep", "artist": { "name": "Radiohead" } },
                    { "name": "Soñé", "artist": { "#text": "Zoé" } }
                ],
                "@attr": { "user": "rj", "page": "1", "totalPages": "3" }
            }
        });
        let (tracks, pages) = lastfm_loved_page(&json).unwrap();
        assert_eq!(pages, 3);
        assert_eq!(tracks.len(), 2);
        assert_eq!(
            tracks[0],
            Wanted {
                title: "Creep".into(),
                artist: "Radiohead".into(),
                duration_ms: 0,
                album: None,
                isrc: None
            }
        );
        assert_eq!(tracks[1].artist, "Zoé");

        // Single-object track form.
        let single = serde_json::json!({
            "lovedtracks": { "track": { "name": "Solo", "artist": { "name": "Artist" } }, "@attr": { "totalPages": "1" } }
        });
        assert_eq!(lastfm_loved_page(&single).unwrap().0.len(), 1);

        assert_eq!(
            lastfm_loved_page(&serde_json::json!({ "error": 6, "message": "User not found" })),
            Err(LastFmError::UnknownUser)
        );
        assert_eq!(
            lastfm_loved_page(&serde_json::json!({ "error": 10, "message": "Invalid API key" })),
            Err(LastFmError::InvalidKey)
        );
        assert_eq!(
            lastfm_loved_page(&serde_json::json!({ "error": 17, "message": "Login required" })),
            Err(LastFmError::Private)
        );
    }

    #[test]
    fn csv_reader_builds_selected_pending_lists_and_rejects_bad_bytes() {
        let csv =
            b"Track name,Artist name,Playlist name,ISRC\nCreep,Radiohead,Favorites,GBAYE9200070\n";
        let lists = read_csv(csv, Some("my_export.csv")).unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, "Favorites");
        assert!(lists[0].selected);
        assert_eq!(lists[0].wanted[0].isrc.as_deref(), Some("GBAYE9200070"));

        assert!(read_csv(&[0xFF, 0xFE, 0x00], Some("bad.csv")).is_err());
    }

    #[tokio::test]
    async fn find_tries_isrc_first_and_short_circuits_on_close_enough_hit() {
        let song = Wanted {
            title: "Hey Jude".into(),
            artist: "The Beatles".into(),
            duration_ms: 429_000,
            album: Some("1".into()),
            isrc: Some("gb-um7-15-05902".into()),
        };
        let asked = RefCell::new(Vec::new());
        let matched = find_with(
            &song,
            |query| {
                asked.borrow_mut().push(query.clone());
                async move {
                    if query == "GBUM71505902" {
                        Ok(vec![track("isrc-hit", "Hey Jude", "The Beatles", 429)])
                    } else {
                        Ok(Vec::new())
                    }
                }
            },
            |_| async { Ok(Vec::new()) },
            |_| async { Ok(Vec::new()) },
        )
        .await
        .unwrap();
        assert_eq!(matched.unwrap().id, "isrc-hit");
        assert_eq!(
            *asked.borrow(),
            vec!["GBUM71505902"],
            "ISRC hit stops before title/artist queries"
        );
    }

    #[tokio::test]
    async fn find_rejects_poor_isrc_result_and_falls_back_to_regular_queries() {
        let song = Wanted {
            title: "Hey Jude".into(),
            artist: "The Beatles".into(),
            duration_ms: 429_000,
            album: None,
            isrc: Some("GBUM71505902".into()),
        };
        let asked = RefCell::new(Vec::new());
        let matched = find_with(
            &song,
            |query| {
                asked.borrow_mut().push(query.clone());
                async move {
                    if query == "GBUM71505902" {
                        // Wrong song returned for ISRC: does not pass CLOSE_ENOUGH.
                        Ok(vec![track("wrong", "Something Else", "Other Band", 200)])
                    } else {
                        Ok(vec![track("fallback-hit", "Hey Jude", "The Beatles", 429)])
                    }
                }
            },
            |_| async { Ok(Vec::new()) },
            |_| async { Ok(Vec::new()) },
        )
        .await
        .unwrap();
        assert_eq!(matched.unwrap().id, "fallback-hit");
        assert_eq!(asked.borrow()[0], "GBUM71505902");
        assert!(
            asked.borrow().len() >= 2,
            "falls back to title/artist queries when ISRC result is below threshold"
        );
    }
}
