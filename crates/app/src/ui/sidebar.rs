use std::time::Instant;

use gpui_kit::{
    component::{
        input::Input,
        menu::{ContextMenuExt, PopupMenuItem},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use surco_engine::{
    i18n,
    state::{Entry, Filter, Page, Sort},
    UiAction, SIDE_RAIL_WIDTH,
};

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn};
use crate::theme::{
    encore, BG_CANVAS, BG_CONTROL, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, TEXT_PRIMARY,
    TEXT_SECONDARY,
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

        let liked_tile = rail_item(
            "liked".into(),
            text("common-liked-songs"),
            playlist_subtitle(app.bridge.state.collection.liked.len()),
            icon_tile("heart-fill"),
            matches!(active_page, Page::Liked),
            cx,
        );
        let downloads_tile = rail_item(
            "downloads".into(),
            text("common-downloads"),
            playlist_subtitle(app.bridge.state.saved.len()),
            icon_tile("download"),
            matches!(active_page, Page::Downloads),
            cx,
        );

        let mut rail_items = div()
            .id("library-rail-items")
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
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
            rail_items = rail_items.child(rail_item(
                format!("playlist:{index}"),
                playlist.name.clone(),
                playlist_subtitle(playlist.tracks.len()),
                if art.is_some() { cover(art, px(48.)) } else { icon_tile("music") },
                active,
                cx,
            ));
        }

        for (index, entry) in kept.iter().enumerate() {
            let art = app.cover(entry.artwork().as_deref());
            let is_artist = matches!(entry, Entry::Artist(_));
            rail_items = rail_items.child(rail_item(
                format!("kept:{index}"),
                entry.title().to_owned(),
                entry_subtitle(entry),
                cover(art, px(48.)).when(is_artist, |d| d.rounded_full()),
                kept_row_active(entry, &active_page),
                cx,
            ));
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
            playlist_subtitle(saved_count),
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
            let sub = playlist_subtitle(playlist.tracks.len());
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
            playlist_subtitle(liked_count),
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
        rows = rows.child(sidebar_media_item(
            format!("kept:{index}"),
            title,
            entry_subtitle(entry),
            art,
            is_artist,
            kept_row_active(entry, &active_page),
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
        .min_h(px(32.))
        .flex()
        .items_center()
        .rounded_full()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .bg(if selected { rgb(TEXT_PRIMARY) } else { rgba(encore::BACKGROUND_TINTED_BASE) })
        .text_color(if selected { rgb(BG_CANVAS) } else { rgb(TEXT_PRIMARY) })
        .hover(|s| s.bg(if selected { rgb(0xEAEAEA) } else { rgba(encore::BACKGROUND_TINTED_HIGHLIGHT) }))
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
) -> impl IntoElement {
    expanded_row(id, title, subtitle, icon_tile(icon_name), active, cx)
}

fn sidebar_media_item(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    art: Option<std::sync::Arc<Image>>,
    round_art: bool,
    active: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let thumb = cover(art, px(48.)).when(round_art, |d| d.rounded_full());
    expanded_row(id, title, subtitle, thumb, active, cx)
}

fn expanded_row(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    thumb: Div,
    active: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let id = id.into();
    let action = id.to_string();
    let row = div()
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
        .on_click(cx.listener({
            let action = action.clone();
            move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: action.clone() }, cx)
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
        );
    with_open_menu(row, action, cx)
}

fn icon_tile(icon: &'static str) -> Div {
    div()
        .size(px(48.))
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .when(icon == "heart-fill", |d| {
            d.bg(linear_gradient(
                135.0,
                linear_color_stop(rgb(0x450AF5), 0.0),
                linear_color_stop(rgb(0x8E8EE5), 1.0),
            ))
        })
        .when(icon == "download", |d| d.bg(rgb(0x163827)))
        .when(icon == "music", |d| d.bg(rgb(BG_CONTROL)))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph(icon, 18., if icon == "download" { crate::theme::ACCENT } else { TEXT_PRIMARY }))
}

fn rail_item(
    action: String,
    title: impl Into<SharedString>,
    subtitle: String,
    thumb: Div,
    active: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let title = title.into();
    let subtitle: SharedString = subtitle.into();
    let row = div()
        .id(SharedString::from(format!("rail:{action}")))
        .p_2()
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .when(active, |d| d.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
        .cursor_pointer()
        .tooltip(move |_, cx| {
            cx.new(|_| RailTip {
                title: title.clone(),
                subtitle: subtitle.clone(),
            })
            .into()
        })
        .on_click(cx.listener({
            let action = action.clone();
            move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: action.clone() }, cx)
        }))
        .child(thumb);
    with_open_menu(row, action, cx)
}

struct RailTip {
    title: SharedString,
    subtitle: SharedString,
}

impl Render for RailTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(260.))
            .px_3()
            .py_2()
            .flex()
            .flex_col()
            .gap_0p5()
            .rounded(px(CONTROL_RADIUS))
            .bg(rgb(BG_ELEVATED))
            .shadow_lg()
            .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(rgb(TEXT_PRIMARY)).truncate().child(self.title.clone()))
            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(self.subtitle.clone()))
    }
}

fn with_open_menu(
    row: Stateful<Div>,
    action: String,
    cx: &Context<SurcoApp>,
) -> impl IntoElement {
    let entity = cx.entity().clone();
    row.context_menu(move |menu, _, _| {
        let entity = entity.clone();
        let id = action.clone();
        menu.item(PopupMenuItem::new(text("native-open")).on_click(move |_, _, cx| {
            entity.update(cx, |app, cx| app.dispatch(UiAction::Clicked { id: id.clone() }, cx));
        }))
    })
}

fn playlist_subtitle(count: usize) -> String {
    format!("{} · {}", text("common-playlist"), songs_count(count))
}

fn entry_subtitle(entry: &Entry) -> String {
    match entry {
        Entry::Artist(_) => text("common-artist").to_owned(),
        Entry::Album(album) => match &album.artist {
            Some(artist) => format!("{} · {artist}", text("common-album")),
            None => text("common-album").to_owned(),
        },
    }
}

fn kept_row_active(entry: &Entry, page: &Page) -> bool {
    match (entry, page) {
        (Entry::Artist(kept), Page::Artist(open)) => kept.id == open.id,
        (Entry::Album(kept), Page::Album(open)) => kept.id == open.id,
        _ => false,
    }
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

#[cfg(test)]
mod tests {
    use super::{kept_row_active, Entry, Page};
    use surco_core::{Album, AlbumRef, Artist, ArtistRef};

    #[test]
    fn kept_rows_highlight_by_catalog_kind_and_id() {
        let artist = Entry::Artist(ArtistRef {
            id: "shared-id".into(),
            name: "Library name".into(),
            subscribers: None,
            artwork_url: None,
        });
        let album = Entry::Album(AlbumRef {
            id: "shared-id".into(),
            title: "Library name".into(),
            artist: None,
            year: String::new(),
            artwork_url: None,
        });
        let artist_page = |id: &str| Page::Artist(Artist {
            id: id.into(),
            name: "Catalog name".into(),
            subscribers: None,
            artwork_url: None,
            songs: vec![],
            albums: vec![],
            singles: vec![],
        });
        let album_page = |id: &str| Page::Album(Album {
            id: id.into(),
            title: "Catalog name".into(),
            artist: String::new(),
            artist_id: None,
            year: String::new(),
            artwork_url: None,
            tracks: vec![],
        });

        assert!(kept_row_active(&artist, &artist_page("shared-id")));
        assert!(kept_row_active(&album, &album_page("shared-id")));
        assert!(!kept_row_active(&artist, &album_page("shared-id")));
        assert!(!kept_row_active(&album, &artist_page("shared-id")));
        assert!(!kept_row_active(&artist, &artist_page("another-id")));
        assert!(!kept_row_active(&album, &album_page("another-id")));
        assert!(!kept_row_active(&artist, &Page::Liked));
        assert!(!kept_row_active(&album, &Page::Liked));
    }
}
