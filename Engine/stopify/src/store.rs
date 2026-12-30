//! What survives a restart, in one JSON file: the accounts, each with its favourites and its history.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::local;
use crate::service::{Account, Quality, Service};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub service: Service,
    pub deezer: Account,
    pub spotify: Account,
    pub deezer_quality: Quality,
    pub spotify_quality: Quality,
    /// The last that Spotify's codes were made with, and its version.
    pub secret: Option<(u32, String)>,
    /// How Spotify tells this device from others. An older version wrote other things as `device` and `device_id`.
    pub spotify_device: String,
    pub local: local::Library,
}

impl Saved {
    pub fn account(&self, service: Service) -> &Account {
        match service {
            Service::Deezer => &self.deezer,
            Service::Spotify => &self.spotify,
        }
    }

    pub fn quality_mut(&mut self, service: Service) -> &mut Quality {
        match service {
            Service::Deezer => &mut self.deezer_quality,
            Service::Spotify => &mut self.spotify_quality,
        }
    }

    pub fn account_mut(&mut self, service: Service) -> &mut Account {
        match service {
            Service::Deezer => &mut self.deezer,
            Service::Spotify => &mut self.spotify,
        }
    }
}

/// Only an older version wrote it.
const DEVICE_ID: &[u8] = b"\"device_id\":";

pub struct Store {
    path: PathBuf,
    saved: Mutex<Saved>,
}

impl Store {
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("state.json");
        let saved = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(saved) => {
                    // Written by a version that also had Spotify and YouTube, whose login and whose library, which was only here,
                    // are not kept in this file any more: they stay aside for whoever goes back.
                    if bytes.windows(DEVICE_ID.len()).any(|text| text == DEVICE_ID) {
                        std::fs::copy(&path, dir.join("state.before-deezer.json"))?;
                    }
                    saved
                }
                Err(_) => {
                    // Kept aside instead of being written over.
                    std::fs::rename(&path, dir.join("state.broken.json"))?;
                    Saved::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Saved::default(),
            Err(error) => return Err(error),
        };
        let store = Self { path, saved: Mutex::new(saved) };
        store.update(|saved| {
            if saved.spotify_device.is_empty() {
                saved.spotify_device = format!("{:032x}", fastrand::u128(..));
            }
        })?;
        Ok(store)
    }

    pub fn read<T>(&self, pick: impl FnOnce(&Saved) -> T) -> T {
        pick(&self.saved.lock().unwrap())
    }

    pub fn update<T>(&self, change: impl FnOnce(&mut Saved) -> T) -> std::io::Result<T> {
        let mut saved = self.saved.lock().unwrap();
        let result = change(&mut saved);
        let next = self.path.with_extension("tmp");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        // The file holds the accounts' cookies.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&next)?;
        file.write_all(&serde_json::to_vec(&*saved)?)?;
        file.sync_all()?;
        std::fs::rename(next, &self.path)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_survives_a_restart_and_nothing_that_cannot_be_read_is_lost() {
        let dir = std::env::temp_dir().join(format!("stopify-store-{:x}", fastrand::u64(..)));
        let store = Store::open(&dir).unwrap();
        store.update(|saved| saved.deezer.favorites.insert("a".into())).unwrap();
        assert!(Store::open(&dir).unwrap().read(|saved| saved.deezer.favorites.contains("a")));
        let read = |name: &str| std::fs::read_to_string(dir.join(name));
        assert!(read("state.before-deezer.json").is_err());

        // With the login of Deezer and those of the other services.
        let before = r#"{"device_id":"1","cookies":"sp_dc=x","device":{"liked":[{"uri":"youtube:track:a"}]},"deezer":{"arl":"b"}}"#;
        std::fs::write(dir.join("state.json"), before).unwrap();
        for _ in 0..2 {
            assert_eq!(Store::open(&dir).unwrap().read(|saved| saved.deezer.login.clone()), "b");
        }
        assert!(!read("state.json").unwrap().contains("sp_dc"));
        assert_eq!(Store::open(&dir).unwrap().read(|saved| saved.service), Service::Deezer);
        assert_eq!(read("state.before-deezer.json").unwrap(), before);

        std::fs::write(dir.join("state.json"), "{ nope").unwrap();
        assert!(Store::open(&dir).unwrap().read(|saved| saved.deezer.favorites.is_empty()));
        assert_eq!(read("state.broken.json").unwrap(), "{ nope");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
