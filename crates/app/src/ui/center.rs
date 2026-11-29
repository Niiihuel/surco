use gpui_kit::{component::scroll::ScrollableElement, prelude::*, *};
use surco_engine::state::Page;

use crate::host::SurcoApp;
use super::pane;

pub(super) fn render(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let detail = matches!(
        app.bridge.state.page,
        Page::Artist(_)
            | Page::Album(_)
            | Page::Song(_)
            | Page::Mix(_)
            | Page::Liked
            | Page::Downloads
            | Page::Playlist(_)
    );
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
    if detail {
        // Detail chrome owns the scroll viewport so its header can stay above it.
        return stage.child(content);
    }
    stage.child(
        div()
            .id("center-stage")
            .size_full()
            .overflow_y_scrollbar()
            .when(!full_bleed, |d| d.p_6())
            .child(content),
    )
}
