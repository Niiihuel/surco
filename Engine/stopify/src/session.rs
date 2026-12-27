//! The web player's way in: a code from its secrets and Spotify's clock, traded for two tokens.
//! With the account's `sp_dc` cookie the tokens are the account's; without it, anonymous.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::{BROWSER, Error, Result, now_ms};

/// Where the secrets the web player's code is built from are kept, by version.
const SECRETS: &str = "https://raw.githubusercontent.com/xyloflake/spot-secrets-go/main/secrets/secretDict.json";

#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub access: String,
    pub client: String,
    pub expires_ms: u64,
    pub anonymous: bool,
}

impl Session {
    /// Still good for at least another minute.
    pub fn fresh(&self) -> bool {
        now_ms() + 60_000 < self.expires_ms
    }
}

/// `cookies` get the values Spotify renews, as a browser's would.
pub async fn create(http: &reqwest::Client, cookies: &mut String, device_id: &str) -> Result<Session> {
    let secrets: Value = http.get(SECRETS).send().await?.error_for_status()?.json().await?;
    let (version, secret) = secrets
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(version, secret)| Some((version.parse::<u32>().ok()?, secret.as_array()?)))
        .max_by_key(|(version, _)| *version)
        .ok_or_else(|| Error::Data("no Spotify secret".into()))?;
    // Each number of the secret turned by its place, so the key is the same one the player uses.
    let key: String = secret
        .iter()
        .enumerate()
        .filter_map(|(place, number)| Some((number.as_u64()? ^ (place as u64 % 33 + 9)).to_string()))
        .collect();
    // The code follows Spotify's clock, which a wrong clock on this machine does not change.
    let front = http.get("https://open.spotify.com/").header("User-Agent", BROWSER).send().await?;
    let now = front
        .headers()
        .get("date")
        .and_then(|date| chrono::DateTime::parse_from_rfc2822(date.to_str().ok()?).ok())
        .map_or_else(|| now_ms() / 1000, |date| date.timestamp() as u64);
    let code = totp(key.as_bytes(), now);

    let (sp_dc, sp_key) = (cookie(cookies, "sp_dc"), cookie(cookies, "sp_key"));
    let mut request = http
        .get("https://open.spotify.com/api/token")
        .query(&[("reason", "transport"), ("productType", "web-player"), ("totp", &code), ("totpServer", &code), ("totpVer", &version.to_string())])
        .header("User-Agent", BROWSER)
        .header("Referer", "https://open.spotify.com/");
    if let Some(sp_dc) = sp_dc {
        let sp_key = sp_key.map(|value| format!("; sp_key={value}")).unwrap_or_default();
        request = request.header("Cookie", format!("sp_dc={sp_dc}{sp_key}"));
    }
    let signed = sp_dc.is_some();
    let response = request.send().await?;
    if signed && response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(ended());
    }
    if !response.status().is_success() {
        // Not `Auth`: Spotify may be busy, and the login is still good.
        return Err(Error::Http { status: response.status().as_u16(), body: "Spotify gave no token".into() });
    }
    let renewed: Vec<String> = response.headers().get_all("set-cookie").iter().filter_map(|value| Some(value.to_str().ok()?.to_owned())).collect();
    let token: Value = response.json().await?;
    let access = token["accessToken"].as_str().ok_or_else(|| Error::Data("Spotify sent no token".into()))?;
    let anonymous = token["isAnonymous"].as_bool().unwrap_or(false);
    if anonymous && signed {
        return Err(ended());
    }
    if signed {
        renew(cookies, &renewed);
    }

    let body = json!({ "client_data": { "client_version": crate::APP_VERSION, "client_id": token["clientId"], "js_sdk_data": {
        "device_brand": "unknown", "device_model": "unknown", "os": "macos", "os_version": "10.15.7",
        "device_id": device_id, "device_type": "computer" } } });
    let granted: Value = http
        .post("https://clienttoken.spotify.com/v1/clienttoken")
        .header("User-Agent", BROWSER)
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let client = granted["granted_token"]["token"].as_str().ok_or_else(|| Error::Data("Spotify refused the client token".into()))?;
    Ok(Session {
        access: access.to_owned(),
        client: client.to_owned(),
        expires_ms: token["accessTokenExpirationTimestampMs"].as_u64().unwrap_or(0),
        anonymous,
    })
}

fn ended() -> Error {
    Error::Auth("Spotify ended this login. Sign in again.".into())
}

/// Takes the new values of the login's cookies out of `Set-Cookie` headers. One that deletes a cookie changes nothing.
fn renew(cookies: &mut String, headers: &[String]) {
    for header in headers {
        let Some((name @ ("sp_dc" | "sp_key"), value)) = header.split(';').next().and_then(|pair| pair.trim().split_once('=')) else { continue };
        if value.len() < 20 || cookie(cookies, name) == Some(value) {
            continue;
        }
        let kept = cookies.split(';').map(str::trim).filter(|pair| !pair.is_empty() && pair.split('=').next() != Some(name));
        *cookies = kept.chain([format!("{name}={value}").as_str()]).collect::<Vec<_>>().join("; ");
    }
}

pub fn cookie<'a>(cookies: &'a str, name: &str) -> Option<&'a str> {
    cookies
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, value)| *key == name && !value.is_empty())
        .map(|(_, value)| value)
}

/// Reads what people paste: a bare `sp_dc` value, a `cookies.txt` export, or `name=value` pairs.
/// Gives back a `Cookie` header, or nothing when there is no usable `sp_dc` in it.
pub fn parse_cookies(input: &str) -> Option<String> {
    let input = input.trim();
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    if !input.contains(['=', '\t', '\n', ';', ' ']) {
        pairs.push(("sp_dc", input));
    } else {
        for line in input.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
            let columns: Vec<&str> = line.split('\t').collect();
            if columns.len() >= 7 {
                pairs.push((columns[5].trim(), columns[6].trim()));
            } else {
                pairs.extend(line.split(';').filter_map(|pair| pair.trim().split_once('=')).map(|(key, value)| (key.trim(), value.trim())));
            }
        }
    }
    let header = pairs.iter().filter(|(_, value)| !value.is_empty()).map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join("; ");
    // It goes into an HTTP header, so anything that is not plain text is refused here.
    let plain = header.bytes().all(|byte| (0x20..0x7f).contains(&byte));
    (plain && cookie(&header, "sp_dc").is_some_and(|value| value.len() >= 20)).then_some(header)
}

/// The six digits a secret and a moment make: RFC 6238's, with SHA-1 and steps of thirty seconds.
fn totp(key: &[u8], seconds: u64) -> String {
    // HMAC, by hand: the key over a block, turned one way inside the hash and another outside it.
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        block[..20].copy_from_slice(&Sha1::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha1::new().chain_update(block.map(|byte| byte ^ 0x36)).chain_update((seconds / 30).to_be_bytes()).finalize();
    let hash = Sha1::new().chain_update(block.map(|byte| byte ^ 0x5c)).chain_update(inner).finalize();
    let at = usize::from(hash[19] & 0xf);
    let number = u32::from_be_bytes([hash[at] & 0x7f, hash[at + 1], hash[at + 2], hash[at + 3]]);
    format!("{:06}", number % 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_matches_rfc_6238_vectors() {
        assert_eq!(totp(b"12345678901234567890", 59), "287082");
        assert_eq!(totp(b"12345678901234567890", 1_111_111_109), "081804");
        assert_eq!(totp(&[b'k'; 80], 59).len(), 6);
    }

    #[test]
    fn renewed_cookies_replace_the_old_and_a_deleted_one_stays() {
        let (old, new) = ("AQBold56789abcdefghij", "AQBnew56789abcdefghij");
        let mut cookies = format!("sp_t=1; sp_dc={old}; sp_key=k");
        renew(&mut cookies, &["sp_dc=; Max-Age=0".into(), "sp_dc=deleted; Max-Age=0".into(), "sp_landing=https%3A%2F%2Fopen.spotify.com".into()]);
        assert_eq!(cookies, format!("sp_t=1; sp_dc={old}; sp_key=k"));
        renew(&mut cookies, &[format!("sp_dc={new}; Path=/; HttpOnly")]);
        assert_eq!(cookies, format!("sp_t=1; sp_key=k; sp_dc={new}"));
    }

    #[test]
    fn cookies_are_read_from_every_shape_people_paste() {
        let dc = "AQB0123456789abcdefghij";
        assert_eq!(parse_cookies(dc), Some(format!("sp_dc={dc}")));
        assert_eq!(parse_cookies(&format!(" sp_t=1; sp_dc={dc} ;sp_key=k")), Some(format!("sp_t=1; sp_dc={dc}; sp_key=k")));
        let netscape = format!("# Netscape\n.spotify.com\tTRUE\t/\tFALSE\t1780000000\tsp_dc\t{dc}\n.spotify.com\tTRUE\t/\tFALSE\t1780000000\tsp_key\tk");
        assert_eq!(parse_cookies(&netscape), Some(format!("sp_dc={dc}; sp_key=k")));
        assert_eq!(parse_cookies("sp_t=1; sp_key=k"), None);
        assert_eq!(parse_cookies("sp_dc=short"), None);
        assert_eq!(parse_cookies(&format!("sp_dc={dc}\u{7f}")), None);
    }
}
