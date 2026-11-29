pub(crate) mod center;
pub(crate) mod cinema;
pub(crate) mod lyrics;
pub(crate) mod modals;
pub(crate) mod pages;
pub(crate) mod skeleton;
mod right_panel;
mod sidebar;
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

pub(crate) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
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
    if app.search.read(cx).value().as_ref() != query {
        app.search
            .update(cx, |input, cx| input.set_value(query.clone(), window, cx));
    }

    let right_panel = right_panel::render(app, width, window, cx);
    let has_right = right_panel.is_some();
    let overlay = modals::render_overlay(app, window, cx);
    // The expanded library takes the centre's place; its handle and the centre go away.
    let wide = app.bridge.state.library_wide;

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
        .child(top_bar::render(app, window, overlay.is_none(), cx))
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .px_2()
                .child(sidebar::render(app, width, window, cx))
                .children((!wide).then(|| resize_handle("resize:left", cx)))
                .children((!wide).then(|| center::render(app, window, cx)))
                .when(has_right, |d| d.child(resize_handle("resize:right", cx)))
                .children(right_panel),
        )
        .child(transport::render(app, window, cx))
        .children(toast_banner(app, cx))
        .children(overlay)
}

fn resize_handle(id: &'static str, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(8.))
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
    let state = &app.bridge.state;
    let (message, action_btn): (String, Option<(&'static str, &'static str)>) =
        if let Some(err) = &state.save_error {
            (err.clone(), None)
        } else if let Some((notice, at)) = &state.skip_notice {
            if at.elapsed().as_secs() < 5 {
                (notice.clone(), None)
            } else {
                return None;
            }
        } else if state.list_copied.is_some() {
            (text("common-link-copied").to_owned(), None)
        } else if state.list_exported.is_some() {
            (text("desktop-songs-copied").to_owned(), None)
        } else if state.update_toast {
            if let Some(rel) = &state.update {
                (
                    format!("Surco {} · {}", rel.version, text("desktop-update-available")),
                    Some(("update-toast", text("desktop-update-see"))),
                )
            } else {
                return None;
            }
        } else {
            return None;
        };

    Some(
        div()
            .absolute()
            .bottom(px(86.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded(px(encore::RADIUS_LG))
                    .bg(rgb(0x2E77D0))
                    .shadow_xl()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(message)
                    .when_some(action_btn, |d, (id, label)| {
                        d.child(button(id, label, cx))
                    })
                    .when(state.update_toast, |d| {
                        d.child(button("update-toast-close", "×", cx))
                    }),
            ),
    )
}

pub(crate) fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    cx: &mut Context<SurcoApp>,
) -> Button {
    let id = id.into();
    let action = id.to_string();
    Button::new(id)
        .ghost()
        .small()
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
    Button::new(id)
        .primary()
        .small()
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
            app.dispatch(UiAction::Clicked { id: action_id.into() }, cx);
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
        .children(image.map(|image| img(image).size_full().object_fit(ObjectFit::Cover).rounded(px(CONTROL_RADIUS))))
}

pub(crate) fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}
