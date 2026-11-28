mod center;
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
    let query = &app.bridge.state.query;
    if app.search.read(cx).value().as_ref() != query {
        app.search.update(cx, |input, cx| input.set_value(query.clone(), window, cx));
    }
    div().relative().flex().flex_col().size_full().overflow_hidden()
        .bg(rgb(BG_CANVAS)).text_color(rgb(TEXT_PRIMARY)).font_family(UI_FONT)
        .child(top_bar::render(app, cx))
        .child(div().flex().flex_1().min_h_0().gap_2().px_2()
            .child(sidebar::render(app, width, cx))
            .child(center::render(app, cx))
            .children(right_panel::render(app, width, cx)))
        .child(transport::render(app, window, cx))
        .children(modal_overlay(app, cx))
}

fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, cx: &mut Context<SurcoApp>) -> Button {
    let id = id.into();
    let action = id.to_string();
    Button::new(id).ghost().small().label(label)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
}

fn text(id: &str) -> &'static str {
    i18n::fixed(i18n::text(i18n::current(), id, None))
}

fn pane() -> Div {
    div().flex().flex_col().min_h_0().overflow_hidden().rounded(px(PANEL_RADIUS)).bg(rgb(BG_SURFACE))
}

fn cover(image: Option<std::sync::Arc<Image>>, size: Pixels) -> Div {
    div().size(size).flex_shrink_0().rounded(px(CONTROL_RADIUS)).overflow_hidden()
        .bg(rgb(BG_ELEVATED))
        .children(image.map(|image| img(image).size_full().object_fit(ObjectFit::Cover)))
}

// T5 can replace these dismissible shells with real forms without restructuring the window.
fn modal_overlay(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Option<Div> {
    let state = &app.bridge.state;
    let (title, cancel) = if state.creating.is_some() {
        (text("native-new-playlist-title"), "playlist-cancel")
    } else if state.importing.is_some() {
        (text("desktop-import-title"), "import-cancel")
    } else {
        return None;
    };
    Some(div().absolute().inset_0().flex().items_center().justify_center().bg(rgba(0x000000aa))
        .occlude().child(pane().p_5().gap_3().border_1().border_color(rgb(BORDER))
            .child(div().text_lg().child(title))
            .child(button(cancel, text("common-close"), cx))))
}
