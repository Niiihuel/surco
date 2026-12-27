//! What survives a restart, in one JSON file: the session, the favourites and the history.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::device::Device;
use crate::models::{Profile, Track};
use crate::session::Session;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// This install's Connect device id: 40 hex digits.
    pub device_id: String,
    pub cookies: String,
    pub session: Option<Session>,
    /// The last one the player's codes were made with, by its version.
    pub secret: Option<(u32, String)>,
    pub profile: Option<Profile>,
    /// Track ids.
    pub favorites: BTreeSet<String>,
    /// Newest first.
    pub history: Vec<Track>,
    pub device: Device,
}

pub struct Store {
    path: PathBuf,
    saved: Mutex<Saved>,
}

impl Store {
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("state.json");
        let mut saved = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(saved) => saved,
                Err(_) => {
                    // Kept aside instead of being written over.
                    std::fs::rename(&path, dir.join("state.broken.json"))?;
                    Saved::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Saved::default(),
            Err(error) => return Err(error),
        };
        if saved.device_id.is_empty() {
            saved.device_id = format!("{:032x}{:08x}", fastrand::u128(..), fastrand::u32(..));
        }
        let store = Self { path, saved: Mutex::new(saved) };
        store.update(|_| ())?;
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
        // The file holds the account's cookies.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&next)?;
        file.write_all(&serde_json::to_vec(&*saved)?)?;
        file.sync_all()?;
        std::fs::rename(next, &self.path)?;
        Ok(result)
    }

    /// For what has to go on without a disk: a change that cannot be saved still holds until the app closes.
    pub fn keep(&self, change: impl FnOnce(&mut Saved)) {
        if let Err(error) = self.update(change) {
            log::warn!("state not saved: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_survives_a_restart_and_a_broken_file_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("stopify-store-{:x}", fastrand::u64(..)));
        let store = Store::open(&dir).unwrap();
        store.update(|saved| saved.favorites.insert("a".into())).unwrap();
        let id = store.read(|saved| saved.device_id.clone());
        assert_eq!(id.len(), 40);

        let again = Store::open(&dir).unwrap();
        assert!(again.read(|saved| saved.favorites.contains("a") && saved.device_id == id));

        std::fs::write(dir.join("state.json"), "{ nope").unwrap();
        assert!(Store::open(&dir).unwrap().read(|saved| saved.favorites.is_empty()));
        assert_eq!(std::fs::read_to_string(dir.join("state.broken.json")).unwrap(), "{ nope");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
