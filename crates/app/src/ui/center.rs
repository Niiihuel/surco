use gpui_kit::{prelude::*, *};
use surco_engine::state::Page;

use surco_engine::state::State;

use super::{corner_caps, page_scrollbar, pane, smooth_wheel};
use crate::host::SurcoApp;

pub(super) const PAGE_GUTTER: f32 = 24.;

pub(super) fn render(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let owns_scroll = owns_scroll(&app.bridge.state);
    let full_bleed = matches!(app.bridge.state.page, Page::Search | Page::Profile);
    let content = if matches!(app.bridge.state.page, Page::Lyrics) {
        super::lyrics::render(app, window, cx)
    } else if let Some(page) = super::modals::render_page(app, window, cx) {
        page
    } else if let Some(page) = super::pages::render_page(app, width, window, cx) {
        page
    } else {
        div()
    };

    let stage = pane().relative().flex_1().min_w_0();
    if owns_scroll {
        // Home and detail pages own their scroll viewport so sticky headers stay above it.
        return stage.child(content.w_full().min_w_0()).child(corner_caps());
    }
    let id = if matches!(app.bridge.state.page, Page::Section(_)) {
        "section-stage"
    } else {
        "center-stage"
    };
    let handle = window
        .use_keyed_state(id, cx, |_, _| ScrollHandle::default())
        .read(cx)
        .clone();
    let reduce_motion = app.bridge.state.settings.reduce_motion;
    stage
        .when(!reduce_motion, |d| {
            d.child(smooth_wheel(id, handle.clone(), window, cx))
        })
        .child(
            div()
                .id(id)
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&handle)
                .when(!full_bleed, |d| d.p(px(PAGE_GUTTER)))
                .child(content.w_full().min_w_0()),
        )
        .child(page_scrollbar(format!("{id}-bar"), &handle))
        .child(corner_caps())
}

/// Home and detail pages own their scroll viewport, so sticky headers stay above it.
pub(super) fn owns_scroll(state: &State) -> bool {
    matches!(
        state.page,
        Page::Lyrics
            | Page::Artist(_)
            | Page::Album(_)
            | Page::Song(_)
            | Page::Mix(_)
            | Page::Liked
            | Page::Downloads
            | Page::Playlist(_)
    ) || (matches!(state.page, Page::Search) && state.at_home())
}
