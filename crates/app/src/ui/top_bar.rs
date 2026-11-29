use gpui_kit::{
    component::{
        input::{Input, InputEvent, InputState},
        Selectable,
    },
    prelude::*,
    *,
};
use surco_engine::{state::Page, UiAction};

use crate::host::SurcoApp;
use crate::theme::{ACCENT, BG_ELEVATED, CONTROL_RADIUS, TEXT_PRIMARY};

use super::{button, text, Disableable};

pub(crate) fn search_input(window: &mut Window, cx: &mut Context<SurcoApp>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(text("native-search-placeholder")))
}

pub(crate) fn subscribe_search(
    search: &Entity<InputState>,
    cx: &mut Context<SurcoApp>,
) -> Subscription {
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
    let has_query = !state.query.is_empty();
    let news_count = state.news_count();
    let news_label = if news_count > 0 {
        format!("{} ({news_count})", text("desktop-news"))
    } else {
        text("desktop-news").to_owned()
    };
    let import_progress = state.import_hidden.then_some(state.import_progress).flatten();
    let room_live = state.room.is_some();

    div()
        .h(px(56.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .child(button("back", "‹", cx).disabled(!state.can_go_back()))
        .child(button("forward", "›", cx).disabled(!state.can_go_forward()))
        .child(
            button("home", text("desktop-home"), cx)
                .selected(state.at_home() && matches!(state.page, Page::Search)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .max_w(px(520.))
                .flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().min_w_0().child(Input::new(&app.search)))
                .when(has_query, |d| d.child(button("search-clear", "×", cx)))
                .child(button("browse", "Browse", cx).selected(matches!(state.page, Page::Browse)))
                .child(
                    button("recognize", "Mic", cx)
                        .selected(matches!(state.page, Page::Recognize)),
                ),
        )
        .child(div().flex_1())
        .when_some(import_progress, |d, (done, of)| {
            d.child(
                div()
                    .px_2()
                    .py_0p5()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .text_color(rgb(ACCENT))
                    .child(button("import-show", format!("Importing {done}/{of}"), cx)),
            )
        })
        .child(
            button("together", if room_live { "Room ●" } else { "Rooms" }, cx)
                .selected(matches!(state.page, Page::Together)),
        )
        .child(button("account-handoff", "LAN", cx))
        .child(button("news", news_label, cx).selected(matches!(state.page, Page::News)))
        .child(
            button("settings", text("common-settings"), cx)
                .selected(matches!(state.page, Page::Settings | Page::SettingsPart(_))),
        )
        .child(
            div()
                .text_color(rgb(TEXT_PRIMARY))
                .child(
                    button("account-profile", state.profile.shown().to_owned(), cx)
                        .selected(matches!(state.page, Page::Profile)),
                ),
        )
}
