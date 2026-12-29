//! Against Spotify itself, without an account: `cargo test --test spotify -- --ignored`.

use std::sync::Arc;

use stopify_engine::models::{Kind, Track};
use stopify_engine::{Config, Engine, Error, Service};

fn engine(name: &str) -> Arc<Engine> {
    let data_dir = std::env::temp_dir().join(format!("stopify-spotify-{name}-{}", std::process::id()));
    let engine = Engine::new(Config { data_dir, language: "es-419".into() }).unwrap();
    engine.choose_service(Service::Spotify).unwrap();
    engine
}

async fn songs(engine: &Engine, words: &str) -> Vec<Track> {
    engine.search(words).await.unwrap().items.into_iter().filter_map(|item| item.track).collect()
}

#[tokio::test]
#[ignore = "network"]
async fn search_then_album_and_artist() {
    let engine = engine("search");
    let found = engine.search("soda stereo").await.unwrap();
    for kind in [Kind::Track, Kind::Artist, Kind::Album, Kind::Playlist] {
        println!("{kind:?} {}", found.items.iter().filter(|item| item.kind == kind).count());
        assert!(found.items.iter().any(|item| item.kind == kind), "{kind:?}");
    }
    assert_eq!(found.best[0].kind, Kind::Artist);
    let song = songs(&engine, "soda stereo persiana americana").await.swap_remove(0);
    println!("{song:?}");
    assert!(song.artist.contains("Soda") && song.duration_ms > 60_000 && song.playable);
    assert!(engine.picture(song.cover_url.as_deref().unwrap()).await.unwrap().starts_with(&[0xff, 0xd8]));

    let (album, artist) = tokio::join!(engine.sheet(song.album_uri.as_deref().unwrap()), engine.sheet(song.artist_uri.as_deref().unwrap()));
    let (album, artist) = (album.unwrap(), artist.unwrap());
    println!("{} / {} / {} / {}", album.name, album.owner, album.detail, album.tracks.len());
    assert!(album.detail.len() == 4 && album.tracks.iter().any(|track| track.uri == song.uri));
    let shelves: Vec<_> = artist.sections.iter().map(|shelf| (shelf.title.as_str(), shelf.items.len())).collect();
    println!("{} {} {shelves:?} {:?}", artist.name, artist.tracks.len(), artist.sections[0].items[0]);
    assert!(artist.tracks.len() >= 10 && shelves.iter().all(|(title, count)| *count > 0 || *title == "Appears On"));
}

#[tokio::test]
#[ignore = "network"]
async fn the_pages_for_anybody_and_a_playlist_longer_than_a_page() {
    let engine = engine("pages");
    let (home, new, browse) = tokio::join!(engine.page("home"), engine.page("new"), engine.browse());
    for page in [home.unwrap(), new.unwrap()] {
        println!("{:?}", page.iter().map(|shelf| (shelf.title.clone(), shelf.items.len())).collect::<Vec<_>>());
        assert!(!page.is_empty());
    }
    let browse = browse.unwrap();
    assert!(browse.len() > 20 && browse.iter().all(|category| category.cover_url.is_some()));
    assert!(!engine.sheet(&browse[0].uri).await.unwrap().sections.is_empty());
    let lists = engine.search("rock nacional argentino").await.unwrap();
    let mut longest = 0;
    for list in lists.items.into_iter().filter(|item| item.kind == Kind::Playlist).take(5) {
        let list = engine.sheet(&list.uri).await.unwrap();
        println!("{} / {} / {}", list.name, list.owner, list.detail);
        longest = longest.max(list.tracks.len());
    }
    assert!(longest > 100, "{longest}");
}

#[tokio::test]
#[ignore = "network"]
async fn what_follows_a_song_and_the_radio_of_an_artist() {
    let engine = engine("radio");
    let song = songs(&engine, "de musica ligera").await.swap_remove(0);
    let (uris, none) = ([song.uri.clone()], Default::default());
    let (same, next, radio) = tokio::join!(engine.tracks(&uris), engine.autoplay(&song, &none), engine.radio("spotify:artist:4q3ewBCX7sLwd24euuV69X"));
    assert_eq!(same.unwrap()[0].uri, song.uri);
    let next = next.unwrap();
    println!("{:?}", next.iter().map(|track| (&track.artist, &track.name)).collect::<Vec<_>>());
    assert!(next.len() > 5 && next.iter().all(|track| track.uri != song.uri));
    let radio = radio.unwrap();
    println!("{}: {}", radio.name, radio.tracks.len());
    assert!(radio.tracks.len() > 10);
}

#[tokio::test]
#[ignore = "network"]
async fn nobody_has_a_library_and_a_login_that_is_not_one_changes_nothing() {
    let engine = engine("nobody");
    assert!(matches!(engine.library().await, Err(Error::Auth(_))));
    assert!(matches!(engine.save("spotify:album:0fNtMWxW9m2oCJZ2iYfd7A", true).await, Err(Error::Auth(_))));
    let made_up = format!("sp_dc=AQ{}", "b".repeat(150));
    assert!(matches!(engine.sign_in(&made_up).await, Err(Error::Auth(_))));
    assert!(!engine.signed_in());
    // And it still answers.
    assert!(!engine.browse().await.unwrap().is_empty());
}
