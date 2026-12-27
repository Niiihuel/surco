//! Lyrics timed by the word, from LyricsPlus, the open service behind YouLy+, as Surco reads them.
//!
//! It lives on the machines of volunteers: whoever asks has something else for when it does not answer.

use std::time::Duration;

use serde_json::Value;
use stopify_engine::Engine;
use stopify_engine::models::{Lyrics, Track};

const MIRRORS: [&str; 2] = ["https://lyricsplus.binimum.org", "https://lyricsplus.prjktla.my.id"];
const PATIENCE: Duration = Duration::from_secs(8);
/// A shorter silence is not worth a row.
const REST: u64 = 4_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

/// A line without text is a rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub start: u64,
    pub end: Option<u64>,
    pub text: String,
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub lines: Vec<Line>,
    pub synced: bool,
    pub writers: Vec<String>,
}

impl Words {
    fn by_word(&self) -> bool {
        self.lines.iter().any(|line| !line.words.is_empty())
    }
}

impl From<&Lyrics> for Words {
    fn from(lyrics: &Lyrics) -> Self {
        let lines = lyrics.lines.iter().map(|line| Line {
            start: line.start_ms,
            end: Some(line.end_ms),
            text: line.words.clone(),
            words: Vec::new(),
        });
        let lines = lines.collect();
        Self { lines: if lyrics.synced { with_rests(lines) } else { lines }, synced: lyrics.synced, writers: Vec::new() }
    }
}

/// The words of a song: those timed one by one before any other.
pub async fn find(engine: &Engine, track: &Track) -> Option<Words> {
    let (plus, own) = tokio::join!(plus(engine, track), engine.lyrics(track));
    let own = own.ok().map(|lyrics| Words::from(&*lyrics)).filter(|words| !words.lines.is_empty());
    match (plus, own) {
        (Some(plus), _) if plus.by_word() => Some(plus),
        (Some(plus), Some(own)) => Some(if own.synced { own } else { plus }),
        (plus, own) => plus.or(own),
    }
}

async fn plus(engine: &Engine, track: &Track) -> Option<Words> {
    // Only the first of those who sing it.
    let artist = track.artist.split(", ").next().unwrap_or_default();
    let query = format!(
        "title={}&artist={}&album={}&duration={}",
        escaped(plain_title(&track.name)),
        escaped(artist),
        escaped(&track.album),
        track.duration_ms / 1000
    );
    let mut found = None;
    for host in MIRRORS {
        let url = format!("{host}/v2/lyrics/get?{query}");
        // A picture or not, it is what an address answers.
        let Ok(Ok(bytes)) = tokio::time::timeout(PATIENCE, engine.picture(&url)).await else { continue };
        let words = serde_json::from_slice(&bytes).map(|answer| read(&answer)).unwrap_or_default();
        if words.by_word() {
            return Some(words);
        }
        found = found.or((!words.lines.is_empty()).then_some(words));
    }
    found
}

fn escaped(text: &str) -> String {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric();
    text.bytes().map(|byte| if plain(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

/// Without who else sings, or that it was remastered: the words are the same.
fn plain_title(title: &str) -> &str {
    let lower = title.to_ascii_lowercase();
    let marks = [" (feat", " [feat", " (with ", " [with ", " - feat"].iter().filter_map(|mark| lower.find(mark));
    let remaster = lower.find(" - ").filter(|at| lower[*at..].contains("remaster"));
    let end = marks.chain(remaster).min().unwrap_or(title.len());
    if end == 0 { title } else { &title[..end] }
}

fn read(answer: &Value) -> Words {
    let lines = answer["lyrics"].as_array().into_iter().flatten().filter_map(|line| {
        let start = line["time"].as_u64()?;
        let runs: Vec<(u64, u64, &str)> = line["syllabus"]
            .as_array()
            .into_iter()
            .flatten()
            // The voices behind have words of their own at the same time.
            .filter(|run| run["isBackground"] != true)
            .filter_map(|run| {
                let start = run["time"].as_u64()?;
                Some((start, start + run["duration"].as_u64().unwrap_or(0), run["text"].as_str()?))
            })
            .collect();
        let words = glued(&runs);
        let own = line["duration"].as_u64().filter(|length| *length > 0).map(|length| start + length);
        Some(match (words.first(), words.last()) {
            (Some(first), Some(last)) => Line {
                start: start.min(first.start),
                end: Some(last.end).filter(|end| *end > last.start).or(own),
                text: words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" "),
                words,
            },
            _ => Line {
                start,
                end: own,
                text: line["text"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" "),
                words,
            },
        })
    });
    let writers = answer["metadata"]["songWriters"].as_array().into_iter().flatten();
    Words {
        lines: with_rests(lines.collect()),
        synced: answer["type"] != "None",
        writers: writers.filter_map(|name| name.as_str().map(str::to_owned)).collect(),
    }
}

/// Syllables as words. One goes on with the last when no space is between them, unless nothing is spaced.
fn glued(runs: &[(u64, u64, &str)]) -> Vec<Word> {
    let spaced = runs.iter().any(|(_, _, text)| text.contains(char::is_whitespace));
    let mut words: Vec<Word> = Vec::new();
    let mut open = false;
    for &(start, end, raw) in runs {
        let text = raw.trim();
        let joins = open && !raw.starts_with(char::is_whitespace);
        open = spaced && !text.is_empty() && !raw.ends_with(char::is_whitespace);
        if text.is_empty() {
            continue;
        }
        match words.last_mut().filter(|_| joins) {
            Some(word) => {
                word.text.push_str(text);
                word.end = word.end.max(end);
            }
            None => words.push(Word { start, end, text: text.into() }),
        }
    }
    words
}

/// The lines in the order they are sung, with a line without text where nobody sings for long.
fn with_rests(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by_key(|line| line.start);
    let mut result = Vec::with_capacity(lines.len());
    // Since when nobody sings, where it is known.
    let mut quiet = Some(0);
    for line in lines {
        if line.text.chars().all(|letter| letter.is_whitespace() || ('♩'..='♬').contains(&letter)) {
            quiet = quiet.max(Some(line.start));
            continue;
        }
        if let Some(from) = quiet.filter(|from| line.start.saturating_sub(*from) >= REST) {
            result.push(Line { start: from, end: Some(line.start), ..Line::default() });
        }
        quiet = line.end.filter(|end| *end > line.start).max(quiet.filter(|end| *end > line.start));
        result.push(line);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables_are_glued_and_silences_become_rests() {
        let answer = serde_json::json!({
            "type": "Word",
            "metadata": { "songWriters": ["Someone"] },
            "lyrics": [
                { "time": 9000, "duration": 1000, "text": "again", "syllabus": [] },
                { "time": 5000, "duration": 1500, "text": "Paper lanterns", "syllabus": [
                    { "time": 5000, "duration": 300, "text": "Pa" },
                    { "time": 5300, "duration": 200, "text": "per " },
                    { "time": 5600, "duration": 100, "text": "(oh) ", "isBackground": true },
                    { "time": 5700, "duration": 800, "text": "lanterns" },
                ] },
                { "time": 14000, "duration": 500, "text": "out", "syllabus": [] },
            ],
        });
        let words = read(&answer);
        assert_eq!(words.writers, ["Someone"]);
        let rows: Vec<_> = words.lines.iter().map(|line| (line.start, line.end, line.text.as_str())).collect();
        assert_eq!(
            rows,
            [
                (0, Some(5000), ""),
                (5000, Some(6500), "Paper lanterns"),
                (9000, Some(10000), "again"),
                (10000, Some(14000), ""),
                (14000, Some(14500), "out"),
            ]
        );
        let first = &words.lines[1].words;
        assert_eq!((first[0].text.as_str(), first[0].start, first[0].end), ("Paper", 5000, 5500));
        assert_eq!(first.len(), 2);
    }

    #[test]
    fn a_title_is_asked_for_as_it_was_first_written() {
        assert_eq!(plain_title("Song (feat. Another)"), "Song");
        assert_eq!(plain_title("Song - Remastered 2011"), "Song");
        assert_eq!(plain_title("Song - Live"), "Song - Live");
        assert_eq!(escaped("K. & ñ"), "K%2E%20%26%20%C3%B1");
    }
}
