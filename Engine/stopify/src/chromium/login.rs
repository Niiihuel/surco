//! Spotify's own sign-in page in a browser window, as the Android app has it in a web view.
//!
//! The window is a plain one. With a debugging port a browser tells every page it is automated, and
//! Google refuses to sign in there, so its cookies are read after it closes.
//!
//! The browser stays until the user signs out, for the next time: it is not a new one for Spotify, and Google may still know
//! the user. Only Spotify's login is taken out of it, because the engine renews it and that copy would be an old one.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::{Engine, Error, Result};

const PAGE: &str = "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F%3Ffrom%3Dsign-in";
/// Where only [`PAGE`] sends, once somebody signed in. A text of [`VISITED`] begins after the length of it, which ends in a zero.
const PLAYER: &[u8] = b"\0https://open.spotify.com/";
const BACK: &[u8] = b"from=sign-in";
/// Where the browser writes, some seconds later, the pages that are open.
const VISITED: &str = "Default/Sessions";
/// Where the browser saves its cookies, up to half a minute after it gets them. Windows has the second.
const SAVED: [&str; 2] = ["Default/Cookies", "Default/Network/Cookies"];

/// The browser that is asked for the cookies opens Spotify's page again, by [`KEEP`]. With a network the page would get new
/// ones for itself, and those already read could stop being good.
const ALONE: &str = "--host-resolver-rules=MAP * ~NOTFOUND";

/// Without it a browser forgets, when it opens again, the cookies that last one session.
const KEEP: &str = "--restore-last-session";

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Browser(Child);

impl Browser {
    fn open(profile: &Path, args: &[&str]) -> Result<Self> {
        let program = super::find().ok_or_else(|| Error::Data("install Chromium or Chrome to sign in".into()))?;
        let mut folder = std::ffi::OsString::from("--user-data-dir=");
        folder.push(profile);
        let mut command = Command::new(program);
        command.arg(folder).args(["--no-first-run", "--no-default-browser-check", "--password-store=basic"]).args(args);
        Ok(Self(command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?))
    }

    /// Asks it to close as the user would, so it saves its cookies. Another signal ends it before it does.
    async fn close(&mut self) -> Result<()> {
        let id = self.0.id().to_string();
        let ask = if cfg!(windows) { Command::new("taskkill").args(["/PID", &id]).output() } else { Command::new("kill").args(["-INT", &id]).output() };
        ask?;
        self.gone().await
    }

    /// Waits for it, but not for long.
    async fn gone(&mut self) -> Result<()> {
        for _ in 0..50 {
            if self.0.try_wait()?.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Opens Spotify's sign-in page in a window of the browser, and signs the engine in once the user has done it there, or has
/// closed the window.
pub async fn sign_in(engine: &Engine) -> Result<()> {
    let cookies = visit(engine, &["--window-size=1000,800", PAGE]).await?;
    if !cookies.iter().any(|(name, _)| name == "sp_dc") {
        return Err(Error::Auth("the window closed before anybody signed in".into()));
    }
    let cookies: Vec<String> = cookies.iter().map(|(name, value)| format!("{name}={value}")).collect();
    engine.sign_in(&cookies.join("; ")).await
}

/// Spotify's cookies after the user's visit.
async fn visit(engine: &Engine, args: &[&str]) -> Result<Vec<(String, String)>> {
    let profile = engine.config.data_dir.join(crate::SIGN_IN);
    super::private(&profile)?;
    // The last time it was sent back too.
    let _ = std::fs::remove_dir_all(profile.join(VISITED));
    let mut window = Browser::open(&profile, args)?;
    while window.0.try_wait()?.is_none() {
        if sent_back(&profile) || signed(&profile).await {
            window.close().await?;
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    drop(window);
    let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));
    let mut reader = Browser::open(&profile, &["--headless=new", "--remote-debugging-port=0", KEEP, ALONE, "about:blank"])?;
    let cookies = tokio::time::timeout(Duration::from_secs(20), async { take(&mut connect(&profile).await?).await }).await;
    reader.gone().await?;
    drop(reader);
    // The next window would close at once, with a login that is old by then.
    if signed(&profile).await {
        let _ = std::fs::remove_dir_all(&profile);
    }
    cookies.unwrap_or_else(|_| Err(Error::Data("the browser did not give its cookies".into())))
}

/// Whether Spotify's page is done. The browser has the login by then, but only saves it every half a minute, or as it closes.
fn sent_back(profile: &Path) -> bool {
    let files = std::fs::read_dir(profile.join(VISITED)).into_iter().flatten().flatten();
    files.filter_map(|file| std::fs::read(file.path()).ok()).any(|pages| ends_in_player(&pages))
}

fn ends_in_player(pages: &[u8]) -> bool {
    pages.windows(PLAYER.len()).enumerate().filter(|(_, text)| *text == PLAYER).any(|(at, _)| {
        let rest = &pages[at + PLAYER.len()..];
        let address = &rest[..rest.iter().position(|byte| !byte.is_ascii_graphic()).unwrap_or(rest.len())];
        address.windows(BACK.len()).any(|text| text == BACK)
    })
}

/// Whether the cookie of an account is saved. Values are encrypted there, but names are not. The web
/// player being open says nothing: it opens without an account too.
async fn signed(profile: &Path) -> bool {
    for file in SAVED {
        let saved = tokio::fs::read(profile.join(file)).await.unwrap_or_default();
        if saved.windows(5).any(|name| name == b"sp_dc") {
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

/// Spotify's cookies. Those that are the login are deleted from the browser, which closes.
async fn take(socket: &mut Socket) -> Result<Vec<(String, String)>> {
    let mut cookies = ask(socket, "Storage.getCookies", json!({})).await?["cookies"].take();
    let cookies = cookies.as_array_mut().ok_or_else(|| Error::Data("the browser did not give its cookies".into()))?;
    cookies.retain(|cookie| cookie["domain"].as_str().is_some_and(|domain| domain.ends_with(".spotify.com")));
    let pair = |cookie: &Value| Some((cookie["name"].as_str()?.to_owned(), cookie["value"].as_str()?.to_owned()));
    let found = cookies.iter().filter_map(pair).filter(|(name, _)| ["sp_dc", "sp_key", "sp_t"].contains(&name.as_str())).collect();
    // One that expired long ago takes the place of the one that is there, and goes with it.
    cookies.retain(|cookie| cookie["name"] == "sp_dc" || cookie["name"] == "sp_key");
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

    use super::*;

    fn engine(name: &str) -> (std::sync::Arc<Engine>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("stopify-{name}-{:x}", fastrand::u64(..)));
        let config = crate::Config { data_dir: dir.clone(), device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: true };
        (Engine::new(config).unwrap(), dir)
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn the_window_closes_once_the_login_is_saved_and_only_the_login_leaves_the_browser() {
        let (engine, dir) = engine("login");
        let profile = dir.join("sign-in");
        let visiting = tokio::spawn(async move { visit(&engine, &["--headless=new", "--remote-debugging-port=0", "about:blank"]).await });
        // The part of Spotify's page.
        let mut page = connect(&profile).await.unwrap();
        // The login only lasts this session, and Google's does not.
        let login = json!({ "name": "sp_dc", "value": "v", "domain": ".spotify.com", "path": "/", "secure": true, "httpOnly": true });
        let other = json!({ "name": "SID", "value": "g", "domain": ".google.com", "path": "/", "secure": true, "expires": 4_000_000_000_u32 });
        ask(&mut page, "Storage.setCookies", json!({ "cookies": [login, other] })).await.unwrap();
        let cookies = tokio::time::timeout(Duration::from_secs(50), visiting).await.unwrap().unwrap().unwrap();
        assert_eq!(cookies, [("sp_dc".to_owned(), "v".to_owned())]);
        // Or the next window would close at once, with this login.
        assert!(!signed(&profile).await);
        let saved = SAVED.iter().find_map(|file| std::fs::read(profile.join(file)).ok()).unwrap();
        assert!(saved.windows(11).any(|host| host == b".google.com"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_player_after_the_sign_in_page_counts() {
        assert!(ends_in_player(b"\x34\0\0\0https://open.spotify.com/intl-es/?from=sign-in\0\0"));
        assert!(!ends_in_player(b"\x19\0\0\0https://open.spotify.com/\0from=sign-in"));
        assert!(!ends_in_player(format!("\0{PAGE}\0").as_bytes()));
        assert!(!ends_in_player(b"\0https://accounts.spotify.com/en/login?continue=https://open.spotify.com/?from=sign-in"));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "network and Chromium"]
    async fn the_window_closes_soon_once_spotify_sends_back_and_its_cookies_are_saved() {
        let (engine, dir) = engine("back");
        let begun = std::time::Instant::now();
        // As nobody signs in, Spotify only gives the cookie that anybody gets.
        let cookies = visit(&engine, &["--headless=new", "https://open.spotify.com/?from=sign-in"]).await.unwrap();
        assert_eq!(cookies.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["sp_t"]);
        println!("{:?}", begun.elapsed());
        assert!(begun.elapsed() < Duration::from_secs(15));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "network and Chromium"]
    async fn the_window_stays_while_the_player_is_open_without_an_account() {
        let (engine, dir) = engine("nobody");
        let profile = dir.join("sign-in");
        let visiting = tokio::spawn(async move { visit(&engine, &["--headless=new", "https://open.spotify.com/"]).await });
        // Longer than a browser takes to save the cookies the player gives to anybody.
        tokio::time::sleep(Duration::from_secs(40)).await;
        assert!(profile.join("Default/IndexedDB/https_open.spotify.com_0.indexeddb.leveldb").exists() && !visiting.is_finished());
        visiting.abort();
        assert!(visiting.await.unwrap_err().is_cancelled());
        // Its other processes write for a moment more.
        tokio::time::sleep(Duration::from_secs(1)).await;
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_wait_that_is_dropped_closes_the_window_and_signing_out_deletes_its_profile() {
        let (engine, dir) = engine("dropped");
        let profile = dir.join("sign-in");
        let same = engine.clone();
        let visiting = tokio::spawn(async move { visit(&same, &["--headless=new", "about:blank"]).await });
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(profile.exists() && !visiting.is_finished());
        visiting.abort();
        assert!(visiting.await.unwrap_err().is_cancelled());
        let left = Command::new("pgrep").args(["-f", &format!("user-data-dir={} --no-first-run", profile.display())]).status().unwrap();
        assert!(!left.success());
        engine.sign_out().await.unwrap();
        assert!(!profile.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_window_the_user_closes_ends_the_wait() {
        let (engine, dir) = engine("closed");
        let profile = dir.join("sign-in");
        let visiting = tokio::spawn(async move { visit(&engine, &["--headless=new", "about:blank"]).await });
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!visiting.is_finished());
        Command::new("pkill").args(["-f", &format!("user-data-dir={} --no-first-run", profile.display())]).status().unwrap();
        let cookies = tokio::time::timeout(Duration::from_secs(20), visiting).await.unwrap().unwrap().unwrap();
        assert_eq!(cookies, []);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
