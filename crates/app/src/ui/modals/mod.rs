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
mod track_menu;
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

fn entrance_duration(motion: bool, popover: bool) -> Option<Duration> {
    motion.then_some(if popover { encore::MOTION_SHORTEST_2 } else { encore::MOTION_FAST })
}

// Encore's (0, 0, .2, 1) curve: invert x to sample opacity at elapsed time.
fn entrance_opacity(time: f32) -> f32 {
    if time <= 0. || time >= 1. {
        return time.clamp(0., 1.);
    }
    let [_, _, x2, _] = encore::MOTION_DECELERATE;
    let (mut low, mut high) = (0., 1.);
    for _ in 0..16 {
        let t = (low + high) * 0.5;
        let x = t * t * (3. * x2 * (1. - t) + t);
        if x < time {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) * 0.5;
    t * t * (3. - 2. * t)
}

fn fade_in(
    card: Stateful<Div>,
    id: impl Into<ElementId>,
    motion: bool,
    popover: bool,
) -> AnyElement {
    match entrance_duration(motion, popover) {
        Some(duration) => card
            .with_animation(id, Animation::new(duration).with_easing(entrance_opacity), |el, opacity| {
                el.opacity(opacity)
            })
            .into_any_element(),
        None => card.into_any_element(),
    }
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

    if overlay == Overlay::TrackMenu {
        return Some(track_menu::render(app, window, cx));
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
        );
    let card = fade_in(
        card,
        format!("anim:modal:{overlay:?}"),
        app.bridge.state.motion,
        false,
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
        .child(popover_item("together", "together", text("common-together"), cx));
    let popover = fade_in(popover, "anim:account-popover", app.bridge.state.motion, true);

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
        );
    let popover = fade_in(popover, "anim:output-popover", app.bridge.state.motion, true);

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

fn sleep_options() -> [(&'static str, &'static str); 5] {
    [
        ("sleep:15", "15 min"),
        ("sleep:30", "30 min"),
        ("sleep:60", "60 min"),
        ("sleep:end", text("desktop-sleep-end")),
        ("sleep:off", text("desktop-sleep-off")),
    ]
}

fn render_sleep_popover(app: &SurcoApp, cx: &mut Cx<'_>) -> Div {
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
    for (id, label) in sleep_options() {
        list = list.child(localized_menu_item(id.to_owned(), label, cx));
    }
    let popover = fade_in(list, "anim:sleep-popover", app.bridge.state.motion, true);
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

pub(crate) fn localization_args<A: Default>(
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
pub(crate) use localized;
