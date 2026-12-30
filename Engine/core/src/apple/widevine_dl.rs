//! Apple Music AAC the Widevine way: the same license exchange the Spotify downloads use, against
//! Apple's web playback license endpoint, over the Widevine rendition of a song's HLS stream.
//!
//! Apple serves most AAC renditions with a Widevine key beside the FairPlay one, so where the song
//! offers it, no wrapper daemon is needed: the catalog's own `enhancedHls` URL, the user's
//! `media-user-token`, the device file from Settings, and our CDM
//! ([`crate::spotify::widevine`]) for the license. The throwaway preview key every rendition starts
//! with (`…/s1/e1`, which only opens the first segment) is never taken for the song's. ALAC has no
//! Widevine rendition and stays with the wrapper path in `download.rs`.

use base64::Engine as _;
use reqwest::Url;
use serde_json::{json, Value};

use super::api::user_token;
use super::download::{Fetched, bytes_response};
use super::hls::{Codec, parse_attrs, pick_variant};
use super::AppleMusic;
use crate::downloads::Details;
use crate::models::Track;
use crate::parse::{list, text};
use crate::{BROWSER, Error, Result};

const HOME: &str = "https://music.apple.com";
const LICENSE_URL: &str = "https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/acquireWebPlaybackLicense";
const WIDEVINE_SYSTEM: [u8; 16] = [
    0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21, 0xed,
];

/// One piece of the stream: a whole file, or the byte range of one file a playlist carved it into.
#[derive(Debug, PartialEq)]
pub(crate) struct SegRef {
    pub(crate) url: String,
    /// (offset, length) inside one file, where the playlist says so.
    pub(crate) range: Option<(u64, u64)>,
}

pub(crate) struct WidevinePlaylist {
    init: SegRef,
    segments: Vec<SegRef>,
    /// The Widevine key URI as the playlist wrote it, preview keys excluded.
    uri: Option<String>,
}

impl AppleMusic {
    pub(crate) async fn widevine_aac_fetched(&self, track: &Track) -> Result<Fetched> {
        let bytes = self.widevine_aac_bytes(track).await?;
        let details = self.track_details(&track.id).await.unwrap_or(Details { track: 0, disc: 1, year: 0 });
        Ok(Fetched { answer: bytes_response(bytes)?, file: "audio.m4a", details })
    }

    pub(crate) async fn widevine_aac_mp4(&self, track: &Track) -> Result<Vec<u8>> {
        self.widevine_aac_bytes(track).await
    }

    pub(crate) fn media_user_token(&self) -> String {
        let stored = self.account(crate::service::Service::AppleMusic, |account| account.login.clone());
        user_token(&stored).to_owned()
    }

    async fn widevine_aac_bytes(&self, track: &Track) -> Result<Vec<u8>> {
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        match self.system_widevine_aac_bytes(track).await {
            Ok(bytes) => return Ok(bytes),
            Err(error) => {
                log::warn!("Apple Music system Widevine AAC did not come for {}: {error}", track.id);
                let path = self.wvd_path();
                if path.trim().is_empty() {
                    return Err(Error::Data(format!("{error}")));
                }
            }
        }
        let path = self.wvd_path();
        if path.trim().is_empty() {
            return Err(Error::Data("Apple Music AAC downloads need a Widevine device file (.wvd) on this platform; playback and lyrics work with sign-in alone.".into()));
        }
        let user = self.media_user_token();
        if user.is_empty() {
            return Err(Error::Auth("Sign in to Apple Music to download its songs".into()));
        }
        let master = self.enhanced_hls(&track.id).await?;
        let mut dev = self.developer_token().await?;
        let master_text = self.fetch_text_auth(&master, &dev, &user).await?;
        let variant = pick_variant(&master_text, Codec::Aac)
            .ok_or_else(|| Error::Data("Apple Music has no AAC stream for this song".into()))?;
        let master_url = Url::parse(&master).map_err(|error| Error::Data(error.to_string()))?;
        let media_url = resolve(&master_url, &variant.uri)?;
        let media_text = self.fetch_text_auth(&media_url, &dev, &user).await?;
        let playlist = parse_widevine_playlist(&media_url, &media_text)?;

        let init_bytes = self.fetch_bytes_auth(&playlist.init, &dev, &user).await?;
        let (uri, pssh_raw) = match &playlist.uri {
            Some(uri) => {
                let encoded = uri.rsplit(',').next().unwrap_or(uri);
                let raw = base64::engine::general_purpose::STANDARD.decode(encoded.trim())
                    .map_err(|_| Error::Data("Apple Music's Widevine PSSH does not decode".into()))?;
                (uri.clone(), raw)
            }
            None => {
                let pssh = crate::spotify::mp4::widevine_pssh(&init_bytes)
                    .ok_or_else(|| Error::Data("Apple Music's playlist has no Widevine PSSH for this song".into()))?;
                let uri = format!("data:text/plain;base64,{}", base64::engine::general_purpose::STANDARD.encode(&pssh));
                (uri, pssh)
            }
        };

        let device = crate::spotify::widevine::Device::from_wvd(
            &tokio::fs::read(&path).await.map_err(|error| Error::Data(format!("the Widevine device file could not be read: {error}")))?,
        )?;
        let unix = crate::now_ms() / 1000;
        let request_id = crate::spotify::widevine::make_request_id(device.is_android(), unix);
        let (challenge, asked) = crate::spotify::widevine::build_challenge(
            &device,
            &crate::spotify::widevine::pssh_init_data(&pssh_raw),
            &request_id,
            unix,
        )?;

        // One fresh token scrape is allowed for: a stale web token is what a refusal usually is.
        let mut retried = false;
        let license = loop {
            let answer = self.http.post(LICENSE_URL)
                .header("Authorization", format!("Bearer {dev}"))
                .header("Cookie", format!("media-user-token={user}"))
                .header("Content-Type", "application/json")
                .header("Origin", HOME)
                .header("User-Agent", BROWSER)
                .json(&json!({
                    "challenge": base64::engine::general_purpose::STANDARD.encode(&challenge),
                    "key-system": "com.widevine.alpha",
                    "uri": uri,
                    "adamId": track.id,
                    "isLibrary": false,
                    "user-initiated": true,
                }))
                .send().await?;
            if answer.status().is_success() {
                break answer.bytes().await?;
            }
            let status = answer.status().as_u16();
            let body = answer.text().await.unwrap_or_default();
            if matches!(status, 401 | 403) && !retried {
                retried = true;
                *self.developer.lock().await = None;
                dev = self.developer_token().await?;
                continue;
            }
            return Err(Error::Http { status, body });
        };
        let value: Value = serde_json::from_slice(&license).map_err(|error| Error::Data(error.to_string()))?;
        if value["errorCode"].as_i64().unwrap_or(0) != 0 {
            return Err(Error::Data(format!("Apple Music refused the Widevine license (errorCode {})", value["errorCode"])));
        }
        let license_raw = base64::engine::general_purpose::STANDARD.decode(
            value["license"].as_str().ok_or_else(|| Error::Data("Apple Music's license answer holds no license".into()))?,
        ).map_err(|_| Error::Data("Apple Music's license does not decode".into()))?;
        let keys = crate::spotify::widevine::parse_license(&device, &asked, &license_raw)?;
        keys.iter().find(|key| key.key_type == 2).or_else(|| keys.first())
            .ok_or_else(|| Error::Data("Apple Music's license held no content key".into()))?;

        let mut assembled = init_bytes;
        for chunk in self.fetch_segments_all(&playlist.segments, &dev, &user).await? {
            assembled.extend(chunk);
        }
        crate::spotify::mp4::decrypt_mp4(&assembled, &|kid| {
            keys.iter()
                .find(|key| key.id.as_slice() == kid.as_slice())
                .or_else(|| if keys.len() == 1 { keys.first() } else { None })
                .and_then(|key| key.key.as_slice().try_into().ok())
        })
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    async fn system_widevine_aac_bytes(&self, track: &Track) -> Result<Vec<u8>> {
        let (assembled, cdm, usable) = self.widevine_aac_session(track).await?;
        tokio::task::spawn_blocking(move || decrypt_apple_widevine_mp4(&assembled, &cdm, &usable))
            .await
            .map_err(|error| Error::Data(error.to_string()))?
    }

    /// Assembled Widevine MP4 and the CDM instance holding its session, for progressive playback.
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) async fn widevine_aac_session(
        &self,
        track: &Track,
    ) -> Result<(Vec<u8>, crate::spotify::native_cdm::NativeCdm, Vec<[u8; 16]>)> {
        use crate::spotify::native_cdm::{NativeCdm, ensure_pssh_box};

        let user = self.media_user_token();
        if user.is_empty() {
            return Err(Error::Auth("Sign in to Apple Music to download its songs".into()));
        }
        let cdm = tokio::task::spawn_blocking(NativeCdm::shared)
            .await
            .map_err(|error| Error::Data(error.to_string()))??;
        let dev = self.developer_token().await?;

        let (playlist, init_bytes) = self.resolve_widevine_playlist(track, &dev, &user).await?;
        let init_pssh = crate::spotify::mp4::widevine_pssh(&init_bytes);
        let from_uri = playlist.uri.as_deref().and_then(|uri| {
            let encoded = uri.strip_prefix("data:")?.split_once(',')?.1;
            let raw = base64::engine::general_purpose::STANDARD.decode(encoded.trim()).ok()?;
            Some(if raw.get(4..8) == Some(b"pssh") { raw } else { ensure_pssh_box(&raw) })
        });
        let pssh_box = from_uri.or(init_pssh).ok_or_else(|| Error::Data("Apple Music's Widevine playlist has no key PSSH".into()))?;
        let uri = playlist.uri.clone().filter(|u| u.starts_with("data:"))
            .unwrap_or_else(|| format!("data:text/plain;base64,{}", base64::engine::general_purpose::STANDARD.encode(&pssh_box)));

        let challenge = tokio::task::spawn_blocking({
            let c = cdm.clone();
            move || c.challenge(&pssh_box)
        }).await.map_err(|error| Error::Data(error.to_string()))??;

        let mut dev_token = dev.clone();
        let mut retried = false;
        let license_value: Value = loop {
            let answer = self.http.post(LICENSE_URL)
                .header("Authorization", format!("Bearer {dev_token}"))
                .header("Cookie", format!("media-user-token={user}"))
                .header("Content-Type", "application/json")
                .header("Origin", HOME)
                .header("Referer", format!("{HOME}/"))
                .header("User-Agent", BROWSER)
                .json(&json!({
                    "challenge": base64::engine::general_purpose::STANDARD.encode(&challenge),
                    "key-system": "com.widevine.alpha",
                    "uri": uri,
                    "adamId": track.id,
                    "isLibrary": false,
                    "user-initiated": true,
                }))
                .send().await?;
            let status = answer.status();
            if status.is_success() {
                let value: Value = answer.json().await.map_err(|error| Error::Data(error.to_string()))?;
                if value["errorCode"].as_i64().unwrap_or(0) == 0 && value["license"].as_str().is_some() {
                    break value;
                }
                return Err(Error::Data(format!("Apple Music refused the Widevine license (errorCode {} {})", value["errorCode"], value["customerMessage"].as_str().unwrap_or(""))));
            }
            let status_code = status.as_u16();
            let body = answer.text().await.unwrap_or_default();
            if matches!(status_code, 401 | 403) && !retried {
                retried = true;
                *self.developer.lock().await = None;
                dev_token = self.developer_token().await?;
                continue;
            }
            return Err(Error::Http { status: status_code, body: body.chars().take(200).collect() });
        };
        let license_raw = base64::engine::general_purpose::STANDARD.decode(
            license_value["license"].as_str().ok_or_else(|| Error::Data("Apple Music's license answer holds no license".into()))?,
        ).map_err(|_| Error::Data("Apple Music's license answer holds no license".into()))?;
        tokio::task::spawn_blocking({
            let c = cdm.clone();
            move || c.update(&license_raw)
        }).await.map_err(|error| Error::Data(error.to_string()))??;

        let usable = cdm.usable_key_ids()?;
        if usable.is_empty() {
            return Err(Error::Data("Apple Music's Widevine session has no usable key".into()));
        }

        let segments = self.fetch_segments_all(&playlist.segments, &dev, &user).await?;
        let mut assembled = init_bytes;
        for chunk in segments {
            assembled.extend(chunk);
        }
        Ok((assembled, cdm, usable))
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos", target_os = "android"))]
    async fn resolve_widevine_playlist(&self, track: &Track, dev: &str, user: &str) -> Result<(WidevinePlaylist, Vec<u8>)> {
        // 1. Catalog enhancedHls media playlist.
        if let Ok(master) = self.enhanced_hls(&track.id).await {
            if let Ok(mt) = self.fetch_text_auth(&master, dev, user).await {
                if let Some(variant) = pick_variant(&mt, Codec::Aac) {
                    if let Ok(master_url) = Url::parse(&master) {
                        if let Ok(media_url) = resolve(&master_url, &variant.uri) {
                            if let Ok(media_text) = self.fetch_text_auth(&media_url, dev, user).await {
                                if let Ok(pl) = parse_widevine_playlist(&media_url, &media_text) {
                                    let has_wv_uri = pl.uri.as_deref().is_some_and(|u| u.starts_with("data:"));
                                    if has_wv_uri {
                                        let init = self.fetch_bytes_auth(&pl.init, dev, user).await?;
                                        return Ok((pl, init));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Legacy webPlayback HLS playlists (some tracks serve Widevine keys only there).
        let body = json!({
            "salableAdamId": track.id.parse::<u64>().unwrap_or(0),
            "language": "en-US",
        });
        let resp = self.http.post("https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback?l=en-US")
            .header("Authorization", format!("Bearer {dev}"))
            .header("Media-User-Token", user)
            .header("Cookie", format!("media-user-token={user}"))
            .header("Content-Type", "application/json")
            .header("Origin", HOME)
            .header("User-Agent", BROWSER)
            .json(&body)
            .send().await?;
        if !resp.status().is_success() {
            return Err(Error::Data("Apple Music webPlayback did not answer for Widevine HLS".into()));
        }
        let value: Value = resp.json().await.map_err(|e| Error::Data(e.to_string()))?;
        let song = value.pointer("/songList/0").ok_or_else(|| Error::Data("Apple Music webPlayback has no song for this track".into()))?;
        let mut urls = Vec::new();
        if let Some(u) = song.get("hls-playlist-url").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            urls.push(u.to_owned());
        }
        if let Some(assets) = song.get("assets").and_then(Value::as_array) {
            for asset in assets {
                let url = asset.get("URL").or_else(|| asset.get("url")).and_then(Value::as_str).unwrap_or("");
                let flavor = asset.get("flavor").and_then(Value::as_str).unwrap_or("");
                if url.contains(".m3u8") && !url.contains("alac") && !flavor.contains("alac") && !url.contains("A6") {
                    urls.push(url.to_owned());
                }
            }
        }
        for candidate in urls.into_iter().take(8) {
            let Ok(text) = self.fetch_text_auth(&candidate, dev, user).await else { continue };
            let media_url = if text.contains("#EXT-X-MAP") {
                candidate.clone()
            } else if let Some(variant) = pick_variant(&text, Codec::Aac) {
                let base = Url::parse(&candidate).map_err(|e| Error::Data(e.to_string()))?;
                resolve(&base, &variant.uri)?
            } else {
                continue;
            };
            let media_text = if media_url == candidate {
                text
            } else {
                self.fetch_text_auth(&media_url, dev, user).await?
            };
            if let Ok(pl) = parse_widevine_playlist(&media_url, &media_text)
                && pl.uri.as_deref().is_some_and(|u| u.starts_with("data:"))
            {
                let init = self.fetch_bytes_auth(&pl.init, dev, user).await?;
                return Ok((pl, init));
            }
        }
        Err(Error::Data("Apple Music has no Widevine HLS stream for this song with this account".into()))
    }

    async fn fetch_segments_all(&self, segments: &[SegRef], dev: &str, user: &str) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::with_capacity(segments.len());
        for chunk in segments.chunks(16) {
            let futures: Vec<_> = chunk
                .iter()
                .map(|seg| self.fetch_bytes_auth_owned(seg.url.clone(), seg.range, dev, user))
                .collect();
            out.extend(futures_util::future::try_join_all(futures).await?);
        }
        Ok(out)
    }

    /// The song's enhanced HLS master URL from the catalog, as the wrapper path also reads it.
    pub(crate) async fn enhanced_hls(&self, adam_id: &str) -> Result<String> {
        let page = self.catalog_get(
            &format!("songs/{adam_id}"),
            &[("extend", "extendedAssetUrls"), ("include", "albums")],
        ).await?;
        let song = list(&page["data"]).into_iter().find(|node| text(&node["id"]).as_deref() == Some(adam_id));
        song.and_then(|node| node["attributes"]["extendedAssetUrls"]["enhancedHls"].as_str())
            .filter(|url| !url.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| Error::Data("Apple Music has no download URL for this song. If this song is only linked on its release, Apple may only have a preview of it.".into()))
    }

    pub(crate) async fn fetch_text_auth(&self, url: &str, dev: &str, user: &str) -> Result<String> {
        let answer = self.authed(url, dev, user, None).send().await?;
        if !answer.status().is_success() {
            return Err(Error::Http { status: answer.status().as_u16(), body: answer.text().await.unwrap_or_default() });
        }
        Ok(answer.text().await?)
    }

    pub(crate) async fn fetch_bytes_auth(&self, segment: &SegRef, dev: &str, user: &str) -> Result<Vec<u8>> {
        self.fetch_bytes_auth_owned(segment.url.clone(), segment.range, dev, user).await
    }

    async fn fetch_bytes_auth_owned(&self, url: String, range: Option<(u64, u64)>, dev: &str, user: &str) -> Result<Vec<u8>> {
        let answer = self.authed(&url, dev, user, range).send().await?;
        if !answer.status().is_success() {
            return Err(Error::Http { status: answer.status().as_u16(), body: answer.text().await.unwrap_or_default() });
        }
        Ok(answer.bytes().await?.to_vec())
    }

    fn authed(&self, url: &str, dev: &str, user: &str, range: Option<(u64, u64)>) -> reqwest::RequestBuilder {
        let mut ask = self.http.get(url)
            .header("Authorization", format!("Bearer {dev}"))
            .header("Media-User-Token", user)
            .header("Cookie", format!("media-user-token={user}"))
            .header("Origin", HOME)
            .header("User-Agent", BROWSER);
        if let Some((offset, len)) = range {
            ask = ask.header("Range", format!("bytes={}-{}", offset, offset + len - 1));
        }
        ask
    }
}

pub(crate) fn resolve(base: &Url, reference: &str) -> Result<String> {
    base.join(reference).map(|url| url.to_string()).map_err(|error| Error::Data(error.to_string()))
}

/// `len@offset`, where an absent offset continues after the previous range.
pub(crate) fn byte_range(text: &str, next: u64) -> Option<(u64, u64)> {
    let text = text.trim();
    let (len, offset) = match text.split_once('@') {
        Some((len, offset)) => (len, offset.trim().parse().ok()?),
        None => (text, next),
    };
    Some((offset, len.trim().parse().ok()?))
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) fn decrypt_preview_sample(data: &[u8], iv: &[u8]) -> Result<Vec<u8>> {
    const PREVIEW_KEY: [u8; 16] = [0x32, 0xb8, 0xad, 0xe1, 0x76, 0x9e, 0x26, 0xb1, 0xff, 0xb8, 0x98, 0x63, 0x52, 0x79, 0x3f, 0xc6];
    crate::spotify::mp4::decrypt_cbcs_keyed(data, &PREVIEW_KEY, iv)
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) fn apple_sample_cdm_jobs(
    items: &[crate::spotify::mp4::CdmSampleInfo],
    usable: &[[u8; 16]],
) -> Result<Vec<Option<crate::spotify::native_cdm::CdmSampleTask>>> {
    use crate::spotify::native_cdm::CdmSampleTask;

    if usable.is_empty() {
        return Err(Error::Data("Apple Music's Widevine session has no usable key".into()));
    }
    let use_split = items.iter().any(|i| i.desc_index >= 2 && i.cbcs);
    let mut jobs = Vec::with_capacity(items.len());
    for item in items {
        if use_split && item.desc_index <= 1 {
            jobs.push(None);
        } else {
            let effective_kid = if usable.iter().any(|u| u == &item.key_id) { item.key_id } else { usable[0] };
            jobs.push(Some(CdmSampleTask {
                data: item.data.clone(),
                kid: effective_kid,
                iv: item.iv.clone(),
                subs: item.subs.clone(),
                cbcs: if item.cbcs { Some((item.pattern.0 as u32, item.pattern.1 as u32)) } else { None },
            }));
        }
    }
    Ok(jobs)
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
fn decrypt_apple_widevine_mp4(assembled: &[u8], cdm: &crate::spotify::native_cdm::NativeCdm, usable: &[[u8; 16]]) -> Result<Vec<u8>> {
    use crate::spotify::mp4::{CdmSampleInfo, decrypt_mp4_cdm_batch, decrypt_cbcs_keyed};
    const PREVIEW_KEY: [u8; 16] = [0x32, 0xb8, 0xad, 0xe1, 0x76, 0x9e, 0x26, 0xb1, 0xff, 0xb8, 0x98, 0x63, 0x52, 0x79, 0x3f, 0xc6];

    decrypt_mp4_cdm_batch(assembled, |items: Vec<CdmSampleInfo>| {
        let jobs = apple_sample_cdm_jobs(&items, usable)?;
        let mut cdm_indices = Vec::new();
        let mut cdm_tasks = Vec::new();
        let mut results: Vec<Vec<u8>> = vec![Vec::new(); items.len()];
        for (i, (item, job)) in items.into_iter().zip(jobs).enumerate() {
            match job {
                None => results[i] = decrypt_cbcs_keyed(&item.data, &PREVIEW_KEY, &item.iv)?,
                Some(task) => {
                    cdm_indices.push(i);
                    cdm_tasks.push(task);
                }
            }
        }
        let decrypted = if cdm_tasks.is_empty() { Vec::new() } else { cdm.decrypt_batch(cdm_tasks)? };
        for (i, bytes) in cdm_indices.into_iter().zip(decrypted) {
            results[i] = bytes;
        }
        Ok(results)
    })
}

pub(crate) fn is_prefetch(uri: &str) -> bool {
    if uri.contains("s1/e1") {
        return true;
    }
    let encoded = uri.rsplit(',').next().unwrap_or(uri);
    base64::engine::general_purpose::STANDARD.decode(encoded.trim())
        .map(|decoded| decoded.windows(5).any(|window| window == b"s1/e1"))
        .unwrap_or(false)
}

fn is_widevine_uri(uri: &str) -> bool {
    let lower = uri.to_lowercase();
    if lower.contains("com.widevine") || lower.contains("edef8ba9") {
        return true;
    }
    let encoded = uri.rsplit(',').next().unwrap_or(uri);
    base64::engine::general_purpose::STANDARD.decode(encoded.trim())
        .map(|decoded| decoded.windows(16).any(|window| window == WIDEVINE_SYSTEM))
        .unwrap_or(false)
}

pub(crate) fn quoted_attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let rest = &line[line.find(&needle)? + needle.len()..];
    rest.find('"').map(|end| &rest[..end])
}

/// The init segment, the segments in order, and the Widevine key URI where the playlist carries one.
fn parse_widevine_playlist(base: &str, text: &str) -> Result<WidevinePlaylist> {
    let base = Url::parse(base).map_err(|error| Error::Data(error.to_string()))?;
    let mut init: Option<SegRef> = None;
    let mut segments = Vec::new();
    let mut uri: Option<String> = None;
    let mut pending: Option<(u64, u64)> = None;
    let mut next_offset = 0u64;
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            let attrs = parse_attrs(rest);
            let Some(map_uri) = quoted_attr(line, "URI").or_else(|| attrs.get("URI").map(|v| v.trim_matches('"'))) else { continue };
            let range = attrs.get("BYTERANGE").and_then(|value| byte_range(value.trim_matches('"'), next_offset));
            if let Some((offset, len)) = range {
                next_offset = offset + len;
            }
            init = Some(SegRef { url: resolve(&base, map_uri.trim_matches('"'))?, range });
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            pending = byte_range(rest, next_offset);
            continue;
        }
        if line.starts_with("#EXT-X-KEY") || line.starts_with("#EXT-X-SESSION-KEY") {
            // A data URI carries a comma, which attribute splitting would cut in half.
            if let Some(found) = quoted_attr(line, "URI").map(str::to_owned) {
                let lower_line = line.to_lowercase();
                let data_pssh_or_kid = found.strip_prefix("data:").and_then(|r| r.split_once(',')).and_then(|(_, b64)| {
                    base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()
                }).is_some_and(|raw| raw.len() == 16 || raw.get(4..8) == Some(b"pssh"));
                let widevine_line = is_widevine_uri(&found) || lower_line.contains("edef8ba9") || lower_line.contains("widevine") || data_pssh_or_kid;
                if uri.is_none() && widevine_line && !is_prefetch(&found) {
                    uri = Some(found);
                }
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((offset, len)) = pending {
            next_offset = offset + len;
        }
        segments.push(SegRef { url: resolve(&base, line)?, range: pending.take() });
    }
    let init = init.ok_or_else(|| Error::Data("Apple Music's playlist has no init segment".into()))?;
    if segments.is_empty() {
        return Err(Error::Data("Apple Music's playlist has no segments".into()));
    }
    Ok(WidevinePlaylist { init, segments, uri })
}

#[cfg(target_os = "android")]
mod android_l3 {
    pub(crate) const PSSH_BOX_OVERHEAD: usize = 32;
    pub(crate) const WIDEVINE_SYSTEM_ID: [u8; 16] = [
        0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21, 0xed,
    ];

    pub(crate) fn pssh_box(raw: &[u8]) -> Vec<u8> {
        if raw.len() >= PSSH_BOX_OVERHEAD && raw.get(4..8) == Some(b"pssh") {
            return raw.to_vec();
        }
        let mut payload = Vec::new();
        if raw.len() == 16 && raw.first() != Some(&0x08) {
            payload.extend_from_slice(&[0x08, 0x01, 0x12, 0x10]);
            payload.extend_from_slice(raw);
        } else {
            payload.extend_from_slice(raw);
        }
        let size = (PSSH_BOX_OVERHEAD + payload.len()) as u32;
        let mut out = Vec::with_capacity(size as usize);
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(b"pssh");
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&WIDEVINE_SYSTEM_ID);
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&payload);
        out
    }
}

#[cfg(target_os = "android")]
unsafe extern "C" {
    fn musicDrmOpen(pssh: *const u8, pssh_len: usize, out: *mut u8, out_cap: usize) -> i64;
    fn musicDrmProvideLicense(license: *const u8, license_len: usize) -> i64;
    fn musicDrmBegin(out_path: *const std::ffi::c_char, sample_rate: i32, channels: i32, csd: *const u8, csd_len: usize) -> i64;
    fn musicDrmPush(packed: *const u8, packed_len: usize, count: usize, is_last: i32) -> i64;
    fn musicDrmEnd() -> i64;
    fn musicDrmAbort();
    fn musicDrmLastError(out: *mut u8, out_cap: usize) -> i64;
}

#[cfg(target_os = "android")]
fn drm_error() -> Error {
    let mut buf = vec![0u8; 2048];
    let n = unsafe { musicDrmLastError(buf.as_mut_ptr(), buf.len()) };
    let text = if n > 0 { String::from_utf8_lossy(&buf[..(n as usize).min(buf.len())]).into_owned() } else { "unknown error".into() };
    Error::Data(format!("Android Widevine L3: {text}"))
}

#[cfg(target_os = "android")]
fn drm_open_session(pssh: &[u8]) -> Result<Vec<u8>> {
    let mut challenge = vec![0u8; 65536];
    let n = unsafe { musicDrmOpen(pssh.as_ptr(), pssh.len(), challenge.as_mut_ptr(), challenge.len()) };
    if n < 0 {
        return Err(drm_error());
    }
    challenge.truncate(n as usize);
    Ok(challenge)
}

#[cfg(target_os = "android")]
fn drm_provide_license(license: &[u8]) -> Result<()> {
    if unsafe { musicDrmProvideLicense(license.as_ptr(), license.len()) } != 0 {
        return Err(drm_error());
    }
    Ok(())
}

#[cfg(target_os = "android")]
fn run_mediadrm_transcode(
    out_path: &std::path::Path,
    assembled: Vec<u8>,
    sample_rate: u32,
    channels: u16,
    csd: Vec<u8>,
    samples: Vec<crate::spotify::mp4::AacCdmSample>,
) -> Result<Vec<u8>> {
    let result = (|| -> Result<Vec<u8>> {
        let path_c = std::ffi::CString::new(out_path.to_string_lossy().as_bytes())
            .map_err(|error| Error::Data(error.to_string()))?;
        if unsafe { musicDrmBegin(path_c.as_ptr(), sample_rate as i32, channels as i32, csd.as_ptr(), csd.len()) } != 0 {
            return Err(drm_error());
        }
        for (index, chunk) in samples.chunks(64).enumerate() {
            let is_last = i32::from((index + 1) * 64 >= samples.len());
            let mut packed = Vec::with_capacity(chunk.len() * 4096);
            for sample in chunk {
                let bytes = assembled
                    .get(sample.start..sample.start + sample.len)
                    .ok_or_else(|| Error::Data("MP4 sample runs past the buffer".into()))?;
                packed.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                packed.extend_from_slice(&sample.iv);
                packed.extend_from_slice(&sample.kid);
                packed.extend_from_slice(&sample.pts_us.to_le_bytes());
                packed.extend_from_slice(&sample.crypto_mode.to_le_bytes());
                packed.extend_from_slice(&sample.crypt_blocks.to_le_bytes());
                packed.extend_from_slice(&sample.skip_blocks.to_le_bytes());
                packed.extend_from_slice(&(sample.clear.len() as u32).to_le_bytes());
                for (&clear, &enc) in sample.clear.iter().zip(&sample.enc) {
                    packed.extend_from_slice(&clear.to_le_bytes());
                    packed.extend_from_slice(&enc.to_le_bytes());
                }
                packed.extend_from_slice(bytes);
            }
            if unsafe { musicDrmPush(packed.as_ptr(), packed.len(), chunk.len(), is_last) } != 0 {
                return Err(drm_error());
            }
        }
        if unsafe { musicDrmEnd() } != 0 {
            return Err(drm_error());
        }
        std::fs::read(out_path).map_err(|error| Error::Data(format!("MediaDrm output could not be read: {error}")))
    })();
    if result.is_err() {
        unsafe { musicDrmAbort() };
    }
    let _ = std::fs::remove_file(out_path);
    result
}

#[cfg(target_os = "android")]
impl AppleMusic {
    pub(crate) async fn mediadrm_aac_fetched(&self, track: &Track) -> Result<Fetched> {
        static DRM_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _turn = DRM_LOCK.lock().await;

        let user = self.media_user_token();
        if user.is_empty() {
            return Err(Error::Auth("Sign in to Apple Music to download its songs".into()));
        }
        let mut dev = self.developer_token().await?;
        let (playlist, init_bytes) = self.resolve_widevine_playlist(track, &dev, &user).await?;
        let init_pssh = crate::spotify::mp4::widevine_pssh(&init_bytes);
        let from_uri = playlist.uri.as_deref().and_then(|u| {
            let encoded = u.strip_prefix("data:")?.split_once(',')?.1;
            let raw = base64::engine::general_purpose::STANDARD.decode(encoded.trim()).ok()?;
            Some(android_l3::pssh_box(&raw))
        });
        let pssh_box = from_uri.or_else(|| init_pssh.map(|raw| android_l3::pssh_box(&raw)))
            .ok_or_else(|| Error::Data("Apple Music's playlist has no Widevine PSSH".into()))?;
        let uri = playlist.uri.clone().filter(|u| u.starts_with("data:"))
            .unwrap_or_else(|| format!("data:text/plain;base64,{}", base64::engine::general_purpose::STANDARD.encode(&pssh_box)));

        let challenge = drm_open_session(&pssh_box)?;
        let mut retried = false;
        let license_raw = loop {
            let answer = self.http.post(LICENSE_URL)
                .header("Authorization", format!("Bearer {dev}"))
                .header("Cookie", format!("media-user-token={user}"))
                .header("Content-Type", "application/json")
                .header("Origin", HOME)
                .header("User-Agent", BROWSER)
                .json(&json!({
                    "challenge": base64::engine::general_purpose::STANDARD.encode(&challenge),
                    "key-system": "com.widevine.alpha",
                    "uri": uri,
                    "adamId": track.id,
                    "isLibrary": false,
                    "user-initiated": true,
                }))
                .send().await?;
            if answer.status().is_success() {
                let value: Value = answer.json().await.map_err(|e| Error::Data(e.to_string()))?;
                if value["errorCode"].as_i64().unwrap_or(0) != 0 {
                    return Err(Error::Data(format!("Apple Music refused the Widevine license (errorCode {})", value["errorCode"])));
                }
                let b64 = value["license"].as_str().ok_or_else(|| Error::Data("Apple Music's license answer holds no license".into()))?;
                break base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| Error::Data("Apple Music's license does not decode".into()))?;
            }
            let status = answer.status().as_u16();
            let body = answer.text().await.unwrap_or_default();
            if matches!(status, 401 | 403) && !retried {
                retried = true;
                *self.developer.lock().await = None;
                dev = self.developer_token().await?;
                continue;
            }
            return Err(Error::Http { status, body: body.chars().take(200).collect() });
        };
        drm_provide_license(&license_raw)?;

        let segments = self.fetch_segments_all(&playlist.segments, &dev, &user).await?;
        let mut assembled = init_bytes;
        for chunk in segments {
            assembled.extend(chunk);
        }
        let Some((sample_rate, channels, csd, samples)) = crate::spotify::mp4::aac_cdm_plan(&assembled)? else {
            return Err(Error::Data("Apple Music MP4 holds no protected samples".into()));
        };
        if samples.is_empty() || csd.is_empty() {
            return Err(Error::Data("Apple Music MP4 holds no AAC samples or audio config".into()));
        }

        let out_path = self.config.data_dir.join(format!("mediadrm-{:x}.m4a", fastrand::u64(..)));
        let read_path = out_path.clone();
        let bytes = tokio::task::spawn_blocking(move || {
            run_mediadrm_transcode(&read_path, assembled, sample_rate, channels, csd, samples)
        })
        .await
        .map_err(|error| Error::Data(error.to_string()))??;

        let details = self.track_details(&track.id).await.unwrap_or(Details { track: 0, disc: 1, year: 0 });
        Ok(Fetched { answer: bytes_response(bytes)?, file: "audio.m4a", details })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pssh_uri() -> String {
        // A pssh-shaped blob carrying the Widevine system id, so the URI is recognized by its bytes.
        let mut raw = vec![0u8; 12];
        raw.extend_from_slice(&WIDEVINE_SYSTEM);
        raw.extend_from_slice(b"the key ids");
        format!("data:text/plain;base64,{}", base64::engine::general_purpose::STANDARD.encode(&raw))
    }

    #[test]
    fn the_playlist_gives_up_init_ranges_and_the_widevine_key() {
        let uri = pssh_uri();
        let text = format!(
            "#EXTM3U\n#EXT-X-MAP:URI=\"track.mp4\",BYTERANGE=\"100@0\"\n\
             #EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://itunes.apple.com/P123/s1/e1\"\n\
             #EXT-X-BYTERANGE:900@100\nseg1.mp4\n\
             #EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"{uri}\"\n\
             #EXT-X-BYTERANGE:800@1000\nseg2.mp4\n"
        );
        let playlist = parse_widevine_playlist("https://example.com/a/b/media.m3u8", &text).unwrap();
        assert_eq!(playlist.init.url, "https://example.com/a/b/track.mp4");
        assert_eq!(playlist.init.range, Some((0, 100)));
        assert_eq!(playlist.segments.len(), 2);
        assert_eq!(playlist.segments[0].range, Some((100, 900)));
        assert_eq!(playlist.segments[1].range, Some((1000, 800)));
        assert_eq!(playlist.uri.as_deref(), Some(uri.as_str()));
    }

    #[test]
    fn a_preview_key_is_never_taken_for_the_widevine_key() {
        // The same Widevine-shaped URI, but carrying the preview marker inside its bytes.
        let mut raw = vec![0u8; 12];
        raw.extend_from_slice(&WIDEVINE_SYSTEM);
        raw.extend_from_slice(b"s1/e1 preview");
        let prefetch = format!("data:text/plain;base64,{}", base64::engine::general_purpose::STANDARD.encode(&raw));
        assert!(is_prefetch(&prefetch));
        let text = format!(
            "#EXTM3U\n#EXT-X-MAP:URI=\"track.mp4\"\n\
             #EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"{prefetch}\"\nseg.mp4\n"
        );
        let playlist = parse_widevine_playlist("https://example.com/media.m3u8", &text).unwrap();
        assert_eq!(playlist.uri, None);
    }

    #[test]
    fn ranges_without_an_offset_continue_after_the_previous_one() {
        assert_eq!(byte_range("50@17", 0), Some((17, 50)));
        assert_eq!(byte_range("50", 9), Some((9, 50)));
    }
}
