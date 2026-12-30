//! Desktop OAuth, the way librespot and zotify obtain a token that login5 still accepts.
//!
//! Since August 2026 a token of the web player can still enter the access point, but login5
//! answers `INVALID_CREDENTIALS`. The desktop client id is the one that still works.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::{Error, Result};

/// Spotify's desktop client, the same id librespot uses on Linux, macOS and Windows.
const CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
const REDIRECT: &str = "http://127.0.0.1:5588/login";
const PORT: u16 = 5588;
const CLOSED: &str = "The window closed before Spotify allowed downloads.";
const BUSY: &str = "Spotify's download login could not listen on this computer.";

/// A desktop token from the account's `sp_dc` cookie alone when Spotify still accepts it, and in a
/// browser window when it does not.
pub(crate) async fn desktop_token_with_cookies(cookies: &str) -> Result<String> {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)).await {
        Ok(listener) => listener,
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await.map_err(|_| Error::Network(BUSY.into()))?,
    };
    let port = listener.local_addr().map_err(|error| Error::Network(error.to_string()))?.port();
    let redirect_uri = if port == PORT { REDIRECT.to_owned() } else { format!("http://127.0.0.1:{port}/login") };
    let verifier = URL_SAFE_NO_PAD.encode(rand_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = URL_SAFE_NO_PAD.encode(rand_bytes());
    let url = format!(
        "https://accounts.spotify.com/authorize?client_id={CLIENT_ID}&response_type=code&redirect_uri={}&code_challenge_method=S256&code_challenge={challenge}&scope=streaming&state={state}",
        urlencoding(&redirect_uri)
    );

    if let Some(sp_dc) = extract_sp_dc(cookies) {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build()?;
        if let Ok(answer) = client.get(&url).header("Cookie", format!("sp_dc={sp_dc}")).header("User-Agent", crate::BROWSER).send().await
            && answer.status().is_redirection()
            && let Some(location) = answer.headers().get(reqwest::header::LOCATION).and_then(|value| value.to_str().ok())
            && let Some(code) = code_from_redirect(location, &redirect_uri, &state)
        {
            return exchange(&code, &verifier, &redirect_uri).await;
        }
    }

    open_browser(&url)?;
    let code = tokio::time::timeout(Duration::from_secs(180), wait_for_code(listener, &state))
        .await
        .map_err(|_| Error::Auth(CLOSED.into()))??;
    exchange(&code, &verifier, &redirect_uri).await
}

fn extract_sp_dc(cookies: &str) -> Option<&str> {
    cookies.split(';').map(str::trim).find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name.trim() == "sp_dc" && !value.trim().is_empty()).then(|| value.trim())
    })
}

fn code_from_redirect(location: &str, redirect_uri: &str, expected_state: &str) -> Option<String> {
    let rest = location.strip_prefix(redirect_uri)?;
    let query = rest.strip_prefix('?')?.split('#').next().unwrap_or("");
    let mut code = None;
    let mut state = None;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("code", value)) => code = Some(percent_decode(value)),
            Some(("state", value)) => state = Some(percent_decode(value)),
            _ => {}
        }
    }
    if state.is_some_and(|returned| returned != expected_state) {
        return None;
    }
    code.filter(|code| !code.is_empty())
}

fn rand_bytes() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    for chunk in bytes.chunks_mut(8) {
        chunk.copy_from_slice(&fastrand::u64(..).to_ne_bytes());
    }
    bytes
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn urlencoding(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn open_browser(_url: &str) -> Result<()> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Some(program) = crate::chromium::find() {
        if std::process::Command::new(program)
            .args(["--new-window", _url])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "windows")]
    let program = "explorer.exe";
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return Err(Error::Data("Install Chromium or Chrome to download Spotify songs".into()));
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        std::process::Command::new(program)
            .arg(_url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|error| Error::Data(error.to_string()))?;
        Ok(())
    }
}

async fn wait_for_code(listener: TcpListener, expected_state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|error| Error::Network(error.to_string()))?;
        let mut buf = vec![0u8; 4096];
        let n = stream.read(&mut buf).await.map_err(|error| Error::Network(error.to_string()))?;
        let request = String::from_utf8_lossy(&buf[..n]);
        let Some(line) = request.lines().next() else { continue };
        let Some(path) = line.split_whitespace().nth(1) else { continue };
        let query = path.split_once('?').map(|(_, query)| query).unwrap_or("");
        let mut code = None;
        let mut state = None;
        let mut error = None;
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("code", value)) => code = Some(percent_decode(value)),
                Some(("state", value)) => state = Some(percent_decode(value)),
                Some(("error", value)) => error = Some(percent_decode(value)),
                _ => {}
            }
        }
        if state.is_some_and(|returned| returned != expected_state) {
            let response = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            continue;
        }
        let body = if code.is_some() {
            "Surco already has Spotify's permission. You can close this window."
        } else {
            "Spotify did not allow downloads. You can close this window."
        };
        let response = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let _ = stream.write_all(response.as_bytes()).await;
        if let Some(code) = code {
            return Ok(code);
        }
        if error.is_some() {
            return Err(Error::Auth(CLOSED.into()));
        }
    }
}

async fn exchange(code: &str, verifier: &str, redirect_uri: &str) -> Result<String> {
    let body = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={CLIENT_ID}&code_verifier={verifier}",
        urlencoding(code),
        urlencoding(redirect_uri)
    );
    let answer: serde_json::Value = reqwest::Client::new()
        .post("https://accounts.spotify.com/api/token")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    answer["access_token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::Auth("Spotify gave no download token".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sp_dc_is_read_from_bare_or_full_cookie_strings() {
        assert_eq!(extract_sp_dc("sp_dc=abc123"), Some("abc123"));
        assert_eq!(extract_sp_dc("sp_key=x; sp_dc=xyz%2F99 ; sp_t=1"), Some("xyz%2F99"));
        assert_eq!(extract_sp_dc("sp_dc=; sp_key=x"), None);
        assert_eq!(extract_sp_dc(""), None);
        assert_eq!(extract_sp_dc("not_sp_dc=abc"), None);
    }

    #[test]
    fn percent_encoding_and_decoding_round_trip() {
        assert_eq!(urlencoding("http://127.0.0.1:5588/login"), "http%3A%2F%2F127.0.0.1%3A5588%2Flogin");
        assert_eq!(percent_decode("a%2Fb%3D%2B+c%2G"), "a/b=+ c%2G");
        assert_eq!(percent_decode(&urlencoding("código 100%+/=~")), "código 100%+/=~");
    }

    #[test]
    fn redirect_codes_require_matching_uri_and_state() {
        let redirect = "http://127.0.0.1:1234/login";
        assert_eq!(code_from_redirect("http://127.0.0.1:1234/login?code=a%2Fb%2Bc&state=st", redirect, "st").as_deref(), Some("a/b+c"));
        assert_eq!(code_from_redirect("http://127.0.0.1:1234/login?state=st&code=xyz", redirect, "st").as_deref(), Some("xyz"));
        assert_eq!(code_from_redirect("http://127.0.0.1:1234/login?code=xyz", redirect, "st").as_deref(), Some("xyz"));
        assert!(code_from_redirect("http://127.0.0.1:1234/login?code=xyz&state=evil", redirect, "st").is_none());
        assert!(code_from_redirect("http://127.0.0.1:5588/login?code=xyz&state=st", redirect, "st").is_none());
        assert!(code_from_redirect("http://127.0.0.1:1234/login?error=access_denied&state=st", redirect, "st").is_none());
        assert!(code_from_redirect("http://127.0.0.1:1234/login?code=&state=st", redirect, "st").is_none());
    }
}
