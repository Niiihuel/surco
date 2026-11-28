use gpui_kit::{component::input::{Input, InputEvent, InputState}, prelude::*, *};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use super::{button, text, Disableable};

pub(crate) fn search_input(window: &mut Window, cx: &mut Context<SurcoApp>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(text("native-search-placeholder")))
}

pub(crate) fn subscribe_search(search: &Entity<InputState>, cx: &mut Context<SurcoApp>) -> Subscription {
    cx.subscribe(search, |app, input, event, cx| {
        let id = "search".to_owned();
        let value = input.read(cx).value().to_string();
        let action = match event {
            InputEvent::Change => UiAction::InputChanged { id, value },
            InputEvent::PressEnter { .. } => UiAction::Submitted { id, value },
            _ => return,
        };
        app.dispatch(action, cx);
    })
}

pub(super) fn render(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let state = &app.bridge.state;
    div().h(px(56.)).flex_shrink_0().flex().items_center().gap_2().px_3()
        .child(button("back", text("common-back"), cx).disabled(!state.can_go_back()))
        .child(button("forward", text("desktop-forward"), cx).disabled(!state.can_go_forward()))
        .child(button("home", text("desktop-home"), cx))
        .child(div().flex_1().min_w_0().child(Input::new(&app.search)))
        .child(button("news", text("desktop-news"), cx))
        .child(button("settings", text("common-settings"), cx))
        .child(button("account-profile", text("desktop-profile"), cx))
}
