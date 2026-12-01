//! Spotify-inspired search relevance, prefix/fuzzy matching, autocomplete selection,
//! progressive fallback query generation, and dynamic Top Result picking.
//!
//! Zero I/O: all ranking, deduplication, and scoring happens purely in memory so every
//! front end (desktop, Android, iOS, onboarding picker) shares the exact same algorithm.

use std::collections::HashSet;

use crate::{AlbumRef, ArtistRef, Found, Track};

/// Which entity wins the Spotify-style "Top result" hero card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopPick {
    Artist(usize),
    Track(usize),
    Album(usize),
}

/// Accent-folded, lowercase alphanumeric tokens of `text`.
/// E.g. `"Zoé — Más de 100 Años!"` -> `["zoe", "mas", "de", "100", "anos"]`.
pub fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        let folded = fold_char(ch);
        if folded.is_alphanumeric() {
            for lower in folded.to_lowercase() {
                cur.push(lower);
            }
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Accent-folded, lowercase, space-separated canonical string.
pub fn fold(text: &str) -> String {
    tokens(text).join(" ")
}

/// Accent-folded, lowercase string with all spaces and punctuation removed.
pub fn compact(text: &str) -> String {
    tokens(text).concat()
}

/// Maps common Latin accented characters to their ASCII base letter.
fn fold_char(ch: char) -> char {
    match ch {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ø' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
        'ñ' | 'Ñ' => 'n',
        'ç' | 'Ç' => 'c',
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
        other => other,
    }
}

/// Optimal String Alignment (Damerau-Levenshtein) distance with early-exit bound `max_dist`.
/// Handles insertions, deletions, substitutions, and adjacent transpositions (`"joij"` -> `"joji"`).
pub fn edit_distance(a: &str, b: &str, max_dist: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    if n.abs_diff(m) > max_dist {
        return max_dist + 1;
    }
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    let mut prev2 = vec![0usize; m + 1];
    let mut prev = (0..=m).collect::<Vec<_>>();
    let mut curr = vec![0usize; m + 1];

    for i in 1..=n {
        curr[0] = i;
        let mut row_min = i;
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut val = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                val = val.min(prev2[j - 2] + 1);
            }
            curr[j] = val;
            row_min = row_min.min(val);
        }
        if row_min > max_dist {
            return max_dist + 1;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[m]
}

/// How closely `candidate` matches `query` (0..~1000).
/// Strong preference for exact matches, prefix completions (`"zell"` -> `"Zelly"`),
/// word-boundary prefixes, multi-token coverage, and Damerau-Levenshtein fuzzy matches.
pub fn match_score(query: &str, candidate: &str) -> f32 {
    let q_fold = fold(query);
    let c_fold = fold(candidate);
    if q_fold.is_empty() || c_fold.is_empty() {
        return 0.0;
    }
    let q_comp = compact(query);
    let c_comp = compact(candidate);

    // 1. Exact canonical or compact match (`"bad bunny"` == `"Bad Bunny"`, `"dnb"` == `"D&B"`).
    if c_fold == q_fold || c_comp == q_comp {
        return 1000.0;
    }

    let mut best = 0.0_f32;

    // 2. Prefix match on full string (`"zell"` -> `"Zelly"`, `"cera"` -> `"Cerati"`).
    // Shorter tight completions rank above long noisy titles.
    if c_fold.starts_with(&q_fold) || c_comp.starts_with(&q_comp) {
        let extra = c_comp.len().saturating_sub(q_comp.len()) as f32;
        best = best.max(820.0 - (extra * 7.0).min(160.0));
    }

    let q_tokens = tokens(query);
    let c_tokens = tokens(candidate);

    // 3. Single-query prefix on any token boundary (`"zell"` -> `"Lil Zelly"`).
    if q_tokens.len() == 1 {
        let qt = &q_tokens[0];
        for (idx, ct) in c_tokens.iter().enumerate() {
            if ct == qt {
                best = best.max(760.0 - (idx as f32 * 25.0).min(120.0));
            } else if ct.starts_with(qt.as_str()) {
                let extra = ct.len().saturating_sub(qt.len()) as f32;
                best = best.max(690.0 - (idx as f32 * 25.0).min(120.0) - (extra * 6.0).min(80.0));
            } else if qt.len() >= 3 {
                let allowed = if qt.len() >= 5 { 2 } else { 1 };
                let dist = edit_distance(qt, ct, allowed);
                if dist <= allowed {
                    best = best.max(540.0 - dist as f32 * 90.0 - (idx as f32 * 20.0).min(80.0));
                } else if ct.len() > qt.len() {
                    // Prefix fuzzy match: `"zely"` against `"zelly"` prefix `"zell"`
                    let prefix: String = ct.chars().take(qt.chars().count()).collect();
                    let pdist = edit_distance(qt, &prefix, 1);
                    if pdist <= 1 {
                        best = best.max(460.0 - (idx as f32 * 20.0).min(80.0));
                    }
                }
            }
        }
    } else if !q_tokens.is_empty() && !c_tokens.is_empty() {
        // 4. Multi-token coverage: every query token finds its best match across candidate tokens.
        let mut sum = 0.0_f32;
        let mut matched = 0usize;
        for qt in &q_tokens {
            let mut tok_best = 0.0_f32;
            for ct in &c_tokens {
                if ct == qt {
                    tok_best = tok_best.max(1.0);
                } else if ct.starts_with(qt.as_str()) {
                    tok_best = tok_best.max(0.88);
                } else if qt.len() >= 3 {
                    let allowed = if qt.len() >= 5 { 2 } else { 1 };
                    let dist = edit_distance(qt, ct, allowed);
                    if dist <= allowed {
                        tok_best = tok_best.max(if dist == 1 { 0.72 } else { 0.55 });
                    }
                } else if ct.contains(qt.as_str()) {
                    tok_best = tok_best.max(0.5);
                }
            }
            if tok_best > 0.0 {
                matched += 1;
                sum += tok_best;
            }
        }
        let coverage = sum / q_tokens.len() as f32;
        if matched == q_tokens.len() {
            best = best.max(480.0 + coverage * 260.0);
        } else if matched > 0 {
            best = best.max(180.0 + coverage * 240.0);
        }
    }

    // 5. Full-string fuzzy match for multi-word typos (`"bily eilish"` -> `"Billie Eilish"`).
    if q_comp.len() >= 4 {
        let allowed = if q_comp.len() >= 8 { 2 } else { 1 };
        let dist = edit_distance(&q_comp, &c_comp, allowed);
        if dist <= allowed {
            best = best.max(660.0 - dist as f32 * 110.0);
        }
    }

    // 6. Substring fallback.
    if c_fold.contains(&q_fold) || c_comp.contains(&q_comp) {
        best = best.max(280.0);
    }

    best
}

/// Parses human-readable popularity strings (`"2.1M subscribers"`, `"450K monthly listeners"`)
/// into a gentle logarithmic boost (`0..90`) so official/popular artists beat obscure clones on ties.
pub fn popularity_boost(label: Option<&str>) -> f32 {
    let Some(raw) = label else { return 0.0 };
    let mut num = String::new();
    let mut mult = 1.0_f64;
    let mut saw_digit = false;
    for ch in raw.chars() {
        if ch.is_ascii_digit() || (ch == '.' && saw_digit) {
            saw_digit = true;
            num.push(ch);
        } else if ch == ',' && saw_digit {
            continue;
        } else if saw_digit {
            match ch.to_ascii_uppercase() {
                'K' => mult = 1_000.0,
                'M' => mult = 1_000_000.0,
                'B' => mult = 1_000_000_000.0,
                _ => {}
            }
            break;
        }
    }
    let count = num.parse::<f64>().ok().unwrap_or(0.0) * mult;
    if count <= 1.0 {
        0.0
    } else {
        (count.log10() as f32 * 12.0).clamp(0.0, 95.0)
    }
}

/// Selects up to `limit` best distinct autocomplete suggestions to enrich prefix/typo queries.
/// Prioritizes completions that start with `query` (e.g. `"zell"` -> `"zelly"`), followed by
/// tight fuzzy corrections, skipping suggestions identical to `query`.
pub fn best_suggestions(query: &str, suggestions: &[String], limit: usize) -> Vec<String> {
    let q_fold = fold(query);
    if q_fold.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut scored: Vec<(f32, usize, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(q_fold.clone());

    for (idx, raw) in suggestions.iter().enumerate() {
        let trimmed = raw.trim();
        let s_fold = fold(trimmed);
        if s_fold.is_empty() || !seen.insert(s_fold.clone()) {
            continue;
        }
        let mut score = match_score(query, trimmed);
        // Strongly reward short, crisp prefix completions (`"zell"` -> `"zelly"`, `"zell"` -> `"zell ocho"`).
        if s_fold.starts_with(&q_fold) {
            let extra_words = s_fold.split_whitespace().count().saturating_sub(q_fold.split_whitespace().count());
            score += 180.0 - (extra_words as f32 * 45.0).min(135.0);
        }
        // Keep provider ordering as a meaningful tiebreaker.
        score += (40.0 - idx as f32 * 4.0).max(0.0);
        scored.push((score, idx, trimmed.to_owned()));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|(_, _, s)| s).collect()
}

/// Builds progressive fallback queries when the raw query finds nothing (strips noise words,
/// diacritics, punctuation, and trims overly long queries).
pub fn fallback_queries(query: &str) -> Vec<String> {
    const NOISE: &[&str] = &[
        "official", "oficial", "video", "audio", "lyrics", "letra", "music", "musica",
        "hd", "4k", "hq", "remastered", "live", "en", "vivo", "feat", "ft", "topic",
    ];
    let toks = tokens(query);
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(toks.join(" "));

    let clean: Vec<String> = toks
        .iter()
        .filter(|t| !NOISE.contains(&t.as_str()))
        .cloned()
        .collect();
    if !clean.is_empty() {
        let joined = clean.join(" ");
        if seen.insert(joined.clone()) {
            out.push(joined);
        }
    }
    let base = if clean.is_empty() { &toks } else { &clean };
    // Progressive right-trim (`a b c d` -> `a b c` -> `a b`).
    if base.len() > 2 {
        for len in (2..base.len()).rev() {
            let candidate = base[..len].join(" ");
            if seen.insert(candidate.clone()) {
                out.push(candidate);
            }
        }
    }
    // Longest distinctive token (at least 3 chars) as a broad safety net.
    if let Some(longest) = base.iter().filter(|t| t.len() >= 3).max_by_key(|t| t.len()) {
        if seen.insert(longest.clone()) {
            out.push(longest.clone());
        }
    }
    out
}

/// Deduplicates and ranks all artists, tracks, and albums in `found` against `query`
/// using Spotify-style multi-signal relevance scoring.
pub fn rank_found(query: &str, found: &mut Found, top_hints: &[String]) {
    let hint_folds: Vec<String> = top_hints.iter().map(|h| fold(h)).filter(|h| !h.is_empty()).collect();
    let is_hint = |name: &str| {
        let f = fold(name);
        !f.is_empty() && hint_folds.iter().any(|h| *h == f)
    };

    // 1. Deduplicate & rank Artists.
    let mut dedup_artists: Vec<ArtistRef> = Vec::with_capacity(found.artists.len());
    for artist in std::mem::take(&mut found.artists) {
        let f_name = fold(&artist.name);
        if f_name.is_empty() {
            continue;
        }
        if let Some(existing) = dedup_artists.iter_mut().find(|a| a.id == artist.id || fold(&a.name) == f_name) {
            if existing.artwork_url.is_none() && artist.artwork_url.is_some() {
                existing.artwork_url = artist.artwork_url;
            }
            if existing.subscribers.is_none() && artist.subscribers.is_some() {
                existing.subscribers = artist.subscribers;
            }
        } else {
            dedup_artists.push(artist);
        }
    }
    let mut ranked_artists: Vec<(f32, usize, ArtistRef)> = dedup_artists
        .into_iter()
        .enumerate()
        .map(|(idx, artist)| {
            let relevance = match_score(query, &artist.name);
            let hint_bonus = if is_hint(&artist.name) { 210.0 } else { 0.0 };
            let pop = popularity_boost(artist.subscribers.as_deref());
            let art_bonus = if artist.artwork_url.is_some() { 18.0 } else { 0.0 };
            let rank_signal = (45.0 - idx as f32 * 2.5).max(0.0);
            (relevance + hint_bonus + pop + art_bonus + rank_signal, idx, artist)
        })
        .collect();
    ranked_artists.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    found.artists = ranked_artists.into_iter().map(|(_, _, a)| a).collect();

    // 2. Deduplicate & rank Tracks.
    // When the query clearly targets the #1 Artist (e.g. `"zell"`, `"joji"`), Spotify's
    // Songs column beside the Artist hero card prioritizes that artist's own tracks over
    // unrelated tracks whose title merely shares a prefix.
    let top_artist_fold = found.artists.first().and_then(|a| {
        (match_score(query, &a.name) >= 800.0).then(|| fold(&a.name))
    });
    let mut seen_tracks: HashSet<String> = HashSet::new();
    let mut ranked_tracks: Vec<(f32, usize, Track)> = std::mem::take(&mut found.tracks)
        .into_iter()
        .filter(|t| !t.id.is_empty() && seen_tracks.insert(t.id.clone()))
        .enumerate()
        .map(|(idx, track)| {
            let title_score = match_score(query, &track.title);
            let artist_score = match_score(query, &track.artist) * 0.88;
            let combined_score = match_score(query, &format!("{} {}", track.title, track.artist)) * 0.95;
            let relevance = title_score.max(artist_score).max(combined_score);
            let hint_bonus = if is_hint(&track.title) { 180.0 } else { 0.0 };
            let artist_affinity = top_artist_fold.as_deref().map_or(0.0, |top_a| {
                let first_credit = track.artist.split([',', '&', '•']).next().unwrap_or(&track.artist);
                if fold(&track.artist) == top_a || fold(first_credit) == top_a {
                    120.0
                } else {
                    0.0
                }
            });
            let rank_signal = (70.0 - idx as f32 * 2.5).max(0.0);
            (relevance + hint_bonus + artist_affinity + rank_signal, idx, track)
        })
        .collect();
    ranked_tracks.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    found.tracks = ranked_tracks.into_iter().map(|(_, _, t)| t).collect();

    // 3. Deduplicate & rank Albums.
    let mut seen_albums: HashSet<String> = HashSet::new();
    let mut ranked_albums: Vec<(f32, usize, AlbumRef)> = std::mem::take(&mut found.albums)
        .into_iter()
        .filter(|a| !a.id.is_empty() && seen_albums.insert(a.id.clone()))
        .enumerate()
        .map(|(idx, album)| {
            let title_score = match_score(query, &album.title);
            let combined = album
                .artist
                .as_deref()
                .map_or(0.0, |artist| match_score(query, &format!("{} {artist}", album.title)) * 0.92);
            let relevance = title_score.max(combined);
            let hint_bonus = if is_hint(&album.title) { 160.0 } else { 0.0 };
            let rank_signal = (45.0 - idx as f32 * 2.5).max(0.0);
            (relevance + hint_bonus + rank_signal, idx, album)
        })
        .collect();
    ranked_albums.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    found.albums = ranked_albums.into_iter().map(|(_, _, a)| a).collect();
}

/// Spotify-style `topResultsV2` selection: picks whether the best Top Result hero card for
/// `query` is the leading Artist, Track, or Album.
pub fn pick_top_result(query: &str, found: &Found) -> Option<TopPick> {
    let artist_score = found.artists.first().map(|a| {
        let s = match_score(query, &a.name);
        // Searching an artist's name (exact or tight prefix) strongly favors the Artist card,
        // just like Spotify puts Joji / Metallica / Zelly as Top Result over individual songs.
        let bonus = if s >= 640.0 { 95.0 } else { 0.0 };
        s + bonus + popularity_boost(a.subscribers.as_deref()) * 0.35
    });
    let track_score = found.tracks.first().map(|t| {
        let title_s = match_score(query, &t.title);
        let combined_s = match_score(query, &format!("{} {}", t.title, t.artist)) * 0.90;
        title_s.max(combined_s)
    });
    let album_score = found.albums.first().map(|a| {
        let title_s = match_score(query, &a.title);
        // Albums only win Top Result when the user specifically matched the album title tightly.
        if title_s >= 760.0 { title_s - 20.0 } else { title_s * 0.75 }
    });

    let mut best: Option<(f32, TopPick)> = None;
    if let Some(s) = artist_score {
        best = Some((s, TopPick::Artist(0)));
    }
    if let Some(s) = track_score {
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, TopPick::Track(0)));
        }
    }
    if let Some(s) = album_score {
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, TopPick::Album(0)));
        }
    }
    best.map(|(_, pick)| pick)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artist(id: &str, name: &str, subs: Option<&str>) -> ArtistRef {
        ArtistRef {
            id: id.into(),
            name: name.into(),
            subscribers: subs.map(str::to_owned),
            artwork_url: Some("https://img".into()),
        }
    }

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: 180_000,
            explicit: false,
        }
    }

    #[test]
    fn prefix_and_fuzzy_queries_rank_zelly_and_typos_at_the_top() {
        let mut found = Found {
            artists: vec![
                artist("other", "Random Beats", Some("500K subscribers")),
                artist("zelly", "Zelly", Some("120K subscribers")),
                artist("zell", "Zell", Some("80K subscribers")),
            ],
            tracks: vec![
                track("t1", "Unrelated Song", "Random Beats"),
                track("t2", "Night Drive", "Zelly"),
            ],
            albums: vec![],
        };
        rank_found("zell", &mut found, &[]);
        assert_eq!(found.artists[0].id, "zell");
        assert_eq!(found.artists[1].id, "zelly");
        assert_eq!(pick_top_result("zell", &found), Some(TopPick::Artist(0)));

        // Typing a typo still matches Metallica and Zoé (diacritics folded).
        assert!(match_score("metalica", "Metallica") >= 400.0);
        assert_eq!(match_score("zoe", "Zoé"), 1000.0);
        assert!(match_score("joij", "Joji") >= 400.0);
    }

    #[test]
    fn best_suggestions_picks_prefix_completions_like_zelly_for_zell() {
        let raw = vec![
            "zell".into(),
            "zelly".into(),
            "zell music mix 2025 full album".into(),
            "zelly ocho".into(),
        ];
        let picked = best_suggestions("zell", &raw, 2);
        assert_eq!(picked[0], "zelly");
        assert_eq!(picked.len(), 2);
    }

    #[test]
    fn song_title_query_selects_track_while_artist_query_selects_artist() {
        let found = Found {
            artists: vec![artist("joji", "Joji", Some("4.2M subscribers"))],
            tracks: vec![track("s1", "SLOW DANCING IN THE DARK", "Joji")],
            albums: vec![],
        };
        assert_eq!(pick_top_result("joji", &found), Some(TopPick::Artist(0)));
        assert_eq!(
            pick_top_result("slow dancing in the dark", &found),
            Some(TopPick::Track(0))
        );
    }

    #[test]
    fn fallback_queries_strip_noise_and_shorten_messy_inputs() {
        let queries = fallback_queries("Joji Slow Dancing official video HD");
        assert!(queries.iter().any(|q| q == "joji slow dancing"));
        assert!(queries.iter().any(|q| q == "dancing"));
    }
}
