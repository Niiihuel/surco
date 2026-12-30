//! What every answer is read with.

use serde_json::Value;

pub fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn id(uri: &str) -> &str {
    uri.rsplit(':').next().unwrap_or(uri)
}

pub fn counted(songs: usize) -> String {
    format!("{songs} {}", if songs == 1 { "song" } else { "songs" })
}
