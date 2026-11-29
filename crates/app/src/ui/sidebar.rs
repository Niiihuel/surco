use gpui_kit::{
    component::{input::Input, Selectable},
    prelude::*,
    *,
};
use surco_engine::{
    state::{Entry, Filter, Page},
    UiAction, SIDE_RAIL_WIDTH,
};

use crate::host::SurcoApp;
use crate::theme::{ACCENT, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY};

use super::{button, cover, pane, text};

pub(super) fn render(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let open = app.bridge.state.library_open;
    let left_width = app.bridge.state.left_width;
    let rail_width = if open {
        left_width.min(width * 0.28).max(200.)
    } else {
        SIDE_RAIL_WIDTH
    };

    if !open {
        return pane()
            .w(px(rail_width))
            .flex_shrink_0()
            .items_center()
            .p_2()
            .gap_2()
            .child(button("toggle-library-open", "»", cx))
            .child(button("liked", "♥", cx))
            .child(button("downloads", "↓", cx))
            .child(button("playlist-new", "+", cx))
            .child(button("import-open", "⤓", cx));
    }

    let filter = app.bridge.state.filter;
    let searching = app.bridge.state.library_searching;
    let search_text = app.bridge.state.library_search.clone();
    let search_lower = search_text.trim().to_lowercase();
    let active_page = app.bridge.state.page.clone();
    let liked_count = app.bridge.state.collection.liked.len();
    let saved_count = app.bridge.state.saved.len();
    let playlists = app.bridge.state.collection.playlists.clone();
    let kept = app.bridge.state.collection.kept.clone();

    let search_field = searching.then(|| {
        app.text_input("library-query", &search_text, "Search library…", window, cx)
    });

    let filters = [
        (Filter::All, "filter:all", text("common-all")),
        (Filter::Lists, "filter:lists", text("common-playlist")),
        (Filter::Artists, "filter:artists", text("common-artists")),
        (Filter::Albums, "filter:albums", text("common-albums")),
    ];

    let mut rows = div()
        .id("library-rows")
        .min_h_0()
        .flex_1()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1();

    if search_lower.is_empty() || text("common-liked-songs").to_lowercase().contains(&search_lower) {
        rows = rows.child(sidebar_item(
            "liked",
            text("common-liked-songs"),
            format!("{liked_count} tracks"),
            None,
            matches!(active_page, Page::Liked),
            cx,
        ));
    }

    if search_lower.is_empty() || text("common-downloads").to_lowercase().contains(&search_lower) {
        rows = rows.child(sidebar_item(
            "downloads",
            text("common-downloads"),
            format!("{saved_count} tracks"),
            None,
            matches!(active_page, Page::Downloads),
            cx,
        ));
    }

    if matches!(filter, Filter::All | Filter::Lists) {
        for (index, playlist) in playlists.iter().enumerate() {
            if !search_lower.is_empty() && !playlist.name.to_lowercase().contains(&search_lower) {
                continue;
            }
            let art = app.cover(
                playlist
                    .picture
                    .as_deref()
                    .or_else(|| playlist.cover().map(String::as_str)),
            );
            rows = rows.child(sidebar_item(
                format!("playlist:{index}"),
                playlist.name.clone(),
                format!("{} tracks", playlist.tracks.len()),
                art,
                matches!(active_page, Page::Playlist(id) if id == playlist.id),
                cx,
            ));
        }
    }

    for (index, entry) in kept.iter().enumerate() {
        let allowed = match filter {
            Filter::All => true,
            Filter::Lists => false,
            Filter::Artists => matches!(entry, Entry::Artist(_)),
            Filter::Albums => matches!(entry, Entry::Album(_)),
        };
        if !allowed {
            continue;
        }
        let title = entry.title().to_owned();
        if !search_lower.is_empty() && !title.to_lowercase().contains(&search_lower) {
            continue;
        }
        let art = app.cover(entry.artwork().as_deref());
        let subtitle = match entry {
            Entry::Artist(_) => text("common-artists"),
            Entry::Album(a) => a.artist.as_deref().unwrap_or(text("common-albums")),
        };
        rows = rows.child(sidebar_item(
            format!("kept:{index}"),
            title,
            subtitle,
            art,
            false,
            cx,
        ));
    }

    pane()
        .w(px(rail_width))
        .flex_shrink_0()
        .p_2()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(button("toggle-library-open", "«", cx))
                        .child(div().font_weight(FontWeight::BOLD).child(text("common-library"))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .child(button("library-search", "⌕", cx).selected(searching))
                        .child(button("playlist-new", "+", cx))
                        .child(button("import-open", "⤓", cx)),
                ),
        )
        .when_some(search_field, |d, input| d.child(Input::new(&input)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(filters.into_iter().map(|(f, id, label)| {
                    let control = button(id, label, cx);
                    if filter == f { control.selected(true) } else { control }
                })),
        )
        .child(rows)
}

fn sidebar_item(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    art: Option<std::sync::Arc<Image>>,
    active: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1p5()
        .rounded(px(CONTROL_RADIUS))
        .when(active, |d| d.bg(rgb(BG_ELEVATED)))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(cover(art, px(36.)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if active { rgb(ACCENT) } else { rgb(TEXT_PRIMARY) })
                        .truncate()
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_SECONDARY))
                        .truncate()
                        .child(subtitle.into()),
                ),
        )
}
