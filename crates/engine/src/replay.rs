//! Listening statistics for Replay, calculated from the plays kept on the device.
#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use surco_core::Track;

/// A song listened to: from when, and for how many seconds really.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Play {
    pub track: Track,
    /// When it started, in seconds since 1970.
    pub at: i64,
    pub seconds: u32,
}

/// How long a song is listened to before it counts as played: 30 seconds, or half of a
/// shorter one.
pub fn counts_after(duration: f64) -> f64 {
    if duration > 0.0 {
        (duration / 2.0).min(30.0)
    } else {
        30.0
    }
}

/// The stretch Replay looks over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    Month,
    Year,
    PastYear(i32),
    All,
}

impl Period {
    pub const ALL: [Period; 3] = [Period::Month, Period::Year, Period::All];

    pub fn slug(self) -> String {
        match self {
            Self::Month => "month".into(),
            Self::Year => "year".into(),
            Self::PastYear(year) => year.to_string(),
            Self::All => "all".into(),
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
            "all" => Some(Self::All),
            year => year.parse().ok().map(Self::PastYear),
        }
    }

    fn includes(self, day: NaiveDate, today: NaiveDate) -> bool {
        match self {
            Self::Month => day.year() == today.year() && day.month() == today.month(),
            Self::Year => day.year() == today.year(),
            Self::PastYear(year) => day.year() == year,
            Self::All => true,
        }
    }
}

/// Prior calendar years with history, most recent first, in the listener's time zone.
pub fn past_years<Tz: TimeZone>(plays: &[Play], now: DateTime<Tz>) -> Vec<i32> {
    let zone = now.timezone();
    plays
        .iter()
        .filter_map(|play| DateTime::from_timestamp(play.at, 0))
        .map(|at| at.with_timezone(&zone).year())
        .filter(|year| *year < now.year())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .rev()
        .collect()
}

/// A song or an artist and how much of it was heard.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranked {
    pub track: Track,
    pub plays: usize,
    pub minutes: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub seconds: u64,
    pub minutes: u64,
    pub plays: usize,
    pub songs: usize,
    pub artists: usize,
    pub albums: usize,
    pub first_play: Option<(NaiveDateTime, Track)>,
    pub top_songs: Vec<Ranked>,
    /// Each by the track of theirs heard most, which lends its picture.
    pub top_artists: Vec<Ranked>,
    pub top_albums: Vec<Ranked>,
    /// Minutes in each hour of the day.
    pub hours: [u64; 24],
    /// The same of each of the artists heard most, the first few, in their order; what is
    /// left of `hours` is everyone else's.
    pub hours_of: Vec<[u64; 24]>,
    pub busiest_day: Option<(NaiveDate, u64)>,
    /// The most days in a row with something heard.
    pub streak: u32,
    /// The song played most times in one day, when it was more than once.
    pub on_repeat: Option<(Track, usize)>,
}

/// How many songs and artists the tops hold.
const TOP: usize = 10;
/// How many of the artists heard most have hours of their own, the rest summed.
const STACKED: usize = 3;

/// A step of Replay told as a story, as Wrapped's are: one thing at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Intro,
    FirstPlay,
    Minutes,
    TopArtist,
    Songs,
    Albums,
    Artists,
    Hours,
    Facts,
    Tops,
}

impl Summary {
    /// The steps there is something to tell in, in the order they are told; none without plays.
    pub fn story(&self) -> Vec<Step> {
        self.steps(false)
    }

    /// The mobile story can also show the first play and browse album sleeves.
    pub fn mobile_story(&self) -> Vec<Step> {
        self.steps(true)
    }

    fn steps(&self, mobile: bool) -> Vec<Step> {
        if self.plays == 0 {
            return Vec::new();
        }
        let artists = !self.top_artists.is_empty();
        let facts = self.streak > 1 || self.busiest_day.is_some() || self.on_repeat.is_some();
        [
            (Step::Intro, true),
            (Step::FirstPlay, mobile && self.first_play.is_some()),
            (Step::Minutes, true),
            (Step::TopArtist, artists),
            (Step::Songs, !self.top_songs.is_empty()),
            (Step::Albums, mobile && !self.top_albums.is_empty()),
            (Step::Artists, artists),
            (
                Step::Hours,
                !mobile || self.hours.iter().any(|hour| *hour > 0),
            ),
            (Step::Facts, facts),
            (Step::Tops, true),
        ]
        .into_iter()
        .filter_map(|(step, told)| told.then_some(step))
        .collect()
    }
}

/// The history and slide sequence captured when the listener opens Replay.
pub struct StoryData {
    pub summary: Summary,
    pub steps: Vec<Step>,
}

/// The plays of `period` seen from `now`, summed up.
pub fn summarize<Tz: TimeZone>(plays: &[Play], period: Period, now: DateTime<Tz>) -> Summary {
    summarize_top(plays, period, now, TOP)
}

/// Like `summarize`, with the songs, artists and albums tops holding `top` entries.
pub fn summarize_top<Tz: TimeZone>(
    plays: &[Play],
    period: Period,
    now: DateTime<Tz>,
    top: usize,
) -> Summary {
    let zone = now.timezone();
    let today = now.date_naive();
    let window: Vec<_> = plays
        .iter()
        .filter_map(|play| {
            let at = DateTime::from_timestamp(play.at, 0)?.with_timezone(&zone);
            (at <= now && period.includes(at.date_naive(), today)).then_some((play, at))
        })
        .collect();
    let minutes =
        |list: &[&Play]| list.iter().map(|play| u64::from(play.seconds)).sum::<u64>() / 60;
    // Played most first; as often, heard longest.
    let rank = |groups: HashMap<String, Vec<&Play>>| {
        let mut ranked: Vec<Ranked> = groups
            .into_values()
            .map(|list| Ranked {
                track: favourite(&list).clone(),
                plays: list.len(),
                minutes: minutes(&list),
            })
            .collect();
        ranked.sort_by(|a, b| {
            b.plays
                .cmp(&a.plays)
                .then(b.minutes.cmp(&a.minutes))
                .then(a.track.title.cmp(&b.track.title))
                .then(a.track.artist.cmp(&b.track.artist))
                .then(a.track.id.cmp(&b.track.id))
        });
        ranked
    };
    let mut by_song: HashMap<String, Vec<&Play>> = HashMap::new();
    let mut by_artist: HashMap<String, Vec<&Play>> = HashMap::new();
    let mut by_album: HashMap<String, Vec<&Play>> = HashMap::new();
    let mut by_day: HashMap<NaiveDate, Vec<&Play>> = HashMap::new();
    let mut hours = [0u64; 24];
    for &(play, ref at) in &window {
        // One song however it was played: its video and its catalog track are heard as one.
        by_song.entry(song_key(&play.track)).or_default().push(play);
        let artist = main_artist(&play.track.artist);
        if !artist.is_empty() {
            by_artist
                .entry(artist.to_lowercase())
                .or_default()
                .push(play);
        }
        if let Some(album) = play
            .track
            .album
            .as_deref()
            .filter(|name| !name.trim().is_empty())
        {
            let key = play
                .track
                .album_id
                .clone()
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| {
                    format!(
                        "{}\u{1f}{}",
                        album.trim().to_lowercase(),
                        artist.to_lowercase()
                    )
                });
            by_album.entry(key).or_default().push(play);
        }
        hours[at.hour() as usize] += u64::from(play.seconds);
        by_day.entry(at.date_naive()).or_default().push(play);
    }
    let songs = by_song.len();
    let artists = by_artist.len();
    let on_repeat = by_day
        .values()
        .flat_map(|list| {
            let mut counts: HashMap<String, (usize, &Play)> = HashMap::new();
            for play in list {
                let entry = counts.entry(song_key(&play.track)).or_insert((0, play));
                entry.0 += 1;
                if play.at < entry.1.at {
                    entry.1 = play;
                }
            }
            counts.into_values().collect::<Vec<_>>()
        })
        .filter(|(count, _)| *count >= 2)
        .max_by(|a, b| {
            a.0.cmp(&b.0)
                .then(b.1.at.cmp(&a.1.at))
                .then(b.1.track.id.cmp(&a.1.track.id))
        })
        .map(|(count, play)| (play.track.clone(), count));
    let busiest_day = by_day
        .iter()
        .map(|(day, list)| (*day, minutes(list)))
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)));
    let mut days: Vec<NaiveDate> = by_day.keys().copied().collect();
    days.sort();
    let (mut streak, mut run) = (0u32, 0u32);
    for (index, day) in days.iter().enumerate() {
        run = if index > 0 && days[index - 1].succ_opt() == Some(*day) {
            run + 1
        } else {
            1
        };
        streak = streak.max(run);
    }
    let mut top_artists = rank(by_artist);
    for artist in &mut top_artists {
        artist.track.artist = main_artist(&artist.track.artist).to_owned();
    }
    top_artists.truncate(top);
    let mut top_songs = rank(by_song);
    top_songs.truncate(top);
    let albums = by_album.len();
    let mut top_albums = rank(by_album);
    top_albums.truncate(top);
    let hours_of = top_artists
        .iter()
        .take(STACKED)
        .map(|artist| {
            let name = artist.track.artist.to_lowercase();
            let mut seconds = [0u64; 24];
            for (play, at) in window
                .iter()
                .filter(|(play, _)| main_artist(&play.track.artist).to_lowercase() == name)
            {
                seconds[at.hour() as usize] += u64::from(play.seconds);
            }
            seconds.map(|seconds| seconds / 60)
        })
        .collect();
    let seconds = hours.iter().sum();
    let first_play = window
        .iter()
        .min_by_key(|(play, _)| (play.at, &play.track.id))
        .map(|(play, at)| (at.naive_local(), play.track.clone()));
    Summary {
        seconds,
        minutes: seconds / 60,
        plays: window.len(),
        songs,
        artists,
        albums,
        first_play,
        top_songs,
        top_artists,
        top_albums,
        hours: hours.map(|seconds| seconds / 60),
        hours_of,
        busiest_day,
        streak,
        on_repeat,
    }
}

/// Where a song's chorus starts, from its synced lyrics: the first time the line sung most
/// often is sung, in seconds. None without a line sung more than once.
pub fn chorus(lines: &[surco_core::lyrics::Line]) -> Option<f64> {
    let said = |line: &surco_core::lyrics::Line| line.text.trim().to_lowercase();
    let mut counts: HashMap<String, (usize, u64)> = HashMap::new();
    for line in lines
        .iter()
        .filter(|line| said(line).chars().filter(|c| c.is_alphanumeric()).count() >= 4)
    {
        let entry = counts.entry(said(line)).or_insert((0, line.at_ms));
        entry.0 += 1;
        entry.1 = entry.1.min(line.at_ms);
    }
    counts
        .into_values()
        .filter(|(count, _)| *count >= 2)
        // The most sung; of as many, the earliest.
        .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)))
        .map(|(_, at)| at as f64 / 1000.0)
}

/// Where a song's moment is guessed to be before its lyrics say: a third of the way in, or
/// its start if it is short.
pub fn moment(duration_ms: u64) -> f64 {
    let seconds = duration_ms as f64 / 1000.0;
    if seconds > 90.0 {
        (seconds * 0.35).round()
    } else {
        0.0
    }
}

/// The first of the artists a song's credit names.
/// A song as the tops count it: its title and its main artist, as two catalogs would both spell them.
pub(crate) fn song_key(track: &Track) -> String {
    let plain = surco_core::discover::plain;
    format!(
        "{}\u{1f}{}",
        plain(&track.title),
        plain(main_artist(&track.artist))
    )
}

/// The song a group of plays stands for: its most played, the first heard on a tie.
fn favourite<'a>(list: &[&'a Play]) -> &'a Track {
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    for (index, play) in list.iter().enumerate() {
        counts.entry(song_key(&play.track)).or_insert((0, index)).0 += 1;
    }
    let (_, first) = counts
        .into_values()
        .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)))
        .unwrap_or((0, 0));
    &list[first].track
}

pub(crate) fn main_artist(credit: &str) -> &str {
    let mut first = credit;
    // Not " y " or " & ": "Ciro y los Persas" and "Simon & Garfunkel" are one each.
    for separator in [", ", " feat. ", " ft. ", " featuring "] {
        if let Some((before, _)) = first.split_once(separator) {
            first = before;
        }
    }
    first.trim()
}

/// The part of the day most was heard in, by the hour it peaks at: night, morning, day or
/// evening, as Opentune names them.
pub fn part_of_day(hours: &[u64; 24]) -> Option<&'static str> {
    let parts: [(&str, &[usize]); 4] = [
        ("common-replay-night", &[22, 23, 0, 1, 2, 3, 4]),
        ("common-replay-morning", &[5, 6, 7, 8, 9, 10]),
        ("common-replay-day", &[11, 12, 13, 14, 15, 16]),
        ("common-replay-evening", &[17, 18, 19, 20, 21]),
    ];
    parts
        .iter()
        .map(|(key, part)| (*key, part.iter().map(|hour| hours[*hour]).sum::<u64>()))
        .filter(|(_, minutes)| *minutes > 0)
        .max_by_key(|(_, minutes)| *minutes)
        .map(|(key, _)| key)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_chorus_is_where_the_line_sung_most_is_first_sung() {
        let line = |at_ms: u64, text: &str| surco_core::lyrics::Line {
            words: Vec::new(),
            at_ms,
            text: text.into(),
        };
        let lines = [
            line(10_000, "First verse here"),
            line(40_000, "Oh oh, the chorus"),
            line(50_000, "Second verse"),
            line(80_000, "Oh oh, the chorus"),
            line(90_000, "oh"),
            line(95_000, "oh"),
            line(120_000, "OH OH, the chorus "),
        ];
        assert_eq!(
            super::chorus(&lines),
            Some(40.0),
            "short shouts do not count, case and spaces do not part lines"
        );
        assert_eq!(super::chorus(&lines[..1]), None);
        assert_eq!(super::moment(200_000), 70.0);
        assert_eq!(super::moment(60_000), 0.0);
    }

    #[test]
    fn the_story_tells_only_what_there_is_to_tell() {
        use super::Step::*;
        assert!(
            super::Summary::default().story().is_empty(),
            "nothing heard, nothing told"
        );
        let lone = super::Summary {
            plays: 1,
            ..Default::default()
        };
        assert_eq!(lone.story(), [Intro, Minutes, Hours, Tops]);
    }

    use super::*;
    use chrono::FixedOffset;

    fn track(id: &str, artist: &str) -> Track {
        Track {
            id: id.into(),
            title: id.into(),
            artist: artist.into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: 200_000,
            explicit: false,
        }
    }

    fn at(day: u32, hour: u32) -> i64 {
        // In Buenos Aires, three hours behind.
        chrono::NaiveDate::from_ymd_opt(2026, 10, day)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
            + 3 * 3600
    }

    #[test]
    fn an_artist_stands_for_the_song_of_theirs_heard_most() {
        let zone = FixedOffset::west_opt(3 * 3600).unwrap();
        let now = DateTime::from_timestamp(at(21, 12), 0)
            .unwrap()
            .with_timezone(&zone);
        let plays: Vec<Play> = ["once", "most", "most", "most"]
            .iter()
            .enumerate()
            .map(|(hour, id)| Play {
                track: track(id, "Cerati"),
                at: at(20, hour as u32),
                seconds: 180,
            })
            .collect();
        let summary = summarize(&plays, Period::Month, now);
        assert_eq!(summary.top_artists[0].track.id, "most");
    }

    #[test]
    fn a_song_heard_as_its_video_and_as_its_track_is_one_song() {
        let zone = FixedOffset::west_opt(3 * 3600).unwrap();
        let now = DateTime::from_timestamp(at(21, 12), 0)
            .unwrap()
            .with_timezone(&zone);
        let mut video = track("vyPS4noQkLk", "The Neighbourhood");
        video.title = "Reflections".into();
        let mut song = track("song-id", "The Neighbourhood, Other");
        song.title = "reflections".into();
        let plays = vec![
            Play {
                track: video,
                at: at(20, 9),
                seconds: 180,
            },
            Play {
                track: song,
                at: at(20, 10),
                seconds: 180,
            },
        ];
        let summary = summarize(&plays, Period::Month, now);
        assert_eq!(
            (
                summary.songs,
                summary.top_songs.len(),
                summary.top_songs[0].plays
            ),
            (1, 1, 2)
        );
    }

    #[test]
    fn a_month_of_plays_is_summed_up_who_and_what_most_and_when() {
        let zone = FixedOffset::west_opt(3 * 3600).unwrap();
        let now = DateTime::from_timestamp(at(21, 12), 0)
            .unwrap()
            .with_timezone(&zone);
        let play = |id: &str, artist: &str, at: i64, seconds: u32| Play {
            track: track(id, artist),
            at,
            seconds,
        };
        let plays = vec![
            play("old", "Cerati", self::at(1, 10) - 40 * 86_400, 600),
            play("a", "Soda Stereo", self::at(18, 22), 240),
            play("a", "Soda Stereo", self::at(19, 23), 240),
            play("a", "Soda Stereo", self::at(19, 23), 240),
            play("b", "Cerati, Soda Stereo", self::at(20, 9), 180),
            play("c", "Cerati", self::at(20, 22), 120),
        ];
        let summary = summarize(&plays, Period::Month, now);
        assert_eq!(
            (
                summary.plays,
                summary.songs,
                summary.artists,
                summary.minutes
            ),
            (5, 3, 2, 17)
        );
        assert_eq!(summary.top_songs[0].track.id, "a");
        assert_eq!(
            (summary.top_songs[0].plays, summary.top_songs[0].minutes),
            (3, 12)
        );
        assert_eq!(
            summary
                .top_artists
                .iter()
                .map(|artist| (artist.track.artist.as_str(), artist.plays))
                .collect::<Vec<_>>(),
            [("Soda Stereo", 3), ("Cerati", 2)]
        );
        assert_eq!(summary.streak, 3, "the 18th to the 20th");
        assert_eq!(
            summary
                .on_repeat
                .as_ref()
                .map(|(track, count)| (track.id.as_str(), *count)),
            Some(("a", 2))
        );
        assert_eq!(summary.busiest_day.map(|(day, _)| day.day()), Some(19));
        assert_eq!(summary.hours[23], 8, "in local hours");
        // Each artist heard most has their own hours, never more than all of them together.
        assert_eq!(summary.hours_of.len(), 2);
        assert!((0..24).all(|hour| summary
            .hours_of
            .iter()
            .map(|hours| hours[hour])
            .sum::<u64>()
            <= summary.hours[hour]));
        assert_eq!(part_of_day(&summary.hours), Some("common-replay-night"));
        assert_eq!(summarize(&plays, Period::All, now).plays, 6);
        assert_eq!(summarize(&[], Period::Year, now), Summary::default());
    }

    #[test]
    fn a_song_counts_as_played_after_thirty_seconds_or_half_a_short_one() {
        assert_eq!(counts_after(200.0), 30.0);
        assert_eq!(counts_after(40.0), 20.0);
        assert_eq!(counts_after(0.0), 30.0);
        assert_eq!(main_artist("Cerati, Soda Stereo"), "Cerati");
        assert_eq!(main_artist("Ciro y los Persas"), "Ciro y los Persas");
        assert_eq!(main_artist("Bizarrap feat. Shakira"), "Bizarrap");
    }

    #[test]
    fn past_years_and_first_play_follow_local_calendar_boundaries() {
        let zone = FixedOffset::west_opt(3 * 3600).unwrap();
        let now = zone
            .with_ymd_and_hms(2026, 7, 5, 12, 0, 0)
            .single()
            .unwrap();
        let before = zone
            .with_ymd_and_hms(2025, 12, 31, 23, 58, 0)
            .single()
            .unwrap();
        let after = before + chrono::Duration::minutes(5);
        let mut first = track("first", "An artist");
        first.album = Some("An album".into());
        let plays = [
            Play {
                track: track("second", "Another artist"),
                at: after.timestamp(),
                seconds: 86,
            },
            Play {
                track: first.clone(),
                at: before.timestamp(),
                seconds: 118,
            },
        ];

        assert_eq!(past_years(&plays, now), [2025]);
        let summary = summarize(&plays, Period::PastYear(2025), now);
        assert_eq!(summary.first_play, Some((before.naive_local(), first)));
        assert_eq!(summary.seconds, 118);
        assert_eq!(
            summary.top_albums[0].track.album.as_deref(),
            Some("An album")
        );
        assert!(summary.mobile_story().contains(&Step::Albums));
        assert!(!summarize(&plays, Period::Year, now)
            .mobile_story()
            .contains(&Step::Albums));
    }
}
