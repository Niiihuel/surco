use surco_engine::state::ImportSource;

use super::*;

/// Desktop dialog body for importing a playlist or watching an active import.
pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    if let Some(link) = state.importing.clone() {
        let source = state.import_source;
        let unknown = state.import_unknown;
        return column()
            .child(title(text("desktop-import-title")))
            .child(detail(text("desktop-import-detail")))
            .child(row().children(ImportSource::ALL.into_iter().map(|choice| {
                button(
                    format!("import-source:{}", choice.slug()),
                    choice.name(),
                    cx,
                )
                .selected(choice == source)
            })))
            .child(input(
                app,
                "import-link",
                &link,
                "desktop-import-link-placeholder",
                window,
                cx,
            ))
            .when(unknown, |view| {
                view.child(detail(text("desktop-import-unknown-detail")))
            })
            .child(
                actions()
                    .child(button("import-cancel", text("common-cancel"), cx))
                    .child(
                        primary_button("import-go", text("common-import"), cx)
                            .disabled(link.trim().is_empty()),
                    ),
            );
    }
    let Some((_, error)) = &state.import_run else {
        return column();
    };
    if let Some(error) = error {
        return column()
            .child(title(text("desktop-import-failed")))
            .child(detail(error.clone()))
            .child(
                actions()
                    .child(button("import-hide", text("common-close"), cx))
                    .child(primary_button("import-retry", text("common-retry"), cx)),
            );
    }
    column()
        .child(title(text("desktop-import-running")))
        .when_some(state.import_progress, |view, (done, of)| {
            view.child(meter(done as f32 / of.max(1) as f32))
                .child(detail(localized!(
                    "desktop-import-searching",
                    done = done,
                    of = of
                )))
        })
        .when(state.import_progress.is_none(), |view| {
            view.child(detail(text("desktop-import-reading")))
        })
        .child(detail(text("desktop-import-wait")))
        .child(actions().child(button("import-hide", text("desktop-import-hide"), cx)))
}

/// Updated full-height mobile bottom sheet for importing playlists, matching the modern
/// `profile` / `add_songs` / `playlist` sheets (top bar with close button, scrollable form,
/// accent source chips, elevated link input with paste pill, and pinned primary CTA).
pub(super) fn mobile_sheet(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let motion = state.motion;
    let dismiss = if state.importing.is_some() {
        "import-cancel"
    } else {
        "import-hide"
    };

    let header_title = if state.importing.is_some() {
        text("desktop-import-title")
    } else if state
        .import_run
        .as_ref()
        .is_some_and(|(_, err)| err.is_some())
    {
        text("desktop-import-failed")
    } else {
        text("desktop-import-running")
    };

    let close = div()
        .id("import-sheet-close")
        .size(px(40.))
        .rounded_full()
        .bg(rgba(0xFFFFFF1A))
        .active(|s| s.bg(rgba(0xFFFFFF2E)))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(UiAction::Clicked { id: dismiss.into() }, cx);
        }))
        .child(glyph("close", 20., TEXT_PRIMARY));

    let top_bar = div()
        .h(px(56.))
        .px_4()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .child(close)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .px_2()
                .flex()
                .justify_center()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .truncate()
                .child(header_title),
        )
        .child(div().size(px(40.)).flex_shrink_0());

    let (body, footer) = if let Some(link) = state.importing.clone() {
        let source = state.import_source;
        let unknown = state.import_unknown;
        let empty = link.trim().is_empty();

        let chips = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(ImportSource::ALL.into_iter().map(|choice| {
                let id = format!("import-source:{}", choice.slug());
                let selected = choice == source;
                let action = id.clone();
                div()
                    .id(id)
                    .h(px(36.))
                    .px_4()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .when(selected, |d| d.bg(rgb(ACCENT)).text_color(rgb(0x000000)))
                    .when(!selected, |d| {
                        d.bg(rgba(0xFFFFFF1A))
                            .active(|s| s.bg(rgba(0xFFFFFF2E)))
                            .text_color(rgb(TEXT_PRIMARY))
                    })
                    .child(choice.name())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                    }))
            }));

        let field = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(52.))
            .pl_4()
            .pr_2()
            .rounded(px(12.))
            .bg(rgba(0xFFFFFF14))
            .border_1()
            .border_color(rgba(0xFFFFFF1A))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_base()
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(
                        input(
                            app,
                            "import-link",
                            &link,
                            "desktop-import-link-placeholder",
                            window,
                            cx,
                        )
                        .appearance(false),
                    ),
            )
            .child(
                div()
                    .id("import-paste")
                    .h(px(36.))
                    .px_3p5()
                    .rounded_full()
                    .bg(rgba(0xFFFFFF1F))
                    .active(|s| s.bg(rgba(0xFFFFFF33)))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .font_weight(FontWeight::BOLD)
                    .text_xs()
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(text("mobile-paste"))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::PasteRequested {
                                id: "import-link".into(),
                            },
                            cx,
                        );
                    })),
            );

        let body = div()
            .id("import-sheet-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_5()
            .pt_3()
            .pb_6()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(text("desktop-import-detail")),
            )
            .child(chips)
            .child(field)
            .when(unknown, |view| {
                view.child(
                    div()
                        .p_3()
                        .rounded(px(10.))
                        .bg(rgba(0xF15E6C1F))
                        .text_sm()
                        .text_color(rgb(0xF15E6C))
                        .child(text("desktop-import-unknown-detail")),
                )
            });

        let go = div()
            .id("import-go")
            .h(px(50.))
            .w_full()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(ACCENT))
            .text_color(rgb(0x000000))
            .font_weight(FontWeight::BOLD)
            .text_size(px(16.))
            .child(text("common-import"));
        let go = if empty {
            go.opacity(0.4)
        } else {
            go.cursor_pointer()
                .on_click(cx.listener(|app, _, window, cx| {
                    app.root_focus.focus(window, cx);
                    app.dispatch(
                        UiAction::Clicked {
                            id: "import-go".into(),
                        },
                        cx,
                    );
                }))
        };
        let footer = div().px_5().pt_3().pb_2().flex_shrink_0().child(go);
        (body, footer)
    } else if let Some((_, error)) = state.import_run.clone() {
        if let Some(error) = error {
            let body = div()
                .id("import-sheet-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_5()
                .pt_4()
                .pb_6()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .p_4()
                        .rounded(px(12.))
                        .bg(rgba(0xF15E6C1A))
                        .text_size(px(15.))
                        .line_height(px(22.))
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(error),
                );
            let footer = div()
                .px_5()
                .pt_3()
                .pb_2()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_2p5()
                .child(mobile_import_pill(
                    "import-retry",
                    text("common-retry"),
                    true,
                    cx,
                ))
                .child(mobile_import_pill(
                    "import-hide",
                    text("common-close"),
                    false,
                    cx,
                ));
            (body, footer)
        } else {
            let progress = state.import_progress;
            let body = div()
                .id("import-sheet-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_5()
                .pt_6()
                .pb_6()
                .flex()
                .flex_col()
                .gap_4()
                .when_some(progress, |view, (done, of)| {
                    view.child(
                        div()
                            .p_4()
                            .rounded(px(12.))
                            .bg(rgba(0xFFFFFF0F))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(meter(done as f32 / of.max(1) as f32))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(localized!(
                                        "desktop-import-searching",
                                        done = done,
                                        of = of
                                    )),
                            ),
                    )
                })
                .when(progress.is_none(), |view| {
                    view.child(
                        div()
                            .p_4()
                            .rounded(px(12.))
                            .bg(rgba(0xFFFFFF0F))
                            .text_sm()
                            .text_color(rgb(TEXT_PRIMARY))
                            .child(text("desktop-import-reading")),
                    )
                })
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("desktop-import-wait")),
                );
            let footer = div()
                .px_5()
                .pt_3()
                .pb_2()
                .flex_shrink_0()
                .child(mobile_import_pill(
                    "import-hide",
                    text("desktop-import-hide"),
                    false,
                    cx,
                ));
            (body, footer)
        }
    } else {
        (div().id("import-sheet-scroll").flex_1().min_h_0(), div())
    };

    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(top_bar)
        .child(body)
        .child(footer);
    super::sheet::render(
        "import-sheet",
        content,
        Some(dismiss),
        SheetSize::Full,
        motion,
        window,
        cx,
    )
}

fn mobile_import_pill(
    id: &'static str,
    label: &'static str,
    primary: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let (bg, fg) = if primary {
        (ACCENT, 0x000000)
    } else {
        (0x2A2A2A, TEXT_PRIMARY)
    };
    div()
        .id(id)
        .h(px(50.))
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
        .on_click(cx.listener(move |app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
}
