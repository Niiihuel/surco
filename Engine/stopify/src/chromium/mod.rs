//! Deezer's site on a computer: in a Chromium without a window, which is told through a pipe. A port could be used by the
//! other users of this computer.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::deck::{Browser, PAGE, SCRIPT};
use crate::{Engine, Error, Result};

mod login;
pub use login::sign_in;

/// Chromium reads from the third file and writes to the fourth, which the shell can set and the standard library cannot.
const PIPE: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;

#[cfg(target_os = "windows")]
const BROWSERS: &[&str] = &[
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
];
#[cfg(target_os = "macos")]
const BROWSERS: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const BROWSERS: &[&str] = &["google-chrome-stable", "google-chrome", "chromium", "chromium-browser", "brave", "microsoft-edge-stable"];

pub struct Chromium {
    profile: PathBuf,
    page: Option<Page>,
}

impl Chromium {
    pub fn new(engine: &Engine) -> Self {
        Self { profile: engine.config.data_dir.join("deezer"), page: None }
    }
}

impl Browser for Chromium {
    async fn open(&mut self, login: &str) -> Result<mpsc::UnboundedReceiver<String>> {
        let program = find().ok_or_else(|| Error::Data("Install Chromium or Chrome to play here".into()))?;
        let (page, said) = Page::open(&program, &self.profile, login).await?;
        self.page = Some(page);
        Ok(said)
    }

    fn run(&mut self, code: &str) -> Result<()> {
        // Without a page there is nothing to pause or move.
        let Some(page) = &mut self.page else { return Ok(()) };
        page.send("Runtime.evaluate", json!({ "expression": code })).map(drop)
    }

    fn close(&mut self) {
        self.page = None;
    }

    fn forget(&mut self) {
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

fn find() -> Option<PathBuf> {
    let folders: Vec<PathBuf> = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    // Joined to a folder, a full path stays as it is.
    BROWSERS.iter().find_map(|name| folders.iter().map(|folder| folder.join(name)).find(|path| path.is_file()))
}

/// A folder no other user can look into.
fn private(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// Deezer's site, open in the browser.
struct Page {
    child: Child,
    to: ChildStdin,
    answers: mpsc::UnboundedReceiver<Value>,
    session: Option<String>,
    asked: u64,
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Page {
    // shortcut: started by `sh`, which Windows lacks; there it needs the handles of the pipe passed to it.
    async fn open(program: &Path, profile: &Path, login: &str) -> Result<(Self, mpsc::UnboundedReceiver<String>)> {
        private(profile)?;
        let mut folder = std::ffi::OsString::from("--user-data-dir=");
        folder.push(profile);
        let mut child = Command::new("sh")
            .args(["-c", PIPE])
            .arg(program)
            .arg(folder)
            .args(["--headless=new", "--remote-debugging-pipe", "--no-startup-window", "--no-first-run", "--no-default-browser-check"])
            .args(["--disable-extensions", "--disable-sync", "--autoplay-policy=no-user-gesture-required", "--disable-background-timer-throttling"])
            .arg("--password-store=basic")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (to, out) = child.stdin.take().zip(child.stdout.take()).expect("both were asked for");
        let ((answered, answers), (tell, said)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        // It ends with the browser.
        std::thread::spawn(move || {
            let mut out = BufReader::new(out);
            let mut message = Vec::new();
            while out.read_until(0, &mut message).is_ok_and(|read| read > 0) {
                message.pop();
                let Ok(heard) = serde_json::from_slice::<Value>(&message) else { return };
                if let Some(why) = heard["result"]["exceptionDetails"]["exception"]["description"].as_str() {
                    log::warn!("Deezer's player: {why}");
                }
                let gone = if heard["method"] == "Runtime.bindingCalled" {
                    tell.send(heard["params"]["payload"].as_str().unwrap_or_default().to_owned()).is_err()
                } else {
                    // Once the page is open nobody waits for them.
                    let _ = answered.send(heard);
                    false
                };
                if gone {
                    return;
                }
                message.clear();
            }
        });
        let mut page = Self { child, to, answers, session: None, asked: 0 };
        if !login.is_empty() {
            // Without an end, so it is never written to the disk.
            let cookie = json!({ "name": "arl", "value": login, "domain": ".deezer.com", "path": "/", "secure": true, "httpOnly": true });
            page.ask("Storage.setCookies", json!({ "cookies": [cookie] })).await?;
        }
        let target = page.ask("Target.createTarget", json!({ "url": "about:blank" })).await?;
        let session = page.ask("Target.attachToTarget", json!({ "targetId": target["targetId"], "flatten": true })).await?;
        page.session = session["sessionId"].as_str().map(str::to_owned);
        page.ask("Runtime.enable", json!({})).await?;
        page.ask("Runtime.addBinding", json!({ "name": "surcoTell" })).await?;
        page.ask("Page.enable", json!({})).await?;
        page.ask("Page.addScriptToEvaluateOnNewDocument", json!({ "source": SCRIPT })).await?;
        page.send("Page.navigate", json!({ "url": PAGE }))?;
        page.answers.close();
        Ok((page, said))
    }

    fn send(&mut self, method: &str, params: Value) -> Result<u64> {
        self.asked += 1;
        let mut message = json!({ "id": self.asked, "method": method, "params": params });
        if let Some(session) = &self.session {
            message["sessionId"] = json!(session);
        }
        let mut message = serde_json::to_vec(&message)?;
        message.push(0);
        self.to.write_all(&message)?;
        Ok(self.asked)
    }

    /// Before the page opens, when nothing else that is said matters.
    async fn ask(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.send(method, params)?;
        while let Some(mut answer) = self.answers.recv().await {
            if answer["id"] == id {
                return match answer["error"]["message"].as_str() {
                    Some(reason) => Err(Error::Data(format!("the browser refused {method}: {reason}"))),
                    None => Ok(answer["result"].take()),
                };
            }
        }
        Err(Error::Data("the browser closed too soon".into()))
    }
}

#[cfg(test)]
mod tests;
