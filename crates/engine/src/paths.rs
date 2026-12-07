//! Persistent app files use the platform's standard application-data directory,
//! matching Surco's existing on-disk layout without depending on eframe.

use std::io;
use std::path::{Path, PathBuf};

/// Resolves the platform data directory for `app_id`, matching eframe's historical layout:
/// - Linux: `$XDG_DATA_HOME/<app_id>` (if absolute) or `$HOME/.local/share/<app_id>`
/// - macOS: `$HOME/Library/Application Support/<app_id>`
/// - Windows: `%APPDATA%\<app_id>\data`
pub fn data_dir(app_id: &str) -> io::Result<PathBuf> {
    let dir = resolve_data_dir(app_id).unwrap_or_else(|| std::env::temp_dir().join(app_id));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn resolve_data_dir(app_id: &str) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library/Application Support")
                .join(app_id),
        )
    }
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(appdata).join(app_id).join("data"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            let xdg_path = PathBuf::from(xdg);
            if xdg_path.is_absolute() {
                return Some(xdg_path.join(app_id));
            }
        }
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join(".local/share").join(app_id))
    }
}

/// Path to the standalone JSON persistence file inside `data`.
pub fn storage_path(data: &Path) -> PathBuf {
    data.join("state.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_path_lives_inside_data_dir() {
        let dir = Path::new("/tmp/surco-test");
        assert_eq!(
            storage_path(dir),
            PathBuf::from("/tmp/surco-test/state.json")
        );
    }

    #[test]
    fn data_dir_resolves_and_creates_directory() {
        let dir = data_dir("surco-paths-unit-test").unwrap();
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
