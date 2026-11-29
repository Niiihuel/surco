use surco_engine::{state::{Confirm, Draft, Handoff, State, EQUALIZER_DB}, UiAction};

use super::{active_overlay, equalizer::gain_fraction, Overlay};

#[test]
fn desktop_overlay_prefers_confirmation_and_keeps_background_import_hidden() {
    let mut state = State::default();
    state.creating = Some(Draft::default());
    state.handoff = Some(Handoff::default());
    state.confirm = Some(Confirm::ClearDownloads);
    state.import_run = Some(("playlist".into(), None));
    assert_eq!(active_overlay(&state), Some(Overlay::Confirm));
    state.update(&UiAction::Clicked { id: "confirm-cancel".into() });
    assert_eq!(active_overlay(&state), Some(Overlay::Handoff));
    state.update(&UiAction::Clicked { id: "handoff-close".into() });
    assert_eq!(active_overlay(&state), Some(Overlay::Import));
    state.update(&UiAction::Clicked { id: "import-hide".into() });
    assert_eq!(active_overlay(&state), Some(Overlay::Playlist));
    state.update(&UiAction::Clicked { id: "playlist-cancel".into() });
    assert_eq!(active_overlay(&state), None);
    state.update(&UiAction::Clicked { id: "import-show".into() });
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
