use std::time::Instant;

use gpui_kit::{component::{input::Input, scroll::ScrollableElement}, prelude::*, *};
use surco_engine::{
    i18n,
    state::{Entry, Filter, Page, Sort},
    UiAction, SIDE_RAIL_WIDTH,
};

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn};
use crate::theme::{
    BG_CANVAS, BG_CONTROL, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::{cover, pane, text};

pub(super) fn render(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let now = Instant::now();
    let slide = app.bridge.state.library_slide.value(now);
    let expanded_w = app.bridge.state.left_width.min(width * 0.27).max(240.);
    let rail_width = SIDE_RAIL_WIDTH + (expanded_w - SIDE_RAIL_WIDTH) * slide;

    if !app.bridge.state.library_open && slide < 0.15 {
        let playlists = app.bridge.state.collection.playlists.clone();
        let kept = app.bridge.state.collection.kept.clone();
        let active_page = app.bridge.state.page.clone();

        let liked_tile = div()
            .id("rail-liked")
            .size(px(48.))
            .flex_shrink_0()
            .rounded(px(CONTROL_RADIUS))
            .bg(linear_gradient(
                135.0,
                linear_color_stop(rgb(0x4A2CE8), 0.0),
                linear_color_stop(rgb(0xB8B5E8), 1.0),
            ))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "liked".into() }, cx);
            }))
            .child(glyph("heart-fill", 18., TEXT_PRIMARY));

        let downloads_tile = div()
            .id("rail-downloads")
            .size(px(48.))
            .flex_shrink_0()
            .rounded(px(CONTROL_RADIUS))
            .bg(rgb(0x163827))
            .hover(|s| s.bg(rgb(0x1E4B35)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "downloads".into() }, cx);
            }))
            .child(glyph("download", 18., crate::theme::ACCENT));

        let mut rail_items = div()
            .id("library-rail-items")
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(liked_tile)
            .child(downloads_tile);

        for (index, playlist) in playlists.iter().enumerate() {
            let art = app.cover(
                playlist
                    .picture
                    .as_deref()
                    .or_else(|| playlist.cover().map(String::as_str)),
            );
            let active = matches!(active_page, Page::Playlist(id) if id == playlist.id);
            let action = format!("playlist:{index}");
            rail_items = rail_items.child(
                div()
                    .id(SharedString::from(format!("rail-pl:{index}")))
                    .size(px(48.))
                    .flex_shrink_0()
                    .rounded(px(CONTROL_RADIUS))
                    .overflow_hidden()
                    .bg(rgb(BG_CONTROL))
                    .when(active, |d| d.border_2().border_color(rgb(TEXT_PRIMARY)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                    }))
                    .child(if art.is_some() {
                        cover(art, px(48.)).into_any_element()
                    } else {
                        glyph("music", 18., TEXT_SECONDARY).into_any_element()
                    }),
            );
        }

        for (index, entry) in kept.iter().enumerate() {
            let art = app.cover(entry.artwork().as_deref());
            let is_artist = matches!(entry, Entry::Artist(_));
            let action = format!("kept:{index}");
            rail_items = rail_items.child(
                div()
                    .id(SharedString::from(format!("rail-kept:{index}")))
                    .size(px(48.))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .bg(rgb(BG_CONTROL))
                    .when(is_artist, |d| d.rounded_full())
                    .when(!is_artist, |d| d.rounded(px(CONTROL_RADIUS)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                    }))
                    .child(cover(art, px(48.))),
            );
        }

        return pane()
            .w(px(rail_width))
            .flex_shrink_0()
            .items_center()
            .py_3()
            .gap_2p5()
            .child(crate::icons::icon_btn_at(
                "toggle-library-open",
                "library",
                text("desktop-show-library"),
                gpui_kit::component::Placement::Right,
                20.,
                40.,
                false,
                false,
                cx,
            ))
            .child(
                div()
                    .size(px(36.))
                    .rounded_full()
                    .bg(rgb(BG_ELEVATED))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::icons::icon_btn_at(
                        "playlist-new",
                        "plus",
                        text("common-create-playlist"),
                        gpui_kit::component::Placement::Right,
                        16.,
                        36.,
                        false,
                        false,
                        cx,
                    )),
            )
            .child(div().min_h_0().flex_1().w_full().overflow_y_scrollbar().child(rail_items));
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
    let sort_label = match app.bridge.state.settings.library_sort {
        Sort::Added => text("desktop-sort-added"),
        Sort::Alphabetical => text("desktop-sort-alphabetical"),
        Sort::Creator => text("common-creator"),
    };

    let search_field = searching.then(|| {
        app.text_input("library-query", &search_text, text("desktop-search-library"), window, cx)
    });

    let filters = [
        (Filter::All, "filter:all", text("common-all")),
        (Filter::Lists, "filter:lists", text("desktop-playlists")),
        (Filter::Artists, "filter:artists", text("common-artists")),
        (Filter::Albums, "filter:albums", text("common-albums")),
    ];

    let mut rows = div()
        .id("library-rows")
        .flex()
        .flex_col()
        .gap_1();

    if search_lower.is_empty()
        || text("common-downloads").to_lowercase().contains(&search_lower)
    {
        rows = rows.child(sidebar_icon_item(
            "downloads",
            "download",
            text("common-downloads"),
            format!("{} · {}", text("common-playlist"), songs_count(saved_count)),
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
            let active = matches!(active_page, Page::Playlist(id) if id == playlist.id);
            let sub = format!("{} · {}", text("common-playlist"), songs_count(playlist.tracks.len()));
            if art.is_some() {
                rows = rows.child(sidebar_media_item(
                    format!("playlist:{index}"),
                    playlist.name.clone(),
                    sub,
                    art,
                    false,
                    active,
                    cx,
                ));
            } else {
                rows = rows.child(sidebar_icon_item(
                    format!("playlist:{index}"),
                    "music",
                    playlist.name.clone(),
                    sub,
                    active,
                    cx,
                ));
            }
        }
    }

    if search_lower.is_empty()
        || text("common-liked-songs").to_lowercase().contains(&search_lower)
    {
        rows = rows.child(sidebar_icon_item(
            "liked",
            "heart-fill",
            text("common-liked-songs"),
            format!("{} · {}", text("common-playlist"), songs_count(liked_count)),
            matches!(active_page, Page::Liked),
            cx,
        ));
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
        let is_artist = matches!(entry, Entry::Artist(_));
        let subtitle = match entry {
            Entry::Artist(_) => text("common-artist").to_owned(),
            Entry::Album(a) => match &a.artist {
                Some(artist) => format!("{} · {artist}", text("common-album")),
                None => text("common-album").to_owned(),
            },
        };
        rows = rows.child(sidebar_media_item(
            format!("kept:{index}"),
            title,
            subtitle,
            art,
            is_artist,
            false,
            cx,
        ));
    }

    pane()
        .w(px(rail_width))
        .flex_shrink_0()
        .p_3()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("toggle-library-open")
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dispatch(UiAction::Clicked { id: "toggle-library-open".into() }, cx);
                        }))
                        .child(glyph("library", 18., TEXT_SECONDARY))
                        .child(div().text_sm().font_weight(FontWeight::BOLD).child(text("common-library"))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(icon_btn("import-open", "handoff", text("common-import"), 15., 28., false, false, cx))
                        .child(icon_btn("playlist-new", "plus", text("common-create-playlist"), 16., 28., false, false, cx)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_1p5()
                .children(filters.into_iter().map(|(f, id, label)| {
                    pill_chip(id, label, filter == f, cx)
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(icon_btn("library-search", "search", text("desktop-search-library"), 15., 28., searching, false, cx))
                .child(
                    div()
                        .id("library-sort")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(CONTROL_RADIUS))
                        .hover(|s| s.bg(rgb(BG_HOVER)))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(rgb(TEXT_SECONDARY))
                        .on_click(cx.listener(|app, _, _, cx| {
                            let next = match app.bridge.state.settings.library_sort {
                                Sort::Added => "library-sort:alphabetical",
                                Sort::Alphabetical => "library-sort:creator",
                                Sort::Creator => "library-sort:added",
                            };
                            app.dispatch(UiAction::Clicked { id: next.into() }, cx);
                        }))
                        .child(glyph("sort", 13., TEXT_SECONDARY))
                        .child(sort_label),
                ),
        )
        .when_some(search_field, |d, input| {
            d.child(
                div()
                    .px_2p5()
                    .py_1()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(Input::new(&input).appearance(false)),
            )
        })
        .child(div().min_h_0().flex_1().overflow_y_scrollbar().child(rows))
}

fn pill_chip(
    id: &'static str,
    label: &'static str,
    selected: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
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
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(label)
}

fn sidebar_icon_item(
    id: impl Into<SharedString>,
    icon_name: &'static str,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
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
        .gap_3()
        .p_1p5()
        .rounded(px(CONTROL_RADIUS))
        .when(active, |d| d.bg(rgb(BG_ELEVATED)))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(
            div()
                .size(px(48.))
                .flex_shrink_0()
                .rounded(px(CONTROL_RADIUS))
                .bg(rgb(BG_CONTROL))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph(icon_name, 18., TEXT_PRIMARY)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(TEXT_PRIMARY))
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

fn sidebar_media_item(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    art: Option<std::sync::Arc<Image>>,
    round_art: bool,
    active: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    let thumb = div()
        .size(px(48.))
        .flex_shrink_0()
        .overflow_hidden()
        .bg(rgb(BG_CONTROL))
        .when(round_art, |d| d.rounded_full())
        .when(!round_art, |d| d.rounded(px(CONTROL_RADIUS)))
        .child(cover(art, px(48.)));

    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .p_1p5()
        .rounded(px(CONTROL_RADIUS))
        .when(active, |d| d.bg(rgb(BG_ELEVATED)))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(thumb)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(TEXT_PRIMARY))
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

fn songs_count(count: usize) -> String {
    match i18n::current() {
        i18n::Language::Spanish => {
            if count == 1 {
                "1 canción".to_owned()
            } else {
                format!("{count} canciones")
            }
        }
        i18n::Language::English => {
            if count == 1 {
                "1 song".to_owned()
            } else {
                format!("{count} songs")
            }
        }
    }
}
