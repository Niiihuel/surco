//! The shared lyric timeline, with separate mobile and desktop presentation.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        Placement,
    },
    prelude::*,
    *,
};
use surco_core::{
    lyrics::{active as active_at, revealed, Line},
    Track,
};
use surco_engine::UiAction;
use surco_engine::{
    i18n,
    state::{large_cover, Lyrics},
};

use crate::{
    host::SurcoApp,
    icons::{bundled_glyph, glyph, tip_at},
    theme::{ACCENT, BG_SURFACE, PANEL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY, UI_FONT},
};

use super::{button, text};

const GLIDE: Duration = Duration::from_millis(500);
const COLOR_FADE: Duration = Duration::from_millis(250);
const LINE_FADE: Duration = Duration::from_millis(100);
const SCROLL_FADE: Duration = Duration::from_millis(800);
const FILL_FEATHER: f32 = 30.0;
const RESUME_AFTER: Duration = Duration::from_secs(5);
const HEADER_HEIGHT: f32 = 64.0;
const CONTROL_ACCENT: u32 = 0xF4CA95;
const FALLBACK: u32 = 0x292B39;
const LINE_HEIGHT: f32 = 1.24;

struct View {
    scroll: ScrollHandle,
    track: String,
    // Skip the old rows when a new track or layout is about to be painted.
    needs_layout: bool,
    last_scroll: Option<Instant>,
    resume_armed: bool,
    applied_y: f32,
    // From, destination and start time of the current glide.
    glide: Option<(f32, f32, Instant)>,
    destination: Option<f32>,
    active: Option<usize>,
    hovered: Option<(usize, Instant)>,
    leaving: Option<(usize, Instant, f32)>,
    former_tones: Vec<f32>,
    line_change: Option<Instant>,
    // Target, starting color and start time of the artwork wash.
    wash: (u32, Rgba, Instant),
    // Whether the scrim is shown, its opacity when that last changed, and when it changed.
    scrolled: (bool, f32, Instant),
}

impl View {
    fn new(now: Instant) -> Self {
        Self {
            scroll: ScrollHandle::new(),
            track: String::new(),
            needs_layout: true,
            last_scroll: None,
            resume_armed: false,
            applied_y: 0.0,
            glide: None,
            destination: None,
            active: None,
            hovered: None,
            leaving: None,
            former_tones: Vec::new(),
            line_change: None,
            wash: (FALLBACK, rgb(FALLBACK), now),
            scrolled: (false, 0.0, now),
        }
    }

    fn wash(&mut self, target: u32, now: Instant, reduce: bool, window: &mut Window) -> Rgba {
        let (to, from, started) = self.wash;
        if reduce {
            self.wash = (target, rgb(target), now);
            return rgb(target);
        }
        let current = mix(from, rgb(to), ease(progress(started, now, COLOR_FADE)));
        if target != to {
            self.wash = (target, current, now);
        }
        if target != to || (from != rgb(to) && progress(started, now, COLOR_FADE) < 1.0) {
            window.request_animation_frame();
        }
        current
    }

    fn line_tone(&self, index: usize, now: Instant) -> f32 {
        let to = tone(index, self.active);
        self.line_change
            .zip(self.former_tones.get(index))
            .map_or(to, |(at, from)| {
                lerp(*from, to, ease(progress(at, now, LINE_FADE)))
            })
    }

    fn update_active(&mut self, active: Option<usize>, count: usize, now: Instant, reduce: bool) {
        if reduce {
            self.line_change = None;
        } else if self.active != active {
            self.former_tones = (0..count).map(|index| self.line_tone(index, now)).collect();
            self.line_change = Some(now);
        }
        self.active = active;
    }

    fn hover_tone(&self, index: usize, now: Instant, reduce: bool) -> f32 {
        if let Some((_, at)) = self.hovered.filter(|(row, _)| *row == index) {
            return if reduce {
                1.0
            } else {
                ease(progress(at, now, LINE_FADE))
            };
        }
        self.leaving
            .filter(|(row, _, _)| *row == index && !reduce)
            .map_or(0.0, |(_, at, from)| {
                from * (1.0 - ease(progress(at, now, LINE_FADE)))
            })
    }

    fn set_hover(&mut self, index: usize, over: bool, now: Instant) {
        if self.hovered.is_some_and(|(row, _)| row == index) == over {
            return;
        }
        if let Some((row, _)) = self.hovered {
            self.leaving = Some((row, now, self.hover_tone(row, now, false)));
        }
        self.hovered = over.then_some((index, now));
    }

    fn resume(&mut self) {
        self.last_scroll = None;
        self.destination = None;
    }

    fn place(&mut self, y: f32) {
        let mut offset = self.scroll.offset();
        offset.y = px(y);
        self.scroll.set_offset(offset);
        self.applied_y = y;
    }
}

pub(crate) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let Some(track) = app.bridge.state.current().cloned() else {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(TEXT_SECONDARY))
            .child(text("desktop-lyrics-nothing-detail"));
    };

    let now = Instant::now();
    let target = lyrics_background(
        track
            .artwork_url
            .as_ref()
            .and_then(|url| app.bridge.state.tints.get(url))
            .map(|color| (color.r, color.g, color.b)),
    );
    let reduce = app.bridge.state.settings.reduce_motion;
    let view = window
        .use_keyed_state("lyrics-view", cx, |_, _| {
            Rc::new(RefCell::new(View::new(now)))
        })
        .read(cx)
        .clone();
    let wash = {
        let mut state = view.borrow_mut();
        if state.track != track.id {
            state.track.clone_from(&track.id);
            state.needs_layout = true;
            state.glide = None;
            state.active = None;
            state.hovered = None;
            state.leaving = None;
            state.line_change = None;
            state.resume();
            state.place(0.0);
            state.scrolled = (false, 0.0, now);
        }
        state.wash(target, now, reduce, window)
    };

    let phone = super::mobile_layout();
    let showing_cover = !phone && app.lyrics_cover;
    let body = if showing_cover {
        // The lyric list may reflow while the cover is open.
        let mut state = view.borrow_mut();
        state.needs_layout = true;
        state.destination = None;
        state.glide = None;
        state.hovered = None;
        state.leaving = None;
        artwork_stage(app, &track, window).into_any_element()
    } else {
        lyrics_stage(app, &track, &view, wash, now, reduce, window, cx)
    };

    if phone {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(UI_FONT)
            .bg(linear_gradient(
                180.,
                linear_color_stop(wash, 0.),
                linear_color_stop(rgb(BG_SURFACE), 1.),
            ))
            .child(mobile_header(app, &track, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body),
            )
            .child(super::mobile::lyrics_transport(app, window, cx));
    }

    let fade = {
        let mut state = view.borrow_mut();
        let on = !showing_cover && f32::from(state.scroll.offset().y) < -0.5;
        scroll_fade(&mut state, on, reduce, now, window)
    };
    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .rounded(px(PANEL_RADIUS))
        .font_family(UI_FONT)
        .bg(wash)
        .child(body)
        .child(scroll_shade(fade))
        .child(header(app, window, cx))
}

fn mobile_header(app: &mut SurcoApp, track: &Track, cx: &mut Context<SurcoApp>) -> Div {
    let target = px(super::mobile::TOUCH_TARGET);
    let action = |id: &'static str, icon, label, color, cx: &Context<SurcoApp>| {
        Button::new(id)
            .text()
            .size(target)
            .p_0()
            .flex_shrink_0()
            .accessibility_label(label)
            .child(glyph(icon, 20., color))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: id.into() }, cx);
            }))
    };
    let top = crate::safe_area().0;
    let art = app.cover(track.artwork_url.as_deref());
    let state = &app.bridge.state;
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .pt(px(top))
        .px_4()
        .pb_3()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0x00000050), 0.),
            linear_color_stop(rgba(0x00000000), 1.),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .h(px(56.))
                .gap_2()
                .child(
                    action(
                        "back",
                        "chevron-left",
                        text("common-back"),
                        TEXT_PRIMARY,
                        cx,
                    )
                    .ml(px(-8.)),
                )
                .child(super::cover(art, px(36.)).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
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
                .when(state.translatable(), |d| {
                    d.child(action(
                        "lyrics-translate",
                        "languages",
                        text("common-translate-lyrics"),
                        if state.settings.translate_lyrics {
                            ACCENT
                        } else {
                            TEXT_PRIMARY
                        },
                        cx,
                    ))
                })
                .child(
                    action(
                        "more:current",
                        "more",
                        text("common-song-options"),
                        TEXT_PRIMARY,
                        cx,
                    )
                    .mr(px(-8.)),
                ),
        )
        .child(
            div()
                .pl_2()
                .pt_3()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-lyrics")),
        )
}

// Eases the scrim toward its target, restarting from the current opacity on a reversal.
fn scroll_fade(state: &mut View, on: bool, reduce: bool, now: Instant, window: &mut Window) -> f32 {
    let goal = if on { 1.0 } else { 0.0 };
    if reduce {
        state.scrolled = (on, goal, now);
        return goal;
    }
    let (was_on, from, at) = state.scrolled;
    let current = lerp(
        from,
        if was_on { 1.0 } else { 0.0 },
        ease(progress(at, now, SCROLL_FADE)),
    );
    if on != was_on {
        state.scrolled = (on, current, now);
    }
    if progress(state.scrolled.2, now, SCROLL_FADE) < 1.0 {
        window.request_animation_frame();
    }
    current
}

fn lyrics_stage(
    app: &SurcoApp,
    track: &Track,
    view: &Rc<RefCell<View>>,
    wash: Rgba,
    now: Instant,
    reduce: bool,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> AnyElement {
    let lyrics = app
        .bridge
        .state
        .lyrics
        .as_ref()
        .filter(|(id, _)| *id == track.id)
        .map(|(_, lyrics)| lyrics);
    let playhead = app.bridge.state.playhead_ms(now);
    let active = active_at(app.bridge.state.lines(), playhead);
    let animating = !reduce && app.bridge.state.player.playing;
    let synced = matches!(lyrics, Some(Lyrics::Lines(_)));
    let (handle, paused) = {
        let mut state = view.borrow_mut();
        follow(&mut state, view, synced, active, now, reduce, window, cx);
        (
            state.scroll.clone(),
            state.last_scroll.is_some() && active.is_some(),
        )
    };
    let viewport = handle.bounds().size;
    let height = f32::from(viewport.height);
    let width = f32::from(viewport.width);
    // Spotify steps the lyric size at container widths of 800px and 1600px; zero falls back to 32.
    let phone = super::mobile_layout();
    let size = if phone {
        if width > 0. && width < 365. {
            26.
        } else {
            30.
        }
    } else if width > 1600.0 {
        64.0
    } else if width > 800.0 {
        48.0
    } else {
        32.0
    };
    let inset = if phone { 24. } else { 64. };
    let focus = focus_y(height);
    let scroll_top = if phone {
        16.
    } else if synced {
        focus - size * LINE_HEIGHT / 2.0
    } else {
        HEADER_HEIGHT + 24.0
    };

    let mut rows: Vec<AnyElement> = Vec::new();
    match lyrics {
        None | Some(Lyrics::Loading) => {
            rows.push(column(inset, super::skeleton::lyrics_skeleton(!reduce)).into_any_element());
        }
        Some(Lyrics::Missing) => {
            rows.push(
                column(
                    inset,
                    message(
                        text("desktop-lyrics-missing"),
                        text("desktop-lyrics-missing-detail"),
                    )
                    .child(button("retry-lyrics", text("common-retry"), cx)),
                )
                .into_any_element(),
            );
        }
        Some(Lyrics::Failed {
            message: error,
            retry_at,
        }) => {
            rows.push(
                column(
                    inset,
                    message(text("desktop-lyrics-failed"), error.clone())
                        .when(now >= *retry_at, |d| {
                            d.child(button("retry-lyrics", text("common-retry"), cx))
                        }),
                )
                .into_any_element(),
            );
        }
        Some(Lyrics::Plain { lines, source }) => {
            use super::modals::{localization_args, localized};
            rows.push(
                column(
                    inset,
                    div()
                        .pb_4()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(localized!(
                            "desktop-lyrics-unsynced",
                            source = source.as_str()
                        )),
                )
                .into_any_element(),
            );
            for (index, line) in lines.iter().enumerate() {
                let translation = app.bridge.state.translated(index, line).map(str::to_owned);
                rows.push(
                    column(
                        inset,
                        lyric_text(line.clone(), translation, size)
                            .pb(px(size * 0.6))
                            .text_color(rgb(TEXT_PRIMARY).alpha(0.85)),
                    )
                    .into_any_element(),
                );
            }
        }
        Some(Lyrics::Lines(lines)) => {
            let mut state = view.borrow_mut();
            state.update_active(active, lines.len(), now, reduce);
            if !reduce
                && [
                    state.line_change,
                    state.hovered.map(|(_, at)| at),
                    state.leaving.map(|(_, at, _)| at),
                ]
                .into_iter()
                .flatten()
                .any(|at| progress(at, now, LINE_FADE) < 1.0)
            {
                window.request_animation_frame();
            }
            for (index, line) in lines.iter().enumerate() {
                // A touch screen has no hover: the pointer stays where the last tap was, and the
                // line scrolling under it would light up as if it were sung.
                let hover = if phone {
                    0.0
                } else {
                    state.hover_tone(index, now, reduce)
                };
                let opacity = lerp(state.line_tone(index, now), 1.0, hover);
                let translated = app
                    .bridge
                    .state
                    .translated(index, &line.text)
                    .map(str::to_owned);
                let display = line_content(
                    line,
                    playhead,
                    size,
                    active == Some(index),
                    animating,
                    hover,
                    opacity,
                    window,
                );
                let hover_view = view.clone();
                let seek_view = view.clone();
                let track_id = track.id.clone();
                let action = format!("lyric:{index}");
                // A line followed by an instrumental gap gets the larger margin.
                let margin = if lines.get(index + 1).is_some_and(|next| next.is_gap()) {
                    1.4
                } else {
                    0.6
                };
                rows.push(
                    column(
                        inset,
                        div()
                            .id(SharedString::from(action.clone()))
                            .w_full()
                            .pb(px(size * margin))
                            .cursor_pointer()
                            .text_color(rgb(TEXT_PRIMARY).alpha(opacity))
                            .when(!phone, |line| line.hover(|s| s.underline()))
                            .on_hover(cx.listener(move |_, over: &bool, _, cx| {
                                hover_view
                                    .borrow_mut()
                                    .set_hover(index, *over, Instant::now());
                                cx.notify();
                            }))
                            .child(lyric_text(display, translated, size))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if app
                                    .bridge
                                    .state
                                    .current()
                                    .is_some_and(|track| track.id == track_id)
                                {
                                    seek_view.borrow_mut().resume();
                                    app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                                }
                            })),
                    )
                    .into_any_element(),
                );
            }
        }
    }

    let after_layout = {
        let handle = handle.clone();
        let entity = cx.entity().downgrade();
        let initial_target = active.and_then(|line| target_y(&handle, line));
        canvas(
            move |_, window, _| {
                let same_size = viewport == handle.bounds().size;
                let same_target = initial_target == active.and_then(|line| target_y(&handle, line));
                if !same_size || !same_target {
                    window.on_next_frame(move |_, cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_0()
    };
    let scroll = div()
        .id("lyrics-scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&handle)
        .flex()
        .flex_col()
        .child(div().flex_shrink_0().h(px(scroll_top)))
        .children(rows)
        .when(synced, |d| {
            d.child(div().flex_shrink_0().h(px((height - focus).max(0.0))))
        });

    let resume = paused.then(|| {
        let view = view.clone();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(16.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("lyrics-resume")
                    .h(px(36.0))
                    .px(px(12.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .bg(rgb(CONTROL_ACCENT))
                    .hover(|s| s.bg(rgb(0xFFE2B6)))
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0x24170F))
                    .child(text("desktop-lyrics-resume"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        view.borrow_mut().resume();
                        cx.notify();
                    })),
            )
    });

    div()
        .relative()
        .size_full()
        .child(scroll)
        .when(!phone, |d| {
            d.child(super::page_scrollbar("lyrics-scroll-bar", &handle))
        })
        .child(after_layout)
        .when(synced && !phone, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px((height * 0.15).clamp(32.0, 92.0)))
                    .rounded_b(px(PANEL_RADIUS))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(wash.alpha(0.0), 0.0),
                        linear_color_stop(wash.alpha(0.91), 1.0),
                    )),
            )
        })
        .children(resume)
        .into_any_element()
}

fn header(app: &SurcoApp, window: &Window, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    let expanded = app.lyrics_expanded;
    let fullscreen = window.is_fullscreen();
    let cover_on = app.lyrics_cover;
    let can_show_video = app.bridge.state.can_switch_to_video();
    let expand = if expanded {
        ("minimize", "desktop-lyrics-restore")
    } else {
        ("library-expand", "desktop-lyrics-expand")
    };
    let fullscreen_tip = if fullscreen {
        "desktop-exit-fullscreen"
    } else {
        "desktop-fullscreen"
    };
    let menu = chrome_button("lyrics-options", "more", false, false).on_mouse_down(
        MouseButton::Left,
        cx.listener(|app, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            app.open_menu_at("more:current".into(), event.position, cx);
        }),
    );
    let full = chrome_button(
        "lyrics-fullscreen",
        if fullscreen { "minimize" } else { "fullscreen" },
        fullscreen,
        false,
    )
    .on_click(|_, window, _| window.toggle_fullscreen());
    let close = chrome_button("lyrics-close", "close", false, false).on_click(cx.listener(
        |app, _, _, cx| {
            app.lyrics_cover = false;
            app.dispatch(
                UiAction::Clicked {
                    id: "lyrics".into(),
                },
                cx,
            );
        },
    ));

    div()
        .id("lyrics-header")
        .block_mouse_except_scroll()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(HEADER_HEIGHT))
        .py(px(16.0))
        .pr(px(16.0))
        .pl(px(24.0))
        .flex()
        .items_center()
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(8.0))
                .child(mode(
                    "lyrics-mode",
                    ("microphone", "desktop-lyrics"),
                    !cover_on,
                    false,
                    cx,
                ))
                .child(mode(
                    "lyrics-cover",
                    ("disc", "desktop-show-cover"),
                    cover_on,
                    false,
                    cx,
                ))
                .when(app.bridge.state.translatable(), |d| {
                    d.child(mode(
                        "lyrics-translate",
                        ("languages", "common-translate-lyrics"),
                        app.bridge.state.settings.translate_lyrics,
                        cover_on,
                        cx,
                    ))
                })
                .when(can_show_video, |d| d.child(video_pill(cx)))
                .child(tip_at(
                    menu,
                    "lyrics-options-tip",
                    text("common-song-options"),
                    Placement::Bottom,
                ))
                .child(mode("lyrics-expand", expand, expanded, false, cx))
                .child(tip_at(
                    full,
                    "lyrics-fullscreen-tip",
                    text(fullscreen_tip),
                    Placement::Bottom,
                ))
                .child(tip_at(
                    close,
                    "lyrics-close-tip",
                    text("common-close"),
                    Placement::Bottom,
                )),
        )
}

fn mode(
    id: &'static str,
    (icon, label): (&'static str, &str),
    selected: bool,
    disabled: bool,
    cx: &mut Context<SurcoApp>,
) -> AnyElement {
    tip_at(
        chrome_button(id, icon, selected, disabled).when(!disabled, |d| {
            d.on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: id.into() }, cx);
            }))
        }),
        format!("{id}-tip"),
        text(label),
        Placement::Bottom,
    )
}

fn chrome_button(
    id: &'static str,
    icon: &'static str,
    selected: bool,
    disabled: bool,
) -> Stateful<Div> {
    let active = selected && !disabled;
    let color = if active { TEXT_PRIMARY } else { TEXT_SECONDARY };
    let group: SharedString = format!("{id}-icon").into();
    div()
        .id(id)
        .group(group.clone())
        .relative()
        .size(px(32.0))
        .rounded_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .when(disabled, |d| d.opacity(0.35))
        .when(!disabled, |d| {
            d.cursor_pointer().hover(|s| s.bg(rgba(0xFFFFFF1A)))
        })
        .child(
            bundled_glyph(icon, 17.0, color).when(!disabled && !selected, |g| {
                g.group_hover(group, |s| s.text_color(rgb(TEXT_PRIMARY)))
            }),
        )
        .when(active, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom(px(2.0))
                    .left(px(14.0))
                    .size(px(4.0))
                    .rounded_full()
                    .bg(rgb(TEXT_PRIMARY)),
            )
        })
}

fn video_pill(cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    div()
        .id("song-video")
        .h(px(32.0))
        .px(px(12.0))
        .gap(px(10.0))
        .rounded(px(24.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .bg(rgba(0x0000004D))
        .hover(|s| s.bg(rgba(0x00000080)))
        .text_color(rgb(TEXT_PRIMARY))
        .child(bundled_glyph("video", 16.0, TEXT_PRIMARY))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-show-video")),
        )
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "song-video".into(),
                },
                cx,
            );
        }))
}

// GPUI gradients take two stops, so the 120px CSS scrim is four stacked bands.
fn scroll_shade(fade: f32) -> Div {
    let band = |from: f32, to: f32| {
        div().h(px(30.0)).bg(linear_gradient(
            180.0,
            linear_color_stop(rgb(0x000000).alpha(from * fade), 0.0),
            linear_color_stop(rgb(0x000000).alpha(to * fade), 1.0),
        ))
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(120.0))
        .rounded_t(px(PANEL_RADIUS))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(band(0.85, 0.64))
        .child(band(0.64, 0.32))
        .child(band(0.32, 0.09))
        .child(band(0.09, 0.0))
}

fn artwork_stage(app: &mut SurcoApp, track: &Track, window: &Window) -> Div {
    let url = track.artwork_url.as_deref();
    let art = url
        .map(large_cover)
        .and_then(|large| app.cover(Some(&large)))
        .or_else(|| app.cover(url));
    let bounds = window.viewport_size();
    let size = (f32::from(bounds.height) - HEADER_HEIGHT - 184.0)
        .min(f32::from(bounds.width) * 0.38)
        .clamp(120.0, 400.0);
    div()
        .size_full()
        .pt(px(HEADER_HEIGHT))
        .px_4()
        .flex()
        .flex_col()
        .justify_center()
        .items_center()
        .child(
            div()
                .w(px(size))
                .max_w_full()
                .aspect_ratio(1.0)
                .rounded(px(14.0))
                .overflow_hidden()
                .bg(rgba(0x00000040))
                .shadow_xl()
                .flex()
                .items_center()
                .justify_center()
                .when_some(art.clone(), |d, image| {
                    d.child(
                        img(image)
                            .size_full()
                            .rounded(px(14.0))
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .when(art.is_none(), |d| {
                    d.child(glyph("disc", 48.0, TEXT_SECONDARY))
                }),
        )
}

fn column(inset: f32, child: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .justify_center()
        .px(px(inset))
        .child(div().w_full().min_w_0().max_w(px(1024.0)).child(child))
}

fn message(title: &str, detail: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap_2()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(detail.into()),
        )
}

pub(super) fn line_content(
    line: &Line,
    playhead: u64,
    size: f32,
    active: bool,
    animating: bool,
    hover: f32,
    opacity: f32,
    window: &mut Window,
) -> AnyElement {
    if line.is_gap() {
        return div()
            .h(px(size * LINE_HEIGHT))
            .flex()
            .items_center()
            .child(bundled_glyph("music", size * 0.68, TEXT_PRIMARY).opacity(opacity))
            .into_any_element();
    }
    let mut display = StyledText::new(line.text.clone());
    if active && !line.words.is_empty() {
        let finishing = line
            .words
            .iter()
            .map(|word| word.end_ms)
            .max()
            .unwrap_or(line.at_ms);
        if animating && playhead < finishing && hover < 1.0 {
            window.request_animation_frame();
        }
        let edge = revealed(line, playhead);
        if edge < line.text.chars().count() as f32 {
            display = display.with_highlights(fill_runs(&line.text, edge, size, hover));
        }
    }
    display.into_any_element()
}

// Keep the wrapped and shaped line intact with a feathered edge measured in characters.
fn fill_runs(
    text: &str,
    edge: f32,
    size: f32,
    hover: f32,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut runs = Vec::new();
    let feather = (FILL_FEATHER / (size * 0.55)).max(1.0);
    for (index, (byte, ch)) in text.char_indices().enumerate() {
        let sung = ((edge - index as f32) / feather).clamp(0.0, 1.0);
        if sung < 1.0 {
            let end = if sung == 0.0 {
                text.len()
            } else {
                byte + ch.len_utf8()
            };
            runs.push((
                byte..end,
                HighlightStyle {
                    fade_out: Some((1.0 - sung) * (1.0 - hover) * 0.55),
                    ..Default::default()
                },
            ));
            if sung == 0.0 {
                break;
            }
        }
    }
    runs
}

fn lyric_text(line: impl IntoElement, translated: Option<String>, size: f32) -> Div {
    div()
        .min_w_0()
        .text_size(px(size))
        .line_height(px(size * LINE_HEIGHT))
        .font_weight(FontWeight::BOLD)
        .child(line)
        .children(translated.map(|translation| {
            div()
                .mt_1()
                .text_size(px(size * 0.57))
                .line_height(px(size * 0.76))
                .font_weight(FontWeight::MEDIUM)
                .opacity(0.8)
                .child(translation)
        }))
}

fn follow(
    state: &mut View,
    view: &Rc<RefCell<View>>,
    synced: bool,
    active: Option<usize>,
    now: Instant,
    reduce: bool,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    if std::mem::take(&mut state.needs_layout) {
        window.request_animation_frame();
        return;
    }

    let offset = f32::from(state.scroll.offset().y);
    let min = -f32::from(state.scroll.max_offset().y).max(0.0);
    if (offset - state.applied_y.clamp(min, 0.0)).abs() > 0.5 && synced {
        state.glide = None;
        state.last_scroll = Some(now);
        if !state.resume_armed {
            state.resume_armed = true;
            arm_resume(view.clone(), RESUME_AFTER, cx);
        }
    }
    state.applied_y = offset;

    let Some(to) = active.and_then(|line| target_y(&state.scroll, line)) else {
        state.glide = None;
        state.destination = None;
        if synced && state.last_scroll.is_none() && offset != 0.0 {
            state.place(0.0);
        }
        return;
    };
    if state.last_scroll.is_some() {
        return;
    }

    if reduce || state.destination.is_none() && offset == 0.0 {
        state.glide = None;
        state.place(to);
    } else if state
        .destination
        .is_none_or(|previous| (previous - to).abs() > 0.5)
    {
        state.glide = Some((offset, to, now));
    }
    state.destination = Some(to);
    if let Some((from, to, at)) = state.glide {
        let t = progress(at, now, GLIDE);
        let s = t.cbrt();
        state.place(lerp(from, to.clamp(min, 0.0), s * s * (3.0 - 2.0 * s)));
        if t < 1.0 {
            window.request_animation_frame();
        } else {
            state.glide = None;
        }
    }
}

fn arm_resume(view: Rc<RefCell<View>>, wait: Duration, cx: &mut Context<SurcoApp>) {
    cx.spawn(async move |entity, cx| {
        cx.background_executor().timer(wait).await;
        let _ = entity.update(cx, |_, cx| {
            let mut state = view.borrow_mut();
            state.resume_armed = false;
            if let Some(at) = state.last_scroll {
                let remaining = RESUME_AFTER.saturating_sub(at.elapsed());
                if remaining.is_zero() {
                    state.resume();
                    cx.notify();
                } else {
                    state.resume_armed = true;
                    drop(state);
                    arm_resume(view.clone(), remaining, cx);
                }
            }
        });
    })
    .detach();
}

fn focus_y(height: f32) -> f32 {
    if super::mobile_layout() {
        (height * 0.24).clamp(72., 148.)
    } else {
        (height * 0.39).max(HEADER_HEIGHT + 52.0)
    }
}

fn target_y(handle: &ScrollHandle, line: usize) -> Option<f32> {
    let row = handle.bounds_for_item(line + 1)?; // The first child is the top spacer.
    let viewport = handle.bounds();
    let height = f32::from(viewport.size.height);
    let center = f32::from(row.center().y - viewport.top());
    let min = -f32::from(handle.max_offset().y).max(0.0);
    Some((focus_y(height) - center).clamp(min, 0.0))
}

fn tone(index: usize, active: Option<usize>) -> f32 {
    match active {
        Some(line) if index == line => 1.0,
        Some(line) if index < line => 0.46,
        _ => 0.70,
    }
}

fn lyrics_background(tint: Option<(u8, u8, u8)>) -> u32 {
    let Some((r, g, b)) = tint else {
        return FALLBACK;
    };
    let mut hsl = Hsla::from(rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)));
    hsl.s = hsl.s.min(0.75);
    hsl.l = 0.24;
    u32::from(Rgba::from(hsl)) >> 8
}

fn progress(at: Instant, now: Instant, duration: Duration) -> f32 {
    (now.saturating_duration_since(at).as_secs_f32() / duration.as_secs_f32()).min(1.0)
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn mix(from: Rgba, to: Rgba, t: f32) -> Rgba {
    Rgba {
        r: lerp(from.r, to.r, t),
        g: lerp(from.g, to.g, t),
        b: lerp(from.b, to.b, t),
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::{lyrics_background, View, FALLBACK, LINE_FADE};
    use gpui_kit::{rgb, Hsla};
    use std::time::Instant;

    #[test]
    fn tint_keeps_the_artwork_hue_on_a_dark_surface() {
        let tint = Hsla::from(rgb(lyrics_background(Some((0xBC, 0x68, 0x36)))));
        let artwork = Hsla::from(rgb(0xBC6836));
        assert!((tint.l - 0.24).abs() < 0.01);
        assert!((tint.h - artwork.h).abs() < 0.01);
        assert_eq!(lyrics_background(None), FALLBACK);
    }

    #[test]
    fn changing_line_mid_fade_preserves_its_current_tone() {
        let now = Instant::now();
        let mut view = View::new(now);
        view.update_active(Some(0), 3, now, false);
        let mid_fade = now + LINE_FADE / 2;
        let previous = view.line_tone(0, mid_fade);
        view.update_active(Some(2), 3, mid_fade, false);
        assert_eq!(view.line_tone(0, mid_fade), previous);
        view.update_active(Some(1), 3, mid_fade, true);
        assert_eq!(view.line_tone(0, mid_fade), 0.46);
        assert_eq!(view.line_tone(1, mid_fade), 1.0);
        assert_eq!(view.line_tone(2, mid_fade), 0.70);
    }
}
