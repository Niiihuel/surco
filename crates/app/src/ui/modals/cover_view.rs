//! The phone's picture viewer: a cover or avatar zooms out of its place, and "Change cover
//! image" opens the change card over it, as Spotify's mobile app does.

use std::{
    cell::{Cell, RefCell},
    time::Instant,
};

use surco_engine::{backend::PictureFor, state::large_cover, Color};

use super::*;

const ZOOM: f32 = 0.35;
const CLOSE: f32 = 0.28;
const CARD: f32 = 0.2;
const WHITE: u32 = 0xFFFFFF;

thread_local! {
    static ORIGIN: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

/// Where the cover or avatar sits, recorded each frame it is painted, for the viewer to start from.
pub(crate) fn remember_origin(bounds: Bounds<Pixels>) {
    ORIGIN.with(|origin| origin.set(Some(bounds)));
}

#[derive(Default)]
struct Zoom {
    target: Option<PictureFor>,
    origin: Option<Bounds<Pixels>>,
    opened: Option<Instant>,
    closing: Option<Instant>,
    sent: bool,
    card: Option<Instant>,
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    viewer(app, window, cx, false)
}

pub(super) fn render_with_card(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    viewer(app, window, cx, true)
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

fn elapsed(since: Instant, now: Instant, span: f32) -> f32 {
    (now.duration_since(since).as_secs_f32() / span).clamp(0., 1.)
}

fn viewer(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>, card: bool) -> Div {
    let Some(target) = app.bridge.state.cover_view else {
        return div();
    };
    let state = &app.bridge.state;
    let (url, has_picture) = match target {
        PictureFor::Playlist(id) => (
            state
                .collection
                .playlist(id)
                .and_then(|list| list.cover().cloned()),
            state
                .collection
                .playlist(id)
                .and_then(|list| list.picture.as_ref())
                .is_some(),
        ),
        PictureFor::Profile => (
            state.profile.picture.clone(),
            state.profile.picture.is_some(),
        ),
    };
    let profile = matches!(target, PictureFor::Profile);
    let tint = url.as_ref().and_then(|url| state.tints.get(url)).copied();
    let motion = state.motion && !state.settings.reduce_motion;
    let image = match target {
        PictureFor::Playlist(_) => app
            .cover(url.as_deref().map(large_cover).as_deref())
            .or_else(|| app.cover(url.as_deref())),
        PictureFor::Profile => app.cover(url.as_deref()),
    };

    let viewport = window.viewport_size();
    let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
    let side = (vw - 64.).min(320.);
    let (tx, ty) = ((vw - side) / 2., (vh - side) * 0.45);
    let (top, bottom) = crate::safe_area();

    let zoom = window.use_keyed_state("cover-view", cx, |_, _| RefCell::new(Zoom::default()));
    let now = Instant::now();
    let (origin, z, controls, card_t) = {
        let mut zoom_state = zoom.read(cx).borrow_mut();
        if zoom_state.target != Some(target) {
            *zoom_state = Zoom {
                target: Some(target),
                origin: ORIGIN.with(Cell::get),
                opened: Some(now),
                ..Zoom::default()
            };
        }
        if card {
            zoom_state.card.get_or_insert(now);
        } else {
            zoom_state.card = None;
        }
        let opened = zoom_state.opened.unwrap_or(now);
        let grown = if motion {
            ease_out(elapsed(opened, now, ZOOM))
        } else {
            1.
        };
        let z = match zoom_state.closing {
            Some(since) => ease_out(1. - elapsed(since, now, CLOSE)),
            None => grown,
        };
        let controls = if zoom_state.closing.is_some() {
            0.
        } else if motion {
            ((elapsed(opened, now, ZOOM) - 0.6) / 0.4).clamp(0., 1.)
        } else {
            1.
        };
        let card_t = match zoom_state.card {
            Some(since) if motion => ease_out(elapsed(since, now, CARD)),
            _ => 1.,
        };
        if let Some(since) = zoom_state.closing {
            let done = !motion || now.duration_since(since).as_secs_f32() >= CLOSE;
            if done && !zoom_state.sent {
                zoom_state.sent = true;
                finish(zoom.clone(), cx.weak_entity(), window);
            }
        }
        if (zoom_state.closing.is_some() || grown < 1. || card_t < 1.) && !zoom_state.sent {
            window.request_animation_frame();
        }
        (zoom_state.origin, z, controls, card_t)
    };

    // Starts where the cover sat; with nothing known, at 85% of the target and faded in.
    let (ox, oy, os) = match origin {
        Some(bounds) => (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
        ),
        None => {
            let s = side * 0.85;
            (tx + (side - s) / 2., ty + (side - s) / 2., s)
        }
    };
    let lerp = |from: f32, to: f32| from + (to - from) * z;
    let (x, y, w) = (lerp(ox, tx), lerp(oy, ty), lerp(os, side));
    let face_opacity = if origin.is_some() { 1. } else { z };

    let shade = |channel: u8| (u32::from(channel) + 18) / 3;
    let top_color = tint.map_or(0x1E1E1E, |c: Color| {
        shade(c.r) << 16 | shade(c.g) << 8 | shade(c.b)
    });
    let backdrop = div().absolute().inset_0().opacity(z).bg(linear_gradient(
        180.,
        linear_color_stop(rgb(top_color), 0.),
        linear_color_stop(rgb(0x121212), 1.),
    ));

    let placeholder = if profile { "profile" } else { "music-notes" };
    let face = match image {
        // GPUI clips children to rectangles: the picture carries the radius itself.
        Some(image) => img(image)
            .size_full()
            .object_fit(ObjectFit::Cover)
            .when(profile, |i| i.rounded_full())
            .when(!profile, |i| i.rounded(px(4.)))
            .into_any_element(),
        None => div()
            .size_full()
            .bg(rgb(0x282828))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph(placeholder, side * 0.25, 0x7F7F7F))
            .into_any_element(),
    };
    let face = div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .size(px(w))
        .overflow_hidden()
        .opacity(face_opacity)
        .when(profile, |d| d.rounded_full())
        .when(!profile, |d| d.rounded(px(4.)))
        .child(face);

    let mut root = div()
        .absolute()
        .inset_0()
        .occlude()
        .child(backdrop)
        .child(face);
    if controls > 0. {
        let zoom_close = zoom.clone();
        let dismiss = div()
            .id("cover-view-x")
            .absolute()
            .top(px(top + 8.))
            .left(px(8.))
            .size(px(48.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .opacity(controls)
            .on_click(cx.listener(move |_, _, _, cx| {
                let mut zoom_state = zoom_close.read(cx).borrow_mut();
                if zoom_state.closing.is_none() {
                    zoom_state.closing = Some(Instant::now());
                }
                drop(zoom_state);
                // Outside a draw, a fresh render (not request_animation_frame) starts the zoom back.
                cx.notify();
            }))
            .child(glyph("close", 24., WHITE));
        let change = div()
            .absolute()
            .bottom(px(bottom + 24.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .opacity(controls)
            .child(
                div()
                    .id("cover-view-link")
                    .py_2()
                    .px_4()
                    .cursor_pointer()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(WHITE))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "cover-view-change".into(),
                            },
                            cx,
                        );
                    }))
                    .child(text(if profile {
                        "mobile-photo-change"
                    } else {
                        "mobile-cover-change"
                    })),
            );
        root = root.child(dismiss).child(change);
    }
    if card {
        root = root.child(change_card(has_picture, card_t, (vw - 48.).min(360.), cx));
    }
    root
}

/// Closes the viewer once the zoom back has played: the picture returns to its place, then the
/// app drops the viewer.
fn finish(zoom: Entity<RefCell<Zoom>>, app: WeakEntity<SurcoApp>, window: &mut Window) {
    window.on_next_frame(move |_, cx| {
        let _ = zoom.read(cx).replace(Zoom::default());
        let _ = app.update(cx, |app, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "cover-view-close".into(),
                },
                cx,
            );
        });
    });
    window.request_animation_frame();
}

/// The centered "Change image" card over a dim layer; a press on the dim is "Cancel".
fn change_card(has_picture: bool, t: f32, width: f32, cx: &mut Cx<'_>) -> Div {
    let dim = div()
        .id("cover-menu-dim")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000080))
        .opacity(t)
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "cover-menu-close".into(),
                },
                cx,
            );
        }));
    let rule = || div().h(px(1.)).bg(rgba(0xFFFFFF1A));
    let remove = if has_picture {
        card_row(
            "cover-menu-remove",
            "mobile-cover-remove",
            0xF15E6C,
            false,
            cx,
        )
        .into_any_element()
    } else {
        div()
            .h(px(52.))
            .flex()
            .items_center()
            .px_4()
            .opacity(0.35)
            .text_size(px(16.))
            .text_color(rgb(0xF15E6C))
            .child(text("mobile-cover-remove"))
            .into_any_element()
    };
    let card = div()
        .id("cover-menu-card")
        .relative()
        .top(px(12. * (1. - t)))
        .opacity(t)
        .occlude()
        .w(px(width))
        .rounded(px(14.))
        .bg(rgba(0x2A2A2AF0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(52.))
                .flex()
                .items_center()
                .px_4()
                .text_size(px(13.))
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("mobile-change-image")),
        )
        .child(rule())
        .child(card_row(
            "cover-menu-library",
            "mobile-cover-library",
            WHITE,
            false,
            cx,
        ))
        .child(rule())
        .child(card_row(
            "cover-menu-camera",
            "mobile-cover-camera",
            WHITE,
            false,
            cx,
        ))
        .child(rule())
        .child(remove)
        .child(rule())
        .child(card_row(
            "cover-menu-close",
            "desktop-lib-cancel",
            WHITE,
            true,
            cx,
        ));
    div().absolute().inset_0().child(dim).child(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(card),
    )
}

fn card_row(
    id: &'static str,
    label: &str,
    color: u32,
    bold: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(52.))
        .flex()
        .items_center()
        .px_4()
        .text_size(px(16.))
        .text_color(rgb(color))
        .when(bold, |d| d.font_weight(FontWeight::BOLD))
        .hover(|style| style.bg(rgba(0xFFFFFF1A)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(text(label))
}
