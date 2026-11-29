use gpui_kit::{
    component::{
        input::{Input, InputEvent, InputState},
        Placement,
    },
    prelude::*,
    *,
};
use surco_engine::{state::Page, UiAction};

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn_at};
use crate::theme::{
    encore, ACCENT_AVATAR, BG_CANVAS, BG_ELEVATED, BG_HOVER, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

use super::text;

pub(crate) fn search_input(window: &mut Window, cx: &mut Context<SurcoApp>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(text("common-search-placeholder")))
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

pub(super) fn render(app: &mut SurcoApp, window: &Window, cx: &mut Context<SurcoApp>) -> Div {
    let can_back = app.bridge.state.can_go_back();
    let can_forward = app.bridge.state.can_go_forward();
    let at_home = app.bridge.state.at_home() && matches!(app.bridge.state.page, Page::Search);
    let at_browse = matches!(app.bridge.state.page, Page::Browse);
    let at_recognize = matches!(app.bridge.state.page, Page::Recognize);
    let at_news = matches!(app.bridge.state.page, Page::News);
    let has_query = !app.bridge.state.query.is_empty();
    let search_focused = app.search.focus_handle(cx).is_focused(window);
    let news_count = app.bridge.state.news_count();
    let initial = app.bridge.state.profile.initial();
    let avatar_key = app.bridge.state.profile.picture.clone();
    let avatar_img = app.cover(avatar_key.as_deref());
    let import_progress = app
        .bridge
        .state
        .import_hidden
        .then_some(app.bridge.state.import_progress)
        .flatten();

    let left = div()
        .w(px(140.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_1()
        .child(icon_btn_at("back", "chevron-left", text("common-back"), Placement::Bottom, 16., 32., false, !can_back, cx))
        .child(icon_btn_at("forward", "chevron-right", text("desktop-forward"), Placement::Bottom, 16., 32., false, !can_forward, cx));

    // Exact Spotify Global Nav Home button: 48x48 circle (`--encore-control-size-base: 48px`),
    // `#1f1f1f` base -> `#2a2a2a` hover, NO bottom dot.
    let home_circle = div()
        .size(px(encore::CONTROL_BASE))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
        .hover(|s| s.bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT)))
        .flex()
        .items_center()
        .justify_center()
        .child(icon_btn_at(
            "home",
            if at_home { "home-fill" } else { "home" },
            text("desktop-home"),
            Placement::Bottom,
            20.,
            encore::CONTROL_BASE,
            at_home,
            false,
            cx,
        ));

    // Exact Spotify Global Nav Search Pill (`.xLC8OrWuExkkvVyzV00Y` & `.RYFwfQTMR9mVodv10kWY`):
    // - 48px tall, border-radius: 500px, max-w 474px
    // - Rest: bg #1f1f1f, NO border
    // - Hover: bg #2a2a2a, subtle 1px #ffffff1a border
    // - Focus: bg #2a2a2a, crisp 2px #ffffff border
    let search_pill = div()
        .group("global-search-pill")
        .flex_1()
        .max_w(px(474.))
        .h(px(encore::CONTROL_BASE))
        .rounded_full()
        .bg(if search_focused {
            rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT)
        } else {
            rgb(encore::BACKGROUND_ELEVATED_BASE)
        })
        .when(search_focused, |d| d.border_2().border_color(rgb(TEXT_PRIMARY)))
        .when(!search_focused, |d| {
            d.border_1()
                .border_color(rgba(0x00000000))
                .hover(|s| {
                    s.bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT))
                        .border_color(rgba(encore::BACKGROUND_TINTED_BASE))
                })
        })
        .px_3p5()
        .flex()
        .items_center()
        .gap_2p5()
        .child(glyph(
            "search",
            20.,
            if search_focused { TEXT_PRIMARY } else { TEXT_SECONDARY },
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&app.search).appearance(false)),
        )
        .when(has_query, |d| {
            d.child(icon_btn_at(
                "search-clear",
                "close",
                text("desktop-close-search"),
                Placement::Bottom,
                15.,
                28.,
                false,
                false,
                cx,
            ))
        })
        .child(div().w(px(1.)).h(px(24.)).bg(rgb(TEXT_MUTED)))
        .child(icon_btn_at(
            "browse",
            if at_browse { "browse-fill" } else { "browse" },
            text("desktop-browse"),
            Placement::Bottom,
            19.,
            32.,
            at_browse,
            false,
            cx,
        ))
        .child(icon_btn_at(
            "recognize",
            "listen",
            text("common-search"),
            Placement::Bottom,
            17.,
            30.,
            at_recognize,
            false,
            cx,
        ));

    let center = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .child(home_circle)
        .child(search_pill);

    let bell = div()
        .relative()
        .child(icon_btn_at(
            "news",
            if at_news { "bell-fill" } else { "bell" },
            text("desktop-news"),
            Placement::Bottom,
            17.,
            34.,
            at_news,
            false,
            cx,
        ))
        .when(news_count > 0, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(6.))
                    .right(px(6.))
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(ACCENT_AVATAR)),
            )
        });

    let avatar_tip = app.bridge.state.profile.shown().to_owned();
    let avatar = crate::icons::with_tooltip(
        div()
            .id("account")
            .size(px(40.))
            .rounded_full()
            .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
            .hover(|s| s.bg(rgb(BG_HOVER)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "account".into() }, cx);
            }))
            .child(
                div()
                    .size(px(30.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(rgb(ACCENT_AVATAR))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if let Some(photo) = avatar_img {
                        img(photo).size_full().object_fit(ObjectFit::Cover).into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(BG_CANVAS))
                            .child(initial)
                            .into_any_element()
                    }),
            ),
        avatar_tip,
    );

    let right = div()
        .w(px(140.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap_2()
        .when_some(import_progress, |d, (done, of)| {
            d.child(
                div()
                    .id("import-show")
                    .px_2p5()
                    .py_1()
                    .rounded_full()
                    .bg(rgb(BG_ELEVATED))
                    .hover(|s| s.bg(rgb(BG_HOVER)))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "import-show".into() }, cx);
                    }))
                    .child(format!("{done}/{of}")),
            )
        })
        .child(bell)
        .child(avatar);

    div()
        .h(px(encore::TOP_BAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .px_3()
        .gap_3()
        .child(left)
        .child(center)
        .child(right)
}
