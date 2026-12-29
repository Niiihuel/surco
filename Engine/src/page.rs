//! What a screen shows: every page of the catalog as sections of items.

use std::collections::HashSet;

use stopify_engine::models::{Category, Item, Kind, LibraryEntry, Section, Sheet, Track};

use crate::lyrics::Words;

/// The songs an artist's page shows.
const TOP: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum What {
    Track = 0,
    Album = 2,
    Artist = 3,
    Playlist = 4,
    Category = 7,
    Line = 9,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Shape {
    Shelf,
    Songs,
    Grid,
    Categories,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub address: String,
    pub name: String,
    pub subtitle: String,
    pub cover: Option<String>,
    /// Of a song: the name of its album, and the addresses of its album and its artist.
    pub detail: String,
    pub album: String,
    pub artist: String,
    pub kind: What,
    pub color: u32,
    pub milliseconds: u64,
    pub enabled: bool,
    pub favorite: bool,
}

#[derive(Debug)]
pub struct Part {
    pub title: String,
    pub shape: Shape,
    pub rows: Vec<Row>,
}

#[derive(Debug, Default)]
pub struct Page {
    pub title: String,
    pub subtitle: String,
    pub detail: String,
    pub description: String,
    pub cover: Option<String>,
    pub saved: bool,
    pub parts: Vec<Part>,
    /// What plays from it, in order.
    pub tracks: Vec<Track>,
}

impl Page {
    pub fn of(parts: Vec<Part>) -> Self {
        Self { parts: parts.into_iter().filter(|part| !part.rows.is_empty()).collect(), ..Self::default() }
    }

    pub fn songs(tracks: Vec<Track>) -> Self {
        Self { parts: vec![Part::songs("", &tracks)], tracks, ..Self::default() }
    }

    pub fn shelves(sections: Vec<Section>) -> Self {
        Self::of(sections.into_iter().map(Part::from).collect())
    }

    /// What of the library has the words in its name or its artist's.
    pub fn found_in_library(words: &str, entries: Vec<LibraryEntry>, songs: Vec<Track>) -> Self {
        let words = words.to_lowercase();
        let has = |name: &str, other: &str| [name, other].iter().any(|text| text.to_lowercase().contains(&words));
        let items = entries.into_iter().map(|entry| entry.item).filter(|item| has(&item.name, &item.subtitle));
        let songs: Vec<_> = songs.into_iter().filter(|track| has(&track.name, &track.artist)).collect();
        let mut page = Self::found(items.collect());
        if !songs.is_empty() {
            page.parts.insert(0, Part::songs("Songs", &songs));
        }
        Self { tracks: songs, ..page }
    }

    /// What was found, by kind, with the songs first.
    pub fn found(items: Vec<Item>) -> Self {
        let of = |kind| items.iter().filter(|item| item.kind == kind).cloned().map(Row::from).collect::<Vec<_>>();
        let shelf = |title: &str, kind| Part { title: title.into(), shape: Shape::Shelf, rows: of(kind) };
        let songs = Part { title: "Songs".into(), shape: Shape::Songs, rows: of(Kind::Track) };
        Self {
            tracks: items.iter().filter_map(|item| item.track.clone()).collect(),
            ..Self::of(vec![
                songs,
                shelf("Artists", Kind::Artist),
                shelf("Albums", Kind::Album),
                shelf("Playlists", Kind::Playlist),
            ])
        }
    }

    pub fn categories(categories: Vec<Category>) -> Self {
        let rows = categories.into_iter().map(|category| Row {
            color: category.color,
            ..Row::new(category.uri, category.name, String::new(), category.cover_url, What::Category)
        });
        Self::of(vec![Part { title: "Browse Categories".into(), shape: Shape::Categories, rows: rows.collect() }])
    }

    /// The artists to choose from, and the genres that they can be cut down to.
    pub fn artists(artists: Vec<Item>, genres: Vec<(String, String)>) -> Self {
        let genre = |(id, name)| Row::new(format!("artists:{id}"), name, String::new(), None, What::Category);
        Self::of(vec![
            Part { title: String::new(), shape: Shape::Grid, rows: artists.into_iter().map(Row::from).collect() },
            Part { title: String::new(), shape: Shape::Categories, rows: genres.into_iter().map(genre).collect() },
        ])
    }

    pub fn covers(items: Vec<Item>) -> Self {
        Self::of(vec![Part { title: String::new(), shape: Shape::Grid, rows: items.into_iter().map(Row::from).collect() }])
    }

    /// The offline local music page: albums, artists and songs, with songs ready to play in order.
    pub fn local(albums: Vec<Item>, artists: Vec<Item>, tracks: Vec<Track>) -> Self {
        Self {
            tracks: tracks.clone(),
            ..Self::of(vec![
                Part::shelf("Albums", albums),
                Part::shelf("Artists", artists),
                Part::songs("Songs", &tracks),
            ])
        }
    }

    /// The library, the last added first, or only one kind of it.
    pub fn library(mut entries: Vec<LibraryEntry>, only: Option<Kind>) -> Self {
        entries.retain(|entry| only.is_none_or(|kind| entry.item.kind == kind));
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.added_at));
        let title = if only.is_none() { "Recently Added" } else { "" };
        let rows = entries.into_iter().map(|entry| Row { enabled: entry.editable, ..entry.item.into() }).collect();
        Self::of(vec![Part { title: title.into(), shape: Shape::Grid, rows }])
    }

    /// The radios of what plays, and of the artists that were heard or that Home shows, each once.
    pub fn radio(now: Option<Track>, history: &[Track], home: &[Section]) -> Self {
        let station = |seed: &str, name: &str, subtitle: &str, cover: Option<String>| {
            Row::new(format!("radio:{seed}"), format!("{name} Radio"), subtitle.into(), cover, What::Playlist)
        };
        let by = |track: &Track| {
            let name = track.artist.split(',').next()?.trim();
            Some(station(track.artist_uri.as_ref()?, name, "Artist", track.cover_url.clone()))
        };
        let playing = now.map(|track| {
            let song = station(&track.uri, &track.name, &track.artist, track.cover_url.clone());
            std::iter::once(song).chain(by(&track)).collect()
        });
        let shown = home.iter().flat_map(|section| &section.items).filter(|item| item.kind == Kind::Artist);
        let shown = shown.map(|item| station(&item.uri, &item.name, "Artist", item.cover_url.clone()));
        let mut seen = HashSet::new();
        let artists = shown.chain(history.iter().filter_map(by)).filter(|row| seen.insert(row.address.clone()));
        Self::of(vec![
            Part { title: "From What Plays".into(), shape: Shape::Shelf, rows: playing.unwrap_or_default() },
            Part { title: "Artists".into(), shape: Shape::Grid, rows: artists.collect() },
        ])
    }

    /// `detail` says whether its lines have a time, and that of a line when each of its words is sung: where it
    /// starts and ends, in milliseconds, and its bytes. `subtitle` is who wrote it, and that of a line its translation.
    /// `description` says whether they can be translated to `language`, and are not.
    pub fn lyrics(words: Words, language: &str) -> Self {
        let translatable = words.translatable(language);
        let rows = words.lines.into_iter().map(|line| {
            let times = line.words.iter().map(|word| format!("{} {} {}", word.start, word.end, word.text.len()));
            Row {
                milliseconds: line.start,
                detail: times.collect::<Vec<_>>().join(" "),
                ..Row::new(String::new(), line.text, line.translation, None, What::Line)
            }
        });
        let parts = vec![Part { title: String::new(), shape: Shape::Songs, rows: rows.collect() }];
        Self {
            subtitle: words.writers.join(", "),
            detail: if words.synced { "synced".into() } else { String::new() },
            description: if translatable { "translatable".into() } else { String::new() },
            ..Self::of(parts)
        }
    }
}

impl Part {
    pub fn songs(title: &str, tracks: &[Track]) -> Self {
        Self { title: title.into(), shape: Shape::Songs, rows: tracks.iter().cloned().map(Row::from).collect() }
    }

    pub fn shelf(title: &str, items: Vec<Item>) -> Self {
        Self { title: title.into(), shape: Shape::Shelf, rows: items.into_iter().map(Row::from).collect() }
    }
}

impl From<Sheet> for Page {
    fn from(sheet: Sheet) -> Self {
        // An artist has shelves too, and more songs than are worth a list.
        let songs = if sheet.sections.is_empty() {
            Part::songs("", &sheet.tracks)
        } else {
            Part::songs("Top Songs", &sheet.tracks[..sheet.tracks.len().min(TOP)])
        };
        Self {
            title: sheet.name,
            subtitle: sheet.owner,
            detail: sheet.detail,
            description: sheet.description.unwrap_or_default(),
            cover: sheet.cover_url,
            tracks: sheet.tracks,
            ..Self::of(std::iter::once(songs).chain(sheet.sections.into_iter().map(Part::from)).collect())
        }
    }
}

impl From<Section> for Part {
    fn from(section: Section) -> Self {
        Self::shelf(&section.title, section.items)
    }
}

impl Row {
    pub fn new(address: String, name: String, subtitle: String, cover: Option<String>, kind: What) -> Self {
        Self {
            address,
            name,
            subtitle,
            cover,
            detail: String::new(),
            album: String::new(),
            artist: String::new(),
            kind,
            color: 0,
            milliseconds: 0,
            enabled: true,
            favorite: false,
        }
    }
}

impl From<Track> for Row {
    fn from(track: Track) -> Self {
        Self {
            detail: track.album,
            album: track.album_uri.unwrap_or_default(),
            artist: track.artist_uri.unwrap_or_default(),
            milliseconds: track.duration_ms,
            enabled: track.playable,
            ..Self::new(track.uri, track.name, track.artist, track.cover_url, What::Track)
        }
    }
}

impl From<Item> for Row {
    fn from(item: Item) -> Self {
        let kind = match item.kind {
            Kind::Track => What::Track,
            Kind::Album => What::Album,
            Kind::Artist => What::Artist,
            Kind::Playlist => What::Playlist,
        };
        let song = item.track.map(Self::from);
        let own = Self::new(item.uri, item.name, item.subtitle, item.cover_url, kind);
        match song {
            Some(song) => Self { address: own.address, name: own.name, cover: own.cover, kind, ..song },
            None => own,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(uri: &str, kind: Kind) -> Item {
        Item {
            uri: uri.into(),
            name: uri.into(),
            subtitle: String::new(),
            cover_url: None,
            kind,
            track: (kind == Kind::Track).then(|| Track { uri: uri.into(), ..Track::default() }),
        }
    }

    #[test]
    fn what_was_found_goes_by_kind_and_its_songs_play() {
        let page = Page::found(vec![item("a", Kind::Album), item("b", Kind::Track), item("c", Kind::Track)]);
        let titles: Vec<_> = page.parts.iter().map(|part| (part.title.as_str(), part.rows.len())).collect();
        assert_eq!(titles, [("Songs", 2), ("Albums", 1)]);
        assert_eq!(page.tracks.iter().map(|track| track.uri.as_str()).collect::<Vec<_>>(), ["b", "c"]);
    }

    #[test]
    fn the_library_begins_with_the_last_added() {
        let entry = |uri, kind, added_at| LibraryEntry { item: item(uri, kind), editable: false, added_at };
        let all = || vec![entry("old", Kind::Album, 1), entry("new", Kind::Playlist, 5)];
        let names = |page: Page| page.parts.into_iter().flat_map(|part| part.rows).map(|row| row.address).collect::<Vec<_>>();
        assert_eq!(names(Page::library(all(), None)), ["new", "old"]);
        assert_eq!(names(Page::library(all(), Some(Kind::Album))), ["old"]);
    }

    #[test]
    fn the_library_finds_by_name_and_artist_whatever_the_case() {
        let song = |name: &str, artist: &str| Track { name: name.into(), artist: artist.into(), ..Track::default() };
        let songs = vec![song("Apocalypse", "Cigarettes After Sex"), song("Soñé", "Zoé")];
        let names = |words| {
            let page = Page::found_in_library(words, Vec::new(), songs.clone());
            page.tracks.into_iter().map(|track| track.name).collect::<Vec<_>>()
        };
        assert_eq!(names("APOCA"), ["Apocalypse"]);
        assert_eq!(names("zoé"), ["Soñé"]);
        assert!(names("nothing").is_empty());
    }

    #[test]
    fn each_artist_has_one_radio() {
        let track = Track { uri: "t".into(), artist: "Ana, Luis".into(), artist_uri: Some("x".into()), ..Track::default() };
        let page = Page::radio(Some(track.clone()), &[track.clone(), track], &[]);
        assert_eq!(page.parts[0].rows.iter().map(|row| row.address.as_str()).collect::<Vec<_>>(), ["radio:t", "radio:x"]);
        assert_eq!(page.parts[1].rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(), ["Ana Radio"]);
    }

    #[test]
    fn local_page_groups_albums_artists_and_playable_songs() {
        let album = item("local:album:1", Kind::Album);
        let artist = item("local:artist:1", Kind::Artist);
        let track = Track { uri: "local:track:1".into(), name: "Dawn".into(), playable: true, ..Track::default() };
        let page = Page::local(vec![album], vec![artist], vec![track]);
        let titles: Vec<_> = page.parts.iter().map(|part| part.title.as_str()).collect();
        assert_eq!(titles, ["Albums", "Artists", "Songs"]);
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.tracks[0].uri, "local:track:1");
    }
}
