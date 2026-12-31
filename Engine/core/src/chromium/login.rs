//! The own sign-in page of Deezer or of Spotify in a browser window, as the phones have it in a web view.
//!
//! The window is a plain one. With a debugging port a browser tells every page it is automated, and
//! Google refuses to sign in there, so its cookies are read after it closes.
//!
//! The browser stays until the user signs out, for the next time: it is not a new one for either, and Google may still know
//! the user. Only the login is taken out of it, or the next window would close at once with that one.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_tungstenite::tungstenite::Message;

use crate::{Engine, Error, Result, Service};

/// What each service has for whoever signs in.
struct Door {
    page: &'static str,
    /// Where [`Door::page`] sends once somebody signed in, with [`BACK`] if it takes a place to send to.
    player: &'static [u8],
    /// Whether the first page of the player says it too, in any language.
    home: bool,
    domain: &'static str,
    /// The cookies that the engine needs, of which the first is the login.
    cookies: &'static [&'static str],
    /// What the browser saves once it has it. With its host, which goes before it: the name alone is too short to be only that.
    saved: &'static [u8],
}

const DEEZER: Door = Door {
    // Deezer refuses this page with anything after it, such as where to send back to: then it sends to its first page.
    page: "https://account.deezer.com/en/login/",
    player: b"https://www.deezer.com/",
    home: true,
    domain: ".deezer.com",
    cookies: &["arl"],
    saved: b".deezer.comarl",
};
const SPOTIFY: Door = Door {
    page: "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F%3Ffrom%3Dsign-in",
    player: b"https://open.spotify.com/",
    home: false,
    domain: ".spotify.com",
    cookies: &["sp_dc", "sp_key", "sp_t"],
    saved: b".spotify.comsp_dc",
};
const APPLE: Door = Door {
    page: "https://music.apple.com/browse",
    player: b"https://music.apple.com/",
    home: true,
    domain: ".apple.com",
    cookies: &["media-user-token"],
    saved: b".apple.commedia-user-token",
};
const BACK: &[u8] = b"from=sign-in";

#[allow(unreachable_patterns)]
fn door(service: Service) -> &'static Door {
    match service {
        Service::Deezer => &DEEZER,
        Service::Spotify => &SPOTIFY,
        Service::AppleMusic => &APPLE,
        _ => &DEEZER,
    }
}

/// Where the browser writes, some seconds later, the pages that are open. In Windows nobody else can read that while it is,
/// but its history can be, which takes some more.
const VISITED: &str = if cfg!(windows) { "Default/History" } else { "Default/Sessions" };
/// Where the browser saves its cookies, up to half a minute after it gets them. Windows has the second.
const SAVED: [&str; 2] = ["Default/Cookies", "Default/Network/Cookies"];

/// The browser that is asked for the cookies opens that page again, by [`KEEP`]. With a network the page would get new
/// ones for itself, and those already read could stop being good.
const ALONE: &str = "--host-resolver-rules=MAP * ~NOTFOUND";

/// Without it a browser forgets, when it opens again, the cookies that last one session.
const KEEP: &str = "--restore-last-session";

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// How long a browser of Windows takes at most to open again by itself.
#[cfg(windows)]
const AGAIN: Duration = Duration::from_secs(10);

struct Browser {
    child: Child,
    #[cfg(windows)]
    profile: std::path::PathBuf,
    #[cfg(windows)]
    opened: Instant,
}

impl Browser {
    fn open(profile: &Path, args: &[&str]) -> Result<Self> {
        let program = super::find().ok_or_else(|| Error::Data("install Chromium or Chrome to sign in".into()))?;
        let mut folder = std::ffi::OsString::from("--user-data-dir=");
        folder.push(profile);
        let mut command = Command::new(program);
        command.arg(folder).args(["--no-first-run", "--no-default-browser-check", "--password-store=basic"]).args(args);
        Ok(Self {
            child: command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?,
            #[cfg(windows)]
            profile: std::path::absolute(profile)?,
            #[cfg(windows)]
            opened: Instant::now(),
        })
    }

    /// Whether it is still there. In Windows the one that was started can end at once and leave another in its place: as an
    /// administrator, with an update that waited for it, or with one that already had this profile.
    fn runs(&mut self) -> Result<bool> {
        let child = self.child.try_wait()?.is_none();
        #[cfg(windows)]
        let child = child || owner(&self.profile).is_some();
        Ok(child)
    }

    /// The same for the window of the user, who takes longer than the browser to open again.
    fn stays(&mut self) -> Result<bool> {
        let runs = self.runs()?;
        #[cfg(windows)]
        let runs = runs || self.opened.elapsed() < AGAIN;
        Ok(runs)
    }

    /// Asks it to close as the user would, so it saves its cookies. Another signal ends it before it does.
    async fn close(&mut self) -> Result<()> {
        #[cfg(unix)]
        Command::new("kill").args(["-INT", &self.child.id().to_string()]).output()?;
        #[cfg(windows)]
        end(owner(&self.profile).unwrap_or(self.child.id()));
        self.gone().await
    }

    /// Waits for it, but not for long.
    async fn gone(&mut self) -> Result<()> {
        for _ in 0..100 {
            if !self.runs()? {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(windows)]
        if let Some(process) = owner(&self.profile) {
            let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &process.to_string()]).output();
        }
    }
}

/// The process of the browser that has this profile, found as another browser with it would: by a window that is only for
/// messages, whose name is the folder.
#[cfg(windows)]
fn owner(profile: &Path) -> Option<u32> {
    use std::os::windows::{ffi::OsStrExt as _, io::RawHandle};
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowExW(parent: isize, after: RawHandle, class: *const u16, name: *const u16) -> RawHandle;
        fn GetWindowThreadProcessId(window: RawHandle, process: *mut u32) -> u32;
    }
    const ONLY_MESSAGES: isize = -3;
    let class: Vec<u16> = "Chrome_MessageWindow\0".encode_utf16().collect();
    let name: Vec<u16> = profile.as_os_str().encode_wide().chain([0]).collect();
    let mut process = 0;
    // SAFETY: both texts end in 0 and outlive the calls, as the place of the number does.
    unsafe {
        let window = FindWindowExW(ONLY_MESSAGES, std::ptr::null_mut(), class.as_ptr(), name.as_ptr());
        if !window.is_null() {
            GetWindowThreadProcessId(window, &mut process);
        }
    }
    (process != 0).then_some(process)
}

/// Asks the windows of a process to end, as Windows does for whoever installs something. Closed by its button, a browser there
/// forgets the cookies that last one session.
#[cfg(windows)]
fn end(process: u32) {
    use std::os::windows::io::RawHandle;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(each: unsafe extern "system" fn(RawHandle, isize) -> i32, with: isize) -> i32;
        fn GetWindowThreadProcessId(window: RawHandle, process: *mut u32) -> u32;
        fn SendMessageTimeoutW(window: RawHandle, message: u32, one: usize, two: isize, flags: u32, wait: u32, answer: *mut usize) -> isize;
    }
    const QUERY_END_SESSION: u32 = 0x11;
    const END_SESSION: u32 = 0x16;
    const CLOSE_APP: isize = 1;
    const ABORT_IF_HUNG: u32 = 2;
    unsafe extern "system" fn each(window: RawHandle, process: isize) -> i32 {
        let (mut owner, mut answer) = (0, 0);
        // SAFETY: a window that is gone by now only makes them fail, and both places outlive the calls.
        unsafe {
            GetWindowThreadProcessId(window, &mut owner);
            if owner as isize == process {
                for message in [QUERY_END_SESSION, END_SESSION] {
                    SendMessageTimeoutW(window, message, usize::from(message == END_SESSION), CLOSE_APP, ABORT_IF_HUNG, 4000, &mut answer);
                }
            }
        }
        1
    }
    // SAFETY: `each` is only called during this call, with the number it gets here.
    unsafe { EnumWindows(each, process as isize) };
}

/// Opens the sign-in page of the service in a window of the browser, and signs the engine in once the user has done it there,
/// or has closed the window.
pub async fn sign_in(engine: &Engine) -> Result<()> {
    match engine.service().name() {
        "Tidal" => return tidal_login(engine).await,
        "Qobuz" => return qobuz_login(engine).await,
        _ => {}
    }
    let door = door(engine.service());
    // Spotify leaves the English of its address for the language of the browser on the way back from other pages.
    let login = visit(engine, door, &["--window-size=1000,800", "--accept-lang=en-US,en", door.page]).await?;
    engine.sign_in(&login.ok_or_else(|| Error::Auth("the window closed before anybody signed in".into()))?).await
}

const TIDAL_CLIENT: &str = "6BDSRdpK9hqEBTgU";
const TIDAL_REDIRECT: &str = "https://tidal.com/android/login/auth";
const QOBUZ_HOME: &str = "https://play.qobuz.com/";

/// Removes what an earlier window left, so only this visit's addresses count.
fn clear_visited(profile: &Path) {
    let visited = profile.join(VISITED);
    let _ = if cfg!(windows) { std::fs::remove_file(&visited) } else { std::fs::remove_dir_all(&visited) };
    let _ = std::fs::remove_file(profile.join("Default/History"));
}

fn visited_blobs(profile: &Path) -> Vec<Vec<u8>> {
    let visited = profile.join(VISITED);
    let inside = std::fs::read_dir(&visited).into_iter().flatten().flatten().map(|file| file.path());
    inside
        .chain([visited, profile.join("Default/History")])
        .filter_map(|file| std::fs::read(file).ok())
        .collect()
}

fn is_url_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&byte)
}

fn url_token_after(text: &str, at: usize, prefix_len: usize) -> &str {
    let rest = &text[at + prefix_len..];
    let len = rest.as_bytes().iter().take_while(|byte| is_url_byte(**byte)).count();
    &text[at..at + prefix_len + len]
}

fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |byte: u8| (byte as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() && hex(bytes[i + 1]).is_some() && hex(bytes[i + 2]).is_some() {
            out.push(((hex(bytes[i + 1]).unwrap() << 4) | hex(bytes[i + 2]).unwrap()) as u8);
            i += 3;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form_body(pairs: &[(&str, &str)]) -> String {
    let encode = |value: &str| {
        let mut out = String::new();
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    };
    pairs.iter().map(|(key, value)| format!("{}={}", encode(key), encode(value))).collect::<Vec<_>>().join("&")
}

fn query_param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then_some(value)
    })
}

fn find_code_in_bytes(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut found = None;
    for (at, _) in text.match_indices(TIDAL_REDIRECT) {
        let url = url_token_after(&text, at, TIDAL_REDIRECT.len());
        let Some((_, query)) = url.split_once('?') else { continue };
        let query = query.split('#').next().unwrap_or("");
        if let Some(code) = query_param(query, "code").map(unescape).filter(|code| !code.is_empty()) {
            found = Some(code);
        }
    }
    found
}

fn has_signed_in_url(bytes: &[u8]) -> bool {
    const HOME: &str = "https://play.qobuz.com";
    let text = String::from_utf8_lossy(bytes);
    text.match_indices(HOME).any(|(at, _)| {
        let whole = at == 0 || !text.as_bytes()[at - 1].is_ascii_graphic();
        if !whole {
            return false;
        }
        let url = url_token_after(&text, at, HOME.len());
        let after = &url[HOME.len()..];
        let path = after.split(['?', '#']).next().unwrap_or("");
        path.is_empty() || path == "/" || (path.starts_with('/') && path != "/login" && !path.starts_with("/login/"))
    })
}

async fn tidal_login(engine: &Engine) -> Result<()> {
    let verifier = URL_SAFE_NO_PAD.encode({
        let mut bytes = [0u8; 32];
        for chunk in bytes.chunks_mut(8) {
            chunk.copy_from_slice(&fastrand::u64(..).to_ne_bytes());
        }
        bytes
    });
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = format!(
        "https://auth.tidal.com/v1/oauth2/authorize?client_id={TIDAL_CLIENT}&response_type=code&redirect_uri=https%3A%2F%2Ftidal.com%2Fandroid%2Flogin%2Fauth&scope=r_usr%2Bw_usr%2Bw_sub&code_challenge={challenge}&code_challenge_method=S256&appMode=android&lang=en_US"
    );
    let profile = engine.config.data_dir.join(crate::SIGN_IN);
    super::private(&profile)?;
    clear_visited(&profile);
    let mut window = Browser::open(&profile, &["--window-size=1000,800", "--accept-lang=en-US,en", &url])?;
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut code = None;
    while window.stays()? && Instant::now() < deadline {
        code = visited_blobs(&profile).iter().find_map(|blob| find_code_in_bytes(blob));
        if code.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    if window.runs()? {
        window.close().await?;
    }
    drop(window);
    let code = code.ok_or_else(|| Error::Auth("The window closed before anybody signed in".into()))?;

    let answer = engine
        .http()
        .post("https://auth.tidal.com/v1/oauth2/token")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_body(&[
            ("code", code.as_str()),
            ("client_id", TIDAL_CLIENT),
            ("grant_type", "authorization_code"),
            ("redirect_uri", TIDAL_REDIRECT),
            ("scope", "r_usr+w_usr+w_sub"),
            ("code_verifier", verifier.as_str()),
        ]))
        .send()
        .await?;
    let status = answer.status();
    if !status.is_success() {
        let body = answer.text().await.unwrap_or_default();
        return Err(if status.is_client_error() { Error::Auth("Tidal did not accept the sign-in".into()) } else { Error::Http { status: status.as_u16(), body } });
    }
    let tokens: Value = answer.json().await?;
    let access = tokens["access_token"].as_str().filter(|token| !token.is_empty()).ok_or_else(|| Error::Data("Tidal gave no access token".into()))?;
    let refresh = tokens["refresh_token"].as_str().unwrap_or("").to_owned();
    let expires_in = scalar_number(&tokens["expires_in"]).unwrap_or(3600);
    let claims = jwt_payload(access);
    let mut user_id = ["uid", "user_id", "sub"].into_iter().find_map(|key| scalar_text(&claims[key])).unwrap_or_default();
    let mut country = claims["cc"].as_str().unwrap_or("").to_owned();
    if let Ok(session) = engine.http().get("https://api.tidal.com/v1/sessions").bearer_auth(access).send().await
        && session.status().is_success()
        && let Ok(value) = session.json::<Value>().await
    {
        if let Some(id) = scalar_text(&value["userId"]) {
            user_id = id;
        }
        if let Some(cc) = value["countryCode"].as_str() {
            country = cc.to_owned();
        }
    }
    let expires_at = crate::now_ms() / 1000 + expires_in;
    let login = json!({
        "access_token": access,
        "refresh_token": refresh,
        "expires_at": expires_at,
        "user_id": user_id,
        "country_code": country,
    })
    .to_string();
    engine.sign_in(&login).await
}

fn scalar_number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn scalar_text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return (!text.trim().is_empty()).then(|| text.to_owned());
    }
    if value.is_number() {
        return Some(value.to_string());
    }
    None
}

fn jwt_payload(token: &str) -> Value {
    token
        .split('.')
        .nth(1)
        .and_then(|part| URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

/// Qobuz's id is numeric, unlike the ids of its albums and tracks.
fn numeric_id(value: &Value) -> Option<String> {
    let text = scalar_text(value)?;
    (text.bytes().all(|byte| byte.is_ascii_digit()) && text.bytes().any(|byte| byte != b'0')).then_some(text)
}

fn find_user_id(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => items.iter().find_map(find_user_id),
        Value::Object(map) => {
            if let Some(id) = map.get("user").and_then(|user| numeric_id(&user["id"])) {
                return Some(id);
            }
            ["user_id", "userId"].into_iter().find_map(|key| map.get(key).and_then(numeric_id))
        }
        _ => None,
    }
}

fn header_value(headers: &Value, wanted: &str) -> Option<String> {
    headers.as_object()?.iter().find_map(|(name, value)| {
        if !name.eq_ignore_ascii_case(wanted) {
            return None;
        }
        let text = value.as_str()?.trim();
        (!text.is_empty() && !text.eq_ignore_ascii_case("null")).then(|| text.to_owned())
    })
}

fn url_query_value(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next().unwrap_or("");
    query_param(query, name).map(unescape).filter(|value| !value.is_empty())
}

fn user_id_from_storage(pairs: &[(String, String)]) -> Option<String> {
    for (key, raw) in pairs {
        let key_lower = key.to_ascii_lowercase();
        if (key_lower.contains("user_id") || key_lower.contains("userid")) && let Some(id) = numeric_id(&Value::String(raw.trim_matches('"').to_owned())) {
            return Some(id);
        }
        if (key_lower.contains("user") || key_lower.contains("qobuz")) && let Ok(value) = serde_json::from_str::<Value>(raw) {
            if let Some(id) = find_user_id(&value).or_else(|| numeric_id(&value)) {
                return Some(id);
            }
            if let Some(user) = value.get("user") {
                if let Some(id) = numeric_id(&user["id"]) {
                    return Some(id);
                }
            }
        }
    }
    None
}

struct PageClient {
    socket: Socket,
    next_id: u64,
    session_id: Option<String>,
    pending: Vec<Value>,
}

async fn connect_page(profile: &Path) -> Result<PageClient> {
    let port = loop {
        let text = tokio::fs::read_to_string(profile.join("DevToolsActivePort")).await.unwrap_or_default();
        if let Some(port) = text.lines().next().and_then(|line| line.trim().parse::<u16>().ok()) {
            break port;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build()?;
    let targets: Option<Value> = match http.get(format!("http://127.0.0.1:{port}/json/list")).send().await {
        Ok(answer) => answer.json().await.ok(),
        Err(_) => None,
    };
    if let Some(url) = targets.as_ref().and_then(Value::as_array).and_then(|list| {
        list.iter().find(|target| target["type"] == "page").and_then(|target| target["webSocketDebuggerUrl"].as_str())
    }) {
        let (socket, _) = tokio_tungstenite::connect_async(url).await.map_err(|error| Error::Network(error.to_string()))?;
        return Ok(PageClient { socket, next_id: 0, session_id: None, pending: Vec::new() });
    }
    let socket = connect(profile).await?;
    let mut page = PageClient { socket, next_id: 0, session_id: None, pending: Vec::new() };
    let targets = page.call("Target.getTargets", json!({})).await?;
    let target_id = targets["targetInfos"]
        .as_array()
        .and_then(|list| list.iter().find(|target| target["type"] == "page"))
        .and_then(|target| target["targetId"].as_str())
        .ok_or_else(|| Error::Data("the browser has no page to read".into()))?;
    let attached = page.call("Target.attachToTarget", json!({ "targetId": target_id, "flatten": true })).await?;
    page.session_id = attached["sessionId"].as_str().map(str::to_owned);
    Ok(page)
}

impl PageClient {
    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = &self.session_id {
            message["sessionId"] = json!(session);
        }
        let lost = |error: tokio_tungstenite::tungstenite::Error| Error::Network(error.to_string());
        self.socket.send(Message::text(message.to_string())).await.map_err(lost)?;
        while let Some(message) = self.socket.next().await {
            let Message::Text(text) = message.map_err(lost)? else { continue };
            let answer: Value = serde_json::from_str(&text)?;
            if answer["id"].as_u64() == Some(id) {
                if let Some(reason) = answer["error"]["message"].as_str() {
                    return Err(Error::Data(format!("the browser refused {method}: {reason}")));
                }
                return Ok(answer["result"].clone());
            }
            if self.pending.len() < 500 {
                self.pending.push(answer);
            }
        }
        Err(Error::Data("the browser closed too soon".into()))
    }

    async fn next_event(&mut self, wait: Duration) -> Option<Value> {
        if !self.pending.is_empty() {
            return Some(self.pending.remove(0));
        }
        let message = tokio::time::timeout(wait, self.socket.next()).await.ok()??;
        let Message::Text(text) = message.ok()? else { return None };
        serde_json::from_str(&text).ok()
    }
}

async fn qobuz_login(engine: &Engine) -> Result<()> {
    let profile = engine.config.data_dir.join(crate::SIGN_IN);
    super::private(&profile)?;
    clear_visited(&profile);
    let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));
    let mut window = Browser::open(&profile, &["--window-size=1000,800", "--accept-lang=en-US,en", "https://play.qobuz.com/login"])?;
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        if visited_blobs(&profile).iter().any(|blob| has_signed_in_url(blob)) {
            break;
        }
        if !window.stays()? {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if window.runs()? {
        window.close().await?;
    }
    drop(window);
    let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));

    // The reader needs the network: Qobuz's own page sends the headers we are after.
    let mut reader = Browser::open(&profile, &["--headless=new", "--remote-debugging-port=0", KEEP, "about:blank"])?;
    let captured = tokio::time::timeout(Duration::from_secs(45), capture_qobuz(&profile)).await;
    let _ = reader.close().await;
    drop(reader);
    let login = captured.map_err(|_| Error::Auth("Qobuz did not give its sign-in token".into()))??;
    engine.sign_in(&login).await
}

async fn capture_qobuz(profile: &Path) -> Result<String> {
    let mut page = connect_page(profile).await?;
    page.call("Network.enable", json!({})).await?;
    let _ = page.call("Runtime.enable", json!({})).await;
    page.call("Page.navigate", json!({ "url": QOBUZ_HOME })).await?;

    let deadline = Instant::now() + Duration::from_secs(25);
    let mut probed_storage = Instant::now() + Duration::from_secs(3);
    let mut reloaded = false;
    let mut token: Option<String> = None;
    let mut app_id: Option<String> = None;
    let mut user_id: Option<String> = None;
    let mut requests: HashMap<String, String> = HashMap::new();
    let mut bodies_read = 0;

    while Instant::now() < deadline {
        if token.is_some() && app_id.is_some() && user_id.is_some() {
            break;
        }
        let Some(event) = page.next_event(Duration::from_millis(500)).await else { continue };
        let method = event["method"].as_str().unwrap_or("");
        let params = &event["params"];
        match method {
            "Network.requestWillBeSent" => {
                let url = params["request"]["url"].as_str().unwrap_or("");
                if !url.contains("qobuz") && !url.contains("api.json") {
                    continue;
                }
                if let Some(value) = header_value(&params["request"]["headers"], "x-app-id") {
                    app_id = Some(value);
                }
                if let Some(value) = header_value(&params["request"]["headers"], "x-user-auth-token") {
                    token = Some(value);
                }
                if let Some(value) = url_query_value(url, "app_id").filter(|value| value.bytes().all(|b| b.is_ascii_digit())) {
                    app_id.get_or_insert(value);
                }
                if let Some(value) = url_query_value(url, "user_id").and_then(|value| numeric_id(&Value::String(value))) {
                    user_id = Some(value);
                }
            }
            "Network.responseReceived" => {
                let url = params["response"]["url"].as_str().unwrap_or("");
                if url.contains("qobuz") && (url.contains("api") || url.contains("user")) {
                    if let Some(id) = params["requestId"].as_str() {
                        requests.insert(id.to_owned(), url.to_owned());
                    }
                }
            }
            "Network.loadingFinished" => {
                let Some(id) = params["requestId"].as_str() else { continue };
                if bodies_read >= 15 || !requests.contains_key(id) {
                    continue;
                }
                bodies_read += 1;
                if let Ok(body) = page.call("Network.getResponseBody", json!({ "requestId": id })).await
                    && let Some(text) = body["body"].as_str()
                    && let Ok(value) = serde_json::from_str::<Value>(text)
                    && let Some(found) = find_user_id(&value)
                {
                    user_id = Some(found);
                }
            }
            _ => {}
        }

        if Instant::now() >= probed_storage {
            probed_storage = Instant::now() + Duration::from_secs(4);
            const LOCAL: &str = "(function(){try{var out=[];for(var i=0;i<localStorage.length;i++){var k=localStorage.key(i);out.push([k,localStorage.getItem(k)]);}return JSON.stringify(out);}catch(e){return '[]';}})()";
            if let Ok(value) = page.call("Runtime.evaluate", json!({ "expression": LOCAL, "returnByValue": true })).await {
                if let Some(text) = value["result"]["value"].as_str()
                    && let Ok(entries) = serde_json::from_str::<Vec<(String, String)>>(text)
                {
                    if user_id.is_none() {
                        user_id = user_id_from_storage(&entries);
                    }
                }
            }
            if let Ok(cookies) = page.call("Storage.getCookies", json!({})).await {
                for cookie in cookies["cookies"].as_array().into_iter().flatten() {
                    let name = cookie["name"].as_str().unwrap_or("").to_ascii_lowercase();
                    if name.contains("user_id") || name.contains("userid") {
                        if let Some(id) = numeric_id(&cookie["value"]) {
                            user_id.get_or_insert(id);
                        }
                    }
                }
            }
            if !reloaded && token.is_some() && app_id.is_some() && user_id.is_none() {
                reloaded = true;
                let _ = page.call("Page.navigate", json!({ "url": "https://play.qobuz.com/my/music" })).await;
            }
        }
    }

    let _ = page.call("Storage.clearDataForOrigin", json!({ "origin": "https://play.qobuz.com", "storageTypes": "cookies,local_storage" })).await;
    let _ = page.call("Storage.clearDataForOrigin", json!({ "origin": "https://www.qobuz.com", "storageTypes": "cookies,local_storage" })).await;

    match (user_id, token, app_id) {
        (Some(user_id), Some(token), Some(app_id)) => Ok(json!({ "user_id": user_id, "token": token, "app_id": app_id }).to_string()),
        _ => Err(Error::Auth("Qobuz did not give its sign-in token".into())),
    }
}

/// The login and what goes with it, as a page would send them, if there is one after the user's visit.
async fn visit(engine: &Engine, door: &Door, args: &[&str]) -> Result<Option<String>> {
    let profile = engine.config.data_dir.join(crate::SIGN_IN);
    super::private(&profile)?;
    // The last time it was sent back too.
    let visited = profile.join(VISITED);
    let _ = if cfg!(windows) { std::fs::remove_file(visited) } else { std::fs::remove_dir_all(visited) };
    let mut window = Browser::open(&profile, args)?;
    while window.stays()? {
        if sent_back(&profile, door) || signed(&profile, door).await {
            window.close().await?;
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    drop(window);
    let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));
    let mut reader = Browser::open(&profile, &["--headless=new", "--remote-debugging-port=0", KEEP, ALONE, "about:blank"])?;
    let login = tokio::time::timeout(Duration::from_secs(20), async { take(&mut connect(&profile).await?, door).await }).await;
    reader.gone().await?;
    drop(reader);
    // The next window would close at once, with a login that is old by then.
    if signed(&profile, door).await {
        let _ = std::fs::remove_dir_all(&profile);
    }
    login.unwrap_or_else(|_| Err(Error::Data("the browser did not give its cookies".into())))
}

/// Whether the page is done. The browser has the login by then, but only saves it every half a minute, or as it closes.
fn sent_back(profile: &Path, door: &Door) -> bool {
    let visited = profile.join(VISITED);
    let inside = std::fs::read_dir(&visited).into_iter().flatten().flatten().map(|file| file.path());
    inside.chain([visited]).filter_map(|file| std::fs::read(file).ok()).any(|pages| ends_in_player(&pages, door))
}

fn ends_in_player(pages: &[u8], door: &Door) -> bool {
    let player = door.player;
    // Inside another address it says nothing. What goes before a whole one, there, is its length or its kind.
    let whole = |at: usize| at.checked_sub(1).is_none_or(|before| !pages[before].is_ascii_graphic());
    pages.windows(player.len()).enumerate().filter(|(at, text)| *text == player && whole(*at)).any(|(at, _)| {
        let rest = &pages[at + player.len()..];
        let address = &rest[..rest.iter().position(|byte| !byte.is_ascii_graphic()).unwrap_or(rest.len())];
        // Nothing, or a language: es/.
        let first = address.is_empty() || (address.len() == 3 && address[2] == b'/');
        address.windows(BACK.len()).any(|text| text == BACK) || (door.home && first)
    })
}

/// Whether the login is saved, which in Windows is only known once the browser is closed. Values are encrypted there, but
/// names are not. The web player being open says nothing: it opens without an account too.
async fn signed(profile: &Path, door: &Door) -> bool {
    for file in SAVED {
        let saved = tokio::fs::read(profile.join(file)).await.unwrap_or_default();
        if saved.windows(door.saved.len()).any(|name| name == door.saved) {
            return true;
        }
    }
    false
}

async fn connect(profile: &Path) -> Result<Socket> {
    let address = loop {
        let text = tokio::fs::read_to_string(profile.join("DevToolsActivePort")).await.unwrap_or_default();
        if let Some((port, path)) = text.split_once('\n') {
            break format!("ws://127.0.0.1:{port}{path}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let (socket, _) = tokio_tungstenite::connect_async(address).await.map_err(|error| Error::Network(error.to_string()))?;
    Ok(socket)
}

/// The login and what goes with it, which are deleted from the browser. That closes.
async fn take(socket: &mut Socket, door: &Door) -> Result<Option<String>> {
    let mut cookies = ask(socket, "Storage.getCookies", json!({})).await?["cookies"].take();
    let cookies = cookies.as_array_mut().ok_or_else(|| Error::Data("the browser did not give its cookies".into()))?;
    let value = |cookies: &[Value], name: &str| cookies.iter().find(|cookie| cookie["name"] == name)?["value"].as_str().map(str::to_owned);
    cookies.retain(|cookie| {
        door.cookies.iter().any(|name| cookie["name"] == *name) && cookie["domain"].as_str().is_some_and(|domain| domain.ends_with(door.domain))
    });
    let all: Vec<_> = door.cookies.iter().filter_map(|name| Some(format!("{name}={}", value(cookies, name)?))).collect();
    // The rest are given to anybody.
    let found = value(cookies, door.cookies[0]).map(|_| all.join("; "));
    // One that expired long ago takes the place of the one that is there, and goes with it.
    cookies.iter_mut().for_each(|cookie| cookie["expires"] = json!(1));
    if !cookies.is_empty() {
        let _ = ask(socket, "Storage.setCookies", json!({ "cookies": cookies })).await;
    }
    // Told by the system to close, one without a window does not save what changed last.
    let _ = ask(socket, "Browser.close", json!({})).await;
    Ok(found)
}

/// One question at a time.
async fn ask(socket: &mut Socket, method: &str, params: Value) -> Result<Value> {
    let lost = |error: tokio_tungstenite::tungstenite::Error| Error::Network(error.to_string());
    socket.send(Message::text(json!({ "id": 1, "method": method, "params": params }).to_string())).await.map_err(lost)?;
    while let Some(message) = socket.next().await {
        let Message::Text(text) = message.map_err(lost)? else { continue };
        let mut answer: Value = serde_json::from_str(&text)?;
        if let Some(reason) = answer["error"]["message"].as_str() {
            return Err(Error::Data(format!("the browser refused {method}: {reason}")));
        }
        return Ok(answer["result"].take());
    }
    Err(Error::Data("the browser closed too soon".into()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::tests::browsers;
    use super::*;

    fn engine(name: &str) -> (std::sync::Arc<Engine>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("surco-{name}-{:x}", fastrand::u64(..)));
        let config = crate::Config { data_dir: dir.clone(), language: "en".into() };
        (Engine::new(config).unwrap(), dir)
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn the_window_closes_once_the_login_is_saved_and_only_the_login_leaves_the_browser() {
        let (engine, dir) = engine("login");
        let profile = dir.join("sign-in");
        // In Windows, where only it tells that somebody signed in, it takes the network too.
        let open = if cfg!(windows) { "https://www.deezer.com/?from=sign-in" } else { "about:blank" };
        let visiting = tokio::spawn(async move { visit(&engine, &DEEZER, &["--headless=new", "--remote-debugging-port=0", open]).await });
        // The part of Deezer's page.
        let mut page = connect(&profile).await.unwrap();
        if cfg!(windows) {
            // Deezer takes away a login that it does not know, if it gets it.
            tokio::time::sleep(Duration::from_secs(4)).await;
        }
        // The login only lasts this session, and Google's does not.
        let login = json!({ "name": "arl", "value": "v", "domain": ".deezer.com", "path": "/", "secure": true, "httpOnly": true });
        let other = json!({ "name": "SID", "value": "g", "domain": ".google.com", "path": "/", "secure": true, "expires": 4_000_000_000_u32 });
        ask(&mut page, "Storage.setCookies", json!({ "cookies": [login, other] })).await.unwrap();
        let login = tokio::time::timeout(Duration::from_secs(50), visiting).await.unwrap().unwrap().unwrap();
        assert_eq!(login.as_deref(), Some("arl=v"));
        // Or the next window would close at once, with this login.
        assert!(!signed(&profile, &DEEZER).await);
        let saved = SAVED.iter().find_map(|file| std::fs::read(profile.join(file)).ok()).unwrap();
        assert!(saved.windows(11).any(|host| host == b".google.com"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// As one that is started as an administrator, which ends at once and leaves another in its place.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_browser_that_leaves_another_in_its_place_is_waited_for() {
        let (engine, dir) = engine("again");
        let profile = dir.join("sign-in");
        super::super::private(&profile).unwrap();
        let mut folder = std::ffi::OsString::from("--user-data-dir=");
        folder.push(&profile);
        let mut other = Command::new(super::super::find().unwrap());
        let mut other = other.arg(folder).args(["--headless=new", "--remote-debugging-port=0", "--no-first-run", "about:blank"]).spawn().unwrap();
        let mut page = connect(&profile).await.unwrap();
        let visiting = tokio::spawn(async move { visit(&engine, &DEEZER, &["--headless=new", "about:blank"]).await });
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(!visiting.is_finished());
        ask(&mut page, "Target.createTarget", json!({ "url": "https://www.deezer.com/?from=sign-in" })).await.unwrap();
        // Deezer takes away a login that it does not know, if it gets it.
        tokio::time::sleep(Duration::from_secs(4)).await;
        let login = json!({ "name": "arl", "value": "v", "domain": ".deezer.com", "path": "/", "secure": true, "httpOnly": true });
        ask(&mut page, "Storage.setCookies", json!({ "cookies": [login] })).await.unwrap();
        let login = tokio::time::timeout(Duration::from_secs(60), visiting).await.unwrap().unwrap();
        let _ = other.kill();
        assert_eq!(login.unwrap().as_deref(), Some("arl=v"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_player_after_the_sign_in_page_counts() {
        let deezer = |pages: &[u8]| ends_in_player(pages, &DEEZER);
        assert!(deezer(b"\x25\0\0\0https://www.deezer.com/es/?from=sign-in\0\0"));
        // In the history, before the title of the page.
        assert!(deezer(b"\x06\x08https://www.deezer.com/?from=sign-inDeezer | Music"));
        assert!(deezer(b"\x17\0\0\0https://www.deezer.com/\0") && deezer(b"\x1a\0\0\0https://www.deezer.com/es/\0"));
        // Where its other links go.
        assert!(!deezer(b"\0https://www.deezer.com/legal/cgu\0") && !deezer(b"\0https://www.deezer.com/en/offers\0"));
        assert!(!ends_in_player(b"\x19\0\0\0https://open.spotify.com/\0from=sign-in", &SPOTIFY));
        assert!(!deezer(b"\0https://accounts.example/login?continue=https://www.deezer.com/?from=sign-in"));
        assert!(ends_in_player(b"\x34\0\0\0https://open.spotify.com/intl-es/?from=sign-in\0\0", &SPOTIFY));
        for service in Service::ALL {
            let door = door(service);
            assert!(!ends_in_player(format!("\0{}\0", door.page).as_bytes(), door));
        }
    }

    #[test]
    fn tidal_code_is_found_among_binary_bytes_and_last_wins() {
        let mut blob = b"\x00\xff\x01random sqlite page bytes\0https://tidal.com/android/login/auth?code=old123&state=a\0".to_vec();
        blob.extend_from_slice(b"\xfe\x00https://tidal.com/android/login/auth?foo=1&code=new%2B456%3D&bar=2\x00\xff");
        assert_eq!(find_code_in_bytes(&blob).as_deref(), Some("new+456="));
        assert_eq!(find_code_in_bytes(b"https://tidal.com/android/login/auth?error=denied"), None);
        assert_eq!(find_code_in_bytes(b"\x00\x01\x02no urls here"), None);
    }

    #[test]
    fn qobuz_visited_urls_only_count_after_login() {
        assert!(has_signed_in_url(b"\x00https://play.qobuz.com/discover\0"));
        assert!(has_signed_in_url(b"https://play.qobuz.com/"));
        assert!(has_signed_in_url(b"\x01https://play.qobuz.com/my/music\0\0"));
        assert!(!has_signed_in_url(b"https://play.qobuz.com/login"));
        assert!(!has_signed_in_url(b"https://play.qobuz.com/login?redirect=%2Fdiscover"));
        assert!(!has_signed_in_url(b"https://play.qobuz.com/login/"));
        assert!(!has_signed_in_url(b"https://accounts.example/?next=https://play.qobuz.com/discover"));
    }

    #[test]
    fn user_id_headers_and_jwt_are_read_from_json() {
        assert_eq!(find_user_id(&json!({"user": {"id": 123456}})).as_deref(), Some("123456"));
        assert_eq!(find_user_id(&json!({"user": {"id": "78901"}})).as_deref(), Some("78901"));
        assert_eq!(find_user_id(&json!({"user_id": 4242})).as_deref(), Some("4242"));
        assert_eq!(find_user_id(&json!({"userId": "8181"})).as_deref(), Some("8181"));
        assert_eq!(find_user_id(&json!({"user_id": 0})), None);
        assert_eq!(find_user_id(&json!({"user_id": "abc-def"})), None);
        assert_eq!(find_user_id(&json!({"tracks": [{"id": 1}]})), None);

        let headers = json!({"X-App-Id": "100", "X-User-Auth-Token": "tok123", "Other": "x"});
        assert_eq!(header_value(&headers, "x-app-id").as_deref(), Some("100"));
        assert_eq!(header_value(&headers, "x-user-auth-token").as_deref(), Some("tok123"));
        let nulls = json!({"x-app-id": "null", "x-user-auth-token": ""});
        assert_eq!(header_value(&nulls, "x-app-id"), None);
        assert_eq!(header_value(&nulls, "x-user-auth-token"), None);

        let payload = URL_SAFE_NO_PAD.encode(br#"{"uid":98765,"cc":"FR"}"#);
        let token = format!("head.{payload}.sig");
        let claims = jwt_payload(&token);
        assert_eq!(claims["uid"].as_u64(), Some(98765));
        assert_eq!(claims["cc"].as_str(), Some("FR"));
        let string_uid = URL_SAFE_NO_PAD.encode(br#"{"sub":"555","cc":"GB"}"#);
        let claims = jwt_payload(&format!("head.{string_uid}.sig"));
        assert_eq!(scalar_text(&claims["sub"]).as_deref(), Some("555"));

        let pairs = vec![("qobuz_user".to_owned(), r#"{"user":{"id":321}}"#.to_owned())];
        assert_eq!(user_id_from_storage(&pairs).as_deref(), Some("321"));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn spotifys_login_goes_with_its_other_cookies_and_none_of_them_is_one_by_itself() {
        for (names, expected) in [(&["sp_t"][..], None), (&["sp_t", "sp_key", "sp_dc"], Some("sp_dc=v; sp_key=v; sp_t=v"))] {
            let (engine, dir) = engine("cookies");
            let profile = dir.join("sign-in");
            let visiting = tokio::spawn(async move { visit(&engine, &SPOTIFY, &["--headless=new", "--remote-debugging-port=0", "about:blank"]).await });
            let mut page = connect(&profile).await.unwrap();
            let cookie = |name: &&str| json!({ "name": name, "value": "v", "domain": ".spotify.com", "path": "/", "secure": true, "expires": 4_000_000_000_u32 });
            ask(&mut page, "Storage.setCookies", json!({ "cookies": names.iter().map(cookie).collect::<Vec<_>>() })).await.unwrap();
            let _ = ask(&mut page, "Browser.close", json!({})).await;
            let login = tokio::time::timeout(Duration::from_secs(50), visiting).await.unwrap().unwrap().unwrap();
            assert_eq!(login.as_deref(), expected);
            assert!(!signed(&profile, &SPOTIFY).await);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "network and Chromium"]
    async fn the_window_closes_soon_once_spotify_sends_back() {
        let (engine, dir) = engine("back-spotify");
        let begun = std::time::Instant::now();
        // As nobody signs in, there is no login, only the cookie that anybody gets.
        assert_eq!(visit(&engine, &SPOTIFY, &["--headless=new", "https://open.spotify.com/?from=sign-in"]).await.unwrap(), None);
        assert!(begun.elapsed() < Duration::from_secs(if cfg!(windows) { 45 } else { 15 }));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "network and Chromium"]
    async fn the_window_stays_while_nobody_signs_in_to_deezer() {
        let (engine, dir) = engine("stays");
        let visiting = visit(&engine, &DEEZER, &["--headless=new", DEEZER.page]);
        assert!(tokio::time::timeout(Duration::from_secs(40), visiting).await.is_err());
        // The browser may still be ending.
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "network and Chromium"]
    async fn the_window_closes_soon_once_deezer_sends_back() {
        let (engine, dir) = engine("back");
        let begun = std::time::Instant::now();
        // As nobody signs in, there is no login.
        assert_eq!(visit(&engine, &DEEZER, &["--headless=new", "https://www.deezer.com/"]).await.unwrap(), None);
        println!("{:?}", begun.elapsed());
        assert!(begun.elapsed() < Duration::from_secs(if cfg!(windows) { 45 } else { 15 }));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "network and Chromium"]
    async fn deezers_window_stays_while_nobody_signs_in_and_closes_with_its_login() {
        let (engine, dir) = engine("deezer");
        let profile = dir.join("sign-in");
        let visiting = tokio::spawn(async move { visit(&engine, &DEEZER, &["--headless=new", "--remote-debugging-port=0", DEEZER.page]).await });
        let mut page = connect(&profile).await.unwrap();
        // Longer than a browser takes to save the cookies the page gives to anybody.
        tokio::time::sleep(Duration::from_secs(35)).await;
        assert!(!visiting.is_finished() && !signed(&profile, &DEEZER).await);
        let login = json!({ "name": "arl", "value": "v", "domain": ".deezer.com", "path": "/", "secure": true, "httpOnly": true, "expires": 4_000_000_000_u32 });
        ask(&mut page, "Storage.setCookies", json!({ "cookies": [login] })).await.unwrap();
        if cfg!(windows) {
            // Not sent back, there it waits for the user to close the window.
            let _ = ask(&mut page, "Browser.close", json!({})).await;
        }
        let login = tokio::time::timeout(Duration::from_secs(50), visiting).await.unwrap().unwrap().unwrap();
        assert_eq!(login.as_deref(), Some("arl=v"));
        assert!(!signed(&profile, &DEEZER).await);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_wait_that_is_dropped_closes_the_window_and_signing_out_deletes_its_profile() {
        let (engine, dir) = engine("dropped");
        let profile = dir.join("sign-in");
        let same = engine.clone();
        let visiting = tokio::spawn(async move { visit(&same, &DEEZER, &["--headless=new", "about:blank"]).await });
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(profile.exists() && !visiting.is_finished());
        visiting.abort();
        assert!(visiting.await.unwrap_err().is_cancelled());
        assert!(!browsers(&profile, false));
        engine.sign_out().await.unwrap();
        assert!(!profile.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_window_the_user_closes_ends_the_wait() {
        let (engine, dir) = engine("closed");
        let profile = dir.join("sign-in");
        let visiting = tokio::spawn(async move { visit(&engine, &DEEZER, &["--headless=new", "about:blank"]).await });
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!visiting.is_finished());
        assert!(browsers(&profile, true));
        let login = tokio::time::timeout(Duration::from_secs(20), visiting).await.unwrap().unwrap().unwrap();
        assert_eq!(login, None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
