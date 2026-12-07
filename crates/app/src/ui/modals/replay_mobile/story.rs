use std::{
    cell::RefCell,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use surco_engine::replay::{Step, StoryData};

use super::*;

const HOLD_TIME: Duration = Duration::from_millis(210);

#[derive(Default)]
struct Gestures {
    story: Weak<StoryData>,
    step: usize,
    direction: f32,
    pan: Point<Pixels>,
    paged: bool,
    press: Option<Press>,
}

struct Press {
    at: Instant,
    from: Point<Pixels>,
    moved: bool,
    held: bool,
    paused_by_hold: bool,
}

pub(in crate::ui::modals) fn render(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let state = &app.bridge.state;
    let (Some(story), Some(data)) = (state.replay_story, state.replay_story_data()) else {
        return div();
    };
    let Some(&step) = data.steps.get(story.step) else {
        return div();
    };
    let period = state.replay_period;
    let motion = state.motion && !state.settings.reduce_motion;
    let name = state.profile.name.trim().to_owned();
    let duration = state.replay_story_duration();
    let now = Instant::now();
    let elapsed = story.at(now);
    let paused = story.paused.is_some();
    let index = story.step;
    if motion && !paused && elapsed < motion::ENTER {
        window.request_animation_frame();
    }
    let accent = match step {
        Step::Intro | Step::FirstPlay | Step::Minutes => BLUE,
        Step::TopArtist | Step::Artists | Step::Songs => MINT,
        Step::Albums | Step::Hours | Step::Facts | Step::Tops => GOLD,
    };

    let kind = match step {
        Step::Intro => field::Field::Arcs,
        Step::FirstPlay | Step::Minutes | Step::Songs => field::Field::Rings,
        Step::Albums | Step::Artists => field::Field::Waves,
        Step::Hours | Step::Facts => field::Field::Fan,
        Step::TopArtist | Step::Tops => field::Field::Portal,
    };
    let field = field::view("replay-story-field", kind, motion && !paused, window, cx);

    let input = window.use_keyed_state("mobile-replay-gestures", cx, |_, _| {
        RefCell::new(Gestures::default())
    });
    let (direction, pan) = {
        let mut gesture = input.read(cx).borrow_mut();
        if !gesture.story.ptr_eq(&Arc::downgrade(&data)) {
            *gesture = Gestures {
                story: Arc::downgrade(&data),
                step: index,
                ..Gestures::default()
            };
        } else if gesture.step != index {
            gesture.direction = if index > gesture.step { 1. } else { -1. };
            gesture.step = index;
            gesture.press = None;
        }
        if let Some(press) = &mut gesture.press {
            if !press.moved && !press.held {
                if now.saturating_duration_since(press.at) >= HOLD_TIME {
                    press.held = true;
                    press.paused_by_hold = !paused;
                    if press.paused_by_hold {
                        let weak = cx.weak_entity();
                        let held_input = input.clone();
                        window.on_next_frame(move |_, cx| {
                            let _ = weak.update(cx, |app, cx| {
                                if held_input
                                    .read(cx)
                                    .borrow()
                                    .press
                                    .as_ref()
                                    .is_some_and(|p| p.held && p.paused_by_hold)
                                {
                                    click(app, "story-hold", cx);
                                }
                            });
                        });
                        window.request_animation_frame();
                    }
                } else {
                    window.request_animation_frame();
                }
            }
        }
        (gesture.direction, gesture.pan)
    };

    let (safe_top, safe_bottom) = crate::safe_area();
    let viewport = window.viewport_size();
    let available = f32::from(viewport.height) - safe_top - safe_bottom - 171.;
    let design_width = f32::from(viewport.width).min(510.);
    let art_size = (design_width * 0.58).min(available * 0.48).clamp(96., 236.);
    let finished = index + 1 == data.steps.len();
    let progress = duration.map_or(1., |duration| {
        (elapsed / duration.as_secs_f32()).clamp(0., 1.)
    });
    let source = state
        .current()
        .filter(|_| !matches!(step, Step::Intro | Step::Minutes))
        .map(|track| (track.title.clone(), track.artist.clone()));
    let header = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(icon_action("story-close", "close", PAPER, cx))
        .child(match source {
            Some((song, artist)) => div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .max_w(px(234.))
                .rounded_full()
                .px_3()
                .py_2()
                .bg(rgba(0x100F17DA))
                .child(glyph("music", 15., accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(song),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .truncate()
                                .child(artist),
                        ),
                )
                .into_any_element(),
            None => div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .child(period_label(period))
                .into_any_element(),
        })
        .child(icon_action(
            "story-pause",
            if paused { "play" } else { "pause" },
            PAPER,
            cx,
        ));
    let inset = input.clone();
    let tracking = input.clone();
    let release = input.clone();
    let cancel = input.clone();
    let next = if finished {
        "story-close"
    } else {
        "story-next"
    };
    let next_label = text(if finished {
        "mobile-replay-done"
    } else {
        "mobile-replay-next"
    });
    let hint = index == 0
        && (1.7..5.8).contains(&elapsed)
        && !paused
        && f32::from(viewport.height) >= 700.;
    let timeline = div()
        .w_full()
        .h(px(2.))
        .rounded_full()
        .bg(rgba(0xFFFFFF32))
        .child(
            div()
                .w(relative(progress))
                .h_full()
                .rounded_full()
                .bg(rgb(accent)),
        );
    let footer = div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_2()
        .when(hint, |d| {
            d.child(
                div()
                    .text_center()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(PAPER))
                    .child(text("mobile-replay-swipe-hint")),
            )
        })
        .when(duration.is_some(), |d| d.child(timeline))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(if index > 0 {
                    icon_action("story-back", "chevron-left", PAPER, cx).into_any_element()
                } else {
                    div().size(px(48.)).into_any_element()
                })
                .child(
                    div()
                        .flex_1()
                        .text_center()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(format!("{} / {}", index + 1, data.steps.len())),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_sm().text_color(rgb(PAPER)).child(next_label))
                        .child(icon_action(
                            next,
                            if finished { "check" } else { "chevron-down" },
                            accent,
                            cx,
                        )),
                ),
        );
    let media_state = window.use_keyed_state(("mobile-replay-media", index), cx, |_, _| {
        RefCell::new(media::Selection::default())
    });
    let swipe_state = media_state.clone();
    let scroll_input = input.clone();
    let scroll_media = media_state.clone();
    let scroll_data = data.clone();
    let push = if motion {
        motion::push(motion::progress(elapsed, 0., motion::PAGE))
    } else {
        1.
    };
    let reveal = if motion {
        motion::enter(motion::progress(elapsed, 0., motion::ENTER))
    } else {
        1.
    };
    let shift = if motion {
        142. * direction * (1. - push) + f32::from(pan.y).clamp(-40., 40.)
    } else {
        0.
    };
    let scene = media::Scene {
        side: art_size,
        tint: accent,
        motion,
    };
    let compact = available < 530.;
    let body = match step {
        Step::TopArtist | Step::Songs | Step::Albums | Step::Artists | Step::Tops => {
            media::render(step, &data, scene, period, &media_state, app, window, cx)
        }
        _ => slides::stat(step, &data.summary, &name, elapsed, motion, scene, app),
    };

    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgb(BG))
        .text_color(rgb(PAPER))
        .child(
            div()
                .id("mobile-replay-story")
                .relative()
                .size_full()
                .max_w(px(510.))
                .mx_auto()
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap_3()
                .px_5()
                .pt(px(safe_top + 12.))
                .pb(px(safe_bottom + 12.))
                .child(div().absolute().inset_0().opacity(0.78).child(field))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(safe_top + 128.))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(rgba(0x000000D9), 0.),
                            linear_color_stop(rgba(0x00000000), 1.),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(safe_bottom + 124.))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(rgba(0x00000000), 0.),
                            linear_color_stop(rgba(0x000000D9), 1.),
                        )),
                )
                .child(header)
                .child(
                    div()
                        .id(("mobile-replay-slide", index))
                        .min_h_0()
                        .flex_1()
                        .when(compact, |d| d.overflow_y_scroll())
                        .child(
                            div()
                                .relative()
                                .top(px(shift))
                                .opacity(0.62 + 0.38 * reveal)
                                .min_h_full()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .py_2()
                                .child(body),
                        ),
                )
                .child(
                    long_press(input.clone(), cx.weak_entity())
                        .absolute()
                        .top(px(safe_top + 79.))
                        .bottom(px(safe_bottom + 72.))
                        .left_0()
                        .right_0(),
                )
                .on_scroll(cx.listener(move |app, event: &ScrollEvent, _, cx| {
                    if event.source != ScrollSource::Touch || compact {
                        return;
                    }
                    let mut input = scroll_input.read(cx).borrow_mut();
                    match event.touch_phase {
                        TouchPhase::Started => {
                            input.pan = point(px(0.), px(0.));
                            input.paged = false;
                        }
                        TouchPhase::Cancelled | TouchPhase::Ended => {
                            input.pan = point(px(0.), px(0.));
                            // The platform can still deliver momentum after the release.
                            // Only a new touch should be able to turn another chapter.
                            input.paged = true;
                            drop(input);
                            cx.notify();
                            return;
                        }
                        TouchPhase::Moved => {}
                    }
                    let ScrollDelta::Pixels(delta) = event.delta else {
                        return;
                    };
                    if input.paged {
                        return;
                    }
                    input.pan += delta;
                    let pan = input.pan;
                    let horizontal = pan.x.abs() >= px(50.) && pan.x.abs() > pan.y.abs() * 1.3;
                    let vertical = pan.y.abs() >= px(60.) && pan.y.abs() > pan.x.abs() * 1.3;
                    if horizontal || vertical {
                        input.paged = true;
                        input.pan = point(px(0.), px(0.));
                        drop(input);
                        let forward = if horizontal {
                            pan.x < px(0.)
                        } else {
                            pan.y < px(0.)
                        };
                        if !horizontal
                            || !media::swipe(step, forward, &scroll_data.summary, &scroll_media, cx)
                        {
                            click(app, if forward { "story-next" } else { "story-back" }, cx);
                        }
                    } else {
                        drop(input);
                        cx.notify();
                    }
                    cx.stop_propagation();
                }))
                .child(footer)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                        inset.read(cx).borrow_mut().press = Some(Press {
                            at: Instant::now(),
                            from: event.position,
                            moved: false,
                            held: false,
                            paused_by_hold: false,
                        });
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
                    if let Some(press) = &mut tracking.read(cx).borrow_mut().press {
                        let delta = event.position - press.from;
                        press.moved |= delta.x.abs() > px(14.) || delta.y.abs() > px(14.);
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |app, event: &MouseUpEvent, window, cx| {
                        let Some(press) = release.read(cx).borrow_mut().press.take() else {
                            return;
                        };
                        let delta = event.position - press.from;
                        if press.held {
                            if press.paused_by_hold {
                                click(app, "story-release", cx);
                            }
                        } else if delta.x.abs() > px(48.) && delta.x.abs() > delta.y.abs() * 1.3 {
                            let forward = delta.x < px(0.);
                            if !media::swipe(step, forward, &data.summary, &swipe_state, cx) {
                                click(app, if forward { "story-next" } else { "story-back" }, cx);
                            }
                        } else if !compact
                            && delta.y.abs() > px(60.)
                            && delta.y.abs() > delta.x.abs() * 1.3
                        {
                            click(
                                app,
                                if delta.y < px(0.) {
                                    "story-next"
                                } else {
                                    "story-back"
                                },
                                cx,
                            );
                        } else if delta.y.abs() < px(14.)
                            && delta.x.abs() < px(14.)
                            && !press.moved
                            && !matches!(step, Step::TopArtist | Step::Albums | Step::Tops)
                        {
                            let forward = event.position.x > window.viewport_size().width * 0.35;
                            click(app, if forward { "story-next" } else { "story-back" }, cx);
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(move |app, _, _, cx| {
                        if cancel
                            .read(cx)
                            .borrow_mut()
                            .press
                            .take()
                            .is_some_and(|press| press.paused_by_hold)
                        {
                            click(app, "story-release", cx);
                        }
                    }),
                ),
        )
}

fn long_press(input: Entity<RefCell<Gestures>>, app: WeakEntity<SurcoApp>) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !bounds.contains(&event.start_position) {
                    return;
                }
                match event.phase {
                    TouchPhase::Started => {
                        window.prevent_default();
                        let _ = app.update(cx, |app, cx| {
                            if app
                                .bridge
                                .state
                                .replay_story
                                .is_some_and(|story| story.paused.is_none())
                            {
                                input.read(cx).borrow_mut().press = Some(Press {
                                    at: Instant::now(),
                                    from: event.start_position,
                                    moved: false,
                                    held: true,
                                    paused_by_hold: true,
                                });
                                click(app, "story-hold", cx);
                            }
                        });
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        if input
                            .read(cx)
                            .borrow_mut()
                            .press
                            .take()
                            .is_some_and(|press| press.paused_by_hold)
                        {
                            let _ = app.update(cx, |app, cx| click(app, "story-release", cx));
                        }
                    }
                    TouchPhase::Moved => {}
                }
                cx.stop_propagation();
            });
        },
    )
}

fn icon_action(id: &'static str, icon: &'static str, color: u32, cx: &mut Cx<'_>) -> Div {
    let label = text(match id {
        "story-close" => "mobile-replay-close",
        "story-back" => "common-replay-back",
        "story-pause" if icon == "play" => "common-replay-story-go-on",
        "story-pause" => "common-replay-story-hold",
        _ => "mobile-replay-next",
    });
    let transport = matches!(id, "story-close" | "story-pause" | "story-back");
    let (background, fg) = if transport {
        (rgba(0x000000BB), color)
    } else {
        (rgb(PAPER), BG)
    };
    touch_control(
        Button::new(id)
            .text()
            .size(px(encore::CONTROL_BASE))
            .p_0()
            .rounded_full()
            .bg(background)
            .accessibility_label(label)
            .child(glyph(icon, 19., fg))
            .on_click(cx.listener(move |app, _, _, cx| click(app, id, cx))),
    )
}
