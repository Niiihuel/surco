//! Synced lyrics view with timed line highlighting, word progress, click-to-seek,
//! optional translation, plain fallback, and retry handling.

use std::time::Instant;

use gpui_kit::{component::Selectable, prelude::*, *};
use surco_engine::state::Lyrics;
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{
    ACCENT, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, DISPLAY_FONT, PANEL_RADIUS, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::{button, cover, text};

pub(crate) fn render(
    app: &mut SurcoApp,
    _window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let now = Instant::now();
    let track = app.bridge.state.current().cloned();
    let Some(track) = track else {
        return div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .py_12()
            .gap_2()
            .child(div().text_xl().font_family(DISPLAY_FONT).child(text("desktop-lyrics")))
            .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-nothing-playing")));
    };

    let art = app.cover(track.artwork_url.as_deref());
    let tint = track
        .artwork_url
        .as_ref()
        .and_then(|url| app.bridge.state.tints.get(url))
        .copied();
    let bg_wash = tint.map_or(rgba(0x181818ff), |c| {
        rgba(
            ((u32::from(c.r)) << 24)
                | ((u32::from(c.g)) << 16)
                | ((u32::from(c.b)) << 8)
                | 0x44,
        )
    });

    let translatable = app.bridge.state.translatable();
    let translate_on = app.bridge.state.settings.translate_lyrics;
    let active_idx = app.bridge.state.active_line();
    let lyrics_state = app.bridge.state.lyrics.clone();

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .p_4()
        .rounded(px(PANEL_RADIUS))
        .bg(bg_wash)
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .min_w_0()
                .child(cover(art, px(56.)))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_lg().font_weight(FontWeight::BOLD).truncate().child(track.title.clone()))
                        .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).truncate().child(track.artist.clone())),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(translatable, |d| {
                    d.child(button("lyrics-translate", "Translate", cx).selected(translate_on))
                })
                .child(button("cinema", "Cinema", cx))
                .child(button("lyrics", text("common-close"), cx)),
        );

    let body = match lyrics_state {
        None | Some((_, Lyrics::Loading)) => div()
            .py_8()
            .text_sm()
            .text_color(rgb(TEXT_SECONDARY))
            .child("Loading lyrics…"),
        Some((_, Lyrics::Missing)) => div()
            .py_8()
            .text_sm()
            .text_color(rgb(TEXT_SECONDARY))
            .child("No lyrics available for this track."),
        Some((_, Lyrics::Failed { message, retry_at })) => {
            let can_retry = now >= retry_at;
            div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded(px(PANEL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(message))
                .when(can_retry, |d| d.child(button("retry-lyrics", "Retry", cx)))
        }
        Some((_, Lyrics::Plain { lines, source })) => {
            let mut list = div()
                .flex()
                .flex_col()
                .gap_2()
                .px_2()
                .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(format!("Unsynchronized · {source}")));
            for line in lines {
                list = list.child(div().text_lg().text_color(rgb(TEXT_PRIMARY)).child(line));
            }
            list
        }
        Some((_, Lyrics::Lines(lines))) => {
            let mut list = div().flex().flex_col().gap_2().px_2().py_2();
            for (index, line) in lines.iter().enumerate() {
                let is_active = active_idx == Some(index);
                let is_past = active_idx.is_some_and(|a| index < a);
                let translated = app.bridge.state.translated(index, &line.text).map(str::to_owned);
                let color = if is_active {
                    rgb(ACCENT)
                } else if is_past {
                    rgb(TEXT_MUTED)
                } else {
                    rgb(TEXT_PRIMARY)
                };
                let click_id = format!("lyric:{index}");
                list = list.child(
                    div()
                        .id(SharedString::from(format!("lyric-row:{index}")))
                        .px_3()
                        .py_1p5()
                        .rounded(px(CONTROL_RADIUS))
                        .when(is_active, |d| d.bg(rgb(BG_ELEVATED)))
                        .hover(|s| s.bg(rgb(BG_HOVER)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.dispatch(UiAction::Clicked { id: click_id.clone() }, cx);
                        }))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(if is_active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                                .text_color(color)
                                .child(if line.text.is_empty() { "♪".to_owned() } else { line.text.clone() }),
                        )
                        .children(translated.map(|tr| {
                            div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(tr)
                        })),
                );
            }
            list
        }
    };

    div().flex().flex_col().gap_4().child(header).child(body)
}
