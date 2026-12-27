//! The library of whoever listens without an account: it is only on this device.

use serde::{Deserialize, Serialize};

use crate::models::{Item, Kind, LibraryEntry, Track};
use crate::youtube::SCHEME;
use crate::{Engine, Error, Result, now_ms, random_id};

const HISTORY: usize = 100;
/// What the name of a playlist made here begins with.
const OWN: &str = "own-";

/// An album, an artist or a playlist of YouTube.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub uri: String,
    pub name: String,
    pub owner: String,
    pub cover_url: Option<String>,
    pub added_at: u64,
}

/// A playlist made here.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub added_at: u64,
    pub tracks: Vec<Track>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    /// Music comes from YouTube, and not from Spotify.
    pub youtube: bool,
    /// Newest first, as the history is.
    pub liked: Vec<Track>,
    pub history: Vec<Track>,
    pub kept: Vec<Kept>,
    pub playlists: Vec<Own>,
    /// What YouTube calls this device, and when it last gave it another name, in epoch milliseconds.
    pub visitor: String,
    pub renewed_at: u64,
}

/// Whether a playlist was made here.
pub fn is_own(address: &str) -> bool {
    address.strip_prefix(SCHEME).and_then(|rest| rest.strip_prefix("playlist:")).is_some_and(|name| name.starts_with(OWN))
}

impl Device {
    pub fn heard(&mut self, track: Track) {
        self.history.retain(|played| played.uri != track.uri);
        self.history.insert(0, track);
        self.history.truncate(HISTORY);
    }

    pub fn like(&mut self, track: &Track, on: bool) {
        self.liked.retain(|liked| liked.uri != track.uri);
        if on {
            self.liked.insert(0, track.clone());
        }
    }

    fn library(&self) -> Vec<LibraryEntry> {
        let entry = |uri: &str, name: &str, owner: &str, cover_url: Option<String>, added_at, editable, track_count| {
            let kind = if uri.contains(":album:") {
                Kind::Album
            } else if uri.contains(":artist:") {
                Kind::Artist
            } else {
                Kind::Playlist
            };
            let item = Item { uri: uri.into(), name: name.into(), subtitle: owner.into(), cover_url, wide_url: None, kind, track: None };
            LibraryEntry { item, owner_uri: None, editable, track_count, added_at, pinned: false }
        };
        let own = self.playlists.iter().map(|own| {
            let cover = own.tracks.first().and_then(|track| track.cover_url.clone());
            entry(&own.uri, &own.name, "", cover, own.added_at, true, own.tracks.len() as u64)
        });
        let kept = self.kept.iter().map(|kept| entry(&kept.uri, &kept.name, &kept.owner, kept.cover_url.clone(), kept.added_at, false, 0));
        own.chain(kept).collect()
    }
}

impl Engine {
    /// Whether music comes from YouTube, and not from Spotify.
    pub fn on_youtube(&self) -> bool {
        self.store.read(|saved| saved.device.youtube)
    }

    /// Changes where music comes from. What plays goes on.
    pub fn set_youtube(&self, on: bool) -> Result<()> {
        self.store.update(|saved| saved.device.youtube = on)?;
        // Going online again tells anew what the other devices play.
        self.disconnect();
        Ok(())
    }

    /// Reads what is only on this device.
    pub fn device<T>(&self, pick: impl FnOnce(&Device) -> T) -> T {
        self.store.read(|saved| pick(&saved.device))
    }

    pub fn device_library(&self) -> Vec<LibraryEntry> {
        self.device(Device::library)
    }

    pub fn is_kept(&self, address: &str) -> bool {
        self.device(|device| device.kept.iter().any(|kept| kept.uri == address))
    }

    pub fn keep(&self, new: Kept) -> Result<()> {
        self.store.update(|saved| {
            saved.device.kept.retain(|kept| kept.uri != new.uri);
            saved.device.kept.insert(0, Kept { added_at: now_ms(), ..new });
        })?;
        Ok(())
    }

    /// Takes something out of the library: a playlist made here is gone with its songs.
    pub fn let_go(&self, address: &str) -> Result<()> {
        self.store.update(|saved| {
            saved.device.kept.retain(|kept| kept.uri != address);
            saved.device.playlists.retain(|own| own.uri != address);
        })?;
        Ok(())
    }

    /// Makes a playlist here. Gives its address.
    pub fn make_own(&self, name: &str, description: &str) -> Result<String> {
        let uri = format!("{SCHEME}playlist:{OWN}{}", random_id());
        let own = Own { uri: uri.clone(), name: name.into(), description: description.into(), added_at: now_ms(), tracks: Vec::new() };
        self.store.update(|saved| saved.device.playlists.insert(0, own))?;
        Ok(uri)
    }

    pub fn own(&self, address: &str) -> Result<Own> {
        let own = self.device(|device| device.playlists.iter().find(|own| own.uri == address).cloned());
        own.ok_or_else(|| Error::Data("no such playlist".into()))
    }

    pub fn change_own(&self, address: &str, change: impl FnOnce(&mut Own)) -> Result<()> {
        let done = self.store.update(|saved| saved.device.playlists.iter_mut().find(|own| own.uri == address).map(change))?;
        done.ok_or_else(|| Error::Data("no such playlist".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_played_or_liked_again_goes_first_and_once() {
        let song = |uri: &str| Track { uri: uri.into(), ..Track::default() };
        let mut device = Device::default();
        for uri in ["a", "b", "a"] {
            device.heard(song(uri));
            device.like(&song(uri), true);
        }
        device.like(&song("b"), false);
        let uris = |tracks: &[Track]| tracks.iter().map(|track| track.uri.clone()).collect::<String>();
        assert_eq!((uris(&device.history), uris(&device.liked)), ("ab".into(), "a".into()));
        assert!(is_own("youtube:playlist:own-1") && !is_own("youtube:playlist:PL1") && !is_own("spotify:playlist:own-1"));
    }
}
