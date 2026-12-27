use serde::{Deserialize, Deserializer, Serialize};

/// A song or a podcast episode. The JSON names are the ones the Android app already writes to disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    #[serde(alias = "cover", deserialize_with = "blank_is_none")]
    pub cover_url: Option<String>,
    #[serde(alias = "dur")]
    pub duration_ms: u64,
    #[serde(default = "yes")]
    pub playable: bool,
    #[serde(deserialize_with = "blank_is_none")]
    pub album_uri: Option<String>,
    #[serde(deserialize_with = "blank_is_none")]
    pub artist_uri: Option<String>,
    /// When it was last played, in epoch milliseconds; 0 when unknown.
    pub played_at: u64,
    /// How many times all of Spotify played it, where a page tells.
    #[serde(skip)]
    pub plays: Option<u64>,
}

impl Track {
    pub fn is_episode(&self) -> bool {
        self.uri.starts_with("spotify:episode:")
    }
}

fn yes() -> bool {
    true
}

fn blank_is_none<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(from)?.filter(|text| !text.is_empty()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Track,
    Episode,
    Album,
    Artist,
    Playlist,
    Show,
    Audiobook,
    Folder,
}

/// Anything shown as a card: a search hit, a home shelf entry, a release, a library entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub uri: String,
    pub name: String,
    pub subtitle: String,
    pub cover_url: Option<String>,
    /// A wide picture without words: some playlists have one beside their cover, and what has a video a still of it.
    pub wide_url: Option<String>,
    pub kind: Kind,
    /// The whole song or episode, when that is what the card is.
    pub track: Option<Track>,
}

#[derive(Clone, Debug)]
pub struct Section {
    /// Empty for some that are not [`Look::Shelf`].
    pub title: String,
    pub subtitle: Option<String>,
    pub look: Look,
    pub items: Vec<Item>,
}

/// How Spotify shows a section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Shelf,
    /// Small and low, for what is at hand.
    Tiles,
    /// One large card.
    Feature,
}

/// A mood, a genre or a chart to look for music in.
#[derive(Clone, Debug)]
pub struct Category {
    pub uri: String,
    pub name: String,
    pub cover_url: Option<String>,
    /// `0xRRGGBB`.
    pub color: u32,
}

#[derive(Clone, Debug)]
pub struct Home {
    /// What it can be narrowed to, such as Music or Podcasts: a name, and the id [`crate::Engine::home`] takes.
    pub filters: Vec<(String, String)>,
    pub greeting: String,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug)]
pub struct Album {
    pub uri: String,
    pub name: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub year: Option<u64>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug)]
pub struct Playlist {
    pub uri: String,
    pub name: String,
    pub owner: String,
    /// `spotify:user:` and the owner's id.
    pub owner_uri: Option<String>,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    /// Who can add songs, when that is more than its owner.
    pub people: Vec<Person>,
    /// Anybody who has its link can add songs.
    pub open: bool,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Artist {
    pub uri: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub header_url: Option<String>,
    pub monthly_listeners: Option<u64>,
    pub verified: bool,
    pub biography: Option<String>,
    pub top_tracks: Vec<Track>,
    /// Albums, singles and compilations, newest first.
    pub releases: Vec<Item>,
    pub appears_on: Vec<Item>,
    pub related: Vec<Item>,
}

#[derive(Clone, Debug)]
pub struct Show {
    pub uri: String,
    pub name: String,
    pub publisher: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub topics: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct LibraryEntry {
    pub item: Item,
    /// Whose playlist it is, as `spotify:user:` and an id.
    pub owner_uri: Option<String>,
    /// The listener can add songs to it, whoever owns it.
    pub editable: bool,
    pub track_count: u64,
    pub added_at: u64,
    pub pinned: bool,
}

#[derive(Clone, Debug)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub words: String,
}

/// The lines of some lyrics in another language, such as "es", one for each of them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Translation {
    pub language: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Lyrics {
    /// Lines carry their times; otherwise they are plain text.
    pub synced: bool,
    pub lines: Vec<LyricLine>,
    pub translations: Vec<Translation>,
    /// ARGB.
    pub background: i32,
    pub text: i32,
    pub highlight: i32,
    pub provider: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
}
