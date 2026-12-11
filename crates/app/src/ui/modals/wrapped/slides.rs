use chrono::{Datelike, Local, TimeZone, Timelike};
use surco_core::Track;
use surco_engine::wrapped::WrappedReport;

use super::{
    fx::{Effect, FieldKind, RampTheme, ThermalSpec},
    motion,
    tokens::SlidePalette,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slide {
    Loading,
    Intro,
    FirstSong,
    MinutesTease,
    Minutes,
    AgeTease,
    ListeningAge,
    GenreCount,
    TopGenres,
    SongsTease,
    TopSong3,
    TopSong2,
    TopSong,
    TopTracks,
    Albums,
    TopAlbums,
    ArtistsTease,
    ArtistPack,
    TopArtists,
    Bonus,
    FinaleTease,
    Summary,
}

pub(super) struct SlideCopy {
    pub(super) title: String,
    pub(super) number: Option<String>,
    pub(super) detail: Option<String>,
}

impl Slide {
    pub(super) fn effect(self) -> Option<Effect> {
        use FieldKind as F;
        use RampTheme as R;
        Some(match self {
            // Lime chapter: red/green/violet thermal blobs (`MinutesTease`, `Minutes`).
            Self::MinutesTease | Self::Minutes => {
                Effect::Thermal(ThermalSpec::new(F::Blobs, R::Lime, 90, true))
            }
            // Coral chapter: warm coral/orange/green/blue blobs & rings.
            Self::FirstSong | Self::SongsTease | Self::TopSong3 | Self::TopTracks => {
                Effect::Thermal(ThermalSpec::new(F::Blobs, R::Coral, 88, true))
            }
            Self::GenreCount | Self::TopGenres => {
                Effect::Thermal(ThermalSpec::new(F::Rings, R::Coral, 88, true))
            }
            // Full-bleed songs use subtle maroon corner glow behind CoverGrid before full-bleed art.
            Self::TopSong2 | Self::TopSong => {
                Effect::Thermal(ThermalSpec::new(F::SubtleGlows, R::Coral, 90, false))
            }
            // Listening age chapter: AgeTease has bottom-only leaning petals (`fan`); Age has arcs.
            Self::AgeTease => Effect::Thermal(ThermalSpec::new(F::Fan, R::Lilac, 90, true)),
            Self::ListeningAge => Effect::Thermal(ThermalSpec::new(F::Arcs, R::Lilac, 84, true)),
            // Albums chapter: lilac contour "eyes" behind the crate (reference, 3:12-3:30).
            Self::Albums | Self::TopAlbums => {
                Effect::Thermal(ThermalSpec::new(F::Blobs, R::Lilac, 88, true))
            }
            // Artists chapter: quiet atmospheric corner glow on Tease, vivid Foil on Pack, soft lilac glow on TopArtists.
            Self::ArtistsTease => {
                Effect::Thermal(ThermalSpec::new(F::SubtleGlows, R::Lilac, 78, true))
            }
            Self::ArtistPack => Effect::Foil,
            Self::TopArtists => {
                Effect::Thermal(ThermalSpec::new(F::SubtleGlows, R::Lilac, 85, true))
            }
            // Bonus & Finale.
            Self::Bonus => Effect::Thermal(ThermalSpec::new(F::RadialWarp, R::Lilac, 92, false)),
            Self::FinaleTease => Effect::Thermal(ThermalSpec::new(F::Arcs, R::Lilac, 82, true)),
            Self::Summary => Effect::Thermal(ThermalSpec::new(F::SubtleGlows, R::Lilac, 82, true)),
            _ => return None,
        })
    }

    pub(super) fn sequence(report: &WrappedReport) -> Vec<Self> {
        let has_tracks = !report.top_tracks.is_empty();
        let has_albums = report.totals.distinct_albums > 0 && !report.top_albums.is_empty();
        let has_artists = !report.top_artists.is_empty();
        [
            (Self::Loading, true),
            (Self::Intro, true),
            (Self::FirstSong, report.first_play.is_some()),
            (Self::MinutesTease, true),
            (Self::Minutes, true),
            (Self::AgeTease, report.listening_age.is_some()),
            (Self::ListeningAge, report.listening_age.is_some()),
            (Self::GenreCount, report.genres.is_some()),
            (
                Self::TopGenres,
                report
                    .genres
                    .as_ref()
                    .is_some_and(|genres| !genres.top.is_empty()),
            ),
            (Self::SongsTease, has_tracks),
            (Self::TopSong3, report.top_tracks.len() >= 3),
            (Self::TopSong2, report.top_tracks.len() >= 2),
            (Self::TopSong, has_tracks),
            (Self::TopTracks, has_tracks),
            (Self::Albums, has_albums),
            (Self::TopAlbums, has_albums),
            (Self::ArtistsTease, has_artists),
            (Self::ArtistPack, has_artists),
            (Self::TopArtists, has_artists),
            (Self::Bonus, report.highlights.streak_days > 1),
            (Self::FinaleTease, true),
            (Self::Summary, true),
        ]
        .into_iter()
        .filter_map(|(slide, has_data)| has_data.then_some(slide))
        .collect()
    }

    pub(super) fn palette(self) -> SlidePalette {
        match self {
            Self::Intro
            | Self::FirstSong
            | Self::GenreCount
            | Self::TopGenres
            | Self::SongsTease
            | Self::TopSong3
            | Self::TopSong2
            | Self::TopSong
            | Self::TopTracks => SlidePalette::Coral,
            Self::AgeTease
            | Self::ListeningAge
            | Self::Albums
            | Self::TopAlbums
            | Self::ArtistsTease
            | Self::TopArtists
            | Self::Bonus
            | Self::FinaleTease => SlidePalette::Lavender,
            Self::ArtistPack => SlidePalette::Foil,
            Self::Loading | Self::MinutesTease | Self::Minutes | Self::Summary => {
                SlidePalette::Lime
            }
        }
    }

    /// Tease/transition slides omit the centered Share pill, matching real Spotify Wrapped.
    pub(super) fn shareable(self) -> bool {
        !matches!(
            self,
            Self::Loading
                | Self::Intro
                | Self::MinutesTease
                | Self::AgeTease
                | Self::GenreCount
                | Self::SongsTease
                | Self::ArtistsTease
                | Self::FinaleTease
        )
    }

    /// Whether the slide shows the TOP 20 pill in the footer (02:48, 03:27, 04:19).
    pub(super) fn has_top20(self) -> bool {
        matches!(self, Self::TopTracks | Self::TopAlbums | Self::TopArtists)
    }

    /// Whether this slide automatically transitions to the next slide after its intro beat.
    pub(super) fn auto_advance(self) -> Option<f32> {
        match self {
            Self::Intro => Some(2.65),
            _ => None,
        }
    }

    /// Seconds of the progress line before the footer controls appear.
    pub(super) fn timer(self, report: &WrappedReport) -> f32 {
        match self {
            Self::Intro => 2.65,
            Self::Minutes => motion::minutes_duration(report.totals.minutes()) + 0.6,
            Self::ListeningAge => motion::ROLL + 0.85,
            Self::TopGenres | Self::TopTracks | Self::TopAlbums | Self::TopArtists => {
                motion::ROW_STAGGER * 5. + 0.9
            }
            Self::TopSong3 | Self::TopSong2 | Self::TopSong => motion::MOSAIC_ZOOM + 0.85,
            Self::ArtistPack => 0.4,
            Self::Albums => 0.9,
            Self::Summary => 0.5,
            _ => 2.1,
        }
    }

    /// Ranked rows for the list slides: name, secondary line and the song it previews.
    pub(super) fn rows(self, report: &WrappedReport) -> Vec<Row<'_>> {
        match self {
            Self::TopGenres => report.genres.as_ref().map_or_else(Vec::new, |genres| {
                genres
                    .top
                    .iter()
                    .take(5)
                    .map(|genre| Row {
                        name: genre.name.clone(),
                        detail: None,
                        track: genre.preview.as_ref(),
                        round: false,
                    })
                    .collect()
            }),
            Self::TopTracks => report
                .top_tracks
                .iter()
                .take(5)
                .map(|song| Row {
                    name: song.item.title.clone(),
                    detail: Some(song.item.artist.clone()),
                    track: Some(&song.item),
                    round: false,
                })
                .collect(),
            Self::TopAlbums => report
                .top_albums
                .iter()
                .take(5)
                .map(|album| Row {
                    name: album.item.title.clone(),
                    detail: album.item.artist.clone(),
                    track: album.preview.as_ref(),
                    round: false,
                })
                .collect(),
            Self::TopArtists => report
                .top_artists
                .iter()
                .take(5)
                .map(|artist| Row {
                    name: artist.item.name.clone(),
                    detail: None,
                    track: artist.preview.as_ref(),
                    round: true,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn preview(self, report: &WrappedReport) -> Option<&Track> {
        match self {
            Self::Loading
            | Self::MinutesTease
            | Self::AgeTease
            | Self::SongsTease
            | Self::ArtistsTease
            | Self::FinaleTease => None,
            Self::Intro | Self::FirstSong => report.first_play.as_ref().map(|first| &first.track),
            Self::TopGenres => report.genres.as_ref()?.top.first()?.preview.as_ref(),
            Self::TopSong3 => report.top_tracks.get(2).map(|song| &song.item),
            Self::TopSong2 => report.top_tracks.get(1).map(|song| &song.item),
            Self::TopSong | Self::TopTracks => report.top_tracks.first().map(|song| &song.item),
            Self::Albums | Self::TopAlbums => report.top_albums.first()?.preview.as_ref(),
            Self::ArtistPack | Self::TopArtists => report.top_artists.first()?.preview.as_ref(),
            Self::Bonus => report
                .highlights
                .most_repeated
                .as_ref()
                .map(|(track, _)| track)
                .or_else(|| report.top_tracks.first().map(|song| &song.item)),
            _ => report.top_tracks.first().map(|song| &song.item),
        }
    }

    pub(super) fn copy(self, report: &WrappedReport) -> SlideCopy {
        let minutes = || grouped(report.totals.minutes());
        let nth_name = |index: usize| {
            report
                .top_tracks
                .get(index)
                .map(|song| format!("{} · {}", song.item.title, song.item.artist))
        };
        let (title, number, detail): (String, _, _) = match self {
            Self::Loading => ("Cargando Wrapped".into(), None, None),
            Self::Intro => (
                "Empecemos desde el principio".into(),
                None,
                Some(format!("Wrapped {}", report.period.year())),
            ),
            Self::FirstSong => (
                "Canción de introducción".into(),
                None,
                report
                    .first_play
                    .as_ref()
                    .map(|first| format!("{} · {}", first.track.title, first.track.artist)),
            ),
            Self::MinutesTease => (
                "Escuchaste mucho\neste año".into(),
                None,
                Some("Llevamos la cuenta.".into()),
            ),
            Self::Minutes => ("minutos escuchados".into(), Some(minutes()), None),
            Self::AgeTease => (
                "¿Cuál es tu edad?".into(),
                None,
                Some("Nos referimos a tu edad musical.".into()),
            ),
            Self::ListeningAge => (
                "Tu edad musical".into(),
                report.listening_age.map(|age| age.years.to_string()),
                report.listening_age.map(|age| era_caption(age.era)),
            ),
            Self::GenreCount => (
                report.genres.as_ref().map_or_else(String::new, |genres| {
                    format!(
                        "Alternaste entre\n{} géneros",
                        grouped(genres.distinct.into())
                    )
                }),
                None,
                Some("Te deben doler los brazos de tanto remar.".into()),
            ),
            Self::TopGenres => (
                "Tus top géneros".into(),
                None,
                report
                    .genres
                    .as_ref()
                    .and_then(|genres| genres.top.first())
                    .map(|rank| rank.name.clone()),
            ),
            Self::SongsTease => (
                format!(
                    "Te hicieron compañía\n{} canciones",
                    grouped(report.totals.distinct_tracks.into())
                ),
                None,
                Some(
                    "Pero una se destacó sobre todas las demás. Empieza la cuenta regresiva."
                        .into(),
                ),
            ),
            Self::TopSong3 => ("N.º 3".into(), None, nth_name(2)),
            Self::TopSong2 => ("N.º 2".into(), None, nth_name(1)),
            Self::TopSong => ("Tu top canción".into(), None, nth_name(0)),
            Self::TopTracks => ("Tus top canciones".into(), None, nth_name(0)),
            Self::Albums => (
                format!(
                    "Reprodujiste\n{} álbumes",
                    grouped(report.totals.distinct_albums.into())
                ),
                Some(grouped(report.totals.distinct_albums.into())),
                Some("Explorá tu biblioteca para encontrar tu número uno.".into()),
            ),
            Self::TopAlbums => ("Tus top álbumes".into(), None, None),
            Self::ArtistsTease => (
                format!(
                    "Escuchaste a\n{} artistas",
                    grouped(report.totals.distinct_artists.into())
                ),
                None,
                Some("Tus top cinco están guardados acá.".into()),
            ),
            Self::ArtistPack => (
                "Tu artista top".into(),
                None,
                report
                    .top_artists
                    .first()
                    .map(|artist| artist.item.name.clone()),
            ),
            Self::TopArtists => ("Tus top artistas".into(), None, None),
            Self::Bonus => (
                "Y una cosa más".into(),
                None,
                Some(format!(
                    "Escuchaste música {} días seguidos.",
                    report.highlights.streak_days
                )),
            ),
            Self::FinaleTease => (
                "Uf, qué año".into(),
                None,
                Some("Ahora disfrutá de tus logros.".into()),
            ),
            Self::Summary => (
                "Tu año musical".into(),
                Some(minutes()),
                Some("minutos escuchados".into()),
            ),
        };
        SlideCopy {
            title,
            number,
            detail,
        }
    }
}

pub(super) struct Row<'a> {
    pub(super) name: String,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) detail: Option<String>,
    pub(super) track: Option<&'a Track>,
    /// Pictures are circles (artists) rather than squares (songs/albums).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) round: bool,
}

pub(super) const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

/// Local `(month0, day1, hour24, minute)` of a Unix timestamp.
pub(super) fn local_parts(played_at: i64) -> Option<(u32, u32, u32, u32)> {
    let at = Local.timestamp_opt(played_at, 0).single()?;
    Some((at.month0(), at.day(), at.hour(), at.minute()))
}

pub(super) fn format_day_clock(month0: u32, day: u32, hour24: u32, minute: u32) -> (String, String) {
    let month = MONTHS[(month0 as usize).min(11)];
    let day_str = format!("{day} de {month}");
    let hour = match hour24 % 12 {
        0 => 12,
        h => h,
    };
    let period = if hour24 < 12 { "a. m." } else { "p. m." };
    (day_str, format!("{hour}:{minute:02} {period}"))
}

/// The local day and clock time of a Unix timestamp in Spanish, such as "13 de mayo" and "3:45 p. m.".
pub(super) fn local_moment(played_at: i64) -> Option<(String, String)> {
    let (m, d, h, min) = local_parts(played_at)?;
    Some(format_day_clock(m, d, h, min))
}

/// Matches Spotify's era explanation at 01:44 ("Porque escuchaste música de esta época: ...").
pub(super) fn era_caption(era: u16) -> String {
    let decade = (era / 10) * 10;
    let part = match era % 10 {
        0..=3 => "principios de la década de",
        4..=6 => "mediados de la década de",
        _ => "fines de la década de",
    };
    format!(
        "Porque escuchaste música de esta época: {part} {decade}. Combinás éxitos actuales con joyas del pasado."
    )
}

/// The year's whole hours as a phrase: under an hour, one hour, or many.
pub(super) fn hours_phrase(minutes: u64) -> String {
    match minutes / 60 {
        0 => "Menos de 1 hora".into(),
        1 => "1 hora".into(),
        hours => format!("{} horas", grouped(hours)),
    }
}

/// The line under the minutes count, agreeing in number with its hours and plays.
pub(super) fn listening_summary(minutes: u64, plays: u64) -> String {
    let verb = if (60..120).contains(&minutes) { "Es" } else { "Son" };
    let hours = hours_phrase(minutes);
    let hours = if minutes < 60 { hours } else { format!("{verb} {hours}") };
    let plays = match plays {
        1 => "1 reproducción".to_owned(),
        plays => format!("{} reproducciones", grouped(plays)),
    };
    format!("{hours} de música y {plays} a lo largo del año.")
}

pub(super) fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut result = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            result.push('.');
        }
        result.push(digit);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hours_line_agrees_in_number() {
        let line = |minutes| listening_summary(minutes, 2);
        assert_eq!(line(0), "Menos de 1 hora de música y 2 reproducciones a lo largo del año.");
        assert_eq!(line(4), "Menos de 1 hora de música y 2 reproducciones a lo largo del año.");
        assert_eq!(line(60), "Es 1 hora de música y 2 reproducciones a lo largo del año.");
        assert_eq!(line(90), "Es 1 hora de música y 2 reproducciones a lo largo del año.");
        assert_eq!(line(26_488), "Son 441 horas de música y 2 reproducciones a lo largo del año.");
        assert_eq!(listening_summary(4, 1), "Menos de 1 hora de música y 1 reproducción a lo largo del año.");
        assert_eq!(hours_phrase(150_000), "2.500 horas");
    }

    #[test]
    fn absent_enrichment_does_not_leave_empty_slides_in_the_story() {
        let mut report = WrappedReport::demo_2026();
        let complete = Slide::sequence(&report);
        report.listening_age = None;
        report.genres = None;
        let without_enrichment = Slide::sequence(&report);
        let enrichment = [
            Slide::AgeTease,
            Slide::ListeningAge,
            Slide::GenreCount,
            Slide::TopGenres,
        ];
        assert_eq!(
            without_enrichment,
            complete
                .into_iter()
                .filter(|slide| !enrichment.contains(slide))
                .collect::<Vec<_>>()
        );
        assert_eq!(without_enrichment.first(), Some(&Slide::Loading));
        assert_eq!(without_enrichment.last(), Some(&Slide::Summary));
    }

    #[test]
    fn top_artists_follow_the_artist_pack_with_their_own_list() {
        let report = WrappedReport::demo_2026();
        let sequence = Slide::sequence(&report);
        assert!(sequence.windows(3).any(|slides| {
            slides == [Slide::TopAlbums, Slide::ArtistsTease, Slide::ArtistPack]
        }));
        let pack = sequence
            .iter()
            .position(|slide| *slide == Slide::ArtistPack)
            .expect("the demo has an artist pack");
        assert_eq!(sequence.get(pack + 1), Some(&Slide::TopArtists));
        let rows = Slide::TopArtists.rows(&report);
        assert_eq!(rows.len(), report.top_artists.len().min(5));
        assert!(rows.iter().all(|row| row.round && row.detail.is_none()));
    }

    #[test]
    fn demo_minutes_use_spanish_grouping() {
        assert_eq!(
            Slide::Minutes
                .copy(&WrappedReport::demo_2026())
                .number
                .as_deref(),
            Some("26.488")
        );
    }
}
