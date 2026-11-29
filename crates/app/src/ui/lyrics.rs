//! The lyrics page, drawn like Spotify's desktop lyrics: a tinted page of big bold lines, the
//! lines sung in white and the rest in black, a glide that keeps the line being sung a third
//! down the page, and controls that fade in while the pointer is over the page.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{prelude::*, *};
use surco_engine::state::Lyrics;
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{BG_ELEVATED, DISPLAY_FONT, PANEL_RADIUS, TEXT_SECONDARY};

use super::{button, text};

/// Spotify's lyrics glide is `cubic-bezier(0, 0, 0, 1)` over about half a second.
const GLIDE: Duration = Duration::from_millis(500);
const BG_FADE: Duration = Duration::from_millis(250);
const LINE_COLOR: Duration = Duration::from_millis(100);
const CONTROLS_FADE: Duration = Duration::from_millis(200);
/// After this long without the user scrolling, the page follows the line again.
const RESUME_AFTER: Duration = Duration::from_secs(5);
const WHITE: u32 = 0xFFFFFF;
const BLACK: u32 = 0x000000;
/// Neutral page colour for when the cover has no tint.
const LYRICS_FALLBACK: u32 = 0x6E6E6E;

/// What the page keeps between frames: its scroll, the glide along it and the background fade.
struct View {
    scroll: gpui_kit::ScrollHandle,
    track: Option<String>,
    hover_gen: u32,
    hovered: bool,
    /// Whether the page keeps the line being sung in view.
    follow: bool,
    /// The line the page was last put on.
    followed: Option<usize>,
    /// Whether the page has been placed on a line for this track; the first placement snaps.
    settled: bool,
    /// Skips one frame after a track change, so the lines measured are the new ones.
    skip_frame: bool,
    /// The offset this page last applied; any other offset is the user's wheel.
    applied_y: f32,
    /// From, to and start of the glide.
    glide: Option<(f32, f32, Instant)>,
    last_scroll: Option<Instant>,
    resume_armed: bool,
    /// The target colour, what it faded from and when the fade began.
    bg: Option<(u32, Rgba, Instant)>,
}

impl View {
    fn new() -> Self {
        Self {
            scroll: gpui_kit::ScrollHandle::new(),
            track: None,
            hover_gen: 0,
            hovered: false,
            follow: true,
            followed: None,
            settled: false,
            skip_frame: false,
            applied_y: 0.0,
            glide: None,
            last_scroll: None,
            resume_armed: false,
            bg: None,
        }
    }

    /// The page colour, fading to `target` over 250ms ease-out when it changes.
    fn page_bg(&mut self, target: u32, now: Instant) -> Rgba {
        match self.bg {
            None => {
                self.bg = Some((target, rgb(target), now));
                rgb(target)
            }
            Some((to, from, at)) if to == target => {
                mix(from, rgb(to), ease_out(progress(at, now, BG_FADE)))
            }
            Some((to, from, at)) => {
                let current = mix(from, rgb(to), ease_out(progress(at, now, BG_FADE)));
                self.bg = Some((target, current, now));
                current
            }
        }
    }
}

pub(crate) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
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
            .child(
                div()
                    .text_xl()
                    .font_family(DISPLAY_FONT)
                    .child(text("desktop-lyrics")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(text("desktop-nothing-playing")),
            );
    };

    let target = lyrics_background(
        app.bridge
            .state
            .current()
            .and_then(|t| t.artwork_url.as_ref())
            .and_then(|u| app.bridge.state.tints.get(u))
            .map(|c| (c.r, c.g, c.b)),
    );

    let view = window
        .use_keyed_state("lyrics-view", cx, |_, _| Rc::new(RefCell::new(View::new())))
        .read(cx)
        .clone();
    let page_bg = view.borrow_mut().page_bg(target, now);
    let reduce = app.bridge.state.settings.reduce_motion;
    let translatable = app.bridge.state.translatable();
    let translate_on = app.bridge.state.settings.translate_lyrics;
    let active_idx = app.bridge.state.active_line();
    let lyrics_state = app.bridge.state.lyrics.clone();
    let synced = matches!(lyrics_state, Some((_, Lyrics::Lines(_))));
    let key = format!("{}\u{1}{}", track.title, track.artist);
    let handle = view.borrow().scroll.clone();

    follow(
        &view,
        key,
        if synced { active_idx } else { None },
        reduce,
        now,
        window,
        cx,
    );

    // Sizes the lines from the page's own width, which is known once it has been painted.
    let width = f32::from(handle.bounds().size.width);
    if width == 0.0 {
        window.request_animation_frame();
    }
    let size = if width - 128.0 > 800.0 { 48.0 } else { 32.0 };
    let line_gap = px(size * 0.6);

    let mut body: Vec<AnyElement> = Vec::new();
    match lyrics_state {
        None | Some((_, Lyrics::Loading)) => {
            body.push(
                column(super::skeleton::lyrics_skeleton(app.bridge.state.motion))
                    .into_any_element(),
            );
        }
        Some((_, Lyrics::Missing)) => {
            body.push(
                column(
                    div()
                        .py_8()
                        .text_sm()
                        .text_color(rgb(WHITE))
                        .child("No lyrics available for this track."),
                )
                .into_any_element(),
            );
        }
        Some((_, Lyrics::Failed { message, retry_at })) => {
            let can_retry = now >= retry_at;
            body.push(
                column(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_4()
                        .rounded(px(PANEL_RADIUS))
                        .bg(rgb(BG_ELEVATED))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT_SECONDARY))
                                .child(message),
                        )
                        .when(can_retry, |d| d.child(button("retry-lyrics", "Retry", cx))),
                )
                .into_any_element(),
            );
        }
        Some((_, Lyrics::Plain { lines, source })) => {
            body.push(
                column(
                    div()
                        .text_xs()
                        .text_color(rgb(BLACK))
                        .child(format!("Unsynchronized · {source}")),
                )
                .into_any_element(),
            );
            for line in lines {
                body.push(
                    line_row(line_gap)
                        .child(
                            div()
                                .w_full()
                                .max_w(px(1024.))
                                .font_family(DISPLAY_FONT)
                                .text_size(px(size))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(BLACK))
                                .child(line),
                        )
                        .into_any_element(),
                );
            }
        }
        Some((_, Lyrics::Lines(lines))) => {
            for (index, line) in lines.iter().enumerate() {
                // Sung lines, and the one being sung, are white; the rest black.
                let bright = active_idx.is_some_and(|a| index <= a);
                let (from, to) = if bright {
                    (BLACK, WHITE)
                } else {
                    (WHITE, BLACK)
                };
                let translated = app
                    .bridge
                    .state
                    .translated(index, &line.text)
                    .map(str::to_owned);
                let click_id = format!("lyric:{index}");
                let sung = div()
                    .w_full()
                    .max_w(px(1024.))
                    .font_family(DISPLAY_FONT)
                    .text_size(px(size))
                    .font_weight(FontWeight::BOLD)
                    .hover(|s| s.text_color(rgb(WHITE)).underline())
                    .child(if line.text.is_empty() {
                        "♪".to_owned()
                    } else {
                        line.text.clone()
                    })
                    .children(translated.map(|tr| {
                        div()
                            .text_size(px(size * 0.6))
                            .font_weight(FontWeight::NORMAL)
                            .opacity(0.7)
                            .child(tr)
                    }))
                    .with_animation(
                        SharedString::from(format!("lyric-color:{index}:{bright}")),
                        Animation::new(LINE_COLOR).with_easing(ease_out_quint()),
                        move |el, t| el.text_color(mix(rgb(from), rgb(to), t)),
                    );
                body.push(
                    div()
                        .id(SharedString::from(format!("lyric-row:{index}")))
                        .w_full()
                        .flex()
                        .justify_center()
                        .px(px(64.))
                        .mb(line_gap)
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.dispatch(
                                UiAction::Clicked {
                                    id: click_id.clone(),
                                },
                                cx,
                            );
                        }))
                        .child(sung)
                        .into_any_element(),
                );
            }
        }
    }

    // The window's height stands in for the page's, which is not painted on the first frame.
    let viewport_h = f32::from(window.viewport_size().height);
    let scroll = div()
        .id("lyrics-scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&handle)
        .flex()
        .flex_col()
        .pt(px(64.))
        .children(body)
        // Room below the last line, so it can glide up to the focus line.
        .child(div().h(px(viewport_h * 0.6)));

    let hovered = view.borrow().hovered;
    let hover_gen = view.borrow().hover_gen;
    let paused = {
        let s = view.borrow();
        !s.follow && active_idx.is_some()
    };

    let controls = div()
        .absolute()
        .bottom(px(32.))
        .left_0()
        .right_0()
        .px(px(32.))
        .flex()
        .items_center()
        .justify_end()
        .gap_2()
        .when(translatable, |d| {
            d.child(pill("lyrics-translate", "Translate", translate_on, cx))
        })
        .child(pill("cinema", "Cinema", false, cx))
        .child(pill("lyrics", text("common-close"), false, cx));
    let controls = if hovered {
        controls
            .with_animation(
                SharedString::from(format!("lyrics-controls:{hover_gen}")),
                Animation::new(CONTROLS_FADE),
                |el, t| el.opacity(t),
            )
            .into_any_element()
    } else {
        controls.opacity(0.).into_any_element()
    };

    let back_view = view.clone();
    let resume = paused.then(|| {
        div()
            .absolute()
            .bottom(px(32.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("lyrics-resume")
                    .h(px(32.))
                    .px(px(16.))
                    .rounded(px(24.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .bg(rgba(0x0000004D))
                    .hover(|s| s.bg(rgba(0x00000080)))
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(WHITE))
                    .child(match surco_engine::i18n::current() {
                        surco_engine::i18n::Language::English => "Back to current line",
                        surco_engine::i18n::Language::Spanish => "Volver a la línea actual",
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut s = back_view.borrow_mut();
                        s.follow = true;
                        s.followed = None;
                        s.last_scroll = None;
                        drop(s);
                        cx.notify();
                    })),
            )
    });

    let hover_view = view.clone();
    div().size_full().child(
        div()
            .id("lyrics-page")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(page_bg)
            .on_hover(cx.listener(move |_, hovered: &bool, _, cx| {
                let mut s = hover_view.borrow_mut();
                s.hovered = *hovered;
                if *hovered {
                    s.hover_gen += 1;
                }
                drop(s);
                cx.notify();
            }))
            .child(scroll)
            .children(resume)
            .child(controls),
    )
}

/// Keeps the line being sung in view. The wheel pauses it; five seconds without the wheel
/// resume it. Placed lines snap the first time, then glide.
fn follow(
    view: &Rc<RefCell<View>>,
    key: String,
    active: Option<usize>,
    reduce: bool,
    now: Instant,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    let mut s = view.borrow_mut();
    let handle = s.scroll.clone();
    if s.track.as_deref() != Some(key.as_str()) {
        s.track = Some(key);
        s.follow = true;
        s.followed = None;
        s.settled = false;
        s.skip_frame = true;
        s.glide = None;
        s.last_scroll = None;
        place(&handle, &mut s, 0.0);
    }

    // The wheel moved the list away from the offset this page last applied.
    let mut arm = false;
    if (f32::from(handle.offset().y) - s.applied_y).abs() > 0.5 {
        s.applied_y = f32::from(handle.offset().y);
        s.glide = None;
        s.follow = false;
        s.last_scroll = Some(now);
        if !s.resume_armed {
            s.resume_armed = true;
            arm = true;
        }
    }
    if let (false, Some(at)) = (s.follow, s.last_scroll) {
        if now.saturating_duration_since(at) >= RESUME_AFTER {
            s.follow = true;
            s.followed = None;
        }
    }

    let mut frame = false;
    if s.skip_frame {
        s.skip_frame = false;
        frame = true;
    } else if let (true, Some(line)) = (s.follow, active) {
        if s.followed != Some(line) {
            match target_y(&handle, line) {
                None => frame = true,
                Some(to) => {
                    if !s.settled || reduce {
                        s.glide = None;
                        place(&handle, &mut s, to);
                    } else {
                        s.glide = Some((s.applied_y, to, now));
                    }
                    s.followed = Some(line);
                    s.settled = true;
                }
            }
        }
    }
    if let Some((from, to, at)) = s.glide {
        let t = progress(at, now, GLIDE);
        if t >= 1.0 {
            s.glide = None;
            place(&handle, &mut s, to);
        } else {
            place(&handle, &mut s, from + (to - from) * glide_ease(t));
            frame = true;
        }
    }

    drop(s);
    if frame {
        window.request_animation_frame();
    }
    if arm {
        arm_resume(view.clone(), RESUME_AFTER, cx);
    }
}

/// Wakes the page once the wheel has been quiet long enough to resume following.
fn arm_resume(view: Rc<RefCell<View>>, wait: Duration, cx: &mut Context<SurcoApp>) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        let _ = this.update(cx, |_, cx| {
            let again = {
                let mut s = view.borrow_mut();
                s.resume_armed = false;
                match s.last_scroll {
                    Some(at) if !s.follow => {
                        let left = RESUME_AFTER
                            .saturating_sub(Instant::now().saturating_duration_since(at));
                        if left.is_zero() {
                            s.follow = true;
                            s.followed = None;
                            None
                        } else {
                            s.resume_armed = true;
                            Some(left)
                        }
                    }
                    _ => None,
                }
            };
            if let Some(left) = again {
                arm_resume(view.clone(), left, cx);
            }
            cx.notify();
        });
    })
    .detach();
}

/// The scroll offset that puts `line` a third of the way down the page, or `None` before the
/// lines have been painted.
fn target_y(handle: &gpui_kit::ScrollHandle, line: usize) -> Option<f32> {
    let item = handle.bounds_for_item(line)?;
    let viewport = handle.bounds();
    // Child bounds are laid out at no scroll offset, so the line's top is measured from the
    // viewport's top, whatever the offset is now.
    let top = f32::from(item.origin.y) - f32::from(viewport.origin.y);
    let y = f32::from(viewport.size.height) / 3.0 - f32::from(item.size.height) / 2.0 - top;
    let max = f32::from(handle.max_offset().y).max(0.0);
    Some(y.clamp(-max, 0.0))
}

fn place(handle: &gpui_kit::ScrollHandle, view: &mut View, y: f32) {
    let mut offset = handle.offset();
    offset.y = px(y);
    handle.set_offset(offset);
    view.applied_y = y;
}

/// A pill control in Spotify's style; the active one is white with black text.
fn pill(
    id: &str,
    label: impl Into<SharedString>,
    active: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let action = id.to_owned();
    let label: SharedString = label.into();
    let (bg, hover_bg, fg) = if active {
        (0xFFFFFFE6, 0xFFFFFFE6, BLACK)
    } else {
        (0x0000004D, 0x00000080, WHITE)
    };
    div()
        .id(SharedString::from(id.to_owned()))
        .h(px(32.))
        .px(px(12.))
        .gap_2()
        .rounded(px(24.))
        .flex()
        .items_center()
        .cursor_pointer()
        .bg(rgba(bg))
        .hover(move |s| s.bg(rgba(hover_bg)))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(fg))
        .child(label)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
}

/// A line's row: centred, `min(100% - 128px, 1024px)` wide, with Spotify's `.6em` gap below.
fn line_row(gap: Pixels) -> Div {
    div().w_full().flex().justify_center().px(px(64.)).mb(gap)
}

/// Centres a block in the lyrics column.
fn column(child: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex()
        .justify_center()
        .px(px(64.))
        .child(div().w_full().max_w(px(1024.)).child(child))
}

/// Page colour: the cover's hue at mid lightness, so black upcoming and white sung lines both
/// read, as on Spotify. Without a tint it is a neutral grey.
fn lyrics_background(tint: Option<(u8, u8, u8)>) -> u32 {
    let Some((r, g, b)) = tint else {
        return LYRICS_FALLBACK;
    };
    let cover = Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: 1.0,
    };
    let mut hsl = Hsla::from(cover);
    // Near-grey covers stay grey; only saturated ones are lifted into the 0.45..0.75 band.
    if hsl.s >= 0.12 {
        hsl.s = hsl.s.clamp(0.45, 0.75);
    }
    hsl.l = 0.38;
    // u32::from(Rgba) packs RRGGBBAA, so pack the 0xRRGGBB value by hand.
    let out = Rgba::from(hsl);
    let q = |v: f32| (v * 255.0).round() as u32;
    (q(out.r) << 16) | (q(out.g) << 8) | q(out.b)
}

/// Fraction of `dur` elapsed since `at`, clamped to 0..=1.
fn progress(at: Instant, now: Instant, dur: Duration) -> f32 {
    (now.saturating_duration_since(at).as_secs_f32() / dur.as_secs_f32()).min(1.0)
}

/// `cubic-bezier(0, 0, 0, 1)`: the curve Spotify's lyrics glide uses.
fn glide_ease(t: f32) -> f32 {
    // With x = s^3 and y = 3(1-s)s^2 + s^3, the curve's x is the elapsed time.
    let s = t.cbrt();
    3.0 * (1.0 - s) * s * s + s * s * s
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn mix(from: Rgba, to: Rgba, t: f32) -> Rgba {
    Rgba {
        r: from.r + (to.r - from.r) * t,
        g: from.g + (to.g - from.g) * t,
        b: from.b + (to.b - from.b) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

#[cfg(test)]
mod tests {
    use super::lyrics_background;
    use gpui_kit::{rgb, Hsla};

    #[test]
    fn dark_brown_tint_becomes_mid_lightness_same_hue() {
        // A dark brown cover tint, as the right panel would deepen it.
        let out = lyrics_background(Some((0x3A, 0x24, 0x10)));
        let before = Hsla::from(rgb(0x3A2410));
        let after = Hsla::from(rgb(out));
        assert!((after.l - 0.38).abs() < 0.01, "lightness {}", after.l);
        assert!((after.h - before.h).abs() < 0.01, "hue {} vs {}", after.h, before.h);
    }

    #[test]
    fn grey_tint_stays_grey() {
        let out = lyrics_background(Some((0x40, 0x40, 0x40)));
        let (r, g, b) = ((out >> 16) & 0xFF, (out >> 8) & 0xFF, out & 0xFF);
        assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1, "{out:06X} is not grey");
    }

    #[test]
    fn missing_tint_uses_fallback_grey() {
        assert_eq!(lyrics_background(None), 0x6E6E6E);
    }
}
