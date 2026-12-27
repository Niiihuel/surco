//! Spotify's own sign-in page in a browser window, as the Android app has it in a web view.
//!
//! The window is a plain one. With a debugging port a browser tells every page it is automated, and
//! Google refuses to sign in there, so its cookies are read after it closes.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::{Engine, Error, Result};

const PAGE: &str = "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
/// Where the browser saves its cookies, up to half a minute after it gets them. Windows has the second.
const SAVED: [&str; 2] = ["Default/Cookies", "Default/Network/Cookies"];

/// The browser that is asked for the cookies opens Spotify's page again, by [`KEEP`]. With a network the page would get new
/// ones for itself, and those already read could stop being good.
const ALONE: &str = "--host-resolver-rules=MAP * ~NOTFOUND";

/// Without it a browser forgets, when it opens again, the cookies that last one session.
const KEEP: &str = "--restore-last-session";

struct Browser(Child);

impl Browser {
    fn open(profile: &Path, args: &[&str]) -> Result<Self> {
        let program = super::find().ok_or_else(|| Error::Data("install Chromium or Chrome to sign in".into()))?;
        let mut folder = std::ffi::OsString::from("--user-data-dir=");
        folder.push(profile);
        let mut command = Command::new(program);
        command.arg(folder).args(["--no-first-run", "--no-default-browser-check", "--password-store=basic", KEEP]).args(args);
        Ok(Self(command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?))
    }

    /// Asks it to close, so it saves its cookies.
    async fn close(&mut self) -> Result<()> {
        let id = self.0.id().to_string();
        let ask = if cfg!(windows) { Command::new("taskkill").args(["/PID", &id]).output() } else { Command::new("kill").arg(&id).output() };
        ask?;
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

/// Deleted at the end: the account is not left signed in there.
struct Profile(PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        // The browser's other processes write for a moment more.
        for _ in 0..10 {
            if std::fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        log::warn!("the sign-in profile was not deleted: {}", self.0.display());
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
    let folder = engine.config.data_dir.join("sign-in");
    if folder.exists() {
        std::fs::remove_dir_all(&folder)?;
    }
    super::private(&folder)?;
    let profile = Profile(folder);
    let mut window = Browser::open(&profile.0, args)?;
    while window.0.try_wait()?.is_none() {
        if signed(&profile.0).await {
            window.close().await?;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    drop(window);
    let _ = std::fs::remove_file(profile.0.join("DevToolsActivePort"));
    let reader = Browser::open(&profile.0, &["--headless=new", "--remote-debugging-port=0", ALONE, "about:blank"])?;
    let cookies = tokio::time::timeout(Duration::from_secs(20), read(&profile.0)).await;
    let _ = tokio::task::spawn_blocking(move || drop((reader, profile))).await;
    cookies.unwrap_or_else(|_| Err(Error::Data("the browser did not give its cookies".into())))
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

async fn read(profile: &Path) -> Result<Vec<(String, String)>> {
    let lost = |error: tokio_tungstenite::tungstenite::Error| Error::Network(error.to_string());
    let address = loop {
        let text = tokio::fs::read_to_string(profile.join("DevToolsActivePort")).await.unwrap_or_default();
        if let Some((port, path)) = text.split_once('\n') {
            break format!("ws://127.0.0.1:{port}{path}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let (mut socket, _) = tokio_tungstenite::connect_async(address).await.map_err(lost)?;
    let ask = json!({ "id": 1, "method": "Storage.getCookies" });
    socket.send(Message::text(ask.to_string())).await.map_err(lost)?;
    while let Some(message) = socket.next().await {
        let Message::Text(text) = message.map_err(lost)? else { continue };
        let answer: Value = serde_json::from_str(&text)?;
        let cookies = answer["result"]["cookies"].as_array().ok_or_else(|| Error::Data("the browser did not give its cookies".into()))?;
        return Ok(cookies
            .iter()
            .filter(|cookie| cookie["domain"].as_str().is_some_and(|domain| domain.ends_with(".spotify.com")))
            .filter_map(|cookie| Some((cookie["name"].as_str()?.to_owned(), cookie["value"].as_str()?.to_owned())))
            .filter(|(name, _)| ["sp_dc", "sp_key", "sp_t"].contains(&name.as_str()))
            .collect());
    }
    Err(Error::Data("the browser closed too soon".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(name: &str) -> (std::sync::Arc<Engine>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("stopify-{name}-{:x}", fastrand::u64(..)));
        let config = crate::Config { data_dir: dir.clone(), device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: true };
        (Engine::new(config).unwrap(), dir)
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn the_window_closes_once_the_cookie_is_saved_and_even_a_session_cookie_is_read() {
        let (engine, dir) = engine("login");
        let profile = dir.join("sign-in");
        let visiting = tokio::spawn(async move { visit(&engine, &["--headless=new", "--remote-debugging-port=0", "about:blank"]).await });
        // The part of Spotify's page.
        while !read(&profile).await.is_ok_and(|cookies| cookies.is_empty()) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let port = std::fs::read_to_string(profile.join("DevToolsActivePort")).unwrap();
        let (port, path) = port.split_once('\n').unwrap();
        let (mut page, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}{path}")).await.unwrap();
        let cookie = json!({ "name": "sp_dc", "value": "v", "domain": ".spotify.com", "path": "/", "secure": true, "httpOnly": true });
        let set = json!({ "id": 1, "method": "Storage.setCookies", "params": { "cookies": [cookie] } });
        page.send(Message::text(set.to_string())).await.unwrap();
        page.next().await.unwrap().unwrap();
        let cookies = tokio::time::timeout(Duration::from_secs(50), visiting).await.unwrap().unwrap().unwrap();
        assert_eq!(cookies, [("sp_dc".to_owned(), "v".to_owned())]);
        assert!(!profile.exists());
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
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs Chromium"]
    async fn a_wait_that_is_dropped_closes_the_window_and_deletes_its_profile() {
        let (engine, dir) = engine("dropped");
        let profile = dir.join("sign-in");
        let visiting = tokio::spawn(async move { visit(&engine, &["--headless=new", "about:blank"]).await });
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(profile.exists() && !visiting.is_finished());
        visiting.abort();
        assert!(visiting.await.unwrap_err().is_cancelled());
        let left = Command::new("pgrep").args(["-f", &format!("user-data-dir={} --no-first-run", profile.display())]).status().unwrap();
        assert!(!left.success() && !profile.exists());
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
