//! Which service the music is of, that the user chooses, and what both have in common.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use chrono::NaiveDate;
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{Category, Found, Item, Kind, LibraryEntry, Lyrics, Profile, Section, Sheet, Track};
use crate::parse::id;
use crate::{Engine, Error, Result, Shared, deck, local, now_ms, spotify};

const HISTORY: usize = 100;
/// For how many days an album is new.
const NEW: i64 = 14;
/// Of how many artists the new albums are looked for, and of how many at the same time.
// shortcut: those who follow more artists hear only of the last ones they added, raise it if the services take more requests.
const FOLLOWED: usize = 200;
const TOGETHER: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    #[default]
    Deezer,
    Spotify,
}

impl Service {
    pub const ALL: [Self; 2] = [Self::Deezer, Self::Spotify];

    pub fn name(self) -> &'static str {
        match self {
            Self::Deezer => "Deezer",
            Self::Spotify => "Spotify",
        }
    }

    /// Whose something is, by its address.
    fn of(address: &str) -> Self {
        if address.starts_with("spotify:") { Self::Spotify } else { Self::Deezer }
    }

    /// The folder of the browser where it plays.
    pub(crate) fn folder(self) -> &'static str {
        match self {
            Self::Deezer => "deezer",
            Self::Spotify => "spotify",
        }
    }
}

/// The most that is asked for, which goes down to what the account and the song have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// 128 kbit/s.
    Standard,
    /// Deezer's 320 kbit/s, or the 256 of Spotify's web player.
    #[default]
    High,
    /// FLAC where there is. Spotify's web player has nothing over the one before.
    Lossless,
}

impl Quality {
    pub const ALL: [Self; 3] = [Self::Standard, Self::High, Self::Lossless];

    /// As Deezer calls it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::High => "high",
            Self::Lossless => "lossless",
        }
    }
}

/// What the interface shows for the name that a service gives a format. Empty for one that is not known.
pub(crate) fn format_label(name: &str) -> &'static str {
    match name {
        "FLAC" => "FLAC",
        "MP3_320" => "MP3 320 kbps",
        "MP3_128" => "MP3 128 kbps",
        "AAC_256" => "AAC 256 kbps",
        "AAC_128" => "AAC 128 kbps",
        _ => "",
    }
}

/// What is kept of whoever signed in to one of them.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// Its cookies, which last for months: the value of Deezer's `arl`, or Spotify's with their names. Empty without an account.
    #[serde(alias = "arl")]
    pub login: String,
    pub profile: Option<Profile>,
    /// Track ids.
    pub favorites: BTreeSet<String>,
    /// Newest first.
    pub history: Vec<Track>,
    /// Links in Downloads to the user's own music. The files stay in the local library.
    pub offline: Vec<Track>,
}

impl Account {
    fn heard(&mut self, track: Track) {
        self.history.retain(|played| played.uri != track.uri);
        self.history.insert(0, track);
        self.history.truncate(HISTORY);
    }

    /// Likes a song or takes the like back.
    pub fn like(&mut self, uri: &str, on: bool) {
        if on { self.favorites.insert(id(uri).to_owned()) } else { self.favorites.remove(id(uri)) };
    }
}

/// Where the songs play: a page, with a script that goes in before its own code.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub service: Service,
    pub address: &'static str,
    pub script: &'static str,
    /// For the cookie of the login, where the page needs one. Spotify's gets what it needs with each song.
    pub login: String,
}

impl Shared {
    pub fn service(&self) -> Service {
        self.store.read(|saved| saved.service)
    }

    pub(crate) fn quality_of(&self, service: Service) -> Quality {
        self.store.read(|saved| match service {
            Service::Deezer => saved.deezer_quality,
            Service::Spotify => saved.spotify_quality,
        })
    }

    pub(crate) fn account<T>(&self, service: Service, pick: impl FnOnce(&Account) -> T) -> T {
        self.store.read(|saved| pick(saved.account(service)))
    }

    pub(crate) fn change<T>(&self, service: Service, change: impl FnOnce(&mut Account) -> T) -> Result<T> {
        Ok(self.store.update(|saved| change(saved.account_mut(service)))?)
    }

    /// Somebody else is in, or nobody.
    pub(crate) fn moved(&self) {
        self.downloads.send_modify(Vec::clear);
        self.moves.send_replace(());
    }

    /// Keeps who the user is, whose picture is shown at once.
    pub(crate) fn know(&self, service: Service, profile: Profile) -> Result<()> {
        if self.account(service, |account| account.profile.as_ref() != Some(&profile)) {
            self.change(service, |account| account.profile = Some(profile))?;
            self.known.send_replace(());
        }
        Ok(())
    }

    /// Keeps the login of `profile`. What somebody else had here goes.
    pub(crate) fn enter(&self, service: Service, login: String, profile: Profile) -> Result<()> {
        self.change(service, |account| {
            if account.profile.as_ref().is_none_or(|before| before.id != profile.id) {
                *account = Account::default();
            }
            account.login = login;
        })?;
        self.know(service, profile)?;
        self.moved();
        Ok(())
    }

    /// Forgets the account and everything of it, with the browser that signed in, which may know others of the user.
    pub(crate) fn leave(&self, service: Service) -> Result<()> {
        self.change(service, |account| *account = Account::default())?;
        self.moved();
        self.known.send_replace(());
        match std::fs::remove_dir_all(self.config.data_dir.join(crate::SIGN_IN)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

/// Whether something that came out this day still is news.
pub fn is_new(day: NaiveDate, today: NaiveDate) -> bool {
    (0..NEW).contains(&(today - day).num_days())
}

/// The new albums of the artists of a library, the last one first. `of` finds those of one, each with its day.
pub async fn news<F: Future<Output = Result<Vec<(NaiveDate, Item)>>>>(mut library: Vec<LibraryEntry>, of: impl Fn(String, NaiveDate) -> F) -> Vec<Item> {
    library.retain(|entry| entry.item.kind == Kind::Artist);
    library.sort_by_key(|entry| std::cmp::Reverse(entry.added_at));
    let today = chrono::DateTime::from_timestamp_millis(now_ms() as i64).unwrap_or_default().date_naive();
    // One that fails is only one that is not told.
    let found = stream::iter(library.into_iter().take(FOLLOWED).map(|artist| of(artist.item.uri, today))).buffer_unordered(TOGETHER);
    let mut albums: Vec<_> = found.filter_map(async |albums| albums.ok()).collect::<Vec<_>>().await.concat();
    albums.sort_by_key(|album| std::cmp::Reverse(album.0.clone()));
    let mut seen = HashSet::new();
    albums.into_iter().map(|(_, album)| album).filter(|album| seen.insert(album.uri.clone())).collect()
}

/// Asks the service that is chosen.
macro_rules! ask {
    ($($(#[$about:meta])* $name:ident($($given:ident: $kind:ty),*) -> $answer:ty;)*) => {
        impl Engine {
            $($(#[$about])*
            pub async fn $name(&self, $($given: $kind),*) -> Result<$answer> {
                match self.service() {
                    Service::Deezer => self.deezer.$name($($given),*).await,
                    Service::Spotify => self.spotify.$name($($given),*).await,
                }
            })*
        }
    };
}

ask! {
    /// Signs in with the cookies of the service's own site. Nothing changes when it refuses them.
    sign_in(login: &str) -> ();
    /// Forgets the account and everything of it. The browser that plays it closes.
    sign_out() -> ();
    /// Who is signed in. The last answer is kept for when there is no network.
    profile() -> Profile;
    /// One of its pages: `home` or `new`.
    page(name: &str) -> Vec<Section>;
    /// The moods and genres music can be looked for in.
    browse() -> Vec<Category>;
    /// The new albums of the artists of the library, the last one first.
    new_albums() -> Vec<Item>;
    search(words: &str) -> Found;
    /// The radio of a song, of an artist or of anything else.
    radio(seed: &str) -> Sheet;
    /// Playlists, albums and artists. The liked songs have a page of their own.
    library() -> Vec<LibraryEntry>;
    /// Every liked song, newest first.
    liked() -> Vec<Track>;
    /// What was played on any device, newest first.
    recent() -> Vec<Track>;
    /// Puts a song, an album, a playlist or an artist in the library, or takes it out.
    save(uri: &str, on: bool) -> ();
    /// Makes a playlist. Gives its address.
    create_playlist(name: &str, description: &str, public: bool) -> String;
    rename_playlist(playlist: &str, name: &str, description: &str) -> ();
    add_to_playlist(playlist: &str, tracks: &[String]) -> ();
    /// Takes a song out of a playlist, every time it is in it.
    remove_from_playlist(playlist: &str, track: &str) -> ();
    delete_playlist(playlist: &str) -> ();
}

/// What the files of the device have too, with either service.
impl Engine {
    /// Whatever an address opens, but a song.
    pub async fn sheet(&self, address: &str) -> Result<Sheet> {
        match self.service() {
            _ if local::owns(address) => self.local_sheet(address),
            Service::Deezer => self.deezer.sheet(address).await,
            Service::Spotify => self.spotify.sheet(address).await,
        }
    }

    /// What plays after a song that was started on its own, without `skip`.
    pub async fn autoplay(&self, track: &Track, skip: &HashSet<String>) -> Result<Vec<Track>> {
        match self.service() {
            _ if local::owns(&track.uri) => Ok(self.local_autoplay(track, skip)),
            Service::Deezer => self.deezer.autoplay(track, skip).await,
            Service::Spotify => self.spotify.autoplay(track, skip).await,
        }
    }

    /// The songs behind some addresses, in their order.
    pub async fn tracks(&self, uris: &[String]) -> Result<Vec<Track>> {
        let (own, asked): (Vec<_>, Vec<_>) = uris.iter().cloned().partition(|uri| local::owns(uri));
        let mut songs = match self.service() {
            _ if asked.is_empty() => Vec::new(),
            Service::Deezer => self.deezer.tracks(&asked).await?,
            Service::Spotify => self.spotify.tracks(&asked).await?,
        };
        if !own.is_empty() {
            songs.extend(own.iter().filter_map(|uri| self.local_track(uri)));
            songs.sort_by_key(|song| uris.iter().position(|uri| *uri == song.uri));
        }
        Ok(songs)
    }
}

/// What only Deezer has, which the interface does not offer with the other one.
impl Engine {
    fn only_deezer(&self) -> Result<&crate::deezer::Deezer> {
        match self.service() {
            Service::Deezer => Ok(&self.deezer),
            Service::Spotify => Err(Error::Data("Spotify has nothing like this".into())),
        }
    }

    /// The artists that it offers to whoever signed in to choose from: those of a genre, or of all with an empty one.
    pub async fn artists(&self, genre: &str) -> Result<Vec<Item>> {
        self.only_deezer()?.artists(genre).await
    }

    /// The genres of those artists, each with its id and its name.
    pub async fn genres(&self) -> Result<Vec<(String, String)>> {
        self.only_deezer()?.genres().await
    }

    /// The artists that are like the first of these, but the others.
    pub async fn similar(&self, shown: &[&str]) -> Result<Vec<Item>> {
        self.only_deezer()?.similar(shown).await
    }

    /// Puts the artists that somebody likes in the library, and has Deezer recommend by them.
    pub async fn choose(&self, artists: &[&str]) -> Result<()> {
        self.only_deezer()?.choose(artists).await
    }

    /// Puts a picture in the account, where everyone sees it, as Deezer's site does.
    pub async fn set_avatar(&self, picture: &[u8]) -> Result<()> {
        self.only_deezer()?.set_avatar(picture).await
    }
}

impl Engine {
    /// Has the music come from another service. Each one keeps its account.
    pub fn choose_service(&self, service: Service) -> Result<()> {
        if self.service() != service {
            self.store.update(|saved| saved.service = service)?;
            self.moved();
            self.known.send_replace(());
        }
        Ok(())
    }

    /// Of the service that is chosen. It outlives the account.
    pub fn quality(&self) -> Quality {
        self.quality_of(self.service())
    }

    /// For the songs that load from now on.
    pub fn set_quality(&self, quality: Quality) -> Result<()> {
        self.store.update(|saved| *saved.quality_mut(saved.service) = quality)?;
        self.known.send_replace(());
        Ok(())
    }

    pub fn site(&self) -> Site {
        match self.service() {
            service @ Service::Deezer => {
                Site { service, address: deck::PAGE, script: deck::SCRIPT, login: self.account(service, |account| account.login.clone()) }
            }
            service @ Service::Spotify => Site { service, address: spotify::PAGE, script: spotify::SCRIPT, login: String::new() },
        }
    }

    /// Changes when [`Engine::site`] is for somebody else, or of another service.
    pub fn moves(&self) -> tokio::sync::watch::Receiver<()> {
        self.moves.subscribe()
    }

    /// Changes with [`Engine::avatar`].
    pub fn known(&self) -> tokio::sync::watch::Receiver<()> {
        self.known.subscribe()
    }

    pub fn signed_in(&self) -> bool {
        match self.service() {
            Service::Deezer => self.account(Service::Deezer, |account| !account.login.is_empty()),
            Service::Spotify => self.spotify.signed_in(),
        }
    }

    /// The address of the picture of whoever is signed in. Empty without one.
    pub fn avatar(&self) -> String {
        self.account(self.service(), |account| account.profile.as_ref()?.avatar_url.clone()).unwrap_or_default()
    }

    /// What a page that plays needs for a song, where the service has it ask.
    pub(crate) async fn source(&self, song: &str) -> Result<Value> {
        self.spotify.source(song, self.quality_of(Service::Spotify)).await
    }

    /// The lyrics of a song. Kept while the app runs.
    pub async fn lyrics(&self, track: &Track) -> Result<Arc<Lyrics>> {
        if let Some(lyrics) = self.lyrics.lock().unwrap().get(&track.uri) {
            return Ok(lyrics.clone());
        }
        let lyrics = Arc::new(match self.service() {
            _ if local::owns(&track.uri) => self.local_lyrics(track).ok_or_else(|| Error::Data("no lyrics".into()))?,
            Service::Deezer => self.deezer.lyrics(track).await?,
            Service::Spotify => self.spotify.lyrics(track).await?,
        });
        self.lyrics.lock().unwrap().insert(track.uri.clone(), lyrics.clone());
        Ok(lyrics)
    }

    /// A few songs that would go well with those of a playlist, `own`, others each time: what follows one of `heard`.
    pub async fn like_these(&self, own: Vec<Track>, heard: &[Track]) -> Result<Vec<Track>> {
        let Some(seed) = fastrand::choice(heard) else { return Ok(Vec::new()) };
        let skip = own.into_iter().map(|track| track.uri).collect();
        let mut next = self.autoplay(seed, &skip).await?;
        next.truncate(6);
        Ok(next)
    }

    /// Whether a song is liked, by the last this device knows.
    pub fn is_favorite(&self, uri: &str) -> bool {
        if local::owns(uri) {
            return self.is_local_favorite(uri);
        }
        self.account(Service::of(uri), |account| account.favorites.contains(id(uri)))
    }

    /// Likes a song or takes the like back. This device only remembers it once the service has.
    pub async fn set_favorite(&self, uri: &str, on: bool) -> Result<()> {
        if local::owns(uri) {
            return self.set_local_favorite(uri, on);
        }
        self.save(uri, on).await?;
        self.change(Service::of(uri), |account| account.like(uri, on))
    }

    /// What was played here, newest first.
    pub fn history(&self) -> Vec<Track> {
        self.account(self.service(), |account| account.history.clone())
    }

    pub(crate) fn record_play(&self, track: &Track) -> Result<()> {
        let track = Track { played_at: now_ms(), ..track.clone() };
        // A file goes with what is heard of the service that is chosen.
        let service = if local::owns(&track.uri) { self.service() } else { Service::of(&track.uri) };
        self.change(service, |account| account.heard(track))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_played_again_goes_first_and_once() {
        let mut account = Account::default();
        ["a", "b", "a"].iter().for_each(|uri| account.heard(Track { uri: (*uri).into(), ..Track::default() }));
        assert_eq!(account.history.iter().map(|track| track.uri.as_str()).collect::<String>(), "ab");
    }

    #[tokio::test]
    async fn each_service_keeps_its_own_account_and_its_own_place_to_play() {
        let data_dir = std::env::temp_dir().join(format!("stopify-service-{:x}", fastrand::u64(..)));
        let config = || crate::Config { data_dir: data_dir.clone(), language: "en".into() };
        let engine = Engine::new(config()).unwrap();
        let profile = |id: &str| Profile { id: id.into(), name: id.into(), avatar_url: Some(format!("https://{id}")) };
        engine.enter(Service::Deezer, "one".into(), profile("d")).unwrap();
        engine.record_play(&Track { uri: "deezer:track:1".into(), ..Track::default() }).unwrap();
        let mut moves = engine.moves();
        assert_eq!((engine.site().login.as_str(), engine.avatar().as_str(), engine.signed_in()), ("one", "https://d", true));

        engine.choose_service(Service::Spotify).unwrap();
        assert!(moves.has_changed().unwrap());
        moves.mark_unchanged();
        assert!(!engine.signed_in() && engine.history().is_empty() && engine.avatar().is_empty());
        assert!(engine.artists("").await.is_err());
        // The files of the device are there with either one.
        let file = Track { uri: "local:track:1".into(), ..Track::default() };
        engine.set_favorite(&file.uri, true).await.unwrap();
        engine.record_play(&file).unwrap();
        assert!(engine.is_favorite(&file.uri) && engine.history().len() == 1);
        assert!(engine.tracks(&[file.uri.clone()]).await.unwrap().is_empty());
        let login = format!("sp_dc={}", "x".repeat(30));
        engine.enter(Service::Spotify, login.clone(), profile("s")).unwrap();
        assert!(moves.has_changed().unwrap() && engine.signed_in());
        // Its page never gets the login.
        assert!(engine.site().login.is_empty() && engine.site().address != deck::PAGE);

        // The one who comes back finds what they had, and somebody else does not.
        drop(engine);
        let engine = Engine::new(config()).unwrap();
        assert_eq!((engine.service(), engine.avatar().as_str()), (Service::Spotify, "https://s"));
        engine.leave(Service::Spotify).unwrap();
        engine.choose_service(Service::Deezer).unwrap();
        assert_eq!((engine.history().len(), engine.site().login.as_str()), (1, "one"));
        engine.enter(Service::Deezer, "two".into(), profile("other")).unwrap();
        assert!(engine.history().is_empty());
        std::fs::remove_dir_all(data_dir).unwrap();
    }
}
