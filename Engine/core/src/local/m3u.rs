//! Local M3U and UTF-8 M3U8. Entries are names to look up in an existing index,
//! never instructions to open a file, follow another playlist or contact a server.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(super) const MAX_BYTES: u64 = 8 * 1024 * 1024;
pub(super) const MAX_ENTRIES: usize = 50_000;

pub(super) fn is_playlist(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("m3u") || s.eq_ignore_ascii_case("m3u8"))
}

/// Resolve dot segments lexically. Even a failed lookup must not probe an
/// arbitrary path from a playlist, particularly a network share on Windows.
fn entry_path(parent: &Path, line: &str) -> Option<PathBuf> {
    if line.contains(['\0', '\r']) || line.contains("://") || line.starts_with("//") || line.starts_with(r"\\") {
        return None;
    }
    let path = line.replace('\\', "/");
    #[cfg(windows)]
    let parent = ordinary_path(parent);
    let mut result = PathBuf::new();
    for part in parent.join(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    return None;
                }
            }
            _ => result.push(part),
        }
    }
    Some(result)
}

// canonicalize() adds a verbatim prefix to Windows drive paths. M3U entries
// use ordinary drive letters, for which forward slashes are valid separators.
#[cfg(windows)]
fn ordinary_path(path: &Path) -> &Path {
    path.to_str().and_then(|s| s.strip_prefix(r"\\?\")).map(Path::new).unwrap_or(path)
}

/// A single lookup table serves all lists in a folder scan.
#[derive(Default)]
pub(super) struct Index<'a>(HashMap<PathBuf, &'a str>);

impl<'a> Index<'a> {
    pub fn insert(&mut self, path: &str, id: &'a str) {
        #[cfg(windows)]
        let path = ordinary_path(Path::new(path));
        self.0.insert(PathBuf::from(path), id);
    }

    pub fn read(&self, path: &Path) -> Option<(String, Vec<String>)> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return None;
        }
        let file = File::open(path).ok()?;
        let mut text = String::new();
        file.take(MAX_BYTES + 1).read_to_string(&mut text).ok()?;
        self.parse(path, &text)
    }

    fn parse(&self, path: &Path, text: &str) -> Option<(String, Vec<String>)> {
        if text.len() as u64 > MAX_BYTES || text.contains('\0') {
            return None;
        }
        let parent = path.parent()?;
        let mut title = path.file_stem()?.to_str()?.trim();
        let mut entries = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.starts_with("#EXT-X-") {
                // An HLS manifest might contain paths that resemble local audio.
                return None;
            }
            if let Some(name) = line.strip_prefix("#PLAYLIST:").map(str::trim).filter(|s| !s.is_empty()) {
                title = name;
            } else if !line.is_empty()
                && !line.starts_with('#')
                && let Some(path) = entry_path(parent, line)
                && let Some(id) = self.0.get(&path)
            {
                if entries.len() == MAX_ENTRIES {
                    return None;
                }
                entries.push((*id).to_owned());
            }
        }
        (!entries.is_empty()).then(|| (title.to_owned(), entries))
    }
}

/// Keep metadata on one line. A title must not introduce another path or a directive.
pub(super) fn label(text: &str) -> String {
    text.replace(['\r', '\n', '\0'], " ").trim().to_owned()
}

/// Extended playlists use whole seconds and relative paths so that the
/// app's music directory can be moved as a unit.
pub(super) struct Writer {
    text: String,
    count: usize,
}

impl Writer {
    pub fn new(title: &str) -> Self {
        Self { text: format!("#EXTM3U\n#PLAYLIST:{}\n", label(title)), count: 0 }
    }

    pub fn push(&mut self, path: &str, artist: &str, title: &str, millis: u64) -> std::io::Result<()> {
        use std::fmt::Write;

        if path.is_empty() || path.contains(['\0', '\r', '\n']) || path.trim() != path || path.starts_with('#') {
            return Err(std::io::Error::other("Invalid local playlist entry"));
        }
        let artist = label(artist);
        let separator = if artist.is_empty() { "" } else { " - " };
        let _ = writeln!(self.text, "#EXTINF:{}, {artist}{separator}{}\n{path}", millis / 1000, label(title));
        self.count += 1;
        if self.count > MAX_ENTRIES || self.text.len() as u64 > MAX_BYTES {
            return Err(std::io::Error::other("Local playlist is too large"));
        }
        Ok(())
    }

    pub fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_or_oversized_lists_are_rejected_as_a_whole() {
        let mut index = Index::default();
        let list = Path::new("album/mix.m3u8");
        index.insert("album/a.wav", "a");
        assert!(index.parse(list, "a.wav\n\0").is_none());
        let mut input = "a.wav\n".repeat(MAX_ENTRIES);
        assert_eq!(index.parse(list, &input).unwrap().1.len(), MAX_ENTRIES);
        input.push_str("a.wav\n");
        assert!(index.parse(list, &input).is_none());
        let oversized = format!("a.wav\n#{}", "x".repeat(MAX_BYTES as usize));
        assert!(index.parse(list, &oversized).is_none());
        assert!(entry_path(Path::new("album"), "../../a.wav").is_none());
        let mut writer = Writer::new("Limit");
        assert!(writer.push("a.wav", "", &oversized, 0).is_err());
    }

    #[test]
    fn metadata_cannot_add_a_path_or_a_directive() {
        let mut writer = Writer::new("\nViaje\r\n#EXT-X-ENDLIST");
        for path in ["", "a\nb", "#a", " a", "a ", "\0"] {
            assert!(writer.push(path, "", "", 0).is_err());
        }
        writer.push("a.wav", "", "A\nb.wav", 1999).unwrap();
        let text = std::str::from_utf8(writer.bytes()).unwrap();
        assert_eq!(text, "#EXTM3U\n#PLAYLIST:Viaje  #EXT-X-ENDLIST\n#EXTINF:1, A b.wav\na.wav\n");
        let mut index = Index::default();
        index.insert("a.wav", "a");
        index.insert("b.wav", "b");
        assert_eq!(index.parse(Path::new("test.m3u8"), text).unwrap().1, ["a"]);
    }
}
