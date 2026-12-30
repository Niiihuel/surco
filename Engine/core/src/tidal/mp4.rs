//! Extracting a native FLAC stream from fragmented MP4 (`fLaC` sample entry + `mdat` frames).

struct BoxView<'a> {
    kind: [u8; 4],
    payload: &'a [u8],
}

fn boxes(mut data: &[u8]) -> Vec<BoxView<'_>> {
    let mut out = Vec::new();
    while data.len() >= 8 {
        let short = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as u64;
        let (header, size) = match short {
            0 => (8usize, data.len() as u64),
            1 if data.len() >= 16 => {
                let wide = u64::from_be_bytes(data[8..16].try_into().unwrap_or([0; 8]));
                (16usize, wide)
            }
            _ => (8usize, short),
        };
        if size < header as u64 || size > data.len() as u64 {
            break;
        }
        out.push(BoxView {
            kind: [data[4], data[5], data[6], data[7]],
            payload: &data[header..size as usize],
        });
        data = &data[size as usize..];
    }
    out
}

fn find_stsd<'a>(data: &'a [u8]) -> Option<&'a [u8]> {
    fn search<'b>(data: &'b [u8], depth: usize) -> Option<&'b [u8]> {
        if depth > 8 {
            return None;
        }
        for view in boxes(data) {
            if &view.kind == b"stsd" {
                return Some(view.payload);
            }
            if matches!(&view.kind, b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl") {
                if let Some(found) = search(view.payload, depth + 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    search(data, 0)
}

fn valid_metadata_blocks(df_payload: &[u8]) -> Option<Vec<Vec<u8>>> {
    if df_payload.len() < 4 {
        return None;
    }
    let mut rest = &df_payload[4..];
    let mut blocks: Vec<Vec<u8>> = Vec::new();
    while rest.len() >= 4 {
        if rest.iter().all(|b| *b == 0) {
            break;
        }
        let len = ((rest[1] as usize) << 16) | ((rest[2] as usize) << 8) | rest[3] as usize;
        if rest.len() < 4 + len {
            return None;
        }
        blocks.push(rest[..4 + len].to_vec());
        rest = &rest[4 + len..];
    }
    if rest.iter().any(|b| *b != 0)
        || blocks
            .first()
            .is_none_or(|first| first[0] & 0x7f != 0 || first.len() < 38)
    {
        return None;
    }
    Some(blocks)
}

fn find_dfla_payload(entry: &[u8]) -> Option<&[u8]> {
    for start in [28usize, 10, 16] {
        let Some(slice) = entry.get(start..) else {
            continue;
        };
        if let Some(view) = boxes(slice).into_iter().find(|b| &b.kind == b"dfLa") {
            if valid_metadata_blocks(view.payload).is_some() {
                return Some(view.payload);
            }
        }
    }
    (0..entry.len().saturating_sub(8)).find_map(|pos| {
        if entry.get(pos + 4..pos + 8)? != *b"dfLa" {
            return None;
        }
        let size = u32::from_be_bytes(entry.get(pos..pos + 4)?.try_into().ok()?) as usize;
        if size < 12 || pos + size > entry.len() {
            return None;
        }
        let payload = &entry[pos + 8..pos + size];
        valid_metadata_blocks(payload).is_some().then_some(payload)
    })
}

/// Builds a native `fLaC` stream from `STREAMINFO`/metadata blocks and `mdat` sample bytes.
pub(super) fn fmp4_to_flac(data: &[u8]) -> Option<Vec<u8>> {
    let stsd = find_stsd(data)?;
    if stsd.len() < 8 {
        return None;
    }
    let entry = boxes(&stsd[8..]).into_iter().find(|b| &b.kind == b"fLaC")?;
    let dfla = find_dfla_payload(entry.payload)?;
    let mut blocks = valid_metadata_blocks(dfla)?;
    let last_index = blocks.len() - 1;
    for (index, block) in blocks.iter_mut().enumerate() {
        if index == last_index {
            block[0] |= 0x80;
        } else {
            block[0] &= 0x7f;
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"fLaC");
    for block in blocks {
        out.extend_from_slice(&block);
    }
    for view in boxes(data) {
        if &view.kind == b"mdat" {
            out.extend_from_slice(view.payload);
        }
    }
    (out.starts_with(b"fLaC") && out[4] & 0x7f == 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = ((8 + payload.len()) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn wide_bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = 1u32.to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend(((16 + payload.len()) as u64).to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn sample_track(dfla: Option<&[u8]>, mdat_payloads: &[&[u8]]) -> Vec<u8> {
        let mut entry_body = vec![0u8; 28];
        if let Some(df) = dfla {
            entry_body.extend(bx(b"dfLa", df));
        }
        let mut stsd = vec![0u8; 4];
        stsd.extend_from_slice(&1u32.to_be_bytes());
        stsd.extend(bx(b"fLaC", &entry_body));
        let moov = bx(
            b"moov",
            &bx(
                b"trak",
                &bx(b"mdia", &bx(b"minf", &bx(b"stbl", &bx(b"stsd", &stsd)))),
            ),
        );
        let mut out = moov;
        out.extend(bx(b"moof", &[0u8; 16]));
        for payload in mdat_payloads {
            out.extend(bx(b"mdat", payload));
        }
        out
    }

    #[test]
    fn extracts_flac_header_and_frames_with_metadata_flags() {
        let mut streaminfo = vec![0u8; 34];
        streaminfo[0] = 0x12;
        let mut comment = vec![0u8; 12];
        comment[0] = b'v';
        let mut df = vec![0u8; 4];
        df.extend(bx_payload(0x00, &streaminfo));
        df.extend(bx_payload(0x04, &comment));
        let m1: &[u8] = &[0xff, 0xf8, 0x69, 0x18];
        let m2: &[u8] = &[0xff, 0xf8, 0x69, 0x20];
        let mp4 = sample_track(Some(&df), &[m1, m2]);
        let flac = fmp4_to_flac(&mp4).unwrap();
        assert_eq!(&flac[..4], b"fLaC");
        assert_eq!(flac[4], 0x00);
        let second_header = 4 + 4 + 34;
        assert_eq!(flac[second_header], 0x84);
        assert!(flac.ends_with(&[m1, m2].concat()));
    }

    #[test]
    fn single_streaminfo_gets_last_flag_and_handles_64_bit_mdat() {
        let streaminfo = vec![0u8; 34];
        let mut df = vec![0u8; 4];
        df.extend(bx_payload(0x00, &streaminfo));
        let mut entry_body = vec![0u8; 28];
        entry_body.extend(bx(b"dfLa", &df));
        let mut stsd = vec![0u8; 4];
        stsd.extend_from_slice(&1u32.to_be_bytes());
        stsd.extend(bx(b"fLaC", &entry_body));
        let mut mp4 = bx(b"moov", &bx(b"trak", &bx(b"stbl", &bx(b"stsd", &stsd))));
        mp4.extend(wide_bx(b"mdat", &[1, 2, 3, 4]));
        let flac = fmp4_to_flac(&mp4).unwrap();
        assert_eq!(flac.len(), 4 + 38 + 4);
        assert_eq!(flac[4], 0x80);
        assert_eq!(&flac[flac.len() - 4..], &[1, 2, 3, 4]);
    }

    #[test]
    fn rejects_non_flac_or_truncated_boxes_without_panicking() {
        assert!(fmp4_to_flac(&sample_track(None, &[&[1, 2, 3]])).is_none());
        assert!(fmp4_to_flac(&[0, 0, 0, 100, b'm', b'o', b'o', b'v', 1]).is_none());
        assert!(fmp4_to_flac(b"").is_none());
    }

    fn bx_payload(kind: u8, body: &[u8]) -> Vec<u8> {
        let len = body.len();
        vec![kind, (len >> 16) as u8, (len >> 8) as u8, len as u8]
            .into_iter()
            .chain(body.iter().copied())
            .collect()
    }
}
