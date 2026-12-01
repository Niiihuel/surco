//! Bringing a list in from another app and taking one out: whose list a link names, which
//! of the catalog's songs a song named elsewhere is, and a list as text.

use crate::Track;
use crate::discover::plain;

/// Whose list a link is, and its id there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Spotify's: a `playlist` or an `album`.
    Spotify(&'static str, String),
    /// Apple Music's, playlist or album: the address of its page.
    Apple(String),
    /// YouTube's or YouTube Music's.
    YouTube(String),
}

/// The list a link of another app names. Anything else is not such a link.
pub fn source(link: &str) -> Option<Source> {
    let id = |text: &str| {
        let id: String = text.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        (!id.is_empty()).then_some(id)
    };
    let link = link.trim();
    if let Some((_, path)) = link.split_once("open.spotify.com/") {
        // A link may say its reader's language first: `intl-es/playlist/…`.
        let mut parts = path.split('/').filter(|part| !part.starts_with("intl-") && *part != "embed");
        let said = parts.next()?;
        let kind = ["playlist", "album"].into_iter().find(|kind| *kind == said)?;
        return Some(Source::Spotify(kind, id(parts.next()?)?));
    }
    if let Some((_, path)) = link.split_once("music.apple.com/") {
        let path = path.split(['?', '#']).next()?;
        return (path.contains("/playlist/") || path.contains("/album/")).then(|| Source::Apple(format!("https://music.apple.com/{path}")));
    }
    if link.contains("youtube.com/") || link.contains("youtu.be/") {
        return Some(Source::YouTube(id(link.split(['?', '&']).find_map(|pair| pair.strip_prefix("list="))?)?));
    }
    None
}

/// A song as another app names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub title: String,
    /// All of them, as one text.
    pub artist: String,
    /// Zero when it was not said.
    pub duration_ms: u64,
}

/// Renditions that are another recording of a song. One that is such where the other is
/// not is not the same song.
/// Whole words only: "live" is not in "Alive", nor "demo" in "Demons".
const RENDITIONS: [&[&str]; 8] = [
    &["live", "vivo", "directo", "unplugged", "concert"],
    &["acoustic", "acustic", "acustico"],
    &["remix", "rmx"],
    &["instrumental", "karaoke", "acapella", "cappella"],
    &["demo"],
    &["cover", "tribute", "tributo"],
    // YouTube's edits of a recording: another tempo or another mix of the same one.
    &["slowed", "sped", "nightcore", "reverb", "8d", "boosted", "bassboosted"],
    &["extended"],
];

/// How good a match has to be to be taken, out of 1: more than a song of the same name
/// and length by somebody else comes to, and no more than another cut of the song does.
const CLOSE_ENOUGH: f32 = 0.7;
/// A match this good needs no other way of asking: name, artist and length all agree.
pub const SURE: f32 = 0.9;
/// A video's title and channel are weaker evidence than a catalog song's credits.
const VIDEO_PENALTY: f32 = 0.2;

impl Wanted {
    /// What to ask the catalog for, one way after another: whose it is and its name as it
    /// is written, its bare name before whose it is, and its bare name alone. When the
    /// first credit has been shortened, also ask with the whole credit.
    pub fn queries(&self) -> Vec<String> {
        let (artist, bare) = (listed_artists(&self.artist).next().unwrap_or_default(), name(&self.title));
        let mut queries = vec![format!("{artist} {}", self.title).trim().to_owned()];
        for other in [format!("{bare} {artist}").trim().to_owned(), bare.to_owned()] {
            if !queries.contains(&other) {
                queries.push(other);
            }
        }
        if artist != self.artist.trim() {
            queries.push(format!("{bare} {}", self.artist.trim()).trim().to_owned());
        }
        queries
    }

    /// Ask without spelling suggestions, using the first two credits one at a time.
    pub fn exact_queries(&self) -> impl Iterator<Item = String> + '_ {
        listed_artists(&self.artist).take(2).map(|artist| format!("{artist} {}", self.title).trim().to_owned())
    }

    fn likeness(&self, track: &Track) -> f32 {
        let title = alike(&bare(name(&self.title)), &bare(name(&track.title)));
        let length = length_likeness(self.duration_ms, track.duration_ms);
        // Catalogs credit a song by several in their own order: any of ours among theirs will do.
        let (ours, theirs) = (artists(&self.artist), artists(&track.artist));
        let artist = if ours.is_empty() {
            0.5
        } else {
            f32::from(bare(&self.artist) == bare(&track.artist)
                || ours.iter().any(|one| theirs.iter().any(|other| alike(one, other) >= 0.8)))
        };
        let (ours, theirs) = (words(&self.title), words(&track.title));
        let other = RENDITIONS.iter().filter(|kind| kind.iter().any(|word| ours.iter().any(|one| one == word)) != kind.iter().any(|word| theirs.iter().any(|one| one == word))).count();
        // Of the very length wanted, it is the recording, whatever its title leaves unsaid.
        let other = if length == 1.0 { 0 } else { other };
        title * 0.4 + length * 0.25 + artist * 0.35 - 0.3 * other as f32
    }
}

/// How close two catalog runtimes are after allowing for differently trimmed silence.
fn length_likeness(wanted: u64, found: u64) -> f32 {
    match wanted.abs_diff(found) / 1000 {
        _ if wanted == 0 || found == 0 => 0.5,
        0..=2 => 1.0,
        3..=5 => 0.85,
        6..=10 => 0.55,
        11..=20 => 0.2,
        _ => 0.0,
    }
}

/// Which of the catalog's answers is the song wanted: the one most like it by name, by
/// length and by whose it is, when one is like it enough.
pub fn pick<'a>(wanted: &Wanted, found: &'a [Track]) -> Option<&'a Track> {
    best(wanted, found).map(|(_, track)| track)
}

/// `pick`, with how like the song wanted it is, so answers to several ways of asking compare.
pub fn best<'a>(wanted: &Wanted, found: &'a [Track]) -> Option<(f32, &'a Track)> {
    let best = found.iter().map(|track| (wanted.likeness(track), track)).max_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 >= CLOSE_ENOUGH).then_some(best)
}

/// The best video when the songs search yielded no match. A video needs an exact title
/// and credit and a known runtime close to the wanted recording's.
pub fn best_video<'a>(wanted: &Wanted, found: &'a [Track]) -> Option<(f32, &'a Track)> {
    let title = bare(&wanted.title);
    if title.is_empty() || wanted.duration_ms == 0 {
        return None;
    }
    found.iter().filter_map(|track| {
        let length = length_likeness(wanted.duration_ms, track.duration_ms);
        if length < 0.85 {
            return None;
        }
        let text = video_title(&track.title);
        let channel = topic_artist(&track.artist).unwrap_or(&track.artist);
        let channel_matches = same_credit(wanted, channel);
        let by_channel = channel_matches && title == bare(text);
        let by_title = [" - ", " – ", " — "].into_iter().any(|dash| {
            text.split_once(dash).is_some_and(|(credit, name)| title == bare(name) && same_credit(wanted, credit))
        });
        // A matching credit on the upload's channel is stronger than one in its title.
        let score = 0.4 + 0.35 + 0.25 * length - VIDEO_PENALTY - if channel_matches { 0.0 } else { 0.05 };
        ((by_channel || by_title) && score >= CLOSE_ENOUGH).then_some((score, track))
    }).max_by(|a, b| a.0.total_cmp(&b.0))
}

/// The credit on an automatically generated YouTube channel.
fn topic_artist(credit: &str) -> Option<&str> {
    let (artist, label) = credit.trim().rsplit_once(" - ")?;
    label.eq_ignore_ascii_case("topic").then_some(artist)
}

/// Whether the whole credit names the wanted artist or one of the wanted collaborators.
fn same_credit(wanted: &Wanted, credit: &str) -> bool {
    let credit = bare(credit);
    !credit.is_empty() && (credit == bare(&wanted.artist) || artists(&wanted.artist).contains(&credit))
}

/// A video's title without a label describing its presentation.
fn video_title(title: &str) -> &str {
    let title = title.trim();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some((name, label)) = title.strip_suffix(close).and_then(|title| title.rsplit_once(open)) {
            if matches!(label.trim().to_ascii_lowercase().as_str(),
                "official audio" | "official video" | "official music video" | "lyric video" | "official lyric video" | "visualizer")
            {
                return name.trim_end();
            }
        }
    }
    title
}

/// A list as text, a song to a line: what the services that carry lists between apps read.
pub fn as_text(tracks: &[Track]) -> String {
    tracks.iter().map(|track| format!("{} - {}", track.artist, track.title)).collect::<Vec<_>>().join("\n")
}

/// A name as two catalogs' spellings of it are compared: `plain`, and without its accents.
fn bare(name: &str) -> String {
    let unaccented = |c| match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' | 'ń' | 'ň' => 'n',
        'ç' | 'ć' | 'č' => 'c',
        'ø' | 'ő' => 'o',
        'å' | 'ą' => 'a',
        'ę' | 'ě' => 'e',
        'ű' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ł' => 'l',
        'ı' => 'i',
        'š' | 'ś' | 'ş' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ř' => 'r',
        'ğ' => 'g',
        other => other,
    };
    plain(name).chars().map(unaccented).collect()
}

/// The credits separated by punctuation, as each stands in the catalog.
fn listed_artists(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', '&', ';', '/']).map(str::trim).filter(|part| !part.is_empty())
}

/// Each of several artists written as one text, `bare`: split at commas and at the words
/// catalogs join them with ("feat.", "x", "y", …).
fn artists(text: &str) -> Vec<String> {
    const JOINS: [&str; 11] = ["feat", "feat.", "ft", "ft.", "featuring", "with", "x", "and", "y", "e", "vs"];
    let mut names = Vec::new();
    for part in listed_artists(text) {
        let mut name = Vec::new();
        for word in part.split_whitespace().chain([","]) {
            if word == "," || JOINS.contains(&word.to_lowercase().as_str()) {
                let one = bare(&name.join(" "));
                if !one.is_empty() {
                    names.push(one);
                }
                name.clear();
            } else {
                name.push(word);
            }
        }
    }
    names
}

/// A title's words, lowercase, without what is between them.
fn words(title: &str) -> Vec<String> {
    title.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

/// A title without what follows its name: `(feat. …)`, `- Remastered 2011`.
fn name(title: &str) -> &str {
    let end = [" (", " [", " - "].into_iter().filter_map(|mark| title.find(mark)).min().filter(|end| *end > 0);
    end.map_or(title, |end| &title[..end])
}

/// How alike two texts are, from 0 to 1, by the pairs of letters they share: a word more
/// or a letter off costs little.
fn alike(a: &str, b: &str) -> f32 {
    let pairs = |text: &str| text.chars().zip(text.chars().skip(1)).collect::<Vec<_>>();
    let (ours, mut theirs) = (pairs(a), pairs(b));
    if a == b {
        return 1.0;
    }
    let whole = ours.len() + theirs.len();
    let shared = ours.iter().filter(|pair| theirs.iter().position(|other| other == *pair).map(|at| theirs.swap_remove(at)).is_some()).count();
    if whole == 0 { 0.0 } else { 2.0 * shared as f32 / whole as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str, artist: &str, seconds: u64) -> Track {
        Track { id: id.into(), title: title.into(), artist: artist.into(), artist_id: None, album: None, album_id: None, artwork_url: None, duration_ms: seconds * 1000, explicit: false }
    }

    #[test]
    fn a_link_of_another_app_names_its_list() {
        let spotify = |kind, id: &str| Some(Source::Spotify(kind, id.into()));
        assert_eq!(source(" https://open.spotify.com/intl-es/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc "), spotify("playlist", "37i9dQZF1DXcBWIGoYBM5M"));
        assert_eq!(source("https://open.spotify.com/album/4aawyAB9vmqN3uQ7FjRGTy"), spotify("album", "4aawyAB9vmqN3uQ7FjRGTy"));
        assert_eq!(source("https://music.apple.com/us/playlist/todays-hits/pl.f4d1?uo=4"), Some(Source::Apple("https://music.apple.com/us/playlist/todays-hits/pl.f4d1".into())));
        assert_eq!(source("https://music.youtube.com/playlist?list=PL_a-b1&si=x"), Some(Source::YouTube("PL_a-b1".into())));
        assert_eq!(source("https://www.youtube.com/watch?v=abc&list=OLAK5uy_x"), Some(Source::YouTube("OLAK5uy_x".into())));
        for not_one in ["https://music.apple.com/us/artist/zoe/123", "https://open.spotify.com/track/abc", "https://open.spotify.com/playlist/", "https://music.youtube.com/watch?v=abc", "labios rotos", "surco://lista/a?nombre=x"] {
            assert_eq!(source(not_one), None, "{not_one}");
        }
    }

    #[test]
    fn the_song_wanted_is_the_answer_most_like_it_and_none_when_none_is() {
        let wanted = Wanted { title: "Labios Rotos - Remastered 2011".into(), artist: "Zoé, Otro".into(), duration_ms: 243_000 };
        assert_eq!(wanted.queries(), ["Zoé Labios Rotos - Remastered 2011", "Labios Rotos Zoé", "Labios Rotos", "Labios Rotos Zoé, Otro"]);
        assert_eq!(Wanted { title: "Soñé".into(), artist: String::new(), duration_ms: 0 }.queries(), ["Soñé"]);
        let found = [
            track("live", "Labios Rotos (En Vivo)", "Zoé", 262),
            track("cover", "Labios Rotos", "Banda Tributo", 243),
            track("own", "Labios Rotos", "Zoé", 244),
            track("other", "Soñé", "Zoé", 243),
        ];
        assert_eq!(pick(&wanted, &found).map(|track| track.id.as_str()), Some("own"));
        assert_eq!(pick(&wanted, &found[..1]), None, "another rendition is not the song");
        assert_eq!(pick(&wanted, &found[1..2]), None, "nor is somebody else's, of the same name and length");
        let unsaid = Wanted { title: "Labios Rotos".into(), artist: "Zoé".into(), duration_ms: 262_000 };
        assert_eq!(pick(&unsaid, &found).map(|track| track.id.as_str()), Some("live"), "a live cut of the very length is the one, though its name does not say so");
        let spelt = Wanted { title: "Labios Rotos".into(), artist: "Otro & Zoe".into(), duration_ms: 0 };
        assert_eq!(pick(&spelt, &found).map(|track| track.id.as_str()), Some("own"), "an accent or the order of its artists apart");
        assert_eq!(pick(&wanted, &found[3..]), None);
        let live = Wanted { title: "Labios Rotos - En Vivo".into(), artist: "Zoé".into(), duration_ms: 0 };
        assert_eq!(pick(&live, &found).map(|track| track.id.as_str()), Some("live"));
        assert_eq!(pick(&wanted, &[]), None);
    }

    #[test]
    fn a_rendition_is_a_whole_word_and_youtube_edits_are_renditions() {
        let alive = Wanted { title: "Alive".into(), artist: "Sia".into(), duration_ms: 0 };
        assert!(pick(&alive, &[track("own", "Alive", "Sia", 263)]).is_some(), "\"live\" is not in \"Alive\"");
        let demons = Wanted { title: "Demons".into(), artist: "Imagine Dragons".into(), duration_ms: 177_000 };
        let found = [track("slow", "Demons (Slowed + Reverb)", "Imagine Dragons", 210), track("own", "Demons", "Imagine Dragons", 177)];
        assert_eq!(pick(&demons, &found).map(|track| track.id.as_str()), Some("own"));
        assert_eq!(pick(&demons, &found[..1]), None, "a slowed edit is not the song");
    }

    #[test]
    fn artists_split_at_the_words_that_join_them_and_compare_whole() {
        assert_eq!(artists("Bad Bunny feat. Drake, Rosalía y J Balvin x Tyler"), ["bad bunny", "drake", "rosalia", "j balvin", "tyler"].map(|one| bare(one)));
        let wanted = Wanted { title: "Yes".into(), artist: "Yes".into(), duration_ms: 0 };
        assert_eq!(pick(&wanted, &[track("other", "Yes", "Yesung", 200)]), None, "a name inside a longer one is not it");
        let feat = Wanted { title: "MIA".into(), artist: "Drake ft. Bad Bunny".into(), duration_ms: 210_000 };
        assert!(pick(&feat, &[track("own", "MIA", "Bad Bunny", 210)]).is_some());
        assert_eq!(bare("Mø Łódź"), "molodz");
    }

    #[test]
    fn a_whole_credit_can_include_punctuation_used_to_split_artists() {
        let wanted = Wanted { title: "Thunderstruck".into(), artist: "AC/DC".into(), duration_ms: 293_000 };
        assert!(pick(&wanted, &[track("own", "Thunderstruck", "ACDC", 293)]).is_some());
    }

    #[test]
    fn literal_queries_try_each_of_the_first_two_credits_with_the_full_title() {
        let wanted = Wanted { title: "So Long Sailor (Demo)".into(), artist: "Zycix, forever dreaming, another".into(), duration_ms: 0 };
        assert_eq!(wanted.exact_queries().collect::<Vec<_>>(), ["Zycix So Long Sailor (Demo)", "forever dreaming So Long Sailor (Demo)"]);
    }

    #[test]
    fn a_video_can_name_the_artist_in_its_channel_or_title() {
        let wanted = Wanted { title: "Dreamers".into(), artist: "Revoir".into(), duration_ms: 109_000 };
        let title = track("title", "Revoir – Dreamers [Official Audio]", "Label", 109);
        let channel = track("channel", "Dreamers", "Revoir - Topic", 109);
        let found = [title, channel];
        let (score, matched) = best_video(&wanted, &found).unwrap();
        assert_eq!(matched.id, "channel");
        assert!((score - (1.0 - VIDEO_PENALTY)).abs() < f32::EPSILON);
        let (title_score, matched) = best_video(&wanted, &found[..1]).unwrap();
        assert_eq!(matched.id, "title");
        assert!(title_score < score);
    }

    #[test]
    fn a_video_needs_a_whole_artist_the_full_title_and_close_known_runtime() {
        let wanted = Wanted { title: "Halo".into(), artist: "Artist".into(), duration_ms: 120_000 };
        for other in [
            track("substring", "Halo", "The Artist Project - Topic", 120),
            track("title", "Halo from a distance", "Artist", 120),
            track("wrong-title", "Artist - Halo (Slowed)", "Artist", 120),
            track("live", "Halo (Live)", "Artist", 120),
            track("cover", "Artist - Halo (Cover)", "Label", 120),
            track("wrong-duration", "Artist - Halo (Official Video)", "Label", 126),
            track("unknown", "Halo", "Artist", 0),
        ] {
            assert_eq!(best_video(&wanted, std::slice::from_ref(&other)), None, "{}", other.id);
        }
        let unknown = Wanted { duration_ms: 0, ..wanted };
        assert_eq!(best_video(&unknown, &[track("own", "Halo", "Artist", 120)]), None);
    }

    #[test]
    fn a_list_goes_out_as_a_line_for_each_song() {
        assert_eq!(as_text(&[track("a", "Soñé", "Zoé", 1), track("b", "K.", "Cigarettes After Sex", 1)]), "Zoé - Soñé\nCigarettes After Sex - K.");
        assert_eq!(as_text(&[]), "");
    }
}
