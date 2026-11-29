//! Full-window Cinema playback experience with live decoded video (or large artwork fallback),
//! ambient blurred backdrop, synced active lyric caption, and transport controls.

use std::time::Instant;

use gpui_kit::{component::Selectable, prelude::*, *};
use surco_core::Repeat;
use surco_engine::state::large_cover;

use crate::host::SurcoApp;
use crate::theme::{
    ACCENT, BG_CANVAS, BG_ELEVATED, DISPLAY_FONT, PANEL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::{button, cover, format_time, primary_button, text};

pub(crate) fn render(
    app: &mut SurcoApp,
    _window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let track = app.bridge.state.current().cloned();
    let playing = app.bridge.state.player.playing;
    let duration = app.bridge.state.player.duration;
    let position = app.bridge.state.playhead_ms(Instant::now()) as f64 / 1000.0;
    let progress = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let shuffle = app.bridge.state.player.shuffle;
    let repeat = app.bridge.state.player.repeat;
    let clips_on = app.bridge.state.settings.clips;
    let liked = track
        .as_ref()
        .is_some_and(|t| app.bridge.state.is_liked(&t.id));

    let active_lyric = app.bridge.state.active_line().and_then(|idx| {
        let lines = app.bridge.state.lines();
        let cur = lines.get(idx).map(|l| l.text.clone())?;
        let next = lines.get(idx + 1).map(|l| l.text.clone());
        Some((cur, next))
    });

    let video_frame = app.video.frame();
    let backdrop = app.video.backdrop();
    let large_url = track
        .as_ref()
        .and_then(|t| t.artwork_url.as_deref())
        .map(large_cover);
    let artwork = app
        .cover(large_url.as_deref())
        .or_else(|| app.cover(track.as_ref().and_then(|t| t.artwork_url.as_deref())));

    let top_bar = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .px_6()
        .py_4()
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_lg()
                        .font_family(DISPLAY_FONT)
                        .truncate()
                        .child(track.as_ref().map_or_else(|| "Surco Cinema".to_owned(), |t| t.title.clone())),
                )
                .children(track.as_ref().map(|t| {
                    div().text_sm().text_color(rgb(TEXT_SECONDARY)).truncate().child(t.artist.clone())
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(button("cover-clips", if clips_on { "Video ●" } else { "Video" }, cx).selected(clips_on))
                .child(button("cinema", "Exit Cinema", cx)),
        );

    let stage = if let Some(frame) = video_frame {
        div()
            .w(px(860.))
            .h(px(484.))
            .max_w_full()
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .bg(rgb(BG_CANVAS))
            .shadow_lg()
            .child(img(frame).size_full().object_fit(ObjectFit::Contain))
    } else {
        div()
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .shadow_lg()
            .child(cover(artwork, px(360.)))
    };

    let lyric_caption = active_lyric.map(|(cur, next)| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .px_6()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(if cur.is_empty() { "♪".to_owned() } else { cur }),
            )
            .children(next.filter(|s| !s.is_empty()).map(|line| {
                div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(line)
            }))
    });

    let transport = div()
        .w_full()
        .max_w(px(640.))
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .px_6()
        .pb_6()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(rgb(TEXT_SECONDARY))
                .child(format_time(position))
                .child(
                    div()
                        .flex_1()
                        .h(px(5.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(rgb(BG_ELEVATED))
                        .child(div().h_full().bg(rgb(ACCENT)).w(relative(progress))),
                )
                .child(format_time(duration)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(button("shuffle", "⇄", cx).selected(shuffle))
                .child(button("previous", "⏮", cx))
                .child(primary_button("play-pause", if playing { text("common-pause") } else { text("common-play") }, cx))
                .child(button("next", "⏭", cx))
                .child(button("repeat", "↻", cx).selected(repeat != Repeat::Off))
                .child(button("like", if liked { "♥" } else { "♡" }, cx)),
        );

    div()
        .relative()
        .size_full()
        .bg(rgb(BG_CANVAS))
        .when_some(backdrop, |d, glow| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .child(img(glow).size_full().object_fit(ObjectFit::Cover)),
            )
        })
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .bg(rgba(0x00000088))
                .child(top_bar)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_4()
                        .child(stage)
                        .children(lyric_caption),
                )
                .child(transport),
        )
}
