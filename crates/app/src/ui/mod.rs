pub(crate) mod center;
pub(crate) mod cinema;
pub(crate) mod lyrics;
pub(crate) mod modals;
pub(crate) mod pages;
mod right_panel;
mod sidebar;
mod top_bar;
mod transport;

use gpui_kit::{component::{button::{Button, ButtonVariants}, Disableable, Sizable}, prelude::*, *};
use surco_engine::{i18n, UiAction};

use crate::{host::SurcoApp, theme::*};

pub(crate) use top_bar::{search_input, subscribe_search};
pub(crate) use transport::{slider, subscribe_slider};

pub(crate) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let width = f32::from(window.viewport_size().width);
    if app.bridge.state.cinema {
        return div().relative().flex().flex_col().size_full().overflow_hidden()
            .bg(rgb(BG_CANVAS)).text_color(rgb(TEXT_PRIMARY)).font_family(UI_FONT)
            .child(cinema::render(app, window, cx))
            .children(modals::render_overlay(app, window, cx));
    }
    let query = &app.bridge.state.query;
    if app.search.read(cx).value().as_ref() != query {
        app.search.update(cx, |input, cx| input.set_value(query.clone(), window, cx));
    }
    div().relative().flex().flex_col().size_full().overflow_hidden()
        .bg(rgb(BG_CANVAS)).text_color(rgb(TEXT_PRIMARY)).font_family(UI_FONT)
        .child(top_bar::render(app, cx))
        .child(div().flex().flex_1().min_h_0().gap_2().px_2()
            .child(sidebar::render(app, width, window, cx))
            .child(center::render(app, window, cx))
            .children(right_panel::render(app, width, window, cx)))
        .child(transport::render(app, window, cx))
        .children(modals::render_overlay(app, window, cx))
}

pub(crate) fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, cx: &mut Context<SurcoApp>) -> Button {
    let id = id.into();
    let action = id.to_string();
    Button::new(id).ghost().small().label(label)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
}

pub(crate) fn primary_button(id: impl Into<SharedString>, label: impl Into<SharedString>, cx: &mut Context<SurcoApp>) -> Button {
    let id = id.into();
    let action = id.to_string();
    Button::new(id).primary().small().label(label)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
}

pub(crate) fn text(id: &str) -> &'static str {
    i18n::fixed(i18n::text(i18n::current(), id, None))
}

pub(crate) fn pane() -> Div {
    div().flex().flex_col().min_h_0().overflow_hidden().rounded(px(PANEL_RADIUS)).bg(rgb(BG_SURFACE))
}

pub(crate) fn cover(image: Option<std::sync::Arc<Image>>, size: Pixels) -> Div {
    div().size(size).flex_shrink_0().rounded(px(CONTROL_RADIUS)).overflow_hidden()
        .bg(rgb(BG_ELEVATED))
        .children(image.map(|image| img(image).size_full().object_fit(ObjectFit::Cover)))
}

pub(crate) fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}
