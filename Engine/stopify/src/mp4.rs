//! The little of MP4 that a file in pieces needs: where they are, as an HLS list, and some of them as another file.

/// A part of a file that can be read by itself: its first and last byte, and its time in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub from: u64,
    pub to: u64,
    pub start: f64,
    pub end: f64,
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn long(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// The boxes from `at` up to `end`: the name of each, where it begins and where it ends.
fn boxes(bytes: &[u8], mut at: usize, end: usize) -> Vec<([u8; 4], usize, usize)> {
    let mut found = Vec::new();
    while let (Some(size), Some(name)) = (number(bytes, at), bytes.get(at + 4..at + 8)) {
        let next = at.saturating_add(size as usize);
        if size < 8 || next > end {
            break;
        }
        found.push((name.try_into().expect("four bytes"), at, next));
        at = next;
    }
    found
}

/// The places of the boxes under a path of names.
fn under(bytes: &[u8], path: &[&[u8; 4]]) -> Vec<(usize, usize)> {
    path.iter().enumerate().fold(vec![(0, bytes.len())], |places, (depth, name)| {
        let inside = |(from, to)| boxes(bytes, if depth == 0 { from } else { from + 8 }, to);
        places.into_iter().flat_map(inside).filter(|(found, ..)| found == *name).map(|(_, from, to)| (from, to)).collect()
    })
}

/// What the index of a file says. Nothing when it has none, or one of other indexes.
pub fn pieces(head: &[u8]) -> Option<Vec<Piece>> {
    let (at, end) = *under(head, &[b"sidx"]).first()?;
    let scale = f64::from(number(head, at + 16).filter(|scale| *scale > 0)?);
    let (mut time, mut from, list) = if head[at + 8] == 0 {
        (u64::from(number(head, at + 20)?), u64::from(number(head, at + 24)?), at + 28)
    } else {
        (long(head, at + 20)?, long(head, at + 28)?, at + 36)
    };
    from = from.checked_add(end as u64)?;
    let count = usize::from(u16::from_be_bytes(head.get(list + 2..list + 4)?.try_into().ok()?));
    let mut pieces = Vec::with_capacity(count);
    for row in 0..count {
        let (size, length) = (number(head, list + 4 + 12 * row)?, number(head, list + 8 + 12 * row)?);
        if size == 0 || size >> 31 != 0 {
            return None;
        }
        let (to, next) = (from + u64::from(size), time + u64::from(length));
        pieces.push(Piece { from, to: to - 1, start: time as f64 / scale, end: next as f64 / scale });
        (from, time) = (to, next);
    }
    (!pieces.is_empty()).then_some(pieces)
}

/// The pieces of a file as an HLS list, which is what Apple's player opens. `key` is the line of the key, if any.
pub fn playlist(url: &str, pieces: &[Piece], key: &str) -> String {
    let longest = pieces.iter().map(|piece| piece.end - piece.start).fold(0.0, f64::max);
    let rows: String = pieces
        .iter()
        .map(|piece| format!("#EXTINF:{:.6},\n#EXT-X-BYTERANGE:{}@{}\n{url}\n", piece.end - piece.start, piece.to + 1 - piece.from, piece.from))
        .collect();
    format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n\
         {key}#EXT-X-MAP:URI=\"{url}\",BYTERANGE=\"{}@0\"\n{rows}#EXT-X-ENDLIST\n",
        longest.ceil(),
        pieces.first().map_or(0, |piece| piece.from)
    )
}

/// Some pieces of a file of one track as another file, that begins at zero and lasts what they do. `head` is what the
/// file has before them.
pub fn cut(head: &[u8], pieces: &[u8], seconds: f64) -> Option<Vec<u8>> {
    let of = |name: &[u8; 4]| under(head, &[name]).first().map(|(from, to)| &head[*from..*to]);
    let mut file = [of(b"ftyp")?, of(b"moov")?, pieces].concat();
    let times: Vec<usize> = under(&file, &[b"moof", b"traf", b"tfdt"]).into_iter().map(|(at, _)| at).collect();
    let read = |file: &[u8], at: usize| if file[at + 8] == 0 { number(file, at + 12).map(u64::from) } else { long(file, at + 12) };
    let first = read(&file, *times.first()?)?;
    for at in times {
        let time = read(&file, at)?.checked_sub(first)?;
        if file[at + 8] == 0 {
            file[at + 12..at + 16].copy_from_slice(&u32::try_from(time).ok()?.to_be_bytes());
        } else {
            file[at + 12..at + 20].copy_from_slice(&time.to_be_bytes());
        }
    }
    // Where the length is written, from the beginning of each box and by its version, and whose clock it is in.
    let clock = |file: &[u8], path: &[&[u8; 4]]| {
        let (at, _) = *under(file, path).first()?;
        number(file, at + if *file.get(at + 8)? == 0 { 20 } else { 28 })
    };
    let (movie, media) = (clock(&file, &[b"moov", b"mvhd"]), clock(&file, &[b"moov", b"trak", b"mdia", b"mdhd"]));
    let lengths: [(&[&[u8; 4]], [usize; 2], Option<u32>); 5] = [
        (&[b"moov", b"mvhd"], [24, 32], movie),
        (&[b"moov", b"trak", b"tkhd"], [28, 36], movie),
        (&[b"moov", b"trak", b"edts", b"elst"], [16, 16], movie),
        (&[b"moov", b"trak", b"mdia", b"mdhd"], [24, 32], media),
        (&[b"moov", b"mvex", b"mehd"], [12, 12], movie),
    ];
    for (path, places, clock) in lengths {
        let (Some((at, end)), Some(clock)) = (under(&file, path).first().copied(), clock) else { continue };
        let length = (seconds * f64::from(clock)).round() as u64;
        let (from, bytes) = if file[at + 8] == 0 {
            (at + places[0], u32::try_from(length).ok()?.to_be_bytes().to_vec())
        } else {
            (at + places[1], length.to_be_bytes().to_vec())
        };
        if from + bytes.len() <= end {
            file[from..from + bytes.len()].copy_from_slice(&bytes);
        }
    }
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes(), name.as_slice(), body].concat()
    }

    fn numbers(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|number| number.to_be_bytes()).collect()
    }

    #[test]
    fn an_index_says_where_each_piece_is_and_becomes_a_list() {
        let start = [boxed(b"ftyp", b"dash"), boxed(b"moov", b"")].concat();
        // Two pieces of 2 and 1.5 seconds.
        let index = boxed(b"sidx", &numbers(&[0, 1, 1000, 0, 0, 2, 100, 2000, 0, 50, 1500, 0]));
        let head = [start, index].concat();
        let at = head.len() as u64;
        let found = pieces(&head).unwrap();
        assert_eq!(found, [Piece { from: at, to: at + 99, start: 0.0, end: 2.0 }, Piece { from: at + 100, to: at + 149, start: 2.0, end: 3.5 }]);
        let list = playlist("https://a/b", &found, "");
        assert!(list.contains(&format!("#EXT-X-MAP:URI=\"https://a/b\",BYTERANGE=\"{at}@0\"\n#EXTINF:2.000000,\n#EXT-X-BYTERANGE:100@{at}\n")), "{list}");
        assert!(pieces(&head[..head.len() - 1]).is_none() && pieces(b"nothing").is_none());
    }

    #[test]
    fn what_is_cut_begins_at_zero() {
        let piece = |time: u32| boxed(b"moof", &boxed(b"traf", &boxed(b"tfdt", &numbers(&[0, time]))));
        let head = [boxed(b"ftyp", b""), boxed(b"moov", b"abc"), boxed(b"sidx", b"")].concat();
        let file = cut(&head, &[piece(700), piece(900)].concat(), 1.0).unwrap();
        assert_eq!(file, [boxed(b"ftyp", b""), boxed(b"moov", b"abc"), piece(0), piece(200)].concat());
        assert!(cut(&head, b"", 1.0).is_none() && cut(b"", &piece(1), 1.0).is_none());
        // The whole of the movie was 90 seconds, by a clock of 100 and in its new form by one of 1000.
        let moov = |old: u32, new: u32| {
            let track = boxed(b"trak", &boxed(b"mdia", &boxed(b"mdhd", &numbers(&[1 << 24, 0, 0, 0, 0, 1000, 0, new, 0]))));
            boxed(b"moov", &[boxed(b"mvhd", &numbers(&[0, 0, 0, 100, old, 0])), track].concat())
        };
        let file = cut(&[boxed(b"ftyp", b""), moov(9000, 90_000)].concat(), &piece(5), 1.5).unwrap();
        assert_eq!(file, [boxed(b"ftyp", b""), moov(150, 1500), piece(0)].concat());
    }
}
