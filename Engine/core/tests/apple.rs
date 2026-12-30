//! Against Apple Music itself, without an account: `cargo test --test apple -- --ignored`.

use surco_core::chromium::Chromium;
use surco_core::deck::Deck;
use surco_core::models::Kind;
use surco_core::player::{AudioEvent, AudioOutput};
use surco_core::{Config, Engine, Service};

#[tokio::test]
#[ignore = "network"]
async fn every_page_for_anybody_has_something() {
    let data_dir = std::env::temp_dir().join(format!("surco-apple-{}", std::process::id()));
    let engine = Engine::new(Config { data_dir: data_dir.clone(), language: "es".into() }).unwrap();
    engine.choose_service(Service::AppleMusic).unwrap();
    let mut wrong = Vec::new();
    let found = engine.search("aurora runaway").await.unwrap().items.into_iter().find_map(|item| item.track).unwrap();
    let album = engine.sheet(found.album_uri.as_deref().expect("a song says its album")).await.unwrap();
    for song in [&found, &album.tracks[0]] {
        if song.artist_uri.is_none() || song.album_uri.is_none() {
            wrong.push(format!("{} does not say its artist and album", song.name));
        }
    }

    for name in ["home", "new"] {
        match engine.page(name).await {
            Ok(page) => {
                let shelves: Vec<_> = page.iter().map(|shelf| (shelf.title.clone(), shelf.items.len())).collect();
                println!("{name} {shelves:?}");
                if shelves.iter().all(|(_, count)| *count == 0) {
                    wrong.push(format!("{name} is empty"));
                }
            }
            Err(error) => wrong.push(format!("{name}: {error}")),
        }
    }
    match engine.browse().await {
        Ok(genres) if genres.iter().all(|one| one.cover_url.is_some()) => match engine.sheet(&genres[0].uri).await {
            Ok(sheet) if !sheet.sections.is_empty() => println!("{} categories, {} has {}", genres.len(), sheet.name, sheet.sections.len()),
            other => wrong.push(format!("category: {:?}", other.map(|sheet| sheet.name))),
        },
        other => wrong.push(format!("browse: {:?}", other.map(|all| all.len()))),
    }
    match engine.search("aurora runaway").await {
        Ok(found) if found.queries.is_empty() => wrong.push("search suggests nothing".into()),
        Ok(found) => {
            for kind in [Kind::Track, Kind::Album, Kind::Artist, Kind::Playlist] {
                let Some(item) = found.items.iter().find(|item| item.kind == kind) else {
                    wrong.push(format!("search has no {kind:?}"));
                    continue;
                };
                if kind == Kind::Track {
                    continue;
                }
                match engine.sheet(&item.uri).await {
                    Ok(sheet) => {
                        println!("{kind:?} {} songs {} shelves {}", sheet.name, sheet.tracks.len(), sheet.sections.len());
                        if sheet.tracks.is_empty() {
                            wrong.push(format!("{kind:?} has no songs"));
                        }
                    }
                    Err(error) => wrong.push(format!("{kind:?}: {error}")),
                }
            }
        }
        Err(error) => wrong.push(format!("search: {error}")),
    }
    let _ = std::fs::remove_dir_all(data_dir);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
#[ignore = "network and a Chromium with Widevine"]
async fn without_an_account_a_song_asks_for_one() {
    let data_dir = std::env::temp_dir().join(format!("surco-apple-sound-{}", std::process::id()));
    let engine = Engine::new(Config { data_dir: data_dir.clone(), language: "en".into() }).unwrap();
    engine.choose_service(Service::AppleMusic).unwrap();
    let song = engine.search("aurora runaway").await.unwrap().items.into_iter().find_map(|item| item.track).unwrap();
    let (deck, mut heard) = Deck::new(Chromium::new(&engine), engine);
    deck.load(&song, 0, true);
    let failed = tokio::time::timeout(std::time::Duration::from_secs(40), async {
        while let Some(event) = heard.recv().await {
            println!("{event:?}");
            if let AudioEvent::Failed(why) = event {
                return why;
            }
        }
        String::new()
    })
    .await;
    drop(deck);
    let _ = std::fs::remove_dir_all(data_dir);
    assert_eq!(failed.as_deref(), Ok("Sign in to Apple Music to play this"));
}

#[tokio::test]
#[ignore = "network"]
async fn an_album_with_a_moving_cover_gives_it() {
    let data_dir = std::env::temp_dir().join(format!("surco-apple-film-{}", std::process::id()));
    let engine = Engine::new(Config { data_dir: data_dir.clone(), language: "es".into() }).unwrap();
    engine.choose_service(Service::AppleMusic).unwrap();
    let song = engine.search("aurora runaway").await.unwrap().items.into_iter().find_map(|item| item.track).unwrap();
    let video = engine.motion(&song).await.unwrap().expect("this album has one");
    let bytes = engine.clip(&video).await.unwrap();
    let _ = std::fs::remove_dir_all(data_dir);
    assert!(bytes.len() > 100_000 && &bytes[4..8] == b"ftyp", "{video} {}", bytes.len());
}
