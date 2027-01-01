//! The own sign-in page of Deezer or of Spotify in a browser window, as the phones have it in a web view.
//!
//! The window is asked for its cookies while it is open, through a debugging port with a number. With the number 0, as with a
//! pipe, a browser tells every page that it is automated, and Google refuses to sign in there. Nothing is done in the pages:
//! the user signs in by hand.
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
    domain: &'static str,
    /// The cookies that the engine needs, of which the first is the login.
    cookies: &'static [&'static str],
    /// What the browser saves once it has it. With its host, which goes before it: the name alone is too short to be only that.
    saved: &'static [u8],
}

const DEEZER: Door = Door {
    // Deezer refuses this page with anything after it, such as where to send back to.
    page: "https://account.deezer.com/en/login/",
    domain: ".deezer.com",
    cookies: &["arl"],
    saved: b".deezer.comarl",
};
const SPOTIFY: Door = Door {
    page: "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
    domain: ".spotify.com",
    cookies: &["sp_dc", "sp_key", "sp_t"],
    saved: b".spotify.comsp_dc",
};
const APPLE: Door = Door {
    page: "https://music.apple.com/browse",
    domain: ".apple.com",
    cookies: &["media-user-token"],
    saved: b".apple.commedia-user-token",
};

#[allow(unreachable_patterns)]
fn door(service: Service) -> &'static Door {
    match service {
        Service::Deezer => &DEEZER,
        Service::Spotify => &SPOTIFY,
        Service::AppleMusic => &APPLE,
        _ => &DEEZER,
    }
}

/// Where the browser saves its cookies. Windows has the second.
const SAVED: [&str; 2] = ["Default/Cookies", "Default/Network/Cookies"];

/// How long the cookies that go with a login can take after it. Spotify gives them as its player opens.
const OTHERS: Duration = Duration::from_secs(3);

/// How long a browser takes at most to listen to its port.
const LISTENS: Duration = Duration::from_secs(30);

/// How long a browser of Windows takes at most to open again by itself.
#[cfg(windows)]
const AGAIN: Duration = Duration::from_secs(10);

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Browser {
    child: Child,
    port: u16,
    #[cfg(windows)]
    profile: std::path::PathBuf,
    #[cfg(windows)]
    opened: Instant,
}

impl Browser {
    fn open(profile: &Path, args: &[&str]) -> Result<Self> {
        let program = super::find().ok_or_else(|| Error::Data("install Chromium or Chrome to sign in".into()))?;
        super::private(profile)?;
        // One that was left open would take the new window for itself, without the port.
        #[cfg(windows)]
        end(&std::path::absolute(profile)?);
        // Free until the browser takes it.
        let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut folder = std::ffi::OsString::from("--user-data-dir=");
        folder.push(profile);
        let mut command = Command::new(program);
        command.arg(folder).arg(format!("--remote-debugging-port={port}"));
        command.args(["--no-first-run", "--no-default-browser-check", "--password-store=basic"]).args(args);
        Ok(Self {
            child: command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?,
            port,
            #[cfg(windows)]
            profile: std::path::absolute(profile)?,
            #[cfg(windows)]
            opened: Instant::now(),
        })
    }

    /// Whether it is still there. In Windows the one that was started can end at once and leave another in its place: as an
    /// administrator, or with an update that waited for it.
    fn runs(&mut self) -> Result<bool> {
        let child = self.child.try_wait()?.is_none();
        #[cfg(windows)]
        let child = child || owner(&self.profile).is_some();
        Ok(child)
    }

    /// The browser, once it listens. Nothing if it is closed before.
    async fn reached(&mut self) -> Result<Option<Client>> {
        let begun = Instant::now();
        loop {
            if let Ok(client) = Client::connect(self.port).await {
                return Ok(Some(client));
            }
            let runs = self.runs()?;
            #[cfg(windows)]
            let runs = runs || self.opened.elapsed() < AGAIN;
            if !runs {
                return Ok(None);
            }
            if begun.elapsed() > LISTENS {
                return Err(Error::Data("the browser does not let this app see who signed in".into()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Waits for it to save what it has and end, but not for long.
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
        end(&self.profile);
    }
}

/// Ends the browser that has this profile, if there is one.
#[cfg(windows)]
fn end(profile: &Path) {
    use std::os::windows::process::CommandExt as _;
    const NO_WINDOW: u32 = 0x0800_0000;
    if let Some(process) = owner(profile) {
        let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &process.to_string()]).creation_flags(NO_WINDOW).output();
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

/// The browser, as it is asked through its port.
struct Client {
    socket: Socket,
    next_id: u64,
    session_id: Option<String>,
    pending: Vec<Value>,
    /// Whether it had a page already.
    opened: bool,
}

/// Opens the sign-in page of the service in a window of the browser, and signs the engine in once the user has done it there.
pub async fn sign_in(engine: &Engine) -> Result<()> {
    match engine.service().name() {
        "Tidal" => return tidal_login(engine).await,
        "Qobuz" => return qobuz_login(engine).await,
        _ => {}
    }
    let door = door(engine.service());
    let profile = engine.config.data_dir.join(crate::SIGN_IN);
    // The window would close at once, with a login that is old by now.
    if signed(&profile, door).await {
        let _ = std::fs::remove_dir_all(&profile);
    }
    // Spotify leaves the English of its address for the language of the browser on the way back from other pages.
    let mut window = Browser::open(&profile, &["--window-size=1000,800", "--accept-lang=en-US,en", door.page])?;
    let login = visit(&mut window, door).await?;
    engine.sign_in(&login.ok_or_else(|| Error::Auth("the window closed before anybody signed in".into()))?).await
}

const TIDAL_CLIENT: &str = "6BDSRdpK9hqEBTgU";
const TIDAL_REDIRECT: &str = "https://tidal.com/android/login/auth";
const QOBUZ_HOME: &str = "https://play.qobuz.com/";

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

/// What Tidal sends back with, in the address it ends in.
fn tidal_code(url: &str) -> Option<String> {
    let (_, query) = url.strip_prefix(TIDAL_REDIRECT)?.split_once('?')?;
    let query = query.split('#').next().unwrap_or("");
    query_param(query, "code").map(unescape).filter(|code| !code.is_empty())
}

fn is_signed_in_url(url: &str) -> bool {
    let Some(after) = url.strip_prefix("https://play.qobuz.com") else { return false };
    let path = after.split(['?', '#']).next().unwrap_or("");
    path.is_empty() || path == "/" || (path.starts_with('/') && path != "/login" && !path.starts_with("/login/"))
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
    let mut window = Browser::open(&profile, &["--window-size=1000,800", "--accept-lang=en-US,en", &url])?;
    let mut code = None;
    if let Some(mut client) = window.reached().await? {
        while let Some(addresses) = client.addresses().await {
            code = addresses.iter().find_map(|address| tidal_code(address));
            if code.is_some() {
                let _ = client.call("Browser.close", json!({})).await;
                window.gone().await?;
                break;
            }
        }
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

impl Client {
    async fn connect(port: u16) -> Result<Self> {
        let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build()?;
        let about: Value = http.get(format!("http://127.0.0.1:{port}/json/version")).send().await?.json().await?;
        let address = about["webSocketDebuggerUrl"].as_str().ok_or_else(|| Error::Data("the browser did not say where to ask it".into()))?;
        let (socket, _) = tokio_tungstenite::connect_async(address).await.map_err(|error| Error::Network(error.to_string()))?;
        let mut client = Self { socket, next_id: 0, session_id: None, pending: Vec::new(), opened: false };
        // It tells each address by itself: one that sends to another at once would not be seen.
        client.call("Target.setDiscoverTargets", json!({ "discover": true })).await?;
        Ok(client)
    }

    async fn pages(&mut self) -> Result<Vec<Value>> {
        let mut targets = self.call("Target.getTargets", json!({})).await?["targetInfos"].take();
        let mut pages = std::mem::take(targets.as_array_mut().ok_or_else(|| Error::Data("the browser did not say what is open".into()))?);
        pages.retain(|target| target["type"] == "page");
        Ok(pages)
    }

    /// The addresses that are open and those that were since the last time, a moment later. Nothing once the user closed the
    /// window, which some browsers outlive.
    async fn addresses(&mut self) -> Option<Vec<String>> {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let mut pages = self.pages().await.ok()?;
        if pages.is_empty() && self.opened {
            return None;
        }
        self.opened |= !pages.is_empty();
        let told = self.pending.drain(..).map(|mut event| event["params"]["targetInfo"].take());
        pages.extend(told.filter(|target| target["type"] == "page"));
        Some(pages.iter().filter_map(|page| page["url"].as_str().map(str::to_owned)).collect())
    }

    /// Those of the service that the engine needs.
    async fn cookies(&mut self, door: &Door) -> Result<Vec<Value>> {
        let mut cookies = self.call("Storage.getCookies", json!({})).await?["cookies"].take();
        let mut cookies = std::mem::take(cookies.as_array_mut().ok_or_else(|| Error::Data("the browser did not give its cookies".into()))?);
        cookies.retain(|cookie| {
            door.cookies.iter().any(|name| cookie["name"] == *name) && cookie["domain"].as_str().is_some_and(|domain| domain.ends_with(door.domain))
        });
        Ok(cookies)
    }

    /// The login and what goes with it, which are deleted from the browser. That closes.
    async fn take(&mut self, door: &Door) -> Result<Option<String>> {
        // A page that is open would get new ones for itself, and those already read could stop being good.
        let blank = self.call("Target.createTarget", json!({ "url": "about:blank" })).await?["targetId"].take();
        for page in self.pages().await? {
            if page["targetId"] != blank {
                let _ = self.call("Target.closeTarget", json!({ "targetId": page["targetId"] })).await;
            }
        }
        let mut cookies = self.cookies(door).await?;
        let login = header(&cookies, door);
        // One that expired long ago takes the place of the one that is there, and goes with it.
        cookies.iter_mut().for_each(|cookie| cookie["expires"] = json!(1));
        if !cookies.is_empty() {
            let _ = self.call("Storage.setCookies", json!({ "cookies": cookies })).await;
        }
        // Told by the system to close, it does not save what changed last.
        let _ = self.call("Browser.close", json!({})).await;
        Ok(login)
    }

    /// From here on it asks the page, and not the browser.
    async fn attach(&mut self) -> Result<()> {
        let page = self.pages().await?.into_iter().next().ok_or_else(|| Error::Data("the browser has no page to read".into()))?;
        let attached = self.call("Target.attachToTarget", json!({ "targetId": page["targetId"], "flatten": true })).await?;
        self.session_id = attached["sessionId"].as_str().map(str::to_owned);
        Ok(())
    }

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
    let mut window = Browser::open(&profile, &["--window-size=1000,800", "--accept-lang=en-US,en", "https://play.qobuz.com/login"])?;
    let closed = || Error::Auth("the window closed before anybody signed in".into());
    let mut client = window.reached().await?.ok_or_else(closed)?;
    // Its page goes through others while it signs in, and leaving one of them would stop that.
    let mut since = None;
    loop {
        let addresses = client.addresses().await.ok_or_else(closed)?;
        if !addresses.iter().any(|address| is_signed_in_url(address)) {
            since = None;
        } else if since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2) {
            break;
        }
    }
    // The network is needed: Qobuz's own page sends the headers we are after.
    client.attach().await?;
    let captured = tokio::time::timeout(Duration::from_secs(45), capture_qobuz(&mut client)).await;
    client.session_id = None;
    let _ = client.call("Browser.close", json!({})).await;
    window.gone().await?;
    drop(window);
    let login = captured.map_err(|_| Error::Auth("Qobuz did not give its sign-in token".into()))??;
    engine.sign_in(&login).await
}

async fn capture_qobuz(page: &mut Client) -> Result<String> {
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

/// The login and what goes with it, once the user has signed in. Nothing if the window is closed before.
async fn visit(window: &mut Browser, door: &Door) -> Result<Option<String>> {
    let Some(mut client) = window.reached().await? else { return Ok(None) };
    let mut login = None;
    let mut since = None;
    while client.addresses().await.is_some() {
        // It fails if the window closes meanwhile, as above.
        let Ok(cookies) = client.cookies(door).await else { break };
        login = header(&cookies, door);
        if login.is_none() {
            continue;
        }
        let all = door.cookies.iter().all(|name| cookies.iter().any(|cookie| cookie["name"] == *name));
        if all || since.get_or_insert_with(Instant::now).elapsed() > OTHERS {
            login = client.take(door).await?;
            window.gone().await?;
            break;
        }
    }
    Ok(login)
}

/// The cookies as a page would send them, if the login is there. The rest are given to anybody.
fn header(cookies: &[Value], door: &Door) -> Option<String> {
    let value = |name: &str| cookies.iter().find(|cookie| cookie["name"] == name)?["value"].as_str();
    value(door.cookies[0]).filter(|login| !login.is_empty())?;
    Some(door.cookies.iter().filter_map(|name| Some(format!("{name}={}", value(name)?))).collect::<Vec<_>>().join("; "))
}

/// Whether the login is saved, which in Windows is only known once the browser is closed. Values are encrypted there, but
/// names are not.
async fn signed(profile: &Path, door: &Door) -> bool {
    for file in SAVED {
        let saved = tokio::fs::read(profile.join(file)).await.unwrap_or_default();
        if saved.windows(door.saved.len()).any(|name| name == door.saved) {
            return true;
        }
    }
    false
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

    /// A browser without a window, somebody else who asks it, and its profile.
    async fn open(name: &str, page: &str) -> (Browser, Client, PathBuf) {
        let profile = std::env::temp_dir().join(format!("surco-{name}-{:x}", fastrand::u64(..)));
        let mut window = Browser::open(&profile, &["--headless=new", page]).unwrap();
        let client = window.reached().await.unwrap().unwrap();
        (window, client, profile)
    }

    fn cookie(name: &str, domain: &str) -> Value {
        json!({ "name": name, "value": "v", "domain": domain, "path": "/", "secure": true, "expires": 4_000_000_000_u32 })
    }

    async fn soon<T>(seconds: u64, work: impl Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(seconds), work).await.expect("it takes too long")
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn the_window_closes_at_once_with_the_login_and_only_the_login_leaves_the_browser() {
        let (mut window, mut page, profile) = open("login", "about:blank").await;
        let visiting = tokio::spawn(async move { visit(&mut window, &DEEZER).await });
        // The login only lasts this session, and Google's does not.
        let login = json!({ "name": "arl", "value": "v", "domain": ".deezer.com", "path": "/", "secure": true, "httpOnly": true });
        page.call("Storage.setCookies", json!({ "cookies": [login, cookie("SID", ".google.com")] })).await.unwrap();
        let begun = Instant::now();
        assert_eq!(soon(8, visiting).await.unwrap().unwrap().as_deref(), Some("arl=v"));
        println!("{:?}", begun.elapsed());
        // Or the next window would close at once, with this login.
        assert!(!signed(&profile, &DEEZER).await);
        let saved = SAVED.iter().find_map(|file| std::fs::read(profile.join(file)).ok()).unwrap();
        assert!(saved.windows(11).any(|host| host == b".google.com"));
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn spotifys_login_waits_a_moment_for_its_other_cookies_and_none_of_them_is_one_by_itself() {
        let all = ["sp_t", "sp_key", "sp_dc"];
        for (names, expected) in [(&all[..1], None), (&all[2..], Some("sp_dc=v")), (&all[..], Some("sp_dc=v; sp_key=v; sp_t=v"))] {
            let (mut window, mut page, profile) = open("cookies", "about:blank").await;
            let visiting = tokio::spawn(async move { visit(&mut window, &SPOTIFY).await });
            let cookies: Vec<_> = names.iter().map(|name| cookie(name, ".spotify.com")).collect();
            page.call("Storage.setCookies", json!({ "cookies": cookies })).await.unwrap();
            if expected.is_none() {
                tokio::time::sleep(OTHERS + Duration::from_secs(1)).await;
                assert!(!visiting.is_finished());
                let _ = page.call("Browser.close", json!({})).await;
            }
            assert_eq!(soon(10, visiting).await.unwrap().unwrap().as_deref(), expected);
            assert!(!signed(&profile, &SPOTIFY).await);
            std::fs::remove_dir_all(profile).unwrap();
        }
    }

    /// Google refuses to sign in otherwise. One that is headless always says so, and this one only has nowhere to show.
    #[cfg(target_os = "linux")]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn the_pages_are_not_told_that_the_browser_is_automated() {
        let profile = std::env::temp_dir().join(format!("surco-plain-{:x}", fastrand::u64(..)));
        let mut window = Browser::open(&profile, &["--ozone-platform=headless", "about:blank"]).unwrap();
        let mut page = window.reached().await.unwrap().unwrap();
        while page.addresses().await.unwrap().is_empty() {}
        page.attach().await.unwrap();
        let said = page.call("Runtime.evaluate", json!({ "expression": "navigator.webdriver" })).await.unwrap();
        assert_eq!(said["result"]["value"], false);
        drop(window);
        let _ = std::fs::remove_dir_all(profile);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn an_address_that_sends_to_another_at_once_is_seen() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let site = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/first?code=a", site.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut visitor, _)) = site.accept().await {
                let mut asked = [0; 4096];
                let read = visitor.read(&mut asked).await.unwrap_or(0);
                let first = asked[..read].starts_with(b"GET /first");
                let page = if first { "<script>location.replace('/second')</script>" } else { "" };
                let answer = format!("HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
                let _ = visitor.write_all(answer.as_bytes()).await;
            }
        });
        let (window, mut page, profile) = open("address", "about:blank").await;
        page.call("Target.createTarget", json!({ "url": address })).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let seen = page.addresses().await.unwrap();
        assert!(seen.contains(&address) && seen.iter().any(|seen| seen.ends_with("/second")), "{seen:?}");
        drop(window);
        let _ = std::fs::remove_dir_all(profile);
    }

    /// As after the app ended without closing it.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_browser_that_was_left_with_the_profile_gives_its_place() {
        let (mut left, _, profile) = open("left", "about:blank").await;
        let mut window = Browser::open(&profile, &["--headless=new", "about:blank"]).unwrap();
        assert!(window.reached().await.unwrap().is_some());
        assert!(left.child.try_wait().unwrap().is_some());
        drop(window);
        let _ = std::fs::remove_dir_all(profile);
    }

    #[test]
    fn tidal_code_is_only_taken_from_where_it_sends_back() {
        assert_eq!(tidal_code("https://tidal.com/android/login/auth?foo=1&code=new%2B456%3D&bar=2").as_deref(), Some("new+456="));
        assert_eq!(tidal_code("https://tidal.com/android/login/auth?error=denied"), None);
        assert_eq!(tidal_code("https://login.example/?next=https://tidal.com/android/login/auth?code=a"), None);
    }

    #[test]
    fn qobuz_urls_only_count_after_login() {
        for address in ["https://play.qobuz.com/discover", "https://play.qobuz.com/", "https://play.qobuz.com/my/music"] {
            assert!(is_signed_in_url(address));
        }
        for address in ["https://play.qobuz.com/login", "https://play.qobuz.com/login?redirect=%2Fdiscover", "https://play.qobuz.com/login/", "https://accounts.example/?next=https://play.qobuz.com/discover"] {
            assert!(!is_signed_in_url(address));
        }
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
    #[ignore = "network and Chromium"]
    async fn the_windows_stay_while_nobody_signs_in() {
        // Not only the pages to sign in: what the services give to anybody is not a login.
        let visits = [(&DEEZER, DEEZER.page), (&DEEZER, "https://www.deezer.com/"), (&SPOTIFY, SPOTIFY.page), (&SPOTIFY, "https://open.spotify.com/"), (&APPLE, APPLE.page)];
        let visits = visits.map(|(door, page)| async move {
            let (mut window, _, profile) = open("stays", page).await;
            let stays = tokio::time::timeout(Duration::from_secs(15), visit(&mut window, door)).await.is_err();
            drop(window);
            let _ = std::fs::remove_dir_all(profile);
            assert!(stays, "{page}");
        });
        futures_util::future::join_all(visits).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_wait_that_is_dropped_closes_the_window_and_signing_out_deletes_its_profile() {
        let (engine, dir) = engine("dropped");
        let profile = dir.join("sign-in");
        let mut window = Browser::open(&profile, &["--headless=new", "about:blank"]).unwrap();
        let visiting = tokio::spawn(async move { visit(&mut window, &DEEZER).await });
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(profile.exists() && !visiting.is_finished());
        visiting.abort();
        assert!(visiting.await.unwrap_err().is_cancelled());
        // What it started ends by itself once it is gone.
        soon(5, async { while browsers(&profile, false) { tokio::time::sleep(Duration::from_millis(50)).await } }).await;
        engine.sign_out().await.unwrap();
        assert!(!profile.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_window_the_user_closes_ends_the_wait() {
        // With its browser, or without it: on a Mac, or with one that stays in the background.
        for stays in [false, true] {
            let (mut window, mut page, profile) = open("closed", "about:blank").await;
            let visiting = tokio::spawn(async move { visit(&mut window, &DEEZER).await });
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert!(!visiting.is_finished());
            if stays {
                let open = page.pages().await.unwrap();
                page.call("Target.closeTarget", json!({ "targetId": open[0]["targetId"] })).await.unwrap();
            } else {
                assert!(browsers(&profile, true));
            }
            assert_eq!(soon(5, visiting).await.unwrap().unwrap(), None);
            let _ = std::fs::remove_dir_all(profile);
        }
    }
}
