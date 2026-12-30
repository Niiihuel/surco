//! A local playlist only refers to files the listener has explicitly imported.
//! A repeated entry plays twice but needs just one copy of the recording.
#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Engine, Error, Item, Kind, LocalTrack, Result, Sheet, counted, hash_text, m3u};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Playlist {
    pub path: String,
    /// Keep the address of an imported list when it moves to this device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    pub name: String,
    pub ids: Vec<String>,
}

impl Playlist {
    pub fn uri(&self) -> String {
        format!("local:playlist:{}", hash_text(self.origin.as_ref().unwrap_or(&self.path)))
    }

    /// Build the lookup once per scan, outside the lock on the account store.
    pub fn read_all(paths: &mut BTreeSet<String>, tracks: &[LocalTrack], previous: &[Self]) -> Vec<Self> {
        if paths.is_empty() {
            return Vec::new();
        }
        let mut index = m3u::Index::default();
        for entry in tracks {
            index.insert(&entry.path, &entry.track.id);
            if let Some(origin) = &entry.origin {
                index.insert(origin, &entry.track.id);
            }
        }
        // A private snapshot replaces the source in the library, including
        // while the removable volume is still mounted.
        let mut origins = HashMap::new();
        for list in previous {
            if let Some(origin) = &list.origin {
                if paths.contains(origin) && Path::new(&list.path).is_file() {
                    paths.remove(origin);
                    paths.insert(list.path.clone());
                }
                origins.insert(&list.path, origin);
            }
        }
        paths
            .iter()
            .filter_map(|path| {
                let (name, ids) = index.read(Path::new(path))?;
                let origin = origins.get(path).copied().cloned();
                Some(Self { path: path.clone(), origin, name, ids })
            })
            .collect()
    }
}

impl Engine {
    /// Imported and saved playlists are independent of either service's session.
    pub fn local_playlists(&self) -> Vec<Item> {
        self.store.read(|saved| {
            let library = &saved.local;
            if library.playlists.is_empty() {
                return Vec::new();
            }
            let by_id: HashMap<_, _> = library.tracks.iter().map(|e| (&e.track.id, &e.track)).collect();
            let mut items: Vec<_> = library
                .playlists
                .iter()
                .map(|list| {
                    let cover_url = list.ids.iter().find_map(|id| by_id.get(id)?.cover_url.clone());
                    Item {
                        uri: list.uri(),
                        name: list.name.clone(),
                        subtitle: counted(list.ids.len()),
                        cover_url,
                        kind: Kind::Playlist,
                        track: None,
                        explicit: false,
                    }
                })
                .collect();
            items.sort_by_cached_key(|item| item.name.to_lowercase());
            items
        })
    }

    pub(super) fn local_playlist(&self, address: &str) -> Result<Sheet> {
        self.store.read(|saved| {
            let library = &saved.local;
            let list = library
                .playlists
                .iter()
                .find(|list| list.uri() == address)
                .ok_or_else(|| Error::Data("Local playlist not found".into()))?;
            let by_id: HashMap<_, _> = library.tracks.iter().map(|e| (&e.track.id, &e.track)).collect();
            let tracks: Vec<_> = list.ids.iter().filter_map(|id| by_id.get(id).copied().cloned()).collect();
            Ok(Sheet {
                name: list.name.clone(),
                detail: counted(tracks.len()),
                cover_url: tracks.iter().find_map(|song| song.cover_url.clone()),
                tracks,
                ..Sheet::default()
            })
        })
    }
}
