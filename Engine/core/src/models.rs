use serde::{Deserialize, Deserializer, Serialize};

/// A song. The JSON names are those of the history that is on the disk.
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
    pub explicit: bool,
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
    Album,
    Artist,
    Playlist,
}

/// Anything shown as a card: a search hit, a home shelf entry, a release, a library entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub uri: String,
    pub name: String,
    pub subtitle: String,
    pub cover_url: Option<String>,
    pub kind: Kind,
    /// The whole song, when that is what the card is.
    pub track: Option<Track>,
    pub explicit: bool,
}

/// What some words find.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// What else somebody who writes them may be after, in lower case.
    pub queries: Vec<String>,
    /// The one that Deezer is sure of, and the best songs of that artist as Deezer chooses them.
    pub best: Vec<Item>,
    /// All of it, kind by kind.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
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
pub struct LibraryEntry {
    pub item: Item,
    /// The listener can add songs to it, whoever owns it.
    pub editable: bool,
    pub added_at: u64,
}

#[derive(Clone, Debug)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub words: String,
}

#[derive(Clone, Debug)]
pub struct Lyrics {
    /// Lines carry their times; otherwise they are plain text.
    pub synced: bool,
    pub lines: Vec<LyricLine>,
}

/// Ordered URLs that together form one audio file (a single file URL, or an init segment plus
/// DASH media segments), and the HTTP headers a request to them needs.
#[derive(Clone, Debug)]
pub struct StreamSpec {
    pub urls: Vec<String>,
    pub headers: Vec<(String, String)>,
    /// File extension hint for the decoder (`flac`, `mp3`, `m4a`).
    pub ext: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
}
