//! Phase 0 regression & protocol verification tests for `surco-engine`.
//!
//! These tests confirm real baseline behavior (HTTP/1.1 preservation, HTTP Range edge cases,
//! detached download cancellation, and `State::forget_old_covers` map retention) without
//! altering production code.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use surco_audio::MediaBuffer;
use surco_engine::backend::Event;
use surco_engine::state::State;
use surco_engine::{RasterImage, RasterImageFormat};
use surco_youtube::YouTube;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const DOWNLOAD_ATTEMPTS: usize = 3;

/// Verbatim mirror of `crates/engine/src/backend.rs:2093-2111` (`download`) so we can exercise
/// the exact production HTTP Range handling against controlled local TCP servers without needing
/// an audio output device (`NativeAudio`).
async fn current_backend_download_loop(
    yt: &YouTube,
    url: &str,
    declared_size: u64,
    buffer: MediaBuffer,
) {
    let mut received: u64 = 0;
    for _ in 0..DOWNLOAD_ATTEMPTS {
        let request = yt
            .http()
            .get(url)
            .header("Range", format!("bytes={received}-"));
        let Ok(mut response) = request.send().await else {
            continue;
        };
        if !response.status().is_success() {
            break;
        }
        while let Ok(Some(chunk)) = response.chunk().await {
            received += chunk.len() as u64;
            buffer.append(&chunk);
        }
        if declared_size > 0 && received >= declared_size {
            buffer.complete();
            return;
        }
    }
    buffer.fail();
}

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> String {
    let mut buf = vec![0u8; 4096];
    let mut total = 0;
    while total < buf.len() {
        let n = socket.read(&mut buf[total..]).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        total += n;
        if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&buf[..total]).into_owned()
}

#[tokio::test]
async fn youtube_client_preserves_strict_http1_1() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let req = read_http_request(&mut socket).await;
        let resp = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
        let _ = socket.write_all(resp.as_bytes()).await;
        req
    });

    let yt = YouTube::new().expect("YouTube client constructs");
    let resp = yt
        .http()
        .get(format!("http://{addr}/probe"))
        .send()
        .await
        .expect("loopback HTTP/1.1 request succeeds");
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(format!("{:?}", resp.version()), "HTTP/1.1");

    let raw_request = server.await.unwrap();
    let first_line = raw_request.lines().next().unwrap_or("");
    eprintln!("[HTTP1_CHECK] request line: {first_line}");
    assert!(
        first_line.ends_with("HTTP/1.1"),
        "Surco v1.0.1 HTTP/1.1 guarantee violated: {first_line}"
    );
}

#[tokio::test]
async fn reg_http_range_200_on_resume_corrupts_buffer() {
    // REG-05: On resume (Range: bytes=16384-), a server replying `200 OK` with the full 32 KiB
    // body passes `response.status().is_success()` and gets appended to the existing 16 KiB,
    // silently corrupting the stream into 48 KiB (`[0..16384] ++ [0..32768]`).
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        // Attempt 1: send 206 with declared 32 KiB, write only 16 KiB, then drop TCP connection.
        let (mut s1, _) = listener.accept().await.unwrap();
        let _req1 = read_http_request(&mut s1).await;
        let hdr1 = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-32767/32768\r\nContent-Length: 32768\r\nConnection: close\r\n\r\n";
        let _ = s1.write_all(hdr1.as_bytes()).await;
        let _ = s1.write_all(&vec![0xAAu8; 16_384]).await;
        drop(s1);

        // Attempt 2: client sends Range: bytes=16384-, server ignores Range and sends 200 OK with full 32 KiB.
        let (mut s2, _) = listener.accept().await.unwrap();
        let req2 = read_http_request(&mut s2).await;
        assert!(
            req2.to_ascii_lowercase().contains("range: bytes=16384-"),
            "expected resume Range header, got:\n{req2}"
        );
        let hdr2 = "HTTP/1.1 200 OK\r\nContent-Length: 32768\r\nConnection: close\r\n\r\n";
        let _ = s2.write_all(hdr2.as_bytes()).await;
        let mut full = vec![0xAAu8; 16_384];
        full.extend(vec![0xBBu8; 16_384]);
        let _ = s2.write_all(&full).await;
    });

    let yt = YouTube::new().unwrap();
    let buffer = MediaBuffer::new(Some(32_768));
    current_backend_download_loop(&yt, &format!("http://{addr}/audio"), 32_768, buffer.clone())
        .await;
    server.await.unwrap();

    let bytes = buffer
        .bytes()
        .expect("current logic marks corrupted buffer complete");
    eprintln!(
        "[REG_HTTP_200_RESUME] expected=32768B, actual={}B, is_failed={}",
        bytes.len(),
        buffer.is_failed()
    );
    assert_eq!(
        bytes.len(),
        49_152,
        "confirmed REG-05: 200 OK on resume duplicates prefix into 48 KiB"
    );
    assert!(!buffer.is_failed());
}

#[tokio::test]
async fn reg_http_range_206_invalid_content_range_and_short_effective_body() {
    // REG-06: Current download loop never parses `Content-Range` nor checks effective received
    // body length against the declared Range span.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        // Attempt 1: 16 KiB then abrupt disconnect.
        let (mut s1, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut s1).await;
        let hdr1 = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-32767/32768\r\nContent-Length: 32768\r\nConnection: close\r\n\r\n";
        let _ = s1.write_all(hdr1.as_bytes()).await;
        let _ = s1.write_all(&vec![0x11u8; 16_384]).await;
        drop(s1);

        // Attempt 2: server replies 206 with WRONG Content-Range start (0-16383 instead of 16384-32767)
        // AND sends full 16384 bytes of wrong offset data.
        let (mut s2, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut s2).await;
        let hdr2 = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-16383/32768\r\nContent-Length: 16384\r\nConnection: close\r\n\r\n";
        let _ = s2.write_all(hdr2.as_bytes()).await;
        let _ = s2.write_all(&vec![0x11u8; 16_384]).await;
    });

    let yt = YouTube::new().unwrap();
    let buffer = MediaBuffer::new(Some(32_768));
    current_backend_download_loop(
        &yt,
        &format!("http://{addr}/bad-range"),
        32_768,
        buffer.clone(),
    )
    .await;
    server.await.unwrap();

    let bytes = buffer
        .bytes()
        .expect("current logic accepts mismatched Content-Range as complete");
    eprintln!(
        "[REG_BAD_CONTENT_RANGE] accepted len={}B with duplicated first half (byte[16384]=0x{:02x})",
        bytes.len(),
        bytes[16_384]
    );
    assert_eq!(bytes.len(), 32_768);
    assert_eq!(
        bytes[16_384], 0x11,
        "confirmed REG-06: mismatched Content-Range start accepted silently"
    );

    // Second sub-case: 206 declares Content-Range: bytes 0-32767/32768 (span=32768)
    // but effective body is only 8192 bytes (Content-Length: 8192) -> mismatch between
    // effective received length and declared Content-Range span.
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let attempts_seen = Arc::new(AtomicUsize::new(0));
    let attempts_srv = attempts_seen.clone();
    let server2 = tokio::spawn(async move {
        for _ in 0..DOWNLOAD_ATTEMPTS {
            let Ok((mut s, _)) = listener2.accept().await else {
                break;
            };
            attempts_srv.fetch_add(1, Ordering::Relaxed);
            let _ = read_http_request(&mut s).await;
            let hdr = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-32767/32768\r\nContent-Length: 8192\r\nConnection: close\r\n\r\n";
            let _ = s.write_all(hdr.as_bytes()).await;
            let _ = s.write_all(&vec![0x55u8; 8192]).await;
        }
    });

    let buf2 = MediaBuffer::new(Some(32_768));
    current_backend_download_loop(
        &yt,
        &format!("http://{addr2}/short-206"),
        32_768,
        buf2.clone(),
    )
    .await;
    server2.await.unwrap();
    eprintln!(
        "[REG_SHORT_EFFECTIVE_206] attempts={} is_failed={} (no immediate rejection on effective len 8192 != Content-Range span 32768)",
        attempts_seen.load(Ordering::Relaxed),
        buf2.is_failed()
    );
    assert_eq!(attempts_seen.load(Ordering::Relaxed), DOWNLOAD_ATTEMPTS);
    assert!(buf2.is_failed());
}

#[tokio::test]
async fn reg_http_range_416_on_unknown_size_fails_complete_stream() {
    // REG-07: When `audio.size == 0`, `received >= audio.size` is gated by `audio.size > 0`,
    // so after a complete download the loop retries with `Range: bytes=16384-`, receives `416`,
    // breaks, and marks a valid complete stream as failed!
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut s1, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut s1).await;
        let hdr1 = "HTTP/1.1 200 OK\r\nContent-Length: 16384\r\nConnection: close\r\n\r\n";
        let _ = s1.write_all(hdr1.as_bytes()).await;
        let _ = s1.write_all(&vec![0x42u8; 16_384]).await;

        let (mut s2, _) = listener.accept().await.unwrap();
        let req2 = read_http_request(&mut s2).await;
        assert!(req2.to_ascii_lowercase().contains("range: bytes=16384-"));
        let hdr2 = "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */16384\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = s2.write_all(hdr2.as_bytes()).await;
    });

    let yt = YouTube::new().unwrap();
    let buffer = MediaBuffer::new(None);
    current_backend_download_loop(&yt, &format!("http://{addr}/nosize"), 0, buffer.clone()).await;
    server.await.unwrap();

    eprintln!(
        "[REG_HTTP_416_NOSIZE] is_failed={} bytes={:?}",
        buffer.is_failed(),
        buffer.bytes().map(|b| b.len())
    );
    assert!(
        buffer.is_failed(),
        "confirmed REG-07: audio.size==0 hits 416 at EOF and fails a complete download"
    );
}

#[tokio::test]
async fn reg_http_range_resource_mutation_mid_download_undetected() {
    // REG-08: No `If-Range` / `ETag` / `Last-Modified` validator is sent on resume,
    // so if the remote resource changes mid-download, halves from two different versions are stitched.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut s1, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut s1).await;
        let hdr1 = "HTTP/1.1 206 Partial Content\r\nETag: \"v1\"\r\nContent-Range: bytes 0-32767/32768\r\nContent-Length: 32768\r\nConnection: close\r\n\r\n";
        let _ = s1.write_all(hdr1.as_bytes()).await;
        let _ = s1.write_all(&vec![0x11u8; 16_384]).await;
        drop(s1);

        let (mut s2, _) = listener.accept().await.unwrap();
        let req2 = read_http_request(&mut s2).await;
        assert!(
            !req2.to_ascii_lowercase().contains("if-range:"),
            "confirmed no If-Range header is sent by current code"
        );
        let hdr2 = "HTTP/1.1 206 Partial Content\r\nETag: \"v2\"\r\nContent-Range: bytes 16384-32767/32768\r\nContent-Length: 16384\r\nConnection: close\r\n\r\n";
        let _ = s2.write_all(hdr2.as_bytes()).await;
        let _ = s2.write_all(&vec![0x22u8; 16_384]).await;
    });

    let yt = YouTube::new().unwrap();
    let buffer = MediaBuffer::new(Some(32_768));
    current_backend_download_loop(
        &yt,
        &format!("http://{addr}/mutated"),
        32_768,
        buffer.clone(),
    )
    .await;
    server.await.unwrap();

    let bytes = buffer
        .bytes()
        .expect("current logic marks mutated stitched file complete");
    eprintln!(
        "[REG_MUTATED_ETAG] stitched v1 (0x{:02x}) + v2 (0x{:02x}) len={}B without error",
        bytes[0],
        bytes[16_384],
        bytes.len()
    );
    assert_eq!(bytes[0], 0x11);
    assert_eq!(bytes[16_384], 0x22);
}

#[tokio::test]
async fn reg_crossfade_detached_download_keeps_consuming_network_bytes() {
    // REG-09: `backend.rs:1338-1347` overwrites `downloads.active` on crossfade without calling
    // `.cancel()` on the outgoing `Download` (which has no `Drop` impl). The spawned Tokio task
    // stays detached and downloads the entire remaining stream from the server.
    async fn run_case(cancel_on_drop: bool) -> usize {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let sent_bytes = Arc::new(AtomicUsize::new(0));
        let sent_srv = sent_bytes.clone();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut socket).await;
            let total = 2 * 1024 * 1024usize; // 2 MiB track
            let hdr = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/{total}\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n",
                total - 1
            );
            let _ = socket.write_all(hdr.as_bytes()).await;
            let chunk = vec![0xABu8; 32 * 1024];
            let mut written = 0;
            while written < total {
                if socket.write_all(&chunk).await.is_err() {
                    break;
                }
                written += chunk.len();
                sent_srv.store(written, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        });

        let yt = YouTube::new().unwrap();
        let buf = MediaBuffer::new(Some(2 * 1024 * 1024));
        let buf_task = buf.clone();
        let url = format!("http://{addr}/track.webm");
        let handle = tokio::spawn(async move {
            current_backend_download_loop(&yt, &url, 2 * 1024 * 1024, buf_task).await;
        });

        // Simulate crossfade starting 20 ms into the outgoing download.
        tokio::time::sleep(Duration::from_millis(20)).await;
        if cancel_on_drop {
            handle.abort();
            buf.fail();
        } else {
            // Exact production behavior: `Download` struct dropped without `abort()`.
            drop(handle);
        }

        let _ = server.await;
        sent_bytes.load(Ordering::Relaxed)
    }

    let detached_bytes = run_case(false).await;
    let cancelled_bytes = run_case(true).await;
    eprintln!(
        "[REG_CROSSFADE_LEAK] detached_download_bytes={}B vs cancelled_download_bytes={}B (wasted={}B)",
        detached_bytes,
        cancelled_bytes,
        detached_bytes.saturating_sub(cancelled_bytes)
    );
    assert_eq!(
        detached_bytes,
        2 * 1024 * 1024,
        "detached task downloads entire 2 MiB"
    );
    assert!(
        cancelled_bytes < detached_bytes / 2,
        "explicit cancellation stops network consumption early ({cancelled_bytes} vs {detached_bytes})"
    );
}

#[test]
fn reg_state_forget_old_covers_leaks_tints() {
    // REG-10: `State::forget_old_covers` (`state.rs:6012-6024`) evicts `artwork`, `picture_sizes`,
    // and `covers` above `ARTWORK_KEPT = 400`, but never removes entries from `tints` (or `missing_covers`).
    let mut state = State::default();
    let tiny_png = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    for i in 0..600usize {
        let url = format!("https://example.test/cover-{i}.png");
        let img = RasterImage::from_bytes(format!("d{i}"), RasterImageFormat::Png, tiny_png, "c")
            .expect("valid 1x1 png");
        state.apply(Event::Artwork {
            url,
            image: img,
            tint: Some([10, 20, 30]),
            size: Some((1, 1)),
        });
    }
    for i in 0..100usize {
        state.apply(Event::ArtworkMissing(format!(
            "https://example.test/missing-{i}.png"
        )));
    }

    eprintln!(
        "[REG_COVER_LEAK] after 600 covers: artwork.len()={} (bounded 400), tints.len()={} (unbounded!)",
        state.artwork.len(),
        state.tints.len()
    );
    assert_eq!(
        state.artwork.len(),
        400,
        "artwork map is bounded to ARTWORK_KEPT=400"
    );
    assert_eq!(
        state.tints.len(),
        600,
        "confirmed REG-10: tints is never evicted by forget_old_covers"
    );
}
