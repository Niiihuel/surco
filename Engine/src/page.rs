//! What a screen shows: every page of the catalog as sections of items.

use std::collections::HashSet;

use surco_core::Service;
use surco_core::models::{Category, Found, Item, Kind, LibraryEntry, Profile, Section, Sheet, Track};

use crate::lyrics::Words;

/// The songs an artist's page shows.
const TOP: usize = 10;
/// How many go together as the best of what was found.
const BEST: usize = 40;
/// Among them, how many songs go before each album.
const SONGS: usize = 4;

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
    Mixed,
    Queries,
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
    pub explicit: bool,
    pub offline: bool,
    pub external_file: bool,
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
        let small = words.to_lowercase();
        let has = |item: &Item| [&item.name, &item.subtitle].iter().any(|text| text.to_lowercase().contains(&small));
        let all = songs.into_iter().map(Item::from).chain(entries.into_iter().map(|entry| entry.item));
        Self::found(words, Found { items: all.filter(has).collect(), ..Found::default() })
    }

    /// What was found: the searches that the words could be, the best of all kinds together, and each kind.
    pub fn found(words: &str, found: Found) -> Self {
        let query = |query: String| Row::new(String::new(), query, String::new(), None, What::Category);
        let queries = found.queries.into_iter().map(query).collect();
        let mut seen = HashSet::new();
        let mut items = found.items;
        // A song can be found by its name and by its lyrics.
        items.retain(|item| seen.insert(item.uri.clone()));
        let of = |kind| items.iter().filter(|item| item.kind == kind).cloned().map(Row::from).collect::<Vec<_>>();
        let part = |title: &str, shape, rows| Part { title: title.into(), shape, rows };
        let parts = vec![
            part("", Shape::Queries, queries),
            part("Top Results", Shape::Mixed, best(words, found.best, &items).into_iter().map(Row::from).collect()),
            part("Artists", Shape::Shelf, of(Kind::Artist)),
            part("Albums", Shape::Shelf, of(Kind::Album)),
            part("Songs", Shape::Songs, of(Kind::Track)),
            part("Playlists", Shape::Shelf, of(Kind::Playlist)),
        ];
        Self { tracks: items.iter().filter_map(|item| item.track.clone()).collect(), ..Self::of(parts) }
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

    /// The services, with who is in each one.
    pub fn accounts(accounts: Vec<(Service, bool, Option<Profile>)>) -> Self {
        let rows = accounts.into_iter().map(|(service, inside, profile)| {
            let (who, picture) = profile.filter(|_| inside).map(|who| (who.name, who.avatar_url)).unwrap_or_default();
            let row = Row::new(String::new(), service.name().into(), who, picture, What::Category);
            Row { enabled: inside, ..row }
        });
        Self::of(vec![Part { title: String::new(), shape: Shape::Grid, rows: rows.collect() }])
    }

    pub fn covers(items: Vec<Item>) -> Self {
        Self::of(vec![Part { title: String::new(), shape: Shape::Grid, rows: items.into_iter().map(Row::from).collect() }])
    }

    /// A local playlist opens its own queue. The page's Play button plays all songs.
    pub fn local(playlists: Vec<Item>, albums: Vec<Item>, artists: Vec<Item>, tracks: Vec<Track>) -> Self {
        Self {
            tracks: tracks.clone(),
            ..Self::of(vec![
                Part::shelf("Playlists", playlists),
                Part::shelf("Albums", albums),
                Part::shelf("Artists", artists),
                Part::songs("Songs", &tracks),
            ])
        }
    }

    /// The songs on the disk, after those that are on their way there.
    pub fn downloads(waiting: &[Track], tracks: Vec<Track>) -> Self {
        let mut coming = Part::songs("Downloading", waiting);
        // A song can finish between reading the queue and listing the files.
        let ready: HashSet<_> = tracks.iter().map(|track| &track.uri).collect();
        coming.rows.retain(|row| !ready.contains(&row.address));
        coming.rows.iter_mut().for_each(|row| row.enabled = false);
        let mut here = Part::songs("Available Offline", &tracks);
        here.rows.iter_mut().for_each(|row| row.offline = true);
        let tracks = tracks;
        Self { tracks, ..Self::of(vec![coming, here]) }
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
    /// starts and ends, in milliseconds, and its bytes. The syllables that go on with a word have a plus before them. `subtitle` is who wrote it, and that of a line its translation.
    /// `description` says whether they can be translated to `language`, and are not.
    pub fn lyrics(words: Words, language: &str) -> Self {
        let translatable = words.translatable(language);
        let rows = words.lines.into_iter().map(|line| {
            let times = line.words.iter().flat_map(|word| {
                let sign = |at| if at > 0 { "+" } else { "" };
                word.syllables.iter().enumerate().map(move |(at, (start, end, bytes))| format!("{}{start} {end} {bytes}", sign(at)))
            });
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

/// What was found of every kind, as somebody would look for it: first what Deezer is sure of and who is called so, and then
/// the songs, with an album after some of them and the rest further apart.
fn best(words: &str, sure: Vec<Item>, items: &[Item]) -> Vec<Item> {
    // Without marks, and with a space around each word.
    let plain = |text: &str| {
        let words = text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
        words.fold(String::from(" "), |all, word| all + &word.to_lowercase() + " ")
    };
    let words = plain(words);
    let of = |kind| items.iter().filter(move |item| item.kind == kind);
    // Somebody whose whole name was written, or that the first one begins to be.
    let called = of(Kind::Artist).take(SONGS).enumerate().find(|(at, artist)| {
        let name = plain(&artist.name);
        name != " " && (words.contains(&name) || (*at == 0 && name.starts_with(words.trim_end())))
    });
    let mut order = sure;
    order.extend(called.map(|(_, artist)| artist.clone()));
    let (mut songs, mut albums) = (of(Kind::Track), of(Kind::Album));
    let mut others = of(Kind::Artist).take(SONGS).chain(of(Kind::Playlist).take(SONGS));
    loop {
        let before = order.len();
        for _ in 0..2 {
            order.extend(songs.by_ref().take(SONGS).chain(albums.next()).cloned());
        }
        order.extend(others.next().cloned());
        if order.len() == before {
            break;
        }
    }
    let mut seen = HashSet::new();
    order.retain(|item| seen.insert(item.uri.clone()));
    order.truncate(BEST);
    order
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
    pub fn catalog_song(&self) -> Option<Track> {
        let (_, id) = self.address.split_once(":track:")?;
        Some(Track {
            id: id.into(), uri: self.address.clone(), name: self.name.clone(), artist: self.subtitle.clone(), album: self.detail.clone(),
            cover_url: self.cover.clone(), duration_ms: self.milliseconds, playable: self.enabled, explicit: self.explicit,
            album_uri: (!self.album.is_empty()).then(|| self.album.clone()), artist_uri: (!self.artist.is_empty()).then(|| self.artist.clone()),
            ..Track::default()
        })
    }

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
            explicit: false,
            offline: false,
            external_file: false,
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
            explicit: track.explicit,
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
        let own = Self { explicit: item.explicit, ..Self::new(item.uri, item.name, item.subtitle, item.cover_url, kind) };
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
            explicit: false,
        }
    }

    #[test]
    fn what_was_found_goes_by_kind_and_its_songs_play() {
        let items = vec![item("b", Kind::Track), item("c", Kind::Track), item("b", Kind::Track), item("a", Kind::Album)];
        let page = Page::found("a", Found { queries: vec!["ab".into()], items, ..Found::default() });
        let titles: Vec<_> = page.parts.iter().map(|part| (part.title.as_str(), part.rows.len())).collect();
        assert_eq!(titles, [("", 1), ("Top Results", 3), ("Albums", 1), ("Songs", 2)]);
        assert_eq!(page.tracks.iter().map(|track| track.uri.as_str()).collect::<Vec<_>>(), ["b", "c"]);
    }

    #[test]
    fn the_best_of_what_was_found_begins_with_what_is_called_so_and_has_every_kind() {
        let many = |name: &str, kind, count| (0..count).map(move |at| item(&format!("{name}{at}"), kind)).collect::<Vec<_>>();
        let all = [
            many("song", Kind::Track, 10),
            many("Río Bravo ", Kind::Artist, 2),
            many("album", Kind::Album, 3),
            many("list", Kind::Playlist, 1),
        ]
        .concat();
        let order = |words, sure| best(words, sure, &all).into_iter().map(|item| item.uri).collect::<Vec<_>>();
        let mixed = ["song0", "song1", "song2", "song3", "album0", "song4", "song5", "song6", "song7", "album1"];
        let rest = ["song8", "song9", "album2", "Río Bravo 1", "list0"];
        assert_eq!(order("río bra", Vec::new()), [&["Río Bravo 0"][..], &mixed, &rest].concat());
        // What Deezer is sure of goes before, and only once.
        assert_eq!(order("river", vec![all[4].clone()])[..3], ["song4", "song0", "song1"]);
        // Nobody is called so, and then the second one is, among other words.
        assert_eq!(order("bravo", Vec::new())[10], "Río Bravo 0");
        assert_eq!(order("río  bravo 1: SONG", Vec::new())[..2], ["Río Bravo 1", "song0"]);
        assert!(best("río", Vec::new(), &[]).is_empty());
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
    fn downloads_show_each_song_once_and_all_of_them_play_offline() {
        let song = |id: u32| Track { uri: format!("deezer:track:{id}"), playable: true, ..Track::default() };
        let page = Page::downloads(&[song(1), song(2)], vec![song(2), song(3)]);
        assert_eq!(page.parts.len(), 2);
        assert_eq!(page.parts[0].rows.len(), 1);
        assert!(!page.parts[0].rows[0].enabled);
        assert_eq!(page.parts[0].rows[0].address, "deezer:track:1");
        assert!(page.parts[1].rows.iter().all(|row| row.offline && row.enabled));
        assert_eq!(page.tracks, [song(2), song(3)]);
        assert!(Page::downloads(&[], vec![]).parts.is_empty());
    }

    #[test]
    fn local_page_groups_playlists_albums_artists_and_playable_songs() {
        let playlist = item("local:playlist:1", Kind::Playlist);
        let album = item("local:album:1", Kind::Album);
        let artist = item("local:artist:1", Kind::Artist);
        let track = Track { uri: "local:track:1".into(), name: "Dawn".into(), playable: true, ..Track::default() };
        let page = Page::local(vec![playlist], vec![album], vec![artist], vec![track]);
        let titles: Vec<_> = page.parts.iter().map(|part| part.title.as_str()).collect();
        assert_eq!(titles, ["Playlists", "Albums", "Artists", "Songs"]);
        assert_eq!(page.parts[0].rows[0].kind, What::Playlist);
        assert_eq!(page.parts[0].rows[0].address, "local:playlist:1");
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.tracks[0].uri, "local:track:1");
    }
}
