//! Against Spotify itself, without an account: `cargo test --test live -- --ignored`.

use std::sync::Arc;

use stopify_engine::models::Kind;
use stopify_engine::{Config, Engine};

fn engine(name: &str) -> Arc<Engine> {
    let data_dir = std::env::temp_dir().join(format!("stopify-live-{name}-{}", std::process::id()));
    Engine::new(Config { data_dir, device_name: "Stopify".into(), language: "en".into(), time_zone: "UTC".into(), plays: false }).unwrap()
}

#[tokio::test]
#[ignore = "network"]
async fn search_then_album_and_artist() {
    let engine = engine("search");
    let songs = engine.search("soda stereo persiana americana", Some(Kind::Track)).await.unwrap();
    let song = songs[0].track.clone().unwrap();
    println!("{song:?}");
    assert!(song.artist.contains("Soda") && song.duration_ms > 0 && song.cover_url.is_some());

    let album = engine.album(song.album_uri.as_deref().unwrap()).await.unwrap();
    println!("{} / {} / {:?} / {}", album.name, album.artist, album.year, album.tracks.len());
    assert!(album.year.is_some() && !album.artist.is_empty());
    assert!(album.tracks.iter().all(|track| !track.name.is_empty() && track.duration_ms > 0 && track.cover_url.is_some()));

    let artist = engine.artist(song.artist_uri.as_deref().unwrap()).await.unwrap();
    println!("{} {:?} top {} releases {} related {}", artist.name, artist.monthly_listeners, artist.top_tracks.len(), artist.releases.len(), artist.related.len());
    println!("{:?}", artist.releases[0]);
    assert!(artist.top_tracks.iter().all(|track| track.duration_ms > 0) && !artist.top_tracks.is_empty() && !artist.releases.is_empty());
}

#[tokio::test]
#[ignore = "network"]
async fn a_playlist_longer_than_a_page() {
    let engine = engine("playlist");
    let lists = engine.search("rock nacional argentino", Some(Kind::Playlist)).await.unwrap();
    println!("{lists:#?}");
    let mut longest = 0;
    for list in lists.iter().take(5) {
        let list = engine.playlist(&list.uri).await.unwrap();
        assert!(list.owner_uri.as_deref().is_some_and(|uri| uri.starts_with("spotify:user:")), "{:?}", list.owner_uri);
        println!("{} / {} / {:?} / {}", list.name, list.owner, list.description, list.tracks.len());
        longest = longest.max(list.tracks.len());
    }
    assert!(longest > 100);
}

#[tokio::test]
#[ignore = "network"]
async fn home_and_podcasts() {
    let engine = engine("home");
    let home = engine.home("").await.unwrap();
    println!("{} {:?}", home.greeting, home.sections.iter().map(|section| (&section.title, section.items.len())).collect::<Vec<_>>());
    assert!(!home.sections.is_empty());

    let shows = engine.search("podcast historia", Some(Kind::Show)).await.unwrap();
    let show = shows.iter().find(|item| item.kind == Kind::Show).unwrap();
    let show = engine.show(&show.uri).await.unwrap();
    let (episodes, total) = engine.episodes(&show, 0).await.unwrap();
    println!("{} / {} / {total} / {:?}", show.name, show.publisher, episodes[0]);
    assert!(total >= episodes.len() && episodes[0].is_episode() && episodes[0].duration_ms > 0);
}

#[tokio::test]
#[ignore = "network"]
async fn the_looping_video_of_a_song_can_be_asked_for() {
    let engine = engine("canvas");
    let song = engine.search("bad bunny", Some(Kind::Track)).await.unwrap()[0].track.clone().unwrap();
    // Without an account the answer is that there is none.
    let url = engine.canvas(&song).await.unwrap();
    assert!(url.is_none_or(|url| url.starts_with("https://")));
}

#[tokio::test]
#[ignore = "network"]
async fn what_follows_a_song() {
    let engine = engine("autoplay");
    let song = engine.search("de musica ligera", Some(Kind::Track)).await.unwrap()[0].track.clone().unwrap();
    let next = engine.autoplay(&song, &Default::default()).await.unwrap();
    println!("{:?}", next.iter().map(|track| (&track.artist, &track.name)).collect::<Vec<_>>());
    assert!(next.len() > 5 && next.iter().all(|track| track.uri != song.uri));
}

#[tokio::test]
#[ignore = "network"]
async fn categories_and_an_artists_radio() {
    let engine = engine("browse");
    let found = engine.browse().await.unwrap();
    assert!(found.len() > 20 && found.iter().all(|one| one.cover_url.is_some()));
    let page = engine.category(&found[0].uri).await.unwrap();
    println!("{} {:?}", page.greeting, page.sections.iter().map(|section| (&section.title, section.items.len())).collect::<Vec<_>>());
    assert!(!page.sections.is_empty());
    let radio = engine.radio("spotify:artist:4q3ewBCX7sLwd24euuV69X").await.unwrap();
    println!("{} {}", radio.name, radio.tracks.len());
    assert!(radio.tracks.len() > 10);
}

#[tokio::test]
#[ignore = "network"]
async fn only_what_an_artist_made() {
    let engine = engine("artist");
    let songs = engine.search("love artist:\"The Beatles\"", Some(Kind::Track)).await.unwrap();
    println!("{:?}", songs.iter().map(|song| (&song.name, &song.track.as_ref().unwrap().artist)).collect::<Vec<_>>());
    assert!(songs.len() > 3 && songs.iter().all(|song| song.track.as_ref().unwrap().artist.contains("Beatles")));
}

#[tokio::test]
#[ignore = "network"]
async fn a_login_that_spotify_refuses_leaves_what_anybody_sees_and_stays_saved() {
    let data_dir = std::env::temp_dir().join(format!("stopify-live-ended-{}", std::process::id()));
    std::fs::create_dir_all(&data_dir).unwrap();
    let login = format!("sp_dc=AQ{}", "b".repeat(150));
    std::fs::write(data_dir.join("state.json"), format!(r#"{{ "cookies": "{login}" }}"#)).unwrap();
    let engine = engine("ended");
    let ended = engine.login_ended();
    assert!(engine.signed_in() && !*ended.borrow());
    assert!(!engine.home("").await.unwrap().sections.is_empty());
    assert!(!engine.signed_in() && *ended.borrow());
    assert!(engine.go_online().await.unwrap_err().to_string().contains(stopify_engine::LOGIN_ENDED));
    assert!(std::fs::read_to_string(data_dir.join("state.json")).unwrap().contains(&login));
    std::fs::remove_dir_all(data_dir).unwrap();
}
