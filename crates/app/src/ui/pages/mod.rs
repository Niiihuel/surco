mod detail;
mod home;
mod search;

use gpui_kit::{prelude::*, *};
use surco_core::Track;
use surco_engine::state::{Page, State};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{
    ACCENT, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, DISPLAY_FONT, PANEL_RADIUS, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::{button, cover, format_time, text};

pub(crate) fn render_page(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    match &app.bridge.state.page {
        Page::Search if app.bridge.state.at_home() => Some(home::render(app, cx)),
        Page::Search => Some(search::render_search(app, cx)),
        Page::Browse => Some(search::render_browse(app, cx)),
        Page::Artist(_) | Page::Album(_) | Page::Song(_) | Page::Mix(_) => {
            Some(detail::render_catalog(app, window, cx))
        }
        Page::Liked | Page::Downloads | Page::Playlist(_) | Page::Library => {
            Some(detail::render_collection(app, window, cx))
        }
        Page::Profile | Page::News | Page::Patches => {
            Some(detail::render_account_pages(app, window, cx))
        }
        Page::Loading(_) => Some(
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .py_12()
                .gap_2()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Loading…"))
                .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child("Fetching catalog data")),
        ),
        Page::Failed(_, message) => {
            let msg = message.clone();
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .rounded(px(PANEL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(div().text_xl().font_family(DISPLAY_FONT).child(text("common-error")))
                    .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(msg))
                    .child(div().flex().gap_2().child(button("back", text("common-back"), cx)).child(button("home", text("desktop-home"), cx))),
            )
        }
        _ => None,
    }
}

pub(super) fn section_heading(title: impl Into<SharedString>) -> Div {
    div()
        .text_lg()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT_PRIMARY))
        .pt_2()
        .child(title.into())
}

pub(super) fn media_card(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    art: Option<std::sync::Arc<Image>>,
    round_art: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    let art_box = div()
        .size(px(136.))
        .overflow_hidden()
        .bg(rgb(BG_HOVER))
        .when(round_art, |d| d.rounded_full())
        .when(!round_art, |d| d.rounded(px(CONTROL_RADIUS)))
        .children(art.map(|image| img(image).size_full().object_fit(ObjectFit::Cover)));

    div()
        .id(id)
        .w(px(160.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(BG_ELEVATED))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(art_box)
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(title.into()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(TEXT_SECONDARY))
                .truncate()
                .child(subtitle.into()),
        )
}

pub(super) fn track_row(
    row_id: String,
    index: usize,
    track: &Track,
    art: Option<std::sync::Arc<Image>>,
    is_current: bool,
    is_liked: bool,
    is_saved: bool,
    show_album: bool,
    allow_remove: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let click_id = row_id.clone();
    let like_id = format!("do:like:{row_id}");
    let queue_id = format!("do:queue:{row_id}");
    let save_id = if is_saved {
        format!("do:unsave:{row_id}")
    } else {
        format!("do:save:{row_id}")
    };
    let remove_id = format!("do:remove:{row_id}");

    let title_color = if is_current { rgb(ACCENT) } else { rgb(TEXT_PRIMARY) };
    let duration = track_duration(track.duration_ms);

    div()
        .flex()
        .items_center()
        .gap_3()
        .px_2()
        .py_1p5()
        .rounded(px(CONTROL_RADIUS))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .child(
            div()
                .id(SharedString::from(format!("row-play:{row_id}")))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: click_id.clone() }, cx);
                }))
                .child(
                    div()
                        .w(px(24.))
                        .text_xs()
                        .text_color(if is_current { rgb(ACCENT) } else { rgb(TEXT_MUTED) })
                        .child(if is_current { "▶".to_owned() } else { format!("{}", index + 1) }),
                )
                .child(cover(art, px(40.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(title_color).truncate().child(track.title.clone()))
                        .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(track.artist.clone())),
                )
                .when(show_album, |d| {
                    d.child(
                        div()
                            .w(px(160.))
                            .text_xs()
                            .text_color(rgb(TEXT_SECONDARY))
                            .truncate()
                            .child(track.album.clone().unwrap_or_default()),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(button(like_id, if is_liked { "♥" } else { "♡" }, cx))
                .child(button(queue_id, "+", cx))
                .child(button(save_id, if is_saved { "✓" } else { "↓" }, cx))
                .when(allow_remove, |d| d.child(button(remove_id, "×", cx)))
                .child(
                    div()
                        .w(px(44.))
                        .text_right()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .child(duration),
                ),
        )
}

pub(super) fn track_duration(duration_ms: u64) -> String {
    if duration_ms == 0 {
        "—".to_owned()
    } else {
        format_time(duration_ms as f64 / 1000.0)
    }
}

pub(super) fn is_current_track(state: &State, track_id: &str) -> bool {
    state.current().is_some_and(|cur| cur.id == track_id)
}

#[cfg(test)]
mod tests {
    use super::track_duration;

    #[test]
    fn formats_track_duration_and_zero_placeholder() {
        assert_eq!(track_duration(0), "—");
        assert_eq!(track_duration(65_000), "1:05");
        assert_eq!(track_duration(240_900), "4:00");
    }
}
