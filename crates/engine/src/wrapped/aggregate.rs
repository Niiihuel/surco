//! The year so far, read from the listens kept on the device.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Local, TimeZone};

use surco_core::{AlbumRef, ArtistRef, Track};

use super::eras::era;
use super::report::{
    AnnualWindow, FirstPlay, GenreRank, GenreStats, Highlights, HistoryCoverage, ListeningAge,
    ListeningTotals, MetricSource, Ranked, WrappedReport,
};
use crate::replay::{main_artist, song_key, summarize_top, Period, Play};

/// How many of an artist's tags count, the first ones being the most relevant.
const TAGS_PER_ARTIST: usize = 3;
/// How many genres the report ranks.
const TOP_GENRES: usize = 5;
/// How many songs, artists and albums the report ranks.
const TOP: usize = 20;
/// The plays the device keeps before it may have dropped the oldest ones.
const RETAINED_PLAYS: usize = 5000;

/// Lowercased main artist of a credit: the key genres are cached under.
pub fn artist_key(credit: &str) -> String {
    main_artist(credit).trim().to_lowercase()
}

/// The first tags of a credit's artist, lowercased.
fn tags_of(credit: &str, genres: &HashMap<String, Vec<String>>) -> Vec<String> {
    genres
        .get(&artist_key(credit))
        .map_or_else(Vec::new, |tags| {
            tags.iter()
                .take(TAGS_PER_ARTIST)
                .map(|tag| tag.trim().to_lowercase())
                .collect()
        })
}

/// The month counts of an artist, apart from songs and albums that share its text.
fn artist_bucket(track: &Track) -> String {
    format!("artist\u{1f}{}", artist_key(&track.artist))
}

/// The month counts of an album: its id, else its title with the artist, as Replay groups them.
fn album_bucket(track: &Track) -> String {
    let id = track.album_id.as_deref().filter(|id| !id.is_empty());
    let title = track
        .album
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    format!(
        "album\u{1f}{}",
        id.map_or_else(
            || format!("{title}\u{1f}{}", artist_key(&track.artist)),
            str::to_owned
        )
    )
}

/// Capitalizes the first letter of a tag for display: "dream pop" is "Dream pop".
fn display(tag: &str) -> String {
    let mut chars = tag.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Saturates a count into the report's 32-bit counters.
fn small(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// The year so far, from the listens kept. None when nothing was heard this year.
pub fn from_history(
    plays: &[Play],
    now: DateTime<Local>,
    artist_artwork: &dyn Fn(&Track) -> Option<String>,
    genres: &HashMap<String, Vec<String>>, // key: artist_key(..), value: tags, most relevant first
) -> Option<WrappedReport> {
    from_history_for_year(plays, now.year(), now, artist_artwork, genres)
}

/// An annual report from retained history, bounded by the selected year and today's cutoff.
pub fn from_history_for_year(
    plays: &[Play],
    year: i32,
    now: DateTime<Local>,
    artist_artwork: &dyn Fn(&Track) -> Option<String>,
    genres: &HashMap<String, Vec<String>>,
) -> Option<WrappedReport> {
    let year_number = u16::try_from(year).ok().filter(|year| (1..=9999).contains(year))?;
    if year > now.year() {
        return None;
    }
    let summary = summarize_top(plays, Period::PastYear(year), now, TOP);
    if summary.plays == 0 {
        return None;
    }
    let start = Local
        .with_ymd_and_hms(year, 1, 1, 0, 0, 0)
        .earliest()?
        .timestamp();
    let end = Local
        .with_ymd_and_hms(year + 1, 1, 1, 0, 0, 0)
        .earliest()?
        .timestamp();
    let cutoff = now.timestamp().min(end - 1);
    let period = AnnualWindow::new(year_number, start, end, cutoff).ok()?;
    let oldest = plays.iter().map(|play| play.at).min()?;
    let coverage = if plays.len() >= RETAINED_PLAYS && oldest > start {
        HistoryCoverage::Partial {
            retained_from: Some(oldest),
        }
    } else {
        HistoryCoverage::Complete
    };
    let totals = ListeningTotals {
        listened_seconds: summary.seconds,
        plays: summary.plays as u64,
        distinct_tracks: small(summary.songs),
        distinct_artists: small(summary.artists),
        distinct_albums: small(summary.albums),
    };
    let first_play = summary.first_play.as_ref().and_then(|(at, track)| {
        Some(FirstPlay {
            played_at: Local.from_local_datetime(at).earliest()?.timestamp(),
            track: track.clone(),
        })
    });
    // Plays per month of every song, artist and album, keyed as the summary groups them.
    let mut months: HashMap<String, [u32; 12]> = HashMap::new();
    for play in plays.iter().filter(|play| period.includes(play.at)) {
        let Some(month) = Local
            .timestamp_opt(play.at, 0)
            .single()
            .map(|at| at.month0() as usize)
        else {
            continue;
        };
        for key in [
            song_key(&play.track),
            artist_bucket(&play.track),
            album_bucket(&play.track),
        ] {
            months.entry(key).or_default()[month] += 1;
        }
    }
    let monthly = |key: String| months.get(&key).copied().unwrap_or_default();
    let top_tracks = summary
        .top_songs
        .iter()
        .map(|rank| Ranked {
            item: rank.track.clone(),
            plays: rank.plays as u64,
            listened_seconds: rank.minutes * 60,
            preview: Some(rank.track.clone()),
            monthly: monthly(song_key(&rank.track)),
        })
        .collect();
    let top_artists = summary
        .top_artists
        .iter()
        .map(|rank| Ranked {
            item: ArtistRef {
                id: rank.track.artist_id.clone().unwrap_or_default(),
                name: main_artist(&rank.track.artist).to_owned(),
                subscribers: None,
                artwork_url: artist_artwork(&rank.track),
            },
            plays: rank.plays as u64,
            listened_seconds: rank.minutes * 60,
            preview: Some(rank.track.clone()),
            monthly: monthly(artist_bucket(&rank.track)),
        })
        .collect();
    let top_albums = summary
        .top_albums
        .iter()
        .map(|rank| Ranked {
            item: AlbumRef {
                id: rank.track.album_id.clone().unwrap_or_default(),
                title: rank.track.album.clone().unwrap_or_default(),
                artist: Some(main_artist(&rank.track.artist).to_owned()),
                year: String::new(),
                artwork_url: rank.track.artwork_url.clone(),
            },
            plays: rank.plays as u64,
            listened_seconds: rank.minutes * 60,
            preview: Some(rank.track.clone()),
            monthly: monthly(album_bucket(&rank.track)),
        })
        .collect();

    // Each tag a play's artist has is one credit to that tag; eras are weighed by these credits.
    let mut counts: HashMap<String, u64> = HashMap::new();
    let mut classified = 0u64;
    let (mut eras_sum, mut eras_count) = (0f64, 0u64);
    for play in plays.iter().filter(|play| period.includes(play.at)) {
        let tags = tags_of(&play.track.artist, genres);
        if tags.is_empty() {
            continue;
        }
        classified += 1;
        for tag in tags {
            if let Some(year) = era(&tag) {
                eras_sum += f64::from(year);
                eras_count += 1;
            }
            *counts.entry(tag).or_default() += 1;
        }
    }
    let genre_stats = (classified > 0).then(|| {
        let mut ranked: Vec<(&String, &u64)> = counts.iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let top = ranked
            .into_iter()
            .take(TOP_GENRES)
            .map(|(tag, plays)| GenreRank {
                name: display(tag),
                plays: *plays,
                preview: summary
                    .top_songs
                    .iter()
                    .find(|rank| tags_of(&rank.track.artist, genres).contains(tag))
                    .map(|rank| rank.track.clone()),
            })
            .collect();
        GenreStats {
            distinct: small(counts.len()),
            classified_plays: classified,
            top,
            source: MetricSource::Catalog,
        }
    });
    let listening_age = (eras_count > 0).then(|| {
        let typical = (eras_sum / eras_count as f64).round() as i32;
        let years = (year - typical + 17).clamp(10, 90) as u16;
        ListeningAge {
            years,
            era: typical as u16,
            source: MetricSource::Catalog,
        }
    });
    let highlights = Highlights {
        busiest_day: summary
            .busiest_day
            .map(|(day, minutes)| (day, minutes * 60)),
        streak_days: summary.streak,
        most_repeated: summary
            .on_repeat
            .map(|(track, count)| (track, count as u64)),
    };
    Some(WrappedReport {
        period,
        coverage,
        totals,
        first_play,
        top_tracks,
        top_artists,
        top_albums,
        listening_age,
        genres: genre_stats,
        music_place: None,
        highlights,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use chrono::{Local, NaiveDate, TimeZone};
    use surco_core::Track;

    use super::*;

    fn at(day: u32, hour: u32) -> i64 {
        Local
            .with_ymd_and_hms(2026, 6, day, hour, 0, 0)
            .single()
            .unwrap()
            .timestamp()
    }

    fn now() -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 6, 15, 12, 0, 0)
            .single()
            .unwrap()
    }

    /// `album` is its name and its catalog id, which may be empty.
    fn play(id: &str, artist: &str, album: Option<(&str, &str)>, at: i64, seconds: u32) -> Play {
        let track = Track {
            id: id.into(),
            title: id.to_uppercase(),
            artist: artist.into(),
            artist_id: (!artist.is_empty()).then(|| format!("artist:{artist}")),
            album: album.map(|(name, _)| name.into()),
            album_id: album.map(|(_, id)| id.into()),
            artwork_url: None,
            duration_ms: 200_000,
            explicit: false,
        };
        Play { track, at, seconds }
    }

    fn plays() -> Vec<Play> {
        vec![
            play(
                "a",
                "Soda Stereo",
                Some(("Canción animal", "alb-1")),
                at(1, 10),
                240,
            ),
            play(
                "a",
                "Soda Stereo",
                Some(("Canción animal", "alb-1")),
                at(2, 10),
                240,
            ),
            play(
                "a",
                "Soda Stereo",
                Some(("Canción animal", "alb-1")),
                at(2, 18),
                240,
            ),
            play("b", "Cerati, Soda Stereo", None, at(4, 9), 180),
            play("c", "Unknown Band", Some(("Single", "")), at(4, 11), 200),
            play("d", "", None, at(4, 12), 90),
        ]
    }

    fn genres() -> HashMap<String, Vec<String>> {
        HashMap::from([
            (
                "soda stereo".to_owned(),
                vec![
                    "Rock argentino".to_owned(),
                    "alternative rock".into(),
                    "synth-pop".into(),
                    "rock en español".into(),
                ],
            ),
            ("cerati".to_owned(), vec!["rock argentino".into()]),
        ])
    }

    fn report(plays: &[Play]) -> Option<WrappedReport> {
        from_history(plays, now(), &|_: &Track| None::<String>, &genres())
    }

    #[test]
    fn a_past_year_includes_its_last_second_and_ignores_other_years() {
        let last = Local.with_ymd_and_hms(2025, 12, 31, 23, 59, 59)
            .single().unwrap().timestamp();
        let plays = [
            play("older", "Soda Stereo", None, last, 130),
            play("newer", "Cerati", None, at(1, 10), 500),
        ];
        let report = from_history_for_year(&plays, 2025, now(), &|_| None, &genres()).unwrap();

        assert_eq!(report.period.year(), 2025);
        assert_eq!(report.period.bounds().2, last);
        assert_eq!(report.totals.plays, 1);
        assert_eq!(report.top_tracks[0].item.id, "older");
    }

    #[test]
    fn totals_and_rankings_follow_what_was_heard() {
        let report = report(&plays()).expect("heard this year");
        assert_eq!(
            report.totals,
            ListeningTotals {
                listened_seconds: 1190,
                plays: 6,
                distinct_tracks: 4,
                distinct_artists: 3,
                distinct_albums: 2
            }
        );
        assert_eq!(report.top_tracks[0].item.id, "a");
        assert_eq!(
            (
                report.top_tracks[0].plays,
                report.top_tracks[0].listened_seconds
            ),
            (3, 720)
        );
        assert_eq!(report.top_artists[0].item.name, "Soda Stereo");
        assert_eq!(report.top_artists[0].plays, 3);
        assert_eq!(report.top_albums[0].item.id, "alb-1");
        assert_eq!(
            report
                .first_play
                .map(|first| (first.played_at, first.track.id)),
            Some((at(1, 10), "a".to_owned()))
        );
    }

    #[test]
    fn genres_are_the_first_tags_ranked_and_the_age_is_the_weighted_era() {
        let report = report(&plays()).expect("heard this year");
        let genres = report.genres.expect("some plays are classified");
        assert_eq!(
            (genres.distinct, genres.classified_plays),
            (3, 4),
            "a fourth tag of the artist is not counted"
        );
        assert_eq!(
            genres
                .top
                .iter()
                .map(|genre| (genre.name.as_str(), genre.plays))
                .collect::<Vec<_>>(),
            [
                ("Rock argentino", 4),
                ("Alternative rock", 3),
                ("Synth-pop", 3)
            ]
        );
        assert_eq!(
            genres.top[0]
                .preview
                .as_ref()
                .map(|track| track.id.as_str()),
            Some("a")
        );
        // Ten credits: four from 1988, three from 1996 and three from 1984; their mean is 1989.2.
        assert_eq!(
            report.listening_age,
            Some(ListeningAge {
                years: 54,
                era: 1989,
                source: MetricSource::Catalog
            })
        );
    }

    #[test]
    fn highlights_count_the_busiest_day_the_streak_and_the_song_on_repeat() {
        let report = report(&plays()).expect("heard this year");
        assert_eq!(
            report.highlights.busiest_day,
            NaiveDate::from_ymd_opt(2026, 6, 2).map(|day| (day, 480))
        );
        assert_eq!(
            report.highlights.streak_days, 2,
            "the 1st and 2nd, then the 4th"
        );
        assert_eq!(
            report
                .highlights
                .most_repeated
                .as_ref()
                .map(|(track, count)| (track.id.as_str(), *count)),
            Some(("a", 2))
        );
    }

    #[test]
    fn a_year_without_plays_has_no_report() {
        let last_year: Vec<Play> = plays()
            .into_iter()
            .map(|play| Play {
                at: play.at - 200 * 86_400,
                ..play
            })
            .collect();
        assert!(report(&last_year).is_none());
        assert!(report(&[]).is_none());
    }

    #[test]
    fn tracks_without_an_artist_are_counted_without_panicking() {
        let report = report(&[play("d", "", None, at(4, 12), 90)]).expect("heard this year");
        assert_eq!(
            (report.totals.plays, report.totals.distinct_artists),
            (1, 0)
        );
        assert!(report.top_artists.is_empty());
        assert!(report.genres.is_none());
        assert!(report.listening_age.is_none());
    }

    #[test]
    fn artist_keys_are_the_lowercased_main_artist() {
        assert_eq!(artist_key("Cerati, Soda Stereo"), "cerati");
        assert_eq!(artist_key("  Gustavo Cerati "), "gustavo cerati");
    }
}
