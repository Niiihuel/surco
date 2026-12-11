use chrono::NaiveDate;
use surco_core::{AlbumRef, ArtistRef, Track};

use super::report::*;

impl WrappedReport {
    /// A deterministic example with synthetic listening statistics and real YouTube Music media.
    pub fn demo_2026() -> Self {
        let larregui = artist(
            "León Larregui",
            "UC2oR7fJ0HDiHy76vOzNduqQ",
            "https://lh3.googleusercontent.com/lc-DbPSZu95Zrtccm2d37yX38YPP0aY3dQwOejhpb6TzVLEVl0aTcuMqUsD2P023I7TKyrUIvzHmEA=w120-h120-p-l90-rj",
        );
        let cerati = artist(
            "Gustavo Cerati",
            "UCUdjkQsRH3EgFvbVWNznYPQ",
            "https://lh3.googleusercontent.com/9ezj35tcKQflXRaNwymPeg4SMqXr918O20J_Cr-lEblgz4TO-bYg4Dz6pbKaYqEzmRTT7i2H3BZycMo=w120-h120-p-l90-rj",
        );
        let amarante = artist(
            "Rodrigo Amarante",
            "UCRnxR4IhpLckC3PD2-XrIRw",
            "https://lh3.googleusercontent.com/zlBFy80m5Oyakihgy_khaADJcTTGiKW6HakYn1XpboQLS-yj55S1NPich9g1eOgwQbI0xeZGsTU_tw=w120-h120-p-l90-rj",
        );
        let el_mato = artist(
            "Él Mató a un Policía Motorizado",
            "UCCxKQDMyzO9iUrQREgHV4Nw",
            "https://lh3.googleusercontent.com/ggBMj1ERnakZiS-xYCmb5W-XBTQfKPXqUwF9FAYTtsL-e0V25ONJftNN5o9y-9kXJBBjLzRB23inFR0=w120-h120-p-l90-rj",
        );
        let roos = artist(
            "Jaime Roos",
            "UCys_scMZ8sweY_gw4KyTclw",
            "https://yt3.googleusercontent.com/wUCMHW26wMSqi0c4_qUKT76tp0-TmKrLch2eDheMizrdmG46nTJdOMwu3c9zsRT5LwQZICPu7ui624JK0w=w120-h120-l90-rj",
        );
        let solstis = album(
            "Solstis", "MPREb_sCqMRpnibI8", &larregui, "2012",
            "https://yt3.googleusercontent.com/ujvGovR-ZK5SHKpz_tfySXHaF-hGh2zMj7DdJrc6WWENx1L8AdAb4YZ0hSFoCplCmNQQ4PKiC6hLjNs=w120-h120-l90-rj",
        );
        let bocanada = album(
            "Bocanada", "MPREb_nIIZjhCkjeK", &cerati, "1999",
            "https://yt3.googleusercontent.com/w_XbOpZ41vU-cA6pwTQTh52H75q-_l6Nn-Rq1dqp7QrBVLmlpxJ4IuwVtOdKYfeYg30MvzJvVjzxcpc3=w120-h120-s-l90-rj",
        );
        let narcos = album(
            "Tuyo (Narcos Theme)", "MPREb_XQjaSQz86Fo", &amarante, "2015",
            "https://yt3.googleusercontent.com/erJu0ILxJeK7ENdLUbXGhlGSH9YzYdR89Rl_ZEeUdf7uStcCbj8WRD-FGDcCCkzoeP3aRngKOR8QUaEY=w120-h120-l90-rj",
        );
        let sintesis = album(
            "La síntesis O'Konor", "MPREb_wPrL1lf9vFB", &el_mato, "2017",
            "https://yt3.googleusercontent.com/m7hDbe8JmlTPSFXROZiJX53WWEo-3aUgvcAATnqsrO7ynF31b4L9UqCRWQ3ZhqrX2GVA0f9KTG2Vakkk=w120-h120-l90-rj",
        );
        let antes = album(
            "Si me voy antes que vos", "MPREb_qp3zLxTOrS6", &roos, "",
            "https://yt3.googleusercontent.com/2RpcBlpw6Wwmx249NlqcuZ_cgus20jEVXu1jCjH_ZikSEeoynGt_XZPbLeekMDD42crRw8Wbd0pBI7I=w120-h120-l90-rj",
        );
        let cavalo = album(
            "Cavalo", "MPREb_kvNugkv8YOb", &amarante, "2013",
            "https://yt3.googleusercontent.com/bYcffC2EO0EDZlSd7qynuC1M_GKCqY3Gxvr6onwVqlqb0GLmjOVS5GNZUUiWWFdMkDHwJIURYGTJ3PI_Aw=w120-h120-l90-rj",
        );

        let brillas = track("ZRVIVpgAraA", "Brillas", &larregui, &solstis, 226_000);
        let puente = track("4F-5KEN3Ljg", "Puente", &cerati, &bocanada, 274_000);
        let tuyo = track("qdQP6RLZBDM", "Tuyo", &amarante, &narcos, 90_000);
        let tesoro = track("AwTY2Tj4gz8", "El tesoro", &el_mato, &sintesis, 272_000);
        let me_voy = track(
            "vZs17UmuT8k",
            "Si me voy antes que vos",
            &roos,
            &antes,
            284_000,
        );
        let caballo = track("yJhspa1794c", "Cavalo", &amarante, &cavalo, 157_000);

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
            top_artists: [(cerati, &puente, 394, 88_440), (el_mato, &tesoro, 342, 76_860), (larregui, &brillas, 308, 63_840), (amarante, &tuyo, 246, 49_500), (roos, &me_voy, 191, 39_120)]
                .into_iter()
                .map(|(artist, track, plays, seconds)| ranked(artist, track, plays, seconds))
                .collect(),
            top_albums: [(bocanada, &puente, 169, 41_460), (sintesis, &tesoro, 155, 34_800), (solstis, &brillas, 144, 29_160), (cavalo, &caballo, 115, 23_520), (antes, &me_voy, 104, 20_940)]
                .into_iter()
                .map(|(album, track, plays, seconds)| ranked(album, track, plays, seconds))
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
            music_place: None,
            highlights: Highlights {
                busiest_day: NaiveDate::from_ymd_opt(2026, 8, 15).map(|day| (day, 28_080)),
                streak_days: 34,
                most_repeated: Some((brillas, 9)),
            },
        }
    }
}

fn artist(name: &str, id: &str, photo: &str) -> ArtistRef {
    ArtistRef {
        id: id.into(),
        name: name.into(),
        subscribers: None,
        artwork_url: Some(photo.into()),
    }
}

fn album(title: &str, id: &str, artist: &ArtistRef, year: &str, cover: &str) -> AlbumRef {
    AlbumRef {
        id: id.into(),
        title: title.into(),
        artist: Some(artist.name.clone()),
        year: year.into(),
        artwork_url: Some(cover.into()),
    }
}

fn track(id: &str, title: &str, artist: &ArtistRef, album: &AlbumRef, duration_ms: u64) -> Track {
    Track {
        id: id.into(),
        title: title.into(),
        artist: artist.name.clone(),
        artist_id: Some(artist.id.clone()),
        album: Some(album.title.clone()),
        album_id: Some(album.id.clone()),
        artwork_url: album.artwork_url.clone(),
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
        assert!(report.music_place.is_none());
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
        assert!(report
            .top_tracks
            .iter()
            .all(|rank| rank.item.id.len() == 11 && rank.item.artwork_url.is_some()));
    }
}
