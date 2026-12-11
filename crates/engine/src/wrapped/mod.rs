//! Annual listening reports shared by Surco's Wrapped views.
#![forbid(unsafe_code)]

mod aggregate;
mod eras;
mod fixtures;
mod report;

pub use aggregate::{artist_key, from_history, from_history_for_year};
pub use report::{
    AnnualWindow, FirstPlay, GenreRank, GenreStats, Highlights, HistoryCoverage, ListeningAge,
    ListeningTotals, MetricSource, MusicPlace, Ranked, WindowError, WrappedReport,
};
