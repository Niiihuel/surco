//! The web player's way in: a code from its secrets and Spotify's clock, traded for two tokens.
//! With the account's `sp_dc` cookie the tokens are the account's; without it, anonymous.

use std::time::Duration;

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::APP_VERSION;
use crate::service::Service;
use crate::{BROWSER, Error, Result, Shared, now_ms};

const PLAYER: &str = "https://open.spotify.com/";
/// What is told when Spotify refuses the saved login.
const LOGIN_ENDED: &str = "Spotify ended this login. Sign in again.";
/// Leave room for other attempts if the first refresh fails.
const RENEW_BEFORE_MS: u64 = 300_000;

/// Where the secrets the web player's code is built from are kept, by version.
const SECRETS: &str = "https://raw.githubusercontent.com/xyloflake/spot-secrets-go/main/secrets/secretDict.json";
/// The newest when this was written (2026-12-29), for whoever cannot read that list the first time.
const SECRET: (u32, [u8; 26]) =
    (61, [44, 55, 47, 42, 70, 40, 34, 114, 76, 74, 50, 111, 120, 97, 75, 76, 94, 102, 43, 69, 49, 120, 118, 80, 64, 78]);

#[derive(Clone)]
pub struct Session {
    pub access: String,
    pub client: String,
    pub expires_ms: u64,
    /// The earliest time to try an early renewal. An expired or refused access token always takes precedence.
    pub retry_ms: u64,
}

impl Session {
    pub fn refresh_in(&self, now: u64) -> u64 {
        let due = self.expires_ms.saturating_sub(RENEW_BEFORE_MS);
        due.max(self.retry_ms).min(self.expires_ms).saturating_sub(now)
    }

    /// What every request of the web player goes with.
    pub fn headers(&self) -> [(&'static str, String); 4] {
        [
            ("authorization", format!("Bearer {}", self.access)),
            ("client-token", self.client.clone()),
            ("app-platform", "WebPlayer".into()),
            ("spotify-app-version", APP_VERSION.into()),
        ]
    }
}

/// Only the player's cookies go to the player. A new sign-in stays separate from the saved account until it succeeds.
fn player_cookies(cookies: &str) -> Option<String> {
    let mut header = format!("sp_dc={}", cookie(cookies, "sp_dc")?);
    for name in ["sp_key", "sp_t"] {
        if let Some(value) = cookie(cookies, name) {
            header.push_str(&format!("; {name}={value}"));
        }
    }
    Some(header)
}

/// `kept` says that these cookies are the saved ones, so what Spotify changes in them is saved at once.
async fn player_request(shared: &Shared, request: reqwest::RequestBuilder, cookies: &mut String, kept: bool) -> Result<reqwest::Response> {
    let request = request.header("User-Agent", BROWSER);
    let Some(header) = player_cookies(cookies) else { return shared.patience.send(request).await };
    let response = shared.patience.send(request.header("Cookie", header)).await?;
    if !response.url().as_str().starts_with(PLAYER) {
        return Err(Error::Data("Spotify redirected the session request".into()));
    }
    // A song change can cancel the next await. Save a rotation before even reading the body.
    let headers = response.headers().get_all("set-cookie").iter().filter_map(|value| value.to_str().ok());
    save_rotation(cookies, headers, kept.then_some(shared));
    Ok(response)
}

fn save_rotation<'a>(cookies: &mut String, headers: impl IntoIterator<Item = &'a str>, saved: Option<&Shared>) {
    // It is still good while the app runs if the disk does not take it.
    if renew(cookies, headers)
        && let Some(shared) = saved
        && let Err(error) = shared.change(Service::Spotify, |account| account.login.clone_from(cookies))
    {
        log::warn!("Spotify's new login was not kept: {error}");
    }
}

/// Each number of a secret turned by its place, so the key is the same one the player uses.
fn key(secret: impl Iterator<Item = u64>) -> String {
    secret.enumerate().map(|(place, number)| (number ^ (place as u64 % 33 + 9)).to_string()).collect()
}

/// The newest of [`SECRETS`], as the key it makes.
async fn listed(http: &reqwest::Client) -> Result<(u32, String)> {
    let secrets: Value = http.get(SECRETS).timeout(Duration::from_secs(5)).send().await?.error_for_status()?.json().await?;
    let (version, secret) = secrets
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(version, secret)| Some((version.parse::<u32>().ok()?, secret.as_array()?)))
        .max_by_key(|(version, _)| *version)
        .ok_or_else(|| Error::Data("no Spotify secret".into()))?;
    Ok((version, key(secret.iter().filter_map(Value::as_u64))))
}

/// Spotify goes on taking the last secret known for some time, so a list that cannot be read does not end a session.
fn or_known(listed: Result<(u32, String)>, shared: &Shared) -> (u32, String) {
    let known = shared.store.read(|saved| saved.secret.clone());
    match listed {
        Ok(secret) => {
            if known.as_ref() != Some(&secret)
                && let Err(error) = shared.store.update(|saved| saved.secret = Some(secret.clone()))
            {
                log::warn!("Spotify's secret was not kept: {error}");
            }
            secret
        }
        Err(error) => {
            log::warn!("Spotify's secrets cannot be read: {error}");
            known.unwrap_or_else(|| (SECRET.0, key(SECRET.1.into_iter().map(u64::from))))
        }
    }
}

/// When Spotify says it is, in epoch milliseconds.
fn clock(response: &reqwest::Response) -> Option<u64> {
    let date = response.headers().get("date")?.to_str().ok()?;
    chrono::DateTime::parse_from_rfc2822(date).ok()?.timestamp_millis().try_into().ok()
}

pub async fn create(shared: &Shared, cookies: &mut String, kept: bool) -> Result<Session> {
    let http = &shared.http;
    // Spotify's clock, which a wrong one on this machine does not change. Its page refuses a login that ended, but only what
    // is answered to the code below tells that for certain.
    let (listed, front) = tokio::join!(listed(http), player_request(shared, http.get(PLAYER), cookies, kept));
    let (version, key) = or_known(listed, shared);
    let front = match front {
        Err(error @ Error::Network(_)) => return Err(error),
        front => front.ok(),
    };
    let code = totp(key.as_bytes(), front.as_ref().and_then(clock).unwrap_or_else(now_ms) / 1000);

    let signed = cookie(cookies, "sp_dc").is_some();
    let request = http
        .get("https://open.spotify.com/api/token")
        .query(&[("reason", "transport"), ("productType", "web-player"), ("totp", &code), ("totpServer", &code), ("totpVer", &version.to_string())])
        .header("Referer", PLAYER);
    let response = player_request(shared, request, cookies, kept).await?;
    if signed && response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(ended());
    }
    if !response.status().is_success() {
        // Not `Auth`: Spotify may be busy, and the login is still good.
        return Err(Error::Http { status: response.status().as_u16(), body: "Spotify gave no token".into() });
    }
    let now = clock(&response).unwrap_or_else(now_ms);
    let token: Value = response.json().await?;
    let received = now_ms();
    let (access, lasts) = access_token(&token, signed, now)?;

    let body = json!({ "client_data": { "client_version": APP_VERSION, "client_id": token["clientId"], "js_sdk_data": {
        "device_brand": "unknown", "device_model": "unknown", "os": "macos", "os_version": "10.15.7",
        "device_id": shared.store.read(|saved| saved.spotify_device.clone()), "device_type": "computer" } } });
    let ask = http.post("https://clienttoken.spotify.com/v1/clienttoken").header("User-Agent", BROWSER).header("Accept", "application/json");
    let granted: Value = shared.patience.send(ask.json(&body)).await?.error_for_status()?.json().await?;
    let client = granted["granted_token"]["token"].as_str().ok_or_else(|| Error::Data("Spotify refused the client token".into()))?;
    Ok(Session {
        access: access.to_owned(),
        client: client.to_owned(),
        expires_ms: received + lasts,
        // The normal margin must never consume a whole short-lived token.
        retry_ms: received + lasts / 2,
    })
}

/// The token, and for how many milliseconds from `now`, Spotify's, it is good.
fn access_token(token: &Value, signed: bool, now: u64) -> Result<(&str, u64)> {
    let access = token["accessToken"].as_str().filter(|access| !access.is_empty()).ok_or_else(|| Error::Data("Spotify sent no token".into()))?;
    if signed {
        match token["isAnonymous"].as_bool() {
            Some(true) => return Err(ended()),
            Some(false) => {}
            None => return Err(Error::Data("Spotify did not identify this session".into())),
        }
    }
    let expires = token["accessTokenExpirationTimestampMs"].as_u64().filter(|expires| *expires > now);
    Ok((access, expires.ok_or_else(|| Error::Data("Spotify sent no usable expiry".into()))? - now))
}

fn ended() -> Error {
    Error::Auth(LOGIN_ENDED.into())
}

/// Keep replacements, including short device cookies. A deletion marker is never a login.
fn renew<'a>(cookies: &mut String, headers: impl IntoIterator<Item = &'a str>) -> bool {
    let mut changed = false;
    for header in headers {
        let mut parts = header.split(';');
        let Some((name @ ("sp_dc" | "sp_key" | "sp_t"), value)) = parts.next().and_then(|pair| pair.trim().split_once('=')) else { continue };
        let deleted = matches!(value, "" | "deleted") || parts.any(|part| part.trim().eq_ignore_ascii_case("max-age=0"));
        if (name == "sp_dc" && (deleted || value.len() < 20)) || cookie(cookies, name) == (!deleted).then_some(value) {
            continue;
        }
        let kept = cookies.split(';').map(str::trim).filter(|pair| !pair.is_empty() && pair.split('=').next() != Some(name));
        let pair = format!("{name}={value}");
        *cookies = kept.chain((!deleted).then_some(pair.as_str())).collect::<Vec<_>>().join("; ");
        changed = true;
    }
    changed
}

fn cookie<'a>(cookies: &'a str, name: &str) -> Option<&'a str> {
    cookies
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, value)| *key == name && !value.is_empty())
        .map(|(_, value)| value)
}

/// The cookies to sign in with, if there is a login among those of a browser, which come as `name=value; name=value`.
pub fn login(cookies: &str) -> Option<String> {
    let header = player_cookies(cookies)?;
    // It goes into an HTTP header, so anything that is not plain text is refused here.
    let plain = header.bytes().all(|byte| (0x20..0x7f).contains(&byte));
    (plain && cookie(&header, "sp_dc")?.len() >= 20).then_some(header)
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
    use crate::store::Store;
    use crate::{Config, Engine};
    use super::super::REFUSED_MS;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    const LOGIN: &str = "sp_dc=original_123456789012345";
    const ROTATED: &str = "sp_dc=replaced_123456789012345";

    fn engine() -> Arc<Engine> {
        let data_dir = std::env::temp_dir().join(format!("stopify-session-{:x}", fastrand::u64(..)));
        let engine = Engine::new(Config { data_dir, language: "en".into() }).unwrap();
        engine.store.update(|saved| (saved.service, saved.spotify.login) = (Service::Spotify, LOGIN.into())).unwrap();
        engine
    }

    fn session(access: &str) -> Session {
        Session { access: access.into(), client: "client".into(), expires_ms: now_ms() + 3_600_000, retry_ms: 0 }
    }

    #[test]
    fn only_player_cookies_follow_their_latest_values() {
        let mut cookies = format!("{LOGIN}; sp_key=old; sp_t=a; other=ignored");
        renew(&mut cookies, ["sp_t=b; Path=/", "sp_key=new; Secure", "other=unrelated"]);
        assert_eq!(player_cookies(&cookies).unwrap(), format!("{LOGIN}; sp_key=new; sp_t=b"));
        renew(&mut cookies, ["sp_key=old; Max-Age=0", "sp_t=; Path=/"]);
        assert_eq!(player_cookies(&cookies).unwrap(), LOGIN);
        assert!(player_cookies("sp_key=k; sp_t=t").is_none());
    }

    #[test]
    fn an_incomplete_response_is_not_a_logout() {
        let mut token = json!({ "accessToken": "x", "accessTokenExpirationTimestampMs": 11_000 });
        assert!(matches!(access_token(&token, true, 1_000), Err(Error::Data(_))));
        token["isAnonymous"] = true.into();
        assert!(matches!(access_token(&token, true, 1_000), Err(Error::Auth(_))));
        assert!(access_token(&token, false, 1_000).is_ok());
        token["isAnonymous"] = false.into();
        assert_eq!(access_token(&token, true, 1_000).unwrap(), ("x", 10_000));
        assert!(matches!(access_token(&token, true, 11_000), Err(Error::Data(_))));
    }

    #[tokio::test]
    async fn a_rotation_survives_an_interrupted_renewal_and_a_restart() {
        let engine = engine();
        let mut attempt = LOGIN.to_owned();
        save_rotation(&mut attempt, [ROTATED], None);
        assert_eq!(engine.store.read(|saved| saved.spotify.login.clone()), LOGIN);
        let shared = &engine.shared;
        let result = engine.spotify.session_with(|mut cookies| async move {
            save_rotation(&mut cookies, [ROTATED], Some(shared));
            Err(Error::Network("lost the response".into()))
        }).await;
        assert!(matches!(result, Err(Error::Network(_))));
        assert!(engine.signed_in());
        let reopened = Store::open(&engine.config.data_dir).unwrap();
        assert_eq!(reopened.read(|saved| saved.spotify.login.clone()), ROTATED);
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn an_early_failure_uses_the_valid_token_only_until_expiry_or_refusal() {
        let engine = engine();
        let old = Session { expires_ms: now_ms() + 15_000, ..session("old") };
        *engine.spotify.session.lock().await = Some(old.clone());
        let current = engine.spotify.session_with(|_| async { Err(ended()) }).await.unwrap();
        assert_eq!(current.access, old.access);
        assert_eq!(current.refresh_in(old.expires_ms - 1), 1);
        assert_eq!(current.refresh_in(old.expires_ms), 0);
        assert!(engine.signed_in());
        let calls = Cell::new(0);
        let issue = |_| {
            calls.set(calls.get() + 1);
            async { Ok(session("new")) }
        };
        assert_eq!(engine.spotify.session_with(issue).await.unwrap().access, "old");
        engine.spotify.expire(&old).await;
        let (first, second) = tokio::join!(engine.spotify.session_with(issue), engine.spotify.session_with(issue));
        assert_eq!(first.unwrap().access, "new");
        assert_eq!(second.unwrap().access, "new");
        engine.spotify.expire(&old).await;
        assert_eq!(engine.spotify.session_with(issue).await.unwrap().access, "new");
        assert_eq!(calls.get(), 1);
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn a_single_refusal_is_confirmed_with_the_rotated_login_before_notifying() {
        let engine = engine();
        let ended_events = engine.moves();
        let shared = &engine.shared;
        let result = engine.spotify.session_with(|mut cookies| async move {
            if cookies == LOGIN {
                save_rotation(&mut cookies, [ROTATED], Some(shared));
                return Err(ended());
            }
            assert_eq!(cookies, ROTATED);
            Ok(session("recovered"))
        }).await.unwrap();
        assert_eq!(result.access, "recovered");
        assert!(engine.signed_in() && !ended_events.has_changed().unwrap());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn losing_the_network_during_confirmation_keeps_the_account() {
        let engine = engine();
        let events = engine.moves();
        let first = Cell::new(true);
        let result = engine.spotify.session_with(|cookies| {
            assert_eq!(cookies, LOGIN);
            let refused = first.replace(false);
            async move { if refused { Err(ended()) } else { Err(Error::Network("offline".into())) } }
        }).await;
        assert!(matches!(result, Err(Error::Network(_))));
        assert!(engine.signed_in() && !events.has_changed().unwrap());
        let recovered = engine.spotify.session_with(|_| async { Ok(session("recovered")) }).await.unwrap();
        assert_eq!(recovered.access, "recovered");
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn only_confirmed_refusal_switches_to_guest_and_the_guest_never_overwrites_the_account() {
        let engine = engine();
        let mut ended_events = engine.moves();
        let calls = Cell::new(0);
        let issue = |cookies: String| {
            calls.set(calls.get() + 1);
            async move {
                if cookies.is_empty() { Ok(session("guest")) } else { Err(ended()) }
            }
        };
        assert_eq!(engine.spotify.session_with(issue).await.unwrap().access, "guest");
        assert!(!engine.signed_in() && ended_events.has_changed().unwrap());
        ended_events.mark_unchanged();
        assert_eq!(engine.spotify.session_with(issue).await.unwrap().access, "guest");
        assert!(!ended_events.has_changed().unwrap());
        assert_eq!(calls.get(), 3);
        assert!(engine.store.read(|saved| saved.spotify.login == LOGIN));
        engine.sign_out().await.unwrap();
        assert!(ended_events.has_changed().unwrap() && !engine.signed_in());
        assert!(engine.store.read(|saved| saved.spotify.login.is_empty()));
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn a_login_that_spotify_takes_again_comes_back_without_the_user() {
        let engine = engine();
        let mut events = engine.moves();
        let good = Cell::new(false);
        let issue = |cookies: String| {
            let good = good.get();
            async move {
                match (cookies.is_empty(), good) {
                    (true, _) => Ok(session("guest")),
                    (_, true) => Ok(session("back")),
                    _ => Err(ended()),
                }
            }
        };
        let guest = engine.spotify.session_with(issue).await.unwrap();
        assert!(guest.access == "guest" && guest.refresh_in(now_ms()) <= REFUSED_MS);
        assert!(events.has_changed().unwrap());
        events.mark_unchanged();
        // Refused once more: nothing new to tell.
        engine.spotify.expire(&guest).await;
        assert_eq!(engine.spotify.session_with(issue).await.unwrap().access, "guest");
        assert!(!events.has_changed().unwrap());
        engine.spotify.expire(&guest).await;
        good.set(true);
        assert_eq!(engine.spotify.session_with(issue).await.unwrap().access, "back");
        assert!(engine.signed_in() && events.has_changed().unwrap());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    #[tokio::test]
    async fn a_disk_that_cannot_be_written_does_not_end_a_session() {
        let engine = engine();
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
        let shared = &engine.shared;
        let issue = |mut cookies: String| async move {
            save_rotation(&mut cookies, [ROTATED], Some(shared));
            Ok(session("new"))
        };
        assert_eq!(engine.spotify.session_with(issue).await.unwrap().access, "new");
        assert_eq!(engine.store.read(|saved| saved.spotify.login.clone()), ROTATED);
    }

    #[test]
    fn the_last_secret_known_serves_while_the_list_cannot_be_read() {
        let engine = engine();
        let gone = || Err(Error::Http { status: 429, body: String::new() });
        // Nobody has read the list yet.
        assert_eq!(or_known(gone(), &engine.shared), (61, "376136387538459893883312310911992847112448894410210511297108".into()));
        for secret in [(62, "a".to_owned()), (63, "b".to_owned())] {
            assert_eq!(or_known(Ok(secret.clone()), &engine.shared), secret);
            assert_eq!(or_known(gone(), &engine.shared), secret);
        }
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

    /// Some weeks of a player: Spotify changes the login at every renewal and takes only the last one, songs are changed while
    /// they load, and the network fails now and then.
    #[tokio::test(flavor = "multi_thread")]
    async fn hundreds_of_renewals_never_lose_the_login() {
        let engine = engine();
        let events = engine.moves();
        // The login that Spotify takes, how many it gave, and how many are being asked for now.
        let (taken, given, asking) = (Arc::new(Mutex::new(LOGIN.to_owned())), Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let mut waiting = Vec::new();
        for _ in 0..600 {
            let (me, taken, given, asking) = (engine.clone(), taken.clone(), given.clone(), asking.clone());
            let caller = tokio::spawn(async move {
                let engine = me.clone();
                me.spotify.renewed(move |mut cookies| {
                    let (engine, taken, given, asking) = (engine.clone(), taken.clone(), given.clone(), asking.clone());
                    async move {
                        assert_eq!(asking.fetch_add(1, Ordering::SeqCst), 0, "a renewal overlapped another, or was cut short");
                        let answer = if fastrand::u8(..10) == 0 {
                            Err(Error::Network("offline".into()))
                        } else if *taken.lock().unwrap() != cookies {
                            Err(ended())
                        } else {
                            let new = format!("sp_dc=login_{:020}", given.fetch_add(1, Ordering::SeqCst));
                            taken.lock().unwrap().clone_from(&new);
                            // The answer is on its way.
                            tokio::time::sleep(Duration::from_millis(1)).await;
                            save_rotation(&mut cookies, [new.as_str()], Some(&engine.shared));
                            Ok(Session { expires_ms: now_ms() + 2, ..session("a") })
                        };
                        asking.fetch_sub(1, Ordering::SeqCst);
                        answer
                    }
                })
                .await
            });
            tokio::time::sleep(Duration::from_micros(fastrand::u64(..3000))).await;
            if fastrand::bool() { caller.abort() } else { waiting.push(caller) }
        }
        for caller in waiting {
            assert!(!matches!(caller.await.unwrap(), Err(Error::Auth(_))));
        }
        // Whoever is still renewing ends first.
        drop(engine.spotify.session.lock().await);
        assert!(given.load(Ordering::SeqCst) > 200);
        assert!(engine.signed_in() && !events.has_changed().unwrap());
        assert_eq!(engine.store.read(|saved| saved.spotify.login.clone()), *taken.lock().unwrap());
        std::fs::remove_dir_all(&engine.config.data_dir).unwrap();
    }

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
        renew(&mut cookies, ["sp_dc=; Max-Age=0", "sp_dc=deleted; Max-Age=0", "sp_landing=https%3A%2F%2Fopen.spotify.com"]);
        assert_eq!(cookies, format!("sp_t=1; sp_dc={old}; sp_key=k"));
        renew(&mut cookies, [format!("sp_dc={new}; Path=/; HttpOnly").as_str()]);
        assert_eq!(cookies, format!("sp_t=1; sp_key=k; sp_dc={new}"));
    }

    #[test]
    fn a_login_is_taken_from_the_cookies_of_a_browser_and_nothing_else_is() {
        let dc = "AQB0123456789abcdefghij";
        assert_eq!(login(&format!(" sp_t=1; other=x; sp_dc={dc} ;sp_key=k")), Some(format!("sp_dc={dc}; sp_key=k; sp_t=1")));
        assert_eq!(login("sp_t=1; sp_key=k"), None);
        assert_eq!(login("sp_dc=short"), None);
        assert_eq!(login(&format!("sp_dc={dc}\u{7f}")), None);
    }
}
