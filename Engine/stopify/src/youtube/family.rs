//! YouTube ties the address of a file to the IP that asked for it, and can refuse it to another. Where there are IPv4 and
//! IPv6, every connection takes the one that answers first, so the question may go by one and the file by the other.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use reqwest::{Client, ClientBuilder, RequestBuilder, Response, Url};

/// Asks for every file by the family of the IP that it is tied to.
#[derive(Clone)]
pub(crate) struct Families {
    any: Client,
    four: Client,
    six: Client,
}

impl Families {
    pub fn new(client: impl Fn() -> ClientBuilder) -> reqwest::Result<Self> {
        // Soon enough for the other family to have its turn before whoever asked gives up.
        let only = |own: IpAddr| client().connect_timeout(Duration::from_secs(3)).local_address(own).build();
        Ok(Self { any: client().build()?, four: only(Ipv4Addr::UNSPECIFIED.into())?, six: only(Ipv6Addr::UNSPECIFIED.into())? })
    }

    /// `build` makes the request for `url`. A family that cannot connect any more gives way to whichever can.
    pub async fn send(&self, url: &str, build: impl Fn(&Client) -> RequestBuilder) -> reqwest::Result<Response> {
        if let Some(tied) = tied(url) {
            match build(if tied.is_ipv6() { &self.six } else { &self.four }).send().await {
                Err(error) if error.is_connect() => {}
                answer => return answer,
            }
        }
        build(&self.any).send().await
    }
}

/// The IP that a file of YouTube is for. Those of Spotify are for anybody.
pub(super) fn tied(url: &str) -> Option<IpAddr> {
    let url = Url::parse(url).ok()?;
    let own = url.host_str()?.ends_with(".googlevideo.com");
    url.query_pairs().find(|(key, _)| own && key == "ip")?.1.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn only_a_file_of_youtube_is_tied_to_an_ip() {
        assert!(tied("https://r1.googlevideo.com/videoplayback?expire=9&ip=2001%3Adb8%3A%3A1&id=a").unwrap().is_ipv6());
        assert!(tied("https://r1.googlevideo.com/videoplayback?ip=203.0.113.7").unwrap().is_ipv4());
        assert_eq!(tied("https://r1.googlevideo.com/videoplayback?ip=0&id=a"), None);
        assert_eq!(tied("https://audio.spotifycdn.com/audio/a?ip=203.0.113.7"), None);
        assert_eq!(tied("file:///songs/a.mp4"), None);
    }

    #[tokio::test]
    async fn a_file_goes_by_the_family_that_asked_for_it_unless_that_one_is_gone() {
        let six = TcpListener::bind("[::1]:0").await.unwrap();
        let port = six.local_addr().unwrap().port();
        let four = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        for (listener, name) in [(six, "6"), (four, "4")] {
            tokio::spawn(async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let _ = socket.read(&mut [0; 2048]).await;
                    let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n{name}").as_bytes()).await;
                }
            });
        }
        let ask = async |known: &[&str], ip: &str| {
            let known: Vec<SocketAddr> = known.iter().map(|ip| SocketAddr::new(ip.parse().unwrap(), port)).collect();
            let families = Families::new(|| Client::builder().no_proxy().resolve_to_addrs("r1.googlevideo.com", &known)).unwrap();
            let url = format!("http://r1.googlevideo.com:{port}/a?ip={ip}");
            families.send(&url, |http| http.get(&url)).await.unwrap().text().await.unwrap()
        };
        let both = ["::1", "127.0.0.1"];
        assert_eq!(ask(&both, "2001:db8::1").await, "6");
        assert_eq!(ask(&both, "203.0.113.7").await, "4");
        // The network lost one of them since.
        assert_eq!(ask(&["::1"], "203.0.113.7").await, "6");
        assert_eq!(ask(&["127.0.0.1"], "2001:db8::1").await, "4");
    }
}
