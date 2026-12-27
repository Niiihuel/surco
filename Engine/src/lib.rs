//! Stopify's engine behind `include/MusicEngine.h`, for the app's C++.
//!
//! Spotify is the engine's business: this only turns its answers into pages and its player into calls.

mod ffi;
mod lyrics;
mod page;
mod sound;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod update;

use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use stopify_engine::connect::Command;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use stopify_engine::chromium::{self, Chromium};
use stopify_engine::device::{self, Kept};
use stopify_engine::models::{Kind, Section, Track};
use stopify_engine::player::{AudioEvent, Player};
use stopify_engine::{Config, Engine, Error, LOGIN_ENDED, Result, youtube};
use tokio::runtime::Runtime;
use tokio::sync::{Notify, mpsc, watch};

use ffi::{Configuration, Host, State, Texts, text};
use page::{Page, Part, Row, Shape, What};
use sound::{Phone, Silence};

/// Similar songs follow one that was chosen from these pages, and not the rest of the page.
const ALONE: &str = "search:";

/// The category of all music, whose page begins with what is new.
const MUSIC: &str = "spotify:page:0JQ5DAqbMKFSi39LMRT0Cy";

pub struct Music {
    runtime: Runtime,
    inner: Arc<Inner>,
}

struct Inner {
    engine: Arc<Engine>,
    player: Arc<Player>,
    host: Host,
    phone: Option<Arc<Phone>>,
    events: mpsc::UnboundedSender<AudioEvent>,
    /// This device can sound.
    plays: bool,
    /// The language that lyrics are translated to.
    translation: String,
    /// The last lyrics that were read, and of what song.
    words: Mutex<Option<(String, lyrics::Words)>>,
    /// The videos of the last songs.
    films: PathBuf,
    /// What plays from each page that was read.
    pages: Mutex<HashMap<String, Vec<Track>>>,
    /// Why the last thing that was asked for was not done.
    failure: watch::Sender<String>,
    /// Nobody waits any more for whoever was signing in.
    unwanted: Notify,
    /// How much of the update is here.
    updated: watch::Sender<f32>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    release: Mutex<Option<update::Release>>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    async fn read(&self, address: &str) -> Result<Page> {
        let mut page = if self.is_youtube(address) { self.read_youtube(address).await? } else { self.read_page(address).await? };
        for row in page.parts.iter_mut().flat_map(|part| &mut part.rows).filter(|row| row.kind == What::Track) {
            row.favorite = self.is_favorite(&row.address);
        }
        if !page.tracks.is_empty() {
            lock(&self.pages).insert(address.to_owned(), page.tracks.clone());
        }
        Ok(page)
    }

    fn is_favorite(&self, song: &str) -> bool {
        self.engine.is_favorite(song)
    }

    /// Whether a page is of YouTube: by what it is about or, when it is about nothing, by where music comes from.
    fn is_youtube(&self, address: &str) -> bool {
        address.contains(youtube::SCHEME) || (self.engine.on_youtube() && !address.contains("spotify:"))
    }

    /// The same pages as [`Inner::read_page`], without an account: the library is the one of this device.
    async fn read_youtube(&self, address: &str) -> Result<Page> {
        let engine = &self.engine;
        let (kind, rest) = address.split_once(':').unwrap_or((address, ""));
        match kind {
            "home" => {
                let mut home = engine.youtube_home().await?;
                let items: Vec<_> = engine.history().into_iter().take(20).map(Into::into).collect();
                if !items.is_empty() {
                    let heard = Section { title: "Recently Played".into(), subtitle: None, look: Default::default(), items };
                    home.sections.insert(0, heard);
                }
                Ok(Page::home(home))
            }
            "new" => engine.youtube_new().await.map(Page::home),
            "browse" => engine.youtube_browse().await.map(Page::categories),
            "radio" if rest.is_empty() => {
                let now = self.player.state().borrow().track.clone().filter(|track| youtube::owns(&track.uri));
                Ok(Page::radio(now, &engine.history(), &engine.youtube_new().await?))
            }
            "radio" => engine.youtube_radio(rest).await.map(Page::from),
            "library" => Ok(Page::library(engine.device_library(), only(rest))),
            "liked" => Ok(Page::songs(engine.device(|device| device.liked.clone()))),
            "recent" => Ok(Page::songs(engine.history())),
            "suggested" => {
                let own = self.open(rest).await?.tracks;
                let heard = if own.is_empty() { engine.history() } else { own.clone() };
                engine.like_these(own, heard).await.map(Page::songs)
            }
            "search" => engine.youtube_search(rest).await.map(Page::found_in_youtube),
            "find" => {
                let liked = engine.device(|device| device.liked.clone());
                Ok(Page::found_in_library(rest, engine.device_library(), liked))
            }
            "canvas" => {
                let Some(video) = engine.youtube_video(&self.song(rest).await?).await? else { return Ok(Page::default()) };
                let file = film(&self.films, &video, engine.youtube_clip(&video)).await?.to_string_lossy().into_owned();
                // The one of the middle of the video, small and with the same bars.
                let still = format!("https://i.ytimg.com/vi/{video}/mq2.jpg");
                Ok(Page { detail: file, cover: Some(still), ..Page::default() })
            }
            "youtube" => {
                let page = self.open(address).await?;
                Ok(Page { saved: engine.is_kept(address), ..page })
            }
            // Of any song, or of none.
            _ => self.read_page(address).await,
        }
    }

    /// The liked songs, as they were read last.
    async fn liked(&self) -> Result<Vec<Track>> {
        let known = lock(&self.pages).get("liked").cloned();
        match known {
            Some(tracks) => Ok(tracks),
            None => Ok(self.read("liked").await?.tracks),
        }
    }

    async fn read_page(&self, address: &str) -> Result<Page> {
        let engine = &self.engine;
        let (kind, rest) = address.split_once(':').unwrap_or((address, ""));
        match kind {
            "home" => engine.home("").await.map(Page::home),
            "new" => engine.category(MUSIC).await.map(Page::home),
            "browse" => engine.browse().await.map(Page::categories),
            "radio" if rest.is_empty() => {
                let home = engine.home("").await?;
                let now = self.player.state().borrow().track.clone();
                Ok(Page::radio(now, &engine.history(), &home))
            }
            "radio" => engine.radio(rest).await.map(Self::playlist),
            "library" => {
                self.signed_in()?;
                Ok(Page::library(engine.library().await?, only(rest)))
            }
            "liked" => {
                self.signed_in()?;
                engine.liked().await.map(Page::songs)
            }
            "recent" => {
                self.signed_in()?;
                engine.sync_history().await.map(Page::songs)
            }
            "suggested" => engine.suggestions(rest).await.map(Page::songs),
            "search" => engine.search(rest, None).await.map(Page::found),
            "find" => {
                self.signed_in()?;
                // The songs are read as another page, which boxes the call within itself.
                let (entries, songs) = tokio::join!(engine.library(), Box::pin(self.liked()));
                Ok(Page::found_in_library(rest, entries?, songs?))
            }
            "queue" => Ok(Page { tracks: Vec::new(), ..Page::songs(self.player.state().borrow().upcoming.clone()) }),
            "devices" => Ok(self.devices()),
            "account" => {
                self.signed_in()?;
                let profile = engine.profile().await?;
                Ok(Page { title: profile.name, cover: profile.avatar_url, ..Page::default() })
            }
            "lyrics" | "translated" => {
                let language = &self.translation;
                let known = lock(&self.words).clone().filter(|(song, _)| song == rest);
                let mut words = match known {
                    Some((_, words)) => words,
                    None => {
                        let words = lyrics::find(engine, &self.song(rest).await?, language).await;
                        words.ok_or_else(|| Error::Data("no lyrics".into()))?
                    }
                };
                if kind == "translated" && words.translatable(language) {
                    lyrics::ask_translation(engine, &mut words, language).await?;
                }
                *lock(&self.words) = Some((rest.to_owned(), words.clone()));
                Ok(Page::lyrics(words, language))
            }
            "canvas" => {
                let tracks = engine.tracks(&[rest.to_owned()]).await?;
                let track = tracks.first().ok_or_else(|| Error::Data("no such song".into()))?;
                // Some are only a picture.
                let url = engine.canvas(track).await?.filter(|url| url.ends_with(".mp4"));
                let file = match url {
                    Some(url) => film(&self.films, &track.id, engine.video(&url)).await?.to_string_lossy().into_owned(),
                    None => String::new(),
                };
                Ok(Page { detail: file, ..Page::default() })
            }
            _ => {
                let (page, saved) = tokio::join!(self.open(address), self.saved(address));
                Ok(Page { saved, ..page? })
            }
        }
    }

    /// No, where it cannot be known: then it can still be saved.
    async fn saved(&self, address: &str) -> bool {
        if !self.engine.signed_in() || address.contains(":page:") {
            return false;
        }
        let saved = self.engine.in_library(&[address.to_owned()]).await;
        saved.is_ok_and(|saved| saved.first().copied().unwrap_or(false))
    }

    async fn open(&self, address: &str) -> Result<Page> {
        let engine = &self.engine;
        if device::is_own(address) {
            let own = engine.own(address)?;
            let cover = own.tracks.first().and_then(|track| track.cover_url.clone());
            let detail = counted(own.tracks.len());
            Ok(Page { title: own.name, detail, description: own.description, cover, ..Page::songs(own.tracks) })
        } else if youtube::owns(address) {
            engine.youtube_sheet(address).await.map(Page::from)
        } else if address.contains(":page:") {
            engine.category(address).await.map(Page::home)
        } else if address.contains(":album:") {
            let album = engine.album(address).await?;
            Ok(Page {
                title: album.name,
                subtitle: album.artist,
                detail: album.year.map(|year| year.to_string()).unwrap_or_default(),
                cover: album.cover_url,
                ..Page::songs(album.tracks)
            })
        } else if address.contains(":artist:") {
            let artist = engine.artist(address).await?;
            let parts = vec![
                Part::songs("Top Songs", &artist.top_tracks),
                Part::shelf("Albums", artist.releases),
                Part::shelf("Appears On", artist.appears_on),
                Part::shelf("Similar Artists", artist.related),
            ];
            let listeners = artist.monthly_listeners.map(|count| format!("{} monthly listeners", grouped(count)));
            Ok(Page {
                title: artist.name,
                detail: listeners.unwrap_or_default(),
                cover: artist.avatar_url.or(artist.header_url),
                tracks: artist.top_tracks,
                ..Page::of(parts)
            })
        } else if address.contains(":show:") {
            let show = engine.show(address).await?;
            let (episodes, _) = engine.episodes(&show, 0).await?;
            Ok(Page { title: show.name, subtitle: show.publisher, cover: show.cover_url, ..Page::songs(episodes) })
        } else {
            engine.playlist(address).await.map(Self::playlist)
        }
    }

    fn playlist(list: stopify_engine::models::Playlist) -> Page {
        Page {
            title: list.name,
            subtitle: list.owner,
            detail: counted(list.tracks.len()),
            description: list.description.unwrap_or_default(),
            cover: list.cover_url,
            ..Page::songs(list.tracks)
        }
    }

    /// This one first.
    fn devices(&self) -> Page {
        let cluster = self.engine.cluster().borrow().clone();
        let device = |id: String, name: String, kind: String, active| Row {
            enabled: active,
            ..Row::new(id, name, kind, None, What::Device)
        };
        let own = self.plays.then(|| {
            device(self.engine.device_id(), "This Device".into(), "computer".into(), cluster.elsewhere().is_none())
        });
        let others = cluster.devices.into_iter().filter(|device| !device.own);
        let others = others.map(|other| device(other.id, other.name, other.kind, other.active));
        let rows = own.into_iter().chain(others).collect();
        Page::of(vec![Part { title: String::new(), shape: Shape::Songs, rows }])
    }

    fn signed_in(&self) -> Result<()> {
        if self.engine.signed_in() { Ok(()) } else { Err(Error::Auth("Sign in to see your library".into())) }
    }

    async fn play(&self, address: &str, song: Option<String>, shuffled: bool) -> Result<()> {
        if !self.engine.signed_in() && !self.is_youtube(song.as_deref().unwrap_or(address)) {
            return Err(Error::Auth("Sign in to play".into()));
        }
        let elsewhere = self.engine.cluster().borrow().elsewhere().map(|device| device.id.clone());
        if let Some(device) = elsewhere {
            // Only what Spotify has a name for can be a context there.
            let context = Some(address).filter(|address| address.starts_with("spotify:")).map(str::to_owned);
            let Some(context) = context.or_else(|| song.clone()) else { return Ok(()) };
            self.engine.command(&device, &Command::Shuffle(shuffled)).await?;
            let track = song.filter(|song| *song != context);
            return self.engine.command(&device, &Command::Play { context, track, position_ms: 0 }).await;
        }
        if !self.plays {
            return Err(Error::Data("Install Chromium or Chrome to play here, or choose another device".into()));
        }
        if address.contains(":track:") || address.contains(":episode:") {
            self.player.play_track(self.song(address).await?);
            return Ok(());
        }
        let known = lock(&self.pages).get(address).cloned();
        let tracks = match known {
            Some(tracks) => tracks,
            None => self.read(address).await?.tracks,
        };
        let at = song.and_then(|song| tracks.iter().position(|track| track.uri == song));
        match at {
            Some(at) if address.starts_with(ALONE) => self.player.play_track(tracks[at].clone()),
            _ if tracks.is_empty() => return Err(Error::Data("There is nothing to play here".into())),
            _ => self.player.play_list(tracks, if shuffled { None } else { Some(at.unwrap_or(0)) }),
        }
        Ok(())
    }

    async fn song(&self, address: &str) -> Result<Track> {
        // Some pages of YouTube do not say how long a song is, nor of what album.
        let whole = |track: &&Track| track.uri == address && track.duration_ms > 0;
        let known = lock(&self.pages).values().flatten().find(whole).cloned();
        let known = known.or_else(|| self.player.state().borrow().track.clone().filter(|track| whole(&track)));
        if let Some(track) = known {
            return Ok(track);
        }
        let tracks = self.engine.tracks(&[address.to_owned()]).await?;
        tracks.into_iter().next().ok_or_else(|| Error::Data("no such song".into()))
    }

    /// What to add to a playlist: a song, or all of what an address has.
    async fn songs_of(&self, address: &str) -> Result<Vec<Track>> {
        if address.contains(":track:") || address.contains(":episode:") {
            return Ok(vec![self.song(address).await?]);
        }
        let tracks = self.read(address).await?.tracks;
        if tracks.is_empty() { Err(Error::Data("There is nothing to add".into())) } else { Ok(tracks) }
    }

    /// Whoever signed in, by name.
    async fn sign_in(&self, cookies: &str) -> Result<String> {
        if cookies.is_empty() {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            tokio::select! {
                result = chromium::sign_in(&self.engine) => result?,
                () = self.unwanted.notified() => return Err(Error::Auth("nobody signed in".into())),
            }
        } else {
            self.engine.sign_in(cookies).await?;
        }
        self.failed(Ok(()));
        self.engine.connect_in_background();
        lock(&self.pages).clear();
        self.publish();
        Ok(self.engine.profile().await.map(|profile| profile.name).unwrap_or_default())
    }

    /// Gives what the action made, if it made something.
    async fn perform(&self, action: u32, number: f64, text: String) -> Result<String> {
        let parts = |count| {
            let parts: Vec<_> = text.splitn(count, '\n').collect();
            if parts.len() == count { Ok(parts) } else { Err(Error::Data("no such playlist".into())) }
        };
        let player = &self.player;
        let on = number != 0.0;
        match action {
            0 => player.toggle(),
            1 => player.next(),
            2 => player.previous(),
            // A cast from a float stops at the ends of the integer.
            3 => player.seek(number as u64),
            4 => player.set_volume(number as f32),
            5 => player.set_shuffle(on),
            6 => player.set_repeat(on),
            7 => {
                let track = self.song(&text).await?;
                self.engine.set_favorite(&track, on).await?;
                self.publish();
            }
            8 => player.skip_to(number as usize),
            9 => player.play_next(self.song(&text).await?),
            10 => player.enqueue(self.song(&text).await?),
            11 => player.play_on(&text).await?,
            12 => return self.sign_in(&text).await,
            13 => {
                player.pause();
                let gone = self.engine.sign_out().await;
                self.failed(Ok(()));
                // They tell what was heard.
                let _ = std::fs::remove_dir_all(&self.films);
                lock(&self.pages).clear();
                self.publish();
                gone?;
            }
            14 if youtube::owns(&text) && on => {
                let page = self.open(&text).await?;
                self.engine.keep(Kept { uri: text, name: page.title, owner: page.subtitle, cover_url: page.cover, added_at: 0 })?;
            }
            14 if youtube::owns(&text) => self.engine.let_go(&text)?,
            14 => self.engine.save(&text, on).await?,
            15 => {
                let parts = parts(2)?;
                let songs = self.songs_of(parts[1]).await?;
                let count = songs.len();
                if device::is_own(parts[0]) {
                    self.engine.change_own(parts[0], |own| own.tracks.extend(songs))?;
                } else if songs.iter().any(|song| youtube::owns(&song.uri)) {
                    return Err(Error::Data("A playlist of Spotify only has songs of Spotify".into()));
                } else {
                    let songs: Vec<_> = songs.into_iter().map(|song| song.uri).collect();
                    self.engine.add_to_playlist(parts[0], &songs).await?;
                }
                lock(&self.pages).remove(parts[0]);
                return Ok(count.to_string());
            }
            16 => player.move_upcoming(number as usize, text.parse().unwrap_or(usize::MAX)),
            17 => player.remove_upcoming(number as usize),
            18 => {
                let count = player.state().borrow().upcoming.len();
                (0..count).for_each(|_| player.remove_upcoming(0));
            }
            19 => player.set_autoplay(on),
            20 => self.unwanted.notify_waiters(),
            21 => {
                let parts = parts(2)?;
                if self.engine.on_youtube() {
                    return self.engine.make_own(parts[0], parts[1]);
                }
                return self.engine.create_playlist(parts[0], parts[1], on).await;
            }
            22 => {
                let parts = parts(3)?;
                if device::is_own(parts[0]) {
                    self.engine.change_own(parts[0], |own| (own.name, own.description) = (parts[1].into(), parts[2].into()))?;
                } else {
                    self.engine.rename_playlist(parts[0], parts[1], parts[2]).await?;
                }
            }
            23 => {
                if youtube::owns(&text) { self.engine.let_go(&text)? } else { self.engine.delete_playlist(&text).await? }
                lock(&self.pages).remove(&text);
            }
            24 => {
                let parts = parts(2)?;
                if device::is_own(parts[0]) {
                    self.engine.change_own(parts[0], |own| own.tracks.retain(|track| track.uri != parts[1]))?;
                } else {
                    self.engine.remove_from_playlist(parts[0], parts[1]).await?;
                }
                lock(&self.pages).remove(parts[0]);
            }
            25 => return self.engine.invite(&text).await,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            26 => {
                let release = update::check(self.engine.http(), &text).await?;
                let answer = release.as_ref().map(|new| format!("{}\n{}\n{}", new.version, new.page, new.notes));
                *lock(&self.release) = release;
                return Ok(answer.unwrap_or_default());
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            27 => {
                let release = lock(&self.release).clone();
                let release = release.ok_or_else(|| Error::Data("There is no update".into()))?;
                self.updated.send_replace(0.0);
                let tell = |part| drop(self.updated.send_replace(part));
                let app = update::install(self.engine.http(), &release, tell).await?;
                return Ok(app.to_string_lossy().into_owned());
            }
            28 => {
                self.engine.set_youtube(on)?;
                self.engine.connect_in_background();
                // The same address is another page there.
                lock(&self.pages).clear();
                self.publish();
            }
            _ => {}
        }
        Ok(String::new())
    }

    /// Tells the interface what plays, here or on another device.
    fn publish(&self) {
        let state = self.player.state().borrow().clone();
        let cluster = self.engine.cluster().borrow().clone();
        let mut texts = Texts::default();
        let youtube = self.engine.on_youtube();
        let library = youtube || self.engine.signed_in();
        let failure = self.failure.borrow().clone();
        let error = playback_error(&failure, state.error.as_deref(), library);
        let mut queue = DefaultHasher::new();
        state.upcoming.iter().for_each(|track| track.uri.hash(&mut queue));
        let mut shown = State {
            address: texts.keep(""),
            title: texts.keep(""),
            artist: texts.keep(""),
            cover: texts.keep(""),
            error: texts.keep(error),
            device: texts.keep(""),
            position: state.position_ms,
            duration: state.duration_ms,
            queue: queue.finish(),
            album: texts.keep(""),
            album_address: texts.keep(""),
            artist_address: texts.keep(""),
            volume: state.volume,
            playing: state.playing,
            buffering: state.buffering,
            shuffle: state.shuffle,
            repeat: state.repeat,
            autoplay: state.autoplay,
            favorite: false,
            library,
            youtube,
            plays: self.plays,
            update: *self.updated.borrow(),
        };
        if let Some((device, now)) = cluster.elsewhere().zip(cluster.now.as_ref()) {
            shown.address = texts.keep(&now.uri);
            shown.title = texts.keep(&now.title);
            shown.artist = texts.keep(&now.artist);
            shown.cover = texts.keep(now.cover_url.as_deref().unwrap_or_default());
            shown.device = texts.keep(&device.name);
            (shown.position, shown.duration) = (now.position_ms(), now.duration_ms);
            (shown.volume, shown.playing, shown.buffering) = (device.volume, now.playing, false);
            shown.shuffle = now.shuffle;
            shown.repeat = now.repeat == stopify_engine::connect::Repeat::Track;
            shown.favorite = self.is_favorite(&now.uri);
        } else if let Some(track) = &state.track {
            shown.address = texts.keep(&track.uri);
            shown.title = texts.keep(&track.name);
            shown.artist = texts.keep(&track.artist);
            shown.cover = texts.keep(track.cover_url.as_deref().unwrap_or_default());
            shown.album = texts.keep(&track.album);
            shown.album_address = texts.keep(track.album_uri.as_deref().unwrap_or_default());
            shown.artist_address = texts.keep(track.artist_uri.as_deref().unwrap_or_default());
            shown.favorite = self.is_favorite(&track.uri);
        }
        (self.host.state)(self.host.context, &raw const shown);
    }

    /// Until the app closes: one change after the other, so the last one stays.
    async fn watch(self: Arc<Self>) {
        let (mut states, mut clusters, mut failures, mut updated) =
            (self.player.state(), self.engine.cluster(), self.failure.subscribe(), self.updated.subscribe());
        let mut ended = self.engine.login_ended();
        self.engine.connect_in_background();
        loop {
            self.publish();
            let changed = tokio::select! {
                changed = states.changed() => changed,
                changed = clusters.changed() => changed,
                changed = failures.changed() => changed,
                changed = updated.changed() => changed,
                changed = ended.changed() => {
                    if !*ended.borrow_and_update() {
                        // Spotify may have taken the login again by itself. What anybody sees is not the account's.
                        self.engine.connect_in_background();
                        lock(&self.pages).clear();
                    } else if !self.engine.on_youtube() {
                        self.failed(Err(Error::Auth(LOGIN_ENDED.into())));
                    }
                    changed
                }
            };
            if changed.is_err() {
                return;
            }
            states.mark_unchanged();
            clusters.mark_unchanged();
            failures.mark_unchanged();
            updated.mark_unchanged();
        }
    }

    fn failed(&self, result: Result<()>) {
        let failure = result.err().map(|error| error.to_string()).unwrap_or_default();
        self.failure.send_if_modified(|last| std::mem::replace(last, failure.clone()) != failure);
    }
}

/// A delayed Spotify notification must not cover YouTube or a newly signed-in account.
fn playback_error<'a>(failure: &'a str, playback: Option<&'a str>, library: bool) -> &'a str {
    [failure, playback.unwrap_or_default()].into_iter().find(|error| !error.is_empty() && !(library && *error == LOGIN_ENDED)).unwrap_or_default()
}

/// What a page of the library is narrowed to.
fn only(kind: &str) -> Option<Kind> {
    match kind {
        "albums" => Some(Kind::Album),
        "artists" => Some(Kind::Artist),
        "playlists" => Some(Kind::Playlist),
        "podcasts" => Some(Kind::Show),
        _ => None,
    }
}

fn counted(songs: usize) -> String {
    format!("{songs} {}", if songs == 1 { "song" } else { "songs" })
}

/// 1234567 as 1,234,567.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The file of a song's video, which is only downloaded once while it is among the last ones.
async fn film(folder: &Path, song: &str, video: impl Future<Output = Result<Vec<u8>>>) -> Result<PathBuf> {
    const MOST: usize = 20;
    let file = folder.join(format!("{song}.mp4"));
    if file.exists() {
        return Ok(file);
    }
    let bytes = video.await?;
    std::fs::create_dir_all(folder)?;
    let mut others: Vec<_> = std::fs::read_dir(folder)?
        .flatten()
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    others.sort();
    for (_, old) in others.iter().take((others.len() + 1).saturating_sub(MOST)) {
        std::fs::remove_file(old)?;
    }
    // Whole or not at all, if the app closes meanwhile.
    let part = folder.join(format!("{song}.part"));
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, &file)?;
    Ok(file)
}

fn open(configuration: &Configuration) -> Result<Music> {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    // SAFETY: the header asks for texts that end in a zero.
    let [data_dir, device_name, language, time_zone, translation] = unsafe {
        [
            text(configuration.data_directory),
            text(configuration.device_name),
            text(configuration.language),
            text(configuration.time_zone),
            text(configuration.translation),
        ]
    };
    let context = configuration.context;
    let phone = configuration.load.zip(configuration.order).map(|(load, order)| Phone::new(context, load, order));
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let plays = phone.is_some() || chromium::available();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let plays = phone.is_some();
    let data_dir = PathBuf::from(data_dir);
    let films = data_dir.join("canvas");
    let engine = Engine::new(Config { data_dir, device_name, language, time_zone, plays })?;
    let (events, mut heard) = mpsc::unbounded_channel();
    let inside = runtime.enter();
    let player = if let Some(phone) = &phone {
        Player::new(engine.clone(), phone.clone())
    } else if plays {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let output;
            (output, heard) = runtime.block_on(Chromium::new(&engine))?;
            Player::new(engine.clone(), output)
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        unreachable!("a phone plays through its own player")
    } else {
        Player::new(engine.clone(), Silence)
    };
    let listener = player.clone();
    tokio::spawn(async move {
        while let Some(event) = heard.recv().await {
            listener.on_audio(event);
        }
    });
    let host = Host {
        context,
        page: configuration.page,
        picture: configuration.picture,
        done: configuration.done,
        state: configuration.state,
    };
    let inner = Arc::new(Inner {
        engine,
        player,
        host,
        phone,
        events,
        plays,
        translation,
        words: Mutex::default(),
        films,
        pages: Mutex::default(),
        failure: watch::Sender::default(),
        unwanted: Notify::new(),
        updated: watch::Sender::default(),
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        release: Mutex::default(),
    });
    tokio::spawn(inner.clone().watch());
    drop(inside);
    Ok(Music { runtime, inner })
}

/// # Safety
///
/// `configuration` is one of the header, whose callbacks can be called until [`musicClose`] returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicOpen(
    configuration: *const Configuration,
    failed: extern "C" fn(*mut c_void, *const c_char),
) -> *mut Music {
    let configuration = unsafe { &*configuration };
    match open(configuration) {
        Ok(music) => Box::into_raw(Box::new(music)),
        Err(error) => {
            let mut texts = Texts::default();
            failed(configuration.context, texts.keep(&error.to_string()));
            std::ptr::null_mut()
        }
    }
}

/// # Safety
///
/// `music` came from [`musicOpen`] and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicClose(music: *mut Music) {
    let Music { runtime, inner } = *unsafe { Box::from_raw(music) };
    inner.player.pause();
    drop(inner);
    // Dropped, it waits for the callbacks that run, and cancels everything else.
    drop(runtime);
}

/// # Safety
///
/// `music` came from [`musicOpen`], and the text ends in a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicPage(music: *const Music, request: u64, address: *const c_char) {
    let (music, address) = unsafe { (&*music, text(address)) };
    let inner = music.inner.clone();
    music.runtime.spawn(async move {
        match inner.read(&address).await {
            Ok(page) => inner.host.show(request, &page, ""),
            Err(error) => inner.host.show(request, &Page::default(), &error.to_string()),
        }
    });
}

/// # Safety
///
/// `music` came from [`musicOpen`], and the text ends in a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicPicture(music: *const Music, request: u64, url: *const c_char) {
    let (music, url) = unsafe { (&*music, text(url)) };
    let inner = music.inner.clone();
    music.runtime.spawn(async move {
        let bytes = inner.engine.picture(&url).await.unwrap_or_default();
        (inner.host.picture)(inner.host.context, request, bytes.as_ptr(), bytes.len());
    });
}

/// # Safety
///
/// `music` came from [`musicOpen`], and the texts end in a zero. `song` can be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicPlay(music: *const Music, address: *const c_char, song: *const c_char, shuffled: bool) {
    let (music, address, song) = unsafe { (&*music, text(address), text(song)) };
    let inner = music.inner.clone();
    music.runtime.spawn(async move {
        let result = inner.play(&address, Some(song).filter(|song| !song.is_empty()), shuffled).await;
        inner.failed(result);
    });
}

/// # Safety
///
/// `music` came from [`musicOpen`], and the text is null or ends in a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicPerform(
    music: *const Music,
    request: u64,
    action: u32,
    number: f64,
    words: *const c_char,
) {
    let (music, words) = unsafe { (&*music, text(words)) };
    let inner = music.inner.clone();
    music.runtime.spawn(async move {
        let result = inner.perform(action, number, words).await;
        if request == 0 {
            inner.failed(result.map(drop));
        } else {
            inner.host.finish(request, result.map_err(|error| error.to_string()));
        }
    });
}

/// # Safety
///
/// `music` came from [`musicOpen`], and the text is null or ends in a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicHeard(music: *const Music, song: i64, what: i32, number: i64, words: *const c_char) {
    let (music, words) = unsafe { (&*music, text(words)) };
    let event = music.inner.phone.as_ref().and_then(|phone| phone.heard(song, what, number, words));
    if let Some(event) = event {
        // Nobody listens once the app is closing.
        let _ = music.inner.events.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_spotify_login_error_does_not_hide_playback_errors_or_follow_a_change_of_source() {
        assert_eq!(playback_error(LOGIN_ENDED, None, false), LOGIN_ENDED);
        assert_eq!(playback_error(LOGIN_ENDED, None, true), "");
        assert_eq!(playback_error("", Some(LOGIN_ENDED), true), "");
        assert_eq!(playback_error(LOGIN_ENDED, Some("track unavailable"), true), "track unavailable");
    }

    #[test]
    fn only_the_last_videos_stay_and_none_is_downloaded_twice() {
        let folder = std::env::temp_dir().join(format!("surco-films-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            for song in 0..21 {
                let file = film(&folder, &song.to_string(), async { Ok(vec![1]) }).await.unwrap();
                let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(song);
                std::fs::File::options().write(true).open(file).unwrap().set_modified(time).unwrap();
            }
            let failed = || async { Err(Error::Data("downloaded".into())) };
            assert!(film(&folder, "0", failed()).await.is_err());
            assert!(film(&folder, "1", failed()).await.is_ok());
        });
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 20);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_number_goes_in_groups_of_three() {
        assert_eq!([7, 1234, 1_234_567].map(grouped), ["7", "1,234", "1,234,567"]);
    }
}
