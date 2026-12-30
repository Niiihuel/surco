//! Apple Music fragmented MP4: init transform, fragment rebuild, and mvhd times.
//!
//! Batch path matching AppleMusicDecrypt `parse_init` / `parse_next_fragment` /
//! `rebuild_fragment_bytes` / `patch_mvhd_times`. Times are Mac epoch seconds
//! (1904-01-01).

use std::fmt;

const PIFF_SENC_UUID: [u8; 16] = [
    0xa2, 0x39, 0x4f, 0x52, 0x5a, 0x9b, 0x4f, 0x14, 0xa2, 0x44, 0x6c, 0x42, 0x7c, 0x64, 0x8d, 0xf4,
];

const TRANSFORM_CONTAINERS: [&[u8; 4]; 6] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"];
const FRAGMENT_CONTAINERS: [&[u8; 4]; 2] = [b"moof", b"traf"];
const VIDEO_ENTRY_TYPES: [&[u8; 4]; 5] = [b"encv", b"avc1", b"hvc1", b"hev1", b"vp09"];

/// Malformed ISO-BMFF input. Messages include offsets and box ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fmp4Error(pub String);

impl Fmp4Error {
    fn parse(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Fmp4Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fmp4Error {}

type Result<T> = std::result::Result<T, Fmp4Error>;

/// Init segment after encryption is stripped from `moov`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitInfo {
    pub output_init: Vec<u8>,
    pub creation_time: Option<u64>,
    pub modification_time: Option<u64>,
}

/// One media fragment: rebuilt `moof` plus the original `mdat` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FragmentInfo {
    pub rebuilt_moof: Vec<u8>,
    pub mdat_payload: Vec<u8>,
    pub samples: Vec<SampleSpec>,
}

/// One sample inside a fragment's `mdat` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleSpec {
    pub offset: usize,
    pub length: usize,
}

#[derive(Clone, Debug)]
struct BoxHeader {
    btype: [u8; 4],
    size: usize,
    header_size: usize,
    usertype: Option<[u8; 16]>,
    start: usize,
}

impl BoxHeader {
    fn payload_start(&self) -> usize {
        self.start + self.header_size
    }

    fn end(&self) -> usize {
        self.start + self.size
    }
}

struct Node {
    btype: [u8; 4],
    raw: Option<Vec<u8>>,
    children: Option<Vec<Node>>,
    prefix: Vec<u8>,
    usertype: Option<[u8; 16]>,
    dirty: bool,
}

struct SampleEntryParse {
    codec: &'static str,
    new_type: Option<[u8; 4]>,
    kept_children: Vec<Vec<u8>>,
    entry_header_size: usize,
    entry_header_len: usize,
}

struct Tfhd {
    track_id: u32,
    base_data_offset: Option<u64>,
    sample_description_index: Option<u32>,
    default_sample_duration: Option<u32>,
    default_sample_size: Option<u32>,
}

struct TrunSample {
    dur: Option<u32>,
    size: Option<u32>,
}

struct Trun {
    data_offset: Option<i32>,
    samples: Vec<TrunSample>,
}

struct Saiz {
    default_sample_info_size: u8,
    sample_info: Option<Vec<u8>>,
}

struct Traf {
    tfhd: Tfhd,
    tfdt: Option<u64>,
    truns: Vec<Trun>,
}

fn type_str(t: &[u8; 4]) -> String {
    String::from_utf8_lossy(t).into_owned()
}

fn need(data: &[u8], at: usize, n: usize) -> Result<&[u8]> {
    data.get(at..at + n).ok_or_else(|| Fmp4Error::parse(format!("truncated read of {n} bytes at offset {at}")))
}

fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    let mut buf = [0u8; 2];
    buf.copy_from_slice(need(data, at, 2)?);
    Ok(u16::from_be_bytes(buf))
}

fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(need(data, at, 4)?);
    Ok(u32::from_be_bytes(buf))
}

fn i32_at(data: &[u8], at: usize) -> Result<i32> {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(need(data, at, 4)?);
    Ok(i32::from_be_bytes(buf))
}

fn u64_at(data: &[u8], at: usize) -> Result<u64> {
    let mut buf = [0u8; 8];
    buf.copy_from_slice(need(data, at, 8)?);
    Ok(u64::from_be_bytes(buf))
}

fn as_usize(n: u64, what: &str) -> Result<usize> {
    usize::try_from(n).map_err(|_| Fmp4Error::parse(format!("{what} does not fit in memory")))
}

fn four(data: &[u8], at: usize) -> Result<[u8; 4]> {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(need(data, at, 4)?);
    Ok(buf)
}

fn box_header(data: &[u8], offset: usize, end: usize) -> Result<BoxHeader> {
    if offset + 8 > data.len() {
        return Err(Fmp4Error::parse(format!(
            "truncated box header at offset {offset} (need 8 bytes, have {})",
            data.len().saturating_sub(offset)
        )));
    }
    let size32 = u32_at(data, offset)?;
    let btype = four(data, offset + 4)?;
    let mut header_size = 8usize;
    let mut usertype = None;
    let size = if size32 == 1 {
        if offset + 16 > data.len() {
            return Err(Fmp4Error::parse(format!("truncated 64-bit box header at offset {offset}")));
        }
        header_size = 16;
        as_usize(u64_at(data, offset + 8)?, "box size")?
    } else if size32 == 0 {
        end.saturating_sub(offset)
    } else {
        size32 as usize
    };
    if &btype == b"uuid" {
        if offset + header_size + 16 > data.len() {
            return Err(Fmp4Error::parse(format!("truncated uuid box header at offset {offset}")));
        }
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(need(data, offset + header_size, 16)?);
        usertype = Some(uuid);
        header_size += 16;
    }
    if size < header_size {
        return Err(Fmp4Error::parse(format!(
            "box '{}' at offset {offset} has size {size} < header {header_size}",
            type_str(&btype)
        )));
    }
    Ok(BoxHeader { btype, size, header_size, usertype, start: offset })
}

fn iter_children(data: &[u8], start: usize, end: usize) -> Result<Vec<BoxHeader>> {
    let mut found = Vec::new();
    let mut pos = start;
    while pos < end {
        let header = box_header(data, pos, end)?;
        if pos + header.size > end {
            return Err(Fmp4Error::parse(format!(
                "child box '{}' at offset {pos} overruns parent end {end}",
                type_str(&header.btype)
            )));
        }
        pos += header.size;
        found.push(header);
    }
    Ok(found)
}

fn make_box(btype: &[u8; 4], prefix: &[u8], payload: &[u8], usertype: Option<[u8; 16]>) -> Vec<u8> {
    let body_len = prefix.len() + payload.len();
    let hdr_extra = if usertype.is_some() { 16 } else { 0 };
    let mut out = Vec::with_capacity(8 + hdr_extra + body_len);
    if body_len + 8 + hdr_extra < 0xFFFF_FFFF {
        out.extend_from_slice(&((8 + hdr_extra + body_len) as u32).to_be_bytes());
        out.extend_from_slice(btype);
    } else {
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(btype);
        out.extend_from_slice(&((16 + hdr_extra + body_len) as u64).to_be_bytes());
    }
    if let Some(usertype) = usertype {
        out.extend_from_slice(&usertype);
    }
    out.extend_from_slice(prefix);
    out.extend_from_slice(payload);
    out
}

impl Node {
    fn raw(raw: Vec<u8>) -> Result<Self> {
        let header = box_header(&raw, 0, raw.len())?;
        Ok(Self { btype: header.btype, raw: Some(raw), children: None, prefix: Vec::new(), usertype: header.usertype, dirty: false })
    }
}

fn encode_node(node: &Node) -> Vec<u8> {
    if let Some(raw) = &node.raw {
        if !node.dirty {
            return raw.clone();
        }
    }
    let payload = match &node.children {
        Some(children) => children.iter().flat_map(encode_node).collect::<Vec<_>>(),
        None => Vec::new(),
    };
    make_box(&node.btype, &node.prefix, &payload, node.usertype)
}

fn grouping_is_encryption(raw: &[u8]) -> bool {
    let Ok(header) = box_header(raw, 0, raw.len()) else { return false };
    if header.btype != *b"sbgp" && header.btype != *b"sgpd" {
        return false;
    }
    if header.header_size + 8 > raw.len() {
        return false;
    }
    let Ok(g) = four(raw, header.header_size + 4) else { return false };
    g == *b"seig" || g == *b"seam"
}

fn find_child_box(raw: &[u8], want: &[u8; 4]) -> Option<Vec<u8>> {
    let header = box_header(raw, 0, raw.len()).ok()?;
    for start in [header.header_size, header.header_size + 28] {
        let mut pos = start;
        while pos + 8 <= raw.len() {
            let Ok(child) = box_header(raw, pos, raw.len()) else { break };
            if pos + child.size > raw.len() {
                break;
            }
            if &child.btype == want {
                return Some(raw[pos..pos + child.size].to_vec());
            }
            pos += child.size;
        }
    }
    None
}

fn codec_from_entry(entry: &[u8; 4]) -> Option<&'static str> {
    Some(match entry {
        b"alac" => "alac",
        b"mp4a" => "aac",
        b"ec-3" => "ec3",
        b"ac-3" => "ac3",
        b"avc1" => "avc1",
        b"hvc1" => "hvc1",
        b"hev1" => "hev1",
        b"vp09" => "vp09",
        _ => return None,
    })
}

fn entry_from_codec(codec: &str) -> Option<[u8; 4]> {
    Some(match codec {
        "alac" => *b"alac",
        "aac" => *b"mp4a",
        "ec3" => *b"ec-3",
        "ac3" => *b"ac-3",
        "avc1" => *b"avc1",
        "hvc1" => *b"hvc1",
        "hev1" => *b"hev1",
        "vp09" => *b"vp09",
        _ => return None,
    })
}

fn video_config_codec(cb: &[u8; 4]) -> Option<&'static str> {
    Some(match cb {
        b"avcC" => "avc1",
        b"hvcC" => "hvc1",
        b"vpcC" => "vp09",
        _ => return None,
    })
}

fn is_video_entry(btype: &[u8; 4]) -> bool {
    VIDEO_ENTRY_TYPES.iter().any(|t| *t == btype)
}

fn parse_sinf_raw(raw: &[u8]) -> (Option<[u8; 4]>, Option<[u8; 4]>) {
    let mut frma = None;
    let mut scheme_type = None;
    let Ok(header) = box_header(raw, 0, raw.len()) else { return (frma, scheme_type) };
    let mut pos = header.header_size;
    while pos + 8 <= raw.len() {
        let Ok(child) = box_header(raw, pos, raw.len()) else { break };
        if pos + child.size > raw.len() {
            break;
        }
        if child.btype == *b"frma" && child.header_size + 4 <= child.size {
            frma = four(raw, pos + child.header_size).ok();
        } else if child.btype == *b"schm" && child.header_size + 8 <= child.size {
            scheme_type = four(raw, pos + child.header_size + 4).ok();
        }
        pos += child.size;
    }
    (frma, scheme_type)
}

fn parse_sample_entry_raw(raw: &[u8]) -> Option<SampleEntryParse> {
    let header = box_header(raw, 0, raw.len()).ok()?;
    if header.size > raw.len() {
        return None;
    }
    let header_len = if is_video_entry(&header.btype) { 78 } else { 28 };
    let mut children: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    let mut pos = header.header_size + header_len;
    while pos + 8 <= raw.len() {
        let Ok(child) = box_header(raw, pos, raw.len()) else { break };
        if pos + child.size > raw.len() {
            break;
        }
        children.push((child.btype, raw[pos..pos + child.size].to_vec()));
        pos += child.size;
    }

    let mut frma = None;
    let mut codec_child: Option<&'static str> = None;
    let mut config_raw: Option<Vec<u8>> = None;
    let mut nested: Option<([u8; 4], Vec<u8>)> = None;

    for (cb, cr) in &children {
        if cb == b"sinf" {
            let (parsed_frma, _) = parse_sinf_raw(cr);
            frma = parsed_frma;
        } else if cb == b"alac" {
            codec_child = Some("alac");
            config_raw = Some(cr.clone());
        } else if cb == b"esds" {
            codec_child = Some("aac");
            config_raw = Some(cr.clone());
        } else if cb == b"dac3" {
            codec_child = Some("dac3");
            config_raw = Some(cr.clone());
        } else if let Some(codec) = video_config_codec(cb) {
            codec_child = Some(codec);
            config_raw = Some(cr.clone());
        } else if cb == b"mp4a" || cb == b"ec-3" || cb == b"ac-3" || is_video_entry(cb) {
            nested = Some((*cb, cr.clone()));
        }
    }

    let mut final_codec = "unknown";
    let mut config = config_raw;
    let mut used_nested: Option<Vec<u8>> = None;

    if codec_child == Some("alac") {
        final_codec = "alac";
    } else if codec_child == Some("aac") {
        final_codec = "aac";
    } else if codec_child == Some("dac3") {
        final_codec = if header.btype == *b"ac-3" || frma == Some(*b"ac-3") { "ac3" } else { "ec3" };
    } else if matches!(codec_child, Some("avc1" | "hvc1" | "vp09")) {
        final_codec = codec_child.unwrap();
    } else if let Some((nt, nr)) = nested {
        if nt == *b"mp4a" {
            final_codec = "aac";
            if let Some(inner) = find_child_box(&nr, b"esds") {
                config = Some(inner);
            }
            used_nested = Some(nr);
        } else if nt == *b"ec-3" || nt == *b"ac-3" {
            final_codec = if nt == *b"ec-3" { "ec3" } else { "ac3" };
            if let Some(inner) = find_child_box(&nr, b"dac3") {
                config = Some(inner);
            }
            used_nested = Some(nr);
        } else if matches!(&nt, b"avc1" | b"hvc1" | b"hev1" | b"vp09") {
            final_codec = codec_from_entry(&nt).unwrap_or("unknown");
            for want in [b"avcC", b"hvcC", b"vpcC"] {
                if let Some(inner) = find_child_box(&nr, want) {
                    config = Some(inner);
                    break;
                }
            }
            used_nested = Some(nr);
        }
    } else if let Some(codec) = codec_from_entry(&header.btype) {
        final_codec = codec;
    } else if let Some(frma) = frma {
        final_codec = codec_from_entry(&frma).unwrap_or("unknown");
    }

    let new_type = entry_from_codec(final_codec);
    let mut kept = Vec::new();
    for (cb, cr) in children {
        if cb == *b"sinf" {
            continue;
        }
        if used_nested.as_ref() == Some(&cr) {
            continue;
        }
        kept.push(cr);
    }
    if let Some(config) = &config {
        if !kept.iter().any(|k| k == config) {
            kept.push(config.clone());
        }
    }

    Some(SampleEntryParse {
        codec: final_codec,
        new_type,
        kept_children: kept,
        entry_header_size: header.header_size,
        entry_header_len: header_len,
    })
}

fn parse_mvhd_times(data: &[u8], box_: &BoxHeader) -> Result<(u64, u64)> {
    let payload = box_.payload_start();
    if payload + 4 > box_.end() {
        return Err(Fmp4Error::parse(format!("mvhd at offset {} too small", box_.start)));
    }
    let version = data[payload];
    if version == 1 {
        if payload + 20 > box_.end() {
            return Err(Fmp4Error::parse(format!("mvhd v1 at offset {} too small", box_.start)));
        }
        return Ok((u64_at(data, payload + 4)?, u64_at(data, payload + 12)?));
    }
    if payload + 12 > box_.end() {
        return Err(Fmp4Error::parse(format!("mvhd at offset {} too small", box_.start)));
    }
    Ok((u64::from(u32_at(data, payload + 4)?), u64::from(u32_at(data, payload + 8)?)))
}

fn parse_moov_times(data: &[u8], moov: &BoxHeader) -> Result<(Option<u64>, Option<u64>)> {
    let mut creation = None;
    let mut modification = None;
    for child in iter_children(data, moov.payload_start(), moov.end())? {
        if child.btype == *b"mvhd" {
            let (c, m) = parse_mvhd_times(data, &child)?;
            creation = Some(c);
            modification = Some(m);
        }
    }
    Ok((creation, modification))
}

fn build_transform_tree(data: &[u8], box_: &BoxHeader) -> Result<Node> {
    let raw = data[box_.start..box_.end()].to_vec();
    let mut node = Node {
        btype: box_.btype,
        raw: Some(raw),
        children: None,
        prefix: Vec::new(),
        usertype: box_.usertype,
        dirty: false,
    };
    if TRANSFORM_CONTAINERS.iter().any(|t| **t == box_.btype) {
        let child_start = box_.payload_start() + if box_.btype == *b"stsd" { 8 } else { 0 };
        match iter_children(data, child_start, box_.end()) {
            Ok(children) => {
                let mut built = Vec::with_capacity(children.len());
                for child in children {
                    built.push(build_transform_tree(data, &child)?);
                }
                node.children = Some(built);
                if box_.btype == *b"stsd" {
                    let start = box_.payload_start();
                    let end = start.saturating_add(8).min(box_.end()).min(data.len());
                    node.prefix = data.get(start..end).unwrap_or_default().to_vec();
                }
            }
            Err(_) => node.children = None,
        }
    }
    Ok(node)
}

fn transform_stsd(stsd: &mut Node) {
    let Some(children) = stsd.children.take() else { return };
    let mut new_entries = Vec::with_capacity(children.len());
    let mut changed = false;
    for entry in children {
        let parsed = entry.raw.as_deref().and_then(parse_sample_entry_raw);
        if let Some(p) = parsed {
            if p.codec != "unknown"
                && p.new_type.is_some()
                && (entry.btype == *b"enca" || entry.btype == *b"encv")
            {
                let raw = entry.raw.as_ref().unwrap();
                let body = raw[p.entry_header_size..p.entry_header_size + p.entry_header_len].to_vec();
                let kept: Vec<Node> = p.kept_children.into_iter().filter_map(|b| Node::raw(b).ok()).collect();
                new_entries.push(Node {
                    btype: p.new_type.unwrap(),
                    raw: None,
                    children: Some(kept),
                    prefix: body,
                    usertype: None,
                    dirty: true,
                });
                changed = true;
                continue;
            }
        }
        new_entries.push(entry);
    }
    if new_entries.len() == 2 && encode_node(&new_entries[0]) == encode_node(&new_entries[1]) {
        new_entries.truncate(1);
        changed = true;
    }
    if changed {
        let keep = stsd.prefix.len().min(4);
        let mut prefix = stsd.prefix[..keep].to_vec();
        prefix.extend_from_slice(&(new_entries.len() as u32).to_be_bytes());
        stsd.prefix = prefix;
        stsd.dirty = true;
    }
    stsd.children = Some(new_entries);
}

fn transform_stbl(stbl: &mut Node) {
    let Some(children) = stbl.children.take() else { return };
    let mut new_children = Vec::with_capacity(children.len());
    let mut changed = false;
    for child in children {
        if (child.btype == *b"sbgp" || child.btype == *b"sgpd")
            && child.raw.as_deref().is_some_and(grouping_is_encryption)
        {
            changed = true;
        } else {
            new_children.push(child);
        }
    }
    if changed {
        stbl.dirty = true;
    }
    for child in &mut new_children {
        if child.btype == *b"stsd" && child.children.is_some() {
            transform_stsd(child);
            if child.dirty {
                stbl.dirty = true;
            }
        }
    }
    stbl.children = Some(new_children);
}

fn transform_moov_tree(node: &mut Node) {
    let Some(children) = node.children.as_mut() else { return };
    for child in children {
        if child.btype == *b"stbl" && child.children.is_some() {
            transform_stbl(child);
            if child.dirty {
                node.dirty = true;
            }
        } else if child.children.is_some() {
            transform_moov_tree(child);
            if child.dirty {
                node.dirty = true;
            }
        }
    }
}

fn transform_moov(moov_raw: &[u8]) -> Result<Vec<u8>> {
    let header = box_header(moov_raw, 0, moov_raw.len())?;
    let mut root = build_transform_tree(moov_raw, &header)?;
    transform_moov_tree(&mut root);
    Ok(encode_node(&root))
}

fn parse_tfhd(data: &[u8], box_: &BoxHeader) -> Result<Tfhd> {
    let payload = box_.payload_start();
    let flags = u32_at(data, payload)? & 0x00FF_FFFF;
    let track_id = u32_at(data, payload + 4)?;
    let mut p = payload + 8;
    let mut tfhd = Tfhd {
        track_id,
        base_data_offset: None,
        sample_description_index: None,
        default_sample_duration: None,
        default_sample_size: None,
    };
    if flags & 0x1 != 0 {
        tfhd.base_data_offset = Some(u64_at(data, p)?);
        p += 8;
    }
    if flags & 0x2 != 0 {
        tfhd.sample_description_index = Some(u32_at(data, p)?);
        p += 4;
    }
    if flags & 0x8 != 0 {
        tfhd.default_sample_duration = Some(u32_at(data, p)?);
        p += 4;
    }
    if flags & 0x10 != 0 {
        tfhd.default_sample_size = Some(u32_at(data, p)?);
        p += 4;
    }
    if flags & 0x20 != 0 {
        let _ = u32_at(data, p)?;
    }
    Ok(tfhd)
}

fn parse_tfdt(data: &[u8], box_: &BoxHeader) -> Result<u64> {
    let payload = box_.payload_start();
    let vaf = u32_at(data, payload)?;
    if vaf >> 24 == 0 { Ok(u64::from(u32_at(data, payload + 4)?)) } else { u64_at(data, payload + 4) }
}

fn parse_trun(data: &[u8], box_: &BoxHeader) -> Result<Trun> {
    let payload = box_.payload_start();
    let vaf = u32_at(data, payload)?;
    let flags = vaf & 0x00FF_FFFF;
    let sample_count = u32_at(data, payload + 4)? as usize;
    let mut p = payload + 8;
    let mut data_offset = None;
    if flags & 0x1 != 0 {
        data_offset = Some(i32_at(data, p)?);
        p += 4;
    }
    if flags & 0x4 != 0 {
        let _ = u32_at(data, p)?;
        p += 4;
    }
    let mut samples = Vec::with_capacity(sample_count);
    for _ in 0..sample_count {
        let mut dur = None;
        let mut size = None;
        if flags & 0x100 != 0 {
            dur = Some(u32_at(data, p)?);
            p += 4;
        }
        if flags & 0x200 != 0 {
            size = Some(u32_at(data, p)?);
            p += 4;
        }
        if flags & 0x400 != 0 {
            let _ = u32_at(data, p)?;
            p += 4;
        }
        if flags & 0x800 != 0 {
            let _ = i32_at(data, p)?;
            p += 4;
        }
        samples.push(TrunSample { dur, size });
    }
    Ok(Trun { data_offset, samples })
}

fn parse_saiz(data: &[u8], box_: &BoxHeader) -> Result<Saiz> {
    let payload = box_.payload_start();
    let flags = u32_at(data, payload)? & 0x00FF_FFFF;
    let mut p = payload + 4;
    if flags & 0x1 != 0 {
        p += 8;
    }
    if p + 5 > box_.end() {
        return Err(Fmp4Error::parse(format!("saiz at offset {} too small", box_.start)));
    }
    let default_size = data[p];
    p += 1;
    let sample_count = u32_at(data, p)? as usize;
    p += 4;
    let infos = if default_size == 0 { Some(need(data, p, sample_count)?.to_vec()) } else { None };
    Ok(Saiz { default_sample_info_size: default_size, sample_info: infos })
}

fn saiz_matches(saiz: &Saiz, sample_count: usize, iv_size: usize) -> bool {
    for i in 0..sample_count {
        let sz = if saiz.default_sample_info_size != 0 {
            saiz.default_sample_info_size as usize
        } else if let Some(infos) = &saiz.sample_info {
            infos.get(i).copied().unwrap_or(0) as usize
        } else {
            0
        };
        if sz == 0 {
            continue;
        }
        if sz < iv_size + 2 || (sz - iv_size - 2) % 6 != 0 {
            return false;
        }
    }
    true
}

fn infer_senc_iv_size(payload_len: usize, sample_count: usize, flags: u32, saiz: Option<&Saiz>) -> Result<usize> {
    if sample_count == 0 {
        return Ok(0);
    }
    if flags & 0x2 != 0 {
        let mut candidates: Vec<usize> = Vec::new();
        if let Some(saiz) = saiz {
            candidates = [8usize, 16, 0].into_iter().filter(|iv| saiz_matches(saiz, sample_count, *iv)).collect();
        }
        if candidates.is_empty() {
            candidates = vec![8, 16, 0];
        }
        for iv in candidates {
            let per = iv + 2;
            if payload_len >= sample_count * per && (payload_len - sample_count * per) % 6 == 0 {
                return Ok(iv);
            }
        }
        return Err(Fmp4Error::parse(format!(
            "cannot determine senc IV size: {payload_len} payload bytes, {sample_count} samples, subsample-encryption flag set"
        )));
    }
    if payload_len % sample_count != 0 {
        return Err(Fmp4Error::parse(format!(
            "cannot determine senc IV size: {payload_len} payload bytes not divisible by {sample_count} samples"
        )));
    }
    Ok(payload_len / sample_count)
}

fn parse_senc(data: &[u8], start: usize, end: usize, iv_size: Option<usize>, saiz: Option<&Saiz>) -> Result<()> {
    if start + 8 > end {
        return Err(Fmp4Error::parse(format!("senc at offset {start} too small")));
    }
    let vaf = u32_at(data, start)?;
    let version = vaf >> 24;
    if version != 0 {
        return Err(Fmp4Error::parse(format!("senc at offset {start}: version {version} not supported")));
    }
    let flags = vaf & 0x00FF_FFFF;
    let sample_count = u32_at(data, start + 4)? as usize;
    let mut p = start + 8;
    let iv_size = match iv_size {
        Some(size) => size,
        None => infer_senc_iv_size(end - p, sample_count, flags, saiz)?,
    };
    for i in 0..sample_count {
        if iv_size > 0 {
            if p + iv_size > end {
                return Err(Fmp4Error::parse(format!("senc at offset {start}: truncated IV for sample {i}")));
            }
            p += iv_size;
        }
        if flags & 0x2 != 0 {
            if p + 2 > end {
                return Err(Fmp4Error::parse(format!("senc at offset {start}: truncated subsample count for sample {i}")));
            }
            let n = u16_at(data, p)? as usize;
            p += 2;
            for _ in 0..n {
                if p + 6 > end {
                    return Err(Fmp4Error::parse(format!("senc at offset {start}: truncated subsample entry")));
                }
                p += 6;
            }
        }
    }
    Ok(())
}

fn parse_traf(data: &[u8], traf: &BoxHeader) -> Result<Traf> {
    let mut tfhd = None;
    let mut tfdt = None;
    let mut truns = Vec::new();
    let mut senc: Option<(bool, BoxHeader)> = None;
    let mut saiz = None;
    for child in iter_children(data, traf.payload_start(), traf.end())? {
        if child.btype == *b"tfhd" {
            tfhd = Some(parse_tfhd(data, &child)?);
        } else if child.btype == *b"tfdt" {
            tfdt = Some(parse_tfdt(data, &child)?);
        } else if child.btype == *b"trun" {
            truns.push(parse_trun(data, &child)?);
        } else if child.btype == *b"senc" {
            senc = Some((true, child));
        } else if child.btype == *b"saiz" {
            saiz = Some(parse_saiz(data, &child)?);
        } else if child.btype == *b"uuid" && child.usertype == Some(PIFF_SENC_UUID) {
            senc = Some((false, child));
        }
    }
    let tfhd = tfhd.ok_or_else(|| Fmp4Error::parse(format!("traf at offset {} has no tfhd", traf.start)))?;
    if let Some((native, box_)) = senc {
        let (start, end) = if native { (box_.payload_start(), box_.end()) } else { (box_.payload_start(), box_.end()) };
        parse_senc(data, start, end, None, saiz.as_ref())?;
    }
    Ok(Traf { tfhd, tfdt, truns })
}

fn parse_moof(data: &[u8], moof: &BoxHeader) -> Result<Vec<Traf>> {
    let mut trafs = Vec::new();
    for child in iter_children(data, moof.payload_start(), moof.end())? {
        if child.btype == *b"traf" {
            trafs.push(parse_traf(data, &child)?);
        }
    }
    Ok(trafs)
}

fn build_specs_relative(moof_start: usize, mdat_payload_start: usize, mdat_payload_len: usize, trafs: &[Traf]) -> Result<Vec<SampleSpec>> {
    let mut specs = Vec::new();
    for traf in trafs {
        let mut base = moof_start as i64;
        if let Some(offset) = traf.tfhd.base_data_offset {
            base = offset as i64;
        }
        let default_size = traf.tfhd.default_sample_size;
        let _ = traf.tfdt;
        let mut idx = 0usize;
        for trun in &traf.truns {
            let mut trun_base = base;
            if let Some(data_offset) = trun.data_offset {
                trun_base = base + i64::from(data_offset);
            }
            let mut off = trun_base;
            for sample in &trun.samples {
                let size = sample.size.or(default_size).ok_or_else(|| {
                    Fmp4Error::parse(format!(
                        "track {}: trun sample {idx} has no size (no per-sample size and no default)",
                        traf.tfhd.track_id
                    ))
                })?;
                let _ = sample.dur;
                specs.push((off, size as usize));
                off += i64::from(size);
                idx += 1;
            }
        }
    }
    specs.sort_by_key(|(off, _)| *off);
    let mut out = Vec::with_capacity(specs.len());
    for (abs, length) in specs {
        let rel = abs - mdat_payload_start as i64;
        if rel < 0 || rel as usize + length > mdat_payload_len {
            return Err(Fmp4Error::parse(format!(
                "sample at mdat offset {rel} len {length} outside mdat payload (len {mdat_payload_len})"
            )));
        }
        out.push(SampleSpec { offset: rel as usize, length });
    }
    Ok(out)
}

fn is_encryption_child(node: &Node) -> bool {
    if matches!(&node.btype, b"senc" | b"saiz" | b"saio" | b"pssh") {
        return true;
    }
    if node.btype == *b"sbgp" || node.btype == *b"sgpd" {
        return node.raw.as_deref().is_some_and(grouping_is_encryption);
    }
    node.btype == *b"uuid" && node.usertype == Some(PIFF_SENC_UUID)
}

fn patch_trun_data_offset(trun_raw: &[u8], delta: i64) -> Option<Vec<u8>> {
    if delta == 0 {
        return None;
    }
    let header = box_header(trun_raw, 0, trun_raw.len()).ok()?;
    if header.btype != *b"trun" || header.header_size + 12 > trun_raw.len() {
        return None;
    }
    let vaf = u32_at(trun_raw, header.header_size).ok()?;
    if vaf & 0x1 == 0 {
        return None;
    }
    let field_off = header.header_size + 8;
    if field_off + 4 > trun_raw.len() {
        return None;
    }
    let mut out = trun_raw.to_vec();
    let new_val = i32::try_from(i64::from(i32_at(&out, field_off).ok()?) - delta).ok()?;
    out[field_off..field_off + 4].copy_from_slice(&new_val.to_be_bytes());
    Some(out)
}

fn patch_tfhd_sample_desc_index(tfhd_raw: &[u8], index: u32) -> Option<Vec<u8>> {
    let header = box_header(tfhd_raw, 0, tfhd_raw.len()).ok()?;
    if header.btype != *b"tfhd" || header.header_size + 8 > tfhd_raw.len() {
        return None;
    }
    let flags = u32_at(tfhd_raw, header.header_size).ok()? & 0x00FF_FFFF;
    if flags & 0x2 == 0 {
        return None;
    }
    let mut field_off = header.header_size + 8;
    if flags & 0x1 != 0 {
        field_off += 8;
    }
    if field_off + 4 > tfhd_raw.len() {
        return None;
    }
    if u32_at(tfhd_raw, field_off).ok()? == index {
        return None;
    }
    let mut out = tfhd_raw.to_vec();
    out[field_off..field_off + 4].copy_from_slice(&index.to_be_bytes());
    Some(out)
}

fn build_fragment_tree(data: &[u8], box_: &BoxHeader) -> Result<Node> {
    let raw = data[box_.start..box_.end()].to_vec();
    let mut node = Node {
        btype: box_.btype,
        raw: Some(raw),
        children: None,
        prefix: Vec::new(),
        usertype: box_.usertype,
        dirty: false,
    };
    if FRAGMENT_CONTAINERS.iter().any(|t| **t == box_.btype) {
        match iter_children(data, box_.payload_start(), box_.end()) {
            Ok(children) => {
                let mut built = Vec::with_capacity(children.len());
                for child in children {
                    built.push(build_fragment_tree(data, &child)?);
                }
                node.children = Some(built);
            }
            Err(_) => node.children = None,
        }
    }
    Ok(node)
}

fn rebuild_moof_bytes(data: &[u8], moof: &BoxHeader) -> Result<Vec<u8>> {
    let mut root = build_fragment_tree(data, moof)?;
    let Some(children) = root.children.take() else {
        return Ok(root.raw.unwrap_or_default());
    };
    let mut total_removed = 0i64;
    let mut new_children = Vec::with_capacity(children.len());
    let mut changed = false;
    for child in children {
        if child.btype == *b"pssh" {
            total_removed += child.raw.as_ref().map(|r| r.len() as i64).unwrap_or(0);
            changed = true;
        } else {
            new_children.push(child);
        }
    }
    if changed {
        root.dirty = true;
    }

    for traf in new_children.iter_mut().filter(|c| c.btype == *b"traf" && c.children.is_some()) {
        let kids = traf.children.take().unwrap();
        let mut kept = Vec::with_capacity(kids.len());
        let mut traf_changed = false;
        for child in kids {
            if is_encryption_child(&child) {
                total_removed += child.raw.as_ref().map(|r| r.len() as i64).unwrap_or(0);
                traf_changed = true;
            } else {
                kept.push(child);
            }
        }
        if traf_changed {
            traf.dirty = true;
            root.dirty = true;
        }
        traf.children = Some(kept);
    }

    if total_removed != 0 {
        for traf in new_children.iter_mut().filter(|c| c.btype == *b"traf") {
            if let Some(kids) = traf.children.as_mut() {
                for child in kids.iter_mut().filter(|c| c.btype == *b"trun") {
                    if let Some(raw) = child.raw.as_deref() {
                        if let Some(patched) = patch_trun_data_offset(raw, total_removed) {
                            child.raw = Some(patched);
                            traf.dirty = true;
                            root.dirty = true;
                        }
                    }
                }
            }
        }
    }

    for traf in new_children.iter_mut().filter(|c| c.btype == *b"traf") {
        if let Some(kids) = traf.children.as_mut() {
            for child in kids.iter_mut().filter(|c| c.btype == *b"tfhd") {
                if let Some(raw) = child.raw.as_deref() {
                    if let Some(patched) = patch_tfhd_sample_desc_index(raw, 1) {
                        child.raw = Some(patched);
                        traf.dirty = true;
                        root.dirty = true;
                    }
                }
            }
        }
    }

    root.children = Some(new_children);
    Ok(encode_node(&root))
}

fn build_init(ftyp: Vec<u8>, moov_raw: Vec<u8>) -> Result<InitInfo> {
    let header = box_header(&moov_raw, 0, moov_raw.len())?;
    let (creation_time, modification_time) = parse_moov_times(&moov_raw, &header)?;
    let output_moov = transform_moov(&moov_raw)?;
    let mut output_init = ftyp;
    output_init.extend_from_slice(&output_moov);
    Ok(InitInfo { output_init, creation_time, modification_time })
}

/// Parse the init segment (`ftyp` + `moov`) starting at `offset`.
///
/// `free` / `skip` padding boxes between `ftyp` and `moov` are skipped.
/// Returns `Ok(None)` when there is no `ftyp` box at `offset`.
pub fn parse_init(data: &[u8], offset: usize) -> Result<Option<(InitInfo, usize)>> {
    let Ok(header) = box_header(data, offset, data.len()) else { return Ok(None) };
    if header.btype != *b"ftyp" {
        return Ok(None);
    }
    if offset + header.size > data.len() {
        return Ok(None);
    }
    let ftyp = data[offset..offset + header.size].to_vec();
    let mut offset = offset + header.size;
    let moov = loop {
        let Ok(next) = box_header(data, offset, data.len()) else { return Ok(None) };
        if next.btype == *b"moov" {
            break next;
        }
        if next.btype == *b"free" || next.btype == *b"skip" {
            if offset + next.size > data.len() {
                return Err(Fmp4Error::parse(format!(
                    "box '{}' at offset {offset} overruns data end",
                    type_str(&next.btype)
                )));
            }
            offset += next.size;
            continue;
        }
        return Err(Fmp4Error::parse(format!(
            "expected 'moov' after 'ftyp' at offset {offset}, got '{}'",
            type_str(&next.btype)
        )));
    };
    if offset + moov.size > data.len() {
        return Err(Fmp4Error::parse(format!("moov box at offset {offset} overruns data end")));
    }
    let moov_raw = data[offset..offset + moov.size].to_vec();
    let next_offset = offset + moov.size;
    Ok(Some((build_init(ftyp, moov_raw)?, next_offset)))
}

/// Parse the next fragment (`moof` ... `mdat`) starting at `offset`.
///
/// Returns `Ok(None)` at EOF. `seq` is the 0-based fragment index from the ripper
/// (kept for the Python batch-API shape; sample layout does not depend on it).
pub fn parse_next_fragment(data: &[u8], offset: usize, _seq: usize) -> Result<Option<(FragmentInfo, usize)>> {
    let mut pos = offset;
    let mut moof_box = None;
    let mut mdat_box = None;
    while pos < data.len() {
        let header = box_header(data, pos, data.len())?;
        if pos + header.size > data.len() {
            return Err(Fmp4Error::parse(format!(
                "box '{}' at offset {pos} overruns data end",
                type_str(&header.btype)
            )));
        }
        if header.btype == *b"moof" {
            if moof_box.is_none() {
                moof_box = Some(header.clone());
            }
        } else if header.btype == *b"mdat" {
            mdat_box = Some(header);
            break;
        }
        pos += header.size;
    }
    let Some(moof_box) = moof_box else { return Ok(None) };
    let Some(mdat_box) = mdat_box else {
        return Err(Fmp4Error::parse(format!(
            "fragment at offset {offset}: found moof but no mdat before end of data"
        )));
    };
    let trafs = parse_moof(data, &moof_box)?;
    let rebuilt = rebuild_moof_bytes(data, &moof_box)?;
    let mdat_payload_start = mdat_box.payload_start();
    let mdat_payload_len = mdat_box.end() - mdat_payload_start;
    let samples = build_specs_relative(moof_box.start, mdat_payload_start, mdat_payload_len, &trafs)?;
    let payload = data[mdat_payload_start..mdat_box.end()].to_vec();
    Ok(Some((
        FragmentInfo { rebuilt_moof: rebuilt, mdat_payload: payload, samples },
        mdat_box.end(),
    )))
}

/// Re-emit `moof` then `mdat` with the decrypted payload.
pub fn rebuild_fragment_bytes(frag: &FragmentInfo, decrypted_payload: &[u8]) -> Vec<u8> {
    let mut out = frag.rebuilt_moof.clone();
    if decrypted_payload.len() + 8 < 0xFFFF_FFFF {
        out.extend_from_slice(&((8 + decrypted_payload.len()) as u32).to_be_bytes());
        out.extend_from_slice(b"mdat");
    } else {
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(b"mdat");
        out.extend_from_slice(&((16 + decrypted_payload.len()) as u64).to_be_bytes());
    }
    out.extend_from_slice(decrypted_payload);
    out
}

/// Patch mvhd creation/modification times. Values are Mac epoch seconds (1904-01-01).
///
/// `None` leaves that field untouched. Box sizes do not change.
pub fn patch_mvhd_times(data: &[u8], creation_secs: Option<u64>, modification_secs: Option<u64>) -> Result<Vec<u8>> {
    if creation_secs.is_none() && modification_secs.is_none() {
        return Ok(data.to_vec());
    }
    let mut out = data.to_vec();
    let mut pos = 0usize;
    while pos + 8 <= out.len() {
        let Ok(header) = box_header(&out, pos, out.len()) else { break };
        if header.btype == *b"moov" {
            let mut cpos = pos + header.header_size;
            while cpos + 8 <= pos + header.size {
                let Ok(child) = box_header(&out, cpos, pos + header.size) else { break };
                if child.btype == *b"mvhd" {
                    let payload = cpos + child.header_size;
                    if payload >= out.len() {
                        return Err(Fmp4Error::parse("patch_mvhd_times: mvhd too small"));
                    }
                    let version = out[payload];
                    if let Some(creation) = creation_secs {
                        write_mvhd_time(&mut out, payload + 4, version, creation)?;
                    }
                    if let Some(modification) = modification_secs {
                        let off = payload + if version == 1 { 12 } else { 8 };
                        write_mvhd_time(&mut out, off, version, modification)?;
                    }
                    return Ok(out);
                }
                cpos += child.size;
            }
        }
        pos += header.size;
    }
    Err(Fmp4Error::parse("patch_mvhd_times: no mvhd box found"))
}

fn write_mvhd_time(out: &mut [u8], at: usize, version: u8, secs: u64) -> Result<()> {
    if version == 1 {
        if at + 8 > out.len() {
            return Err(Fmp4Error::parse("patch_mvhd_times: mvhd v1 too small"));
        }
        out[at..at + 8].copy_from_slice(&secs.to_be_bytes());
    } else {
        let value = u32::try_from(secs).map_err(|_| Fmp4Error::parse("patch_mvhd_times: time does not fit in 32 bits"))?;
        if at + 4 > out.len() {
            return Err(Fmp4Error::parse("patch_mvhd_times: mvhd too small"));
        }
        out[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], name.as_slice(), body].concat()
    }

    fn audio_header() -> Vec<u8> {
        let mut body = vec![0u8; 28];
        body[6] = 0;
        body[7] = 1;
        body[16] = 0;
        body[17] = 2;
        body[18] = 0;
        body[19] = 16;
        body
    }

    fn mvhd(creation: u32, modification: u32) -> Vec<u8> {
        let mut body = vec![0u8; 100];
        body[4..8].copy_from_slice(&creation.to_be_bytes());
        body[8..12].copy_from_slice(&modification.to_be_bytes());
        body[12..16].copy_from_slice(&1000u32.to_be_bytes());
        boxed(b"mvhd", &body)
    }

    #[test]
    fn parse_init_reads_times_and_strips_enca() {
        let alac = boxed(b"alac", &[0u8; 24]);
        let mut sinf_body = boxed(b"frma", b"alac");
        sinf_body.extend(boxed(b"schm", &[0, 0, 0, 0, b'c', b'b', b'c', b's', 0, 1, 0, 0]));
        let mut tenc = vec![0u8; 24];
        tenc[7] = 8;
        sinf_body.extend(boxed(b"schi", &boxed(b"tenc", &tenc)));
        let mut enca_body = audio_header();
        enca_body.extend(boxed(b"sinf", &sinf_body));
        enca_body.extend(&alac);
        let stsd_body = {
            let mut body = vec![0, 0, 0, 0, 0, 0, 0, 1];
            body.extend(boxed(b"enca", &enca_body));
            body
        };
        let stbl = boxed(
            b"stbl",
            &[boxed(b"stsd", &stsd_body), boxed(b"sbgp", &[0, 0, 0, 0, b's', b'e', b'i', b'g'])].concat(),
        );
        let trak = boxed(b"trak", &boxed(b"mdia", &boxed(b"minf", &stbl)));
        let moov = boxed(b"moov", &[mvhd(10, 20), trak].concat());
        let ftyp = boxed(b"ftyp", b"iso5");
        let data = [ftyp.clone(), moov].concat();

        let (init, next) = parse_init(&data, 0).unwrap().unwrap();
        assert_eq!(next, data.len());
        assert_eq!(init.creation_time, Some(10));
        assert_eq!(init.modification_time, Some(20));
        assert!(init.output_init.windows(4).any(|w| w == b"alac"));
        assert!(!init.output_init.windows(4).any(|w| w == b"enca"));
        assert!(!init.output_init.windows(4).any(|w| w == b"sinf"));
        assert!(!init.output_init.windows(4).any(|w| w == b"sbgp"));
        assert_eq!(parse_init(b"nope", 0).unwrap(), None);
    }

    #[test]
    fn fragment_rebuild_drops_senc_and_keeps_samples() {
        let tfhd = boxed(b"tfhd", &[0, 0, 0, 0x10, 0, 0, 0, 1, 0, 0, 0, 4]);
        let senc = boxed(b"senc", &[0, 0, 0, 0, 0, 0, 0, 2, 1, 2, 3, 4, 5, 6, 7, 8, 8, 7, 6, 5, 4, 3, 2, 1]);
        let mfhd = boxed(b"mfhd", &[0, 0, 0, 0, 0, 0, 0, 1]);
        // data_offset is filled after the moof size is known: mdat payload starts at moof_len + 8.
        let trun_placeholder = boxed(b"trun", &[0, 0, 0x02, 0x01, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 4]);
        let traf_placeholder = boxed(b"traf", &[tfhd.clone(), trun_placeholder, senc.clone()].concat());
        let moof_len = boxed(b"moof", &[mfhd.clone(), traf_placeholder].concat()).len();
        let mut trun_body = vec![0, 0, 0x02, 0x01, 0, 0, 0, 2];
        trun_body.extend_from_slice(&((moof_len as u32) + 8).to_be_bytes());
        trun_body.extend_from_slice(&[0, 0, 0, 4, 0, 0, 0, 4]);
        let traf = boxed(b"traf", &[tfhd, boxed(b"trun", &trun_body), senc].concat());
        let moof = boxed(b"moof", &[mfhd, traf].concat());
        let mdat = boxed(b"mdat", b"abcdefgh");
        let data = [moof, mdat].concat();

        let (frag, next) = parse_next_fragment(&data, 0, 0).unwrap().unwrap();
        assert_eq!(next, data.len());
        assert_eq!(frag.mdat_payload, b"abcdefgh");
        assert_eq!(frag.samples, [SampleSpec { offset: 0, length: 4 }, SampleSpec { offset: 4, length: 4 }]);
        assert!(!frag.rebuilt_moof.windows(4).any(|w| w == b"senc"));
        let rebuilt = rebuild_fragment_bytes(&frag, b"ABCDEFGH");
        assert!(rebuilt.starts_with(&frag.rebuilt_moof));
        assert!(rebuilt.ends_with(b"ABCDEFGH"));
        assert_eq!(parse_next_fragment(&[], 0, 0).unwrap(), None);
    }

    #[test]
    fn patch_mvhd_writes_mac_epoch_seconds() {
        let data = [boxed(b"ftyp", b"iso5"), boxed(b"moov", &mvhd(1, 2))].concat();
        let patched = patch_mvhd_times(&data, Some(100), Some(200)).unwrap();
        let (init, _) = parse_init(&patched, 0).unwrap().unwrap();
        assert_eq!(init.creation_time, Some(100));
        assert_eq!(init.modification_time, Some(200));
        assert_eq!(patch_mvhd_times(&data, None, None).unwrap(), data);
    }

    fn enca_entry(codec_child: &[u8], frma: &[u8; 4]) -> Vec<u8> {
        let mut sinf_body = boxed(b"frma", frma);
        sinf_body.extend(boxed(b"schm", &[0, 0, 0, 0, b'c', b'b', b'c', b's', 0, 1, 0, 0]));
        let mut tenc = vec![0u8; 24];
        tenc[7] = 16;
        sinf_body.extend(boxed(b"schi", &boxed(b"tenc", &tenc)));
        let mut body = audio_header();
        body.extend(boxed(b"sinf", &sinf_body));
        body.extend(codec_child);
        boxed(b"enca", &body)
    }

    fn movie(stsd_entries: &[Vec<u8>], extra_stbl: &[u8]) -> Vec<u8> {
        let mut stsd_body = vec![0, 0, 0, 0];
        stsd_body.extend_from_slice(&(stsd_entries.len() as u32).to_be_bytes());
        for entry in stsd_entries {
            stsd_body.extend(entry);
        }
        let mut stbl_body = boxed(b"stsd", &stsd_body);
        stbl_body.extend(extra_stbl);
        let trak = boxed(b"trak", &boxed(b"mdia", &boxed(b"minf", &boxed(b"stbl", &stbl_body))));
        boxed(b"moov", &[mvhd(10, 20), trak].concat())
    }

    #[test]
    fn parse_init_skips_free_and_dedupes_identical_stsd() {
        let alac = boxed(b"alac", &[0u8; 24]);
        let entry = enca_entry(&alac, b"alac");
        let moov = movie(&[entry.clone(), entry], &[]);
        let data = [boxed(b"ftyp", b"iso5"), boxed(b"free", b"pad"), moov].concat();
        let (init, next) = parse_init(&data, 0).unwrap().unwrap();
        assert_eq!(next, data.len());
        let alac_hits = init.output_init.windows(4).filter(|w| *w == b"alac").count();
        // sample-entry type plus the inner decoder cookie
        assert!(alac_hits >= 2);
        assert!(!init.output_init.windows(4).any(|w| w == b"enca"));
        // two identical entries collapse to one: stsd entry_count == 1
        let stsd = init.output_init.windows(4).position(|w| w == b"stsd").unwrap();
        // `stsd` indexes the type field; entry_count is version/flags(4) later.
        let count = u32::from_be_bytes(init.output_init[stsd + 8..stsd + 12].try_into().unwrap());
        assert_eq!(count, 1);
    }

    #[test]
    fn parse_init_rewrites_enca_mp4a_esds() {
        let esds = boxed(b"esds", &[0, 0, 0, 0, 3, 0, 0]);
        let moov = movie(&[enca_entry(&esds, b"mp4a")], &[]);
        let data = [boxed(b"ftyp", b"iso5"), moov].concat();
        let (init, _) = parse_init(&data, 0).unwrap().unwrap();
        assert!(init.output_init.windows(4).any(|w| w == b"mp4a"));
        assert!(init.output_init.windows(4).any(|w| w == b"esds"));
        assert!(!init.output_init.windows(4).any(|w| w == b"enca"));
        assert!(!init.output_init.windows(4).any(|w| w == b"sinf"));
    }

    fn find_box<'a>(data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
        let mut pos = 0usize;
        while pos + 8 <= data.len() {
            let size = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
            if size < 8 || pos + size > data.len() {
                return None;
            }
            if &data[pos + 4..pos + 8] == name {
                return Some(&data[pos..pos + size]);
            }
            pos += size;
        }
        None
    }

    #[test]
    fn fragment_patches_tfhd_index_and_trun_offset() {
        // flags 0x12: sample_description_index + default_sample_size
        let tfhd = boxed(b"tfhd", &[0, 0, 0, 0x12, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 4]);
        let senc = boxed(b"senc", &[0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8]);
        let mfhd = boxed(b"mfhd", &[0, 0, 0, 0, 0, 0, 0, 1]);
        let trun_placeholder = boxed(b"trun", &[0, 0, 0x02, 0x01, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 4]);
        let traf_placeholder = boxed(b"traf", &[tfhd.clone(), trun_placeholder, senc.clone()].concat());
        let moof_len = boxed(b"moof", &[mfhd.clone(), traf_placeholder].concat()).len();
        let data_offset = (moof_len as u32) + 8;
        let mut trun_body = vec![0, 0, 0x02, 0x01, 0, 0, 0, 1];
        trun_body.extend_from_slice(&data_offset.to_be_bytes());
        trun_body.extend_from_slice(&[0, 0, 0, 4]);
        let traf = boxed(b"traf", &[tfhd, boxed(b"trun", &trun_body), senc.clone()].concat());
        let moof = boxed(b"moof", &[mfhd, traf].concat());
        let mdat = boxed(b"mdat", b"abcd");
        let data = [moof, mdat].concat();

        let (frag, _) = parse_next_fragment(&data, 0, 7).unwrap().unwrap();
        assert_eq!(frag.samples, [SampleSpec { offset: 0, length: 4 }]);
        let rebuilt_tfhd = find_box(&frag.rebuilt_moof, b"moof")
            .and_then(|moof| {
                let inner = &moof[8..];
                find_box(inner, b"traf").and_then(|traf| find_box(&traf[8..], b"tfhd"))
            })
            .expect("tfhd");
        // version/flags at 8, track_id at 12, sample_description_index at 16
        assert_eq!(&rebuilt_tfhd[16..20], 1u32.to_be_bytes());
        let rebuilt_trun = find_box(&frag.rebuilt_moof, b"moof")
            .and_then(|moof| find_box(&moof[8..], b"traf").and_then(|traf| find_box(&traf[8..], b"trun")))
            .expect("trun");
        let patched_offset = i32::from_be_bytes(rebuilt_trun[16..20].try_into().unwrap());
        assert_eq!(patched_offset, data_offset as i32 - senc.len() as i32);
        assert!(!frag.rebuilt_moof.windows(4).any(|w| w == b"senc"));
    }
}
