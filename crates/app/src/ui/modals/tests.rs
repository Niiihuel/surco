use surco_engine::{
    backend::{Command, Release},
    player::SleepAfter,
    state::{Confirm, Handoff, Page, Playlist, PlaylistEdit, State, EQUALIZER_DB},
    UiAction,
};

use super::{
    active_overlay, encore, entrance_duration,
    equalizer::gain_fraction,
    overlay_dismiss, sleep_options,
    track_menu::{
        can_remove_from_playlist, flyout_actions, flyout_left, matching_playlists,
        track_menu_position, FlyoutAction,
    },
    Overlay,
};

#[test]
fn desktop_track_menu_uses_pointer_and_fits_actual_height_near_viewport_edges() {
    let position = |anchor, height| track_menu_position(900., 600., anchor, 256., height);
    assert_eq!(position(Some((300., 100.)), 328.), (300., 100.));
    // A clamped menu leaves the same 4px gutter on both axes.
    assert_eq!(position(Some((898., 598.)), 328.), (640., 268.));
    assert_eq!(position(Some((898., 598.)), 408.), (640., 188.));
    assert_eq!(position(Some((0., 0.)), 328.), (4., 4.));
    assert_eq!(track_menu_position(180., 140., None, 172., 132.), (4., 4.));
}

#[test]
fn desktop_playlist_flyout_fits_next_to_menu_or_uses_in_place_view() {
    assert_eq!(flyout_left(100., 256., 900.), Some(356.));
    assert_eq!(flyout_left(640., 256., 900.), Some(384.));
    assert_eq!(flyout_left(100., 256., 480.), None);
}

#[test]
fn desktop_playlist_flyout_filters_all_playlists_without_reordering() {
    let playlists: Vec<_> = (0..9)
        .map(|id| Playlist {
            id,
            name: match id {
                1 => "Mi Música de Noche".into(),
                8 => "Más música".into(),
                _ => format!("Playlist {id}"),
            },
            collaborative: false,
            tracks: Vec::new(),
            added: Vec::new(),
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
        })
        .collect();
    let ids = |query| {
        matching_playlists(&playlists, query)
            .map(|p| p.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(""), (0..9).collect::<Vec<_>>());
    assert_eq!(ids("  MÚSICA  "), [1, 8]);
    assert!(ids("morning").is_empty());
}

fn playlist_state(page: Page, row: &str) -> State {
    let track = surco_core::Track {
        id: "test-track".into(),
        title: "Test track".into(),
        artist: "Artist".into(),
        artist_id: None,
        album: None,
        album_id: None,
        artwork_url: None,
        duration_ms: 0,
        explicit: false,
    };
    let mut state = State::default();
    state.collection.playlists.push(Playlist {
        id: 1,
        name: "Playlist".into(),
        collaborative: false,
        tracks: vec![track],
        added: Vec::new(),
        picture: None,
        description: String::new(),
        mixed: false,
        on_profile: true,
        private: false,
        excluded_from_taste: false,
    });
    state.page = page;
    state.menu = Some(row.into());
    state
}

fn select_flyout_action(state: &mut State, action: FlyoutAction, row: &str) -> Vec<Command> {
    flyout_actions(action, row)
        .into_iter()
        .flat_map(|id| state.update(&UiAction::Clicked { id }))
        .collect()
}

#[test]
fn desktop_track_menu_offers_remove_only_for_a_real_playlist_page_row() {
    let state = playlist_state(Page::Playlist(1), "page-track:0");
    assert!(can_remove_from_playlist(&state, "page-track:0"));
    for row in [
        "current",
        "track:0",
        "upcoming:0",
        "recent-search:0",
        "page-track:no",
        "page-track:1",
    ] {
        assert!(!can_remove_from_playlist(&state, row), "{row}");
    }
    assert!(!can_remove_from_playlist(
        &playlist_state(Page::Search, "page-track:0"),
        "page-track:0"
    ));
}

#[test]
fn desktop_track_sleep_flyout_closes_menu_and_runs_each_toolbar_timer_action() {
    let options = [
        ("sleep:15", Some(SleepAfter::Minutes(15))),
        ("sleep:30", Some(SleepAfter::Minutes(30))),
        ("sleep:60", Some(SleepAfter::Minutes(60))),
        ("sleep:end", Some(SleepAfter::EndOfSong)),
        ("sleep:off", None),
    ];
    assert_eq!(sleep_options().map(|(id, _)| id), options.map(|(id, _)| id));
    for (id, after) in options {
        let row = "page-track:0";
        let mut state = playlist_state(Page::Playlist(1), row);
        let commands = select_flyout_action(&mut state, FlyoutAction::Sleep(id), row);
        assert_eq!(active_overlay(&state), None);
        assert!(matches!(commands.as_slice(), [Command::Sleep(actual)] if *actual == after));
        assert_eq!(state.collection.playlists[0].tracks.len(), 1);
    }
}

#[test]
fn desktop_toolbar_sleep_still_opens_and_selects_a_timer() {
    let mut state = State::default();
    assert!(state
        .update(&UiAction::Clicked { id: "sleep".into() })
        .is_empty());
    assert_eq!(active_overlay(&state), Some(Overlay::Sleep));
    let (id, _) = sleep_options()[0];
    let commands = state.update(&UiAction::Clicked { id: id.into() });
    assert!(matches!(
        commands.as_slice(),
        [Command::Sleep(Some(SleepAfter::Minutes(15)))]
    ));
    assert_eq!(active_overlay(&state), None);
}

#[test]
fn desktop_track_share_flyout_can_copy_link_directly_or_keep_the_share_dialog() {
    let row = "page-track:0";
    let mut state = playlist_state(Page::Playlist(1), row);
    assert!(select_flyout_action(&mut state, FlyoutAction::CopyLink, row).is_empty());
    assert_eq!(active_overlay(&state), None);
    assert_eq!(
        state.copy.take().as_deref(),
        Some("https://music.youtube.com/watch?v=test-track")
    );
    assert!(state.sharing.is_none());

    state.menu = Some(row.into());
    assert!(select_flyout_action(&mut state, FlyoutAction::ShareDialog, row).is_empty());
    assert_eq!(active_overlay(&state), Some(Overlay::Share));
    assert!(!state.copied);
    assert_eq!(state.sharing.as_ref(), state.track_at(row));
    let commands = state.update(&UiAction::Clicked {
        id: "share-card".into(),
    });
    assert!(
        matches!(commands.as_slice(), [Command::PlayList { tracks, index: 0 }] if tracks == &state.collection.playlists[0].tracks)
    );
    state.update(&UiAction::Clicked {
        id: "share-copy".into(),
    });
    assert_eq!(
        state.copy.take().as_deref(),
        Some("https://music.youtube.com/watch?v=test-track")
    );
    state.update(&UiAction::Clicked {
        id: "share-close".into(),
    });
    assert_eq!(active_overlay(&state), None);
}

#[test]
fn overlay_entrance_uses_encore_timing_only_when_motion_is_enabled() {
    assert_eq!(entrance_duration(false, false), None);
    assert_eq!(entrance_duration(false, true), None);
    assert_eq!(entrance_duration(true, false), Some(encore::MOTION_FAST));
    assert_eq!(
        entrance_duration(true, true),
        Some(encore::MOTION_SHORTEST_2)
    );
}

#[test]
fn desktop_overlay_prefers_confirmation_and_keeps_background_import_hidden() {
    let mut state = State::default();
    state.playlist_edit = Some(PlaylistEdit::default());
    state.handoff = Some(Handoff::default());
    state.confirm = Some(Confirm::ClearDownloads);
    state.import_run = Some(("playlist".into(), None));
    assert_eq!(active_overlay(&state), Some(Overlay::Confirm));
    state.update(&UiAction::Clicked {
        id: "confirm-cancel".into(),
    });
    assert_eq!(active_overlay(&state), Some(Overlay::Handoff));
    state.update(&UiAction::Clicked {
        id: "handoff-close".into(),
    });
    assert_eq!(active_overlay(&state), Some(Overlay::Import));
    state.update(&UiAction::Clicked {
        id: "import-hide".into(),
    });
    assert_eq!(active_overlay(&state), Some(Overlay::PlaylistEdit));
    state.update(&UiAction::Clicked {
        id: "pl-edit-cancel".into(),
    });
    assert_eq!(active_overlay(&state), None);
    state.update(&UiAction::Clicked {
        id: "import-show".into(),
    });
    assert_eq!(active_overlay(&state), Some(Overlay::Import));
}

#[test]
fn desktop_equalizer_fraction_round_trips_through_engine_for_each_gain() {
    let mut state = State::default();
    assert_eq!(gain_fraction(-EQUALIZER_DB - 1.0), 0.0);
    assert_eq!(gain_fraction(0.0), 0.5);
    assert_eq!(gain_fraction(EQUALIZER_DB + 1.0), 1.0);
    for gain in -(EQUALIZER_DB as i32)..=EQUALIZER_DB as i32 {
        for id in ["equalizer:0", "equalizer:preamp"] {
            state.update(&UiAction::SliderChanged {
                id: id.into(),
                fraction: gain_fraction(gain as f32),
                committed: true,
            });
        }
        assert_eq!(state.equalizer.bands_db[0], gain as f32);
        assert_eq!(state.equalizer.preamp_db, gain as f32);
    }
}

#[test]
fn import_overlay_dismisses_with_cancel_or_hide() {
    let mut state = State::default();
    state.importing = Some(String::new());
    assert_eq!(active_overlay(&state), Some(Overlay::Import));
    assert_eq!(
        overlay_dismiss(Overlay::Import, &state),
        Some("import-cancel")
    );

    state.importing = None;
    state.import_run = Some(("https://open.spotify.com/playlist/123".into(), None));
    assert_eq!(active_overlay(&state), Some(Overlay::Import));
    assert_eq!(
        overlay_dismiss(Overlay::Import, &state),
        Some("import-hide")
    );
}

#[test]
fn mandatory_update_overlay_takes_priority_and_is_not_dismissible() {
    let mut state = State::default();
    state.confirm = Some(Confirm::ClearDownloads);
    state.importing = Some(String::new());
    state.update = Some(Release {
        version: "99.0.0".into(),
        page: "https://example.com/releases/99".into(),
        program: Some((
            "https://example.com/surco".into(),
            "https://example.com/SHA256SUMS".into(),
        )),
        mandatory: true,
        notes: Vec::new(),
    });
    assert_eq!(active_overlay(&state), Some(Overlay::MandatoryUpdate));
    assert_eq!(overlay_dismiss(Overlay::MandatoryUpdate, &state), None);
}
