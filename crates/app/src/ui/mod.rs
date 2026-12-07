use std::{cell::Cell, rc::Rc, time::Instant};

pub(crate) mod center;
pub(crate) mod cinema;
mod genres;
mod layout;
mod liquid;
pub(crate) mod lyrics;
pub(crate) mod menu;
mod mobile;
pub(crate) mod modals;
pub(crate) mod pages;
mod right_panel;
mod sidebar;
pub(crate) mod skeleton;
mod top_bar;
mod transport;

use gpui_kit::{
    component::button::{Button, ButtonVariants},
    component::Sizable,
    prelude::*,
    *,
};
use surco_engine::{i18n, Point as EnginePoint, UiAction};

use crate::{host::SurcoApp, theme::*};

pub(crate) use top_bar::{is_search_shortcut, search_input, subscribe_search};
pub(crate) use transport::{slider, subscribe_slider};

/// Phones lay Surco out as Spotify's mobile app; `SURCO_MOBILE=1` shows that layout on a desktop.
pub(crate) fn mobile_layout() -> bool {
    static MOBILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MOBILE.get_or_init(|| {
        cfg!(any(target_os = "android", target_os = "ios"))
            || std::env::var_os("SURCO_MOBILE").is_some()
    })
}

pub(crate) fn render(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    if let Some(story) = app.wrapped_story.clone() {
        let drawer = modals::wrapped::drawer::render(app, &story, window, cx);
        return div()
            .id("surco-wrapped-root")
            .relative()
            .size_full()
            .child(story)
            .children(drawer);
    }
    if mobile_layout() {
        return mobile::render(app, window, cx);
    }
    if app.bridge.state.onboarding.is_some() {
        return div()
            .id("surco-onboarding")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(UI_FONT)
            .children(modals::render_overlay(app, window, cx));
    }
    let width = f32::from(window.viewport_size().width);
    if app.bridge.state.cinema {
        return div()
            .id("surco-cinema-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(BG_CANVAS))
            .text_color(rgb(TEXT_PRIMARY))
            .font_family(UI_FONT)
            .on_key_down(cx.listener(|app, event: &KeyDownEvent, window, cx| {
                app.handle_key_down(&event.keystroke, window, cx);
            }))
            .child(cinema::render(app, window, cx))
            .children(modals::render_overlay(app, window, cx));
    }

    let query = &app.bridge.state.query;
    crate::host::sync_input(&app.search, &query.clone(), window, cx);

    let lyrics_expanded = app.bridge.state.lyrics_open() && app.lyrics_expanded;
    let layout =
        layout::PanelLayout::new(width, &app.bridge.state, lyrics_expanded, Instant::now());
    let right_panel = layout
        .show_right
        .then(|| right_panel::render(app, &layout, window, cx))
        .flatten();
    let overlay = modals::render_overlay(app, window, cx);
    let popup = overlay
        .is_none()
        .then(|| menu::render(app, window, cx))
        .flatten();
    // Drawn above the panes, so the create menu is never clipped by the library.
    let create_menu = sidebar::create_overlay(app, window, cx);

    div()
        .id("surco-root")
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .overflow_hidden()
        .bg(rgb(BG_CANVAS))
        .text_color(rgb(TEXT_PRIMARY))
        .font_family(UI_FONT)
        .on_key_down(cx.listener(|app, event: &KeyDownEvent, window, cx| {
            app.handle_key_down(&event.keystroke, window, cx);
        }))
        .on_mouse_move(cx.listener(|app, event: &MouseMoveEvent, _, cx| {
            if event.dragging() {
                let p = EnginePoint::new(f32::from(event.position.x), f32::from(event.position.y));
                app.dispatch(
                    UiAction::DragMoved {
                        id: String::new(),
                        position: p,
                        over: None,
                    },
                    cx,
                );
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|app, event: &MouseUpEvent, _, cx| {
                let p = EnginePoint::new(f32::from(event.position.x), f32::from(event.position.y));
                app.dispatch(
                    UiAction::Dropped {
                        id: String::new(),
                        position: p,
                        target: None,
                    },
                    cx,
                );
            }),
        )
        .child(top_bar::render(
            app,
            window,
            overlay.is_none() && popup.is_none(),
            cx,
        ))
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .px_2()
                .when(layout.show_library, |d| {
                    d.child(sidebar::render(app, &layout, window, cx))
                })
                .when(layout.show_library && !layout.wide_library, |d| {
                    if layout.compact_library {
                        d.child(div().w(px(layout::PANE_GAP)).flex_shrink_0())
                    } else {
                        d.child(resize_handle("resize:left", cx))
                    }
                })
                .children(
                    (!layout.wide_library)
                        .then(|| center::render(app, layout.center_width, window, cx)),
                )
                .when(layout.show_right, |d| {
                    if layout.can_resize_right() {
                        d.child(resize_handle("resize:right", cx))
                    } else {
                        d.child(div().w(px(layout::PANE_GAP)).flex_shrink_0())
                    }
                })
                .children(right_panel),
        )
        .child(transport::render(app, window, cx))
        .children(toast_banner(app, cx))
        .children(create_menu)
        .children(popup)
        .children(overlay)
}

fn resize_handle(id: &'static str, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(layout::PANE_GAP))
        .h_full()
        .flex_shrink_0()
        .cursor_col_resize()
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                let p = EnginePoint::new(f32::from(event.position.x), f32::from(event.position.y));
                app.dispatch(
                    UiAction::DragStarted {
                        id: id.into(),
                        position: p,
                    },
                    cx,
                );
            }),
        )
        .child(
            div()
                .w(px(1.5))
                .h(px(40.))
                .rounded_full()
                .bg(rgba(0xFFFFFF00))
                .hover(|s| s.bg(rgba(0xFFFFFF55))),
        )
}

fn toast_banner(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Option<Div> {
    use surco_engine::state::Updating;

    let state = &app.bridge.state;
    let mandatory_open = state.update.as_ref().is_some_and(|rel| rel.mandatory);
    let (message, action_btn, body_action, is_update, bg_color): (
        String,
        Option<(&'static str, &'static str)>,
        Option<&'static str>,
        bool,
        u32,
    ) = if let Some(err) = &state.save_error {
        (err.clone(), None, None, false, 0x2E77D0)
    } else if let Some((notice, at)) = &state.skip_notice {
        if at.elapsed().as_secs() < 5 {
            (notice.clone(), None, None, false, 0x2E77D0)
        } else {
            return None;
        }
    } else if state.list_copied.is_some() {
        (
            text("common-link-copied").to_owned(),
            None,
            None,
            false,
            0x2E77D0,
        )
    } else if state.list_exported.is_some() {
        (
            text("desktop-songs-copied").to_owned(),
            None,
            None,
            false,
            0x2E77D0,
        )
    } else if state.update_toast && !mandatory_open {
        let Some(rel) = &state.update else {
            return None;
        };
        match &state.updating {
            Updating::Ready => (
                format!(
                    "Surco {} · {}",
                    rel.version,
                    text("desktop-update-restart-detail")
                ),
                Some(("update-restart", text("desktop-restart-now"))),
                Some("update-restart"),
                true,
                0x168A41,
            ),
            Updating::Fetching(done) => {
                let pct = (done.clamp(0.0, 1.0) * 100.0).round() as u32;
                (
                    format!("Surco {} · {pct}%", rel.version),
                    Some(("update-toast", text("desktop-update-see"))),
                    Some("update-toast"),
                    true,
                    0x0D72EA,
                )
            }
            Updating::Failed(_) => (
                format!("Surco {} · {}", rel.version, text("desktop-update-failed")),
                Some(("update-toast", text("desktop-update-see"))),
                Some("update-toast"),
                true,
                0x0D72EA,
            ),
            Updating::Idle => (
                format!(
                    "Surco {} · {}",
                    rel.version,
                    text("desktop-update-available")
                ),
                Some(("update-toast", text("desktop-update-see"))),
                Some("update-toast"),
                true,
                0x0D72EA,
            ),
        }
    } else {
        return None;
    };

    let phone = mobile_layout();
    let bottom = if phone {
        mobile::bottom_clearance(state) + 12.
    } else {
        86.
    };

    let mut banner = div()
        .id("toast-banner")
        .occlude()
        .when(phone, |d| d.w_full().max_w(px(460.)))
        .pl_4()
        .pr(px(if is_update { 10. } else { 16. }))
        .py_2()
        .rounded(px(encore::RADIUS_LG))
        .bg(rgb(bg_color))
        .shadow_xl()
        .flex()
        .items_center()
        .gap_3()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(TEXT_PRIMARY));

    if let Some(action) = body_action {
        banner = banner
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.dispatch(UiAction::Clicked { id: action.into() }, cx);
            }));
    } else {
        banner = banner.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    }

    banner = banner
        .child(div().when(phone, |d| d.flex_1().min_w_0()).child(message))
        .when_some(action_btn, |d, (id, label)| {
            d.child(
                div()
                    .id(SharedString::from(format!("toast-action:{id}")))
                    .flex_shrink_0()
                    .h(px(28.))
                    .px_3()
                    .rounded_full()
                    .bg(rgb(0xFFFFFF))
                    .hover(|s| s.bg(rgb(0xE8E8E8)))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0x000000))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.dispatch(UiAction::Clicked { id: id.into() }, cx);
                    }))
                    .child(label),
            )
        })
        .when(is_update, |d| {
            d.child(
                div()
                    .id("toast-action:update-toast-close")
                    .flex_shrink_0()
                    .size(px(26.))
                    .rounded_full()
                    .bg(rgba(0xFFFFFF1F))
                    .hover(|s| s.bg(rgba(0xFFFFFF38)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|app, _, _, cx| {
                        cx.stop_propagation();
                        app.dispatch(
                            UiAction::Clicked {
                                id: "update-toast-close".into(),
                            },
                            cx,
                        );
                    }))
                    .child(crate::icons::glyph("close", 12., TEXT_PRIMARY)),
            )
        });

    Some(
        div()
            .absolute()
            .bottom(px(bottom))
            .left_0()
            .right_0()
            .when(phone, |d| d.px_3())
            .flex()
            .justify_center()
            .child(banner),
    )
}

pub(crate) fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    cx: &mut Context<SurcoApp>,
) -> Button {
    let id = id.into();
    let action = id.to_string();
    // Spotify's secondary action: bold white text, a pill only on hover.
    Button::new(id)
        .ghost()
        .small()
        .rounded_full()
        .font_weight(FontWeight::BOLD)
        .label(label)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
}

pub(crate) fn primary_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    cx: &mut Context<SurcoApp>,
) -> Button {
    let id = id.into();
    let action = id.to_string();
    // Spotify's main action: a green pill with bold black text.
    Button::new(id)
        .primary()
        .small()
        .rounded_full()
        .px_5()
        .bg(rgb(ACCENT))
        .text_color(rgb(0x000000))
        .font_weight(FontWeight::BOLD)
        .label(label)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
}

pub(crate) fn text(id: &str) -> &'static str {
    i18n::fixed(i18n::text(i18n::current(), id, None))
}

pub(crate) fn pane() -> Div {
    div()
        .flex()
        .flex_col()
        .min_h_0()
        .overflow_hidden()
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(BG_SURFACE))
}

/// GPUI does not clip children to a rounded parent, so scrolled content paints over the
/// corners. This fills the area outside each corner's arc with the canvas colour, like
/// Spotify's concave corner pieces. Place it as the last child of the panel.
pub(crate) fn corner_caps() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let (l, t, r, b) = (bounds.left(), bounds.top(), bounds.right(), bounds.bottom());
            let radius = px(PANEL_RADIUS);
            corner_cap(window, point(l, t), 1., 1., radius);
            corner_cap(window, point(r, t), -1., 1., radius);
            corner_cap(window, point(l, b), 1., -1., radius);
            corner_cap(window, point(r, b), -1., -1., radius);
        },
    )
    .absolute()
    .inset_0()
}

/// Fills the square corner `c` minus the quarter disc inside it. `sx`/`sy` point from the corner
/// into the panel. The arc is a cubic with the standard quarter-circle handle length (0.5523r).
fn corner_cap(window: &mut Window, c: Point<Pixels>, sx: f32, sy: f32, radius: Pixels) {
    const KAPPA: f32 = 0.5523;
    let kr = radius * KAPPA;
    let a = point(c.x + radius * sx, c.y);
    let b = point(c.x, c.y + radius * sy);
    let mut path = PathBuilder::fill();
    path.move_to(c);
    path.line_to(a);
    path.cubic_bezier_to(b, point(a.x - kr * sx, a.y), point(b.x, b.y - kr * sy));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(BG_CANVAS));
    }
}

/// Pixels one wheel notch scrolls: about 100px whatever line count the platform reports.
fn wheel_step(lines: f32) -> f32 {
    if lines.abs() < 1.5 {
        lines * 100.
    } else {
        lines * 100. / 3.
    }
}

const GLIDE_SECS: f32 = 0.15;

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: Instant,
}

/// A page's scrollbar, drawn over its scroll viewport rather than inside it: gpui moves every
/// child of a scrolled element by the offset, so a scrollbar placed inside rides along with the
/// content and its thumb never leaves the top. Place it after the scroll container.
pub(crate) fn page_scrollbar(id: impl Into<SharedString>, handle: &ScrollHandle) -> Div {
    div().absolute().inset_0().child(
        gpui_kit::component::scroll::Scrollbar::vertical(handle).id(ElementId::Name(id.into())),
    )
}

/// Chromium-style eased scrolling for mouse-wheel notches (`ScrollDelta::Lines`). Trackpad
/// pixel deltas are left to the scroll container. Place it as a sibling after the scroll
/// container; it intercepts the wheel in the capture phase so the instant jump never happens.
pub(crate) fn smooth_wheel(
    id: impl Into<SharedString>,
    handle: ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let glide = window
        .use_keyed_state(
            SharedString::from(format!("{}-wheel", id.into())),
            cx,
            |_, _| Rc::new(Cell::new(None::<Glide>)),
        )
        .read(cx)
        .clone();
    let (glide_paint, handle_paint) = (glide.clone(), handle.clone());
    canvas(
        move |bounds, window, _| {
            // Overlays that occlude the stage drop this hitbox from the hit test, so they keep the wheel.
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            if let Some(g) = glide.get() {
                let t = (g.start.elapsed().as_secs_f32() / GLIDE_SECS).min(1.);
                let eased = 1. - (1. - t).powi(3);
                let y = g.from + (g.to - g.from) * eased;
                handle.set_offset(point(handle.offset().x, px(y)));
                // One more frame after the last step so every reader sees the final offset.
                window.request_animation_frame();
                if t >= 1. {
                    glide.set(None);
                }
            }
            hitbox
        },
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture
                    || event.delta.precise()
                    || event.source != ScrollSource::Pointer
                    // Shift+wheel scrolls shelves sideways; leave it to them.
                    || event.modifiers.shift
                    || !hitbox.should_handle_scroll(window)
                {
                    return;
                }
                let ScrollDelta::Lines(lines) = &event.delta else {
                    return;
                };
                let dy = wheel_step(lines.y);
                if dy == 0. {
                    return;
                }
                let cur = f32::from(handle_paint.offset().y);
                let base = glide_paint.get().map_or(cur, |g| g.to);
                let max = f32::from(handle_paint.max_offset().y).max(0.);
                let to = (base + dy).clamp(-max, 0.);
                glide_paint.set(Some(Glide {
                    from: cur,
                    to,
                    start: Instant::now(),
                }));
                cx.stop_propagation();
                window.refresh();
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::wheel_step;

    #[test]
    fn a_wheel_notch_scrolls_about_100_pixels_whatever_the_line_count() {
        assert_eq!(wheel_step(1.), 100.);
        assert_eq!(wheel_step(-1.), -100.);
        assert!((wheel_step(3.) - 100.).abs() < 1e-3);
        assert_eq!(wheel_step(0.), 0.);
    }
}

/// Animated Spotify Encore secondary pill button (`Follow` / `Following`),
/// matching `.e-101111-legacy-button-secondary` (`1px solid #7c7c7c` -> `#ffffff`,
/// smooth ~4% hover expansion over Encore timing, active press dim).
pub(crate) fn follow_pill(
    id: &'static str,
    action_id: &'static str,
    followed: bool,
    app: &SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let hover = app.card_hover_progress(id, std::time::Instant::now());
    let motion = app.bridge.state.motion;
    let expand = if motion { hover } else { 0.0 };
    let border_rgb = if followed || hover > 0.5 {
        TEXT_PRIMARY
    } else {
        encore::ESSENTIAL_SUBDUED
    };
    let label = if followed {
        text("common-following")
    } else {
        text("common-follow")
    };
    div()
        .id(id)
        .h(px(32. + 1.5 * expand))
        .px(px(15. + 2.0 * expand))
        .rounded_full()
        .border_1()
        .border_color(rgb(border_rgb))
        .hover(|s| s.border_color(rgb(TEXT_PRIMARY)))
        .active(|s| s.opacity(0.72).border_color(rgb(TEXT_SECONDARY)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT_PRIMARY))
        .on_hover(cx.listener(move |app, entered: &bool, _, cx| {
            app.set_card_hover(id, *entered, cx);
        }))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: action_id.into(),
                },
                cx,
            );
        }))
        .child(label)
}

pub(crate) fn cover(image: Option<std::sync::Arc<Image>>, size: Pixels) -> Div {
    div()
        .size(size)
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .overflow_hidden()
        .bg(rgb(BG_ELEVATED))
        // GPUI clips children to rectangles, so the image carries the radius itself.
        .children(image.map(|image| {
            fade_in(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(px(CONTROL_RADIUS)),
                &image,
            )
        }))
}

/// Fades artwork in the first time it renders; the id is the picture's own, so a new picture fades again.
pub(crate) fn fade_in(img: Img, image: &Image) -> AnimationElement<Img> {
    img.with_animation(
        SharedString::from(format!("cover-fade:{}", image.id)),
        Animation::new(std::time::Duration::from_millis(240)).with_easing(ease_out_quint()),
        |img, t| img.opacity(t),
    )
}

pub(crate) fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}
