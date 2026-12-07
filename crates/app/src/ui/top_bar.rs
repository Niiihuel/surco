use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        Icon, Placement, Sizable,
    },
    prelude::*,
    *,
};
use surco_engine::{state::Page, UiAction};

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn_at, with_tooltip};
use crate::theme::{
    encore, ACCENT, ACCENT_AVATAR, BG_CANVAS, BG_ELEVATED, BG_HOVER, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

use super::{menu, text};

mod recent;

pub(crate) fn is_search_shortcut(key: &Keystroke) -> bool {
    (key.modifiers.control || key.modifiers.platform) && matches!(key.key.as_str(), "k" | "l")
}

pub(crate) fn search_input(window: &mut Window, cx: &mut Context<SurcoApp>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(text("common-search-placeholder")))
}

pub(crate) fn subscribe_search(
    search: &Entity<InputState>,
    window: &Window,
    cx: &mut Context<SurcoApp>,
) -> Subscription {
    cx.subscribe_in(search, window, |app, input, event, window, cx| {
        let id = "search".to_owned();
        let value = input.read(cx).value().to_string();
        let action = match event {
            InputEvent::Change => UiAction::InputChanged { id, value },
            InputEvent::PressEnter { .. } => {
                if crate::ui::mobile_layout() {
                    app.dismiss_keyboard(window, cx);
                }
                UiAction::Submitted { id, value }
            }
            _ => return,
        };
        app.dispatch(action, cx);
    })
}

/// Linear blend of two `0xRRGGBB` colours, used for CSS-style transitions driven by hover progress.
// Header glyph sizes calibrated to Spotify's drawn ink (logical px, trimmed bounds).
const BELL_ICON: f32 = 15.;
const FRIENDS_ICON: f32 = 17.5;
const RECOGNIZE_ICON: f32 = 17.;
// The 24px browse glyph's ink sits 1px inside its box, so 13px padding gives a 14px gap each side.
const BROWSE_GAP: f32 = 13.;

fn mix(from: u32, to: u32, t: f32) -> u32 {
    let t = t.clamp(0., 1.);
    let channel = |shift: u32| {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        (a + (b - a) * t).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

pub(super) fn render(
    app: &mut SurcoApp,
    window: &Window,
    unobstructed: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let can_back = app.bridge.state.can_go_back();
    let can_forward = app.bridge.state.can_go_forward();
    let at_home = app.bridge.state.at_home() && matches!(app.bridge.state.page, Page::Search);
    let at_browse = matches!(app.bridge.state.page, Page::Browse);
    let at_recognize = matches!(app.bridge.state.page, Page::Recognize);
    let at_news = matches!(app.bridge.state.page, Page::News);
    let activity_open = app.bridge.state.panel_open && app.bridge.state.activity_open;
    let has_query = !app.bridge.state.query.is_empty();
    let search_focus = app.search.focus_handle(cx);
    let search_focused = search_focus.is_focused(window);
    let search_icon_focus = search_focus.clone();
    let viewport = window.viewport_size();
    let compact = viewport.width < px(840.);
    // Spotify caps the dropdown at 398px, or 590px on tall windows.
    let panel_max = if viewport.height >= px(1200.) {
        px(590.)
    } else {
        px(398.)
    };
    let recent = recent::render(
        app,
        search_focused && unobstructed,
        (viewport.height - px(112.)).clamp(px(0.), panel_max),
        cx,
    );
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

    let menu_button = Button::new("top-bar-menu")
        .ghost()
        .small()
        .rounded_full()
        .size(px(32.))
        .p_0()
        .icon(
            Icon::empty()
                .path("surco/more.svg")
                .size(px(16.))
                .text_color(rgb(TEXT_SECONDARY)),
        )
        .accessibility_label("Surco");
    let options = [
        ("settings", "common-settings"),
        ("import-open", "common-import"),
    ]
    .into_iter()
    .map(|(id, label)| {
        menu::Item::new(text(label), move |app, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        })
    })
    .collect();
    let menu = menu::dropdown(
        "top-bar-menu",
        menu_button,
        176.,
        options,
        Some(("Surco", Placement::Bottom)),
        cx,
    );

    let left = div()
        .w(px(if compact { 104. } else { 184. }))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_1()
        .child(menu)
        .child(icon_btn_at(
            "back",
            "chevron-left",
            text("common-back"),
            Placement::Bottom,
            16.,
            32.,
            false,
            !can_back,
            cx,
        ))
        .child(icon_btn_at(
            "forward",
            "chevron-right",
            text("desktop-forward"),
            Placement::Bottom,
            16.,
            32.,
            false,
            !can_forward,
            cx,
        ));

    // Spotify Encore `legacy-button` primary icon-only medium: 48px circle `#1f1f1f`, hover
    // `#2a2a2a` with scale 1.04 (`--encore-button-hover-scale`), pressed `#191919` at scale 1.
    // GPUI has no transform, so the circle grows around its centre through absolute bounds.
    let now = std::time::Instant::now();
    let nav_home = app.card_hover_progress("nav-home", now);
    let scale = if app.bridge.state.settings.reduce_motion {
        0.
    } else {
        nav_home
    };
    let grow = encore::CONTROL_BASE * 0.04 * scale;
    let home_circle = div()
        .relative()
        .size(px(encore::CONTROL_BASE))
        .flex_shrink_0()
        .child(with_tooltip(
            div()
                .id("home")
                .absolute()
                .top(px(-grow / 2.))
                .left(px(-grow / 2.))
                .size(px(encore::CONTROL_BASE + grow))
                .rounded_full()
                .bg(rgb(mix(
                    encore::BACKGROUND_ELEVATED_BASE,
                    encore::BACKGROUND_ELEVATED_HIGHLIGHT,
                    nav_home,
                )))
                .active(|s| s.bg(rgb(encore::BACKGROUND_ELEVATED_PRESS)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .on_hover(cx.listener(|app, entered: &bool, _, cx| {
                    app.set_card_hover("nav-home", *entered, cx);
                }))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "home".into() }, cx);
                }))
                .child(glyph(
                    if at_home { "home-fill" } else { "home" },
                    24. * (1. + 0.04 * scale),
                    if at_home {
                        TEXT_PRIMARY
                    } else {
                        mix(TEXT_SECONDARY, TEXT_PRIMARY, nav_home)
                    },
                )),
            text("desktop-home"),
        ));

    // Spotify Global Nav search pill (`.xLC8OrWuExkkvVyzV00Y` / `.RYFwfQTMR9mVodv10kWY`): 48px
    // tall, fully rounded. Rest `#1f1f1f`; hover `#2a2a2a` + inset 1px `#ffffff1a`; focus
    // `#2a2a2a` + inset 2px white. Hover progress drives the colour; focus is applied at once.
    let nav_search = app.card_hover_progress("nav-search", now);
    let lit = if search_focused { 1. } else { nav_search };
    let ring = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right_0()
        .rounded_full();
    let ring = if search_focused {
        ring.border_2().border_color(rgb(TEXT_PRIMARY))
    } else {
        let alpha = (0x1A as f32 * nav_search).round() as u32;
        ring.border_1().border_color(rgba((0xFFFFFF << 8) | alpha))
    };
    let search_icon = div()
        .id("focus-global-search")
        .flex_shrink_0()
        .h_full()
        .px_3()
        .flex()
        .items_center()
        .cursor_text()
        .on_click(move |_, window, cx| search_icon_focus.focus(window, cx))
        .child(glyph("search", 24., mix(TEXT_SECONDARY, 0xFFFFFF, lit)));
    let clear_lit = app.card_hover_progress("nav-clear", now);
    let clear = with_tooltip(
        div()
            .id("search-clear")
            .h_full()
            .px_3()
            .flex()
            .items_center()
            .cursor_pointer()
            .on_hover(cx.listener(|app, entered: &bool, _, cx| {
                app.set_card_hover("nav-clear", *entered, cx);
            }))
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(
                    UiAction::Clicked {
                        id: "search-clear".into(),
                    },
                    cx,
                );
            }))
            .child(glyph(
                "close",
                24.,
                mix(TEXT_SECONDARY, TEXT_PRIMARY, clear_lit),
            )),
        text("desktop-close-search"),
    );
    // Keyboard hint: only while hovered with an empty query. Spotify places it inline after the
    // placeholder: an absolute overlay (no handlers, so input clicks pass through) whose invisible
    // placeholder copy reserves the text width, followed by the keycaps.
    let hint = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right_0()
        .pl(px(48.))
        .pr(px(64.))
        .flex()
        .items_center()
        .opacity(nav_search)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_base()
                .invisible()
                .child(text("common-search-placeholder")),
        )
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .pl_3()
                .children(["Ctrl", "L"].map(|key| {
                    div()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(TEXT_MUTED))
                        .mx(px(2.))
                        .px(px(6.))
                        .py(px(2.))
                        .text_base()
                        .line_height(relative(1.5))
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(key)
                })),
        );
    let browse_lit = app.card_hover_progress("nav-browse", now);
    let browse = with_tooltip(
        div()
            .id("browse")
            .h(px(24.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .pl(px(BROWSE_GAP))
            .pr(px(BROWSE_GAP))
            .border_l_1()
            .border_color(rgb(TEXT_MUTED))
            .cursor_pointer()
            .on_hover(cx.listener(|app, entered: &bool, _, cx| {
                app.set_card_hover("nav-browse", *entered, cx);
            }))
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(
                    UiAction::Clicked {
                        id: "browse".into(),
                    },
                    cx,
                );
            }))
            .child(glyph(
                if at_browse { "browse-fill" } else { "browse" },
                24.,
                if at_browse {
                    TEXT_PRIMARY
                } else {
                    mix(TEXT_SECONDARY, TEXT_PRIMARY, browse_lit)
                },
            )),
        text("desktop-browse"),
    );

    let search_pill = div()
        .id("search-pill")
        .relative()
        .w_full()
        .h(px(encore::CONTROL_BASE))
        .rounded_full()
        .bg(rgb(mix(
            encore::BACKGROUND_ELEVATED_BASE,
            encore::BACKGROUND_ELEVATED_HIGHLIGHT,
            lit,
        )))
        .flex()
        .items_center()
        .on_hover(cx.listener(|app, entered: &bool, _, cx| {
            app.set_card_hover("nav-search", *entered, cx);
        }))
        .child(search_icon)
        // Large inputs pad 12px themselves; Spotify starts the text 48px in, right after the icon.
        .child(
            div()
                .flex_1()
                .min_w_0()
                .ml(px(-12.))
                .child(Input::new(&app.search).appearance(false).large()),
        )
        .when(has_query, |d| d.child(clear))
        .when(!has_query && viewport.width >= px(820.), |d| d.child(hint))
        .child(browse)
        .child(ring);

    // Anchor the panel to the pill's actual flex width. Only the outer wrapper participates
    // in top-bar layout, while the inner bounds include both the pill and dropdown for dismissal.
    let search = div()
        .relative()
        .flex_1()
        .min_w_0()
        .max_w(px(474.))
        .h(px(encore::CONTROL_BASE))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .child(search_pill)
                .when_some(recent, |d, panel| {
                    d.on_mouse_down_out(move |_, window, cx| {
                        if search_focus.is_focused(window) {
                            window.blur(cx);
                        }
                    })
                    .child(deferred(div().pt_1().child(panel)))
                }),
        );

    let search_control = if compact && !search_focused {
        let focus = app.search.focus_handle(cx);
        with_tooltip(
            div()
                .id("open-compact-search")
                .size(px(encore::CONTROL_BASE))
                .flex_shrink_0()
                .rounded_full()
                .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
                .hover(|d| d.bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT)))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(move |_, window, cx| focus.focus(window, cx))
                .child(glyph("search", 24., TEXT_SECONDARY)),
            text("common-search"),
        )
        .into_any_element()
    } else {
        search.into_any_element()
    };
    let center = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .when(!compact, |d| d.justify_center())
        .gap_2()
        .child(home_circle)
        .child(search_control);

    let bell = div()
        .relative()
        .flex_shrink_0()
        .child(icon_btn_at(
            "news",
            if at_news { "bell-fill" } else { "bell" },
            text("desktop-news"),
            Placement::Bottom,
            BELL_ICON,
            32.,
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
            .size(px(encore::CONTROL_BASE))
            .flex_shrink_0()
            .rounded_full()
            .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
            .hover(|s| s.bg(rgb(BG_HOVER)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(
                    UiAction::Clicked {
                        id: "account".into(),
                    },
                    cx,
                );
            }))
            .child(
                div()
                    .size(px(32.))
                    .flex_shrink_0()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(rgb(ACCENT_AVATAR))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if let Some(photo) = avatar_img {
                        img(photo)
                            .size_full()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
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
    let avatar = div().relative().flex_shrink_0().child(avatar).when(
        app.bridge.state.update.is_some(),
        |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .right(px(0.))
                    .size(px(8.))
                    .rounded_full()
                    .bg(rgb(ACCENT)),
            )
        },
    );

    let right = div()
        .min_w(px(184.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap_2()
        .when_some(import_progress, |d, (done, of)| {
            d.child(
                div()
                    .id("import-show")
                    .min_w_0()
                    .overflow_hidden()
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
                        app.dispatch(
                            UiAction::Clicked {
                                id: "import-show".into(),
                            },
                            cx,
                        );
                    }))
                    .child(format!("{done}/{of}")),
            )
        })
        .child(bell)
        .child(icon_btn_at(
            "activity",
            "friends",
            text("desktop-activity"),
            Placement::Bottom,
            FRIENDS_ICON,
            32.,
            activity_open,
            false,
            cx,
        ))
        .child(icon_btn_at(
            "recognize",
            "listen",
            text("common-search"),
            Placement::Bottom,
            RECOGNIZE_ICON,
            32.,
            at_recognize,
            false,
            cx,
        ))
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

#[cfg(test)]
mod shortcut_tests {
    use super::is_search_shortcut;
    use gpui_kit::Keystroke;

    #[test]
    fn window_path_only_intercepts_search_chords() {
        let intercepts = |key| is_search_shortcut(&Keystroke::parse(key).unwrap());
        for key in ["ctrl-l", "ctrl-k", "cmd-l", "cmd-k"] {
            assert!(
                intercepts(key),
                "{key} should reach search at the window level"
            );
        }
        for key in [
            "alt-left",
            "alt-right",
            "space",
            "escape",
            "ctrl-left",
            "l",
            "k",
        ] {
            assert!(
                !intercepts(key),
                "{key} should stay on the normal element path"
            );
        }
    }
}
