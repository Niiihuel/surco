use surco_engine::state::ImportSource;

use crate::ui::mobile_layout;

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    if let Some(link) = state.importing.clone() {
        let source = state.import_source;
        let unknown = state.import_unknown;
        if mobile_layout() {
            let empty = link.trim().is_empty();
            let chips = row().children(ImportSource::ALL.into_iter().map(|choice| {
                let id = format!("import-source:{}", choice.slug());
                let (bg, fg) = if choice == source { (TEXT_PRIMARY, BG_SURFACE) } else { (0x2A2A2A, TEXT_PRIMARY) };
                let action = id.clone();
                div().id(id).h(px(32.)).px_3().rounded_full().flex().items_center().cursor_pointer()
                    .bg(rgb(bg)).text_sm().text_color(rgb(fg)).child(choice.name())
                    .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: action.clone() }, cx)))
            }));
            let field = div().flex().items_center().h(px(48.)).pl_3().pr_1().rounded(px(8.)).bg(rgb(0x2A2A2A))
                .child(div().flex_1().min_w_0().child(input(app, "import-link", &link, "desktop-import-link-placeholder", window, cx).appearance(false)))
                .child(div().id("import-paste").h(px(40.)).px_3().rounded_full().flex().items_center().cursor_pointer()
                    .font_weight(FontWeight::BOLD).text_sm().text_color(rgb(TEXT_PRIMARY)).child(text("mobile-paste"))
                    .on_click(cx.listener(|app, _, _, cx| app.dispatch(UiAction::PasteRequested { id: "import-link".into() }, cx))));
            let go = div().id("import-go").mt_1().h(px(48.)).w_full().rounded_full().flex().items_center().justify_center()
                .bg(rgb(ACCENT)).text_color(rgb(0x000000)).font_weight(FontWeight::BOLD).text_size(px(16.)).child(text("common-import"));
            let go = if empty { go.opacity(0.4) } else {
                go.cursor_pointer().on_click(cx.listener(|app, _, window, cx| {
                    app.root_focus.focus(window, cx);
                    app.dispatch(UiAction::Clicked { id: "import-go".into() }, cx);
                }))
            };
            return column().gap_4()
                .child(div().font_weight(FontWeight::BOLD).text_size(px(22.)).child(text("desktop-import-title")))
                .child(detail(text("desktop-import-detail")))
                .child(chips)
                .child(field)
                .when(unknown, |view| view.child(div().text_size(px(13.)).text_color(rgb(0xF15E6C)).child(text("desktop-import-unknown-detail"))))
                .child(go);
        }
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
    if mobile_layout() {
        if let Some(error) = error {
            return column().gap_4()
                .child(div().font_weight(FontWeight::BOLD).text_size(px(22.)).child(text("desktop-import-failed")))
                .child(detail(error.clone()))
                .child(
                    div().flex().flex_col().gap_2().mt_1()
                        .child(mobile_import_pill("import-retry", text("common-retry"), true, cx))
                        .child(mobile_import_pill("import-hide", text("common-close"), false, cx)),
                );
        }
        return column().gap_4()
            .child(div().font_weight(FontWeight::BOLD).text_size(px(22.)).child(text("desktop-import-running")))
            .when_some(state.import_progress, |view, (done, of)| {
                view.child(meter(done as f32 / of.max(1) as f32))
                    .child(detail(localized!("desktop-import-searching", done = done, of = of)))
            })
            .when(state.import_progress.is_none(), |view| view.child(detail(text("desktop-import-reading"))))
            .child(detail(text("desktop-import-wait")))
            .child(mobile_import_pill("import-hide", text("desktop-import-hide"), false, cx));
    }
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

fn mobile_import_pill(id: &'static str, label: &'static str, primary: bool, cx: &mut Cx<'_>) -> Stateful<Div> {
    let (bg, fg) = if primary { (ACCENT, 0x000000) } else { (0x2A2A2A, TEXT_PRIMARY) };
    div()
        .id(id)
        .h(px(48.))
        .w_full()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .font_weight(FontWeight::BOLD)
        .text_size(px(16.))
        .child(label)
        .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: id.into() }, cx)))
}
