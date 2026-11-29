use std::time::Instant;

use gpui_kit::{
    base::{Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack},
    component::{
        slider::{SliderEvent, SliderState},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use surco_core::Repeat;
use surco_engine::{state::Page, UiAction};

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn};
use crate::theme::{encore, ACCENT, BG_CANVAS, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY};

use super::{cover, format_time, text};

pub(crate) fn slider(value: f32, cx: &mut Context<SurcoApp>) -> Entity<SliderState> {
    cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001).default_value(value))
}

pub(crate) fn subscribe_slider(
    slider: &Entity<SliderState>,
    id: &'static str,
    cx: &mut Context<SurcoApp>,
) -> Subscription {
    cx.subscribe(slider, move |app, _, event, cx| {
        let (value, committed) = match event {
            SliderEvent::Change(value) => (*value, false),
            SliderEvent::Release(value) => (*value, true),
        };
        app.dispatch(
            UiAction::SliderChanged {
                id: id.into(),
                fraction: value.start().clamp(0., 1.),
                committed,
            },
            cx,
        );
    })
}

/// Crisp Spotify-style horizontal slider built on `gpui_base`:
/// white resting fill that turns Encore `#1ED760` on hover, with a sharp 12px solid white thumb
/// appearing on hover (matching Spotify Web Player's progress & volume bar).
fn spotify_slider(
    group_name: &'static str,
    state: &Entity<SliderState>,
    fraction: f32,
    disabled: bool,
    cx: &Context<SurcoApp>,
) -> impl IntoElement {
    let pct = fraction.clamp(0., 1.);
    let _ = state.read(cx);
    div()
        .group(group_name)
        .flex()
        .flex_1()
        .items_center()
        .w_full()
        .child(
            BaseSlider::new(state)
                .axis(Axis::Horizontal)
                .disabled(disabled)
                .flex()
                .flex_1()
                .items_center()
                .w_full()
                .child(
                    SliderTrack::new(state)
                        .axis(Axis::Horizontal)
                        .disabled(disabled)
                        .flex()
                        .items_center()
                        .h(px(14.))
                        .w_full()
                        .when(!disabled, |d| d.cursor_pointer())
                        .child(
                            SliderIndicator::new(state)
                                .relative()
                                .w_full()
                                .h(px(4.))
                                .rounded_full()
                                .bg(rgb(0x4D4D4D))
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left_0()
                                        .w(relative(pct))
                                        .rounded_full()
                                        .bg(if disabled { rgb(0x6E6E6E) } else { rgb(TEXT_PRIMARY) })
                                        .when(!disabled, |d| {
                                            d.group_hover(group_name, |s| s.bg(rgb(ACCENT)))
                                        }),
                                )
                                .child(
                                    SliderThumb::new(state)
                                        .axis(Axis::Horizontal)
                                        .disabled(disabled)
                                        .when(!disabled, |t| {
                                            t.absolute()
                                                .top(px(-4.))
                                                .left(relative(pct))
                                                .ml(px(-6.))
                                                .size(px(12.))
                                                .rounded_full()
                                                .bg(rgb(TEXT_PRIMARY))
                                                .shadow_sm()
                                                .opacity(0.)
                                                .group_hover(group_name, |s| s.opacity(1.))
                                        }),
                                ),
                        ),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn transport_icon(
    id: &'static str,
    icon: &'static str,
    tip: impl Into<SharedString>,
    icon_size: f32,
    size: f32,
    active: bool,
    disabled: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    div()
        .id((ElementId::from("transport-control"), id))
        .flex_shrink_0()
        .rounded_full()
        .when(!disabled, |d| {
            d.hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
                .active(|s| s.bg(rgba(encore::BACKGROUND_TINTED_PRESS)))
        })
        .child(icon_btn(id, icon, tip, icon_size, size, active, disabled, cx))
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let state = &app.bridge.state;
    let track = state.current().cloned();
    let duration = state.player.duration;
    let position = state.playhead_ms(Instant::now()) as f64 / 1000.;
    let progress = state.seek_preview.unwrap_or_else(|| {
        if duration > 0. {
            (position / duration).clamp(0., 1.) as f32
        } else {
            0.
        }
    });
    let playing = state.player.playing;
    let has_track = track.is_some();
    let shuffle = state.player.shuffle;
    let shuffle_smart = !state.player.picks.is_empty();
    let repeat = state.player.repeat;
    let liked = track.as_ref().is_some_and(|t| state.is_liked(&t.id));
    let volume = state.volume;
    let lyrics_open = state.lyrics_open();
    let queue_open = state.panel_open && state.queue_open;
    let now_playing_open = state.panel_open && !state.queue_open;
    let device_open = state.device_open;
    let sleep_open = state.sleep_open || state.player.sleep.is_some();
    let eq_open = state.equalizer_open || matches!(state.page, Page::Equalizer);

    for (slider, value) in [(&app.seek, progress), (&app.volume, volume)] {
        if (slider.read(cx).value().start() - value).abs() >= 0.001 {
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }

    let art = app.cover(track.as_ref().and_then(|t| t.artwork_url.as_deref()));

    // Left: 56px track cover, title/artist, and inline add/like circle button
    let like_tip = if liked {
        text("desktop-remove-like")
    } else {
        text("common-like")
    };
    let left = div()
        .w_1_3()
        .min_w_0()
        .flex()
        .items_center()
        .gap_3()
        .when_some(track.clone(), |d, t| {
            let title_action = if t.album_id.is_some() { "now-album" } else { "now-artist" };
            d.child(
                div()
                    .id("transport-cover")
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: title_action.into() }, cx);
                    }))
                    .child(cover(art, px(56.))),
            )
                .child(
                    div()
                        .min_w_0()
                        .max_w(px(220.))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .id("transport-title")
                                .cursor_pointer()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(TEXT_PRIMARY))
                                .hover(|s| s.underline())
                                .truncate()
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.dispatch(UiAction::Clicked { id: title_action.into() }, cx);
                                }))
                                .child(t.title),
                        )
                        .child(
                            div()
                                .id("transport-artist")
                                .cursor_pointer()
                                .text_xs()
                                .text_color(rgb(TEXT_SECONDARY))
                                .hover(|s| s.underline().text_color(rgb(TEXT_PRIMARY)))
                                .truncate()
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.dispatch(UiAction::Clicked { id: "now-artist".into() }, cx);
                                }))
                                .child(t.artist),
                        ),
                )
                .child(transport_icon(
                    "like",
                    if liked { "added-circle" } else { "add-circle" },
                    like_tip,
                    18.,
                    30.,
                    liked,
                    false,
                    cx,
                ))
        });

    // Center: shuffle, prev, 32px white circular play/pause, next, repeat + Spotify progress bar
    let play_tip: SharedString = if playing {
        text("common-pause").into()
    } else {
        text("common-play").into()
    };
    let play_circle = div()
        .id("play-pause")
        .size(px(encore::CONTROL_SM))
        .flex_shrink_0()
        .rounded_full()
        .bg(if has_track { rgba(0xFFFFFFF0) } else { rgb(encore::ESSENTIAL_SUBDUED) })
        .flex()
        .items_center()
        .justify_center()
        .tooltip(move |window, cx| Tooltip::new(play_tip.clone()).build(window, cx))
        .when(has_track, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(rgb(encore::TEXT_BASE)).shadow_sm())
                .active(|s| s.bg(rgb(encore::TEXT_SUBDUED)).shadow_none())
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "play-pause".into() }, cx);
                }))
        })
        .child(glyph(
            if playing { "pause" } else { "play" },
            15.,
            BG_CANVAS,
        ));

    let shuffle_icon = if shuffle_smart { "shuffle-smart" } else { "shuffle" };
    let shuffle_tip = if shuffle {
        text("desktop-shuffle-off")
    } else {
        text("desktop-shuffle-on")
    };
    let repeat_icon = match repeat {
        Repeat::One => "repeat-one",
        Repeat::Off | Repeat::All => "repeat",
    };

    let center = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2p5()
                .child(transport_icon("shuffle", shuffle_icon, shuffle_tip, 16., 32., shuffle, false, cx))
                .child(transport_icon("previous", "previous", text("desktop-previous"), 16., 32., false, !has_track, cx))
                .child(play_circle)
                .child(transport_icon("next", "next", text("desktop-next"), 16., 32., false, !has_track, cx))
                .child(transport_icon("repeat", repeat_icon, text("desktop-repeat"), 16., 32., repeat != Repeat::Off, false, cx)),
        )
        .child(
            div()
                .w_full()
                .max_w(px(560.))
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .child(
                    div()
                        .w(px(36.))
                        .text_right()
                        .child(format_time(f64::from(progress) * duration)),
                )
                .child(spotify_slider("seek-bar", &app.seek, progress, !has_track || duration <= 0., cx))
                .child(div().w(px(36.)).child(format_time(duration))),
        );

    // Right: vector icon controls + Spotify volume bar + Cinema
    let volume_icon = if volume <= 0.001 {
        "volume-off"
    } else if volume < 0.5 {
        "volume-low"
    } else {
        "volume-high"
    };

    let right = div()
        .w_1_3()
        .flex()
        .items_center()
        .justify_end()
        .gap_1()
        .child(transport_icon(
            "now-playing-view",
            "now-playing-view",
            text("desktop-now-playing-view"),
            16.,
            30.,
            now_playing_open,
            false,
            cx,
        ))
        .child(transport_icon("lyrics", "microphone", text("desktop-lyrics"), 16., 30., lyrics_open, false, cx))
        .child(transport_icon("queue", "queue", text("desktop-queue"), 16., 30., queue_open, false, cx))
        .child(transport_icon(
            "device",
            "connect-device",
            text("desktop-connect-device"),
            16.,
            30.,
            device_open,
            false,
            cx,
        ))
        .child(transport_icon("equalizer", "equalizer", text("common-equalizer"), 16., 30., eq_open, false, cx))
        .child(transport_icon("sleep", "moon", text("desktop-sleep"), 15., 30., sleep_open, false, cx))
        .child(transport_icon("mute", volume_icon, text("native-volume"), 16., 30., false, false, cx))
        .child(
            div()
                .w(px(92.))
                .mr_1()
                .flex()
                .items_center()
                .child(spotify_slider("volume-bar", &app.volume, volume, false, cx)),
        )
        .child(transport_icon("cinema", "fullscreen", "Cinema", 15., 30., false, !has_track, cx));

    div()
        .h(px(encore::NOW_PLAYING_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .px_4()
        .gap_3()
        .child(left)
        .child(center)
        .child(right)
}
