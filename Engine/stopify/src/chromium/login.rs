//! The own sign-in page of Deezer or of Spotify in a browser window, as the phones have it in a web view.
//!
//! The window is a plain one. With a debugging port a browser tells every page it is automated, and
//! Google refuses to sign in there, so its cookies are read after it closes.
//!
//! The browser stays until the user signs out, for the next time: it is not a new one for either, and Google may still know
//! the user. Only the login is taken out of it, or the next window would close at once with that one.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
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
const BACK: &[u8] = b"from=sign-in";

fn door(service: Service) -> &'static Door {
    match service {
        Service::Deezer => &DEEZER,
        Service::Spotify => &SPOTIFY,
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
        #[cfg(unix)]
        Command::new("kill").args(["-INT", &self.0.id().to_string()]).output()?;
        #[cfg(windows)]
        end(self.0.id());
        self.gone().await
    }

    /// Waits for it, but not for long.
    async fn gone(&mut self) -> Result<()> {
        for _ in 0..100 {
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
    let door = door(engine.service());
    // Spotify leaves the English of its address for the language of the browser on the way back from other pages.
    let login = visit(engine, door, &["--window-size=1000,800", "--accept-lang=en-US,en", door.page]).await?;
    engine.sign_in(&login.ok_or_else(|| Error::Auth("the window closed before anybody signed in".into()))?).await
}

/// The login and what goes with it, as a page would send them, if there is one after the user's visit.
async fn visit(engine: &Engine, door: &Door, args: &[&str]) -> Result<Option<String>> {
    let profile = engine.config.data_dir.join(crate::SIGN_IN);
    super::private(&profile)?;
    // The last time it was sent back too.
    let visited = profile.join(VISITED);
    let _ = if cfg!(windows) { std::fs::remove_file(visited) } else { std::fs::remove_dir_all(visited) };
    let mut window = Browser::open(&profile, args)?;
    while window.0.try_wait()?.is_none() {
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
        let dir = std::env::temp_dir().join(format!("stopify-{name}-{:x}", fastrand::u64(..)));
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
