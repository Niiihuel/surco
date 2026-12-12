//! Everything the window shows, and the two ways it changes: an action from the user
//! (`update`) or an answer from the backend (`apply`). Both return the commands to send.

pub mod onboarding;

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use surco_audio::equalizer::EqualizerValues;
use surco_audio::AudioOutputDevice;
use surco_core::discover;
use surco_core::lyrics::{active, Line};
use surco_core::transfer;
use surco_core::{Album, AlbumRef, Artist, ArtistRef, Found, Track};

use crate::i18n::t;
pub use crate::i18n::Language;
use std::time::{Duration, Instant};

use crate::motion::{ScalarSpring, ScalarTransition, SpringMotion};
use crate::types::{Color, RasterImage, TableSort, UiAction, MOTION_MOVE_MS, SIDE_RAIL_WIDTH};
#[cfg(test)]
use crate::types::{Point, RasterImageFormat};

const SEARCH_DELAY: Duration = Duration::from_millis(200);
const ARTIST_PAGE_ABOUT_KEPT: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchFilter {
    #[default]
    All,
    Tracks,
    Artists,
    Albums,
}

use crate::backend::{
    Command, Content, Event, Footage, Known, Patch, Picks, PictureFor, Release, Target, Taste,
};
use crate::clip::Showing;
use crate::handoff::{self, Bundle, Offer, Parts};
use crate::player::PlayerView;
use crate::update::Note;

/// What the main pane shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Search,
    Loading(Target),
    Failed(Target, String),
    Artist(Artist),
    Album(Album),
    /// A track someone shared, as its card.
    Song(Track),
    /// What is kept on disk to listen to without a network.
    Downloads,
    /// The tracks the user marked as liked.
    Liked,
    /// One of the user's lists, by its id.
    Playlist(u64),
    /// The saved collection as a full page on a phone.
    Library,
    /// The phone's full player, backed by the same playback state.
    Playing,
    Settings,
    /// A part of the settings, a page of its own under their list.
    SettingsPart(SettingsPart),
    /// The lines of what plays, in the middle of the window.
    Lyrics,
    /// What the artists the user follows have released, and a later version of the app.
    News,
    /// What each version of the app brought, as its release tells it.
    Patches,
    /// The equaliser as a page of its own on a phone.
    Equalizer,
    /// Where a search starts on the desktop: what was searched lately, and genres to browse.
    Browse,
    /// One of the lists the home makes out of what the user plays, as it was when opened.
    Mix(Mix),
    /// An already loaded shelf, frozen when it was opened.
    Section(Arc<Section>),
    /// The local account: who uses this Surco, and what they play most.
    Profile,
    /// What was listened to, summed up: how long, who and what most, and when.
    Replay,
    /// Naming the song that plays nearby, from what the microphone hears.
    Recognize,
    /// Listening together: hosting a room, or joining one by its code.
    Together,
}

pub const HOME_CARD_PREVIEW: usize = 12;
pub const HOME_RELEASE_PREVIEW: usize = 10;
pub const DISCOGRAPHY_PREVIEW: usize = 5;
pub const SEARCH_TOP_SONGS: usize = 4;
pub const SEARCH_SONGS_PREVIEW: usize = 25;
pub const SEARCH_CARD_PREVIEW: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub kind: SectionKind,
    pub items: SectionItems,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SectionKind {
    Mixes,
    Radios,
    Heard,
    Today,
    PickedArtists,
    FavoriteArtists,
    PickedAlbums,
    MoreOf(String),
    FansOf(String),
    Discography(String),
    SearchSongs,
    SearchArtists,
    SearchAlbums,
}

impl SectionKind {
    fn is_search(&self) -> bool {
        matches!(
            self,
            Self::SearchSongs | Self::SearchArtists | Self::SearchAlbums
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SectionItems {
    Albums(Vec<AlbumRef>),
    Artists(Vec<ArtistRef>),
    Tracks(Vec<Track>),
    Mixes(Vec<Mix>),
}

impl Section {
    fn show_action(&self, key: &str) -> String {
        // Encode the key separately so catalog IDs can contain action delimiters.
        let key = percent_encoding::utf8_percent_encode(key, percent_encoding::NON_ALPHANUMERIC);
        let ids: Vec<Vec<&str>> = match &self.items {
            SectionItems::Albums(items) => {
                vec![items.iter().map(|item| item.id.as_str()).collect()]
            }
            SectionItems::Artists(items) => {
                vec![items.iter().map(|item| item.id.as_str()).collect()]
            }
            SectionItems::Tracks(items) => {
                vec![items.iter().map(|item| item.id.as_str()).collect()]
            }
            SectionItems::Mixes(items) => items
                .iter()
                .map(|mix| {
                    let kind = match &mix.kind {
                        MixKind::Artist(_) => "artist",
                        MixKind::Repeat => "repeat",
                        MixKind::Moment => "moment",
                    };
                    std::iter::once(kind)
                        .chain(mix.tracks.iter().map(|track| track.id.as_str()))
                        .collect()
                })
                .collect(),
        };
        let ids = serde_json::to_string(&ids).expect("section identities are strings");
        format!("show-section:{key}|{ids}")
    }

    fn track(&self, id: &str) -> Option<&Track> {
        let SectionItems::Tracks(tracks) = &self.items else {
            return None;
        };
        tracks.iter().find(|track| track.id == id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Discography {
    #[default]
    Popular,
    Albums,
    Singles,
}

impl Discography {
    pub fn releases(self, artist: &Artist) -> impl Iterator<Item = (String, &AlbumRef)> {
        // The catalog exposes top albums and top singles, not a cross-format ranking.
        artist
            .albums
            .iter()
            .enumerate()
            .filter(move |_| self != Self::Singles)
            .map(|(index, album)| (format!("page-album:{index}"), album))
            .chain(
                artist
                    .singles
                    .iter()
                    .enumerate()
                    .filter(move |_| self != Self::Albums)
                    .map(|(index, single)| (format!("page-single:{index}"), single)),
            )
    }
}

/// A list the home makes out of what the user plays, opened and played as a playlist is.
#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub kind: MixKind,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MixKind {
    /// What goes with everything played lately, named after the time of day.
    Moment,
    /// What goes with this track, the latest of one of the artists played most.
    Artist(Track),
    /// What was played again and again lately.
    Repeat,
}

impl Mix {
    /// Which mix it is, the same while the picks are asked for again.
    pub fn key(&self) -> String {
        match &self.kind {
            MixKind::Moment => "moment".to_owned(),
            MixKind::Artist(seed) => format!("artist-{}", seed.id),
            MixKind::Repeat => "repeat".to_owned(),
        }
    }

    /// The artists it plays most, after the one it is named after: what its card says it is.
    pub fn artists(&self, count: usize) -> Vec<&str> {
        let named = match &self.kind {
            MixKind::Artist(seed) => discover::plain(&seed.artist),
            _ => String::new(),
        };
        let mut artists: Vec<&str> = Vec::new();
        for track in &self.tracks {
            let plain = discover::plain(&track.artist);
            if !plain.is_empty()
                && plain != named
                && artists.iter().all(|known| discover::plain(known) != plain)
            {
                artists.push(&track.artist);
            }
        }
        artists.truncate(count);
        artists
    }

    /// Up to four covers, each of a different release, for a picture made of them.
    pub fn covers(&self) -> Vec<&String> {
        let mut covers: Vec<&String> = Vec::new();
        for url in self
            .tracks
            .iter()
            .filter_map(|track| track.artwork_url.as_ref())
        {
            if covers.len() < 4 && !covers.contains(&url) {
                covers.push(url);
            }
        }
        covers
    }
}

/// The settings in parts, each a page of its own under their list, as Spotify's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPart {
    Playback,
    Audio,
    Devices,
    Display,
    Library,
    /// Accounts elsewhere the app speaks to, as Last.fm's and ListenBrainz's.
    Connected,
    About,
    Storage,
}

impl SettingsPart {
    pub const ALL: [SettingsPart; 8] = [
        Self::Playback,
        Self::Audio,
        Self::Devices,
        Self::Display,
        Self::Library,
        Self::Connected,
        Self::About,
        Self::Storage,
    ];

    /// How its row's id names it.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Playback => "playback",
            Self::Audio => "audio",
            Self::Devices => "devices",
            Self::Display => "display",
            Self::Library => "library",
            Self::Connected => "connected",
            Self::About => "about",
            Self::Storage => "storage",
        }
    }
}

/// What played when the app was last closed, to go on from the next time: the list from its
/// current track on, and how far into that track it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub tracks: Vec<Track>,
    pub position: f64,
}

/// The minutes the sleep timer offers, as Opentune's and the phones' own clocks do.
pub const SLEEP_MINUTES: [u32; 5] = [15, 30, 45, 60, 90];

/// The most of what was still to play a session keeps.
pub const SESSION_KEPT: usize = 500;

/// An album or an artist the library or the home page can lead to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Entry {
    Album(AlbumRef),
    Artist(ArtistRef),
}

impl Entry {
    pub fn title(&self) -> &str {
        match self {
            Self::Album(album) => &album.title,
            Self::Artist(artist) => &artist.name,
        }
    }

    pub fn artwork(&self) -> &Option<String> {
        match self {
            Self::Album(album) => &album.artwork_url,
            Self::Artist(artist) => &artist.artwork_url,
        }
    }

    fn target(&self) -> Target {
        match self {
            Self::Album(album) => Target::Album(album.id.clone()),
            Self::Artist(artist) => Target::Artist(artist.id.clone()),
        }
    }

    fn is(&self, other: &Self) -> bool {
        self.target() == other.target()
    }
}

/// A search remembered, as Spotify's: what was asked for, or a result chosen from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Searched {
    /// All a list kept before results were remembered holds.
    Query(String),
    Track {
        track: Track,
    },
    Entry(Entry),
}

impl Searched {
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Query(one), Self::Query(other)) => one.to_lowercase() == other.to_lowercase(),
            (Self::Track { track: one }, Self::Track { track: other }) => one.id == other.id,
            (Self::Entry(one), Self::Entry(other)) => one.is(other),
            _ => false,
        }
    }
}

#[cfg(test)]
impl From<&str> for Searched {
    fn from(query: &str) -> Self {
        Self::Query(query.to_owned())
    }
}

#[cfg(test)]
impl PartialEq<&str> for Searched {
    fn eq(&self, query: &&str) -> bool {
        matches!(self, Self::Query(held) if held == query)
    }
}

/// What the user keeps and what they opened lately, newest first. It is kept with the
/// settings of this machine until accounts carry it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub kept: Vec<Entry>,
    pub recent: Vec<Entry>,
    /// Explicit searches and the results chosen from them, newest first. Typing alone is not
    /// history. Kept under a key of their own: a build from before results were remembered
    /// fails on them and would drop the whole collection, so it finds none.
    #[serde(default, rename = "searched", alias = "searches")]
    pub searches: Vec<Searched>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    /// The tracks last played, newest first.
    #[serde(default)]
    pub heard: Vec<Track>,
    /// Every song listened to long enough to count, the oldest first: what Replay sums up.
    #[serde(default)]
    pub plays: Vec<crate::replay::Play>,
    /// The tracks marked as liked, the last one first.
    #[serde(default)]
    pub liked: Vec<Track>,
    /// The songs named from what the microphone heard, the latest first.
    #[serde(default)]
    pub recognized: Vec<crate::recognize::Recognized>,
    /// What the artists followed have released since they were followed, the latest
    /// found first, each with whether it is still to be looked at.
    #[serde(default)]
    pub news: Vec<(AlbumRef, bool)>,
    /// The releases already known of each artist followed, by the artist's id: one that
    /// is not among them is news.
    #[serde(default)]
    known: HashMap<String, Vec<String>>,
    /// The id the next playlist takes.
    #[serde(default)]
    next_playlist: u64,
    /// The genres each artist is known for on MusicBrainz, keyed by `crate::wrapped::artist_key`.
    /// An artist MusicBrainz knows no genres of is kept empty, so it is not asked for again.
    #[serde(default)]
    pub genres: HashMap<String, Vec<String>>,
    /// The catalog picture of each artist those genres were asked for, by the same key.
    #[serde(default)]
    pub artist_photos: HashMap<String, String>,
    /// What the library lists first, in the order it was pinned, by what each row is.
    #[serde(default)]
    pub pinned: Vec<String>,
    /// The library rows in the order the user dragged them into, by what each row is. Rows
    /// not among them sort after, in their usual order.
    #[serde(default)]
    pub order: Vec<String>,
    /// The folders the library groups playlists in, the first made first.
    #[serde(default)]
    pub folders: Vec<Folder>,
    /// The id the next folder takes; folders count apart from playlists.
    #[serde(default)]
    next_folder: u64,
}

/// A folder of the library, holding playlists that are listed under it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    /// The playlists in it, by id, in the order they were put in.
    pub playlists: Vec<u64>,
}

fn on_profile_by_default() -> bool {
    true
}

/// Songs that go with the playlist on screen, to add to it or to play.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggested {
    pub playlist: u64,
    /// What is still to be offered, the ones shown first.
    pub tracks: Vec<Track>,
    /// Every song offered so far, which a later answer leaves out.
    offered: HashSet<String>,
    /// How many times they were asked for: each time other songs of the list lead.
    round: usize,
    asking: bool,
}

/// A list the user makes. A collaborative one is meant for others to add to as well, which
/// they can once accounts carry it; until then it is a mark on a list of this machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub collaborative: bool,
    /// The picture chosen for it, kept with the covers on disk under this name.
    #[serde(default)]
    pub picture: Option<String>,
    pub tracks: Vec<Track>,
    /// What the list is about, as its owner wrote it.
    #[serde(default)]
    pub description: String,
    /// Whether it was made as a mixed one, which plays with crossfades.
    #[serde(default)]
    pub mixed: bool,
    /// Whether it shows on the profile. A list made is, unless it is private.
    #[serde(default = "on_profile_by_default")]
    pub on_profile: bool,
    #[serde(default)]
    pub private: bool,
    /// Whether its songs are left out of what the recommendations are made from.
    #[serde(default)]
    pub excluded_from_taste: bool,
    /// When each track was added, in unix seconds, parallel to `tracks`; zero or missing is unknown.
    #[serde(default)]
    pub added: Vec<u64>,
}

/// The time now in unix seconds, which a track's date added is kept in.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl Playlist {
    /// When the track at `index` was added, if it is known.
    pub fn added_at(&self, index: usize) -> Option<u64> {
        self.added.get(index).copied().filter(|&at| at > 0)
    }

    /// What shows for the list: the picture chosen for it, or its first song's cover.
    pub fn cover(&self) -> Option<&String> {
        self.picture.as_ref().or_else(|| {
            self.tracks
                .first()
                .and_then(|track| track.artwork_url.as_ref())
        })
    }

    /// The covers of its first four albums, when it has that many and no picture is chosen:
    /// Spotify lays a list's picture out from them, two by two.
    pub fn grid(&self) -> Option<[&String; 4]> {
        if self.picture.is_some() {
            return None;
        }
        let mut covers: Vec<&String> = Vec::new();
        for url in self
            .tracks
            .iter()
            .filter_map(|track| track.artwork_url.as_ref())
        {
            if covers.len() == 4 {
                break;
            }
            if !covers.contains(&url) {
                covers.push(url);
            }
        }
        covers.try_into().ok()
    }
}

/// The details of a playlist being edited in its dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaylistEdit {
    pub id: u64,
    pub name: String,
    pub description: String,
}

/// A playlist being made in the dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub name: String,
    pub collaborative: bool,
    /// The track that asked for a new list, which goes into it.
    pub first: Option<Track>,
}

/// Something that cannot be undone, waiting for a yes.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    DeletePlaylist(u64),
    ClearDownloads,
    ClearRecent,
    ClearQueue,
}

/// What the user set, kept between runs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Go on with similar music when what was asked for runs out.
    pub autoplay: bool,
    /// Show changes at once instead of moving to them.
    pub reduce_motion: bool,
    /// Seconds a track that ends shares with the next; 0 for none.
    pub crossfade: f32,
    pub quality: Quality,
    /// How tall the window's video is fetched; it takes effect from the next song.
    pub video_quality: VideoQuality,
    /// Where search and the artists and albums come from; audio always comes from YouTube.
    pub catalog: Catalog,
    /// Explicit opt-in. Older versions stored their enabled default as "clips".
    #[serde(rename = "autoplay_clips")]
    pub clips: bool,
    /// Open the now-playing panel when a click starts playback.
    pub npv_on_play: bool,
    pub library_sort: Sort,
    pub library_view: LibraryView,
    /// Play the same in both speakers.
    pub mono: bool,
    /// Turn the tracks louder than the reference down to it.
    pub normalize: bool,
    /// The library's offer to bring music in from another app was put away. Renamed from
    /// `import_dismissed`, so dismissals saved by older builds are ignored.
    #[serde(default)]
    pub import_card_dismissed: bool,
    /// The language chosen for the app; none follows the system's.
    pub language: Option<Language>,
    /// Each line of the lyrics comes with its translation into the app's language.
    pub translate_lyrics: bool,
    /// The offer to bring music in that greets a first start was answered.
    pub welcomed: bool,
    /// Whether the first run's steps were gone through, or the account brought in.
    pub onboarded: bool,
    /// The SponsorBlock categories jumped over in a video, a bit each; none, it is off.
    pub sponsorblock: u8,
    /// Pass by the silence a song opens and closes with.
    pub skip_silence: bool,
    /// Shuffle as it was left, so the next start plays shuffled too.
    pub shuffle: bool,
    /// How loud normalized tracks play, against the reference.
    pub loudness: Loudness,
    /// Say each new song in a desktop notification.
    pub track_notifications: bool,
    /// The window's close button hides the window instead of quitting.
    pub close_minimizes: bool,
    /// Whether, and how, the app opens after logging in to the computer.
    pub autostart: Autostart,
    /// The columns of a playlist's table the user put away.
    pub hidden_columns: HiddenColumns,
    /// The order and widths the user gave the middle columns of a track table.
    #[serde(default)]
    pub table_columns: TableColumns,
}

/// The optional columns of a track table, each one hidden when set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenColumns {
    pub album: bool,
    pub date: bool,
    pub duration: bool,
}

/// A middle column of a track table: the user can reorder the two, and resize them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MiddleColumn {
    Album,
    Date,
}

/// The middle columns of a track table, in the order they show, and the widths the user dragged
/// them to. The title takes what the other columns leave.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableColumns {
    pub order: [MiddleColumn; 2],
    pub album_width: f32,
    pub date_width: f32,
}

impl Default for TableColumns {
    fn default() -> Self {
        Self {
            order: [MiddleColumn::Album, MiddleColumn::Date],
            album_width: COLUMN_WIDTH,
            date_width: COLUMN_WIDTH,
        }
    }
}

impl TableColumns {
    pub fn width(&self, column: MiddleColumn) -> f32 {
        match column {
            MiddleColumn::Album => self.album_width,
            MiddleColumn::Date => self.date_width,
        }
    }

    fn set_width(&mut self, column: ColumnId, width: f32) {
        match column {
            ColumnId::Title => {}
            ColumnId::Middle(MiddleColumn::Album) => self.album_width = width,
            ColumnId::Middle(MiddleColumn::Date) => self.date_width = width,
        }
    }
}

/// The width a middle column starts at, and the narrowest the title and a middle column go.
const COLUMN_WIDTH: f32 = 180.0;
pub const TITLE_MIN_WIDTH: f32 = 160.0;
pub const MIDDLE_MIN_WIDTH: f32 = 100.0;

/// A column of a track table, which a boundary or a drag names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColumnId {
    Title,
    Middle(MiddleColumn),
}

impl ColumnId {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "title" => Some(Self::Title),
            "album" => Some(Self::Middle(MiddleColumn::Album)),
            "date" => Some(Self::Middle(MiddleColumn::Date)),
            _ => None,
        }
    }

    fn min_width(self) -> f32 {
        match self {
            Self::Title => TITLE_MIN_WIDTH,
            Self::Middle(_) => MIDDLE_MIN_WIDTH,
        }
    }
}

/// Moves the boundary between two neighbouring columns that share `sum` by `dx`: the left one
/// takes the move, the right one absorbs it. Returns the new width of the left column.
pub fn divide_columns(sum: f32, left: f32, dx: f32, min_left: f32, min_right: f32) -> f32 {
    (left + dx).clamp(min_left, (sum - min_right).max(min_left))
}

/// The widths a track table last drew its columns at, which a drag of a boundary starts from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShownWidths {
    pub title: f32,
    pub album: f32,
    pub date: f32,
}

impl ShownWidths {
    fn of(&self, column: ColumnId) -> f32 {
        match column {
            ColumnId::Title => self.title,
            ColumnId::Middle(MiddleColumn::Album) => self.album,
            ColumnId::Middle(MiddleColumn::Date) => self.date,
        }
    }
}

/// A drag of a track table's column boundary, which resizes, or of a middle header, which moves it.
#[derive(Clone, Copy, Debug)]
enum ColumnDrag {
    /// The boundary between two columns: where the pointer took it, the two widths then, and the
    /// columns as they were, which a cancel puts back.
    Resize {
        left: ColumnId,
        right: ColumnId,
        from: f32,
        widths: (f32, f32),
        start: TableColumns,
    },
    /// A middle column, and whether the pointer has taken it past the other one.
    Move {
        column: MiddleColumn,
        from: f32,
        swap: bool,
    },
}

/// The order the library lists what is not pinned in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    /// When each was last opened or played, the latest first; never opened, as it was kept.
    #[default]
    Recents,
    /// As it was kept, the newest first.
    Added,
    Alphabetical,
    /// By whose it is.
    Creator,
    /// As the user dragged them into order: `Collection::order`.
    Custom,
}

impl Sort {
    /// Spotify's order in its menu.
    pub const ALL: [Sort; 5] = [
        Sort::Recents,
        Sort::Added,
        Sort::Alphabetical,
        Sort::Creator,
        Sort::Custom,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Sort::Recents => "recents",
            Sort::Added => "added",
            Sort::Alphabetical => "alphabetical",
            Sort::Creator => "creator",
            Sort::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        crate::i18n::fixed(match self {
            Sort::Recents => t!("desktop-sort-recents"),
            Sort::Added => t!("state-sort-added"),
            Sort::Alphabetical => t!("state-sort-alphabetical"),
            Sort::Creator => t!("common-creator"),
            Sort::Custom => t!("desktop-sort-custom"),
        })
    }
}

/// How the library lists what it holds: a line each, a row with its picture, or tiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryView {
    Compact,
    #[default]
    List,
    CompactGrid,
    Grid,
}

impl LibraryView {
    /// Spotify's order in its menu.
    pub const ALL: [LibraryView; 4] = [
        LibraryView::Compact,
        LibraryView::List,
        LibraryView::CompactGrid,
        LibraryView::Grid,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            LibraryView::Compact => "compact",
            LibraryView::List => "list",
            LibraryView::CompactGrid => "compact-grid",
            LibraryView::Grid => "grid",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LibraryView::Compact => Label("desktop-view-compact"),
            LibraryView::List => Label("desktop-view-list"),
            LibraryView::CompactGrid => Label("desktop-view-compact-grid"),
            LibraryView::Grid => Label("desktop-view-grid"),
        }
        .text()
    }
}

/// How much of a stream is asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Low,
    Normal,
    #[default]
    High,
}

impl Quality {
    pub const ALL: [(Quality, &'static str, Label); 3] = [
        (Quality::Low, "low", Label("state-quality-low")),
        (Quality::Normal, "normal", Label("state-quality-normal")),
        (Quality::High, "high", Label("state-quality-high")),
    ];

    /// The most bits per second it takes. YouTube offers about 50, 70 and 140 thousand.
    pub fn bps(self) -> u64 {
        match self {
            Quality::Low => 64_000,
            Quality::Normal => 96_000,
            Quality::High => u64::MAX,
        }
    }
}

/// Where search and the artists and albums come from. Spotify gives metadata only: a track's
/// audio is still found on YouTube.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Catalog {
    #[default]
    YouTubeMusic,
    Spotify,
}

impl Catalog {
    pub const ALL: [(Catalog, &'static str); 2] = [
        (Catalog::YouTubeMusic, "youtube-music"),
        (Catalog::Spotify, "spotify"),
    ];

    pub fn label(self) -> &'static str {
        match self {
            Catalog::YouTubeMusic => Label("state-catalog-youtube-music"),
            Catalog::Spotify => Label("state-catalog-spotify"),
        }
        .text()
    }
}

/// How tall a song's video is asked for. H.264, the one kind it decodes, goes no higher than 1080 lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VideoQuality {
    #[default]
    Automatic,
    Low,
    Normal,
    High,
    Max,
}

impl VideoQuality {
    pub const ALL: [(VideoQuality, &'static str, Label); 5] = [
        (
            VideoQuality::Automatic,
            "automatic",
            Label("state-video-quality-automatic"),
        ),
        (VideoQuality::Low, "low", Label("state-video-quality-low")),
        (
            VideoQuality::Normal,
            "normal",
            Label("state-video-quality-normal"),
        ),
        (
            VideoQuality::High,
            "high",
            Label("state-video-quality-high"),
        ),
        (VideoQuality::Max, "max", Label("state-video-quality-max")),
    ];

    /// The lines of video it asks for. Automatic fits the device: a desktop screen can show 1080, while a phone
    /// gains little past 720 and decodes every picture on its CPU.
    pub fn height(self) -> u64 {
        match self {
            VideoQuality::Automatic => {
                if cfg!(any(target_os = "android", target_os = "ios")) {
                    720
                } else {
                    1080
                }
            }
            VideoQuality::Low => 360,
            VideoQuality::Normal => 480,
            VideoQuality::High => 720,
            VideoQuality::Max => 1080,
        }
    }
}

/// How loud normalized tracks play: Spotify's references, −11, −14 and −19 LUFS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Loudness {
    Quiet,
    #[default]
    Normal,
    Loud,
}

impl Loudness {
    pub const ALL: [Loudness; 3] = [Loudness::Quiet, Loudness::Normal, Loudness::Loud];

    /// The dB a track is turned up or down by, against the reference.
    pub fn offset_db(self) -> f32 {
        match self {
            Loudness::Quiet => -5.0,
            Loudness::Normal => 0.0,
            Loudness::Loud => 3.0,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Loudness::Quiet => "quiet",
            Loudness::Normal => "normal",
            Loudness::Loud => "loud",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Loudness::Quiet => Label("desktop-loudness-quiet"),
            Loudness::Normal => Label("desktop-loudness-normal"),
            Loudness::Loud => Label("desktop-loudness-loud"),
        }
        .text()
    }
}

/// Whether the app opens by itself after logging in, and whether it shows its window then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Autostart {
    #[default]
    Off,
    Minimized,
    Normal,
}

impl Autostart {
    pub const ALL: [Autostart; 3] = [Autostart::Off, Autostart::Minimized, Autostart::Normal];

    pub fn slug(self) -> &'static str {
        match self {
            Autostart::Off => "off",
            Autostart::Minimized => "minimized",
            Autostart::Normal => "normal",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Autostart::Off => Label("desktop-autostart-off"),
            Autostart::Minimized => Label("desktop-autostart-minimized"),
            Autostart::Normal => Label("desktop-autostart-normal"),
        }
        .text()
    }
}

/// What is known of a track's lyrics.
#[derive(Clone, Debug, PartialEq)]
pub enum Lyrics {
    Loading,
    Lines(Vec<Line>),
    /// Available words without timing; they never seek or follow the playback clock.
    Plain {
        lines: Vec<String>,
        source: String,
    },
    /// The request completed but the provider has no usable lyrics.
    Missing,
    /// A provider/network failure can be requested again after its rate-limit cooldown.
    Failed {
        message: String,
        retry_at: Instant,
    },
}

/// The lyrics of a track in another language, a line for each of theirs.
#[derive(Clone, Debug, PartialEq)]
pub enum Translation {
    Asking,
    Lines(Vec<String>),
    /// They already are in the language asked for.
    Same,
    Failed,
}

/// How many tracks a shelf of the home page holds.
pub const SHELF: usize = 12;

/// The longest crossfade on offer, as in the players people know.
pub const CROSSFADE_MAX: f32 = 12.0;
/// The crossfade a mixed list plays with, when the setting has none.
const MIXED_CROSSFADE: f32 = 6.0;

impl State {
    /// The drag a header or boundary of a track table starts, by its id, where the pointer took it.
    fn column_drag_at(&self, id: &str, x: f32) -> Option<ColumnDrag> {
        if let Some(names) = id.strip_prefix("tracks:resize:") {
            let (left, right) = names.split_once(':')?;
            let (left, right) = (ColumnId::parse(left)?, ColumnId::parse(right)?);
            let widths = (self.shown_widths.of(left), self.shown_widths.of(right));
            return Some(ColumnDrag::Resize {
                left,
                right,
                from: x,
                widths,
                start: self.settings.table_columns,
            });
        }
        let column = match ColumnId::parse(id.strip_prefix("tracks:move:")?)? {
            ColumnId::Middle(column) => column,
            ColumnId::Title => return None,
        };
        Some(ColumnDrag::Move {
            column,
            from: x,
            swap: false,
        })
    }

    /// Resizes the boundary being dragged to where the pointer is now, from the widths it started at.
    fn move_column_drag(&mut self, x: f32) {
        match self.column_drag {
            Some(ColumnDrag::Resize {
                left,
                right,
                from,
                widths: (left_width, right_width),
                start,
            }) => {
                let sum = left_width + right_width;
                let left_wanted = divide_columns(
                    sum,
                    left_width,
                    x - from,
                    left.min_width(),
                    right.min_width(),
                );
                let mut columns = start;
                columns.set_width(left, left_wanted);
                columns.set_width(right, sum - left_wanted);
                self.settings.table_columns = columns;
            }
            Some(ColumnDrag::Move { column, from, .. }) => {
                // The other column is passed once the pointer has gone half of its width past it.
                let order = self.settings.table_columns.order;
                let other = if order[0] == column {
                    MiddleColumn::Date
                } else {
                    MiddleColumn::Album
                };
                let other_width = self.shown_widths.of(ColumnId::Middle(other));
                let dx = x - from;
                let leftmost = order[0] == column;
                let swap = other_width > 0.0
                    && if leftmost {
                        dx > other_width / 2.0
                    } else {
                        dx < -other_width / 2.0
                    };
                self.column_drag = Some(ColumnDrag::Move { column, from, swap });
            }
            None => {}
        }
    }

    /// The middle column whose header is being dragged, and whether it is past the other one.
    pub fn column_move(&self) -> Option<(MiddleColumn, bool)> {
        match self.column_drag {
            Some(ColumnDrag::Move { column, swap, .. }) => Some((column, swap)),
            _ => None,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autoplay: true,
            reduce_motion: false,
            crossfade: 0.0,
            quality: Quality::High,
            video_quality: VideoQuality::Automatic,
            catalog: Catalog::default(),
            clips: false,
            npv_on_play: true,
            library_sort: Sort::Recents,
            library_view: LibraryView::List,
            mono: false,
            normalize: true,
            import_card_dismissed: false,
            language: None,
            translate_lyrics: false,
            welcomed: false,
            onboarded: false,
            sponsorblock: crate::sponsorblock::DEFAULT,
            skip_silence: false,
            shuffle: false,
            loudness: Loudness::Normal,
            track_notifications: false,
            close_minimizes: false,
            autostart: Autostart::Off,
            hidden_columns: HiddenColumns::default(),
            table_columns: TableColumns::default(),
        }
    }
}

/// The dialog that takes the account to another device: sending it, with the parts that go
/// and the address and code it is served at, or receiving one, from the address typed.
#[derive(Default)]
pub struct Handoff {
    pub receiving: bool,
    pub parts: Parts,
    /// The address another device reads it from, and the code of it, or why there is none.
    pub offer: Option<Result<(Offer, Option<RasterImage>), String>>,
    pub address: String,
    pub fetching: bool,
    /// What came from the other device, or why nothing did.
    pub fetched: Option<Result<Bundle, String>>,
    /// A television's: it shows a code for a phone to send its account to, rather than one to
    /// read it from.
    pub inbox: bool,
    /// A phone's, sending to the television whose code it read: where, whether it is on its
    /// way, and whether it got there.
    pub push_to: Option<String>,
    pub pushing: bool,
    pub pushed: Option<Result<(), String>>,
    /// On a phone receiving, the view to type another device's code instead of showing its own.
    pub typing: bool,
    /// The code another device shows for its inbox, typed in the Send tab to send this account to it.
    pub push_code: String,
}

/// A picture picked to be cropped square before it is kept: its centre's share across and down
/// the picture, and how far in it is drawn, from all of its short edge to a quarter of it.
pub struct Crop {
    pub of: PictureFor,
    pub bytes: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub image: RasterImage,
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Crop {
    /// The square's side, in the picture's pixels.
    pub fn side(&self) -> f32 {
        self.width.min(self.height) as f32 * (1.0 - 0.75 * self.zoom)
    }

    /// The square at `x`, `y` and `zoom`, its centre kept where the square stays inside.
    fn settle(&mut self, x: f32, y: f32, zoom: f32) {
        self.zoom = zoom.clamp(0.0, 1.0);
        let half = self.side() / 2.0;
        let keep = |share: f32, length: u32| {
            let room = half / length as f32;
            share.clamp(room, 1.0 - room)
        };
        (self.x, self.y) = (keep(x, self.width), keep(y, self.height));
    }

    /// The square's corner and side in the picture's pixels, as it is kept.
    pub fn square(&self) -> (u32, u32, u32) {
        let side = self.side();
        let corner =
            |share: f32, length: u32| (share * length as f32 - side / 2.0).max(0.0).round() as u32;
        (
            corner(self.x, self.width),
            corner(self.y, self.height),
            side.round() as u32,
        )
    }
}

/// A code as it is typed, shown as it is read: in capitals, in fours with dashes between, as
/// far as it goes. An address or a link pasted as an earlier version showed them stays as it is.
pub fn shaped_code(typed: &str, most: usize) -> String {
    if typed.contains([':', '/', '.']) {
        return typed.to_owned();
    }
    let code: Vec<char> = typed
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .take(most)
        .collect();
    code.chunks(4)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

/// An app a list is brought in from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportSource {
    #[default]
    Spotify,
    Apple,
    YouTube,
    Deezer,
    LastFm,
    File,
}

impl ImportSource {
    pub const ALL: [ImportSource; 6] = [
        ImportSource::Spotify,
        ImportSource::Apple,
        ImportSource::YouTube,
        ImportSource::Deezer,
        ImportSource::LastFm,
        ImportSource::File,
    ];

    /// Platforms available on this device. iOS omits the file option while `file_selector`
    /// is not enabled in the mobile fork for iOS.
    pub fn available() -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|source| *source != Self::File || !cfg!(target_os = "ios"))
            .collect()
    }

    /// The id after `import-source:`.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::Apple => "apple",
            Self::YouTube => "youtube",
            Self::Deezer => "deezer",
            Self::LastFm => "lastfm",
            Self::File => "file",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::Apple => "Apple Music",
            Self::YouTube => "YouTube Music",
            Self::Deezer => "Deezer",
            Self::LastFm => "Last.fm",
            Self::File => crate::i18n::fixed(t!("desktop-import-from-file")),
        }
    }

    /// Whether this source reads from a public playlist or album URL.
    pub fn is_link(self) -> bool {
        matches!(
            self,
            Self::Spotify | Self::Apple | Self::YouTube | Self::Deezer
        )
    }

    /// Whether this platform matches the step-1 search filter.
    pub fn matches_query(self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        if self.name().to_lowercase().contains(&query) || self.slug().contains(&query) {
            return true;
        }
        let aliases: &[&str] = match self {
            Self::Spotify => &["spotify"],
            Self::Apple => &["apple", "itunes"],
            Self::YouTube => &["youtube", "yt", "ytmusic"],
            Self::Deezer => &["deezer"],
            Self::LastFm => &["lastfm", "last.fm", "scrobble"],
            Self::File => &["csv", "archivo", "file", "exportify", "tunemymusic"],
        };
        aliases.iter().any(|alias| alias.contains(&query))
    }

    /// The app a link is of.
    fn of(link: &str) -> Option<Self> {
        Some(match transfer::source(link.trim())? {
            transfer::Source::Spotify(..) => Self::Spotify,
            transfer::Source::Apple(_) => Self::Apple,
            transfer::Source::YouTube(_) => Self::YouTube,
            transfer::Source::Deezer(..) | transfer::Source::DeezerShort(_) => Self::Deezer,
        })
    }
}

/// Which step of the import flow is currently shown while `State::importing` is `Some`.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ImportStep {
    /// Step 1: pick the platform from the searchable tile grid.
    #[default]
    Choose,
    /// Step 2: provide the link, Last.fm username, or CSV file.
    Input {
        reading: bool,
        error: Option<String>,
    },
    /// Step 3: review the playlists read before matching against YouTube Music.
    Review {
        lists: Vec<crate::import::PendingList>,
    },
    /// Step 4 (finished): summary of created playlists and any missed songs.
    Done {
        created: Vec<(u64, String, usize)>,
        missed: Vec<String>,
        copied: bool,
    },
}

/// Who uses this Surco: an account that lives on the device, named as its user likes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// The picture chosen for its face, kept with the covers on disk under this name.
    pub picture: Option<String>,
}

impl Profile {
    /// What the account is called: its name, or the app's while it has none.
    pub fn shown(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() {
            "Surco"
        } else {
            name
        }
    }

    /// The letter its face shows.
    pub fn initial(&self) -> String {
        self.shown()
            .chars()
            .next()
            .map(|first| first.to_uppercase().collect())
            .unwrap_or_default()
    }
}

/// How far taking a later version in has got.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Updating {
    #[default]
    Idle,
    /// How much of its program has arrived, 0 to 1.
    Fetching(f32),
    /// In place: the next start is it.
    Ready,
    Failed(String),
}

/// How many explicit searches are remembered.
const SEARCH_HISTORY: usize = 12;
/// How many news are kept, and how many of an artist's releases of the year are listed
/// when they are first followed.
const NEWS_KEPT: usize = 60;
const FIRST_NEWS: usize = 2;

/// A song and its video this close in length are taken to be the same recording.
const SAME_LENGTH_MS: u64 = 2000;

/// How many played tracks are remembered, and for how many of the artists played most
/// the home page asks the catalog what goes with them.
const HEARD_KEPT: usize = 100;
const SEEDS: usize = 5;
/// The most tracks the mix of what was played again holds, and the fewest it takes to be one.
const REPEAT: usize = 20;
/// How many artists and songs the profile names as the most played, and the longest name.
pub const TOP_ARTISTS: usize = 10;
const TOP_TRACKS: usize = 10;
const PROFILE_NAME_MOST: usize = 40;
/// How many of the latest plays, each by another artist, today's picks grow from.
const RECENT_SEEDS: usize = 3;
const REPEAT_FEWEST: usize = 4;

/// How many songs a playlist's recommendations show at a time, and how few of them still to
/// come make it ask for more, as Spotify's.
pub const SUGGESTED_SHOWN: usize = 10;
const SUGGESTED_LOW: usize = 20;

/// How many recent entries the home page offers.
const RECENT_KEPT: usize = 8;
/// How long the rows of the lyrics take to settle after the list jumps to a new line.
const LYRIC_GLIDE: Duration = Duration::from_millis(560);
/// How much later each row sets off than the one nearer the line being sung, up to this many rows out.
const LYRIC_RIPPLE: Duration = Duration::from_millis(34);
const LYRIC_RIPPLE_ROWS: usize = 6;

impl Collection {
    pub fn albums(&self) -> impl Iterator<Item = (usize, &AlbumRef)> {
        self.kept
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry {
                Entry::Album(album) => Some((index, album)),
                Entry::Artist(_) => None,
            })
    }

    pub fn artists(&self) -> impl Iterator<Item = (usize, &ArtistRef)> {
        self.kept
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry {
                Entry::Artist(artist) => Some((index, artist)),
                Entry::Album(_) => None,
            })
    }

    fn keeps(&self, entry: &Entry) -> bool {
        self.kept.iter().any(|kept| kept.is(entry))
    }

    fn toggle(&mut self, entry: Entry) {
        if self.keeps(&entry) {
            self.kept.retain(|kept| !kept.is(&entry));
        } else {
            self.kept.insert(0, entry);
        }
    }

    pub fn playlist(&self, id: u64) -> Option<&Playlist> {
        self.playlists.iter().find(|playlist| playlist.id == id)
    }

    fn playlist_mut(&mut self, id: u64) -> Option<&mut Playlist> {
        self.playlists.iter_mut().find(|playlist| playlist.id == id)
    }

    /// The name a playlist takes when it is given none.
    pub fn default_name(&self) -> String {
        t!(
            "state-default-playlist-name",
            number = self.playlists.len() + 1
        )
        .into_owned()
    }

    /// Takes in a list from another device under an id of this one's, newest first, unless
    /// one of its name and songs is here already.
    fn adopt(&mut self, playlist: Playlist) {
        if self
            .playlists
            .iter()
            .any(|held| held.name == playlist.name && held.tracks == playlist.tracks)
        {
            return;
        }
        // Past every id here, whatever the count says.
        self.next_playlist = self
            .playlists
            .iter()
            .map(|held| held.id)
            .max()
            .unwrap_or(0)
            .max(self.next_playlist)
            + 1;
        self.playlists.insert(
            0,
            Playlist {
                id: self.next_playlist,
                ..playlist
            },
        );
    }

    /// Makes a playlist, newest first, and returns its id.
    fn create(&mut self, draft: Draft) -> u64 {
        self.next_playlist += 1;
        let id = self.next_playlist;
        let name = match draft.name.trim() {
            "" => self.default_name(),
            name => name.to_owned(),
        };
        let tracks: Vec<Track> = draft.first.into_iter().collect();
        let added = vec![unix_now(); tracks.len()];
        self.playlists.insert(
            0,
            Playlist {
                id,
                name,
                collaborative: draft.collaborative,
                picture: None,
                description: String::new(),
                mixed: false,
                on_profile: true,
                private: false,
                excluded_from_taste: false,
                added,
                tracks,
            },
        );
        id
    }

    /// The name a new list takes: the first numbered one that no list has yet.
    fn numbered_name(&self, mixed: bool) -> String {
        (1usize..)
            .map(|number| {
                if mixed {
                    t!("desktop-lib-mixed-name", number = number).into_owned()
                } else {
                    t!("desktop-lib-playlist-name", number = number).into_owned()
                }
            })
            .find(|name| !self.playlists.iter().any(|playlist| playlist.name == *name))
            .unwrap_or_default()
    }

    /// Makes a folder, the last of the library's, and returns its id. Its name is the one given,
    /// or that with the first number after it that no folder has.
    fn new_folder(&mut self, base: &str) -> u64 {
        self.next_folder = self
            .folders
            .iter()
            .map(|folder| folder.id)
            .max()
            .unwrap_or(0)
            .max(self.next_folder)
            + 1;
        let taken =
            |folders: &[Folder], name: &str| folders.iter().any(|folder| folder.name == name);
        let name = if !taken(&self.folders, base) {
            base.to_owned()
        } else {
            (2usize..)
                .map(|number| format!("{base} ({number})"))
                .find(|name| !taken(&self.folders, name))
                .unwrap_or_default()
        };
        self.folders.push(Folder {
            id: self.next_folder,
            name,
            playlists: Vec::new(),
        });
        self.next_folder
    }

    /// Puts a playlist into a folder, out of the one it was in; no folder puts it at the root.
    fn move_playlist(&mut self, playlist: u64, folder: Option<u64>) {
        for held in &mut self.folders {
            held.playlists.retain(|&id| id != playlist);
        }
        if let Some(folder) =
            folder.and_then(|id| self.folders.iter_mut().find(|held| held.id == id))
        {
            folder.playlists.push(playlist);
        }
    }

    /// The folders with the playlists in each that are still here, in the order they were put in.
    pub fn folder_rows(&self) -> Vec<(&Folder, Vec<&Playlist>)> {
        self.folders
            .iter()
            .map(|folder| {
                (
                    folder,
                    folder
                        .playlists
                        .iter()
                        .filter_map(|id| self.playlist(*id))
                        .collect(),
                )
            })
            .collect()
    }

    /// The playlists no folder holds, newest first: what the library lists at its root.
    pub fn root_playlists(&self) -> Vec<&Playlist> {
        self.playlists
            .iter()
            .filter(|playlist| {
                !self
                    .folders
                    .iter()
                    .any(|folder| folder.playlists.contains(&playlist.id))
            })
            .collect()
    }

    /// Adds a track to a list once: a list holds each track one time.
    fn add(&mut self, id: u64, track: Track) -> bool {
        if let Some(playlist) = self.playlists.iter_mut().find(|playlist| playlist.id == id) {
            if !playlist.tracks.iter().any(|held| held.id == track.id) {
                // Known for every track, so the dates stay beside their tracks.
                playlist.added.resize(playlist.tracks.len(), 0);
                playlist.tracks.push(track);
                playlist.added.push(unix_now());
                return true;
            }
        }
        false
    }

    /// Appends an imported or copied batch in its original order, keeping each track once.
    fn add_tracks(&mut self, id: u64, tracks: Vec<Track>) -> bool {
        let Some(playlist) = self.playlist_mut(id) else {
            return false;
        };
        let before = playlist.tracks.len();
        let mut known: HashSet<String> = playlist
            .tracks
            .iter()
            .map(|track| track.id.clone())
            .collect();
        playlist.tracks.extend(
            tracks
                .into_iter()
                .filter(|track| known.insert(track.id.clone())),
        );
        if playlist.tracks.len() == before {
            return false;
        }
        playlist.added.resize(before, 0);
        playlist.added.resize(playlist.tracks.len(), unix_now());
        true
    }

    /// Moves a track of a list from one place to another, the others keeping their order.
    fn move_track(&mut self, playlist: u64, from: usize, to: usize) -> bool {
        if let Some(list) = self.playlists.iter_mut().find(|list| list.id == playlist) {
            if from < list.tracks.len() {
                list.added.resize(list.tracks.len(), 0);
                let track = list.tracks.remove(from);
                let added = list.added.remove(from);
                let to = to.min(list.tracks.len());
                list.tracks.insert(to, track);
                list.added.insert(to, added);
                return true;
            }
        }
        false
    }

    /// Marks a track as liked, or takes the mark off one that had it.
    /// Pins a row of the library after the ones already pinned, or lets it go.
    fn pin(&mut self, key: &str) {
        let before = self.pinned.len();
        self.pinned.retain(|pinned| pinned != key);
        if self.pinned.len() == before {
            self.pinned.push(key.to_owned());
        }
    }

    fn like(&mut self, track: &Track) {
        let before = self.liked.len();
        self.liked.retain(|liked| liked.id != track.id);
        if self.liked.len() == before {
            self.liked.insert(0, track.clone());
        }
    }

    /// Takes in what an artist followed has out. The first time, all of it is known and
    /// only what came out in `year` is listed, as already seen; after that, whatever was
    /// not known is news.
    fn learn(&mut self, artist: String, releases: Vec<AlbumRef>, year: i32) {
        let first = !self.known.contains_key(&artist);
        let known = self.known.entry(artist).or_default();
        let fresh: Vec<AlbumRef> = releases
            .into_iter()
            .filter(|release| !known.contains(&release.id))
            .collect();
        known.extend(fresh.iter().map(|release| release.id.clone()));
        if first {
            let of_the_year = fresh
                .into_iter()
                .filter(|release| release.year == year.to_string());
            self.news
                .extend(of_the_year.take(FIRST_NEWS).map(|release| (release, false)));
        } else {
            // They come the latest first, and so they stay.
            for release in fresh.into_iter().rev() {
                self.news.insert(0, (release, true));
            }
        }
        self.news.truncate(NEWS_KEPT);
    }

    fn heard(&mut self, track: &Track) {
        self.heard.retain(|heard| heard.id != track.id);
        self.heard.insert(0, track.clone());
        self.heard.truncate(HEARD_KEPT);
    }

    /// Puts a search first among those remembered, once.
    fn searched(&mut self, searched: Searched) {
        self.searches.retain(|held| !held.is(&searched));
        self.searches.insert(0, searched);
        self.searches.truncate(SEARCH_HISTORY);
    }

    fn visited(&mut self, entry: Entry) {
        self.recent.retain(|recent| !recent.is(&entry));
        self.recent.insert(0, entry);
        self.recent.truncate(RECENT_KEPT);
    }
}

/// What the library panel lists.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Lists,
    Artists,
    Albums,
}

/// "Buenos días", "Buenas tardes" or "Buenas noches" for an hour of the day.
pub fn greeting(hour: u32) -> &'static str {
    crate::i18n::fixed(match hour {
        6..=11 => t!("state-greeting-morning"),
        12..=19 => t!("state-greeting-afternoon"),
        _ => t!("state-greeting-evening"),
    })
}

/// A catalog text a constant names by its id, said in the language of the moment it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label(&'static str);

impl Label {
    pub fn text(self) -> &'static str {
        crate::i18n::fixed(crate::i18n::text(crate::i18n::current(), self.0, None))
    }
}

impl From<Label> for String {
    fn from(label: Label) -> String {
        label.text().to_owned()
    }
}

/// A side panel the user can resize.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
}

pub struct Limits {
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

impl Side {
    pub const fn limits(self) -> Limits {
        match self {
            Self::Left => Limits {
                min: 220.0,
                default: 280.0,
                max: 420.0,
            },
            Self::Right => Limits {
                min: 280.0,
                default: 320.0,
                max: 460.0,
            },
        }
    }

    /// The id of the handle that resizes it.
    pub const fn handle(self) -> &'static str {
        match self {
            Self::Left => "resize:left",
            Self::Right => "resize:right",
        }
    }

    /// A width for this panel from anything a setting or a drag may hold.
    pub fn width(self, wanted: f32) -> f32 {
        let limits = self.limits();
        if wanted.is_finite() {
            wanted.clamp(limits.min, limits.max)
        } else {
            limits.default
        }
    }
}

/// How many of an artist's songs their page lists; playing one still queues them all.
pub const ARTIST_SONGS_SHOWN: usize = 10;

#[derive(Clone, Debug)]
enum ClipLoad {
    Pending(u64),
    Ready(Arc<Footage>),
}

/// A step of Replay's story on screen: which, since when it shows, and since when it is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Story {
    pub step: usize,
    pub since: Instant,
    pub paused: Option<Instant>,
}

impl Story {
    fn at_step(step: usize, now: Instant) -> Self {
        Self {
            step,
            since: now,
            paused: None,
        }
    }

    /// How long it has been on screen, in seconds, not counting while held.
    pub fn at(&self, now: Instant) -> f32 {
        self.paused
            .unwrap_or(now)
            .saturating_duration_since(self.since)
            .as_secs_f32()
    }
}

/// How long a step of Replay's story stays before the next.
pub const STORY_STEP: Duration = Duration::from_secs(7);
/// How long a face of Replay's artist heard most takes to go behind the others.
const DECK_TURN: Duration = Duration::from_millis(650);

pub struct State {
    /// Use the phone layout; desktop previews can opt in without a second player.
    pub mobile: bool,
    /// The room the window's own buttons take at the top bar's left and right ends.
    pub caption: (f32, f32),
    /// The search tab is open even before a query has been submitted.
    pub mobile_search: bool,
    pub query: String,
    /// The query whose results are shown or awaited. Answers for any other are stale.
    pub submitted: Option<String>,
    pub searching: bool,
    /// What is typed, and when it is searched for if nothing more is typed by then.
    pub search_due: Option<(String, Instant)>,
    /// Which of the results show: all of them, or one kind.
    pub search_filter: SearchFilter,
    desktop_discography: HashMap<String, Discography>,
    pub found: Found,
    pub search_error: Option<String>,
    pub page: Page,
    /// The pages behind the current one, the search first.
    history: Vec<Page>,
    /// The pages gone back from, the latest last: where forward leads, until a page is opened.
    ahead: Vec<Page>,
    /// The player as the backend last described it.
    pub player: PlayerView,
    /// Where the seek thumb is while it is being dragged.
    pub seek_preview: Option<f32>,
    pub volume: f32,
    /// What the tracks of the page are searched for, whether that search is open, and how
    /// far open its field is drawn, from 0 to 1, on its way there.
    pub page_search: String,
    pub page_searching: bool,
    pub page_search_slide: ScalarTransition,
    /// How far open the library's search is, the same way.
    pub library_search_slide: ScalarTransition,
    /// A field the window is to put the keyboard in, once.
    pub focus: Option<String>,
    /// The desktop's search field, or one of the recent searches it drops down, holds the
    /// keyboard: with nothing typed, they show.
    pub search_focused: bool,
    /// The panel of what plays is scrolled from its top: its header takes the panel's floor.
    pub panel_scrolled: bool,
    /// Whether the library shows, and how far open it is drawn, from 0 to 1, on its way there.
    pub library_open: bool,
    /// The library is expanded to fill the window's width. Not kept between sessions.
    pub library_wide: bool,
    pub library_slide: ScalarTransition,
    /// Whether the right panel shows, and whether it shows the queue instead of what plays.
    pub panel_open: bool,
    /// How far open the right panel is drawn, from 0 to 1, on its way to `panel_open`.
    pub panel_slide: ScalarTransition,
    /// The quick-access entry of the home under the pointer, whose colour the page's wash takes.
    pub quick_hovered: Option<String>,
    /// The wash's colour when it last set off for another, and how far it has gone.
    pub wash_from: Color,
    pub wash: ScalarTransition,
    /// Whether what the app moves by itself travels or jumps. Off for a screenshot, which
    /// wants the final picture.
    pub motion: bool,
    /// A television's layout, driven by a remote's arrows: never a phone's or a desktop's.
    pub tv: bool,
    /// What the remote's focus is on, as the tree moved it, for the television's view to lift.
    pub tv_focused: Option<String>,
    /// The remote's last press in the television's player, while its transport is up.
    pub tv_transport: Option<Instant>,
    /// Whether the television was in its player at the last frame.
    pub tv_in_player: bool,
    /// How long the output route holds the sound before it is heard, in seconds: the lyrics
    /// follow what is heard, not what the player has sent.
    pub output_latency: f64,
    /// Whether the television's player keeps the lyrics away, by its lyrics button.
    pub tv_lyrics_hidden: bool,
    /// Whether Up Next is open under the television's scrubber.
    pub tv_up_next: bool,
    /// The page the television showed at its last frame.
    pub tv_shown: Option<(Page, bool)>,
    /// The library category the television's focus last went to.
    pub tv_library: Option<String>,
    /// The tab the remote's focus rests on, and since when, to open it.
    pub tv_resting: Option<(String, Instant)>,
    /// Whether the television's page has scrolled, sending its tabs aside.
    pub tv_scrolled: bool,
    pub queue_open: bool,
    /// Whether the right panel shows the listen-together activity, in place of the queue.
    pub activity_open: bool,
    pub collection: Collection,
    playlist_revision: u64,
    pub profile: Profile,
    /// The account's menu, at the end of the top bar.
    pub account_open: bool,
    /// Whether the menu behind a page's dots is open.
    pub page_more_open: bool,
    /// The footage whose frames are on screen already, by the name `screening` gives it.
    pub clip_ready: Option<String>,
    /// How far the name of the song in the right panel reaches past its room, by the song's
    /// id, and since when it shows: a long one slides along it.
    pub title_reach: Option<(String, f32, Instant)>,
    /// The dialog that takes the account to another device, while it is open.
    pub handoff: Option<Handoff>,
    /// A picture picked from the user's files, being cropped square before it is kept.
    pub cropping: Option<Crop>,
    /// The first run's steps, while they are open.
    pub onboarding: Option<onboarding::Onboarding>,
    /// Whether the window has room for the right panel, open or as the strip it leaves shut.
    /// The window says so each frame.
    pub wide: bool,
    /// Whether the menu behind the dots of the panel of what plays is open.
    pub panel_more_open: bool,
    /// The account's name while it is being changed.
    pub profile_draft: Option<String>,
    pub filter: Filter,
    /// What the library's rows are searched for.
    pub library_search: String,
    /// The library's search is open, and so is the menu of its orders and views.
    pub library_searching: bool,
    pub library_menu: bool,
    pub settings: Settings,
    /// The playlist being made, while its dialog is open.
    pub creating: Option<Draft>,
    /// Whether the library's create menu is open.
    pub create_menu_open: bool,
    /// The playlist being edited, while its dialog is open; whether the name typed is blank,
    /// and whether the description has line breaks, each when it was last saved.
    pub playlist_edit: Option<PlaylistEdit>,
    pub playlist_edit_error: bool,
    pub playlist_description_error: bool,
    /// The playlist whose removal from the library waits for a yes.
    pub confirm_delete: Option<u64>,
    /// The folders the library has open, and the folder being renamed with the name typed.
    pub open_folders: Vec<u64>,
    pub folder_rename: Option<(u64, String)>,
    /// Set while a mixed list plays with crossfades that the setting does not have, so the next
    /// playback from elsewhere brings the setting back.
    mixed_fade: bool,
    /// Input text for the import wizard while its dialog is open (`Some` on steps 1–3 and done).
    pub importing: Option<String>,
    /// Current step of the TuneMyMusic-style import wizard.
    pub import_step: ImportStep,
    /// Step-1 platform search query.
    pub import_filter: String,
    pub import_unknown: bool,
    /// The platform currently chosen in the import wizard.
    pub import_source: ImportSource,
    /// Optional Last.fm API key typed in step 2 when Last.fm scrobbling is not connected.
    pub import_lastfm_key: String,
    /// Monotonic counter used to discard stale async import reads or batch results.
    import_seq: u64,
    /// Selected playlists of an active batch import, kept so retry can run them again.
    import_batch: Option<(u64, Vec<crate::import::PendingList>)>,
    /// The playlist just brought in and the songs of it that were not found, while its page
    /// says so, and whether the list of them is open.
    pub imported: Option<(u64, Vec<String>)>,
    /// What a tile's play button asked for, to play once it arrives without leaving the page.
    pub play_when: Option<Target>,
    pub missed_open: bool,
    /// How many songs of the list being brought in have been looked for, out of how many.
    pub import_progress: Option<(usize, usize)>,
    /// The list being brought in: its link, and why it could not be brought in, once that is
    /// known. Its card stands over the window unless it was hidden.
    pub import_run: Option<(String, Option<String>)>,
    /// The list being brought in goes on out of sight, a ring beside the bell on the desktop;
    /// it lands in the library, or its card comes back to say why it could not.
    pub import_hidden: bool,
    /// The result of an import that finished hidden, waiting under the bell to be looked at.
    pub import_report: Option<ImportStep>,
    pub confirm: Option<Confirm>,
    /// The room the downloads take on disk.
    pub saved_bytes: u64,
    /// The widths the user gave the side panels.
    pub left_width: f32,
    pub right_width: f32,
    /// The handle being dragged: which one, where the pointer took it and the width it had.
    resizing: Option<(Side, f32, f32)>,
    /// What the page's tracks are ordered by; their own order while it is nothing.
    pub page_sort: Option<TableSort>,
    /// The playlist whose "find something" section is open, and what was typed into it.
    pub playlist_find: Option<u64>,
    pub playlist_find_query: String,
    /// The query the find section searched for last, what it found, and the query waiting for
    /// its pause to end. Kept apart from the search page's own results.
    pub playlist_find_submitted: Option<String>,
    pub playlist_find_found: Vec<Track>,
    pub playlist_find_due: Option<(String, Instant)>,
    /// The find section was shut by its close button, which hides an empty playlist's section too.
    pub playlist_find_shut: bool,
    /// The phone's sheet of songs to add: Suggested (0), Liked Songs (1) or Recently played (2).
    pub playlist_find_tab: u8,
    /// The menu of the orders a page's tracks can take is open.
    pub sort_open: bool,
    /// The widths the page's track table drew its columns at.
    pub shown_widths: ShownWidths,
    /// The row of a page's tracks that is selected: its id, as its row names it.
    pub selected_row: Option<String>,
    /// The rows a phone's select mode has picked, by id; `None` when the page is not selecting.
    pub selecting: Option<Vec<String>>,
    /// The "Add to playlist" sheet is open over a phone's select mode.
    pub picking_playlist: bool,
    /// The phone's playlist page is in edit mode: its songs can be reordered and removed.
    pub editing_playlist: bool,
    /// The column boundary or header being dragged.
    column_drag: Option<ColumnDrag>,
    /// The row whose menu of actions is open.
    pub menu: Option<String>,
    pub equalizer_open: bool,
    pub equalizer: EqualizerValues,
    /// The band last moved: its name is lit and its point marked on the curve.
    pub equalizer_band: Option<usize>,
    pub artwork: HashMap<String, RasterImage>,
    /// Where the page's song list began against its scroll area at the last layout, and the
    /// area's height: a long list builds only the rows around what is in view.
    pub track_window: Option<(f32, f32)>,
    /// The page's actions have scrolled away under its top, where its bar now stands.
    pub page_stuck: bool,
    /// The covers held, oldest first, so a long session lets the ones it saw first go.
    artwork_order: VecDeque<String>,
    /// The color each cover lends to a card, by the cover's address.
    pub tints: HashMap<String, Color>,
    /// The engine's last reading of where the song is, in seconds, and when it came: it reads
    /// every quarter second, and the lyrics' fill moves between.
    heard: (f64, Instant),
    /// Each picture's width and height in pixels, by its address, while it is held.
    pub picture_sizes: HashMap<String, (u32, u32)>,
    /// The track whose share card is open, and whether its link was just copied.
    pub sharing: Option<Track>,
    /// The picture sheet of a playlist's cover on the phone, open for the list it is of.
    pub cover_menu: Option<PictureFor>,
    /// The picture viewer the phone opens full screen from a cover or avatar, for the list or profile it is of.
    pub cover_view: Option<PictureFor>,
    pub copied: bool,
    /// Whether the open share card carries the lines being sung instead of the sleeve.
    pub share_lyrics: bool,
    /// Text for the system's share sheet; the window hands it to the platform.
    pub share_out: Option<String>,
    /// The playlist whose link was just copied, while its page says so, and the one whose
    /// songs were, as text for another app.
    pub list_copied: Option<u64>,
    pub list_exported: Option<u64>,
    /// Text on its way to the clipboard; the window takes it.
    pub copy: Option<String>,
    /// A field targeted by an explicit user paste request; never read on a timer.
    pub paste: Option<String>,
    /// Covers already asked for, arrived or not.
    covers: HashSet<String>,
    /// The covers asked for that could not be had.
    missing_covers: HashSet<String>,
    /// The artists whose genres are on their way from MusicBrainz, by `crate::wrapped::artist_key`.
    genres_pending: HashSet<String>,
    /// The songs the open Wrapped can sound, from its own report; None while it is closed.
    wrapped_songs: Option<Vec<Track>>,
    /// The tracks kept on disk, newest first, and the ids on their way there.
    pub saved: Vec<Track>,
    downloads_revision: u64,
    pub saving: HashSet<String>,
    /// Why the last track asked for could not be kept.
    pub save_error: Option<String>,
    /// The devices there are to play through, the one chosen (none for the system's own),
    /// and whether their list is open.
    /// What sounds right now, in the engine's four bands; silence while nothing plays.
    pub levels: [f32; surco_audio::meter::BANDS],
    /// What the catalog offers after a track that was heard, by that track's id; empty
    /// while the answer is on its way.
    /// The catalog's picks for the home page: a mix out of what goes with what the user
    /// plays, what goes with each of the first seeds, and artists and albums to open.
    pub mix: Vec<Track>,
    pub because: Vec<(Track, Vec<Track>)>,
    pub picked_artists: Vec<ArtistRef>,
    /// The artists played most, each with their page.
    pub favorite_artists: Vec<ArtistRef>,
    pub picked_albums: Vec<AlbumRef>,
    /// What goes with the latest plays: today's picks.
    pub recent_picks: Vec<Track>,
    /// For the fans of each of the artists played most, albums of artists like them.
    pub fans_of: Vec<(ArtistRef, Vec<AlbumRef>)>,
    /// The artist played most, with the releases of theirs the user does not keep.
    pub more_of: Option<(ArtistRef, Vec<AlbumRef>)>,
    /// The artists the picks were last asked for.
    picked_for: Option<Vec<String>>,
    /// Which of the picks, the tracks, the artists and the albums, are on their way.
    pub picks_coming: [bool; 3],
    /// The offer to bring music in stands over the window, as it does at a first start.
    pub welcome: bool,
    /// The lyrics of what plays in the app's language: whose, into which language, and them.
    pub translation: Option<(String, String, Translation)>,
    /// What goes with the playlist last opened.
    pub suggested: Option<Suggested>,
    /// The versions published and what each says of itself; none while they are asked for.
    pub patches: Option<Result<Vec<Patch>, String>>,
    patches_asked: bool,
    clip: Option<(String, ClipLoad)>,
    clip_request: u64,
    missing_clips: VecDeque<String>,
    /// Who the artist of what plays is, asked by their name as the track writes it:
    /// nobody yet while they are looked for, and still nobody when the catalog knows none.
    pub about: Option<(String, Option<Known>)>,
    /// The music videos of the artist of what plays, by the name `about` asked for.
    pub about_videos: Option<(String, Vec<Track>)>,
    /// One lookup for the detail page at a time, independent of the playback panel.
    artist_page_about_pending: Option<String>,
    /// Recently fetched descriptions (including misses), keyed by catalog id.
    artist_page_about: VecDeque<(String, Option<String>)>,
    /// A later version of the app, and how far taking it in has got.
    pub update: Option<Release>,
    /// The streams the last few tracks were fetched from, by their ids, the latest last.
    formats: Vec<(String, String)>,
    pub updating: Updating,
    /// The later version is still to be said over the window: its card there has been
    /// neither closed nor followed.
    pub update_toast: bool,
    /// The later version is in place and is to be started in this one's stead; the window
    /// takes it.
    pub restart: bool,
    /// How many of the news were still to be looked at when their page was opened.
    pub news_fresh: usize,
    /// An address on its way to the browser; the window takes it.
    pub open_url: Option<String>,
    /// What plays fills the window: its video, or its cover.
    pub cinema: bool,
    /// Explicit song-to-video switch. Unlike enlarging a Canvas, this selects the video's audio.
    pub cinema_rendition: bool,
    /// The song whose video's own sound plays in its place.
    swapped: Option<Track>,
    /// Keep the original identity until its return is acknowledged by the player watch.
    restoring_song: bool,
    /// The lyrics asked for, with the track they belong to.
    pub lyrics: Option<(String, Lyrics)>,
    /// The line the list was last scrolled to.
    lyric_shown: Option<usize>,
    /// How far the rows of the lyrics still trail the list's last jump to the line being sung.
    lyric_glide: ScalarSpring,
    /// How far the player's lyric card has slid its lines up, so the one being sung rests second.
    lyric_card: ScalarSpring,
    /// Whether the card was on screen at the last layout; one that appears is in place at once.
    lyric_card_shown: bool,
    /// Consumed by the Host before following the new track's first timed line.
    pub(crate) lyrics_scroll_reset: bool,
    pub outputs: Vec<AudioOutputDevice>,
    pub outputs_loading: bool,
    pub outputs_error: Option<String>,
    pub output_notice: Option<String>,
    pub output: Option<String>,
    pub output_open: bool,
    /// The playback bar's menu of where it sounds.
    pub device_open: bool,
    /// The sleep timer's menu.
    pub sleep_open: bool,
    /// The category of the SponsorBlock segment last jumped over, and when.
    pub skip_notice: Option<(String, Instant)>,
    /// The song being listened to, and how long it really has been.
    listening: Option<Listening>,
    /// The stretch Replay looks over.
    pub replay_period: crate::replay::Period,
    /// Replay told as a story: the step on screen, since when, and whether it is held.
    pub replay_story: Option<Story>,
    replay_story_data: Option<Arc<crate::replay::StoryData>>,
    /// How many times the faces of the artists heard most have been dealt, the one in front
    /// sent behind the rest; between whole turns it is on its way.
    replay_deck: ScalarTransition,
    /// What played before the story, to go back to when it ends: the list from its track on,
    /// where it was, and whether it sounded.
    story_return: Option<(Vec<Track>, f64, bool)>,
    /// The song the story plays a moment of, and whether its chorus was gone to yet.
    story_moment: Option<(String, bool)>,
    /// The Last.fm and ListenBrainz accounts signed in to, kept apart from the collection
    /// that travels to another device: they are credentials.
    pub scrobbling: crate::scrobble::Accounts,
    pub scrobble_form: ScrobbleForm,
    /// The service whose sign-in dialog is open, if any.
    pub scrobble_open: Option<crate::scrobble::Service>,
    /// The phone's choice sheet for the setting whose select id this is, if it is open.
    pub settings_choice: Option<String>,
    /// How loud what the microphone hears is, and for how long it has, while it listens.
    pub hearing: Option<(f32, f32)>,
    /// The song last named, none when it was not known, or why it could not be asked.
    pub recognized: Option<Result<Option<crate::recognize::Recognized>, String>>,
    /// The room listened in together, while in one; and what is typed for it.
    pub room: Option<crate::room::RoomView>,
    pub room_code: String,
    pub room_chat: String,
    pub room_error: Option<String>,
    /// Whether a room was asked for and not left: what a room says after it is left is not news.
    room_wanted: bool,
    /// The card that shows the room's code to invite others with is open.
    pub room_invite: bool,
}

/// How many songs named by the microphone are remembered.
const RECOGNIZED_KEPT: usize = 30;

/// What is being typed to sign in to a service, and how it went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrobbleForm {
    pub token: String,
    pub key: String,
    pub secret: String,
    pub user: String,
    pub password: String,
    /// Which service is being signed in to.
    pub busy: Option<crate::scrobble::Service>,
    pub error: Option<String>,
}

/// A song as it is listened to, until another takes its place.
#[derive(Clone, Debug)]
struct Listening {
    track: Track,
    /// When it started, in seconds since 1970.
    at: i64,
    /// Seconds it really played, paused time left out.
    heard: f64,
    /// Whether it went to Last.fm and ListenBrainz.
    sent: bool,
    /// Since when it has been playing, while it is.
    since: Option<Instant>,
    /// Whether it already counts as played, as the last of the plays.
    counted: bool,
    position: f64,
}

/// The most plays kept: years of listening, at a few hundred kilobytes.
const PLAYS_KEPT: usize = 5_000;

/// How many covers a session holds, a few tens of megabytes of them.
const ARTWORK_KEPT: usize = 400;

/// One request per cover, however many rows show it and however often it comes up.
// shortcut: covers come at `COVER_SIDE` whatever their place; ask for the size on screen
// when the bytes matter.
fn cover_requests<'a>(
    asked: &mut HashSet<String>,
    kept: &mut VecDeque<String>,
    urls: impl IntoIterator<Item = &'a Option<String>>,
) -> Vec<Command> {
    let mut commands = Vec::new();
    for url in urls.into_iter().flatten() {
        if !asked.contains(url) {
            asked.insert(url.clone());
            commands.push(Command::FetchArtwork(url.clone()));
        } else if let Some(at) = kept.iter().position(|known| known == url) {
            // Asked for again, it is in use: the covers let go first are the ones no page wants,
            // not the oldest, which may be on screen and would come and go.
            if let Some(again) = kept.remove(at) {
                kept.push_back(again);
            }
        }
    }
    commands
}

/// The action a control of the top bar or of the closed panel's strip stands for, under
/// the id the rest of the app knows it by: `nav:search` is the search, `nav:home` home.
fn desktop_alias(action: &UiAction) -> Option<UiAction> {
    let alias = |id: &str| match id {
        "nav:search" => Some("search"),
        "nav:search:clear" => Some("search-clear"),
        "nav:home" => Some("home"),
        "nav:browse" => Some("browse"),
        "panel-peek" => Some("toggle-panel-open"),
        "library-rail:expand" => Some("toggle-library-open"),
        "library-rail:create" => Some("playlist-new"),
        // The panel of what plays has the bar's own controls; its ids are its own.
        "panel-like" => Some("like"),
        "panel-cinema" => Some("cinema"),
        "panel-share" | "panel-go:share" => Some("now-share"),
        "panel-go:album" => Some("now-album"),
        "panel-go:artist" => Some("now-artist"),
        // The phone player's line being sung opens the whole lyrics, as their button does.
        "sung-line" => Some("lyrics"),
        _ => None,
    };
    match action {
        UiAction::Clicked { id } => alias(id).map(|id| UiAction::Clicked { id: id.into() }),
        UiAction::InputChanged { id, value } => alias(id).map(|id| UiAction::InputChanged {
            id: id.into(),
            value: value.clone(),
        }),
        UiAction::Submitted { id, value } => alias(id).map(|id| UiAction::Submitted {
            id: id.into(),
            value: value.clone(),
        }),
        _ => None,
    }
}

/// Whether the keyboard at `id` keeps the recent searches dropped down: the desktop's field,
/// a row, or its options' dots and menu, whose ids all carry the row's.
pub fn keeps_recent_searches(id: &str) -> bool {
    id == "nav:search" || id.contains("recent-search")
}

/// Where a name that reaches `reach` past its room stands `elapsed` after it showed, as
/// Spotify's: still a while, along to its end at an even pace, still again, and back.
pub fn marquee(elapsed: Duration, reach: f32) -> f32 {
    let travel = reach / MARQUEE_SPEED;
    let pause = MARQUEE_PAUSE.as_secs_f32();
    let at = elapsed.as_secs_f32() % (2.0 * (pause + travel));
    if at < pause {
        0.0
    } else if at < pause + travel {
        (at - pause) * MARQUEE_SPEED
    } else if at < 2.0 * pause + travel {
        reach
    } else {
        reach - (at - 2.0 * pause - travel) * MARQUEE_SPEED
    }
}

/// How fast a long name slides, in points a second, and how long it rests at either end.
const MARQUEE_SPEED: f32 = 30.0;
const MARQUEE_PAUSE: Duration = Duration::from_millis(2500);

/// How long the home's wash takes to change colour, and how strong it is at the top.
const WASH_FADE: Duration = Duration::from_millis(1000);
const WASH_ALPHA: u8 = 150;

/// `a` taken `share` of the way to `b`, alpha and all.
pub fn blend(a: Color, b: Color, share: f32) -> Color {
    let share = share.clamp(0.0, 1.0);
    let channel =
        |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Color::rgba(
        channel(a.r, b.r),
        channel(a.g, b.g),
        channel(a.b, b.b),
        channel(a.a, b.a),
    )
}

fn covers_of(tracks: &[Track]) -> impl Iterator<Item = &Option<String>> {
    tracks.iter().map(|track| &track.artwork_url)
}

/// The link that shares a track: the catalog's own address for it, which opens for
/// anyone, and which the search box here takes for the track itself.
pub fn share_link(track: &Track) -> String {
    format!("https://music.youtube.com/watch?v={}", track.id)
}

/// The id of the track a link shares: the catalog's address for it in any of its forms,
/// or the app's own `surco://cancion/<id>`. Anything else is not a link: a search.
pub fn shared_song(text: &str) -> Option<&str> {
    let text = text.trim();
    let watched = [
        "https://music.youtube.com/watch?",
        "https://www.youtube.com/watch?",
        "https://youtube.com/watch?",
    ];
    let id = match watched
        .iter()
        .find_map(|address| text.strip_prefix(address))
    {
        Some(asked) => asked.split('&').find_map(|pair| pair.strip_prefix("v="))?,
        None => ["surco://cancion/", "https://youtu.be/"]
            .iter()
            .find_map(|address| text.strip_prefix(address))?,
    };
    let id = id.split(['/', '?', '&', '#']).next()?;
    (!id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(id)
}

/// The most tracks a shared playlist brings.
const SHARED_LIST_MOST: usize = 300;
/// What a playlist's name keeps as it is inside a link.
const LINK_NAME: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.');

/// The link that shares a playlist. It carries the playlist itself, its name and the ids
/// of its tracks, so opening it needs no account and no server: whoever pastes it into the
/// search box gets a copy.
pub fn list_link(playlist: &Playlist) -> String {
    let ids: Vec<&str> = playlist
        .tracks
        .iter()
        .map(|track| track.id.as_str())
        .collect();
    format!(
        "surco://lista/{}?nombre={}",
        ids.join(","),
        percent_encoding::utf8_percent_encode(&playlist.name, LINK_NAME)
    )
}

/// What the id of a link in a release's notes begins with.
pub const RELEASE_LINK: &str = "release-link:";

/// The name and the track ids a playlist's link carries. Anything else is not such a link.
pub fn shared_list(text: &str) -> Option<(String, Vec<String>)> {
    let rest = text.trim().strip_prefix("surco://lista/")?;
    let (ids, query) = rest.split_once('?').unwrap_or((rest, ""));
    let valid = |id: &&str| {
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    let ids: Vec<String> = ids
        .split(',')
        .filter(valid)
        .take(SHARED_LIST_MOST)
        .map(str::to_owned)
        .collect();
    let name = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("nombre="))?;
    let name = percent_encoding::percent_decode_str(name)
        .decode_utf8()
        .ok()?
        .trim()
        .to_owned();
    (!ids.is_empty() && !name.is_empty()).then_some((name, ids))
}

/// The side every cover is fetched at: a phone draws its rows and shelves at three pixels a
/// point, and the catalog lists most covers at 60 or 120. The UI decodes each at the size it is drawn.
pub const COVER_SIDE: u32 = 544;

/// A cover's address at the size a large picture needs: a phone's player is 380 points wide.
/// The address a cover's blurred backdrop is asked for and kept under, among the covers.
pub fn backdrop_key(url: &str) -> String {
    format!("{url}{BACKDROP}")
}

/// The cover a backdrop's address blurs, if it is one.
pub fn backdrop_of_key(url: &str) -> Option<&str> {
    url.strip_suffix(BACKDROP)
}

const BACKDROP: &str = "#backdrop";

pub fn large_cover(url: &str) -> String {
    cover_at(url, 1200)
}

/// A cover's address at `side` pixels or more. The catalog's addresses end in the size they were
/// listed at (`=w120-h120-…`, `=s120-…`): a smaller one is scaled up to `side`, keeping its
/// shape. Any other address is returned as it is.
pub fn cover_at(url: &str, side: u32) -> String {
    fn number(text: &str) -> Option<(u32, &str)> {
        let end = text
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len());
        text[..end]
            .parse()
            .ok()
            .filter(|number| *number > 0)
            .map(|number| (number, &text[end..]))
    }
    let sized = || {
        let (head, tail) = url.rsplit_once('=')?;
        // The size closes the path; an `=` in a query or before another segment is something else.
        if head.contains('?') || tail.contains(['/', '?', '#']) {
            return None;
        }
        if let Some((listed, rest)) = tail.strip_prefix('s').and_then(number) {
            return Some(format!("{head}=s{}{rest}", listed.max(side)));
        }
        let (width, rest) = number(tail.strip_prefix('w')?)?;
        let (height, rest) = number(rest.strip_prefix("-h")?)?;
        let scale = (f64::from(side) / f64::from(width.max(height))).max(1.0);
        let grown = |listed: u32| (f64::from(listed) * scale).round() as u32;
        Some(format!("{head}=w{}-h{}{rest}", grown(width), grown(height)))
    };
    sized().unwrap_or_else(|| url.to_owned())
}

/// Where a track's artist lives: by link when the catalog gave one, by name otherwise.
fn artist_of(track: &Track) -> Target {
    track
        .artist_id
        .clone()
        .map_or_else(|| Target::ArtistNamed(track.artist.clone()), Target::Artist)
}

/// The equaliser's range, each side of zero.
pub const EQUALIZER_DB: f32 = 12.0;

/// The equaliser's ready-made curves: the id after `equalizer-preset:`, the name, and the bands.
/// Each leaves the preamp as it is.
pub const EQUALIZER_PRESETS: [(&str, Label, [f32; 10]); 6] = [
    ("flat", Label("state-preset-flat"), [0.0; 10]),
    (
        "bass",
        Label("state-preset-bass"),
        [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    (
        "voice",
        Label("state-preset-voice"),
        [-3.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0, 2.0, 0.0, -1.0],
    ),
    (
        "treble",
        Label("state-preset-treble"),
        [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0],
    ),
    (
        "acoustic",
        Label("state-preset-acoustic"),
        [4.0, 3.0, 2.0, 1.0, 1.0, 1.0, 2.0, 3.0, 3.0, 2.0],
    ),
    (
        "electronic",
        Label("state-preset-electronic"),
        [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 2.0, 4.0, 5.0],
    ),
];

/// The ready-made curve the bands are set to, by its id and name, if they are one.
pub fn equalizer_preset(values: EqualizerValues) -> Option<(&'static str, &'static str)> {
    EQUALIZER_PRESETS
        .iter()
        .find(|(_, _, bands)| *bands == values.bands_db)
        .map(|(key, name, _)| (*key, name.text()))
}

/// The equaliser as it is kept between runs: the preamp and then each band.
pub fn equalizer_text(values: EqualizerValues) -> String {
    let gains = std::iter::once(values.preamp_db).chain(values.bands_db);
    gains
        .map(|gain| gain.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

pub fn equalizer_from(text: &str) -> Option<EqualizerValues> {
    let gains: Vec<f32> = text
        .split(',')
        .map(|gain| gain.parse().ok().filter(|gain: &f32| gain.is_finite()))
        .collect::<Option<_>>()?;
    let (preamp_db, bands) = gains.split_first()?;
    Some(EqualizerValues {
        preamp_db: *preamp_db,
        bands_db: bands.try_into().ok()?,
    })
}

impl Default for State {
    fn default() -> Self {
        Self {
            mobile: cfg!(target_os = "ios"),
            caption: (0.0, 0.0),
            mobile_search: false,
            query: String::new(),
            submitted: None,
            searching: false,
            search_due: None,
            search_filter: SearchFilter::All,
            desktop_discography: HashMap::new(),
            found: Found::default(),
            search_error: None,
            page: Page::Search,
            history: Vec::new(),
            ahead: Vec::new(),
            player: PlayerView::default(),
            seek_preview: None,
            volume: 0.8,
            page_search: String::new(),
            page_searching: false,
            page_search_slide: ScalarTransition::new(0.0, Instant::now()),
            library_search_slide: ScalarTransition::new(0.0, Instant::now()),
            focus: None,
            library_open: true,
            library_wide: false,
            library_slide: ScalarTransition::new(1.0, Instant::now()),
            panel_open: true,
            panel_slide: ScalarTransition::new(1.0, Instant::now()),
            quick_hovered: None,
            wash_from: Color::rgba(0, 0, 0, 0),
            wash: ScalarTransition::new(1.0, Instant::now()),
            motion: false,
            tv: false,
            tv_focused: None,
            tv_transport: None,
            tv_in_player: false,
            output_latency: 0.0,
            tv_lyrics_hidden: false,
            tv_up_next: false,
            tv_shown: None,
            tv_library: None,
            tv_resting: None,
            tv_scrolled: false,
            queue_open: false,
            activity_open: false,
            collection: Collection::default(),
            playlist_revision: 0,
            profile: Profile::default(),
            account_open: false,
            page_more_open: false,
            clip_ready: None,
            title_reach: None,
            handoff: None,
            cropping: None,
            onboarding: None,
            wide: false,
            panel_more_open: false,
            profile_draft: None,
            filter: Filter::All,
            library_search: String::new(),
            library_searching: false,
            library_menu: false,
            settings: Settings::default(),
            creating: None,
            create_menu_open: false,
            playlist_edit: None,
            playlist_edit_error: false,
            playlist_description_error: false,
            confirm_delete: None,
            open_folders: Vec::new(),
            folder_rename: None,
            mixed_fade: false,
            importing: None,
            import_step: ImportStep::default(),
            import_filter: String::new(),
            import_unknown: false,
            import_source: ImportSource::default(),
            import_lastfm_key: String::new(),
            import_seq: 0,
            import_batch: None,
            imported: None,
            play_when: None,
            missed_open: false,
            import_progress: None,
            import_run: None,
            import_hidden: false,
            import_report: None,
            confirm: None,
            saved_bytes: 0,
            left_width: Side::Left.limits().default,
            right_width: Side::Right.limits().default,
            resizing: None,
            menu: None,
            equalizer_open: false,
            equalizer: EqualizerValues::FLAT,
            equalizer_band: None,
            artwork: HashMap::new(),
            track_window: None,
            page_stuck: false,
            artwork_order: VecDeque::new(),
            tints: HashMap::new(),
            heard: (0.0, Instant::now()),
            picture_sizes: HashMap::new(),
            sharing: None,
            cover_menu: None,
            cover_view: None,
            copied: false,
            share_lyrics: false,
            share_out: None,
            list_copied: None,
            list_exported: None,
            copy: None,
            paste: None,
            covers: HashSet::new(),
            missing_covers: HashSet::new(),
            genres_pending: HashSet::new(),
            wrapped_songs: None,
            saved: Vec::new(),
            downloads_revision: 0,
            saving: HashSet::new(),
            save_error: None,
            levels: [0.0; surco_audio::meter::BANDS],
            mix: Vec::new(),
            because: Vec::new(),
            picked_artists: Vec::new(),
            favorite_artists: Vec::new(),
            picked_albums: Vec::new(),
            recent_picks: Vec::new(),
            fans_of: Vec::new(),
            more_of: None,
            picked_for: None,
            picks_coming: [false; 3],
            welcome: false,
            search_focused: false,
            panel_scrolled: false,
            translation: None,
            suggested: None,
            patches: None,
            patches_asked: false,
            clip: None,
            clip_request: 0,
            missing_clips: VecDeque::new(),
            about: None,
            about_videos: None,
            artist_page_about_pending: None,
            artist_page_about: VecDeque::new(),
            update: None,
            formats: Vec::new(),
            updating: Updating::Idle,
            update_toast: false,
            restart: false,
            news_fresh: 0,
            open_url: None,
            cinema: false,
            cinema_rendition: false,
            swapped: None,
            restoring_song: false,
            page_sort: None,
            playlist_find: None,
            playlist_find_query: String::new(),
            playlist_find_submitted: None,
            playlist_find_found: Vec::new(),
            playlist_find_due: None,
            playlist_find_shut: false,
            playlist_find_tab: 0,
            sort_open: false,
            shown_widths: ShownWidths::default(),
            selected_row: None,
            selecting: None,
            picking_playlist: false,
            editing_playlist: false,
            column_drag: None,
            lyrics: None,
            lyric_shown: None,
            lyric_glide: ScalarSpring::new(0.0, Instant::now())
                .motion(SpringMotion::settling_in(LYRIC_GLIDE)),
            lyric_card: ScalarSpring::new(0.0, Instant::now())
                .motion(SpringMotion::settling_in(LYRIC_GLIDE)),
            lyric_card_shown: false,
            lyrics_scroll_reset: false,
            outputs: Vec::new(),
            outputs_loading: false,
            outputs_error: None,
            output_notice: None,
            output: None,
            output_open: false,
            device_open: false,
            sleep_open: false,
            skip_notice: None,
            listening: None,
            replay_period: crate::replay::Period::default(),
            replay_story: None,
            replay_story_data: None,
            replay_deck: ScalarTransition::new(0.0, Instant::now()),
            story_return: None,
            story_moment: None,
            scrobbling: crate::scrobble::Accounts::default(),
            scrobble_form: ScrobbleForm::default(),
            scrobble_open: None,
            settings_choice: None,
            hearing: None,
            recognized: None,
            room: None,
            room_code: String::new(),
            room_chat: String::new(),
            room_error: None,
            room_wanted: false,
            room_invite: false,
        }
    }
}

impl State {
    pub fn current(&self) -> Option<&Track> {
        self.song()
    }

    /// Share of the track that has played, following the thumb while it is dragged.
    pub fn progress(&self) -> f32 {
        let player = &self.player;
        self.seek_preview.unwrap_or_else(|| {
            if player.duration > 0.0 {
                (player.position / player.duration).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        })
    }

    pub fn search(&mut self) -> Vec<Command> {
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            return Vec::new();
        }
        self.search_due = None;
        if self.mobile {
            self.mobile_search = true;
        }
        // A link to a track is not searched for: it opens the track it shares.
        if let Some(id) = shared_song(&query) {
            return self.open(Target::Song(id.to_owned()));
        }
        // Nor is a playlist's: it is brought in as a copy.
        if let Some((name, ids)) = shared_list(&query) {
            return self.open(Target::List { name, ids });
        }
        // And so is a list of another app's.
        if transfer::source(&query).is_some() {
            return self.bring_in(query);
        }
        if !query.contains("://") {
            self.collection.searched(Searched::Query(query.clone()));
        }
        self.find(query)
    }

    /// Asks the catalog for `query`, whose answer the search page waits for.
    fn find(&mut self, query: String) -> Vec<Command> {
        self.submitted = Some(query.clone());
        self.searching = true;
        self.search_error = None;
        if self.page != Page::Search {
            // The order and the search of the page left are not the results'.
            if self.page_searching {
                self.search_page(false);
            }
            (self.page_sort, self.sort_open, self.track_window) = (None, false, None);
            self.selected_row = None;
            self.selecting = None;
            self.editing_playlist = false;
            self.picking_playlist = false;
            self.cover_view = None;
        }
        self.page = Page::Search;
        self.history.clear();
        self.ahead.clear();
        vec![Command::Search(query)]
    }

    /// Matching artists, albums, and tracks already in the user's library (followed artists,
    /// saved albums, liked songs, playlists, and offline downloads).
    fn local_search_results(&self, query: &str) -> Found {
        use surco_core::search::{match_score, rank_found};
        const MIN_SCORE: f32 = 420.0;

        let mut local = Found::default();
        for entry in self.collection.kept.iter().chain(&self.collection.recent) {
            match entry {
                Entry::Artist(artist) if match_score(query, &artist.name) >= MIN_SCORE => {
                    local.artists.push(artist.clone());
                }
                Entry::Album(album) => {
                    let s = match_score(query, &album.title).max(
                        album.artist.as_deref().map_or(0.0, |a| {
                            match_score(query, &format!("{} {a}", album.title)) * 0.92
                        }),
                    );
                    if s >= MIN_SCORE {
                        local.albums.push(album.clone());
                    }
                }
                _ => {}
            }
        }
        let all_tracks = self.collection.liked.iter().chain(&self.saved).chain(
            self.collection
                .playlists
                .iter()
                .flat_map(|p| p.tracks.iter()),
        );
        for track in all_tracks {
            let s = match_score(query, &track.title)
                .max(match_score(query, &track.artist) * 0.88)
                .max(match_score(query, &format!("{} {}", track.title, track.artist)) * 0.95);
            if s >= MIN_SCORE {
                local.tracks.push(track.clone());
            }
        }
        rank_found(query, &mut local, &[]);
        local
    }

    /// Blends strong matches from the user's own library into remote search results so
    /// followed artists, liked songs, and offline tracks surface like Spotify's unified search.
    fn blend_local_search(&mut self, query: &str) {
        let local = self.local_search_results(query);
        if local.artists.is_empty() && local.tracks.is_empty() && local.albums.is_empty() {
            return;
        }
        self.found.artists.extend(local.artists);
        self.found.tracks.extend(local.tracks);
        self.found.albums.extend(local.albums);
        surco_core::search::rank_found(query, &mut self.found, &[]);
    }

    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn previous_page(&self) -> Option<&Page> {
        self.history.last()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.ahead.is_empty()
    }

    /// The page being shown as something the library can keep.
    fn page_entry(&self) -> Option<Entry> {
        match &self.page {
            Page::Album(album) => Some(Entry::Album(AlbumRef {
                id: album.id.clone(),
                title: album.title.clone(),
                artist: Some(album.artist.clone()),
                year: album.year.clone(),
                artwork_url: album.artwork_url.clone(),
            })),
            Page::Artist(artist) => Some(Entry::Artist(ArtistRef {
                id: artist.id.clone(),
                name: artist.name.clone(),
                subscribers: artist.subscribers.clone(),
                artwork_url: artist.artwork_url.clone(),
            })),
            _ => None,
        }
    }

    /// Whether the page being shown is in the library.
    pub fn keeps_page(&self) -> bool {
        self.page_entry()
            .is_some_and(|entry| self.collection.keeps(&entry))
    }

    /// The covers of the tracks the page being shown lists.
    fn page_covers(&mut self) -> Vec<Command> {
        if let Page::Playlist(id) = self.page {
            let urls = self
                .collection
                .playlist(id)
                .and_then(Playlist::cover)
                .cloned();
            return cover_requests(&mut self.covers, &mut self.artwork_order, [&urls]);
        }
        let urls: Vec<Option<String>> = self
            .page_tracks()
            .iter()
            .map(|track| track.artwork_url.clone())
            .collect();
        cover_requests(&mut self.covers, &mut self.artwork_order, &urls)
    }

    /// Requests playlist thumbnails as their rows approach the viewport.
    pub fn playlist_row_covers(
        &mut self,
        id: u64,
        indices: impl IntoIterator<Item = usize>,
    ) -> Vec<Command> {
        let Some(playlist) = self.collection.playlist(id) else {
            return Vec::new();
        };
        let urls = indices
            .into_iter()
            .filter_map(|index| playlist.tracks.get(index))
            .map(|track| &track.artwork_url);
        cover_requests(&mut self.covers, &mut self.artwork_order, urls)
    }

    /// Changes when a playlist's tracks or their order change through engine actions.
    pub fn playlist_revision(&self) -> u64 {
        self.playlist_revision
    }

    fn add_playlist_track(&mut self, id: u64, track: Track) {
        if self.collection.add(id, track) {
            self.playlist_revision += 1;
        }
    }

    /// The covers of everything the library and the home page show.
    pub fn collection_covers(&mut self) -> Vec<Command> {
        let urls = self.collection_urls();
        cover_requests(&mut self.covers, &mut self.artwork_order, &urls)
    }

    /// Every cover the library and the home page show: what never scrolls away.
    fn collection_urls(&self) -> Vec<Option<String>> {
        let collection = &self.collection;
        // A list's picture is asked for with the library, not only once its page is opened.
        let firsts = collection
            .playlists
            .iter()
            .flat_map(|playlist| match playlist.grid() {
                Some(grid) => grid.to_vec(),
                None => playlist.cover().into_iter().collect(),
            });
        let searched = collection
            .searches
            .iter()
            .filter_map(|searched| match searched {
                Searched::Query(_) => None,
                Searched::Track { track } => track.artwork_url.as_ref(),
                Searched::Entry(entry) => entry.artwork().as_ref(),
            });
        collection
            .kept
            .iter()
            .chain(&collection.recent)
            .filter_map(|entry| entry.artwork().as_ref())
            .chain(
                collection
                    .playlists
                    .iter()
                    .filter_map(|playlist| playlist.picture.as_ref()),
            )
            .chain(self.profile.picture.as_ref())
            .chain(firsts)
            .chain(searched)
            .cloned()
            .map(Some)
            .collect()
    }

    /// Opens or closes a side panel, which slides to its place.
    fn open_side(&mut self, side: Side, open: bool) {
        let (flag, slide) = match side {
            Side::Left => (&mut self.library_open, &mut self.library_slide),
            Side::Right => (&mut self.panel_open, &mut self.panel_slide),
        };
        *flag = open;
        let travel = Duration::from_millis(MOTION_MOVE_MS);
        slide.retarget_with_motion(
            if open { 1.0 } else { 0.0 },
            Instant::now(),
            travel,
            !self.motion,
        );
    }

    /// What of the account travels: the parts chosen of it, as they are here.
    pub fn bundle(&self, parts: Parts) -> Bundle {
        let collection = &self.collection;
        let part = |sent: bool, tracks: &Vec<Track>| if sent { tracks.clone() } else { Vec::new() };
        Bundle {
            version: handoff::VERSION,
            profile: parts.profile.then(|| self.profile.clone()),
            playlists: if parts.playlists {
                collection.playlists.clone()
            } else {
                Vec::new()
            },
            liked: part(parts.liked, &collection.liked),
            kept: if parts.library {
                collection.kept.clone()
            } else {
                Vec::new()
            },
            heard: part(parts.history, &collection.heard),
            settings: parts.settings.then_some(self.settings),
            equalizer: parts.equalizer.then(|| equalizer_text(self.equalizer)),
            pictures: Vec::new(),
        }
    }

    /// Takes an account from another device in: each part chosen takes the place of what is
    /// here, as bringing one's data is meant to; what was not chosen stays as it was.
    fn take_in(&mut self, bundle: Bundle, parts: Parts) -> Vec<Command> {
        let collection = &mut self.collection;
        if parts.playlists {
            self.playlist_revision += 1;
            collection.playlists.clear();
            // Each goes first: from the last, they keep their order.
            bundle
                .playlists
                .into_iter()
                .rev()
                .for_each(|playlist| collection.adopt(playlist));
        }
        if parts.liked {
            collection.liked = bundle.liked;
        }
        if parts.library {
            collection.kept = bundle.kept;
        }
        if parts.history {
            collection.heard = bundle.heard;
            collection.heard.truncate(HEARD_KEPT);
        }
        let mut commands = Vec::new();
        if let Some(profile) = bundle.profile.filter(|_| parts.profile) {
            self.profile = profile;
        }
        if let Some(settings) = bundle.settings.filter(|_| parts.settings) {
            self.settings = settings;
            if let Some(language) = settings.language {
                crate::i18n::set(language);
            }
            commands.extend([
                Command::Autoplay(settings.autoplay),
                Command::Crossfade(f64::from(settings.crossfade)),
                Command::Quality(settings.quality.bps()),
                Command::Catalog(settings.catalog),
                Command::VideoHeight(settings.video_quality.height()),
                Command::Mono(settings.mono),
                Command::Normalize(settings.normalize),
                Command::Loudness(settings.loudness.offset_db()),
                Command::SponsorBlock(settings.sponsorblock),
                Command::SkipSilence(settings.skip_silence),
                Command::ShuffleOn(settings.shuffle),
            ]);
        }
        if let Some(equalizer) = bundle
            .equalizer
            .as_deref()
            .filter(|_| parts.equalizer)
            .and_then(equalizer_from)
        {
            self.equalizer = equalizer;
            commands.push(Command::Equalizer(equalizer));
        }
        commands.extend(self.collection_covers());
        commands
    }

    /// Opens a handoff link the system opened the app with; any other link is ignored, and so
    /// is the one already open: iOS hands a link that launched the app over twice.
    pub fn open_link(&mut self, link: &str) -> Vec<Command> {
        let link = link.trim();
        if self
            .handoff
            .as_ref()
            .is_some_and(|handoff| handoff.address == link)
        {
            return Vec::new();
        }
        // An iOS scanner's "Type the code" button.
        if link == "surco://handoff/type" {
            if let Some(handoff) = self.handoff.as_mut().filter(|handoff| handoff.receiving) {
                handoff.typing = true;
            }
            return Vec::new();
        }
        if link.starts_with("surco://receive") || link.starts_with("surco://send") {
            return self.receive_from(link);
        }
        Vec::new()
    }

    /// Opens the handoff on what another device serves at `link`, as the code a phone's camera
    /// reads hands it over, and asks for it.
    pub fn receive_from(&mut self, link: &str) -> Vec<Command> {
        // A television's code asks to be sent the account: what goes is chosen here.
        if let Some(to) = handoff::inbox_of(link) {
            self.handoff = Some(Handoff {
                push_to: Some(to),
                ..Handoff::default()
            });
            return vec![Command::StopServing];
        }
        // A phone's inbox closes once what is fetched from the computer is what it takes.
        let inbox = self.handoff.as_ref().is_some_and(|handoff| handoff.inbox);
        self.handoff = Some(Handoff {
            receiving: true,
            address: link.to_owned(),
            ..Handoff::default()
        });
        // On the first run it is the step that brings an account.
        if let Some(onboarding) = self.onboarding.as_mut() {
            onboarding.step = onboarding::Step::Bring;
        }
        let mut commands = self.click("handoff-fetch");
        if inbox {
            commands.insert(0, Command::StopServing);
        }
        commands
    }

    /// The parts a bundle that came has something of.
    fn parts_of(bundle: &Bundle) -> Parts {
        Parts {
            profile: bundle.profile.is_some(),
            playlists: !bundle.playlists.is_empty(),
            liked: !bundle.liked.is_empty(),
            library: !bundle.kept.is_empty(),
            history: !bundle.heard.is_empty(),
            settings: bundle.settings.is_some(),
            equalizer: bundle.equalizer.is_some(),
        }
    }

    /// What the user plays most: what was played again, the most played first.
    /// What was listened to over Replay's stretch, seen from now, in the local time.
    pub fn replay(&self) -> crate::replay::Summary {
        crate::replay::summarize(
            &self.collection.plays,
            self.replay_period,
            chrono::Local::now(),
        )
    }

    /// The listening summary and slide sequence of the open Replay.
    pub fn replay_story_data(&self) -> Option<Arc<crate::replay::StoryData>> {
        self.replay_story_data.clone()
    }

    /// An artist portrait already known to the library or the listener's profile.
    pub fn replay_artist_artwork(&self, track: &Track) -> Option<&str> {
        self.collection
            .artists()
            .map(|(_, artist)| artist)
            .chain(&self.favorite_artists)
            .chain(&self.picked_artists)
            .filter(|artist| {
                track.artist_id.as_ref().is_some_and(|id| id == &artist.id)
                    || artist.name.eq_ignore_ascii_case(&track.artist)
            })
            .find_map(|artist| artist.artwork_url.as_deref())
    }

    /// Interactive mobile slides and reduced motion use manual navigation.
    pub fn replay_story_duration(&self) -> Option<Duration> {
        use crate::replay::Step;
        let step = self
            .replay_story_data
            .as_ref()?
            .steps
            .get(self.replay_story?.step)?;
        if self.mobile
            && (self.settings.reduce_motion
                || matches!(
                    step,
                    Step::TopArtist | Step::Songs | Step::Albums | Step::Artists | Step::Tops
                ))
        {
            return None;
        }
        Some(STORY_STEP)
    }

    pub fn top_tracks(&self) -> Vec<Track> {
        discover::on_repeat(&self.collection.heard, TOP_TRACKS)
    }

    /// Whether the home is shown, with nothing searched.
    pub fn at_home(&self) -> bool {
        self.page == Page::Search && self.submitted.is_none() && !self.searching
    }

    /// Whether something on the page moves by itself, slowly, for as long as it is shown: the
    /// colours of the time of day's mix. Never in a screenshot or under reduced motion.
    pub fn ambient(&self) -> bool {
        self.motion && !self.settings.reduce_motion && self.at_home() && !self.mix.is_empty()
    }

    /// Follows the pointer over the home's quick access: the page's wash takes the colour of
    /// the entry under it, over a second as Spotify's, and gives it back when it leaves. Says
    /// whether that changed.
    pub fn point_at(&mut self, hovered: Option<&str>) -> bool {
        let entry = hovered
            .map(|id| id.strip_prefix("tile-play:").unwrap_or(id))
            .filter(|id| id.starts_with("recent:"))
            .map(str::to_owned);
        if entry == self.quick_hovered {
            return false;
        }
        let now = Instant::now();
        self.wash_from = self.home_wash(now);
        self.quick_hovered = entry;
        self.wash = ScalarTransition::new(0.0, now);
        self.wash.retarget_with_motion(
            1.0,
            now,
            WASH_FADE,
            !self.motion || self.settings.reduce_motion,
        );
        true
    }

    /// The colour washing down from the top of the home at `now`: the cover of the entry
    /// under the pointer, or the first one's while none is.
    pub fn home_wash(&self, now: Instant) -> Color {
        let index = self
            .quick_hovered
            .as_deref()
            .and_then(|id| id.strip_prefix("recent:")?.parse::<usize>().ok())
            .unwrap_or(0);
        let tint = self
            .collection
            .recent
            .get(index)
            .and_then(|entry| entry.artwork().as_ref())
            .and_then(|url| self.tints.get(url));
        let to = tint.map_or(Color::rgba(0, 0, 0, 0), |tint| Color {
            a: WASH_ALPHA,
            ..*tint
        });
        blend(self.wash_from, to, self.wash.value(now))
    }

    /// Puts the panels where a saved session left them, with no travel.
    pub fn restore_sides(&mut self, library_open: bool, panel_open: bool) {
        let now = Instant::now();
        self.library_open = library_open;
        self.library_slide = ScalarTransition::new(if library_open { 1.0 } else { 0.0 }, now);
        self.panel_open = panel_open;
        self.panel_slide = ScalarTransition::new(if panel_open { 1.0 } else { 0.0 }, now);
    }

    /// Whether a side panel, or the page's search, is on its way open or shut.
    pub fn is_sliding(&self, now: Instant) -> bool {
        self.library_slide.is_active(now) || self.panel_slide.is_active(now) || self.page_search_slide.is_active(now) || self.library_search_slide.is_active(now)
            || self.wash.is_active(now)
            || self.lyric_glide.is_active(now.checked_sub(LYRIC_RIPPLE * LYRIC_RIPPLE_ROWS as u32).unwrap_or(now))
            || self.lyric_card.is_active(now)
            // A story's step fills its bar as it is on screen.
            || self.replay_story.is_some_and(|story| {
                !self.mobile || story.paused.is_none()
                    && self.replay_story_duration().is_some_and(|duration| story.at(now) < duration.as_secs_f32())
            })
            || self.replay_deck.is_active(now)
    }

    /// How many turns the artists' faces have been dealt at `now`, part of one while one is on its way.
    pub fn replay_deck(&self, now: Instant) -> f32 {
        self.replay_deck.value(now)
    }

    /// The Wrapped report of the year, from every song heard, with the pictures and genres known.
    pub fn wrapped_report(&self) -> Option<crate::wrapped::WrappedReport> {
        use chrono::Datelike;
        let now = chrono::Local::now();
        let year = match self.replay_period {
            crate::replay::Period::PastYear(year) => year,
            _ => now.year(),
        };
        crate::wrapped::from_history_for_year(
            &self.collection.plays,
            year,
            now,
            &|track: &Track| self.artist_photo(track),
            &self.collection.genres,
        )
    }

    /// Open a single snapshot and prepare its artwork and previews for the viewer.
    pub fn prepare_wrapped(&mut self) -> Option<(crate::wrapped::WrappedReport, Vec<Command>)> {
        let report = self.wrapped_report()?;
        let mut commands = self.begin_wrapped(&report);
        commands.extend(self.genre_requests());
        Some((report, commands))
    }

    /// Prefetch the story's art and register the only tracks its player may preview.
    pub fn begin_wrapped(&mut self, report: &crate::wrapped::WrappedReport) -> Vec<Command> {
        let tracks =
            report
                .first_play
                .iter()
                .map(|first| &first.track)
                .chain(report.top_tracks.iter().map(|ranked| &ranked.item))
                .chain(
                    report
                        .top_artists
                        .iter()
                        .filter_map(|ranked| ranked.preview.as_ref()),
                )
                .chain(
                    report
                        .top_albums
                        .iter()
                        .filter_map(|ranked| ranked.preview.as_ref()),
                )
                .chain(report.genres.iter().flat_map(|genres| {
                    genres.top.iter().filter_map(|genre| genre.preview.as_ref())
                }))
                .chain(
                    report
                        .highlights
                        .most_repeated
                        .iter()
                        .map(|(track, _)| track),
                )
                .collect::<Vec<_>>();
        let urls = tracks
            .iter()
            .map(|track| &track.artwork_url)
            .chain(
                report
                    .top_artists
                    .iter()
                    .map(|ranked| &ranked.item.artwork_url),
            )
            .chain(
                report
                    .top_albums
                    .iter()
                    .map(|ranked| &ranked.item.artwork_url),
            );
        let commands = cover_requests(&mut self.covers, &mut self.artwork_order, urls);
        if self.wrapped_songs.is_none() {
            self.wrapped_songs = Some(tracks.into_iter().cloned().collect());
            if let Some(listening) = &mut self.listening {
                listening.since = None;
            }
            self.story_return = self.current().cloned().map(|current| {
                (
                    std::iter::once(current)
                        .chain(self.player.upcoming.iter().cloned())
                        .collect(),
                    self.player.position,
                    self.player.playing,
                )
            });
        }
        commands
    }

    /// An artist's face: the one kept with the artists followed, else the catalog's.
    fn artist_photo(&self, track: &Track) -> Option<String> {
        self.replay_artist_artwork(track)
            .map(str::to_owned)
            .or_else(|| {
                self.collection
                    .artist_photos
                    .get(&crate::wrapped::artist_key(&track.artist))
                    .cloned()
            })
    }

    /// The genres of the artists heard most this year that are not known yet, asked for once:
    /// the ones on their way are not asked for again.
    fn genre_requests(&mut self) -> Vec<Command> {
        use crate::replay::Period;
        let period = match self.replay_period {
            period @ Period::PastYear(_) => period,
            _ => Period::Year,
        };
        let summary =
            crate::replay::summarize_top(&self.collection.plays, period, chrono::Local::now(), 30);
        let mut names = Vec::new();
        for ranked in &summary.top_artists {
            let key = crate::wrapped::artist_key(&ranked.track.artist);
            if self.collection.genres.contains_key(&key) || !self.genres_pending.insert(key) {
                continue;
            }
            names.push(ranked.track.artist.clone());
        }
        if names.is_empty() {
            Vec::new()
        } else {
            vec![Command::FetchGenres(names)]
        }
    }

    /// The covers Replay shows over the stretch chosen: the songs, the artists and the one on repeat.
    fn replay_covers(&mut self) -> Vec<Command> {
        let data = self.replay_story_data();
        let current;
        let summary = if let Some(data) = &data {
            &data.summary
        } else {
            current = self.replay();
            &current
        };
        let urls: Vec<Option<String>> = summary
            .top_songs
            .iter()
            .chain(&summary.top_artists)
            .map(|ranked| ranked.track.artwork_url.clone())
            .chain(
                summary
                    .top_artists
                    .iter()
                    .map(|ranked| self.replay_artist_artwork(&ranked.track).map(str::to_owned)),
            )
            .chain(
                summary
                    .on_repeat
                    .iter()
                    .map(|(track, _)| track.artwork_url.clone()),
            )
            .chain(
                summary
                    .first_play
                    .iter()
                    .map(|(_, track)| track.artwork_url.clone()),
            )
            .chain(
                summary
                    .top_albums
                    .iter()
                    .map(|ranked| ranked.track.artwork_url.clone()),
            )
            .collect();
        cover_requests(&mut self.covers, &mut self.artwork_order, &urls)
    }

    /// A story's step goes on to the next once it has been on screen its while, unless it is
    /// held; the last stays. The next step's song comes in with it.
    pub fn story_tick(&mut self, now: Instant) -> Vec<Command> {
        let Some(story) = self.replay_story.filter(|story| story.paused.is_none()) else {
            return Vec::new();
        };
        let Some(duration) = self.replay_story_duration() else {
            return Vec::new();
        };
        if story.at(now) >= duration.as_secs_f32()
            && self
                .replay_story_data
                .as_ref()
                .is_some_and(|data| story.step + 1 < data.steps.len())
        {
            self.replay_story = Some(Story::at_step(story.step + 1, now));
            return self.story_sound();
        }
        Vec::new()
    }

    /// The song a step of the story plays a moment of, as Wrapped's do: the song heard most
    /// for most of them, the artist heard most's for theirs, the next songs further on.
    fn story_song(&self) -> Option<Track> {
        use crate::replay::Step;
        let data = self.replay_story_data.as_deref()?;
        let summary = &data.summary;
        let step = *data.steps.get(self.replay_story?.step)?;
        let song = |index: usize| {
            summary
                .top_songs
                .get(index)
                .or(summary.top_songs.first())
                .map(|ranked| ranked.track.clone())
        };
        match step {
            Step::FirstPlay => summary.first_play.as_ref().map(|(_, track)| track.clone()),
            Step::Albums => summary
                .top_albums
                .first()
                .map(|ranked| ranked.track.clone()),
            Step::TopArtist | Step::Artists => summary
                .top_artists
                .first()
                .map(|ranked| ranked.track.clone()),
            Step::Hours => song(1),
            Step::Facts => summary
                .on_repeat
                .as_ref()
                .map(|(track, _)| track.clone())
                .or_else(|| song(2)),
            Step::Intro | Step::Minutes | Step::Songs | Step::Tops => song(0),
        }
    }

    /// The step's song, from its moment, unless it already plays.
    fn story_sound(&mut self) -> Vec<Command> {
        let Some(track) = self.story_song() else {
            return Vec::new();
        };
        if self.current().is_some_and(|current| current.id == track.id) {
            return Vec::new();
        }
        self.story_play(track)
    }

    /// A moment of `track`: a third of the way in until its lyrics say where its chorus is.
    fn story_play(&mut self, track: Track) -> Vec<Command> {
        self.story_moment = Some((track.id.clone(), false));
        let at = crate::replay::moment(track.duration_ms);
        vec![Command::Preview { track, at }]
    }

    /// Once the lyrics of the story's song are in, its chorus is gone to, once.
    fn story_chorus(&mut self) -> Vec<Command> {
        let Some((id, false)) = self.story_moment.clone() else {
            return Vec::new();
        };
        if self.current().is_none_or(|current| current.id != id) {
            return Vec::new();
        }
        let Some(at) = crate::replay::chorus(self.lines()) else {
            return Vec::new();
        };
        self.story_moment = Some((id, true));
        vec![Command::Seek(at)]
    }

    /// Opens the search of the page's tracks, with the keyboard in it, or shuts it and
    /// forgets what it was looking for. Its field grows out of its magnifier and back.
    fn search_page(&mut self, open: bool) {
        self.page_searching = open;
        self.page_search.clear();
        self.focus = open.then(|| "page-query".to_owned());
        let travel = Duration::from_millis(MOTION_MOVE_MS);
        self.page_search_slide.retarget_with_motion(
            if open { 1.0 } else { 0.0 },
            Instant::now(),
            travel,
            !self.motion,
        );
    }

    /// Whether a track is one the page's search is looking for: every track while nothing
    /// is searched, and otherwise those whose title, artist or album holds what was typed,
    /// whatever its case.
    pub fn page_has(&self, track: &Track) -> bool {
        let wanted = self.page_search.trim().to_lowercase();
        Self::matches_page_search(track, &wanted)
    }

    fn matches_page_search(track: &Track, wanted: &str) -> bool {
        let holds = |text: &str| text.to_lowercase().contains(wanted);
        wanted.is_empty()
            || holds(&track.title)
            || holds(&track.artist)
            || track.album.as_deref().is_some_and(holds)
    }

    pub fn is_liked(&self, track_id: &str) -> bool {
        self.collection
            .liked
            .iter()
            .any(|track| track.id == track_id)
    }

    pub fn is_saved(&self, track_id: &str) -> bool {
        self.saved.iter().any(|track| track.id == track_id)
    }

    /// Changes when a library update replaces the list of downloaded songs.
    pub fn downloads_revision(&self) -> u64 {
        self.downloads_revision
    }

    /// Whether every song of a list shown is kept for listening without a network, where the
    /// page is a list that can be: an album, a playlist, a mix or the liked songs.
    pub fn page_downloaded(&self) -> Option<bool> {
        if !matches!(
            self.page,
            Page::Album(_) | Page::Playlist(_) | Page::Mix(_) | Page::Liked
        ) {
            return None;
        }
        let (first, rest) = self.page_tracks().split_first()?;
        if !self.is_saved(&first.id) {
            return Some(false);
        }
        // A few lookups are cheaper than building an index for a small list.
        if rest.len() < 8 || self.saved.len() < 8 {
            return Some(rest.iter().all(|track| self.is_saved(&track.id)));
        }
        let saved: HashSet<&str> = self.saved.iter().map(|track| track.id.as_str()).collect();
        Some(rest.iter().all(|track| saved.contains(track.id.as_str())))
    }

    /// Leaves the current page for another. A page that never loaded is not one to return to.
    fn go(&mut self, page: Page) {
        self.menu = None;
        if self.mobile {
            self.queue_open = false;
        }
        self.list_copied = None;
        self.list_exported = None;
        self.imported = None;
        self.missed_open = false;
        // A search and an order belong to the page they were made on.
        if self.page_searching {
            self.search_page(false);
        }
        (self.page_sort, self.sort_open) = (None, false);
        self.selected_row = None;
        self.selecting = None;
        self.editing_playlist = false;
        self.picking_playlist = false;
        self.cover_view = None;
        if page != Page::Replay {
            self.replay_story = None;
            self.replay_story_data = None;
            self.story_moment = None;
        }
        self.playlist_find = None;
        self.playlist_find_shut = false;
        self.clear_playlist_find();
        self.track_window = None;
        self.page_stuck = false;
        // Opening anything from the library shrinks it back, as Spotify does.
        self.library_wide = false;
        let leaving = std::mem::replace(&mut self.page, page);
        if !matches!(leaving, Page::Loading(_) | Page::Failed(..)) {
            self.history.push(leaving);
        }
        self.ahead.clear();
    }

    pub fn discography_filter(&self, artist: &str) -> Discography {
        self.desktop_discography
            .get(artist)
            .copied()
            .unwrap_or_default()
    }

    /// Capture the identity and order of the loaded shelf when its button is rendered.
    pub fn show_section_action(&self, key: &str) -> Option<String> {
        if self.mobile || self.tv {
            return None;
        }
        self.section(key).map(|section| section.show_action(key))
    }

    fn section(&self, key: &str) -> Option<Section> {
        use SectionItems::*;
        use SectionKind as Kind;

        let (kind, items) = if let Page::Artist(artist) = &self.page {
            if key.strip_prefix("discography:") != Some(artist.id.as_str()) {
                return None;
            }
            let albums: Vec<_> = self
                .discography_filter(&artist.id)
                .releases(artist)
                .map(|(_, album)| album.clone())
                .collect();
            if albums.len() <= DISCOGRAPHY_PREVIEW {
                return None;
            }
            (Kind::Discography(artist.name.clone()), Albums(albums))
        } else if self.at_home() {
            // The UI additionally checks that a Home strip overflows or clips its data.
            match key {
                "mixes" => (
                    Kind::Mixes,
                    Mixes(
                        self.mixes()
                            .into_iter()
                            .filter(|mix| !matches!(mix.kind, MixKind::Moment))
                            .collect(),
                    ),
                ),
                "radios" => (
                    Kind::Radios,
                    Mixes(
                        self.mixes()
                            .into_iter()
                            .filter(|mix| matches!(mix.kind, MixKind::Artist(_)))
                            .collect(),
                    ),
                ),
                "heard" => (Kind::Heard, Tracks(self.collection.heard.clone())),
                "today" => (Kind::Today, Tracks(self.recent_picks.clone())),
                "favorite-artists" => (
                    Kind::FavoriteArtists,
                    Artists(self.favorite_artists.clone()),
                ),
                "picked-artists" => (Kind::PickedArtists, Artists(self.picked_artists.clone())),
                "picked-albums" => (Kind::PickedAlbums, Albums(self.picked_albums.clone())),
                _ => {
                    if let Some((artist, albums)) = self
                        .more_of
                        .as_ref()
                        .filter(|(artist, _)| key == format!("more:{}", artist.id))
                    {
                        (Kind::MoreOf(artist.name.clone()), Albums(albums.clone()))
                    } else {
                        let (_, (artist, albums)) = self.fans_of.iter().take(2).enumerate().find(
                            |(slot, (artist, _))| key == format!("fans:{slot}:{}", artist.id),
                        )?;
                        (Kind::FansOf(artist.name.clone()), Albums(albums.clone()))
                    }
                }
            }
        } else if self.page == Page::Search && self.submitted.is_some() && !self.searching {
            match key {
                "search-songs"
                    if match self.search_filter {
                        SearchFilter::All => self.found.tracks.len() > SEARCH_TOP_SONGS,
                        SearchFilter::Tracks => self.found.tracks.len() > SEARCH_SONGS_PREVIEW,
                        _ => false,
                    } =>
                {
                    (Kind::SearchSongs, Tracks(self.found.tracks.clone()))
                }
                "search-artists"
                    if matches!(
                        self.search_filter,
                        SearchFilter::All | SearchFilter::Artists
                    ) && self.found.artists.len() > SEARCH_CARD_PREVIEW =>
                {
                    (Kind::SearchArtists, Artists(self.found.artists.clone()))
                }
                "search-albums"
                    if matches!(self.search_filter, SearchFilter::All | SearchFilter::Albums)
                        && self.found.albums.len() > SEARCH_CARD_PREVIEW =>
                {
                    (Kind::SearchAlbums, Albums(self.found.albums.clone()))
                }
                _ => return None,
            }
        } else {
            return None;
        };
        let len = match &items {
            Albums(items) => items.len(),
            Artists(items) => items.len(),
            Tracks(items) => items.len(),
            Mixes(items) => items.len(),
        };
        (len > 1).then_some(Section { kind, items })
    }

    fn section_card(&mut self, id: &str, play: bool) -> Vec<Command> {
        let Page::Section(section) = &self.page else {
            return Vec::new();
        };
        let entry = match &section.items {
            SectionItems::Albums(items) => items
                .iter()
                .find(|item| item.id == id)
                .cloned()
                .map(Entry::Album),
            SectionItems::Artists(items) => items
                .iter()
                .find(|item| item.id == id)
                .cloned()
                .map(Entry::Artist),
            SectionItems::Tracks(tracks) => {
                let Some(index) = tracks.iter().position(|track| track.id == id) else {
                    return Vec::new();
                };
                if section.kind == SectionKind::SearchSongs {
                    return Vec::new();
                }
                return if play && self.current().is_some_and(|current| current.id == id) {
                    vec![Command::PlayPause]
                } else {
                    vec![Command::PlayList {
                        tracks: tracks.clone(),
                        index,
                    }]
                };
            }
            SectionItems::Mixes(mixes) => {
                let Some(mix) = mixes.iter().find(|mix| mix.key() == id).cloned() else {
                    return Vec::new();
                };
                if play {
                    // Home's Radio button pauses any playing track in that radio, even at the end.
                    let playing_radio = section.kind == SectionKind::Radios
                        && self.player.playing
                        && self.current().is_some_and(|current| {
                            mix.tracks.iter().any(|track| track.id == current.id)
                        });
                    return if playing_radio || self.plays_from(&mix.tracks) {
                        vec![Command::PlayPause]
                    } else {
                        vec![Command::PlayList {
                            tracks: mix.tracks,
                            index: 0,
                        }]
                    };
                }
                self.go(Page::Mix(mix));
                return Vec::new();
            }
        };
        let Some(entry) = entry else {
            return Vec::new();
        };
        let target = entry.target();
        if section.kind.is_search() {
            self.collection.searched(Searched::Entry(entry));
        }
        if play {
            self.play_when = Some(target.clone());
            vec![Command::Open(target)]
        } else {
            self.open(target)
        }
    }

    fn open(&mut self, target: Target) -> Vec<Command> {
        self.go(Page::Loading(target.clone()));
        vec![Command::Open(target)]
    }

    /// Brings another app's list in by its link, on a card of its own over the page shown:
    /// its songs are looked for one by one, which takes a while.
    fn bring_in(&mut self, link: String) -> Vec<Command> {
        self.import_progress = None;
        self.import_batch = None;
        self.import_run = Some((link.clone(), None));
        self.import_hidden = false;
        vec![Command::Open(Target::Import(link))]
    }

    /// Starts matching one or more confirmed playlists from step 3 of the import wizard.
    fn start_import_batch(&mut self, lists: Vec<crate::import::PendingList>) -> Vec<Command> {
        self.import_seq = self.import_seq.wrapping_add(1);
        let seq = self.import_seq;
        let total_wanted: usize = lists
            .iter()
            .filter(|list| list.ready.is_none())
            .map(|list| list.wanted.len())
            .sum();
        let label = lists
            .first()
            .map(|list| list.name.clone())
            .unwrap_or_else(|| self.import_source.name().to_owned());
        self.importing = None;
        self.import_step = ImportStep::Choose;
        self.import_unknown = false;
        self.import_progress = (total_wanted > 0).then_some((0, total_wanted));
        self.import_run = Some((label, None));
        self.import_batch = Some((seq, lists.clone()));
        self.import_hidden = false;
        vec![Command::ImportBatch { seq, lists }]
    }

    /// Whether a Last.fm API key is already available without asking the user to type one.
    pub fn has_saved_lastfm_key(&self) -> bool {
        self.scrobbling
            .lastfm
            .as_ref()
            .is_some_and(|account| !account.key.trim().is_empty())
            || option_env!("SURCO_LASTFM_API_KEY").is_some_and(|key| !key.trim().is_empty())
    }

    /// The Last.fm API key to use for `user.getLovedTracks`: the connected scrobbling account's
    /// key first, then a build-time key if present, then the key typed in step 2.
    pub fn lastfm_import_key(&self) -> Option<&str> {
        self.scrobbling
            .lastfm
            .as_ref()
            .map(|account| account.key.trim())
            .filter(|key| !key.is_empty())
            .or_else(|| {
                option_env!("SURCO_LASTFM_API_KEY")
                    .map(str::trim)
                    .filter(|key| !key.is_empty())
            })
            .or_else(|| {
                (!self.import_lastfm_key.trim().is_empty()).then_some(self.import_lastfm_key.trim())
            })
    }

    /// The page a click leads to, if it leads to one.
    fn target_of(&self, id: &str) -> Option<Target> {
        let (name, index) = match id.split_once(':') {
            Some((name, index)) => (name, index.parse::<usize>().ok()),
            None => (id, None),
        };
        let album = |album: &AlbumRef| Target::Album(album.id.clone());
        match (name, index, &self.page) {
            ("artist", Some(index), _) => self
                .found
                .artists
                .get(index)
                .map(|artist| Target::Artist(artist.id.clone())),
            ("album", Some(index), _) => self.found.albums.get(index).map(album),
            ("page-album", Some(index), Page::Artist(artist)) => {
                artist.albums.get(index).map(album)
            }
            ("page-single", Some(index), Page::Artist(artist)) => {
                artist.singles.get(index).map(album)
            }
            ("artist-related", Some(index), Page::Artist(artist)) => artist
                .related
                .get(index)
                .map(|related| Target::Artist(related.id.clone())),
            ("page-artist", None, Page::Album(album)) => Some(
                album
                    .artist_id
                    .clone()
                    .map_or_else(|| Target::ArtistNamed(album.artist.clone()), Target::Artist),
            ),
            ("retry", None, Page::Failed(target, _)) => Some(target.clone()),
            ("kept", Some(index), _) => self.collection.kept.get(index).map(Entry::target),
            ("recent", Some(index), _) => self.collection.recent.get(index).map(Entry::target),
            ("about-artist", None, _) => self
                .about_artist()
                .map(|(artist, _)| Target::Artist(artist.id.clone())),
            ("news", Some(index), _) => self
                .collection
                .news
                .get(index)
                .map(|(release, _)| album(release)),
            ("pick-artist", Some(index), _) => self
                .picked_artists
                .get(index)
                .map(|artist| Target::Artist(artist.id.clone())),
            ("fav-artist", Some(index), _) => self
                .favorite_artists
                .get(index)
                .map(|artist| Target::Artist(artist.id.clone())),
            ("pick-album", Some(index), _) => self.picked_albums.get(index).map(album),
            ("more-album", Some(index), _) => self
                .more_of
                .as_ref()
                .and_then(|(_, albums)| albums.get(index))
                .map(album),
            ("more-artist", None, _) => self
                .more_of
                .as_ref()
                .map(|(artist, _)| Target::Artist(artist.id.clone())),
            ("top-artist", Some(index), _) => {
                discover::top_artists(&self.collection.heard, TOP_ARTISTS)
                    .get(index)
                    .map(artist_of)
            }
            ("replay-artist", Some(index), _) => self
                .replay()
                .top_artists
                .get(index)
                .map(|artist| artist_of(&artist.track)),
            (fans, index, _) if fans.starts_with("fans-") => {
                // fans-2-album:4 is the fifth album for the fans of the third artist; fans-2 is that artist.
                let (shelf, part) = fans["fans-".len()..]
                    .split_once('-')
                    .unwrap_or((&fans["fans-".len()..], ""));
                let (artist, albums) = self.fans_of.get(shelf.parse::<usize>().ok()?)?;
                match (part, index) {
                    ("album", Some(index)) => albums.get(index).map(album),
                    ("", None) => Some(Target::Artist(artist.id.clone())),
                    _ => None,
                }
            }
            ("now-artist", None, _) => self.current().map(artist_of),
            ("now-album", None, _) => self
                .current()
                .and_then(|track| track.album_id.clone())
                .map(Target::Album),
            _ => None,
        }
    }

    /// The result of the search a row or tile shows, from its id.
    fn result_at(&self, row: &str) -> Option<Searched> {
        let (list, index) = row.split_once(':')?;
        let index = index.parse::<usize>().ok()?;
        match list {
            "track" | "page-track" => self.found.tracks.get(index).map(|track| Searched::Track {
                track: track.clone(),
            }),
            "artist" => self
                .found
                .artists
                .get(index)
                .map(|artist| Searched::Entry(Entry::Artist(artist.clone()))),
            "album" => self
                .found
                .albums
                .get(index)
                .map(|album| Searched::Entry(Entry::Album(album.clone()))),
            _ => None,
        }
    }

    /// The track a row shows, from the row's id.
    pub fn track_at(&self, row: &str) -> Option<&Track> {
        if row == "current" {
            return self.current();
        }
        if let Some(id) = row.strip_prefix("section-track:") {
            let Page::Section(section) = &self.page else {
                return None;
            };
            return (section.kind == SectionKind::SearchSongs)
                .then(|| section.track(id))
                .flatten();
        }
        if let Some(rest) = row.strip_prefix("because:") {
            let (radio, slot) = rest.split_once(':')?;
            let (seed, tracks) = self.because.get(radio.parse::<usize>().ok()?)?;
            let slot = slot.parse::<usize>().ok()?;
            return if slot == 0 {
                Some(seed)
            } else {
                tracks.get(slot - 1)
            };
        }
        let (list, index) = row.split_once(':')?;
        let index = index.parse::<usize>().ok()?;
        match list {
            "track" => self.found.tracks.get(index),
            "page-track" => self.page_tracks().get(index),
            "upcoming" => self.player.upcoming.get(index),
            "heard" => self.collection.heard.get(index),
            "today" => self.recent_picks.get(index),
            "liked-track" => self.collection.liked.get(index),
            "recent-search" => match self.collection.searches.get(index) {
                Some(Searched::Track { track }) => Some(track),
                _ => None,
            },
            _ => None,
        }
    }

    /// The lists the home makes: what goes with the time of day, one for each of the artists
    /// played most, opening with the song it grew from, and what was played again and again.
    pub fn mixes(&self) -> Vec<Mix> {
        let moment = (!self.mix.is_empty()).then(|| Mix {
            kind: MixKind::Moment,
            tracks: self.mix.clone(),
        });
        let artists = self
            .because
            .iter()
            .filter(|(_, tracks)| !tracks.is_empty())
            .map(|(seed, tracks)| Mix {
                kind: MixKind::Artist(seed.clone()),
                tracks: std::iter::once(seed).chain(tracks).cloned().collect(),
            });
        let repeat = discover::on_repeat(&self.collection.heard, REPEAT);
        let repeat = (repeat.len() >= REPEAT_FEWEST).then_some(Mix {
            kind: MixKind::Repeat,
            tracks: repeat,
        });
        moment.into_iter().chain(artists).chain(repeat).collect()
    }

    /// The home's mix a card's id names, as `made:2`.
    pub fn mix_at(&self, row: &str) -> Option<Mix> {
        let index = row.strip_prefix("made:")?.parse::<usize>().ok()?;
        self.mixes().into_iter().nth(index)
    }

    pub fn artist_radio(&self) -> Option<(&Track, &[Track])> {
        let Page::Artist(artist) = &self.page else {
            return None;
        };
        self.because
            .iter()
            .find(|(seed, tracks)| {
                seed.artist_id.as_deref() == Some(artist.id.as_str()) && !tracks.is_empty()
            })
            .map(|(seed, tracks)| (seed, tracks.as_slice()))
    }

    /// Whether what plays came from `tracks` as a list: the song is one of them, and so is the
    /// one due after it. A song that is in it by chance, played alone, is not the list playing.
    // shortcut: the player keeps no record of the list it was handed, so its last song reads as
    // not from it; keep that list in PlayerView if a card's button must know it there too.
    pub fn plays_from(&self, tracks: &[Track]) -> bool {
        let has = |track: &Track| tracks.iter().any(|known| known.id == track.id);
        self.current().is_some_and(has)
            && self
                .player
                .upcoming
                .get(self.player.queued)
                .is_some_and(has)
    }

    /// The rows select mode has picked, in the page's order.
    fn selected_in_page_order(&self) -> Vec<String> {
        let picked = self.selecting.as_deref().unwrap_or_default();
        (0..self.page_tracks().len())
            .map(|index| format!("page-track:{index}"))
            .filter(|row| picked.contains(row))
            .collect()
    }

    /// Whether a row is one of the picked rows.
    fn picks(&self, row: &str) -> bool {
        self.selecting
            .as_ref()
            .is_some_and(|picked| picked.iter().any(|picked| picked == row))
    }

    /// The picked rows in the page's order, when the row is one of more than one picked.
    fn picked_rows_with(&self, row: &str) -> Option<Vec<String>> {
        (self.selection_count() > 1 && self.picks(row)).then(|| self.selected_in_page_order())
    }

    /// Runs a bulk action for each row. Removals and play-next go last first, so each row's index
    /// stays its own and the queue keeps the order picked. Likes and downloads skip the rows that
    /// already have them.
    fn bulk_act(&mut self, action: &str, mut rows: Vec<String>) -> Vec<Command> {
        if matches!(action, "remove" | "next") {
            rows.reverse();
        }
        // Taken out, the rows shift up: the anchor would point at whichever song took its place.
        if action == "remove" {
            self.selected_row = None;
        }
        let mut commands = Vec::new();
        for row in &rows {
            let Some(track) = self.track_at(row) else {
                continue;
            };
            let done = match action {
                "like" => self.is_liked(&track.id),
                "save" => self.is_saved(&track.id),
                _ => false,
            };
            if !done {
                commands.extend(self.act(action, row));
            }
        }
        commands
    }

    /// How many rows are picked.
    pub fn selection_count(&self) -> usize {
        self.selecting.as_ref().map_or(0, Vec::len)
    }

    /// Whether the picked rows can be moved: the own playlist, in its own order, unsearched.
    pub fn can_reorder_selection(&self) -> bool {
        matches!(self.page, Page::Playlist(id) if self.collection.playlist(id).is_some())
            && self.page_sort.is_none()
            && self.page_search.trim().is_empty()
    }

    /// Moves the picked rows of the own playlist to its top or its bottom, keeping their order.
    fn move_picked(&mut self, top: bool) {
        let Page::Playlist(playlist) = self.page else {
            return;
        };
        if !self.can_reorder_selection() {
            return;
        }
        let picked: Vec<usize> = (0..self.page_tracks().len())
            .filter(|index| self.picks(&format!("page-track:{index}")))
            .collect();
        let end = self
            .collection
            .playlist(playlist)
            .map_or(0, |list| list.tracks.len());
        let mut moved = false;
        // Moving a row to its place keeps the rows picked before it in theirs, so each step
        // works on the list as the last one left it.
        if top {
            for (to, from) in picked.iter().enumerate() {
                moved |= self.collection.move_track(playlist, *from, to);
            }
        } else {
            for (k, from) in picked.iter().rev().enumerate() {
                moved |= self.collection.move_track(playlist, *from, end - 1 - k);
            }
        }
        if moved {
            self.playlist_revision += 1;
        }
    }

    /// One of the actions of a row's menu.
    fn act(&mut self, action: &str, row: &str) -> Vec<Command> {
        let Some(track) = self.track_at(row).cloned() else {
            return Vec::new();
        };
        match action {
            "queue" => vec![Command::Enqueue(track)],
            "next" => vec![Command::PlayNext(track)],
            "share" => {
                self.sharing = Some(track);
                self.copied = false;
                Vec::new()
            }
            "save" => {
                self.save_error = None;
                vec![Command::Save(track)]
            }
            "like" => {
                self.collection.like(&track);
                Vec::new()
            }
            "unsave" => vec![Command::Unsave(track.id)],
            "unqueue" => {
                let index = row
                    .strip_prefix("upcoming:")
                    .and_then(|index| index.parse().ok());
                index.map(Command::Unqueue).into_iter().collect()
            }
            "artist" => self.open(artist_of(&track)),
            "album" => track
                .album_id
                .map(Target::Album)
                .map(|album| self.open(album))
                .unwrap_or_default(),
            // A track goes into a list that exists, or into one made for it.
            "add-new" => {
                self.begin_playlist_draft(Some(track));
                Vec::new()
            }
            "remove" => {
                if let (Page::Playlist(id), Some(index)) = (
                    &self.page,
                    row.strip_prefix("page-track:")
                        .and_then(|index| index.parse::<usize>().ok()),
                ) {
                    if let Some(playlist) = self
                        .collection
                        .playlists
                        .iter_mut()
                        .find(|playlist| playlist.id == *id)
                    {
                        playlist.tracks.remove(index);
                        if index < playlist.added.len() {
                            playlist.added.remove(index);
                        }
                        self.playlist_revision += 1;
                    }
                }
                Vec::new()
            }
            add => {
                if let Some(id) = add
                    .strip_prefix("add-")
                    .and_then(|id| id.parse::<u64>().ok())
                {
                    self.add_playlist_track(id, track);
                }
                Vec::new()
            }
        }
    }

    /// The tracks the current page plays.
    pub(crate) fn page_tracks(&self) -> &[Track] {
        match &self.page {
            Page::Artist(artist) => &artist.songs,
            Page::Album(album) => &album.tracks,
            Page::Song(track) => std::slice::from_ref(track),
            Page::Downloads => &self.saved,
            Page::Liked => &self.collection.liked,
            Page::Playlist(id) => self
                .collection
                .playlist(*id)
                .map_or(&[], |playlist| &playlist.tracks),
            Page::Mix(mix) => &mix.tracks,
            // A song found plays the others after it, as a list's.
            Page::Search => &self.found.tracks,
            _ => &[],
        }
    }

    fn play_page(&self, index: usize) -> Vec<Command> {
        let tracks = self.page_tracks();
        if index >= tracks.len() {
            return Vec::new();
        }
        if self.page_sort.is_some() {
            // Ordered, the page plays as it reads.
            let rows = self.page_rows();
            if let Some(index) = rows.iter().position(|(place, _)| *place == index) {
                return vec![Command::PlayList {
                    tracks: rows.into_iter().map(|(_, track)| track.clone()).collect(),
                    index,
                }];
            }
        }
        vec![Command::PlayList {
            tracks: tracks.to_vec(),
            index,
        }]
    }

    /// The page's tracks as its table lists them, each with its place in the page's own
    /// order: the ones its search is looking for, in the order asked for.
    pub fn page_rows(&self) -> Vec<(usize, &Track)> {
        let tracks = self.page_tracks();
        // An artist's page shows the first of their songs, and all of them to its search.
        let shown = if matches!(self.page, Page::Artist(_)) && self.page_search.trim().is_empty() {
            ARTIST_SONGS_SHOWN
        } else {
            tracks.len()
        };
        let wanted = self.page_search.trim().to_lowercase();
        let mut rows: Vec<(usize, &Track)> = tracks
            .iter()
            .take(shown)
            .enumerate()
            .filter(|(_, track)| Self::matches_page_search(track, &wanted))
            .collect();
        if let Some(sort) = &self.page_sort {
            let playlist = match &self.page {
                Page::Playlist(id) => self.collection.playlist(*id),
                _ => None,
            };
            match sort.key.as_str() {
                "title" => rows.sort_by_cached_key(|(_, track)| track.title.to_lowercase()),
                "artist" => rows.sort_by_cached_key(|(_, track)| track.artist.to_lowercase()),
                "album" => rows.sort_by_cached_key(|(_, track)| {
                    track.album.as_deref().unwrap_or_default().to_lowercase()
                }),
                "added" => rows.sort_by_cached_key(|(place, _)| {
                    playlist.and_then(|list| list.added_at(*place)).unwrap_or(0)
                }),
                "duration" => rows.sort_by_key(|(_, track)| track.duration_ms),
                _ => {}
            }
            if sort.descending {
                rows.reverse();
            }
        }
        rows
    }

    pub fn update(&mut self, action: &UiAction) -> Vec<Command> {
        let before = self.page.clone();
        let mut commands = self.handle(action);
        // Arriving at a playlist asks once for the songs that go with it (its "Recommended" shelf).
        if self.page != before {
            commands.extend(self.ask_suggested());
        }
        // A mixed list plays with crossfades when the setting has none; the next playback from
        // elsewhere gets the setting back.
        if commands
            .iter()
            .any(|command| matches!(command, Command::PlayList { .. }))
        {
            let mixed = matches!(self.page, Page::Playlist(id) if self.collection.playlist(id).is_some_and(|playlist| playlist.mixed));
            let fade = if mixed && self.settings.crossfade == 0.0 {
                self.mixed_fade = true;
                Some(MIXED_CROSSFADE)
            } else if std::mem::take(&mut self.mixed_fade) {
                Some(self.settings.crossfade)
            } else {
                None
            };
            if let Some(fade) = fade {
                commands.insert(0, Command::Crossfade(f64::from(fade)));
            }
        }
        // A guest's choices go to the room's host: a song chosen is suggested, or played for
        // everyone where the host lets guests play; skipping and seeking are asked for, or left
        // to the room. Pausing is the guest's own.
        if let Some(room) = self
            .room
            .as_ref()
            .filter(|room| !room.hosting && room.phase != crate::room::Phase::Ended)
        {
            use crate::room::Order;
            let open = room.open;
            let ask = |action: &str, pos: u64, track: Option<Track>| {
                Command::RoomOrder(Order::Ask {
                    action: action.into(),
                    pos,
                    track,
                })
            };
            commands = commands
                .into_iter()
                .filter_map(|command| match command {
                    Command::Enqueue(track) | Command::PlayNext(track) => {
                        Some(ask("add", 0, Some(track)))
                    }
                    Command::PlayList { tracks, index } => tracks
                        .get(index)
                        .cloned()
                        .map(|track| ask(if open { "play" } else { "add" }, 0, Some(track))),
                    Command::Next if open => Some(ask("next", 0, None)),
                    Command::Previous if open => Some(ask("previous", 0, None)),
                    Command::Seek(seconds) if open => {
                        Some(ask("seek", (seconds * 1000.0) as u64, None))
                    }
                    Command::Next | Command::Previous | Command::Seek(_) | Command::Jump(_) => None,
                    other => Some(other),
                })
                .collect();
        }
        // The microphone listens only while its page is open.
        if self.hearing.is_some() && self.page != Page::Recognize {
            self.hearing = None;
            commands.push(Command::StopRecognizing);
        }
        // An action can restore an already loaded Artist from navigation history.
        commands.extend(self.ask_artist_page_about());
        commands.extend(self.sync_clip());
        commands
    }

    /// Updates the search query and schedules a debounced live search unless it looks like a link.
    pub fn type_query(&mut self, value: &str, now: Instant) {
        self.query = value.to_owned();
        let query = value.trim();
        if query.is_empty() && self.page == Page::Search {
            (
                self.submitted,
                self.searching,
                self.search_error,
                self.found,
            ) = (None, false, None, Found::default());
        }
        // Importing or opening a pasted link must be an explicit action.
        let link = query.contains("://") || transfer::source(query).is_some();
        self.search_due =
            (!query.is_empty() && !link).then(|| (query.to_owned(), now + SEARCH_DELAY));
    }

    /// The find section's query, searched for live once its pause is over. Clearing it clears the answers.
    pub fn type_playlist_find(&mut self, value: &str, now: Instant) {
        self.playlist_find_query = value.to_owned();
        let query = value.trim();
        if query.is_empty() {
            self.clear_playlist_find();
            return;
        }
        let link = query.contains("://") || transfer::source(query).is_some();
        self.playlist_find_due = (!link).then(|| (query.to_owned(), now + SEARCH_DELAY));
    }

    /// Shuts the find section's search: its query, its answers and the one waiting to be asked.
    fn clear_playlist_find(&mut self) {
        self.playlist_find_query.clear();
        self.playlist_find_due = None;
        self.playlist_find_submitted = None;
        self.playlist_find_found.clear();
    }

    /// Asks the catalog for the find section's query once its pause is over.
    pub fn find_tick(&mut self, now: Instant) -> Vec<Command> {
        if self
            .playlist_find_due
            .as_ref()
            .is_none_or(|(_, due)| *due > now)
        {
            return Vec::new();
        }
        let (query, _) = self.playlist_find_due.take().unwrap();
        if self.playlist_find_query.trim() != query {
            return Vec::new();
        }
        self.playlist_find_submitted = Some(query.clone());
        vec![Command::Search(query)]
    }

    /// Searches for what was typed once its pause is over. Typing alone is not history.
    pub fn search_tick(&mut self, now: Instant) -> Vec<Command> {
        if self.search_due.as_ref().is_none_or(|(_, due)| *due > now) {
            return Vec::new();
        }
        let (query, _) = self.search_due.take().unwrap();
        if self.query.trim() != query {
            return Vec::new();
        }
        self.find(query)
    }

    fn handle(&mut self, action: &UiAction) -> Vec<Command> {
        // A choice in the account's menu closes it.
        if let UiAction::Clicked { id } = action {
            if let Some(select) = id.strip_prefix("settings-choice:") {
                self.settings_choice = Some(select.to_owned());
                return Vec::new();
            }
            if id == "settings-choice-dismiss" {
                self.settings_choice = None;
                return Vec::new();
            }
            // Picking an option in the choice sheet, or anything else, closes it.
            self.settings_choice = None;
            if id.starts_with("account-") || id == "settings" || id == "replay" {
                self.account_open = false;
            }
            if id.starts_with("playlist-") {
                self.page_more_open = false;
            }
            if id.starts_with("panel-go:") {
                self.panel_more_open = false;
            }
        }
        // The top bar and the closed panel's strip name their controls after themselves;
        // here they are the controls they stand for.
        let renamed = desktop_alias(action);
        let action = renamed.as_ref().unwrap_or(action);
        match action {
            UiAction::CopyRequested { text } => {
                self.copy = Some(text.clone());
                Vec::new()
            }
            UiAction::PasteRequested { id } => {
                self.paste = Some(id.clone());
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "search" => {
                self.type_query(value, Instant::now());
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "library-query" => {
                self.library_search.clone_from(value);
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "page-query" => {
                // Typing into a search that was shut meanwhile changes nothing.
                if self.page_searching {
                    self.page_search.clone_from(value);
                }
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "pl-find-query" => {
                self.type_playlist_find(value, Instant::now());
                Vec::new()
            }
            // Enter searches at once; the answers come back into the find's own tracks.
            UiAction::Submitted { id, .. } if id == "pl-find-query" => {
                let query = self.playlist_find_query.trim().to_owned();
                if query.is_empty() || query.contains("://") {
                    return Vec::new();
                }
                self.playlist_find_due = None;
                self.playlist_find_submitted = Some(query.clone());
                vec![Command::Search(query)]
            }
            UiAction::InputChanged { id, value } if id == "onboarding-name" => {
                if let Some(onboarding) = self.onboarding.as_mut() {
                    onboarding.name = value.chars().take(PROFILE_NAME_MOST).collect();
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "onboarding-name" => {
                self.click("onboarding-next")
            }
            UiAction::InputChanged { id, value } if id == "onboarding-search" => {
                self.onboarding_type(value, Instant::now());
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "onboarding-search" => {
                self.onboarding_submit_search()
            }
            UiAction::InputChanged { id, value } if id == "room-code" || id == "room-chat" => {
                if id == "room-code" {
                    self.room_code = shaped_code(value, 12);
                } else {
                    self.room_chat = value.clone();
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "room-chat" => self.click("room-send"),
            UiAction::Submitted { id, .. } if id == "room-code" => self.click("room-join"),
            UiAction::InputChanged { id, value } if id.starts_with("scrobble-") => {
                let form = &mut self.scrobble_form;
                let field = match id.as_str() {
                    "scrobble-token" => &mut form.token,
                    "scrobble-key" => &mut form.key,
                    "scrobble-secret" => &mut form.secret,
                    "scrobble-user" => &mut form.user,
                    "scrobble-password" => &mut form.password,
                    _ => return Vec::new(),
                };
                *field = value.clone();
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "handoff-address" => {
                if let Some(handoff) = self.handoff.as_mut() {
                    handoff.address = shaped_code(value, 12);
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "handoff-address" => {
                self.click("handoff-fetch")
            }
            UiAction::InputChanged { id, value } if id == "handoff-push-code" => {
                if let Some(handoff) = self.handoff.as_mut() {
                    handoff.push_code = shaped_code(value, 12);
                    handoff.pushed = None;
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "handoff-push-code" => {
                self.click("handoff-push")
            }
            UiAction::InputChanged { id, value } if id == "profile-name" => {
                self.profile_draft = Some(value.clone());
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "profile-name" => self.click("profile-save"),
            UiAction::InputChanged { id, value } if id == "playlist-name" => {
                if let Some(draft) = &mut self.creating {
                    draft.name = value.clone();
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "playlist-name" => {
                self.click("playlist-create")
            }
            UiAction::InputChanged { id, value } if id == "pl-edit-name" => {
                if let Some(edit) = &mut self.playlist_edit {
                    edit.name.clone_from(value);
                }
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "pl-edit-description" => {
                if let Some(edit) = &mut self.playlist_edit {
                    edit.description.clone_from(value);
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "pl-edit-name" => self.click("pl-edit-save"),
            UiAction::InputChanged { id, value } if id == "folder-name" => {
                if let Some((_, name)) = &mut self.folder_rename {
                    name.clone_from(value);
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "folder-name" => {
                self.click("folder-rename-save")
            }
            UiAction::InputChanged { id, value } if id == "import-filter" => {
                self.import_filter.clone_from(value);
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "import-link" => {
                self.importing = Some(value.clone());
                self.import_unknown = false;
                if let ImportStep::Input { error, .. } = &mut self.import_step {
                    *error = None;
                }
                // A link pasted says which app it is of.
                if self.import_source.is_link() {
                    if let Some(source) = ImportSource::of(value) {
                        self.import_source = source;
                    }
                }
                Vec::new()
            }
            UiAction::InputChanged { id, value } if id == "import-lastfm-key" => {
                self.import_lastfm_key.clone_from(value);
                if let ImportStep::Input { error, .. } = &mut self.import_step {
                    *error = None;
                }
                Vec::new()
            }
            UiAction::Submitted { id, .. } if id == "import-link" || id == "import-lastfm-key" => {
                self.click("import-go")
            }
            UiAction::Submitted { id, .. } if id == "search" => self.search(),
            // The square follows the press across the picture, and its size the slider.
            UiAction::AreaSliderChanged { id, x, y, .. } if id == "crop-area" => {
                if let Some(crop) = self.cropping.as_mut() {
                    let zoom = crop.zoom;
                    crop.settle(*x, *y, zoom);
                }
                Vec::new()
            }
            UiAction::SliderChanged { id, fraction, .. } if id == "crop-zoom" => {
                if let Some(crop) = self.cropping.as_mut() {
                    let (x, y) = (crop.x, crop.y);
                    crop.settle(x, y, *fraction);
                }
                Vec::new()
            }
            UiAction::SliderChanged {
                id,
                fraction,
                committed,
            } if id == "seek" => {
                if !*committed {
                    self.seek_preview = Some(*fraction);
                    return Vec::new();
                }
                self.seek_preview = None;
                if self.current().is_none() || self.player.duration <= 0.0 {
                    return Vec::new();
                }
                // Ahead of the backend's answer, so the thumb does not jump back for a frame.
                self.player.position = f64::from(*fraction) * self.player.duration;
                vec![Command::Seek(self.player.position)]
            }
            UiAction::SliderChanged { id, fraction, .. } if id == "volume" => {
                self.volume = *fraction;
                vec![Command::Volume(self.volume)]
            }
            UiAction::SliderChanged { id, fraction, .. } if id == "setting:crossfade" => {
                self.settings.crossfade = (fraction * CROSSFADE_MAX).round();
                vec![Command::Crossfade(f64::from(self.settings.crossfade))]
            }
            UiAction::SliderChanged { id, fraction, .. } if id.starts_with("equalizer:") => {
                let gain = ((fraction * 2.0 - 1.0) * EQUALIZER_DB).round();
                match id["equalizer:".len()..].parse::<usize>() {
                    Ok(band) if band < self.equalizer.bands_db.len() => {
                        self.equalizer.bands_db[band] = gain;
                        self.equalizer_band = Some(band);
                    }
                    Ok(_) => return Vec::new(),
                    Err(_) => self.equalizer.preamp_db = gain,
                }
                vec![Command::Equalizer(self.equalizer)]
            }
            UiAction::DragStarted { id, position } => {
                self.column_drag = self.column_drag_at(id, position.x);
                // A folded library is dragged out from its rail.
                self.resizing = [Side::Left, Side::Right]
                    .into_iter()
                    .find(|side| side.handle() == id)
                    .map(|side| {
                        let width = match side {
                            Side::Left if !self.library_open => SIDE_RAIL_WIDTH,
                            Side::Left => self.left_width,
                            Side::Right => self.right_width,
                        };
                        (side, position.x, width)
                    });
                Vec::new()
            }
            UiAction::DragMoved { position, .. } => {
                // The left panel grows as its handle goes right; the right one as its handle goes left.
                match self.resizing {
                    Some((Side::Left, from, width)) => {
                        // Dragged narrow enough, the library folds into its rail, and out of it, opens.
                        let wanted = width + position.x - from;
                        let open = wanted >= (SIDE_RAIL_WIDTH + Side::Left.limits().min) / 2.0;
                        if open != self.library_open {
                            self.open_side(Side::Left, open);
                        }
                        if open {
                            self.left_width = Side::Left.width(wanted);
                        }
                    }
                    Some((Side::Right, from, width)) => {
                        self.right_width = Side::Right.width(width - (position.x - from))
                    }
                    None => {}
                }
                self.move_column_drag(position.x);
                Vec::new()
            }
            UiAction::Dropped { id, target, .. } => {
                self.resizing = None;
                if let Some(ColumnDrag::Move { swap: true, .. }) = self.column_drag.take() {
                    self.settings.table_columns.order.swap(0, 1);
                }
                // A row of the queue let go over another takes its place.
                let place = |row: &str| {
                    row.strip_prefix("upcoming:")
                        .and_then(|index| index.parse::<usize>().ok())
                };
                match (place(id), target.as_deref().and_then(place)) {
                    (Some(from), Some(to)) if from != to => vec![Command::MoveQueue(from, to)],
                    _ => Vec::new(),
                }
            }
            UiAction::DragCancelled { .. } => {
                if let Some(ColumnDrag::Resize { start, .. }) = self.column_drag.take() {
                    self.settings.table_columns = start;
                }
                match self.resizing.take() {
                    Some((Side::Left, _, width)) => self.left_width = width,
                    Some((Side::Right, _, width)) => self.right_width = width,
                    None => {}
                }
                Vec::new()
            }
            UiAction::Clicked { id } => {
                let mut commands = self.click(id);
                // A click that starts a song opens the now-playing panel, as its button does.
                if self.settings.npv_on_play
                    && !self.panel_open
                    && commands
                        .iter()
                        .any(|command| matches!(command, Command::PlayList { .. }))
                {
                    self.open_side(Side::Right, true);
                    (self.queue_open, self.activity_open) = (false, false);
                    commands.extend(self.ask_about());
                }
                commands
            }
            _ => Vec::new(),
        }
    }

    /// The library's folders with the playlists in each, and the playlists at its root.
    pub fn library_folders(&self) -> Vec<(&Folder, Vec<&Playlist>)> {
        self.collection.folder_rows()
    }
    pub fn root_playlists(&self) -> Vec<&Playlist> {
        self.collection.root_playlists()
    }

    fn begin_playlist_draft(&mut self, first: Option<Track>) {
        let name = if self.mobile {
            self.focus = Some("playlist-name".into());
            self.collection.numbered_name(false)
        } else {
            String::new()
        };
        self.creating = Some(Draft {
            name,
            first,
            ..Draft::default()
        });
    }

    /// Makes an empty list, first of the library, and opens it: a mixed one plays with crossfades.
    fn new_playlist(&mut self, mixed: bool) -> Vec<Command> {
        let name = self.collection.numbered_name(mixed);
        let id = self.collection.create(Draft {
            name,
            ..Draft::default()
        });
        if let Some(playlist) = self.collection.playlist_mut(id) {
            playlist.mixed = mixed;
        }
        self.go(Page::Playlist(id));
        self.page_covers()
    }

    /// Changes a list, if it is still here.
    fn update_playlist(&mut self, id: u64, change: impl FnOnce(&mut Playlist)) {
        if let Some(playlist) = self.collection.playlist_mut(id) {
            change(playlist);
        }
    }

    /// Deletes a list from the library, its folders and its pins, and leaves its page as the
    /// delete of a list always did.
    fn delete_playlist(&mut self, id: u64) {
        self.collection
            .playlists
            .retain(|playlist| playlist.id != id);
        self.collection.move_playlist(id, None);
        self.collection
            .pinned
            .retain(|key| *key != format!("playlist:{id}"));
        self.history.retain(|page| *page != Page::Playlist(id));
        if self.page == Page::Playlist(id) {
            self.page = self.history.pop().unwrap_or(Page::Search);
        }
        if self
            .playlist_edit
            .as_ref()
            .is_some_and(|edit| edit.id == id)
        {
            self.playlist_edit = None;
        }
    }

    /// Keeps the songs of a list for listening without a network, or lets them go once all are kept.
    fn download(&mut self, tracks: &[Track]) -> Vec<Command> {
        if tracks.is_empty() {
            return Vec::new();
        }
        if tracks.iter().all(|track| self.is_saved(&track.id)) {
            return tracks
                .iter()
                .map(|track| Command::Unsave(track.id.clone()))
                .collect();
        }
        self.save_error = None;
        tracks
            .iter()
            .filter(|track| !self.is_saved(&track.id) && !self.saving.contains(&track.id))
            .cloned()
            .map(Command::Save)
            .collect()
    }

    /// Saves the playlist edit if its name is not blank and its description has no line breaks;
    /// otherwise it stays open and says why.
    fn save_playlist_edit(&mut self) -> Vec<Command> {
        let Some(edit) = self.playlist_edit.as_ref() else {
            return Vec::new();
        };
        let name = edit.name.trim().to_owned();
        let description = edit.description.trim().to_owned();
        let (id, has_breaks) = (edit.id, edit.description.contains(['\n', '\r']));
        (self.playlist_edit_error, self.playlist_description_error) = (name.is_empty(), has_breaks);
        if self.playlist_edit_error || has_breaks {
            return Vec::new();
        }
        self.update_playlist(id, |playlist| {
            playlist.name = name;
            playlist.description = description;
        });
        self.playlist_edit = None;
        Vec::new()
    }

    /// The library's create menu, its dialogs and the actions of its playlists and folders.
    /// None for an id it does not know.
    fn library_click(&mut self, id: &str) -> Option<Vec<Command>> {
        if let Some(kind) = id.strip_prefix("create:") {
            self.create_menu_open = false;
            return Some(match kind {
                "playlist" if self.mobile => {
                    self.begin_playlist_draft(None);
                    Vec::new()
                }
                "playlist" => self.new_playlist(false),
                "mixed" => self.new_playlist(true),
                "folder" => {
                    let base = t!("desktop-lib-folder-new").into_owned();
                    self.collection.new_folder(&base);
                    Vec::new()
                }
                // Blend is not made: the rooms are a listening session shared, not a list of
                // friends' tastes, so there is nothing to route to.
                _ => Vec::new(),
            });
        }
        Some(match id {
            "create-menu" => {
                self.create_menu_open = !self.create_menu_open;
                Vec::new()
            }
            "pl-find-close" => {
                self.playlist_find = None;
                self.playlist_find_shut = true;
                self.clear_playlist_find();
                Vec::new()
            }
            "create-menu-close" => {
                self.create_menu_open = false;
                Vec::new()
            }
            "pl-edit-save" => self.save_playlist_edit(),
            "pl-edit-cancel" => {
                self.playlist_edit = None;
                (self.playlist_edit_error, self.playlist_description_error) = (false, false);
                Vec::new()
            }
            "pl-edit-photo" => self
                .playlist_edit
                .iter()
                .map(|edit| Command::PickPicture(PictureFor::Playlist(edit.id)))
                .collect(),
            "pl-delete-confirm" => {
                if let Some(id) = self.confirm_delete.take() {
                    self.delete_playlist(id);
                }
                Vec::new()
            }
            "pl-delete-cancel" => {
                self.confirm_delete = None;
                Vec::new()
            }
            "folder-rename-save" => {
                if let Some((id, name)) = self.folder_rename.take() {
                    let name = name.trim().to_owned();
                    if let Some(folder) = self
                        .collection
                        .folders
                        .iter_mut()
                        .find(|folder| folder.id == id)
                        .filter(|_| !name.is_empty())
                    {
                        folder.name = name;
                    }
                }
                Vec::new()
            }
            "folder-rename-cancel" => {
                self.folder_rename = None;
                Vec::new()
            }
            _ => {
                let (verb, rest) = id.split_once(':')?;
                let number = |text: &str| text.parse::<u64>().ok();
                match verb {
                    "pl-move" => {
                        let (playlist, folder) = rest.split_once(':')?;
                        let folder = if folder == "root" {
                            None
                        } else {
                            Some(number(folder)?)
                        };
                        self.collection.move_playlist(number(playlist)?, folder);
                        Vec::new()
                    }
                    "pl-move-new" => {
                        let base = t!("desktop-lib-folder-new").into_owned();
                        let folder = self.collection.new_folder(&base);
                        self.collection.move_playlist(number(rest)?, Some(folder));
                        Vec::new()
                    }
                    // A track of the search's answers goes into the list, once.
                    "pl-find-add" => {
                        let (playlist, index) = rest.split_once(':')?;
                        let (playlist, index) = (number(playlist)?, index.parse::<usize>().ok()?);
                        if let Some(track) = self.playlist_find_found.get(index).cloned() {
                            self.add_playlist_track(playlist, track);
                        }
                        Vec::new()
                    }
                    // The phone's sheet: its tabs, and a song of one tab added once to the playlist.
                    "pl-find-tab" => {
                        self.playlist_find_tab = rest.parse::<u8>().ok().filter(|tab| *tab <= 2)?;
                        Vec::new()
                    }
                    "pl-find-add-track" => {
                        let (tab, index) = rest.split_once(':')?;
                        let (tab, index) = (tab.parse::<u8>().ok()?, index.parse::<usize>().ok()?);
                        let track = match tab {
                            0 => self.suggestions().get(index).map(|track| (*track).clone()),
                            1 => self.collection.liked.get(index).cloned(),
                            2 => self.collection.heard.get(index).cloned(),
                            _ => None,
                        };
                        if let (Some(playlist), Some(track)) = (self.playlist_find, track) {
                            self.add_playlist_track(playlist, track);
                        }
                        // A suggestion taken leaves room on the shelf, as on the desktop.
                        if tab == 0 {
                            let mut commands = self.ask_more_suggested();
                            commands.extend(self.suggested_covers());
                            commands
                        } else {
                            Vec::new()
                        }
                    }
                    "pl-add-to" => {
                        let (source, target) = rest.split_once(':')?;
                        let (source, target) = (number(source)?, number(target)?);
                        let tracks = self.collection.playlist(source)?.tracks.clone();
                        if self.collection.add_tracks(target, tracks) {
                            self.playlist_revision += 1;
                        }
                        Vec::new()
                    }
                    // The folder's playlists as dragged; ids not in the folder are ignored, and
                    // any it was not given keep their places after the ones it was.
                    "folder-order" => {
                        let (folder, keys) = rest.split_once(':')?;
                        let folder = number(folder)?;
                        if let Some(held) = self
                            .collection
                            .folders
                            .iter_mut()
                            .find(|held| held.id == folder)
                        {
                            let mut ordered: Vec<u64> = Vec::new();
                            for id in keys
                                .split(',')
                                .filter_map(number)
                                .chain(held.playlists.clone())
                            {
                                if held.playlists.contains(&id) && !ordered.contains(&id) {
                                    ordered.push(id);
                                }
                            }
                            held.playlists = ordered;
                        }
                        Vec::new()
                    }
                    "folder-open" => {
                        let folder = number(rest)?;
                        if self.open_folders.contains(&folder) {
                            self.open_folders.retain(|open| *open != folder);
                        } else {
                            self.open_folders.push(folder);
                        }
                        Vec::new()
                    }
                    "folder-rename" => {
                        let folder = number(rest)?;
                        if let Some(held) = self
                            .collection
                            .folders
                            .iter()
                            .find(|held| held.id == folder)
                        {
                            self.folder_rename = Some((held.id, held.name.clone()));
                        }
                        Vec::new()
                    }
                    "folder-delete" => {
                        let folder = number(rest)?;
                        self.collection.folders.retain(|held| held.id != folder);
                        self.open_folders.retain(|open| *open != folder);
                        Vec::new()
                    }
                    _ => return self.playlist_action(verb, number(rest)?),
                }
            }
        })
    }

    /// One of a playlist's own actions by its id. None for a verb it does not know.
    fn playlist_action(&mut self, verb: &str, id: u64) -> Option<Vec<Command>> {
        let list = self.collection.playlist(id)?.clone();
        Some(match verb {
            "pl-queue" => list.tracks.into_iter().map(Command::Enqueue).collect(),
            // Its "Add" chip: the search section under the list opens, or shuts.
            "pl-find" => {
                self.playlist_find = (self.playlist_find != Some(id)).then_some(id);
                self.playlist_find_shut = false;
                self.playlist_find_tab = 0;
                self.clear_playlist_find();
                Vec::new()
            }
            "pl-download" => self.download(&list.tracks),
            "pl-edit" => {
                self.playlist_edit = Some(PlaylistEdit {
                    id,
                    name: list.name,
                    description: list.description,
                });
                (self.playlist_edit_error, self.playlist_description_error) = (false, false);
                Vec::new()
            }
            "pl-delete" => {
                self.confirm_delete = Some(id);
                Vec::new()
            }
            "pl-profile" => {
                self.update_playlist(id, |playlist| {
                    if !playlist.private {
                        playlist.on_profile = !playlist.on_profile
                    }
                });
                Vec::new()
            }
            "pl-private" => {
                self.update_playlist(id, |playlist| {
                    playlist.private = !playlist.private;
                    if playlist.private {
                        playlist.on_profile = false;
                    }
                });
                Vec::new()
            }
            "pl-collab" => {
                let collaborative = !list.collaborative;
                self.update_playlist(id, |playlist| playlist.collaborative = collaborative);
                if collaborative {
                    self.copy = Some(list_link(&list));
                    self.list_copied = Some(id);
                }
                Vec::new()
            }
            "pl-exclude" => {
                self.update_playlist(id, |playlist| {
                    playlist.excluded_from_taste = !playlist.excluded_from_taste
                });
                Vec::new()
            }
            "pl-pin" => {
                self.collection.pin(&format!("playlist:{id}"));
                Vec::new()
            }
            "pl-share" => {
                self.copy = Some(list_link(&list));
                self.list_copied = Some(id);
                Vec::new()
            }
            _ => return None,
        })
    }

    fn click(&mut self, id: &str) -> Vec<Command> {
        if let Some(commands) = self.onboarding_click(id) {
            return commands;
        }
        if let Some(commands) = self.library_click(id) {
            return commands;
        }
        if let Some(action) = id.strip_prefix("show-section:") {
            if !self.mobile && !self.tv {
                let section = action
                    .split_once('|')
                    .and_then(|(key, _)| {
                        percent_encoding::percent_decode_str(key).decode_utf8().ok()
                    })
                    .and_then(|key| {
                        self.section(&key)
                            .filter(|section| section.show_action(&key) == id)
                    });
                if let Some(section) = section {
                    self.go(Page::Section(Arc::new(section)));
                }
            }
            return Vec::new();
        }
        if id.starts_with("section-track:") {
            if let Some(track) = self.track_at(id).cloned() {
                self.collection.searched(Searched::Track {
                    track: track.clone(),
                });
                // Like a Search preview result, play the song on its own, not the whole shelf.
                return if self.current().is_some_and(|current| current.id == track.id) {
                    vec![Command::PlayPause]
                } else {
                    vec![Command::PlayList {
                        tracks: vec![track],
                        index: 0,
                    }]
                };
            }
            return Vec::new();
        }
        if let Some(filter) = id.strip_prefix("discography-filter:") {
            if let Page::Artist(artist) = &self.page {
                let filter = match filter {
                    "popular" => Discography::Popular,
                    "albums" => Discography::Albums,
                    "singles" => Discography::Singles,
                    _ => return Vec::new(),
                };
                self.desktop_discography.insert(artist.id.clone(), filter);
            }
            return Vec::new();
        }
        if let Some(card) = id.strip_prefix("section-card:") {
            return self.section_card(card, false);
        }
        if let Some(card) = id.strip_prefix("tile-play:section-card:") {
            return self.section_card(card, true);
        }
        if let Some(artist) = id
            .strip_prefix("catalog-artist:")
            .filter(|id| !id.is_empty())
        {
            return self.open(Target::Artist(artist.to_owned()));
        }
        // A link in what a release says of itself: its address comes last in its id.
        if let Some(link) = id.strip_prefix(RELEASE_LINK) {
            self.open_url = link
                .splitn(3, ':')
                .nth(2)
                .filter(|address| address.starts_with("https://") || address.starts_with("http://"))
                .map(str::to_owned);
            return Vec::new();
        }
        if let Some(index) = id
            .strip_prefix("recent-search-remove:")
            .and_then(|value| value.parse::<usize>().ok())
        {
            if index < self.collection.searches.len() {
                self.collection.searches.remove(index);
            }
            return Vec::new();
        }
        if let Some(searched) = id
            .strip_prefix("recent-search:")
            .and_then(|value| value.parse::<usize>().ok())
            .and_then(|index| self.collection.searches.get(index))
            .cloned()
        {
            return match searched {
                Searched::Query(query) => {
                    self.query = query;
                    self.search()
                }
                Searched::Track { track } => {
                    self.collection.searched(Searched::Track {
                        track: track.clone(),
                    });
                    if self.current().is_some_and(|current| current.id == track.id) {
                        vec![Command::PlayPause]
                    } else {
                        vec![Command::PlayList {
                            tracks: vec![track],
                            index: 0,
                        }]
                    }
                }
                Searched::Entry(entry) => {
                    let target = entry.target();
                    self.collection.searched(Searched::Entry(entry));
                    self.open(target)
                }
            };
        }
        if let Some(filter) = id.strip_prefix("search-filter:") {
            self.search_filter = match filter {
                "tracks" => SearchFilter::Tracks,
                "artists" => SearchFilter::Artists,
                "albums" => SearchFilter::Albums,
                _ => SearchFilter::All,
            };
            return Vec::new();
        }
        // A result chosen is remembered among the searches, as Spotify's.
        if self.page == Page::Search {
            if let Some(searched) = self.result_at(id.strip_prefix("tile-play:").unwrap_or(id)) {
                self.collection.searched(searched);
            }
        }
        if let Some(query) = id.strip_prefix("browse:") {
            self.query = query.to_owned();
            return self.search();
        }
        // A tile's play button: a track does what its tile does, anything else is fetched and
        // played where the user is, as Spotify's cards do.
        if let Some(tile) = id.strip_prefix("tile-play:") {
            let tile = tile.strip_prefix("home-").unwrap_or(tile);
            // A mix plays from its start, or pauses if it is what plays.
            if let Some(mix) = self.mix_at(tile) {
                return if self.plays_from(&mix.tracks) {
                    vec![Command::PlayPause]
                } else {
                    vec![Command::PlayList {
                        tracks: mix.tracks,
                        index: 0,
                    }]
                };
            }
            let top = || {
                tile.strip_prefix("top-track:")?
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| self.top_tracks().into_iter().nth(index))
            };
            if let Some(track) = self.track_at(tile).cloned().or_else(top) {
                if self.current().is_some_and(|current| current.id == track.id) {
                    return vec![Command::PlayPause];
                }
                return self.click(tile);
            }
            let Some(target) = self.target_of(tile) else {
                return Vec::new();
            };
            self.play_when = Some(target.clone());
            return vec![Command::Open(target)];
        }
        if let Some(key) = id.strip_prefix("pin:") {
            self.collection.pin(key);
            return Vec::new();
        }
        if let Some((_, _, bands)) = id
            .strip_prefix("equalizer-preset:")
            .and_then(|key| EQUALIZER_PRESETS.iter().find(|preset| preset.0 == key))
        {
            self.equalizer.bands_db = *bands;
            return vec![Command::Equalizer(self.equalizer)];
        }
        if let Some(row) = id.strip_prefix("more:") {
            self.menu = (self.menu.as_deref() != Some(row)).then(|| row.to_owned());
            // A menu opened beside a row outside the selection leaves the selection for it.
            if !self.mobile && !self.picks(row) {
                self.selecting = None;
            }
            return Vec::new();
        }
        if let Some((action, row)) = id.strip_prefix("do:").and_then(|rest| rest.split_once(':')) {
            self.menu = None;
            let bulk = matches!(action, "queue" | "next" | "save" | "like" | "remove")
                || (action.starts_with("add-") && action != "add-new");
            // A row of a multi-selection acts for every picked row; the others act for the row alone.
            let picked = if bulk {
                self.picked_rows_with(row)
            } else {
                None
            };
            if let Some(rows) = picked {
                self.selecting = None;
                return self.bulk_act(action, rows);
            }
            return self.act(action, row);
        }
        if id.starts_with("suggested") {
            return self.suggestion_action(id);
        }
        let indexed = |prefix: &str| {
            id.strip_prefix(prefix)
                .and_then(|index| index.parse::<usize>().ok())
        };
        // The row of what plays pauses it and takes it up again; any other row starts its track.
        let row = indexed("track:")
            .or(indexed("page-track:"))
            .and_then(|_| self.track_at(id));
        if row.is_some_and(|track| self.current().is_some_and(|current| current.id == track.id)) {
            return vec![Command::PlayPause];
        }
        if let Some(index) = indexed("track:") {
            // A result plays on its own and the player follows it with its radio.
            let track = self.found.tracks.get(index);
            return track
                .map(|track| Command::PlayList {
                    tracks: vec![track.clone()],
                    index: 0,
                })
                .into_iter()
                .collect();
        }
        if let Some(upcoming) = indexed("upcoming:") {
            return vec![Command::Jump(upcoming)];
        }
        if let Some(playlist) =
            indexed("playlist:").and_then(|index| self.collection.playlists.get(index))
        {
            let id = playlist.id;
            if self.page != Page::Playlist(id) {
                self.go(Page::Playlist(id));
            }
            return self.page_covers();
        }
        if let Some(index) = indexed("page-track:") {
            return self.play_page(index);
        }
        // A music video plays the artist's videos from it on, as the page's songs do.
        if let Some(index) = indexed("artist-video:") {
            let Page::Artist(artist) = &self.page else {
                return Vec::new();
            };
            return if index < artist.videos.len() {
                vec![Command::PlayList {
                    tracks: artist.videos.clone(),
                    index,
                }]
            } else {
                Vec::new()
            };
        }
        // A related music video in the Now Playing panel plays the artist's others from it on.
        if let Some(index) = indexed("npv-video:") {
            let videos: Vec<Track> = self.related_videos().into_iter().cloned().collect();
            return if index < videos.len() {
                vec![Command::PlayList {
                    tracks: videos,
                    index,
                }]
            } else {
                Vec::new()
            };
        }
        if let Some(rest) = id.strip_prefix("because:") {
            if let Some((radio, slot)) = rest.split_once(':') {
                if let (Ok(radio), Ok(slot)) = (radio.parse::<usize>(), slot.parse::<usize>()) {
                    if let Some((seed, tracks)) = self.because.get(radio) {
                        let list: Vec<Track> =
                            std::iter::once(seed).chain(tracks).cloned().collect();
                        if slot < list.len() {
                            return vec![Command::PlayList {
                                tracks: list,
                                index: slot,
                            }];
                        }
                    }
                }
            }
            return Vec::new();
        }
        let target = self.target_of(id);
        if let Some(target) = target {
            return self.open(target);
        }
        match id {
            "downloads" => {
                if self.page != Page::Downloads {
                    self.go(Page::Downloads);
                }
                cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    covers_of(&self.saved),
                )
            }
            "liked" => {
                if self.page != Page::Liked {
                    self.go(Page::Liked);
                }
                cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    covers_of(&self.collection.liked),
                )
            }
            // The heart of the playback bar marks what plays.
            "like" => {
                if let Some(track) = self.player.current.clone() {
                    self.collection.like(&track);
                }
                Vec::new()
            }
            // As a browser's: back keeps the page left for forward, which a new page forgets.
            "back" => {
                // Moving through history leaves the wide library, as opening a page does.
                self.library_wide = false;
                if let Some(page) = self.history.pop() {
                    self.menu = None;
                    let left = std::mem::replace(&mut self.page, page);
                    if !matches!(left, Page::Loading(_) | Page::Failed(..)) {
                        self.ahead.push(left);
                    }
                }
                Vec::new()
            }
            "forward" => {
                self.library_wide = false;
                if let Some(page) = self.ahead.pop() {
                    self.menu = None;
                    let left = std::mem::replace(&mut self.page, page);
                    self.history.push(left);
                }
                Vec::new()
            }
            // Shuffled, a page starts anywhere in itself; otherwise, at the top of what it lists.
            "page-play" | "stuck-play" => {
                let top = self.page_rows().first().map_or(0, |(place, _)| *place);
                self.play_page(if self.player.shuffle {
                    fastrand::usize(..self.page_tracks().len().max(1))
                } else {
                    top
                })
            }
            "page-sort" | "page-sort-close" => {
                self.sort_open = id == "page-sort" && !self.sort_open;
                Vec::new()
            }
            // From the menu beside the search: the page's own order, or one of its columns.
            _ if id.starts_with("page-sort:") => {
                let key = &id["page-sort:".len()..];
                self.page_sort = (key != "own").then(|| TableSort {
                    key: key.to_owned(),
                    descending: false,
                });
                self.sort_open = false;
                Vec::new()
            }
            // From the head of a column: up, down, and the page's own order again.
            // A row is selected by a click, and a click elsewhere on the page lets it go.
            _ if id.starts_with("select:") => {
                self.selected_row = Some(id["select:".len()..].to_owned());
                self.selecting = None;
                Vec::new()
            }
            // A phone's select mode survives a click elsewhere; the desktop's selection does not.
            "deselect" => {
                self.selected_row = None;
                if !self.mobile {
                    self.selecting = None;
                }
                Vec::new()
            }
            // Ctrl or Cmd click: the picked rows, with this one toggled; it becomes the anchor.
            _ if id.starts_with("select-more:") => {
                let row = id["select-more:".len()..].to_owned();
                let mut picked = self
                    .selecting
                    .clone()
                    .unwrap_or_else(|| self.selected_row.iter().cloned().collect());
                match picked.iter().position(|picked| *picked == row) {
                    Some(at) => {
                        picked.remove(at);
                    }
                    None => picked.push(row.clone()),
                }
                self.selecting = (!picked.is_empty()).then_some(picked);
                self.selected_row = Some(row);
                Vec::new()
            }
            // Shift click: every row between the anchor and this one, in the order shown.
            _ if id.starts_with("select-range:") => {
                let row = id["select-range:".len()..].to_owned();
                let shown: Vec<String> = self
                    .page_rows()
                    .iter()
                    .map(|(place, _)| format!("page-track:{place}"))
                    .collect();
                let at = |wanted: &str| shown.iter().position(|shown| shown == wanted);
                let anchor = self
                    .selected_row
                    .clone()
                    .filter(|anchor| at(anchor).is_some())
                    .unwrap_or_else(|| row.clone());
                self.selecting = Some(match (at(&anchor), at(&row)) {
                    (Some(from), Some(to)) => shown[from.min(to)..=from.max(to)].to_vec(),
                    _ => vec![row],
                });
                self.selected_row = Some(anchor);
                Vec::new()
            }
            // On a phone, picking all again clears the picks; on the desktop it always picks all.
            "select-all" => {
                let shown: Vec<String> = self
                    .page_rows()
                    .iter()
                    .map(|(place, _)| format!("page-track:{place}"))
                    .collect();
                let all_picked = self
                    .selecting
                    .as_ref()
                    .is_some_and(|picked| shown.iter().all(|row| picked.contains(row)));
                let picked = if self.mobile && all_picked {
                    Vec::new()
                } else {
                    shown
                };
                self.selecting = Some(picked).filter(|picked| self.mobile || !picked.is_empty());
                Vec::new()
            }
            // A playlist's edit mode reorders and removes its own songs, so it takes the order back.
            "edit-mode" => {
                if matches!(self.page, Page::Playlist(_)) {
                    self.page_sort = None;
                    self.editing_playlist = true;
                }
                Vec::new()
            }
            "edit-done" => {
                self.editing_playlist = false;
                Vec::new()
            }
            _ if id.starts_with("edit-remove:") => {
                let index = &id["edit-remove:".len()..];
                if self.editing_playlist
                    && self.page_sort.is_none()
                    && self.page_search.trim().is_empty()
                {
                    return self.act("remove", &format!("page-track:{index}"));
                }
                Vec::new()
            }
            _ if id.starts_with("edit-move:") => {
                let mut places = id["edit-move:".len()..]
                    .split(':')
                    .map(|place| place.parse::<usize>().ok());
                if let (Some(Some(from)), Some(Some(to))) = (places.next(), places.next()) {
                    if let Page::Playlist(playlist) = self.page {
                        if self.editing_playlist
                            && self.page_sort.is_none()
                            && self.page_search.trim().is_empty()
                            && self.collection.move_track(playlist, from, to)
                        {
                            self.playlist_revision += 1;
                        }
                    }
                }
                Vec::new()
            }
            // A phone's select mode: its rows are picked, then one action takes them all.
            "select-mode" => {
                self.selecting = Some(Vec::new());
                Vec::new()
            }
            "select-cancel" => {
                self.selecting = None;
                Vec::new()
            }
            _ if id.starts_with("select-toggle:") => {
                let row = &id["select-toggle:".len()..];
                if let Some(rows) = self.selecting.as_mut() {
                    match rows.iter().position(|picked| picked == row) {
                        Some(at) => {
                            rows.remove(at);
                        }
                        None => rows.push(row.to_owned()),
                    }
                }
                Vec::new()
            }
            "select-queue" => {
                let rows = self.selected_in_page_order();
                self.selecting = None;
                rows.iter().flat_map(|row| self.act("queue", row)).collect()
            }
            "select-remove" => {
                let rows = self.selected_in_page_order();
                self.selecting = None;
                self.bulk_act("remove", rows)
            }
            "select-like" | "select-download" => {
                let action = if id == "select-like" { "like" } else { "save" };
                let rows = self.selected_in_page_order();
                self.selecting = None;
                self.bulk_act(action, rows)
            }
            "select-top" | "select-bottom" => {
                self.move_picked(id == "select-top");
                self.selecting = None;
                Vec::new()
            }
            // "Add to playlist" opens its picker over the picked rows, if there are any.
            "select-add" => {
                self.picking_playlist =
                    self.selecting.as_ref().is_some_and(|rows| !rows.is_empty());
                Vec::new()
            }
            "picker-close" => {
                self.picking_playlist = false;
                Vec::new()
            }
            // A new list takes the picked rows in the page's order, and opens as the others do.
            "picker-new" => {
                let rows = self.selected_in_page_order();
                self.selecting = None;
                self.picking_playlist = false;
                let id = self.collection.create(Draft {
                    name: self.collection.numbered_name(false),
                    ..Draft::default()
                });
                for row in &rows {
                    self.act(&format!("add-{id}"), row);
                }
                self.go(Page::Playlist(id));
                return self.page_covers();
            }
            _ if id.starts_with("select-add:") => {
                let rows = self.selected_in_page_order();
                self.selecting = None;
                self.picking_playlist = false;
                let add = format!("add-{}", &id["select-add:".len()..]);
                for row in &rows {
                    self.act(&add, row);
                }
                Vec::new()
            }
            _ if id.starts_with("tracks:sort:") => {
                self.page_sort =
                    TableSort::toggled(self.page_sort.take(), &id["tracks:sort:".len()..]);
                Vec::new()
            }
            // A double click on a boundary gives its columns their default widths again.
            "tracks:resize:reset" => {
                self.settings.table_columns = TableColumns {
                    order: self.settings.table_columns.order,
                    ..TableColumns::default()
                };
                Vec::new()
            }
            "tracks:column:album" => {
                self.settings.hidden_columns.album = !self.settings.hidden_columns.album;
                Vec::new()
            }
            "tracks:column:date" => {
                self.settings.hidden_columns.date = !self.settings.hidden_columns.date;
                Vec::new()
            }
            "tracks:column:duration" => {
                self.settings.hidden_columns.duration = !self.settings.hidden_columns.duration;
                Vec::new()
            }
            // The queue is a face of the right panel: its button opens the panel on it, and
            // closes the panel from it.
            "page-search" => {
                self.search_page(!self.page_searching);
                Vec::new()
            }
            // A phone's cross inside the field empties it and leaves it open, its keyboard up.
            "page-search-clear" => {
                self.page_search.clear();
                self.focus = Some("page-query".to_owned());
                Vec::new()
            }
            // Its button in the bar, and the link under what comes next in the panel.
            "queue" | "next-queue" => {
                self.queue_open = !self.queue_open;
                self.activity_open = false;
                if self.mobile {
                    return self.upcoming_covers();
                }
                self.open_side(Side::Right, self.queue_open);
                let mut commands = self.upcoming_covers();
                commands.extend(self.ask_about());
                commands
            }
            "queue-dismiss" if self.mobile => {
                self.queue_open = false;
                Vec::new()
            }
            // The bar's friends button: the same face switch, for the listen-together activity.
            "activity" => {
                self.activity_open = !self.activity_open;
                self.queue_open = false;
                self.open_side(Side::Right, self.activity_open);
                self.ask_about()
            }
            // The lyrics are a page: their button opens it, and leaves it for the one before.
            "lyrics" => {
                if self.lyrics_open() {
                    self.page = self.history.pop().unwrap_or(Page::Search);
                } else {
                    self.go(Page::Lyrics);
                }
                self.ask_lyrics()
            }
            "retry-lyrics" => {
                let retry = self.current().zip(self.lyrics.as_ref()).is_some_and(
                    |(track, (id, lyrics))| {
                        *id == track.id
                            && match lyrics {
                                Lyrics::Failed { retry_at, .. } => Instant::now() >= *retry_at,
                                Lyrics::Missing => true,
                                _ => false,
                            }
                    },
                );
                if retry {
                    self.lyrics = None;
                    self.ask_lyrics()
                } else {
                    Vec::new()
                }
            }
            _ if id.starts_with("heard:") => {
                let index = id["heard:".len()..]
                    .parse::<usize>()
                    .ok()
                    .filter(|index| *index < self.collection.heard.len());
                index
                    .map(|index| Command::PlayList {
                        tracks: self.collection.heard.clone(),
                        index,
                    })
                    .into_iter()
                    .collect()
            }
            _ if id.starts_with("today:") => {
                let index = id["today:".len()..]
                    .parse::<usize>()
                    .ok()
                    .filter(|index| *index < self.recent_picks.len());
                index
                    .map(|index| Command::PlayList {
                        tracks: self.recent_picks.clone(),
                        index,
                    })
                    .into_iter()
                    .collect()
            }
            _ if id.starts_with("liked-track:") => {
                let index = id["liked-track:".len()..]
                    .parse::<usize>()
                    .ok()
                    .filter(|index| *index < self.collection.liked.len());
                index
                    .map(|index| Command::PlayList {
                        tracks: self.collection.liked.clone(),
                        index,
                    })
                    .into_iter()
                    .collect()
            }
            _ if id.starts_with("made:") => {
                if let Some(mix) = self.mix_at(id) {
                    self.go(Page::Mix(mix));
                }
                Vec::new()
            }
            "artist-radio" => {
                if let Some((seed, tracks)) = self.artist_radio() {
                    let mix = Mix {
                        kind: MixKind::Artist(seed.clone()),
                        tracks: std::iter::once(seed).chain(tracks).cloned().collect(),
                    };
                    self.go(Page::Mix(mix));
                }
                Vec::new()
            }
            "artist-copy-link" => {
                if let Page::Artist(artist) = &self.page {
                    self.copy = Some(format!("https://music.youtube.com/browse/{}", artist.id));
                }
                Vec::new()
            }
            _ if id.starts_with("lyric:") => {
                // A line that is clicked is sung from its start.
                let line = id["lyric:".len()..]
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| self.lines().get(index));
                line.map(|line| Command::Seek(line.at_ms as f64 / 1000.0))
                    .into_iter()
                    .collect()
            }
            // The bell opens what is new, and leaves it for the page before. Opened, it has
            // all been looked at; what was still to be stays apart while the page shows.
            "lyrics-translate" => {
                self.settings.translate_lyrics = !self.settings.translate_lyrics;
                // Turned on again after a failure, it is asked for anew.
                if matches!(self.translation, Some((_, _, Translation::Failed))) {
                    self.translation = None;
                }
                self.ask_translation()
            }
            "patches" | "patches-retry" => {
                if self.page != Page::Patches {
                    self.go(Page::Patches);
                }
                // Keep the included notes on screen while the history is refreshed.
                if self.patches_asked && !matches!(self.patches, Some(Err(_))) {
                    return Vec::new();
                }
                let bundled = Patch::bundled();
                self.patches = (!bundled.is_empty()).then_some(Ok(bundled));
                self.patches_asked = true;
                vec![Command::Patches]
            }
            "news" => {
                self.update_toast = false;
                if self.page == Page::News {
                    self.page = self.history.pop().unwrap_or(Page::Search);
                    return Vec::new();
                }
                self.go(Page::News);
                self.news_fresh = self
                    .collection
                    .news
                    .iter()
                    .filter(|(_, unseen)| *unseen)
                    .count();
                self.collection
                    .news
                    .iter_mut()
                    .for_each(|(_, unseen)| *unseen = false);
                let covers: Vec<Option<String>> = self
                    .collection
                    .news
                    .iter()
                    .map(|(album, _)| album.artwork_url.clone())
                    .collect();
                cover_requests(&mut self.covers, &mut self.artwork_order, &covers)
            }
            // The card of a later version leads straight to What's New, closing any popover or
            // full-screen mode that could obscure it, and never toggling back away from News.
            "update-toast" => {
                self.account_open = false;
                self.output_open = false;
                self.device_open = false;
                self.sleep_open = false;
                self.cinema = false;
                self.cinema_rendition = false;
                self.update_toast = false;
                if self.page != Page::News {
                    self.click("news")
                } else {
                    Vec::new()
                }
            }
            "update-toast-close" => {
                self.update_toast = false;
                Vec::new()
            }
            // The later version is taken in by the app itself where its release has this
            // system's program; where not, its page is opened for the user to fetch it.
            "update-get" => match (&self.update, &self.updating) {
                (Some(release), Updating::Idle | Updating::Failed(_))
                    if release.program.is_some() =>
                {
                    self.updating = Updating::Fetching(0.0);
                    vec![Command::InstallUpdate(release.clone())]
                }
                (Some(release), Updating::Idle | Updating::Failed(_)) => {
                    self.open_url = Some(release.page.clone());
                    Vec::new()
                }
                _ => Vec::new(),
            },
            "update-page" => {
                self.open_url = self.update.as_ref().map(|release| release.page.clone());
                Vec::new()
            }
            "update-restart" => {
                self.restart = self.updating == Updating::Ready;
                Vec::new()
            }
            // What plays over the whole window, and back.
            "cinema" => {
                self.cinema = !self.cinema;
                self.cinema_rendition = false;
                self.resound()
            }
            "song-video" if self.can_switch_to_video() => {
                self.cinema = true;
                self.cinema_rendition = true;
                self.resound()
            }
            "song-audio" if self.cinema => {
                self.cinema = false;
                self.cinema_rendition = false;
                self.resound()
            }
            // Each panel is shut from its own header and opened from the bar above.
            "toggle-panel" | "toggle-panel-open" | "setting:player-panel" => {
                self.open_side(Side::Right, !self.panel_open);
                (self.queue_open, self.activity_open) = (false, false);
                self.ask_about()
            }
            "toggle-library" | "toggle-library-open" | "setting:library-panel" => {
                // Closing the library, or folding it back, leaves the expanded width.
                self.library_wide = false;
                self.open_side(Side::Left, !self.library_open);
                Vec::new()
            }
            "home" => {
                self.mobile_search = false;
                self.library_wide = false;
                self.page = Page::Search;
                self.history.clear();
                self.ahead.clear();
                self.query.clear();
                self.submitted = None;
                self.searching = false;
                self.search_due = None;
                self.search_error = None;
                self.found = Found::default();
                self.ask_picks()
            }
            "mobile-search" => {
                self.mobile_search = true;
                if self.page != Page::Search {
                    self.go(Page::Search);
                }
                self.focus = Some("search".into());
                Vec::new()
            }
            "search-submit" => self.search(),
            "mobile-library" => {
                self.mobile_search = false;
                if self.page != Page::Library {
                    self.go(Page::Library);
                }
                Vec::new()
            }
            "mobile-playing" => {
                if self.current().is_some() && self.page != Page::Playing {
                    self.go(Page::Playing);
                }
                let mut commands = self.ask_lyrics();
                commands.extend(self.ask_about());
                commands
            }
            // A phone gives it a page; a window, a popover.
            "equalizer" if self.mobile => {
                if self.page != Page::Equalizer {
                    self.go(Page::Equalizer);
                }
                Vec::new()
            }
            "equalizer" => {
                self.equalizer_open = !self.equalizer_open;
                Vec::new()
            }
            // The sleeve of a card plays its track, or pauses it when it is the one playing.
            "share-card" | "song-card" => {
                let track = if id == "share-card" {
                    self.sharing.clone()
                } else {
                    self.page_tracks().first().cloned()
                };
                match track {
                    Some(track) if self.current().is_some_and(|current| current.id == track.id) => {
                        vec![Command::PlayPause]
                    }
                    Some(track) => vec![Command::PlayList {
                        tracks: vec![track],
                        index: 0,
                    }],
                    None => Vec::new(),
                }
            }
            "share-copy" => {
                self.copy = self.sharing.as_ref().map(share_link);
                self.copied = self.copy.is_some();
                Vec::new()
            }
            "share-close" => {
                self.sharing = None;
                self.share_lyrics = false;
                Vec::new()
            }
            "share-tab:song" | "share-tab:lyrics" => {
                self.share_lyrics = id == "share-tab:lyrics" && !self.share_lines().is_empty();
                Vec::new()
            }
            "share-system" => {
                self.share_out = self.sharing.as_ref().map(|track| {
                    let link = share_link(track);
                    let lines = if self.share_lyrics {
                        self.share_lines()
                    } else {
                        Vec::new()
                    };
                    if lines.is_empty() {
                        format!("{} · {}\n{link}", track.title, track.artist)
                    } else {
                        format!(
                            "{}\n\n{} · {}\n{link}",
                            lines.join("\n"),
                            track.title,
                            track.artist
                        )
                    }
                });
                Vec::new()
            }
            part if part.starts_with("settings-part:") => {
                if let Some(part) = SettingsPart::ALL
                    .into_iter()
                    .find(|known| part.strip_prefix("settings-part:") == Some(known.slug()))
                {
                    self.go(Page::SettingsPart(part));
                }
                Vec::new()
            }
            "settings" => {
                if self.page != Page::Settings {
                    self.go(Page::Settings);
                }
                // The page names the chosen device, so it needs their list.
                self.outputs_loading = true;
                self.outputs_error = None;
                vec![Command::Outputs]
            }
            "setting:outputs-refresh" => {
                if self.outputs_loading {
                    return Vec::new();
                }
                self.outputs_loading = true;
                self.outputs_error = None;
                vec![Command::Outputs]
            }
            "setting:output" => {
                self.output_open = !self.output_open;
                if self.output_open {
                    self.outputs_loading = true;
                    self.outputs_error = None;
                    vec![Command::Outputs]
                } else {
                    Vec::new()
                }
            }
            // The bar's own way to where it sounds, as Spotify's "Connect to a device".
            "device" => {
                self.device_open = !self.device_open;
                if self.device_open {
                    self.outputs_loading = true;
                    self.outputs_error = None;
                    vec![Command::Outputs]
                } else {
                    Vec::new()
                }
            }
            "device-dismiss" => {
                self.device_open = false;
                Vec::new()
            }
            "sleep" => {
                self.sleep_open = !self.sleep_open;
                Vec::new()
            }
            "sleep-dismiss" => {
                self.sleep_open = false;
                Vec::new()
            }
            _ if id.starts_with("sleep:") => {
                use crate::player::SleepAfter;
                self.sleep_open = false;
                let after = match &id["sleep:".len()..] {
                    "end" => Some(SleepAfter::EndOfSong),
                    "off" => None,
                    minutes => match minutes.parse() {
                        Ok(minutes) => Some(SleepAfter::Minutes(minutes)),
                        Err(_) => return Vec::new(),
                    },
                };
                vec![Command::Sleep(after)]
            }
            // What plays, in the right panel: shown if it was not, or the panel shut.
            // What plays, handed around from its own panel.
            "now-share" => {
                self.sharing = self.current().cloned();
                self.copied = false;
                Vec::new()
            }
            // The account's menu: whose Surco this is, and its ways out.
            "account" => {
                self.account_open = !self.account_open;
                Vec::new()
            }
            "account-dismiss" => {
                self.account_open = false;
                Vec::new()
            }
            "panel-more" => {
                self.panel_more_open = !self.panel_more_open;
                Vec::new()
            }
            "panel-more-dismiss" => {
                self.panel_more_open = false;
                Vec::new()
            }
            "onboarding-taste" => self.begin_onboarding(true),
            "account-handoff" => {
                let handoff = Handoff::default();
                let serve = Command::Serve(self.bundle(handoff.parts));
                self.handoff = Some(handoff);
                vec![serve]
            }
            "handoff-close" => {
                self.handoff = None;
                vec![Command::StopServing]
            }
            "handoff-tab:receive" if self.mobile => {
                let Some(handoff) = self.handoff.as_mut() else {
                    return Vec::new();
                };
                *handoff = Handoff {
                    receiving: true,
                    inbox: true,
                    ..Handoff::default()
                };
                vec![Command::Inbox]
            }
            "handoff-tab:send" | "handoff-tab:receive" => {
                let Some(handoff) = self.handoff.as_mut() else {
                    return Vec::new();
                };
                handoff.receiving = id == "handoff-tab:receive";
                handoff.parts = Parts::default();
                handoff.offer = None;
                if handoff.receiving {
                    return vec![Command::StopServing];
                }
                handoff.inbox = false;
                handoff.typing = false;
                handoff.pushed = None;
                handoff.pushing = false;
                handoff.push_code.clear();
                let parts = handoff.parts;
                vec![Command::Serve(self.bundle(parts))]
            }
            "handoff-type" | "handoff-type-back" => {
                if let Some(handoff) = self.handoff.as_mut() {
                    handoff.typing = id == "handoff-type";
                }
                Vec::new()
            }
            _ if id.starts_with("handoff-part:") => {
                let Some(handoff) = self.handoff.as_mut() else {
                    return Vec::new();
                };
                if let Some(part) = handoff.parts.by_name(&id["handoff-part:".len()..]) {
                    *part = !*part;
                }
                if handoff.receiving || handoff.push_to.is_some() {
                    return Vec::new();
                }
                let parts = handoff.parts;
                vec![Command::Serve(self.bundle(parts))]
            }
            "handoff-scan" => vec![Command::ScanCode],
            // A phone sends what was chosen to the television whose code it read.
            "handoff-push" => {
                let Some(handoff) = self.handoff.as_mut().filter(|handoff| !handoff.pushing) else {
                    return Vec::new();
                };
                let Some(to) = handoff
                    .push_to
                    .clone()
                    .or_else(|| handoff::locate(&handoff.push_code))
                else {
                    handoff.pushed = Some(Err(t!("state-handoff-bad-address").into_owned()));
                    return Vec::new();
                };
                let parts = handoff.parts;
                let bundle = self.bundle(parts);
                let handoff = self.handoff.as_mut().unwrap();
                handoff.pushing = true;
                handoff.pushed = None;
                vec![Command::Push { to, bundle }]
            }
            "crop-done" => match self.cropping.take() {
                Some(crop) => {
                    let (x, y, side) = crop.square();
                    vec![Command::KeepPicture {
                        of: crop.of,
                        bytes: crop.bytes,
                        x,
                        y,
                        side,
                    }]
                }
                None => Vec::new(),
            },
            "crop-cancel" => {
                self.cropping = None;
                Vec::new()
            }
            "handoff-copy" => {
                self.copy = self
                    .handoff
                    .as_ref()
                    .and_then(|handoff| handoff.offer.as_ref()?.as_ref().ok())
                    .map(|(offer, _)| offer.code.clone());
                Vec::new()
            }
            "handoff-fetch" => {
                let Some(handoff) = self.handoff.as_mut() else {
                    return Vec::new();
                };
                match handoff::locate(&handoff.address) {
                    Some(url) => {
                        handoff.fetching = true;
                        handoff.fetched = None;
                        vec![Command::Fetch(url)]
                    }
                    None => {
                        handoff.fetched = Some(Err(t!("state-handoff-bad-address").into_owned()));
                        Vec::new()
                    }
                }
            }
            "handoff-take" => {
                let Some(handoff) = self.handoff.take() else {
                    return Vec::new();
                };
                match handoff.fetched {
                    Some(Ok(bundle)) => {
                        let mut commands = self.take_in(bundle, handoff.parts);
                        // A television's inbox closes once what came is in.
                        if handoff.inbox {
                            commands.push(Command::StopServing);
                        }
                        // An account brought in on the first run is the end of its steps.
                        if self.onboarding.is_some() {
                            self.end_first_run();
                        }
                        commands
                    }
                    _ => Vec::new(),
                }
            }
            // A whole list kept for listening without a network, or let go once all of it is.
            "page-download" => match self.page_downloaded() {
                Some(_) => {
                    let tracks = self.page_tracks().to_vec();
                    self.download(&tracks)
                }
                None => Vec::new(),
            },
            "page-more" => {
                self.page_more_open = !self.page_more_open;
                Vec::new()
            }
            "page-more-dismiss" => {
                self.page_more_open = false;
                Vec::new()
            }
            "account-profile" => {
                if self.page != Page::Profile {
                    self.go(Page::Profile);
                }
                Vec::new()
            }
            // A picture of its own for the list shown, or for the account, chosen from the
            // computer's files.
            "playlist-picture" => match self.page {
                Page::Playlist(id) => vec![Command::PickPicture(PictureFor::Playlist(id))],
                _ => Vec::new(),
            },
            "playlist-picture-remove" => {
                if let Page::Playlist(id) = self.page {
                    if let Some(playlist) = self.collection.playlist_mut(id) {
                        playlist.picture = None;
                    }
                }
                Vec::new()
            }
            "pl-cover-menu" => {
                if let Page::Playlist(id) = self.page {
                    self.cover_view = Some(PictureFor::Playlist(id));
                }
                Vec::new()
            }
            "cover-view-change" => {
                self.cover_menu = self.cover_view;
                Vec::new()
            }
            "cover-view-close" => {
                self.cover_view = None;
                self.cover_menu = None;
                Vec::new()
            }
            "cover-menu-library" => self
                .cover_menu
                .take()
                .map(Command::PickPicture)
                .into_iter()
                .collect(),
            "cover-menu-camera" => self
                .cover_menu
                .take()
                .map(Command::TakePicture)
                .into_iter()
                .collect(),
            "cover-menu-remove" => {
                match self.cover_menu.take() {
                    Some(PictureFor::Playlist(id)) => {
                        if let Some(playlist) = self.collection.playlist_mut(id) {
                            playlist.picture = None;
                        }
                    }
                    Some(PictureFor::Profile) => self.profile.picture = None,
                    None => {}
                }
                Vec::new()
            }
            "cover-menu-close" => {
                self.cover_menu = None;
                Vec::new()
            }
            "profile-cover-menu" => {
                self.cover_view = Some(PictureFor::Profile);
                Vec::new()
            }
            "profile-picture" => vec![Command::PickPicture(PictureFor::Profile)],
            "profile-picture-remove" => {
                self.profile.picture = None;
                Vec::new()
            }
            "profile-edit" => {
                self.profile_draft = Some(self.profile.name.clone());
                Vec::new()
            }
            "profile-cancel" => {
                self.profile_draft = None;
                Vec::new()
            }
            "profile-save" => {
                // A blank name is not saved: the draft stays open until it has one.
                if self
                    .profile_draft
                    .as_deref()
                    .is_some_and(|draft| draft.trim().is_empty())
                {
                    return Vec::new();
                }
                if let Some(name) = self.profile_draft.take() {
                    self.profile.name = name.trim().chars().take(PROFILE_NAME_MOST).collect();
                }
                Vec::new()
            }
            // From the account's menu, the devices, the queue or a phone's sheet of them.
            "together" => {
                self.device_open = false;
                self.account_open = false;
                if self.page != Page::Together {
                    self.go(Page::Together);
                }
                Vec::new()
            }
            "room-host" => {
                self.room_error = None;
                self.room_wanted = true;
                vec![Command::RoomHost {
                    name: self.profile.shown().to_owned(),
                }]
            }
            "room-join" => {
                if !crate::together::code_shape(&self.room_code) {
                    self.room_error = Some(t!("common-together-bad-code").into_owned());
                    return Vec::new();
                }
                self.room_error = None;
                self.room_wanted = true;
                vec![Command::RoomJoin {
                    code: self.room_code.clone(),
                    name: self.profile.shown().to_owned(),
                }]
            }
            "room-leave" => {
                self.room = None;
                self.room_invite = false;
                self.room_wanted = false;
                vec![Command::RoomOrder(crate::room::Order::Leave)]
            }
            "room-open" => {
                let Some(room) = self.room.as_ref() else {
                    return Vec::new();
                };
                vec![Command::RoomOrder(crate::room::Order::Open(!room.open))]
            }
            "room-send" => {
                let text = std::mem::take(&mut self.room_chat);
                if text.trim().is_empty() {
                    return Vec::new();
                }
                vec![Command::RoomOrder(crate::room::Order::Chat(
                    text.trim().to_owned(),
                ))]
            }
            "room-copy" => {
                self.copy = self.room.as_ref().map(|room| room.code.clone());
                Vec::new()
            }
            "room-invite" => {
                self.room_invite = self.room.is_some();
                Vec::new()
            }
            "room-invite-close" => {
                self.room_invite = false;
                Vec::new()
            }
            // A reaction to what plays, for everyone in the room.
            _ if id.starts_with("room-react:") => {
                let emoji = &id["room-react:".len()..];
                if self.room.is_none() || !crate::together::REACTIONS.contains(&emoji) {
                    return Vec::new();
                }
                vec![Command::RoomOrder(crate::room::Order::React(
                    emoji.to_owned(),
                ))]
            }
            // Opened, it listens at once, as Shazam's does; again, it starts over.
            "recognize" | "recognize-again" => {
                if self.page != Page::Recognize {
                    self.go(Page::Recognize);
                }
                if self.hearing.is_some() {
                    return Vec::new();
                }
                self.hearing = Some((0.0, 0.0));
                self.recognized = None;
                vec![Command::Recognize]
            }
            "recognize-stop" => {
                self.hearing = None;
                vec![Command::StopRecognizing]
            }
            // What was named, looked for in the catalog.
            "recognized-search" => {
                let Some(Ok(Some(found))) = &self.recognized else {
                    return Vec::new();
                };
                self.query = format!("{} {}", found.title, found.artist);
                self.search()
            }
            _ if id.starts_with("recognized:") => {
                let Some(found) = id["recognized:".len()..]
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| self.collection.recognized.get(index))
                else {
                    return Vec::new();
                };
                self.query = format!("{} {}", found.title, found.artist);
                self.search()
            }
            "scrobble-open:lastfm" => {
                self.scrobble_open = Some(crate::scrobble::Service::LastFm);
                Vec::new()
            }
            "scrobble-open:listenbrainz" => {
                self.scrobble_open = Some(crate::scrobble::Service::ListenBrainz);
                Vec::new()
            }
            "scrobble-dismiss" => {
                self.scrobble_open = None;
                Vec::new()
            }
            "scrobble:listenbrainz" => {
                use crate::scrobble::{Service, SignIn};
                let form = &mut self.scrobble_form;
                if form.token.trim().is_empty() || form.busy.is_some() {
                    return Vec::new();
                }
                form.busy = Some(Service::ListenBrainz);
                form.error = None;
                vec![Command::ScrobbleSignIn(SignIn::ListenBrainz {
                    token: form.token.clone(),
                })]
            }
            "scrobble:lastfm" => {
                use crate::scrobble::{Service, SignIn};
                let form = &mut self.scrobble_form;
                if [&form.key, &form.secret, &form.user, &form.password]
                    .iter()
                    .any(|field| field.trim().is_empty())
                    || form.busy.is_some()
                {
                    return Vec::new();
                }
                form.busy = Some(Service::LastFm);
                form.error = None;
                vec![Command::ScrobbleSignIn(SignIn::LastFm {
                    key: form.key.clone(),
                    secret: form.secret.clone(),
                    user: form.user.clone(),
                    password: form.password.clone(),
                })]
            }
            "scrobble:listenbrainz-out" => {
                self.scrobbling.listenbrainz = None;
                Vec::new()
            }
            "scrobble:lastfm-out" => {
                self.scrobbling.lastfm = None;
                Vec::new()
            }
            "replay" => {
                if self.page != Page::Replay {
                    self.go(Page::Replay);
                }
                if !matches!(self.replay_period, crate::replay::Period::PastYear(_)) {
                    self.replay_period = crate::replay::Period::Year;
                }
                let mut commands = self.replay_covers();
                commands.extend(self.genre_requests());
                commands
            }
            "wrapped-open" => self
                .prepare_wrapped()
                .map_or_else(Vec::new, |(_, commands)| commands),
            // A song of the open Wrapped, by its id: the slide's own or the one picked in a list.
            _ if id.starts_with("wrapped-song:") => {
                let wanted = &id["wrapped-song:".len()..];
                let Some(track) = self
                    .wrapped_songs
                    .as_ref()
                    .and_then(|songs| songs.iter().find(|song| song.id == wanted))
                    .cloned()
                else {
                    return Vec::new();
                };
                if self.current().is_some_and(|current| current.id == track.id) {
                    return if self.player.playing {
                        Vec::new()
                    } else {
                        vec![Command::PlayPause]
                    };
                }
                self.story_play(track)
            }
            // Toggle play/pause for a specific Wrapped track (starts it if another is loaded).
            _ if id.starts_with("wrapped-toggle:") => {
                let wanted = &id["wrapped-toggle:".len()..];
                let Some(track) = self
                    .wrapped_songs
                    .as_ref()
                    .and_then(|songs| songs.iter().find(|song| song.id == wanted))
                    .cloned()
                else {
                    return Vec::new();
                };
                if self.current().is_some_and(|current| current.id == track.id) {
                    return vec![Command::PlayPause];
                }
                self.story_play(track)
            }
            "wrapped-pause" if self.wrapped_songs.is_some() && self.player.playing => {
                vec![Command::PlayPause]
            }
            "wrapped-resume"
                if self.wrapped_songs.is_some()
                    && !self.player.playing
                    && self.current().is_some() =>
            {
                vec![Command::PlayPause]
            }
            "wrapped-mute" if self.wrapped_songs.is_some() => vec![Command::PlayPause],
            "wrapped-close" => {
                if self.wrapped_songs.take().is_none() {
                    return Vec::new();
                }
                let moment = self.story_moment.take();
                match self.story_return.take() {
                    Some((tracks, position, playing)) => vec![Command::Return {
                        tracks,
                        position,
                        playing,
                    }],
                    None if moment.is_some() && self.player.playing => vec![Command::PlayPause],
                    None => Vec::new(),
                }
            }
            "replay-open-story" => {
                if self.page != Page::Replay {
                    self.go(Page::Replay);
                }
                self.click("replay-story")
            }
            "replay-story" => {
                if self.replay_story.is_some() {
                    return Vec::new();
                }
                let summary = self.replay();
                let steps = if self.mobile {
                    summary.mobile_story()
                } else {
                    summary.story()
                };
                if steps.is_empty() {
                    return Vec::new();
                }
                self.replay_story_data =
                    Some(Arc::new(crate::replay::StoryData { summary, steps }));
                if let Some(listening) = &mut self.listening {
                    listening.since = None;
                }
                // What plays is put back as it was when the story ends.
                self.story_return = self.current().cloned().map(|current| {
                    (
                        std::iter::once(current)
                            .chain(self.player.upcoming.iter().cloned())
                            .collect(),
                        self.player.position,
                        self.player.playing,
                    )
                });
                self.replay_story = Some(Story::at_step(0, Instant::now()));
                let mut commands = self.replay_covers();
                commands.extend(self.story_sound());
                commands
            }
            // Past the last step the story ends; before the first it starts that one again.
            "story-next" => {
                let Some(story) = self.replay_story else {
                    return Vec::new();
                };
                if self
                    .replay_story_data
                    .as_ref()
                    .is_none_or(|data| story.step + 1 >= data.steps.len())
                {
                    return self.click("story-close");
                }
                self.replay_story = Some(Story::at_step(story.step + 1, Instant::now()));
                self.story_sound()
            }
            "story-back" => {
                let Some(story) = self.replay_story else {
                    return Vec::new();
                };
                self.replay_story =
                    Some(Story::at_step(story.step.saturating_sub(1), Instant::now()));
                self.story_sound()
            }
            "story-restart" => {
                if self.replay_story.is_none() {
                    return Vec::new();
                }
                self.replay_story = Some(Story::at_step(0, Instant::now()));
                self.story_sound()
            }
            // Held, its step stays and its song is quiet; let go, both go on.
            "story-pause" => {
                let Some(story) = self.replay_story.as_mut() else {
                    return Vec::new();
                };
                let now = Instant::now();
                match story.paused.take() {
                    Some(paused) => {
                        story.since += now.duration_since(paused);
                        if !self.player.playing && self.story_moment.is_some() {
                            vec![Command::PlayPause]
                        } else {
                            Vec::new()
                        }
                    }
                    None => {
                        story.paused = Some(now);
                        if self.player.playing {
                            vec![Command::PlayPause]
                        } else {
                            Vec::new()
                        }
                    }
                }
            }
            "story-hold" => {
                let Some(story) = self.replay_story.as_mut() else {
                    return Vec::new();
                };
                if story.paused.is_some() {
                    return Vec::new();
                }
                story.paused = Some(Instant::now());
                if self.player.playing {
                    vec![Command::PlayPause]
                } else {
                    Vec::new()
                }
            }
            "story-release" => {
                let Some(story) = self.replay_story.as_mut() else {
                    return Vec::new();
                };
                let Some(paused) = story.paused.take() else {
                    return Vec::new();
                };
                story.since += Instant::now().duration_since(paused);
                if !self.player.playing && self.story_moment.is_some() {
                    vec![Command::PlayPause]
                } else {
                    Vec::new()
                }
            }
            // The face in front goes behind the others, the next comes forward. In the story its
            // step is held while it is looked at, as it is for a song chosen from a list.
            "replay-deck" => {
                let now = Instant::now();
                self.replay_deck.retarget_with_motion(
                    self.replay_deck.target() + 1.0,
                    now,
                    DECK_TURN,
                    !self.motion,
                );
                if let Some(story) = self.replay_story.as_mut() {
                    story.paused.get_or_insert(now);
                }
                Vec::new()
            }
            // A song of the story's lists: its moment, or held and let go again if it is the one
            // playing. The step is held, so the story does not go on while it is heard.
            _ if id.starts_with("story-song:")
                || id.starts_with("story-artist:")
                || id.starts_with("story-album:") =>
            {
                let Some(data) = self.replay_story_data.as_deref() else {
                    return Vec::new();
                };
                let summary = &data.summary;
                let (list, index) = id
                    .split_once(':')
                    .map_or(("", ""), |(list, index)| (list, index));
                let ranked = match list {
                    "story-song" => &summary.top_songs,
                    "story-album" => &summary.top_albums,
                    _ => &summary.top_artists,
                };
                let Some(track) = index
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| ranked.get(index))
                    .map(|ranked| ranked.track.clone())
                else {
                    return Vec::new();
                };
                if let Some(story) = self.replay_story.as_mut() {
                    story.paused.get_or_insert(Instant::now());
                }
                if self.current().is_some_and(|current| current.id == track.id) {
                    return vec![Command::PlayPause];
                }
                self.story_play(track)
            }
            "story-close" | "story-close:outside" => {
                if self.replay_story.take().is_none() {
                    return Vec::new();
                }
                self.replay_story_data = None;
                let moment = self.story_moment.take();
                match self.story_return.take() {
                    Some((tracks, position, playing)) => vec![Command::Return {
                        tracks,
                        position,
                        playing,
                    }],
                    // Nothing played before: the moment stops with the story.
                    None if moment.is_some() && self.player.playing => vec![Command::PlayPause],
                    None => Vec::new(),
                }
            }
            _ if id.starts_with("replay-period:") => {
                if self.replay_story.is_some() {
                    return Vec::new();
                }
                if let Some(period) =
                    crate::replay::Period::from_slug(&id["replay-period:".len()..])
                {
                    self.replay_period = period;
                }
                let mut commands = self.replay_covers();
                commands.extend(self.genre_requests());
                commands
            }
            // The songs heard most play as a list, from the one chosen.
            _ if id.starts_with("replay-song:") => {
                let tracks: Vec<Track> = self
                    .replay()
                    .top_songs
                    .into_iter()
                    .map(|song| song.track)
                    .collect();
                let index = id["replay-song:".len()..]
                    .parse::<usize>()
                    .ok()
                    .filter(|index| *index < tracks.len());
                index
                    .map(|index| Command::PlayList { tracks, index })
                    .into_iter()
                    .collect()
            }
            _ if id.starts_with("top-track:") => {
                let tracks = self.top_tracks();
                let index = id["top-track:".len()..]
                    .parse::<usize>()
                    .ok()
                    .filter(|index| *index < tracks.len());
                index
                    .map(|index| Command::PlayList { tracks, index })
                    .into_iter()
                    .collect()
            }
            "now-playing-view" => {
                let showing = self.panel_open && !self.queue_open && !self.activity_open;
                (self.queue_open, self.activity_open) = (false, false);
                self.open_side(Side::Right, !showing);
                if showing {
                    return Vec::new();
                }
                self.ask_about()
            }
            "setting:output-dismiss" => {
                self.output_open = false;
                Vec::new()
            }
            _ if id.starts_with("setting:output:") => {
                (self.output_open, self.device_open) = (false, false);
                let chosen = Some(id["setting:output:".len()..].to_owned())
                    .filter(|device| !device.is_empty());
                let retry = self.output_notice.take().is_some();
                if chosen == self.output && !retry {
                    return Vec::new();
                }
                self.output = chosen;
                vec![Command::Output(self.output.clone())]
            }
            "setting:autoplay" => {
                self.settings.autoplay = !self.settings.autoplay;
                vec![Command::Autoplay(self.settings.autoplay)]
            }
            "setting:mono" => {
                self.settings.mono = !self.settings.mono;
                vec![Command::Mono(self.settings.mono)]
            }
            "setting:normalize" => {
                self.settings.normalize = !self.settings.normalize;
                vec![Command::Normalize(self.settings.normalize)]
            }
            "setting:skip-silence" => {
                self.settings.skip_silence = !self.settings.skip_silence;
                vec![Command::SkipSilence(self.settings.skip_silence)]
            }
            // On, it skips what most listeners want skipped; off, nothing is asked.
            "setting:sponsorblock" => {
                self.settings.sponsorblock = if self.settings.sponsorblock == 0 {
                    crate::sponsorblock::DEFAULT
                } else {
                    0
                };
                vec![Command::SponsorBlock(self.settings.sponsorblock)]
            }
            _ if id.starts_with("setting:sponsorblock:") => {
                let name = &id["setting:sponsorblock:".len()..];
                let Some(bit) = crate::sponsorblock::CATEGORIES
                    .iter()
                    .position(|(category, _)| *category == name)
                else {
                    return Vec::new();
                };
                self.settings.sponsorblock ^= 1 << bit;
                vec![Command::SponsorBlock(self.settings.sponsorblock)]
            }
            "setting:track-notifications" => {
                self.settings.track_notifications = !self.settings.track_notifications;
                Vec::new()
            }
            "setting:close-minimizes" => {
                self.settings.close_minimizes = !self.settings.close_minimizes;
                Vec::new()
            }
            _ if id.starts_with("setting:loudness:") => {
                let name = &id["setting:loudness:".len()..];
                let Some(loudness) = Loudness::ALL
                    .into_iter()
                    .find(|loudness| loudness.slug() == name)
                else {
                    return Vec::new();
                };
                self.settings.loudness = loudness;
                vec![Command::Loudness(loudness.offset_db())]
            }
            _ if id.starts_with("setting:autostart:") => {
                let name = &id["setting:autostart:".len()..];
                let Some(autostart) = Autostart::ALL
                    .into_iter()
                    .find(|autostart| autostart.slug() == name)
                else {
                    return Vec::new();
                };
                self.settings.autostart = autostart;
                vec![Command::Autostart(autostart)]
            }
            "setting:npv-on-play" => {
                self.settings.npv_on_play = !self.settings.npv_on_play;
                Vec::new()
            }
            "setting:motion" => {
                self.settings.reduce_motion = !self.settings.reduce_motion;
                self.resound()
            }
            // From the settings, and from the button over the cover.
            "setting:clips" | "cover-clips" => {
                self.settings.clips = !self.settings.clips;
                self.resound()
            }
            _ if id.starts_with("setting:language:") => {
                if let Some(language) = Language::from_tag(&id["setting:language:".len()..]) {
                    self.settings.language = Some(language);
                    crate::i18n::set(language);
                }
                Vec::new()
            }
            _ if id.starts_with("setting:quality:") => {
                let Some((quality, ..)) = Quality::ALL
                    .into_iter()
                    .find(|(_, name, _)| id.ends_with(name))
                else {
                    return Vec::new();
                };
                self.settings.quality = quality;
                vec![Command::Quality(quality.bps())]
            }
            _ if id.starts_with("setting:catalog:") => {
                let Some((catalog, ..)) = Catalog::ALL
                    .into_iter()
                    .find(|(_, key)| Some(*key) == id.strip_prefix("setting:catalog:"))
                else {
                    return Vec::new();
                };
                self.settings.catalog = catalog;
                vec![Command::Catalog(catalog)]
            }
            _ if id.starts_with("setting:video-quality:") => {
                let Some((quality, ..)) = VideoQuality::ALL
                    .into_iter()
                    .find(|(_, name, _)| Some(*name) == id.strip_prefix("setting:video-quality:"))
                else {
                    return Vec::new();
                };
                self.settings.video_quality = quality;
                vec![Command::VideoHeight(quality.height())]
            }
            "playlist-new" => {
                self.begin_playlist_draft(None);
                Vec::new()
            }
            "playlist-kind:normal" | "playlist-kind:collaborative" => {
                if let Some(draft) = &mut self.creating {
                    draft.collaborative = id == "playlist-kind:collaborative";
                }
                Vec::new()
            }
            "playlist-cancel" => {
                self.creating = None;
                if self.focus.as_deref() == Some("playlist-name") {
                    self.focus = None;
                }
                Vec::new()
            }
            "playlist-create" => {
                if let Some(draft) = self.creating.take() {
                    let id = self.collection.create(draft);
                    self.go(Page::Playlist(id));
                    return self.page_covers();
                }
                Vec::new()
            }
            "playlist-delete" => {
                if let Page::Playlist(id) = self.page {
                    self.confirm = Some(Confirm::DeletePlaylist(id));
                }
                Vec::new()
            }
            "playlist-share" => {
                if let Page::Playlist(id) = self.page {
                    self.copy = self.collection.playlist(id).map(list_link);
                    self.list_copied = self.copy.is_some().then_some(id);
                }
                Vec::new()
            }
            // Its songs as text, which is what carries a list to another app.
            "playlist-export" => {
                if let Page::Playlist(id) = self.page {
                    self.copy = self
                        .collection
                        .playlist(id)
                        .map(|playlist| transfer::as_text(&playlist.tracks));
                    self.list_exported = self.copy.is_some().then_some(id);
                }
                Vec::new()
            }
            "browse" => {
                if self.page != Page::Browse {
                    self.go(Page::Browse);
                }
                Vec::new()
            }
            "recent-search-clear" => {
                self.collection.searches.clear();
                Vec::new()
            }
            "search-clear" => {
                self.type_query("", Instant::now());
                self.focus = Some("search".to_owned());
                Vec::new()
            }
            "import-missed" | "import-missed-close" => {
                self.missed_open = id == "import-missed"
                    && self
                        .imported
                        .as_ref()
                        .is_some_and(|(_, missed)| !missed.is_empty());
                Vec::new()
            }
            "import-missed-copy" => {
                if let ImportStep::Done { missed, copied, .. } = &mut self.import_step {
                    if self.importing.is_some() && !missed.is_empty() {
                        self.copy = Some(missed.join("\n"));
                        *copied = true;
                        return Vec::new();
                    }
                }
                self.copy = self.imported.as_ref().map(|(_, missed)| missed.join("\n"));
                Vec::new()
            }
            "welcome-close" | "welcome-import" => {
                (self.welcome, self.settings.welcomed) = (false, true);
                if id == "welcome-import" {
                    self.click("import-open")
                } else {
                    Vec::new()
                }
            }
            "import-open" => {
                self.importing = Some(String::new());
                self.import_step = ImportStep::Choose;
                self.import_filter.clear();
                self.import_unknown = false;
                self.import_source = ImportSource::Spotify;
                self.focus = Some("import-filter".to_owned());
                Vec::new()
            }
            "import-cancel" => {
                self.importing = None;
                self.import_step = ImportStep::Choose;
                self.import_filter.clear();
                self.import_unknown = false;
                self.import_seq = self.import_seq.wrapping_add(1);
                Vec::new()
            }
            "import-back" => {
                self.import_seq = self.import_seq.wrapping_add(1);
                self.import_unknown = false;
                match self.import_step {
                    ImportStep::Review { .. } => {
                        self.import_step = ImportStep::Input {
                            reading: false,
                            error: None,
                        };
                    }
                    _ => {
                        self.import_step = ImportStep::Choose;
                        self.importing = Some(String::new());
                        self.focus = Some("import-filter".to_owned());
                    }
                }
                Vec::new()
            }
            _ if id.starts_with("import-source:") => {
                if let Some(source) = ImportSource::ALL
                    .into_iter()
                    .find(|source| id == format!("import-source:{}", source.slug()))
                {
                    self.import_source = source;
                    self.import_unknown = false;
                    self.import_step = ImportStep::Input {
                        reading: false,
                        error: None,
                    };
                    let initial = if source == ImportSource::LastFm {
                        self.scrobbling
                            .lastfm
                            .as_ref()
                            .map(|account| account.user.clone())
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    self.importing = Some(initial);
                    if source != ImportSource::File {
                        self.focus = Some("import-link".to_owned());
                    }
                }
                Vec::new()
            }
            "import-pick-file" => {
                if matches!(self.import_step, ImportStep::Input { reading: true, .. }) {
                    return Vec::new();
                }
                self.import_seq = self.import_seq.wrapping_add(1);
                self.import_step = ImportStep::Input {
                    reading: true,
                    error: None,
                };
                vec![Command::PickImportFile {
                    seq: self.import_seq,
                }]
            }
            _ if id.starts_with("import-toggle:") => {
                if let (Some(index), ImportStep::Review { lists }) = (
                    id["import-toggle:".len()..].parse::<usize>().ok(),
                    &mut self.import_step,
                ) {
                    if let Some(list) = lists.get_mut(index) {
                        list.selected = !list.selected;
                    }
                }
                Vec::new()
            }
            "import-start" => {
                let selected = match &self.import_step {
                    ImportStep::Review { lists } => lists
                        .iter()
                        .filter(|list| list.selected && list.song_count() > 0)
                        .cloned()
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                if selected.is_empty() {
                    return Vec::new();
                }
                self.start_import_batch(selected)
            }
            "import-open-result" => {
                let first = match std::mem::take(&mut self.import_step) {
                    ImportStep::Done {
                        created, missed, ..
                    } => created.first().map(|(id, _, _)| (*id, missed)),
                    other => {
                        self.import_step = other;
                        None
                    }
                };
                self.importing = None;
                self.import_filter.clear();
                if let Some((playlist_id, missed)) = first {
                    self.query.clear();
                    self.go(Page::Playlist(playlist_id));
                    self.imported = Some((playlist_id, missed));
                    return self.page_covers();
                }
                Vec::new()
            }
            "import-dismiss" => {
                self.settings.import_card_dismissed = true;
                Vec::new()
            }
            "import-go" => {
                if matches!(self.import_step, ImportStep::Input { reading: true, .. }) {
                    return Vec::new();
                }
                let value = self.importing.clone().unwrap_or_default().trim().to_owned();
                if self.import_source == ImportSource::LastFm {
                    if value.is_empty() {
                        self.import_step = ImportStep::Input {
                            reading: false,
                            error: Some(t!("state-import-lastfm-unknown-user").into_owned()),
                        };
                        return Vec::new();
                    }
                    let Some(api_key) = self.lastfm_import_key().map(str::to_owned) else {
                        self.import_step = ImportStep::Input {
                            reading: false,
                            error: Some(t!("state-import-lastfm-need-key").into_owned()),
                        };
                        return Vec::new();
                    };
                    self.import_seq = self.import_seq.wrapping_add(1);
                    self.import_step = ImportStep::Input {
                        reading: true,
                        error: None,
                    };
                    return vec![Command::ImportRead {
                        seq: self.import_seq,
                        request: crate::import::ReadRequest::LastFm {
                            user: value,
                            api_key,
                        },
                    }];
                }
                if !self.import_source.is_link() {
                    return Vec::new();
                }
                self.import_unknown = transfer::source(&value).is_none();
                if self.import_unknown {
                    self.import_step = ImportStep::Input {
                        reading: false,
                        error: Some(t!("state-import-unknown-link").into_owned()),
                    };
                    return Vec::new();
                }
                self.import_seq = self.import_seq.wrapping_add(1);
                self.import_step = ImportStep::Input {
                    reading: true,
                    error: None,
                };
                vec![Command::ImportRead {
                    seq: self.import_seq,
                    request: crate::import::ReadRequest::Link(value),
                }]
            }
            // Hidden, the list is still brought in: it lands in the library. One that could
            // not be brought in is put away.
            "import-hide" => {
                match self.import_run.as_ref() {
                    Some((_, None)) => self.import_hidden = true,
                    _ => {
                        self.import_run = None;
                        self.import_batch = None;
                    }
                }
                Vec::new()
            }
            "import-show" => {
                self.import_hidden = false;
                Vec::new()
            }
            // The bell's card of a hidden import opens its result where the import left off.
            "import-report" => {
                if let Some(step) = self.import_report.take() {
                    if let ImportStep::Done {
                        created, missed, ..
                    } = &step
                    {
                        if let Some((id, _, _)) = created.first() {
                            self.imported = Some((*id, missed.clone()));
                        }
                    }
                    self.importing = Some(String::new());
                    self.import_step = step;
                }
                Vec::new()
            }
            "import-retry" => {
                if let Some((_, lists)) = self.import_batch.take() {
                    self.start_import_batch(lists)
                } else if let Some((link, _)) = self.import_run.take() {
                    self.bring_in(link)
                } else {
                    Vec::new()
                }
            }
            "downloads-clear" => {
                self.confirm = (!self.saved.is_empty()).then_some(Confirm::ClearDownloads);
                Vec::new()
            }
            "recent-clear" => {
                self.confirm = (!self.collection.recent.is_empty()).then_some(Confirm::ClearRecent);
                Vec::new()
            }
            "confirm-cancel" => {
                self.confirm = None;
                Vec::new()
            }
            "confirm-yes" => match self.confirm.take() {
                Some(Confirm::DeletePlaylist(id)) => {
                    self.delete_playlist(id);
                    Vec::new()
                }
                Some(Confirm::ClearDownloads) => self
                    .saved
                    .iter()
                    .map(|track| Command::Unsave(track.id.clone()))
                    .collect(),
                Some(Confirm::ClearRecent) => {
                    self.collection.recent.clear();
                    Vec::new()
                }
                Some(Confirm::ClearQueue) => vec![Command::ClearQueue],
                None => Vec::new(),
            },
            // Following from the panel that presents the artist of what plays.
            "about-follow" => {
                if let Some((artist, _)) = self.about_artist().cloned() {
                    self.collection.toggle(Entry::Artist(artist));
                }
                Vec::new()
            }
            "keep" => {
                if let Some(entry) = self.page_entry() {
                    self.collection.toggle(entry);
                }
                Vec::new()
            }
            "library-sort" | "library-menu-close" => {
                self.library_menu = id == "library-sort" && !self.library_menu;
                Vec::new()
            }
            _ if id.starts_with("library-sort:") || id.starts_with("library-view:") => {
                match &id["library-".len()..] {
                    "sort:added" => self.settings.library_sort = Sort::Added,
                    "sort:alphabetical" => self.settings.library_sort = Sort::Alphabetical,
                    "sort:creator" => self.settings.library_sort = Sort::Creator,
                    "sort:custom" => self.settings.library_sort = Sort::Custom,
                    "sort:recents" => self.settings.library_sort = Sort::Recents,
                    "view:compact" => self.settings.library_view = LibraryView::Compact,
                    "view:list" => self.settings.library_view = LibraryView::List,
                    "view:compact-grid" => self.settings.library_view = LibraryView::CompactGrid,
                    "view:grid" => self.settings.library_view = LibraryView::Grid,
                    _ => {}
                }
                self.library_menu = false;
                Vec::new()
            }
            _ if id.starts_with("library-order:") => {
                // Keys never contain a comma, so the list splits cleanly.
                let keys: Vec<String> = id["library-order:".len()..]
                    .split(',')
                    .filter(|key| !key.is_empty())
                    .map(str::to_owned)
                    .collect();
                if !keys.is_empty() {
                    self.collection.order = keys;
                    self.settings.library_sort = Sort::Custom;
                }
                Vec::new()
            }
            "library-expand" => {
                self.library_wide = !self.library_wide;
                if self.library_wide && !self.library_open {
                    self.open_side(Side::Left, true);
                }
                Vec::new()
            }
            // The magnifier opens the library's search; shut, it forgets what was typed.
            "library-search" => {
                self.library_searching = !self.library_searching;
                self.library_search.clear();
                self.focus = self.library_searching.then(|| "library-query".to_owned());
                // Its field grows out of its magnifier and back, as a page's does.
                let travel = Duration::from_millis(MOTION_MOVE_MS);
                self.library_search_slide.retarget_with_motion(
                    if self.library_searching { 1.0 } else { 0.0 },
                    Instant::now(),
                    travel,
                    !self.motion,
                );
                Vec::new()
            }
            "queue-clear" => {
                self.confirm = Some(Confirm::ClearQueue);
                Vec::new()
            }
            "filter:all" | "filter:lists" | "filter:artists" | "filter:albums" => {
                self.filter = match id {
                    "filter:lists" => Filter::Lists,
                    "filter:artists" => Filter::Artists,
                    "filter:albums" => Filter::Albums,
                    _ => Filter::All,
                };
                Vec::new()
            }
            "menu-close" => {
                self.menu = None;
                Vec::new()
            }
            "equalizer-close" => {
                self.equalizer_open = false;
                Vec::new()
            }
            "equalizer-reset" => {
                self.equalizer = EqualizerValues::FLAT;
                vec![Command::Equalizer(self.equalizer)]
            }
            "play-pause" => vec![Command::PlayPause],
            "next" => vec![Command::Next],
            "previous" => vec![Command::Previous],
            "shuffle" | "page-shuffle" => vec![Command::Shuffle],
            "repeat" => vec![Command::Repeat],
            "mute" => {
                self.volume = if self.volume > 0.0 { 0.0 } else { 0.8 };
                vec![Command::Volume(self.volume)]
            }
            _ => Vec::new(),
        }
    }

    pub fn apply(&mut self, event: Event) -> Vec<Command> {
        let mut commands = self.apply_event(event);
        commands.extend(self.sync_clip());
        commands
    }

    fn apply_event(&mut self, event: Event) -> Vec<Command> {
        match event {
            Event::SearchResults { query, found }
                if self.submitted.as_deref() == Some(&query)
                    || self.playlist_find_submitted.as_deref() == Some(&query) =>
            {
                let mut commands = Vec::new();
                if self.playlist_find_submitted.as_deref() == Some(&query) {
                    self.playlist_find_found = found.tracks.clone();
                    commands.extend(cover_requests(
                        &mut self.covers,
                        &mut self.artwork_order,
                        covers_of(&found.tracks),
                    ));
                }
                if self.submitted.as_deref() == Some(&query) {
                    self.searching = false;
                    self.search_error = None;
                    self.found = found;
                    self.blend_local_search(&query);
                    let found = &self.found;
                    let covers = covers_of(&found.tracks)
                        .chain(found.artists.iter().map(|artist| &artist.artwork_url))
                        .chain(found.albums.iter().map(|album| &album.artwork_url));
                    commands.extend(cover_requests(
                        &mut self.covers,
                        &mut self.artwork_order,
                        covers,
                    ));
                }
                commands
            }
            // A list brought in becomes one of the user's own, wherever they have walked to
            // meanwhile; where they waited for it, that is the page shown.
            Event::Importing { done, of } => {
                self.import_progress = Some((done, of));
                Vec::new()
            }
            Event::ImportPickCancelled { seq } => {
                if seq == self.import_seq {
                    if let ImportStep::Input { reading, .. } = &mut self.import_step {
                        *reading = false;
                    }
                }
                Vec::new()
            }
            Event::ImportRead { seq, result } => {
                if seq != self.import_seq || self.importing.is_none() {
                    return Vec::new();
                }
                match result {
                    Ok(lists) => {
                        self.import_step = ImportStep::Review { lists };
                    }
                    Err(message) => {
                        self.import_step = ImportStep::Input {
                            reading: false,
                            error: Some(message),
                        };
                    }
                }
                Vec::new()
            }
            Event::ImportFinished { seq, result } => {
                if !self
                    .import_batch
                    .as_ref()
                    .is_some_and(|(active, _)| *active == seq)
                {
                    return Vec::new();
                }
                self.import_progress = None;
                match result {
                    Ok(lists) => {
                        let hidden = std::mem::take(&mut self.import_hidden);
                        self.import_run = None;
                        self.import_batch = None;
                        let multi = lists.len() > 1;
                        let mut created = Vec::new();
                        let mut missed = Vec::new();
                        for list in lists {
                            if !list.tracks.is_empty() {
                                let count = list.tracks.len();
                                let id = self.collection.create(Draft {
                                    name: list.name.clone(),
                                    collaborative: false,
                                    first: None,
                                });
                                for track in list.tracks {
                                    self.collection.add(id, track);
                                }
                                created.push((id, list.name.clone(), count));
                            }
                            for song in list.missed {
                                if multi {
                                    missed.push(format!("{}: {song}", list.name));
                                } else {
                                    missed.push(song);
                                }
                            }
                        }
                        if hidden {
                            self.import_report = Some(ImportStep::Done {
                                created,
                                missed,
                                copied: false,
                            });
                            return Vec::new();
                        }
                        if let Some((first_id, _, _)) = created.first() {
                            self.imported = Some((*first_id, missed.clone()));
                        }
                        self.importing = Some(String::new());
                        self.import_step = ImportStep::Done {
                            created,
                            missed,
                            copied: false,
                        };
                        Vec::new()
                    }
                    Err(message) => {
                        self.import_hidden = false;
                        let label = self
                            .import_run
                            .as_ref()
                            .map(|(label, _)| label.clone())
                            .unwrap_or_default();
                        self.import_run = Some((label, Some(message)));
                        Vec::new()
                    }
                }
            }
            Event::Opened {
                target,
                result:
                    Ok(Content::List {
                        name,
                        tracks,
                        missed,
                    }),
            } => {
                self.import_progress = None;
                let (title, count) = (name.clone(), tracks.len());
                let id = self.collection.create(Draft {
                    name,
                    collaborative: false,
                    first: None,
                });
                if self.collection.add_tracks(id, tracks) {
                    self.playlist_revision += 1;
                }
                // Waited for on its card, as on its page; hidden, it is left in the library.
                let ours = matches!(&target, Target::Import(link) if self.import_run.as_ref().is_some_and(|(run, _)| run == link));
                let carded = ours && !std::mem::take(&mut self.import_hidden);
                if ours {
                    self.import_run = None;
                }
                if ours && !carded {
                    self.import_report = Some(ImportStep::Done {
                        created: vec![(id, title, count)],
                        missed: missed.clone(),
                        copied: false,
                    });
                }
                if !carded && self.page != Page::Loading(target) {
                    return Vec::new();
                }
                self.query.clear();
                self.go(Page::Playlist(id));
                self.imported = Some((id, missed));
                self.page_covers()
            }
            // Its card says why, and offers to try again, come back if it was hidden.
            Event::Opened {
                target: Target::Import(link),
                result: Err(message),
            } if self
                .import_run
                .as_ref()
                .is_some_and(|(run, _)| *run == link) =>
            {
                self.import_progress = None;
                self.import_hidden = false;
                self.import_run = Some((link, Some(message)));
                Vec::new()
            }
            Event::Opened { target, result }
                if self.play_when.as_ref() == Some(&target)
                    && self.page != Page::Loading(target.clone()) =>
            {
                self.play_when = None;
                let tracks = match result {
                    Ok(Content::Artist(artist)) => artist.songs,
                    Ok(Content::Album(album)) => album.tracks,
                    Ok(Content::Song(track)) => vec![track],
                    Ok(Content::List { .. }) | Err(_) => Vec::new(),
                };
                if tracks.is_empty() {
                    Vec::new()
                } else {
                    vec![Command::PlayList { tracks, index: 0 }]
                }
            }
            Event::Opened { target, result } if self.page == Page::Loading(target.clone()) => {
                self.page = match result {
                    Ok(Content::Artist(artist)) => Page::Artist(artist),
                    Ok(Content::Album(album)) => Page::Album(album),
                    Ok(Content::Song(track)) => Page::Song(track),
                    Ok(Content::List { .. }) => unreachable!("a list brought in was taken above"),
                    Err(message) => Page::Failed(target, message),
                };
                // What was opened is what the home page offers next time.
                if let Some(entry) = self.page_entry() {
                    self.collection.visited(entry);
                }
                match &self.page {
                    Page::Artist(artist) => {
                        let shown = &artist.songs[..artist.songs.len().min(ARTIST_SONGS_SHOWN)];
                        let releases = artist
                            .albums
                            .iter()
                            .chain(&artist.singles)
                            .map(|album| &album.artwork_url);
                        let mut commands = cover_requests(
                            &mut self.covers,
                            &mut self.artwork_order,
                            std::iter::once(&artist.artwork_url)
                                .chain(covers_of(shown))
                                .chain(releases),
                        );
                        commands.extend(self.ask_artist_page_about());
                        commands
                    }
                    Page::Album(album) => cover_requests(
                        &mut self.covers,
                        &mut self.artwork_order,
                        [&album.artwork_url],
                    ),
                    Page::Song(track) => cover_requests(
                        &mut self.covers,
                        &mut self.artwork_order,
                        [&track.artwork_url],
                    ),
                    _ => Vec::new(),
                }
            }
            Event::SearchFailed { query, message } if self.submitted.as_deref() == Some(&query) => {
                self.searching = false;
                let local = self.local_search_results(&query);
                if local.tracks.is_empty() && local.artists.is_empty() && local.albums.is_empty() {
                    self.search_error = Some(message);
                    Vec::new()
                } else {
                    self.search_error = None;
                    self.found = local;
                    let found = &self.found;
                    let covers = covers_of(&found.tracks)
                        .chain(found.artists.iter().map(|artist| &artist.artwork_url))
                        .chain(found.albums.iter().map(|album| &album.artwork_url));
                    cover_requests(&mut self.covers, &mut self.artwork_order, covers)
                }
            }
            Event::Library {
                saved,
                saving,
                bytes,
            } => {
                self.downloads_revision += 1;
                self.saved = saved;
                self.saving = saving;
                self.saved_bytes = bytes;
                if self.page == Page::Downloads {
                    cover_requests(
                        &mut self.covers,
                        &mut self.artwork_order,
                        covers_of(&self.saved),
                    )
                } else {
                    Vec::new()
                }
            }
            Event::Releases { artist, releases } => {
                self.collection.learn(
                    artist,
                    releases,
                    chrono::Datelike::year(&chrono::Local::now()),
                );
                Vec::new()
            }
            Event::Update(release) => {
                // The pictures of what it says of itself are fetched as covers are.
                let pictures: Vec<Option<String>> = release
                    .notes
                    .iter()
                    .filter_map(|note| {
                        if let Note::Picture(address) = note {
                            Some(Some(address.clone()))
                        } else {
                            None
                        }
                    })
                    .collect();
                // It is found again for as long as the app stays open, and said once.
                self.update_toast |= self
                    .update
                    .as_ref()
                    .is_none_or(|known| known.version != release.version);
                self.update = Some(release);
                cover_requests(&mut self.covers, &mut self.artwork_order, &pictures)
            }
            Event::UpdateProgress(done) => {
                self.updating = Updating::Fetching(done);
                Vec::new()
            }
            // Android's installer takes it from here, and closes the app as it installs: left
            // without installing, it is offered again, from the package kept.
            Event::UpdateInstalled if cfg!(target_os = "android") => {
                self.updating = Updating::Idle;
                Vec::new()
            }
            // One that had to be taken starts as soon as it is in place.
            Event::UpdateInstalled => {
                self.updating = Updating::Ready;
                let mandatory = self
                    .update
                    .as_ref()
                    .is_some_and(|release| release.mandatory);
                // Android's installer restarts the app itself once the user confirms there.
                self.restart = mandatory && !cfg!(target_os = "android");
                if !mandatory {
                    self.update_toast = true;
                }
                Vec::new()
            }
            Event::UpdateFailed(why) => {
                self.updating = Updating::Failed(why);
                self.update_toast = true;
                Vec::new()
            }
            // What plays and what is made ready after it are all a player names.
            Event::Format { track_id, format } => {
                self.formats.retain(|(id, _)| *id != track_id);
                self.formats.push((track_id, format));
                if self.formats.len() > 4 {
                    self.formats.remove(0);
                }
                Vec::new()
            }
            Event::About { artist, found } => {
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    found.iter().map(|(artist, _)| &artist.artwork_url),
                );
                if let Some((asked, known)) = &mut self.about {
                    if *asked == artist {
                        *known = found;
                    }
                }
                covers
            }
            Event::AboutVideos { artist, videos } => {
                if self
                    .about
                    .as_ref()
                    .is_none_or(|(asked, _)| *asked != artist)
                {
                    return Vec::new();
                }
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    covers_of(&videos),
                );
                self.about_videos = Some((artist, videos));
                covers
            }
            Event::ArtistPageAbout { id, description } => {
                if self.artist_page_about_pending.as_deref() != Some(id.as_str()) {
                    return Vec::new();
                }
                self.artist_page_about_pending = None;
                self.artist_page_about.push_back((id, description));
                if self.artist_page_about.len() > ARTIST_PAGE_ABOUT_KEPT {
                    self.artist_page_about.pop_front();
                }
                // Navigation may have continued; request only the artist now on screen.
                self.ask_artist_page_about().into_iter().collect()
            }
            Event::Clip {
                request,
                track_id,
                footage,
            } => {
                if !self.clip.as_ref().is_some_and(|(id, clip)| {
                    *id == track_id
                        && matches!(clip, ClipLoad::Pending(active) if *active == request)
                }) {
                    return Vec::new();
                }
                self.clip = footage.map(|footage| (track_id.clone(), ClipLoad::Ready(footage)));
                if self.clip.is_none() {
                    if self.missing_clips.len() == 128 {
                        self.missing_clips.pop_front();
                    }
                    self.missing_clips.push_back(track_id);
                    if self.cinema_rendition {
                        self.cinema = false;
                        self.cinema_rendition = false;
                    }
                }
                self.resound()
            }
            Event::Discovered(Picks::Tracks { mix, because }) => {
                self.picks_coming[0] = false;
                // A seed's cover is its mix's picture.
                let seeds = because.iter().map(|(seed, _)| &seed.artwork_url);
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    covers_of(&mix)
                        .chain(seeds)
                        .chain(because.iter().flat_map(|(_, tracks)| covers_of(tracks))),
                );
                (self.mix, self.because) = (mix, because);
                covers
            }
            Event::ArtistsFound { key, artists } => self.onboarding_found(&key, artists),
            Event::Link(link) => self.open_link(&link),
            Event::Room(view) => {
                // One left meanwhile stays left; one that could not be entered is said so.
                if self.room_wanted {
                    if view.is_none() && self.room.is_none() {
                        self.room_error = Some(t!("common-together-failed").into_owned());
                    }
                    self.room_wanted = view.is_some();
                    self.room = view;
                    if self.room.is_none() {
                        self.room_invite = false;
                    }
                }
                Vec::new()
            }
            Event::Hearing { level, seconds } => {
                if self.hearing.is_some() {
                    self.hearing = Some((level, seconds));
                }
                Vec::new()
            }
            Event::Recognized(found) => {
                if self.hearing.take().is_none() {
                    return Vec::new();
                }
                let mut commands = Vec::new();
                if let Ok(Some(song)) = &found {
                    let list = &mut self.collection.recognized;
                    list.retain(|held| !(held.title == song.title && held.artist == song.artist));
                    list.insert(0, song.clone());
                    list.truncate(RECOGNIZED_KEPT);
                    commands =
                        cover_requests(&mut self.covers, &mut self.artwork_order, [&song.cover]);
                }
                self.recognized = Some(found);
                commands
            }
            Event::SignedIn(account) => {
                self.scrobble_form.busy = None;
                match account {
                    Ok(crate::scrobble::Account::ListenBrainz(account)) => {
                        self.scrobbling.listenbrainz = Some(account);
                        self.scrobble_form.token.clear();
                        self.scrobble_form.error = None;
                        self.scrobble_open = None;
                    }
                    Ok(crate::scrobble::Account::LastFm(account)) => {
                        self.scrobbling.lastfm = Some(account);
                        // The password is not kept, typed or otherwise.
                        self.scrobble_form = ScrobbleForm::default();
                        self.scrobble_open = None;
                    }
                    Err(why) => {
                        self.scrobble_form.password.clear();
                        self.scrobble_form.error = Some(why);
                    }
                }
                Vec::new()
            }
            Event::Scrobbled { service, sent } => {
                self.scrobbling.sent(service, sent);
                Vec::new()
            }
            Event::Offered(offer) => {
                if let Some(handoff) = self
                    .handoff
                    .as_mut()
                    .filter(|handoff| !handoff.receiving || handoff.inbox)
                {
                    handoff.offer = Some(offer);
                }
                Vec::new()
            }
            Event::Picked {
                of,
                bytes,
                width,
                height,
                image,
            } => {
                let mut crop = Crop {
                    of,
                    bytes,
                    width,
                    height,
                    image,
                    x: 0.5,
                    y: 0.5,
                    zoom: 0.0,
                };
                crop.settle(0.5, 0.5, 0.0);
                self.cropping = Some(crop);
                // A remote starts on the square, which its arrows move.
                if self.tv {
                    self.focus = Some("crop-area".into());
                }
                Vec::new()
            }
            Event::Pushed(pushed) => {
                if let Some(handoff) = self.handoff.as_mut().filter(|handoff| handoff.pushing) {
                    handoff.pushing = false;
                    handoff.pushed = Some(pushed);
                }
                Vec::new()
            }
            Event::Fetched(fetched) => {
                if let Some(handoff) = self.handoff.as_mut().filter(|handoff| handoff.receiving) {
                    handoff.fetching = false;
                    if let Ok(bundle) = &fetched {
                        handoff.parts = Self::parts_of(bundle);
                    }
                    // A television's focus goes to bringing in what came.
                    if handoff.inbox && fetched.is_ok() {
                        self.focus = Some("handoff-take".into());
                    }
                    handoff.fetched = Some(fetched);
                }
                Vec::new()
            }
            Event::Picture { of, name } => {
                match of {
                    PictureFor::Playlist(id) => {
                        if let Some(playlist) = self.collection.playlist_mut(id) {
                            playlist.picture = Some(name.clone())
                        }
                    }
                    PictureFor::Profile => self.profile.picture = Some(name.clone()),
                }
                cover_requests(&mut self.covers, &mut self.artwork_order, [&Some(name)])
            }
            Event::ArtworkMissing(url) => {
                self.missing_covers.insert(url);
                Vec::new()
            }
            Event::Patches(patches) => {
                if self.patches.as_ref().is_some_and(Result::is_ok)
                    && !patches.as_ref().is_ok_and(|list| !list.is_empty())
                {
                    return Vec::new();
                }
                let pictures: Vec<Option<String>> = patches
                    .iter()
                    .flatten()
                    .flat_map(|patch| &patch.notes)
                    .filter_map(|note| {
                        if let Note::Picture(address) = note {
                            Some(Some(address.clone()))
                        } else {
                            None
                        }
                    })
                    .collect();
                self.patches = Some(patches);
                cover_requests(&mut self.covers, &mut self.artwork_order, &pictures)
            }
            Event::Suggested { playlist, tracks } => {
                let Some(suggested) = self
                    .suggested
                    .as_mut()
                    .filter(|suggested| suggested.playlist == playlist)
                else {
                    return Vec::new();
                };
                suggested.asking = false;
                let fresh: Vec<Track> = tracks
                    .into_iter()
                    .filter(|track| suggested.offered.insert(track.id.clone()))
                    .collect();
                // Out of new songs: what was offered may come round again, as on Spotify.
                if fresh.is_empty() {
                    suggested.offered.clear();
                }
                suggested.tracks.extend(fresh);
                self.suggested_covers()
            }
            Event::Discovered(Picks::Artists(artists)) => {
                self.picks_coming[1] = false;
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    artists.iter().map(|artist| &artist.artwork_url),
                );
                self.picked_artists = artists;
                covers
            }
            Event::Discovered(Picks::Favorites(artists)) => {
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    artists.iter().map(|artist| &artist.artwork_url),
                );
                self.favorite_artists = artists;
                covers
            }
            Event::Discovered(Picks::Albums(albums)) => {
                self.picks_coming[2] = false;
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    albums.iter().map(|album| &album.artwork_url),
                );
                self.picked_albums = albums;
                covers
            }
            Event::Discovered(Picks::Recent(tracks)) => {
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    covers_of(&tracks),
                );
                self.recent_picks = tracks;
                covers
            }
            Event::Discovered(Picks::FansOf(shelves)) => {
                let pictures = shelves.iter().flat_map(|(artist, albums)| {
                    std::iter::once(&artist.artwork_url)
                        .chain(albums.iter().map(|album| &album.artwork_url))
                });
                let covers = cover_requests(&mut self.covers, &mut self.artwork_order, pictures);
                self.fans_of = shelves;
                covers
            }
            Event::Discovered(Picks::MoreOf(artist, albums)) => {
                let covers = cover_requests(
                    &mut self.covers,
                    &mut self.artwork_order,
                    std::iter::once(&artist.artwork_url)
                        .chain(albums.iter().map(|album| &album.artwork_url)),
                );
                self.more_of = Some((artist, albums));
                covers
            }
            Event::Lyrics { track_id, lines } => {
                if let Some((asked, lyrics)) = &mut self.lyrics {
                    if *asked == track_id
                        && (lines.is_some()
                            || !matches!(lyrics, Lyrics::Lines(_) | Lyrics::Plain { .. }))
                    {
                        *lyrics = lines.map_or(Lyrics::Missing, Lyrics::Lines);
                    }
                }
                let mut commands = self.story_chorus();
                commands.extend(self.ask_translation());
                commands
            }
            Event::Translated {
                track_id,
                to,
                lines,
            } => {
                if let Some((asked, into, translation)) = &mut self.translation {
                    if *asked == track_id && *into == to {
                        *translation = match lines {
                            Ok(Some(lines)) => Translation::Lines(lines),
                            Ok(None) => Translation::Same,
                            Err(_) => Translation::Failed,
                        };
                    }
                }
                Vec::new()
            }
            Event::LyricsPlain {
                track_id,
                lines,
                source,
            } => {
                if let Some((asked, lyrics)) = &mut self.lyrics {
                    if *asked == track_id && !matches!(lyrics, Lyrics::Lines(_)) {
                        *lyrics = Lyrics::Plain { lines, source };
                    }
                }
                self.ask_translation()
            }
            Event::LyricsFailed {
                track_id,
                message,
                retry_after,
            } => {
                if let Some((asked, lyrics)) = &mut self.lyrics {
                    if *asked == track_id
                        && !matches!(lyrics, Lyrics::Lines(_) | Lyrics::Plain { .. })
                    {
                        let now = Instant::now();
                        let retry_at = now
                            .checked_add(retry_after)
                            .unwrap_or(now + Duration::from_secs(86_400));
                        *lyrics = Lyrics::Failed { message, retry_at };
                    }
                }
                Vec::new()
            }
            Event::Outputs(devices) => {
                self.outputs = devices;
                self.outputs_loading = false;
                self.outputs_error = None;
                Vec::new()
            }
            Event::OutputsFailed(message) => {
                self.outputs_loading = false;
                self.outputs_error = Some(message);
                Vec::new()
            }
            Event::OutputLost => {
                self.output = None;
                self.output_notice = Some(t!("state-output-lost").into_owned());
                Vec::new()
            }
            Event::OutputFailed(message) => {
                self.output_notice = Some(message);
                Vec::new()
            }
            Event::SaveFailed { title, message } => {
                self.save_error = Some(format!("{title}: {message}"));
                Vec::new()
            }
            Event::Genres {
                artist,
                tags,
                photo,
            } => {
                let key = crate::wrapped::artist_key(&artist);
                self.genres_pending.remove(&key);
                self.collection.genres.insert(key.clone(), tags);
                let Some(photo) = photo else {
                    return Vec::new();
                };
                self.collection.artist_photos.insert(key, photo.clone());
                cover_requests(&mut self.covers, &mut self.artwork_order, &[Some(photo)])
            }
            Event::Artwork {
                url,
                image,
                tint,
                size,
            } => {
                if let Some([red, green, blue]) = tint {
                    self.tints.insert(url.clone(), Color::rgb(red, green, blue));
                }
                if let Some(size) = size.filter(|(wide, high)| *wide > 0 && *high > 0) {
                    self.picture_sizes.insert(url.clone(), size);
                }
                if self.artwork.insert(url.clone(), image).is_none() {
                    self.artwork_order.push_back(url);
                }
                self.forget_old_covers();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Takes the player as the backend now describes it.
    pub fn show(&mut self, player: PlayerView) -> Vec<Command> {
        // A SponsorBlock segment just jumped over is said, for a moment.
        let jumped = |view: &PlayerView| view.skipped.as_ref().map_or(0, |(count, _)| *count);
        if jumped(&player) > jumped(&self.player) {
            self.skip_notice = player
                .skipped
                .as_ref()
                .map(|(_, category)| (category.clone(), Instant::now()));
        }
        let before = self.player.current.as_ref().map(|track| track.id.as_str());
        let now = player.current.as_ref().map(|track| track.id.as_str());
        if before != now {
            self.lyrics_scroll_reset = true;
            self.lyric_shown = None;
            self.lyric_glide.snap_to(0.0, Instant::now());
        }
        // The video's sound in a song's place is that song still: until the song is back
        // with the window, or something else plays.
        let video = self.footage().map(|footage| footage.video.id.clone());
        let returned = self.restoring_song
            && !player.switching_rendition
            && self
                .swapped
                .as_ref()
                .is_some_and(|song| now == Some(song.id.as_str()));
        if returned
            || self
                .swapped
                .as_ref()
                .is_some_and(|song| now != Some(song.id.as_str()) && now != video.as_deref())
        {
            self.swapped = None;
            self.restoring_song = false;
        }
        if self.cinema_rendition && self.swapped.is_none() && before != now {
            self.cinema = false;
            self.cinema_rendition = false;
        }
        // Only a song that starts is said, not one that is merely loaded behind a pause.
        let mut announce = None;
        if let Some(track) = player.current.as_ref().filter(|track| {
            before != Some(track.id.as_str()) && self.swapped.is_none() && !returned
        }) {
            self.collection.heard(track);
            if self.settings.track_notifications && player.playing {
                announce = Some(Command::NotifyTrack {
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                });
            }
        }
        if player.position != self.player.position || player.playing != self.player.playing {
            self.heard = (player.position, Instant::now());
        }
        // Shuffle turned on or off is kept for the next start.
        if player.shuffle != self.player.shuffle {
            self.settings.shuffle = player.shuffle;
        }
        self.player = player;
        // The song's own video in its place is that song still.
        let song = self.swapped.clone().or_else(|| self.player.current.clone());
        let (playing, position, duration) = (
            self.player.playing,
            self.player.position,
            self.player.duration,
        );
        // A story's moments are Replay's own, not plays to count.
        let scrobbles = if self.replay_story.is_some() || self.wrapped_songs.is_some() {
            Vec::new()
        } else {
            self.listen(
                song,
                playing,
                position,
                duration,
                Instant::now(),
                chrono::Utc::now().timestamp(),
            )
        };
        // The playing track's cover is also shown large, in the right panel.
        let large = self
            .player
            .current
            .as_ref()
            .and_then(|track| track.artwork_url.as_deref())
            .map(large_cover);
        // A phone's player stands on it blurred.
        let backdrop = self
            .player
            .current
            .as_ref()
            .and_then(|track| track.artwork_url.as_deref())
            .filter(|_| self.mobile || self.tv)
            .map(backdrop_key);
        // And the panel of what plays shows what comes next.
        let next = self
            .player
            .upcoming
            .first()
            .filter(|_| self.shows_playing())
            .map(|track| &track.artwork_url);
        let mut commands = cover_requests(
            &mut self.covers,
            &mut self.artwork_order,
            self.player
                .current
                .iter()
                .map(|track| &track.artwork_url)
                .chain([&large, &backdrop])
                .chain(next),
        );
        commands.extend(self.upcoming_covers());
        commands.extend(self.ask_lyrics());
        commands.extend(self.ask_about());
        commands.extend(scrobbles);
        commands.extend(announce);
        if self.swapped.is_some() && !self.restoring_song && self.player.error.is_some() {
            self.cinema = false;
            self.cinema_rendition = false;
            commands.extend(self.resound());
        }
        commands.extend(self.sync_clip());
        commands
    }

    /// Follows what plays as it is listened to: past `replay::counts_after` it counts as played,
    /// and from there each second heard is added to its play. Paused time is not; the same
    /// song played again from its beginning is another play.
    /// It is also said to Last.fm and ListenBrainz: as it starts, and once heard as Last.fm asks.
    fn listen(
        &mut self,
        song: Option<Track>,
        playing: bool,
        position: f64,
        duration: f64,
        now: Instant,
        unix: i64,
    ) -> Vec<Command> {
        let again = |listening: &Listening| position < 3.0 && listening.position > position + 10.0;
        let same = |listening: &Listening| {
            song.as_ref()
                .is_some_and(|song| song.id == listening.track.id)
                && !again(listening)
        };
        match self.listening.as_mut().filter(|listening| same(listening)) {
            Some(listening) => {
                if let Some(since) = listening.since {
                    listening.heard += now.saturating_duration_since(since).as_secs_f64();
                }
                listening.since = playing.then_some(now);
                listening.position = position;
            }
            None => {
                self.listening = song.map(|track| Listening {
                    track,
                    at: unix,
                    heard: 0.0,
                    sent: false,
                    since: playing.then_some(now),
                    counted: false,
                    position,
                });
                let starting = self
                    .listening
                    .as_ref()
                    .filter(|_| playing && self.scrobbling.any());
                return starting
                    .map(|listening| Command::NowPlaying {
                        accounts: self.scrobbling.clone(),
                        listen: crate::scrobble::Listen::of(&listening.track, listening.at),
                    })
                    .into_iter()
                    .collect();
            }
        }
        let Some(listening) = self.listening.as_mut() else {
            return Vec::new();
        };
        let mut commands = Vec::new();
        if !listening.sent && crate::scrobble::sends(listening.heard, duration) {
            listening.sent = true;
            if self.scrobbling.any() {
                self.scrobbling
                    .keep(&crate::scrobble::Listen::of(&listening.track, listening.at));
                commands.push(Command::Scrobble(self.scrobbling.clone()));
            }
        }
        let plays = &mut self.collection.plays;
        if listening.counted {
            if let Some(play) = plays
                .last_mut()
                .filter(|play| play.at == listening.at && play.track.id == listening.track.id)
            {
                play.seconds = listening.heard as u32;
            }
        } else if listening.heard >= crate::replay::counts_after(duration) {
            listening.counted = true;
            plays.push(crate::replay::Play {
                track: listening.track.clone(),
                at: listening.at,
                seconds: listening.heard as u32,
            });
            if plays.len() > PLAYS_KEPT {
                plays.drain(..plays.len() - PLAYS_KEPT);
            }
        }
        commands
    }

    /// Asks what the artists followed have out and whether the app has a later version:
    /// once when the window opens.
    pub fn ask_news(&mut self) -> Vec<Command> {
        let followed: Vec<String> = self
            .collection
            .artists()
            .map(|(_, artist)| artist.id.clone())
            .collect();
        let news = (!followed.is_empty()).then_some(Command::News(followed));
        news.into_iter().chain([Command::CheckUpdate]).collect()
    }

    /// Whether the bell has something to say: news not looked at yet, or a later version.
    pub fn has_news(&self) -> bool {
        self.news_count() > 0
    }

    /// How many things the bell has to say.
    pub fn news_count(&self) -> usize {
        usize::from(self.update.is_some())
            + usize::from(self.import_report.is_some())
            + self
                .collection
                .news
                .iter()
                .filter(|(_, unseen)| *unseen)
                .count()
    }

    /// The artist of what plays is looked for once, while the panel that presents them
    /// shows: by their name, so the next track of theirs asks nothing.
    fn ask_about(&mut self) -> Vec<Command> {
        let shown = self.shows_playing() || (self.mobile && self.page == Page::Playing);
        let Some(track) = self.player.current.as_ref().filter(|_| shown) else {
            return Vec::new();
        };
        if self
            .about
            .as_ref()
            .is_some_and(|(asked, _)| *asked == track.artist)
        {
            return Vec::new();
        }
        self.about = Some((track.artist.clone(), None));
        vec![Command::About(track.clone())]
    }

    pub fn is_followed(&self, artist: &ArtistRef) -> bool {
        self.collection
            .artists()
            .any(|(_, followed)| followed.id == artist.id)
    }

    /// The music videos of the artist of what plays, other than what plays, once known.
    pub fn related_videos(&self) -> Vec<&Track> {
        let Some(current) = self.player.current.as_ref() else {
            return Vec::new();
        };
        match &self.about_videos {
            Some((asked, videos)) if *asked == current.artist => videos
                .iter()
                .filter(|video| video.id != current.id)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The artist of what plays as the catalog presents them, once that is known.
    pub fn about_artist(&self) -> Option<&Known> {
        let (asked, found) = self.about.as_ref()?;
        (*asked == self.player.current.as_ref()?.artist).then_some(found.as_ref()?)
    }

    fn ask_artist_page_about(&mut self) -> Option<Command> {
        let Page::Artist(artist) = &self.page else {
            return None;
        };
        if self.artist_page_about_pending.is_some()
            || self.artist_page_about_entry(&artist.id).is_some()
        {
            return None;
        }
        self.artist_page_about_pending = Some(artist.id.clone());
        Some(Command::ArtistPageAbout(artist.id.clone()))
    }

    fn artist_page_about_entry(&self, id: &str) -> Option<&Option<String>> {
        self.artist_page_about
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, description)| description)
    }

    /// The catalog description for the Artist page on screen, if it has arrived and exists.
    /// Loading, missing, and non-Artist pages all return `None`.
    pub fn artist_page_description(&self) -> Option<&str> {
        let Page::Artist(artist) = &self.page else {
            return None;
        };
        self.artist_page_about_entry(&artist.id)?.as_deref()
    }

    /// Whether the right panel shows what plays, the one place a clip is seen.
    fn shows_playing(&self) -> bool {
        !self.mobile && self.panel_open && !self.queue_open && !self.activity_open
    }

    /// The song that plays, also while its video's own sound has its place.
    fn song(&self) -> Option<&Track> {
        self.swapped.as_ref().or(self.player.current.as_ref())
    }

    /// The song whose name the right panel shows large, while it does.
    pub fn panel_title(&self) -> Option<&str> {
        self.current()
            .filter(|_| self.shows_playing())
            .map(|track| track.id.as_str())
    }

    /// Whether the name in the right panel is long and slides along its room.
    pub fn title_moves(&self) -> bool {
        self.motion
            && !self.settings.reduce_motion
            && self
                .title_reach
                .as_ref()
                .is_some_and(|(id, reach, _)| *reach > 1.0 && self.panel_title() == Some(id))
    }

    /// Whether the right panel is shut to the strip that peeks at what plays, as Spotify's,
    /// where its video goes on showing.
    pub fn peeks(&self) -> bool {
        !self.mobile && self.wide && !self.panel_open
    }

    /// Whether what plays is somewhere its video is seen, and the user wants videos.
    fn wants_footage(&self) -> bool {
        self.onboarding.is_none()
            && !self.settings.reduce_motion
            && (self.cinema_rendition
                || self.settings.clips
                    && (self.cinema
                        || !self.mobile
                            && !self.lyrics_open()
                            && (self.shows_playing() || self.peeks())
                        || self.mobile && self.page == Page::Playing && !self.queue_open))
    }

    /// Reconciles the active download with the visible video surface.
    fn sync_clip(&mut self) -> Option<Command> {
        let wanted = self
            .song()
            .filter(|track| self.wants_footage() && !self.missing_clips.contains(&track.id));
        if self
            .clip
            .as_ref()
            .is_some_and(|(id, _)| wanted.is_some_and(|track| track.id == *id))
        {
            return None;
        }
        if let Some(track) = wanted.cloned() {
            self.clip_request += 1;
            self.clip = Some((track.id.clone(), ClipLoad::Pending(self.clip_request)));
            return Some(Command::Clip {
                request: self.clip_request,
                track,
            });
        }
        if matches!(&self.clip, Some((_, ClipLoad::Pending(_)))) {
            self.clip = None;
            return Some(Command::CancelClip);
        }
        None
    }

    /// The footage of the song that plays, once it has arrived.
    fn footage(&self) -> Option<&Arc<Footage>> {
        let (asked, ClipLoad::Ready(footage)) = self.clip.as_ref()? else {
            return None;
        };
        (Some(asked) == self.song().map(|song| &song.id)).then_some(footage)
    }

    /// The user can explicitly ask for this song's video unless it was unavailable.
    pub fn can_switch_to_video(&self) -> bool {
        !self.settings.reduce_motion
            && self
                .song()
                .is_some_and(|track| !self.missing_clips.contains(&track.id))
    }

    /// Whether the whole video can keep time with what sounds: it is the video's own
    /// sound, or the song lasts what the video does.
    fn follows(&self, footage: &Footage) -> bool {
        let video = &footage.video;
        self.player.current.as_ref().is_some_and(|track| {
            track.id == video.id || track.duration_ms.abs_diff(video.duration_ms) <= SAME_LENGTH_MS
        })
    }

    /// What to show of the song's footage now, named so that another showing is another
    /// name: the whole video where it keeps time, and a stretch of it in the panel where
    /// it does not.
    pub fn screening(&self) -> Option<(String, &Arc<Footage>, Showing)> {
        let footage = self.footage().filter(|_| self.wants_footage())?;
        if self.player.switching_rendition {
            return None;
        }
        let showing = match (self.follows(footage), self.cinema) {
            (true, true) => Showing::Large,
            (true, false) => Showing::Small,
            (false, false) => Showing::Loop,
            (false, true) => return None,
        };
        Some((format!("{}:{showing:?}", self.song()?.id), footage, showing))
    }

    /// The sound that goes with what is seen. A video that fills the window and does not
    /// last what its song does plays with its own; out of the window, the song is back.
    fn resound(&mut self) -> Vec<Command> {
        if self.cinema && self.wants_footage() {
            let Some(footage) = self.footage() else {
                return Vec::new();
            };
            if (self.swapped.is_none() || self.restoring_song)
                && (self.cinema_rendition || self.restoring_song || !self.follows(footage))
                && self.song().is_some_and(|song| song.id != footage.video.id)
            {
                let video = footage.video.clone();
                self.swapped = self.song().cloned();
                self.restoring_song = false;
                return vec![Command::Swap(video)];
            }
        } else if let Some(song) = self.swapped.as_ref().filter(|_| !self.restoring_song) {
            self.restoring_song = true;
            return vec![Command::Swap(song.clone())];
        }
        Vec::new()
    }

    /// A version with a different runtime can have an intro or cuts that offset the song's lyrics.
    pub fn cinema_lyrics_aligned(&self) -> bool {
        !self.player.switching_rendition
            && self.swapped.as_ref().is_none_or(|song| {
                self.player.current.as_ref().is_some_and(|current| {
                    song.duration_ms.abs_diff(current.duration_ms) <= SAME_LENGTH_MS
                })
            })
    }

    /// What the user plays and already has, for the catalog to pick from.
    fn taste(&self) -> Taste {
        let collection = &self.collection;
        let seeds = discover::seeds(&collection.heard, &collection.liked, SEEDS);
        // A list excluded from the taste is left out; the songs played or liked are not.
        let own = || {
            collection
                .heard
                .iter()
                .chain(&collection.liked)
                .chain(&self.saved)
                .chain(
                    collection
                        .playlists
                        .iter()
                        .filter(|playlist| !playlist.excluded_from_taste)
                        .flat_map(|playlist| &playlist.tracks),
                )
        };
        // A track by several is a track of each of them.
        let credited = own().flat_map(|track| {
            std::iter::once(track.artist.as_str()).chain(track.artist.split([',', '&']))
        });
        let followed = collection.artists().map(|(_, artist)| artist.name.as_str());
        let visited = collection.recent.iter().filter_map(|entry| match entry {
            Entry::Artist(artist) => Some(artist.id.clone()),
            Entry::Album(_) => None,
        });
        let mut artist_ids: Vec<String> = Vec::new();
        for id in seeds
            .iter()
            .filter_map(|seed| seed.artist_id.clone())
            .chain(collection.artists().map(|(_, artist)| artist.id.clone()))
            .chain(visited)
        {
            if !artist_ids.contains(&id) {
                artist_ids.push(id);
            }
        }
        Taste {
            tracks: own().map(|track| track.id.clone()).collect(),
            artists: credited.chain(followed).map(discover::plain).collect(),
            artist_ids,
            albums: collection
                .albums()
                .map(|(_, album)| album.id.clone())
                .collect(),
            recent: discover::latest_by_artist(&collection.heard, RECENT_SEEDS),
            seeds,
        }
    }

    /// Asks for the home page's picks, once for each set of artists the user plays most,
    /// and for the covers of what was heard and of what was heard again, the picture of its mix.
    pub fn ask_picks(&mut self) -> Vec<Command> {
        let heard = &self.collection.heard;
        let repeat = discover::on_repeat(heard, REPEAT);
        let mut commands = cover_requests(
            &mut self.covers,
            &mut self.artwork_order,
            covers_of(&heard[..heard.len().min(SHELF)]).chain(covers_of(&repeat)),
        );
        let taste = self.taste();
        let mut artists: Vec<String> = taste
            .seeds
            .iter()
            .map(|seed| discover::plain(&seed.artist))
            .collect();
        artists.sort();
        let anything = !taste.seeds.is_empty() || !taste.artist_ids.is_empty();
        if anything && self.picked_for.as_ref() != Some(&artists) {
            self.picked_for = Some(artists);
            self.picks_coming = [true; 3];
            commands.push(Command::Discover(taste));
        }
        commands
    }

    /// Whether the home has picks of the taste to show, or some on their way.
    pub fn has_picks(&self) -> bool {
        !self.mixes().is_empty()
            || !self.recent_picks.is_empty()
            || !self.picked_artists.is_empty()
            || !self.picked_albums.is_empty()
            || self.picks_coming.contains(&true)
    }

    /// Whether a cover is on its way: asked for, and neither in nor known to be missing.
    pub fn cover_coming(&self, url: &str) -> bool {
        self.covers.contains(url)
            && !self.artwork.contains_key(url)
            && !self.missing_covers.contains(url)
    }

    /// Covers asked for that have neither arrived nor failed.
    pub fn covers_pending(&self) -> usize {
        self.covers
            .iter()
            .filter(|url| !self.artwork.contains_key(*url) && !self.missing_covers.contains(*url))
            .count()
    }

    /// Whether the first screen's covers are in: some were asked for and none is still coming.
    pub fn first_covers_in(&self) -> bool {
        !self.covers.is_empty() && self.covers_pending() == 0
    }

    /// Whether a dialog of the app's own stands over the window, the first run's included:
    /// what offers itself over the window waits for it to close.
    pub fn dialog_open(&self) -> bool {
        self.replay_story.is_some()
            || self.room_invite
            || self.welcome
            || self.onboarding.is_some()
            || self.sharing.is_some()
            || self.cover_menu.is_some()
            || self.cover_view.is_some()
            || self.creating.is_some()
            || self.importing.is_some()
            || (self.import_run.is_some() && !self.import_hidden)
            || self.missed_open
            || self.confirm.is_some()
            || self.handoff.is_some()
            || self.profile_draft.is_some()
            || self.cropping.is_some()
    }

    /// What plays and what follows it, to be gone on with the next time the app opens.
    pub fn session(&self) -> Option<Session> {
        let current = self.current()?.clone();
        let tracks = std::iter::once(current)
            .chain(self.player.upcoming.iter().take(SESSION_KEPT).cloned())
            .collect();
        Some(Session {
            tracks,
            position: self.player.position,
        })
    }

    /// Whether the recent searches drop down from the desktop's search field.
    pub fn recent_searches_shown(&self) -> bool {
        !self.mobile
            && self.search_focused
            && self.query.is_empty()
            && !self.collection.searches.is_empty()
    }

    /// Asks for the translation of what plays once its lyrics are in, while translating is on.
    pub fn ask_translation(&mut self) -> Vec<Command> {
        let Some(track) = self.current().filter(|_| self.settings.translate_lyrics) else {
            return Vec::new();
        };
        let to = crate::i18n::current().tag().to_owned();
        if self
            .translation
            .as_ref()
            .is_some_and(|(asked, into, _)| *asked == track.id && *into == to)
        {
            return Vec::new();
        }
        let lines: Vec<String> = match self.lines() {
            [] => self.plain_lyrics().to_vec(),
            lines => lines.iter().map(|line| line.text.clone()).collect(),
        };
        if lines.is_empty() {
            return Vec::new();
        }
        let track_id = track.id.clone();
        self.translation = Some((track_id.clone(), to.clone(), Translation::Asking));
        vec![Command::Translate {
            track_id,
            lines,
            to,
        }]
    }

    /// The translation of the `index`-th line of what plays, while translating is on; none for
    /// a blank line or one that reads the same.
    pub fn translated(&self, index: usize, line: &str) -> Option<&str> {
        if line.trim().is_empty() {
            return None;
        }
        let track = self.current().filter(|_| self.settings.translate_lyrics)?;
        match &self.translation {
            Some((asked, _, Translation::Lines(lines))) if *asked == track.id => lines
                .get(index)
                .map(String::as_str)
                .filter(|said| !said.is_empty() && *said != line.trim()),
            _ => None,
        }
    }

    /// Whether the lyrics of what plays can be translated: they are in, and in another language
    /// as far as is known.
    pub fn translatable(&self) -> bool {
        let known_same = self.current().is_some_and(|track| matches!(&self.translation, Some((asked, _, Translation::Same)) if *asked == track.id));
        !known_same && (!self.lines().is_empty() || !self.plain_lyrics().is_empty())
    }

    /// The songs the playlist on screen is offered, the ones shown first; none on any other page.
    pub fn suggestions(&self) -> Vec<&Track> {
        let Page::Playlist(id) = self.page else {
            return Vec::new();
        };
        let Some(playlist) = self.collection.playlist(id) else {
            return Vec::new();
        };
        self.suggestion_candidates()
            .iter()
            .filter(|track| !playlist.tracks.iter().any(|held| held.id == track.id))
            .collect()
    }

    /// Recommendations for the visible shelf, using the playlist's cached membership on redraw.
    pub fn visible_suggestions(
        &self,
        contains: impl Fn(&str) -> bool,
    ) -> impl Iterator<Item = &Track> {
        self.suggestion_candidates()
            .iter()
            .filter(move |track| !contains(&track.id))
            .take(SUGGESTED_SHOWN)
    }

    fn suggestion_candidates(&self) -> &[Track] {
        self.suggested
            .as_ref()
            .filter(|suggested| self.page == Page::Playlist(suggested.playlist))
            .map_or(&[], |suggested| &suggested.tracks)
    }

    /// Asks for what goes with a playlist the first time its page is on screen.
    pub fn ask_suggested(&mut self) -> Vec<Command> {
        let Page::Playlist(id) = self.page else {
            return Vec::new();
        };
        if self
            .suggested
            .as_ref()
            .is_some_and(|suggested| suggested.playlist == id)
            || self.collection.playlist(id).is_none()
        {
            return Vec::new();
        }
        self.suggested = Some(Suggested {
            playlist: id,
            ..Suggested::default()
        });
        self.ask_more_suggested()
    }

    /// Asks for more of what goes with the playlist once few are left to show. Each time
    /// other songs of it lead, its latest first; an empty one goes by what the user plays.
    fn ask_more_suggested(&mut self) -> Vec<Command> {
        let left = self.suggestions().len();
        let Some(suggested) = self
            .suggested
            .as_ref()
            .filter(|suggested| !suggested.asking && left < SUGGESTED_LOW)
        else {
            return Vec::new();
        };
        let Some(playlist) = self.collection.playlist(suggested.playlist) else {
            return Vec::new();
        };
        let tracks = &playlist.tracks;
        let seeds: Vec<Track> = if tracks.is_empty() {
            discover::seeds(&self.collection.heard, &self.collection.liked, SEEDS)
        } else {
            (0..SEEDS.min(tracks.len()))
                .map(|k| {
                    tracks[tracks.len() - 1 - (suggested.round * SEEDS + k) % tracks.len()].clone()
                })
                .collect()
        };
        if seeds.is_empty() {
            return Vec::new();
        }
        let mut known = suggested.offered.clone();
        known.extend(tracks.iter().map(|track| track.id.clone()));
        let playlist = suggested.playlist;
        let suggested = self.suggested.as_mut().unwrap();
        suggested.round += 1;
        suggested.asking = true;
        vec![Command::Suggest {
            playlist,
            seeds,
            known,
        }]
    }

    fn suggested_covers(&mut self) -> Vec<Command> {
        let urls: Vec<Option<String>> = self
            .suggestions()
            .into_iter()
            .take(SUGGESTED_SHOWN)
            .map(|track| track.artwork_url.clone())
            .collect();
        cover_requests(&mut self.covers, &mut self.artwork_order, &urls)
    }

    /// A recommendation played, added to the playlist, or the ones shown traded for the next.
    fn suggestion_action(&mut self, id: &str) -> Vec<Command> {
        let shown: Vec<Track> = self
            .suggestions()
            .into_iter()
            .take(SUGGESTED_SHOWN)
            .cloned()
            .collect();
        let picked = |prefix: &str| {
            id.strip_prefix(prefix)
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| shown.get(index))
        };
        // A row plays the ten shown from it, as Spotify's.
        if let Some(index) = id
            .strip_prefix("suggested:")
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|index| *index < shown.len())
        {
            if self
                .current()
                .is_some_and(|current| current.id == shown[index].id)
            {
                return vec![Command::PlayPause];
            }
            return vec![Command::PlayList {
                tracks: shown,
                index,
            }];
        }
        let Some(suggested) = self.suggested.as_mut() else {
            return Vec::new();
        };
        if let Some(track) = picked("suggested-add:") {
            // It goes to the end of the list, and the next one takes its place on the shelf.
            let playlist = suggested.playlist;
            self.add_playlist_track(playlist, track.clone());
        } else if id == "suggested-refresh" {
            suggested
                .tracks
                .retain(|track| !shown.iter().any(|gone| gone.id == track.id));
        } else {
            return Vec::new();
        }
        let mut commands = self.ask_more_suggested();
        commands.extend(self.suggested_covers());
        commands
    }

    /// The lyrics are only looked for while they are on screen, once for each track.
    fn ask_lyrics(&mut self) -> Vec<Command> {
        // Their page shows them all, and the panel of what plays a few of them.
        let shown = self.lyrics_open()
            || self.shows_playing()
            || self.cinema
            || (self.mobile && self.page == Page::Playing);
        let Some(track) = self.current().filter(|_| shown) else {
            return Vec::new();
        };
        if self
            .lyrics
            .as_ref()
            .is_some_and(|(asked, _)| *asked == track.id)
        {
            return Vec::new();
        }
        let track = track.clone();
        self.lyrics = Some((track.id.clone(), Lyrics::Loading));
        self.lyric_shown = None;
        vec![Command::Lyrics(track)]
    }

    /// Lets the covers seen longest ago go once there are more than `ARTWORK_KEPT`, and
    /// forgets they were asked for, so a page that shows one again asks again. The cover of
    /// what plays and the library's stay.
    fn forget_old_covers(&mut self) {
        if self.artwork_order.len() <= ARTWORK_KEPT {
            return;
        }
        let playing = self
            .player
            .current
            .as_ref()
            .and_then(|track| track.artwork_url.clone());
        // The library's covers are asked for once, at start, so letting one go would leave
        // its row grey for good: they stay with the one playing.
        let library: HashSet<String> = self.collection_urls().into_iter().flatten().collect();
        for _ in 0..self.artwork_order.len().saturating_sub(ARTWORK_KEPT) {
            let Some(url) = self.artwork_order.pop_front() else {
                break;
            };
            if Some(&url) == playing.as_ref() || library.contains(&url) {
                self.artwork_order.push_back(url);
                continue;
            }
            self.artwork.remove(&url);
            self.picture_sizes.remove(&url);
            self.covers.remove(&url);
        }
    }

    /// The lines of what plays, when they are known.
    /// The lines a share card carries: up to four from the one being sung, when the track
    /// shared is the one playing.
    pub fn share_lines(&self) -> Vec<String> {
        if self.sharing.as_ref().map(|track| &track.id) != self.current().map(|track| &track.id) {
            return Vec::new();
        }
        let lines = self.lines();
        let from = active(lines, self.playhead_ms(Instant::now())).unwrap_or(0);
        let sung: Vec<String> = lines
            .iter()
            .skip(from)
            .filter(|line| !line.is_gap())
            .take(4)
            .map(|line| line.text.clone())
            .collect();
        if !sung.is_empty() {
            return sung;
        }
        self.plain_lyrics()
            .iter()
            .filter(|line| !line.trim().is_empty())
            .take(4)
            .cloned()
            .collect()
    }

    pub fn lines(&self) -> &[Line] {
        match (&self.lyrics, self.current()) {
            (Some((asked, Lyrics::Lines(lines))), Some(track)) if *asked == track.id => lines,
            _ => &[],
        }
    }

    /// The un-timed words for the current track only.
    pub fn plain_lyrics(&self) -> &[String] {
        match (&self.lyrics, self.current()) {
            (Some((asked, Lyrics::Plain { lines, .. })), Some(track)) if *asked == track.id => {
                lines
            }
            _ => &[],
        }
    }

    /// Where the song is now, in milliseconds: the engine's last reading, carried on while it
    /// plays by the time since, though never more than a reading late.
    pub fn playhead_ms(&self, now: Instant) -> u64 {
        let (position, since) = self.heard;
        let carried = if self.player.playing {
            now.saturating_duration_since(since)
                .min(Duration::from_millis(300))
                .as_secs_f64()
        } else {
            0.0
        };
        ((position + carried - self.output_latency).max(0.0) * 1000.0) as u64
    }

    /// Whether a phone's lyrics are filling as their words are sung, or the words just sung
    /// are settling, which needs frames between the engine's readings. Lines timed only as a
    /// whole light at once and need none.
    pub fn lyrics_fill(&self) -> bool {
        let timed = |index: usize| {
            self.lines()
                .get(index)
                .is_some_and(|line| !line.words.is_empty())
        };
        // A television shows them beside its player.
        let shown = (self.mobile && self.page == Page::Lyrics)
            || (self.tv && matches!(self.page, Page::Playing | Page::Lyrics));
        shown
            && self.player.playing
            && self.motion
            && !self.settings.reduce_motion
            && self
                .active_line()
                .is_some_and(|sung| timed(sung) || sung.checked_sub(1).is_some_and(timed))
    }

    /// The line being sung.
    pub fn active_line(&self) -> Option<usize> {
        // What is heard, which an AirPlay speaker or TV plays a while after the player's clock.
        active(
            self.lines(),
            ((self.player.position - self.output_latency).max(0.0) * 1000.0) as u64,
        )
    }

    pub fn lyrics_open(&self) -> bool {
        self.page == Page::Lyrics
    }

    /// The line to bring into view, once each time the song moves on to another.
    pub fn line_to_reveal(&mut self) -> Option<String> {
        let line = self.active_line().filter(|_| self.lyrics_open());
        if line == self.lyric_shown {
            return None;
        }
        self.lyric_shown = line;
        line.map(|index| format!("lyric:{index}"))
    }

    /// Holds the rows of the lyrics where they were before the list jumped `by` to the line
    /// being sung, and lets them spring after it from where, and as fast as, they still moved.
    /// Without motion they are in place at once.
    pub fn glide_lyrics(&mut self, by: f32, now: Instant) {
        let from = self.lyric_glide.value(now) + by;
        if self.motion {
            self.lyric_glide
                .release(from, self.lyric_glide.velocity(now), 0.0, now);
        } else {
            self.lyric_glide.snap_to(0.0, now);
        }
    }

    /// Slides the player's lyric card `to` this far up, by spring when it was already on
    /// screen and moving is allowed; `None` when the card is not laid out. Whether it moved.
    pub fn follow_lyric_card(&mut self, to: Option<f32>, now: Instant) -> bool {
        let Some(to) = to else {
            self.lyric_card_shown = false;
            return false;
        };
        if (self.lyric_card.target() - to).abs() < 0.5 && self.lyric_card_shown {
            return false;
        }
        if self.lyric_card_shown && self.motion {
            self.lyric_card.release(
                self.lyric_card.value(now),
                self.lyric_card.velocity(now),
                to,
                now,
            );
        } else {
            self.lyric_card.snap_to(to, now);
        }
        self.lyric_card_shown = true;
        true
    }

    /// The stream the track `id` plays from, as `Opus · 141 kbps · 48 kHz`, once it is fetched.
    pub fn format_of(&self, id: &str) -> Option<&str> {
        self.formats
            .iter()
            .rev()
            .find(|(track, _)| track == id)
            .map(|(_, format)| format.as_str())
    }

    pub fn lyric_card_offset(&self, now: Instant) -> f32 {
        self.lyric_card.value(now)
    }

    /// How far below its place the row of line `index` is painted at `now`. A row sets off a
    /// little after the one before it, counting out from the line being sung, so the list
    /// ripples into place instead of moving as one slab.
    pub fn lyric_lag(&self, index: usize, now: Instant) -> f32 {
        let distance = self
            .active_line()
            .map_or(index, |line| line.abs_diff(index))
            .min(LYRIC_RIPPLE_ROWS);
        self.lyric_glide.value(
            now.checked_sub(LYRIC_RIPPLE * distance as u32)
                .unwrap_or(now),
        )
    }

    /// The queue's covers are only fetched while the queue is on screen.
    fn upcoming_covers(&mut self) -> Vec<Command> {
        if !self.queue_open {
            return Vec::new();
        }
        cover_requests(
            &mut self.covers,
            &mut self.artwork_order,
            covers_of(&self.player.upcoming),
        )
    }
}

/// `m:ss`, the way a player writes a time.
pub fn clock(seconds: f64) -> String {
    let total = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    format!("{}:{:02}", total / 60, total % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            title: id.into(),
            artist: "artist".into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: Some(format!("https://img/{id}")),
            duration_ms: 200_000,
            explicit: false,
        }
    }

    fn found(ids: &[&str]) -> Found {
        Found {
            tracks: ids.iter().map(|id| track(id)).collect(),
            ..Found::default()
        }
    }

    #[test]
    fn a_track_moves_within_its_playlist() {
        let mut collection = Collection::default();
        let id = collection.create(Draft {
            name: "list".into(),
            ..Draft::default()
        });
        for id_ in ["a", "b", "c"] {
            collection.add(id, track(id_));
        }
        collection.move_track(id, 0, 2);
        let ids: Vec<&str> = collection
            .playlist(id)
            .unwrap()
            .tracks
            .iter()
            .map(|track| track.id.as_str())
            .collect();
        assert_eq!(ids, ["b", "c", "a"]);
    }

    fn album(id: &str, artist_id: Option<&str>) -> Album {
        Album {
            id: id.into(),
            title: id.into(),
            artist: "artist".into(),
            artist_id: artist_id.map(Into::into),
            year: "2017".into(),
            artwork_url: Some(format!("https://img/{id}")),
            tracks: vec![track("t1"), track("t2")],
        }
    }

    fn artist(id: &str) -> Artist {
        let release = |id: &str| AlbumRef {
            id: id.into(),
            title: id.into(),
            artist: None,
            year: "2019".into(),
            artwork_url: None,
        };
        Artist {
            id: id.into(),
            name: id.into(),
            subscribers: None,
            artwork_url: None,
            songs: vec![track("s1"), track("s2")],
            albums: vec![release("lp")],
            singles: vec![release("single")],
            videos: Vec::new(),
            related: Vec::new(),
        }
    }

    #[test]
    fn the_panel_lists_the_playing_artists_other_videos_and_plays_one() {
        let mut state = State::default();
        let playing = track("v1");
        state.player.current = Some(playing.clone());
        state.about = Some((playing.artist.clone(), None));
        let videos = vec![track("v1"), track("v2"), track("v3")];
        state.apply(Event::AboutVideos {
            artist: "someone else".into(),
            videos: videos.clone(),
        });
        assert!(
            state.related_videos().is_empty(),
            "an answer for another artist is dropped"
        );
        state.apply(Event::AboutVideos {
            artist: playing.artist.clone(),
            videos: videos.clone(),
        });
        let ids: Vec<&str> = state
            .related_videos()
            .iter()
            .map(|video| video.id.as_str())
            .collect();
        assert_eq!(ids, ["v2", "v3"], "what plays is not among them");
        assert_eq!(
            click(&mut state, "npv-video:1"),
            vec![Command::PlayList {
                tracks: vec![track("v2"), track("v3")],
                index: 1
            }]
        );
        assert!(click(&mut state, "npv-video:2").is_empty());
    }

    #[test]
    fn artist_videos_play_from_the_chosen_one_and_related_artists_open_their_page() {
        let mut artist = artist("artist");
        artist.videos = vec![track("v1"), track("v2")];
        artist.related = vec![ArtistRef {
            id: "fan".into(),
            name: "Fan".into(),
            subscribers: None,
            artwork_url: None,
        }];
        let mut state = State::default();
        state.page = Page::Artist(artist.clone());
        assert_eq!(
            click(&mut state, "artist-video:1"),
            vec![
                Command::PlayList {
                    tracks: artist.videos.clone(),
                    index: 1
                },
                Command::ArtistPageAbout("artist".into()),
            ]
        );
        assert!(click(&mut state, "artist-video:2").is_empty());
        assert_eq!(
            click(&mut state, "artist-related:0"),
            vec![Command::Open(Target::Artist("fan".into()))]
        );
        assert!(click(&mut state, "artist-related:1").is_empty());
    }

    fn open_artist_page(state: &mut State, id: &str, target: Target) -> Vec<Command> {
        assert_eq!(
            state.open(target.clone()),
            vec![Command::Open(target.clone())]
        );
        let mut artist = artist(id);
        artist.name = "Same name".into();
        for song in &mut artist.songs {
            song.artwork_url = None;
        }
        let commands = state.apply(Event::Opened {
            target,
            result: Ok(Content::Artist(artist.clone())),
        });
        assert_eq!(
            state.page,
            Page::Artist(artist),
            "render the page before the description arrives"
        );
        commands
    }

    fn artist_page_about_reply(
        state: &mut State,
        id: &str,
        description: Option<&str>,
    ) -> Vec<Command> {
        state.apply(Event::ArtistPageAbout {
            id: id.into(),
            description: description.map(Into::into),
        })
    }

    #[test]
    fn artist_page_about_uses_the_resolved_catalog_id_and_caches_back_and_forward() {
        let mut state = State::default();
        let target = Target::ArtistNamed("Same name".into());
        assert_eq!(
            open_artist_page(&mut state, "a", target.clone()),
            vec![Command::ArtistPageAbout("a".into())]
        );
        assert_eq!(state.artist_page_description(), None);
        assert!(artist_page_about_reply(&mut state, "other", Some("Unsolicited")).is_empty());
        assert_eq!(state.artist_page_description(), None);
        assert!(
            artist_page_about_reply(&mut state, "a", Some("From the catalog.\nSecond line."))
                .is_empty()
        );
        assert_eq!(
            state.artist_page_description(),
            Some("From the catalog.\nSecond line.")
        );
        assert!(click(&mut state, "back").is_empty());
        assert_eq!(state.artist_page_description(), None);
        assert!(click(&mut state, "forward").is_empty());
        assert_eq!(
            state.artist_page_description(),
            Some("From the catalog.\nSecond line.")
        );
        assert!(
            open_artist_page(&mut state, "a", target).is_empty(),
            "a new catalog open reuses the description"
        );
        assert_eq!(
            state.artist_page_description(),
            Some("From the catalog.\nSecond line.")
        );
    }

    #[test]
    fn artist_page_about_keeps_one_lookup_and_skips_intermediate_pages() {
        let mut state = State::default();
        let open =
            |state: &mut State, id: &str| open_artist_page(state, id, Target::Artist(id.into()));
        assert_eq!(
            open(&mut state, "a"),
            vec![Command::ArtistPageAbout("a".into())]
        );
        assert!(open(&mut state, "b").is_empty());
        assert!(open(&mut state, "c").is_empty());
        assert!(click(&mut state, "back").is_empty());
        assert!(click(&mut state, "forward").is_empty());
        assert_eq!(
            artist_page_about_reply(&mut state, "a", Some("Only A")),
            vec![Command::ArtistPageAbout("c".into())]
        );
        assert_eq!(
            state.artist_page_description(),
            None,
            "A and C share a name, not a biography"
        );
        assert!(artist_page_about_reply(&mut state, "c", Some("Only C")).is_empty());
        assert_eq!(state.artist_page_description(), Some("Only C"));
        assert_eq!(
            click(&mut state, "back"),
            vec![Command::ArtistPageAbout("b".into())]
        );
        assert_eq!(state.artist_page_description(), None);
        assert!(artist_page_about_reply(&mut state, "b", None).is_empty());
        assert!(click(&mut state, "forward").is_empty());
        assert_eq!(state.artist_page_description(), Some("Only C"));
        assert!(
            click(&mut state, "back").is_empty(),
            "an absent description is cached too"
        );
        assert_eq!(state.artist_page_description(), None);
        assert!(click(&mut state, "back").is_empty());
        assert_eq!(
            state.artist_page_description(),
            Some("Only A"),
            "late replies are cached by id"
        );
    }

    #[test]
    fn artist_page_about_refetches_evicted_history_without_leaking_another_bio() {
        let mut state = State::default();
        for index in 0..17 {
            let id = index.to_string();
            assert_eq!(
                open_artist_page(&mut state, &id, Target::Artist(id.clone())),
                vec![Command::ArtistPageAbout(id.clone())]
            );
            assert!(artist_page_about_reply(&mut state, &id, Some(&id)).is_empty());
        }
        for index in (1..16).rev() {
            assert!(click(&mut state, "back").is_empty());
            assert_eq!(
                state.artist_page_description(),
                Some(index.to_string().as_str())
            );
        }
        assert_eq!(
            click(&mut state, "back"),
            vec![Command::ArtistPageAbout("0".into())]
        );
        assert_eq!(state.artist_page_description(), None);
    }

    #[test]
    fn artist_page_about_preserves_now_playing_and_ignores_superseded_catalog_loads() {
        let mut state = without_clips();
        let current = Track {
            artist_id: Some("a".into()),
            ..track("now")
        };
        assert!(state
            .show(PlayerView {
                current: Some(current.clone()),
                ..PlayerView::default()
            })
            .contains(&Command::About(current)));
        let who = ArtistRef {
            id: "a".into(),
            name: "artist".into(),
            subscribers: None,
            artwork_url: None,
        };
        let playing = (who, Some("Now Playing bio".into()));
        state.apply(Event::About {
            artist: "artist".into(),
            found: Some(playing.clone()),
        });

        let superseded = Target::Artist("old".into());
        state.open(superseded.clone());
        assert_eq!(
            open_artist_page(&mut state, "a", Target::Artist("a".into())),
            vec![Command::ArtistPageAbout("a".into())]
        );
        assert!(state
            .apply(Event::Opened {
                target: superseded,
                result: Ok(Content::Artist(artist("old")))
            })
            .is_empty());
        assert_eq!(
            state.artist_page_description(),
            None,
            "the playback result is separate even for the same id"
        );
        assert!(artist_page_about_reply(&mut state, "a", Some("Page bio")).is_empty());
        assert_eq!(state.artist_page_description(), Some("Page bio"));
        assert_eq!(
            state.about_artist(),
            Some(&playing),
            "the page result does not replace the playback bio"
        );
    }

    #[test]
    fn a_song_counts_as_played_after_thirty_seconds_heard_and_its_minutes_follow() {
        let mut state = State::default();
        let start = Instant::now();
        let secs = |seconds: u64| start + Duration::from_secs(seconds);
        let song = Some(track("a"));
        state.listen(song.clone(), true, 0.0, 200.0, secs(0), 1_000);
        state.listen(song.clone(), true, 20.0, 200.0, secs(20), 1_000);
        assert!(
            state.collection.plays.is_empty(),
            "twenty seconds are not a play"
        );
        // Paused a minute: that minute is not heard.
        state.listen(song.clone(), false, 20.0, 200.0, secs(20), 1_000);
        state.listen(song.clone(), true, 20.0, 200.0, secs(80), 1_000);
        state.listen(song.clone(), true, 35.0, 200.0, secs(95), 1_000);
        assert_eq!(state.collection.plays.len(), 1);
        assert_eq!(
            (
                state.collection.plays[0].at,
                state.collection.plays[0].seconds
            ),
            (1_000, 35)
        );
        state.listen(song.clone(), true, 155.0, 200.0, secs(215), 1_000);
        assert_eq!(
            state.collection.plays[0].seconds, 155,
            "its seconds follow it"
        );
        // Played again from its beginning, it is another play.
        state.listen(song.clone(), true, 1.0, 200.0, secs(216), 1_200);
        state.listen(song.clone(), true, 31.0, 200.0, secs(246), 1_200);
        assert_eq!(state.collection.plays.len(), 2);
        // Another song starts its own; one skipped early is no play.
        state.listen(Some(track("b")), true, 0.0, 200.0, secs(250), 1_300);
        state.listen(Some(track("c")), true, 0.0, 200.0, secs(255), 1_305);
        state.listen(Some(track("c")), true, 31.0, 200.0, secs(286), 1_305);
        assert_eq!(
            state
                .collection
                .plays
                .iter()
                .map(|play| play.track.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "a", "c"]
        );
    }

    #[test]
    fn signing_in_to_scrobble_keeps_no_password_and_a_listen_goes_once_heard_enough() {
        use crate::scrobble::{Account, LastFm, Service, SignIn};
        let mut state = State::default();
        assert!(
            click(&mut state, "scrobble:lastfm").is_empty(),
            "nothing typed, nothing asked"
        );
        for (id, value) in [
            ("scrobble-key", "k"),
            ("scrobble-secret", "s"),
            ("scrobble-user", "ana"),
            ("scrobble-password", "hunter2"),
        ] {
            state.update(&UiAction::InputChanged {
                id: id.into(),
                value: value.into(),
            });
        }
        assert_eq!(
            click(&mut state, "scrobble:lastfm"),
            vec![Command::ScrobbleSignIn(SignIn::LastFm {
                key: "k".into(),
                secret: "s".into(),
                user: "ana".into(),
                password: "hunter2".into()
            })]
        );
        assert!(
            click(&mut state, "scrobble:lastfm").is_empty(),
            "once at a time"
        );
        state.apply(Event::SignedIn(Err("Invalid password".into())));
        assert!(
            state.scrobble_form.password.is_empty() && state.scrobble_form.error.is_some(),
            "a refused password is not kept either"
        );
        state.apply(Event::SignedIn(Ok(Account::LastFm(LastFm {
            user: "ana".into(),
            key: "k".into(),
            secret: "s".into(),
            session: "sk".into(),
            waiting: Vec::new(),
        }))));
        assert_eq!(state.scrobble_form, ScrobbleForm::default());
        // Playing, it is said; past half of it, it is sent, once.
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        assert!(matches!(
            state
                .listen(Some(track("a")), true, 0.0, 200.0, at(0), 1_000)
                .as_slice(),
            [Command::NowPlaying { .. }]
        ));
        assert!(state
            .listen(Some(track("a")), true, 90.0, 200.0, at(90), 1_000)
            .is_empty());
        let sent = state.listen(Some(track("a")), true, 100.0, 200.0, at(100), 1_000);
        assert!(
            matches!(sent.as_slice(), [Command::Scrobble(accounts)] if accounts.lastfm.as_ref().unwrap().waiting.len() == 1)
        );
        assert!(state
            .listen(Some(track("a")), true, 150.0, 200.0, at(150), 1_000)
            .is_empty());
        state.apply(Event::Scrobbled {
            service: Service::LastFm,
            sent: 1,
        });
        assert!(state.scrobbling.lastfm.as_ref().unwrap().waiting.is_empty());
        click(&mut state, "scrobble:lastfm-out");
        assert!(state.scrobbling.lastfm.is_none());
    }

    #[test]
    fn scrobble_sign_in_opens_and_dismisses_as_a_dialog() {
        let mut state = State::default();
        assert!(click(&mut state, "scrobble-open:lastfm").is_empty());
        assert_eq!(state.scrobble_open, Some(crate::scrobble::Service::LastFm));
        assert!(click(&mut state, "scrobble-dismiss").is_empty());
        assert_eq!(state.scrobble_open, None);
        click(&mut state, "scrobble-open:listenbrainz");
        assert_eq!(
            state.scrobble_open,
            Some(crate::scrobble::Service::ListenBrainz)
        );
    }

    #[test]
    fn the_microphone_listens_while_its_page_is_open_and_what_it_names_is_remembered() {
        use crate::recognize::Recognized;
        let mut state = State::default();
        assert_eq!(click(&mut state, "recognize"), vec![Command::Recognize]);
        assert!(state.page == Page::Recognize && state.hearing.is_some());
        assert!(
            click(&mut state, "recognize").is_empty(),
            "already listening"
        );
        state.apply(Event::Hearing {
            level: 0.4,
            seconds: 3.0,
        });
        assert_eq!(state.hearing, Some((0.4, 3.0)));
        let song = Recognized {
            title: "Persiana americana".into(),
            artist: "Soda Stereo".into(),
            album: None,
            cover: None,
            at: 1,
        };
        state.apply(Event::Recognized(Ok(Some(song.clone()))));
        assert!(state.hearing.is_none() && state.collection.recognized == [song.clone()]);
        assert!(
            matches!(click(&mut state, "recognized-search").as_slice(), [Command::Search(query)] if query == "Persiana americana Soda Stereo")
        );
        // Listening again and leaving, the microphone is let go; a late answer is not taken.
        click(&mut state, "recognize");
        click(&mut state, "recognize-again");
        assert_eq!(click(&mut state, "home"), vec![Command::StopRecognizing]);
        state.apply(Event::Recognized(Ok(Some(Recognized {
            title: "Late".into(),
            ..song.clone()
        }))));
        assert_eq!(state.collection.recognized.len(), 1);
    }

    #[test]
    fn a_guests_choices_go_to_the_host_and_its_pause_is_its_own() {
        use crate::room::{Order, Phase, RoomView};
        let mut state = State::default();
        assert!(
            click(&mut state, "room-join").is_empty() && state.room_error.is_some(),
            "no code, no room"
        );
        state.update(&UiAction::InputChanged {
            id: "room-code".into(),
            value: "k7qx m2pa 9dte".into(),
        });
        assert!(
            matches!(click(&mut state, "room-join").as_slice(), [Command::RoomJoin { code, .. }] if code == "K7QX-M2PA-9DTE"),
            "shaped as it was typed"
        );
        state.apply(Event::Room(Some(RoomView {
            code: "K7QX-M2PA-9DTE".into(),
            phase: Phase::Live,
            ..RoomView::default()
        })));
        let ask = |action: &str, track: Option<Track>| {
            Command::RoomOrder(Order::Ask {
                action: action.into(),
                pos: 0,
                track,
            })
        };
        assert_eq!(
            state.update(&UiAction::Clicked { id: "next".into() }),
            Vec::<Command>::new(),
            "the room keeps its place"
        );
        assert_eq!(
            state.update(&UiAction::Clicked {
                id: "play-pause".into()
            }),
            vec![Command::PlayPause],
            "pausing is its own"
        );
        state.page = Page::Album(Album {
            id: "lp".into(),
            title: "LP".into(),
            artist: "A".into(),
            artist_id: None,
            year: String::new(),
            artwork_url: None,
            tracks: vec![track("a")],
        });
        assert_eq!(
            state.update(&UiAction::Clicked {
                id: "page-track:0".into()
            }),
            vec![ask("add", Some(track("a")))],
            "a song chosen is suggested"
        );
        state.room.as_mut().unwrap().open = true;
        assert_eq!(
            state.update(&UiAction::Clicked {
                id: "page-track:0".into()
            }),
            vec![ask("play", Some(track("a")))],
            "or played, where the host lets it"
        );
        assert_eq!(
            state.update(&UiAction::Clicked { id: "next".into() }),
            vec![ask("next", None)]
        );
        // A reaction from the row goes to the room; what is not one of them goes nowhere.
        assert_eq!(
            click(&mut state, "room-react:🔥"),
            vec![Command::RoomOrder(Order::React("🔥".into()))]
        );
        assert!(click(&mut state, "room-react:spam").is_empty());
        click(&mut state, "room-invite");
        assert!(
            state.room_invite && state.dialog_open(),
            "the invitation stands as a dialog does"
        );
        assert_eq!(
            click(&mut state, "room-leave"),
            vec![Command::RoomOrder(Order::Leave)]
        );
        assert!(!state.room_invite, "leaving shuts the invitation");
        assert!(state.room.is_none());
        state.apply(Event::Room(Some(RoomView {
            phase: Phase::Live,
            ..RoomView::default()
        })));
        assert!(
            state.room.is_none(),
            "left, a late word does not bring it back"
        );
    }

    #[test]
    fn replays_story_plays_a_moment_of_each_step_and_gives_back_what_played() {
        let mut state = State::default();
        let now = chrono::Utc::now().timestamp();
        state.collection.plays = vec![crate::replay::Play {
            track: track("a"),
            at: now - 60,
            seconds: 200,
        }];
        state.show(PlayerView {
            current: Some(track("before")),
            upcoming: vec![track("after")],
            playing: true,
            position: 42.0,
            duration: 200.0,
            ..PlayerView::default()
        });
        let opened = state.update(&UiAction::Clicked {
            id: "replay-story".into(),
        });
        assert!(
            opened.iter().any(
                |command| matches!(command, Command::Preview { track, .. } if track.id == "a")
            ),
            "{opened:?}"
        );
        // Held, the song is too; let go, it goes on.
        assert_eq!(click(&mut state, "story-pause"), vec![Command::PlayPause]);
        assert!(state
            .replay_story
            .is_some_and(|story| story.paused.is_some()));
        click(&mut state, "story-pause");
        // Press-and-hold pauses idempotently and release resumes cleanly.
        assert_eq!(click(&mut state, "story-hold"), vec![Command::PlayPause]);
        assert!(click(&mut state, "story-hold").is_empty());
        assert!(state
            .replay_story
            .is_some_and(|story| story.paused.is_some()));
        assert!(click(&mut state, "story-release").is_empty());
        assert!(state
            .replay_story
            .is_some_and(|story| story.paused.is_none()));
        // A song chosen from a list holds the step while it is heard, its sound let alone.
        assert!(
            matches!(click(&mut state, "story-song:0").as_slice(), [Command::Preview { track, .. }] if track.id == "a")
        );
        assert!(state
            .replay_story
            .is_some_and(|story| story.paused.is_some()));
        let closed = click(&mut state, "story-close");
        assert_eq!(
            closed,
            vec![Command::Return {
                tracks: vec![track("before"), track("after")],
                position: 42.0,
                playing: true
            }]
        );
        assert!(state.replay_story.is_none());
    }

    #[test]
    fn replay_opens_on_its_stretch_and_plays_what_was_heard_most() {
        let mut state = State::default();
        let now = chrono::Utc::now().timestamp();
        state.collection.plays = vec![
            crate::replay::Play {
                track: track("a"),
                at: now - 60,
                seconds: 200,
            },
            crate::replay::Play {
                track: track("b"),
                at: now - 30,
                seconds: 100,
            },
            crate::replay::Play {
                track: track("a"),
                at: now - 10,
                seconds: 200,
            },
        ];
        let covers = state.update(&UiAction::Clicked {
            id: "replay".into(),
        });
        assert_eq!(state.page, Page::Replay);
        // Its covers are fetched as it opens, as any page's are.
        assert!(
            covers
                .iter()
                .any(|command| matches!(command, Command::FetchArtwork(_))),
            "{covers:?}"
        );
        assert_eq!(state.replay().top_songs[0].track.id, "a");
        assert_eq!(
            click(&mut state, "replay-song:0"),
            vec![Command::PlayList {
                tracks: vec![track("a"), track("b")],
                index: 0
            }]
        );
        click(&mut state, "replay-period:all");
        assert_eq!(state.replay_period, crate::replay::Period::All);
        // The artists' faces are dealt a turn at a time.
        state.motion = true;
        click(&mut state, "replay-deck");
        assert!(state.is_sliding(Instant::now()));
        assert_eq!(
            state.replay_deck(Instant::now() + Duration::from_secs(1)),
            1.0
        );
    }

    #[test]
    fn the_create_menu_makes_numbered_lists_and_folders_and_not_a_blend() {
        let mut state = State::default();
        click(&mut state, "create-menu");
        assert!(state.create_menu_open);
        click(&mut state, "create-menu-close");
        assert!(!state.create_menu_open);
        click(&mut state, "create-menu");
        click(&mut state, "create:playlist");
        assert!(!state.create_menu_open, "a create click closes the menu");
        click(&mut state, "create:playlist");
        click(&mut state, "create:mixed");
        let names: Vec<&str> = state
            .collection
            .playlists
            .iter()
            .map(|list| list.name.as_str())
            .collect();
        let (mixed_1, playlist_1, playlist_2) = (
            t!("desktop-lib-mixed-name", number = 1).into_owned(),
            t!("desktop-lib-playlist-name", number = 1).into_owned(),
            t!("desktop-lib-playlist-name", number = 2).into_owned(),
        );
        assert_eq!(
            names,
            [mixed_1.as_str(), playlist_2.as_str(), playlist_1.as_str()]
        );
        assert!(state.collection.playlists[0].mixed && !state.collection.playlists[1].mixed);
        assert!(state
            .collection
            .playlists
            .iter()
            .all(|list| list.on_profile && list.tracks.is_empty()));
        assert_eq!(state.page, Page::Playlist(state.collection.playlists[0].id));
        click(&mut state, "create:folder");
        click(&mut state, "create:folder");
        let folders: Vec<&str> = state
            .collection
            .folders
            .iter()
            .map(|folder| folder.name.as_str())
            .collect();
        let folder = t!("desktop-lib-folder-new").into_owned();
        assert_eq!(folders, [folder.as_str(), &format!("{folder} (2)")]);
        click(&mut state, "create:blend");
        assert_eq!(state.collection.playlists.len(), 3, "a blend is not made");
    }

    #[test]
    fn mobile_playlist_creation_suggests_an_unused_name_and_keeps_the_selected_song() {
        let mut state = State::default();
        state.mobile = true;
        let name = |number| t!("desktop-lib-playlist-name", number = number).into_owned();
        click(&mut state, "create:playlist");
        assert_eq!(
            state.creating.as_ref().map(|draft| draft.name.as_str()),
            Some(name(1).as_str())
        );
        assert_eq!(state.focus.as_deref(), Some("playlist-name"));
        assert!(state.collection.playlists.is_empty());
        click(&mut state, "playlist-create");

        state.page = Page::Song(track("first"));
        click(&mut state, "do:add-new:page-track:0");
        assert_eq!(
            state.creating.as_ref().map(|draft| draft.name.as_str()),
            Some(name(2).as_str())
        );
        click(&mut state, "playlist-create");
        assert_eq!(state.collection.playlists[0].tracks, vec![track("first")]);
    }

    #[test]
    fn a_mixed_list_plays_with_a_crossfade_and_the_setting_comes_back_after() {
        let mut state = State::default();
        click(&mut state, "create:mixed");
        let mixed = state.collection.playlists[0].id;
        state.collection.add(mixed, track("a"));
        assert_eq!(
            click(&mut state, "page-track:0"),
            vec![
                Command::Crossfade(6.0),
                Command::PlayList {
                    tracks: vec![track("a")],
                    index: 0
                }
            ]
        );
        click(&mut state, "create:playlist");
        let list = state.collection.playlists[0].id;
        state.collection.add(list, track("b"));
        assert_eq!(
            click(&mut state, "page-track:0"),
            vec![
                Command::Crossfade(0.0),
                Command::PlayList {
                    tracks: vec![track("b")],
                    index: 0
                }
            ]
        );
    }

    #[test]
    fn select_mode_queues_the_picked_rows_in_page_order_and_ends() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        for song in ["a", "b", "c"] {
            state.collection.add(id, track(song));
        }
        state.page = Page::Playlist(id);
        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:2");
        click(&mut state, "select-toggle:page-track:0");
        assert_eq!(state.selecting.as_ref().map(Vec::len), Some(2));
        assert_eq!(
            click(&mut state, "select-queue"),
            vec![Command::Enqueue(track("a")), Command::Enqueue(track("c"))]
        );
        assert_eq!(state.selecting, None);
    }

    #[test]
    fn ctrl_and_shift_clicks_pick_rows_and_select_all_toggles_on_a_phone() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        for song in ["a", "b", "c", "d"] {
            state.collection.add(id, track(song));
        }
        state.page = Page::Playlist(id);

        click(&mut state, "select:page-track:0");
        click(&mut state, "select-more:page-track:2");
        assert_eq!(
            state.selecting,
            Some(vec!["page-track:0".into(), "page-track:2".into()])
        );
        assert_eq!(state.selected_row.as_deref(), Some("page-track:2"));
        click(&mut state, "select-more:page-track:2");
        click(&mut state, "select-more:page-track:0");
        assert_eq!(state.selecting, None, "an emptied selection ends");

        click(&mut state, "select:page-track:1");
        click(&mut state, "select-range:page-track:3");
        assert_eq!(state.selection_count(), 3);
        assert_eq!(
            state.selected_row.as_deref(),
            Some("page-track:1"),
            "the anchor stays"
        );
        click(&mut state, "select-range:page-track:0");
        assert_eq!(
            state.selecting,
            Some(vec!["page-track:0".into(), "page-track:1".into()])
        );

        state.mobile = true;
        click(&mut state, "select-all");
        assert_eq!(state.selection_count(), 4);
        click(&mut state, "deselect");
        assert_eq!(
            state.selection_count(),
            4,
            "a phone's select mode survives a click elsewhere"
        );
        click(&mut state, "select-all");
        assert_eq!(state.selection_count(), 0, "all picked again, none picked");

        state.mobile = false;
        click(&mut state, "select-all");
        assert_eq!(state.selection_count(), 4, "the desktop always picks all");
        click(&mut state, "deselect");
        assert_eq!(state.selecting, None);

        click(&mut state, "select-more:page-track:0");
        click(&mut state, "select-more:page-track:1");
        click(&mut state, "more:page-track:3");
        assert_eq!(
            state.selecting, None,
            "a menu beside an unpicked row ends the picks"
        );
    }

    #[test]
    fn a_menu_on_a_picked_row_acts_for_every_picked_row() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        for song in ["a", "b", "c", "d"] {
            state.collection.add(id, track(song));
        }
        state.page = Page::Playlist(id);
        click(&mut state, "do:like:page-track:2");

        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:0");
        click(&mut state, "select-toggle:page-track:2");
        assert_eq!(
            click(&mut state, "do:queue:page-track:2"),
            vec![Command::Enqueue(track("a")), Command::Enqueue(track("c"))]
        );
        assert_eq!(state.selecting, None);

        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:1");
        click(&mut state, "select-toggle:page-track:2");
        click(&mut state, "do:like:page-track:1");
        assert!(
            state.is_liked("b") && state.is_liked("c"),
            "a liked row stays liked"
        );

        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:0");
        click(&mut state, "select-toggle:page-track:3");
        click(&mut state, "do:remove:page-track:3");
        let left: Vec<&str> = state
            .collection
            .playlist(id)
            .unwrap()
            .tracks
            .iter()
            .map(|track| track.id.as_str())
            .collect();
        assert_eq!(left, ["b", "c"]);
    }

    #[test]
    fn picked_rows_move_to_the_top_or_the_bottom_keeping_their_order() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        for song in ["a", "b", "c", "d", "e"] {
            state.collection.add(id, track(song));
        }
        state.page = Page::Playlist(id);
        let order = |state: &State| -> Vec<String> {
            state
                .collection
                .playlist(id)
                .unwrap()
                .tracks
                .iter()
                .map(|track| track.id.clone())
                .collect()
        };

        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:1");
        click(&mut state, "select-toggle:page-track:3");
        click(&mut state, "select-top");
        assert_eq!(order(&state), ["b", "d", "a", "c", "e"]);
        assert_eq!(state.selecting, None);

        // Picked rows d and c, in the list's order d then c.
        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:1");
        click(&mut state, "select-toggle:page-track:3");
        click(&mut state, "select-bottom");
        assert_eq!(order(&state), ["b", "a", "e", "d", "c"]);
        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:0");
        click(&mut state, "select-toggle:page-track:1");
        click(&mut state, "select-bottom");
        assert_eq!(order(&state), ["e", "d", "c", "b", "a"]);

        click(&mut state, "page-sort:title");
        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:0");
        assert!(!state.can_reorder_selection());
        click(&mut state, "select-top");
        assert_eq!(
            order(&state),
            ["e", "d", "c", "b", "a"],
            "a sorted page keeps its order"
        );
    }

    #[test]
    fn the_add_to_playlist_picker_adds_the_picked_rows_and_closes_everything() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let source = state.collection.playlists[0].id;
        click(&mut state, "create:playlist");
        let target = state.collection.playlists[0].id;
        for song in ["a", "b"] {
            state.collection.add(source, track(song));
        }
        state.page = Page::Playlist(source);

        click(&mut state, "select-mode");
        click(&mut state, "select-add");
        assert!(!state.picking_playlist, "nothing picked, no picker");
        click(&mut state, "select-toggle:page-track:1");
        click(&mut state, "select-add");
        assert!(state.picking_playlist);
        click(&mut state, &format!("select-add:{target}"));
        assert_eq!(
            state.collection.playlist(target).unwrap().tracks,
            vec![track("b")]
        );
        assert!(!state.picking_playlist && state.selecting.is_none());

        click(&mut state, "select-mode");
        click(&mut state, "select-toggle:page-track:0");
        click(&mut state, "select-add");
        assert_eq!(click(&mut state, "picker-close"), Vec::new());
        assert!(!state.picking_playlist);
        click(&mut state, "select-add");
        click(&mut state, "picker-new");
        let made = state.collection.playlists[0].clone();
        assert_eq!(
            (made.tracks.clone(), state.page.clone()),
            (vec![track("a")], Page::Playlist(made.id))
        );
        assert!(!state.picking_playlist && state.selecting.is_none());
    }

    #[test]
    fn a_playlists_menu_queues_adds_moves_pins_and_shares_it() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let a = state.collection.playlists[0].id;
        click(&mut state, "create:playlist");
        let b = state.collection.playlists[0].id;
        state.collection.add(a, track("a"));
        state.collection.add(a, track("b"));
        state.collection.add(b, track("b"));
        assert_eq!(
            click(&mut state, &format!("pl-queue:{a}")),
            vec![Command::Enqueue(track("a")), Command::Enqueue(track("b"))]
        );
        click(&mut state, &format!("pl-add-to:{a}:{b}"));
        assert_eq!(
            state.collection.playlist(b).unwrap().tracks,
            vec![track("b"), track("a")],
            "a song is added once"
        );
        assert_eq!(
            click(&mut state, &format!("pl-download:{b}")),
            vec![Command::Save(track("b")), Command::Save(track("a"))]
        );

        click(&mut state, &format!("pl-profile:{a}"));
        assert!(!state.collection.playlist(a).unwrap().on_profile);
        click(&mut state, &format!("pl-private:{a}"));
        assert!(state.collection.playlist(a).unwrap().private);
        click(&mut state, &format!("pl-profile:{a}"));
        assert!(
            !state.collection.playlist(a).unwrap().on_profile,
            "a private list stays off the profile"
        );
        click(&mut state, &format!("pl-collab:{a}"));
        assert!(state.collection.playlist(a).unwrap().collaborative && state.copy.is_some());
        click(&mut state, &format!("pl-exclude:{a}"));
        assert!(state.collection.playlist(a).unwrap().excluded_from_taste);

        click(&mut state, &format!("pl-pin:{a}"));
        assert_eq!(state.collection.pinned, [format!("playlist:{a}")]);
        click(&mut state, &format!("pl-share:{b}"));
        assert_eq!(state.list_copied, Some(b));

        click(&mut state, &format!("pl-move-new:{a}"));
        let folder = state.collection.folders[0].id;
        assert_eq!(state.collection.folders[0].playlists, [a]);
        click(&mut state, &format!("folder-open:{folder}"));
        assert_eq!(state.open_folders, [folder]);
        assert_eq!(
            state.library_folders()[0]
                .1
                .iter()
                .map(|list| list.id)
                .collect::<Vec<_>>(),
            [a]
        );
        assert_eq!(
            state
                .root_playlists()
                .iter()
                .map(|list| list.id)
                .collect::<Vec<_>>(),
            [b]
        );
        click(&mut state, &format!("pl-move:{a}:root"));
        assert!(state.collection.folders[0].playlists.is_empty());
        click(&mut state, &format!("pl-move:{b}:{folder}"));
        click(&mut state, &format!("pl-move:{a}:{folder}"));
        assert_eq!(
            state.collection.folders[0].playlists,
            [b, a],
            "a playlist is in one folder only"
        );

        click(&mut state, &format!("folder-rename:{folder}"));
        state.update(&UiAction::InputChanged {
            id: "folder-name".into(),
            value: "Viajes".into(),
        });
        click(&mut state, "folder-rename-save");
        assert_eq!(state.collection.folders[0].name, "Viajes");
        click(&mut state, &format!("folder-delete:{folder}"));
        assert!(state.collection.folders.is_empty() && state.open_folders.is_empty());
        assert_eq!(
            state.root_playlists().len(),
            2,
            "its playlists go back to the root"
        );
    }

    #[test]
    fn a_playlist_is_edited_with_its_name_and_description_checked_and_deleted_after_a_yes() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        click(&mut state, &format!("pl-pin:{id}"));
        click(&mut state, &format!("pl-edit:{id}"));
        state.update(&UiAction::InputChanged {
            id: "pl-edit-name".into(),
            value: "  ".into(),
        });
        assert!(click(&mut state, "pl-edit-save").is_empty());
        assert!(state.playlist_edit.is_some() && state.playlist_edit_error);
        state.update(&UiAction::InputChanged {
            id: "pl-edit-name".into(),
            value: "Viaje".into(),
        });
        state.update(&UiAction::InputChanged {
            id: "pl-edit-description".into(),
            value: "uno\ndos".into(),
        });
        click(&mut state, "pl-edit-save");
        assert!(
            state.playlist_edit.is_some()
                && state.playlist_description_error
                && !state.playlist_edit_error
        );
        state.update(&UiAction::InputChanged {
            id: "pl-edit-description".into(),
            value: "para el viaje".into(),
        });
        click(&mut state, "pl-edit-save");
        let list = state.collection.playlist(id).unwrap();
        assert_eq!(
            (list.name.as_str(), list.description.as_str()),
            ("Viaje", "para el viaje")
        );
        assert!(state.playlist_edit.is_none() && !state.playlist_description_error);

        click(&mut state, &format!("pl-delete:{id}"));
        click(&mut state, "pl-delete-cancel");
        assert!(state.confirm_delete.is_none() && state.collection.playlist(id).is_some());
        click(&mut state, &format!("pl-delete:{id}"));
        assert_eq!(state.confirm_delete, Some(id));
        click(&mut state, "pl-delete-confirm");
        assert!(state.collection.playlist(id).is_none() && state.collection.pinned.is_empty());
        assert!(state.page != Page::Playlist(id));
    }

    #[test]
    fn a_playlist_excluded_from_the_taste_leaves_its_songs_out_of_it() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        state.collection.add(id, track("x"));
        assert!(state.taste().tracks.contains(&"x".to_owned()));
        click(&mut state, &format!("pl-exclude:{id}"));
        assert!(!state.taste().tracks.contains(&"x".to_owned()));
    }

    #[test]
    fn a_playlist_excluded_from_the_taste_leaves_its_artists_out_of_it() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        state.collection.add(
            id,
            Track {
                artist: "Solo".into(),
                ..track("x")
            },
        );
        assert!(state.taste().artists.contains(&discover::plain("Solo")));
        click(&mut state, &format!("pl-exclude:{id}"));
        assert!(!state.taste().artists.contains(&discover::plain("Solo")));
    }

    #[test]
    fn collections_saved_before_the_new_fields_still_load() {
        let old = r#"{"kept":[],"recent":[],"playlists":[{"id":3,"name":"L","collaborative":false,"tracks":[]}],"pinned":[]}"#;
        let loaded: Collection = serde_json::from_str(old).unwrap();
        let list = &loaded.playlists[0];
        assert!(
            list.on_profile
                && !list.private
                && !list.mixed
                && list.description.is_empty()
                && loaded.folders.is_empty()
        );
    }

    fn click(state: &mut State, id: &str) -> Vec<Command> {
        state.update(&UiAction::Clicked { id: id.into() })
    }

    #[test]
    fn a_playlist_keeps_each_tracks_date_added_and_finds_songs_to_add() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        state.collection.add(id, track("a"));
        state.collection.add(id, track("b"));
        let list = state.collection.playlist(id).unwrap();
        assert_eq!(
            list.added.len(),
            list.tracks.len(),
            "every track has its date beside it"
        );
        assert!(list.added.iter().all(|&at| at > 0));
        // Removing a track takes its date with it.
        state.update(&UiAction::Clicked {
            id: "do:remove:page-track:0".into(),
        });
        let list = state.collection.playlist(id).unwrap();
        assert_eq!((list.tracks.len(), list.added.len()), (1, 1));
        assert_eq!(list.tracks[0].id, "b");
        // Ordered by the date added, the earliest first.
        state.collection.playlists[0].tracks = vec![track("x"), track("y"), track("z")];
        state.collection.playlists[0].added = vec![30, 10, 20];
        click(&mut state, "page-sort:added");
        let order: Vec<usize> = state.page_rows().iter().map(|(place, _)| *place).collect();
        assert_eq!(order, vec![1, 2, 0]);
        // A list whose dates are not known keeps them unknown rather than shifting them.
        state.collection.playlists[0].added = vec![30];
        state.collection.add(id, track("w"));
        let added = state.collection.playlist(id).unwrap().added.clone();
        assert_eq!(added.len(), 4);
        assert_eq!(added[..3], [30, 0, 0]);
        assert!(added[3] > 0, "the track added now is dated");
        assert!(state.collection.playlist(id).unwrap().added_at(1).is_none());
        // The find section opens from the list, and what it finds is added to the list.
        click(&mut state, &format!("pl-find:{id}"));
        assert_eq!(state.playlist_find, Some(id));
        state.update(&UiAction::InputChanged {
            id: "pl-find-query".into(),
            value: "luna".into(),
        });
        let commands = state.update(&UiAction::Submitted {
            id: "pl-find-query".into(),
            value: "luna".into(),
        });
        assert_eq!(commands, vec![Command::Search("luna".into())]);
        assert_eq!(
            state.page,
            Page::Playlist(id),
            "a search from the list does not leave it"
        );
        state.apply(Event::SearchResults {
            query: "luna".into(),
            found: found(&["p", "q"]),
        });
        assert!(
            state.found.tracks.is_empty() && state.submitted.is_none(),
            "the find's answers stay out of the search page"
        );
        click(&mut state, &format!("pl-find-add:{id}:1"));
        let list = state.collection.playlist(id).unwrap();
        assert_eq!(list.tracks.last().map(|track| track.id.as_str()), Some("q"));
        assert_eq!(list.tracks.len(), list.added.len());
        click(&mut state, "pl-find-close");
        assert_eq!(state.playlist_find, None);
        assert!(state.playlist_find_found.is_empty());
    }

    #[test]
    fn the_phone_sheet_adds_a_liked_song_to_the_playlist_once() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        state.collection.liked = vec![track("liked-1"), track("liked-2")];
        click(&mut state, &format!("pl-find:{id}"));
        assert_eq!(state.playlist_find_tab, 0);
        click(&mut state, "pl-find-tab:1");
        assert_eq!(state.playlist_find_tab, 1);
        click(&mut state, "pl-find-add-track:1:0");
        let ids: Vec<&str> = state
            .collection
            .playlist(id)
            .unwrap()
            .tracks
            .iter()
            .map(|track| track.id.as_str())
            .collect();
        assert_eq!(ids, ["liked-1"]);
        click(&mut state, "pl-find-add-track:1:0");
        assert_eq!(
            state.collection.playlist(id).unwrap().tracks.len(),
            1,
            "a song already held is not added again"
        );
        click(&mut state, &format!("pl-find:{id}"));
        assert_eq!(
            state.playlist_find_tab, 0,
            "the sheet opens on its first tab"
        );
    }

    #[test]
    fn the_find_section_searches_as_typed_into_its_own_answers() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let id = state.collection.playlists[0].id;
        click(&mut state, &format!("pl-find:{id}"));
        // The search page has its own answers, which the find must not overwrite.
        state.submitted = Some("main".into());
        state.found = found(&["m"]);

        let start = Instant::now();
        state.type_playlist_find("lu", start);
        assert!(
            state.find_tick(start).is_empty(),
            "the pause is not over yet"
        );
        assert_eq!(
            state.find_tick(start + SEARCH_DELAY),
            vec![Command::Search("lu".into())]
        );
        state.apply(Event::SearchResults {
            query: "lu".into(),
            found: found(&["p", "q"]),
        });
        assert_eq!(state.playlist_find_found.len(), 2);
        assert_eq!(
            state.found.tracks.len(),
            1,
            "the search page keeps its answers"
        );
        assert_eq!(state.submitted.as_deref(), Some("main"));

        // Answers to a query that is no longer the one asked for are dropped.
        state.type_playlist_find("luna", start);
        state.find_tick(start + SEARCH_DELAY);
        state.apply(Event::SearchResults {
            query: "lu".into(),
            found: found(&["stale"]),
        });
        assert_eq!(state.playlist_find_found.len(), 2);
        state.apply(Event::SearchResults {
            query: "luna".into(),
            found: found(&["x"]),
        });
        assert_eq!(state.playlist_find_found.len(), 1);

        // Clearing the query clears the answers.
        state.type_playlist_find("", start);
        assert!(state.playlist_find_found.is_empty() && state.playlist_find_due.is_none());
        assert_eq!(state.found.tracks.len(), 1);
    }

    #[test]
    fn new_settings_are_clicked_and_a_new_track_is_announced_only_when_asked() {
        let mut state = State::default();
        assert_eq!(
            click(&mut state, "setting:loudness:loud"),
            vec![Command::Loudness(3.0)]
        );
        assert_eq!(state.settings.loudness, Loudness::Loud);
        assert_eq!(
            click(&mut state, "setting:loudness:quiet"),
            vec![Command::Loudness(-5.0)]
        );
        assert_eq!(
            click(&mut state, "setting:autostart:minimized"),
            vec![Command::Autostart(Autostart::Minimized)]
        );
        assert_eq!(state.settings.autostart, Autostart::Minimized);
        assert!(click(&mut state, "setting:autostart:nope").is_empty());
        assert!(
            click(&mut state, "setting:close-minimizes").is_empty()
                && state.settings.close_minimizes
        );
        assert!(
            click(&mut state, "setting:track-notifications").is_empty()
                && state.settings.track_notifications
        );

        let mut quiet = State::default();
        quiet.show(playing("a"));
        assert!(
            !quiet
                .show(playing("b"))
                .iter()
                .any(|command| matches!(command, Command::NotifyTrack { .. })),
            "off, nothing is said"
        );
        let mut loud = State {
            settings: Settings {
                track_notifications: true,
                clips: false,
                ..Settings::default()
            },
            ..State::default()
        };
        loud.show(playing("a"));
        assert!(loud.show(playing("b")).contains(&Command::NotifyTrack {
            title: "b".into(),
            artist: "artist".into()
        }));
        assert!(
            !loud
                .show(playing("b"))
                .iter()
                .any(|command| matches!(command, Command::NotifyTrack { .. })),
            "the same song is not new again"
        );
    }

    #[test]
    fn typing_searches_live_and_a_result_chosen_is_remembered_as_spotify_does() {
        let mut state = State::default();
        let now = Instant::now();
        state.type_query("cer", now);
        assert!(state
            .search_tick(now + Duration::from_millis(100))
            .is_empty());
        assert_eq!(
            state.search_tick(now + Duration::from_millis(200)),
            vec![Command::Search("cer".into())]
        );
        assert!(
            state.collection.searches.is_empty(),
            "typing alone is not history"
        );
        state.apply(Event::SearchResults {
            query: "cer".into(),
            found: found(&["a", "b"]),
        });
        // Its songs play as a list's from the chosen one, and that one is remembered.
        assert_eq!(
            click(&mut state, "page-track:1"),
            vec![Command::PlayList {
                tracks: vec![track("a"), track("b")],
                index: 1
            }]
        );
        assert_eq!(
            state.collection.searches,
            vec![Searched::Track { track: track("b") }]
        );
        // A remembered song plays again from the recent searches, and goes first once more.
        state.collection.searches.insert(0, "otra".into());
        assert_eq!(
            click(&mut state, "recent-search:1"),
            vec![Command::PlayList {
                tracks: vec![track("b")],
                index: 0
            }]
        );
        assert_eq!(
            state.collection.searches[0],
            Searched::Track { track: track("b") }
        );
        // Emptied, the field goes back to where a search starts.
        state.type_query("", now);
        assert!(state.at_home() && state.search_due.is_none());
    }

    #[test]
    fn searches_remembered_before_results_were_still_read() {
        let old: Collection =
            serde_json::from_str(r#"{"kept":[],"recent":[],"searches":["Cerati"]}"#).unwrap();
        assert_eq!(old.searches, vec!["Cerati"]);
        let mut collection = old.clone();
        collection.searched(Searched::Entry(Entry::Artist(ArtistRef {
            id: "x".into(),
            name: "Soda".into(),
            subscribers: None,
            artwork_url: None,
        })));
        collection.searched(Searched::Track { track: track("t") });
        let text = serde_json::to_string(&collection).unwrap();
        let again: Collection = serde_json::from_str(&text).unwrap();
        assert_eq!(again, collection);
        // A build from before reads what it knows and does not lose the collection over them.
        assert!(
            !text.contains("\"searches\""),
            "the old key is left to the old builds"
        );
    }

    /// The covers among what was asked for.
    fn covers(commands: Vec<Command>) -> Vec<Command> {
        commands
            .into_iter()
            .filter(|command| matches!(command, Command::FetchArtwork(_)))
            .collect()
    }

    /// A state that looks for no clips, for the tests that count what a new track asks for.
    fn without_clips() -> State {
        State {
            settings: Settings {
                clips: false,
                ..Settings::default()
            },
            ..State::default()
        }
    }

    fn playing(id: &str) -> PlayerView {
        PlayerView {
            current: Some(track(id)),
            playing: true,
            duration: 200.0,
            ..PlayerView::default()
        }
    }

    #[test]
    fn a_search_asks_once_and_ignores_the_answer_to_an_older_query() {
        let mut state = State {
            query: "  first ".into(),
            ..State::default()
        };
        assert_eq!(state.search(), vec![Command::Search("first".into())]);
        assert!(state.searching);
        state.query = "second".into();
        state.search();
        state.apply(Event::SearchResults {
            query: "first".into(),
            found: found(&["old"]),
        });
        assert!(
            state.found.tracks.is_empty() && state.searching,
            "the stale answer changes nothing"
        );
        let commands = state.apply(Event::SearchResults {
            query: "second".into(),
            found: found(&["a", "a"]),
        });
        assert!(!state.searching);
        assert_eq!(
            commands,
            vec![Command::FetchArtwork("https://img/a".into())],
            "one request per cover"
        );
        state.query = "   ".into();
        assert!(state.search().is_empty());
    }

    #[test]
    fn clicks_become_player_commands() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: found(&["a", "b"]),
        });
        assert_eq!(
            click(&mut state, "track:1"),
            vec![Command::PlayList {
                tracks: vec![track("b")],
                index: 0
            }]
        );
        assert!(click(&mut state, "track:9").is_empty());
        assert!(
            state.current().is_none(),
            "the player says what plays, not the click"
        );
        for (id, command) in [
            ("upcoming:3", Command::Jump(3)),
            ("play-pause", Command::PlayPause),
            ("next", Command::Next),
            ("previous", Command::Previous),
            ("shuffle", Command::Shuffle),
            ("repeat", Command::Repeat),
        ] {
            assert_eq!(click(&mut state, id), vec![command]);
        }
        let volume = UiAction::SliderChanged {
            id: "volume".into(),
            fraction: 0.3,
            committed: false,
        };
        assert_eq!(state.update(&volume), vec![Command::Volume(0.3)]);
        assert_eq!(click(&mut state, "mute"), vec![Command::Volume(0.0)]);
        assert_eq!(click(&mut state, "mute"), vec![Command::Volume(0.8)]);
    }

    #[test]
    fn a_tiles_play_button_plays_what_it_shows_without_leaving_the_page() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        let mut results = found(&["a"]);
        results.albums = vec![AlbumRef {
            id: "lp".into(),
            title: "lp".into(),
            artist: Some("artist".into()),
            year: String::new(),
            artwork_url: None,
        }];
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: results,
        });
        let page = state.page.clone();
        assert_eq!(
            click(&mut state, "tile-play:album:0"),
            vec![Command::Open(Target::Album("lp".into()))]
        );
        assert_eq!(state.page, page, "the page stays");
        let played = state.apply(Event::Opened {
            target: Target::Album("lp".into()),
            result: Ok(Content::Album(album("lp", None))),
        });
        assert_eq!(
            played,
            vec![Command::PlayList {
                tracks: vec![track("t1"), track("t2")],
                index: 0
            }]
        );
        assert_eq!(state.page, page, "what arrived plays where the user is");
        assert!(
            state
                .apply(Event::Opened {
                    target: Target::Album("lp".into()),
                    result: Ok(Content::Album(album("lp", None)))
                })
                .is_empty(),
            "once"
        );
        assert!(click(&mut state, "tile-play:album:9").is_empty());
    }

    #[test]
    fn pages_open_load_and_lead_back_the_way_they_came() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        let mut results = found(&["a"]);
        results.albums = vec![AlbumRef {
            id: "lp".into(),
            title: "lp".into(),
            artist: Some("artist".into()),
            year: String::new(),
            artwork_url: None,
        }];
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: results,
        });

        assert_eq!(
            click(&mut state, "album:0"),
            vec![Command::Open(Target::Album("lp".into()))]
        );
        assert_eq!(state.page, Page::Loading(Target::Album("lp".into())));
        state.apply(Event::Opened {
            target: Target::Album("other".into()),
            result: Ok(Content::Album(album("other", None))),
        });
        assert_eq!(
            state.page,
            Page::Loading(Target::Album("lp".into())),
            "the answer for another page is dropped"
        );
        let covers = state.apply(Event::Opened {
            target: Target::Album("lp".into()),
            result: Ok(Content::Album(album("lp", Some("who")))),
        });
        assert_eq!(covers, vec![Command::FetchArtwork("https://img/lp".into())]);
        assert_eq!(
            click(&mut state, "page-track:1"),
            vec![Command::PlayList {
                tracks: vec![track("t1"), track("t2")],
                index: 1
            }]
        );
        assert_eq!(
            click(&mut state, "page-play"),
            vec![Command::PlayList {
                tracks: vec![track("t1"), track("t2")],
                index: 0
            }]
        );
        assert!(click(&mut state, "page-track:7").is_empty());

        assert_eq!(
            click(&mut state, "page-artist"),
            vec![Command::Open(Target::Artist("who".into()))]
        );
        state.apply(Event::Opened {
            target: Target::Artist("who".into()),
            result: Ok(Content::Artist(artist("who"))),
        });
        assert_eq!(
            click(&mut state, "page-single:0"),
            vec![Command::Open(Target::Album("single".into()))]
        );
        state.apply(Event::Opened {
            target: Target::Album("single".into()),
            result: Err("sin red".into()),
        });
        assert_eq!(
            state.page,
            Page::Failed(Target::Album("single".into()), "sin red".into())
        );
        assert_eq!(
            click(&mut state, "retry"),
            vec![Command::Open(Target::Album("single".into()))]
        );

        click(&mut state, "back");
        assert_eq!(
            state.page,
            Page::Artist(artist("who")),
            "a page that never loaded is not one to return to"
        );
        click(&mut state, "back");
        assert!(matches!(state.page, Page::Album(_)));
        click(&mut state, "back");
        assert!(state.page == Page::Search && !state.can_go_back());
    }

    #[test]
    fn the_playing_track_leads_to_its_album_and_its_artist() {
        let mut state = State::default();
        assert!(
            click(&mut state, "now-artist").is_empty(),
            "nothing plays yet"
        );
        let mut playing_track = track("a");
        playing_track.album_id = Some("lp".into());
        state.show(PlayerView {
            current: Some(playing_track),
            ..PlayerView::default()
        });
        assert_eq!(
            click(&mut state, "now-album"),
            vec![Command::Open(Target::Album("lp".into()))]
        );
        assert_eq!(
            click(&mut state, "now-artist"),
            vec![Command::Open(Target::ArtistNamed("artist".into()))],
            "found by name without a link"
        );
        state.query = "x".into();
        state.search();
        assert!(
            state.page == Page::Search && !state.can_go_back(),
            "a search starts over"
        );
    }

    #[test]
    fn a_row_menu_queues_the_track_or_leads_to_its_album_and_artist() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        let mut results = found(&["a", "b"]);
        results.tracks[1].album_id = Some("lp".into());
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: results.clone(),
        });
        let b = results.tracks[1].clone();

        click(&mut state, "more:track:1");
        assert_eq!(state.menu.as_deref(), Some("track:1"));
        click(&mut state, "more:track:0");
        assert_eq!(state.menu.as_deref(), Some("track:0"), "one menu at a time");
        click(&mut state, "more:track:0");
        assert!(state.menu.is_none(), "the dots close their own menu");

        click(&mut state, "more:track:1");
        assert_eq!(
            click(&mut state, "do:queue:track:1"),
            vec![Command::Enqueue(b.clone())]
        );
        assert!(state.menu.is_none(), "an action closes the menu");
        assert_eq!(
            click(&mut state, "do:next:track:1"),
            vec![Command::PlayNext(b)]
        );
        assert!(
            click(&mut state, "do:album:track:0").is_empty(),
            "that track names no album"
        );
        assert_eq!(
            click(&mut state, "do:album:track:1"),
            vec![Command::Open(Target::Album("lp".into()))]
        );
        click(&mut state, "back");
        assert_eq!(
            click(&mut state, "do:artist:track:0"),
            vec![Command::Open(Target::ArtistNamed("artist".into()))]
        );
        assert!(click(&mut state, "do:queue:track:9").is_empty());
    }

    #[test]
    fn saved_tracks_have_a_page_that_plays_them_and_a_menu_that_drops_them() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: found(&["a", "b"]),
        });
        assert_eq!(
            click(&mut state, "do:save:track:1"),
            vec![Command::Save(track("b"))]
        );
        state.apply(Event::Library {
            saved: Vec::new(),
            saving: HashSet::from(["b".to_owned()]),
            bytes: 0,
        });
        assert!(state.saving.contains("b") && !state.is_saved("b"));
        state.apply(Event::SaveFailed {
            title: "b".into(),
            message: "sin red".into(),
        });
        assert_eq!(state.save_error.as_deref(), Some("b: sin red"));

        state.apply(Event::Library {
            saved: vec![track("b"), track("a")],
            saving: HashSet::new(),
            bytes: 9,
        });
        assert!(state.is_saved("b"));
        assert!(
            click(&mut state, "downloads").is_empty(),
            "both covers were asked for with the search"
        );
        assert_eq!(state.page, Page::Downloads);
        click(&mut state, "downloads");
        assert_eq!(
            click(&mut state, "page-track:1"),
            vec![Command::PlayList {
                tracks: vec![track("b"), track("a")],
                index: 1
            }]
        );
        assert_eq!(
            click(&mut state, "do:unsave:page-track:0"),
            vec![Command::Unsave("b".into())]
        );
        click(&mut state, "back");
        assert!(
            state.page == Page::Search && !state.can_go_back(),
            "opening the page twice is one step back"
        );
    }

    #[test]
    fn dragging_a_handle_resizes_its_panel_within_limits_and_escape_puts_it_back() {
        let mut state = State::default();
        let at = |x: f32| Point::new(x, 100.0);
        let started = |id: &str, x| UiAction::DragStarted {
            id: id.into(),
            position: at(x),
        };
        let moved = |id: &str, x| UiAction::DragMoved {
            id: id.into(),
            position: at(x),
            over: None,
        };
        let dropped = |id: &str, x| UiAction::Dropped {
            id: id.into(),
            position: at(x),
            target: None,
        };

        state.update(&started("resize:left", 290.0));
        state.update(&moved("resize:left", 340.0));
        assert_eq!(state.left_width, 330.0, "50 to the right is 50 wider");
        state.update(&moved("resize:left", 2000.0));
        assert_eq!(state.left_width, Side::Left.limits().max);
        state.update(&dropped("resize:left", 2000.0));
        state.update(&moved("resize:left", 0.0));
        assert_eq!(
            state.left_width,
            Side::Left.limits().max,
            "nothing is held any more"
        );

        state.update(&started("resize:right", 900.0));
        state.update(&moved("resize:right", 860.0));
        assert_eq!(
            state.right_width, 360.0,
            "the right panel grows towards the left"
        );
        state.update(&UiAction::DragCancelled {
            id: "resize:right".into(),
        });
        assert_eq!(state.right_width, 320.0);

        state.update(&started("some-row", 10.0));
        state.update(&moved("some-row", 500.0));
        assert_eq!(
            (state.left_width, state.right_width),
            (Side::Left.limits().max, 320.0),
            "other drags resize nothing"
        );
        assert_eq!(Side::Left.width(f32::NAN), 280.0);
    }

    #[test]
    fn the_right_panel_has_two_faces_and_each_button_closes_its_own() {
        let mut state = State::default();
        assert!(
            state.panel_open && !state.queue_open,
            "what plays shows at first"
        );
        click(&mut state, "queue");
        assert!(state.panel_open && state.queue_open);
        click(&mut state, "toggle-panel");
        assert!(
            !state.panel_open && !state.queue_open,
            "shut from its own header"
        );
        click(&mut state, "toggle-panel-open");
        assert!(
            state.panel_open && !state.queue_open,
            "opened from the bar above, on what plays"
        );
        click(&mut state, "queue");
        assert!(state.panel_open && state.queue_open);
        click(&mut state, "queue");
        assert!(!state.panel_open && !state.queue_open);

        click(&mut state, "toggle-library");
        assert!(!state.library_open);
        assert_eq!(
            state.library_slide.value(Instant::now()),
            0.0,
            "without motion it is shut at once"
        );
        click(&mut state, "toggle-library-open");
        assert!(state.library_open && !state.is_sliding(Instant::now()));
        state.motion = true;
        click(&mut state, "toggle-library");
        assert!(state.is_sliding(Instant::now()), "with motion it travels");
        state.restore_sides(false, true);
        assert!(!state.library_open && state.panel_open && !state.is_sliding(Instant::now()));
    }

    #[test]
    fn library_expands_to_wide_and_folds_back_on_navigation() {
        let mut state = State::default();
        click(&mut state, "toggle-library");
        assert!(!state.library_open);
        click(&mut state, "library-expand");
        assert!(
            state.library_wide && state.library_open,
            "expanding opens a shut library"
        );
        click(&mut state, "library-expand");
        assert!(!state.library_wide && state.library_open, "expand toggles");
        click(&mut state, "library-expand");
        click(&mut state, "toggle-library-open");
        assert!(
            !state.library_wide && !state.library_open,
            "closing the library folds it back"
        );
        click(&mut state, "toggle-library-open");
        click(&mut state, "library-expand");
        click(&mut state, "news");
        assert_eq!(state.page, Page::News);
        assert!(
            !state.library_wide && state.library_open,
            "navigating folds it back"
        );
    }

    #[test]
    fn an_account_from_another_device_takes_the_place_of_what_is_here_in_each_part_chosen() {
        let list = |id: u64, name: &str, tracks: Vec<Track>| Playlist {
            id,
            name: name.into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks,
        };
        let mut there = State::default();
        there.profile.name = "Nihuel".into();
        there.collection.playlists = vec![
            list(1, "Viaje", vec![track("a")]),
            list(2, "Noche", vec![track("b")]),
        ];
        there.collection.liked = vec![track("a"), track("c")];
        there.settings.autoplay = false;
        let bundle = there.bundle(Parts::default());
        assert!(
            bundle.heard.is_empty(),
            "what was played stays unless asked for"
        );

        let mut here = State::default();
        here.collection.playlists = vec![
            list(1, "Mía", vec![track("z")]),
            list(9, "Viaje", vec![track("a")]),
        ];
        here.collection.liked = vec![track("z")];
        here.collection.heard = vec![track("h")];
        let commands = here.take_in(bundle.clone(), Parts::default());
        let names: Vec<&str> = here
            .collection
            .playlists
            .iter()
            .map(|playlist| playlist.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Viaje", "Noche"],
            "what came, in its order, and nothing of what was here"
        );
        assert_eq!(
            here.collection
                .liked
                .iter()
                .map(|track| track.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert_eq!(
            here.collection.heard,
            vec![track("h")],
            "what was not chosen stays"
        );
        assert_eq!(here.profile.name, "Nihuel");
        assert!(
            !here.settings.autoplay && commands.contains(&Command::Autoplay(false)),
            "the settings take their place and reach the player"
        );

        let mut only = State::default();
        only.collection.playlists = vec![list(1, "Mía", Vec::new())];
        only.take_in(
            bundle,
            Parts {
                liked: true,
                ..Parts {
                    profile: false,
                    playlists: false,
                    liked: false,
                    library: false,
                    history: false,
                    settings: false,
                    equalizer: false,
                }
            },
        );
        assert_eq!(only.collection.liked.len(), 2);
        assert!(
            only.profile.name.is_empty() && only.collection.playlists.len() == 1,
            "only what was chosen"
        );
    }

    #[test]
    fn a_code_is_shown_in_capitals_and_fours_as_it_is_typed() {
        assert_eq!(shaped_code("r2m0", 12), "R2M0");
        assert_eq!(shaped_code("r2m03", 12), "R2M0-3");
        assert_eq!(shaped_code("R2M0-3S8X-NJ2C", 12), "R2M0-3S8X-NJ2C");
        assert_eq!(
            shaped_code("r2 m0 3s8x nj2c extra", 12),
            "R2M0-3S8X-NJ2C",
            "no more than a code holds"
        );
        assert_eq!(
            shaped_code("R2M0-", 12),
            "R2M0",
            "a dash deleted is not put back alone"
        );
        assert_eq!(
            shaped_code("192.168.1.20:48213/abc", 12),
            "192.168.1.20:48213/abc",
            "an address an earlier version showed"
        );
    }

    #[test]
    fn the_handoff_dialog_serves_what_is_chosen_and_reads_what_is_typed() {
        let mut state = State::default();
        assert!(
            matches!(click(&mut state, "account-handoff").as_slice(), [Command::Serve(bundle)] if bundle.profile.is_some())
        );
        assert!(
            matches!(click(&mut state, "handoff-part:profile").as_slice(), [Command::Serve(bundle)] if bundle.profile.is_none()),
            "another part, another bundle"
        );
        assert_eq!(
            click(&mut state, "handoff-tab:receive"),
            vec![Command::StopServing]
        );
        state.update(&UiAction::InputChanged {
            id: "handoff-address".into(),
            value: "10.0.0.2:4000/abc1".into(),
        });
        assert_eq!(
            click(&mut state, "handoff-fetch"),
            vec![Command::Fetch("http://10.0.0.2:4000/abc1".into())]
        );
        state.apply(Event::Fetched(Ok(Bundle {
            version: 1,
            liked: vec![track("a")],
            ..Bundle::default()
        })));
        let handoff = state.handoff.as_ref().unwrap();
        assert!(
            handoff.parts.liked && !handoff.parts.playlists && !handoff.fetching,
            "what came is chosen"
        );
        click(&mut state, "handoff-take");
        assert!(state.handoff.is_none() && state.collection.liked.len() == 1);
        assert_eq!(
            click(&mut state, "handoff-close"),
            vec![Command::StopServing]
        );
    }

    #[test]
    fn a_phone_receiving_opens_its_inbox_and_a_computer_pulls() {
        let mut phone = State {
            mobile: true,
            ..State::default()
        };
        click(&mut phone, "account-handoff");
        assert_eq!(
            click(&mut phone, "handoff-tab:receive"),
            vec![Command::Inbox]
        );
        assert!(phone
            .handoff
            .as_ref()
            .is_some_and(|handoff| handoff.inbox && handoff.receiving));
        let mut computer = State::default();
        click(&mut computer, "account-handoff");
        assert_eq!(
            click(&mut computer, "handoff-tab:receive"),
            vec![Command::StopServing]
        );
        assert!(computer
            .handoff
            .as_ref()
            .is_some_and(|handoff| !handoff.inbox));
    }

    #[test]
    fn a_phone_scanning_a_computer_closes_its_inbox_to_fetch_from_it() {
        let mut phone = State {
            mobile: true,
            ..State::default()
        };
        click(&mut phone, "account-handoff");
        click(&mut phone, "handoff-tab:receive");
        assert_eq!(
            phone.receive_from("surco://receive?from=http%3A%2F%2F10.0.0.2%3A4000%2Fabc1"),
            vec![
                Command::StopServing,
                Command::Fetch("http://10.0.0.2:4000/abc1".into())
            ]
        );
        assert!(phone
            .handoff
            .as_ref()
            .is_some_and(|handoff| handoff.receiving && !handoff.inbox && handoff.fetching));
    }

    #[test]
    fn a_code_typed_sends_the_account_to_the_inbox_it_names() {
        let mut state = State::default();
        click(&mut state, "account-handoff");
        click(&mut state, "handoff-tab:send");
        state.update(&UiAction::InputChanged {
            id: "handoff-push-code".into(),
            value: "10.0.0.2:4000/abc1".into(),
        });
        let sent = click(&mut state, "handoff-push");
        assert!(
            matches!(sent.as_slice(), [Command::Push { to, .. }] if to == "http://10.0.0.2:4000/abc1"),
            "{sent:?}"
        );
        assert!(
            click(&mut state, "handoff-push").is_empty(),
            "one push at a time"
        );
        state.apply(Event::Pushed(Ok(())));
        let handoff = state.handoff.as_ref().unwrap();
        assert!(handoff.pushed == Some(Ok(())) && !handoff.pushing);
        state.update(&UiAction::InputChanged {
            id: "handoff-push-code".into(),
            value: "nonsense".into(),
        });
        assert!(click(&mut state, "handoff-push").is_empty());
        assert!(
            matches!(state.handoff.as_ref().unwrap().pushed, Some(Err(_))),
            "a code that is not one says so"
        );
    }

    #[test]
    fn the_type_the_code_view_toggles_and_a_scanners_link_opens_it() {
        let mut state = State {
            mobile: true,
            ..State::default()
        };
        click(&mut state, "account-handoff");
        click(&mut state, "handoff-tab:receive");
        assert!(click(&mut state, "handoff-type").is_empty());
        assert!(state.handoff.as_ref().is_some_and(|handoff| handoff.typing));
        click(&mut state, "handoff-type-back");
        assert!(state
            .handoff
            .as_ref()
            .is_some_and(|handoff| !handoff.typing));
        assert!(state
            .apply(Event::Link("surco://handoff/type".into()))
            .is_empty());
        assert!(state.handoff.as_ref().is_some_and(|handoff| handoff.typing));
    }

    #[test]
    fn a_picked_picture_is_cropped_to_the_square_chosen_inside_it() {
        let mut state = State::default();
        let image = RasterImage::new(
            format!("{:064x}", 1),
            RasterImageFormat::Png,
            1,
            "AA==".into(),
            "Foto",
        )
        .unwrap();
        state.apply(Event::Picked {
            of: PictureFor::Profile,
            bytes: Arc::new(vec![1, 2, 3]),
            width: 400,
            height: 200,
            image,
        });
        let crop = state.cropping.as_ref().unwrap();
        assert_eq!(
            crop.square(),
            (100, 0, 200),
            "the middle square of the short edge to start"
        );
        state.update(&UiAction::AreaSliderChanged {
            id: "crop-area".into(),
            x: 1.0,
            y: 0.0,
            committed: false,
        });
        assert_eq!(
            state.cropping.as_ref().unwrap().square(),
            (200, 0, 200),
            "pressed past the edge, it stays inside"
        );
        state.update(&UiAction::SliderChanged {
            id: "crop-zoom".into(),
            fraction: 1.0,
            committed: true,
        });
        assert_eq!(
            state.cropping.as_ref().unwrap().square(),
            (275, 75, 50),
            "a quarter of the short edge, about where its centre was"
        );
        assert!(state.dialog_open());
        let kept = state.update(&UiAction::Clicked {
            id: "crop-done".into(),
        });
        assert!(
            matches!(
                kept.as_slice(),
                [Command::KeepPicture {
                    of: PictureFor::Profile,
                    x: 275,
                    y: 75,
                    side: 50,
                    ..
                }]
            ),
            "{kept:?}"
        );
        assert!(state.cropping.is_none());
    }

    #[test]
    fn the_lyrics_follow_what_is_heard_through_a_slow_route() {
        let mut state = State::default();
        let lines = vec![
            Line {
                at_ms: 0,
                text: "uno".into(),
                words: Vec::new(),
            },
            Line {
                at_ms: 9_000,
                text: "dos".into(),
                words: Vec::new(),
            },
        ];
        state.lyrics = Some(("song".into(), Lyrics::Lines(lines)));
        state.player.current = Some(Track {
            id: "song".into(),
            title: "Canción".into(),
            artist: "Banda".into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: 200_000,
            explicit: false,
        });
        state.player.position = 10.0;
        assert_eq!(state.active_line(), Some(1));
        state.output_latency = 2.0;
        assert_eq!(
            state.active_line(),
            Some(0),
            "an Apple TV over AirPlay plays it two seconds later"
        );
    }

    #[test]
    fn a_code_read_by_the_camera_opens_the_handoff_on_what_it_names() {
        let mut state = State::default();
        let commands =
            state.receive_from("surco://receive?from=http%3A%2F%2F10.0.0.2%3A4000%2Fabc1");
        assert_eq!(
            commands,
            vec![Command::Fetch("http://10.0.0.2:4000/abc1".into())]
        );
        assert!(state
            .handoff
            .as_ref()
            .is_some_and(|handoff| handoff.receiving && handoff.fetching));
    }

    #[test]
    fn a_link_the_system_opens_the_app_with_is_read_only_when_it_is_a_handoff() {
        let mut state = State::default();
        let commands = state.apply(Event::Link(
            "surco://receive?from=http%3A%2F%2F10.0.0.2%3A4000%2Fabc1".into(),
        ));
        assert_eq!(
            commands,
            vec![Command::Fetch("http://10.0.0.2:4000/abc1".into())]
        );
        assert!(
            state
                .apply(Event::Link(
                    "surco://receive?from=http%3A%2F%2F10.0.0.2%3A4000%2Fabc1".into()
                ))
                .is_empty(),
            "the same link twice is fetched once"
        );
        let mut other = State::default();
        assert!(other
            .apply(Event::Link("https://example.com".into()))
            .is_empty());
        assert!(other.handoff.is_none());
    }

    #[test]
    fn a_list_is_downloaded_whole_and_let_go_once_all_of_it_is() {
        let mut state = State::default();
        let list = Playlist {
            id: 1,
            name: "L".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks: vec![track("a"), track("b")],
        };
        state.collection.playlists.push(list);
        state.page = Page::Playlist(1);
        state.saved = vec![track("a")];
        assert_eq!(state.page_downloaded(), Some(false));
        assert_eq!(
            click(&mut state, "page-download"),
            vec![Command::Save(track("b"))],
            "only what is not kept yet"
        );
        state.saved.push(track("b"));
        assert_eq!(state.page_downloaded(), Some(true));
        assert_eq!(
            click(&mut state, "page-download"),
            vec![Command::Unsave("a".into()), Command::Unsave("b".into())]
        );
        state.page = Page::Settings;
        assert_eq!(
            state.page_downloaded(),
            None,
            "only a list can be kept whole"
        );
    }

    #[test]
    fn the_shut_panels_strip_keeps_the_video_where_the_window_has_room_for_it() {
        let mut state = State {
            panel_open: false,
            ..State::default()
        };
        assert!(
            !state.peeks() && !state.wants_footage(),
            "a narrow window has no strip"
        );
        state.wide = true;
        state.settings.clips = true;
        assert!(state.peeks() && state.wants_footage());
        state.settings.clips = false;
        assert!(!state.wants_footage(), "nor when videos are off");
    }

    #[test]
    fn a_list_of_four_albums_or_more_wears_them_two_by_two_and_asks_for_them_with_the_library() {
        let mut state = State::default();
        let tracks: Vec<Track> = ["a", "a", "b", "c", "d", "e"]
            .into_iter()
            .map(track)
            .collect();
        let mut list = Playlist {
            id: 3,
            name: "L".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks,
        };
        let grid = list.grid().map(|grid| grid.map(String::as_str));
        assert_eq!(
            grid,
            Some([
                "https://img/a",
                "https://img/b",
                "https://img/c",
                "https://img/d"
            ]),
            "one cover an album, the first four"
        );
        state.collection.playlists.push(list.clone());
        assert_eq!(state.collection_covers().len(), 4);
        list.tracks.truncate(4);
        assert!(
            list.grid().is_none(),
            "three albums are its first song's cover"
        );
        list.picture = Some("surco:picture:1".into());
        assert!(list.grid().is_none(), "a picture chosen is its own");
    }

    #[test]
    fn a_picture_chosen_is_the_lists_cover_and_the_accounts_face_until_taken_off() {
        let mut state = State::default();
        state.collection.playlists.push(Playlist {
            id: 3,
            name: "L".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks: vec![track("a")],
        });
        state.page = Page::Playlist(3);
        assert_eq!(
            click(&mut state, "playlist-picture"),
            vec![Command::PickPicture(PictureFor::Playlist(3))]
        );
        let asked = state.apply(Event::Picture {
            of: PictureFor::Playlist(3),
            name: "surco:picture:1".into(),
        });
        assert_eq!(
            asked,
            vec![Command::FetchArtwork("surco:picture:1".into())],
            "it is fetched as a cover"
        );
        assert_eq!(
            state
                .collection
                .playlist(3)
                .and_then(Playlist::cover)
                .map(String::as_str),
            Some("surco:picture:1")
        );
        click(&mut state, "playlist-picture-remove");
        assert_eq!(
            state.collection.playlist(3).and_then(Playlist::cover),
            track("a").artwork_url.as_ref(),
            "back to its first song's"
        );
        state.apply(Event::Picture {
            of: PictureFor::Profile,
            name: "surco:picture:2".into(),
        });
        assert_eq!(state.profile.picture.as_deref(), Some("surco:picture:2"));
        click(&mut state, "profile-picture-remove");
        assert!(state.profile.picture.is_none());
    }

    #[test]
    fn the_cover_sheet_takes_a_photo_of_the_playlist_it_is_open_for() {
        let mut state = State::default();
        state.collection.playlists.push(Playlist {
            id: 3,
            name: "L".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks: vec![track("a")],
        });
        state.page = Page::Playlist(3);
        click(&mut state, "pl-cover-menu");
        click(&mut state, "cover-view-change");
        assert!(state.dialog_open(), "the card stands over the viewer");
        assert_eq!(
            click(&mut state, "cover-menu-camera"),
            vec![Command::TakePicture(PictureFor::Playlist(3))]
        );
        assert!(state.cover_menu.is_none(), "taken once it is used");
        assert!(
            state.cover_view.is_some(),
            "the viewer stays open under the crop, to show the new picture"
        );
    }

    #[test]
    fn the_cover_viewer_opens_the_card_for_its_list_and_closes_both() {
        let mut state = State::default();
        state.collection.playlists.push(Playlist {
            id: 3,
            name: "L".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks: vec![track("a")],
        });
        state.page = Page::Playlist(3);
        click(&mut state, "pl-cover-menu");
        assert_eq!(state.cover_view, Some(PictureFor::Playlist(3)));
        assert!(state.cover_menu.is_none());
        click(&mut state, "cover-view-change");
        assert_eq!(state.cover_menu, Some(PictureFor::Playlist(3)));
        click(&mut state, "cover-view-close");
        assert!(state.cover_view.is_none());
        assert!(state.cover_menu.is_none());
        assert!(!state.dialog_open());
    }

    #[test]
    fn the_cover_sheet_changes_the_profile_picture_too() {
        let mut state = State::default();
        click(&mut state, "profile-cover-menu");
        click(&mut state, "cover-view-change");
        assert_eq!(
            click(&mut state, "cover-menu-library"),
            vec![Command::PickPicture(PictureFor::Profile)]
        );
        state.apply(Event::Picture {
            of: PictureFor::Profile,
            name: "surco:picture:4".into(),
        });
        assert!(state.profile.picture.is_some());
        click(&mut state, "profile-cover-menu");
        click(&mut state, "cover-view-change");
        click(&mut state, "cover-menu-remove");
        assert!(state.profile.picture.is_none(), "removed from the sheet");
        assert!(state.cover_menu.is_none());
    }

    #[test]
    fn the_profile_opens_from_the_account_and_its_name_is_saved_trimmed() {
        let mut state = State::default();
        click(&mut state, "account-profile");
        assert_eq!(state.page, Page::Profile);
        click(&mut state, "profile-edit");
        state.update(&UiAction::InputChanged {
            id: "profile-name".into(),
            value: format!("  Nihuel{}  ", "x".repeat(60)),
        });
        click(&mut state, "profile-save");
        assert!(state.profile_draft.is_none());
        assert!(
            state.profile.name.starts_with("Nihuel")
                && state.profile.name.chars().count() == PROFILE_NAME_MOST
        );
        click(&mut state, "profile-edit");
        state.update(&UiAction::InputChanged {
            id: "profile-name".into(),
            value: "  ".into(),
        });
        click(&mut state, "profile-save");
        assert!(
            state.profile_draft.is_some() && state.profile.name.starts_with("Nihuel"),
            "a blank name is not saved"
        );
        click(&mut state, "profile-cancel");
        assert!(
            state.profile_draft.is_none() && state.profile.name.starts_with("Nihuel"),
            "cancelling keeps the name"
        );
    }

    fn show_section(state: &mut State, key: &str) -> Vec<Command> {
        let action = state
            .show_section_action(key)
            .expect("show all is available");
        click(state, &action)
    }

    #[test]
    fn show_section_is_local_and_preserves_history_and_card_identity() {
        let mut state = State::default();
        let album = |id: &str| AlbumRef {
            id: id.into(),
            title: id.into(),
            artist: None,
            year: String::new(),
            artwork_url: None,
        };
        let artist = |id: &str| ArtistRef {
            id: id.into(),
            name: id.into(),
            subscribers: None,
            artwork_url: None,
        };
        state.apply(Event::Discovered(Picks::MoreOf(
            artist("seed"),
            vec![album("first"), album("second")],
        )));
        let collection = state.collection.clone();
        assert!(state.show_section_action("more:stale").is_none());
        assert!(state.at_home() && !state.can_go_back() && !state.can_go_forward());
        assert!(show_section(&mut state, "more:seed").is_empty());
        assert!(!state.at_home() && state.can_go_back() && !state.can_go_forward());
        let section = state.page.clone();
        assert!(click(&mut state, "back").is_empty());
        assert!(state.at_home() && state.can_go_forward());
        state.apply(Event::Discovered(Picks::MoreOf(
            artist("new-seed"),
            vec![album("new-first")],
        )));
        assert!(click(&mut state, "forward").is_empty());
        assert_eq!(state.page, section);
        assert!(click(&mut state, "section-card:missing").is_empty());
        assert_eq!(state.page, section);
        assert_eq!(
            click(&mut state, "tile-play:section-card:second"),
            vec![Command::Open(Target::Album("second".into()))]
        );
        assert_eq!(state.page, section);
        assert_eq!(state.collection, collection);
        assert_eq!(
            click(&mut state, "section-card:first"),
            vec![Command::Open(Target::Album("first".into()))]
        );
        assert!(click(&mut state, "back").is_empty());
        assert_eq!(state.page, section);
        click(&mut state, "back");
        assert_eq!(
            click(&mut state, "catalog-artist:seed"),
            vec![Command::Open(Target::Artist("seed".into()))]
        );
        assert!(!state.can_go_forward());
    }

    #[test]
    fn show_section_rejects_reordered_results_for_the_same_seed() {
        let mut state = State::default();
        let seed = ArtistRef {
            id: "seed:with|delimiters".into(),
            name: "Seed".into(),
            subscribers: None,
            artwork_url: None,
        };
        let album = |id: &str| AlbumRef {
            id: id.into(),
            title: id.into(),
            artist: None,
            year: String::new(),
            artwork_url: None,
        };
        let initial = vec![album("one"), album("two")];
        state.apply(Event::Discovered(Picks::MoreOf(
            seed.clone(),
            initial.clone(),
        )));
        let key = format!("more:{}", seed.id);
        let rendered = |state: &State| state.show_section_action(&key).unwrap();
        let stale = rendered(&state);
        let replacement = initial.into_iter().rev().collect::<Vec<_>>();
        state.apply(Event::Discovered(Picks::MoreOf(seed, replacement.clone())));
        let collection = state.collection.clone();
        assert!(click(&mut state, &stale).is_empty());
        assert!(state.at_home() && !state.can_go_back() && !state.can_go_forward());
        assert_eq!(state.collection, collection);
        let fresh = rendered(&state);
        assert!(click(&mut state, &fresh).is_empty());
        assert!(
            matches!(&state.page, Page::Section(section) if section.items == SectionItems::Albums(replacement))
        );
    }

    #[test]
    fn show_section_radio_play_pauses_on_the_last_track_without_changing_mixes() {
        let mut state = State::default();
        let radio = vec![track("seed"), track("last")];
        state.apply(Event::Discovered(Picks::Tracks {
            mix: Vec::new(),
            because: vec![
                (radio[0].clone(), vec![radio[1].clone()]),
                (track("other"), vec![track("extra")]),
            ],
        }));
        assert!(show_section(&mut state, "radios").is_empty());
        let play = "tile-play:section-card:artist-seed";
        let start = vec![Command::PlayList {
            tracks: radio.clone(),
            index: 0,
        }];
        assert_eq!(click(&mut state, play), start);
        state.show(PlayerView {
            current: Some(radio[1].clone()),
            playing: true,
            ..PlayerView::default()
        });
        assert_eq!(click(&mut state, play), vec![Command::PlayPause]);
        assert!(
            matches!(&state.page, Page::Section(section) if section.kind == SectionKind::Radios)
        );
        click(&mut state, "back");
        assert_eq!(click(&mut state, "tile-play:made:0"), start);
        assert!(show_section(&mut state, "mixes").is_empty());
        assert_eq!(click(&mut state, play), start);
    }

    #[test]
    fn show_section_keeps_discography_filter_and_original_release_order() {
        let mut state = State::default();
        let mut catalog = artist("catalog");
        catalog.singles = (0..6)
            .map(|i| AlbumRef {
                id: format!("single-{i}"),
                title: format!("Single {i}"),
                artist: None,
                year: "2020".into(),
                artwork_url: None,
            })
            .collect();
        state.page = Page::Artist(catalog.clone());
        click(&mut state, "discography-filter:singles");
        show_section(&mut state, "discography:catalog");
        let Page::Section(section) = &state.page else {
            panic!("expected discography destination")
        };
        assert_eq!(section.kind, SectionKind::Discography(catalog.name.clone()));
        assert_eq!(section.items, SectionItems::Albums(catalog.singles.clone()));
        assert_eq!(
            click(&mut state, "section-card:single-5"),
            vec![Command::Open(Target::Album("single-5".into()))]
        );
        click(&mut state, "back");
        click(&mut state, "back");
        assert_eq!(state.page, Page::Artist(catalog));
        assert_eq!(state.discography_filter("catalog"), Discography::Singles);
        assert_eq!(
            click(&mut state, "page-single:0"),
            vec![Command::Open(Target::Album("single-0".into()))]
        );
    }

    #[test]
    fn show_section_search_preview_does_not_change_the_filter() {
        let mut state = State {
            query: "query".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "query".into(),
            found: found(&["a", "b", "c", "d", "e"]),
        });
        assert!(show_section(&mut state, "search-songs").is_empty());
        let Page::Section(section) = &state.page else {
            panic!("expected song destination")
        };
        assert_eq!(section.kind, SectionKind::SearchSongs);
        assert_eq!(state.search_filter, SearchFilter::All);
        state.apply(Event::SearchResults {
            query: "query".into(),
            found: found(&["a", "updated"]),
        });
        let row = "section-track:e";
        let song = track("e");
        assert_eq!(state.track_at(row), Some(&song));
        assert!(click(&mut state, "more:section-track:e").is_empty());
        assert_eq!(state.menu.as_deref(), Some(row));
        assert_eq!(
            click(&mut state, "do:queue:section-track:e"),
            vec![Command::Enqueue(song.clone())]
        );
        assert!(state.menu.is_none());
        assert!(click(&mut state, "do:like:section-track:e").is_empty());
        assert!(state.is_liked("e"));
        assert_eq!(
            click(&mut state, "do:artist:section-track:e"),
            vec![Command::Open(artist_of(&song))]
        );
        click(&mut state, "back");
        assert_eq!(
            click(&mut state, row),
            vec![Command::PlayList {
                tracks: vec![song.clone()],
                index: 0
            }]
        );
        assert_eq!(
            state.collection.searches.first(),
            Some(&Searched::Track {
                track: song.clone()
            })
        );
        state.show(PlayerView {
            current: Some(song.clone()),
            playing: true,
            ..PlayerView::default()
        });
        assert_eq!(click(&mut state, row), vec![Command::PlayPause]);
        assert_eq!(
            state.collection.searches.first(),
            Some(&Searched::Track { track: song })
        );
        click(&mut state, "back");
        assert!(state.track_at(row).is_none());
        assert_eq!(state.page, Page::Search);
        click(&mut state, "search-filter:tracks");
        assert!(state.show_section_action("search-songs").is_none());
        assert_eq!(state.page, Page::Search);
        assert_eq!(state.search_filter, SearchFilter::Tracks);
        let updated = track("updated");
        assert_eq!(
            click(&mut state, "track:1"),
            vec![Command::PlayList {
                tracks: vec![updated.clone()],
                index: 0
            }]
        );
        assert_eq!(
            click(&mut state, "do:queue:track:1"),
            vec![Command::Enqueue(updated.clone())]
        );
        assert!(click(&mut state, "do:like:track:1").is_empty());
        assert!(state.is_liked("updated"));
        assert_eq!(
            click(&mut state, "do:artist:track:1"),
            vec![Command::Open(artist_of(&updated))]
        );
    }

    #[test]
    fn back_keeps_the_page_left_for_forward_until_another_is_opened() {
        let mut state = State {
            page: Page::Liked,
            ..State::default()
        };
        click(&mut state, "downloads");
        assert_eq!(state.page, Page::Downloads);
        assert!(!state.can_go_forward());
        click(&mut state, "back");
        assert_eq!(state.page, Page::Liked);
        assert!(state.can_go_forward());
        click(&mut state, "forward");
        assert_eq!(state.page, Page::Downloads);
        assert!(state.can_go_back() && !state.can_go_forward());
        click(&mut state, "back");
        click(&mut state, "settings");
        assert!(
            !state.can_go_forward(),
            "a page opened forgets where forward led"
        );
    }

    #[test]
    fn home_clears_the_search() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: found(&["a"]),
        });
        click(&mut state, "downloads");
        click(&mut state, "home");
        assert!(
            state.page == Page::Search
                && state.submitted.is_none()
                && state.found.tracks.is_empty()
                && state.query.is_empty()
        );
        assert!(!state.can_go_back());
    }

    #[test]
    fn the_library_keeps_what_the_user_keeps_and_home_remembers_what_was_opened() {
        let mut state = State::default();
        assert!(
            click(&mut state, "keep").is_empty() && state.collection.kept.is_empty(),
            "nothing on this page to keep"
        );
        let open = |state: &mut State, target: Target, content: Content| {
            state.page = Page::Loading(target.clone());
            state.apply(Event::Opened {
                target,
                result: Ok(content),
            });
        };
        open(
            &mut state,
            Target::Album("lp".into()),
            Content::Album(album("lp", Some("who"))),
        );
        open(
            &mut state,
            Target::Artist("who".into()),
            Content::Artist(artist("who")),
        );
        open(
            &mut state,
            Target::Album("lp".into()),
            Content::Album(album("lp", Some("who"))),
        );
        let titles: Vec<&str> = state.collection.recent.iter().map(Entry::title).collect();
        assert_eq!(titles, ["lp", "who"], "newest first, each once");

        assert!(!state.keeps_page());
        click(&mut state, "keep");
        assert!(state.keeps_page());
        assert_eq!(state.collection.albums().count(), 1);
        state.page = Page::Search;
        assert_eq!(
            click(&mut state, "kept:0"),
            vec![Command::Open(Target::Album("lp".into()))]
        );
        assert_eq!(
            click(&mut state, "recent:1"),
            vec![Command::Open(Target::Artist("who".into()))]
        );
        assert!(click(&mut state, "kept:5").is_empty());

        let kept = serde_json::to_string(&state.collection).unwrap();
        assert_eq!(
            serde_json::from_str::<Collection>(&kept).unwrap(),
            state.collection,
            "it survives being written down"
        );
        state.page = Page::Album(album("lp", Some("who")));
        click(&mut state, "keep");
        assert!(state.collection.kept.is_empty(), "kept twice is not kept");

        click(&mut state, "filter:artists");
        assert_eq!(state.filter, Filter::Artists);
        click(&mut state, "filter:all");
        assert_eq!(state.filter, Filter::All);

        click(&mut state, "pin:liked");
        click(&mut state, "pin:playlist:2");
        click(&mut state, "pin:liked");
        assert_eq!(
            state.collection.pinned,
            ["playlist:2"],
            "pinned twice is let go"
        );
        click(&mut state, "library-sort");
        assert!(state.library_menu);
        click(&mut state, "library-sort:alphabetical");
        assert!(
            state.settings.library_sort == Sort::Alphabetical && !state.library_menu,
            "choosing shuts the menu"
        );
        click(&mut state, "library-view:grid");
        assert_eq!(state.settings.library_view, LibraryView::Grid);
        click(&mut state, "library-view:compact-grid");
        assert_eq!(state.settings.library_view, LibraryView::CompactGrid);
        click(&mut state, "library-sort:recents");
        assert_eq!(state.settings.library_sort, Sort::Recents);
        click(&mut state, "library-search");
        assert!(state.library_searching && state.focus.as_deref() == Some("library-query"));
        state.update(&UiAction::InputChanged {
            id: "library-query".into(),
            value: "lu".into(),
        });
        assert_eq!(state.library_search, "lu");
        assert!(
            click(&mut state, "queue-clear").is_empty()
                && state.confirm == Some(Confirm::ClearQueue),
            "it asks first"
        );
        assert_eq!(click(&mut state, "confirm-yes"), vec![Command::ClearQueue]);
        let dropped = |id: &str, target: Option<&str>| UiAction::Dropped {
            id: id.into(),
            position: Point::new(0.0, 0.0),
            target: target.map(str::to_owned),
        };
        assert_eq!(
            state.update(&dropped("upcoming:2", Some("upcoming:0"))),
            vec![Command::MoveQueue(2, 0)]
        );
        assert!(
            state
                .update(&dropped("upcoming:2", Some("upcoming:2")))
                .is_empty()
                && state.update(&dropped("upcoming:2", None)).is_empty()
        );
        assert_eq!(click(&mut state, "setting:mono"), vec![Command::Mono(true)]);
        assert_eq!(
            click(&mut state, "setting:normalize"),
            vec![Command::Normalize(false)]
        );
        state.show(PlayerView {
            upcoming: vec![track("a"), track("b")],
            ..PlayerView::default()
        });
        assert_eq!(
            click(&mut state, "do:unqueue:upcoming:1"),
            vec![Command::Unqueue(1)]
        );
        assert_eq!(
            (greeting(7), greeting(15), greeting(23), greeting(3)),
            (
                "Buenos días",
                "Buenas tardes",
                "Buenas noches",
                "Buenas noches"
            )
        );
    }

    #[test]
    fn a_folders_playlists_take_the_dragged_order_and_ignore_strangers() {
        let mut state = State::default();
        click(&mut state, "create:playlist");
        let a = state.collection.playlists[0].id;
        click(&mut state, "create:playlist");
        let b = state.collection.playlists[0].id;
        click(&mut state, "create:playlist");
        let c = state.collection.playlists[0].id;
        click(&mut state, &format!("pl-move-new:{a}"));
        let folder = state.collection.folders[0].id;
        click(&mut state, &format!("pl-move:{b}:{folder}"));
        click(&mut state, &format!("pl-move:{c}:{folder}"));
        assert_eq!(state.collection.folders[0].playlists, [a, b, c]);

        // Ids outside the folder are ignored; the one not given follows the given ones.
        click(&mut state, &format!("folder-order:{folder}:{c},999,{a}"));
        assert_eq!(state.collection.folders[0].playlists, [c, a, b]);
        // A repeated id counts once.
        click(&mut state, &format!("folder-order:{folder}:{b},{b}"));
        assert_eq!(state.collection.folders[0].playlists, [b, c, a]);
        // An unknown folder changes nothing.
        click(&mut state, &format!("folder-order:999:{a}"));
        assert_eq!(state.collection.folders[0].playlists, [b, c, a]);
    }

    #[test]
    fn custom_order_is_listed_last_and_a_drag_saves_the_rows_order() {
        assert_eq!(Sort::ALL.last(), Some(&Sort::Custom));
        assert_eq!(Sort::Custom.slug(), "custom");
        let mut state = State::default();
        click(&mut state, "library-order:playlist:2,liked,album:x");
        assert_eq!(state.collection.order, ["playlist:2", "liked", "album:x"]);
        assert_eq!(state.settings.library_sort, Sort::Custom);
        click(&mut state, "library-order:");
        assert_eq!(
            state.collection.order,
            ["playlist:2", "liked", "album:x"],
            "an empty order is ignored"
        );
        click(&mut state, "library-sort:recents");
        click(&mut state, "library-sort:custom");
        assert_eq!(state.settings.library_sort, Sort::Custom);
    }

    #[test]
    fn choosing_replay_from_the_account_menu_closes_it() {
        let mut state = State::default();
        click(&mut state, "account");
        state.account_open = true;
        click(&mut state, "replay");
        assert!(!state.account_open);
        assert_eq!(state.page, Page::Replay);
    }

    #[test]
    fn genres_are_asked_for_once_and_kept_under_the_artist_key() {
        let mut state = State::default();
        let now = chrono::Utc::now().timestamp();
        state.collection.plays = vec![crate::replay::Play {
            track: track("a"),
            at: now - 60,
            seconds: 200,
        }];
        let key = crate::wrapped::artist_key("artist");
        assert_eq!(
            click(&mut state, "wrapped-open")
                .iter()
                .filter(|command| matches!(command, Command::FetchGenres(_)))
                .collect::<Vec<_>>(),
            [&Command::FetchGenres(vec!["artist".into()])]
        );
        assert!(state.genres_pending.contains(&key));
        assert!(
            !click(&mut state, "replay")
                .iter()
                .any(|command| matches!(command, Command::FetchGenres(_))),
            "on its way"
        );
        state.apply(Event::Genres {
            artist: "artist".into(),
            tags: vec!["rock".into()],
            photo: None,
        });
        assert_eq!(
            state.collection.genres.get(&key),
            Some(&vec!["rock".to_string()])
        );
        assert!(!state.genres_pending.contains(&key));
        assert!(
            !click(&mut state, "wrapped-open")
                .iter()
                .any(|command| matches!(command, Command::FetchGenres(_))),
            "known now"
        );
    }

    #[test]
    fn wrapped_demo_prefetches_catalog_art_and_previews_a_report_track() {
        let mut state = State::default();
        let report = crate::wrapped::WrappedReport::demo_2026();
        let song = &report.top_tracks[2].item;
        let portrait = report.top_artists[0].item.artwork_url.as_ref().unwrap();
        let cover = song.artwork_url.as_ref().unwrap();

        let commands = state.begin_wrapped(&report);
        for url in [cover, portrait] {
            assert_eq!(
                commands
                    .iter()
                    .filter(
                        |cmd| matches!(cmd, Command::FetchArtwork(requested) if requested == url)
                    )
                    .count(),
                1
            );
        }
        assert!(matches!(
            click(&mut state, &format!("wrapped-song:{}", song.id)).as_slice(),
            [Command::Preview { track, .. }] if track == song
        ));
    }

    #[test]
    fn wrapped_plays_only_the_listeners_own_songs_and_gives_back_what_played() {
        let mut state = State::default();
        let now = chrono::Utc::now().timestamp();
        state.collection.plays = vec![crate::replay::Play {
            track: track("a"),
            at: now - 60,
            seconds: 200,
        }];
        assert!(
            click(&mut state, "wrapped-song:a").is_empty(),
            "closed: nothing sounds"
        );
        click(&mut state, "wrapped-open");
        assert!(
            matches!(click(&mut state, "wrapped-song:a").as_slice(), [Command::Preview { track, .. }] if track.id == "a")
        );
        assert!(
            click(&mut state, "wrapped-song:unknown").is_empty(),
            "only songs of the report"
        );
        assert_eq!(click(&mut state, "wrapped-mute"), vec![Command::PlayPause]);
        // Pause is idempotent when nothing is playing; toggle plays, then pauses, then resumes.
        assert!(click(&mut state, "wrapped-pause").is_empty());
        assert!(
            matches!(click(&mut state, "wrapped-toggle:a").as_slice(), [Command::Preview { track, .. }] if track.id == "a")
        );
        state.player.current = Some(track("a"));
        state.player.playing = true;
        assert_eq!(
            click(&mut state, "wrapped-toggle:a"),
            vec![Command::PlayPause]
        );
        assert_eq!(click(&mut state, "wrapped-pause"), vec![Command::PlayPause]);
        state.player.playing = false;
        assert!(click(&mut state, "wrapped-pause").is_empty());
        assert_eq!(
            click(&mut state, "wrapped-resume"),
            vec![Command::PlayPause]
        );
        click(&mut state, "wrapped-close");
        assert!(state.wrapped_songs.is_none() && state.story_moment.is_none());
        assert!(click(&mut state, "wrapped-mute").is_empty());
        assert!(click(&mut state, "wrapped-pause").is_empty());
    }

    #[test]
    fn sharing_a_track_opens_its_card_copies_its_link_and_plays_it() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: found(&["a", "b"]),
        });
        click(&mut state, "do:share:track:1");
        assert_eq!(state.sharing, Some(track("b")));
        assert_eq!(
            click(&mut state, "share-card"),
            vec![Command::PlayList {
                tracks: vec![track("b")],
                index: 0
            }]
        );
        state.show(playing("b"));
        assert_eq!(
            click(&mut state, "share-card"),
            vec![Command::PlayPause],
            "the one playing is paused"
        );
        click(&mut state, "share-copy");
        assert_eq!(
            state.copy.take().as_deref(),
            Some("https://music.youtube.com/watch?v=b")
        );
        assert!(state.copied);
        click(&mut state, "share-system");
        assert_eq!(
            state.share_out.take().as_deref(),
            Some("b · artist\nhttps://music.youtube.com/watch?v=b")
        );
        click(&mut state, "share-tab:lyrics");
        assert!(!state.share_lyrics, "no lines to share, the song stays");
        click(&mut state, "share-close");
        assert!(state.sharing.is_none());
        click(&mut state, "share-copy");
        assert!(state.copy.is_none(), "nothing to copy once closed");
    }

    #[test]
    fn a_pasted_link_opens_the_track_it_shares_and_anything_else_is_searched() {
        let link = "https://music.youtube.com/watch?v=DdI598gKkKw";
        assert_eq!(shared_song(link), Some("DdI598gKkKw"));
        assert_eq!(
            shared_song("https://www.youtube.com/watch?list=x&v=abc_-1&t=4"),
            Some("abc_-1")
        );
        assert_eq!(shared_song("  surco://cancion/abc_-1?x=1 "), Some("abc_-1"));
        assert_eq!(shared_song("https://youtu.be/abc/extra"), Some("abc"));
        for other in [
            "apocalypse",
            "https://example.com/watch?v=abc",
            "https://music.youtube.com/playlist?list=abc",
            "surco://cancion/",
            "https://music.youtube.com/watch?v=a%20b",
        ] {
            assert_eq!(shared_song(other), None, "{other}");
        }
        let mut state = State {
            query: link.to_owned(),
            ..State::default()
        };
        assert_eq!(
            state.search(),
            vec![Command::Open(Target::Song("DdI598gKkKw".into()))]
        );
        assert!(state.submitted.is_none(), "no search was started");
        state.apply(Event::Opened {
            target: Target::Song("DdI598gKkKw".into()),
            result: Ok(Content::Song(track("a"))),
        });
        assert_eq!(state.page, Page::Song(track("a")));
        assert_eq!(
            click(&mut state, "song-card"),
            vec![Command::PlayList {
                tracks: vec![track("a")],
                index: 0
            }]
        );
    }

    #[test]
    fn a_playlist_is_made_in_its_dialog_filled_from_the_menus_and_deleted_after_a_yes() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: found(&["a", "b"]),
        });

        click(&mut state, "playlist-new");
        assert_eq!(state.creating, Some(Draft::default()));
        state.update(&UiAction::InputChanged {
            id: "playlist-name".into(),
            value: "  Para correr ".into(),
        });
        click(&mut state, "playlist-kind:collaborative");
        click(&mut state, "playlist-create");
        assert!(state.creating.is_none());
        let made = state.collection.playlists[0].clone();
        assert_eq!(
            (made.name.as_str(), made.collaborative, made.tracks.len()),
            ("Para correr", true, 0)
        );
        assert_eq!(state.page, Page::Playlist(made.id), "the new list opens");

        click(&mut state, "back");
        click(&mut state, &format!("do:add-{}:track:1", made.id));
        click(&mut state, &format!("do:add-{}:track:1", made.id));
        assert_eq!(
            state.collection.playlist(made.id).unwrap().tracks,
            vec![track("b")],
            "a list holds a track once"
        );

        click(&mut state, "do:add-new:track:0");
        assert_eq!(
            state
                .creating
                .as_ref()
                .and_then(|draft| draft.first.clone()),
            Some(track("a"))
        );
        state.update(&UiAction::Submitted {
            id: "playlist-name".into(),
            value: String::new(),
        });
        let second = state.collection.playlists[0].clone();
        assert_eq!(
            (
                second.name.as_str(),
                second.collaborative,
                second.tracks.clone()
            ),
            ("Mi playlist n.º 2", false, vec![track("a")]),
            "Enter makes it, with a name of its own"
        );
        assert_eq!(
            click(&mut state, "page-play"),
            vec![Command::PlayList {
                tracks: vec![track("a")],
                index: 0
            }]
        );
        click(&mut state, "do:remove:page-track:0");
        assert!(state
            .collection
            .playlist(second.id)
            .unwrap()
            .tracks
            .is_empty());

        click(&mut state, "playlist-delete");
        assert_eq!(state.confirm, Some(Confirm::DeletePlaylist(second.id)));
        click(&mut state, "confirm-cancel");
        assert_eq!(state.collection.playlists.len(), 2, "a no deletes nothing");
        click(&mut state, "playlist-delete");
        click(&mut state, "confirm-yes");
        assert_eq!(state.collection.playlists.len(), 1);
        assert_ne!(
            state.page,
            Page::Playlist(second.id),
            "the page of a deleted list is left"
        );
        click(&mut state, "playlist-cancel");

        let written = serde_json::to_string(&state.collection).unwrap();
        assert_eq!(
            serde_json::from_str::<Collection>(&written).unwrap(),
            state.collection
        );
        let older: Collection = serde_json::from_str(r#"{"kept":[],"recent":[]}"#).unwrap();
        assert!(
            older.playlists.is_empty(),
            "a collection saved before lists existed still loads"
        );
    }

    #[test]
    fn the_row_of_what_plays_pauses_it_and_any_other_starts_its_own() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: found(&["a", "b"]),
        });
        state.show(PlayerView {
            current: Some(track("a")),
            playing: true,
            ..PlayerView::default()
        });
        assert_eq!(click(&mut state, "track:0"), vec![Command::PlayPause]);
        assert_eq!(
            click(&mut state, "track:1"),
            vec![Command::PlayList {
                tracks: vec![track("b")],
                index: 0
            }]
        );
    }

    #[test]
    fn refreshing_outputs_reports_loading_failure_and_recovery_without_losing_the_selection() {
        let mut state = State {
            output: Some("headphones".into()),
            ..State::default()
        };
        assert_eq!(
            click(&mut state, "setting:outputs-refresh"),
            vec![Command::Outputs]
        );
        assert!(state.outputs_loading);
        assert!(
            click(&mut state, "setting:outputs-refresh").is_empty(),
            "one refresh at a time"
        );
        state.apply(Event::OutputsFailed("Audio service unavailable".into()));
        assert!(!state.outputs_loading);
        assert_eq!(
            state.outputs_error.as_deref(),
            Some("Audio service unavailable")
        );
        assert_eq!(state.output.as_deref(), Some("headphones"));
        assert_eq!(
            click(&mut state, "setting:outputs-refresh"),
            vec![Command::Outputs]
        );
        assert!(state.outputs_loading && state.outputs_error.is_none());
        state.apply(Event::Outputs(vec![AudioOutputDevice {
            id: "headphones".into(),
            name: "Mis auriculares".into(),
            is_default: true,
        }]));
        assert!(!state.outputs_loading && state.outputs_error.is_none());
        assert_eq!(state.outputs[0].name, "Mis auriculares");
        assert_eq!(state.output.as_deref(), Some("headphones"));
    }

    #[test]
    fn losing_an_output_explains_the_fallback_and_a_new_choice_clears_the_notice() {
        let mut state = State {
            output: Some("headphones".into()),
            ..State::default()
        };
        state.apply(Event::OutputLost);
        assert!(state.output.is_none() && state.output_notice.is_some());
        assert_eq!(
            click(&mut state, "setting:output:speakers"),
            vec![Command::Output(Some("speakers".into()))]
        );
        assert!(state.output_notice.is_none());
        state.apply(Event::OutputFailed("No audio output".into()));
        assert_eq!(state.output_notice.as_deref(), Some("No audio output"));
        assert_eq!(
            click(&mut state, "setting:output:speakers"),
            vec![Command::Output(Some("speakers".into()))],
            "a failed output can be retried"
        );
    }

    #[test]
    fn the_catalog_is_chosen_in_settings_and_restored_with_the_rest() {
        let mut state = State::default();
        assert_eq!(
            click(&mut state, "setting:catalog:spotify"),
            vec![Command::Catalog(Catalog::Spotify)]
        );
        assert_eq!(state.settings.catalog, Catalog::Spotify);
        let saved = serde_json::to_string(&state.settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.catalog, Catalog::Spotify);
        assert!(click(&mut state, "setting:catalog:nope").is_empty());
        assert_eq!(state.settings.catalog, Catalog::Spotify);
    }

    #[test]
    fn a_settings_choice_sheet_closes_on_its_pick_or_dismiss() {
        let mut state = State::default();
        click(&mut state, "settings-choice:setting:quality");
        assert_eq!(state.settings_choice.as_deref(), Some("setting:quality"));
        assert_eq!(
            click(&mut state, "setting:quality:low"),
            vec![Command::Quality(64_000)]
        );
        assert_eq!(state.settings.quality, Quality::Low);
        assert_eq!(state.settings_choice, None, "a pick closes the sheet");
        click(&mut state, "settings-choice:setting:quality");
        click(&mut state, "settings-choice-dismiss");
        assert_eq!(state.settings_choice, None, "dismiss closes the sheet");
    }

    #[test]
    fn settings_toggle_and_the_destructive_ones_wait_for_a_yes() {
        let mut state = State::default();
        click(&mut state, "settings");
        assert_eq!(state.page, Page::Settings);
        assert_eq!(
            click(&mut state, "setting:autoplay"),
            vec![Command::Autoplay(false)]
        );
        assert_eq!(
            click(&mut state, "setting:sponsorblock:intro"),
            vec![Command::SponsorBlock(
                crate::sponsorblock::DEFAULT | 0b1_0000
            )],
            "a category added"
        );
        assert_eq!(
            click(&mut state, "setting:sponsorblock"),
            vec![Command::SponsorBlock(0)],
            "off: nothing is asked"
        );
        assert_eq!(
            click(&mut state, "setting:sponsorblock"),
            vec![Command::SponsorBlock(crate::sponsorblock::DEFAULT)],
            "on again, as most want it"
        );
        click(&mut state, "setting:motion");
        assert!(!state.settings.autoplay && state.settings.reduce_motion);
        let half = UiAction::SliderChanged {
            id: "setting:crossfade".into(),
            fraction: 0.5,
            committed: true,
        };
        assert_eq!(state.update(&half), vec![Command::Crossfade(6.0)]);
        assert_eq!(click(&mut state, "setting:output"), vec![Command::Outputs]);
        assert_eq!(
            click(&mut state, "setting:output:alsa:pipewire"),
            vec![Command::Output(Some("alsa:pipewire".into()))]
        );
        assert!(
            !state.output_open && click(&mut state, "setting:output:alsa:pipewire").is_empty(),
            "it is already the one"
        );
        assert_eq!(
            click(&mut state, "setting:output:"),
            vec![Command::Output(None)]
        );
        state.output = Some("gone".into());
        state.apply(Event::OutputLost);
        assert_eq!(state.output, None);
        assert_eq!(
            click(&mut state, "setting:quality:normal"),
            vec![Command::Quality(96_000)]
        );
        assert_eq!(state.settings.quality, Quality::Normal);
        assert_eq!(
            click(&mut state, "setting:video-quality:max"),
            vec![Command::VideoHeight(1080)]
        );
        assert_eq!(state.settings.video_quality, VideoQuality::Max);
        assert_eq!(
            click(&mut state, "setting:video-quality:high"),
            vec![Command::VideoHeight(720)],
            "exact slug, not a suffix"
        );
        assert_eq!(state.settings.video_quality, VideoQuality::High);
        assert!(
            click(&mut state, "downloads-clear").is_empty() && state.confirm.is_none(),
            "nothing to clear"
        );
        state.apply(Event::Library {
            saved: vec![track("a"), track("b")],
            saving: HashSet::new(),
            bytes: 2048,
        });
        assert_eq!(state.saved_bytes, 2048);
        click(&mut state, "downloads-clear");
        assert_eq!(state.confirm, Some(Confirm::ClearDownloads));
        assert_eq!(
            click(&mut state, "confirm-yes"),
            vec![Command::Unsave("a".into()), Command::Unsave("b".into())]
        );
        state.collection.visited(Entry::Album(AlbumRef {
            id: "lp".into(),
            title: "lp".into(),
            artist: None,
            year: String::new(),
            artwork_url: None,
        }));
        click(&mut state, "recent-clear");
        click(&mut state, "confirm-yes");
        assert!(state.collection.recent.is_empty() && state.confirm.is_none());
    }

    #[test]
    fn closing_the_find_section_is_remembered_until_the_page_changes() {
        let mut state = State::default();
        assert!(
            !state.playlist_find_shut,
            "an empty playlist's find section opens by itself"
        );
        click(&mut state, "pl-find-close");
        assert!(state.playlist_find_shut);
    }

    #[test]
    fn a_pages_search_opens_with_the_keyboard_in_it_narrows_its_tracks_and_ends_with_the_page() {
        let mut state = State::default();
        let named = |title: &str, album: Option<&str>| Track {
            title: title.into(),
            album: album.map(str::to_owned),
            ..track("x")
        };
        assert!(
            state.page_has(&named("Luna", None)),
            "nothing is searched yet"
        );
        click(&mut state, "page-search");
        assert!(state.page_searching && state.focus.as_deref() == Some("page-query"));
        state.update(&UiAction::InputChanged {
            id: "page-query".into(),
            value: " NADA ".into(),
        });
        assert!(
            state.page_has(&named("Nada (feat. Enrique Bunbury)", None))
                && !state.page_has(&named("Luna", None))
        );
        assert!(
            state.page_has(&named("Luna", Some("Nada personal"))),
            "its album counts"
        );
        assert!(
            state.page_has(&Track {
                artist: "Nadadores".into(),
                ..named("Luna", None)
            }),
            "and its artist"
        );

        click(&mut state, "downloads");
        assert!(
            !state.page_searching
                && state.page_search.is_empty()
                && state.page_has(&named("Luna", None)),
            "another page starts unsearched"
        );
        state.update(&UiAction::InputChanged {
            id: "page-query".into(),
            value: "x".into(),
        });
        assert!(
            state.page_search.is_empty(),
            "a shut search takes no typing"
        );
        click(&mut state, "page-search");
        click(&mut state, "page-search");
        assert!(!state.page_searching);
    }

    #[test]
    fn footage_is_asked_once_for_what_plays_while_it_would_be_seen() {
        let playing = |id: &str| PlayerView {
            current: Some(track(id)),
            playing: true,
            ..PlayerView::default()
        };
        let asks = |commands: &[Command]| {
            commands
                .iter()
                .any(|command| matches!(command, Command::Clip { .. }))
        };
        let shown = |state: &State| state.screening().map(|(name, _, showing)| (name, showing));
        let mut state = State::default();
        state.settings.clips = true;
        assert!(asks(&state.show(playing("a"))));
        assert!(!asks(&state.show(playing("a"))), "already asked");
        assert!(state.screening().is_none(), "not fetched yet");
        let footage = footage_of(&track("a"), 0);
        state.apply(Event::Clip {
            request: state.clip_request,
            track_id: "other".into(),
            footage: Some(footage.clone()),
        });
        assert!(
            state.screening().is_none(),
            "an answer for another track changes nothing"
        );
        state.apply(Event::Clip {
            request: state.clip_request,
            track_id: "a".into(),
            footage: Some(footage),
        });
        assert_eq!(
            shown(&state),
            Some(("a:Small".into(), Showing::Small)),
            "as long as the song, the whole video keeps time with it"
        );

        click(&mut state, "queue");
        assert!(
            state.screening().is_none() && !asks(&state.show(playing("b"))),
            "the queue covers what plays"
        );
        // Its button shuts the panel; opened again, it shows what plays and its footage is looked for.
        click(&mut state, "queue");
        assert!(asks(&click(&mut state, "toggle-panel-open")));
        click(&mut state, "setting:clips");
        assert!(
            !asks(&state.show(playing("c"))) && state.screening().is_none(),
            "switched off"
        );
        assert!(
            asks(&click(&mut state, "setting:clips")),
            "and back on, it is looked for"
        );
    }

    #[test]
    fn a_legacy_automatic_video_setting_does_not_request_clips_in_cover_mode() {
        let settings = serde_json::from_str::<Settings>(r#"{"clips":true}"#).unwrap();
        let mut state = State {
            settings,
            ..State::default()
        };
        let asks = |command| matches!(command, Command::Clip { .. });
        assert!(!state.show(playing("a")).into_iter().any(asks));
        assert!(!click(&mut state, "lyrics").into_iter().any(asks));
        assert!(!click(&mut state, "cinema").into_iter().any(asks));
    }

    #[test]
    fn returning_to_cover_cancels_the_pending_clip_and_ignores_its_late_answer() {
        let mut state = State::default();
        state.show(playing("a"));
        click(&mut state, "setting:clips");
        let cancelled = state.clip_request;
        assert_eq!(click(&mut state, "cover-clips"), vec![Command::CancelClip]);
        assert!(state.screening().is_none());

        click(&mut state, "setting:clips");
        state.apply(Event::Clip {
            request: cancelled,
            track_id: "a".into(),
            footage: None,
        });
        assert!(
            matches!(&state.clip, Some((_, ClipLoad::Pending(active))) if *active != cancelled)
        );
        state.apply(Event::Clip {
            request: state.clip_request,
            track_id: "a".into(),
            footage: None,
        });
        assert!(state.screening().is_none());
        assert!(!state.can_switch_to_video());
        state.show(playing("b"));
        assert!(!state
            .show(playing("a"))
            .iter()
            .any(|command| matches!(command, Command::Clip { .. })));
    }

    #[test]
    fn a_click_that_starts_a_song_opens_the_now_playing_panel_unless_the_setting_is_off() {
        let search = |settings: Settings| {
            let mut state = State {
                query: "q".into(),
                panel_open: false,
                settings,
                ..State::default()
            };
            state.search();
            state.apply(Event::SearchResults {
                query: "q".into(),
                found: found(&["a", "b"]),
            });
            state
        };
        let mut state = search(Settings::default());
        assert!(click(&mut state, "track:1")
            .iter()
            .any(|command| matches!(command, Command::PlayList { .. })));
        assert!(state.panel_open, "on by default, it opens");

        let mut state = search(Settings::default());
        click(&mut state, "setting:npv-on-play");
        assert!(!state.settings.npv_on_play);
        click(&mut state, "track:1");
        assert!(!state.panel_open, "switched off, it stays shut");
    }

    #[test]
    fn the_artist_of_what_plays_is_asked_once_by_name_and_followed_from_their_card() {
        let playing = |id: &str| PlayerView {
            current: Some(track(id)),
            playing: true,
            ..PlayerView::default()
        };
        let asks = |commands: &[Command]| {
            commands
                .iter()
                .any(|command| matches!(command, Command::About(_)))
        };
        let mut state = without_clips();
        assert!(asks(&state.show(playing("a"))));
        assert!(
            !asks(&state.show(playing("b"))),
            "another track of the same artist"
        );
        assert!(state.about_artist().is_none(), "not known yet");
        let who = ArtistRef {
            id: "who".into(),
            name: "artist".into(),
            subscribers: Some("4.36M".into()),
            artwork_url: None,
        };
        state.apply(Event::About {
            artist: "Someone else".into(),
            found: Some((who.clone(), None)),
        });
        assert!(
            state.about_artist().is_none(),
            "an answer for another artist changes nothing"
        );
        state.apply(Event::About {
            artist: "artist".into(),
            found: Some((who.clone(), Some("Una banda.".into()))),
        });
        assert_eq!(
            state.about_artist().map(|(artist, _)| &artist.id),
            Some(&who.id)
        );

        assert!(!state.is_followed(&who));
        click(&mut state, "about-follow");
        assert!(
            state.is_followed(&who),
            "kept as the artist's own page keeps them"
        );
        click(&mut state, "about-follow");
        assert!(!state.is_followed(&who));
        assert_eq!(
            click(&mut state, "about-artist"),
            vec![Command::Open(Target::Artist("who".into()))]
        );
    }

    #[test]
    fn a_pages_tracks_take_the_order_of_a_column_and_play_as_they_read() {
        let named = |id: &str, title: &str, seconds: u64| Track {
            title: title.into(),
            duration_ms: seconds * 1000,
            ..track(id)
        };
        let tracks = vec![
            named("x", "Luna", 200),
            named("y", "arroz", 300),
            named("z", "Mar", 100),
        ];
        let album = Album {
            id: "lp".into(),
            title: "LP".into(),
            artist: "artist".into(),
            artist_id: None,
            year: String::new(),
            artwork_url: None,
            tracks: tracks.clone(),
        };
        let mut state = State {
            page: Page::Album(album),
            ..State::default()
        };
        let listed = |state: &State| {
            state
                .page_rows()
                .iter()
                .map(|(place, track)| (*place, track.id.clone()))
                .collect::<Vec<_>>()
        };
        let ids = |ids: [(usize, &str); 3]| ids.map(|(place, id)| (place, id.to_owned())).to_vec();
        assert_eq!(
            listed(&state),
            ids([(0, "x"), (1, "y"), (2, "z")]),
            "its own order"
        );

        click(&mut state, "tracks:sort:title");
        assert_eq!(
            listed(&state),
            ids([(1, "y"), (0, "x"), (2, "z")]),
            "whatever the case of its letters"
        );
        // The row keeps the number of its place in the list; the list plays as it reads.
        let ordered = vec![tracks[1].clone(), tracks[0].clone(), tracks[2].clone()];
        assert_eq!(
            click(&mut state, "page-track:0"),
            vec![Command::PlayList {
                tracks: ordered.clone(),
                index: 1
            }]
        );
        assert_eq!(
            click(&mut state, "page-play"),
            vec![Command::PlayList {
                tracks: ordered,
                index: 0
            }]
        );
        click(&mut state, "tracks:sort:title");
        assert_eq!(
            listed(&state),
            ids([(2, "z"), (0, "x"), (1, "y")]),
            "a second press turns it over"
        );
        click(&mut state, "tracks:sort:title");
        assert!(
            state.page_sort.is_none(),
            "and a third gives the list its own order back"
        );

        click(&mut state, "page-sort");
        assert!(state.sort_open);
        click(&mut state, "page-sort:duration");
        assert_eq!(listed(&state), ids([(2, "z"), (0, "x"), (1, "y")]));
        assert!(!state.sort_open, "choosing shuts the menu");
        click(&mut state, "page-sort:own");
        assert!(state.page_sort.is_none());
        click(&mut state, "page-sort:title");
        click(&mut state, "downloads");
        assert!(
            state.page_sort.is_none(),
            "another page starts in its own order"
        );

        // The album column can be put away.
        click(&mut state, "tracks:column:album");
        assert!(state.settings.hidden_columns.album);
    }

    #[test]
    fn a_column_boundary_is_dragged_and_its_neighbour_absorbs_the_move() {
        let mut state = State::default();
        // The title takes 600 of the 1000 pool, the album and date 200 each.
        state.shown_widths = ShownWidths {
            title: 600.0,
            album: 200.0,
            date: 200.0,
        };
        let at = |x: f32| Point::new(x, 0.0);
        let drag = |state: &mut State, id: &str, x: f32| {
            state.update(&UiAction::DragMoved {
                id: id.into(),
                position: at(x),
                over: None,
            })
        };

        // Between the title and the album: the title grows as the album gives way.
        state.update(&UiAction::DragStarted {
            id: "tracks:resize:title:album".into(),
            position: at(500.0),
        });
        drag(&mut state, "tracks:resize:title:album", 540.0);
        assert_eq!(
            state.settings.table_columns.album_width, 160.0,
            "the album absorbs the 40"
        );
        assert_eq!(
            state.settings.table_columns.date_width,
            TableColumns::default().date_width
        );
        // Dragged as far as it goes, the album stops at its minimum, and the title at its own.
        drag(&mut state, "tracks:resize:title:album", 2000.0);
        assert_eq!(
            state.settings.table_columns.album_width, MIDDLE_MIN_WIDTH,
            "the album keeps its minimum"
        );
        drag(&mut state, "tracks:resize:title:album", -2000.0);
        assert_eq!(
            state.settings.table_columns.album_width,
            800.0 - TITLE_MIN_WIDTH,
            "the title keeps its minimum"
        );
        state.update(&UiAction::DragCancelled {
            id: "tracks:resize:title:album".into(),
        });
        assert_eq!(
            state.settings.table_columns,
            TableColumns::default(),
            "a cancelled drag changes nothing"
        );

        // Between the album and the date: the date absorbs the move.
        state.update(&UiAction::DragStarted {
            id: "tracks:resize:album:date".into(),
            position: at(500.0),
        });
        drag(&mut state, "tracks:resize:album:date", 560.0);
        assert_eq!(state.settings.table_columns.album_width, 260.0);
        assert_eq!(
            state.settings.table_columns.date_width, 140.0,
            "the sum of the two stays"
        );
        state.update(&UiAction::Dropped {
            id: "tracks:resize:album:date".into(),
            position: at(560.0),
            target: None,
        });
        assert_eq!(
            state.settings.table_columns.album_width, 260.0,
            "a drop keeps the widths"
        );

        // A double click gives the default widths back, and keeps the order.
        state.settings.table_columns.order = [MiddleColumn::Date, MiddleColumn::Album];
        click(&mut state, "tracks:resize:reset");
        assert_eq!(
            state.settings.table_columns,
            TableColumns {
                order: [MiddleColumn::Date, MiddleColumn::Album],
                ..TableColumns::default()
            }
        );
    }

    #[test]
    fn a_middle_header_dragged_past_the_other_swaps_with_it() {
        let mut state = State::default();
        state.shown_widths = ShownWidths {
            title: 500.0,
            album: 200.0,
            date: 200.0,
        };
        let at = |x: f32| Point::new(x, 0.0);
        state.update(&UiAction::DragStarted {
            id: "tracks:move:album".into(),
            position: at(300.0),
        });
        state.update(&UiAction::DragMoved {
            id: "tracks:move:album".into(),
            position: at(380.0),
            over: None,
        });
        assert_eq!(
            state.column_move(),
            Some((MiddleColumn::Album, false)),
            "short of half the date column"
        );
        state.update(&UiAction::DragMoved {
            id: "tracks:move:album".into(),
            position: at(420.0),
            over: None,
        });
        assert_eq!(
            state.column_move(),
            Some((MiddleColumn::Album, true)),
            "past it: the indicator shows"
        );
        state.update(&UiAction::Dropped {
            id: "tracks:move:album".into(),
            position: at(420.0),
            target: None,
        });
        assert_eq!(
            state.settings.table_columns.order,
            [MiddleColumn::Date, MiddleColumn::Album]
        );
        assert_eq!(state.column_move(), None);
        // The album, now on the right, dragged back past the date swaps them again.
        state.update(&UiAction::DragStarted {
            id: "tracks:move:album".into(),
            position: at(600.0),
        });
        state.update(&UiAction::DragMoved {
            id: "tracks:move:album".into(),
            position: at(480.0),
            over: None,
        });
        state.update(&UiAction::Dropped {
            id: "tracks:move:album".into(),
            position: at(480.0),
            target: None,
        });
        assert_eq!(
            state.settings.table_columns.order,
            [MiddleColumn::Album, MiddleColumn::Date]
        );
    }

    #[test]
    fn column_widths_and_order_survive_a_save() {
        let mut state = State::default();
        state.settings.table_columns = TableColumns {
            order: [MiddleColumn::Date, MiddleColumn::Album],
            album_width: 230.0,
            date_width: 150.0,
        };
        let saved = serde_json::to_string(&state.settings).unwrap();
        assert_eq!(
            serde_json::from_str::<Settings>(&saved)
                .unwrap()
                .table_columns,
            state.settings.table_columns
        );
        let older: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(older.table_columns, TableColumns::default());
        assert_eq!(older.video_quality, VideoQuality::Automatic);
        assert_eq!(older.catalog, Catalog::YouTubeMusic);
    }

    #[test]
    fn a_divided_pair_keeps_its_sum_and_its_minimums() {
        assert_eq!(divide_columns(400.0, 200.0, 50.0, 100.0, 100.0), 250.0);
        assert_eq!(
            divide_columns(400.0, 200.0, 500.0, 100.0, 100.0),
            300.0,
            "the right one keeps its minimum"
        );
        assert_eq!(
            divide_columns(400.0, 200.0, -500.0, 100.0, 100.0),
            100.0,
            "the left one keeps its minimum"
        );
        assert_eq!(
            divide_columns(250.0, 160.0, 30.0, 160.0, 100.0),
            160.0,
            "a sum too small for both stays at the left minimum"
        );
    }

    #[test]
    fn a_table_keeps_its_columns_put_away_and_one_row_selected() {
        let mut state = State::default();
        // A settings file from before the columns existed shows them all.
        let older: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(older.hidden_columns, HiddenColumns::default());
        click(&mut state, "tracks:column:date");
        assert!(state.settings.hidden_columns.date && !state.settings.hidden_columns.album);
        let saved = serde_json::to_string(&state.settings).unwrap();
        assert!(
            serde_json::from_str::<Settings>(&saved)
                .unwrap()
                .hidden_columns
                .date
        );

        click(&mut state, "select:page-track:2");
        assert_eq!(state.selected_row.as_deref(), Some("page-track:2"));
        click(&mut state, "deselect");
        assert!(state.selected_row.is_none());
        click(&mut state, "select:page-track:0");
        click(&mut state, "downloads");
        assert!(
            state.selected_row.is_none(),
            "another page has no row selected"
        );
    }

    #[test]
    fn what_the_artists_followed_release_is_news_once_and_the_bell_says_so() {
        let release = |id: &str, year: &str| AlbumRef {
            id: id.into(),
            title: id.into(),
            artist: Some("Who".into()),
            year: year.into(),
            artwork_url: None,
        };
        let year = chrono::Datelike::year(&chrono::Local::now()).to_string();
        let mut state = State::default();
        state.collection.toggle(Entry::Artist(ArtistRef {
            id: "who".into(),
            name: "Who".into(),
            subscribers: None,
            artwork_url: None,
        }));
        assert_eq!(
            state.ask_news(),
            vec![Command::News(vec!["who".into()]), Command::CheckUpdate]
        );
        // What they already had out is not news: of this year's, a couple are listed as seen.
        state.apply(Event::Releases {
            artist: "who".into(),
            releases: vec![release("new", &year), release("old", "1999")],
        });
        assert_eq!(state.collection.news, [(release("new", &year), false)]);
        assert!(!state.has_news());
        state.apply(Event::Releases {
            artist: "who".into(),
            releases: vec![
                release("newer", &year),
                release("new", &year),
                release("old", "1999"),
            ],
        });
        assert_eq!(
            state.collection.news.first(),
            Some(&(release("newer", &year), true)),
            "what was not known is news, first"
        );
        assert!(state.has_news());

        click(&mut state, "news");
        assert!(
            state.page == Page::News && state.news_fresh == 1 && !state.has_news(),
            "opened, it has been looked at"
        );
        assert_eq!(
            click(&mut state, "news:0"),
            vec![Command::Open(Target::Album("newer".into()))]
        );
        // A later version of the app rings the bell too. One the app cannot take in by
        // itself is fetched from its page.
        let release = Release {
            version: "9.0.0".into(),
            page: "https://example/releases/9".into(),
            program: None,
            mandatory: false,
            notes: Vec::new(),
        };
        state.apply(Event::Update(release.clone()));
        assert!(
            state.has_news() && state.update_toast,
            "and is said over the window"
        );
        click(&mut state, "update-toast-close");
        state.apply(Event::Update(release.clone()));
        assert!(
            state.has_news() && !state.update_toast,
            "found again, it has been said"
        );
        state.apply(Event::Update(Release {
            version: "9.1.0".into(),
            ..release.clone()
        }));
        assert!(state.update_toast, "a later one still is news");
        click(&mut state, "update-toast");
        assert!(
            state.page == Page::News && !state.update_toast,
            "its card leads to what is new"
        );
        click(&mut state, "update-get");
        assert_eq!(
            state.open_url.take().as_deref(),
            Some("https://example/releases/9")
        );

        // One that has this system's program is taken in when the user says, and started when they say.
        let own = Release {
            program: Some((
                "https://example/program".into(),
                "https://example/sums".into(),
            )),
            ..release
        };
        state.apply(Event::Update(own.clone()));
        assert_eq!(
            click(&mut state, "update-get"),
            vec![Command::InstallUpdate(own.clone())]
        );
        assert!(click(&mut state, "update-get").is_empty(), "once");
        state.apply(Event::UpdateProgress(0.5));
        assert_eq!(state.updating, Updating::Fetching(0.5));
        click(&mut state, "update-restart");
        assert!(!state.restart, "there is nothing to start yet");
        state.apply(Event::UpdateInstalled);
        assert!(state.updating == Updating::Ready && !state.restart);
        click(&mut state, "update-restart");
        assert!(state.restart);

        // One that fails can be tried again; one that must be taken starts by itself.
        let mut state = State::default();
        state.apply(Event::Update(Release {
            mandatory: true,
            ..own.clone()
        }));
        click(&mut state, "update-get");
        state.apply(Event::UpdateFailed("sin red".into()));
        assert_eq!(click(&mut state, "update-get").len(), 1);
        state.apply(Event::UpdateInstalled);
        assert!(state.restart);
    }

    #[test]
    fn update_toast_clears_popovers_stays_on_news_and_rearms_when_ready() {
        let mut state = State::default();
        let release = Release {
            version: "9.2.0".into(),
            page: "https://example/releases/9.2".into(),
            program: Some(("https://example/bin".into(), "https://example/sums".into())),
            mandatory: false,
            notes: Vec::new(),
        };
        state.apply(Event::Update(release));
        state.account_open = true;
        state.cinema = true;
        click(&mut state, "update-toast");
        assert_eq!(state.page, Page::News);
        assert!(!state.account_open && !state.cinema && !state.update_toast);
        // Clicking the persistent top-bar update pill again while already on News must not toggle away.
        click(&mut state, "update-toast");
        assert_eq!(state.page, Page::News);
        // Finishing download re-surfaces the toast so the user can restart immediately.
        click(&mut state, "update-get");
        state.apply(Event::UpdateInstalled);
        assert!(state.update_toast && state.updating == Updating::Ready && !state.restart);
    }

    #[test]
    fn offline_search_falls_back_to_matching_local_library() {
        let mut state = State::default();
        state.collection.toggle(Entry::Artist(ArtistRef {
            id: "zelly-id".into(),
            name: "Zelly".into(),
            subscribers: None,
            artwork_url: None,
        }));
        state.query = "zell".into();
        state.search();
        state.apply(Event::SearchFailed {
            query: "zell".into(),
            message: "offline".into(),
        });
        assert!(state.search_error.is_none());
        assert_eq!(state.found.artists.len(), 1);
        assert_eq!(state.found.artists[0].name, "Zelly");
    }

    /// The footage of a song whose video lasts `longer_ms` more than it does.
    fn footage_of(song: &Track, longer_ms: u64) -> Arc<Footage> {
        let video = Track {
            id: format!("{}-video", song.id),
            duration_ms: song.duration_ms + longer_ms,
            ..song.clone()
        };
        Arc::new(Footage {
            clip: surco_video::Clip {
                parameters: vec![0],
                samples: Vec::new(),
            },
            small: Default::default(),
            large: Default::default(),
            video,
        })
    }

    #[test]
    fn a_video_that_fills_the_window_plays_with_its_own_sound_when_it_is_not_as_long_as_its_song() {
        let playing = |track: &Track| PlayerView {
            current: Some(track.clone()),
            playing: true,
            ..PlayerView::default()
        };
        let shown = |state: &State| state.screening().map(|(_, _, showing)| showing);
        let song = track("a");
        let mut state = State::default();
        state.settings.clips = true;
        state.show(playing(&song));
        let footage = footage_of(&song, 30_000);
        state.apply(Event::Clip {
            request: state.clip_request,
            track_id: "a".into(),
            footage: Some(footage.clone()),
        });
        assert_eq!(
            shown(&state),
            Some(Showing::Loop),
            "beside the song it only turns over"
        );

        assert_eq!(
            click(&mut state, "cinema"),
            vec![Command::Swap(footage.video.clone())]
        );
        assert_eq!(shown(&state), None, "until its own sound plays");
        state.show(playing(&footage.video));
        assert_eq!(shown(&state), Some(Showing::Large));
        assert_eq!(
            state.collection.heard,
            std::slice::from_ref(&song),
            "the video is the same song, not another one heard"
        );

        assert_eq!(
            click(&mut state, "cinema"),
            vec![Command::Swap(song.clone())]
        );
        state.show(playing(&song));
        assert_eq!(shown(&state), Some(Showing::Loop));
        // Back in the window, the song is swapped again: it was not left swapped.
        assert_eq!(
            click(&mut state, "cinema"),
            vec![Command::Swap(footage.video.clone())]
        );

        // A video as long as its song keeps time with it and changes nothing of the sound.
        let mut state = State::default();
        state.settings.clips = true;
        state.show(playing(&song));
        state.apply(Event::Clip {
            request: state.clip_request,
            track_id: "a".into(),
            footage: Some(footage_of(&song, 0)),
        });
        assert!(click(&mut state, "cinema").is_empty());
        assert_eq!(shown(&state), Some(Showing::Large));
    }

    #[test]
    fn lyrics_keep_the_song_during_an_explicit_video_handover() {
        let song = track("a");
        let playing = |track: &Track, switching_rendition| PlayerView {
            current: Some(track.clone()),
            position: 42.0,
            playing: true,
            switching_rendition,
            ..Default::default()
        };
        let mut state = State {
            page: Page::Lyrics,
            panel_open: false,
            ..State::default()
        };
        state.settings.clips = false;
        assert!(!state
            .show(playing(&song, false))
            .iter()
            .any(|command| matches!(command, Command::Clip { .. })));
        let footage = footage_of(&song, 0);
        assert!(
            matches!(click(&mut state, "song-video").as_slice(), [Command::Clip { track, .. }] if track == &song)
        );
        assert!(
            click(&mut state, "song-video").is_empty(),
            "video is still being looked up"
        );
        assert_eq!(
            state.apply(Event::Clip {
                request: state.clip_request,
                track_id: song.id.clone(),
                footage: Some(footage.clone())
            }),
            vec![Command::Swap(footage.video.clone())]
        );
        state.apply(Event::Lyrics {
            track_id: song.id.clone(),
            lines: Some(vec![Line {
                at_ms: 1_000,
                text: "lyrics".into(),
                words: Vec::new(),
            }]),
        });
        state.show(playing(&footage.video, true));
        assert!(state.screening().is_none());
        assert!(!state.cinema_lyrics_aligned());
        state.show(playing(&footage.video, false));
        assert_eq!(
            state.screening().map(|(_, _, showing)| showing),
            Some(Showing::Large)
        );
        assert!(state.cinema_lyrics_aligned());
        assert_eq!(state.current(), Some(&song));
        assert_eq!(state.lines()[0].text, "lyrics");
        assert_eq!(
            click(&mut state, "song-audio"),
            vec![Command::Swap(song.clone())]
        );
        state.show(playing(&song, true));
        assert!(state.swapped.is_some());
        state.show(playing(&song, false));
        assert!(state.swapped.is_none());
        assert!(state.lyrics_open());
        assert_eq!(state.lines()[0].text, "lyrics");
    }

    #[test]
    fn a_playlist_travels_in_its_link_and_arrives_as_a_copy() {
        let list = Playlist {
            id: 7,
            name: "Para el viaje & más".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks: vec![track("DdI598gKkKw"), track("abc_-1")],
        };
        let link = list_link(&list);
        assert_eq!(
            link,
            "surco://lista/DdI598gKkKw,abc_-1?nombre=Para%20el%20viaje%20%26%20m%C3%A1s"
        );
        assert_eq!(
            shared_list(&format!("  {link} ")),
            Some((
                "Para el viaje & más".into(),
                vec!["DdI598gKkKw".into(), "abc_-1".into()]
            ))
        );
        for not_one in [
            "surco://lista/?nombre=x",
            "surco://lista/a,b",
            "surco://cancion/abc",
            "viaje",
        ] {
            assert_eq!(shared_list(not_one), None, "{not_one}");
        }

        let mut state = State {
            query: link,
            ..State::default()
        };
        let target = Target::List {
            name: "Para el viaje & más".into(),
            ids: vec!["DdI598gKkKw".into(), "abc_-1".into()],
        };
        assert_eq!(state.search(), vec![Command::Open(target.clone())]);
        state.apply(Event::Opened {
            target,
            result: Ok(Content::List {
                name: "Para el viaje & más".into(),
                tracks: vec![track("a"), track("b")],
                missed: Vec::new(),
            }),
        });
        let copy = &state.collection.playlists[0];
        assert_eq!(
            (copy.name.as_str(), copy.tracks.len(), state.page.clone()),
            ("Para el viaje & más", 2, Page::Playlist(copy.id))
        );

        click(&mut state, "playlist-share");
        assert_eq!(
            state.copy.as_deref(),
            Some("surco://lista/a,b?nombre=Para%20el%20viaje%20%26%20m%C3%A1s")
        );
        assert_eq!(state.list_copied, Some(state.collection.playlists[0].id));
    }

    #[test]
    fn a_list_of_another_app_comes_in_through_the_four_step_flow_and_goes_out_as_text() {
        use crate::import::{ImportedList, PendingList, ReadRequest};
        let mut state = State::default();
        let link = "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M";

        // Step 1: Choose platform + search filter.
        click(&mut state, "import-open");
        assert!(state.importing.is_some() && state.import_step == ImportStep::Choose);
        state.update(&UiAction::InputChanged {
            id: "import-filter".into(),
            value: "deezer".into(),
        });
        assert!(ImportSource::Deezer.matches_query(&state.import_filter));
        assert!(!ImportSource::Spotify.matches_query(&state.import_filter));

        // Step 2: Pick Spotify, invalid link reports an error, valid link reads source preview.
        click(&mut state, "import-source:spotify");
        assert!(matches!(
            state.import_step,
            ImportStep::Input {
                reading: false,
                error: None
            }
        ));
        state.update(&UiAction::InputChanged {
            id: "import-link".into(),
            value: "viaje".into(),
        });
        assert!(
            click(&mut state, "import-go").is_empty()
                && state.import_unknown
                && state.importing.is_some(),
            "not a link of a list"
        );
        state.update(&UiAction::InputChanged {
            id: "import-link".into(),
            value: format!(" {link} "),
        });
        let read_cmds = state.update(&UiAction::Submitted {
            id: "import-link".into(),
            value: String::new(),
        });
        assert_eq!(
            read_cmds,
            vec![Command::ImportRead {
                seq: 1,
                request: ReadRequest::Link(link.into())
            }]
        );
        assert!(matches!(
            state.import_step,
            ImportStep::Input {
                reading: true,
                error: None
            }
        ));
        assert!(
            !state.settings.import_card_dismissed,
            "the card stays until its X is pressed"
        );
        click(&mut state, "import-dismiss");
        assert!(state.settings.import_card_dismissed);

        // Step 3: Preview what was read, toggle playlists, start matching.
        let wanted = |title: &str, artist: &str| transfer::Wanted {
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        };
        let pending = vec![
            PendingList {
                name: "Viaje".into(),
                wanted: vec![wanted("A", "B")],
                ready: None,
                selected: true,
            },
            PendingList {
                name: "Omitir".into(),
                wanted: vec![wanted("C", "D")],
                ready: None,
                selected: true,
            },
        ];
        state.apply(Event::ImportRead {
            seq: 1,
            result: Ok(pending.clone()),
        });
        assert!(matches!(&state.import_step, ImportStep::Review { lists } if lists.len() == 2));
        click(&mut state, "import-toggle:1");
        let start_cmds = click(&mut state, "import-start");
        assert_eq!(
            start_cmds,
            vec![Command::ImportBatch {
                seq: 2,
                lists: vec![pending[0].clone()]
            }]
        );
        assert!(state.importing.is_none() && state.import_run.is_some());

        // Step 4: Progress, finish with missed songs, copy missed, open playlist.
        state.apply(Event::Importing { done: 1, of: 1 });
        state.apply(Event::ImportFinished {
            seq: 2,
            result: Ok(vec![ImportedList {
                name: "Viaje".into(),
                tracks: vec![track("a"), track("b")],
                missed: vec!["Zoé — Soñé".into(), "Zoé — Azul".into()],
            }]),
        });
        let id = state.collection.playlists[0].id;
        assert!(
            matches!(&state.import_step, ImportStep::Done { created, missed, .. } if created.len() == 1 && missed.len() == 2)
        );
        click(&mut state, "import-missed-copy");
        assert_eq!(state.copy.take().as_deref(), Some("Zoé — Soñé\nZoé — Azul"));
        click(&mut state, "import-open-result");
        assert_eq!(
            (
                state.page.clone(),
                state
                    .imported
                    .as_ref()
                    .map(|(list, missed)| (*list, missed.len()))
            ),
            (Page::Playlist(id), Some((id, 2)))
        );
        click(&mut state, "import-missed");
        assert!(state.missed_open);
        click(&mut state, "playlist-export");
        assert_eq!(
            (state.copy.as_deref(), state.list_exported),
            (Some("artist - a\nartist - b"), Some(id))
        );

        let target = Target::Import(link.into());
        // Pasted where songs are searched for, it is brought in all the same, on its card over
        // the page; and, the card hidden, it is kept even when its user has walked off meanwhile.
        state.query = link.into();
        assert_eq!(state.search(), vec![Command::Open(target.clone())]);
        assert!(
            matches!(state.page, Page::Playlist(_)) && state.dialog_open(),
            "the page stays under its card"
        );
        click(&mut state, "import-hide");
        click(&mut state, "settings");
        state.apply(Event::Opened {
            target,
            result: Ok(Content::List {
                name: "Otra".into(),
                tracks: vec![track("c")],
                missed: Vec::new(),
            }),
        });
        assert_eq!(
            (
                state.collection.playlists.len(),
                state.page.clone(),
                state.imported.clone()
            ),
            (2, Page::Settings, None)
        );
        // Its result waits under the bell, and opens where the import would have shown it.
        assert_eq!(state.news_count(), 1);
        click(&mut state, "import-report");
        assert!(
            matches!(&state.import_step, ImportStep::Done { created, .. } if created.len() == 1 && created[0].1 == "Otra")
        );
        assert!(state.importing.is_some() && state.import_report.is_none());
        assert_eq!(state.news_count(), 0);
    }

    #[test]
    fn lastfm_and_csv_import_steps_handle_keys_cancel_and_back() {
        use crate::import::ReadRequest;
        use crate::scrobble::LastFm;
        let mut state = State::default();
        click(&mut state, "import-open");

        // File picker cancel resets reading state.
        click(&mut state, "import-source:file");
        let cmds = click(&mut state, "import-pick-file");
        assert_eq!(cmds, vec![Command::PickImportFile { seq: 1 }]);
        assert!(matches!(
            state.import_step,
            ImportStep::Input { reading: true, .. }
        ));
        state.apply(Event::ImportPickCancelled { seq: 1 });
        assert!(matches!(
            state.import_step,
            ImportStep::Input {
                reading: false,
                error: None
            }
        ));

        // Back returns to step 1.
        click(&mut state, "import-back");
        assert_eq!(state.import_step, ImportStep::Choose);

        // Last.fm uses the connected scrobbling account's API key when present.
        state.scrobbling.lastfm = Some(LastFm {
            user: "rj".into(),
            key: "my-key".into(),
            secret: "sec".into(),
            session: "sk".into(),
            waiting: Vec::new(),
        });
        click(&mut state, "import-source:lastfm");
        assert_eq!(state.importing.as_deref(), Some("rj"));
        let cmds = click(&mut state, "import-go");
        assert_eq!(
            cmds,
            vec![Command::ImportRead {
                seq: 3,
                request: ReadRequest::LastFm {
                    user: "rj".into(),
                    api_key: "my-key".into()
                }
            }]
        );
    }

    #[test]
    fn a_list_that_cannot_come_in_says_why_on_its_card_and_is_tried_again_from_there() {
        let mut state = State::default();
        let link = "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M";
        let target = Target::Import(link.into());
        state.query = link.into();
        assert_eq!(state.search(), vec![Command::Open(target.clone())]);
        state.apply(Event::Importing { done: 4, of: 10 });
        state.apply(Event::Opened {
            target: target.clone(),
            result: Err("sin red".into()),
        });
        assert_eq!(
            (
                state.import_run.clone(),
                state.import_progress,
                state.page.clone()
            ),
            (
                Some((link.into(), Some("sin red".into()))),
                None,
                Page::Search
            )
        );
        assert_eq!(
            click(&mut state, "import-retry"),
            vec![Command::Open(target.clone())]
        );
        assert_eq!(
            state.import_run,
            Some((link.into(), None)),
            "tried again, it is coming once more"
        );
        click(&mut state, "import-hide");
        assert!(
            state.import_hidden && !state.dialog_open(),
            "hidden, it goes on out of sight"
        );
        state.apply(Event::Opened {
            target,
            result: Err("sin red".into()),
        });
        assert!(
            !state.import_hidden && state.dialog_open(),
            "its failure brings its card back, to say why"
        );
        click(&mut state, "import-hide");
        assert!(
            state.import_run.is_none(),
            "one that could not come in is put away"
        );
    }

    #[test]
    fn a_list_hidden_as_it_comes_in_is_shown_again_and_lands_in_the_library() {
        let mut state = State::default();
        let link = "https://open.spotify.com/playlist/3U5Re9YvytJ2PUXf8mTwgY";
        let target = Target::Import(link.into());
        state.query = link.into();
        state.search();
        click(&mut state, "import-hide");
        assert!(state.import_hidden && state.import_run.is_some());
        click(&mut state, "import-show");
        assert!(
            !state.import_hidden && state.dialog_open(),
            "the ring brings its card back"
        );
        click(&mut state, "import-hide");
        let tracks = vec![track("a"), track("b")];
        state.apply(Event::Opened {
            target,
            result: Ok(Content::List {
                name: "Trap Hood".into(),
                tracks,
                missed: Vec::new(),
            }),
        });
        assert!(
            state.import_run.is_none() && !state.import_hidden,
            "done, nothing is left of it"
        );
        assert_eq!(
            state.page,
            Page::Search,
            "hidden, it does not take the page over"
        );
        assert!(
            state
                .collection
                .playlists
                .iter()
                .any(|playlist| playlist.name == "Trap Hood" && playlist.tracks.len() == 2),
            "it is in the library"
        );
    }

    #[test]
    fn a_liked_track_is_kept_first_and_the_same_heart_takes_it_off() {
        let mut state = State {
            query: "q".into(),
            ..State::default()
        };
        state.search();
        state.apply(Event::SearchResults {
            query: "q".into(),
            found: found(&["a", "b"]),
        });
        click(&mut state, "do:like:track:0");
        click(&mut state, "do:like:track:1");
        assert_eq!(
            state
                .collection
                .liked
                .iter()
                .map(|track| track.id.as_str())
                .collect::<Vec<_>>(),
            ["b", "a"]
        );
        state.show(PlayerView {
            current: Some(track("a")),
            playing: true,
            ..PlayerView::default()
        });
        click(&mut state, "like");
        assert!(!state.is_liked("a") && state.is_liked("b"));
        click(&mut state, "liked");
        assert_eq!(state.page, Page::Liked);
        assert_eq!(
            click(&mut state, "page-track:0"),
            vec![Command::PlayList {
                tracks: vec![track("b")],
                index: 0
            }]
        );
    }

    #[test]
    fn a_playlist_is_offered_ten_songs_at_a_time_to_add_or_trade_for_others() {
        let mut state = State::default();
        state.collection.playlists.push(Playlist {
            id: 1,
            name: "Lista".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            added: Vec::new(),
            tracks: vec![track("a"), track("b")],
        });
        assert!(
            state.ask_suggested().is_empty(),
            "only on the playlist's page"
        );
        state.page = Page::Playlist(1);
        let Some(Command::Suggest {
            playlist,
            seeds,
            known,
        }) = state.ask_suggested().pop()
        else {
            panic!("they are asked for")
        };
        assert_eq!(
            (
                playlist,
                seeds
                    .iter()
                    .map(|seed| seed.id.as_str())
                    .collect::<Vec<_>>()
            ),
            (1, vec!["b", "a"]),
            "its latest songs lead"
        );
        assert!(known.contains("a") && known.contains("b"));
        assert!(state.ask_suggested().is_empty(), "asked once");
        state.apply(Event::Suggested {
            playlist: 7,
            tracks: vec![track("x")],
        });
        assert!(
            state.suggestions().is_empty(),
            "an answer for another list is not this one's"
        );
        state.apply(Event::Suggested {
            playlist: 1,
            tracks: (0..25).map(|index| track(&format!("s{index}"))).collect(),
        });
        assert_eq!(state.suggestions().len(), 25);

        assert!(
            click(&mut state, "suggested-add:0")
                .iter()
                .all(|command| !matches!(command, Command::Suggest { .. })),
            "enough are left"
        );
        assert_eq!(
            state
                .collection
                .playlist(1)
                .unwrap()
                .tracks
                .last()
                .unwrap()
                .id,
            "s0",
            "added at the end"
        );
        assert_eq!(
            state.suggestions()[0].id,
            "s1",
            "and the next takes its place"
        );

        let asked = click(&mut state, "suggested-refresh");
        assert_eq!(
            state.suggestions()[0].id,
            "s11",
            "the ten shown give way to the next ten"
        );
        let Some(Command::Suggest { seeds, known, .. }) = asked
            .into_iter()
            .find(|command| matches!(command, Command::Suggest { .. }))
        else {
            panic!("few are left: more are asked for")
        };
        assert!(
            known.contains("s1") && known.contains("s24") && known.contains("s0"),
            "nothing offered is offered again"
        );
        assert_ne!(seeds[0].id, "s0", "other songs of the list lead");
        let ten: Vec<Track> = (11..21).map(|index| track(&format!("s{index}"))).collect();
        assert_eq!(
            click(&mut state, "suggested:1"),
            vec![Command::PlayList {
                tracks: ten,
                index: 1
            }],
            "a row plays the ten shown from it"
        );

        state.apply(Event::Suggested {
            playlist: 1,
            tracks: vec![track("s5"), track("n")],
        });
        assert_eq!(
            state.suggestions().last().unwrap().id,
            "n",
            "what was offered before is left out"
        );
        state.page = Page::Library;
        assert!(state.suggestions().is_empty());
    }

    #[test]
    fn what_was_heard_is_offered_again_and_seeds_what_the_catalog_suggests() {
        let playing = |id: &str| PlayerView {
            current: Some(track(id)),
            playing: true,
            ..PlayerView::default()
        };
        let mut state = State::default();
        state.show(playing("a"));
        state.show(playing("a"));
        state.show(playing("b"));
        assert_eq!(
            state
                .collection
                .heard
                .iter()
                .map(|track| track.id.as_str())
                .collect::<Vec<_>>(),
            ["b", "a"],
            "newest first, each once"
        );

        let asked = click(&mut state, "home");
        let Some(Command::Discover(taste)) = asked.last() else {
            panic!("the picks are asked for: {asked:?}")
        };
        assert_eq!(
            taste.seeds,
            [track("b")],
            "one seed: both are by the same artist"
        );
        assert!(taste.tracks.contains("a") && taste.artists.contains("artist"));
        assert!(
            click(&mut state, "home")
                .iter()
                .all(|command| !matches!(command, Command::Discover(_))),
            "asked once"
        );

        state.apply(Event::Discovered(Picks::Tracks {
            mix: vec![track("m")],
            because: vec![(track("b"), vec![track("x"), track("y")])],
        }));
        // The picks come as lists: the time of day's, then one for each seed, opening with it.
        assert_eq!(
            state.mixes().iter().map(Mix::key).collect::<Vec<_>>(),
            ["moment", "artist-b"]
        );
        let seeded = vec![track("b"), track("x"), track("y")];
        assert_eq!(
            click(&mut state, "tile-play:home-made:1"),
            vec![Command::PlayList {
                tracks: seeded.clone(),
                index: 0
            }]
        );
        assert!(
            click(&mut state, "made:1").is_empty()
                && matches!(&state.page, Page::Mix(mix) if mix.key() == "artist-b"),
            "a card opens its list"
        );
        assert_eq!(
            click(&mut state, "page-track:2"),
            vec![Command::PlayList {
                tracks: seeded,
                index: 2
            }]
        );
        assert!(
            click(&mut state, "made:9").is_empty()
                && click(&mut state, "tile-play:made:9").is_empty()
        );
        let artist = ArtistRef {
            id: "who".into(),
            name: "Who".into(),
            subscribers: None,
            artwork_url: None,
        };
        let album = AlbumRef {
            id: "lp".into(),
            title: "LP".into(),
            artist: Some("Who".into()),
            year: String::new(),
            artwork_url: None,
        };
        state.apply(Event::Discovered(Picks::Artists(vec![artist.clone()])));
        state.apply(Event::Discovered(Picks::Albums(vec![album])));
        assert_eq!(
            click(&mut state, "pick-album:0"),
            vec![Command::Open(Target::Album("lp".into()))]
        );
        assert_eq!(
            click(&mut state, "pick-artist:0"),
            vec![Command::Open(Target::Artist("who".into()))]
        );
        // The artists played most open their pages too, and apart from the picks.
        state.apply(Event::Discovered(Picks::Favorites(vec![artist])));
        assert_eq!(state.favorite_artists.len(), 1);
        assert_eq!(
            click(&mut state, "fav-artist:0"),
            vec![Command::Open(Target::Artist("who".into()))]
        );
        // Today's picks play as a list; the fans' shelves open their albums and, from the face, the artist.
        state.apply(Event::Discovered(Picks::Recent(vec![
            track("t"),
            track("u"),
        ])));
        assert_eq!(
            click(&mut state, "today:1"),
            vec![Command::PlayList {
                tracks: vec![track("t"), track("u")],
                index: 1
            }]
        );
        let fan = ArtistRef {
            id: "fan".into(),
            name: "Fan".into(),
            subscribers: None,
            artwork_url: None,
        };
        let theirs = AlbumRef {
            id: "theirs".into(),
            title: "Theirs".into(),
            artist: Some("Like".into()),
            year: String::new(),
            artwork_url: None,
        };
        state.apply(Event::Discovered(Picks::FansOf(vec![(
            fan.clone(),
            vec![theirs.clone()],
        )])));
        assert_eq!(
            click(&mut state, "fans-0-album:0"),
            vec![Command::Open(Target::Album("theirs".into()))]
        );
        assert_eq!(
            click(&mut state, "fans-0"),
            vec![Command::Open(Target::Artist("fan".into()))]
        );
        assert!(
            click(&mut state, "fans-1").is_empty()
                && click(&mut state, "fans-0-album:3").is_empty()
                && click(&mut state, "fans-x").is_empty()
        );
        state.apply(Event::Discovered(Picks::MoreOf(fan, vec![theirs])));
        assert_eq!(
            click(&mut state, "more-album:0"),
            vec![Command::Open(Target::Album("theirs".into()))]
        );
        assert_eq!(
            click(&mut state, "more-artist"),
            vec![Command::Open(Target::Artist("fan".into()))]
        );
        assert_eq!(
            click(&mut state, "heard:1"),
            vec![Command::PlayList {
                tracks: vec![track("b"), track("a")],
                index: 1
            }]
        );
    }

    #[test]
    fn the_mobile_player_requests_its_own_lyrics_and_artist_once() {
        let mut state = State {
            mobile: true,
            panel_open: false,
            ..without_clips()
        };
        let playing = PlayerView {
            current: Some(track("a")),
            playing: false,
            duration: 200.0,
            ..PlayerView::default()
        };
        let commands = state.show(playing.clone());
        assert!(!commands
            .iter()
            .any(|command| matches!(command, Command::Lyrics(_) | Command::About(_))));
        let commands = click(&mut state, "mobile-playing");
        assert!(commands.contains(&Command::Lyrics(track("a"))));
        assert!(commands
            .iter()
            .any(|command| matches!(command, Command::About(_))));
        let commands = state.show(PlayerView {
            position: 1.0,
            ..playing
        });
        assert!(!commands
            .iter()
            .any(|command| matches!(command, Command::Lyrics(_) | Command::About(_))));
    }

    #[test]
    fn the_mobile_player_shows_footage_without_changing_the_song_and_owns_its_queue() {
        let mut state = State {
            mobile: true,
            panel_open: false,
            ..State::default()
        };
        state.settings.clips = true;
        let song = track("a");
        assert!(!state
            .show(playing("a"))
            .iter()
            .any(|command| matches!(command, Command::Clip { track, .. } if track == &song)));
        assert!(click(&mut state, "mobile-playing")
            .iter()
            .any(|command| matches!(command, Command::Clip { track, .. } if track == &song)));
        assert!(!click(&mut state, "mobile-playing")
            .iter()
            .any(|command| matches!(command, Command::Clip { track, .. } if track == &song)));
        state.apply(Event::Clip {
            request: state.clip_request,
            track_id: song.id.clone(),
            footage: Some(footage_of(&song, 30_000)),
        });
        assert_eq!(
            state.screening().map(|(_, _, showing)| showing),
            Some(Showing::Loop)
        );
        assert_eq!(state.current(), Some(&song));
        assert_eq!(state.player.current, Some(song));

        click(&mut state, "setting:clips");
        assert!(state.screening().is_none());
        click(&mut state, "setting:clips");
        assert!(state.screening().is_some());

        click(&mut state, "queue");
        assert!(state.queue_open && !state.panel_open);
        click(&mut state, "queue-dismiss");
        assert!(!state.queue_open);
        click(&mut state, "back");
        assert!(state.at_home());
        assert!(state.screening().is_none());
    }

    #[test]
    fn release_notes_stay_available_when_github_rate_limits_the_request() {
        let mut state = State::default();
        assert_eq!(click(&mut state, "patches"), vec![Command::Patches]);
        assert_eq!(state.page, Page::Patches);
        let versions = state.patches.clone().unwrap().unwrap();
        assert_eq!(versions[0].version, env!("CARGO_PKG_VERSION"));
        assert!(!versions[0].notes.is_empty());

        state.apply(Event::Patches(Err("403 rate limit exceeded".into())));
        assert_eq!(state.patches, Some(Ok(versions)));
        assert!(click(&mut state, "patches").is_empty());
    }

    #[test]
    fn available_release_notes_replace_the_bundled_history() {
        let mut state = State::default();
        click(&mut state, "patches");
        let published = vec![Patch {
            version: "2.0.0".into(),
            date: "2026-12-06".into(),
            notes: vec![Note::Text("New version".into())],
        }];
        state.apply(Event::Patches(Ok(published.clone())));
        assert_eq!(state.patches, Some(Ok(published)));
    }

    #[test]
    fn a_cover_pulses_only_while_it_is_on_its_way() {
        let mut state = State::default();
        let url = "https://img/a".to_owned();
        assert!(!state.cover_coming(&url), "not asked for, it is not coming");
        cover_requests(
            &mut state.covers,
            &mut state.artwork_order,
            std::iter::once(&Some(url.clone())),
        );
        assert!(state.cover_coming(&url));
        state.apply(Event::ArtworkMissing(url.clone()));
        assert!(
            !state.cover_coming(&url),
            "one that could not be had leaves its placeholder"
        );
    }

    #[test]
    fn lyrics_are_translated_a_line_each_once_for_what_plays_while_it_is_on() {
        let mut state = State::default();
        state.show(PlayerView {
            current: Some(track("a")),
            playing: true,
            ..PlayerView::default()
        });
        state.lyrics = Some((
            "a".into(),
            Lyrics::Lines(vec![
                Line {
                    words: Vec::new(),
                    at_ms: 0,
                    text: "I still see you".into(),
                },
                Line {
                    words: Vec::new(),
                    at_ms: 900,
                    text: String::new(),
                },
                Line {
                    words: Vec::new(),
                    at_ms: 1800,
                    text: "OK".into(),
                },
            ]),
        ));
        assert!(
            state.ask_translation().is_empty(),
            "off until it is asked for"
        );
        assert!(state.translatable());
        let asked = click(&mut state, "lyrics-translate");
        assert_eq!(
            asked,
            vec![Command::Translate {
                track_id: "a".into(),
                lines: vec!["I still see you".into(), String::new(), "OK".into()],
                to: "es".into()
            }]
        );
        assert!(state.ask_translation().is_empty(), "asked once");
        state.apply(Event::Translated {
            track_id: "b".into(),
            to: "es".into(),
            lines: Ok(Some(vec!["otra".into()])),
        });
        assert_eq!(
            state.translated(0, "I still see you"),
            None,
            "an answer for another song is not this one's"
        );
        state.apply(Event::Translated {
            track_id: "a".into(),
            to: "es".into(),
            lines: Ok(Some(vec![
                "Todavía te veo".into(),
                String::new(),
                "OK".into(),
            ])),
        });
        assert_eq!(
            state.translated(0, "I still see you"),
            Some("Todavía te veo")
        );
        assert_eq!(
            (state.translated(1, ""), state.translated(2, "OK")),
            (None, None),
            "a blank line, and one that reads the same, have none"
        );
        click(&mut state, "lyrics-translate");
        assert_eq!(
            state.translated(0, "I still see you"),
            None,
            "turned off, the lines stand alone"
        );
        assert!(
            click(&mut state, "lyrics-translate").is_empty(),
            "turned on again, what was had is kept"
        );
        state.translation = None;
        state.ask_translation();
        state.apply(Event::Translated {
            track_id: "a".into(),
            to: "es".into(),
            lines: Ok(None),
        });
        assert!(
            !state.translatable(),
            "lyrics already in the app's language have nothing to translate"
        );
    }

    #[test]
    fn lyrics_are_asked_once_for_what_plays_and_a_line_seeks_to_itself() {
        let playing = |id: &str, position| PlayerView {
            current: Some(track(id)),
            position,
            duration: 200.0,
            playing: true,
            ..PlayerView::default()
        };
        // Neither their page nor the panel that shows a few of them is on screen.
        let mut state = State {
            panel_open: false,
            ..State::default()
        };
        assert!(
            state
                .show(playing("a", 0.0))
                .iter()
                .all(|command| !matches!(command, Command::Lyrics(_))),
            "not while they are not on screen"
        );
        assert_eq!(
            click(&mut state, "lyrics"),
            vec![Command::Lyrics(track("a"))]
        );
        assert!(state.lyrics_open(), "they take the page");
        assert!(state.show(playing("a", 1.0)).is_empty(), "already asked");

        let lines = vec![
            Line {
                words: Vec::new(),
                at_ms: 5_000,
                text: "one".into(),
            },
            Line {
                words: Vec::new(),
                at_ms: 9_000,
                text: "two".into(),
            },
        ];
        state.apply(Event::Lyrics {
            track_id: "other".into(),
            lines: None,
        });
        assert_eq!(
            state.lyrics,
            Some(("a".into(), Lyrics::Loading)),
            "an answer for another track changes nothing"
        );
        state.apply(Event::Lyrics {
            track_id: "a".into(),
            lines: Some(lines),
        });
        assert_eq!((state.active_line(), state.line_to_reveal()), (None, None));
        state.show(playing("a", 9.5));
        assert_eq!(state.line_to_reveal().as_deref(), Some("lyric:1"));
        assert_eq!(state.line_to_reveal(), None, "once for each line");
        assert_eq!(click(&mut state, "lyric:0"), vec![Command::Seek(5.0)]);

        assert!(
            state
                .show(playing("b", 0.0))
                .contains(&Command::Lyrics(track("b"))),
            "the next track brings its own"
        );
        state.apply(Event::Lyrics {
            track_id: "b".into(),
            lines: None,
        });
        assert_eq!(state.lyrics, Some(("b".into(), Lyrics::Missing)));
        assert!(state.lines().is_empty());

        // Their button leaves them for the page they were opened over, and so does any other page.
        click(&mut state, "lyrics");
        assert_eq!(state.page, Page::Search);
        click(&mut state, "lyrics");
        click(&mut state, "downloads");
        assert_eq!(state.page, Page::Downloads);
        click(&mut state, "back");
        assert!(state.lyrics_open(), "and the way back passes through them");
    }

    #[test]
    fn a_failed_lyrics_lookup_can_be_requested_again_without_duplicate_inflight_work() {
        let mut state = State {
            mobile: true,
            panel_open: false,
            ..without_clips()
        };
        state.show(PlayerView {
            current: Some(track("a")),
            ..PlayerView::default()
        });
        assert!(click(&mut state, "mobile-playing").contains(&Command::Lyrics(track("a"))));
        assert!(
            click(&mut state, "retry-lyrics").is_empty(),
            "an in-flight lookup is already working"
        );
        state.apply(Event::Lyrics {
            track_id: "a".into(),
            lines: None,
        });
        assert_eq!(
            click(&mut state, "retry-lyrics"),
            vec![Command::Lyrics(track("a"))],
            "a failed lookup must not poison this song for the rest of its playback"
        );
        assert_eq!(state.lyrics, Some(("a".into(), Lyrics::Loading)));
    }

    #[test]
    fn lyric_provider_failures_honor_cooldown_and_plain_results_never_seek() {
        let mut state = State {
            mobile: true,
            panel_open: false,
            ..without_clips()
        };
        state.show(PlayerView {
            current: Some(track("a")),
            position: 30.0,
            ..PlayerView::default()
        });
        click(&mut state, "lyrics");
        state.apply(Event::LyricsFailed {
            track_id: "old".into(),
            message: "rate limited".into(),
            retry_after: Duration::from_secs(60),
        });
        assert_eq!(
            state.lyrics,
            Some(("a".into(), Lyrics::Loading)),
            "unrelated errors are ignored"
        );
        state.apply(Event::LyricsFailed {
            track_id: "a".into(),
            message: "rate limited".into(),
            retry_after: Duration::from_secs(60),
        });
        assert!(
            matches!(&state.lyrics, Some((_, Lyrics::Failed { message, .. })) if message == "rate limited")
        );
        assert!(
            click(&mut state, "retry-lyrics").is_empty(),
            "respect the provider's Retry-After"
        );
        if let Some((_, Lyrics::Failed { retry_at, .. })) = &mut state.lyrics {
            *retry_at = Instant::now() - Duration::from_secs(1);
        }
        assert_eq!(
            click(&mut state, "retry-lyrics"),
            vec![Command::Lyrics(track("a"))]
        );
        state.apply(Event::LyricsPlain {
            track_id: "old".into(),
            lines: vec!["stale".into()],
            source: "Test".into(),
        });
        assert!(state.plain_lyrics().is_empty());
        state.apply(Event::LyricsPlain {
            track_id: "a".into(),
            lines: vec!["First line".into(), "Second line".into()],
            source: "Test".into(),
        });
        assert_eq!(state.plain_lyrics(), ["First line", "Second line"]);
        assert!(
            state.lines().is_empty()
                && state.active_line().is_none()
                && state.line_to_reveal().is_none()
        );
        assert!(
            click(&mut state, "lyric:0").is_empty(),
            "plain words have no seek time"
        );
    }

    #[test]
    fn late_lyrics_failures_cannot_erase_words_already_loaded_for_the_returned_track() {
        let mut state = State {
            mobile: true,
            panel_open: false,
            ..without_clips()
        };
        state.show(PlayerView {
            current: Some(track("a")),
            ..PlayerView::default()
        });
        click(&mut state, "lyrics");
        let lines = vec![Line {
            words: Vec::new(),
            at_ms: 1000,
            text: "Available words".into(),
        }];
        state.apply(Event::Lyrics {
            track_id: "a".into(),
            lines: Some(lines.clone()),
        });
        // A→B→A can leave an older request for A in flight. Its failure is not newer knowledge.
        state.apply(Event::LyricsFailed {
            track_id: "a".into(),
            message: "late timeout".into(),
            retry_after: Duration::ZERO,
        });
        state.apply(Event::Lyrics {
            track_id: "a".into(),
            lines: None,
        });
        assert_eq!(state.lines(), lines);
        state.apply(Event::LyricsPlain {
            track_id: "a".into(),
            lines: vec!["untimed".into()],
            source: "Test".into(),
        });
        assert_eq!(
            state.lines(),
            lines,
            "a late plain result cannot downgrade synchronized words"
        );
    }

    #[test]
    fn shuffle_turned_on_or_off_is_kept_in_the_settings() {
        let mut state = State::default();
        state.show(PlayerView {
            shuffle: true,
            ..PlayerView::default()
        });
        assert!(state.settings.shuffle);
        state.show(PlayerView::default());
        assert!(!state.settings.shuffle);
    }

    #[test]
    fn a_page_steps_the_shuffle_and_plays_from_its_top_until_shuffled() {
        let mut state = State {
            page: Page::Album(album("lp", None)),
            ..State::default()
        };
        assert_eq!(click(&mut state, "page-shuffle"), vec![Command::Shuffle]);
        assert!(
            matches!(click(&mut state, "page-play").as_slice(), [Command::PlayList { tracks, index: 0 }] if tracks.len() == 2)
        );
        state.show(PlayerView {
            shuffle: true,
            ..PlayerView::default()
        });
        assert!(
            matches!(click(&mut state, "page-play").as_slice(), [Command::PlayList { index, .. }] if *index < 2)
        );
    }

    #[test]
    fn a_cover_is_asked_for_large_where_its_address_names_a_size() {
        assert_eq!(
            large_cover("https://lh3.example/abc=w120-h120-l90-rj"),
            "https://lh3.example/abc=w1200-h1200-l90-rj"
        );
        assert_eq!(
            cover_at("https://lh3.example/abc=w60-h60", 544),
            "https://lh3.example/abc=w544-h544"
        );
        assert_eq!(
            cover_at("https://yt3.example/abc=s88-c-k-no-rj", 544),
            "https://yt3.example/abc=s544-c-k-no-rj"
        );
        assert_eq!(
            cover_at("https://lh3.example/abc=w540-h225-p", 1080),
            "https://lh3.example/abc=w1080-h450-p",
            "a banner keeps its shape"
        );
        assert_eq!(
            cover_at("https://lh3.example/abc=w2880-h1200-p", 544),
            "https://lh3.example/abc=w2880-h1200-p",
            "never smaller"
        );
        let others = [
            "https://i.ytimg.com/vi/x/hqdefault.jpg",
            "https://i.ytimg.com/vi/x/sddefault.jpg?sqp=a&rs=w12-h3",
            "https://img/a",
            "https://x/=w-h1",
            "https://x/=w12",
            "https://x/=sz",
            "https://x/a=w9-h9/b",
            "",
        ];
        for other in others {
            assert_eq!(cover_at(other, 544), other);
        }
        let mut state = without_clips();
        let mut track = track("a");
        track.artwork_url = Some("https://lh3.example/a=w120-h120-rj".into());
        let asked = covers(state.show(PlayerView {
            current: Some(track),
            ..PlayerView::default()
        }));
        assert_eq!(asked.len(), 2, "the row's size and the panel's: {asked:?}");
    }

    #[test]
    fn a_new_track_asks_for_its_cover_once() {
        let mut state = without_clips();
        assert_eq!(
            covers(state.show(playing("a"))),
            vec![Command::FetchArtwork("https://img/a".into())]
        );
        assert!(
            state.show(playing("a")).is_empty(),
            "the same track again is only a position"
        );
        assert_eq!(state.current(), Some(&track("a")));
    }

    #[test]
    fn the_activity_panel_takes_the_queues_place_on_the_right_panel() {
        let mut state = State::default();
        click(&mut state, "queue");
        click(&mut state, "activity");
        assert!(
            state.panel_open && state.activity_open && !state.queue_open,
            "activity opens in the queue's place"
        );
        assert!(!state.shows_playing(), "what plays gives way to it");
        click(&mut state, "queue");
        assert!(
            state.queue_open && !state.activity_open,
            "the queue closes the activity"
        );
        click(&mut state, "activity");
        assert!(state.activity_open && !state.queue_open);
        click(&mut state, "activity");
        assert!(
            !state.panel_open && !state.activity_open && !state.queue_open,
            "shut again by its own button"
        );
    }

    #[test]
    fn the_queue_fetches_its_covers_only_while_it_is_open() {
        let mut state = without_clips();
        let view = PlayerView {
            upcoming: vec![track("b"), track("c")],
            ..playing("a")
        };
        // The panel of what plays shows what comes next, and no further.
        assert_eq!(
            covers(state.show(view.clone())),
            vec![
                Command::FetchArtwork("https://img/a".into()),
                Command::FetchArtwork("https://img/b".into())
            ]
        );
        let opened = click(&mut state, "queue");
        assert_eq!(opened, vec![Command::FetchArtwork("https://img/c".into())]);
        assert!(state.show(view).is_empty(), "nothing is asked for twice");
        click(&mut state, "queue");
        assert!(!state.queue_open);
    }

    #[test]
    fn the_equalizer_sliders_set_whole_decibels() {
        let mut state = State::default();
        let slide = |id: &str, fraction| UiAction::SliderChanged {
            id: id.into(),
            fraction,
            committed: false,
        };
        let mut expected = EqualizerValues::FLAT;
        expected.bands_db[5] = 6.0;
        assert_eq!(
            state.update(&slide("equalizer:5", 0.76)),
            vec![Command::Equalizer(expected)]
        );
        expected.preamp_db = -12.0;
        assert_eq!(
            state.update(&slide("equalizer:preamp", 0.0)),
            vec![Command::Equalizer(expected)]
        );
        assert!(
            state.update(&slide("equalizer:42", 1.0)).is_empty(),
            "there is no such band"
        );
        assert_eq!(
            click(&mut state, "equalizer-reset"),
            vec![Command::Equalizer(EqualizerValues::FLAT)]
        );
        click(&mut state, "equalizer");
        assert!(state.equalizer_open);
        click(&mut state, "equalizer-close");
        assert!(!state.equalizer_open);
        // A phone opens it as a page, and back leaves it.
        let mut phone = State {
            mobile: true,
            ..State::default()
        };
        click(&mut phone, "equalizer");
        assert_eq!(
            (phone.page.clone(), phone.equalizer_open),
            (Page::Equalizer, false)
        );
        click(&mut phone, "back");
        assert_ne!(phone.page, Page::Equalizer);
    }

    #[test]
    fn a_preset_sets_every_band_and_moving_one_makes_it_custom() {
        let mut state = State::default();
        state.equalizer.preamp_db = -2.0;
        assert_eq!(equalizer_preset(state.equalizer), Some(("flat", "Plano")));
        let commands = click(&mut state, "equalizer-preset:bass");
        assert_eq!(state.equalizer.bands_db, EQUALIZER_PRESETS[1].2);
        assert_eq!(state.equalizer.preamp_db, -2.0, "the preamp stays");
        assert_eq!(commands, vec![Command::Equalizer(state.equalizer)]);
        assert_eq!(
            equalizer_preset(state.equalizer).map(|preset| preset.1),
            Some("Más graves")
        );
        state.update(&UiAction::SliderChanged {
            id: "equalizer:9".into(),
            fraction: 1.0,
            committed: true,
        });
        assert_eq!(
            (equalizer_preset(state.equalizer), state.equalizer_band),
            (None, Some(9))
        );
        assert!(click(&mut state, "equalizer-preset:nope").is_empty());
        // Each preset is a different curve, in whole decibels within the range.
        for (index, (_, _, bands)) in EQUALIZER_PRESETS.iter().enumerate() {
            assert!(bands
                .iter()
                .all(|gain| gain.fract() == 0.0 && gain.abs() <= EQUALIZER_DB));
            assert!(EQUALIZER_PRESETS[..index]
                .iter()
                .all(|other| other.2 != *bands));
        }
    }

    #[test]
    fn the_equalizer_survives_being_written_down() {
        let mut values = EqualizerValues::FLAT;
        values.preamp_db = -3.0;
        values.bands_db[9] = 12.0;
        assert_eq!(equalizer_from(&equalizer_text(values)), Some(values));
        for broken in [
            "",
            "1,2,3",
            "0,0,0,0,0,0,0,0,0,0,x",
            "NaN,0,0,0,0,0,0,0,0,0,0",
        ] {
            assert_eq!(equalizer_from(broken), None, "{broken:?} is not a setting");
        }
    }

    #[test]
    fn the_seek_bar_previews_while_dragged_and_seeks_on_release() {
        let mut state = State::default();
        let drag = |fraction, committed| UiAction::SliderChanged {
            id: "seek".into(),
            fraction,
            committed,
        };
        assert!(
            state.update(&drag(0.5, true)).is_empty(),
            "nothing to seek in"
        );
        state.show(playing("a"));
        assert!(state.update(&drag(0.5, false)).is_empty());
        assert_eq!(state.progress(), 0.5);
        state.show(PlayerView {
            position: 10.0,
            ..playing("a")
        });
        assert_eq!(state.progress(), 0.5, "the thumb stays under the pointer");
        assert_eq!(state.update(&drag(0.25, true)), vec![Command::Seek(50.0)]);
        assert_eq!(state.progress(), 0.25);
    }

    #[test]
    fn the_clock_reads_like_a_player() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(59.9), "0:59");
        assert_eq!(clock(291.0), "4:51");
        assert_eq!(clock(-3.0), "0:00");
        assert_eq!(clock(f64::NAN), "0:00");
    }

    #[test]
    fn a_long_session_lets_its_oldest_covers_go_but_keeps_what_plays() {
        let mut state = State::default();
        let cover = |index: usize| format!("https://covers/{index}");
        state.show(PlayerView {
            current: Some(Track {
                artwork_url: Some(cover(0)),
                ..track("a")
            }),
            ..PlayerView::default()
        });
        // A followed artist's face, asked for once at start, is the library's to keep.
        state.collection.kept.push(Entry::Artist(ArtistRef {
            id: "artist".into(),
            name: "Artist".into(),
            subscribers: None,
            artwork_url: Some(cover(1)),
        }));
        for index in 0..ARTWORK_KEPT + 3 {
            state.covers.insert(cover(index));
            let image = RasterImage::new(
                format!("{index:064x}"),
                RasterImageFormat::Png,
                1,
                "AA==".into(),
                "Portada",
            )
            .unwrap();
            state.apply(Event::Artwork {
                url: cover(index),
                image,
                tint: None,
                size: None,
            });
        }
        assert_eq!(state.artwork.len(), ARTWORK_KEPT);
        assert!(
            state.artwork.contains_key(&cover(0)),
            "the cover of what plays stays"
        );
        assert!(
            state.artwork.contains_key(&cover(1)),
            "and so does the library's"
        );
        assert!(!state.artwork.contains_key(&cover(2)) && !state.artwork.contains_key(&cover(3)));
        assert!(
            !state.covers.contains(&cover(2)),
            "and may be asked for again"
        );
        assert!(state.artwork.contains_key(&cover(ARTWORK_KEPT + 2)));
    }

    #[test]
    fn a_cover_asked_for_again_is_kept_over_older_ones_no_page_wants() {
        let mut state = State::default();
        let cover = |index: usize| format!("https://example.com/{index}.jpg");
        let arrive = |state: &mut State, index: usize| {
            state.covers.insert(cover(index));
            let image = RasterImage::new(
                format!("{index:064x}"),
                RasterImageFormat::Png,
                1,
                "AA==".into(),
                "Portada",
            )
            .unwrap();
            state.apply(Event::Artwork {
                url: cover(index),
                image,
                tint: None,
                size: None,
            });
        };
        for index in 0..ARTWORK_KEPT {
            arrive(&mut state, index);
        }
        // A page shows the first cover again: it is in use, so it outlives the ones after it.
        assert!(cover_requests(
            &mut state.covers,
            &mut state.artwork_order,
            std::iter::once(&Some(cover(0)))
        )
        .is_empty());
        arrive(&mut state, ARTWORK_KEPT);
        assert!(
            state.artwork.contains_key(&cover(0)),
            "the cover on screen stays"
        );
        assert!(
            !state.artwork.contains_key(&cover(1)),
            "the oldest no page asked for again goes"
        );
    }

    #[test]
    fn lyric_card_appears_in_place_then_springs_to_each_new_line() {
        let mut state = State {
            motion: true,
            ..State::default()
        };
        let now = Instant::now();
        assert!(
            state.follow_lyric_card(Some(48.0), now),
            "a card that appears is placed"
        );
        assert_eq!(state.lyric_card_offset(now), 48.0);
        assert!(
            !state.follow_lyric_card(Some(48.0), now),
            "nothing to do while the line holds"
        );
        assert!(state.follow_lyric_card(Some(96.0), now));
        assert_eq!(
            state.lyric_card_offset(now),
            48.0,
            "the next line slides in rather than jumps"
        );
        assert!(state.is_sliding(now + Duration::from_millis(100)));
        let later = now + Duration::from_secs(2);
        assert!((state.lyric_card_offset(later) - 96.0).abs() < 0.01 && !state.is_sliding(later));
        assert!(!state.follow_lyric_card(None, later));
        assert!(state.follow_lyric_card(Some(0.0), later));
        assert_eq!(
            state.lyric_card_offset(later),
            0.0,
            "reopened, it is in place at once"
        );
    }

    #[test]
    fn lyric_rows_ripple_out_from_the_line_being_sung_and_settle_in_place() {
        let mut state = State::default();
        state.show(PlayerView {
            current: Some(track("a")),
            position: 10.5,
            ..PlayerView::default()
        });
        state.apply(Event::Lyrics {
            track_id: "a".into(),
            lines: Some(
                (0..20)
                    .map(|index| Line {
                        words: Vec::new(),
                        at_ms: index * 1_000,
                        text: format!("Verse {index}"),
                    })
                    .collect(),
            ),
        });
        assert_eq!(state.active_line(), Some(10));
        state.motion = true;
        let now = Instant::now();
        state.glide_lyrics(80.0, now);
        assert_eq!(
            state.lyric_lag(10, now),
            80.0,
            "every row starts where it was painted"
        );
        let soon = now + Duration::from_millis(200);
        let (sung, near, far) = (
            state.lyric_lag(10, soon),
            state.lyric_lag(12, soon),
            state.lyric_lag(15, soon),
        );
        assert!(
            sung < near && near < far && far < 80.0,
            "the sung line leads: {sung} {near} {far}"
        );
        assert_eq!(
            state.lyric_lag(8, soon),
            near,
            "the ripple spreads both ways"
        );
        assert_eq!(
            state.lyric_lag(19, soon),
            state.lyric_lag(16, soon),
            "and stops spreading a few rows out"
        );
        // A second jump keeps the way still to go and the speed it has.
        state.glide_lyrics(80.0, soon);
        assert!((state.lyric_lag(10, soon) - (sung + 80.0)).abs() < 0.01);
        let later = soon + Duration::from_secs(2);
        assert!(!state.is_sliding(later));
        assert!((0..20).all(|index| state.lyric_lag(index, later) == 0.0));
        state.motion = false;
        state.glide_lyrics(80.0, later);
        assert_eq!(
            state.lyric_lag(10, later),
            0.0,
            "without motion the rows are in place at once"
        );
    }

    #[test]
    fn labels_named_in_constants_are_in_every_catalog() {
        let labels = EQUALIZER_PRESETS
            .iter()
            .map(|preset| preset.1)
            .chain(Quality::ALL.iter().map(|quality| quality.2))
            .chain(VideoQuality::ALL.iter().map(|quality| quality.2));
        for label in labels {
            for language in Language::ALL {
                assert_ne!(
                    crate::i18n::text(language, label.0, None),
                    label.0,
                    "{} lacks {}",
                    language.tag(),
                    label.0
                );
            }
        }
        crate::i18n::set(Language::English);
        assert_eq!(
            (greeting(7), String::from(Quality::ALL[0].2)),
            ("Good morning", "Low".to_owned())
        );
        crate::i18n::set(Language::Spanish);
    }

    #[test]
    fn because_radio_rows_support_playback_like_queue_and_artist_navigation() {
        let mut state = State::default();
        let mut seed = track("seed");
        seed.artist = "Harry Styles".into();
        let mut rec = track("rec");
        rec.artist = "Arctic Monkeys".into();
        rec.artist_id = Some("am-id".into());
        state.because = vec![(seed.clone(), vec![rec.clone()])];

        assert_eq!(state.track_at("because:0:0"), Some(&seed));
        assert_eq!(state.track_at("because:0:1"), Some(&rec));
        assert_eq!(state.track_at("because:0:2"), None);

        assert_eq!(
            click(&mut state, "because:0:0"),
            vec![Command::PlayList {
                tracks: vec![seed.clone(), rec.clone()],
                index: 0
            }]
        );
        assert_eq!(
            click(&mut state, "do:queue:because:0:0"),
            vec![Command::Enqueue(seed.clone())]
        );
        click(&mut state, "do:like:because:0:0");
        assert!(state.is_liked(&seed.id));
        assert_eq!(
            click(&mut state, "do:artist:because:0:1"),
            vec![Command::Open(Target::Artist("am-id".into()))]
        );
    }
}
