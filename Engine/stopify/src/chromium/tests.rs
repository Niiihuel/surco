use std::time::{Duration, Instant};

use super::*;
use crate::deck::Deck;
use crate::models::Track;
use crate::player::{AudioEvent, AudioOutput as _};

/// Whether there is a browser with this profile, which it also ends if it is asked to.
pub fn browsers(profile: &Path, end: bool) -> bool {
    let named = format!("user-data-dir={} --", profile.display());
    if cfg!(windows) {
        let end = if end { "$found | % { Stop-Process -Force $_.ProcessId };" } else { "" };
        let find = format!("$found = Get-CimInstance Win32_Process | ? {{ $_.Name -ne 'powershell.exe' -and \"$($_.CommandLine)\".Contains('{named}') }}; {end} exit [int](!$found)");
        Command::new("powershell").args(["-NoProfile", "-Command", &find]).status().unwrap().success()
    } else {
        Command::new(if end { "pkill" } else { "pgrep" }).args(["-f", &named]).status().unwrap().success()
    }
}

/// Deezer gives thirty seconds of a song to anybody: from a place, moved, on to the next one, and to its end.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chromium and a network"]
async fn deezers_own_player_starts_moves_goes_on_and_ends() {
    let dir = std::env::temp_dir().join(format!("stopify-chromium-{:x}", fastrand::u64(..)));
    let engine = Engine::new(crate::Config { data_dir: dir.clone(), language: "en".into() }).unwrap();
    let (output, mut events) = Deck::new(Chromium::new(&engine), engine.login());
    let song = |id: &str| Track { id: id.into(), uri: format!("deezer:track:{id}"), name: id.into(), ..Track::default() };
    let begun = Instant::now();
    let mut wait = async |what: &str, wanted: &dyn Fn(&AudioEvent) -> bool| {
        let found = async {
            loop {
                let event = events.recv().await.unwrap();
                println!("{:?} {event:?}", begun.elapsed());
                assert!(!matches!(event, AudioEvent::Failed(_)), "{event:?}");
                if wanted(&event) {
                    return event;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(20), found).await.unwrap_or_else(|_| panic!("no {what}"))
    };
    let at = |event: &AudioEvent, from: u64, to: u64| matches!(event, AudioEvent::Position(at) if (from..to).contains(at));
    output.set_volume(0.001);

    // Asked to pause while it loads, and to begin at a place.
    output.load(&song("3135556"), 12_000, true);
    output.pause();
    let AudioEvent::Ready { duration_ms: Some(length) } = wait("song", &|event| matches!(event, AudioEvent::Ready { .. })).await else { unreachable!() };
    assert!((29_000..31_000).contains(&length), "{length}");
    wait("pause", &|event| *event == AudioEvent::Paused).await;
    output.play();
    wait("its place", &|event| at(event, 11_500, 14_000)).await;

    // Another in its place, from its start.
    output.load(&song("13247459"), 0, true);
    wait("second song", &|event| matches!(event, AudioEvent::Ready { .. })).await;
    wait("its start", &|event| at(event, 0, 2_000)).await;

    // One that was to follow and no longer does, and the one that does.
    output.preload(&song("3135553"));
    tokio::time::sleep(Duration::from_secs(1)).await;
    output.clear_preload();
    output.preload(&song("3135554"));
    tokio::time::sleep(Duration::from_secs(1)).await;
    output.seek(27_500);
    wait("next song", &|event| *event == AudioEvent::Advanced).await;
    wait("its start", &|event| at(event, 0, 2_000)).await;

    // With nothing after it, it ends, and can begin again.
    output.seek(27_500);
    wait("end", &|event| *event == AudioEvent::Ended).await;
    output.play();
    wait("start again", &|event| at(event, 0, 2_000)).await;

    // Without the app there is no browser.
    let profile = dir.join("deezer");
    assert!(browsers(&profile, false));
    drop(output);
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(!browsers(&profile, false));
    std::fs::remove_dir_all(dir).unwrap();
}

/// An isolated page with no account or songs. Force an already queued break using Deezer's own handlers.
/// The only audio is a local, silent WAV. Any attempt to advance music is counted instead of played.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chromium and a network"]
async fn the_hidden_player_declines_adverts_and_stops_a_late_one_once() {
    let dir = std::env::temp_dir().join(format!("stopify-advert-{:x}", fastrand::u64(..)));
    let engine = Engine::new(crate::Config { data_dir: dir.clone(), language: "en".into() }).unwrap();
    let mut browser = Chromium::new(&engine);
    let mut messages = browser.open("").await.unwrap();
    let mut receive = async || {
        let text = tokio::time::timeout(Duration::from_secs(20), messages.recv()).await.unwrap().unwrap();
        serde_json::from_str::<Value>(&text).unwrap()
    };
    assert_eq!(receive().await["name"], "open");
    browser.run(r#"(() => {
        const wave = new Uint8Array(44 + 8000 * 60).fill(128), head = new DataView(wave.buffer);
        [[0, 0x52494646], [8, 0x57415645], [12, 0x666d7420], [36, 0x64617461]].forEach(([at, tag]) => head.setUint32(at, tag));
        [[4, wave.length - 8], [16, 16], [24, 8000], [28, 8000], [40, wave.length - 44]].forEach(([at, n]) => head.setUint32(at, n, true));
        [[20, 1], [22, 1], [32, 1], [34, 8]].forEach(([at, n]) => head.setUint16(at, n, true));
        const ad = new Audio(URL.createObjectURL(new Blob([wave], { type: "audio/wav" })));
        const before = dzPlayer.getPlayerType(), allowed = dzPlayer.isAdvertisingAllowed();
        let advances = 0;
        dzPlayer.control.nextSong = () => { advances++; };
        dzPlayer.control.play = () => {};
        dzPlayer.onAudioAdsReady();
        ad.play().catch(() => {});
        dispatchEvent(new Event("sasVideoStart"));
        dispatchEvent(Object.assign(new Event("sasVideoDuration"), { videoDuration: 60 }));
        const began = dzPlayer.getPlayerType() === "ads";
        setTimeout(() => surcoTell(JSON.stringify({
            allowed, began, advances, silent: ad.muted && ad.paused, back: dzPlayer.getPlayerType() === before
        })), 400);
    })()"#).unwrap();
    assert_eq!(receive().await, json!({ "allowed": false, "began": true, "advances": 1, "silent": true, "back": true }));
    browser.close();
    // Chromium's child processes finish writing the profile after the browser itself exits.
    tokio::time::sleep(Duration::from_millis(800)).await;
    std::fs::remove_dir_all(dir).unwrap();
}
