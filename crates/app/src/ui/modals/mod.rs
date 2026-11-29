//! Desktop dialogs and secondary tools backed by engine state.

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

use gpui_kit::{component::{button::{Button, ButtonVariants}, input::Input, Disableable, Selectable, Sizable}, prelude::*, *};
use surco_engine::{i18n, state::{Page, State}, UiAction};

use crate::{host::SurcoApp, theme::*};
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
    Confirm, Crop, Onboarding, Story, Share, Handoff, Import, Playlist, Profile, Account, Output, Welcome, Invite,
}

fn active_overlay(state: &State) -> Option<Overlay> {
    [
        (state.confirm.is_some(), Overlay::Confirm),
        (state.cropping.is_some(), Overlay::Crop),
        (state.onboarding.is_some(), Overlay::Onboarding),
        (state.replay_story.is_some(), Overlay::Story),
        (state.sharing.is_some(), Overlay::Share),
        (state.handoff.is_some(), Overlay::Handoff),
        (state.importing.is_some() || (state.import_run.is_some() && !state.import_hidden), Overlay::Import),
        (state.creating.is_some(), Overlay::Playlist),
        (state.profile_draft.is_some(), Overlay::Profile),
        (state.account_open, Overlay::Account),
        (state.output_open || state.device_open, Overlay::Output),
        (state.welcome, Overlay::Welcome),
        (state.room_invite && state.room.is_some(), Overlay::Invite),
    ].into_iter().find_map(|(shown, overlay)| shown.then_some(overlay))
}

pub(crate) fn render_overlay(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Option<Div> {
    let overlay = match active_overlay(&app.bridge.state) {
        Some(overlay) => overlay,
        None if app.bridge.state.import_hidden && app.bridge.state.import_run.is_some() => {
            return Some(div().absolute().right_3().top_3().child(primary_button("import-show", text("desktop-import-running"), cx)));
        }
        None => return None,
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
            column().child(title(text("desktop-profile-details")))
                .child(input(app, "profile-name", &name, "desktop-profile-name", window, cx))
                .child(actions().child(button("profile-cancel", text("common-cancel"), cx))
                    .child(primary_button("profile-save", text("desktop-save"), cx)))
        }
        Overlay::Account => column().child(title(app.bridge.state.profile.shown().to_owned()))
            .child(button("account-profile", text("desktop-profile"), cx))
            .child(button("settings", text("common-settings"), cx))
            .child(button("account-handoff", text("desktop-handoff"), cx))
            .child(button("together", text("common-together"), cx))
            .child(button("account-dismiss", text("common-close"), cx)),
        Overlay::Output => column().child(settings::outputs(&app.bridge.state, cx))
            .child(actions().child(button(if app.bridge.state.device_open { "device-dismiss" } else { "setting:output-dismiss" }, text("common-close"), cx))),
        Overlay::Welcome => column().child(title(text("common-welcome-title")))
            .child(detail(text("common-welcome-detail")))
            .child(actions().child(button("welcome-close", text("common-close"), cx))
                .child(primary_button("welcome-import", text("common-welcome-import"), cx))),
        Overlay::Invite => rooms::invite(&app.bridge.state, cx),
    };
    Some(div().absolute().inset_0().child(div().id("desktop-modal-backdrop").size_full().occlude()
        .bg(rgba(0x000000aa)).flex().items_center().justify_center().p_4()
        .child(div().id(format!("desktop-modal:{overlay:?}")).w_full().max_w(px(570.0))
            .max_h_full().overflow_y_scroll().rounded(px(PANEL_RADIUS)).border_1()
            .border_color(rgb(BORDER)).bg(rgb(BG_SURFACE)).shadow_lg().p_6().child(dialog))))
}

fn column() -> Div { div().flex().flex_col().gap_3() }
fn row() -> Div { div().flex().items_center().flex_wrap().gap_2() }
fn actions() -> Div { row().justify_end() }
fn title(label: impl Into<SharedString>) -> Div { div().font_family(DISPLAY_FONT).text_xl().child(label.into()) }
fn detail(label: impl Into<SharedString>) -> Div { div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(label.into()) }
fn section(label: impl Into<SharedString>) -> Div {
    column().p_4().rounded(px(PANEL_RADIUS)).bg(rgb(BG_ELEVATED))
        .child(div().font_weight(FontWeight::BOLD).child(label.into()))
}

fn input(app: &mut SurcoApp, id: &str, value: &str, placeholder: &str, window: &mut Window, cx: &mut Cx<'_>) -> Input {
    let entity = app.text_input(id, value, text(placeholder), window, cx);
    if app.bridge.state.focus.as_deref() == Some(id) {
        app.bridge.state.focus.take();
        entity.focus_handle(cx).focus(window, cx);
    }
    Input::new(&entity)
}

fn meter(fraction: f32) -> Div {
    div().w_full().h(px(6.0)).rounded_full().overflow_hidden().bg(rgb(BG_HOVER))
        .child(div().h_full().rounded_full().bg(rgb(ACCENT)).w(relative(fraction.clamp(0.0, 1.0))))
}

fn slider_step(id: &str, direction: &str, label: &str, fraction: f32, disabled: bool, cx: &mut Cx<'_>) -> Button {
    let id = id.to_owned();
    Button::new(format!("{id}:{direction}")).ghost().small().label(label.to_owned()).disabled(disabled)
        .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::SliderChanged {
            id: id.clone(), fraction: fraction.clamp(0.0, 1.0), committed: true,
        }, cx)))
}

fn adjust(id: &str, label: impl Into<SharedString>, value: f32, min: f32, max: f32, step: f32, cx: &mut Cx<'_>) -> Div {
    let fraction = |target: f32| (target - min) / (max - min);
    row().child(slider_step(id, "down", "−", fraction(value - step), value <= min, cx))
        .child(div().min_w(px(64.0)).text_center().child(label.into()))
        .child(slider_step(id, "up", "+", fraction(value + step), value >= max, cx))
}

// Infer the argument type from the engine's public i18n API without a separate dependency.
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
