use surco_core::{AlbumRef, ArtistRef, Track};
use surco_engine::{
    backend::{Command, Target},
    state::{Entry, Page, Searched, State},
    UiAction,
};

use super::{text, visible_rows, RecentRow, CLEAR_ID};

fn history() -> Vec<Searched> {
    vec![
        Searched::Query("ambient".into()),
        Searched::Track {
            track: Track {
                id: "song".into(),
                title: "First Light".into(),
                artist: "Dawn".into(),
                artist_id: None,
                album: None,
                album_id: None,
                artwork_url: Some("track-cover".into()),
                duration_ms: 0,
                explicit: false,
            },
        },
        Searched::Entry(Entry::Artist(ArtistRef {
            id: "artist".into(),
            name: "Dawn".into(),
            subscribers: None,
            artwork_url: None,
        })),
        Searched::Entry(Entry::Album(AlbumRef {
            id: "album".into(),
            title: "Sunrise".into(),
            artist: Some("Dawn".into()),
            year: String::new(),
            artwork_url: Some("album-cover".into()),
        })),
    ]
}

#[test]
fn shows_history_in_engine_order_only_for_focused_empty_search() {
    let history = history();
    assert!(visible_rows(false, "", &history).is_empty());
    assert!(visible_rows(true, "a", &history).is_empty());
    assert!(visible_rows(true, " ", &history).is_empty());
    assert!(visible_rows(true, "", &[]).is_empty());
    let rows = visible_rows(true, "", &history);
    assert_eq!(
        rows,
        [
            RecentRow {
                index: 0,
                title: "ambient",
                subtitle: None,
                artwork: None,
                playable: false
            },
            RecentRow {
                index: 1,
                title: "First Light",
                subtitle: Some(format!("{} • Dawn", text("common-song"))),
                artwork: Some("track-cover"),
                playable: true
            },
            RecentRow {
                index: 2,
                title: "Dawn",
                subtitle: Some(text("common-artist").into()),
                artwork: None,
                playable: false
            },
            RecentRow {
                index: 3,
                title: "Sunrise",
                subtitle: Some(format!("{} • Dawn", text("common-album"))),
                artwork: Some("album-cover"),
                playable: false
            },
        ]
    );
}

#[test]
fn row_actions_play_open_and_remove_the_engine_index() {
    let mut state = State::default();
    state.collection.searches = history();
    let click = |state: &mut State, id: String| state.update(&UiAction::Clicked { id });
    let rows = visible_rows(true, "", &state.collection.searches);
    let play = rows[1].open_id();
    let Searched::Track { track } = state.collection.searches[1].clone() else {
        unreachable!()
    };
    assert_eq!(
        click(&mut state, play),
        vec![Command::PlayList {
            tracks: vec![track],
            index: 0
        }]
    );
    // Playback promotes the song, so resolve the query's new index from the rendered rows.
    let rows = visible_rows(true, "", &state.collection.searches);
    let open_query = rows[1].open_id();
    assert_eq!(
        click(&mut state, open_query),
        vec![Command::Search("ambient".into())]
    );
    assert_eq!(state.query, "ambient");
    assert!(matches!(state.page, Page::Search));
    let rows = visible_rows(true, "", &state.collection.searches);
    let open_artist = rows[2].open_id();
    let artist = Target::Artist("artist".into());
    assert_eq!(
        click(&mut state, open_artist),
        vec![Command::Open(artist.clone())]
    );
    assert_eq!(state.page, Page::Loading(artist));
    let rows = visible_rows(true, "", &state.collection.searches);
    let remove_artist = rows[0].remove_id();
    let mut expected = history();
    expected.remove(2);
    assert!(click(&mut state, remove_artist).is_empty());
    assert_eq!(state.collection.searches, expected);
    assert!(click(&mut state, CLEAR_ID.into()).is_empty());
    assert!(state.collection.searches.is_empty());
}
