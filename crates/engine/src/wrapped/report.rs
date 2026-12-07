use std::fmt;

use chrono::NaiveDate;
use surco_core::{AlbumRef, ArtistRef, Track};

/// A local calendar year with UTC boundaries, expressed in Unix seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnnualWindow {
    pub(super) year: u16,
    pub(super) start: i64,
    pub(super) end: i64,
    pub(super) cutoff: i64,
}

/// The bounds or cutoff of the annual report were inconsistent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowError {
    InvalidYear,
    InvalidBounds,
    CutoffOutsideYear,
}

impl fmt::Display for WindowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidYear => "the report year must be in 1..=9999",
            Self::InvalidBounds => "the end of the year must follow its start",
            Self::CutoffOutsideYear => "the report cutoff must be within the year",
        })
    }
}

impl std::error::Error for WindowError {}

impl AnnualWindow {
    /// Creates a window over `[start, end)` with an inclusive snapshot `cutoff`.
    ///
    /// The caller resolves the local year's boundaries in its time zone before converting them
    /// to Unix seconds. Returns an error if the year is out of range or the times are inconsistent.
    pub fn new(year: u16, start: i64, end: i64, cutoff: i64) -> Result<Self, WindowError> {
        if !(1..=9999).contains(&year) {
            return Err(WindowError::InvalidYear);
        }
        if start >= end {
            return Err(WindowError::InvalidBounds);
        }
        if !(start..end).contains(&cutoff) {
            return Err(WindowError::CutoffOutsideYear);
        }
        Ok(Self {
            year,
            start,
            end,
            cutoff,
        })
    }

    pub const fn year(self) -> u16 {
        self.year
    }

    /// Tests the timestamp of the start of a listen against this snapshot.
    pub fn includes(self, played_at: i64) -> bool {
        (self.start..=self.cutoff).contains(&played_at)
    }

    /// Start of the calendar year, start of the following year and snapshot cutoff.
    pub const fn bounds(self) -> (i64, i64, i64) {
        (self.start, self.end, self.cutoff)
    }
}

/// How much history is available between the period's start and its cutoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryCoverage {
    /// The source can account for the window through the report's cutoff.
    Complete,
    /// Earlier listens may have been lost. The boundary is Unix seconds when known.
    Partial { retained_from: Option<i64> },
    /// The source cannot establish how far back the history goes.
    Unknown,
}

/// Totals over the history used for this report, in whole seconds and item counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListeningTotals {
    pub listened_seconds: u64,
    pub plays: u64,
    pub distinct_tracks: u32,
    pub distinct_artists: u32,
    pub distinct_albums: u32,
}

impl ListeningTotals {
    pub const fn minutes(self) -> u64 {
        self.listened_seconds / 60
    }
}

/// One item in a ranking, ordered by the report provider. A preview is optional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked<T> {
    pub item: T,
    pub plays: u64,
    pub listened_seconds: u64,
    pub preview: Option<Track>,
    /// Plays in each month of the year, January first.
    pub monthly: [u32; 12],
}

/// The earliest retained listen in the period, timestamped in Unix seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstPlay {
    pub played_at: i64,
    pub track: Track,
}

/// Provenance of a metric that needs more than the local play history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricSource {
    Catalog,
    Editorial,
    Synthetic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenreRank {
    pub name: String,
    pub plays: u64,
    pub preview: Option<Track>,
}

/// Genre diversity and ranking over the subset of listens that could be classified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenreStats {
    pub distinct: u32,
    pub classified_plays: u64,
    pub top: Vec<GenreRank>,
    pub source: MetricSource,
}

/// An estimate based on listening metadata, independent of the listener's real age.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListeningAge {
    pub years: u16,
    /// The representative release year of what was heard, such as 2012.
    pub era: u16,
    pub source: MetricSource,
}

/// A place associated with musical taste by the data source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicPlace {
    pub city: String,
    pub country: String,
    pub reason: String,
    pub source: MetricSource,
}

/// Listening highlights. The busiest day's duration is measured in seconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Highlights {
    pub busiest_day: Option<(NaiveDate, u64)>,
    pub streak_days: u32,
    pub most_repeated: Option<(Track, u64)>,
}

/// A snapshot of a year of listening, with the available coverage and optional enrichment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrappedReport {
    pub period: AnnualWindow,
    pub coverage: HistoryCoverage,
    pub totals: ListeningTotals,
    pub first_play: Option<FirstPlay>,
    pub top_tracks: Vec<Ranked<Track>>,
    pub top_artists: Vec<Ranked<ArtistRef>>,
    pub top_albums: Vec<Ranked<AlbumRef>>,
    pub listening_age: Option<ListeningAge>,
    pub genres: Option<GenreStats>,
    pub music_place: Option<MusicPlace>,
    pub highlights: Highlights,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annual_window_includes_both_start_and_cutoff_but_excludes_future_listens() {
        let period = AnnualWindow::new(2026, 10, 100, 80).expect("valid bounds");
        assert_eq!(
            [9, 10, 80, 81, 100].map(|at| period.includes(at)),
            [false, true, true, false, false]
        );
    }

    #[test]
    fn annual_window_rejects_invalid_year_bounds_and_cutoff() {
        assert_eq!(
            AnnualWindow::new(0, 10, 100, 80),
            Err(WindowError::InvalidYear)
        );
        assert_eq!(
            AnnualWindow::new(2026, 100, 10, 80),
            Err(WindowError::InvalidBounds)
        );
        assert_eq!(
            AnnualWindow::new(2026, 10, 100, 100),
            Err(WindowError::CutoffOutsideYear)
        );
    }

    #[test]
    fn partial_and_unknown_coverage_remain_distinct_without_an_earliest_listen() {
        assert_ne!(
            HistoryCoverage::Partial {
                retained_from: None
            },
            HistoryCoverage::Unknown
        );
    }
}
