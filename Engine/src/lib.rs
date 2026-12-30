//! Surco's engine behind `include/MusicEngine.h`, for the app's C++.
//!
//! Deezer and Spotify are the engine's business: this only turns its answers into pages and its player into calls.

mod ffi;
mod lyrics;
mod page;
mod picture;
mod sound;
#[cfg(not(target_os = "ios"))]
mod update;

use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use surco_core::chromium::{self, Chromium};
use surco_core::deck::Deck;
use surco_core::local;
use surco_core::local_audio::{HybridOutput, LocalOutput};
use surco_core::models::{Kind, LibraryEntry, Section, Track};
use surco_core::player::Player;
use surco_core::{Config, Engine, Error, Quality, Result, Service};
use tokio::runtime::Runtime;
use tokio::sync::{Notify, watch};

use ffi::{Configuration, Host, State, Texts, text};
use page::{Page, Part};
use sound::{Heard, Phone};

/// Similar songs follow one that was chosen from these pages, and not the rest of the page.
const ALONE: &str = "search:";

pub struct Music {
    runtime: Runtime,
    inner: Arc<Inner>,
}

struct Inner {
    engine: Arc<Engine>,
    player: Arc<Player>,
    host: Host,
    /// What the web view of a phone says.
    heard: Arc<Mutex<Heard>>,
    /// The language that lyrics are translated to.
    translation: String,
    /// The last lyrics that were read, and of what song.
    words: Mutex<Option<(String, lyrics::Words)>>,
    data: PathBuf,
    /// The videos of the last songs.
    films: PathBuf,
    /// What plays from each page that was read.
    pages: Mutex<HashMap<String, Vec<Track>>>,
    /// Why the last thing that was asked for was not done.
    failure: watch::Sender<String>,
    /// Nobody waits any more for whoever was signing in.
    unwanted: Notify,
    /// How many times the songs on the disk were others.
    downloads: AtomicU64,
    /// How much of the update is here.
    updated: watch::Sender<f32>,
    #[cfg(not(target_os = "ios"))]
    release: Mutex<Option<update::Release>>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    async fn read(&self, address: &str) -> Result<Page> {
        let mut page = self.read_page(address).await?;
        for row in page.parts.iter_mut().flat_map(|part| &mut part.rows).filter(|row| row.kind == page::What::Track) {
            row.favorite = self.engine.is_favorite(&row.address);
            if local::owns(&row.address) {
                row.external_file = self.engine.external_file(&row.address);
            } else if row.enabled
                && let Some(file) = self.engine.matching_file(&row.name, &row.subtitle, &row.detail, row.milliseconds)
            {
                row.offline = true;
                row.external_file = self.engine.external_file(&file.uri);
                row.cover = file.cover_url.or_else(|| row.cover.take());
                // A shelf has no play queue of its own. Remember the matching cards as singles.
                if page.tracks.is_empty() && let Some(track) = row.catalog_song() {
                    lock(&self.pages).insert(track.uri.clone(), vec![track]);
                }
            }
        }
        if !page.tracks.is_empty() || address == "liked" {
            lock(&self.pages).insert(address.to_owned(), page.tracks.clone());
        }
        Ok(page)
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
            "home" => {
                let mut sections = match engine.page("home").await {
                    Ok(sections) => sections,
                    Err(error) => {
                        let history = engine.history();
                        let albums = engine.local_albums();
                        let tracks = engine.local_tracks();
                        if history.is_empty() && albums.is_empty() && tracks.is_empty() {
                            return Err(error);
                        }
                        let mut offline = Vec::new();
                        if !albums.is_empty() {
                            offline.push(Section { title: "Local Music".into(), items: albums });
                        } else if !tracks.is_empty() {
                            offline.push(Section { title: "Local Music".into(), items: tracks.into_iter().map(Into::into).collect() });
                        }
                        offline
                    }
                };
                // What was played here goes first.
                let items = engine.history().into_iter().take(20).map(Into::into).collect();
                sections.insert(0, Section { title: "Recently Played".into(), items });
                Ok(Page::shelves(sections))
            }
            "local" => match rest {
                "" => Ok(Page::local(engine.local_playlists(), engine.local_albums(), engine.local_artists(), engine.local_tracks())),
                "playlists" => Ok(Page::covers(engine.local_playlists())),
                "albums" => Ok(Page::covers(engine.local_albums())),
                "artists" => Ok(Page::covers(engine.local_artists())),
                "songs" => Ok(Page::songs(engine.local_tracks())),
                _ => Ok(Page {
                    saved: rest.starts_with("playlist:") && !engine.external_file(address),
                    ..Page::from(engine.local_sheet(address)?)
                }),
            },
            "downloads" => {
                let engine = engine.clone();
                tokio::task::spawn_blocking(move || Page::downloads(&engine.waiting(), engine.downloaded()))
                    .await.map_err(|error| Error::Data(error.to_string()))
            }
            "new" => engine.page("new").await.map(Page::shelves),
            "news" => engine.new_albums().await.map(Page::covers),
            "browse" => engine.browse().await.map(Page::categories),
            "artists" if rest.is_empty() => {
                let (artists, genres) = tokio::join!(engine.artists(rest), engine.genres());
                // They can be chosen without them.
                Ok(Page::artists(artists?, genres.unwrap_or_default()))
            }
            "artists" => engine.artists(rest).await.map(|artists| Page::artists(artists, Vec::new())),
            "similar" => {
                let shown: Vec<_> = rest.split(',').collect();
                engine.similar(&shown).await.map(|artists| Page::artists(artists, Vec::new()))
            }
            "radio" if rest.is_empty() => {
                let home = engine.page("home").await?;
                let now = self.player.state().borrow().track.clone();
                let mut page = Page::radio(now, &engine.history(), &home);
                // Its own radios, by mood, which only play for whoever signed in.
                let flows = home.into_iter().filter(|section| section.items.iter().all(|item| item.uri.starts_with("deezer:flow:")));
                page.parts.splice(..0, flows.filter(|_| engine.signed_in()).map(Part::from));
                Ok(page)
            }
            "radio" => engine.radio(rest).await.map(Page::from),
            "library" => Ok(Page::library(engine.library().await?, only(rest))),
            "liked" => {
                let mut tracks = engine.local_liked();
                if engine.signed_in() {
                    match engine.liked().await {
                        Ok(remote) => tracks.extend(remote),
                        Err(error) if tracks.is_empty() => return Err(error),
                        Err(_) => {}
                    }
                }
                Ok(Page::songs(tracks))
            }
            "recent" => match engine.recent().await {
                Ok(tracks) => Ok(Page::songs(tracks)),
                Err(error) => {
                    let history = engine.history();
                    if history.is_empty() { Err(error) } else { Ok(Page::songs(history)) }
                }
            },
            "suggested" => {
                let own = engine.sheet(rest).await?.tracks;
                let heard = if own.is_empty() { engine.history() } else { own.clone() };
                engine.like_these(own, &heard).await.map(Page::songs)
            }
            "search" => engine.search(rest).await.map(|found| Page::found(rest, found)),
            "find" => {
                let (local_items, mut songs) = engine.local_search(rest);
                let mut entries: Vec<LibraryEntry> = local_items
                    .into_iter()
                    .map(|item| LibraryEntry { item, editable: false, added_at: 0 })
                    .collect();
                if engine.signed_in() {
                    // The songs are read as another page, which boxes the call within itself.
                    let (remote_entries, remote_songs) = tokio::join!(engine.library(), Box::pin(self.liked()));
                    if let Ok(remote) = remote_entries {
                        entries.extend(remote);
                    }
                    if let Ok(remote) = remote_songs {
                        songs.extend(remote.into_iter().filter(|track| !local::owns(&track.uri)));
                    }
                }
                Ok(Page::found_in_library(rest, entries, songs))
            }
            "queue" => Ok(Page { tracks: Vec::new(), ..Page::songs(self.player.state().borrow().upcoming.clone()) }),
            "account" => {
                let profile = engine.profile().await?;
                Ok(Page { title: profile.name, cover: profile.avatar_url, ..Page::default() })
            }
            "accounts" => Ok(Page::accounts(engine.accounts())),
            "lyrics" | "translated" => {
                let language = &self.translation;
                let known = lock(&self.words).clone().filter(|(song, _)| song == rest);
                let mut words = match known {
                    Some((_, words)) => words,
                    None => {
                        let words = lyrics::find(engine, &self.song(rest).await?).await;
                        words.ok_or_else(|| Error::Data("no lyrics".into()))?
                    }
                };
                if kind == "translated" && words.translatable(language) {
                    lyrics::ask_translation(engine, &mut words, language).await?;
                }
                *lock(&self.words) = Some((rest.to_owned(), words.clone()));
                Ok(Page::lyrics(words, language))
            }
            // A phone held upright asks for "motion": Apple Music has a tall cover in motion for it.
            "canvas" | "motion" => {
                let mut none = Ok(Page::default());
                for song in self.filmed(rest).await? {
                    match self.film_of(&song, kind == "motion").await {
                        Ok(None) => {}
                        Ok(Some(page)) => return Ok(page),
                        // The next one can still have it.
                        Err(error) => none = Err(error),
                    }
                }
                none
            }
            _ => {
                let (sheet, saved) = tokio::join!(engine.sheet(address), self.saved(address));
                Ok(Page { saved, ..sheet?.into() })
            }
        }
    }

    /// No, where it cannot be known: then it can still be saved.
    async fn saved(&self, address: &str) -> bool {
        // Nobody says it for one: what was saved is in the library.
        self.engine.signed_in()
            && self.engine.library().await.is_ok_and(|entries| entries.iter().any(|entry| entry.item.uri == address))
    }

    async fn play(&self, address: &str, song: Option<String>, shuffled: bool) -> Result<()> {
        if address.contains(":track:") {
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

    fn known_song(&self, address: &str) -> Option<Track> {
        let known = lock(&self.pages).values().flatten().find(|track| track.uri == address).cloned();
        known.or_else(|| self.player.state().borrow().track.clone().filter(|track| track.uri == address))
    }

    async fn song(&self, address: &str) -> Result<Track> {
        if let Some(track) = self.known_song(address) {
            return Ok(track);
        }
        let tracks = self.engine.tracks(&[address.to_owned()]).await?;
        tracks.into_iter().next().ok_or_else(|| Error::Data("no such song".into()))
    }

    async fn film_of(&self, song: &Track, upright: bool) -> Result<Option<Page>> {
        // Local playback never sends the listener's file tags to a video search.
        if local::owns(&song.uri) {
            return Ok(None);
        }
        let found = if upright { self.engine.motion(song).await? } else { self.engine.film(song).await? };
        let Some(video) = found else { return Ok(None) };
        let file = film(&self.films, &video, self.engine.clip(&video)).await?.to_string_lossy().into_owned();
        // The one of the middle of the video, small and with the same bars.
        let still = format!("https://i.ytimg.com/vi/{video}/mq2.jpg");
        // Apple's is the cover in motion.
        let still = if video.starts_with("apple-") { song.cover_url.clone() } else { Some(still) };
        Ok(Some(Page { detail: file, cover: still, ..Page::default() }))
    }

    /// Whose video goes behind an address: a song, or the first ones of an artist, which are the most heard.
    async fn filmed(&self, address: &str) -> Result<Vec<Track>> {
        /// Each one that has none is a search more.
        const MOST: usize = 3;
        if !address.contains(":artist:") {
            return Ok(vec![self.song(address).await?]);
        }
        let known = lock(&self.pages).get(address).cloned();
        let songs = match known {
            Some(songs) => songs,
            None => self.engine.sheet(address).await?.tracks,
        };
        // In the video of a song where they are a guest there is somebody else.
        Ok(songs.into_iter().filter(|song| song.artist_uri.as_deref() == Some(address)).take(MOST).collect())
    }

    /// What to add to a playlist: a song, or all of what an address has.
    async fn songs_of(&self, address: &str) -> Result<Vec<Track>> {
        if address.contains(":track:") {
            return Ok(vec![self.song(address).await?]);
        }
        let tracks = self.read(address).await?.tracks;
        if tracks.is_empty() { Err(Error::Data("There is nothing to add".into())) } else { Ok(tracks) }
    }

    /// Whoever signed in, by name.
    async fn sign_in(&self, login: &str) -> Result<String> {
        if login.is_empty() {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            tokio::select! {
                result = chromium::sign_in(&self.engine) => result?,
                () = self.unwanted.notified() => return Err(Error::Auth("nobody signed in".into())),
            }
        } else {
            self.engine.sign_in(login).await?;
        }
        self.failed(Ok(()));
        lock(&self.pages).clear();
        self.publish();
        let profile = self.engine.profile().await;
        Ok(profile.map(|profile| profile.name).unwrap_or_default())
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
                self.engine.set_favorite(&text, on).await?;
                lock(&self.pages).remove("liked");
                self.publish();
            }
            8 => player.skip_to(number as usize),
            9 => player.play_next(self.song(&text).await?),
            10 => player.enqueue(self.song(&text).await?),
            11 => return self.sign_in(&text).await,
            12 => {
                player.pause();
                let gone = self.engine.sign_out().await;
                self.failed(Ok(()));
                // They tell what was heard.
                let _ = std::fs::remove_dir_all(&self.films);
                lock(&self.pages).clear();
                self.publish();
                gone?;
            }
            13 => self.engine.save(&text, on).await?,
            14 => {
                let parts = parts(2)?;
                let songs: Vec<_> = self.songs_of(parts[1]).await?.into_iter().map(|song| song.uri).collect();
                self.engine.add_to_playlist(parts[0], &songs).await?;
                lock(&self.pages).remove(parts[0]);
                return Ok(songs.len().to_string());
            }
            15 => player.move_upcoming(number as usize, text.parse().unwrap_or(usize::MAX)),
            16 => player.remove_upcoming(number as usize),
            17 => {
                let count = player.state().borrow().upcoming.len();
                (0..count).for_each(|_| player.remove_upcoming(0));
            }
            18 => player.set_autoplay(on),
            19 => self.unwanted.notify_waiters(),
            20 => {
                let parts = parts(2)?;
                return self.engine.create_playlist(parts[0], parts[1], on).await;
            }
            21 => {
                let parts = parts(3)?;
                self.engine.rename_playlist(parts[0], parts[1], parts[2]).await?;
            }
            22 => {
                self.engine.delete_playlist(&text).await?;
                lock(&self.pages).remove(&text);
            }
            23 => {
                let parts = parts(2)?;
                self.engine.remove_from_playlist(parts[0], parts[1]).await?;
                lock(&self.pages).remove(parts[0]);
            }
            #[cfg(not(target_os = "ios"))]
            24 => {
                let release = update::check(self.engine.http(), &text).await?;
                let answer = release.as_ref().map(|new| format!("{}\n{}\n{}", new.version, new.page, new.notes));
                *lock(&self.release) = release;
                return Ok(answer.unwrap_or_default());
            }
            #[cfg(not(target_os = "ios"))]
            25 => {
                let release = lock(&self.release).clone();
                let release = release.ok_or_else(|| Error::Data("There is no update".into()))?;
                self.updated.send_replace(0.0);
                let tell = |part| { self.updated.send_replace(part); };
                let app = update::install(self.engine.http(), &release, &self.data, tell).await?;
                return Ok(app.to_string_lossy().into_owned());
            }
            26 => self.engine.choose(&text.lines().collect::<Vec<_>>()).await?,
            // What cannot be read is no picture either.
            27 => self.engine.set_avatar(&std::fs::read(&text).unwrap_or_default()).await?,
            28 => player.prepare(),
            29 => {
                let service = Service::ALL.into_iter().find(|service| service.name() == text);
                let service = service.ok_or_else(|| Error::Data("no such service".into()))?;
                if service != self.engine.service() {
                    player.empty();
                    self.failed(Ok(()));
                    self.engine.choose_service(service)?;
                    lock(&self.pages).clear();
                    self.publish();
                }
            }
            30 => {
                let paths: Vec<PathBuf> = text.lines().map(str::trim).filter(|line| !line.is_empty()).map(PathBuf::from).collect();
                let engine = self.engine.clone();
                let added = tokio::task::spawn_blocking(move || engine.import_local(&paths))
                    .await
                    .map_err(|error| Error::Data(error.to_string()))??;
                lock(&self.pages).retain(|address, _| !address.starts_with("local"));
                return Ok(added.to_string());
            }
            31 => {
                let engine = self.engine.clone();
                tokio::task::spawn_blocking(move || engine.remove_local(&text))
                    .await
                    .map_err(|error| Error::Data(error.to_string()))??;
                lock(&self.pages).retain(|address, _| !address.starts_with("local"));
                self.publish();
            }
            32 => {
                let engine = self.engine.clone();
                let count = tokio::task::spawn_blocking(move || engine.rescan_local())
                    .await
                    .map_err(|error| Error::Data(error.to_string()))??;
                lock(&self.pages).retain(|address, _| !address.starts_with("local"));
                return Ok(count.to_string());
            }
            33 if on => {
                let session = self.engine.moves();
                if !self.engine.service().download_address(&text) {
                    return Err(Error::Data("Invalid download address".into()));
                }
                let known = if text.contains(":track:") {
                    self.known_song(&text).map(|track| vec![track])
                } else {
                    lock(&self.pages).get(&text).cloned()
                };
                let songs = match known {
                    Some(tracks) => tracks,
                    None => self.songs_of(&text).await?,
                };
                if session.has_changed().unwrap_or(true) {
                    return Ok("0".into());
                }
                return Ok(self.engine.save_downloads(songs).await?.to_string());
            }
            33 => {
                let engine = self.engine.clone();
                let remove = move || engine.remove_download(&text);
                tokio::task::spawn_blocking(remove).await.map_err(|error| Error::Data(error.to_string()))??;
            }
            34 => {
                let quality = Quality::ALL.get(number as usize).ok_or_else(|| Error::Data("no such quality".into()))?;
                self.engine.set_quality(*quality)?;
                player.drop_preload();
            }
            35 => {
                // Only work from the page the listener saw. This action never loads a
                // catalog page or falls back to a stream to fill a missing entry.
                let (address, name) = text.split_once('\n').ok_or_else(|| Error::Data("Invalid local playlist entry".into()))?;
                let tracks = if address.contains(":track:") {
                    self.known_song(address).or_else(|| self.engine.local_track(address)).map(|song| vec![song])
                } else {
                    lock(&self.pages).get(address).cloned()
                }.ok_or_else(|| Error::Data("No matching local file was found.".into()))?;
                let engine = self.engine.clone();
                let (address, name) = (address.to_owned(), name.to_owned());
                let saved = tokio::task::spawn_blocking(move || engine.save_local_music(&address, &name, &tracks))
                    .await.map_err(|error| Error::Data(error.to_string()))??;
                lock(&self.pages).retain(|address, _| !address.starts_with("local"));
                return Ok(format!("{}\n{}\n{}", saved.uri, saved.available, saved.total));
            }
            36 => {
                let data = self.data.clone();
                return tokio::task::spawn_blocking(move || picture::prepare(&data, &text))
                    .await
                    .map_err(|error| Error::Data(error.to_string()))?;
            }
            37 => {
                let parts = parts(2)?;
                self.engine.set_playlist_picture(parts[0], &std::fs::read(parts[1]).unwrap_or_default()).await?;
                lock(&self.pages).remove(parts[0]);
            }
            38 => {
                let data = self.data.clone();
                let engine = self.engine.clone();
                tokio::task::spawn_blocking(move || save_widevine_device(&data, &engine, text.trim()))
                    .await
                    .map_err(|error| Error::Data(error.to_string()))??;
            }
            _ => {}
        }
        Ok(String::new())
    }

    /// Tells the interface what plays.
    fn publish(&self) {
        let state = self.player.state().borrow().clone();
        let avatar = self.engine.avatar();
        let mut texts = Texts::default();
        let failure = Some(self.failure.borrow().clone()).filter(|failure| !failure.is_empty());
        let mut queue = DefaultHasher::new();
        state.upcoming.iter().for_each(|track| track.uri.hash(&mut queue));
        let mut shown = State {
            address: texts.keep(""),
            title: texts.keep(""),
            artist: texts.keep(""),
            cover: texts.keep(""),
            error: texts.keep(&failure.or(state.error).unwrap_or_default()),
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
            library: self.engine.signed_in(),
            update: *self.updated.borrow(),
            avatar: texts.keep(if self.engine.signed_in() { &avatar } else { "" }),
            service: texts.keep(self.engine.service().name()),
            downloads: self.downloads.load(Ordering::Relaxed),
            can_download: self.engine.can_download(),
            format: texts.keep(state.format),
            quality: self.engine.quality() as u32,
        };
        if let Some(track) = &state.track {
            shown.address = texts.keep(&track.uri);
            shown.title = texts.keep(&track.name);
            shown.artist = texts.keep(&track.artist);
            shown.cover = texts.keep(track.cover_url.as_deref().unwrap_or_default());
            shown.album = texts.keep(&track.album);
            shown.album_address = texts.keep(track.album_uri.as_deref().unwrap_or_default());
            shown.artist_address = texts.keep(track.artist_uri.as_deref().unwrap_or_default());
            shown.favorite = self.engine.is_favorite(&track.uri);
        }
        (self.host.state)(self.host.context, &raw const shown);
    }

    /// Until the app closes: one change after the other, so the last one stays.
    async fn watch(self: Arc<Self>) {
        let (mut states, mut failures, mut updated, mut moves, mut known) =
            (self.player.state(), self.failure.subscribe(), self.updated.subscribe(), self.engine.moves(), self.engine.known());
        let mut downloading = self.engine.downloading();
        let mut progressed = self.engine.progressed();
        loop {
            self.publish();
            let changed = tokio::select! {
                changed = states.changed() => changed,
                changed = failures.changed() => changed,
                changed = updated.changed() => changed,
                changed = known.changed() => changed,
                changed = downloading.changed() => {
                    lock(&self.pages).remove("downloads");
                    self.downloads.fetch_add(1, Ordering::Relaxed);
                    changed
                }
                changed = progressed.changed() => changed,
                changed = moves.changed() => {
                    // What anybody sees is not the account's.
                    lock(&self.pages).clear();
                    changed
                }
            };
            if changed.is_err() {
                return;
            }
            states.mark_unchanged();
            failures.mark_unchanged();
            updated.mark_unchanged();
            known.mark_unchanged();
            progressed.mark_unchanged();
        }
    }

    fn failed(&self, result: Result<()>) {
        let failure = result.err().map(|error| error.to_string()).unwrap_or_default();
        self.failure.send_if_modified(|last| std::mem::replace(last, failure.clone()) != failure);
    }
}

/// What a page of the library is narrowed to.
fn only(kind: &str) -> Option<Kind> {
    match kind {
        "albums" => Some(Kind::Album),
        "artists" => Some(Kind::Artist),
        "playlists" => Some(Kind::Playlist),
        _ => None,
    }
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
    let [data_dir, language, translation] = unsafe {
        [
            text(configuration.data_directory),
            text(configuration.language),
            text(configuration.translation),
        ]
    };
    let context = configuration.context;
    let data_dir = PathBuf::from(data_dir);
    // It is this app by now, or it was not wanted.
    #[cfg(target_os = "android")]
    let _ = std::fs::remove_file(data_dir.join(update::PACKAGE));
    let data = data_dir.clone();
    let films = data_dir.join("canvas");
    let engine = Engine::new(Config { data_dir, language })?;
    let heard = Arc::<Mutex<Heard>>::default();
    let inside = runtime.enter();
    let (deck, deck_events) = match configuration.open.zip(configuration.run) {
        Some((open, run)) => Deck::new(Phone { context, open, run, heard: heard.clone() }, engine.clone()),
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        None => Deck::new(Chromium::new(&engine), engine.clone()),
        #[cfg(any(target_os = "android", target_os = "ios"))]
        None => return Err(Error::Data("a phone plays in a web view of its own".into())),
    };
    let (local_out, local_events) = LocalOutput::new(engine.clone());
    let (output, mut events) = HybridOutput::new(deck, deck_events, local_out, local_events);
    let player = Player::new(engine.clone(), output);
    let listener = player.clone();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            listener.on_audio(event);
        }
    });
    // Refresh watched local folders in the background without delaying startup.
    if engine.needs_local_scan() {
        let scanner = engine.clone();
        tokio::task::spawn_blocking(move || {
            let _ = scanner.rescan_local();
        });
    }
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
        heard,
        translation,
        words: Mutex::default(),
        data,
        films,
        pages: Mutex::default(),
        failure: watch::Sender::default(),
        unwanted: Notify::new(),
        // The first ones are read too.
        downloads: AtomicU64::new(1),
        updated: watch::Sender::default(),
        #[cfg(not(target_os = "ios"))]
        release: Mutex::default(),
    });
    tokio::spawn(inner.clone().watch());
    drop(inside);
    Ok(Music { runtime, inner })
}

/// # Safety
///
/// `vm` and `context` must be valid Android `JavaVM*` and global `Context` `jobject` pointers.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicAndroidContext(vm: *mut c_void, context: *mut c_void) {
    static INIT: std::sync::Once = std::sync::Once::new();
    if !vm.is_null() && !context.is_null() {
        INIT.call_once(|| unsafe { ndk_context::initialize_android_context(vm, context) });
    }
}

/// # Safety
///
/// `configuration` is one of the header, whose callbacks can be called until [`musicClose`] returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicOpen(
    configuration: *const Configuration,
    failed: extern "C" fn(*mut c_void, *const c_char),
) -> *mut Music {
    static LOGGED: std::sync::Once = std::sync::Once::new();
    LOGGED.call_once(|| {
        let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
            .format_target(false)
            .try_init();
    });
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
pub unsafe extern "C" fn musicSaid(music: *const Music, page: i64, words: *const c_char) {
    let (music, words) = unsafe { (&*music, (!words.is_null()).then(|| text(words))) };
    lock(&music.inner.heard).said(page, words);
}

/// How far a song on its way is, from 0 to 1. Negative when it is not downloading.
///
/// # Safety
///
/// `music` came from [`musicOpen`], and the text is null or ends in a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicDownloadProgress(music: *const Music, uri: *const c_char) -> f32 {
    let (music, uri) = unsafe { (&*music, text(uri)) };
    music.inner.engine.download_progress(&uri).unwrap_or(-1.0)
}

/// Writes the service's interactive web login URL into `url` if `url_size` > 0. Empty for services whose login is its own page.
///
/// # Safety
///
/// `music` came from [`musicOpen`]. If `url` is non-null and `url_size` > 0, writes a NUL-terminated URL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn musicLoginUrl(music: *const Music, url: *mut c_char, url_size: usize) {
    let music = unsafe { &*music };
    if url.is_null() || url_size == 0 {
        return;
    }
    let login = music.inner.engine.web_login_url();
    let bytes = login.as_bytes();
    let copy = bytes.len().min(url_size.saturating_sub(1));
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), url.cast(), copy);
        *url.add(copy) = 0;
    }
}

fn save_widevine_device(data: &Path, engine: &Engine, source: &str) -> Result<()> {
    let bytes = std::fs::read(source)
        .map_err(|error| Error::Data(format!("the Widevine device file could not be read: {error}")))?;
    let staged = data.join("device.wvd.part");
    let target = data.join("device.wvd");
    std::fs::write(&staged, &bytes)
        .map_err(|error| Error::Data(format!("the Widevine device file could not be saved: {error}")))?;
    if let Err(error) = engine.set_spotify_wvd(&staged.to_string_lossy()) {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    std::fs::rename(&staged, &target)
        .map_err(|error| Error::Data(format!("the Widevine device file could not be saved: {error}")))?;
    engine.set_spotify_wvd(&target.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSA_1024_DER_HEX: &str = "3082025b020100028181009ae21d279449601c959df65fa94f83f69baae412f8b5f3666e408b2ede15ee9776cdff09138cd3fbf797eb853e3a5c3c947cc66e49f32f3013efb94eeffade29be0c388eeacfeeb4ff21aded88cfdaaff8dd3617e17ed1981240b49275b90ac50cc3118567c3195134283dd43551358314a6e8b06ee6c907e35b9d44d5f612a902030100010281804ea2e2de8781419501b9b3af1a0d4f18d42c4da3fc36951fba7676b412f9dbab771c5b924624c834339f246b000f2d696c927544e5b2dc90726ed20cebf6d8f85a5b0c41192ad41b3981f9a5b1410e2e4fe912596fff54fb2d469e08a31aa894a2e83b7ff08a950bc5000529ee63559de360d29eec75f71bcd842dac0a624601024100c8b341935985d4a8aeaf391ed548c3ba1c9d418ed56d0664c4a4a3338fda46984270ac3d9fb354319a3f4ff528954f84f98ad8a5be053332bb1ccef326fc64c9024100c58f13d92a70d26f4de62139c672cc4e3eac1c7631e6b3979c905d0555a64c092054a789841f4c8f7f79d8aaf7853a1b264e6122a01a232307299fad9f6a8ee10240690725b1ee8f52925397eed46bd900544cd51e9198aecd41be8649c199ee283355d190d14ed9919dc3928e4d45479dad80c960469c022ca0c7ba73b25b1c89c1024013eaa3b69e07b7bf4edc27775aa15225853df6b497bd4957bc89f546c766b77da80bc0c42554be742d06cca817c20fa4930d0dcfded223beb14729f8e7fc6721024078e4edce4d9fb3eda23dbe232b6b23f326112e94ef9e008d87e920a42bdcf595824684540b67dd67be4abbcfab402ecc57bb8ac2847418b1b3191111e1113f53";

    fn fixture_wvd() -> Vec<u8> {
        let mut key_der = Vec::new();
        for chunk in RSA_1024_DER_HEX.as_bytes().chunks(2) {
            key_der.push(u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap());
        }
        let mut wvd = b"WVD\x02\x02\x03\x00".to_vec();
        wvd.extend_from_slice(&(key_der.len() as u16).to_be_bytes());
        wvd.extend_from_slice(&key_der);
        wvd.extend_from_slice(&3u16.to_be_bytes());
        wvd.extend_from_slice(b"cid");
        wvd
    }

    #[test]
    fn a_chosen_widevine_device_is_validated_kept_and_used() {
        let folder = std::env::temp_dir().join(format!("surco-wvd-action-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let engine = Engine::new(Config { data_dir: folder.clone(), language: "en".into() }).unwrap();

        let bad = folder.join("bad.bin");
        std::fs::write(&bad, b"not a wvd").unwrap();
        assert!(save_widevine_device(&folder, &engine, bad.to_str().unwrap()).is_err());
        assert!(engine.spotify_wvd().is_empty());

        let good = folder.join("picked.wvd");
        std::fs::write(&good, fixture_wvd()).unwrap();
        save_widevine_device(&folder, &engine, good.to_str().unwrap()).unwrap();
        assert_eq!(engine.spotify_wvd(), folder.join("device.wvd").to_string_lossy());
        assert!(engine.spotify_wvd().ends_with("device.wvd"));

        // A later bad choice does not wipe out the device already saved.
        assert!(save_widevine_device(&folder, &engine, bad.to_str().unwrap()).is_err());
        assert_eq!(engine.spotify_wvd(), folder.join("device.wvd").to_string_lossy());

        std::fs::remove_dir_all(&folder).unwrap();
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
}
