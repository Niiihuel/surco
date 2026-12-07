//! Desktop dialogs, anchored Spotify popover menus, and secondary tools backed by engine state.

mod add_songs;
mod cover_menu;
mod cover_view;
mod crop;
mod equalizer;
mod handoff;
mod import;
mod onboarding;
mod playlist;
mod playlist_picker;
mod profile;
mod recognize;
mod replay;
mod replay_mobile;
mod replay_story;
mod rooms;
mod settings;
mod sheet;
mod track_menu;
pub(crate) mod wrapped;
pub(crate) use cover_view::remember_origin;
pub(super) use replay_mobile::entry as mobile_replay_entry;
pub(crate) use sheet::{render as sheet, SheetSize};
pub(crate) use track_menu::Flyout as TrackMenuSection;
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
    state::{Page, State, Updating},
    UiAction,
};

use super::{button, cover, menu, primary_button, text};
use crate::{host::SurcoApp, icons::glyph, theme::*};

type Cx<'a> = Context<'a, SurcoApp>;

pub(crate) fn render_page(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Option<Div> {
    Some(match app.bridge.state.page {
        Page::Settings | Page::SettingsPart(_) => settings::render(app, window, cx),
        Page::Equalizer => equalizer::render(&app.bridge.state, cx),
        Page::Recognize => recognize::render(app, cx),
        Page::Replay if super::mobile_layout() => replay_mobile::render(app, window, cx),
        Page::Replay => replay::render(app, cx),
        Page::Together => rooms::render(app, window, cx),
        Page::Patches => settings::notes(&app.bridge.state, cx),
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Overlay {
    MandatoryUpdate,
    Confirm,
    TrackMenu,
    Crop,
    Onboarding,
    Story,
    Share,
    Handoff,
    Import,
    LibraryCreate,
    PlaylistCreate,
    PlaylistEdit,
    Delete,
    Profile,
    Account,
    Output,
    Sleep,
    MobileQueue,
    Welcome,
    Invite,
    CoverMenu,
    CoverView,
    PlaylistPicker,
    AddSongs,
    Scrobble,
    SettingsChoice,
}

fn entrance_duration(motion: bool, popover: bool) -> Option<Duration> {
    motion.then_some(if popover {
        encore::MOTION_SHORTEST_2
    } else {
        encore::MOTION_FAST
    })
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
            .with_animation(
                id,
                Animation::new(duration).with_easing(entrance_opacity),
                |el, opacity| el.opacity(opacity),
            )
            .into_any_element(),
        None => card.into_any_element(),
    }
}

fn active_overlay(state: &State) -> Option<Overlay> {
    [
        (
            state
                .update
                .as_ref()
                .is_some_and(|release| release.mandatory),
            Overlay::MandatoryUpdate,
        ),
        (state.confirm.is_some(), Overlay::Confirm),
        (state.menu.is_some(), Overlay::TrackMenu),
        (state.cropping.is_some(), Overlay::Crop),
        (state.onboarding.is_some(), Overlay::Onboarding),
        (state.replay_story.is_some(), Overlay::Story),
        (state.sharing.is_some(), Overlay::Share),
        (state.handoff.is_some(), Overlay::Handoff),
        (state.scrobble_open.is_some(), Overlay::Scrobble),
        (
            state.settings_choice.is_some() && state.mobile,
            Overlay::SettingsChoice,
        ),
        (
            state.importing.is_some() || (state.import_run.is_some() && !state.import_hidden),
            Overlay::Import,
        ),
        (
            state.creating.is_some() && crate::ui::mobile_layout(),
            Overlay::PlaylistCreate,
        ),
        (
            state.create_menu_open && crate::ui::mobile_layout(),
            Overlay::LibraryCreate,
        ),
        (
            state.playlist_find.is_some() && crate::ui::mobile_layout(),
            Overlay::AddSongs,
        ),
        (state.playlist_edit.is_some(), Overlay::PlaylistEdit),
        (state.confirm_delete.is_some(), Overlay::Delete),
        // The photo sheet stands over the profile editor it was opened from.
        (state.cover_menu.is_some(), Overlay::CoverMenu),
        (state.cover_view.is_some(), Overlay::CoverView),
        (state.picking_playlist, Overlay::PlaylistPicker),
        (state.profile_draft.is_some(), Overlay::Profile),
        (state.account_open, Overlay::Account),
        (state.output_open || state.device_open, Overlay::Output),
        (state.sleep_open, Overlay::Sleep),
        (state.mobile && state.queue_open, Overlay::MobileQueue),
        (state.welcome, Overlay::Welcome),
        (state.room_invite && state.room.is_some(), Overlay::Invite),
    ]
    .into_iter()
    .find_map(|(shown, overlay)| shown.then_some(overlay))
}

fn overlay_dismiss(overlay: Overlay, state: &State) -> Option<&'static str> {
    match overlay {
        Overlay::Confirm => Some("confirm-cancel"),
        Overlay::Share => Some("share-close"),
        Overlay::Handoff => Some("handoff-close"),
        Overlay::Import => Some(if state.importing.is_some() {
            "import-cancel"
        } else {
            "import-hide"
        }),
        Overlay::Welcome => Some("welcome-close"),
        Overlay::Scrobble => Some("scrobble-dismiss"),
        Overlay::Invite => Some("room-invite-close"),
        Overlay::Story => Some("story-close:outside"),
        _ => None,
    }
}

pub(crate) fn render_overlay(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Option<Div> {
    let overlay =
        match active_overlay(&app.bridge.state) {
            Some(overlay) => overlay,
            None if app.bridge.state.import_hidden && app.bridge.state.import_run.is_some() => {
                let top = if crate::ui::mobile_layout() {
                    crate::safe_area().0 + 12.
                } else {
                    12.
                };
                return Some(div().absolute().right_3().top(px(top)).occlude().child(
                    primary_button("import-show", text("desktop-import-running"), cx),
                ));
            }
            None => return None,
        };

    // Anchored Spotify-style dropdown popover for top-right Account menu
    if overlay == Overlay::Account {
        return Some(render_account_popover(app, window, cx));
    }

    if overlay == Overlay::Output {
        return Some(render_output_popover(app, window, cx));
    }

    if overlay == Overlay::Sleep {
        return Some(render_sleep_popover(app, window, cx));
    }

    // The phone's choice for a setting: a bottom sheet of radio rows that closes on the pick.
    if overlay == Overlay::SettingsChoice {
        let choice = app.bridge.state.settings_choice.clone().unwrap_or_default();
        let body = settings::choice_sheet_body(&app.bridge.state, &choice, cx).unwrap_or_else(div);
        return Some(sheet::render(
            "settings-choice",
            body,
            Some("settings-choice-dismiss"),
            SheetSize::Content,
            app.bridge.state.motion,
            window,
            cx,
        ));
    }

    if overlay == Overlay::MobileQueue {
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .px_4()
                    .pb_3()
                    .flex_shrink_0()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(text("desktop-queue")),
            )
            .child(
                div()
                    .id("mobile-queue-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(super::right_panel::queue_body(app, cx)),
            );
        return Some(sheet::render(
            "mobile-queue",
            body,
            Some("queue-dismiss"),
            SheetSize::Peek(0.62),
            app.bridge.state.motion,
            window,
            cx,
        ));
    }

    // The phone's crop is a screen of its own, the desktop keeps the dialog.
    if overlay == Overlay::Crop && crate::ui::mobile_layout() {
        return Some(crop::screen(app, window, cx));
    }

    // The first run is a screen of its own, not a dialog over the home.
    if overlay == Overlay::Onboarding {
        return Some(onboarding::screen(app, window, cx));
    }

    // Your Replay story is a full-screen Instagram Stories–style experience (9:16 card on desktop).
    if overlay == Overlay::Story {
        return Some(if super::mobile_layout() {
            replay_mobile::story(app, window, cx)
        } else {
            replay_story::render(app, window, cx)
        });
    }

    if overlay == Overlay::Import && crate::ui::mobile_layout() {
        return Some(import::mobile_sheet(app, window, cx));
    }

    if overlay == Overlay::TrackMenu {
        return Some(track_menu::render(app, window, cx));
    }

    if overlay == Overlay::PlaylistCreate {
        return Some(playlist::create(app, window, cx));
    }

    if overlay == Overlay::LibraryCreate {
        let panel = super::sidebar::mobile_create_panel(app, cx);
        return Some(sheet::render(
            "library-create-sheet",
            panel,
            Some("create-menu-close"),
            SheetSize::Content,
            app.bridge.state.motion,
            window,
            cx,
        ));
    }

    if overlay == Overlay::Profile {
        return Some(profile::render(app, window, cx));
    }

    if overlay == Overlay::PlaylistEdit {
        return Some(playlist::edit(app, window, cx));
    }

    if overlay == Overlay::Delete {
        return Some(playlist::delete(app, window, cx));
    }

    if overlay == Overlay::AddSongs {
        return Some(add_songs::render(app, window, cx));
    }

    if overlay == Overlay::CoverMenu && app.bridge.state.cover_view.is_some() {
        return Some(cover_view::render_with_card(app, window, cx));
    }

    if overlay == Overlay::CoverMenu {
        return Some(cover_menu::render(app, window, cx));
    }

    if overlay == Overlay::CoverView {
        return Some(cover_view::render(app, window, cx));
    }

    if overlay == Overlay::PlaylistPicker {
        return Some(playlist_picker::render(app, window, cx));
    }

    let dismiss_id = overlay_dismiss(overlay, &app.bridge.state);

    let dialog = match overlay {
        Overlay::MandatoryUpdate => render_mandatory_update(&app.bridge.state, cx),
        Overlay::Confirm => crop::confirm(&app.bridge.state, cx),
        Overlay::Crop => crop::render(app, cx),
        Overlay::Onboarding | Overlay::Story => div(),
        Overlay::Share => crop::share(app, window, cx),
        Overlay::Handoff => handoff::render(app, window, cx),
        Overlay::Import => import::render(app, window, cx),
        Overlay::Welcome => column()
            .child(title(text("common-welcome-title")))
            .child(detail(text("common-welcome-detail")))
            .child(
                actions()
                    .child(button("welcome-close", text("common-close"), cx))
                    .child(primary_button(
                        "welcome-import",
                        text("common-welcome-import"),
                        cx,
                    )),
            ),
        Overlay::Invite => rooms::invite(&app.bridge.state, cx),
        Overlay::Scrobble => match app.bridge.state.scrobble_open {
            Some(service) => div().child(settings::scrobble_dialog(app, service, window, cx)),
            None => div(),
        },
        Overlay::Account
        | Overlay::Output
        | Overlay::Sleep
        | Overlay::MobileQueue
        | Overlay::TrackMenu
        | Overlay::Profile
        | Overlay::LibraryCreate
        | Overlay::PlaylistCreate
        | Overlay::PlaylistEdit
        | Overlay::Delete
        | Overlay::CoverMenu
        | Overlay::CoverView
        | Overlay::PlaylistPicker
        | Overlay::AddSongs
        | Overlay::SettingsChoice => unreachable!(),
    };

    if crate::ui::mobile_layout() && !matches!(overlay, Overlay::Crop) {
        let id = match overlay {
            Overlay::MandatoryUpdate => "mandatory-update-sheet",
            Overlay::Confirm => "confirm-sheet",
            Overlay::Share => "share-sheet",
            Overlay::Handoff => "handoff-sheet",
            Overlay::Welcome => "welcome-sheet",
            Overlay::Invite => "invite-sheet",
            Overlay::Scrobble => "scrobble-sheet",
            _ => unreachable!(),
        };
        return Some(sheet::render(
            id,
            div()
                .id(format!("{id}-body"))
                .min_h_0()
                .overflow_y_scroll()
                .px_5()
                .pb_5()
                .when(dismiss_id.is_some(), |d| d.pt_2())
                .when(dismiss_id.is_none(), |d| d.pt_5())
                .child(dialog),
            dismiss_id,
            SheetSize::Content,
            app.bridge.state.motion,
            window,
            cx,
        ));
    }

    let card = div()
        .id(format!("desktop-modal:{overlay:?}"))
        .w(px(if overlay == Overlay::Scrobble {
            420.0
        } else {
            520.0
        }))
        .max_w_full()
        .max_h(px(640.0))
        // Spotify's dialog: #282828, 8px corners, no border, a deep shadow.
        .rounded(px(encore::RADIUS_LG))
        .bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT))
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

/// A small panel over the page, closed by a press anywhere else. A desktop anchors it by the
/// control that opened it (`place`); a phone raises it from the bottom as a sheet, as Spotify's
/// mobile app does with all of these.
fn floating(
    app: &SurcoApp,
    id: &'static str,
    dismiss: &'static str,
    place: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
    content: impl IntoElement,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    if crate::ui::mobile_layout() {
        return sheet::render(
            id,
            content,
            Some(dismiss),
            SheetSize::Content,
            app.bridge.state.motion,
            window,
            cx,
        );
    }
    let surface = place(menu::surface().id(id).absolute()).child(content);
    let surface = surface
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let surface = fade_in(surface, format!("anim:{id}"), app.bridge.state.motion, true);
    div().absolute().inset_0().child(
        div()
            .id(SharedString::from(format!("{id}-backdrop")))
            // Occluded, or the press that dismisses also reaches the toggle beneath and reopens it.
            .occlude()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: dismiss.into() }, cx);
                }),
            )
            .child(surface),
    )
}

fn render_account_popover(app: &SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let items = div()
        .flex()
        .flex_col()
        .p(px(4.))
        .child(popover_item(
            "account-profile",
            "profile",
            text("desktop-profile"),
            cx,
        ))
        .child(popover_item(
            "settings",
            "settings",
            text("common-settings"),
            cx,
        ))
        .child(popover_item("replay", "replay", "Replay", cx))
        .child(div().my(px(4.)).h(px(1.)).bg(rgba(0xFFFFFF1A)))
        .child(popover_item(
            "account-handoff",
            "handoff",
            text("desktop-handoff"),
            cx,
        ))
        .child(popover_item(
            "together",
            "together",
            text("common-together"),
            cx,
        ))
        // The phone installs its updates from its store, so only the desktop has news of them.
        .when(!app.bridge.state.mobile, |d| {
            d.child(div().my(px(4.)).h(px(1.)).bg(rgba(0xFFFFFF1A)))
                .child(your_updates(app, cx))
        });
    floating(
        app,
        "account-popover",
        "account-dismiss",
        |s| s.top(px(58.)).right(px(14.)).w(px(280.)),
        items,
        window,
        cx,
    )
}

// Spotify's "Your Updates" section: Surco's own app updates, shown under the account menu.
fn your_updates(app: &SurcoApp, cx: &mut Cx<'_>) -> impl IntoElement {
    let body = if app.bridge.state.update.is_some() {
        update_card(app, cx)
    } else {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .pt_4()
            .child(glyph("check", 32., TEXT_PRIMARY))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(text("desktop-caught-up")),
            )
            .child(detail(text("desktop-caught-up-detail")).text_center())
    };
    // Capped, so a long changelog scrolls here instead of pushing the menu off the window.
    div()
        .id("account-updates")
        .max_h(px(320.))
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .gap_2()
        .px_3()
        .pt_3()
        .pb_4()
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(text("desktop-your-updates")),
        )
        .child(body)
}

// The pending release: its version, first notes, and the action matching the download state.
fn update_card(app: &SurcoApp, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let Some(release) = &state.update else {
        return div();
    };
    let card = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(ACCENT))
                .child(localized!(
                    "desktop-update-toast",
                    version = release.version.as_str()
                )),
        )
        .children(
            release
                .notes
                .iter()
                .take(3)
                .map(|note| settings::render_note(note, cx)),
        );
    let action = match &state.updating {
        Updating::Idle => update_actions(release.program.is_some(), &release.page, cx),
        Updating::Fetching(fraction) => div()
            .flex()
            .flex_col()
            .gap_2()
            .child(detail(text("desktop-downloading")))
            .child(meter(*fraction)),
        Updating::Ready => row().child(primary_button(
            "update-restart",
            text("desktop-restart-now"),
            cx,
        )),
        Updating::Failed(why) => div()
            .flex()
            .flex_col()
            .gap_2()
            .child(detail(localized!(
                "desktop-update-failed-why",
                why = why.as_str()
            )))
            .child(update_actions(release.program.is_some(), &release.page, cx)),
    };
    card.child(action)
}

fn update_actions(has_program: bool, page: &str, cx: &mut Cx<'_>) -> Div {
    let install = if has_program {
        primary_button("update-get", text("desktop-update"), cx)
    } else {
        settings::url_button("update-release", text("desktop-download"), page)
    };
    row().child(install).child(settings::url_button(
        "update-page",
        text("desktop-see-release"),
        page,
    ))
}

fn render_output_popover(app: &SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let dismiss = if app.bridge.state.device_open {
        "device-dismiss"
    } else {
        "setting:output-dismiss"
    };
    if app.bridge.state.mobile {
        let body = div()
            .p_4()
            .pt_0()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_3()
            .child(title(text("desktop-output-device")))
            .child(
                div()
                    .id("mobile-output-scroll")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(settings::outputs(&app.bridge.state, cx)),
            )
            .child(
                button("together", text("common-together"), cx).h(px(super::mobile::TOUCH_TARGET)),
            );
        return sheet::render(
            "mobile-output",
            body,
            Some(dismiss),
            SheetSize::Content,
            app.bridge.state.motion,
            window,
            cx,
        );
    }
    let body = div()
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
        );
    floating(
        app,
        "output-popover",
        dismiss,
        |s| s.bottom(px(80.)).right(px(16.)).w(px(340.)).max_h(px(460.)),
        body,
        window,
        cx,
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

fn render_sleep_popover(app: &SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    if app.bridge.state.mobile {
        let body = div()
            .px_4()
            .pb_2()
            .flex()
            .flex_col()
            .child(title(text("desktop-sleep")))
            .children(sleep_options().into_iter().map(|(id, label)| {
                localized_menu_item(id.to_owned(), label, cx).h(px(super::mobile::TOUCH_TARGET))
            }));
        return sheet::render(
            "mobile-sleep",
            body,
            Some("sleep-dismiss"),
            SheetSize::Content,
            app.bridge.state.motion,
            window,
            cx,
        );
    }
    let mut list = div().flex().flex_col().gap_0p5().p_1p5().child(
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
    floating(
        app,
        "sleep-popover",
        "sleep-dismiss",
        |s| s.bottom(px(80.)).right(px(140.)).w(px(230.)),
        list,
        window,
        cx,
    )
}

fn popover_item(
    id: &'static str,
    icon_name: &'static str,
    label: impl Into<SharedString>,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    menu::row(id)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(glyph(icon_name, 16., TEXT_SECONDARY))
        .child(label.into())
}

fn localized_menu_item(
    id: String,
    label: impl Into<SharedString>,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let action = id.clone();
    menu::row(SharedString::from(id))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(label.into())
}

fn column() -> Div {
    div().flex().flex_col().gap_3()
}

fn render_mandatory_update(state: &State, cx: &mut Cx<'_>) -> Div {
    let Some(release) = &state.update else {
        return column();
    };
    let version = release.version.as_str();
    let (about, primary, progress): (
        String,
        Option<(&'static str, &'static str, bool)>,
        Option<f32>,
    ) = match &state.updating {
        Updating::Idle if release.program.is_some() => (
            localized!("desktop-update-mandatory-install", version = version),
            Some(("update-get", text("desktop-update-now"), true)),
            None,
        ),
        Updating::Idle => (
            localized!("desktop-update-mandatory-download", version = version),
            Some(("update-get", text("desktop-download"), true)),
            None,
        ),
        Updating::Fetching(done) => (
            localized!("desktop-update-downloading-version", version = version),
            Some(("update-get", text("desktop-downloading"), false)),
            Some(done.clamp(0.0, 1.0)),
        ),
        Updating::Ready => (
            localized!("desktop-update-installed", version = version),
            Some(("update-restart", text("desktop-restart-now"), true)),
            None,
        ),
        Updating::Failed(why) => (
            localized!("desktop-update-failed-why", why = why.as_str()),
            Some(("update-get", text("common-retry"), true)),
            None,
        ),
    };
    let release_link = Button::new("update-page")
        .ghost()
        .small()
        .rounded_full()
        .font_weight(FontWeight::BOLD)
        .label(text("desktop-see-release"))
        .on_click({
            let url = release.page.clone();
            move |_, _, cx| cx.open_url(&url)
        });
    column()
        .gap_4()
        .child(title(text("desktop-update-mandatory")))
        .child(detail(about))
        .when_some(progress, |view, done| {
            view.child(meter(done)).child(detail(localized!(
                "common-percent",
                percent = format!("{:.0}", done * 100.0)
            )))
        })
        .child(
            actions()
                .child(release_link)
                .when_some(primary, |row, (id, label, enabled)| {
                    row.child(primary_button(id, label, cx).disabled(!enabled))
                }),
        )
}
fn row() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
fn actions() -> Div {
    row().justify_end()
}
fn title(label: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::BOLD)
        .text_xl()
        .child(label.into())
}
fn detail(label: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(rgb(TEXT_SECONDARY))
        .child(label.into())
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
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(rgb(ACCENT))
                .w(relative(fraction.clamp(0.0, 1.0))),
        )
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
        .child(slider_step(
            id,
            "down",
            "−",
            fraction(value - step),
            value <= min,
            cx,
        ))
        .child(div().min_w(px(64.0)).text_center().child(label.into()))
        .child(slider_step(
            id,
            "up",
            "+",
            fraction(value + step),
            value >= max,
            cx,
        ))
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
