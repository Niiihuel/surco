//! What makes the sound: the player of a phone, or a Chromium without a window.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use stopify_engine::connect::Source;
use stopify_engine::models::Track;
use stopify_engine::player::{AudioEvent, AudioOutput};

use crate::ffi::{Song, Texts};

pub type Load = extern "C" fn(*mut c_void, *const Song);
pub type Order = extern "C" fn(*mut c_void, i32, i64);

/// The player of a phone, which the app has. It knows each song by a number.
pub struct Phone {
    pub context: *mut c_void,
    pub load: Load,
    pub order: Order,
    current: AtomicI64,
    next: AtomicI64,
    last: AtomicI64,
}

// SAFETY: the header says that the callbacks come from any thread, and `context` is only for them.
unsafe impl Send for Phone {}
unsafe impl Sync for Phone {}

impl Phone {
    pub fn new(context: *mut c_void, load: Load, order: Order) -> Arc<Self> {
        Arc::new(Self { context, load, order, current: AtomicI64::new(0), next: AtomicI64::new(0), last: AtomicI64::new(0) })
    }

    fn give(&self, source: &Source, track: &Track, next: bool, position: u64, play: bool) {
        let id = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        if next {
            self.next.store(id, Ordering::SeqCst);
        } else {
            self.current.store(id, Ordering::SeqCst);
            self.next.store(0, Ordering::SeqCst);
        }
        let headers: Vec<_> = source.license_headers.iter().flat_map(|(name, value)| [*name, value.as_str()]).collect();
        let mut texts = Texts::default();
        let song = Song {
            song: id,
            next,
            play,
            position,
            url: texts.keep(&source.url),
            license_url: texts.keep(source.license_url),
            license_headers: texts.keep(&headers.join("\n")),
            playlist: texts.keep(source.playlist.as_deref().unwrap_or_default()),
            title: texts.keep(&track.name),
            artist: texts.keep(&track.artist),
            album: texts.keep(&track.album),
            cover: texts.keep(track.cover_url.as_deref().unwrap_or_default()),
        };
        (self.load)(self.context, &raw const song);
    }

    /// Nothing when it is of a song that is no longer the one.
    pub fn heard(&self, song: i64, what: i32, number: i64, text: String) -> Option<AudioEvent> {
        // The song that follows started by itself: from here it is the one.
        if what == 5 && song == self.next.load(Ordering::SeqCst) {
            self.current.store(song, Ordering::SeqCst);
        }
        // The buttons of the system are of no song.
        if song != 0 && song != self.current.load(Ordering::SeqCst) {
            return None;
        }
        let milliseconds = u64::try_from(number).ok();
        Some(match what {
            0 => AudioEvent::Buffering,
            1 => AudioEvent::Ready { duration_ms: milliseconds.filter(|length| *length > 0) },
            2 => AudioEvent::Playing,
            3 => AudioEvent::Paused,
            4 => AudioEvent::Position(milliseconds.unwrap_or(0)),
            5 => AudioEvent::Advanced,
            6 => AudioEvent::Ended,
            7 => AudioEvent::Failed(text),
            8 => AudioEvent::Next,
            9 => AudioEvent::Previous,
            _ => return None,
        })
    }
}

impl AudioOutput for Phone {
    fn load(&self, source: Source, track: &Track, position_ms: u64, play: bool) {
        self.give(&source, track, false, position_ms, play);
    }
    fn preload(&self, source: Source, track: &Track) {
        self.give(&source, track, true, 0, false);
    }
    fn clear_preload(&self) {
        (self.order)(self.context, 0, 0);
    }
    fn play(&self) {
        (self.order)(self.context, 1, 0);
    }
    fn pause(&self) {
        (self.order)(self.context, 2, 0);
    }
    fn seek(&self, position_ms: u64) {
        (self.order)(self.context, 3, i64::try_from(position_ms).unwrap_or(0));
    }
    fn set_volume(&self, volume: f32) {
        (self.order)(self.context, 4, (volume.clamp(0.0, 1.0) * 1000.0).round() as i64);
    }
}

/// Where nothing can sound, the player still controls the account's other devices.
pub struct Silence;

impl AudioOutput for Silence {
    fn load(&self, _: Source, _: &Track, _: u64, _: bool) {}
    fn preload(&self, _: Source, _: &Track) {}
    fn clear_preload(&self) {}
    fn play(&self) {}
    fn pause(&self) {}
    fn seek(&self, _: u64) {}
    fn set_volume(&self, _: f32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" fn load(_: *mut c_void, _: *const Song) {}
    extern "C" fn order(_: *mut c_void, _: i32, _: i64) {}

    #[test]
    fn what_an_old_song_says_does_not_matter() {
        let phone = Phone::new(std::ptr::null_mut(), load, order);
        let source = || Source { url: String::new(), license_url: "", license_headers: Vec::new(), playlist: None };
        phone.load(source(), &Track::default(), 0, true);
        phone.load(source(), &Track::default(), 0, true);
        phone.preload(source(), &Track::default());
        let heard = |song, what| phone.heard(song, what, 7, String::new());
        assert_eq!(heard(1, 4), None);
        assert_eq!(heard(2, 4), Some(AudioEvent::Position(7)));
        assert_eq!(heard(3, 4), None);
        assert_eq!(heard(3, 5), Some(AudioEvent::Advanced));
        assert_eq!(heard(2, 6), None);
        assert_eq!(heard(0, 8), Some(AudioEvent::Next));
    }
}
