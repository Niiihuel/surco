//! The phone's "Add to this playlist" sheet: songs for the playlist from its suggestions, the liked
//! songs or what was played lately, or from a search. Open while the playlist's find section is.

use super::*;
use surco_core::Track;

const TABS: [&str; 3] = [
    "mobile-add-tab-suggested",
    "mobile-add-tab-liked",
    "mobile-add-tab-recent",
];

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let Some(id) = state.playlist_find else {
        return column();
    };
    let tab = state.playlist_find_tab;
    let query = state.playlist_find_query.clone();
    let searching = !query.trim().is_empty();
    let held: Vec<String> = state
        .collection
        .playlist(id)
        .map(|list| list.tracks.iter().map(|track| track.id.clone()).collect())
        .unwrap_or_default();
    let shown: Vec<Track> = match (searching, tab) {
        (true, _) => state.playlist_find_found.clone(),
        (false, 0) => state.suggestions().into_iter().cloned().collect(),
        (false, 1) => state.collection.liked.clone(),
        _ => state.collection.heard.clone(),
    };

    let mut chips = div().flex().gap_2().px_4().pb_3().flex_shrink_0();
    for (index, key) in TABS.into_iter().enumerate() {
        let selected = tab == index as u8;
        let action = format!("pl-find-tab:{index}");
        chips = chips.child(
            div()
                .id(SharedString::from(action.clone()))
                .h(px(32.))
                .px_3()
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .when(selected, |d| d.bg(rgb(ACCENT)).text_color(rgb(0x000000)))
                .when(!selected, |d| {
                    d.bg(rgba(0xFFFFFF1A)).text_color(rgb(TEXT_PRIMARY))
                })
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.clone() }, cx)
                }))
                .child(text(key)),
        );
    }

    let mut rows = div().flex().flex_col();
    for (index, track) in shown.iter().enumerate() {
        let art = app.cover(track.artwork_url.as_deref());
        let added = held.contains(&track.id);
        let action = if searching {
            format!("pl-find-add:{id}:{index}")
        } else {
            format!("pl-find-add-track:{tab}:{index}")
        };
        let mark = div()
            .id(SharedString::from(action.clone()))
            .size(px(40.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .when(added, |d| d.child(glyph("added-circle", 24., ACCENT)))
            .when(!added, |d| {
                d.cursor_pointer()
                    .child(glyph("add-circle", 24., TEXT_PRIMARY))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                    }))
            });
        rows = rows.child(
            div()
                .h(px(56.))
                .gap_3()
                .flex()
                .items_center()
                .child(cover(art, px(48.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_base()
                                .text_color(rgb(TEXT_PRIMARY))
                                .truncate()
                                .child(track.title.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT_SECONDARY))
                                .truncate()
                                .child(track.artist.clone()),
                        ),
                )
                .child(mark),
        );
    }

    let close = div()
        .id("add-songs-close")
        .absolute()
        .right_2()
        .top_0()
        .size(px(40.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "pl-find-close".into(),
                },
                cx,
            )
        }))
        .child(glyph("close", 24., TEXT_SECONDARY));
    let title_row = div()
        .relative()
        .h(px(48.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(text("mobile-add-songs-title")),
        )
        .child(close);

    let list = div()
        .id("add-songs-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px_2()
        .child(rows);

    let field = input(
        app,
        "pl-find-query",
        &query,
        "mobile-add-search",
        window,
        cx,
    )
    .appearance(false);
    let footer = div().px_4().pt_2().pb_4().flex_shrink_0().child(
        div()
            .h(px(44.))
            .px_3()
            .gap_2()
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(rgb(0x2A2A2A))
            .child(glyph("search", 20., TEXT_SECONDARY))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_base()
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(field),
            ),
    );

    let body = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(title_row)
        .child(chips)
        .child(list)
        .child(footer);
    super::sheet::render(
        "add-songs-sheet",
        body,
        Some("pl-find-close"),
        SheetSize::Full,
        app.bridge.state.motion,
        window,
        cx,
    )
}
