//! Against Deezer itself, without an account: `cargo test --test deezer -- --ignored`.

use std::sync::Arc;

use stopify_engine::models::{Kind, Track};
use stopify_engine::{Config, Engine, Error};

fn engine(name: &str) -> Arc<Engine> {
    let data_dir = std::env::temp_dir().join(format!("stopify-deezer-{name}-{}", std::process::id()));
    Engine::new(Config { data_dir, language: "es-419".into() }).unwrap()
}

#[tokio::test]
#[ignore = "network"]
async fn search_then_album_artist_and_what_follows() {
    let engine = engine("search");
    let search = engine.search("soda stereo").await.unwrap();
    println!("{:?} {:?}", search.queries, search.best);
    assert!(search.queries.iter().any(|query| query.starts_with("soda stereo")));
    let found = search.items;
    for kind in [Kind::Track, Kind::Artist, Kind::Album, Kind::Playlist] {
        assert!(found.iter().any(|item| item.kind == kind), "{kind:?}");
    }
    let song = found[0].track.clone().unwrap();
    println!("{song:?}");
    assert!(song.artist.contains("Soda") && song.duration_ms > 60_000 && song.cover_url.is_some() && song.playable);
    assert!(engine.picture(song.cover_url.as_deref().unwrap()).await.unwrap().starts_with(&[0xff, 0xd8]));

    let (album, artist) = tokio::join!(engine.sheet(song.album_uri.as_deref().unwrap()), engine.sheet(song.artist_uri.as_deref().unwrap()));
    let (album, artist) = (album.unwrap(), artist.unwrap());
    println!("{} / {} / {} / {}", album.name, album.owner, album.detail, album.tracks.len());
    assert!(album.detail.len() == 4 && album.tracks.iter().any(|track| track.uri == song.uri));
    let shelves: Vec<_> = artist.sections.iter().map(|shelf| (shelf.title.as_str(), shelf.items.len())).collect();
    println!("{} {} {shelves:?}", artist.name, artist.tracks.len());
    assert!(artist.tracks.len() >= 10 && shelves.iter().all(|(title, count)| *count > 0 || *title == "Appears On"));

    let (uris, none) = ([song.uri.clone()], Default::default());
    let (same, next, of_artist) = tokio::join!(
        engine.tracks(&uris),
        engine.autoplay(&song, &none),
        engine.radio(song.artist_uri.as_deref().unwrap())
    );
    assert_eq!(same.unwrap()[0].uri, song.uri);
    let next = next.unwrap();
    assert!(next.len() > 5 && next.iter().all(|track| track.uri != song.uri));
    let of_artist = of_artist.unwrap();
    println!("{}: {}", of_artist.name, of_artist.tracks.len());
    assert!(of_artist.name.ends_with(" Radio") && of_artist.tracks.len() > 5);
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
    assert!(browse.len() > 10 && browse.iter().all(|category| category.cover_url.is_some()), "{browse:?}");
    assert!(!engine.sheet("deezer:page:rock").await.unwrap().sections.is_empty());
    let lists = engine.search("rock nacional argentino").await.unwrap();
    let lists: Vec<_> = lists.items.into_iter().filter(|item| item.kind == Kind::Playlist).take(6).collect();
    let mut longest = 0;
    for list in lists {
        let list = engine.sheet(&list.uri).await.unwrap();
        println!("{} / {} / {}", list.name, list.owner, list.detail);
        longest = longest.max(list.tracks.len());
    }
    assert!(longest > 100, "{longest}");
}

#[tokio::test]
#[ignore = "network"]
async fn nobody_has_a_library_and_a_login_that_is_not_one_changes_nothing() {
    let engine = engine("nobody");
    assert!(matches!(engine.library().await, Err(Error::Auth(_))));
    assert!(matches!(engine.save("deezer:album:302127", true).await, Err(Error::Auth(_))));
    assert!(matches!(engine.sign_in("a; sid=b").await, Err(Error::Auth(_))));
    let made_up = "0".repeat(192);
    assert!(matches!(engine.sign_in(&made_up).await, Err(Error::Auth(_))));
    assert!(!engine.signed_in());
    // And it still answers.
    assert!(!engine.browse().await.unwrap().is_empty());
}

#[tokio::test]
#[ignore = "network"]
async fn behind_a_song_goes_its_own_video_and_not_that_of_a_fan() {
    let engine = engine("film");
    let song = |name: &str, artist: &str| Track { name: name.into(), artist: artist.into(), ..Track::default() };
    // YouTube Music gives the artist several of the second, all by others and with its words.
    let (own, fans) = (song("SLOW DANCING IN THE DARK", "Joji"), song("Sienna", "The Marías"));
    let (own, fans) = tokio::join!(engine.film(&own), engine.film(&fans));
    assert_eq!(fans.unwrap(), None);
    let clip = engine.clip(&own.unwrap().unwrap()).await.unwrap();
    println!("{} bytes", clip.len());
    assert!(clip.len() > 100_000 && &clip[4..8] == b"ftyp");
}
