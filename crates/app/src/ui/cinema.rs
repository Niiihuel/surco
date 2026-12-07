//! Full-window Cinema playback experience with live decoded video (or large artwork fallback),
//! ambient blurred backdrop, synced active lyric caption, and transport controls.

use std::time::Instant;

use gpui_kit::{prelude::*, *};
use surco_core::{lyrics::active, Repeat};
use surco_engine::state::large_cover;

use crate::host::SurcoApp;
use crate::{
    icons::icon_btn,
    theme::{BG_CANVAS, DISPLAY_FONT, PANEL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY},
};

use super::{button, cover, format_time, lyrics::line_content, text, transport::spotify_slider};

pub(crate) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let track = app.bridge.state.current().cloned();
    let playing = app.bridge.state.player.playing;
    let duration = app.bridge.state.player.duration;
    let playhead = app.bridge.state.playhead_ms(Instant::now());
    let progress = app.bridge.state.progress();
    let rendition = app.bridge.state.cinema_rendition;
    let shuffle = app.bridge.state.player.shuffle;
    let repeat = app.bridge.state.player.repeat;
    let clips_on = app.bridge.state.settings.clips;
    let reduce = app.bridge.state.settings.reduce_motion;
    let liked = track
        .as_ref()
        .is_some_and(|t| app.bridge.state.is_liked(&t.id));

    let lines = app.bridge.state.lines();
    let active_lyric = active(lines, playhead)
        .filter(|_| app.bridge.state.cinema_lyrics_aligned())
        .map(|index| {
            line_content(
                &lines[index],
                playhead,
                20.0,
                true,
                playing && !reduce,
                0.0,
                1.0,
                window,
            )
        });
    if (app.seek.read(cx).value().start() - progress).abs() >= 0.001 {
        app.seek
            .update(cx, |slider, cx| slider.set_value(progress, window, cx));
    }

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
                    div().text_lg().font_family(DISPLAY_FONT).truncate().child(
                        track
                            .as_ref()
                            .map_or_else(|| "Surco Cinema".to_owned(), |t| t.title.clone()),
                    ),
                )
                .children(track.as_ref().map(|t| {
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .truncate()
                        .child(t.artist.clone())
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(!rendition, |d| {
                    d.child(icon_btn(
                        "cover-clips",
                        if clips_on { "picture" } else { "video" },
                        text(if clips_on {
                            "desktop-show-cover"
                        } else {
                            "desktop-show-video"
                        }),
                        16.0,
                        32.0,
                        false,
                        reduce,
                        cx,
                    ))
                })
                .child(if rendition {
                    button("song-audio", text("desktop-song-audio"), cx)
                } else {
                    button("cinema", text("desktop-exit-cinema"), cx)
                }),
        );

    let viewport = window.viewport_size();
    let available_height = (f32::from(viewport.height) - 206.0).max(120.0);
    let stage_width = (f32::from(viewport.width) - 48.0).min(available_height * 16.0 / 9.0);
    let stage = if let Some(frame) = video_frame {
        div()
            .w(px(stage_width))
            .aspect_ratio(16.0 / 9.0)
            .max_w_full()
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .bg(rgb(BG_CANVAS))
            .shadow_lg()
            .child(
                img(frame)
                    .size_full()
                    .rounded(px(PANEL_RADIUS))
                    .object_fit(ObjectFit::Contain),
            )
    } else {
        div()
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .shadow_lg()
            .child(cover(artwork, px(available_height.min(360.0))))
    };

    let lyric_caption = active_lyric.map(|current| {
        div()
            .w_full()
            .px_6()
            .flex()
            .justify_center()
            .text_center()
            .text_xl()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_PRIMARY))
            .child(current)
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
                .child(format_time(f64::from(progress) * duration))
                .child(spotify_slider(
                    "cinema-seek",
                    &app.seek,
                    progress,
                    duration <= 0.0,
                    cx,
                ))
                .child(format_time(duration)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(icon_btn(
                    "shuffle",
                    "shuffle",
                    text(if shuffle {
                        "desktop-shuffle-off"
                    } else {
                        "desktop-shuffle-on"
                    }),
                    16.0,
                    32.0,
                    shuffle,
                    false,
                    cx,
                ))
                .child(icon_btn(
                    "previous",
                    "previous",
                    text("desktop-previous"),
                    16.0,
                    32.0,
                    false,
                    false,
                    cx,
                ))
                .child(icon_btn(
                    "play-pause",
                    if playing { "pause" } else { "play" },
                    text(if playing {
                        "common-pause"
                    } else {
                        "common-play"
                    }),
                    20.0,
                    40.0,
                    true,
                    track.is_none(),
                    cx,
                ))
                .child(icon_btn(
                    "next",
                    "next",
                    text("desktop-next"),
                    16.0,
                    32.0,
                    false,
                    false,
                    cx,
                ))
                .child(icon_btn(
                    "repeat",
                    if repeat == Repeat::One {
                        "repeat-one"
                    } else {
                        "repeat"
                    },
                    text("desktop-repeat"),
                    16.0,
                    32.0,
                    repeat != Repeat::Off,
                    false,
                    cx,
                ))
                .child(icon_btn(
                    "like",
                    if liked { "added-circle" } else { "add-circle" },
                    text(if liked {
                        "desktop-remove-like"
                    } else {
                        "common-like"
                    }),
                    16.0,
                    32.0,
                    liked,
                    track.is_none(),
                    cx,
                )),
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
                        .child(stage)
                        .child(
                            div()
                                .w_full()
                                .h(px(58.0))
                                .overflow_hidden()
                                .pt_2()
                                .children(lyric_caption),
                        ),
                )
                .child(transport),
        )
}
