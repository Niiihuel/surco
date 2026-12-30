//! Save a collection from the listener's imported recordings. Catalog rows
//! provide order and matching metadata only. This module has no network source.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::{
    Engine, Error, Library, LocalTrack, Playlist, Result, Track, hash_text, is_audio_file, m3u, modified_ms, sidecar,
};

/// The local address to open and the number of playable entries in the selection.
#[derive(Debug)]
pub struct SavedMusic {
    pub uri: String,
    pub available: usize,
    pub total: usize,
}

/// Publish a complete file in one rename on the same volume.
fn publish(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let temp = path.with_extension(format!("{:016x}.part", fastrand::u64(..)));
    let mut file = File::create_new(&temp)?;
    let result = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

/// Newly created audio is private to this operation until the index commits.
/// A failed replacement leaves any previously saved playlist intact.
#[derive(Default)]
pub(super) struct Pending {
    audio: Vec<PathBuf>,
    playlists: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        for (path, old) in self.playlists.drain(..).rev() {
            if let Some(bytes) = old {
                let _ = publish(&path, |file| file.write_all(&bytes));
            } else {
                let _ = fs::remove_file(path);
            }
        }
        for path in &self.audio {
            let _ = fs::remove_file(path);
        }
    }
}

impl Pending {
    fn copy(&mut self, dir: &Path, entry: &mut LocalTrack) -> io::Result<()> {
        let source = Path::new(&entry.path);
        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .filter(|_| is_audio_file(source))
            .ok_or_else(|| io::Error::other("Invalid local audio file"))?;
        let path = dir.join(format!("{:032x}.{extension}", fastrand::u128(..)));
        let mut input = File::open(source)?;
        publish(&path, |output| {
            let copied = io::copy(&mut (&mut input).take(entry.size), output)?;
            if copied != entry.size || !entry.unchanged(&input.metadata()?) {
                return Err(io::Error::other("Local audio file changed during copy"));
            }
            Ok(())
        })?;
        self.audio.push(path.clone());
        // Preserve a sidecar even when the original volume is later disconnected.
        if let Some(lyrics) = sidecar(source) {
            entry.lyrics = Some(lyrics);
        }
        entry.modified_ms = modified_ms(&path.metadata()?);
        entry.origin = Some(std::mem::replace(&mut entry.path, path.to_string_lossy().into_owned()));
        Ok(())
    }

    /// Only write playlists in our private directory. An imported list stays
    /// under its owner's control, even when the user removes a song.
    pub(super) fn write_list(&mut self, list: &Playlist, library: &Library, dirs: &[PathBuf; 2]) -> Result<()> {
        let [managed, dir] = dirs;
        let path = Path::new(&list.path);
        let invalid = || Error::Data("Invalid local playlist entry".into());
        if path.parent() != Some(dir) || !m3u::is_playlist(path) {
            return Err(invalid());
        }
        let mut writer = m3u::Writer::new(&list.name);
        for id in &list.ids {
            let entry = library.entry(&format!("local:track:{id}")).ok_or_else(invalid)?;
            let source = Path::new(&entry.path);
            let relative = if let Ok(file) = source.strip_prefix(dir) {
                file.to_path_buf()
            } else {
                Path::new("../local").join(source.strip_prefix(managed).map_err(|_| invalid())?)
            };
            let song = &entry.track;
            let relative = relative.to_string_lossy().replace('\\', "/");
            writer.push(&relative, &song.artist, &song.name, song.duration_ms)?;
        }
        let old = match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() && meta.len() <= m3u::MAX_BYTES => Some(fs::read(path)?),
            Ok(_) => return Err(invalid()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        publish(path, |file| file.write_all(writer.bytes()))?;
        self.playlists.push((path.to_owned(), old));
        Ok(())
    }

    pub(super) fn commit(mut self) {
        self.audio.clear();
        self.playlists.clear();
    }
}

impl Library {
    /// Return file indices so a repeated recording keeps its place without a second copy.
    fn selected(&self, songs: &[Track]) -> Vec<usize> {
        let mut checked = HashMap::new();
        songs
            .iter()
            .filter_map(|song| {
                let uri = if song.uri.starts_with("local:track:") {
                    &song.uri
                } else if song.uri.starts_with("spotify:track:") || song.uri.starts_with("deezer:track:") {
                    &self.recording(&song.name, &song.artist, &song.album, song.duration_ms)?.track.uri
                } else {
                    return None;
                };
                let at = self.position(uri)?;
                let entry = &self.tracks[at];
                let valid = checked
                    .entry(at)
                    .or_insert_with(|| fs::symlink_metadata(&entry.path).is_ok_and(|meta| entry.unchanged(&meta)));
                valid.then_some(at)
            })
            .collect()
    }
}

impl Engine {
    /// A single file needs no playlist. A subsequent save of the same page
    /// updates its snapshot. Keep each account's favorites separate.
    fn snapshot_key(&self, address: &str, name: &str, songs: &[Track]) -> Result<Option<String>> {
        let invalid = || Error::Data("Invalid local playlist entry".into());
        if address == "liked" && !name.is_empty() {
            let service = self.service();
            return Ok(Some(self.account(service, |account| {
                let id = account.profile.as_ref().map_or("", |profile| &profile.id);
                hash_text(&format!("liked:{}:{id}", service.name()))
            })));
        }
        let Some(("spotify" | "deezer" | "local", rest)) = address.split_once(':') else {
            return Err(invalid());
        };
        match rest.split_once(':').filter(|(_, id)| !id.is_empty() && !id.contains(':')) {
            Some(("track", _)) if matches!(songs, [song] if song.uri == address) => Ok(None),
            Some(("album", _))
                if address.starts_with("local:") && songs.iter().all(|t| t.album_uri.as_deref() == Some(address)) =>
            {
                Ok(None)
            }
            Some(("album" | "playlist", _)) if !name.is_empty() => Ok(Some(hash_text(address))),
            _ => Err(invalid()),
        }
    }

    /// Save a song or a snapshot of a page, entirely from the user's indexed files.
    /// External songs are copied once. Mobile imports already live on the device.
    ///
    /// A partial match preserves the order of the available recordings. If none
    /// match or a copy fails, no new playlist is published.
    ///
    /// ```
    /// use surco_core::{Engine, Result, local::SavedMusic};
    ///
    /// fn save_favorites(engine: &Engine) -> Result<SavedMusic> {
    ///     let songs = engine.local_liked();
    ///     engine.save_local_music("liked", "Favoritos", &songs)
    /// }
    /// ```
    pub fn save_local_music(&self, address: &str, name: &str, songs: &[Track]) -> Result<SavedMusic> {
        let name = m3u::label(name);
        let key = self.snapshot_key(address, &name, songs)?;
        let _guard = self.local_change();
        let mut library = self.local_snapshot();
        let order = library.selected(songs);
        let Some(&first) = order.first() else {
            return Err(Error::Data("No matching local file was found.".into()));
        };
        if key.is_some() && order.len() > m3u::MAX_ENTRIES {
            return Err(Error::Data("Local playlist is too large".into()));
        }
        let dirs = self.local_dirs()?;
        let [managed, dir] = &dirs;
        fs::create_dir_all(dir)?;
        let mut pending = Pending::default();
        for &at in &order {
            let entry = &mut library.tracks[at];
            let source = Path::new(&entry.path);
            if !source.starts_with(managed) && !source.starts_with(dir) {
                pending.copy(dir, entry)?;
            }
        }
        let uri = if let Some(key) = key {
            let mut path = dir.join(format!("{key}.m3u8"));
            let mut origin = None;
            if address.starts_with("local:playlist:") {
                let previous = library
                    .playlists
                    .iter()
                    .find(|list| list.uri() == address)
                    .ok_or_else(|| Error::Data("Local playlist not found".into()))?;
                if Path::new(&previous.path).parent() == Some(dir) {
                    path = PathBuf::from(&previous.path);
                    origin = previous.origin.clone();
                } else {
                    origin = Some(previous.path.clone());
                }
            }
            let ids = order.iter().map(|&i| library.tracks[i].track.id.clone()).collect();
            let list = Playlist { path: path.to_string_lossy().into_owned(), origin, name, ids };
            pending.write_list(&list, &library, &dirs)?;
            let uri = list.uri();
            library.excluded.remove(&list.path);
            library.playlists.retain(|other| other.path != list.path && Some(&other.path) != list.origin.as_ref());
            library.playlists.push(list);
            uri
        } else if address.starts_with("local:album:") {
            address.to_owned()
        } else {
            library.tracks[first].track.uri.clone()
        };
        self.store.replace_local(library)?;
        pending.commit();
        self.downloads.send_modify(|_| {});
        Ok(SavedMusic { uri, available: order.len(), total: songs.len() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::tests::{tagged_wav, temp_engine};

    #[test]
    fn interrupted_writes_and_failed_first_saves_leave_no_partials() {
        let (engine, root) = temp_engine("interrupted");
        let dir = engine.offline_dir();
        fs::create_dir(&dir).unwrap();
        let path = dir.join("partial.m3u8");
        let attempt = publish(&path, |out| {
            out.write_all(b"#EXTM3U\n")?;
            Err(io::Error::other("simulated write failure"))
        });
        assert!(attempt.is_err() && fs::read_dir(&dir).unwrap().next().is_none());
        let file = root.join("test.wav");
        fs::write(&file, tagged_wav(2000, "A", "B", "C")).unwrap();
        engine.import_local(std::slice::from_ref(&file)).unwrap();
        let tracks = engine.local_tracks();
        fs::create_dir(root.join("state.tmp")).unwrap();
        assert!(engine.save_local_music("liked", "Favorites", &tracks).is_err());
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
        assert!(engine.local_playlists().is_empty());
        assert!(file.exists() && engine.external_file(&tracks[0].uri));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn changed_source_during_copy_leaves_the_index_and_original_untouched() {
        let (engine, root) = temp_engine("changed");
        let file = root.join("test.wav");
        fs::write(&file, tagged_wav(2000, "A", "B", "C")).unwrap();
        engine.import_local(std::slice::from_ref(&file)).unwrap();
        let mut entry = engine.local_snapshot().tracks.pop().unwrap();
        let dir = engine.offline_dir();
        fs::create_dir(&dir).unwrap();
        fs::write(&file, b"changed").unwrap();
        assert!(Pending::default().copy(&dir, &mut entry).is_err());
        assert!(entry.origin.is_none());
        assert_eq!(fs::read(&file).unwrap(), b"changed");
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
