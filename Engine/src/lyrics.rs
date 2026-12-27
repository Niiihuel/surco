//! Lyrics timed by the word, from LyricsPlus, the open service behind YouLy+, as Surco reads them.
//!
//! It lives on the machines of volunteers: whoever asks has something else for when it does not answer.

use std::time::Duration;

use serde_json::Value;
use stopify_engine::{Engine, Error, Result};
use stopify_engine::models::{Lyrics, Track};

const MIRRORS: [&str; 2] = ["https://lyricsplus.binimum.org", "https://lyricsplus.prjktla.my.id"];
const PATIENCE: Duration = Duration::from_secs(8);
const TRANSLATOR: &str = "https://clients5.google.com/translate_a/t";
/// The bytes of words in one address.
const MOST: usize = 6_000;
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
    pub translation: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub lines: Vec<Line>,
    pub synced: bool,
    pub writers: Vec<String>,
    /// The language they are in, where somebody said it.
    language: String,
}

impl Words {
    /// Whether they are in another language than this one, as far as is known, and nobody has said what they mean.
    pub fn translatable(&self, language: &str) -> bool {
        let wanted = short(language);
        !wanted.is_empty() && short(&self.language) != wanted && self.lines.iter().all(|line| line.translation.is_empty())
    }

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
            ..Line::default()
        });
        let lines = lines.collect();
        Self { lines: if lyrics.synced { with_rests(lines) } else { lines }, synced: lyrics.synced, ..Self::default() }
    }
}

/// The words of a song: those timed one by one before any other. Spotify has the translation of either.
pub async fn find(engine: &Engine, track: &Track, language: &str) -> Option<Words> {
    let (mut plus, own) = tokio::join!(plus(engine, track), engine.lyrics(track));
    let own = own.ok();
    let translated = own.as_deref().map(|lyrics| translated(lyrics, language)).unwrap_or_default();
    let mut own = own.map(|lyrics| Words::from(&*lyrics)).filter(|words| !words.lines.is_empty());
    for words in [&mut plus, &mut own].into_iter().flatten() {
        translate(&mut words.lines, &translated);
    }
    match (plus, own) {
        (Some(plus), _) if plus.by_word() => Some(plus),
        (Some(plus), Some(own)) => Some(if own.synced { own } else { plus }),
        (plus, own) => plus.or(own),
    }
}

/// Only the language itself: "es" of "es-419".
fn short(language: &str) -> String {
    language.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase()
}

/// Gives each line what Google says it means, or the words their language if it is the one that was asked for.
// shortcut: the address that Chrome's dictionary asks, which takes no key and may refuse whoever asks for a lot; one
// with a key if it does.
pub async fn ask_translation(engine: &Engine, words: &mut Words, language: &str) -> Result<()> {
    let to = short(language);
    let mut lines: Vec<&mut Line> = words.lines.iter_mut().filter(|line| !line.text.is_empty()).collect();
    let lengths: Vec<usize> = lines.iter().map(|line| escaped(&line.text).len()).collect();
    let mut rest = lines.as_mut_slice();
    for count in parts(&lengths) {
        let (now, later) = std::mem::take(&mut rest).split_at_mut(count);
        rest = later;
        let said: Vec<_> = now.iter().map(|line| line.text.as_str()).collect();
        let url = format!("{TRANSLATOR}?client=dict-chrome-ex&sl=auto&tl={to}&q={}", escaped(&said.join("\n")));
        let answer: Value = serde_json::from_slice(&engine.picture(&url).await?).unwrap_or_default();
        if answer[0][1].as_str().is_some_and(|language| short(language) == to) {
            words.language = to;
            return Ok(());
        }
        let there: Vec<_> = answer[0][0].as_str().unwrap_or_default().split('\n').map(str::trim).collect();
        if there.len() != now.len() {
            return Err(Error::Data("the translation has other lines".into()));
        }
        for (line, there) in now.iter_mut().zip(there) {
            if letters(there) != letters(&line.text) {
                line.translation = there.to_owned();
            }
        }
    }
    Ok(())
}

/// How many lines go in each address, which cannot be endless. `lengths` is what each takes there.
fn parts(lengths: &[usize]) -> Vec<usize> {
    let mut parts = Vec::new();
    let mut taken = usize::MAX;
    for length in lengths {
        // And the end of the line.
        taken = taken.saturating_add(length + 3);
        match parts.last_mut() {
            Some(last) if taken <= MOST => *last += 1,
            _ => {
                parts.push(1);
                taken = length + 3;
            }
        }
    }
    parts
}

/// Each line that has a translation to a language, when it begins, and what it is there.
fn translated(lyrics: &Lyrics, language: &str) -> Vec<(u64, String, String)> {
    let wanted = short(language);
    let found = lyrics.translations.iter().find(|translation| !wanted.is_empty() && short(&translation.language) == wanted);
    let Some(translation) = found else { return Vec::new() };
    let lines = lyrics.lines.iter().zip(&translation.lines);
    let lines = lines.map(|(line, there)| (line.start_ms, letters(&line.words), there.trim().to_owned()));
    lines.filter(|(_, line, there)| ![String::new(), letters(there)].contains(line) && !there.is_empty()).collect()
}

/// What two writings of the same line share.
fn letters(line: &str) -> String {
    line.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whoever timed the words may have cut the lines in another way, and those have none.
fn translate(lines: &mut [Line], translated: &[(u64, String, String)]) {
    for line in lines {
        let own = letters(&line.text);
        let near = translated.iter().filter(|(_, there, _)| *there == own);
        if let Some((_, _, there)) = near.min_by_key(|(start, _, _)| start.abs_diff(line.start)) {
            line.translation.clone_from(there);
        }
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
        let words = serde_json::from_slice(&bytes).map(|answer| read(&answer, &track.name, artist)).unwrap_or_default();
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

/// Some begin with the name of the song and whose it is, or with who wrote it: names with a bar between them.
fn is_credits(line: &str, title: &str, artist: &str) -> bool {
    let said = letters(line);
    let named = line.contains('-') && said.starts_with(&letters(plain_title(title))) && said.ends_with(&letters(artist));
    named || line.split_whitespace().any(|word| word.trim_matches('/').contains('/'))
}

fn read(answer: &Value, title: &str, artist: &str) -> Words {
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
                ..Line::default()
            },
            _ => Line {
                start,
                end: own,
                text: line["text"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" "),
                ..Line::default()
            },
        })
    });
    let lines = lines.skip_while(|line| is_credits(&line.text, title, artist));
    let writers = answer["metadata"]["songWriters"].as_array().into_iter().flatten();
    Words {
        lines: with_rests(lines.collect()),
        synced: answer["type"] != "None",
        writers: writers.filter_map(|name| name.as_str().map(str::to_owned)).collect(),
        language: answer["metadata"]["language"].as_str().unwrap_or_default().to_owned(),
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
    use stopify_engine::models::{LyricLine, Translation};

    use super::*;

    #[test]
    fn syllables_are_glued_and_silences_become_rests() {
        let answer = serde_json::json!({
            "type": "Word",
            "metadata": { "songWriters": ["Someone"], "language": "en" },
            "lyrics": [
                { "time": 500, "duration": 400, "text": "Lanterns (Live) - A Band", "syllabus": [] },
                { "time": 1000, "duration": 900, "text": "Someone/Another One", "syllabus": [] },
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
        let words = read(&answer, "Lanterns (feat. Someone)", "A Band");
        assert_eq!(words.writers, ["Someone"]);
        assert!(words.translatable("es-AR") && !words.translatable("en-GB") && !words.translatable(""));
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
    fn each_line_gets_its_own_translation() {
        let line = |start_ms, words: &str| LyricLine { start_ms, end_ms: 0, words: words.into() };
        let there = |language: &str, lines: &[&str]| Translation {
            language: language.into(),
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        };
        let lyrics = Lyrics {
            synced: true,
            lines: [(1000, "Hold on,"), (5000, "Hold on"), (9000, "La la"), (12000, "Home"), (15000, "♪")]
                .map(|(start, words)| line(start, words))
                .to_vec(),
            translations: vec![
                there("pt", &["Espera"]),
                there("es-419", &["Aguanta", "Resiste", "La la", "Casa", "Música"]),
                there("fi", &["Odota"]),
            ],
            background: 0,
            text: 0,
            highlight: 0,
            provider: String::new(),
        };
        let row = |start, text: &str| Line { start, text: text.into(), ..Line::default() };
        let mut lines =
            [row(0, ""), row(900, "hold on"), row(5200, "Hold on!"), row(9000, "La la"), row(12000, "At home")];
        translate(&mut lines, &translated(&lyrics, "es-AR"));
        assert_eq!(lines.map(|line| line.translation), ["", "Aguanta", "Resiste", "", ""]);
        assert!(["de", "fil", ""].iter().all(|language| translated(&lyrics, language).is_empty()));
    }

    #[test]
    fn long_words_go_in_more_than_one_address() {
        assert_eq!(parts(&[1000, 2000, 2900, 100, 9000, 5]), [3, 1, 1, 1]);
        assert!(parts(&[]).is_empty());
    }

    #[test]
    fn a_title_is_asked_for_as_it_was_first_written() {
        assert_eq!(plain_title("Song (feat. Another)"), "Song");
        assert_eq!(plain_title("Song - Remastered 2011"), "Song");
        assert_eq!(plain_title("Song - Live"), "Song - Live");
        assert_eq!(escaped("K. & ñ"), "K%2E%20%26%20%C3%B1");
    }
}
