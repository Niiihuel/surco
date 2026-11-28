use gpui_kit::{prelude::*, *};

use surco_engine::state::large_cover;

use crate::{host::SurcoApp, theme::TEXT_SECONDARY};
use super::{button, center::track_label, cover, pane, text};

pub(super) fn render(app: &mut SurcoApp, width: f32, cx: &mut Context<SurcoApp>) -> Option<Div> {
    let state = &app.bridge.state;
    if !state.panel_open {
        return None;
    }
    let width = state.right_width.min(width * 0.29);
    let title = if state.queue_open { text("desktop-queue") } else { text("desktop-now-playing") };
    let panel = pane().w(px(width)).flex_shrink_0().p_2().gap_2()
        .child(div().flex().justify_between().items_center().child(title)
            .child(button("toggle-panel-open", text("common-close"), cx)));
    let body = div().id("right-panel").min_h_0().flex_1().overflow_y_scroll().flex().flex_col().gap_2();
    if state.queue_open {
        return Some(panel.child(body
            .when(state.player.upcoming.is_empty(), |body| body.child(text("desktop-queue-empty")))
            .children(state.player.upcoming.iter().enumerate().map(|(index, track)| {
                button(format!("upcoming:{index}"), track_label(track), cx)
            }))));
    }
    let Some(track) = state.current().cloned() else {
        return Some(panel.child(body.child(text("desktop-nothing-playing"))));
    };
    let format = state.format_of(&track.id).map(str::to_owned);
    let large = track.artwork_url.as_deref().map(large_cover);
    let image = app.cover(large.as_deref()).or_else(|| app.cover(track.artwork_url.as_deref()));
    Some(panel.child(body
        .child(cover(image, px((width - 16.).min(240.))))
        .child(div().font_weight(FontWeight::BOLD).child(track.title))
        .child(div().text_color(rgb(TEXT_SECONDARY)).child(track.artist))
        .children(track.album)
        .children(format)
        .child(button("lyrics", text("desktop-lyrics"), cx))))
}
