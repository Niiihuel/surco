//! The web player's way in: a code from its secrets and its clock, traded for two tokens.

use serde_json::{json, Value};

use crate::{Result, BROWSER};

/// Where the secrets the web player's code is built from are kept, by version.
const SECRETS: &str = "https://raw.githubusercontent.com/xyloflake/spot-secrets-go/main/secrets/secretDict.json";

/// Tokens a player holds for an hour or so; a query sent as one dies is refused, so this asks for more early.
#[derive(Clone)]
pub struct Session {
    pub access: String,
    pub client: String,
    expires_ms: u64,
}

impl Session {
    /// Still good for at least another minute.
    pub fn fresh(&self) -> bool {
        now_ms() + 60_000 < self.expires_ms
    }
}

/// A new session: the code made from the secrets and Spotify's clock, then the two tokens.
pub async fn create(http: &reqwest::Client) -> Result<Session> {
    let secrets: Value = http.get(SECRETS).header("User-Agent", BROWSER).send().await?.json().await?;
    let (version, secret) = secrets
        .as_object()
        .ok_or("Spotify secrets not readable")?
        .iter()
        .filter_map(|(version, secret)| Some((version.parse::<u32>().ok()?, secret)))
        .max_by_key(|(version, _)| *version)
        .ok_or("no Spotify secret version")?;
    // Each number of the secret turned by its place, so the key is the same one the player uses.
    let key: String = secret
        .as_array()
        .ok_or("Spotify secret not readable")?
        .iter()
        .enumerate()
        .filter_map(|(place, number)| Some((number.as_u64()? ^ (place as u64 % 33 + 9)).to_string()))
        .collect();
    // The code follows Spotify's clock, which a wrong clock on this machine does not change.
    let front = http.get("https://open.spotify.com/").header("User-Agent", BROWSER).send().await?;
    let theirs = front
        .headers()
        .get("date")
        .and_then(|date| chrono::DateTime::parse_from_rfc2822(date.to_str().ok()?).ok());
    let now = theirs.map_or_else(|| chrono::Utc::now().timestamp(), |date| date.timestamp()) as u64;
    let code = totp(key.as_bytes(), now);
    let token: Value = http
        .get(format!("https://open.spotify.com/api/token?reason=init&productType=web-player&totp={code}&totpServer={code}&totpVer={version}"))
        .header("User-Agent", BROWSER)
        .header("Referer", "https://open.spotify.com/")
        .send()
        .await?
        .json()
        .await?;
    let access = token["accessToken"].as_str().ok_or("Spotify refused the token request")?.to_owned();
    let client_id = token["clientId"].as_str().ok_or("Spotify sent no client id")?;
    let body = json!({ "client_data": { "client_version": "1.2.99", "client_id": client_id, "js_sdk_data": {
        "device_brand": "unknown", "device_model": "unknown", "os": "windows", "os_version": "NT 10.0",
        "device_id": format!("{:032x}", fastrand::u128(..)), "device_type": "computer" } } });
    let granted: Value = http
        .post("https://clienttoken.spotify.com/v1/clienttoken")
        .header("User-Agent", BROWSER)
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await?
        .json()
        .await?;
    let client = granted["granted_token"]["token"].as_str().ok_or("Spotify refused the client token")?.to_owned();
    let expires_ms = token["accessTokenExpirationTimestampMs"].as_u64().unwrap_or(0);
    Ok(Session { access, client, expires_ms })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

/// The six digits a secret and a moment make: RFC 6238's, with SHA-1 and steps of thirty seconds.
fn totp(key: &[u8], seconds: u64) -> String {
    use sha1::{Digest, Sha1};
    // HMAC, by hand: the key over a block, turned one way inside the hash and another outside it.
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        block[..20].copy_from_slice(&Sha1::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha1::new()
        .chain_update(block.map(|byte| byte ^ 0x36))
        .chain_update((seconds / 30).to_be_bytes())
        .finalize();
    let hash = Sha1::new()
        .chain_update(block.map(|byte| byte ^ 0x5c))
        .chain_update(inner)
        .finalize();
    let at = usize::from(hash[19] & 0xf);
    let number = u32::from_be_bytes([hash[at] & 0x7f, hash[at + 1], hash[at + 2], hash[at + 3]]);
    format!("{:06}", number % 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::totp;

    #[test]
    fn totp_matches_rfc_6238_vectors() {
        assert_eq!(totp(b"12345678901234567890", 59), "287082");
        assert_eq!(totp(b"12345678901234567890", 1_111_111_109), "081804");
        assert_eq!(totp(&[b'k'; 80], 59).len(), 6);
    }
}
