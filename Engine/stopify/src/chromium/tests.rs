use std::time::Duration;

use super::*;
use crate::Config;

fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("stopify-chromium-{:x}", fastrand::u64(..)))
}

fn engine(data_dir: PathBuf) -> Arc<Engine> {
    Engine::new(Config { data_dir, device_name: "Test".into(), language: "en".into(), time_zone: "UTC".into(), plays: true }).unwrap()
}

async fn ask(port: u16, request: String) -> String {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    socket.read_to_end(&mut answer).await.unwrap();
    String::from_utf8(answer).unwrap()
}

#[tokio::test]
async fn the_server_answers_only_the_secret_address_and_gives_pieces_of_a_download() {
    let dir = folder();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("audio.mp4"), "0123456789").unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (events, mut heard) = mpsc::unbounded_channel();
    let url = reqwest::Url::from_file_path(dir.join("audio.mp4")).unwrap().to_string();
    let source = Source { url, license_url: "http://127.0.0.1:9", license_headers: Vec::new(), playlist: None };
    let shared = Shared {
        http: reqwest::Client::new(),
        families: crate::youtube::Families::new(reqwest::Client::builder).unwrap(),
        secret: "s3cret".into(),
        sources: Mutex::new(HashMap::from([(7, source)])),
        current: AtomicU64::new(7),
        clips: Mutex::default(),
        waiting: Mutex::default(),
        events,
    };
    let server = tokio::spawn(serve(listener, Arc::new(shared)));

    let get = |path: &str, range: &str| ask(port, format!("GET {path} HTTP/1.1\r\n{range}\r\n"));
    assert!(get("/", "").await.starts_with("HTTP/1.1 404"));
    assert!(get("/other/audio/7", "Range: bytes=0-3\r\n").await.starts_with("HTTP/1.1 404"));
    assert!(get("/s3cret/", "").await.contains("Widevine"));
    let piece = get("/s3cret/audio/7", "Range: bytes=2-5\r\n").await;
    assert!(piece.starts_with("HTTP/1.1 206") && piece.ends_with("\r\n\r\n2345"));
    assert!(get("/s3cret/audio/8", "Range: bytes=0-1\r\n").await.starts_with("HTTP/1.1 404"));
    assert!(get("/s3cret/audio/7", "").await.starts_with("HTTP/1.1 502"));

    for (id, name) in [(6, "ended"), (7, "playing"), (9, "advanced"), (7, "ended"), (9, "paused")] {
        let body = json!({ "id": id, "name": name }).to_string();
        ask(port, format!("POST /s3cret/event HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len())).await;
    }
    let mut got = Vec::new();
    while let Ok(event) = heard.try_recv() {
        got.push(event);
    }
    assert_eq!(got, [AudioEvent::Playing, AudioEvent::Advanced, AudioEvent::Paused]);
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}

/// A second and a half of a test card.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chromium and ffmpeg"]
async fn a_video_becomes_its_pictures_in_order() {
    let dir = folder();
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("card.mp4");
    let card = ["-f", "lavfi", "-i", "color=red:s=720x1280:d=1,format=yuv420p[a];color=blue:s=720x1280:d=0.5,format=yuv420p[b];[a][b]concat"];
    let made = std::process::Command::new("ffmpeg").args(["-loglevel", "error"]).args(card).args(["-c:v", "libx264"]).arg(&file).status().unwrap();
    assert!(made.success());
    let engine = engine(dir.clone());
    let (output, _events) = Chromium::new(&engine).await.unwrap();
    let started = std::time::Instant::now();
    let clip = output.cut(std::fs::read(&file).unwrap()).await.unwrap();
    println!("{} pictures of {} bytes in {:?}", clip.frames.len(), clip.frames[0].len(), started.elapsed());
    assert!((35..=37).contains(&clip.frames.len()), "{}", clip.frames.len());
    assert!(clip.frames.iter().all(|frame| frame.starts_with(&[0xff, 0xd8])));
    assert!(clip.frames[0] == clip.frames[10] && clip.frames[0] != *clip.frames.last().unwrap());
    assert!(output.cut(b"no video".to_vec()).await.is_err());
    assert!(output.shared.clips.lock().unwrap().is_empty());
    drop(output);
    tokio::time::sleep(Duration::from_millis(500)).await;
    std::fs::remove_dir_all(dir).unwrap();
}

/// Widevine's public test audio, without sound: from a place, moved, and on to a second one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chromium with Widevine and a network"]
async fn encrypted_audio_plays_seeks_and_goes_on_to_the_next() {
    let dir = folder();
    let engine = engine(dir.clone());
    let (output, mut events) = Chromium::new(&engine).await.unwrap();
    let source = |name: &str| Source {
        url: format!("https://storage.googleapis.com/shaka-demo-assets/angel-one-widevine/{name}"),
        license_url: "https://cwip-shaka-proxy.appspot.com/no_auth",
        license_headers: Vec::new(),
        playlist: None,
    };
    let track = Track { name: "Test".into(), artist: "Shaka".into(), ..Track::default() };
    let mut wait = async |what: &str, wanted: &dyn Fn(&AudioEvent) -> bool| {
        let found = async {
            loop {
                let event = events.recv().await.unwrap();
                println!("{event:?}");
                assert!(!matches!(event, AudioEvent::Failed(_)), "{event:?}");
                if wanted(&event) {
                    return event;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(20), found).await.unwrap_or_else(|_| panic!("no {what}"))
    };
    // Too quiet to hear.
    output.set_volume(0.001);
    // Changed while it plays below, so what follows goes through it from its start.
    output.set_equalizer([0.0; 10]);
    output.load(source("a-eng-0128k-aac-2c.mp4"), &track, 10_000, true);
    let ready = wait("ready", &|event| matches!(event, AudioEvent::Ready { .. })).await;
    let AudioEvent::Ready { duration_ms: Some(length) } = ready else { panic!("no length") };
    assert!((55_000..65_000).contains(&length), "{length}");
    wait("start", &|event| matches!(event, AudioEvent::Position(10_100..13_000))).await;
    output.pause();
    wait("pause", &|event| *event == AudioEvent::Paused).await;
    output.set_equalizer([6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    output.play();
    output.preload(source("a-spa-0128k-aac-2c.mp4"), &track);
    output.seek(length - 4_000);
    wait("jump", &|event| matches!(event, AudioEvent::Position(at) if *at > length - 4_000)).await;
    wait("next", &|event| *event == AudioEvent::Advanced).await;
    wait("next's start", &|event| matches!(event, AudioEvent::Position(100..4_000))).await;
    drop(output);
    // The browser's other processes write for a moment more.
    tokio::time::sleep(Duration::from_millis(500)).await;
    std::fs::remove_dir_all(dir).unwrap();
}

/// A server that drops every connection for a while, and at last refuses the address.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chromium with Widevine and a network"]
async fn a_network_that_fails_for_a_moment_is_not_heard_and_a_refused_address_is_told_at_once() {
    let dir = folder();
    let engine = engine(dir.clone());
    let song = "https://storage.googleapis.com/shaka-demo-assets/angel-one-widevine/a-eng-0128k-aac-2c.mp4";
    let song = engine.http.get(song).send().await.unwrap().bytes().await.unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    // 0 while it answers, 1 while it does not, 2 once it refuses.
    let (state, lost) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let (now, drops) = (state.clone(), lost.clone());
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (from, to) = Request::read(&mut socket).await.unwrap().range.unwrap();
            let piece = &song[from as usize..=(to as usize).min(song.len() - 1)];
            match now.load(Ordering::SeqCst) {
                0 => reply(&mut socket, 206, "audio/mp4", piece).await.unwrap(),
                1 => drop(drops.fetch_add(1, Ordering::SeqCst)),
                _ => reply(&mut socket, 403, "audio/mp4", b"").await.unwrap(),
            }
        }
    });
    let (output, mut events) = Chromium::new(&engine).await.unwrap();
    let source = Source { url, license_url: "https://cwip-shaka-proxy.appspot.com/no_auth", license_headers: Vec::new(), playlist: None };
    output.set_volume(0.001);
    output.load(source, &Track::default(), 1_000, true);
    let mut until = async |wanted: &dyn Fn(&AudioEvent) -> bool| {
        let found = async { while !wanted(&events.recv().await.unwrap()) {} };
        tokio::time::timeout(Duration::from_secs(20), found).await
    };
    until(&|event| matches!(event, AudioEvent::Position(_))).await.unwrap();
    state.store(1, Ordering::SeqCst);
    // Past what was read ahead.
    output.seek(45_000);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(lost.load(Ordering::SeqCst) > 0);
    state.store(0, Ordering::SeqCst);
    until(&|event| {
        assert!(!matches!(event, AudioEvent::Failed(_)), "{event:?}");
        matches!(event, AudioEvent::Position(45_000..50_000))
    })
    .await
    .unwrap();
    state.store(2, Ordering::SeqCst);
    output.seek(1_000);
    output.seek(20_000);
    let refused = std::time::Instant::now();
    until(&|event| matches!(event, AudioEvent::Failed(why) if why.contains("410"))).await.unwrap();
    assert!(refused.elapsed() < Duration::from_secs(5));
    server.abort();
    drop(output);
    tokio::time::sleep(Duration::from_millis(500)).await;
    std::fs::remove_dir_all(dir).unwrap();
}
