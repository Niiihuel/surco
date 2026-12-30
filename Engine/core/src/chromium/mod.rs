//! The page that plays, on a computer: in a Chromium without a window, which is told through a pipe. A port could be used by the
//! other users of this computer.

use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, PipeReader, PipeWriter, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::deck::Browser;
use crate::{Engine, Error, Result, Service, Site};

mod login;
pub use login::sign_in;

/// Starts the browser, with what it reads and what it writes: its third file and its fourth, which the shell can set and the
/// standard library cannot.
#[cfg(unix)]
fn start(program: &Path, arguments: &[OsString]) -> std::io::Result<(Child, PipeWriter, PipeReader)> {
    const PIPE: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;
    let ((theirs, to), (out, ours)) = (std::io::pipe()?, std::io::pipe()?);
    let mut shell = Command::new("sh");
    let child = shell.args(["-c", PIPE]).arg(program).args(arguments).stdin(theirs).stdout(ours).stderr(Stdio::null()).spawn()?;
    Ok((child, to, out))
}

/// Starts the browser, with what it reads and what it writes, whose handles it inherits and is told.
#[cfg(windows)]
fn start(program: &Path, arguments: &[OsString]) -> std::io::Result<(Child, PipeWriter, PipeReader)> {
    use std::os::windows::io::{AsRawHandle as _, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: RawHandle, which: u32, flags: u32) -> i32;
    }
    const INHERIT: u32 = 1;
    let ((theirs, to), (out, ours)) = (std::io::pipe()?, std::io::pipe()?);
    let handles = [theirs.as_raw_handle(), ours.as_raw_handle()];
    for handle in handles {
        // SAFETY: both are open until the end of this function.
        if unsafe { SetHandleInformation(handle, INHERIT, INHERIT) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    let pipes = format!("--remote-debugging-io-pipes={},{}", handles[0] as usize, handles[1] as usize);
    let mut browser = Command::new(program);
    let child = browser.args(arguments).arg(pipes).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok((child, to, out))
}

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

const ARGUMENTS: [&str; 10] = [
    "--headless=new",
    "--remote-debugging-pipe",
    "--no-startup-window",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-sync",
    "--autoplay-policy=no-user-gesture-required",
    "--disable-background-timer-throttling",
    "--password-store=basic",
];

pub struct Chromium {
    /// Where the folder of each service goes.
    folder: PathBuf,
    page: Option<Page>,
}

impl Chromium {
    pub fn new(engine: &Engine) -> Self {
        Self { folder: engine.config.data_dir.clone(), page: None }
    }
}

impl Browser for Chromium {
    async fn open(&mut self, site: &Site) -> Result<mpsc::UnboundedReceiver<String>> {
        let program = find().ok_or_else(|| Error::Data("Install Chromium or Chrome to play here".into()))?;
        let (page, said) = Page::open(&program, &self.folder.join(site.service.folder()), site).await?;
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
        for service in Service::ALL {
            let _ = std::fs::remove_dir_all(self.folder.join(service.folder()));
        }
    }
}

pub(crate) fn find() -> Option<PathBuf> {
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

/// Has a new profile use the Widevine that a Chromium of this user already has. It installs it in each profile some minutes
/// after it opens, and a file in it says where it is. Chrome and Edge come with theirs.
#[cfg(target_os = "linux")]
fn lend_widevine(profile: &Path) -> std::io::Result<()> {
    const HINT: &str = "WidevineCdm/latest-component-updated-widevine-cdm";
    let Some(home) = std::env::home_dir() else { return Ok(()) };
    let known = ["chromium", "BraveSoftware/Brave-Browser"].map(|browser| home.join(".config").join(browser).join(HINT));
    if let Some(hint) = known.iter().find(|hint| hint.is_file()) {
        std::fs::create_dir_all(profile.join("WidevineCdm"))?;
        std::fs::copy(hint, profile.join(HINT))?;
    }
    Ok(())
}

/// The page, open in the browser.
struct Page {
    child: Child,
    to: PipeWriter,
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
    async fn open(program: &Path, profile: &Path, site: &Site) -> Result<(Self, mpsc::UnboundedReceiver<String>)> {
        private(profile)?;
        #[cfg(target_os = "linux")]
        lend_widevine(profile)?;
        let mut arguments = vec![OsString::from("--user-data-dir=")];
        arguments[0].push(profile);
        arguments.extend(ARGUMENTS.map(OsString::from));
        let (child, to, out) = start(program, &arguments)?;
        let ((answered, answers), (tell, said)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        // It ends with the browser.
        std::thread::spawn(move || {
            let mut out = BufReader::new(out);
            let mut message = Vec::new();
            while out.read_until(0, &mut message).is_ok_and(|read| read > 0) {
                message.pop();
                let Ok(heard) = serde_json::from_slice::<Value>(&message) else { return };
                if let Some(why) = heard["result"]["exceptionDetails"]["exception"]["description"].as_str() {
                    log::warn!("the player: {why}");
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
        if !site.login.is_empty() {
            // Without an end, so it is never written to the disk.
            // Apple's site reads its own from its code.
            let (name, domain, hidden, url) = match site.service {
                Service::AppleMusic => ("media-user-token", ".apple.com", false, "https://music.apple.com/"),
                _ => ("arl", ".deezer.com", true, "https://www.deezer.com/"),
            };
            let cookie = json!({ "name": name, "value": site.login, "domain": domain, "path": "/", "secure": true, "httpOnly": hidden, "url": url });
            page.ask("Storage.setCookies", json!({ "cookies": [cookie] })).await?;
        }
        let target = page.ask("Target.createTarget", json!({ "url": "about:blank" })).await?;
        let session = page.ask("Target.attachToTarget", json!({ "targetId": target["targetId"], "flatten": true })).await?;
        page.session = session["sessionId"].as_str().map(str::to_owned);
        page.ask("Runtime.enable", json!({})).await?;
        page.ask("Runtime.addBinding", json!({ "name": "surcoTell" })).await?;
        page.ask("Page.enable", json!({})).await?;
        page.ask("Page.addScriptToEvaluateOnNewDocument", json!({ "source": site.script })).await?;
        page.send("Page.navigate", json!({ "url": site.address }))?;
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
