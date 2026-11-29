//! Desktop dialogs, anchored Spotify popover menus, and secondary tools backed by engine state.

mod crop;
mod equalizer;
mod handoff;
mod import;
mod onboarding;
mod recognize;
mod replay;
mod rooms;
mod settings;
#[cfg(test)]
mod tests;

use std::time::Duration;

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        scroll::ScrollableElement,
        Disableable, Selectable, Sizable,
    },
    prelude::*,
    *,
};
use surco_engine::{
    i18n,
    state::{Page, State},
    UiAction,
};

use crate::{host::SurcoApp, icons::glyph, theme::*};
use super::{button, cover, primary_button, text};

type Cx<'a> = Context<'a, SurcoApp>;

pub(crate) fn render_page(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Option<Div> {
    Some(match app.bridge.state.page {
        Page::Settings | Page::SettingsPart(_) => settings::render(app, window, cx),
        Page::Equalizer => equalizer::render(&app.bridge.state, cx),
        Page::Recognize => recognize::render(app, cx),
        Page::Replay => replay::render(app, cx),
        Page::Together => rooms::render(app, window, cx),
        Page::Patches => settings::notes(&app.bridge.state, cx),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Overlay {
    Confirm,
    TrackMenu,
    Crop,
    Onboarding,
    Story,
    Share,
    Handoff,
    Import,
    Playlist,
    Profile,
    Account,
    Output,
    Sleep,
    Welcome,
    Invite,
}

fn active_overlay(state: &State) -> Option<Overlay> {
    [
        (state.confirm.is_some(), Overlay::Confirm),
        (state.menu.is_some(), Overlay::TrackMenu),
        (state.cropping.is_some(), Overlay::Crop),
        (state.onboarding.is_some(), Overlay::Onboarding),
        (state.replay_story.is_some(), Overlay::Story),
        (state.sharing.is_some(), Overlay::Share),
        (state.handoff.is_some(), Overlay::Handoff),
        (
            state.importing.is_some() || (state.import_run.is_some() && !state.import_hidden),
            Overlay::Import,
        ),
        (state.creating.is_some(), Overlay::Playlist),
        (state.profile_draft.is_some(), Overlay::Profile),
        (state.account_open, Overlay::Account),
        (state.output_open || state.device_open, Overlay::Output),
        (state.sleep_open, Overlay::Sleep),
        (state.welcome, Overlay::Welcome),
        (state.room_invite && state.room.is_some(), Overlay::Invite),
    ]
    .into_iter()
    .find_map(|(shown, overlay)| shown.then_some(overlay))
}

pub(crate) fn render_overlay(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Option<Div> {
    let overlay = match active_overlay(&app.bridge.state) {
        Some(overlay) => overlay,
        None if app.bridge.state.import_hidden && app.bridge.state.import_run.is_some() => {
            return Some(
                div()
                    .absolute()
                    .right_3()
                    .top_3()
                    .child(primary_button("import-show", text("desktop-import-running"), cx)),
            );
        }
        None => return None,
    };

    // Anchored Spotify-style dropdown popover for top-right Account menu
    if overlay == Overlay::Account {
        return Some(render_account_popover(app, cx));
    }

    // Anchored bottom-right popover for Audio Output / Connect Device
    if overlay == Overlay::Output {
        return Some(render_output_popover(app, cx));
    }

    // Anchored bottom-right popover for Sleep Timer
    if overlay == Overlay::Sleep {
        return Some(render_sleep_popover(app, cx));
    }

    // Cursor-anchored Spotify context menu for Track Options (`···` button)
    if overlay == Overlay::TrackMenu {
        return Some(render_track_menu_popover(app, window, cx));
    }

    let dismiss_id: Option<&'static str> = match overlay {
        Overlay::Confirm => Some("confirm-cancel"),
        Overlay::Share => Some("share-close"),
        Overlay::Handoff => Some("handoff-close"),
        Overlay::Playlist => Some("playlist-cancel"),
        Overlay::Profile => Some("profile-cancel"),
        Overlay::Welcome => Some("welcome-close"),
        Overlay::Invite => Some("room-invite-close"),
        Overlay::Story => Some("story-close:outside"),
        _ => None,
    };

    let dialog = match overlay {
        Overlay::Confirm => crop::confirm(&app.bridge.state, cx),
        Overlay::Crop => crop::render(app, cx),
        Overlay::Onboarding => onboarding::render(app, window, cx),
        Overlay::Story => replay::story(app, cx),
        Overlay::Share => crop::share(app, cx),
        Overlay::Handoff => handoff::render(app, window, cx),
        Overlay::Import => import::render(app, window, cx),
        Overlay::Playlist => import::playlist(app, window, cx),
        Overlay::Profile => {
            let name = app.bridge.state.profile_draft.clone().unwrap_or_default();
            column()
                .child(title(text("desktop-profile-details")))
                .child(input(app, "profile-name", &name, "desktop-profile-name", window, cx))
                .child(
                    actions()
                        .child(button("profile-cancel", text("common-cancel"), cx))
                        .child(primary_button("profile-save", text("desktop-save"), cx)),
                )
        }
        Overlay::Welcome => column()
            .child(title(text("common-welcome-title")))
            .child(detail(text("common-welcome-detail")))
            .child(
                actions()
                    .child(button("welcome-close", text("common-close"), cx))
                    .child(primary_button("welcome-import", text("common-welcome-import"), cx)),
            ),
        Overlay::Invite => rooms::invite(&app.bridge.state, cx),
        Overlay::Account | Overlay::Output | Overlay::Sleep | Overlay::TrackMenu => unreachable!(),
    };

    let card = div()
        .id(format!("desktop-modal:{overlay:?}"))
        .w(px(520.0))
        .max_w_full()
        .max_h(px(640.0))
        .rounded(px(PANEL_RADIUS))
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(BG_ELEVATED))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id(format!("desktop-modal-scroll:{overlay:?}"))
                .max_h(px(638.0))
                .overflow_y_scrollbar()
                .p_6()
                .child(dialog),
        )
        .with_animation(
            format!("anim:modal:{overlay:?}"),
            Animation::new(encore::MOTION_FAST).with_easing(ease_in_out),
            |el, delta| el.opacity(delta),
        );

    let mut backdrop = div()
        .id("desktop-modal-backdrop")
        .size_full()
        .occlude()
        .bg(rgba(0x000000A8))
        .flex()
        .items_center()
        .justify_center()
        .p_6();

    if let Some(dismiss) = dismiss_id {
        backdrop = backdrop.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: dismiss.into() }, cx);
            }),
        );
    }

    Some(div().absolute().inset_0().child(backdrop.child(card)))
}

fn render_account_popover(app: &SurcoApp, cx: &mut Cx<'_>) -> Div {
    let has_plays = !app.bridge.state.collection.plays.is_empty();

    let popover = div()
        .id("account-popover")
        .absolute()
        .top(px(58.))
        .right(px(14.))
        .w(px(212.))
        .p(px(4.))
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex()
        .flex_col()
        .child(popover_item("account-profile", "profile", text("desktop-profile"), cx))
        .child(popover_item("settings", "settings", text("common-settings"), cx))
        .when(has_plays, |d| d.child(popover_item("replay", "replay", "Replay", cx)))
        .child(div().my(px(4.)).h(px(1.)).bg(rgba(0xFFFFFF1A)))
        .child(popover_item("account-handoff", "handoff", text("desktop-handoff"), cx))
        .child(popover_item("together", "together", text("common-together"), cx))
        .with_animation(
            "anim:account-popover",
            Animation::new(Duration::from_millis(120)).with_easing(ease_in_out),
            |el, delta| el.opacity(delta),
        );

    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("account-backdrop")
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "account-dismiss".into() }, cx);
                    }),
                )
                .child(popover),
        )
}

fn render_output_popover(app: &SurcoApp, cx: &mut Cx<'_>) -> Div {
    let dismiss = if app.bridge.state.device_open {
        "device-dismiss"
    } else {
        "setting:output-dismiss"
    };

    let popover = div()
        .id("output-popover")
        .absolute()
        .bottom(px(80.))
        .right(px(16.))
        .w(px(340.))
        .max_h(px(460.))
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .border_1()
        .border_color(rgb(0x3A3A3A))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("output-popover-scroll")
                .max_h(px(456.))
                .overflow_y_scrollbar()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(settings::outputs(&app.bridge.state, cx))
                .child(
                    div()
                        .pt_2()
                        .border_t_1()
                        .border_color(rgb(0x3A3A3A))
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(button("together", text("common-together"), cx))
                        .child(button(dismiss, text("common-close"), cx)),
                ),
        )
        .with_animation(
            "anim:output-popover",
            Animation::new(Duration::from_millis(120)).with_easing(ease_in_out),
            |el, delta| el.opacity(delta),
        );

    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("output-backdrop")
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: dismiss.into() }, cx);
                    }),
                )
                .child(popover),
        )
}

fn render_sleep_popover(_app: &SurcoApp, cx: &mut Cx<'_>) -> Div {
    let options = [
        ("sleep:15", "15 min"),
        ("sleep:30", "30 min"),
        ("sleep:60", "60 min"),
        ("sleep:end", text("desktop-sleep-end")),
        ("sleep:off", text("desktop-sleep-off")),
    ];
    let mut list = div()
        .id("sleep-popover")
        .absolute()
        .bottom(px(80.))
        .right(px(140.))
        .w(px(230.))
        .p_1p5()
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .border_1()
        .border_color(rgb(0x3A3A3A))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(rgb(0x3A3A3A))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("desktop-sleep")),
        );
    for (id, label) in options {
        list = list.child(localized_menu_item(id.to_owned(), label, cx));
    }
    let popover = list.with_animation(
        "anim:sleep-popover",
        Animation::new(Duration::from_millis(120)).with_easing(ease_in_out),
        |el, delta| el.opacity(delta),
    );
    div().absolute().inset_0().child(
        div()
            .id("sleep-backdrop")
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "sleep-dismiss".into() }, cx);
                }),
            )
            .child(popover),
    )
}

fn render_track_menu_popover(app: &mut SurcoApp, window: &Window, cx: &mut Cx<'_>) -> Div {
    let vp = window.viewport_size();
    let vp_w = f32::from(vp.width);
    let vp_h = f32::from(vp.height);
    let menu_w = 256.0_f32;
    let menu_h = 360.0_f32;
    let (left, top) = if let Some(anchor) = app.menu_anchor {
        let x = (f32::from(anchor.x) - menu_w + 16.0).clamp(12.0, (vp_w - menu_w - 12.0).max(12.0));
        let y = (f32::from(anchor.y) + 8.0).clamp(12.0, (vp_h - menu_h - 84.0).max(12.0));
        (x, y)
    } else {
        ((vp_w - menu_w) * 0.5, (vp_h - menu_h) * 0.4)
    };

    let card = div()
        .id("track-menu-popover")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(menu_w))
        .max_h(px(420.))
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("track-menu-scroll")
                .max_h(px(416.))
                .overflow_y_scrollbar()
                .p(px(4.))
                .child(track_context_menu(app, cx)),
        )
        .with_animation(
            "anim:track-menu",
            Animation::new(Duration::from_millis(120)).with_easing(ease_in_out),
            |el, delta| el.opacity(delta),
        );

    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("track-menu-backdrop")
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "menu-close".into() }, cx);
                    }),
                )
                .child(card),
        )
}

fn popover_item(
    id: &'static str,
    icon_name: &'static str,
    label: impl Into<SharedString>,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    // Exact Spotify `.ir_KyIMxEuMV4M8MYqzA`: 40px height, 2px radius, 8px 12px padding,
    // #ffffffe6 rest -> #ffffff + #ffffff1a hover, 12px icon gap.
    div()
        .id(id)
        .w_full()
        .h(px(40.))
        .px_3()
        .rounded(px(encore::RADIUS_SM))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)).text_color(rgb(TEXT_PRIMARY)))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_3()
        .text_sm()
        .text_color(rgba(0xFFFFFFE6))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(glyph(icon_name, 16., TEXT_SECONDARY))
        .child(label.into())
}

fn localized_menu_item(id: String, label: impl Into<SharedString>, cx: &mut Cx<'_>) -> Stateful<Div> {
    let action = id.clone();
    div()
        .id(SharedString::from(id))
        .w_full()
        .h(px(40.))
        .px_3()
        .rounded(px(encore::RADIUS_SM))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)).text_color(rgb(TEXT_PRIMARY)))
        .cursor_pointer()
        .flex()
        .items_center()
        .text_sm()
        .text_color(rgba(0xFFFFFFE6))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(label.into())
}

fn icon_menu_item(
    id: String,
    icon_name: &'static str,
    icon_color: u32,
    label: impl Into<SharedString>,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let action = id.clone();
    div()
        .id(SharedString::from(id))
        .w_full()
        .h(px(40.))
        .px_3()
        .rounded(px(encore::RADIUS_SM))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)).text_color(rgb(TEXT_PRIMARY)))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_3()
        .text_sm()
        .text_color(rgba(0xFFFFFFE6))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(glyph(icon_name, 16., icon_color))
        .child(label.into())
}

fn track_context_menu(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let Some(row_id) = app.bridge.state.menu.clone() else {
        return div();
    };
    let track = app.bridge.state.track_at(&row_id).cloned();
    let liked = track.as_ref().is_some_and(|t| app.bridge.state.is_liked(&t.id));
    let saved = track.as_ref().is_some_and(|t| app.bridge.state.is_saved(&t.id));
    let has_album = track.as_ref().is_some_and(|t| t.album_id.is_some());
    let in_playlist = matches!(app.bridge.state.page, Page::Playlist(_));
    let playlists: Vec<(u64, String)> = app
        .bridge
        .state
        .collection
        .playlists
        .iter()
        .map(|p| (p.id, p.name.clone()))
        .collect();

    let sep = || div().my(px(4.)).h(px(1.)).bg(rgba(0xFFFFFF1A));

    let mut menu = column()
        .gap_0()
        .child(icon_menu_item(
            format!("do:add-new:{row_id}"),
            "plus",
            TEXT_SECONDARY,
            text("desktop-add-to-new-playlist"),
            cx,
        ))
        .child(icon_menu_item(
            format!("do:like:{row_id}"),
            if liked { "added-circle" } else { "heart-fill" },
            if liked { ACCENT } else { 0x9B8CFF },
            if liked { text("desktop-remove-like") } else { text("common-like") },
            cx,
        ))
        .child(icon_menu_item(
            format!("do:queue:{row_id}"),
            "queue",
            TEXT_SECONDARY,
            text("desktop-add-to-queue"),
            cx,
        ))
        .child(icon_menu_item(
            format!("do:next:{row_id}"),
            "next",
            TEXT_SECONDARY,
            text("desktop-play-next"),
            cx,
        ))
        .child(sep())
        .child(icon_menu_item(
            if saved { format!("do:unsave:{row_id}") } else { format!("do:save:{row_id}") },
            if saved { "downloaded" } else { "download-circle" },
            if saved { ACCENT } else { TEXT_SECONDARY },
            if saved { text("desktop-remove-download") } else { text("desktop-download-offline") },
            cx,
        ))
        .child(icon_menu_item(
            format!("do:artist:{row_id}"),
            "profile",
            TEXT_SECONDARY,
            text("desktop-go-to-artist"),
            cx,
        ))
        .when(has_album, |d| {
            d.child(icon_menu_item(
                format!("do:album:{row_id}"),
                "music",
                TEXT_SECONDARY,
                text("desktop-go-to-album"),
                cx,
            ))
        })
        .child(sep())
        .child(icon_menu_item(
            format!("do:share:{row_id}"),
            "share-2",
            TEXT_SECONDARY,
            text("common-share-song"),
            cx,
        ));

    if !playlists.is_empty() {
        menu = menu.child(sep());
        for (pl_id, pl_name) in playlists.into_iter().take(5) {
            menu = menu.child(icon_menu_item(
                format!("do:add-{pl_id}:{row_id}"),
                "plus",
                TEXT_SECONDARY,
                format!("{} · {pl_name}", text("desktop-add-to")),
                cx,
            ));
        }
    }
    if in_playlist {
        menu = menu.child(sep()).child(icon_menu_item(
            format!("do:remove:{row_id}"),
            "close",
            TEXT_SECONDARY,
            text("desktop-remove-from-playlist"),
            cx,
        ));
    }
    menu
}

fn column() -> Div {
    div().flex().flex_col().gap_3()
}
fn row() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
fn actions() -> Div {
    row().justify_end()
}
fn title(label: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::BOLD).text_xl().child(label.into())
}
fn detail(label: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(label.into())
}
fn section(label: impl Into<SharedString>) -> Div {
    column()
        .p_4()
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(BG_ELEVATED))
        .child(div().font_weight(FontWeight::BOLD).child(label.into()))
}

fn input(
    app: &mut SurcoApp,
    id: &str,
    value: &str,
    placeholder: &str,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Input {
    let entity = app.text_input(id, value, text(placeholder), window, cx);
    if app.bridge.state.focus.as_deref() == Some(id) {
        app.bridge.state.focus.take();
        entity.focus_handle(cx).focus(window, cx);
    }
    Input::new(&entity)
}

fn meter(fraction: f32) -> Div {
    div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(BG_HOVER))
        .child(div().h_full().rounded_full().bg(rgb(ACCENT)).w(relative(fraction.clamp(0.0, 1.0))))
}

fn slider_step(
    id: &str,
    direction: &str,
    label: &str,
    fraction: f32,
    disabled: bool,
    cx: &mut Cx<'_>,
) -> Button {
    let id = id.to_owned();
    Button::new(format!("{id}:{direction}"))
        .ghost()
        .small()
        .label(label.to_owned())
        .disabled(disabled)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(
                UiAction::SliderChanged {
                    id: id.clone(),
                    fraction: fraction.clamp(0.0, 1.0),
                    committed: true,
                },
                cx,
            )
        }))
}

fn adjust(
    id: &str,
    label: impl Into<SharedString>,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    cx: &mut Cx<'_>,
) -> Div {
    let fraction = |target: f32| (target - min) / (max - min);
    row()
        .child(slider_step(id, "down", "−", fraction(value - step), value <= min, cx))
        .child(div().min_w(px(64.0)).text_center().child(label.into()))
        .child(slider_step(id, "up", "+", fraction(value + step), value >= max, cx))
}

fn localization_args<A: Default>(
    _: impl FnOnce(i18n::Language, &str, Option<&A>) -> std::borrow::Cow<'static, str>,
) -> A {
    A::default()
}

macro_rules! localized {
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = localization_args(i18n::text);
        $(args.set(stringify!($name), $value);)+
        i18n::text(i18n::current(), $key, Some(&args)).into_owned()
    }};
}
use localized;
