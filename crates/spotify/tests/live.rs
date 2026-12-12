//! Reaches Spotify's network. Run by hand: `cargo test -p surco-spotify -- --ignored --nocapture`.

#[tokio::test]
#[ignore]
async fn search_reaches_the_catalog() {
    let found = surco_spotify::Spotify::new(reqwest::Client::new()).search("cerati").await.unwrap();
    println!("{} artists, {} albums, {} tracks", found.artists.len(), found.albums.len(), found.tracks.len());
    assert!(!found.artists.is_empty());
    assert!(!found.tracks.is_empty());
}

/// A playlist past one page of a hundred comes whole: the one import used to cut short.
#[tokio::test]
#[ignore = "network"]
async fn a_long_playlist_comes_past_its_first_page() {
    let spotify = surco_spotify::Spotify::new(reqwest::Client::new());
    // Spotify's "All Out 2000s", well over a hundred songs.
    let (name, tracks) = spotify.playlist("37i9dQZF1DX4o1oenSJRJd").await.expect("playlist");
    eprintln!("{name}: {} tracks", tracks.len());
    assert!(tracks.len() > 100);
}
