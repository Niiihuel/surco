//! Sample decryption of an ISO-BMFF file the way ISO/IEC 23001-7 (CENC) describes it, written from
//! that description: the `tenc` of a track says which key and IV a sample of it takes, and its `senc`
//! says which stretches of the sample are the protected ones and how many clear bytes sit between them.
//!
//! Both schemes are opened: `cenc` (AES-128 in counter mode, which is what Spotify's `file_ids_mp4`
//! files use) and `cbcs` (the pattern mode Apple's HLS files use, with its blocks alternately opened
//! in CBC and left clear). Samples can also be opened by an external decryptor such as a Widevine CDM.
//! `clean_mp4` clears the protection metadata afterwards with same-size `free` boxes, so a saved file
//! plays as ordinary unprotected audio and no byte offset in the file moves.

use aes::Aes128;
use aes::cipher::{KeyIvInit, StreamCipher};
use ctr::Ctr128BE;

use crate::{Error, Result};

type Kid = [u8; 16];
type Key = [u8; 16];

const WIDEVINE_SYSTEM: [u8; 16] = [
    0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21, 0xed,
];

fn err_data(message: impl Into<String>) -> Error {
    Error::Data(message.into())
}

fn be16(bytes: &[u8]) -> Option<u16> {
    bytes.get(..2).map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
}

fn be24(bytes: &[u8]) -> Option<u32> {
    bytes.get(..3).map(|trio| u32::from_be_bytes([0, trio[0], trio[1], trio[2]]))
}

fn be32(bytes: &[u8]) -> Option<u32> {
    bytes.get(..4).map(|quad| u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

fn be32_at(bytes: &[u8], at: usize) -> Option<u32> {
    be32(bytes.get(at..)?)
}

fn be64_at(bytes: &[u8], at: usize) -> Option<u64> {
    bytes.get(at..at + 8).map(|octet| u64::from_be_bytes(octet.try_into().unwrap()))
}

/// One box of the file: where its header starts, where its body starts, and where it ends.
struct Bx<'a> {
    kind: [u8; 4],
    start: usize,
    body: usize,
    end: usize,
    data: &'a [u8],
}

impl Bx<'_> {
    fn body(&self) -> &[u8] {
        &self.data[self.body..self.end]
    }

    fn is(&self, kind: &str) -> bool {
        &self.kind == kind.as_bytes()
    }

    fn child<'a>(data: &'a [u8], parent: &Bx<'a>, kind: &str) -> Option<Bx<'a>> {
        boxes(data, parent.body, parent.end).ok()?.into_iter().find(|child| child.is(kind))
    }

    fn children<'a>(data: &'a [u8], parent: &Bx<'a>, kind: &str) -> Vec<Bx<'a>> {
        boxes(data, parent.body, parent.end).unwrap_or_default().into_iter().filter(|child| child.is(kind)).collect()
    }
}

fn boxes(data: &[u8], start: usize, end: usize) -> Result<Vec<Bx<'_>>> {
    let mut found = Vec::new();
    let mut at = start;
    while at + 8 <= end && at + 8 <= data.len() {
        let size32 = be32_at(data, at).unwrap_or(0);
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        let (size, header) = if size32 == 1 {
            let size = be64_at(data, at + 8).ok_or_else(|| err_data("MP4 box size runs past the file"))?;
            (usize::try_from(size).map_err(|_| err_data("MP4 box is larger than this file can be"))?, 16)
        } else if size32 == 0 {
            (end - at, 8)
        } else {
            (size32 as usize, 8)
        };
        if size < header || at + size > end || at + size > data.len() {
            return Err(err_data("MP4 box size runs past its parent"));
        }
        found.push(Bx { kind, start: at, body: at + header, end: at + size, data });
        at += size;
    }
    Ok(found)
}

/// The Widevine `pssh` box of the file, whole, where the file has one.
pub fn widevine_pssh(data: &[u8]) -> Option<Vec<u8>> {
    fn sought<'a>(data: &'a [u8], parent: &Bx<'a>, depth: usize) -> Option<(usize, usize)> {
        if depth > 4 {
            return None;
        }
        for child in Bx::children(data, parent, "pssh") {
            // Version and flags, then the system id that names Widevine.
            if child.body().get(4..20) == Some(&WIDEVINE_SYSTEM[..]) {
                return Some((child.start, child.end));
            }
        }
        for kind in ["trak", "mdia", "minf", "stbl", "udta", "pssh"] {
            for child in Bx::children(data, parent, kind) {
                if let Some(found) = sought(data, &child, depth + 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    let top = boxes(data, 0, data.len()).ok()?;
    let moov = top.iter().find(|bx| bx.is("moov"))?;
    let (start, end) = sought(data, moov, 0)?;
    Some(data[start..end].to_vec())
}

/// What a track's encryption says.
#[derive(Clone)]
struct TrackEnc {
    kid: Kid,
    scheme: [u8; 4],
    iv_size: usize,
    constant_iv: Option<[u8; 16]>,
    /// The CBCS pattern in 16-byte blocks: blocks to open, then blocks left clear. Zero and zero
    /// opens the whole protected stretch.
    pattern: (usize, usize),
}

fn track_of(data: &[u8], trak: &Bx<'_>) -> u32 {
    let Some(tkhd) = Bx::child(data, trak, "tkhd") else { return 0 };
    let body = tkhd.body();
    // After the version and flags: creation and modification (8 bytes each, 16 in version 1), then the id.
    let at = if body.first() == Some(&1) { 20 } else { 12 };
    be32_at(body, at).unwrap_or(0)
}

/// The `sinf` a sample entry carries, searched for by its header: an `mp4a` entry is mostly fixed
/// fields before the boxes it holds, and the entry itself holds no sample data to mistake for one.
fn sinf_in(data: &[u8], start: usize, end: usize) -> Option<Bx<'_>> {
    let mut at = start + 8;
    while at + 8 <= end {
        if &data[at + 4..at + 8] == b"sinf" {
            let size = be32_at(data, at)? as usize;
            if (8..=end - at).contains(&size) {
                return Some(Bx { kind: *b"sinf", start: at, body: at + 8, end: at + size, data });
            }
        }
        at += 1;
    }
    None
}

fn track_entries(data: &[u8], trak: &Bx<'_>) -> Result<(u32, Vec<Option<TrackEnc>>)> {
    let id = track_of(data, trak);
    let Some(minf) = Bx::child(data, trak, "mdia").and_then(|mdia| Bx::child(data, &mdia, "minf")) else {
        return Ok((id, Vec::new()));
    };
    let Some(stbl) = Bx::child(data, &minf, "stbl") else { return Ok((id, Vec::new())) };
    let Some(stsd) = Bx::child(data, &stbl, "stsd") else { return Ok((id, Vec::new())) };
    let mut out = Vec::new();
    for entry in boxes(data, stsd.body + 8, stsd.end)? {
        let Some(sinf) = sinf_in(data, entry.start, entry.end) else {
            out.push(None);
            continue;
        };
        let schm = Bx::child(data, &sinf, "schm").ok_or_else(|| err_data("MP4 sinf has no scheme"))?;
        let scheme: [u8; 4] = schm.body().get(4..8).ok_or_else(|| err_data("MP4 scheme is short"))?.try_into().unwrap();
        let schi = Bx::child(data, &sinf, "schi").ok_or_else(|| err_data("MP4 sinf has no scheme information"))?;
        let tenc = Bx::child(data, &schi, "tenc").ok_or_else(|| err_data("MP4 scheme information has no encryption"))?;
        let body = tenc.body();
        if body.len() < 24 {
            return Err(err_data("MP4 tenc is too short"));
        }
        let version = body[0];
        let pattern_byte = body[5];
        let protected = body[6] != 0;
        let iv_size = body[7] as usize;
        if !matches!(iv_size, 0 | 8 | 16) {
            return Err(err_data("MP4 tenc per-sample IV size is neither 0, 8 nor 16"));
        }
        let kid: Kid = body[8..24].try_into().unwrap();
        let pattern = if version > 0 {
            ((pattern_byte >> 4) as usize, (pattern_byte & 0x0f) as usize)
        } else {
            (0, 0)
        };
        let constant_iv = if iv_size == 0 && protected {
            let size = body.get(24).copied().unwrap_or(0) as usize;
            if size != 8 && size != 16 {
                return Err(err_data("MP4 tenc constant IV size is neither 8 nor 16"));
            }
            let iv = body.get(25..25 + size).ok_or_else(|| err_data("MP4 tenc constant IV runs past its box"))?;
            let mut block = [0u8; 16];
            block[..size].copy_from_slice(iv);
            Some(block)
        } else {
            None
        };
        if protected {
            out.push(Some(TrackEnc { kid, scheme, iv_size, constant_iv, pattern }));
        } else {
            out.push(None);
        }
    }
    Ok((id, out))
}

/// One sample's IV and protected stretches: clear bytes, then protected bytes, for each stretch.
#[derive(Clone)]
struct SencEntry {
    iv: Vec<u8>,
    stretches: Vec<(usize, usize)>,
}

fn parse_senc(body: &[u8], iv_size: usize) -> Result<Vec<SencEntry>> {
    // A full box header, then how many samples, then each sample's entry.
    let flags = be24(body.get(1..4).ok_or_else(|| err_data("MP4 senc is short"))?).ok_or_else(|| err_data("MP4 senc is short"))?;
    let count = be32_at(body, 4).ok_or_else(|| err_data("MP4 senc has no sample count"))? as usize;
    let mut at = 8;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let iv = body.get(at..at + iv_size).ok_or_else(|| err_data("MP4 senc runs past the sample data"))?.to_vec();
        at += iv_size;
        let mut stretches = Vec::new();
        if flags & 0x0002 != 0 {
            let stretches_count = be16(body.get(at..at + 2).ok_or_else(|| err_data("MP4 senc runs past the sample data"))?)
                .ok_or_else(|| err_data("MP4 senc runs past the sample data"))? as usize;
            at += 2;
            for _ in 0..stretches_count {
                let clear = be16(body.get(at..at + 2).ok_or_else(|| err_data("MP4 senc runs past the sample data"))?)
                    .ok_or_else(|| err_data("MP4 senc runs past the sample data"))? as usize;
                let kept = be32_at(body, at + 2).ok_or_else(|| err_data("MP4 senc runs past the sample data"))? as usize;
                stretches.push((clear, kept));
                at += 6;
            }
        }
        entries.push(SencEntry { iv, stretches });
    }
    Ok(entries)
}

fn iv_block(entry: &SencEntry, track: &TrackEnc) -> Result<[u8; 16]> {
    let iv = if entry.iv.is_empty() {
        track.constant_iv.ok_or_else(|| err_data("MP4 sample has no IV and its track holds no constant one"))?
    } else if entry.iv.len() == 16 {
        entry.iv.as_slice().try_into().unwrap()
    } else if entry.iv.len() == 8 {
        // An 8-byte IV is the high half of the counter block.
        let mut block = [0u8; 16];
        block[..8].copy_from_slice(&entry.iv);
        block
    } else {
        return Err(err_data("MP4 IV is neither 8 nor 16 bytes"));
    };
    Ok(iv)
}

/// Opens one sample in place. The counter runs over the protected stretches only: clear bytes neither
/// take keystream nor advance it, and each sample starts from its own IV.
fn aes_block(key: &Key, block: &[u8; 16], encrypt: bool) -> [u8; 16] {
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use aes::cipher::generic_array::GenericArray;
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let mut out = GenericArray::clone_from_slice(block);
    if encrypt {
        cipher.encrypt_block(&mut out);
    } else {
        cipher.decrypt_block(&mut out);
    }
    out.into()
}

/// Opens one protected stretch the CBCS way: blocks in the pattern are CBC-decrypted against a chain
/// that starts at the sample's IV and continues across the sample's stretches, blocks the pattern
/// skips stay clear without touching the chain, and a last partial block is opened in counter mode
/// with the last cipher block as its counter.
fn open_cbcs_region(region: &mut [u8], key: &Key, chain: &mut [u8; 16], pattern: (usize, usize)) {
    let (crypt_blocks, skip_blocks) = pattern;
    let mut at = 0;
    while at < region.len() {
        let crypt_bytes = if crypt_blocks == 0 { region.len() - at } else { crypt_blocks * 16 };
        let end = (at + crypt_bytes).min(region.len());
        // Only complete 16-byte blocks are CBC-decrypted; a partial tail stays as it came.
        let full_end = at + (end - at) / 16 * 16;
        let mut q = at;
        while q < full_end {
            let cipher_block: [u8; 16] = region[q..q + 16].try_into().unwrap();
            let plain = aes_block(key, &cipher_block, false);
            for i in 0..16 {
                region[q + i] = plain[i] ^ chain[i];
            }
            *chain = cipher_block;
            q += 16;
        }
        at = end;
        if at >= region.len() || skip_blocks == 0 {
            break;
        }
        at = (at + skip_blocks * 16).min(region.len());
    }
}

fn open_sample_cbcs(sample: &mut [u8], key: &Key, entry: &SencEntry, track: &TrackEnc) -> Result<()> {
    let mut chain = iv_block(entry, track)?;
    let stretches: &[(usize, usize)] = if entry.stretches.is_empty() { &[(0, sample.len())] } else { &entry.stretches };
    let mut at = 0;
    for &(clear, kept) in stretches {
        at += clear;
        let end = at.checked_add(kept).filter(|end| *end <= sample.len())
            .ok_or_else(|| err_data("MP4 senc protects more than the sample holds"))?;
        open_cbcs_region(&mut sample[at..end], key, &mut chain, track.pattern);
        at = end;
    }
    Ok(())
}

fn open_sample(sample: &mut [u8], key: &Key, entry: &SencEntry, track: &TrackEnc) -> Result<()> {
    if &track.scheme == b"cbcs" {
        return open_sample_cbcs(sample, key, entry, track);
    }
    let mut cipher = Ctr128BE::<Aes128>::new_from_slices(key, &iv_block(entry, track)?)
        .map_err(|_| err_data("the key of this song does not open it"))?;
    let stretches: &[(usize, usize)] = if entry.stretches.is_empty() { &[(0, sample.len())] } else { &entry.stretches };
    let mut at = 0;
    for &(clear, kept) in stretches {
        at += clear;
        let end = at.checked_add(kept).filter(|end| *end <= sample.len())
            .ok_or_else(|| err_data("MP4 senc protects more than the sample holds"))?;
        cipher.apply_keystream(&mut sample[at..end]);
        at = end;
    }
    Ok(())
}

/// Where each sample of a track sits in a file that is not fragmented, as (start, length) pairs.
fn sample_places(data: &[u8], stbl: &Bx<'_>) -> Result<Vec<(usize, usize)>> {
    let stsz = Bx::child(data, stbl, "stsz").ok_or_else(|| err_data("MP4 track has no sample sizes"))?;
    let body = stsz.body();
    let fixed = be32_at(body, 4).ok_or_else(|| err_data("MP4 stsz is short"))?;
    let count = be32_at(body, 8).ok_or_else(|| err_data("MP4 stsz is short"))? as usize;
    let sizes: Vec<usize> = if fixed != 0 {
        vec![fixed as usize; count]
    } else {
        (0..count).map(|i| be32_at(body, 12 + 4 * i).map(|size| size as usize).ok_or_else(|| err_data("MP4 stsz runs past the sample table"))).collect::<Result<Vec<_>>>()?
    };
    let chunks: Vec<u64> = if let Some(stco) = Bx::child(data, stbl, "stco") {
        let count = be32_at(stco.body(), 4).ok_or_else(|| err_data("MP4 stco is short"))? as usize;
        (0..count).map(|i| be32_at(stco.body(), 8 + 4 * i).map(u64::from).ok_or_else(|| err_data("MP4 stco runs past the chunk table"))).collect::<Result<Vec<_>>>()?
    } else if let Some(co64) = Bx::child(data, stbl, "co64") {
        let count = be32_at(co64.body(), 4).ok_or_else(|| err_data("MP4 co64 is short"))? as usize;
        (0..count).map(|i| be64_at(co64.body(), 8 + 8 * i).ok_or_else(|| err_data("MP4 co64 runs past the chunk table"))).collect::<Result<Vec<_>>>()?
    } else {
        return Err(err_data("MP4 track has no chunk offsets"));
    };
    let stsc = Bx::child(data, stbl, "stsc").ok_or_else(|| err_data("MP4 track has no sample-to-chunk table"))?;
    let scount = be32_at(stsc.body(), 4).ok_or_else(|| err_data("MP4 stsc is short"))? as usize;
    let rows: Vec<(usize, usize)> = (0..scount).map(|i| {
        let base = 8 + 12 * i;
        let first = be32_at(stsc.body(), base).ok_or_else(|| err_data("MP4 stsc runs past its table"))? as usize;
        let per = be32_at(stsc.body(), base + 4).ok_or_else(|| err_data("MP4 stsc runs past its table"))? as usize;
        Ok((first, per))
    }).collect::<Result<Vec<_>>>()?;

    let mut places = Vec::with_capacity(count);
    let mut sample = 0;
    for (chunk_index, chunk_start) in chunks.iter().enumerate() {
        let per = rows.iter().rev().find(|(first, _)| *first <= chunk_index + 1).map(|(_, per)| *per).unwrap_or(0);
        let mut at = *chunk_start as usize;
        for _ in 0..per {
            if sample >= count {
                break;
            }
            places.push((at, sizes[sample]));
            at += sizes[sample];
            sample += 1;
        }
        if sample >= count {
            break;
        }
    }
    if places.len() != count {
        return Err(err_data("MP4 chunk tables do not cover every sample"));
    }
    Ok(places)
}

fn key_for(track: &TrackEnc, keys: &dyn Fn(&Kid) -> Option<Key>) -> Result<Key> {
    if &track.scheme != b"cenc" && &track.scheme != b"cbcs" {
        let scheme = String::from_utf8_lossy(&track.scheme);
        return Err(err_data(format!("MP4 scheme {scheme} is not opened here (only cenc and cbcs are)")));
    }
    keys(&track.kid).ok_or_else(|| err_data("no key was given for this song"))
}

#[derive(Clone)]
#[cfg(any(target_os = "linux", test))]
pub struct CdmSampleInfo {
    pub data: Vec<u8>,
    pub key_id: [u8; 16],
    pub iv: Vec<u8>,
    pub subs: Vec<(u32, u32)>,
    pub cbcs: bool,
    pub pattern: (usize, usize),
    /// 1-based sample description index of the fragment (`tfhd`).
    pub desc_index: usize,
}

struct SampleLoc {
    start: usize,
    len: usize,
    entry: SencEntry,
    track: TrackEnc,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    desc_index: usize,
}

fn sample_locs(data: &[u8]) -> Result<(Vec<SampleLoc>, bool)> {
    let top = boxes(data, 0, data.len())?;
    let moov = top.iter().find(|bx| bx.is("moov")).ok_or_else(|| err_data("MP4 has no moov box"))?;
    let mut tracks: Vec<(u32, Vec<Option<TrackEnc>>)> = Vec::new();
    let mut traks = Vec::new();
    for trak in Bx::children(data, moov, "trak") {
        let (id, entries) = track_entries(data, &trak)?;
        traks.push((id, trak));
        tracks.push((id, entries));
    }
    if tracks.iter().all(|(_, entries)| entries.iter().all(Option::is_none)) {
        return Ok((Vec::new(), false));
    }
    let mut locs = Vec::new();

    for (track_id, entries_vec) in &tracks {
        let Some(first_enc) = entries_vec.iter().flatten().next() else { continue };
        let Some((_, trak)) = traks.iter().find(|(id, _)| id == track_id) else { continue };
        let mdia = Bx::child(data, trak, "mdia").ok_or_else(|| err_data("MP4 track has no media"))?;
        let minf = Bx::child(data, &mdia, "minf").ok_or_else(|| err_data("MP4 track has no media information"))?;
        let stbl = Bx::child(data, &minf, "stbl").ok_or_else(|| err_data("MP4 track has no sample table"))?;
        if let Some(senc) = Bx::child(data, &stbl, "senc") {
            let entries = parse_senc(senc.body(), first_enc.iv_size)?;
            let places = sample_places(data, &stbl)?;
            if entries.len() != places.len() && !entries.is_empty() {
                return Err(err_data("MP4 senc does not hold one entry per sample"));
            }
            for (place, entry) in places.into_iter().zip(entries) {
                locs.push(SampleLoc { start: place.0, len: place.1, entry, track: first_enc.clone(), desc_index: 1 });
            }
        }
    }

    let mut cursor: Option<usize> = None;
    for moof in top.iter().filter(|bx| bx.is("moof")) {
        for traf in Bx::children(data, moof, "traf") {
            let Some(tfhd) = Bx::child(data, &traf, "tfhd") else { continue };
            let body = tfhd.body();
            let flags = be24(body.get(1..4).ok_or_else(|| err_data("MP4 tfhd is short"))?).ok_or_else(|| err_data("MP4 tfhd is short"))?;
            let track_id = be32_at(body, 4).ok_or_else(|| err_data("MP4 tfhd has no track"))?;
            let mut tf_at = 8usize;
            let base_offset = if flags & 0x000001 != 0 {
                let value = be64_at(body, tf_at);
                tf_at += 8;
                value
            } else {
                None
            };
            let desc_index = if flags & 0x000002 != 0 {
                be32_at(body, tf_at).unwrap_or(1) as usize
            } else {
                1
            };
            let Some((_, entries_vec)) = tracks.iter().find(|(id, _)| *id == track_id) else { continue };
            let enc_opt = desc_index.checked_sub(1).and_then(|i| entries_vec.get(i)).and_then(|e| e.as_ref());
            let default_is_moof = flags & 0x020000 != 0;
            let mut entries = match (&enc_opt, Bx::child(data, &traf, "senc")) {
                (Some(enc), Some(senc)) => parse_senc(senc.body(), enc.iv_size)?.into_iter(),
                (None, _) => Vec::new().into_iter(),
                (Some(_), None) => return Err(err_data("MP4 fragment is protected but holds no senc")),
            };
            for trun in Bx::children(data, &traf, "trun") {
                let body = trun.body();
                let tflags = be24(body.get(1..4).ok_or_else(|| err_data("MP4 trun is short"))?).ok_or_else(|| err_data("MP4 trun is short"))?;
                let count = be32_at(body, 4).ok_or_else(|| err_data("MP4 trun is short"))? as usize;
                let mut at = 8;
                let data_offset = if tflags & 0x000001 != 0 {
                    let offset = be32_at(body, at).map(|raw| raw as i32);
                    at += 4;
                    offset
                } else {
                    None
                };
                if tflags & 0x000004 != 0 {
                    at += 4;
                }
                let stride = usize::from(tflags & 0x000100 != 0) + usize::from(tflags & 0x000200 != 0)
                    + usize::from(tflags & 0x000400 != 0) + usize::from(tflags & 0x000800 != 0);
                let mut sizes = Vec::with_capacity(count);
                for _ in 0..count {
                    let field = at + 4 * usize::from(tflags & 0x000100 != 0);
                    let size = if tflags & 0x000200 != 0 {
                        be32_at(body, field).ok_or_else(|| err_data("MP4 trun runs past its samples"))? as usize
                    } else {
                        return Err(err_data("MP4 trun holds no sample sizes"));
                    };
                    sizes.push(size);
                    at += 4 * stride.max(1);
                }
                let start = if let Some(offset) = data_offset {
                    (moof.start as i64 + i64::from(offset)) as usize
                } else if let Some(base) = base_offset {
                    base as usize
                } else if default_is_moof {
                    cursor.unwrap_or(moof.end + 8)
                } else if let Some(next) = cursor {
                    next
                } else {
                    return Err(err_data("MP4 fragment does not say where its samples are"));
                };
                let mut sample_at = start;
                if let Some(enc) = &enc_opt {
                    for size in sizes {
                        let entry = entries.next().ok_or_else(|| err_data("MP4 senc holds fewer entries than the fragment has samples"))?;
                        locs.push(SampleLoc { start: sample_at, len: size, entry, track: (*enc).clone(), desc_index });
                        sample_at += size;
                    }
                } else {
                    for size in sizes {
                        sample_at += size;
                    }
                }
                cursor = Some(sample_at);
            }
        }
    }
    Ok((locs, true))
}

pub fn decrypt_mp4(data: &[u8], keys: &dyn Fn(&Kid) -> Option<Key>) -> Result<Vec<u8>> {
    let (locs, any_protected) = sample_locs(data)?;
    if !any_protected {
        return Ok(data.to_vec());
    }
    let mut out = data.to_vec();
    for loc in locs {
        let sample = out.get_mut(loc.start..loc.start + loc.len).ok_or_else(|| err_data("MP4 sample runs past the file"))?;
        open_sample(sample, &key_for(&loc.track, keys)?, &loc.entry, &loc.track)?;
    }
    Ok(out)
}

/// Sample byte ranges and their decryption inputs for a protected MP4, or `None` if unprotected.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn cdm_sample_plan(data: &[u8]) -> Result<Option<(Vec<(usize, usize)>, Vec<CdmSampleInfo>)>> {
    let (locs, any_protected) = sample_locs(data)?;
    if !any_protected {
        return Ok(None);
    }
    let mut ranges = Vec::with_capacity(locs.len());
    let mut items = Vec::with_capacity(locs.len());
    for loc in &locs {
        if &loc.track.scheme != b"cenc" && &loc.track.scheme != b"cbcs" {
            return Err(err_data("native Widevine CDM downloads only open cenc and cbcs audio"));
        }
        let iv: Vec<u8> = if !loc.entry.iv.is_empty() {
            loc.entry.iv.clone()
        } else if let Some(constant) = loc.track.constant_iv {
            constant.to_vec()
        } else {
            return Err(err_data("MP4 sample has no IV for Widevine CDM"));
        };
        let subs: Vec<(u32, u32)> = loc.entry.stretches.iter().map(|&(clear, kept)| (clear as u32, kept as u32)).collect();
        ranges.push((loc.start, loc.len));
        items.push(CdmSampleInfo {
            data: data[loc.start..loc.start + loc.len].to_vec(),
            key_id: loc.track.kid,
            iv,
            subs,
            cbcs: &loc.track.scheme == b"cbcs",
            pattern: loc.track.pattern,
            desc_index: loc.desc_index,
        });
    }
    Ok(Some((ranges, items)))
}

/// Decrypts all protected samples in one batch call to a Widevine CDM and returns a clean MP4.
#[cfg(any(target_os = "linux", test))]
pub fn decrypt_mp4_cdm_batch<F>(data: &[u8], run_batch: F) -> Result<Vec<u8>>
where
    F: FnOnce(Vec<CdmSampleInfo>) -> Result<Vec<Vec<u8>>>,
{
    let Some((ranges, items)) = cdm_sample_plan(data)? else { return Ok(data.to_vec()) };
    let count = items.len();
    let plain = run_batch(items)?;
    if plain.len() != count {
        return Err(err_data("Widevine batch returned a different number of samples"));
    }
    let mut out = data.to_vec();
    for ((start, len), bytes) in ranges.into_iter().zip(plain) {
        if bytes.len() != len {
            return Err(err_data("Widevine returned a sample of a different length"));
        }
        out[start..start + len].copy_from_slice(&bytes);
    }
    clean_mp4(&out)
}

#[cfg(any(target_os = "linux", test))]
pub fn decrypt_cbcs_keyed(sample: &[u8], key: &[u8; 16], iv: &[u8]) -> Result<Vec<u8>> {
    let mut buf = sample.to_vec();
    let entry = SencEntry { iv: iv.to_vec(), stretches: Vec::new() };
    let track = TrackEnc {
        kid: [0; 16],
        scheme: *b"cbcs",
        iv_size: iv.len(),
        constant_iv: None,
        pattern: (0, 0),
    };
    open_sample(&mut buf, key, &entry, &track)?;
    Ok(buf)
}

fn fill_free(out: &mut [u8], start: usize, end: usize) {
    let len = end - start;
    out[start..end].fill(0);
    out[start..start + 4].copy_from_slice(&(len as u32).to_be_bytes());
    out[start + 4..start + 8].copy_from_slice(b"free");
}

fn clean_walk(data: &[u8], out: &mut [u8], start: usize, end: usize) -> Result<()> {
    for bx in boxes(data, start, end)? {
        match &bx.kind {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"moof" | b"traf" => {
                clean_walk(data, out, bx.body, bx.end)?;
            }
            b"stsd" => {
                let entries = boxes(data, bx.body + 8, bx.end)?;
                for entry in &entries {
                    if let Some(sinf) = sinf_in(data, entry.start, entry.end) {
                        let format = Bx::child(data, &sinf, "frma")
                            .and_then(|frma| data.get(frma.body..frma.body + 4))
                            .map(|bytes| bytes.to_vec())
                            .unwrap_or_else(|| b"mp4a".to_vec());
                        out[entry.start + 4..entry.start + 8].copy_from_slice(&format);
                        fill_free(out, sinf.start, sinf.end);
                    }
                }
                // Some decoders (Symphonia's isomp4 included) refuse a `stsd` with more than one
                // sample entry. Fold the rest into `free` inside the first entry: `stsd` keeps its
                // exact byte size, and `entry_count` becomes 1.
                if entries.len() > 1 {
                    let first = entries.first().unwrap();
                    let last_end = entries.last().unwrap().end;
                    let span = last_end - first.start;
                    out[first.start..first.start + 4].copy_from_slice(&(span as u32).to_be_bytes());
                    if last_end > first.end {
                        fill_free(out, first.end, last_end);
                    }
                    out[bx.body + 4..bx.body + 8].copy_from_slice(&1u32.to_be_bytes());
                }
            }
            b"tfhd" => {
                // Collapsing `stsd` to one entry also retargets any default sample description index > 1.
                let body = data.get(bx.body..bx.end).unwrap_or(&[]);
                if body.len() >= 8 {
                    let flags = be24(&body[1..4]).unwrap_or(0);
                    if flags & 0x000002 != 0 {
                        let mut field = 8usize;
                        if flags & 0x000001 != 0 {
                            field += 8;
                        }
                        let abs = bx.body + field;
                        if abs + 4 <= out.len() && be32_at(out, abs).unwrap_or(0) > 1 {
                            out[abs..abs + 4].copy_from_slice(&1u32.to_be_bytes());
                        }
                    }
                }
            }
            b"senc" | b"saiz" | b"saio" | b"pssh" | b"tenc" => fill_free(out, bx.start, bx.end),
            _ => {}
        }
    }
    Ok(())
}

/// Turns an opened protected MP4 into an unprotected one of the exact same byte length, so every
/// sample and chunk offset stays where it was: protected boxes become `free` boxes and `enca` sample
/// entries take their `frma` codec name and lose their `sinf`.
pub fn clean_mp4(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = data.to_vec();
    let len = out.len();
    clean_walk(data, &mut out, 0, len)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KID: [u8; 16] = [1; 16];
    const KEY: [u8; 16] = [7; 16];
    const IV: [u8; 16] = [9; 16];

    fn bx(kind: &str, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(body.len() + 8);
        out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
        out.extend_from_slice(kind.as_bytes());
        out.extend_from_slice(body);
        out
    }

    fn full(kind: &str, version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut payload = vec![version, (flags >> 16) as u8, (flags >> 8) as u8, flags as u8];
        payload.extend_from_slice(body);
        bx(kind, &payload)
    }

    fn tenc(iv_size: u8, constant: Option<[u8; 16]>) -> Vec<u8> {
        let mut body = vec![0u8, 0u8]; // reserved byte and pattern byte
        body.push(1); // isProtected
        body.push(iv_size);
        body.extend_from_slice(&KID);
        if let Some(iv) = constant {
            body.push(16u8); // constant IV byte size, as ISO/IEC 23001-7 specifies
            body.extend_from_slice(&iv);
        }
        full("tenc", 0, 0, &body)
    }

    fn sinf(iv_size: u8, constant: Option<[u8; 16]>) -> Vec<u8> {
        let mut schm_body = b"cenc".to_vec();
        schm_body.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        let schm = full("schm", 0, 0, &schm_body);
        let schi = bx("schi", &tenc(iv_size, constant));
        let mut body = schm;
        body.extend(schi);
        bx("sinf", &body)
    }

    fn sample_entry(sinf: Vec<u8>) -> Vec<u8> {
        let mut body = vec![0u8; 28];
        body.extend(sinf);
        bx("mp4a", &body)
    }

    fn tkhd(id: u32) -> Vec<u8> {
        let mut body = vec![0u8; 8];
        body.extend_from_slice(&id.to_be_bytes());
        full("tkhd", 0, 0, &body)
    }

    fn seal(sample: &[u8], stretches: &[(usize, usize)], iv: &[u8; 16]) -> Vec<u8> {
        let mut sealed = sample.to_vec();
        let mut cipher = Ctr128BE::<Aes128>::new_from_slices(&KEY, iv).unwrap();
        let mut at = 0;
        for &(clear, kept) in stretches {
            at += clear;
            cipher.apply_keystream(&mut sealed[at..at + kept]);
            at += kept;
        }
        sealed
    }

    fn senc_box(iv: Option<&[u8; 16]>, stretches: &[(usize, usize)]) -> Vec<u8> {
        // One sample: its count, its IV where the track carries none, then its stretches.
        let mut body = 1u32.to_be_bytes().to_vec();
        if let Some(iv) = iv {
            body.extend_from_slice(iv);
        }
        body.extend_from_slice(&(stretches.len() as u16).to_be_bytes());
        for &(clear, kept) in stretches {
            body.extend_from_slice(&(clear as u16).to_be_bytes());
            body.extend_from_slice(&(kept as u32).to_be_bytes());
        }
        full("senc", 0, 0x0002, &body)
    }

    #[test]
    fn a_plain_sample_table_opens_only_the_protected_stretches() {
        // One sample, a constant IV, and two protected stretches with clear bytes around them.
        let plain: Vec<u8> = (0..53u8).collect();
        let stretches = [(5usize, 32usize), (3, 13)];
        let sealed = seal(&plain, &stretches, &IV);

        let build = |chunk: u32| {
            let mut stsd_body = 1u32.to_be_bytes().to_vec();
            stsd_body.extend(sample_entry(sinf(0, Some(IV))));
            let stsd = full("stsd", 0, 0, &stsd_body);
            let mut stsz_body = 0u32.to_be_bytes().to_vec();
            stsz_body.extend_from_slice(&1u32.to_be_bytes());
            stsz_body.extend_from_slice(&(plain.len() as u32).to_be_bytes());
            let stsz = full("stsz", 0, 0, &stsz_body);
            let mut stsc_body = 1u32.to_be_bytes().to_vec();
            stsc_body.extend_from_slice(&1u32.to_be_bytes());
            stsc_body.extend_from_slice(&1u32.to_be_bytes());
            stsc_body.extend_from_slice(&1u32.to_be_bytes());
            let stsc = full("stsc", 0, 0, &stsc_body);
            let mut stco_body = 1u32.to_be_bytes().to_vec();
            stco_body.extend_from_slice(&chunk.to_be_bytes());
            let stco = full("stco", 0, 0, &stco_body);
            let mut stbl_body = stsd;
            stbl_body.extend(stsz);
            stbl_body.extend(stsc);
            stbl_body.extend(stco);
            stbl_body.extend(senc_box(None, &stretches));
            let minf = bx("minf", &bx("stbl", &stbl_body));
            let mut trak_body = tkhd(1);
            trak_body.extend(bx("mdia", &minf));
            bx("trak", &trak_body)
        };
        // The chunk offset is where the sample lands: after ftyp, moov and the mdat header. The moov
        // does not change size when the offset is written in, so it is built twice.
        let ftyp = bx("ftyp", b"isom\0\0\0\0isom");
        let moov0 = bx("moov", &build(0));
        let chunk = (ftyp.len() + moov0.len() + 8) as u32;
        let moov = bx("moov", &build(chunk));
        assert_eq!(moov.len(), moov0.len());
        let mut file = ftyp;
        file.extend(moov);
        file.extend(bx("mdat", &sealed));

        let opened = decrypt_mp4(&file, &|kid| (kid == &KID).then_some(KEY)).unwrap();
        assert_eq!(&opened[file.len() - sealed.len()..], plain.as_slice());
        assert!(decrypt_mp4(&file, &|_| None).is_err());
    }

    #[test]
    fn a_fragmented_file_opens_through_its_fragments() {
        // One fragment, one sample, an IV carried by the senc itself.
        let plain: Vec<u8> = (0..24u8).collect();
        let sample_iv = [3u8; 16];
        let sealed = seal(&plain, &[(4, 20)], &sample_iv);

        let build = |data_offset: i32| {
            let tfhd = full("tfhd", 0, 0x020000, &1u32.to_be_bytes());
            let mut trun_body = 1u32.to_be_bytes().to_vec();
            trun_body.extend_from_slice(&data_offset.to_be_bytes());
            trun_body.extend_from_slice(&(plain.len() as u32).to_be_bytes());
            let trun = full("trun", 0, 0x000201, &trun_body);
            let mut traf_body = tfhd;
            traf_body.extend(trun);
            traf_body.extend(senc_box(Some(&sample_iv), &[(4, 20)]));
            let traf = bx("traf", &traf_body);
            let mfhd = full("mfhd", 0, 0, &1u32.to_be_bytes());
            let mut moof_body = mfhd;
            moof_body.extend(traf);
            bx("moof", &moof_body)
        };
        let mut stsd_body = 1u32.to_be_bytes().to_vec();
        stsd_body.extend(sample_entry(sinf(16, None)));
        let stbl = bx("stbl", &full("stsd", 0, 0, &stsd_body));
        let mut trak_body = tkhd(1);
        trak_body.extend(bx("mdia", &bx("minf", &stbl)));
        let moov = bx("moov", &bx("trak", &trak_body));
        let moof0 = build(0);
        let moof = build((moof0.len() + 8) as i32);
        assert_eq!(moof.len(), moof0.len());

        let mut file = bx("ftyp", b"isom\0\0\0\0isom");
        file.extend(moov);
        file.extend(moof);
        file.extend(bx("mdat", &sealed));

        let opened = decrypt_mp4(&file, &|kid| (kid == &KID).then_some(KEY)).unwrap();
        assert_eq!(&opened[file.len() - sealed.len()..], plain.as_slice());
    }

    #[test]
    fn the_widevine_pssh_box_is_found_and_others_are_not() {
        let mut body = vec![0u8; 4];
        body.extend_from_slice(&WIDEVINE_SYSTEM);
        body.extend_from_slice(&0u32.to_be_bytes());
        body.extend_from_slice(b"the rest");
        let pssh = bx("pssh", &body);
        let mut other_body = vec![0u8; 4];
        other_body.extend_from_slice(&[0u8; 16]);
        other_body.extend_from_slice(&0u32.to_be_bytes());
        let other = bx("pssh", &other_body);
        let file = bx("moov", &[other, pssh.clone()].concat());
        assert_eq!(widevine_pssh(&file), Some(pssh));
        let plain = bx("moov", b"nothing here");
        assert_eq!(widevine_pssh(&plain), None);
    }

    fn sinf_full(scheme: &str, tenc: Vec<u8>) -> Vec<u8> {
        let mut schm_body = scheme.as_bytes().to_vec();
        schm_body.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        let schm = full("schm", 0, 0, &schm_body);
        let schi = bx("schi", &tenc);
        let mut body = schm;
        body.extend(schi);
        bx("sinf", &body)
    }

    fn seal_cbcs(sample: &[u8], stretches: &[(usize, usize)], iv: &[u8; 16], pattern: (usize, usize)) -> Vec<u8> {
        let mut sealed = sample.to_vec();
        let mut chain = *iv;
        let mut at = 0;
        for &(clear, kept) in stretches {
            at += clear;
            let mut pos = at;
            let region_end = at + kept;
            while pos < region_end {
                let crypt_bytes = if pattern.0 == 0 { region_end - pos } else { pattern.0 * 16 };
                let end = (pos + crypt_bytes).min(region_end);
                let full_end = pos + (end - pos) / 16 * 16;
                let mut q = pos;
                while q < full_end {
                    let mut block: [u8; 16] = sealed[q..q + 16].try_into().unwrap();
                    for i in 0..16 { block[i] ^= chain[i]; }
                    chain = aes_block(&KEY, &block, true);
                    sealed[q..q + 16].copy_from_slice(&chain);
                    q += 16;
                }
                pos = end;
                if pos >= region_end || pattern.1 == 0 {
                    break;
                }
                pos = (pos + pattern.1 * 16).min(region_end);
            }
            at += kept;
        }
        sealed
    }

    #[test]
    fn a_fragmented_cbcs_file_opens_through_its_pattern() {
        let plain: Vec<u8> = (0..54u8).collect();
        let sample_iv = [3u8; 16];
        let pattern = (1usize, 1usize);
        let sealed = seal_cbcs(&plain, &[(4, 50)], &sample_iv, pattern);

        let build = |data_offset: i32| {
            let tfhd = full("tfhd", 0, 0x020000, &1u32.to_be_bytes());
            let mut trun_body = 1u32.to_be_bytes().to_vec();
            trun_body.extend_from_slice(&data_offset.to_be_bytes());
            trun_body.extend_from_slice(&(plain.len() as u32).to_be_bytes());
            let trun = full("trun", 0, 0x000201, &trun_body);
            let mut traf_body = tfhd;
            traf_body.extend(trun);
            traf_body.extend(senc_box(Some(&sample_iv), &[(4, 50)]));
            let traf = bx("traf", &traf_body);
            let mfhd = full("mfhd", 0, 0, &1u32.to_be_bytes());
            let mut moof_body = mfhd;
            moof_body.extend(traf);
            bx("moof", &moof_body)
        };
        let mut tenc_body = vec![0u8, ((pattern.0 as u8) << 4) | (pattern.1 as u8), 1u8, 16u8];
        tenc_body.extend_from_slice(&KID);
        let cbcs_tenc = full("tenc", 1, 0, &tenc_body);
        let mut stsd_body = 1u32.to_be_bytes().to_vec();
        stsd_body.extend(sample_entry(sinf_full("cbcs", cbcs_tenc)));
        let stbl = bx("stbl", &full("stsd", 0, 0, &stsd_body));
        let mut trak_body = tkhd(1);
        trak_body.extend(bx("mdia", &bx("minf", &stbl)));
        let moov = bx("moov", &bx("trak", &trak_body));
        let moof0 = build(0);
        let moof = build((moof0.len() + 8) as i32);
        assert_eq!(moof.len(), moof0.len());

        let mut file = bx("ftyp", b"isom\0\0\0\0isom");
        file.extend(moov);
        file.extend(moof);
        file.extend(bx("mdat", &sealed));

        let opened = decrypt_mp4(&file, &|kid| (kid == &KID).then_some(KEY)).unwrap();
        assert_eq!(&opened[file.len() - sealed.len()..], plain.as_slice());
    }

    #[test]
    fn an_unprotected_file_comes_back_as_it_came() {
        let file = bx("moov", &bx("trak", &tkhd(1)));
        // A trak with no mdia is not a file this module judges; protection is absent, so it passes.
        assert_eq!(decrypt_mp4(&file, &|_| None).unwrap(), file);
    }

    #[test]
    fn cdm_decryption_and_clean_mp4_keep_every_offset_and_drop_protection_boxes() {
        let plain: Vec<u8> = (0..40u8).collect();
        let sample_iv = [5u8; 16];
        let stretches = [(4usize, 20usize), (2, 14)];
        let sealed = seal(&plain, &stretches, &sample_iv);

        let mut stsd_b = 1u32.to_be_bytes().to_vec();
        let mut sinf_body = Vec::new();
        let mut schm_b = b"cenc".to_vec();
        schm_b.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        sinf_body.extend(full("schm", 0, 0, &schm_b));
        sinf_body.extend(bx("schi", &tenc(16, None)));
        sinf_body.extend(bx("frma", b"mp4a"));
        let mut entry_body = vec![0u8; 28];
        entry_body.extend(bx("sinf", &sinf_body));
        stsd_b.extend(bx("enca", &entry_body));
        let stsd = full("stsd", 0, 0, &stsd_b);
        let minf = bx("minf", &bx("stbl", &stsd));
        let mut trak_b = tkhd(1);
        trak_b.extend(bx("mdia", &minf));
        let moov = bx("moov", &bx("trak", &trak_b));
        let ftyp = bx("ftyp", b"isom\0\0\0\0isom");

        let make_fragment = |offset: i32| {
            let tfhd = full("tfhd", 0, 0x020000, &1u32.to_be_bytes());
            let mut trun_body = 1u32.to_be_bytes().to_vec();
            trun_body.extend_from_slice(&offset.to_be_bytes());
            trun_body.extend_from_slice(&(plain.len() as u32).to_be_bytes());
            let mut traf_body = tfhd;
            traf_body.extend(full("trun", 0, 0x000201, &trun_body));
            traf_body.extend(senc_box(Some(&sample_iv), &stretches));
            let mut moof_body = full("mfhd", 0, 0, &1u32.to_be_bytes());
            moof_body.extend(bx("traf", &traf_body));
            bx("moof", &moof_body)
        };
        let offset = (make_fragment(0).len() + 8) as i32;
        let moof = make_fragment(offset);
        let mut file = ftyp;
        file.extend(moov);
        file.extend(moof);
        file.extend(bx("mdat", &sealed));

        let cleaned = decrypt_mp4_cdm_batch(&file, |tasks| {
            tasks.into_iter().map(|t| {
                assert_eq!(t.key_id, KID);
                assert_eq!(t.subs, vec![(4, 20), (2, 14)]);
                assert_eq!(t.iv.len(), 16);
                let mut buf = t.data.clone();
                let mut cipher = Ctr128BE::<Aes128>::new_from_slices(&KEY, &t.iv).unwrap();
                let mut at = 0usize;
                for (clear, kept) in t.subs {
                    at += clear as usize;
                    cipher.apply_keystream(&mut buf[at..at + kept as usize]);
                    at += kept as usize;
                }
                Ok(buf)
            }).collect()
        }).unwrap();
        assert_eq!(cleaned.len(), file.len());
        assert_eq!(&cleaned[cleaned.len() - plain.len()..], plain.as_slice());
        let moov_top = boxes(&cleaned, 0, cleaned.len()).unwrap().into_iter().find(|b| b.is("moov")).unwrap();
        let trak = Bx::children(&cleaned, &moov_top, "trak").pop().unwrap();
        let mdia = Bx::child(&cleaned, &trak, "mdia").unwrap();
        let minf = Bx::child(&cleaned, &mdia, "minf").unwrap();
        let stbl = Bx::child(&cleaned, &minf, "stbl").unwrap();
        assert!(Bx::child(&cleaned, &stbl, "senc").is_none());
        let stsd_bx = Bx::child(&cleaned, &stbl, "stsd").unwrap();
        let entries = boxes(&cleaned, stsd_bx.body + 8, stsd_bx.end).unwrap();
        assert_eq!(&entries[0].kind, b"mp4a");
        assert!(sinf_in(&cleaned, entries[0].start, entries[0].end).is_none());
    }
}
