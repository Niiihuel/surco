//! YouTube Music without an account: the pages of its own site, and the audio of its videos, which has no DRM.
//!
//! Everything of it has an address that begins with [`SCHEME`], so a queue can have songs of both services.

use std::collections::HashSet;

use futures_util::future::join_all;
use serde_json::{Value, json};

use crate::connect::Source;
use crate::models::{Category, Home, Item, Kind, Look, LyricLine, Lyrics, Section, Track};
use crate::mp4;
use crate::parse::{id, list, text};
use crate::{BROWSER, Engine, Error, Result, now_ms};

pub const SCHEME: &str = "youtube:";
const SITE: &str = "https://music.youtube.com";
const SITE_VERSION: &str = "1.20261201.01.00";
/// The one that gets addresses which open as they are.
const PLAYER_NAME: &str = "VISIONOS";
const PLAYER_VERSION: &str = "1.02";
const PLAYER_BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
/// A device that YouTube refuses is not another one again before this.
const RENEWED_MS: u64 = 30 * 60 * 1000;
const REFUSED: &str = "YouTube does not give its music to this device now. Try again later, or choose Spotify in Settings.";
/// AAC at 128 kbps in MP4, which every platform plays.
const AUDIO: u64 = 140;
/// Stops a list whose pages never end.
const MOST_PAGES: usize = 100;
/// How long what goes behind a song is.
const CLIP: f64 = 8.0;
/// What a search is narrowed to.
const SONGS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
const VIDEOS: &str = "EgWKAQIQAWoMEA4QChADEAQQCRAF";
const ALBUMS: &str = "EgWKAQIYAWoMEA4QChADEAQQCRAF";
const ARTISTS: &str = "EgWKAQIgAWoMEA4QChADEAQQCRAF";
const PLAYLISTS: &str = "EgeKAQQoAEABagwQDhAKEAMQBBAJEAU=";
/// The lists of the site: rows, cards and buttons.
const SHELVES: [&str; 4] = ["musicShelfRenderer", "musicPlaylistShelfRenderer", "musicCarouselShelfRenderer", "gridRenderer"];

/// Whether an address is of YouTube.
pub fn owns(address: &str) -> bool {
    address.starts_with(SCHEME)
}

/// An album, a playlist, an artist or any other page.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub name: String,
    /// Whose it is.
    pub owner: String,
    pub detail: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub tracks: Vec<Track>,
    pub sections: Vec<Section>,
}

fn missing(what: &str) -> Error {
    Error::Data(format!("YouTube has no {what} there"))
}

impl Engine {
    /// The name YouTube gave this device, which keeps it as a browser does. Once it refuses that one it gives another,
    /// and when it refuses that too there is no more to do for a while.
    async fn visitor(&self, refused: Option<&str>) -> Result<String> {
        let _asking = self.visit.lock().await;
        let (name, renewed) = self.device(|device| (device.visitor.clone(), device.renewed_at));
        if !name.is_empty() && refused.is_none_or(|refused| refused != name) {
            return Ok(name);
        }
        if refused.is_some() && now_ms().saturating_sub(renewed) < RENEWED_MS {
            return Err(Error::Auth(REFUSED.into()));
        }
        let answer = self.http.get("https://www.youtube.com/sw.js_data").header("User-Agent", PLAYER_BROWSER).send().await?;
        let answer = answer.error_for_status()?.text().await?;
        // It begins with a mark that keeps it from being run.
        let data: Value = serde_json::from_str(&answer[answer.find('[').unwrap_or(0)..])?;
        let name = text(&data[0][2][0][0][13]).ok_or_else(|| Error::Data("YouTube did not take this device".into()))?;
        self.store.update(|saved| {
            saved.device.visitor = name.clone();
            saved.device.renewed_at = if refused.is_some() { now_ms() } else { renewed };
        })?;
        Ok(name)
    }

    /// Asks what the site asks. `more` goes in the address.
    async fn ask(&self, operation: &str, mut body: Value, more: &str) -> Result<Value> {
        let visitor = self.visitor(None).await?;
        body["context"]["client"] = json!({ "clientName": "WEB_REMIX", "clientVersion": SITE_VERSION, "hl": self.config.language, "visitorData": visitor });
        let ask = self.http.post(format!("{SITE}/youtubei/v1/{operation}?prettyPrint=false{more}"));
        let ask = ask.header("User-Agent", BROWSER).header("Origin", SITE).header("X-Goog-Visitor-Id", visitor);
        let answer = ask.json(&body).send().await?;
        let status = answer.status();
        if !status.is_success() {
            return Err(Error::Data(format!("YouTube answered {} to {operation}", status.as_u16())));
        }
        Ok(answer.json().await?)
    }

    async fn look(&self, page: &str, params: &str) -> Result<Value> {
        let mut body = json!({ "browseId": page });
        if !params.is_empty() {
            body["params"] = params.into();
        }
        self.ask("browse", body, "").await
    }

    /// What YouTube offers first.
    pub async fn youtube_home(&self) -> Result<Home> {
        let mut page = self.look("FEmusic_home", "").await?;
        let mut sections = shelves(&page);
        // It comes two or three shelves at a time.
        for _ in 0..3 {
            let next = every(&page, &["nextContinuationData"]).first().and_then(|next| text(&next["continuation"]));
            let Some(next) = next else { break };
            let more = format!("&ctoken={next}&continuation={next}&type=next");
            // What came already is worth showing.
            let Ok(answer) = self.ask("browse", json!({}), &more).await else { break };
            sections.extend(shelves(&answer));
            page = answer;
        }
        Ok(Home { filters: Vec::new(), greeting: String::new(), sections })
    }

    /// What came out lately, and what is heard most.
    pub async fn youtube_new(&self) -> Result<Home> {
        let (new, charts) = tokio::join!(self.look("FEmusic_new_releases", ""), self.look("FEmusic_charts", ""));
        let mut sections = shelves(&new?);
        sections.extend(charts.iter().flat_map(shelves));
        Ok(Home { filters: Vec::new(), greeting: String::new(), sections })
    }

    /// The moods and genres music can be looked for in.
    pub async fn youtube_browse(&self) -> Result<Vec<Category>> {
        let page = self.look("FEmusic_moods_and_genres", "").await?;
        let buttons = every(&page, &["musicNavigationButtonRenderer"]).into_iter().filter_map(|button| {
            let to = &button["clickCommand"]["browseEndpoint"];
            Some(Category {
                uri: format!("{SCHEME}page:{}:{}", text(&to["browseId"])?, to["params"].as_str().unwrap_or_default()),
                name: joined(&button["buttonText"]),
                cover_url: None,
                color: (button["solid"]["leftStripeColor"].as_u64().unwrap_or(0) & 0xff_ff_ff) as u32,
            })
        });
        Ok(buttons.collect())
    }

    /// The best of each kind for some words: songs, videos, artists, albums and playlists.
    pub async fn youtube_search(&self, words: &str) -> Result<[Vec<Item>; 5]> {
        let words = words.trim();
        if words.is_empty() {
            return Ok(Default::default());
        }
        let of = async |params: &str| {
            let answer = self.ask("search", json!({ "query": words, "params": params }), "").await?;
            Ok::<_, Error>(shelves(&answer).into_iter().flat_map(|shelf| shelf.items).collect::<Vec<_>>())
        };
        let (songs, videos, artists, albums, playlists) = tokio::join!(of(SONGS), of(VIDEOS), of(ARTISTS), of(ALBUMS), of(PLAYLISTS));
        // One that failed only leaves its kind out.
        Ok([songs?, videos.unwrap_or_default(), artists.unwrap_or_default(), albums.unwrap_or_default(), playlists.unwrap_or_default()])
    }

    /// Whatever an address of YouTube opens, but a song.
    pub async fn youtube_sheet(&self, address: &str) -> Result<Sheet> {
        let (kind, name) = address.strip_prefix(SCHEME).and_then(|rest| rest.split_once(':')).ok_or_else(|| missing("page"))?;
        match kind {
            "album" => self.youtube_album(address, name).await,
            "artist" => self.youtube_artist(name).await,
            "playlist" => self.youtube_playlist(name).await,
            "page" => {
                let (page, params) = name.split_once(':').unwrap_or((name, ""));
                let answer = self.look(page, params).await?;
                let title = every(&answer, &["musicHeaderRenderer"]).first().map(|header| joined(&header["title"]));
                Ok(Sheet { name: title.unwrap_or_default(), sections: shelves(&answer), ..Sheet::default() })
            }
            _ => Err(missing("page")),
        }
    }

    async fn youtube_album(&self, address: &str, name: &str) -> Result<Sheet> {
        let page = self.look(name, "").await?;
        let header = *every(&page, &["musicResponsiveHeaderRenderer"]).first().ok_or_else(|| missing("album"))?;
        let (artist, artist_uri) = credits(list(&header["straplineTextOne"]["runs"]));
        let sheet = Sheet {
            name: joined(&header["title"]),
            detail: list(&header["subtitle"]["runs"]).last().and_then(|run| text(&run["text"])).unwrap_or_default(),
            cover_url: cover(&header["thumbnail"]),
            owner: artist,
            ..Sheet::default()
        };
        // Its page has the videos of those that have one. The list that its button plays has the songs.
        let songs = every(header, &["playlistId"]).into_iter().filter_map(Value::as_str).find(|id| id.starts_with("OLAK5uy_"));
        let songs = match songs {
            Some(songs) => self.rows(&format!("VL{songs}")).await.map(|(_, tracks)| tracks).unwrap_or_default(),
            None => Vec::new(),
        };
        let songs = if songs.is_empty() { shelves(&page).into_iter().take(1).flat_map(tracks).collect() } else { songs };
        // What the page says once is not repeated in each of its songs.
        let tracks = songs.into_iter().map(|track| Track {
            album: sheet.name.clone(),
            album_uri: Some(address.to_owned()),
            cover_url: sheet.cover_url.clone(),
            artist: if track.artist.is_empty() { sheet.owner.clone() } else { track.artist },
            artist_uri: track.artist_uri.or_else(|| artist_uri.clone()),
            ..track
        });
        Ok(Sheet { tracks: tracks.collect(), ..sheet })
    }

    async fn youtube_playlist(&self, name: &str) -> Result<Sheet> {
        let (page, tracks) = self.rows(&format!("VL{name}")).await?;
        let header = *every(&page, &["musicResponsiveHeaderRenderer"]).first().ok_or_else(|| missing("playlist"))?;
        let owner = text(&header["facepile"]["avatarStackViewModel"]["text"]["content"]);
        let description = every(header, &["musicDescriptionShelfRenderer"]).first().map(|about| joined(&about["description"]));
        Ok(Sheet {
            name: joined(&header["title"]),
            owner: owner.unwrap_or_else(|| joined(&header["straplineTextOne"])),
            detail: counted(tracks.len()),
            description: description.filter(|about| !about.is_empty()),
            cover_url: cover(&header["thumbnail"]).or_else(|| tracks.first()?.cover_url.clone()),
            tracks,
            sections: Vec::new(),
        })
    }

    /// The page of a list, and every one of its songs. A part that fails fails all of it, so a short list is never
    /// taken for the whole.
    async fn rows(&self, list: &str) -> Result<(Value, Vec<Track>)> {
        let page = self.look(list, "").await?;
        let mut songs = every(&page, &["musicPlaylistShelfRenderer"]).first().map(|shelf| tracks(shelf_of(shelf))).unwrap_or_default();
        let mut next = continuation(&page);
        for _ in 0..MOST_PAGES {
            let Some(token) = next else { break };
            let more = self.ask("browse", json!({ "continuation": token }), "").await?;
            let rows = every(&more, &["musicResponsiveListItemRenderer"]);
            if rows.is_empty() {
                break;
            }
            songs.extend(rows.into_iter().filter_map(song));
            next = continuation(&more);
        }
        Ok((page, songs))
    }

    async fn youtube_artist(&self, name: &str) -> Result<Sheet> {
        let page = self.look(name, "").await?;
        let header = *every(&page, &["musicImmersiveHeaderRenderer", "musicVisualHeaderRenderer"]).first().ok_or_else(|| missing("artist"))?;
        let found = every(&page, &SHELVES);
        // Each shelf has only the first ones, and in its title where all of them are.
        let sections = join_all(found.into_iter().map(async |shelf: &Value| {
            let own = shelf_of(shelf);
            let to = &title_of(shelf)["runs"][0]["navigationEndpoint"]["browseEndpoint"];
            let Some(all) = to["browseId"].as_str() else { return own };
            let songs = own.items.iter().all(|item| item.kind == Kind::Track);
            let items = if all.starts_with("VL") && songs {
                self.rows(all).await.map(|(_, tracks)| tracks.into_iter().map(Item::from).collect::<Vec<_>>())
            } else if all.starts_with("MPAD") {
                let all = self.look(all, to["params"].as_str().unwrap_or_default()).await;
                all.map(|all| shelves(&all).into_iter().flat_map(|shelf| shelf.items).collect())
            } else {
                return own;
            };
            match items {
                Ok(items) if items.len() > own.items.len() => Section { items, ..own },
                _ => own,
            }
        }));
        let mut sections = sections.await;
        sections.retain(|shelf| !shelf.items.is_empty());
        let songs = sections.iter().position(|shelf| shelf.title == "Top songs");
        Ok(Sheet {
            name: joined(&header["title"]),
            detail: joined(&header["monthlyListenerCount"]),
            cover_url: cover(&header["thumbnail"]).or_else(|| cover(&header["foregroundThumbnail"])),
            tracks: songs.map(|at| tracks(sections.remove(at))).unwrap_or_default(),
            sections,
            ..Sheet::default()
        })
    }

    /// What YouTube plays after a song, that one first. `playlist` is the radio, or empty for the song alone.
    async fn follow(&self, video: &str, playlist: &str) -> Result<(Value, Vec<Track>)> {
        let mut body = json!({ "enablePersistentPlaylistPanel": true, "isAudioOnly": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL" });
        for (name, value) in [("videoId", video), ("playlistId", playlist)] {
            if !value.is_empty() {
                body[name] = value.into();
            }
        }
        let answer = self.ask("next", body, "").await?;
        let songs = every(&answer, &["playlistPanelVideoRenderer"]).into_iter().filter_map(|row| {
            let runs = list(&row["longBylineText"]["runs"]);
            let (artist, artist_uri) = credits(runs);
            let album = runs.iter().find_map(|run| match goes(run) {
                Some((uri, Kind::Album)) => Some((uri, text(&run["text"])?)),
                _ => None,
            });
            let (album_uri, album) = album.unzip();
            let name = text(&row["videoId"])?;
            Some(Track {
                uri: format!("{SCHEME}track:{name}"),
                id: name,
                name: joined(&row["title"]),
                artist,
                artist_uri,
                album: album.unwrap_or_default(),
                album_uri,
                cover_url: cover(&row["thumbnail"]),
                duration_ms: time(&joined(&row["lengthText"])).unwrap_or(0),
                playable: true,
                ..Track::default()
            })
        });
        let songs = songs.collect();
        Ok((answer, songs))
    }

    /// The radio of a song, an artist or a playlist.
    pub async fn youtube_radio(&self, seed: &str) -> Result<Sheet> {
        let name = id(seed);
        let (video, playlist) = if seed.contains(":artist:") {
            let page = self.look(name, "").await?;
            let to = every(&page, &["startRadioButton"]).first().map(|button| button["buttonRenderer"]["navigationEndpoint"]["watchEndpoint"].clone());
            let to = to.ok_or_else(|| missing("radio"))?;
            (text(&to["videoId"]).unwrap_or_default(), text(&to["playlistId"]).unwrap_or_default())
        } else if seed.contains(":track:") {
            (name.to_owned(), format!("RDAMVM{name}"))
        } else {
            (String::new(), format!("RDAMPL{name}"))
        };
        let (_, tracks) = self.follow(&video, &playlist).await?;
        let first = tracks.first().ok_or_else(|| missing("radio"))?;
        let of = if seed.contains(":track:") { &first.name } else { first.artist.split(',').next().unwrap_or_default() };
        Ok(Sheet {
            name: format!("{of} Radio"),
            owner: "YouTube Music".into(),
            detail: counted(tracks.len()),
            cover_url: first.cover_url.clone(),
            tracks,
            ..Sheet::default()
        })
    }

    pub(crate) async fn youtube_autoplay(&self, track: &Track, skip: &HashSet<String>) -> Result<Vec<Track>> {
        let (_, songs) = self.follow(&track.id, &format!("RDAMVM{}", track.id)).await?;
        let mut seen: HashSet<String> = skip.iter().cloned().chain([track.uri.clone()]).collect();
        // Another version of the same song is not what comes next.
        Ok(songs.into_iter().filter(|next| !next.name.eq_ignore_ascii_case(&track.name) && seen.insert(next.uri.clone())).collect())
    }

    pub(crate) async fn youtube_tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        let found = join_all(uris.iter().map(async |uri| self.follow(id(uri), "").await.map(|(_, songs)| songs.into_iter().next()))).await;
        Ok(found.into_iter().collect::<Result<Vec<_>>>()?.into_iter().flatten().collect())
    }

    /// The words of a song, without their times.
    pub(crate) async fn youtube_lyrics(&self, track: &Track) -> Result<Lyrics> {
        let (answer, _) = self.follow(&track.id, "").await?;
        let page = every(&answer, &["browseId"]).into_iter().filter_map(Value::as_str).find(|page| page.starts_with("MPLY"));
        let page = self.look(page.ok_or_else(|| missing("lyrics"))?, "").await?;
        let shelf = *every(&page, &["musicDescriptionShelfRenderer"]).first().ok_or_else(|| missing("lyrics"))?;
        let lines = joined(&shelf["description"]);
        let lines = lines.lines().map(|line| LyricLine { start_ms: 0, end_ms: 0, words: line.trim().to_owned() });
        Ok(Lyrics {
            synced: false,
            lines: lines.filter(|line| !line.words.is_empty()).collect(),
            translations: Vec::new(),
            background: 0,
            text: 0,
            highlight: 0,
            provider: joined(&shelf["footer"]),
        })
    }

    /// The files of a video.
    async fn files(&self, video: &str) -> Result<Vec<Value>> {
        let mut visitor = self.visitor(None).await?;
        loop {
            let body = json!({
                "context": { "client": { "clientName": PLAYER_NAME, "clientVersion": PLAYER_VERSION, "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
                    "osName": "visionOS", "osVersion": "26.5.23O471", "userAgent": PLAYER_BROWSER, "hl": self.config.language, "visitorData": visitor } },
                "videoId": video, "contentCheckOk": true, "racyCheckOk": true,
            });
            let ask = self.http.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false").header("User-Agent", PLAYER_BROWSER);
            let ask = ask.header("X-YouTube-Client-Name", "101").header("X-YouTube-Client-Version", PLAYER_VERSION);
            let answer: Value = ask.header("X-Goog-Visitor-Id", &visitor).json(&body).send().await?.error_for_status()?.json().await?;
            let status = &answer["playabilityStatus"];
            if status["status"] == "OK" {
                let files: Vec<_> = list(&answer["streamingData"]["adaptiveFormats"]).iter().filter(|file| file["url"].is_string()).cloned().collect();
                // Some devices get only the beginning of every file, which would stop a song in its middle.
                let end = files.first().and_then(|file| file["contentLength"].as_str()?.parse::<u64>().ok()?.checked_sub(1));
                let whole = match (files.first(), end) {
                    (Some(file), Some(end)) => !matches!(self.part(file, end, end).await, Err(Error::Http { status: 403, .. })),
                    _ => true,
                };
                if whole {
                    return Ok(files);
                }
            } else if status["status"] != "LOGIN_REQUIRED" {
                let reason = status["reason"].as_str().unwrap_or("it does not say why");
                return Err(Error::Data(format!("YouTube does not play this: {reason}")));
            }
            visitor = self.visitor(Some(&visitor)).await?;
        }
    }

    /// Where the audio of a song is. Nothing locks it.
    pub(crate) async fn youtube_source(&self, track: &Track) -> Result<Source> {
        let files = self.files(&track.id).await?;
        // A video with other languages has one for each.
        let own = |file: &&Value| file["itag"] == AUDIO && file["audioTrack"]["audioIsDefault"] != false;
        let file = files.iter().find(own).ok_or_else(|| Error::Data("YouTube has no audio for this".into()))?;
        let url = text(&file["url"]).unwrap_or_default();
        let playlist = if cfg!(target_os = "ios") { Some(mp4::playlist(&url, &self.index(file).await?.1, "")) } else { None };
        Ok(Source { url, license_url: "", license_headers: Vec::new(), playlist })
    }

    /// The beginning of a file, up to its first piece, and where every piece is.
    async fn index(&self, file: &Value) -> Result<(Vec<u8>, Vec<mp4::Piece>)> {
        let end = file["indexRange"]["end"].as_str().and_then(|end| end.parse().ok()).ok_or_else(|| Error::Data("this file has no index".into()))?;
        let head = self.part(file, 0, end).await?;
        let pieces = mp4::pieces(&head).ok_or_else(|| Error::Data("this file has no index".into()))?;
        Ok((head, pieces))
    }

    async fn part(&self, file: &Value, from: u64, to: u64) -> Result<Vec<u8>> {
        let answer = self.http.get(file["url"].as_str().unwrap_or_default()).header("Range", format!("bytes={from}-{to}")).send().await?;
        if answer.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(Error::Http { status: answer.status().as_u16(), body: "YouTube did not give the file".into() });
        }
        Ok(answer.bytes().await?.to_vec())
    }

    /// The video of a song, if it has one.
    pub async fn youtube_video(&self, track: &Track) -> Result<Option<String>> {
        // A video has a still of itself for a cover.
        let own = track.cover_url.as_deref().is_some_and(|cover| cover.contains("ytimg.com/vi"));
        if own { Ok(Some(track.id.clone())) } else { self.official(track).await }
    }

    /// Some seconds of a video, without sound, to go behind its song.
    pub async fn youtube_clip(&self, video: &str) -> Result<Vec<u8>> {
        let files = self.files(video).await?;
        // H.264 is what every platform reads.
        let fits = files.iter().filter(|file| file["mimeType"].as_str().is_some_and(|kind| kind.contains("avc1")));
        let side = |file: &&Value| file["width"].as_u64().unwrap_or(0).min(file["height"].as_u64().unwrap_or(0));
        let file = fits.filter(|file| side(file) <= 1080).max_by_key(side).ok_or_else(|| missing("video"))?;
        let (head, pieces) = self.index(file).await?;
        let length = pieces.last().map_or(0.0, |last| last.end);
        // Past its titles, and before its end.
        let from = pieces.iter().position(|piece| piece.start >= length / 3.0).unwrap_or(0);
        let some = &pieces[from..];
        let to = some.iter().position(|piece| piece.end - some[0].start >= CLIP).unwrap_or(some.len() - 1);
        let bytes = self.part(file, some[0].from, some[to].to).await?;
        mp4::cut(&head, &bytes, some[to].end - some[0].start).ok_or_else(|| Error::Data("this video is not known".into()))
    }

    /// The official video of a song: by the same artist, and with its name.
    async fn official(&self, track: &Track) -> Result<Option<String>> {
        let artist = track.artist.split(',').next().unwrap_or_default().trim();
        let answer = self.ask("search", json!({ "query": format!("{artist} {}", track.name), "params": VIDEOS }), "").await?;
        let rows = every(&answer, &["musicResponsiveListItemRenderer"]);
        let official = rows.into_iter().filter(|row| every(row, &["musicVideoType"]).iter().any(|kind| **kind == "MUSIC_VIDEO_TYPE_OMV"));
        Ok(closest(track, official.filter_map(song).collect()).map(|video| video.id))
    }
}

/// The most seen of those with the name of the song, which is what the official one is. Others may sing it, or have
/// its words over a picture.
fn closest(track: &Track, videos: Vec<Track>) -> Option<Track> {
    let letters = |text: &str| text.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let first = |artists: &str| letters(artists.split(',').next().unwrap_or_default());
    // Without who else sings, and without what it says of itself.
    let plain = |name: &str| {
        let lower = name.to_ascii_lowercase();
        let end = ["(", "[", " ft.", " feat"].iter().filter_map(|mark| lower.find(mark)).filter(|at| *at > 0).min();
        name[..end.unwrap_or(name.len())].to_owned()
    };
    let (name, artist) = (letters(&plain(&track.name)), first(&track.artist));
    let same = |video: &Track| {
        let by = first(&video.artist);
        (by == artist || by == format!("{artist}vevo")) && plain(&video.name).split(['-', '–', '|']).any(|part| letters(part) == name)
    };
    if name.is_empty() || artist.is_empty() {
        return None;
    }
    videos.into_iter().filter(same).max_by_key(|video| video.plays)
}

/// 1.2M views, or plays, as a number.
fn count(text: &str) -> Option<u64> {
    let number = text.strip_suffix(" views").or_else(|| text.strip_suffix(" plays"))?;
    let by = match number.chars().last()? {
        'K' => 1e3,
        'M' => 1e6,
        'B' => 1e9,
        _ => 1.0,
    };
    Some((number.trim_end_matches(['K', 'M', 'B']).replace(',', "").parse::<f64>().ok()? * by) as u64)
}

fn counted(songs: usize) -> String {
    format!("{songs} {}", if songs == 1 { "song" } else { "songs" })
}

/// Everything that has one of these names, in order, however deep it is.
fn every<'a>(value: &'a Value, names: &[&str]) -> Vec<&'a Value> {
    fn look<'a>(value: &'a Value, names: &[&str], found: &mut Vec<&'a Value>) {
        match value {
            Value::Array(values) => values.iter().for_each(|value| look(value, names, found)),
            Value::Object(fields) => {
                for (name, value) in fields {
                    if names.contains(&name.as_str()) { found.push(value) } else { look(value, names, found) }
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    look(value, names, &mut found);
    found
}

/// A text, which comes in runs.
fn joined(value: &Value) -> String {
    list(&value["runs"]).iter().filter_map(|run| run["text"].as_str()).collect()
}

/// What a run or a card opens, as an address of ours.
fn goes(from: &Value) -> Option<(String, Kind)> {
    let to = &from["navigationEndpoint"];
    if let Some(video) = to["watchEndpoint"]["videoId"].as_str() {
        return Some((format!("{SCHEME}track:{video}"), Kind::Track));
    }
    let to = &to["browseEndpoint"];
    let name = to["browseId"].as_str()?;
    match to["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"].as_str()? {
        "MUSIC_PAGE_TYPE_ALBUM" => Some((format!("{SCHEME}album:{name}"), Kind::Album)),
        "MUSIC_PAGE_TYPE_ARTIST" => Some((format!("{SCHEME}artist:{name}"), Kind::Artist)),
        "MUSIC_PAGE_TYPE_PLAYLIST" => Some((format!("{SCHEME}playlist:{}", name.strip_prefix("VL")?), Kind::Playlist)),
        _ => None,
    }
}

const DOT: &str = " • ";

/// Who made it, up to the first dot, and the page of the first of them.
fn credits(runs: &[Value]) -> (String, Option<String>) {
    let who = || runs.iter().take_while(|run| run["text"] != DOT);
    let names = who().filter_map(|run| run["text"].as_str()).map(|name| if name == " & " { ", " } else { name });
    (names.collect(), who().find_map(goes).filter(|(_, kind)| *kind == Kind::Artist).map(|(uri, _)| uri))
}

/// 4:12 in milliseconds.
fn time(text: &str) -> Option<u64> {
    let parts: Vec<u64> = text.trim().split(':').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    (parts.len() > 1).then(|| parts.iter().fold(0, |sum, part| sum * 60 + part) * 1000)
}

/// The largest picture of a thumbnail. Google cuts its own to whatever size its address asks for.
fn cover(value: &Value) -> Option<String> {
    let url = every(value, &["thumbnails"]).first().and_then(|sizes| text(&list(sizes).last()?["url"]))?;
    let own = url.contains("googleusercontent.com/") || url.contains("ggpht.com/");
    match url.rsplit_once('=').filter(|_| own) {
        Some((picture, _)) => Some(format!("{picture}=w544-h544-p-l90-rj")),
        None => Some(url),
    }
}

fn continuation(page: &Value) -> Option<String> {
    every(page, &["continuationCommand"]).first().and_then(|next| text(&next["token"]))
}

fn title_of(shelf: &Value) -> &Value {
    let header = &shelf["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"];
    if header.is_null() { &shelf["title"] } else { header }
}

fn shelf_of(shelf: &Value) -> Section {
    let rows = list(&shelf["contents"]).iter().chain(list(&shelf["items"]));
    let items = rows.filter_map(|row| {
        let line = &row["musicResponsiveListItemRenderer"];
        if line.is_null() { card(&row["musicTwoRowItemRenderer"]) } else { song(line).map(Item::from).or_else(|| found(line)) }
    });
    Section { title: joined(title_of(shelf)), subtitle: None, look: Look::Shelf, items: items.collect() }
}

/// The shelves of a page that have something this app shows.
fn shelves(page: &Value) -> Vec<Section> {
    every(page, &SHELVES).into_iter().map(shelf_of).filter(|shelf| !shelf.items.is_empty()).collect()
}

fn tracks(shelf: Section) -> Vec<Track> {
    shelf.items.into_iter().filter_map(|item| item.track).collect()
}

fn column(row: &Value, at: usize) -> &Value {
    &row["flexColumns"][at]["musicResponsiveListItemFlexColumnRenderer"]["text"]
}

/// A row that plays. One that YouTube no longer has does not say which it is.
fn song(row: &Value) -> Option<Track> {
    let name = text(&row["playlistItemData"]["videoId"])?;
    let (artist, artist_uri) = credits(list(&column(row, 1)["runs"]));
    let mut track = Track {
        uri: format!("{SCHEME}track:{name}"),
        id: name,
        name: joined(column(row, 0)),
        artist,
        artist_uri,
        cover_url: cover(&row["thumbnail"]),
        playable: true,
        ..Track::default()
    };
    let last = &row["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"];
    track.duration_ms = time(&joined(last)).unwrap_or(0);
    for run in (1..list(&row["flexColumns"]).len()).flat_map(|at| list(&column(row, at)["runs"])) {
        let text = run["text"].as_str().unwrap_or_default();
        if let Some((uri, Kind::Album)) = goes(run) {
            (track.album, track.album_uri) = (text.to_owned(), Some(uri));
            continue;
        }
        track.plays = track.plays.or_else(|| count(text));
        if track.duration_ms == 0 {
            track.duration_ms = time(text).unwrap_or(0);
        }
    }
    Some(track)
}

/// A row of a search that opens a page.
fn found(row: &Value) -> Option<Item> {
    let (uri, kind) = goes(row)?;
    Some(Item { uri, name: joined(column(row, 0)), subtitle: about(column(row, 1), kind), cover_url: cover(&row["thumbnail"]), wide_url: None, kind, track: None })
}

fn card(card: &Value) -> Option<Item> {
    let (uri, kind) = goes(card)?;
    let (name, cover_url) = (joined(&card["title"]), cover(&card["thumbnailRenderer"]));
    if kind == Kind::Track {
        let (artist, artist_uri) = credits(list(&card["subtitle"]["runs"]));
        return Some(Item::from(Track { id: id(&uri).to_owned(), uri, name, artist, artist_uri, cover_url, playable: true, ..Track::default() }));
    }
    Some(Item { uri, name, subtitle: about(&card["subtitle"], kind), cover_url, wide_url: None, kind, track: None })
}

/// Whose it is or, where that is known, of what year. It begins with what it is, which the app says by itself.
fn about(line: &Value, kind: Kind) -> String {
    let line = joined(line);
    let parts = line.split(DOT).filter(|part| !["Album", "Single", "EP", "Playlist"].contains(part));
    if kind == Kind::Artist { String::new() } else { parts.take(1).collect() }
}

impl From<Track> for Item {
    fn from(track: Track) -> Self {
        Self {
            uri: track.uri.clone(),
            name: track.name.clone(),
            subtitle: track.artist.clone(),
            cover_url: track.cover_url.clone(),
            wide_url: None,
            kind: Kind::Track,
            track: Some(track),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::Config;

    fn to(page: &str, name: &str) -> Value {
        json!({ "browseEndpoint": { "browseId": name, "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": format!("MUSIC_PAGE_TYPE_{page}") } } } })
    }

    fn texts(runs: &[(&str, Value)]) -> Value {
        json!({ "runs": runs.iter().map(|(text, to)| json!({ "text": text, "navigationEndpoint": to })).collect::<Vec<_>>() })
    }

    #[test]
    fn a_row_is_a_song_with_its_artists_album_and_length() {
        let column = |text| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": text } });
        let sizes = json!([{ "url": "https://lh3.googleusercontent.com/a=w60-h60-l90-rj" }, { "url": "https://lh3.googleusercontent.com/a=w120-h120-l90-rj" }]);
        let line = texts(&[("Ana", to("ARTIST", "UCa")), (" & ", Value::Null), ("Luis", Value::Null), (DOT, Value::Null), ("Uno", to("ALBUM", "MPa")), (DOT, Value::Null), ("1:04:12", Value::Null)]);
        let row = json!({ "playlistItemData": { "videoId": "v" }, "flexColumns": [column(texts(&[("Song", Value::Null)])), column(line)], "thumbnail": { "thumbnails": sizes } });
        let track = song(&row).unwrap();
        assert_eq!((track.uri.as_str(), track.name.as_str(), track.artist.as_str(), track.album.as_str()), ("youtube:track:v", "Song", "Ana, Luis", "Uno"));
        assert_eq!((track.artist_uri.as_deref(), track.album_uri.as_deref()), (Some("youtube:artist:UCa"), Some("youtube:album:MPa")));
        assert_eq!((track.duration_ms, track.cover_url.as_deref()), (3_852_000, Some("https://lh3.googleusercontent.com/a=w544-h544-p-l90-rj")));
        assert!(song(&json!({ "flexColumns": [] })).is_none());
    }

    #[test]
    fn a_card_says_whose_it_is_and_not_what() {
        let card = |page, name, line: &str| {
            let line: Vec<_> = line.split_inclusive(DOT).flat_map(|part| match part.strip_suffix(DOT) { Some(part) => vec![part, DOT], None => vec![part] }).map(|part| (part, Value::Null)).collect();
            super::card(&json!({ "title": texts(&[("Name", Value::Null)]), "subtitle": texts(&line), "navigationEndpoint": to(page, name) })).map(|item| (item.uri, item.subtitle))
        };
        assert_eq!(card("ALBUM", "MPa", "Single • Ana • 2020"), Some(("youtube:album:MPa".into(), "Ana".into())));
        assert_eq!(card("PLAYLIST", "VLPL1", "Someone • 54 songs"), Some(("youtube:playlist:PL1".into(), "Someone".into())));
        assert_eq!(card("ARTIST", "UCa", "3M monthly audience"), Some(("youtube:artist:UCa".into(), String::new())));
        assert_eq!(card("USER_CHANNEL", "UCb", "x"), None);
    }

    #[test]
    fn the_official_video_is_the_most_seen_with_the_name_and_the_artist() {
        let track = |name: &str, artist: &str| Track { name: name.into(), artist: artist.into(), ..Track::default() };
        let video = |(name, artist, seen): &(&str, &str, &str)| Track { plays: count(seen), ..track(name, artist) };
        let videos = [
            ("Paper Moon", "Ana", "45K views"),
            ("Ana - Paper Moon ft. Luis (Official Video)", "AnaVEVO", "1.2B views"),
            ("Paper Moon (Live at the Park)", "Ana", "2.7M views"),
            ("Paper Moon Rising", "Ana", "3B views"),
            ("Paper Moon", "Someone", "9B views"),
        ];
        let found = |name, artist| closest(&track(name, artist), videos.iter().map(video).collect()).map(|video| video.plays);
        assert_eq!(found("Paper Moon (feat. Luis)", "Ana, Luis"), Some(Some(1_200_000_000)));
        assert_eq!((found("?", "Ana"), found("Moon", "Ana")), (None, None));
        assert_eq!(["743 views", "1,204 plays", "2.7M views", "2016"].map(count), [Some(743), Some(1204), Some(2_700_000), None]);
    }

    /// Reads what anybody can, as the app does.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a network"]
    async fn youtube_answers() {
        let dir = std::env::temp_dir().join(format!("stopify-youtube-{:x}", fastrand::u64(..)));
        let engine = Engine::new(Config { data_dir: dir.clone(), device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: true }).unwrap();
        let tell = |what: &str, home: &Home| home.sections.iter().for_each(|shelf| println!("{what}: {} {} {:?}", shelf.title, shelf.items.len(), shelf.items[0].name));
        let clock = Instant::now();
        let (home, new, browse, found) = tokio::join!(engine.youtube_home(), engine.youtube_new(), engine.youtube_browse(), engine.youtube_search("aurora runaway"));
        println!("pages in {:?}", clock.elapsed());
        tell("home", &home.unwrap());
        tell("new", &new.unwrap());
        let browse = browse.unwrap();
        println!("{} moods, {:?}", browse.len(), browse[0]);
        tell("mood", &Home { filters: Vec::new(), greeting: String::new(), sections: engine.youtube_sheet(&browse[0].uri).await.unwrap().sections });
        let [songs, videos, artists, albums, playlists] = found.unwrap();
        println!("{} songs, {} videos, {} artists, {} albums, {} playlists", songs.len(), videos.len(), artists.len(), albums.len(), playlists.len());
        for item in [&songs[0], &videos[0], &artists[0], &albums[0], &playlists[0]] {
            println!("  {item:?}");
        }
        let song = songs[0].track.clone().unwrap();
        for address in [song.artist_uri.clone().unwrap(), song.album_uri.clone().unwrap(), playlists[0].uri.clone(), "youtube:playlist:PLI_TwOrHUsI8MQNW0BvBAwwHYKgyiiiDB".into()] {
            let clock = Instant::now();
            let sheet = engine.youtube_sheet(&address).await.unwrap();
            println!("{address} {:?}: {:?} by {:?}, {:?}, {} songs, {:?} {:?}", clock.elapsed(), sheet.name, sheet.owner, sheet.detail, sheet.tracks.len(), sheet.cover_url, sheet.tracks.first());
            sheet.sections.iter().for_each(|shelf| println!("  {} {} {:?}", shelf.title, shelf.items.len(), (&shelf.items[0].name, &shelf.items[0].subtitle)));
        }
        for seed in [&song.uri, song.artist_uri.as_ref().unwrap(), &playlists[0].uri] {
            let radio = engine.youtube_radio(seed).await.unwrap();
            println!("{}: {}, {:?}", radio.name, radio.tracks.len(), radio.tracks[1]);
        }
        println!("{:?}", engine.tracks(std::slice::from_ref(&song.uri)).await.unwrap());
        println!("{} follow", engine.autoplay(&song, &HashSet::new()).await.unwrap().len());
        println!("{:?}", engine.lyrics(&song).await.unwrap().lines[2]);
        let source = engine.source(&song).await.unwrap();
        assert!(source.url.starts_with("https://") && source.license_url.is_empty());
        let video = engine.youtube_video(&song).await.unwrap().unwrap();
        println!("official: {video}");
        let clip = engine.youtube_clip(&video).await.unwrap();
        println!("{} bytes of video, {:?}", clip.len(), engine.device(|device| (device.visitor.len(), device.renewed_at > 0)));
        let file = std::env::temp_dir().join("youtube-clip.mp4");
        std::fs::write(&file, clip).unwrap();
        println!("{}", file.display());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
