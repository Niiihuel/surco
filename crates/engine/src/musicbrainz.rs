//! The genres an artist is known for, looked up on MusicBrainz, the open music database.

use serde_json::Value;

const SEARCH: &str = "https://musicbrainz.org/ws/2/artist/";
/// MusicBrainz asks for a name and a contact in the agent; the app's repository stands in for one.
const AGENT: &str = concat!(
    "Surco/",
    env!("CARGO_PKG_VERSION"),
    " ( https://github.com/Niiihuel/surco )"
);
/// The search score below which the top hit is some other artist with a similar name.
const CONFIDENT: u64 = 90;
/// How many genres an artist keeps: the most counted ones.
const KEPT: usize = 5;

/// The lowercase genres of the artist named, most counted first. `Some` with no genres when
/// MusicBrainz knows no such artist; `None` when it could not be asked.
pub async fn artist_tags(youtube: &surco_youtube::YouTube, artist: &str) -> Option<Vec<String>> {
    let query = format!("artist:\"{}\"", artist.replace('"', "\\\""));
    let json: Value = youtube
        .http()
        .get(SEARCH)
        .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "1")])
        .header("User-Agent", AGENT)
        .header("Accept", "application/json")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    tags_from(&json)
}

/// The genres of the top hit of a search, when the hit is confident enough to be the artist.
fn tags_from(json: &Value) -> Option<Vec<String>> {
    let Some(artist) = json["artists"].get(0).filter(|artist| {
        artist["score"]
            .as_u64()
            .is_some_and(|score| score >= CONFIDENT)
    }) else {
        return Some(Vec::new());
    };
    let list = artist["genres"]
        .as_array()
        .filter(|list| !list.is_empty())
        .or_else(|| artist["tags"].as_array());
    let mut counted: Vec<(u64, String)> = list
        .into_iter()
        .flatten()
        .filter_map(|tag| {
            Some((
                tag["count"].as_u64().unwrap_or(0),
                tag["name"].as_str()?.to_lowercase(),
            ))
        })
        .collect();
    counted.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    Some(
        counted
            .into_iter()
            .take(KEPT)
            .map(|(_, name)| name)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_the_most_counted_genres_in_lowercase() {
        let found = json!({"artists": [{"score": 100, "tags": [
            {"name": "Rock", "count": 2}, {"name": "Shoegaze", "count": 9}, {"name": "Dream Pop", "count": 5},
            {"name": "a", "count": 1}, {"name": "b", "count": 1}, {"name": "c", "count": 0},
        ]}]});
        assert_eq!(
            tags_from(&found).unwrap(),
            ["shoegaze", "dream pop", "rock", "a", "b"]
        );
    }

    #[test]
    fn prefers_genres_over_tags_and_takes_no_guess_below_the_score() {
        let both = json!({"artists": [{"score": 95, "genres": [{"name": "Jazz", "count": 3}], "tags": [{"name": "fun", "count": 9}]}]});
        assert_eq!(tags_from(&both).unwrap(), ["jazz"]);
        let guess = json!({"artists": [{"score": 60, "tags": [{"name": "rock", "count": 3}]}]});
        assert_eq!(tags_from(&guess), Some(Vec::new()));
        assert_eq!(tags_from(&json!({"artists": []})), Some(Vec::new()));
    }
}
