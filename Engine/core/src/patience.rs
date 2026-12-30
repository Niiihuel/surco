//! Whoever answers that it was asked too much is left alone for as long as it says, by all that asks here.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use reqwest::header::RETRY_AFTER;
use reqwest::{RequestBuilder, Response, StatusCode};
use tokio::time::Instant;

use crate::{Error, Result};

/// What is waited for whoever does not say how long.
const USUAL: Duration = Duration::from_secs(30);
/// A shorter wait is not told to anybody: the request goes again after it.
const SHORT: Duration = Duration::from_secs(5);
const LONGEST: Duration = Duration::from_secs(60 * 60);

/// Until when each host is left alone.
#[derive(Default)]
pub struct Patience(Mutex<HashMap<String, Instant>>);

impl Patience {
    fn left(&self, host: &str) -> Duration {
        self.0.lock().unwrap().get(host).map_or(Duration::ZERO, |until| until.saturating_duration_since(Instant::now()))
    }

    /// Sends a request, once its host takes them. One that is refused for being too many goes again if the wait is short.
    pub async fn send(&self, request: RequestBuilder) -> Result<Response> {
        let (client, request) = request.build_split();
        let mut request = request?;
        let host = request.url().host_str().unwrap_or_default().to_owned();
        loop {
            match self.left(&host) {
                left if left > SHORT => return Err(Error::Network("Too many requests. Try again in a while.".into())),
                left => tokio::time::sleep(left).await,
            }
            let again = request.try_clone();
            let answer = client.execute(request).await?;
            let Some(wait) = wait(answer.status(), answer.headers().get(RETRY_AFTER).and_then(|value| value.to_str().ok())) else {
                return Ok(answer);
            };
            log::warn!("{host} asks to wait {wait:?}");
            self.0.lock().unwrap().insert(host.clone(), Instant::now() + wait);
            match again {
                Some(again) if wait <= SHORT => request = again,
                _ => return Ok(answer),
            }
        }
    }
}

/// How long an answer asks to wait, if it does.
fn wait(status: StatusCode, after: Option<&str>) -> Option<Duration> {
    let asked = after.map(|after| {
        let date = || Some((chrono::DateTime::parse_from_rfc2822(after).ok()?.timestamp() - (crate::now_ms() / 1000) as i64).max(0) as u64);
        after.trim().parse().ok().or_else(date).map_or(USUAL, Duration::from_secs)
    });
    // One that is only out of order says no more, and may answer to the next.
    let busy = status == StatusCode::TOO_MANY_REQUESTS || (status == StatusCode::SERVICE_UNAVAILABLE && asked.is_some());
    // Never at once: that would be to ask over and over.
    busy.then(|| asked.unwrap_or(USUAL).clamp(Duration::from_secs(1), LONGEST))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;

    #[test]
    fn only_who_asks_for_time_gets_it() {
        let seconds = |status, after| wait(StatusCode::from_u16(status).unwrap(), after).map(|wait| wait.as_secs());
        assert_eq!((seconds(429, Some("7")), seconds(429, None), seconds(429, Some("?"))), (Some(7), Some(30), Some(30)));
        assert_eq!((seconds(429, Some("0")), seconds(429, Some("999999999"))), (Some(1), Some(3600)));
        assert_eq!((seconds(503, Some("2")), seconds(503, None), seconds(500, Some("2")), seconds(200, None)), (Some(2), None, None, None));
        assert_eq!(seconds(429, Some("Wed, 21 Oct 2015 07:28:00 GMT")), Some(1));
    }

    /// Answers each request with the next of these.
    async fn server(answers: &'static [&'static str]) -> (String, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::<AtomicUsize>::default();
        let count = asked.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0; 4096]).await;
                let answer = answers[count.fetch_add(1, Ordering::SeqCst).min(answers.len() - 1)];
                let _ = socket.write_all(format!("HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await;
            }
        });
        (address, asked)
    }

    #[tokio::test]
    async fn a_short_wait_is_not_noticed_and_a_long_one_asks_nothing_more() {
        let (patience, client) = (Patience::default(), reqwest::Client::new());
        let (address, asked) = server(&["429 -\r\nRetry-After: 1", "200 OK", "429 -\r\nRetry-After: 60"]).await;
        assert_eq!(patience.send(client.get(&address)).await.unwrap().status(), 200);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(patience.send(client.get(&address)).await.unwrap().status(), 429);
        assert!(matches!(patience.send(client.get(&address)).await, Err(Error::Network(_))));
        assert_eq!(asked.load(Ordering::SeqCst), 3);
    }
}
