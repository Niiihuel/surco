//! Spotify's dialogs for a library playlist: its details (photo, name and description), and the
//! confirmation before it leaves the library. Each is open while the engine says so.

use super::*;

const WHITE: u32 = 0xFFFFFF;
const MUTED: u32 = 0xB3B3B3;
const ERROR: u32 = 0xF15E6C;

pub(super) fn create(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(value) = app
        .bridge
        .state
        .creating
        .as_ref()
        .map(|draft| draft.name.clone())
    else {
        return column();
    };
    let entity = app.text_input(
        "playlist-name",
        &value,
        text("desktop-lib-name-placeholder"),
        window,
        cx,
    );
    if app.bridge.state.focus.as_deref() == Some("playlist-name") {
        app.bridge.state.focus.take();
        entity.update(cx, |input, cx| input.select_all(window, cx));
        entity.focus_handle(cx).focus(window, cx);
    }
    let target = px(crate::ui::mobile::TOUCH_TARGET);
    let close = Button::new("playlist-cancel")
        .text()
        .size(target)
        .p_0()
        .rounded_full()
        .bg(rgba(0xFFFFFF14))
        .accessibility_label(text("common-close"))
        .child(glyph("close", 20., TEXT_PRIMARY))
        .on_click(cx.listener(|app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(
                UiAction::Clicked {
                    id: "playlist-cancel".into(),
                },
                cx,
            );
        }));
    let create = primary_button("playlist-create", text("desktop-create"), cx)
        .h(target)
        .on_click(cx.listener(|app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(
                UiAction::Clicked {
                    id: "playlist-create".into(),
                },
                cx,
            );
        }));
    let field = Input::new(&entity)
        .appearance(false)
        .h(px(64.))
        .py_0()
        .line_height(px(40.))
        .text_size(px(30.))
        .text_center()
        .font_weight(FontWeight::BOLD);
    let editor = div()
        .id("playlist-name-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .justify_center()
        .items_center()
        .px_6()
        .pb_6()
        .child(
            div()
                .w_full()
                .max_w(px(460.))
                .flex()
                .flex_col()
                .flex_shrink_0()
                .items_center()
                .gap_5()
                .text_center()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_xl()
                        .child(text("mobile-name-playlist")),
                )
                .child(
                    div()
                        .w_full()
                        .border_b_1()
                        .border_color(rgba(0xFFFFFF52))
                        .child(field),
                )
                .child(create),
        );
    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .flex()
                .justify_end()
                .flex_shrink_0()
                .pr_4()
                .child(close),
        )
        .child(editor);
    super::sheet::render(
        "playlist-name-sheet",
        content,
        Some("playlist-cancel"),
        SheetSize::Full,
        app.bridge.state.motion,
        window,
        cx,
    )
}

/// The dialog shell: a scrim that closes on a click, and a card that keeps its clicks.
fn shell(
    id: &'static str,
    dialog: impl IntoElement,
    close: &'static str,
    width: f32,
    motion: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    if crate::ui::mobile_layout() {
        let body = div()
            .id(format!("{id}-body"))
            .min_h_0()
            .overflow_y_scroll()
            .child(dialog);
        return super::sheet::render(
            id,
            body,
            Some(close),
            SheetSize::Content,
            motion,
            window,
            cx,
        );
    }
    div().absolute().inset_0().child(
        div()
            .id(id)
            .size_full()
            .occlude()
            .bg(rgba(0x12121229))
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: close.into() }, cx);
                }),
            )
            .child(
                div()
                    .w(px(width))
                    .max_w_full()
                    .rounded(px(8.))
                    .bg(rgb(0x282828))
                    .text_color(rgb(WHITE))
                    .shadow(vec![BoxShadow {
                        color: rgba(0x0000004D).into(),
                        offset: point(px(0.), px(4.)),
                        blur_radius: px(4.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(dialog),
            ),
    )
}

fn close_button(id: &'static str, cancel: &'static str, cx: &Cx<'_>) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .mt(px(-8.))
        .mr(px(-8.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xFFFFFF1A)))
        .active(|s| s.bg(rgba(0xFFFFFF33)))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: cancel.into() }, cx);
        }))
        .child(glyph("close", 16., WHITE).opacity(0.7))
}

/// Edit details: the cover to change, and the name and description, which the engine checks on save.
pub(super) fn edit(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let Some(edit) = state.playlist_edit.clone() else {
        return column();
    };
    if crate::ui::mobile_layout() {
        return edit_screen(app, edit, window, cx);
    }
    let picture = state
        .collection
        .playlist(edit.id)
        .and_then(|list| list.cover().cloned());
    let (name_error, description_error) =
        (state.playlist_edit_error, state.playlist_description_error);
    let cover = app.cover(picture.as_deref());

    let photo = div()
        .id("pl-edit-photo")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000B3))
        .opacity(0.)
        .group_hover("pl-edit-cover", |s| s.opacity(1.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "pl-edit-photo".into(),
                },
                cx,
            );
        }))
        .child(glyph("pencil", 32., WHITE))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(WHITE))
                .child(text("desktop-choose-photo")),
        );
    let cover_box = div()
        .relative()
        .group("pl-edit-cover")
        .size(px(180.))
        .flex_shrink_0()
        .rounded(px(4.))
        .overflow_hidden()
        .bg(rgb(0x333333))
        .child(match cover {
            Some(image) => img(image)
                .size_full()
                .rounded(px(4.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("music", 72., MUTED))
                .into_any_element(),
        })
        .child(photo);

    let name = input(
        app,
        "pl-edit-name",
        &edit.name,
        "desktop-lib-name-placeholder",
        window,
        cx,
    )
    .appearance(false);
    let description = input(
        app,
        "pl-edit-description",
        &edit.description,
        "desktop-lib-description-placeholder",
        window,
        cx,
    )
    .appearance(false);
    let field = |label: &'static str, control: Div| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(MUTED))
                    .child(text(label)),
            )
            .child(control)
    };
    let name_field = field(
        "desktop-lib-name",
        div()
            .h(px(40.))
            .px_3()
            .rounded(px(4.))
            .bg(rgba(0xFFFFFF1A))
            .flex()
            .items_center()
            .child(name.w_full()),
    )
    .when(name_error, |d| {
        d.child(
            div()
                .text_sm()
                .text_color(rgb(ERROR))
                .child(text("desktop-lib-name-required")),
        )
    });
    let description_field = field(
        "desktop-lib-description",
        div()
            .h(px(128.))
            .px_3()
            .py_2()
            .rounded(px(4.))
            .bg(rgba(0xFFFFFF1A))
            .flex()
            .items_start()
            .child(description.w_full()),
    )
    .when(description_error, |d| {
        d.child(
            div()
                .text_sm()
                .text_color(rgb(ERROR))
                .child(text("desktop-lib-description-breaks")),
        )
    });

    let save = div()
        .id("pl-edit-save")
        .h(px(48.))
        .px_8()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(WHITE))
        .hover(|s| s.bg(rgb(0xF0F0F0)))
        .cursor_pointer()
        .text_size(px(16.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x000000))
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "pl-edit-save".into(),
                },
                cx,
            );
        }))
        .child(text("desktop-lib-save"));

    let body = div().px_6().pb_6().flex().gap_4().child(cover_box).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .child(name_field)
            .child(description_field)
            .child(div().flex().justify_end().child(save)),
    );
    let header = div()
        .flex()
        .items_start()
        .justify_between()
        .p_6()
        .child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-lib-edit-details")),
        )
        .child(close_button("pl-edit-close", "pl-edit-cancel", cx));
    shell(
        "pl-edit-backdrop",
        column().gap_0().child(header).child(body),
        "pl-edit-cancel",
        524.,
        app.bridge.state.motion,
        window,
        cx,
    )
}

/// Spotify's phone "Edit playlist": a full sheet with Cancel and Save on top, the cover and
/// its "Change image", then the name and the description, each on its own line.
fn edit_screen(
    app: &mut SurcoApp,
    edit: surco_engine::state::PlaylistEdit,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let state = &app.bridge.state;
    let picture = state
        .collection
        .playlist(edit.id)
        .and_then(|list| list.cover().cloned());
    let (name_error, description_error) =
        (state.playlist_edit_error, state.playlist_description_error);
    let motion = state.motion;
    let cover = app.cover(picture.as_deref());
    let tap = |id: &'static str, label: &'static str, bold: bool, cx: &mut Cx<'_>| {
        div()
            .id(id)
            .min_h(px(crate::ui::mobile::TOUCH_TARGET))
            .px_2()
            .flex()
            .items_center()
            .cursor_pointer()
            .text_size(px(15.))
            .when(bold, |d| d.font_weight(FontWeight::BOLD))
            .on_click(cx.listener(move |app, _, window, cx| {
                app.root_focus.focus(window, cx);
                app.dispatch(UiAction::Clicked { id: id.into() }, cx);
            }))
            .child(text(label))
    };
    let bar = div()
        .flex()
        .items_center()
        .justify_between()
        .px_2()
        .flex_shrink_0()
        .child(tap("pl-edit-cancel", "desktop-lib-cancel", false, cx))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .child(text("mobile-edit-playlist")),
        )
        .child(tap("pl-edit-save", "desktop-lib-save", true, cx));
    let art = div()
        .size(px(168.))
        .rounded(px(4.))
        .bg(rgb(0x333333))
        .flex()
        .items_center()
        .justify_center()
        .child(match cover {
            Some(image) => img(image)
                .size_full()
                .rounded(px(4.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => glyph("music", 64., MUTED).into_any_element(),
        });
    let photo = div()
        .id("pl-edit-photo")
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "pl-edit-photo".into(),
                },
                cx,
            )
        }))
        .child(art)
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .child(text("mobile-change-image")),
        );
    let name = input(
        app,
        "pl-edit-name",
        &edit.name,
        "desktop-lib-name-placeholder",
        window,
        cx,
    )
    .appearance(false)
    .h(px(48.))
    .py_0()
    .line_height(px(32.))
    .text_size(px(24.))
    .font_weight(FontWeight::BOLD)
    .text_center();
    let description = input(
        app,
        "pl-edit-description",
        &edit.description,
        "mobile-add-description",
        window,
        cx,
    )
    .appearance(false)
    .h(px(44.))
    .py_0()
    .text_size(px(15.))
    .text_center();
    let underline = |field: Input| {
        div()
            .w_full()
            .border_b_1()
            .border_color(rgba(0xFFFFFF52))
            .child(field)
    };
    let form = div()
        .id("pl-edit-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .gap_5()
        .px_6()
        .pt_6()
        .pb_6()
        .child(photo)
        .child(
            div()
                .w_full()
                .max_w(px(460.))
                .flex()
                .flex_col()
                .gap_4()
                .child(underline(name))
                .when(name_error, |d| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(rgb(ERROR))
                            .text_center()
                            .child(text("desktop-lib-name-required")),
                    )
                })
                .child(underline(description))
                .when(description_error, |d| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(rgb(ERROR))
                            .text_center()
                            .child(text("desktop-lib-description-breaks")),
                    )
                }),
        );
    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(bar)
        .child(form);
    super::sheet::render(
        "pl-edit-sheet",
        content,
        Some("pl-edit-cancel"),
        SheetSize::Full,
        motion,
        window,
        cx,
    )
}

/// The confirmation before a playlist leaves the library, with its name in bold.
pub(super) fn delete(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let name = state
        .confirm_delete
        .and_then(|id| state.collection.playlist(id))
        .map(|list| list.name.clone())
        .unwrap_or_default();
    let body = localized!("desktop-lib-delete-body", name = name.clone());
    let (before, after) = body
        .split_once(name.as_str())
        .unwrap_or((body.as_str(), ""));

    let cancel = div()
        .id("pl-delete-cancel")
        .h(px(48.))
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(WHITE))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "pl-delete-cancel".into(),
                },
                cx,
            );
        }))
        .child(text("desktop-lib-cancel"));
    let confirm = div()
        .id("pl-delete-confirm")
        .h(px(48.))
        .px_8()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(ACCENT))
        .hover(|s| s.bg(rgb(ACCENT_HOVER)))
        .cursor_pointer()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x000000))
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "pl-delete-confirm".into(),
                },
                cx,
            );
        }))
        .child(text("desktop-lib-delete"));

    let content = div()
        .p_6()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-lib-delete-title")),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .text_sm()
                .text_color(rgb(MUTED))
                .child(before.to_owned())
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(WHITE))
                        .child(name),
                )
                .child(after.to_owned()),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .items_center()
                .gap_2()
                .child(cancel)
                .child(confirm),
        );
    shell(
        "pl-delete-backdrop",
        content,
        "pl-delete-cancel",
        420.,
        state.motion,
        window,
        cx,
    )
}
