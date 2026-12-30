//! HLS master/media parsing for Apple Music FairPlay (lossless + AAC).

use reqwest::{Client, Url};

use crate::{Error, Result};

pub(crate) const PREFETCH_KEY: &str = "skd://itunes.apple.com/P000000000/s1/e1";

/// Parsed media playlist for the batch rip path.
pub(crate) struct M3U8Info {
    pub uri: String,
    pub segment_keys: Vec<String>,
    pub range_start: Option<u64>,
    pub range_length: Option<u64>,
}

pub(crate) async fn fetch_text(client: &Client, url: &str) -> Result<String> {
    let answer = client.get(url).send().await?;
    if !answer.status().is_success() {
        return Err(Error::Http { status: answer.status().as_u16(), body: answer.text().await.unwrap_or_default() });
    }
    Ok(answer.text().await?)
}

pub(crate) async fn extract_media(client: &Client, master_url: &str, codec: Codec) -> Result<M3U8Info> {
    let master_txt = fetch_text(client, master_url).await?;
    let base = Url::parse(master_url).map_err(|error| Error::Data(error.to_string()))?;
    let variant = pick_variant(&master_txt, codec)
        .or_else(|| fallback_codec(codec).and_then(|alt| pick_variant(&master_txt, alt)))
        .ok_or_else(|| Error::Data("Apple Music has no stream for this quality".into()))?;
    let media_url = resolve(&base, &variant.uri)?;
    let media_txt = filter_fairplay_keys(&fetch_text(client, &media_url).await?);
    parse_media_playlist(&media_url, &media_txt, variant.group_id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Codec {
    Alac,
    Aac,
}

impl Codec {
    pub fn from_quality(quality: crate::service::Quality) -> Self {
        match quality {
            crate::service::Quality::Lossless => Self::Alac,
            crate::service::Quality::High | crate::service::Quality::Standard => Self::Aac,
        }
    }

    fn pattern(self) -> &'static str {
        match self {
            Self::Alac => "audio-alac-stereo-",
            Self::Aac => "audio-stereo-",
        }
    }

}

fn fallback_codec(codec: Codec) -> Option<Codec> {
    match codec {
        Codec::Alac => Some(Codec::Aac),
        Codec::Aac => None,
    }
}

pub(crate) struct Variant {
    pub uri: String,
    pub bandwidth: u64,
    pub group_id: String,
}

pub(crate) fn pick_variant(master: &str, codec: Codec) -> Option<Variant> {
    let pattern = codec.pattern();
    let mut best: Option<Variant> = None;
    let lines: Vec<&str> = master.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index].trim();
        if line.starts_with("#EXT-X-STREAM-INF:") {
            let attrs = parse_attrs(line.strip_prefix("#EXT-X-STREAM-INF:").unwrap_or(line));
            let audio = attrs.get("CODECS").map(|c| c.trim_matches('"').to_lowercase()).unwrap_or_default();
            let group = attrs.get("AUDIO").map(|c| c.trim_matches('"').to_string()).unwrap_or_default();
            let bandwidth = attrs
                .get("AVERAGE-BANDWIDTH")
                .or_else(|| attrs.get("BANDWIDTH"))
                .and_then(|v| v.trim_matches('"').parse().ok())
                .unwrap_or(0);
            index += 1;
            if index >= lines.len() {
                break;
            }
            let uri = lines[index].trim();
            if uri.is_empty() || uri.starts_with('#') {
                index += 1;
                continue;
            }
            // CODECS is `alac` or `mp4a.40.2`. The rendition name is the AUDIO group.
            let codec_hint = if !group.is_empty() { group.to_lowercase() } else { audio };
            if codec_hint.contains(pattern) && !codec_hint.contains("binaural") && !codec_hint.contains("downmix") {
                let gid = if group.is_empty() { codec_hint.clone() } else { group };
                let hit = Variant { uri: uri.to_owned(), bandwidth, group_id: gid };
                if best.as_ref().is_none_or(|old| hit.bandwidth > old.bandwidth) {
                    best = Some(hit);
                }
            }
        }
        index += 1;
    }
    best
}

fn filter_fairplay_keys(media: &str) -> String {
    let mut out = Vec::new();
    for line in media.lines() {
        if line.starts_with("#EXT-X-KEY:") && !line.contains("streamingkeydelivery") {
            continue;
        }
        out.push(line);
    }
    out.join("\n") + "\n"
}

fn parse_media_playlist(media_base: &str, text: &str, _group_id: String) -> Result<M3U8Info> {
    let base = Url::parse(media_base).map_err(|error| Error::Data(error.to_string()))?;
    let mut current_key = PREFETCH_KEY.to_owned();
    let mut segment_keys = Vec::new();
    let mut segments: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("#EXT-X-KEY:") {
            let attrs = parse_attrs(line.strip_prefix("#EXT-X-KEY:").unwrap_or(line));
            if let Some(uri) = attrs.get("URI").map(|u| u.trim_matches('"').to_string()) {
                if uri.starts_with("skd") {
                    current_key = uri;
                }
            }
            continue;
        }
        if line.starts_with("#EXT-X-MAP:") {
            continue;
        }
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        segment_keys.push(current_key.clone());
        segments.push(resolve(&base, line)?);
    }
    if segments.is_empty() {
        return Err(Error::Data("Apple Music playlist has no segments".into()));
    }
    let first = segments.first().expect("checked");
    let (range_start, range_length) = (None, None);
    Ok(M3U8Info {
        uri: first.clone(),
        segment_keys,
        range_start,
        range_length,
    })
}

pub(crate) fn parse_attrs(body: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for part in body.split(',') {
        let Some((key, value)) = part.split_once('=') else { continue };
        out.insert(key.trim().to_string(), value.trim().to_string());
    }
    out
}

fn resolve(base: &Url, reference: &str) -> Result<String> {
    base.join(reference).map(|url| url.to_string()).map_err(|error| Error::Data(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = r#"#EXTM3U
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=262054,BANDWIDTH=276437,CODECS="mp4a.40.2",AUDIO="audio-stereo-256-binaural"
binaural.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=259306,BANDWIDTH=269315,CODECS="mp4a.40.2",AUDIO="audio-stereo-256"
stereo.m3u8
#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=1480576,BANDWIDTH=1690396,CODECS="alac",AUDIO="audio-alac-stereo-44100-24"
alac.m3u8
"#;

    #[test]
    fn picks_the_audio_group_not_the_codec_string() {
        let alac = pick_variant(MASTER, Codec::Alac).expect("alac");
        assert_eq!(alac.uri, "alac.m3u8");
        let aac = pick_variant(MASTER, Codec::Aac).expect("aac");
        assert_eq!(aac.uri, "stereo.m3u8");
    }
}