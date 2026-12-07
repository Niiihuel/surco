use chrono::NaiveDate;
use surco_core::{AlbumRef, ArtistRef, Track};

use super::report::*;

impl WrappedReport {
    /// A deterministic Spanish-language demo with complete synthetic coverage through Dec 6.
    /// Catalog labels are illustrative. The IDs are local fixture references and resolve to no
    /// media provider. Opening the demo requires neither a listening history nor artwork URLs.
    pub fn demo_2026() -> Self {
        let brillas = track("brillas", "Brillas", "León Larregui", "Solstis", 226_000);
        let puente = track("puente", "Puente", "Gustavo Cerati", "Bocanada", 274_000);
        let tuyo = track("tuyo", "Tuyo", "Rodrigo Amarante", "Tuyo", 180_000);
        let tesoro = track(
            "el-tesoro",
            "El tesoro",
            "Él Mató a un Policía Motorizado",
            "La síntesis O'Konor",
            252_000,
        );
        let me_voy = track(
            "si-me-voy",
            "Si me voy antes que vos",
            "Jaime Roos",
            "Brindis por Pierrot",
            223_000,
        );
        let caballo = track("cavalo", "Cavalo", "Rodrigo Amarante", "Cavalo", 219_000);

        Self {
            // Jan 1, 2026 to Jan 1, 2027 in Córdoba (UTC−03), observed through Dec 6, 23:59:59.
            period: AnnualWindow { year: 2026, start: 1_767_236_400, end: 1_798_772_400, cutoff: 1_796_612_399 },
            coverage: HistoryCoverage::Complete,
            totals: ListeningTotals {
                listened_seconds: 1_589_280,
                plays: 7_812,
                distinct_tracks: 1_326,
                distinct_artists: 418,
                distinct_albums: 214,
            },
            first_play: Some(FirstPlay { played_at: 1_767_238_980, track: tesoro.clone() }),
            top_tracks: [(&brillas, 126, 25_452), (&puente, 101, 24_636), (&tuyo, 92, 14_820), (&tesoro, 86, 19_410), (&me_voy, 74, 14_255)]
                .into_iter()
                .map(|(track, plays, seconds)| ranked(track.clone(), track, plays, seconds))
                .collect(),
            top_artists: [(&puente, 394, 88_440), (&tesoro, 342, 76_860), (&brillas, 308, 63_840), (&tuyo, 246, 49_500), (&me_voy, 191, 39_120)]
                .into_iter()
                .map(|(track, plays, seconds)| {
                    let artist = ArtistRef {
                        id: format!("demo:artist:{}", track.artist),
                        name: track.artist.clone(),
                        subscribers: None,
                        artwork_url: None,
                    };
                    ranked(artist, track, plays, seconds)
                })
                .collect(),
            top_albums: [(&puente, "1999", 169, 41_460), (&tesoro, "2017", 155, 34_800), (&brillas, "2012", 144, 29_160), (&caballo, "2013", 115, 23_520), (&me_voy, "1985", 104, 20_940)]
                .into_iter()
                .filter_map(|(track, year, plays, seconds)| {
                    let album = AlbumRef {
                        id: track.album_id.clone()?,
                        title: track.album.clone()?,
                        artist: Some(track.artist.clone()),
                        year: year.into(),
                        artwork_url: None,
                    };
                    Some(ranked(album, track, plays, seconds))
                })
                .collect(),
            listening_age: Some(ListeningAge { years: 31, era: 2012, source: MetricSource::Synthetic }),
            genres: Some(GenreStats {
                distinct: 37,
                classified_plays: 6_980,
                top: [("Indie latino", 1_183, &tesoro), ("Rock argentino", 1_021, &puente), ("Synth-pop", 721, &brillas), ("MPB", 595, &caballo), ("Candombe", 384, &me_voy)]
                    .into_iter()
                    .map(|(name, plays, track)| GenreRank { name: name.into(), plays, preview: Some(track.clone()) })
                    .collect(),
                source: MetricSource::Synthetic,
            }),
            music_place: Some(MusicPlace {
                city: "Montevideo".into(),
                country: "Uruguay".into(),
                reason: "Entre el candombe y el indie rioplatense, tu año sonó cerca del Río de la Plata.".into(),
                source: MetricSource::Synthetic,
            }),
            highlights: Highlights {
                busiest_day: NaiveDate::from_ymd_opt(2026, 8, 15).map(|day| (day, 28_080)),
                streak_days: 34,
                most_repeated: Some((brillas, 9)),
            },
        }
    }
}

fn track(id: &str, title: &str, artist: &str, album: &str, duration_ms: u64) -> Track {
    Track {
        id: format!("demo:track:{id}"),
        title: title.into(),
        artist: artist.into(),
        artist_id: Some(format!("demo:artist:{artist}")),
        album: Some(album.into()),
        album_id: Some(format!("demo:album:{artist}:{album}")),
        artwork_url: None,
        duration_ms,
        explicit: false,
    }
}

fn ranked<T>(item: T, preview: &Track, plays: u64, listened_seconds: u64) -> Ranked<T> {
    Ranked {
        item,
        plays,
        listened_seconds,
        preview: Some(preview.clone()),
        // A bell around June, the shape the year-end charts show.
        monthly: std::array::from_fn(|month| {
            let weight = [1, 2, 3, 5, 8, 13, 9, 6, 4, 3, 2, 1][month];
            u32::try_from(plays * weight / 57).unwrap_or(u32::MAX)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_is_repeatable_and_has_the_requested_listening_total() {
        let report = WrappedReport::demo_2026();
        assert_eq!(report, WrappedReport::demo_2026());
        assert_eq!(report.totals.minutes(), 26_488);
    }

    #[test]
    fn demo_covers_all_slides_with_ranked_items_and_fixture_media() {
        let report = WrappedReport::demo_2026();
        assert_eq!(report.coverage, HistoryCoverage::Complete);
        assert_eq!(report.period.year(), 2026);
        let first = report.first_play.as_ref().expect("demo introduction");
        assert!(report.period.includes(first.played_at));
        assert_eq!(
            report.listening_age.map(|age| (age.years, age.era)),
            Some((31, 2012))
        );
        assert_eq!(
            report.music_place.as_ref().map(|place| place.city.as_str()),
            Some("Montevideo")
        );
        assert_eq!(
            report.genres.as_ref().map(|genres| genres.top.len()),
            Some(5)
        );
        assert_eq!(
            [
                report.top_tracks.len(),
                report.top_artists.len(),
                report.top_albums.len()
            ],
            [5; 3]
        );
        assert!(report
            .top_tracks
            .windows(2)
            .all(|pair| pair[0].plays >= pair[1].plays));
        assert!(
            report
                .top_tracks
                .iter()
                .all(|rank| rank.item.id.starts_with("demo:track:")
                    && rank.item.artwork_url.is_none())
        );
    }
}
