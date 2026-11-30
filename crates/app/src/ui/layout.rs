use std::time::Instant;

use surco_engine::{state::State, SIDE_RAIL_WIDTH};

pub(super) const PANE_GAP: f32 = 8.;
const PEEK_WIDTH: f32 = 36.;
const CENTER_MIN: f32 = 384.;
const RIGHT_MIN: f32 = 280.;

pub(super) struct PanelLayout {
    pub show_library: bool,
    pub wide_library: bool,
    pub compact_library: bool,
    pub library_rail: bool,
    pub library_width: f32,
    pub show_right: bool,
    pub right_peek: bool,
    pub right_target: f32,
    pub right_width: f32,
    pub center_width: f32,
}

impl PanelLayout {
    pub fn new(width: f32, state: &State, lyrics_expanded: bool, now: Instant) -> Self {
        let show_library = !lyrics_expanded && (!state.lyrics_open() || width >= 960.);
        let wide_library = show_library && state.library_wide;
        let show_right = !lyrics_expanded;
        let gaps = 2 + u8::from(show_library && !wide_library) + u8::from(show_right);
        let available = width - f32::from(gaps) * PANE_GAP;

        let left_target = state.left_width.min(width * 0.27).max(240.);
        let left_slide = state.library_slide.value(now);
        let left_width = SIDE_RAIL_WIDTH + (left_target - SIDE_RAIL_WIDTH) * left_slide;
        let right_slide = state.panel_slide.value(now);
        let right_peek = !state.panel_open && right_slide < 0.05;
        let preferred_right = state.right_width.min(width * 0.30).max(RIGHT_MIN);
        let right_width_for = |target| {
            if !show_right {
                0.
            } else if right_peek {
                PEEK_WIDTH
            } else {
                PEEK_WIDTH + (target - PEEK_WIDTH) * right_slide
            }
        };

        let library_budget = if state.library_open {
            left_target
        } else {
            left_width
        };
        let right_budget = if show_right && state.panel_open {
            preferred_right
        } else {
            right_width_for(preferred_right)
        };
        let compact_library =
            show_library && !wide_library && library_budget + right_budget + CENTER_MIN > available;
        let library_rail = compact_library || (!state.library_open && left_slide < 0.15);
        let library_width = if !show_library {
            0.
        } else if library_rail {
            SIDE_RAIL_WIDTH
        } else {
            left_width
        };
        let right_target = if wide_library {
            preferred_right
        } else {
            preferred_right.min((available - library_width - CENTER_MIN).max(PEEK_WIDTH))
        };
        let right_width = right_width_for(right_target);

        Self {
            show_library,
            wide_library,
            compact_library,
            library_rail,
            library_width,
            show_right,
            right_peek,
            right_target,
            right_width,
            center_width: (available - library_width - right_width).max(0.),
        }
    }

    pub fn can_resize_right(&self) -> bool {
        self.right_target >= RIGHT_MIN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sidebars_leave_room_for_the_center_at_minimum_window_width() {
        let state = State::default();
        let now = Instant::now();
        let narrow = PanelLayout::new(720., &state, false, now);

        assert!(narrow.library_rail);
        assert_eq!(narrow.library_width, SIDE_RAIL_WIDTH);
        assert_eq!(narrow.center_width, CENTER_MIN);
        assert_eq!(narrow.right_width, 232.);

        let wide = PanelLayout::new(1180., &state, false, now);
        assert!(!wide.library_rail);
        assert_eq!(wide.library_width, state.left_width);
        assert_eq!(wide.right_width, state.right_width);
    }

    #[test]
    fn manual_panel_choices_still_work_at_minimum_window_width() {
        let mut state = State::default();
        state.restore_sides(true, false);
        let closed_right = PanelLayout::new(720., &state, false, Instant::now());
        assert!(closed_right.right_peek);
        assert!(!closed_right.library_rail);
        assert!(closed_right.center_width >= CENTER_MIN);

        state.restore_sides(false, true);
        let closed_library = PanelLayout::new(1180., &state, false, Instant::now());
        assert!(closed_library.library_rail);
        assert!(!closed_library.compact_library);

        state.restore_sides(true, true);
        state.library_wide = true;
        let expanded_library = PanelLayout::new(720., &state, false, Instant::now());
        assert!(expanded_library.wide_library);
        assert!(!expanded_library.library_rail);
    }
}
