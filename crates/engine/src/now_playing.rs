//! The Now Playing snapshot the phones' system controls show, published only when it changed.

use crate::player::PlayerView;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct TrackMetadata {
    pub(crate) id: String,
    title: String,
    artist: String,
    album: Option<String>,
    pub(crate) artwork_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Snapshot {
    pub(crate) track: Option<TrackMetadata>,
    duration: f64,
    elapsed: f64,
    rate: f64,
}

#[derive(Default)]
pub(crate) struct MetadataDiff {
    previous: Option<(Snapshot, f64)>,
}

impl MetadataDiff {
    /// iOS extrapolates elapsed time from the last publication and its playback rate.
    /// https://developer.apple.com/documentation/mediaplayer/mpnowplayinginfopropertyelapsedplaybacktime
    pub fn changed(&mut self, view: &PlayerView, now: f64) -> Option<Snapshot> {
        let finite = |value: f64| {
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        };
        let snapshot = Snapshot {
            track: view.current.as_ref().map(|track| TrackMetadata {
                id: track.id.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                artwork_url: track.artwork_url.clone(),
            }),
            duration: finite(view.duration),
            elapsed: finite(view.position),
            rate: if view.current.is_some() && view.playing {
                1.0
            } else {
                0.0
            },
        };
        if let Some((previous, published)) = &self.previous {
            let expected = (previous.elapsed + (now - published).max(0.0) * previous.rate)
                .min(previous.duration);
            if previous.track == snapshot.track
                && previous.duration == snapshot.duration
                && previous.rate == snapshot.rate
                && (expected - snapshot.elapsed).abs() < 0.75
            {
                return None;
            }
        }
        self.previous = Some((snapshot.clone(), now));
        Some(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_playing_uses_extrapolation_but_publishes_seek_pause_and_new_metadata() {
        let mut diff = MetadataDiff::default();
        let mut view = crate::player::PlayerView {
            current: Some(surco_core::Track {
                id: "a".into(),
                title: "Song".into(),
                artist: "Artist".into(),
                artist_id: None,
                album: Some("Album".into()),
                album_id: None,
                artwork_url: Some("https://cover/a".into()),
                duration_ms: 200_000,
                explicit: false,
            }),
            playing: true,
            duration: 200.0,
            ..Default::default()
        };
        assert!(diff.changed(&view, 0.0).is_some());
        view.position = 1.0;
        assert!(diff.changed(&view, 1.0).is_none());
        view.position = 30.0;
        assert!(diff.changed(&view, 1.1).is_some());
        view.playing = false;
        assert_eq!(diff.changed(&view, 1.2).unwrap().rate, 0.0);
        view.current.as_mut().unwrap().album = None;
        view.current.as_mut().unwrap().artwork_url = None;
        assert!(
            diff.changed(&view, 1.3).is_some(),
            "missing new fields must clear old values"
        );
        view.current = None;
        assert!(diff.changed(&view, 1.4).unwrap().track.is_none());
        assert!(diff.changed(&view, 1.5).is_none());
    }
}
