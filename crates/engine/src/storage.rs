//! Standalone atomic key-value persistence replacing `eframe::Storage`.
//! Writes atomically via a `.tmp` sibling + rename, and quarantines unreadable state files.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::state::{self, Session, Side, State};

pub const APP_ID: &str = "surco";

const VOLUME_KEY: &str = "volume";
const COLLECTION_KEY: &str = "collection";
const SETTINGS_KEY: &str = "settings";
const LIBRARY_OPEN_KEY: &str = "library-open";
const PANEL_OPEN_KEY: &str = "panel-open";
const LEFT_KEY: &str = "left-width";
const RIGHT_KEY: &str = "right-width";
const EQUALIZER_KEY: &str = "equalizer";
const OUTPUT_KEY: &str = "output";
const PROFILE_KEY: &str = "profile";
const SESSION_KEY: &str = "session";
const SCROBBLING_KEY: &str = "scrobbling";

#[derive(Clone, Debug, Default)]
pub struct FileStorage {
    path: PathBuf,
    entries: BTreeMap<String, String>,
}

impl FileStorage {
    /// Opens an existing JSON key-value store, migrating a sibling legacy `app.ron`
    /// if `state.json` does not exist yet. If `state.json` exists and is unreadable or
    /// malformed (including invalid UTF-8), renames it to `<file>.corrupt` so startup
    /// recovers cleanly without overwriting the user's original bytes.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let entries = match std::fs::read(&path) {
            Ok(bytes) => match std::str::from_utf8(&bytes)
                .ok()
                .and_then(|raw| serde_json::from_str::<BTreeMap<String, String>>(raw).ok())
            {
                Some(map) => map,
                None => {
                    let quarantine = path.with_extension("json.corrupt");
                    let _ = std::fs::rename(&path, quarantine);
                    BTreeMap::new()
                }
            },
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let legacy = path.with_file_name("app.ron");
                std::fs::read_to_string(&legacy)
                    .ok()
                    .and_then(|raw| ron::from_str::<BTreeMap<String, String>>(&raw).ok())
                    .unwrap_or_default()
            }
            Err(_) => BTreeMap::new(),
        };
        Self { path, entries }
    }

    pub fn get_string(&self, key: &str) -> Option<String> {
        self.entries.get(key).cloned()
    }

    pub fn set_string(&mut self, key: impl Into<String>, value: String) {
        self.entries.insert(key.into(), value);
    }

    pub fn flush(&self) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_vec_pretty(&self.entries)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, &body)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Restores `State` and an optional previous `Session` from persisted storage.
pub fn restore_state(storage: &FileStorage) -> (State, Option<Session>) {
    let mut state = State::default();
    let volume = storage
        .get_string(VOLUME_KEY)
        .and_then(|v| v.parse::<f32>().ok());
    state.volume = volume
        .filter(|v| v.is_finite())
        .map_or(state.volume, |v| v.clamp(0.0, 1.0));
    let width = |key: &str, side: Side| {
        storage
            .get_string(key)
            .and_then(|w| w.parse::<f32>().ok())
            .map(|w| side.width(w))
    };
    state.left_width = width(LEFT_KEY, Side::Left).unwrap_or(state.left_width);
    state.right_width = width(RIGHT_KEY, Side::Right).unwrap_or(state.right_width);
    let open = |key: &str| {
        storage
            .get_string(key)
            .and_then(|o| o.parse::<bool>().ok())
            .unwrap_or(true)
    };
    state.restore_sides(open(LIBRARY_OPEN_KEY), open(PANEL_OPEN_KEY));
    state.collection = storage
        .get_string(COLLECTION_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    state.settings = storage
        .get_string(SETTINGS_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    state.equalizer = storage
        .get_string(EQUALIZER_KEY)
        .and_then(|text| state::equalizer_from(&text))
        .unwrap_or(state.equalizer);
    state.output = storage.get_string(OUTPUT_KEY).filter(|d| !d.is_empty());
    state.profile = storage
        .get_string(PROFILE_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    state.scrobbling = storage
        .get_string(SCROBBLING_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let session = storage
        .get_string(SESSION_KEY)
        .and_then(|text| serde_json::from_str(&text).ok());
    (state, session)
}

/// Writes `State` into `storage` and flushes atomically to disk.
pub fn save_state(storage: &mut FileStorage, state: &State) -> io::Result<()> {
    storage.set_string(VOLUME_KEY, state.volume.to_string());
    if let Ok(collection) = serde_json::to_string(&state.collection) {
        storage.set_string(COLLECTION_KEY, collection);
    }
    if let Ok(settings) = serde_json::to_string(&state.settings) {
        storage.set_string(SETTINGS_KEY, settings);
    }
    storage.set_string(LIBRARY_OPEN_KEY, state.library_open.to_string());
    storage.set_string(PANEL_OPEN_KEY, state.panel_open.to_string());
    storage.set_string(LEFT_KEY, state.left_width.to_string());
    storage.set_string(RIGHT_KEY, state.right_width.to_string());
    storage.set_string(EQUALIZER_KEY, state::equalizer_text(state.equalizer));
    storage.set_string(OUTPUT_KEY, state.output.clone().unwrap_or_default());
    if let Ok(profile) = serde_json::to_string(&state.profile) {
        storage.set_string(PROFILE_KEY, profile);
    }
    let session = state
        .session()
        .and_then(|session| serde_json::to_string(&session).ok());
    storage.set_string(SESSION_KEY, session.unwrap_or_default());
    if let Ok(scrobbling) = serde_json::to_string(&state.scrobbling) {
        storage.set_string(SCROBBLING_KEY, scrobbling);
    }
    storage.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_corrupt_quarantine() {
        let dir = std::env::temp_dir().join(format!("surco-storage-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("state.json");

        let mut store = FileStorage::open(&file);
        let mut state = State::default();
        state.volume = 0.42;
        state.library_open = false;
        state.profile.name = "Nihuel".into();
        save_state(&mut store, &state).unwrap();

        let reopened = FileStorage::open(&file);
        let (restored, _) = restore_state(&reopened);
        assert!((restored.volume - 0.42).abs() < 1e-6);
        assert!(!restored.library_open);
        assert_eq!(restored.profile.name, "Nihuel");

        // Corrupt file gets quarantined rather than panicking.
        std::fs::write(&file, "{broken json").unwrap();
        let recovered = FileStorage::open(&file);
        assert!(recovered.get_string(VOLUME_KEY).is_none());
        assert!(file.with_extension("json.corrupt").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
