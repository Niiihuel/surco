use surco_engine::{scrobble::Service, sponsorblock::CATEGORIES, state::{Language, LibraryView, Quality, SettingsPart, Sort, Updating, CROSSFADE_MAX}, update::Note};

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let part = match app.bridge.state.page { Page::SettingsPart(part) => Some(part), _ => None };
    let mut tabs = row().child(button("settings", text("common-all"), cx).selected(part.is_none()));
    for item in SettingsPart::ALL {
        tabs = tabs.child(button(format!("settings-part:{}", item.slug()), part_label(item), cx).selected(part == Some(item)));
    }
    let mut page = column().child(title(text("common-settings"))).child(tabs);
    for item in SettingsPart::ALL.into_iter().filter(|item| part.is_none_or(|part| part == *item)) {
        let state = &app.bridge.state;
        let settings = state.settings;
        page = page.child(match item {
            SettingsPart::Playback => section(part_label(item))
                .child(toggle("setting:autoplay", "desktop-autoplay", "desktop-autoplay-detail", settings.autoplay, cx))
                .child(toggle("setting:skip-silence", "common-skip-silence", "common-skip-silence-detail", settings.skip_silence, cx))
                .child(sponsorblock_controls(settings.sponsorblock, cx))
                .child(row().child(text("desktop-crossfade")).child(adjust("setting:crossfade",
                    if settings.crossfade == 0.0 { text("desktop-crossfade-off").into() } else { format!("{:.0} s", settings.crossfade) },
                    settings.crossfade, 0.0, CROSSFADE_MAX, 1.0, cx)))
                .child(detail(text("desktop-crossfade-detail"))),
            SettingsPart::Audio => section(part_label(item)).child(row().children(Quality::ALL.into_iter().map(|(quality, key, label)|
                    button(format!("setting:quality:{key}"), label.text(), cx).selected(settings.quality == quality))))
                .child(detail(text("desktop-quality-footer")))
                .child(toggle("setting:normalize", "desktop-normalize", "desktop-normalize-detail", settings.normalize, cx))
                .child(toggle("setting:mono", "desktop-mono", "desktop-mono-detail", settings.mono, cx))
                .child(row().child(button("equalizer", text("common-equalizer"), cx))),
            SettingsPart::Devices => column().child(outputs(state, cx)).child(section(text("desktop-handoff"))
                .child(detail(text("desktop-handoff-about")))
                .child(row().child(button("account-handoff", text("desktop-handoff"), cx)).child(button("together", text("common-together"), cx)))),
            SettingsPart::Display => section(part_label(item))
                .child(row().child(text("common-language")).children(Language::ALL.into_iter().map(|language|
                    button(format!("setting:language:{}", language.tag()), language.name(), cx)
                        .selected(settings.language.unwrap_or_else(Language::system) == language))))
                .child(toggle("setting:motion", "desktop-reduce-motion", "desktop-reduce-motion-detail", settings.reduce_motion, cx))
                .child(toggle("setting:clips", "desktop-clips", "desktop-clips-detail", settings.clips, cx))
                .child(toggle("setting:library-panel", "desktop-show-library-setting", "desktop-show-library-detail", state.library_open, cx))
                .child(toggle("setting:player-panel", "desktop-now-playing", "desktop-show-now-playing-detail", state.panel_open, cx)),
            SettingsPart::Library => section(part_label(item))
                .child(row().child(text("desktop-sort")).children([(Sort::Added, "added"), (Sort::Alphabetical, "alphabetical"), (Sort::Creator, "creator")]
                    .into_iter().map(|(sort, id)| button(format!("library-sort:{id}"), sort.label(), cx).selected(settings.library_sort == sort))))
                .child(row().child(text("desktop-view")).children([(LibraryView::Compact, "compact"), (LibraryView::List, "list"), (LibraryView::Grid, "grid")]
                    .into_iter().map(|(view, id)| button(format!("library-view:{id}"), text(&format!("desktop-view-{id}")), cx).selected(settings.library_view == view))))
                .child(row().child(button("import-open", text("desktop-import-settings"), cx))),
            SettingsPart::Connected => scrobbling(app, window, cx),
            SettingsPart::About => updates(state, cx),
            SettingsPart::Storage => {
                let size = state.saved_bytes as f64 / (1024.0 * 1024.0);
                section(part_label(item)).child(row().child(text("common-downloads")).child(detail(format!("{size:.1} MiB"))))
                    .child(row().child(button("downloads-clear", text("desktop-delete-downloads"), cx).disabled(state.saved.is_empty())))
                    .child(row().child(button("recent-clear", text("desktop-clear-recent"), cx).disabled(state.collection.recent.is_empty())))
                    .child(detail(text("desktop-clear-recent-settings-detail")))
            }
        });
    }
    page
}

fn part_label(part: SettingsPart) -> &'static str { text(&format!("common-settings-{}", part.slug())) }

fn toggle(id: &str, label: &str, explanation: &str, enabled: bool, cx: &mut Cx<'_>) -> Div {
    row().justify_between().child(column().gap_1().flex_1().child(text(label)).child(detail(text(explanation))))
        .child(button(id.to_owned(), text(if enabled { "common-on" } else { "common-off" }), cx).selected(enabled))
}

fn sponsorblock_controls(mask: u8, cx: &mut Cx<'_>) -> Div {
    column().child(toggle("setting:sponsorblock", "common-sponsorblock-title", "common-sponsorblock-detail", mask != 0, cx))
        .when(mask != 0, |view| view.child(row().children(CATEGORIES.into_iter().enumerate().map(|(bit, (key, label))| {
            let selected = mask & (1 << bit) != 0;
            button(format!("setting:sponsorblock:{key}"), text(label), cx).selected(selected)
        }))))
}

pub(super) fn outputs(state: &State, cx: &mut Cx<'_>) -> Div {
    let mut view = section(text("desktop-audio-output")).child(detail(text("desktop-output-device-detail")))
        .child(row().child(button("setting:outputs-refresh", text("desktop-refresh-outputs"), cx).disabled(state.outputs_loading)));
    if state.outputs_loading { view = view.child(detail(text("desktop-outputs-searching"))); }
    if let Some(error) = &state.outputs_error { view = view.child(detail(localized!("desktop-outputs-error", error = error.as_str()))); }
    if let Some(note) = &state.output_notice { view = view.child(detail(note.clone())); }
    if state.outputs.is_empty() && !state.outputs_loading && state.outputs_error.is_none() {
        view = view.child(detail(text("desktop-outputs-none")));
    }
    view.child(row().child(button("setting:output:", text("desktop-system-output"), cx).selected(state.output.is_none()))
        .children(state.outputs.iter().map(|device| {
            let label = if device.is_default { localized!("desktop-output-default", name = device.name.as_str()) } else { device.name.clone() };
            button(format!("setting:output:{}", device.id), label, cx).selected(state.output.as_deref() == Some(device.id.as_str()))
        })))
}

fn scrobbling(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let lastfm = state.scrobbling.lastfm.as_ref().map(|a| (a.user.clone(), a.waiting.len()));
    let listenbrainz = state.scrobbling.listenbrainz.as_ref().map(|a| (a.user.clone(), a.waiting.len()));
    let form = state.scrobble_form.clone();
    let mut view = section(text("common-scrobble")).child(detail(text("common-scrobble-footer")));
    for (service, name, id, account, help, fields) in [
        (Service::LastFm, "Last.fm", "lastfm", lastfm, "common-scrobble-lastfm-detail", vec![
            ("scrobble-key", form.key.as_str(), "common-scrobble-key", false), ("scrobble-secret", form.secret.as_str(), "common-scrobble-secret", true),
            ("scrobble-user", form.user.as_str(), "common-scrobble-user", false), ("scrobble-password", form.password.as_str(), "common-scrobble-password", true),
        ]),
        (Service::ListenBrainz, "ListenBrainz", "listenbrainz", listenbrainz, "common-scrobble-listenbrainz-detail",
            vec![("scrobble-token", form.token.as_str(), "common-scrobble-token", true)]),
    ] {
        let mut card = column().child(div().font_weight(FontWeight::BOLD).child(name)).child(detail(text(help)));
        if let Some((user, count)) = account {
            let status = if count == 0 { localized!("common-scrobble-signed", user = user) }
                else { localized!("common-scrobble-signed-waiting", user = user, count = count) };
            card = card.child(detail(status)).child(row().child(button(format!("scrobble:{id}-out"), text("common-scrobble-sign-out"), cx)));
        } else {
            let missing = fields.iter().any(|(_, value, _, _)| value.trim().is_empty());
            for (field, value, label, secret) in fields {
                let entity = app.text_input(field, value, text(label), window, cx);
                if secret {
                    entity.update(cx, |state, cx| state.set_masked(true, window, cx));
                }
                card = card.child(detail(text(label))).child(Input::new(&entity));
            }
            card = card.child(row().child(primary_button(format!("scrobble:{id}"),
                text(if form.busy == Some(service) { "common-scrobble-connecting" } else { "common-scrobble-connect" }), cx)
                .disabled(missing || form.busy.is_some())));
        }
        view = view.child(card);
    }
    view.children(form.error.map(|error| detail(format!("{}: {error}", text("common-scrobble-failed")))))
}

fn updates(state: &State, cx: &mut Cx<'_>) -> Div {
    let mut view = section(part_label(SettingsPart::About))
        .child(detail(format!("{} {}", text("desktop-version"), env!("CARGO_PKG_VERSION"))))
        .child(row().child(button("patches", text("common-patches"), cx)))
        .child(detail(text("desktop-licenses-detail")));
    let Some(release) = &state.update else { return view };
    view = view.child(div().font_weight(FontWeight::BOLD).child(localized!("desktop-update-toast", version = release.version.as_str())))
        .children(release.notes.iter().map(|note| render_note(note, cx)));
    match &state.updating {
        Updating::Idle => {}
        Updating::Fetching(fraction) => return view.child(detail(text("desktop-downloading"))).child(meter(*fraction)),
        Updating::Ready => return view.child(detail(localized!("desktop-update-ready", version = release.version.as_str())))
            .child(row().child(button("update-restart", text("desktop-restart-now"), cx))),
        Updating::Failed(error) => view = view.child(detail(localized!("desktop-update-failed-why", why = error.as_str()))),
    }
    let install = match &release.program {
        Some(_) => primary_button("update-get", text("desktop-update"), cx),
        None => url_button("update-release", text("desktop-download"), &release.page),
    };
    view.child(row().child(install).child(url_button("update-page", text("desktop-see-release"), &release.page)))
}

pub(super) fn notes(state: &State, cx: &mut Cx<'_>) -> Div {
    let mut page = column().child(title(text("common-patches"))).child(detail(text("common-patches-detail")));
    match &state.patches {
        Some(Ok(patches)) => {
            for patch in patches {
                page = page.child(section(format!("{} · {}", patch.version, patch.date))
                    .children(patch.notes.iter().map(|note| render_note(note, cx))));
            }
            page
        }
        Some(Err(error)) => page.child(detail(error.clone())).child(button("patches-retry", text("common-retry"), cx)),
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
    Button::new(id.to_owned()).small().ghost().label(label.to_owned())
        .on_click(move |_, _, cx| cx.open_url(&url))
}
