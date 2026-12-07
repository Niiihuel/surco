use std::time::Instant;

use gpui_kit::{
    base::{Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack},
    component::{
        slider::{SliderEvent, SliderState},
        Placement,
    },
    prelude::*,
    *,
};
use surco_core::Repeat;
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::icons::{glyph, tip_at};
use crate::theme::{encore, ACCENT, BG_CANVAS, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY};

use super::{cover, format_time, text};

pub(crate) fn slider(value: f32, cx: &mut Context<SurcoApp>) -> Entity<SliderState> {
    cx.new(|_| {
        SliderState::new()
            .min(0.)
            .max(1.)
            .step(0.001)
            .default_value(value)
    })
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
pub(crate) fn spotify_slider(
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
                        .h(px(if super::mobile_layout() {
                            super::mobile::TOUCH_TARGET
                        } else {
                            14.
                        }))
                        .w_full()
                        .when(!disabled, |d| d.cursor_pointer())
                        .child(
                            SliderIndicator::new(state)
                                .relative()
                                .w_full()
                                .h(px(4.))
                                .rounded_full()
                                .bg(rgba(0xFFFFFF4D))
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left_0()
                                        .w(relative(pct))
                                        .rounded_full()
                                        .bg(if disabled {
                                            rgb(0x6E6E6E)
                                        } else {
                                            rgb(TEXT_PRIMARY)
                                        })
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
                                                .shadow(vec![BoxShadow {
                                                    color: rgba(0x00000080).into(),
                                                    offset: point(px(0.), px(2.)),
                                                    blur_radius: px(4.),
                                                    spread_radius: px(0.),
                                                    inset: false,
                                                }])
                                                // A finger has no hover: on a phone the thumb always shows.
                                                .when(!super::mobile_layout(), |t| {
                                                    t.opacity(0.)
                                                        .group_hover(group_name, |s| s.opacity(1.))
                                                })
                                        }),
                                ),
                        ),
                ),
        )
}

/// Spotify player-bar button: 32px box, 16px Spotify glyph at 70% white, white on hover,
/// green when `active`, with an optional 4px green dot under the glyph.
fn transport_icon(
    id: &'static str,
    icon: &'static str,
    tip: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    dot: bool,
    cx: &mut Context<SurcoApp>,
) -> AnyElement {
    let tint = if disabled {
        rgb(TEXT_MUTED)
    } else if active {
        rgb(ACCENT)
    } else {
        rgba(0xFFFFFFB3)
    };
    let action = id.to_string();
    let group: SharedString = format!("transport-icon:{id}").into();
    let control = div()
        .id((ElementId::from("transport-control"), id))
        .group(group.clone())
        .relative()
        .flex_shrink_0()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .when(!disabled, |d| {
            d.cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                }))
        })
        // An svg does not inherit text colour, so the glyph carries its own tint and hover colour.
        // Hover only at rest: an active control keeps its green.
        .child(
            svg()
                .path(format!("surco/{icon}.svg"))
                .size(px(16.))
                .flex_shrink_0()
                .text_color(tint)
                .when(!disabled && !active, |s| {
                    s.group_hover(group, |s| s.text_color(rgb(TEXT_PRIMARY)))
                }),
        )
        .when(dot && active && !disabled, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left(px(14.))
                    .size(px(4.))
                    .rounded_full()
                    .bg(rgb(ACCENT)),
            )
        });
    tip_at(control, format!("tip:{id}"), tip, Placement::Top)
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let available = f32::from(window.viewport_size().width) - 16.;
    let compact = available < 1100.;
    let right_gap = if compact { 4. } else { 8. };
    let button_space = 6. * (32. + right_gap);
    let volume_width = (available * 0.3 - button_space).clamp(40., 93.);
    let right_width = (available * 0.3).max(button_space + volume_width);
    let left_width = available * 0.3;
    let center_width = available - left_width - right_width;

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
    let lyrics_open = state.lyrics_open() && !app.lyrics_cover;
    let queue_open = state.panel_open && state.queue_open;
    let now_playing_open = state.panel_open && !state.queue_open && !state.activity_open;
    let device_open = state.device_open;

    for (slider, value) in [(&app.seek, progress), (&app.volume, volume)] {
        if (slider.read(cx).value().start() - value).abs() >= 0.001 {
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }

    let art = app.cover(track.as_ref().and_then(|t| t.artwork_url.as_deref()));

    // Left (30%, min 180): 56px cover, title/artist, then the add/liked button after 8px.
    let like_tip = if liked {
        text("desktop-remove-like")
    } else {
        text("common-like")
    };
    let left = div()
        .w(px(left_width))
        .flex_shrink_0()
        .flex()
        .items_center()
        .when_some(track.clone(), |d, t| {
            let title_action = if t.album_id.is_some() {
                "now-album"
            } else {
                "now-artist"
            };
            d.child(
                div()
                    .id("transport-cover")
                    .mr_3()
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(
                            UiAction::Clicked {
                                id: title_action.into(),
                            },
                            cx,
                        );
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
                            .text_color(rgb(TEXT_PRIMARY))
                            .hover(|s| s.underline())
                            .truncate()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: title_action.into(),
                                    },
                                    cx,
                                );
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
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: "now-artist".into(),
                                    },
                                    cx,
                                );
                            }))
                            .child(t.artist),
                    ),
            )
            .child(div().ml_2().child(transport_icon(
                "like",
                if liked { "added-circle" } else { "add-circle" },
                like_tip,
                liked,
                false,
                false,
                cx,
            )))
        });

    // Centre (40%, max 722): transport buttons, then the progress bar 8px below.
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
        .bg(if has_track {
            rgba(0xFFFFFFF0)
        } else {
            rgb(encore::ESSENTIAL_SUBDUED)
        })
        .flex()
        .items_center()
        .justify_center()
        .when(has_track, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(rgb(encore::TEXT_BASE)).shadow_sm())
                .active(|s| s.bg(rgb(encore::TEXT_SUBDUED)).shadow_none())
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "play-pause".into(),
                        },
                        cx,
                    );
                }))
        })
        .child(glyph(
            if playing { "pause" } else { "play" },
            16.,
            BG_CANVAS,
        ));

    let shuffle_icon = if shuffle_smart {
        "shuffle-smart"
    } else {
        "shuffle"
    };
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
        .w(px(center_width))
        .max_w(px(722.))
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(transport_icon(
                    "shuffle",
                    shuffle_icon,
                    shuffle_tip,
                    shuffle,
                    false,
                    true,
                    cx,
                ))
                .child(transport_icon(
                    "previous",
                    "previous",
                    text("desktop-previous"),
                    false,
                    !has_track,
                    false,
                    cx,
                ))
                .child(tip_at(
                    play_circle,
                    "tip:play-pause",
                    play_tip,
                    Placement::Top,
                ))
                .child(transport_icon(
                    "next",
                    "next",
                    text("desktop-next"),
                    false,
                    !has_track,
                    false,
                    cx,
                ))
                .child(transport_icon(
                    "repeat",
                    repeat_icon,
                    text("desktop-repeat"),
                    repeat != Repeat::Off,
                    false,
                    true,
                    cx,
                )),
        )
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(rgb(TEXT_SECONDARY))
                .child(
                    div()
                        .min_w(px(40.))
                        .text_right()
                        .child(format_time(f64::from(progress) * duration)),
                )
                .child(spotify_slider(
                    "seek-bar",
                    &app.seek,
                    progress,
                    !has_track || duration <= 0.,
                    cx,
                ))
                .child(div().min_w(px(40.)).child(format_time(duration))),
        );

    let volume_icon = if volume <= 0.001 {
        "volume-off"
    } else if volume < 0.5 {
        "volume-low"
    } else {
        "volume-high"
    };

    let right = div()
        .w(px(right_width))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(right_gap))
        .child(transport_icon(
            "now-playing-view",
            "now-playing-view",
            text("desktop-now-playing-view"),
            now_playing_open,
            false,
            true,
            cx,
        ))
        .child(transport_icon(
            "lyrics",
            "microphone",
            text("desktop-lyrics"),
            lyrics_open,
            false,
            false,
            cx,
        ))
        .child(transport_icon(
            "queue",
            "queue",
            text("desktop-queue"),
            queue_open,
            false,
            false,
            cx,
        ))
        .child(transport_icon(
            "device",
            "connect-device",
            text("desktop-connect-device"),
            device_open,
            false,
            false,
            cx,
        ))
        .child(transport_icon(
            "mute",
            volume_icon,
            text("native-volume"),
            false,
            false,
            false,
            cx,
        ))
        .child(
            div()
                .w(px(volume_width))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(spotify_slider("volume-bar", &app.volume, volume, false, cx)),
        )
        .child(transport_icon(
            "cinema",
            "fullscreen",
            "Cinema",
            false,
            !has_track,
            false,
            cx,
        ));

    div()
        .h(px(encore::NOW_PLAYING_BAR_HEIGHT + 16.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .px_2()
        .pt_2()
        .pb_2()
        .child(left)
        .child(center)
        .child(right)
}
