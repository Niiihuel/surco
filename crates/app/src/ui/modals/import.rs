use surco_engine::state::ImportSource;

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    if let Some(link) = state.importing.clone() {
        let source = state.import_source;
        let unknown = state.import_unknown;
        return column().child(title(text("desktop-import-title")))
            .child(detail(text("desktop-import-detail")))
            .child(row().children(ImportSource::ALL.into_iter().map(|choice|
                button(format!("import-source:{}", choice.slug()), choice.name(), cx).selected(choice == source))))
            .child(input(app, "import-link", &link, "desktop-import-link-placeholder", window, cx))
            .when(unknown, |view| view.child(detail(text("desktop-import-unknown-detail"))))
            .child(actions().child(button("import-cancel", text("common-cancel"), cx))
                .child(primary_button("import-go", text("common-import"), cx).disabled(link.trim().is_empty())));
    }
    let Some((_, error)) = &state.import_run else { return column() };
    if let Some(error) = error {
        return column().child(title(text("desktop-import-failed"))).child(detail(error.clone()))
            .child(actions().child(button("import-hide", text("common-close"), cx))
                .child(primary_button("import-retry", text("common-retry"), cx)));
    }
    column().child(title(text("desktop-import-running")))
        .when_some(state.import_progress, |view, (done, of)| {
            view.child(meter(done as f32 / of.max(1) as f32))
                .child(detail(localized!("desktop-import-searching", done = done, of = of)))
        })
        .when(state.import_progress.is_none(), |view| view.child(detail(text("desktop-import-reading"))))
        .child(detail(text("desktop-import-wait")))
        .child(actions().child(button("import-hide", text("desktop-import-hide"), cx)))
}

pub(super) fn playlist(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(draft) = app.bridge.state.creating.clone() else { return column() };
    column().child(title(text("common-create-playlist")))
        .child(input(app, "playlist-name", &draft.name, "common-title", window, cx))
        .when_some(draft.first, |view, track| view.child(detail(localized!("desktop-playlist-starts-with", title = track.title))))
        .child(row().child(button("playlist-kind:normal", text("desktop-playlist-normal"), cx).selected(!draft.collaborative))
            .child(button("playlist-kind:collaborative", text("desktop-playlist-collaborative"), cx).selected(draft.collaborative)))
        .child(detail(text(if draft.collaborative { "desktop-playlist-collaborative-detail" } else { "desktop-playlist-normal-detail" })))
        .child(actions().child(button("playlist-cancel", text("common-cancel"), cx))
            .child(primary_button("playlist-create", text("desktop-create"), cx)))
}
