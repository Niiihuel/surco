//! Spotify-grade desktop Settings page with real pill switches, segmented selectors,
//! audio output management, scrobbling accounts, updates, and storage controls.

use surco_engine::{
    scrobble::Service,
    sponsorblock::CATEGORIES,
    state::{Language, LibraryView, Quality, SettingsPart, Sort, Updating, CROSSFADE_MAX},
    update::Note,
};

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let part = match app.bridge.state.page {
        Page::SettingsPart(part) => Some(part),
        _ => None,
    };

    let mut tabs = row().gap_1p5().child(pill_tab("settings", text("common-all"), part.is_none(), cx));
    for item in SettingsPart::ALL {
        tabs = tabs.child(pill_tab(
            format!("settings-part:{}", item.slug()),
            part_label(item),
            part == Some(item),
            cx,
        ));
    }

    let mut page = div()
        .w_full()
        .max_w(px(860.))
        .mx_auto()
        .pb_10()
        .flex()
        .flex_col()
        .gap_6()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_size(px(32.)).font_weight(FontWeight::EXTRA_BOLD).child(text("common-settings")))
                .child(tabs),
        );

    for item in SettingsPart::ALL
        .into_iter()
        .filter(|item| part.is_none_or(|part| part == *item))
    {
        let state = &app.bridge.state;
        let settings = state.settings;
        page = page.child(match item {
            SettingsPart::Playback => settings_section(part_label(item))
                .child(toggle_row("setting:autoplay", "desktop-autoplay", "desktop-autoplay-detail", settings.autoplay, cx))
                .child(toggle_row("setting:skip-silence", "common-skip-silence", "common-skip-silence-detail", settings.skip_silence, cx))
                .child(sponsorblock_controls(settings.sponsorblock, cx))
                .child(
                    setting_row(
                        text("desktop-crossfade"),
                        text("desktop-crossfade-detail"),
                        adjust(
                            "setting:crossfade",
                            if settings.crossfade == 0.0 {
                                text("desktop-crossfade-off").into()
                            } else {
                                format!("{:.0} s", settings.crossfade)
                            },
                            settings.crossfade,
                            0.0,
                            CROSSFADE_MAX,
                            1.0,
                            cx,
                        ),
                    ),
                ),
            SettingsPart::Audio => settings_section(part_label(item))
                .child(setting_row(
                    text("common-settings-streaming"),
                    text("desktop-quality-footer"),
                    row().gap_1().children(Quality::ALL.into_iter().map(|(quality, key, label)| {
                        pill_tab(format!("setting:quality:{key}"), label.text(), settings.quality == quality, cx)
                    })),
                ))
                .child(toggle_row("setting:normalize", "desktop-normalize", "desktop-normalize-detail", settings.normalize, cx))
                .child(toggle_row("setting:mono", "desktop-mono", "desktop-mono-detail", settings.mono, cx))
                .child(setting_row(
                    text("common-equalizer"),
                    text("common-settings-audio-about"),
                    button("equalizer", text("common-equalizer"), cx),
                )),
            SettingsPart::Devices => column()
                .gap_4()
                .child(settings_section(text("desktop-audio-output")).child(outputs(state, cx)))
                .child(
                    settings_section(text("desktop-handoff"))
                        .child(detail(text("desktop-handoff-about")))
                        .child(
                            row()
                                .child(primary_button("account-handoff", text("desktop-handoff"), cx))
                                .child(button("together", text("common-together"), cx)),
                        ),
                ),
            SettingsPart::Display => settings_section(part_label(item))
                .child(setting_row(
                    text("common-language"),
                    text("common-language-detail"),
                    row().gap_1().children(Language::ALL.into_iter().map(|language| {
                        pill_tab(
                            format!("setting:language:{}", language.tag()),
                            language.name(),
                            settings.language.unwrap_or_else(Language::system) == language,
                            cx,
                        )
                    })),
                ))
                .child(toggle_row("setting:motion", "desktop-reduce-motion", "desktop-reduce-motion-detail", settings.reduce_motion, cx))
                .child(toggle_row("setting:clips", "desktop-clips", "desktop-clips-detail", settings.clips, cx))
                .child(toggle_row("setting:library-panel", "desktop-show-library-setting", "desktop-show-library-detail", state.library_open, cx))
                .child(toggle_row("setting:player-panel", "desktop-now-playing", "desktop-show-now-playing-detail", state.panel_open, cx))
                .child(setting_row(
                    text("common-onboarding-genres"),
                    text("common-onboarding-genres-detail"),
                    button("onboarding-taste", text("common-onboarding-genres"), cx),
                )),
            SettingsPart::Library => settings_section(part_label(item))
                .child(setting_row(
                    text("desktop-sort"),
                    text("desktop-sort-by"),
                    row().gap_1().children(
                        [(Sort::Added, "added"), (Sort::Alphabetical, "alphabetical"), (Sort::Creator, "creator")]
                            .into_iter()
                            .map(|(sort, id)| pill_tab(format!("library-sort:{id}"), sort.label(), settings.library_sort == sort, cx)),
                    ),
                ))
                .child(setting_row(
                    text("desktop-view"),
                    text("desktop-view-as"),
                    row().gap_1().children(
                        [(LibraryView::Compact, "compact"), (LibraryView::List, "list"), (LibraryView::Grid, "grid")]
                            .into_iter()
                            .map(|(view, id)| {
                                pill_tab(
                                    format!("library-view:{id}"),
                                    text(&format!("desktop-view-{id}")),
                                    settings.library_view == view,
                                    cx,
                                )
                            }),
                    ),
                ))
                .child(setting_row(
                    text("common-import"),
                    text("desktop-import-hint"),
                    primary_button("import-open", text("desktop-import-settings"), cx),
                )),
            SettingsPart::Connected => scrobbling(app, window, cx),
            SettingsPart::About => updates(state, cx),
            SettingsPart::Storage => {
                let size = state.saved_bytes as f64 / (1024.0 * 1024.0);
                settings_section(part_label(item))
                    .child(setting_row(
                        text("common-downloads"),
                        format!("{size:.1} MiB"),
                        button("downloads-clear", text("desktop-delete-downloads"), cx).disabled(state.saved.is_empty()),
                    ))
                    .child(setting_row(
                        text("desktop-clear-recent"),
                        text("desktop-clear-recent-settings-detail"),
                        button("recent-clear", text("desktop-clear-recent"), cx).disabled(state.collection.recent.is_empty()),
                    ))
            }
        });
    }
    page
}

fn settings_section(heading: impl Into<SharedString>) -> Div {
    div()
        .p_5()
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(BG_ELEVATED))
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .pb_2()
                .border_b_1()
                .border_color(rgb(BORDER))
                .text_base()
                .font_weight(FontWeight::BOLD)
                .child(heading.into()),
        )
}

fn setting_row(
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(TEXT_PRIMARY)).child(label.into()))
                .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(description.into())),
        )
        .child(div().flex_shrink_0().child(control))
}

fn spotify_switch(id: &'static str, enabled: bool, cx: &mut Cx<'_>) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(44.))
        .h(px(24.))
        .p(px(3.))
        .rounded_full()
        .bg(if enabled { rgb(ACCENT) } else { rgb(0x535353) })
        .hover(|s| s.bg(if enabled { rgb(ACCENT_HOVER) } else { rgb(0x686868) }))
        .cursor_pointer()
        .flex()
        .items_center()
        .when(enabled, |d| d.justify_end())
        .when(!enabled, |d| d.justify_start())
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(div().size(px(18.)).rounded_full().bg(rgb(TEXT_PRIMARY)).shadow_sm())
}

fn pill_tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_full()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .bg(if selected { rgb(TEXT_PRIMARY) } else { rgb(BG_CONTROL) })
        .text_color(if selected { rgb(BG_CANVAS) } else { rgb(TEXT_PRIMARY) })
        .hover(|s| s.bg(if selected { rgb(0xEAEAEA) } else { rgb(BG_HOVER) }))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(label.into())
}

fn part_label(part: SettingsPart) -> &'static str {
    text(&format!("common-settings-{}", part.slug()))
}

fn toggle_row(
    id: &'static str,
    label: &str,
    explanation: &str,
    enabled: bool,
    cx: &mut Cx<'_>,
) -> Div {
    setting_row(text(label), text(explanation), spotify_switch(id, enabled, cx))
}

fn sponsorblock_controls(mask: u8, cx: &mut Cx<'_>) -> Div {
    column()
        .gap_2()
        .child(toggle_row("setting:sponsorblock", "common-sponsorblock-title", "common-sponsorblock-detail", mask != 0, cx))
        .when(mask != 0, |view| {
            view.child(row().gap_1p5().children(CATEGORIES.into_iter().enumerate().map(|(bit, (key, label))| {
                let selected = mask & (1 << bit) != 0;
                pill_tab(format!("setting:sponsorblock:{key}"), text(label), selected, cx)
            })))
        })
}

pub(super) fn outputs(state: &State, cx: &mut Cx<'_>) -> Div {
    let mut list = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(detail(text("desktop-output-device-detail")))
                .child(button("setting:outputs-refresh", text("desktop-refresh-outputs"), cx).disabled(state.outputs_loading)),
        );

    if state.outputs_loading {
        list = list.child(detail(text("desktop-outputs-searching")));
    }
    if let Some(error) = &state.outputs_error {
        list = list.child(detail(localized!("desktop-outputs-error", error = error.as_str())));
    }
    if let Some(note) = &state.output_notice {
        list = list.child(detail(note.clone()));
    }
    if state.outputs.is_empty() && !state.outputs_loading && state.outputs_error.is_none() {
        list = list.child(detail(text("desktop-outputs-none")));
    }

    let mut choices = div().flex().flex_col().gap_1().child(output_row(
        "setting:output:",
        text("desktop-system-output"),
        state.output.is_none(),
        cx,
    ));
    for device in &state.outputs {
        let label = if device.is_default {
            localized!("desktop-output-default", name = device.name.as_str())
        } else {
            device.name.clone()
        };
        let selected = state.output.as_deref() == Some(device.id.as_str());
        choices = choices.child(output_row(
            format!("setting:output:{}", device.id),
            label,
            selected,
            cx,
        ));
    }
    list.child(choices)
}

fn output_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    div()
        .id(id)
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(CONTROL_RADIUS))
        .when(selected, |d| d.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .text_sm()
        .text_color(if selected { rgb(ACCENT) } else { rgb(TEXT_PRIMARY) })
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(label.into())
        .when(selected, |d| d.child(div().text_xs().font_weight(FontWeight::BOLD).child("●")))
}

fn scrobbling(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let lastfm = state.scrobbling.lastfm.as_ref().map(|a| (a.user.clone(), a.waiting.len()));
    let listenbrainz = state.scrobbling.listenbrainz.as_ref().map(|a| (a.user.clone(), a.waiting.len()));
    let form = state.scrobble_form.clone();
    let mut view = settings_section(text("common-scrobble")).child(detail(text("common-scrobble-footer")));
    for (service, name, id, account, help, fields) in [
        (
            Service::LastFm,
            "Last.fm",
            "lastfm",
            lastfm,
            "common-scrobble-lastfm-detail",
            vec![
                ("scrobble-key", form.key.as_str(), "common-scrobble-key", false),
                ("scrobble-secret", form.secret.as_str(), "common-scrobble-secret", true),
                ("scrobble-user", form.user.as_str(), "common-scrobble-user", false),
                ("scrobble-password", form.password.as_str(), "common-scrobble-password", true),
            ],
        ),
        (
            Service::ListenBrainz,
            "ListenBrainz",
            "listenbrainz",
            listenbrainz,
            "common-scrobble-listenbrainz-detail",
            vec![("scrobble-token", form.token.as_str(), "common-scrobble-token", true)],
        ),
    ] {
        let mut card = div()
            .p_4()
            .rounded(px(CONTROL_RADIUS))
            .bg(rgb(BG_SURFACE))
            .flex()
            .flex_col()
            .gap_2p5()
            .child(div().font_weight(FontWeight::BOLD).child(name))
            .child(detail(text(help)));
        if let Some((user, count)) = account {
            let status = if count == 0 {
                localized!("common-scrobble-signed", user = user)
            } else {
                localized!("common-scrobble-signed-waiting", user = user, count = count)
            };
            card = card
                .child(div().text_sm().text_color(rgb(ACCENT)).child(status))
                .child(row().child(button(format!("scrobble:{id}-out"), text("common-scrobble-sign-out"), cx)));
        } else {
            let missing = fields.iter().any(|(_, value, _, _)| value.trim().is_empty());
            for (field, value, label, secret) in fields {
                let entity = app.text_input(field, value, text(label), window, cx);
                if secret {
                    entity.update(cx, |state, cx| state.set_masked(true, window, cx));
                }
                card = card.child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text(label))).child(Input::new(&entity));
            }
            card = card.child(
                row().child(
                    primary_button(
                        format!("scrobble:{id}"),
                        text(if form.busy == Some(service) {
                            "common-scrobble-connecting"
                        } else {
                            "common-scrobble-connect"
                        }),
                        cx,
                    )
                    .disabled(missing || form.busy.is_some()),
                ),
            );
        }
        view = view.child(card);
    }
    view.children(form.error.map(|error| detail(format!("{}: {error}", text("common-scrobble-failed")))))
}

fn updates(state: &State, cx: &mut Cx<'_>) -> Div {
    let mut view = settings_section(part_label(SettingsPart::About))
        .child(setting_row(
            format!("Surco {}", env!("CARGO_PKG_VERSION")),
            text("desktop-licenses-detail"),
            button("patches", text("common-patches"), cx),
        ));
    let Some(release) = &state.update else { return view };
    view = view
        .child(div().font_weight(FontWeight::BOLD).text_color(rgb(ACCENT)).child(localized!("desktop-update-toast", version = release.version.as_str())))
        .children(release.notes.iter().map(|note| render_note(note, cx)));
    match &state.updating {
        Updating::Idle => {}
        Updating::Fetching(fraction) => {
            return view.child(detail(text("desktop-downloading"))).child(meter(*fraction));
        }
        Updating::Ready => {
            return view
                .child(detail(localized!("desktop-update-ready", version = release.version.as_str())))
                .child(row().child(primary_button("update-restart", text("desktop-restart-now"), cx)));
        }
        Updating::Failed(error) => {
            view = view.child(detail(localized!("desktop-update-failed-why", why = error.as_str())));
        }
    }
    let install = match &release.program {
        Some(_) => primary_button("update-get", text("desktop-update"), cx),
        None => url_button("update-release", text("desktop-download"), &release.page),
    };
    view.child(row().child(install).child(url_button("update-page", text("desktop-see-release"), &release.page)))
}

pub(super) fn notes(state: &State, cx: &mut Cx<'_>) -> Div {
    let mut page = div()
        .w_full()
        .max_w(px(860.))
        .mx_auto()
        .flex()
        .flex_col()
        .gap_4()
        .child(title(text("common-patches")))
        .child(detail(text("common-patches-detail")));
    match &state.patches {
        Some(Ok(patches)) => {
            for patch in patches {
                page = page.child(
                    settings_section(format!("{} · {}", patch.version, patch.date))
                        .children(patch.notes.iter().map(|note| render_note(note, cx))),
                );
            }
            page
        }
        Some(Err(error)) => page
            .child(detail(error.clone()))
            .child(button("patches-retry", text("common-retry"), cx)),
        None => page.child(detail(text("desktop-update-moment"))),
    }
}

fn render_note(note: &Note, _cx: &mut Cx<'_>) -> Div {
    match note {
        Note::Text(text) => detail(text.clone()),
        Note::Picture(url) => row().child(url_button(url, text("desktop-see-release"), url)),
        Note::Video(url) => row().child(url_button(url, text("common-watch-video"), url)),
    }
}

fn url_button(id: &str, label: &str, url: &str) -> Button {
    let url = url.to_owned();
    Button::new(id.to_owned())
        .small()
        .ghost()
        .label(label.to_owned())
        .on_click(move |_, _, cx| cx.open_url(&url))
}
