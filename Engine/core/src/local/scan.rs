//! File selection, rescans and removal share one index. Playlist entries can
//! name audio only after it has passed the ordinary local library import.
#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{
    Engine, Error, Library, LocalTrack, Playlist, Result, canonical_string, collect_music_files, m3u, modified_ms,
    now_ms, offline::Pending, probe_file,
};

pub(crate) struct Files {
    pub(super) root: PathBuf,
    changes: Mutex<()>,
}

impl Files {
    pub(crate) fn new(root: &Path) -> Self {
        Self { root: fs::canonicalize(root).unwrap_or_else(|_| root.to_owned()), changes: Mutex::default() }
    }
}

impl LocalTrack {
    pub(super) fn unchanged(&self, meta: &fs::Metadata) -> bool {
        meta.is_file() && self.size > 0 && meta.len() == self.size && modified_ms(meta) == self.modified_ms
    }
}

impl Engine {
    pub(super) fn local_change(&self) -> MutexGuard<'_, ()> {
        self.local_files.changes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Leave favorites and the lazy recording index to be rebuilt at commit.
    pub(super) fn local_snapshot(&self) -> Library {
        self.store.read(|saved| Library {
            roots: saved.local.roots.clone(),
            tracks: saved.local.tracks.clone(),
            playlists: saved.local.playlists.clone(),
            excluded: saved.local.excluded.clone(),
            ..Library::default()
        })
    }

    /// Only the app's own directories may be written or cleaned up. A symlink
    /// pointing into an external library must never confer ownership of it.
    pub(super) fn local_dirs(&self) -> Result<[PathBuf; 2]> {
        let dirs = [self.managed_local_dir(), self.offline_dir()];
        for dir in &dirs {
            match fs::symlink_metadata(dir) {
                Ok(meta) if meta.is_dir() && fs::canonicalize(dir)? == *dir => {}
                Ok(_) => return Err(Error::Data("Invalid local music folder".into())),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(dirs)
    }

    /// Imports explicitly chosen files and folders. The count is of new
    /// recordings, so adding a playlist of existing songs returns zero.
    pub fn import_local(&self, paths: &[PathBuf]) -> Result<usize> {
        self.scan_local(Some(paths))
    }

    /// Refreshes watched roots and both private music directories.
    /// Returns the total number of songs in the resulting library.
    pub fn rescan_local(&self) -> Result<usize> {
        self.scan_local(None)
    }

    fn scan_local(&self, selection: Option<&[PathBuf]>) -> Result<usize> {
        let _guard = self.local_change();
        let mut library = self.local_snapshot();
        let managed = self.local_dirs()?;
        let mut files = Vec::new();
        if let Some(paths) = selection {
            for path in paths.iter().filter(|p| p.exists()) {
                collect_music_files(path, &mut files);
                let root = canonical_string(path);
                if !managed.iter().any(|dir| Path::new(&root).starts_with(dir)) && !library.roots.contains(&root) {
                    library.roots.push(root);
                }
            }
            if files.is_empty() {
                return Err(Error::Data("No supported audio files found there".into()));
            }
        } else {
            library.roots.retain(|root| Path::new(root).exists());
            for root in &library.roots {
                collect_music_files(Path::new(root), &mut files);
            }
            for dir in &managed {
                collect_music_files(dir, &mut files);
            }
        }

        let mut tracks = std::mem::take(&mut library.tracks);
        let before = tracks.len();
        let mut by_path: HashMap<_, _> = tracks.iter().enumerate().map(|(i, entry)| (entry.path.clone(), i)).collect();
        // Once copied, the original may still appear in a watched folder.
        let mut copied = HashSet::new();
        for (i, entry) in tracks.iter().enumerate() {
            if let Some(origin) = &entry.origin {
                if fs::symlink_metadata(&entry.path).is_ok_and(|meta| entry.unchanged(&meta)) {
                    copied.insert(origin.clone());
                } else {
                    // Repair the same row (and retain favorites) if the user
                    // reimports the source after removing a private copy.
                    by_path.remove(&entry.path);
                    by_path.insert(origin.clone(), i);
                }
            }
        }
        let mut playlists = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut indexed = HashSet::new();
        let covers = self.covers_dir();
        let now = now_ms();
        for file in files {
            let path = canonical_string(&file);
            if selection.is_some() {
                library.excluded.remove(&path);
            } else if library.excluded.contains(&path) {
                continue;
            }
            if m3u::is_playlist(&file) {
                playlists.insert(path);
                continue;
            }
            if !seen.insert(path.clone()) || copied.contains(&path) {
                continue;
            }
            let Ok(meta) = fs::metadata(&file) else { continue };
            let previous = by_path.get(&path).copied();
            if let Some(i) = previous
                && tracks[i].path == path
                && tracks[i].unchanged(&meta)
            {
                indexed.insert(i);
                continue;
            }
            let added_at = previous.map_or(now, |i| tracks[i].added_at);
            if let Some(entry) = probe_file(&file, &covers, added_at) {
                if let Some(i) = previous {
                    tracks[i] = entry;
                    indexed.insert(i);
                } else {
                    indexed.insert(tracks.len());
                    by_path.insert(path, tracks.len());
                    tracks.push(entry);
                }
            }
        }
        let added = tracks.len() - before;
        if selection.is_none() {
            tracks = tracks.into_iter().enumerate().filter_map(|(i, e)| indexed.contains(&i).then_some(e)).collect();
        }
        let lists = Playlist::read_all(&mut playlists, &tracks, &library.playlists);
        if selection.is_some() {
            if indexed.is_empty() && copied.is_disjoint(&seen) && lists.is_empty() {
                let reason = if playlists.is_empty() {
                    "No supported audio files found there"
                } else {
                    "Import the playlist with its audio files or add their folder first."
                };
                return Err(Error::Data(reason.into()));
            }
            library.playlists.retain(|list| {
                !playlists.contains(&list.path) && !list.origin.as_ref().is_some_and(|path| playlists.contains(path))
            });
        } else {
            library.playlists.clear();
        }
        library.playlists.extend(lists);
        library.tracks = tracks;
        let count = library.tracks.len();
        self.store.replace_local(library)?;
        self.downloads.send_modify(|_| {});
        Ok(if selection.is_some() { added } else { count })
    }

    /// Removing a playlist never removes its songs. Removing an imported song
    /// only deletes audio held in one of Surco's private directories.
    pub fn remove_local(&self, uri: &str) -> Result<()> {
        let _guard = self.local_change();
        let mut library = self.local_snapshot();
        let managed = self.local_dirs()?;
        let mut removed = Vec::new();
        let mut ids = HashSet::new();
        library.tracks.retain(|entry| {
            let matches = entry.track.uri == uri
                || entry.track.album_uri.as_deref() == Some(uri)
                || entry.track.artist_uri.as_deref() == Some(uri);
            if matches {
                ids.insert(entry.track.id.clone());
                removed.push(entry.path.clone());
                if let Some(origin) = &entry.origin {
                    library.excluded.insert(origin.clone());
                    library.roots.retain(|root| root != origin);
                }
            }
            !matches
        });
        let mut pending = Pending::default();
        for mut list in std::mem::take(&mut library.playlists) {
            if list.uri() == uri {
                removed.push(list.path);
                if let Some(origin) = list.origin {
                    library.roots.retain(|root| root != &origin);
                    library.excluded.insert(origin);
                }
                continue;
            }
            let previous = list.ids.len();
            list.ids.retain(|id| !ids.contains(id));
            if previous != list.ids.len() && Path::new(&list.path).parent() == Some(&managed[1]) {
                if list.ids.is_empty() {
                    removed.push(list.path);
                    continue;
                }
                pending.write_list(&list, &library, &managed)?;
            }
            if !list.ids.is_empty() {
                library.playlists.push(list);
            }
        }
        let mut erase = Vec::new();
        for path in removed {
            library.roots.retain(|root| root != &path);
            let file = Path::new(&path);
            if managed.iter().any(|dir| file.starts_with(dir)) && fs::canonicalize(file).is_ok_and(|p| p == file) {
                erase.push(path);
            } else {
                library.excluded.insert(path);
            }
        }
        self.store.replace_local(library)?;
        pending.commit();
        for path in erase {
            let _ = fs::remove_file(path);
        }
        self.downloads.send_modify(|_| {});
        Ok(())
    }
}
