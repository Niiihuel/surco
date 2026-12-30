//! What plays next. No I/O.

use crate::models::Track;

const PREVIOUS: usize = 50;
/// Autoplay adds songs when fewer than this are left.
const LOW: usize = 3;

struct Entry {
    track: Track,
    /// Put here by autoplay, not by the user.
    auto: bool,
}

#[derive(Default)]
pub struct Queue {
    pub current: Option<Track>,
    pub shuffle: bool,
    pub repeat: bool,
    pub autoplay: bool,
    previous: Vec<Track>,
    upcoming: Vec<Entry>,
    /// The first of `upcoming` is already chosen as next, so shuffle leaves it there.
    fixed: bool,
}

impl Queue {
    fn go(&mut self, track: Track) {
        if let Some(old) = self.current.replace(track.clone()).filter(|old| old.uri != track.uri) {
            self.previous.push(old);
            if self.previous.len() > PREVIOUS {
                self.previous.remove(0);
            }
        }
        self.fixed = false;
    }

    /// How it plays stays, and what it plays does not.
    pub fn empty(&mut self) {
        *self = Self { shuffle: self.shuffle, repeat: self.repeat, autoplay: self.autoplay, ..Self::default() };
    }

    /// A song the user picked on its own: what they queued stays, autoplay's picks go.
    pub fn choose(&mut self, track: Track) {
        self.upcoming.retain(|entry| !entry.auto);
        self.go(track);
    }

    /// Plays a list from `start`, or in random order. Gives the first, or none if nothing plays.
    pub fn set(&mut self, tracks: Vec<Track>, start: Option<usize>) -> Option<Track> {
        let mut rest: Vec<Track> = match start {
            Some(start) => tracks.into_iter().skip(start).filter(|track| track.playable).collect(),
            None => {
                let mut tracks: Vec<Track> = tracks.into_iter().filter(|track| track.playable).collect();
                fastrand::shuffle(&mut tracks);
                tracks
            }
        };
        if rest.is_empty() {
            return None;
        }
        let first = rest.remove(0);
        self.upcoming = rest.into_iter().map(|track| Entry { track, auto: false }).collect();
        self.go(first.clone());
        Some(first)
    }

    /// The song that will follow, chosen now for good.
    pub fn next(&mut self) -> Option<&Track> {
        if !self.fixed && !self.upcoming.is_empty() {
            if self.shuffle {
                let entry = self.upcoming.remove(fastrand::usize(..self.upcoming.len()));
                self.upcoming.insert(0, entry);
            }
            self.fixed = true;
        }
        self.upcoming.first().map(|entry| &entry.track)
    }

    pub fn advance(&mut self) -> Option<Track> {
        let next = self.next()?.clone();
        self.upcoming.remove(0);
        self.go(next.clone());
        Some(next)
    }

    /// Goes back; the song left is next again.
    pub fn back(&mut self) -> Option<Track> {
        let track = self.previous.pop()?;
        if let Some(left) = self.current.replace(track.clone()) {
            self.upcoming.insert(0, Entry { track: left, auto: false });
        }
        self.fixed = true;
        Some(track)
    }

    pub fn play_next(&mut self, track: Track) {
        self.upcoming.insert(0, Entry { track, auto: false });
        self.fixed = true;
    }

    /// After what the user queued and before what autoplay did.
    pub fn enqueue(&mut self, track: Track) {
        let at = self.upcoming.iter().position(|entry| entry.auto).unwrap_or(self.upcoming.len());
        self.upcoming.insert(at, Entry { track, auto: false });
        self.fixed = false;
    }

    pub fn remove(&mut self, at: usize) {
        if at < self.upcoming.len() {
            self.upcoming.remove(at);
            self.fixed = false;
        }
    }

    pub fn move_to(&mut self, from: usize, to: usize) {
        if from < self.upcoming.len() && to < self.upcoming.len() {
            let mut entry = self.upcoming.remove(from);
            entry.auto = false;
            self.upcoming.insert(to, entry);
            self.fixed = false;
        }
    }

    pub fn skip_to(&mut self, at: usize) -> Option<Track> {
        if at >= self.upcoming.len() {
            return None;
        }
        self.upcoming.drain(..at);
        self.fixed = true;
        self.advance()
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.fixed = false;
    }

    /// Whether autoplay should add songs now, and after which.
    pub fn low(&self) -> Option<&Track> {
        self.current.as_ref().filter(|_| self.autoplay && self.upcoming.len() < LOW)
    }

    pub fn add_auto(&mut self, tracks: Vec<Track>) {
        self.upcoming.extend(tracks.into_iter().map(|track| Entry { track, auto: true }));
    }

    pub fn upcoming(&self) -> Vec<Track> {
        self.upcoming.iter().map(|entry| entry.track.clone()).collect()
    }

    /// Songs autoplay should not repeat.
    pub fn around(&self) -> impl Iterator<Item = &Track> {
        self.previous.iter().rev().take(20).chain(self.upcoming.iter().map(|entry| &entry.track))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Track {
        Track { id: id.into(), uri: format!("deezer:track:{id}"), playable: true, ..Track::default() }
    }

    fn songs(ids: &str) -> Vec<Track> {
        ids.chars().map(|id| song(&id.to_string())).collect()
    }

    fn order(queue: &Queue) -> String {
        queue.upcoming().into_iter().map(|track| track.id).collect()
    }

    #[test]
    fn a_list_plays_in_order_goes_back_and_forth_and_skips_unplayable() {
        let mut queue = Queue::default();
        let mut tracks = songs("abcd");
        tracks[2].playable = false;
        assert_eq!(queue.set(tracks, Some(1)).unwrap().id, "b");
        assert_eq!(order(&queue), "d");
        assert_eq!(queue.advance().unwrap().id, "d");
        assert!(queue.advance().is_none());
        assert_eq!(queue.back().unwrap().id, "b");
        assert_eq!(queue.advance().unwrap().id, "d");
        assert_eq!(queue.set(Vec::new(), None), None);
        assert_eq!(queue.current.unwrap().id, "d");
    }

    #[test]
    fn a_later_song_leaves_out_those_before_it_even_in_shuffle() {
        let mut queue = Queue { shuffle: true, ..Queue::default() };
        queue.set(songs("abcdef"), Some(0));
        assert_eq!(queue.skip_to(2).unwrap().id, "d");
        assert_eq!(order(&queue), "ef");
        assert_eq!(queue.skip_to(2), None);
        assert_eq!(order(&queue), "ef");
    }

    #[test]
    fn autoplay_goes_last_and_leaves_when_the_user_picks() {
        let mut queue = Queue { autoplay: true, ..Queue::default() };
        assert!(queue.low().is_none());
        queue.choose(song("a"));
        assert_eq!(queue.low().unwrap().id, "a");
        queue.add_auto(songs("xyz"));
        assert!(queue.low().is_none());
        queue.enqueue(song("b"));
        queue.enqueue(song("c"));
        queue.play_next(song("n"));
        assert_eq!(order(&queue), "nbcxyz");
        queue.choose(song("d"));
        assert_eq!(order(&queue), "nbc");
    }

    #[test]
    fn shuffle_keeps_the_song_already_announced_as_next() {
        let mut queue = Queue { shuffle: true, ..Queue::default() };
        queue.set(songs("abcdefghij"), Some(0));
        let next = queue.next().unwrap().clone();
        assert_eq!(queue.next(), Some(&next));
        assert_eq!(queue.advance(), Some(next));
        assert_eq!(order(&queue).len(), 8);
    }
}
