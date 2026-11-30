use std::{future::Future, time::Duration};

use surco_core::{discover::plain, Track};
use ytmapi_rs::{common::YoutubeID, parse::SearchResultVideo};

use super::{duration_ms, stream::PlayabilityError, Result, Stream, YouTube};

const LENGTH_TOLERANCE_MS: u64 = 2_000;
const MAX_CANDIDATES: usize = 3;
const ALTERNATE_TIMEOUT: Duration = Duration::from_secs(8);

pub struct Playback {
    pub source_id: String,
    pub stream: Stream,
}

impl YouTube {
    /// Resolve the audio for a known track, trying a matching official video if the upload is unavailable.
    pub async fn playback(&self, track: &Track) -> Result<Playback> {
        let original = async {
            let stream = self.stream(&track.id).await?;
            Ok(Playback {
                source_id: track.id.clone(),
                stream,
            })
        };
        let alternate = async {
            tokio::time::timeout(ALTERNATE_TIMEOUT, self.alternate(track))
                .await
                .ok()
                .flatten()
        };
        resolve(original, alternate).await
    }

    async fn alternate(&self, track: &Track) -> Option<Playback> {
        let primary = track.artist.split(", ").next()?.trim();
        if primary.is_empty() || plain(&track.title).is_empty() || track.duration_ms == 0 {
            return None;
        }
        let query = format!("{primary} {}", track.title);
        let videos = self
            .music()
            .await
            .ok()?
            .search_videos(query.as_str())
            .await
            .ok()?;
        let mut tried = Vec::new();
        for video in videos {
            let SearchResultVideo::Video {
                title,
                channel_name,
                video_id,
                length,
                ..
            } = video
            else {
                continue;
            };
            let id = video_id.get_raw();
            if id == track.id
                || tried.iter().any(|seen| seen == id)
                || !official_match(track, primary, &channel_name, &title)
            {
                continue;
            }
            let listed_duration = duration_ms(&length);
            if listed_duration != 0
                && listed_duration.abs_diff(track.duration_ms) > LENGTH_TOLERANCE_MS + 1_000
            {
                continue;
            }
            tried.push(id.to_owned());
            if let Ok(stream) = self.stream(id).await {
                let actual_duration = (stream.duration_seconds * 1000.0).round() as u64;
                if actual_duration != 0
                    && actual_duration.abs_diff(track.duration_ms) <= LENGTH_TOLERANCE_MS
                {
                    return Some(Playback {
                        source_id: id.to_owned(),
                        stream,
                    });
                }
            }
            if tried.len() == MAX_CANDIDATES {
                break;
            }
        }
        None
    }
}

async fn resolve<T>(
    original: impl Future<Output = Result<T>>,
    alternate: impl Future<Output = Option<T>>,
) -> Result<T> {
    match original.await {
        Err(error)
            if error
                .downcast_ref::<PlayabilityError>()
                .is_some_and(|error| error.status == "UNPLAYABLE") =>
        {
            alternate.await.ok_or(error)
        }
        result => result,
    }
}

fn official_match(track: &Track, primary: &str, channel: &str, title: &str) -> bool {
    let primary = plain(primary);
    let credits = plain(&track.artist);
    let is_artist = |name: &str| !name.is_empty() && (name == primary || name == credits);
    let channel = plain(channel);
    if !is_artist(&channel) && !channel.strip_suffix("vevo").is_some_and(is_artist) {
        return false;
    }
    let title = title.trim().to_lowercase();
    let title = [
        " (official video)",
        " [official video]",
        " (official music video)",
        " [official music video]",
        " (official audio)",
        " [official audio]",
    ]
    .iter()
    .find_map(|suffix| title.strip_suffix(suffix))
    .unwrap_or(&title);
    let wanted = plain(&track.title);
    plain(title) == wanted
        || [" - ", " – ", " — "].iter().any(|separator| {
            title
                .split_once(separator)
                .is_some_and(|(artist, song)| is_artist(&plain(artist)) && plain(song) == wanted)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_an_unplayable_response_tries_another_version_and_preserves_the_original_error() {
        assert_eq!(
            resolve(async { Ok(1) }, async { panic!("already playable") })
                .await
                .unwrap(),
            1
        );
        for status in ["LOGIN_REQUIRED", "AGE_CHECK_REQUIRED", "ERROR"] {
            let failed = async { Err::<u32, _>(PlayabilityError::new(status, "Rejected").into()) };
            assert!(
                resolve(failed, async { panic!("not an availability failure") })
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains(status)
            );
        }
        let failed =
            || async { Err::<u32, _>(PlayabilityError::new("UNPLAYABLE", "Not available").into()) };
        assert_eq!(resolve(failed(), async { Some(2) }).await.unwrap(), 2);
        assert!(resolve(failed(), async { None })
            .await
            .unwrap_err()
            .to_string()
            .contains("UNPLAYABLE"));
    }

    #[test]
    fn accepts_only_the_same_song_from_its_artist() {
        let track = Track {
            id: "album-cut".into(),
            title: "Falsa tu cara de Cristo".into(),
            artist: "enzocerobulto, Dardo, SAN".into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: 177_000,
            explicit: false,
        };
        let matches = |channel, title| official_match(&track, "enzocerobulto", channel, title);
        assert!(matches("enzocerobulto", "Falsa tu cara de Cristo"));
        assert!(matches(
            "EnzoCeroBultoVEVO",
            "Enzocerobulto - Falsa tu cara de Cristo (Official Video)"
        ));
        assert!(!matches("Otra persona", "Falsa tu cara de Cristo"));
        assert!(!matches(
            "enzocerobulto",
            "Falsa tu cara de Cristo (en vivo)"
        ));
        assert!(!matches(
            "enzocerobulto",
            "Falsa tu cara de Cristo (Remix) [Official Video]"
        ));
        assert!(!matches("enzocerobulto", "Falsa tu cara de Cristo 2"));
    }
}
