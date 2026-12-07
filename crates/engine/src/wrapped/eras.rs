//! The representative release year of a genre or tag, for Wrapped's listening age.

/// Lowercase MusicBrainz-style tags and the year their music is typically from.
const ERAS: &[(&str, u16)] = &[
    ("rock", 1975),
    ("classic rock", 1972),
    ("hard rock", 1978),
    ("punk", 1977),
    ("post-punk", 1980),
    ("new wave", 1982),
    ("synth-pop", 1984),
    ("synthpop", 1984),
    ("pop", 2010),
    ("dance-pop", 2008),
    ("indie", 2008),
    ("indie rock", 2006),
    ("indie pop", 2010),
    ("alternative rock", 1996),
    ("grunge", 1993),
    ("britpop", 1995),
    ("emo", 2004),
    ("pop punk", 2003),
    ("metal", 1988),
    ("heavy metal", 1982),
    ("hip hop", 2005),
    ("hip-hop", 2005),
    ("rap", 2008),
    ("trap", 2017),
    ("r&b", 2005),
    ("contemporary r&b", 2015),
    ("alternative r&b", 2016),
    ("soul", 1968),
    ("funk", 1974),
    ("disco", 1978),
    ("jazz", 1960),
    ("blues", 1958),
    ("folk", 1970),
    ("country", 1995),
    ("reggae", 1977),
    ("reggaeton", 2012),
    ("latin", 2010),
    ("latin pop", 2008),
    ("urbano latino", 2018),
    ("cumbia", 1995),
    ("salsa", 1985),
    ("bachata", 2008),
    ("tango", 1940),
    ("bossa nova", 1964),
    ("mpb", 1975),
    ("rock en español", 1992),
    ("rock en espanol", 1992),
    ("rock argentino", 1988),
    ("house", 1995),
    ("techno", 1995),
    ("electronic", 2008),
    ("edm", 2013),
    ("dubstep", 2011),
    ("ambient", 1995),
    ("lo-fi", 2018),
    ("dream pop", 2012),
    ("shoegaze", 1991),
    ("k-pop", 2016),
    ("j-pop", 2005),
    ("singer-songwriter", 2005),
    ("classical", 1850),
    ("soundtrack", 2005),
    ("video game music", 2010),
    ("chillwave", 2011),
    ("bedroom pop", 2018),
    ("indie folk", 2010),
    ("ska", 1965),
    ("gospel", 1975),
    ("trova", 1970),
    ("candombe", 1960),
    ("milonga", 1930),
    ("merengue", 1985),
    ("vallenato", 1975),
    ("ranchera", 1960),
    ("corrido", 1985),
    ("trap latino", 2019),
    ("drill", 2019),
    ("grime", 2008),
    ("garage", 2001),
    ("trance", 2000),
    ("drum and bass", 1998),
    ("ambient pop", 2016),
    ("art rock", 1974),
    ("progressive rock", 1973),
];

/// The representative release year of a tag: its exact entry, else the longest entry it
/// contains as whole words, so "argentine rock" is rock. None for tags nothing matches.
pub(crate) fn era(genre: &str) -> Option<u16> {
    let tag = genre.trim().to_lowercase();
    ERAS.iter()
        .filter(|(key, _)| contains_words(&tag, key))
        .max_by_key(|(key, _)| key.len())
        .map(|(_, year)| *year)
}

/// Whether `key` occurs in `tag` with no letter or digit touching it on either side.
fn contains_words(tag: &str, key: &str) -> bool {
    tag.match_indices(key).any(|(at, _)| {
        let before = tag[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after = tag[at + key.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        before && after
    })
}

#[cfg(test)]
mod tests {
    use super::era;

    #[test]
    fn exact_tags_map_to_their_years_whatever_the_case_and_spacing() {
        assert_eq!(era("rock"), Some(1975));
        assert_eq!(era("  Dream Pop "), Some(2012));
        assert_eq!(era("Hip-Hop"), Some(2005));
        assert_eq!(era("rock en español"), Some(1992));
        assert_eq!(era("classical"), Some(1850));
    }

    #[test]
    fn unknown_tags_fall_back_to_the_longest_known_word_inside_them() {
        assert_eq!(
            era("argentine rock"),
            Some(1975),
            "rock inside a longer tag"
        );
        assert_eq!(
            era("indie pop rock"),
            Some(2010),
            "indie pop is longer than rock or pop"
        );
        assert_eq!(era("uk garage"), Some(2001));
    }

    #[test]
    fn a_key_inside_a_longer_word_does_not_count() {
        assert_eq!(era("demo"), None, "emo is not a word of demo");
        assert_eq!(era("zzz unknown"), None);
        assert_eq!(era(""), None);
    }
}
