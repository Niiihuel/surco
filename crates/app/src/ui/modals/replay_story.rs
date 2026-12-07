//! Full-screen Instagram Stories–style Wrapped 2025 viewer for Your Replay.
//!
//! Alternates textured-feel monochrome (`COAL` / `CREAM`) editorial canvases with the four
//! Spotify Wrapped 2025 accents (Mustard Gold, Periwinkle Lavender, Coral Vermilion, Acid Lime),
//! GPU-painted op-art geometric patterns, sweeping continuous scribble lines, choreographed
//! 60 fps entrance & count-up animations, segmented auto-advancing progress bars, tap-left/right
//! navigation, press-and-hold to pause, horizontal swipe between slides, and swipe-down to close.

use std::{
    cell::RefCell,
    f32::consts::{PI, TAU},
    time::{Duration, Instant},
};

use chrono::Datelike;
use gpui_kit::{prelude::*, *};
use surco_engine::{
    replay::{self, Period, Step, Summary},
    state::STORY_STEP,
    UiAction,
};

use crate::icons::glyph;

use super::{
    replay::{grouped, hours_area_chart, CHART_COLORS},
    *,
};

// Wrapped 2025 editorial palette matching the Figma template.
const COAL: u32 = 0x1E1E1E;
const CREAM: u32 = 0xF2F1EB;
const YELLOW: u32 = 0xE5C11B;
const LAVENDER: u32 = 0x9B93FF;
const CORAL: u32 = 0xFF4B33;
const LIME: u32 = 0xB7EE38;

const HOLD_THRESHOLD: Duration = Duration::from_millis(210);
const OPEN_DURATION: f32 = 0.26;
const SLIDE_ENTER: f32 = 0.42;

#[derive(Clone, Copy)]
struct Press {
    at: Instant,
    start: Point<Pixels>,
    current: Point<Pixels>,
    held: bool,
    we_paused: bool,
}

#[derive(Default)]
struct StoryUi {
    opened_at: Option<Instant>,
    last_render: Option<Instant>,
    last_step: Option<usize>,
    step_dir: f32,
    press: Option<Press>,
    frame_bounds: Bounds<Pixels>,
}

#[derive(Clone, Copy)]
enum Theme {
    Dark,
    Light,
}

impl Theme {
    fn bg(self) -> u32 {
        match self {
            Theme::Dark => COAL,
            Theme::Light => CREAM,
        }
    }

    fn ink(self) -> u32 {
        match self {
            Theme::Dark => CREAM,
            Theme::Light => COAL,
        }
    }

    fn muted_ink(self) -> u32 {
        match self {
            Theme::Dark => 0xF2F1EBAA,
            Theme::Light => 0x1E1E1EAA,
        }
    }

    fn bar_track(self) -> u32 {
        match self {
            Theme::Dark => 0xFFFFFF44,
            Theme::Light => 0x1E1E1E33,
        }
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.55;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn stagger(t: f32, delay: f32, span: f32, motion: bool) -> f32 {
    if !motion {
        return 1.0;
    }
    ease_out_cubic(((t - delay) / span).clamp(0.0, 1.0))
}

fn count_up(target: u64, t: f32, delay: f32, span: f32, motion: bool) -> u64 {
    if !motion || target == 0 {
        return target;
    }
    let p = stagger(t, delay, span, true);
    ((target as f64) * (p as f64)).round() as u64
}

fn step_theme(step: Step) -> Theme {
    match step {
        Step::Intro
        | Step::TopArtist
        | Step::Artists
        | Step::Facts
        | Step::FirstPlay
        | Step::Albums => Theme::Dark,
        Step::Minutes | Step::Songs | Step::Hours | Step::Tops => Theme::Light,
    }
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(story) = app.bridge.state.replay_story else {
        return div();
    };
    let phone = crate::ui::mobile_layout();
    let period = app.bridge.state.replay_period;
    let Some(data) = app.bridge.state.replay_story_data() else {
        return div();
    };
    let summary = &data.summary;
    let steps = &data.steps;
    let total = steps.len().max(1);
    let step_idx = story.step.min(total - 1);
    let current_step = steps.get(step_idx).copied().unwrap_or(Step::Intro);
    let theme = step_theme(current_step);
    let motion = app.bridge.state.motion && !app.bridge.state.settings.reduce_motion;
    let now = Instant::now();
    let step_elapsed = story.at(now);
    let step_duration = STORY_STEP.as_secs_f32().max(0.1);
    let active_progress = (step_elapsed / step_duration).clamp(0.0, 1.0);
    let is_paused = story.paused.is_some();

    let ui_state = window.use_keyed_state("replay-story-ui", cx, |_, _| {
        RefCell::new(StoryUi::default())
    });

    let (open_p, step_dir, held, drag_y, drag_x) = {
        let mut ui = ui_state.read(cx).borrow_mut();
        // Reset animation & gesture state whenever the story was closed and reopened.
        if ui
            .last_render
            .is_some_and(|prev| now.saturating_duration_since(prev) > Duration::from_millis(500))
        {
            *ui = StoryUi {
                frame_bounds: ui.frame_bounds,
                ..StoryUi::default()
            };
        }
        ui.last_render = Some(now);
        let opened_at = *ui.opened_at.get_or_insert(now);
        if ui.last_step != Some(step_idx) {
            ui.step_dir = match ui.last_step {
                Some(prev) if step_idx > prev => 1.0,
                Some(prev) if step_idx < prev => -1.0,
                _ => 0.0,
            };
            ui.last_step = Some(step_idx);
        }

        // Detect press-and-hold threshold to pause just like Instagram Stories.
        let mut trigger_hold = false;
        let mut drag_y = 0.0_f32;
        let mut drag_x = 0.0_f32;
        let mut held = false;
        if let Some(press) = ui.press.as_mut() {
            let dx = f32::from(press.current.x - press.start.x);
            let dy = f32::from(press.current.y - press.start.y);
            let moved = (dx * dx + dy * dy).sqrt();
            if !press.held && moved < 14.0 && now.duration_since(press.at) >= HOLD_THRESHOLD {
                press.held = true;
                if !is_paused {
                    press.we_paused = true;
                    trigger_hold = true;
                }
            }
            held = press.held;
            if !held {
                if dy > 10.0 && dy > dx.abs() * 1.2 {
                    drag_y = (dy - 10.0).min(240.0);
                } else if dx.abs() > 14.0 && dx.abs() > dy.abs() * 1.2 {
                    drag_x = (dx * 0.25).clamp(-36.0, 36.0);
                }
            }
        }

        if trigger_hold {
            let weak = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = weak.update(cx, |app, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "story-hold".into(),
                        },
                        cx,
                    );
                });
            });
            window.request_animation_frame();
        }

        let open_p = if motion {
            ease_out_cubic(
                (now.duration_since(opened_at).as_secs_f32() / OPEN_DURATION).clamp(0.0, 1.0),
            )
        } else {
            1.0
        };
        (open_p, ui.step_dir, held, drag_y, drag_x)
    };

    let (safe_top, safe_bottom) = if phone {
        crate::safe_area()
    } else {
        (0.0, 0.0)
    };
    let viewport = window.viewport_size();
    let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));

    // Ambient phase freezes naturally while held/paused because `step_elapsed` pauses!
    let ambient = if motion { step_elapsed } else { 0.0 };
    let slide_enter = if motion {
        ease_out_cubic((step_elapsed / SLIDE_ENTER).clamp(0.0, 1.0))
    } else {
        1.0
    };
    let slide_shift_x = if motion {
        step_dir * 22.0 * (1.0 - slide_enter) + drag_x
    } else {
        0.0
    };

    // Top Instagram Stories segmented progress bars.
    let chrome_opacity = if held { 0.12 } else { 1.0 };
    let progress_bars = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(4.0))
        .children((0..total).map(|i| {
            let fill_frac = if i < step_idx {
                1.0
            } else if i == step_idx {
                active_progress
            } else {
                0.0
            };
            div()
                .flex_1()
                .h(px(2.75))
                .rounded_full()
                .overflow_hidden()
                .bg(rgba(theme.bar_track()))
                .child(
                    div()
                        .h_full()
                        .w(relative(fill_frac))
                        .rounded_full()
                        .bg(rgb(theme.ink())),
                )
        }));

    // Compact Instagram Stories header row: Replay identity on left, pause & close icons on right.
    let period_label = text(&format!("common-replay-{}", period.slug()));
    let (btn_bg, btn_border, btn_fg) = match theme {
        Theme::Dark => (0x1E1E1ED9_u32, 0xF2F1EB44_u32, CREAM),
        Theme::Light => (0x1E1E1EE6_u32, 0xF2F1EB33_u32, CREAM),
    };
    let icon_btn = |id: &'static str, icon_name: &'static str, cx: &mut Cx<'_>| {
        div()
            .id(id)
            .size(px(36.0))
            .rounded_full()
            .bg(rgba(btn_bg))
            .border_1()
            .border_color(rgba(btn_border))
            .hover(|s| s.opacity(0.85))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: id.into() }, cx);
            }))
            .child(glyph(icon_name, 16.0, btn_fg))
    };

    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2p5()
                .min_w_0()
                .child(
                    div()
                        .size(px(32.0))
                        .rounded_full()
                        .bg(rgb(theme.ink()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(glyph("replay", 16.0, theme.bg())),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .font_family(DISPLAY_FONT)
                                        .text_xs()
                                        .text_color(rgb(theme.ink()))
                                        .truncate()
                                        .child(text("common-replay")),
                                )
                                .when(is_paused && !held, |d| {
                                    d.child(
                                        div()
                                            .px_1p5()
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(rgb(theme.ink()))
                                            .text_size(px(9.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(theme.bg()))
                                            .child("PAUSED"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(theme.muted_ink()))
                                .child(period_label),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(icon_btn(
                    "story-pause",
                    if is_paused { "play" } else { "pause" },
                    cx,
                ))
                .child(icon_btn("story-close", "close", cx)),
        );

    let top_chrome = div()
        .w_full()
        .pt(px(safe_top + 12.0))
        .px(px(14.0))
        .pb(px(6.0))
        .opacity(chrome_opacity)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(progress_bars)
        .child(header);

    // Slide artwork + animated content
    let (bg_canvas, slide_body) = render_slide(
        current_step,
        period,
        summary,
        step_elapsed,
        ambient,
        motion,
        phone,
        app,
        cx,
    );

    // Standardized Wrapped 2025 bottom editorial footer
    let footer = div()
        .w_full()
        .px(px(20.0))
        .pt(px(8.0))
        .pb(px(safe_bottom + 18.0))
        .opacity(if held {
            0.35
        } else {
            stagger(step_elapsed, 0.18, 0.35, motion)
        })
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .size(px(26.0))
                .rounded_full()
                .bg(rgb(theme.ink()))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("replay", 14.0, theme.bg())),
        )
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(theme.ink()))
                .child(format!("SURCO REPLAY · {}", current_year())),
        );

    // Story frame dimensions: full-bleed on phones, vertical 9:16 card on desktop.
    let frame_w = if phone {
        vw
    } else {
        416.0_f32.min((vw - 120.0).max(320.0))
    };
    let frame_h = if phone {
        vh
    } else {
        (vh - 48.0).clamp(540.0, 748.0)
    };

    let ui_down = ui_state.clone();
    let ui_move = ui_state.clone();
    let ui_up = ui_state.clone();
    let ui_bounds = ui_state.clone();

    let mut stage = div()
        .id("replay-story-stage")
        .relative()
        .overflow_hidden()
        .bg(rgb(theme.bg()))
        .occlude()
        .flex()
        .flex_col()
        .when(phone, |d| d.size_full())
        .when(!phone, |d| {
            d.w(px(frame_w))
                .h(px(frame_h))
                .rounded(px(22.0))
                .border_1()
                .border_color(rgba(0xFFFFFF18))
                .shadow_2xl()
        })
        .top(px(drag_y + (1.0 - open_p) * 18.0))
        .opacity(open_p * (1.0 - (drag_y / 360.0).clamp(0.0, 0.45)))
        // Record stage bounds every frame for accurate tap-left / tap-right split.
        .child(
            canvas(
                move |bounds, _, cx| {
                    ui_bounds.read(cx).borrow_mut().frame_bounds = bounds;
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        // Animated background op-art & scribble lines layer.
        .child(bg_canvas)
        // Top Instagram Stories progress + header.
        .child(top_chrome)
        // Animated slide content area (shifts gently in travel direction on step change).
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .left(px(slide_shift_x))
                .opacity(slide_enter)
                .flex()
                .flex_col()
                .justify_center()
                .px(px(22.0))
                .child(slide_body),
        )
        // Standardized Wrapped 2025 bottom footer.
        .child(footer)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                ui_down.read(cx).borrow_mut().press = Some(Press {
                    at: Instant::now(),
                    start: event.position,
                    current: event.position,
                    held: false,
                    we_paused: false,
                });
            }),
        )
        .on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
            let mut ui = ui_move.read(cx).borrow_mut();
            if let Some(press) = ui.press.as_mut() {
                press.current = event.position;
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseUpEvent, _, cx| {
                cx.stop_propagation();
                let (press, bounds) = {
                    let mut ui = ui_up.read(cx).borrow_mut();
                    (ui.press.take(), ui.frame_bounds)
                };
                let Some(press) = press else { return };
                let dx = f32::from(event.position.x - press.start.x);
                let dy = f32::from(event.position.y - press.start.y);

                // Swipe down dismisses like Instagram Stories.
                if dy > 78.0 && dy > dx.abs() * 1.2 {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "story-close".into(),
                        },
                        cx,
                    );
                    return;
                }
                // Horizontal swipe navigates between slides.
                if dx.abs() > 54.0 && dx.abs() > dy.abs() * 1.2 {
                    let action = if dx < 0.0 { "story-next" } else { "story-back" };
                    app.dispatch(UiAction::Clicked { id: action.into() }, cx);
                    return;
                }
                // Releasing after a press-and-hold resumes only if the hold paused it.
                if press.held {
                    if press.we_paused {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "story-release".into(),
                            },
                            cx,
                        );
                    }
                    return;
                }
                // Quick tap: left 30% goes back, right 70% advances.
                let width = f32::from(bounds.size.width).max(1.0);
                let rel_x = f32::from(event.position.x - bounds.origin.x) / width;
                let action = if rel_x < 0.30 {
                    "story-back"
                } else {
                    "story-next"
                };
                app.dispatch(UiAction::Clicked { id: action.into() }, cx);
            }),
        );

    if phone {
        return div()
            .absolute()
            .inset_0()
            .bg(rgb(0x000000))
            .occlude()
            .child(stage);
    }

    // Desktop: Instagram Web Stories layout with side navigation arrows flanking the 9:16 card.
    let nav_arrow = |id: &'static str, icon: &'static str, enabled: bool, cx: &mut Cx<'_>| {
        div()
            .id(id)
            .size(px(44.0))
            .rounded_full()
            .bg(rgba(if enabled { 0xFFFFFF1F } else { 0xFFFFFF0A }))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(rgba(0xFFFFFF33)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: id.into() }, cx);
                    }))
            })
            .opacity(if enabled { 1.0 } else { 0.3 })
            .flex()
            .items_center()
            .justify_center()
            .child(glyph(icon, 20.0, CREAM))
    };

    // Keep hover cursor friendly on desktop card.
    stage = stage.cursor_pointer();

    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x0A0A0AE6))
        .opacity(open_p)
        .flex()
        .items_center()
        .justify_center()
        .gap_6()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, _, _, cx| {
                app.dispatch(
                    UiAction::Clicked {
                        id: "story-close:outside".into(),
                    },
                    cx,
                );
            }),
        )
        .child(nav_arrow("story-back", "chevron-left", step_idx > 0, cx))
        .child(stage)
        .child(nav_arrow("story-next", "chevron-right", true, cx))
}

fn current_year() -> i32 {
    chrono::Local::now().year()
}

// ============================================================================
// Wrapped 2025 Slide Layouts
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_slide(
    step: Step,
    period: Period,
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
    phone: bool,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> (AnyElement, Div) {
    match step {
        Step::Intro | Step::FirstPlay | Step::Albums => {
            slide_intro(period, summary, t, ambient, motion)
        }
        Step::Minutes => slide_minutes(summary, t, ambient, motion, phone),
        Step::TopArtist => slide_top_artist(summary, t, ambient, motion, phone, app, cx),
        Step::Songs => slide_songs(summary, t, ambient, motion, app, cx),
        Step::Artists => slide_artists(summary, t, ambient, motion, app, cx),
        Step::Hours => slide_hours(summary, period, t, ambient, motion),
        Step::Facts => slide_facts(summary, t, ambient, motion, app),
        Step::Tops => slide_summary(summary, t, ambient, motion, phone, app),
    }
}

/// Slide 1: Wrapped 2025 Cover/Banner style (`COAL` + Acid Lime `#B7EE38` + Warped Checkerboard).
fn slide_intro(
    period: Period,
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
) -> (AnyElement, Div) {
    let p_pattern = stagger(t, 0.0, 0.55, motion);
    let p_scribble = stagger(t, 0.08, 0.75, motion);
    let p_eyebrow = stagger(t, 0.10, 0.35, motion);
    let p_banner = if motion {
        ease_out_back(((t - 0.16) / 0.45).clamp(0.0, 1.0))
    } else {
        1.0
    };
    let p_year = stagger(t, 0.28, 0.40, motion);
    let p_copy = stagger(t, 0.40, 0.40, motion);
    let plays_shown = count_up(summary.plays as u64, t, 0.35, 0.70, motion);

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // Top-right warped checkerboard op-art block cleanly below the story header.
            let patch = Bounds {
                origin: bounds.origin + point(bounds.size.width * 0.52, bounds.size.height * 0.14),
                size: size(bounds.size.width * 0.52, bounds.size.height * 0.24),
            };
            paint_warped_checker(patch, CREAM, COAL, p_pattern, ambient * 0.35, window);
            // Sweeping fine white scribble loops top & bottom.
            paint_scribble(bounds, rgba(0xF2F1EB99), p_scribble, 0, window);
            paint_scribble(
                bounds,
                rgba(0xB7EE3866),
                stagger(t, 0.22, 0.7, motion),
                1,
                window,
            );
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let period_tag = text(&format!("common-replay-{}", period.slug())).to_uppercase();
    let year = current_year().to_string();

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(14.0))
        .child(
            div()
                .relative()
                .top(px(16.0 * (1.0 - p_eyebrow)))
                .opacity(p_eyebrow)
                .font_family(DISPLAY_FONT)
                .text_size(px(22.0))
                .text_color(rgb(LIME))
                .child(period_tag),
        )
        .child(
            div()
                .relative()
                .top(px(18.0 * (1.0 - p_banner.min(1.0))))
                .opacity(p_banner.clamp(0.0, 1.0))
                .w_full()
                .px(px(16.0))
                .py(px(10.0))
                .rounded(px(4.0))
                .bg(rgb(LIME))
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(46.0))
                        .line_height(px(50.0))
                        .text_color(rgb(COAL))
                        .child("REPLAY"),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(20.0 * (1.0 - p_year)))
                .opacity(p_year)
                .font_family(DISPLAY_FONT)
                .text_size(px(62.0))
                .line_height(px(64.0))
                .text_color(rgb(LIME))
                .child(year),
        )
        .child(
            div()
                .mt(px(10.0))
                .relative()
                .top(px(16.0 * (1.0 - p_copy)))
                .opacity(p_copy)
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(22.0))
                        .line_height(px(28.0))
                        .text_color(rgb(CREAM))
                        .child(text("common-replay-intro")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().size(px(7.0)).rounded_full().bg(rgb(LIME)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(LIME))
                                .child(format!(
                                    "{} {} · {} {} · {} {}",
                                    grouped(plays_shown),
                                    localized!("common-replay-plays", count = summary.plays),
                                    grouped(summary.songs as u64),
                                    localized!("common-replay-songs", count = summary.songs),
                                    grouped(summary.artists as u64),
                                    localized!("common-replay-artists", count = summary.artists),
                                )),
                        ),
                ),
        );

    (bg, body)
}

/// Slide 2: Wrapped 2025 "My Listening Age"–style giant centered numeral on `CREAM` + `LAVENDER`.
fn slide_minutes(
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
    phone: bool,
) -> (AnyElement, Div) {
    let p_pattern = stagger(t, 0.0, 0.55, motion);
    let p_scribble = stagger(t, 0.08, 0.75, motion);
    let p_title = stagger(t, 0.12, 0.35, motion);
    let p_num = stagger(t, 0.18, 0.45, motion);
    let p_sub = stagger(t, 0.42, 0.40, motion);
    let shown_min = count_up(summary.minutes, t, 0.18, 0.85, motion);

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let patch = Bounds {
                origin: bounds.origin + point(bounds.size.width * 0.54, bounds.size.height * 0.14),
                size: size(bounds.size.width * 0.48, bounds.size.height * 0.22),
            };
            paint_warped_checker(patch, COAL, CREAM, p_pattern, ambient * 0.25, window);
            paint_scribble(bounds, rgba(0x1E1E1E88), p_scribble, 0, window);
            paint_scribble(
                bounds,
                rgba(0x1E1E1E99),
                stagger(t, 0.22, 0.75, motion),
                2,
                window,
            );
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let days = summary.minutes / (24 * 60);
    let equivalent = if days >= 1 {
        localized!("common-replay-minutes-days", count = days)
    } else if summary.minutes >= 60 {
        localized!("common-replay-minutes-hours", count = summary.minutes / 60)
    } else {
        String::new()
    };

    let stat_chip = |val: u64, unit: String, delay: f32| {
        let p = stagger(t, delay, 0.35, motion);
        div()
            .relative()
            .top(px(12.0 * (1.0 - p)))
            .opacity(p)
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(4.0))
            .bg(rgb(COAL))
            .flex()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .font_family(DISPLAY_FONT)
                    .text_sm()
                    .text_color(rgb(LAVENDER))
                    .child(grouped(val)),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(CREAM))
                    .child(unit),
            )
    };

    let num_str = grouped(shown_min);
    let font_sz = if num_str.len() > 6 {
        56.0
    } else if phone {
        76.0
    } else {
        84.0
    };

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.0))
        .child(
            div()
                .relative()
                .top(px(14.0 * (1.0 - p_title)))
                .opacity(p_title)
                .font_family(DISPLAY_FONT)
                .text_base()
                .text_color(rgb(COAL))
                .text_center()
                .child(text("common-replay-minutes-title")),
        )
        // Outlined-feel giant numeral: crisp dark drop offset behind vivid LAVENDER figure.
        .child(
            div()
                .relative()
                .top(px(20.0 * (1.0 - p_num)))
                .opacity(p_num)
                .px(px(6.0))
                .pb(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .left(px(9.0))
                        .top(px(3.0))
                        .whitespace_nowrap()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(font_sz))
                        .line_height(px(font_sz + 6.0))
                        .text_color(rgb(COAL))
                        .child(num_str.clone()),
                )
                .child(
                    div()
                        .relative()
                        .whitespace_nowrap()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(font_sz))
                        .line_height(px(font_sz + 6.0))
                        .text_color(rgb(LAVENDER))
                        .child(num_str),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(12.0 * (1.0 - p_sub)))
                .opacity(p_sub)
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(COAL))
                        .child(localized!("common-replay-minutes", count = summary.minutes)),
                )
                .when(!equivalent.is_empty(), |d| {
                    d.child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(0x1E1E1EBB))
                            .text_center()
                            .child(equivalent),
                    )
                }),
        )
        .child(
            div()
                .pt_3()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap_2()
                .child(stat_chip(
                    summary.plays as u64,
                    localized!("common-replay-plays", count = summary.plays),
                    0.46,
                ))
                .child(stat_chip(
                    summary.songs as u64,
                    localized!("common-replay-songs", count = summary.songs),
                    0.54,
                ))
                .child(stat_chip(
                    summary.artists as u64,
                    localized!("common-replay-artists", count = summary.artists),
                    0.62,
                )),
        );

    (bg, body)
}

/// Slide 3: Wrapped 2025 "My Top Artist" (`COAL` + Coral `#FF4B33` echo rings & thin outlined frame).
fn slide_top_artist(
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
    phone: bool,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> (AnyElement, Div) {
    let count = summary.top_artists.len().min(5);
    let idx = if count > 0 {
        (app.bridge.state.replay_deck(Instant::now()).floor() as usize) % count
    } else {
        0
    };
    let artist = summary.top_artists.get(idx);
    let art = artist.and_then(|a| app.cover(a.track.artwork_url.as_deref()));

    let p_rings = stagger(t, 0.04, 0.65, motion);
    let p_photo = if motion {
        ease_out_back(((t - 0.08) / 0.45).clamp(0.0, 1.0))
    } else {
        1.0
    };
    let p_box = stagger(t, 0.22, 0.38, motion);
    let p_stats = stagger(t, 0.38, 0.38, motion);
    let p_scribble = stagger(t, 0.12, 0.80, motion);

    let photo_size = if phone { 196.0 } else { 184.0 };
    let ring_r = photo_size * 0.5;

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            paint_scribble(bounds, rgba(0xF2F1EB77), p_scribble, 3, window);
            paint_echo_rings(
                bounds,
                0.38,
                ring_r,
                rgb(CORAL).into(),
                p_rings,
                ambient,
                window,
            );
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let Some(artist) = artist else {
        return (bg, div().child(detail(text("common-replay-empty"))));
    };

    let shown_mins = count_up(artist.minutes, t, 0.36, 0.70, motion);

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(18.0))
        // Circular artist portrait with coral outline border.
        .child(
            div()
                .relative()
                .top(px(14.0 * (1.0 - p_photo.min(1.0))))
                .opacity(p_photo.clamp(0.0, 1.0))
                .size(px(photo_size))
                .rounded_full()
                .border(px(2.0))
                .border_color(rgb(CORAL))
                .overflow_hidden()
                .shadow_2xl()
                .child(cover(art, px(photo_size - 4.0))),
        )
        // Iconic Figma thin coral-outlined rectangular name box.
        .child(
            div()
                .relative()
                .top(px(16.0 * (1.0 - p_box)))
                .opacity(p_box)
                .w_full()
                .px(px(18.0))
                .py(px(16.0))
                .border(px(1.5))
                .border_color(rgb(CORAL))
                .bg(rgba(0x1E1E1ED9))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(CREAM))
                        .child(localized!("common-replay-top-artist", rank = idx + 1)),
                )
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(28.0))
                        .line_height(px(34.0))
                        .text_color(rgb(CREAM))
                        .text_center()
                        .child(artist.track.artist.clone()),
                ),
        )
        // Minutes listened & plays readout below frame.
        .child(
            div()
                .relative()
                .top(px(14.0 * (1.0 - p_stats)))
                .opacity(p_stats)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0xF2F1EBBB))
                        .child(text("common-replay-minutes-title")),
                )
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(30.0))
                        .text_color(rgb(CREAM))
                        .child(grouped(shown_mins)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(CORAL))
                        .child(localized!(
                            "common-replay-song-heard",
                            plays = artist.plays,
                            minutes = artist.minutes
                        )),
                ),
        )
        .when(count > 1, |d| {
            d.child(
                div()
                    .id("story-replay-deck")
                    .mt_1()
                    .px_4()
                    .py_1p5()
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(0xFF4B3388))
                    .bg(rgba(0xFF4B3322))
                    .hover(|s| s.bg(rgba(0xFF4B3340)))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(CREAM))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "replay-deck".into(),
                            },
                            cx,
                        );
                    }))
                    .child(text("common-replay-deal")),
            )
        });

    (bg, body)
}

/// Slide 4: Wrapped 2025 "My Top Genres / Songs" (`CREAM` + Polka Dots & Coral + black label blocks).
fn slide_songs(
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> (AnyElement, Div) {
    let p_pattern = stagger(t, 0.0, 0.55, motion);
    let p_scribble = stagger(t, 0.12, 0.75, motion);
    let p_title = stagger(t, 0.08, 0.35, motion);

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let patch = Bounds {
                origin: bounds.origin + point(bounds.size.width * 0.56, bounds.size.height * 0.58),
                size: size(bounds.size.width * 0.48, bounds.size.height * 0.32),
            };
            paint_polka_dots(patch, COAL, Some(CORAL), p_pattern, ambient * 0.3, window);
            paint_scribble(bounds, rgba(0x1E1E1E99), p_scribble, 2, window);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let mut list = div().w_full().flex().flex_col().gap(px(10.0));
    for (i, rank) in summary.top_songs.iter().take(5).enumerate() {
        let p = stagger(t, 0.16 + i as f32 * 0.09, 0.36, motion);
        let art = app.cover(rank.track.artwork_url.as_deref());
        let action_id = format!("story-song:{i}");
        list = list.child(
            div()
                .id(SharedString::from(format!("story-song-row:{i}")))
                .relative()
                .left(px(-24.0 * (1.0 - p)))
                .opacity(p)
                .w_full()
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: action_id.clone(),
                        },
                        cx,
                    );
                }))
                .child(
                    div()
                        .w(px(22.0))
                        .flex_shrink_0()
                        .font_family(DISPLAY_FONT)
                        .text_lg()
                        .text_color(rgb(COAL))
                        .child(format!("{}", i + 1)),
                )
                .child(
                    div()
                        .size(px(46.0))
                        .flex_shrink_0()
                        .border_1()
                        .border_color(rgb(COAL))
                        .overflow_hidden()
                        .child(cover(art, px(44.0))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(3.0))
                        // Iconic Figma high-contrast rectangular label block!
                        .child(
                            div()
                                .max_w_full()
                                .px(px(8.0))
                                .py(px(3.0))
                                .bg(rgb(COAL))
                                .child(
                                    div()
                                        .font_family(DISPLAY_FONT)
                                        .text_size(px(if i == 0 { 16.0 } else { 14.0 }))
                                        .text_color(rgb(CREAM))
                                        .truncate()
                                        .child(rank.track.title.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(0x1E1E1ECC))
                                .truncate()
                                .child(format!(
                                    "{} · {}",
                                    rank.track.artist,
                                    localized!("common-replay-plays-of", count = rank.plays)
                                )),
                        ),
                ),
        );
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(16.0))
        .child(
            div()
                .relative()
                .top(px(12.0 * (1.0 - p_title)))
                .opacity(p_title)
                .font_family(DISPLAY_FONT)
                .text_base()
                .text_color(rgb(COAL))
                .text_center()
                .child(text("common-replay-top-songs")),
        )
        .child(list);

    (bg, body)
}

/// Slide 5: Wrapped 2025 "My Top Artists" (`COAL` + Mustard Gold angled stripes & concentric arcs + white pills).
fn slide_artists(
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> (AnyElement, Div) {
    let p_pattern = stagger(t, 0.0, 0.55, motion);
    let p_scribble = stagger(t, 0.10, 0.75, motion);
    let p_title = stagger(t, 0.08, 0.35, motion);

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // Top-left angled stripe band with a Gold stripe (matching Figma My Top Artists).
            let top_left = Bounds {
                origin: bounds.origin,
                size: size(bounds.size.width * 0.42, bounds.size.height * 0.19),
            };
            paint_angled_stripes(top_left, CREAM, YELLOW, p_pattern, window);

            // Bottom-right concentric op-art arcs with a Gold ring.
            let bot_right = Bounds {
                origin: bounds.origin + point(bounds.size.width * 0.54, bounds.size.height * 0.46),
                size: size(bounds.size.width * 0.48, bounds.size.height * 0.40),
            };
            paint_concentric_arcs(bot_right, CREAM, YELLOW, p_pattern, ambient * 0.35, window);

            paint_scribble(bounds, rgba(0xF2F1EB77), p_scribble, 4, window);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let mut list = div().w_full().flex().flex_col().gap(px(10.0));
    for (i, rank) in summary.top_artists.iter().take(5).enumerate() {
        let p = stagger(t, 0.16 + i as f32 * 0.09, 0.36, motion);
        let art = app.cover(rank.track.artwork_url.as_deref());
        let action_id = format!("story-artist:{i}");
        list = list.child(
            div()
                .id(SharedString::from(format!("story-artist-row:{i}")))
                .relative()
                .left(px(-24.0 * (1.0 - p)))
                .opacity(p)
                .w_full()
                .flex()
                .items_center()
                .gap(px(12.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: action_id.clone(),
                        },
                        cx,
                    );
                }))
                .child(
                    div()
                        .w(px(22.0))
                        .flex_shrink_0()
                        .font_family(DISPLAY_FONT)
                        .text_lg()
                        .text_color(rgb(CREAM))
                        .child(format!("{}", i + 1)),
                )
                .child(
                    div()
                        .size(px(48.0))
                        .flex_shrink_0()
                        .border_1()
                        .border_color(rgba(0xF2F1EB66))
                        .overflow_hidden()
                        .child(cover(art, px(46.0))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(3.0))
                        .child(
                            div()
                                .max_w_full()
                                .px(px(9.0))
                                .py(px(3.5))
                                .bg(rgb(CREAM))
                                .child(
                                    div()
                                        .font_family(DISPLAY_FONT)
                                        .text_size(px(14.0))
                                        .text_color(rgb(COAL))
                                        .truncate()
                                        .child(rank.track.artist.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(0xF2F1EBCC))
                                .truncate()
                                .child(localized!(
                                    "common-replay-song-heard",
                                    plays = rank.plays,
                                    minutes = rank.minutes
                                )),
                        ),
                ),
        );
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(16.0))
        .child(
            div()
                .relative()
                .top(px(12.0 * (1.0 - p_title)))
                .opacity(p_title)
                .px(px(12.0))
                .py(px(4.0))
                .bg(rgb(CREAM))
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_sm()
                        .text_color(rgb(COAL))
                        .child(text("common-replay-top-artists")),
                ),
        )
        .child(list);

    (bg, body)
}

/// Slide 6: 24-Hour Listening Rhythm (`CREAM` + Shifted Stripes + GPU Stacked AreaChart).
fn slide_hours(
    summary: &Summary,
    period: Period,
    t: f32,
    _ambient: f32,
    motion: bool,
) -> (AnyElement, Div) {
    let p_pattern = stagger(t, 0.0, 0.55, motion);
    let p_scribble = stagger(t, 0.12, 0.75, motion);
    let p_title = stagger(t, 0.08, 0.35, motion);
    let p_chart = stagger(t, 0.22, 0.45, motion);

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let patch = Bounds {
                origin: bounds.origin + point(bounds.size.width * 0.52, bounds.size.height * 0.14),
                size: size(bounds.size.width * 0.48, bounds.size.height * 0.18),
            };
            paint_shifted_stripes(patch, COAL, Some(YELLOW), p_pattern, window);
            paint_scribble(bounds, rgba(0x1E1E1E88), p_scribble, 2, window);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let (series_names, chart) = hours_area_chart(summary, period, "story-hours-area-chart");

    let legend =
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .children(series_names.into_iter().enumerate().map(|(i, name)| {
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .size(px(9.0))
                            .rounded_full()
                            .bg(rgb(CHART_COLORS[i.min(3)])),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(COAL))
                            .child(name),
                    )
            }));

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(14.0))
        .child(
            div()
                .relative()
                .top(px(14.0 * (1.0 - p_title)))
                .opacity(p_title)
                .px(px(12.0))
                .py(px(5.0))
                .bg(rgb(COAL))
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_base()
                        .text_color(rgb(YELLOW))
                        .child(text("common-replay-when")),
                ),
        )
        .children(replay::part_of_day(&summary.hours).map(|part| {
            div()
                .relative()
                .top(px(12.0 * (1.0 - p_title)))
                .opacity(p_title)
                .font_family(DISPLAY_FONT)
                .text_lg()
                .line_height(px(24.0))
                .text_color(rgb(COAL))
                .child(text(part))
        }))
        .child(div().opacity(p_chart).child(legend))
        .child(
            div()
                .relative()
                .top(px(16.0 * (1.0 - p_chart)))
                .opacity(p_chart)
                .w_full()
                .p_3()
                .border(px(1.5))
                .border_color(rgb(COAL))
                .bg(rgba(0xF2F1EBEE))
                .child(
                    div()
                        .w_full()
                        .h(px(210.0))
                        .text_color(rgb(COAL))
                        .child(chart),
                ),
        );

    (bg, body)
}

/// Slide 7: Highlights & Club-style Facts (`COAL` + Polka Dots + Gold/Coral/Lavender stat blocks).
fn slide_facts(
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
    app: &mut SurcoApp,
) -> (AnyElement, Div) {
    let p_pattern = stagger(t, 0.0, 0.55, motion);
    let p_scribble = stagger(t, 0.12, 0.75, motion);
    let p_title = stagger(t, 0.08, 0.35, motion);

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let patch = Bounds {
                origin: bounds.origin + point(bounds.size.width * 0.56, bounds.size.height * 0.14),
                size: size(bounds.size.width * 0.46, bounds.size.height * 0.23),
            };
            paint_polka_dots(patch, CREAM, Some(LIME), p_pattern, ambient * 0.28, window);
            paint_scribble(bounds, rgba(0xF2F1EB77), p_scribble, 0, window);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let mut stack = div().w_full().flex().flex_col().gap(px(12.0));
    let mut slot_idx = 0usize;

    if summary.streak > 1 {
        let p = stagger(t, 0.14 + slot_idx as f32 * 0.12, 0.40, motion);
        let streak_shown = count_up(summary.streak as u64, t, 0.18, 0.65, motion);
        slot_idx += 1;
        stack = stack.child(
            div()
                .relative()
                .top(px(18.0 * (1.0 - p)))
                .opacity(p)
                .w_full()
                .p_4()
                .border(px(1.5))
                .border_color(rgb(YELLOW))
                .bg(rgba(0x1E1E1EE0))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .font_family(DISPLAY_FONT)
                                .text_sm()
                                .text_color(rgb(YELLOW))
                                .child(text("common-replay-streak-title")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgba(0xF2F1EBCC))
                                .child(text("common-replay-streak")),
                        ),
                )
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(44.0))
                        .line_height(px(46.0))
                        .text_color(rgb(YELLOW))
                        .child(streak_shown.to_string()),
                ),
        );
    }

    if let Some((day, mins)) = summary.busiest_day {
        let p = stagger(t, 0.14 + slot_idx as f32 * 0.12, 0.40, motion);
        slot_idx += 1;
        stack = stack.child(
            div()
                .relative()
                .top(px(18.0 * (1.0 - p)))
                .opacity(p)
                .w_full()
                .p_4()
                .bg(rgb(CREAM))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .font_family(DISPLAY_FONT)
                                .text_sm()
                                .text_color(rgb(COAL))
                                .child(text("common-replay-busiest-title")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(0x1E1E1ECC))
                                .child(localized!(
                                    "common-replay-busiest-line",
                                    minutes = mins,
                                    year = day.format("%Y").to_string()
                                )),
                        ),
                )
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(34.0))
                        .text_color(rgb(CORAL))
                        .child(day.format("%d/%m").to_string()),
                ),
        );
    }

    if let Some((track, times)) = &summary.on_repeat {
        let p = stagger(t, 0.14 + slot_idx as f32 * 0.12, 0.40, motion);
        let art = app.cover(track.artwork_url.as_deref());
        stack = stack.child(
            div()
                .relative()
                .top(px(18.0 * (1.0 - p)))
                .opacity(p)
                .w_full()
                .p_4()
                .bg(rgb(LAVENDER))
                .flex()
                .items_center()
                .gap_3p5()
                .child(
                    div()
                        .size(px(64.0))
                        .flex_shrink_0()
                        .p(px(2.0))
                        .bg(rgb(COAL))
                        .child(cover(art, px(60.0))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(COAL))
                                .child(text("common-replay-on-repeat-title")),
                        )
                        .child(
                            div()
                                .max_w_full()
                                .px(px(7.0))
                                .py(px(2.0))
                                .bg(rgb(COAL))
                                .child(
                                    div()
                                        .font_family(DISPLAY_FONT)
                                        .text_xs()
                                        .text_color(rgb(CREAM))
                                        .truncate()
                                        .child(track.title.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(COAL))
                                .child(localized!("common-replay-on-repeat-line", times = *times)),
                        ),
                ),
        );
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(16.0))
        .child(
            div()
                .relative()
                .top(px(12.0 * (1.0 - p_title)))
                .opacity(p_title)
                .px(px(12.0))
                .py(px(4.0))
                .bg(rgb(LIME))
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_sm()
                        .text_color(rgb(COAL))
                        .child(text("common-replay-highlights")),
                ),
        )
        .child(stack);

    (bg, body)
}

/// Slide 8: Wrapped 2025 "Top Artists + Songs" Shareable Summary Card (`CREAM` + Stacked Vertical Year + Warped Checkerboard).
fn slide_summary(
    summary: &Summary,
    t: f32,
    ambient: f32,
    motion: bool,
    phone: bool,
    app: &mut SurcoApp,
) -> (AnyElement, Div) {
    let p_hero = stagger(t, 0.06, 0.42, motion);
    let p_pattern = stagger(t, 0.0, 0.50, motion);
    let p_lists = stagger(t, 0.24, 0.42, motion);
    let p_stats = stagger(t, 0.42, 0.40, motion);
    let mins_shown = count_up(summary.minutes, t, 0.35, 0.70, motion);
    let plays_shown = count_up(summary.plays as u64, t, 0.42, 0.70, motion);

    let bg = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            paint_scribble(
                bounds,
                rgba(0x1E1E1E55),
                stagger(t, 0.14, 0.75, motion),
                1,
                window,
            );
        },
    )
    .absolute()
    .inset_0()
    .into_any_element();

    let top_art = summary
        .top_artists
        .first()
        .or_else(|| summary.top_songs.first())
        .and_then(|r| app.cover(r.track.artwork_url.as_deref()));

    let year_digits: Vec<String> = current_year()
        .to_string()
        .chars()
        .map(|c| c.to_string())
        .collect();
    let art_box = if phone { 178.0 } else { 188.0 };

    // Upper hero: vertical stacked year digits on left + cover framed over warped checkerboard on right!
    let hero = div()
        .relative()
        .top(px(14.0 * (1.0 - p_hero)))
        .opacity(p_hero)
        .w_full()
        .h(px(art_box + 26.0))
        .overflow_hidden()
        .flex()
        .items_center()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let patch = Bounds {
                        origin: bounds.origin + point(bounds.size.width * 0.18, px(0.0)),
                        size: size(bounds.size.width * 0.82, bounds.size.height),
                    };
                    paint_warped_checker(patch, COAL, CREAM, p_pattern, ambient * 0.25, window);
                },
            )
            .absolute()
            .inset_0(),
        )
        // Left vertical stacked year (`2 / 0 / 2 / 6`) in Coral with dark offset shadow.
        .child(
            div()
                .relative()
                .w(px(58.0))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .py(px(2.0))
                .children(year_digits.into_iter().map(|d| {
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .absolute()
                                .left(px(2.0))
                                .top(px(2.0))
                                .whitespace_nowrap()
                                .font_family(DISPLAY_FONT)
                                .text_size(px(38.0))
                                .line_height(px(38.0))
                                .text_color(rgb(COAL))
                                .child(d.clone()),
                        )
                        .child(
                            div()
                                .relative()
                                .whitespace_nowrap()
                                .font_family(DISPLAY_FONT)
                                .text_size(px(38.0))
                                .line_height(px(38.0))
                                .text_color(rgb(CORAL))
                                .child(d),
                        )
                })),
        )
        // Right framed top artist/song cover photo.
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(art_box))
                        .border(px(2.0))
                        .border_color(rgb(COAL))
                        .shadow_xl()
                        .overflow_hidden()
                        .child(cover(top_art, px(art_box - 4.0))),
                ),
        );

    // Two-column Top Artists | Top Songs list matching Figma Top Artists + Songs.
    let mut left_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0x1E1E1E99))
                .child(text("common-replay-top-artists")),
        );
    for (i, a) in summary.top_artists.iter().take(5).enumerate() {
        left_col = left_col.child(
            div()
                .flex()
                .items_baseline()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(COAL))
                        .child(format!("{}", i + 1)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COAL))
                        .truncate()
                        .child(a.track.artist.clone()),
                ),
        );
    }

    let mut right_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0x1E1E1E99))
                .child(text("common-replay-top-songs")),
        );
    for (i, s) in summary.top_songs.iter().take(5).enumerate() {
        right_col = right_col.child(
            div()
                .flex()
                .items_baseline()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(COAL))
                        .child(format!("{}", i + 1)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COAL))
                        .truncate()
                        .child(s.track.title.clone()),
                ),
        );
    }

    // Bottom two-column bold stat callouts (`Minutes Listened` | `Plays`).
    let stat_block = |label: String, value: String| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0x1E1E1E99))
                    .truncate()
                    .child(label),
            )
            .child(
                div()
                    .font_family(DISPLAY_FONT)
                    .text_size(px(24.0))
                    .line_height(px(28.0))
                    .text_color(rgb(COAL))
                    .truncate()
                    .child(value),
            )
    };

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(hero)
        .child(
            div()
                .relative()
                .top(px(14.0 * (1.0 - p_lists)))
                .opacity(p_lists)
                .w_full()
                .flex()
                .gap_4()
                .child(left_col)
                .child(right_col),
        )
        .child(
            div()
                .relative()
                .top(px(14.0 * (1.0 - p_stats)))
                .opacity(p_stats)
                .w_full()
                .pt_2()
                .border_t_1()
                .border_color(rgba(0x1E1E1E22))
                .flex()
                .gap_4()
                .child(stat_block(
                    text("common-replay-minutes-title").to_owned(),
                    grouped(mins_shown),
                ))
                .child(stat_block(
                    localized!("common-replay-plays", count = summary.plays),
                    grouped(plays_shown),
                )),
        );

    (bg, body)
}

// ============================================================================
// GPU-Painted Wrapped 2025 Op-Art Patterns & Continuous Scribble Lines
// ============================================================================

/// Warped op-art checkerboard pattern (Figma Pattern #4 & #5).
fn paint_warped_checker(
    bounds: Bounds<Pixels>,
    dark: u32,
    _light: u32,
    progress: f32,
    phase: f32,
    window: &mut Window,
) {
    if progress <= 0.01 {
        return;
    }
    let cols = 7usize;
    let rows = 6usize;
    let bx = f32::from(bounds.origin.x);
    let by = f32::from(bounds.origin.y);
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);

    let warp = |u: f32, v: f32| -> Point<Pixels> {
        let wave_x = (v * PI * 1.6 + phase).sin() * 0.075 * progress;
        let wave_y = (u * PI * 1.4 - phase * 0.7).sin() * 0.095 * progress;
        let sx = (u + wave_x) * bw;
        let sy = (v + wave_y) * bh;
        point(px(bx + sx), px(by + sy))
    };

    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 != 0 {
                continue;
            }
            let u0 = c as f32 / cols as f32;
            let u1 = (c + 1) as f32 / cols as f32;
            let v0 = r as f32 / rows as f32;
            let v1 = (r + 1) as f32 / rows as f32;
            let cell_p = ((progress * 1.4) - ((r + c) as f32 * 0.035)).clamp(0.0, 1.0);
            if cell_p <= 0.01 {
                continue;
            }
            let cu = (u0 + u1) * 0.5;
            let cv = (v0 + v1) * 0.5;
            let lerp = |a: f32, b: f32| a + (b - a) * cell_p;
            let mut path = PathBuilder::fill();
            path.move_to(warp(lerp(cu, u0), lerp(cv, v0)));
            path.line_to(warp(lerp(cu, u1), lerp(cv, v0)));
            path.line_to(warp(lerp(cu, u1), lerp(cv, v1)));
            path.line_to(warp(lerp(cu, u0), lerp(cv, v1)));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(dark));
            }
        }
    }
}

/// Staggered diagonal polka-dot halftone grid (Figma Pattern #2).
fn paint_polka_dots(
    bounds: Bounds<Pixels>,
    dot_color: u32,
    accent: Option<u32>,
    progress: f32,
    phase: f32,
    window: &mut Window,
) {
    if progress <= 0.01 {
        return;
    }
    let cols = 5usize;
    let rows = 5usize;
    let bx = f32::from(bounds.origin.x);
    let by = f32::from(bounds.origin.y);
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);
    let cell = (bw / cols as f32).min(bh / rows as f32);
    let base_r = cell * 0.34;

    for r in 0..rows {
        for c in 0..cols {
            let delay = (r + c) as f32 * 0.04;
            let p = ((progress - delay) / 0.55).clamp(0.0, 1.0);
            if p <= 0.01 {
                continue;
            }
            let offset_x = if r % 2 == 1 { cell * 0.5 } else { 0.0 };
            let cx = bx + c as f32 * cell + offset_x + cell * 0.4;
            let cy = by + r as f32 * cell + cell * 0.4;
            let pulse = 1.0 + 0.05 * (phase * 1.4 + (r + c) as f32 * 0.6).sin();
            let rad = base_r * ease_out_back(p).clamp(0.0, 1.15) * pulse;
            let is_accent = accent.is_some() && ((r >= 3 && c <= 2) || (r == 2 && c == 1));
            let color = if is_accent {
                accent.unwrap_or(dot_color)
            } else {
                dot_color
            };
            paint_circle_fill(point(px(cx), px(cy)), rad, rgb(color).into(), window);
        }
    }
}

/// Bold concentric op-art arcs radiating from the right edge (Figma Pattern #1 & My Top Artists).
fn paint_concentric_arcs(
    bounds: Bounds<Pixels>,
    ring_color: u32,
    accent_color: u32,
    progress: f32,
    phase: f32,
    window: &mut Window,
) {
    if progress <= 0.01 {
        return;
    }
    let cx = f32::from(bounds.origin.x + bounds.size.width) + 12.0;
    let cy = f32::from(bounds.origin.y + bounds.size.height * 0.52);
    let max_r = f32::from(bounds.size.width).max(f32::from(bounds.size.height)) * 0.92;
    let count = 6usize;
    let step = max_r / count as f32;
    let stroke_w = (step * 0.44).clamp(6.0, 14.0);

    for i in 0..count {
        let p = ((progress - i as f32 * 0.05) / 0.65).clamp(0.0, 1.0);
        if p <= 0.01 {
            continue;
        }
        let r = step * (i as f32 + 0.85) + (phase + i as f32 * 0.5).sin() * 2.0;
        let color = if i == 2 { accent_color } else { ring_color };
        let start_a = PI * 0.55;
        let end_a = start_a + PI * 0.90 * ease_out_cubic(p);
        paint_arc_stroke(
            point(px(cx), px(cy)),
            r,
            start_a,
            end_a,
            stroke_w,
            rgb(color).into(),
            window,
        );
    }
}

/// Angled stripe band at top-left (Figma My Top Artists top-left accent).
fn paint_angled_stripes(
    bounds: Bounds<Pixels>,
    stripe_color: u32,
    accent_color: u32,
    progress: f32,
    window: &mut Window,
) {
    if progress <= 0.01 {
        return;
    }
    let bx = f32::from(bounds.origin.x);
    let by = f32::from(bounds.origin.y);
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height) * ease_out_cubic(progress);
    let count = 5usize;
    let spacing = bw / count as f32;
    let width = spacing * 0.46;

    for i in 0..count {
        let x0 = bx + i as f32 * spacing - 10.0;
        let skew = bh * 0.48;
        let mut path = PathBuilder::fill();
        path.move_to(point(px(x0), px(by - 8.0)));
        path.line_to(point(px(x0 + width), px(by - 8.0)));
        path.line_to(point(px(x0 + width + skew), px(by + bh)));
        path.line_to(point(px(x0 + skew), px(by + bh)));
        path.close();
        let color = if i == 1 { accent_color } else { stripe_color };
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(color));
        }
    }
}

/// Phase-shifted vertical stripe tiers (Figma Pattern #3).
fn paint_shifted_stripes(
    bounds: Bounds<Pixels>,
    stripe_color: u32,
    accent: Option<u32>,
    progress: f32,
    window: &mut Window,
) {
    if progress <= 0.01 {
        return;
    }
    let bx = f32::from(bounds.origin.x);
    let by = f32::from(bounds.origin.y);
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);
    let tiers = 3usize;
    let cols = 7usize;
    let tier_h = bh / tiers as f32;
    let col_w = bw / cols as f32;

    for tier in 0..tiers {
        let shift = if tier % 2 == 1 { col_w * 0.45 } else { 0.0 };
        let tier_p = ((progress - tier as f32 * 0.1) / 0.65).clamp(0.0, 1.0);
        if tier_p <= 0.01 {
            continue;
        }
        for c in 0..cols {
            let x = bx + c as f32 * col_w + shift;
            let y = by + tier as f32 * tier_h;
            let bar_w = col_w * 0.50;
            let bar_h = tier_h * ease_out_cubic(tier_p);
            let color = if tier == 1 && c == 2 {
                accent.unwrap_or(stripe_color)
            } else {
                stripe_color
            };
            let rect = Bounds {
                origin: point(px(x), px(y)),
                size: size(px(bar_w), px(bar_h)),
            };
            window.paint_quad(fill(rect, rgb(color)));
        }
    }
}

/// Upward trail of concentric outline echo rings behind Top Artist portrait (Figma My Top Artist).
fn paint_echo_rings(
    bounds: Bounds<Pixels>,
    center_y_frac: f32,
    radius: f32,
    color: Hsla,
    progress: f32,
    ambient: f32,
    window: &mut Window,
) {
    if progress <= 0.01 {
        return;
    }
    let cx = f32::from(bounds.origin.x + bounds.size.width * 0.5);
    let base_cy = f32::from(bounds.origin.y + bounds.size.height * center_y_frac);
    let rings = 5usize;
    for i in 1..=rings {
        let p = ((progress - i as f32 * 0.06) / 0.55).clamp(0.0, 1.0);
        if p <= 0.01 {
            continue;
        }
        let breathe = (ambient * 1.5 - i as f32 * 0.45).sin() * 2.5;
        let offset_y = -(i as f32) * 24.0 * ease_out_cubic(p) + breathe;
        let alpha_scale = 1.0 - (i as f32 * 0.11);
        let mut ring_color = color;
        ring_color.a *= alpha_scale;
        paint_circle_stroke(
            point(px(cx), px(base_cy + offset_y)),
            radius,
            1.35,
            ring_color,
            window,
        );
    }
}

/// Fine organic sweeping scribble/ribbon line drawn progressively along its curve (Figma signature motif).
fn paint_scribble(
    bounds: Bounds<Pixels>,
    color: Rgba,
    progress: f32,
    variant: usize,
    window: &mut Window,
) {
    if progress <= 0.01 {
        return;
    }
    let bx = f32::from(bounds.origin.x);
    let by = f32::from(bounds.origin.y);
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);
    let pt = |u: f32, v: f32| point(px(bx + u * bw), px(by + v * bh));

    // Control polylines for organic hand-drawn Wrapped 2025 ribbon sweeps.
    let anchors: &[(f32, f32)] = match variant {
        0 => &[
            (-0.05, 0.08),
            (0.28, 0.05),
            (0.62, 0.16),
            (0.45, 0.24),
            (0.18, 0.12),
            (0.55, 0.06),
            (1.06, 0.19),
        ],
        1 => &[
            (-0.04, 0.84),
            (0.24, 0.78),
            (0.56, 0.89),
            (0.42, 0.94),
            (0.74, 0.80),
            (1.05, 0.88),
        ],
        2 => &[
            (-0.05, 0.88),
            (0.46, 0.79),
            (0.26, 0.86),
            (0.88, 0.77),
            (0.52, 0.90),
            (1.05, 0.83),
        ],
        3 => &[
            (-0.05, 0.56),
            (0.35, 0.50),
            (0.75, 0.45),
            (1.06, 0.42),
            (0.82, 0.54),
            (-0.04, 0.62),
        ],
        _ => &[
            (-0.05, 0.46),
            (0.42, 0.28),
            (1.05, 0.12),
            (0.68, 0.58),
            (-0.05, 0.92),
        ],
    };

    // Sample smooth Catmull-Rom–like polyline so `progress` reveals the stroke smoothly!
    let mut pts = Vec::with_capacity(64);
    let segs = anchors.len() - 1;
    let sub = 12usize;
    for s in 0..segs {
        let p0 = anchors[s.saturating_sub(1)];
        let p1 = anchors[s];
        let p2 = anchors[s + 1];
        let p3 = anchors[(s + 2).min(anchors.len() - 1)];
        for k in 0..sub {
            let u = k as f32 / sub as f32;
            let u2 = u * u;
            let u3 = u2 * u;
            let catmull = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * ((2.0 * b)
                    + (-a + c) * u
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * u2
                    + (-a + 3.0 * b - 3.0 * c + d) * u3)
            };
            pts.push(pt(
                catmull(p0.0, p1.0, p2.0, p3.0),
                catmull(p0.1, p1.1, p2.1, p3.1),
            ));
        }
    }
    if let Some(&(u, v)) = anchors.last() {
        pts.push(pt(u, v));
    }

    let draw_count = ((pts.len() as f32) * ease_out_cubic(progress)).round() as usize;
    if draw_count < 2 {
        return;
    }

    let mut path = PathBuilder::stroke(px(1.25));
    path.move_to(pts[0]);
    for &p in &pts[1..draw_count.min(pts.len())] {
        path.line_to(p);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn paint_circle_fill(center: Point<Pixels>, radius: f32, color: Hsla, window: &mut Window) {
    if radius <= 0.5 {
        return;
    }
    let segs = 28usize;
    let mut path = PathBuilder::fill();
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * TAU;
        let p = point(
            center.x + px(a.cos() * radius),
            center.y + px(a.sin() * radius),
        );
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn paint_circle_stroke(
    center: Point<Pixels>,
    radius: f32,
    width: f32,
    color: Hsla,
    window: &mut Window,
) {
    if radius <= 0.5 {
        return;
    }
    let segs = 48usize;
    let mut path = PathBuilder::stroke(px(width));
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * TAU;
        let p = point(
            center.x + px(a.cos() * radius),
            center.y + px(a.sin() * radius),
        );
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn paint_arc_stroke(
    center: Point<Pixels>,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    width: f32,
    color: Hsla,
    window: &mut Window,
) {
    if radius <= 0.5 || (end_angle - start_angle).abs() < 0.01 {
        return;
    }
    let segs = 32usize;
    let mut path = PathBuilder::stroke(px(width));
    for i in 0..=segs {
        let a = start_angle + (end_angle - start_angle) * (i as f32 / segs as f32);
        let p = point(
            center.x + px(a.cos() * radius),
            center.y + px(a.sin() * radius),
        );
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}
