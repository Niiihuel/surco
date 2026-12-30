//! Offline Apple Music: Widevine AAC in `widevine_dl`, else wrapper m3u8 → HLS → CDN → Temari + fMP4 batch rip.

use reqwest::Response;

use super::decrypt::Decryptor;
use super::hls::{self, Codec, M3U8Info, PREFETCH_KEY};
use super::wrapper::Wrapper;
use super::{parse_init, parse_next_fragment, patch_mvhd_times, rebuild_fragment_bytes, AppleMusic};
use crate::downloads::Details;
use crate::models::Track;
use crate::parse::{list, text};
use crate::service::Quality;
use crate::{Error, Result};

pub(crate) struct Fetched {
    pub answer: Response,
    pub file: &'static str,
    pub details: Details,
}

impl AppleMusic {
    pub(crate) async fn download_track(&self, track: &Track, quality: Quality) -> Result<Fetched> {
        // AAC first via Widevine (the system CDM on desktop needs no `.wvd`). Only Lossless tries a
        // running wrapper daemon for ALAC before falling back to AAC.
        let mut reasons = Vec::new();
        if quality == Quality::Lossless {
            match self.wrapper_download(track, quality).await {
                Ok(fetched) => return Ok(fetched),
                Err(error) => reasons.push(format!("wrapper ALAC: {error}")),
            }
        }
        #[cfg(target_os = "android")]
        match self.mediadrm_aac_fetched(track).await {
            Ok(fetched) => return Ok(fetched),
            Err(error) => {
                log::warn!("Apple Music MediaDrm L3 download failed for {}: {error}", track.id);
                reasons.push(format!("MediaDrm L3: {error}"));
            }
        }
        match self.widevine_aac_fetched(track).await {
            Ok(fetched) => return Ok(fetched),
            Err(error) => {
                log::warn!("Apple Music AAC Widevine did not come for {}: {error}", track.id);
                reasons.push(format!("Widevine AAC: {error}"));
            }
        }
        match self.wrapper_download(track, Quality::High).await {
            Ok(fetched) => return Ok(fetched),
            Err(error) => reasons.push(format!("wrapper: {error}")),
        }
        Err(Error::Data(format!("Apple Music could not download this song. {}", reasons.join(" | "))))
    }

    async fn wrapper_download(&self, track: &Track, quality: Quality) -> Result<Fetched> {
        let (host, secure) = self.wrapper_config();
        let wrapper = Wrapper::new(self.http.clone(), &host, secure)?;
        wrapper.ping().await.map_err(|error| match error {
            Error::Data(message) if message.contains("no Apple Music login") => {
                Error::Data("wrapper-lite is running but has no Apple Music login. Run wrapper-lite --login and start it again.".into())
            }
            _ => Error::Data(format!(
                "Apple Music ALAC downloads need wrapper-lite running on {host} (or a Widevine device file for AAC). Start it and try again."
            )),
        })?;
        let decryptor = Decryptor::new(wrapper.clone());
        let m3u8_url = self.resolve_m3u8(&wrapper, &track.id).await?;
        // The quality picker is hidden for Apple Music, so High still asks for ALAC, as AppleMusicDecrypt does.
        let codec = Codec::from_quality(quality);
        let info = hls::extract_media(&self.http, &m3u8_url, codec).await?;
        let bytes = self.rip_batch(&decryptor, &track.id, &info).await?;
        let details = self.track_details(&track.id).await.unwrap_or(Details { track: 0, disc: 1, year: 0 });
        let answer = bytes_response(bytes)?;
        Ok(Fetched { answer, file: "audio.m4a", details })
    }

    fn wrapper_config(&self) -> (String, bool) {
        self.store.read(|saved| {
            let host = if saved.apple_wrapper.trim().is_empty() {
                "127.0.0.1:12340".into()
            } else {
                saved.apple_wrapper.clone()
            };
            (host, saved.apple_wrapper_secure)
        })
    }

    async fn resolve_m3u8(&self, wrapper: &Wrapper, adam_id: &str) -> Result<String> {
        if let Ok(url) = wrapper.m3u8(adam_id).await {
            return Ok(url);
        }
        let path = format!("songs/{adam_id}");
        let page = self
            .catalog_get(
                &path,
                &[("extend", "extendedAssetUrls"), ("include", "albums")],
            )
            .await?;
        let song = list(&page["data"]).into_iter().find(|node| text(&node["id"]).as_deref() == Some(adam_id));
        let enhanced = song
            .and_then(|node| node["attributes"]["extendedAssetUrls"]["enhancedHls"].as_str())
            .filter(|url| !url.is_empty())
            .map(str::to_owned);
        enhanced.ok_or_else(|| Error::Data("Apple Music has no download URL for this song".into()))
    }

    pub(crate) async fn track_details(&self, adam_id: &str) -> Result<Details> {
        let page = self.catalog_get(&format!("songs/{adam_id}"), &[("include", "albums")]).await?;
        let song = list(&page["data"]).into_iter().next().ok_or_else(|| Error::Data("song not found".into()))?;
        let attrs = &song["attributes"];
        let albums = list(&song["relationships"]["albums"]["data"]);
        let album_attrs = albums.first().map(|album| &album["attributes"]);
        let year = album_attrs
            .and_then(|a| text(&a["releaseDate"]))
            .and_then(|day| day.get(..4)?.parse().ok())
            .unwrap_or(0);
        let track = attrs["trackNumber"].as_u64().unwrap_or(0) as u32;
        let disc = attrs["discNumber"].as_u64().unwrap_or(1).max(1) as u32;
        Ok(Details { track, disc, year })
    }

    async fn rip_batch(&self, decryptor: &Decryptor, adam_id: &str, info: &M3U8Info) -> Result<Vec<u8>> {
        let mut headers = reqwest::header::HeaderMap::new();
        if let (Some(start), Some(len)) = (info.range_start, info.range_length) {
            headers.insert(reqwest::header::RANGE, format!("bytes={start}-{}", start + len - 1).parse().unwrap());
        }
        let mut ask = self.http.get(&info.uri);
        if !headers.is_empty() {
            ask = ask.headers(headers);
        }
        let raw = ask.timeout(std::time::Duration::from_secs(120)).send().await?.error_for_status()?.bytes().await?;
        let raw = raw.as_ref();

        let Some((init, mut offset)) = parse_init(raw, 0).map_err(|error| Error::Data(error.0))? else {
            return Err(Error::Data("Apple Music file has no init segment".into()));
        };
        let mut out = patch_mvhd_times(&init.output_init, init.creation_time, init.modification_time)
            .map_err(|error| Error::Data(error.0))?;
        let mut seq = 0usize;
        loop {
            let Some((frag, next)) = parse_next_fragment(raw, offset, seq).map_err(|error| Error::Data(error.0))? else {
                break;
            };
            offset = next;
            let key_uri = info.segment_keys.get(seq).map(String::as_str).unwrap_or(PREFETCH_KEY);
            let mut decrypted = Vec::new();
            for spec in &frag.samples {
                let end = spec.offset.saturating_add(spec.length);
                let payload = frag.mdat_payload.get(spec.offset..end).ok_or_else(|| Error::Data("bad sample bounds".into()))?;
                let plain = decryptor.decrypt_sample(adam_id, key_uri, payload).await?;
                decrypted.extend(plain);
            }
            out.extend(rebuild_fragment_bytes(&frag, &decrypted));
            seq += 1;
        }
        Ok(out)
    }
}

pub(crate) fn bytes_response(body: Vec<u8>) -> Result<Response> {
    let len = body.len();
  let response = http::Response::builder()
        .status(200)
        .header(http::header::CONTENT_LENGTH, len)
        .body(body)
        .map_err(|error| Error::Data(error.to_string()))?;
    Ok(Response::from(response))
}