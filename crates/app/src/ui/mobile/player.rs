use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    component::button::{Button, ButtonVariants},
    prelude::*,
    *,
};
use surco_core::{lyrics, Repeat, Track};
use surco_engine::{
    motion::{ScalarSpring, ScalarTransition, SpringMotion},
    UiAction,
};

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{ACCENT, BG_ELEVATED, BG_SURFACE, TEXT_PRIMARY, TEXT_SECONDARY};
use crate::ui::{
    button, cover, format_time, lyrics as lyrics_view, right_panel, text, transport::spotify_slider,
};

use super::{progress, shade, GUTTER, TOUCH_TARGET};

const HEADER: f32 = 56.;
const COMPACT_SCROLL: f32 = 132.;
const MAX_CONTENT: f32 = 540.;

type AppContext<'a> = Context<'a, SurcoApp>;

pub(super) fn render(
    app: &mut SurcoApp,
    top: f32,
    bottom: f32,
    window: &mut Window,
    cx: &mut AppContext<'_>,
) -> Stateful<Div> {
    let root = div()
        .id("mobile-player")
        .relative()
        .size_full()
        .occlude()
        .overflow_hidden()
        .bg(rgb(BG_SURFACE));
    let state = &app.bridge.state;
    let Some(track) = state.current().cloned() else {
        return root;
    };
    let (playing, shuffle, repeat) = (
        state.player.playing,
        state.player.shuffle,
        state.player.repeat,
    );
    let liked = state.is_liked(&track.id);
    let tint = track
        .artwork_url
        .as_deref()
        .and_then(|url| state.tints.get(url))
        .copied();
    let (fraction, position, duration) = progress(app);
    let lines = state.lines();
    let active = lyrics::active(lines, (position * 1000.) as u64);
    let sung = active
        .and_then(|index| lines.get(index))
        .filter(|line| !line.is_gap());
    let mut preview: Vec<_> = lines
        .iter()
        .skip(active.unwrap_or(0))
        .filter(|line| !line.is_gap())
        .take(3)
        .map(|line| line.text.clone())
        .collect();
    if preview.is_empty() {
        preview.extend(
            state
                .plain_lyrics()
                .iter()
                .filter(|line| !line.trim().is_empty())
                .take(3)
                .cloned(),
        );
    }

    let size = window.viewport_size();
    let width = f32::from(size.width);
    let height = f32::from(size.height) - top - bottom;
    let safe = window.insets().safe_area;
    let side_inset = f32::from(safe.left.max(safe.right));
    let gutter = (if width < 340. { GUTTER } else { 24. }).max(side_inset + 8.);
    let content = (width - 2. * gutter).clamp(0., MAX_CONTENT);
    let side = content.min(420.).min((height * 0.52).max(132.));
    let header_end = top + HEADER;
    let header_tint = shade(tint, 3);
    let backdrop_tint = shade(tint, 2);
    let frame = state.screening().and_then(|_| app.video.frame());
    let motion = state.motion && !state.settings.reduce_motion;
    // The line being sung fills as it is sung, word by word where the lyrics are timed so.
    let playhead = (position * 1000.) as u64;
    let filmed_line = sung
        .map(|line| lyrics_view::line_content(line, playhead, 22., true, motion, 0., 1., window));
    let preview_fill = sung
        .map(|line| lyrics_view::line_content(line, playhead, 20., true, motion, 0., 1., window));
    let preview_key = active.unwrap_or(0);
    let art = app.cover(track.artwork_url.as_deref());

    if (app.seek.read(cx).value().start() - fraction).abs() >= 0.001 {
        app.seek
            .update(cx, |slider, cx| slider.set_value(fraction, window, cx));
    }

    let scroll = app.mobile_player_scroll.clone();
    // The header takes the title and its own play button only once the big controls are under
    // it, so the two play buttons are never on screen together.
    let controls_bottom = window
        .use_keyed_state("mobile-player-controls-bottom", cx, |_, _| {
            Rc::new(Cell::new(f32::MAX))
        })
        .read(cx)
        .clone();
    let compact = controls_bottom.get() < header_end;
    let observe = canvas(
        move |bounds, window, _| {
            let bottom = f32::from(bounds.bottom());
            controls_bottom.set(bottom);
            if (bottom < header_end) != compact {
                window.on_next_frame(|window, _| window.refresh());
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();

    let now = Instant::now();
    let fade = window.use_keyed_state(
        (
            ElementId::from("mobile-player-footage"),
            SharedString::from(track.id.clone()),
        ),
        cx,
        |_, _| RefCell::new(ScalarTransition::new(0., now)),
    );
    let fade = {
        let mut transition = fade.read(cx).borrow_mut();
        let target = if frame.is_some() { 1. } else { 0. };
        if transition.target() != target || !motion {
            transition.retarget_with_motion(
                target,
                now,
                Duration::from_millis(320),
                !motion || frame.is_none(),
            );
        }
        if transition.is_active(now) {
            window.request_animation_frame();
        }
        transition.value(now)
    };
    // The clip fills the screen, Spotify's canvas, and the hero grows to it as it fades in.
    let canvas_height = (f32::from(size.height) - bottom - 72.).max(0.) * fade;
    let line_id = SharedString::from(format!("canvas-line:{}:{}", track.id, active.unwrap_or(0)));
    let media = div()
        .relative()
        .flex_grow(1.)
        .min_h(px(side))
        .w_full()
        .flex()
        .justify_center()
        .items_end()
        .flex_shrink_0()
        .when(fade < 1., |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .opacity(1. - fade)
                    .child(cover(art.clone(), px(side)).rounded(px(12.))),
            )
        })
        .when(fade > 0., |d| {
            d.children(filmed_line.map(|line| {
                let line = div()
                    .w_full()
                    .mb_2()
                    .text_size(px(22.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .line_clamp(3)
                    .child(line);
                // Each new line rises in as it is sung.
                if motion {
                    line.with_animation(
                        line_id.clone(),
                        Animation::new(Duration::from_millis(360)).with_easing(ease_out_quint()),
                        move |line, t| line.opacity(t * fade).mt(px((1. - t) * 12.)),
                    )
                    .into_any_element()
                } else {
                    line.opacity(fade).into_any_element()
                }
            }))
        });

    let hero = div()
        .relative()
        .w_full()
        .min_h(px(canvas_height))
        .flex()
        .flex_col()
        .items_center()
        .overflow_hidden()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(backdrop_tint), 0.),
            linear_color_stop(rgb(BG_SURFACE), 1.),
        ))
        .when_some(frame, |d, frame| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(fade)
                    .child(img(frame).size_full().object_fit(ObjectFit::Cover))
                    .child(div().absolute().inset_0().bg(rgba(0x1010144D)))
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x08080A00), 0.24),
                        linear_color_stop(rgb(BG_SURFACE), 0.97),
                    ))),
            )
        })
        .child(
            div()
                .relative()
                .flex_grow(1.)
                .w(px(content))
                .pt(px(header_end + 16.))
                .pb_3()
                .flex()
                .flex_col()
                .child(media)
                .child(
                    div()
                        .mt_5()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(21.))
                                        .font_weight(FontWeight::BOLD)
                                        .line_clamp(2)
                                        .child(track.title.clone()),
                                )
                                .child(
                                    div()
                                        .id("player-artist-link")
                                        .flex()
                                        .items_center()
                                        .min_h(px(28.))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|app, _, _, cx| {
                                            app.dispatch(
                                                UiAction::Clicked {
                                                    id: "now-artist".into(),
                                                },
                                                cx,
                                            );
                                        }))
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(rgb(TEXT_SECONDARY))
                                                .truncate()
                                                .child(track.artist.clone()),
                                        ),
                                ),
                        )
                        .child(control(
                            "player-like",
                            if liked { "added-circle" } else { "add-circle" },
                            25.,
                            active_color(liked),
                            if liked {
                                "desktop-remove-like"
                            } else {
                                "common-like"
                            },
                            "like",
                            cx,
                        )),
                )
                .child(div().mt_1().child(spotify_slider(
                    "mobile-seek",
                    &app.seek,
                    fraction,
                    duration <= 0.,
                    cx,
                )))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_xs()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(format_time(position))
                        .child(format!("-{}", format_time((duration - position).max(0.)))),
                )
                .child(
                    div()
                        .relative()
                        .mt_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(observe)
                        .child(control(
                            "player-shuffle",
                            "shuffle",
                            22.,
                            active_color(shuffle),
                            if shuffle {
                                "desktop-shuffle-off"
                            } else {
                                "desktop-shuffle-on"
                            },
                            "shuffle",
                            cx,
                        ))
                        .child(control(
                            "player-previous",
                            "previous",
                            28.,
                            TEXT_PRIMARY,
                            "desktop-previous",
                            "previous",
                            cx,
                        ))
                        .child(play_button("player-play", playing, true, cx))
                        .child(control(
                            "player-next",
                            "next",
                            28.,
                            TEXT_PRIMARY,
                            "desktop-next",
                            "next",
                            cx,
                        ))
                        .child(control(
                            "player-timer",
                            "sleep-timer",
                            22.,
                            TEXT_PRIMARY,
                            "desktop-sleep",
                            "sleep",
                            cx,
                        )),
                )
                .child(
                    div()
                        .mt_2()
                        .flex()
                        .items_center()
                        .child(control(
                            "player-device",
                            "connect-device",
                            20.,
                            TEXT_PRIMARY,
                            "desktop-connect-device",
                            "device",
                            cx,
                        ))
                        .child(control(
                            "player-repeat",
                            if repeat == Repeat::One {
                                "repeat-one"
                            } else {
                                "repeat"
                            },
                            20.,
                            active_color(repeat != Repeat::Off),
                            "desktop-repeat",
                            "repeat",
                            cx,
                        ))
                        .child(div().flex_1())
                        .child(control(
                            "player-share",
                            "share-2",
                            20.,
                            TEXT_PRIMARY,
                            "common-share-song",
                            "do:share:current",
                            cx,
                        ))
                        .child(control(
                            "player-queue",
                            "queue",
                            20.,
                            TEXT_PRIMARY,
                            "desktop-open-queue",
                            "queue",
                            cx,
                        )),
                ),
        );

    let artist = artist_card(app, &track, content, cx);
    let related = right_panel::related_videos(app, content, cx);
    let drag = window.use_keyed_state("mobile-player-drag", cx, |_, _| {
        RefCell::new(PlayerDrag::default())
    });
    let viewport = f32::from(size.height);
    let (offset, close) = {
        let mut state = drag.read(cx).borrow_mut();
        let dragging = state.active.filter(|_| !state.armed).map(|active| active.1);
        let spring = state
            .spring
            .as_ref()
            .filter(|spring| spring.is_active(now))
            .map(|spring| spring.value(now));
        if state.spring.is_some() {
            window.request_animation_frame();
        }
        let close = state.closing && spring.is_none_or(|value| value >= viewport - 1.);
        if close {
            state.closing = false;
        }
        if close || spring.is_none() {
            state.spring = None;
        }
        let offset = if close {
            viewport
        } else {
            dragging.or(spring).unwrap_or(0.)
        };
        (offset, close)
    };
    if close {
        // Dispatched a frame later so the sheet is not torn down mid-gesture.
        let this = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            let _ = this.update(cx, |app, cx| {
                app.dispatch(UiAction::Clicked { id: "back".into() }, cx)
            });
        });
    }
    let drag_layer = drag_surface(drag, scroll.clone(), top, motion, cx.weak_entity());
    let root = root
        .top(px(offset))
        .when(offset > 0., |d| d.rounded_t(px(16.)));
    root.child(
        div()
            .id("mobile-player-scroll-view")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(hero)
                    .child(
                        div()
                            .w(px(content))
                            .pt_1()
                            .pb(px(bottom.max(8.) + 24.))
                            .flex()
                            .flex_col()
                            .gap_4()
                            .child(lyrics_card(
                                preview,
                                preview_fill,
                                preview_key,
                                motion,
                                shade(tint, 2),
                                cx,
                            ))
                            .child(artist)
                            .child(track_details(&track, duration, cx))
                            .children(related),
                    ),
            ),
    )
    .when(bottom > 0., |d| {
        d.child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(bottom + 10.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x12121200), 0.),
                    linear_color_stop(rgb(BG_SURFACE), 0.85),
                )),
        )
    })
    .child(header(
        &track,
        top,
        content,
        playing,
        compact,
        header_tint,
        fade,
        art,
        scroll,
        cx,
    ))
    .child(drag_layer)
}

#[derive(Default)]
struct PlayerDrag {
    // (start_y, offset, sampled_at, velocity) of the tracked touch. While `armed` the touch may
    // still become a drag; once engaged `armed` is cleared and `offset` is the drag distance.
    active: Option<(f32, f32, Instant, f32)>,
    armed: bool,
    spring: Option<ScalarSpring>,
    closing: bool,
}

fn settle(
    state: &mut PlayerDrag,
    from: f32,
    velocity: f32,
    target: f32,
    motion: bool,
    now: Instant,
) {
    let mut spring =
        ScalarSpring::new(from, now).motion(SpringMotion::settling_in(Duration::from_millis(280)));
    if motion {
        spring.release(from, velocity.clamp(-1800., 1800.), target, now);
    } else {
        spring.snap_to(target, now);
    }
    state.spring = Some(spring);
}

fn drag_surface(
    drag: Entity<RefCell<PlayerDrag>>,
    scroll: ScrollHandle,
    top: f32,
    motion: bool,
    app: WeakEntity<SurcoApp>,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mut state = drag.read(cx).borrow_mut();
                let y = f32::from(event.position.y);
                let now = Instant::now();
                let at_top = f32::from(scroll.offset().y) >= -1.;
                let in_header = |start: f32| start < top + HEADER + 24.;
                // The grabber and title between the header's buttons: there a touch is the
                // player's drag from its start, so the buttons beside it keep their taps.
                let width = f32::from(window.viewport_size().width);
                let x = f32::from(event.position.x);
                let on_grabber = in_header(y) && x > width * 0.2 && x < width * 0.8;
                match event.phase {
                    TouchPhase::Started => {
                        if state.closing {
                            return;
                        }
                        state.spring = None;
                        // GPUI offers a touch drag only as the touch starts: claimed now, its
                        // moves come here; left unclaimed, they become the content's scroll.
                        if on_grabber {
                            window.prevent_default();
                            state.armed = false;
                            state.active = Some((y, 0., now, 0.));
                        } else {
                            // shortcut: a pull from the scrolled-to-top content would need the
                            // scroll's own gesture handed over; only the grabber drags for now.
                            state.active = None;
                            return;
                        }
                    }
                    TouchPhase::Moved => {
                        let Some((start, previous, sampled, velocity)) = state.active else {
                            return;
                        };
                        let delta = y - start;
                        if state.armed {
                            // A pull past the slop engages, but only where it cannot scroll content.
                            if delta <= 10. || !(in_header(start) || at_top) {
                                return;
                            }
                            state.armed = false;
                            window.prevent_default();
                        }
                        let offset = delta.max(0.);
                        let elapsed = now.saturating_duration_since(sampled).as_secs_f32();
                        let (sampled, velocity) = if elapsed > 0.003 {
                            (now, (offset - previous) / elapsed)
                        } else {
                            (sampled, velocity)
                        };
                        state.active = Some((start, offset, sampled, velocity));
                    }
                    _ => {
                        let Some((_, offset, sampled, velocity)) = state.active.take() else {
                            return;
                        };
                        let engaged = !state.armed;
                        state.armed = false;
                        if !engaged {
                            return;
                        }
                        let elapsed = now.saturating_duration_since(sampled).as_secs_f32();
                        let velocity = if elapsed < 0.1 { velocity } else { 0. };
                        let close = event.phase == TouchPhase::Ended
                            && (offset > 140. || (velocity > 900. && offset > 24.));
                        let target = if close {
                            f32::from(window.viewport_size().height)
                        } else {
                            0.
                        };
                        settle(&mut state, offset, velocity, target, motion, now);
                        state.closing = close;
                    }
                }
                drop(state);
                let _ = app.update(cx, |_, cx| cx.notify());
                cx.stop_propagation();
            });
        },
    )
    .absolute()
    .inset_0()
}

fn active_color(active: bool) -> u32 {
    if active {
        ACCENT
    } else {
        TEXT_PRIMARY
    }
}

fn control(
    id: &'static str,
    icon: &'static str,
    icon_size: f32,
    color: u32,
    label: &'static str,
    action: &'static str,
    cx: &mut AppContext<'_>,
) -> Button {
    Button::new(id)
        .ghost()
        .p_0()
        .size(px(TOUCH_TARGET))
        .flex_shrink_0()
        .rounded_full()
        .accessibility_label(text(label))
        .child(glyph(icon, icon_size, color))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.into() }, cx)
        }))
}

fn play_button(id: &'static str, playing: bool, large: bool, cx: &mut AppContext<'_>) -> Button {
    let (icon, label) = if playing {
        ("pause", "common-pause")
    } else {
        ("play", "common-play")
    };
    let button = control(
        id,
        icon,
        if large { 28. } else { 20. },
        if large { BG_SURFACE } else { TEXT_PRIMARY },
        label,
        "play-pause",
        cx,
    );
    if large {
        button.size(px(64.)).bg(rgb(TEXT_PRIMARY))
    } else {
        button
    }
}

/// Lerps `a` toward `b` by `t`, keeping `a`'s hue.
fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Hsla {
        h: a.h,
        s: lerp(a.s, b.s),
        l: lerp(a.l, b.l),
        a: lerp(a.a, b.a),
    }
}

fn header(
    track: &Track,
    top: f32,
    width: f32,
    playing: bool,
    compact: bool,
    tint: u32,
    video: f32,
    art: Option<std::sync::Arc<Image>>,
    scroll: ScrollHandle,
    cx: &mut AppContext<'_>,
) -> Div {
    let title = if compact {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(cover(art, px(34.)).rounded(px(4.)).flex_shrink_0())
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(track.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_SECONDARY))
                            .truncate()
                            .child(track.artist.clone()),
                    ),
            )
    } else {
        div()
            .flex_1()
            .min_w_0()
            .text_center()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(text("mobile-now-playing"))
    };
    let color: Hsla = rgb(tint).into();
    let background = canvas(
        move |bounds, _, _| {
            let depth = (-f32::from(scroll.offset().y) / COMPACT_SCROLL).clamp(0., 1.);
            // Over a video the tint gives way to a black scrim, except once compact (readability).
            let scrim = video * (1. - depth);
            let black = |alpha| hsla(0., 0., 0., alpha);
            let fade_start = (top / (top + HEADER)) * 0.85 * (1. - scrim);
            let wash = linear_gradient(
                180.,
                linear_color_stop(mix(color, black(0.55), scrim), fade_start),
                linear_color_stop(
                    mix(color.opacity(0.08 + depth * 0.92), black(0.), scrim),
                    1.,
                ),
            );
            fill(bounds, wash)
        },
        |_, wash, window, _| window.paint_quad(wash),
    )
    .absolute()
    .inset_0();
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(top + HEADER))
        .pt(px(top))
        .block_mouse_except_scroll()
        .flex()
        .justify_center()
        .child(background)
        .child(
            div()
                .absolute()
                .top(px(top + 6.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(36.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgba(0xFFFFFF66)),
                ),
        )
        .child(
            div()
                .w(px(width + 16.))
                .h_full()
                .flex()
                .items_center()
                .child(control(
                    "player-close",
                    "chevron-down",
                    24.,
                    TEXT_PRIMARY,
                    "common-close",
                    "back",
                    cx,
                ))
                .child(title)
                .when(compact, |d| {
                    d.child(play_button("player-compact-play", playing, false, cx))
                })
                .child(control(
                    "player-more",
                    "more",
                    22.,
                    TEXT_PRIMARY,
                    "common-options",
                    "more:current",
                    cx,
                )),
        )
}

fn lyrics_card(
    lines: Vec<String>,
    sung: Option<AnyElement>,
    key: usize,
    motion: bool,
    background: u32,
    cx: &mut AppContext<'_>,
) -> Stateful<Div> {
    let mut sung = sung;
    div()
        .id("mobile-lyrics-preview")
        .p_4()
        .rounded(px(16.))
        .bg(rgb(background))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "lyrics".into(),
                },
                cx,
            )
        }))
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .font_weight(FontWeight::BOLD)
                .child(text(if lines.is_empty() {
                    "desktop-lyrics"
                } else {
                    "mobile-lyrics-preview"
                })),
        )
        .when(!lines.is_empty(), |d| {
            let block = div().flex().flex_col().gap_1().min_h(px(80.)).children(
                lines.into_iter().enumerate().map(|(index, line)| {
                    let line = match (index, sung.take()) {
                        (0, Some(filled)) => filled,
                        _ => line.into_any_element(),
                    };
                    div()
                        .text_size(px(20.))
                        .line_height(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .line_clamp(2)
                        .text_color(rgb(if index == 0 {
                            TEXT_PRIMARY
                        } else {
                            TEXT_SECONDARY
                        }))
                        .child(line)
                }),
            );
            // The lines move up a place each time the next one is sung.
            let block = if motion {
                block
                    .with_animation(
                        SharedString::from(format!("mobile-lyrics-preview:{key}")),
                        Animation::new(Duration::from_millis(360)).with_easing(ease_out_quint()),
                        |block, t| block.opacity(0.4 + 0.6 * t).mt(px((1. - t) * 14.)),
                    )
                    .into_any_element()
            } else {
                block.into_any_element()
            };
            d.child(block).child(
                div()
                    .mt_1()
                    .h(px(32.))
                    .px_4()
                    .flex()
                    .items_center()
                    .self_start()
                    .rounded_full()
                    .bg(rgb(TEXT_PRIMARY))
                    .text_color(rgb(BG_SURFACE))
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .child(text("mobile-show-lyrics")),
            )
        })
}

fn artist_card(app: &mut SurcoApp, track: &Track, width: f32, cx: &mut AppContext<'_>) -> Div {
    let known = app.bridge.state.about_artist().cloned();
    let (artist, bio) = known
        .as_ref()
        .map_or((None, None), |(artist, bio)| (Some(artist), bio.as_deref()));
    let photo = artist.and_then(|artist| app.cover(artist.artwork_url.as_deref()));
    let has_photo = photo.is_some();
    let name = artist.map_or_else(|| track.artist.clone(), |artist| artist.name.clone());
    let followed = artist.is_some_and(|artist| app.bridge.state.is_followed(artist));
    div()
        .rounded(px(16.))
        .bg(rgb(BG_ELEVATED))
        .overflow_hidden()
        .when_some(photo, |d, photo| {
            d.child(
                div()
                    .id("mobile-player-artist-photo")
                    .relative()
                    .w_full()
                    .h(px((width * 0.56).min(230.)))
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "about-artist".into(),
                            },
                            cx,
                        )
                    }))
                    .child(img(photo).size_full().object_fit(ObjectFit::Cover))
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x000000BA), 0.),
                        linear_color_stop(rgba(0x00000000), 0.55),
                    )))
                    .child(
                        div()
                            .absolute()
                            .top_4()
                            .left_4()
                            .font_weight(FontWeight::BOLD)
                            .child(text("desktop-about-artist")),
                    ),
            )
        })
        .child(
            div()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .when(!has_photo, |d| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(text("desktop-about-artist")),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .id("mobile-player-artist-name")
                                .flex_1()
                                .min_w_0()
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.dispatch(
                                        UiAction::Clicked {
                                            id: "now-artist".into(),
                                        },
                                        cx,
                                    )
                                }))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .truncate()
                                        .child(name),
                                )
                                .children(
                                    artist.and_then(|artist| artist.subscribers.clone()).map(
                                        |count| {
                                            div()
                                                .text_sm()
                                                .text_color(rgb(TEXT_SECONDARY))
                                                .truncate()
                                                .child(count)
                                        },
                                    ),
                                ),
                        )
                        .when(artist.is_some(), |d| {
                            d.child(
                                button(
                                    "about-follow",
                                    text(if followed {
                                        "common-following"
                                    } else {
                                        "common-follow"
                                    }),
                                    cx,
                                )
                                .h(px(TOUCH_TARGET))
                                .px_4()
                                .flex_shrink_0()
                                .border_1()
                                .border_color(rgba(0xFFFFFF47)),
                            )
                        }),
                )
                .children(
                    bio.and_then(|bio| bio.lines().map(str::trim).find(|line| !line.is_empty()))
                        .map(|bio| {
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT_SECONDARY))
                                .line_clamp(3)
                                .child(bio.to_owned())
                        }),
                ),
        )
}

fn track_details(track: &Track, duration: f64, cx: &mut AppContext<'_>) -> Div {
    let artist = detail_line("common-artist", track.artist.clone());
    div()
        .p_4()
        .rounded(px(16.))
        .bg(rgb(BG_ELEVATED))
        .flex()
        .flex_col()
        .child(
            div()
                .pb_2()
                .font_weight(FontWeight::BOLD)
                .child(text("mobile-track-details")),
        )
        .child(
            artist
                .id("mobile-detail-artist")
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "now-artist".into(),
                        },
                        cx,
                    )
                }))
                .child(glyph("chevron-right", 18., TEXT_SECONDARY)),
        )
        .when_some(track.album.clone(), |d, album| {
            let row = detail_line("common-album", album);
            if track.album_id.is_some() {
                d.child(
                    row.id("mobile-detail-album")
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dispatch(
                                UiAction::Clicked {
                                    id: "do:album:current".into(),
                                },
                                cx,
                            )
                        }))
                        .child(glyph("chevron-right", 18., TEXT_SECONDARY)),
                )
            } else {
                d.child(row)
            }
        })
        .when(duration > 0., |d| {
            d.child(detail_line("mobile-track-duration", format_time(duration)))
        })
}

fn detail_line(label: &'static str, value: String) -> Div {
    div()
        .min_h(px(TOUCH_TARGET))
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(76.))
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(text(label)),
        )
        .child(div().flex_1().min_w_0().text_sm().truncate().child(value))
}
