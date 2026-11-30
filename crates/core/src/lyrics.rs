//! Synced lyrics: the lines of a song and when each one starts, and its words when they are
//! timed too.

/// A line and the moment it starts being sung.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at_ms: u64,
    pub text: String,
    /// Its words and when each is sung, `text` being them joined by spaces; none when only
    /// the line is timed.
    pub words: Vec<Word>,
}

impl Line {
    /// A timed instrumental row, displayed as a note.
    pub fn is_gap(&self) -> bool {
        self.text.chars().all(|ch| {
            ch.is_whitespace()
                || matches!(ch, '♪' | '♫' | '♬' | '🎵' | '🎶' | '\u{fe0e}' | '\u{fe0f}')
        })
    }
}

/// Make one timeline for display, seeking and translation. A bare stamp marks a rest;
/// otherwise only a known vocal end (never the distance between line starts) can imply one.
/// Like BitChord, suppress short breaks and preserve a final explicit closing stamp.
pub fn timeline(mut rows: Vec<(Line, Option<u64>)>, duration_ms: Option<u64>) -> Vec<Line> {
    const MIN_GAP: u64 = 4_000;
    rows.sort_by_key(|(line, _)| line.at_ms);
    let mut result = Vec::with_capacity(rows.len());
    let mut end = Some(0);
    let mut explicit = None;
    let gap = |at_ms| Line {
        at_ms,
        text: String::new(),
        words: Vec::new(),
    };
    for (line, vocal_end) in rows {
        if line.is_gap() {
            explicit.get_or_insert(line.at_ms);
            continue;
        }
        if let Some(rest) = end
            .max(explicit)
            .filter(|&rest| line.at_ms.saturating_sub(rest) >= MIN_GAP)
        {
            result.push(gap(rest));
        }
        end = vocal_end
            .filter(|&t| t > line.at_ms)
            .max(end.filter(|&t| t > line.at_ms));
        explicit = None;
        result.push(line);
    }
    if let Some(rest) = result.last().and_then(|last| {
        let closing = explicit.filter(|&t| t > last.at_ms).max(end);
        closing.filter(|&t| {
            explicit.is_some_and(|stamp| stamp > last.at_ms)
                || duration_ms.is_some_and(|total| total.saturating_sub(t) >= MIN_GAP)
        })
    }) {
        result.push(gap(rest));
    }
    result
}

/// A word of a line and when it is sung.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Glues timed runs, syllables or words as a provider wrote them, `(start, end, text)`, into
/// words, as BitChord's do: a run is the front of a word that carries on when it neither ends
/// in whitespace nor is followed by one that starts with it, the way Apple's and QQ's
/// syllables are written, and a blank run ends the word in hand. A writer that spaces nothing,
/// and scripts written without spaces, keep each run a word.
pub fn words_from_runs(runs: &[(u64, u64, &str)]) -> Vec<Word> {
    let unspaced = |c: char| matches!(c, '\u{3000}'..='\u{303F}' | '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{FF00}'..='\u{FFEF}' | '\u{0E00}'..='\u{0E7F}');
    let glue = runs
        .iter()
        .any(|(_, _, raw)| raw.contains(char::is_whitespace));
    let mut words: Vec<Word> = Vec::new();
    let mut open = false;
    for &(start, end, raw) in runs {
        let content = raw.trim();
        if content.is_empty() {
            open = false;
            continue;
        }
        let joins = open
            && glue
            && !raw.starts_with(char::is_whitespace)
            && words
                .last()
                .is_some_and(|word| !word.text.ends_with(unspaced))
            && !content.starts_with(unspaced);
        match words.last_mut().filter(|_| joins) {
            Some(word) => {
                word.text.push_str(content);
                word.end_ms = word.end_ms.max(end);
            }
            None => words.push(Word {
                start_ms: start,
                end_ms: end.max(start),
                text: content.to_owned(),
            }),
        }
        open = glue && !raw.ends_with(char::is_whitespace);
    }
    words
}

/// How far into its text the singing of `line` has got at `at_ms`, in characters, as
/// BitChord's: within a word across its own span, so a held note draws slowly and a quick one
/// snaps, and the space between two words across the rest between them. A line timed only
/// as a whole is sung all at once.
pub fn revealed(line: &Line, at_ms: u64) -> f32 {
    let length = line.text.chars().count() as f32;
    if line.words.is_empty() {
        return if at_ms >= line.at_ms { length } else { 0.0 };
    }
    let share = |from: u64, to: u64| {
        if to > from {
            (at_ms.saturating_sub(from) as f32 / (to - from) as f32).min(1.0)
        } else {
            1.0
        }
    };
    let mut start = 0.0;
    for (index, word) in line.words.iter().enumerate() {
        let end = start + word.text.chars().count() as f32;
        if at_ms < word.start_ms {
            return start;
        }
        if at_ms < word.end_ms {
            return start + share(word.start_ms, word.end_ms) * (end - start);
        }
        if let Some(next) = line
            .words
            .get(index + 1)
            .filter(|next| at_ms < next.start_ms)
        {
            return end + share(word.end_ms, next.start_ms);
        }
        start = end + 1.0;
    }
    length
}

/// `m:ss`, `m:ss.xx` or `m:ss.xxx` in milliseconds.
fn stamp(text: &str) -> Option<u64> {
    let (minutes, rest) = text.split_once(':')?;
    let (seconds, fraction) = rest.split_once(['.', ':']).unwrap_or((rest, ""));
    // The fraction may be in hundredths (`.85`) or thousandths (`.850`).
    let fraction = if fraction.is_empty() {
        0
    } else {
        format!("{fraction:0<3}").get(..3)?.parse::<u64>().ok()?
    };
    minutes
        .parse::<u64>()
        .ok()?
        .checked_mul(60_000)?
        .checked_add(seconds.parse::<u64>().ok()?.checked_mul(1000)?)?
        .checked_add(fraction)
}

/// The `[mm:ss.xx] text` lines of an LRC file, in the order they are sung. `[offset:±ms]`
/// shifts both line and inline word marks, earlier when positive as the format has it.
pub fn parse_lrc(lrc: &str) -> Vec<Line> {
    parse_lrc_with_duration(lrc, None)
}

pub fn parse_lrc_with_duration(lrc: &str, duration_ms: Option<u64>) -> Vec<Line> {
    fn tag(line: &str) -> Option<(&str, &str)> {
        line.trim().strip_prefix('[')?.split_once(']')
    }
    let offset = lrc
        .lines()
        .filter_map(tag)
        .find_map(|(tag, _)| tag.strip_prefix("offset:")?.trim().parse::<i64>().ok())
        .unwrap_or(0);
    let shifted = |t: u64| {
        if offset > 0 {
            t.saturating_sub(offset as u64)
        } else {
            t.saturating_add(offset.unsigned_abs())
        }
    };
    let rows = lrc
        .lines()
        .filter_map(tag)
        .filter_map(|(mark, body)| {
            let at = shifted(stamp(mark)?);
            let (mut start, mut from) = (at, 0);
            let mut runs = Vec::new();
            // Non-stamp angle brackets (including literal '<' before a real stamp) remain text.
            for (open, _) in body.match_indices('<') {
                let Some((mark, _)) = body[open + 1..].split_once('>') else {
                    break;
                };
                let Some(stop) = stamp(mark).map(shifted) else {
                    continue;
                };
                runs.push((start, stop, &body[from..open]));
                start = stop;
                from = open + mark.len() + 2;
            }
            if runs.is_empty() {
                let text = body.split_whitespace().collect::<Vec<_>>().join(" ");
                return Some((
                    Line {
                        at_ms: at,
                        text,
                        words: Vec::new(),
                    },
                    None,
                ));
            }
            let end = body[from..].trim().is_empty().then_some(start);
            runs.push((start, start, &body[from..])); // no closing stamp: final word lights at its start
            let words = words_from_runs(&runs);
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            Some((
                Line {
                    at_ms: at,
                    text,
                    words,
                },
                end,
            ))
        })
        .collect();
    timeline(rows, duration_ms)
}

/// The line being sung at `at_ms`: the last one that has started.
pub fn active(lines: &[Line], at_ms: u64) -> Option<usize> {
    lines
        .partition_point(|line| line.at_ms <= at_ms)
        .checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_lrc_file_becomes_its_lines_in_the_order_they_are_sung() {
        let lines = parse_lrc("[ar: someone]\n[00:12.50] second  line\n[00:01.5]first <00:02.00>line\n[00:20.00]\nnot a line\n[1:02:250] a < b\n");
        let read: Vec<(u64, &str)> = lines
            .iter()
            .map(|line| (line.at_ms, line.text.as_str()))
            .collect();
        assert_eq!(
            read,
            [
                (1_500, "first line"),
                (12_500, "second line"),
                (20_000, ""),
                (62_250, "a < b")
            ]
        );
    }

    #[test]
    fn an_offset_moves_every_line_and_none_before_the_start() {
        let lines = parse_lrc("[offset: +2000]\n[00:01.00]a\n[00:05.00]b");
        assert_eq!(
            lines.iter().map(|line| line.at_ms).collect::<Vec<_>>(),
            [0, 3_000]
        );
    }

    #[test]
    fn syllables_glue_into_the_words_their_spacing_says() {
        let runs = [
            (100, 200, "Ti-"),
            (200, 300, "ri, "),
            (300, 400, "Daddy"),
            (400, 400, " "),
            (500, 600, "yeah"),
        ];
        let words = words_from_runs(&runs);
        let read: Vec<(u64, u64, &str)> = words
            .iter()
            .map(|word| (word.start_ms, word.end_ms, word.text.as_str()))
            .collect();
        assert_eq!(
            read,
            [
                (100, 300, "Ti-ri,"),
                (300, 400, "Daddy"),
                (500, 600, "yeah")
            ]
        );
        let unspaced = words_from_runs(&[(0, 10, "a"), (10, 20, "b")]);
        assert_eq!(
            unspaced.len(),
            2,
            "a writer that spaces nothing states no words"
        );
        assert_eq!(
            words_from_runs(&[(0, 10, "我"), (10, 20, "爱 ")]).len(),
            2,
            "Han is written without spaces"
        );
    }

    #[test]
    fn the_singing_reveals_each_word_across_its_span_and_the_space_across_the_rest() {
        let words = words_from_runs(&[(1_000, 1_400, "uno "), (1_600, 2_000, "dos")]);
        let line = Line {
            at_ms: 1_000,
            text: "uno dos".into(),
            words,
        };
        assert_eq!(revealed(&line, 900), 0.0);
        assert_eq!(revealed(&line, 1_200), 1.5, "half way through \"uno\"");
        assert_eq!(
            revealed(&line, 1_500),
            3.5,
            "half way through the rest after it"
        );
        assert_eq!(revealed(&line, 1_800), 5.5);
        assert_eq!(revealed(&line, 2_500), 7.0);
        let whole = Line {
            at_ms: 1_000,
            text: "uno dos".into(),
            words: Vec::new(),
        };
        assert_eq!(
            (revealed(&whole, 999), revealed(&whole, 1_000)),
            (0.0, 7.0),
            "timed as a whole, sung at once"
        );
    }

    #[test]
    fn the_active_line_is_the_last_that_started() {
        let lines = parse_lrc("[00:05.00]a\n[00:10.00]b");
        assert!(lines[active(&lines, 4_999).unwrap()].is_gap());
        assert_eq!(active(&lines, 5_000), Some(1));
        assert_eq!(active(&lines, 60_000), Some(2));
        assert_eq!(active(&[], 0), None);
    }

    #[test]
    fn enhanced_lrc_fills_words_and_marks_only_known_instrumental_breaks() {
        let lines = parse_lrc_with_duration(
            "[offset:500]\n[00:01.00]<00:01.00>Primera <00:02.00>línea<00:03.00>\n[00:09.00]Segunda\n[00:20.00]Tercera\n[00:21.00] ♪",
            Some(30_000),
        );
        let starts: Vec<_> = lines
            .iter()
            .map(|line| (line.at_ms, line.is_gap()))
            .collect();
        assert_eq!(
            starts,
            [
                (500, false),
                (2500, true),
                (8500, false),
                (19500, false),
                (20500, true)
            ]
        );
        assert_eq!(lines[0].words[1].start_ms, 1500);
        assert_eq!(revealed(&lines[0], 2000), 10.5);
        assert!(parse_lrc("[00:00.00]\n[00:23.00]").is_empty());
    }

    #[test]
    fn an_explicit_rest_waits_until_overlapping_vocals_have_ended() {
        let line = |at_ms, text: &str| Line {
            at_ms,
            text: text.into(),
            words: Vec::new(),
        };
        let lines = timeline(
            vec![
                (line(0, "held"), Some(7000)),
                (line(3000, "joined"), None),
                (line(5000, ""), None),
                (line(12000, "next"), Some(13000)),
            ],
            Some(18000),
        );
        let gaps: Vec<_> = lines
            .iter()
            .filter(|line| line.is_gap())
            .map(|line| line.at_ms)
            .collect();
        assert_eq!(gaps, [7000, 13000]);
    }
}
