use gpui_kit::{component::scroll::ScrollableElement, prelude::*, *};
use surco_engine::state::Page;

use crate::host::SurcoApp;
use super::pane;

pub(super) fn render(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let owns_scroll = matches!(
        app.bridge.state.page,
        Page::Lyrics
            | Page::Artist(_)
            | Page::Album(_)
            | Page::Song(_)
            | Page::Mix(_)
            | Page::Liked
            | Page::Downloads
            | Page::Playlist(_)
    ) || (matches!(app.bridge.state.page, Page::Search) && app.bridge.state.at_home());
    let full_bleed = matches!(app.bridge.state.page, Page::Search | Page::Profile);
    let content = if matches!(app.bridge.state.page, Page::Lyrics) {
        super::lyrics::render(app, window, cx)
    } else if let Some(page) = super::modals::render_page(app, window, cx) {
        page
    } else if let Some(page) = super::pages::render_page(app, window, cx) {
        page
    } else {
        div()
    };

    let stage = pane().flex_1().min_w_0();
    if owns_scroll {
        // Home and detail pages own their scroll viewport so sticky headers stay above it.
        return stage.child(content);
    }
    stage.child(
        div()
            .id(if matches!(app.bridge.state.page, Page::Section(_)) { "section-stage" } else { "center-stage" })
            .size_full()
            .overflow_y_scrollbar()
            .when(!full_bleed, |d| d.p_6())
            .child(content),
    )
}
