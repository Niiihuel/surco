//! Reading playlists from CSV files: Exportify exports, TuneMyMusic "export to file"
//! tables, and generic CSVs with title and artist columns.

use crate::transfer::Wanted;

/// A playlist extracted from a CSV table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvPlaylist {
    pub name: String,
    pub tracks: Vec<Wanted>,
}

/// Why a CSV file could not be read as playlists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvError {
    Empty,
    MissingTitleColumn,
    NoTracks,
}

/// Parses RFC 4180 CSV rows, handling UTF-8 BOM, quoted fields, escaped quotes (`""`),
/// embedded commas, and newlines inside quoted values.
pub fn parse_rows(input: &str) -> Vec<Vec<String>> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let delimiter = detect_delimiter(input);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;
    let mut field_started = false;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if !field_started && c == '"' {
            in_quotes = true;
            field_started = true;
        } else if c == delimiter {
            row.push(std::mem::take(&mut field));
            field_started = false;
        } else if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|cell| !cell.trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
            field_started = false;
        } else if c == '\n' {
            row.push(std::mem::take(&mut field));
            if row.iter().any(|cell| !cell.trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
            field_started = false;
        } else {
            field.push(c);
            field_started = true;
        }
    }
    if field_started || !row.is_empty() {
        row.push(field);
        if row.iter().any(|cell| !cell.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// Reads playlists from a CSV document. Rows are grouped by playlist name when a playlist
/// column is present; otherwise all tracks go into one playlist named `fallback_name`.
pub fn parse_playlists(input: &str, fallback_name: &str) -> Result<Vec<CsvPlaylist>, CsvError> {
    let rows = parse_rows(input);
    let Some((header, body)) = rows.split_first() else {
        return Err(CsvError::Empty);
    };
    let columns = Columns::match_header(header);
    let title_col = columns.title.ok_or(CsvError::MissingTitleColumn)?;
    let fallback = if fallback_name.trim().is_empty() { "Import" } else { fallback_name.trim() };

    let mut playlists: Vec<CsvPlaylist> = Vec::new();
    for row in body {
        let title = cell(row, title_col).trim();
        if title.is_empty() {
            continue;
        }
        // TuneMyMusic exports followed artists/albums as rows with a Type of Artist or Album.
        if let Some(kind_col) = columns.kind {
            let kind = normalize_header(cell(row, kind_col));
            if matches!(kind.as_str(), "artist" | "artista" | "album") {
                continue;
            }
        }
        let artist = columns
            .artist
            .map(|col| clean_artists(cell(row, col)))
            .unwrap_or_default();
        let album = columns
            .album
            .map(|col| cell(row, col).trim())
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let duration_ms = columns
            .duration_ms
            .and_then(|col| parse_ms(cell(row, col)))
            .or_else(|| columns.duration.and_then(|col| parse_duration(cell(row, col))))
            .unwrap_or(0);
        let isrc = columns
            .isrc
            .map(|col| cell(row, col).trim())
            .filter(|value| !value.is_empty())
            .map(str::to_owned);

        let list_name = columns
            .playlist
            .map(|col| cell(row, col).trim())
            .filter(|name| !name.is_empty())
            .unwrap_or(fallback);

        let song = Wanted {
            title: title.to_owned(),
            artist,
            duration_ms,
            album,
            isrc,
        };
        if let Some(existing) = playlists.iter_mut().find(|list| list.name == list_name) {
            existing.tracks.push(song);
        } else {
            playlists.push(CsvPlaylist {
                name: list_name.to_owned(),
                tracks: vec![song],
            });
        }
    }
    if playlists.is_empty() {
        return Err(CsvError::NoTracks);
    }
    Ok(playlists)
}

#[derive(Default)]
struct Columns {
    title: Option<usize>,
    artist: Option<usize>,
    album: Option<usize>,
    duration_ms: Option<usize>,
    duration: Option<usize>,
    isrc: Option<usize>,
    playlist: Option<usize>,
    kind: Option<usize>,
}

impl Columns {
    fn match_header(header: &[String]) -> Self {
        let mut cols = Self::default();
        for (index, raw) in header.iter().enumerate() {
            let name = normalize_header(raw);
            match name.as_str() {
                "track name" | "track" | "title" | "song" | "song name" | "name" | "track title"
                | "nombre de la pista" | "nombre de la cancion" | "titulo" | "cancion" | "pista"
                | "titre" | "nom du titre" | "titel" | "nome da faixa" | "faixa"
                    if cols.title.is_none() =>
                {
                    cols.title = Some(index);
                }
                "artist name(s)" | "artist name" | "artist" | "artists" | "artist(s)"
                | "artista" | "artistas" | "nombre del artista" | "nombre(s) del artista"
                | "artiste" | "artistes" | "kunstler" | "interprete"
                    if cols.artist.is_none() =>
                {
                    cols.artist = Some(index);
                }
                "album name" | "album" | "nombre del album" | "release" | "release name"
                    if cols.album.is_none() =>
                {
                    cols.album = Some(index);
                }
                "track duration (ms)" | "duration (ms)" | "duration_ms" | "duracion (ms)" | "length (ms)"
                    if cols.duration_ms.is_none() =>
                {
                    cols.duration_ms = Some(index);
                }
                "duration" | "length" | "time" | "duracion" | "duree" | "dauer" | "track duration"
                    if cols.duration.is_none() =>
                {
                    cols.duration = Some(index);
                }
                "isrc" | "track isrc" | "isrc code" | "codigo isrc" if cols.isrc.is_none() => {
                    cols.isrc = Some(index);
                }
                "playlist name" | "playlist" | "list name" | "list" | "nombre de la playlist"
                | "nombre de la lista" | "lista"
                    if cols.playlist.is_none() =>
                {
                    cols.playlist = Some(index);
                }
                "type" | "tipo" if cols.kind.is_none() => {
                    cols.kind = Some(index);
                }
                _ => {}
            }
        }
        cols
    }
}

fn cell(row: &[String], index: usize) -> &str {
    row.get(index).map(String::as_str).unwrap_or("")
}

/// Chooses `;` only when the header row uses `;` outside quotes and has no `,`.
fn detect_delimiter(input: &str) -> char {
    let mut in_quotes = false;
    let (mut commas, mut semicolons) = (0usize, 0usize);
    for c in input.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            '\n' | '\r' if !in_quotes => break,
            ',' if !in_quotes => commas += 1,
            ';' if !in_quotes => semicolons += 1,
            _ => {}
        }
    }
    if commas == 0 && semicolons > 0 { ';' } else { ',' }
}

/// Normalizes a column heading: lowercase, unaccented, collapsed spaces.
fn normalize_header(raw: &str) -> String {
    let unaccented = |c: char| match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        other => other,
    };
    let lower: String = raw.trim().to_lowercase().chars().map(unaccented).collect();
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cleans Exportify's `\,`-escaped commas inside artist names and normalizes spacing between
/// comma-separated artists.
fn clean_artists(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some(',' | ';')) {
            current.push(chars.next().unwrap());
        } else if c == ',' || c == ';' {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_owned());
            }
            current.clear();
        } else {
            current.push(c);
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        parts.push(trimmed.to_owned());
    }
    parts.join(", ")
}

fn parse_ms(raw: &str) -> Option<u64> {
    let digits = raw.trim();
    digits.parse::<u64>().ok()
}

fn parse_duration(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains(':') {
        let mut total_ms = 0u64;
        for part in raw.split(':') {
            let seconds = part.trim().parse::<f64>().ok()?;
            total_ms = total_ms.saturating_mul(60).saturating_add((seconds * 1000.0).round() as u64);
        }
        return Some(total_ms);
    }
    let value = raw.parse::<f64>().ok()?;
    if value <= 0.0 {
        return None;
    }
    // Values 10,000+ are already milliseconds; smaller numbers are seconds.
    Some(if value >= 10_000.0 { value.round() as u64 } else { (value * 1000.0).round() as u64 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_fields_commas_escaped_quotes_and_embedded_newlines() {
        let input = "\u{feff}Title,Artist,Album\r\n\"Hello, \"\"World\"\"\",\"Line 1\nLine 2\",Plain\r\n\r\n";
        let rows = parse_rows(input);
        assert_eq!(rows, vec![
            vec!["Title", "Artist", "Album"],
            vec!["Hello, \"World\"", "Line 1\nLine 2", "Plain"],
        ]);
    }

    #[test]
    fn reads_exportify_csv_with_escaped_artist_commas_ms_duration_and_isrc() {
        let csv = concat!(
            "Track URI,Track Name,Artist Name(s),Album Name,Track Duration (ms),ISRC\n",
            "spotify:track:1,EARFQUAKE,\"Tyler\\, The Creator,Playboi Carti\",IGOR,190066,USQX91901053\n",
            "spotify:track:2,\"Runaway (feat. Pusha T)\",\"Kanye West;Pusha T\",My Beautiful Dark Twisted Fantasy,547733,USUM71027193\n",
        );
        let lists = parse_playlists(csv, "My Export").unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, "My Export");
        assert_eq!(lists[0].tracks.len(), 2);
        assert_eq!(lists[0].tracks[0], Wanted {
            title: "EARFQUAKE".into(),
            artist: "Tyler, The Creator, Playboi Carti".into(),
            duration_ms: 190_066,
            album: Some("IGOR".into()),
            isrc: Some("USQX91901053".into()),
        });
        assert_eq!(lists[0].tracks[1].artist, "Kanye West, Pusha T");
    }

    #[test]
    fn reads_tunemymusic_csv_grouped_by_playlist_name_and_skips_non_tracks() {
        let csv = concat!(
            "Track name,Artist name,Album,Playlist name,Type,ISRC\n",
            "One More Time,Daft Punk,Discovery,Road Trip,Playlist,GBDUW0000053\n",
            "Aerodynamic,Daft Punk,Discovery,Road Trip,Playlist,GBDUW0000054\n",
            "Labios Rotos,Zoé,MTV Unplugged,Chill,Playlist,\n",
            "Daft Punk,,,Followed,Artist,\n",
        );
        let lists = parse_playlists(csv, "Fallback").unwrap();
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].name, "Road Trip");
        assert_eq!(lists[0].tracks.len(), 2);
        assert_eq!(lists[0].tracks[0].isrc.as_deref(), Some("GBDUW0000053"));
        assert_eq!(lists[1].name, "Chill");
        assert_eq!(lists[1].tracks.len(), 1);
        assert_eq!(lists[1].tracks[0].isrc, None);
    }

    #[test]
    fn reads_localized_headers_and_mm_ss_durations() {
        let csv = "Título;Artista;Álbum;Duración\nSoñé;Zoé;Rocanlover;3:46\n";
        let lists = parse_playlists(csv, "Rocanlover").unwrap();
        assert_eq!(lists[0].tracks.len(), 1);
        assert_eq!(lists[0].tracks[0].title, "Soñé");
        assert_eq!(lists[0].tracks[0].artist, "Zoé");
        assert_eq!(lists[0].tracks[0].album.as_deref(), Some("Rocanlover"));
        assert_eq!(lists[0].tracks[0].duration_ms, 226_000);
    }

    #[test]
    fn rejects_empty_or_unrecognized_csv_files() {
        assert_eq!(parse_playlists("", "Empty"), Err(CsvError::Empty));
        assert_eq!(parse_playlists("foo,bar\n1,2\n", "Bad"), Err(CsvError::MissingTitleColumn));
        assert_eq!(parse_playlists("Title,Artist\n,\n", "None"), Err(CsvError::NoTracks));
    }
}
