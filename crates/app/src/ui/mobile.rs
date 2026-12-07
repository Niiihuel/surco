//! The phones' layout, after Spotify's mobile app: the page fills the screen, a mini player
//! floats over the tab bar, and the player opens over everything.

use std::{
    cell::RefCell,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::*,
    Image, ImageFormat, *,
};
use surco_engine::{
    motion::ScalarTransition,
    state::{Page, State},
    types::Color,
    UiAction,
};

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{encore, BG_SURFACE, TEXT_PRIMARY, TEXT_SECONDARY, UI_FONT};

use super::{
    center, cover, format_time, lyrics, menu, modals, pages, text, toast_banner,
    transport::spotify_slider,
};

mod player;

const GUTTER: f32 = 16.;
pub(super) const TOUCH_TARGET: f32 = 48.;
const TAB_HEIGHT: f32 = 58.;
const MINI_HEIGHT: f32 = 60.;
// The splash, held until the first screen's images are in: the Android splash's colour, its
// logo (820 of the 1152 px icon, in a 240 dp box) and their place on the screen.
const SPLASH_BACKGROUND: u32 = 0x121212;
const SPLASH_LOGO: f32 = 240. * 820. / 1152.;
const SPLASH_MIN: Duration = Duration::from_millis(700);
const SPLASH_CAP: Duration = Duration::from_secs(5);
const SPLASH_FADE: Duration = Duration::from_millis(250);
static SPLASH_IMAGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../assets/icon.png").to_vec(),
    ))
});

pub(super) fn bottom_clearance(state: &State) -> f32 {
    TAB_HEIGHT
        + crate::safe_area().1.max(8.)
        + if state.current().is_some() {
            MINI_HEIGHT
        } else {
            0.
        }
}

fn edge_to_edge_page(page: &Page) -> bool {
    matches!(
        page,
        Page::Artist(_)
            | Page::Album(_)
            | Page::Song(_)
            | Page::Mix(_)
            | Page::Liked
            | Page::Downloads
            | Page::Playlist(_)
            | Page::Loading(_)
            | Page::Lyrics
            | Page::Profile
    )
}

pub(super) fn detail_art_size(width: f32) -> f32 {
    (width * 0.55).min(240.)
}

pub(super) fn render(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let (top, bottom) = crate::safe_area();
    let query = &app.bridge.state.query;
    crate::host::sync_input(&app.search, &query.clone(), window, cx);

    let onboarding = app.bridge.state.onboarding.is_some();
    let overlay = modals::render_overlay(app, window, cx);
    let popup = overlay
        .is_none()
        .then(|| menu::render(app, window, cx))
        .flatten();
    if window.focused(cx).is_none() {
        app.root_focus.focus(window, cx);
    }
    let root = div()
        .id("surco-mobile")
        .track_focus(&app.root_focus)
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .overflow_hidden()
        .bg(rgb(BG_SURFACE))
        .text_color(rgb(TEXT_PRIMARY))
        .font_family(UI_FONT)
        // Android's Back arrives as escape. Taken, it closes what is open or steps back; left
        // alone, Android leaves the app, as it should once there is nowhere to go back to.
        .on_key_down(cx.listener(|app, event: &KeyDownEvent, window, cx| {
            let state = &app.bridge.state;
            let back = (event.keystroke.key == "escape").then(|| {
                if state.can_go_back() {
                    Some("back")
                } else if state.mobile_search {
                    Some("home")
                } else {
                    None
                }
            });
            if app.handle_key_down(&event.keystroke, window, cx) {
                cx.stop_propagation();
            } else if let Some(Some(id)) = back {
                cx.stop_propagation();
                app.dispatch(UiAction::Clicked { id: id.into() }, cx);
            }
        }));

    if onboarding {
        app.splash = None;
        return root.children(overlay);
    }

    let state = &app.bridge.state;
    let playing = state.page == Page::Playing && state.current().is_some();
    let now = Instant::now();
    let target = if playing { 1. } else { 0. };
    let presentation = window.use_keyed_state("mobile-player-presentation", cx, |_, _| {
        RefCell::new(ScalarTransition::new(target, now))
    });
    let progress = {
        let mut transition = presentation.read(cx).borrow_mut();
        if transition.target() != target || !state.motion {
            transition.retarget_with_motion(target, now, Duration::from_millis(280), !state.motion);
        }
        if transition.is_active(now) {
            window.request_animation_frame();
        }
        transition.value(now)
    };
    let mut root = root;
    if !playing {
        root = root.child(browse(app, top, bottom, window, cx));
    } else if let Some(page) = app.bridge.state.previous_page().cloned() {
        // Keep the browsing view's scroll and element state mounted under the player.
        let playing_page = std::mem::replace(&mut app.bridge.state.page, page);
        let browsing = browse(app, top, bottom, window, cx);
        app.bridge.state.page = playing_page;
        root = root.child(browsing.when(progress >= 1., |d| d.opacity(0.)));
    }
    if playing || progress > 0. {
        root = root.child(
            div()
                .absolute()
                .left_0()
                .top(px((1. - progress) * 28.))
                .size_full()
                .opacity(progress)
                .child(player::render(app, top, bottom, window, cx)),
        );
    }
    root.children(toast_banner(app, cx))
        .children(popup)
        .children(overlay)
        .children(splash(app, window))
}

/// The splash over the phone's first screen, until its images are in (or the cap passes).
fn splash(app: &mut SurcoApp, window: &mut Window) -> Option<Div> {
    // iOS already presents the matching launch storyboard.
    if cfg!(target_os = "ios") {
        return None;
    }
    let started = app.splash?;
    let now = Instant::now();
    let reduce = app.bridge.state.settings.reduce_motion;
    if app.splash_done.is_none() {
        let elapsed = now.duration_since(started);
        // The first run's welcome (or any dialog) has no covers to wait for: held for them, the
        // splash stood its whole cap and the app looked stuck.
        let ready = app.bridge.state.first_covers_in() || app.bridge.state.dialog_open();
        if (elapsed >= SPLASH_MIN && ready) || elapsed >= SPLASH_CAP {
            app.splash_done = Some(now);
        }
    }
    let opacity = match app.splash_done {
        None => 1.,
        Some(_) if reduce => 0.,
        Some(done) => 1. - now.duration_since(done).as_secs_f32() / SPLASH_FADE.as_secs_f32(),
    };
    if opacity <= 0. {
        app.splash = None;
        return None;
    }
    window.request_animation_frame();
    Some(
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(SPLASH_BACKGROUND))
            .opacity(opacity)
            .child(
                img(SPLASH_IMAGE.clone())
                    .w(px(SPLASH_LOGO))
                    .h(px(SPLASH_LOGO)),
            ),
    )
}

const PAGE_SHIFT: f32 = 48.;
const PAGE_MOTION: Duration = Duration::from_millis(260);

/// The pages the phone has shown, newest last, and when the current one came in.
#[derive(Default)]
struct PageMotion {
    history: Vec<Page>,
    /// When the page changed, and its direction: +1 pushed from the right, -1 back from the left.
    started: Option<(Instant, f32)>,
}

impl PageMotion {
    /// Follows the page on screen; returns the (offset, opacity) of the slide while it runs.
    fn step(&mut self, page: &Page, animate: bool, now: Instant) -> Option<(f32, f32)> {
        if self.history.last() != Some(page) {
            // A tab is not a place to travel to, and the first screen has nowhere to come from.
            // Coming back (to a deeper page or a tab's root) slides in from the left first.
            let root = matches!(page, Page::Search | Page::Browse | Page::Library);
            if self.history.len() >= 2 && self.history[self.history.len() - 2] == *page {
                self.history.pop();
                self.started = Some((now, -1.));
            } else if root || self.history.is_empty() {
                self.history = vec![page.clone()];
                self.started = None;
            } else {
                self.history.push(page.clone());
                if self.history.len() > 8 {
                    self.history.remove(0);
                }
                self.started = Some((now, 1.));
            }
        }
        let (start, direction) = self.started.filter(|_| animate)?;
        let t = now.duration_since(start).as_secs_f32() / PAGE_MOTION.as_secs_f32();
        if t >= 1. {
            self.started = None;
            return None;
        }
        // Material's emphasized ease-out, with the fade done by 70% of the way.
        let ease = 1. - (1. - t).powi(3);
        Some((direction * PAGE_SHIFT * (1. - ease), (t / 0.7).min(1.)))
    }
}

/// The page content, sliding in from the side it came from (Material's shared axis X).
fn paged(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let state = &app.bridge.state;
    let animate = state.motion && !state.settings.reduce_motion;
    let page = state.page.clone();
    let motion = window.use_keyed_state("mobile-page-motion", cx, |_, _| {
        RefCell::new(PageMotion::default())
    });
    let slide = motion
        .read(cx)
        .borrow_mut()
        .step(&page, animate, Instant::now());
    let body = content(app, window, cx);
    // Always wrapped, so the tree (and the stage's scroll position) keeps its shape.
    let wrap = div().flex().flex_col().flex_1().min_h_0();
    match slide {
        Some((shift, fade)) => {
            window.request_animation_frame();
            wrap.relative().left(px(shift)).opacity(fade).child(body)
        }
        None => wrap.child(body),
    }
}

fn browse(
    app: &mut SurcoApp,
    top: f32,
    bottom: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let state = &app.bridge.state;
    if state.page == Page::Lyrics {
        return paged(app, window, cx);
    }
    let home = state.at_home() && !on_search_tab(app);
    let top_gap = if home || edge_to_edge_page(&state.page) {
        0.
    } else {
        top
    };
    let mini = mini_player(app, cx);
    let (selecting, has_mini) = (app.bridge.state.selecting.is_some(), mini.is_some());
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(div().h(px(top_gap)).flex_shrink_0())
        .child(paged(app, window, cx))
        .child(navigation_scrim(bottom, mini.is_some()))
        .when(selecting, |d| {
            d.child(pages::select_bar(
                app,
                bottom.max(8.) + TAB_HEIGHT + if has_mini { MINI_HEIGHT + 8. } else { 8. },
                cx,
            ))
        })
        .child(
            div()
                .id("mobile-bottom-bar")
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(mini)
                .child(tabs(app, bottom, cx)),
        )
}

fn navigation_scrim(safe_bottom: f32, has_mini_player: bool) -> Div {
    let tabs_top = rgba(0x080808D6);
    let bottom = rgb(0x080808);
    let lead_in = 24. + if has_mini_player { MINI_HEIGHT } else { 0. };
    div()
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .child(div().h(px(lead_in)).bg(linear_gradient(
            180.,
            linear_color_stop(tabs_top.opacity(0.), 0.),
            linear_color_stop(tabs_top, 1.),
        )))
        .child(
            div()
                .h(px(TAB_HEIGHT + safe_bottom.max(8.)))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(tabs_top, 0.),
                    linear_color_stop(bottom, 0.78),
                )),
        )
}

fn on_search_tab(app: &SurcoApp) -> bool {
    let state = &app.bridge.state;
    state.mobile_search && matches!(state.page, Page::Search | Page::Browse)
}

fn content(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let width = f32::from(window.viewport_size().width);
    let searching = on_search_tab(app);
    // Your Library is the desktop's library panel at the phone's width, as a list: Spotify's
    // mobile library is that same panel.
    if app.bridge.state.page == Page::Library {
        let panel = super::layout::PanelLayout {
            show_library: true,
            wide_library: false,
            compact_library: false,
            library_rail: false,
            library_width: width,
            show_right: false,
            right_peek: false,
            right_target: 0.,
            right_width: 0.,
            center_width: 0.,
        };
        return div().flex().flex_col().flex_1().min_h_0().child(
            super::sidebar::render(app, &panel, window, cx)
                .flex_1()
                .rounded_none()
                .bg(rgb(BG_SURFACE)),
        );
    }
    let page = if app.bridge.state.page == Page::Lyrics {
        lyrics::render(app, window, cx)
    } else if let Some(page) = modals::render_page(app, window, cx) {
        page
    } else if searching && app.bridge.state.at_home() {
        pages::render_browse(app, width, cx)
    } else {
        pages::render_page(app, width, window, cx).unwrap_or_else(div)
    };
    let stage = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .children(searching.then(|| search_header(app, cx)));
    if (center::owns_scroll(&app.bridge.state) || matches!(app.bridge.state.page, Page::Loading(_)))
        && !searching
    {
        return stage.child(page.flex_1().min_h_0().w_full());
    }
    stage.child(
        div()
            .id("mobile-stage")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            // A sideways swipe (a shelf, the chips) never scrolls the page down.
            .restrict_scroll_to_axis()
            // The profile's tinted header runs edge to edge; it keeps its own gutter inside.
            .when(app.bridge.state.page != Page::Profile, |d| d.px(px(GUTTER)))
            .child(
                page.w_full()
                    .min_w_0()
                    .pb(px(bottom_clearance(&app.bridge.state) + 16.)),
            ),
    )
}

// Spotify's search header: a large title over a white field.
fn search_header(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .px(px(GUTTER))
        .pt_4()
        .pb_3()
        .child(
            div()
                .text_size(px(26.))
                .font_weight(FontWeight::BOLD)
                .child(text("common-search")),
        )
        .child(
            div()
                .h(px(48.))
                .px_3()
                .gap_3()
                .flex()
                .items_center()
                .on_mouse_down_out(cx.listener(|app, _, window, cx| {
                    if app.search.focus_handle(cx).is_focused(window) {
                        app.dismiss_keyboard(window, cx);
                    }
                }))
                .rounded(px(encore::RADIUS_BASE))
                .bg(rgb(0xFFFFFF))
                .text_color(rgb(0x121212))
                .child(glyph("search", 22., 0x121212))
                // The field's text takes the theme's white unless told otherwise; this ground is white.
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&app.search)
                            .appearance(false)
                            .text_color(rgb(0x121212)),
                    ),
                ),
        )
}

/// A tappable glyph; it keeps the tap from also reaching what it sits on.
fn tap_glyph(
    id: &'static str,
    icon: &'static str,
    size: f32,
    color: u32,
    action: &'static str,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(TOUCH_TARGET))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            if action == "more:current" {
                app.root_focus.focus(window, cx);
            }
            app.dispatch(UiAction::Clicked { id: action.into() }, cx);
        }))
        .child(glyph(icon, size, color))
}

pub(super) fn detail_back(cx: &mut Context<SurcoApp>) -> Div {
    div()
        .absolute()
        .top(px(crate::safe_area().0 + 4.))
        .left_2()
        .child(
            Button::new("mobile-detail-back")
                .text()
                .size(px(TOUCH_TARGET))
                .p_0()
                .rounded_full()
                .bg(rgba(0x121212B3))
                .accessibility_label(text("common-back"))
                .child(glyph("chevron-left", 20., TEXT_PRIMARY))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "back".into() }, cx);
                })),
        )
}

/// The artwork's hue, dark enough under white text.
pub(super) fn shade(tint: Option<Color>, depth: u32) -> u32 {
    tint.map_or(0x2A2A2A, |c| {
        let shade = |channel: u8| (u32::from(channel) + 18) / depth;
        shade(c.r) << 16 | shade(c.g) << 8 | shade(c.b)
    })
}

fn progress(app: &SurcoApp) -> (f32, f64, f64) {
    let state = &app.bridge.state;
    let duration = state.player.duration;
    let position = state.playhead_ms(Instant::now()) as f64 / 1000.;
    let fraction = state.seek_preview.unwrap_or(if duration > 0. {
        (position / duration).clamp(0., 1.) as f32
    } else {
        0.
    });
    (fraction, position, duration)
}

pub(super) fn lyrics_transport(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let (fraction, position, duration) = progress(app);
    let playing = app.bridge.state.player.playing;
    if (app.seek.read(cx).value().start() - fraction).abs() >= 0.001 {
        app.seek
            .update(cx, |slider, cx| slider.set_value(fraction, window, cx));
    }
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .px_4()
        .pt_1()
        .pb(px(crate::safe_area().1.max(8.) + 8.))
        .child(div().flex().items_center().justify_end().child(tap_glyph(
            "mobile-lyrics-share",
            "share-2",
            20.,
            TEXT_PRIMARY,
            "do:share:current",
            cx,
        )))
        .child(spotify_slider(
            "mobile-lyrics-seek",
            &app.seek,
            fraction,
            duration <= 0.,
            cx,
        ))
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
            div().mt_2().flex().justify_center().child(
                tap_glyph(
                    "mobile-lyrics-play",
                    if playing { "pause" } else { "play" },
                    26.,
                    BG_SURFACE,
                    "play-pause",
                    cx,
                )
                .size(px(64.))
                .rounded_full()
                .bg(rgb(TEXT_PRIMARY)),
            ),
        )
}

fn mini_player(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Option<Div> {
    let state = &app.bridge.state;
    let track = state.current().cloned()?;
    let playing = state.player.playing;
    let tint = track
        .artwork_url
        .as_deref()
        .and_then(|url| state.tints.get(url))
        .copied();
    let (fraction, _, _) = progress(app);
    let art = app.cover(track.artwork_url.as_deref());
    Some(
        div().px_2().pb_1().child(
            div()
                .id("mini-player")
                .relative()
                .h(px(MINI_HEIGHT - 4.))
                .pl_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(encore::RADIUS_BASE))
                .overflow_hidden()
                .bg(rgb(shade(tint, 3)))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, window, cx| {
                    cx.stop_propagation();
                    app.root_focus.focus(window, cx);
                    app.dispatch(
                        UiAction::Clicked {
                            id: "mobile-playing".into(),
                        },
                        cx,
                    );
                }))
                .child(cover(art, px(40.)))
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
                                .child(track.title),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_SECONDARY))
                                .truncate()
                                .child(track.artist),
                        ),
                )
                .child(tap_glyph(
                    "mini-device",
                    "connect-device",
                    22.,
                    TEXT_PRIMARY,
                    "device",
                    cx,
                ))
                .child(tap_glyph(
                    "mini-play",
                    if playing { "pause" } else { "play" },
                    24.,
                    TEXT_PRIMARY,
                    "play-pause",
                    cx,
                ))
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_2()
                        .right_2()
                        .h(px(2.))
                        .rounded_full()
                        .bg(rgba(0xFFFFFF33))
                        .child(
                            div()
                                .h_full()
                                .w(relative(fraction))
                                .rounded_full()
                                .bg(rgb(TEXT_PRIMARY)),
                        ),
                ),
        ),
    )
}

fn tabs(app: &SurcoApp, bottom: f32, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    let state = &app.bridge.state;
    let search = on_search_tab(app);
    let home = state.page == Page::Search && !search;
    let library = state.page == Page::Library;
    let inset_bottom = bottom.max(8.);
    div()
        .id("mobile-tab-bar")
        .flex()
        .flex_shrink_0()
        .h(px(TAB_HEIGHT + inset_bottom))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(tab(
            "tab-home",
            if home { "home-fill" } else { "home" },
            text("mobile-tab-home"),
            home,
            "home",
            inset_bottom,
            cx,
        ))
        .child(tab(
            "tab-search",
            "search",
            text("common-search"),
            search,
            "mobile-search",
            inset_bottom,
            cx,
        ))
        .child(tab(
            "tab-library",
            "library",
            text("common-library"),
            library,
            "mobile-library",
            inset_bottom,
            cx,
        ))
}

fn tab(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    active: bool,
    action: &'static str,
    inset_bottom: f32,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let color = if active { TEXT_PRIMARY } else { 0xB3B3B3 };
    div()
        .id(id)
        .flex_1()
        .h_full()
        .pt_1()
        .pb(px(inset_bottom))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .cursor_pointer()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            app.dispatch(UiAction::Clicked { id: action.into() }, cx);
        }))
        .child(glyph(icon, 24., color))
        .child(div().text_size(px(11.)).text_color(rgb(color)).child(label))
}
