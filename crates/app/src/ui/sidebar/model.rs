use surco_engine::{backend::Target, state::{Entry, Filter, LibraryView, Page, Sort, State}};

use super::{entry_subtitle, kept_row_active, playlist_subtitle, text};

pub(super) struct Item {
    pub key: String,
    pub open: String,
    pub title: String,
    pub subtitle: String,
    pub artwork: Option<String>,
    pub icon: Option<&'static str>,
    pub artist: bool,
    pub active: bool,
    pub pinned: bool,
    creator: String,
    play: Option<String>,
}

impl Item {
    fn local(title: String, count: usize, key: String, open: String, active: bool, icon: &'static str) -> Self {
        Self {
            title, subtitle: playlist_subtitle(count), key, open, active, icon: Some(icon),
            artwork: None, creator: String::new(), artist: false, pinned: false,
            // Local collections have no target-based Play action. The page action is safe
            // only when this very collection is open and has tracks.
            play: (active && count > 0).then(|| "page-play".into()),
        }
    }

    pub fn menu(&self) -> Vec<(String, &'static str)> {
        let mut actions = vec![(self.open.clone(), "native-open")];
        if let Some(play) = &self.play {
            actions.push((play.clone(), "common-play"));
        }
        actions.push((format!("pin:{}", self.key), if self.pinned { "native-unpin" } else { "native-pin" }));
        actions
    }
}

pub(super) fn items(state: &State, rail: bool) -> Vec<Item> {
    let collection = &state.collection;
    let local = |key: &str, label, count, page, icon| {
        Item::local(text(label).into(), count, key.into(), key.into(), state.page == page, icon)
    };
    let liked = local("liked", "common-liked-songs", collection.liked.len(), Page::Liked, "heart-fill");
    let mut rows = vec![local("downloads", "common-downloads", state.saved.len(), Page::Downloads, "download")];
    if rail {
        rows.push(local("liked", "common-liked-songs", collection.liked.len(), Page::Liked, "heart-fill"));
        rows.swap(0, 1);
    }
    if rail || matches!(state.filter, Filter::All | Filter::Lists) {
        rows.extend(collection.playlists.iter().enumerate().map(|(index, playlist)| {
            let mut item = Item::local(
                playlist.name.clone(), playlist.tracks.len(), format!("playlist:{}", playlist.id),
                format!("playlist:{index}"), state.page == Page::Playlist(playlist.id), "music",
            );
            item.artwork = playlist.cover().cloned();
            item
        }));
    }
    if !rail {
        rows.push(liked);
    }
    rows.extend(collection.kept.iter().enumerate().filter_map(|(index, entry)| {
        let (kind, id, creator) = match entry {
            Entry::Artist(artist) if rail || matches!(state.filter, Filter::All | Filter::Artists) =>
                ("artist", &artist.id, artist.name.as_str()),
            Entry::Album(album) if rail || matches!(state.filter, Filter::All | Filter::Albums) =>
                ("album", &album.id, album.artist.as_deref().unwrap_or("")),
            _ => return None,
        };
        let open = format!("kept:{index}");
        let active = kept_row_active(entry, &state.page);
        let play = match &state.page {
            Page::Artist(artist) if active => (!artist.songs.is_empty()).then(|| "page-play".into()),
            Page::Album(album) if active => (!album.tracks.is_empty()).then(|| "page-play".into()),
            Page::Loading(Target::Artist(loading)) if kind == "artist" && loading == id => None,
            Page::Loading(Target::Album(loading)) if kind == "album" && loading == id => None,
            _ => Some(format!("tile-play:{open}")),
        };
        Some(Item {
            key: format!("{kind}:{id}"), play, open,
            title: entry.title().into(), subtitle: entry_subtitle(entry), artwork: entry.artwork().clone(),
            creator: creator.into(), icon: None, artist: kind == "artist",
            active, pinned: false,
        })
    }));
    if !rail {
        let query = state.library_search.trim().to_lowercase();
        rows.retain(|item| item.title.to_lowercase().contains(&query));
    }
    rows.sort_by_cached_key(|item| {
        let rank = collection.pinned.iter().position(|key| key == &item.key);
        let title = || item.title.to_lowercase();
        let secondary = match state.settings.library_sort {
            Sort::Alphabetical => (title(), String::new()),
            Sort::Creator => (item.creator.to_lowercase(), title()),
            // The collections are already newest first; there are no cross-collection timestamps.
            Sort::Added => Default::default(),
        };
        (rank.unwrap_or(usize::MAX), secondary)
    });
    for row in &mut rows {
        row.pinned = collection.pinned.contains(&row.key);
    }
    rows
}

pub(super) fn layout(view: LibraryView) -> (f32, usize) {
    match view {
        LibraryView::Compact => (0., 1),
        LibraryView::List => (48., 1),
        LibraryView::Grid => (96., 2),
    }
}
