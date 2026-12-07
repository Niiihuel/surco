//! The phone's "Add to playlist" sheet, opened over a select mode that has picked songs.

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let lists: Vec<(u64, String, usize, Option<String>)> = app
        .bridge
        .state
        .collection
        .playlists
        .iter()
        .map(|list| {
            (
                list.id,
                list.name.clone(),
                list.tracks.len(),
                list.cover().cloned(),
            )
        })
        .collect();
    let rows: Vec<AnyElement> = lists
        .into_iter()
        .map(|(id, name, count, url)| {
            let art = app.cover(url.as_deref());
            pick_row(format!("select-add:{id}"), cx)
                .child(cover(art, px(48.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(16.))
                                .text_color(rgb(TEXT_PRIMARY))
                                .truncate()
                                .child(SharedString::from(name)),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(rgb(TEXT_SECONDARY))
                                .child(SharedString::from(localized!(
                                    "common-songs",
                                    count = count
                                ))),
                        ),
                )
                .into_any_element()
        })
        .collect();

    let new_list = pick_row("picker-new".to_owned(), cx)
        .child(
            div()
                .size(px(48.))
                .flex_shrink_0()
                .rounded(px(4.))
                .bg(rgb(BG_HOVER))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("menu-plus", 24., TEXT_PRIMARY)),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(16.))
                .text_color(rgb(TEXT_PRIMARY))
                .child(text("mobile-picker-new")),
        );

    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .px_4()
        .pb_4()
        .child(
            div()
                .py_3()
                .text_center()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .child(text("mobile-picker-title")),
        )
        .child(new_list)
        .child(
            div()
                .id("playlist-picker-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(rows),
        );
    sheet::render(
        "playlist-picker-sheet",
        content,
        Some("picker-close"),
        SheetSize::Peek(0.7),
        app.bridge.state.motion,
        window,
        cx,
    )
}

/// A 64px row that dispatches `action` on a click.
fn pick_row(action: String, cx: &mut Cx<'_>) -> Stateful<Div> {
    let id = action.clone();
    div()
        .id(id)
        .h(px(64.))
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(6.))
        .hover(|style| style.bg(rgba(0xFFFFFF1A)))
        .active(|style| style.bg(rgba(0xFFFFFF26)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
}
