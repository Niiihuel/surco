//! Developer token from music.apple.com, as AppleMusicDecrypt scrapes from the site bundle.

use std::time::{Duration, Instant};

use crate::{BROWSER, Error, Result};

const HOME: &str = "https://music.apple.com";
const MAX_AGE: Duration = Duration::from_secs(12 * 3600);

pub(crate) struct DeveloperToken {
    value: String,
    seen: Instant,
}

impl DeveloperToken {
    pub(crate) async fn fresh(http: &reqwest::Client) -> Result<Self> {
        let home = http.get(HOME).header("User-Agent", BROWSER).send().await?.error_for_status()?.text().await?;
        let script = index_js(&home).ok_or_else(|| Error::Data("Apple Music did not say where its player is".into()))?;
        let bundle = http.get(&script).header("User-Agent", BROWSER).send().await?.error_for_status()?.text().await?;
        let token = catalog_token(&bundle).ok_or_else(|| Error::Data("Apple Music did not give a catalog token".into()))?;
        Ok(Self { value: token, seen: Instant::now() })
    }

    pub(crate) async fn get(http: &reqwest::Client, cache: &mut Option<Self>) -> Result<String> {
        let stale = cache.as_ref().is_none_or(|entry| entry.seen.elapsed() > MAX_AGE);
        if stale {
            *cache = Some(Self::fresh(http).await?);
        }
        Ok(cache.as_ref().expect("just set").value.clone())
    }
}

/// The hashed player bundle, not the stylesheet that shares the `index~` prefix.
fn index_js(home: &str) -> Option<String> {
    let mut rest = home;
    while let Some(at) = rest.find("/assets/index~") {
        let after = &rest[at + "/assets/index~".len()..];
        let name: String = after.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).collect();
        if name.ends_with(".js") {
            return Some(format!("{HOME}/assets/index~{name}"));
        }
        rest = &rest[at + 1..];
    }
    None
}

/// A JWT whose header and payload both begin with `eyJ` (`{"`). Splitting the bundle on `eyJ` would stop at the payload.
fn catalog_token(bundle: &str) -> Option<String> {
    let bytes = bundle.as_bytes();
    let mut i = 0;
    let mut fallback = None;
    while i + 20 < bytes.len() {
        if bytes[i..].starts_with(b"eyJ") {
            let start = i;
            i += 3;
            let mut dots = 0;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'=') {
                    i += 1;
                } else if c == b'.' {
                    dots += 1;
                    i += 1;
                } else {
                    break;
                }
            }
            if dots == 2 && i - start > 40 {
                let jwt = bundle[start..i].to_owned();
                // AMPWebPlay in the payload encodes with the letters WebPlay.
                if jwt.contains("WebPlay") {
                    return Some(jwt);
                }
                if fallback.is_none() {
                    fallback = Some(jwt);
                }
            }
        } else {
            i += 1;
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_player_script_and_the_whole_jwt() {
        let home = r#"<link href="/assets/index~BMg.css"><script src="/assets/index~CWTSFbAeD8.js">"#;
        assert_eq!(index_js(home).as_deref(), Some("https://music.apple.com/assets/index~CWTSFbAeD8.js"));
        // Header and payload both start with eyJ, as Apple's do.
        let bundle = r#"Ga="eyJ0eXAiOiJKV1QiLCJraWQiOiJXZWJQbGF5S2lkIn0.eyJpc3MiOiJBTVBXZWJQbGF5In0.sig_-"#;
        assert_eq!(
            catalog_token(bundle).as_deref(),
            Some("eyJ0eXAiOiJKV1QiLCJraWQiOiJXZWJQbGF5S2lkIn0.eyJpc3MiOiJBTVBXZWJQbGF5In0.sig_-")
        );
        assert!(catalog_token("no token here").is_none());
    }
}
