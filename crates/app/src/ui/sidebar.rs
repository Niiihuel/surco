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
    state::{Entry, Filter, LibraryView, Page, Sort},
    UiAction, SIDE_RAIL_WIDTH,
};

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn, with_tooltip};
use crate::theme::{
    encore, BG_CANVAS, BG_CONTROL, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

use super::{pane, text};

mod model;
use model::{items, layout, Item};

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
        let rail_items = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .children(items(&app.bridge.state, true).into_iter().map(|item| {
                let thumb = thumbnail(app, &item, 48.);
                rail_item(item, thumb, cx)
            }));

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
                24.,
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
    let sort = app.bridge.state.settings.library_sort;
    let view = app.bridge.state.settings.library_view;
    let menu_open = app.bridge.state.library_menu;
    let search_field = searching.then(|| {
        app.text_input("library-query", &search_text, text("desktop-search-library"), window, cx)
    });

    let filters = [
        (Filter::All, "filter:all", text("common-all")),
        (Filter::Lists, "filter:lists", text("desktop-playlists")),
        (Filter::Artists, "filter:artists", text("common-artists")),
        (Filter::Albums, "filter:albums", text("common-albums")),
    ];

    let (art_size, columns) = layout(view);
    let mut cards = items(&app.bridge.state, false).into_iter().map(|item| {
        let thumb = (art_size > 0.).then(|| thumbnail(app, &item, art_size));
        expanded_row(item, thumb, columns > 1, cx)
    });
    let mut rows = div().flex().flex_col().gap(px(if columns > 1 { 4. } else { 0. }));
    while let Some(card) = cards.next() {
        rows = rows.child(if columns == 1 {
            div().child(card)
        } else {
            div().flex().gap_1().child(card).child(
                cards.next().map_or_else(|| div().flex_1().into_any_element(), IntoElement::into_any_element),
            )
        });
    }

    pane()
        .w(px(rail_width))
        .flex_shrink_0()
        .child(
            div()
                .h(px(64.))
                .px_4()
                .flex()
                .items_center()
                .gap_2()
                .child(library_toggle(cx))
                .child(create_button(cx)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .px_4()
                .pb_2()
                .children(filters.into_iter().map(|(f, id, label)| {
                    pill_chip(id, label, filter == f, cx)
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_4()
                .pb_2()
                .child(icon_btn("library-search", "search", text("desktop-search-library"), 16., 32., searching, false, cx))
                .child(sort_view(sort, view, menu_open, cx)),
        )
        .when_some(search_field, |d, input| {
            d.child(
                div().px_4().pb_2().child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(CONTROL_RADIUS))
                        .bg(rgb(BG_ELEVATED))
                        .child(Input::new(&input).appearance(false)),
                ),
            )
        })
        .child(div().min_h_0().flex_1().px_2().overflow_y_scrollbar().child(rows))
}

fn library_toggle(cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    div()
        .id("toggle-library-open")
        .group("library-toggle")
        .min_w_0()
        .flex_1()
        .flex()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            if app.bridge.state.library_menu {
                app.dispatch(UiAction::Clicked { id: "library-menu-close".into() }, cx);
            }
            app.dispatch(UiAction::Clicked { id: "toggle-library-open".into() }, cx);
        }))
        .child(
            div().size(px(32.)).flex_shrink_0().flex().items_center().justify_center().child(
                glyph("library", 16., TEXT_SECONDARY)
                    .group_hover("library-toggle", |s| s.text_color(rgb(TEXT_PRIMARY))),
            ),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .truncate()
                .child(text("common-library")),
        )
}

fn create_button(cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    with_tooltip(
        div()
            .id("playlist-new")
            .group("library-create")
            .size(px(32.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(BG_ELEVATED))
            .hover(|s| s.bg(rgb(BG_HOVER)))
            .cursor_pointer()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "playlist-new".into() }, cx);
            }))
            .child(glyph("plus", 16., TEXT_SECONDARY).group_hover("library-create", |s| s.text_color(rgb(TEXT_PRIMARY)))),
        text("common-create-playlist"),
    )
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

fn sort_view(sort: Sort, view: LibraryView, open: bool, cx: &mut Context<SurcoApp>) -> Div {
    let sorts = [
        (Sort::Added, "library-sort:added", "desktop-sort-added"),
        (Sort::Alphabetical, "library-sort:alphabetical", "desktop-sort-alphabetical"),
        (Sort::Creator, "library-sort:creator", "common-creator"),
    ];
    let views = [
        (LibraryView::Compact, "library-view:compact", "desktop-view-compact"),
        (LibraryView::List, "library-view:list", "desktop-view-list"),
        (LibraryView::Grid, "library-view:grid", "desktop-view-grid"),
    ];
    let label = sorts.iter().find(|(value, ..)| *value == sort).unwrap().2;
    let trigger = div()
        .id("library-sort")
        .group("library-sort")
        .h(px(32.))
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .text_color(rgb(TEXT_SECONDARY))
        .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: "library-sort".into() }, cx);
        }))
        .child(text(label))
        .child(glyph("sort", 16., TEXT_SECONDARY).group_hover("library-sort", |s| s.text_color(rgb(TEXT_PRIMARY))));
    if !open {
        return div().child(trigger);
    }
    let heading = |label| div().px_3().py_1().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text(label));
    let panel = div()
        .occlude()
        .w(px(206.))
        .p_1()
        .rounded(px(4.))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .shadow_lg()
        .child(heading("desktop-sort-by"))
        .children(sorts.map(|(value, id, label)| setting_row(id, label, value == sort, cx)))
        .child(div().my_1().h(px(1.)).bg(rgba(0xFFFFFF1A)))
        .child(heading("desktop-view-as"))
        .children(views.map(|(value, id, label)| setting_row(id, label, value == view, cx)));

    // The absolute wrapper includes the toggle in its click-away bounds; defer the
    // popover so it stays above the scrollable library content without shifting it.
    div().relative().h(px(32.)).w(px(160.)).child(
        div()
            .absolute()
            .top_0()
            .right_0()
            .flex()
            .flex_col()
            .items_end()
            .child(trigger)
            .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "library-menu-close".into() }, cx);
            }))
            .child(deferred(div().pt_1().child(panel))),
    )
}

fn setting_row(id: &'static str, label: &'static str, selected: bool, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .h(px(40.))
        .px_3()
        .rounded(px(2.))
        .text_sm()
        .text_color(rgb(if selected { encore::TEXT_BRIGHT_ACCENT } else { TEXT_PRIMARY }))
        .hover(|s| s.bg(rgba(0xFFFFFF1A)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: id.into() }, cx)))
        .child(text(label))
        .when(selected, |d| d.child(glyph("check", 14., encore::TEXT_BRIGHT_ACCENT)))
}

fn expanded_row(item: Item, thumb: Option<Div>, grid: bool, cx: &mut Context<SurcoApp>) -> impl IntoElement {
    // Compact rows have no thumbnail and no subtitle, so their pin sits beside the title.
    let subtitled = thumb.is_some();
    let active = item.active;
    let title = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap_1()
        .when(!subtitled && item.pinned, |d| d.child(pin_indicator()))
        .child(div().min_w_0().text_base().text_color(rgb(TEXT_PRIMARY)).truncate().child(item.title.clone()));
    let label = div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(title)
        .when(subtitled, |d| d.child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap_1()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .when(item.pinned, |d| d.child(pin_indicator()))
                .child(div().min_w_0().truncate().child(item.subtitle.clone())),
        ));
    let row = div()
        .id(SharedString::from(item.key.clone()))
        .flex()
        .min_w_0()
        .rounded(px(6.))
        .when(grid, |d| d.flex_1().flex_col().items_center().gap_1p5().p_1p5().rounded(px(CONTROL_RADIUS)))
        .when(!grid, |d| d.w_full().items_center().gap_3().p_2().min_h(px(64.)))
        .when(active, |d| d.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
        .hover(move |s| s.bg(rgba(if active { encore::BACKGROUND_TINTED_HIGHLIGHT } else { encore::BACKGROUND_TINTED_BASE })))
        .cursor_pointer()
        .children(thumb)
        .child(label.when(grid, |d| d.w_full()));
    interactive(row, item, false, cx)
}

fn pin_indicator() -> Div {
    let green = rgb(encore::TEXT_BRIGHT_ACCENT);
    div().w(px(12.)).h(px(14.)).flex_shrink_0().flex().flex_col().items_center().justify_center()
        .child(div().w(px(7.)).h(px(2.)).rounded(px(1.)).bg(green))
        .child(div().w(px(4.)).h(px(4.)).bg(green))
        .child(div().w(px(10.)).h(px(2.)).rounded(px(1.)).bg(green))
        .child(div().w(px(2.)).h(px(4.)).rounded_b(px(1.)).bg(green))
}

fn thumbnail(app: &mut SurcoApp, item: &Item, size: f32) -> Div {
    let art = app.cover(item.artwork.as_deref());
    if let (None, Some(icon)) = (&art, item.icon) {
        return icon_tile(icon, size);
    }
    // GPUI does not clip children to rounded corners, so the image carries the radius too.
    let radius = if item.artist { size / 2. } else { CONTROL_RADIUS };
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(rgb(BG_ELEVATED))
        .children(art.map(|image| img(image).size_full().object_fit(ObjectFit::Cover).rounded(px(radius))))
}

fn icon_tile(icon: &'static str, size: f32) -> Div {
    div()
        .size(px(size))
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
        .child(glyph(icon, size * 0.375, if icon == "download" { crate::theme::ACCENT } else { TEXT_PRIMARY }))
}

fn rail_item(item: Item, thumb: Div, cx: &mut Context<SurcoApp>) -> impl IntoElement {
    let title: SharedString = item.title.clone().into();
    let subtitle: SharedString = item.subtitle.clone().into();
    let row = div()
        .id(SharedString::from(item.key.clone()))
        .relative()
        .p_2()
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .when(item.active, |d| d.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
        .cursor_pointer()
        .tooltip(move |_, cx| {
            cx.new(|_| RailTip { title: title.clone(), subtitle: subtitle.clone() }).into()
        })
        .child(thumb)
        .when(item.pinned, |d| d.child(
            div().absolute().bottom_1().right_1().p_0p5().rounded_full().bg(rgb(BG_ELEVATED))
                .child(pin_indicator()),
        ));
    interactive(row, item, true, cx)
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

fn interactive(row: Stateful<Div>, item: Item, rail: bool, cx: &Context<SurcoApp>) -> impl IntoElement {
    let owner = cx.weak_entity();
    let actions = item.menu();
    let key = item.key;
    row.on_click(cx.listener({
        let key = key.clone();
        move |app, _, _, cx| run_item_action(app, &key, rail, "native-open", cx)
    }))
    .context_menu(move |menu, _, _| {
        actions.iter().fold(menu, |menu, &(_, label)| {
            let owner = owner.clone();
            let key = key.clone();
            menu.item(PopupMenuItem::new(text(label)).on_click(move |_, _, cx| {
                let _ = owner.update(cx, |app, cx| run_item_action(app, &key, rail, label, cx));
            }))
        })
    })
}

fn run_item_action(app: &mut SurcoApp, key: &str, rail: bool, label: &str, cx: &mut Context<SurcoApp>) {
    // Resolve indices and the toggle label against current state, not an open popup's snapshot.
    let action = items(&app.bridge.state, rail).into_iter().find(|item| item.key == key)
        .and_then(|item| item.menu().into_iter().find(|(_, current)| *current == label));
    if let Some((id, _)) = action {
        app.dispatch(UiAction::Clicked { id }, cx);
    }
}

fn playlist_subtitle(count: usize) -> String {
    format!("{} • {}", text("common-playlist"), songs_count(count))
}

fn entry_subtitle(entry: &Entry) -> String {
    match entry {
        Entry::Artist(_) => text("common-artist").to_owned(),
        Entry::Album(album) => match &album.artist {
            Some(artist) => format!("{} • {artist}", text("common-album")),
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

    use super::model::{items, layout, Item};
    use surco_core::Track;
    use surco_engine::{
        backend::{Command, Content, Event, Target},
        state::{LibraryView, Playlist, Sort, State},
        UiAction,
    };

    fn library() -> State {
        let mut state = State::default();
        state.collection.playlists = vec![Playlist {
            id: 42, name: "Zebra".into(), collaborative: false, picture: None, tracks: vec![],
        }];
        state.collection.kept = vec![
            Entry::Artist(ArtistRef {
                id: "same".into(), name: "mira".into(), subscribers: None, artwork_url: None,
            }),
            Entry::Album(AlbumRef {
                id: "same".into(), title: "alpha".into(), artist: Some("Zoe".into()),
                year: String::new(), artwork_url: None,
            }),
        ];
        state
    }

    fn click(state: &mut State, id: &str) -> Vec<Command> {
        state.update(&UiAction::Clicked { id: id.into() })
    }

    fn keys(state: &State, rail: bool) -> Vec<String> {
        items(state, rail).into_iter().map(|row| row.key).collect()
    }

    #[test]
    fn pins_use_stable_keys_and_keep_pin_order_in_both_layouts() {
        let mut state = library();
        let actions = ["pin:album:same", "pin:playlist:42", "pin:artist:same", "pin:downloads", "pin:liked"];
        for action in actions {
            assert!(items(&state, false).iter().any(|row| {
                row.menu().contains(&(action.into(), "native-pin"))
            }), "missing {action}");
            assert!(click(&mut state, action).is_empty());
        }
        let order = ["album:same", "playlist:42", "artist:same", "downloads", "liked"];
        for rail in [false, true] {
            assert_eq!(keys(&state, rail), order);
        }
        let first = items(&state, false).remove(0);
        assert!(first.pinned);
        assert!(first.menu().contains(&("pin:album:same".into(), "native-unpin")));
        click(&mut state, "pin:album:same");
        assert_eq!(keys(&state, false), ["playlist:42", "artist:same", "downloads", "liked", "album:same"]);
    }

    #[test]
    fn sorting_uses_case_insensitive_titles_and_album_creators_without_changing_open_ids() {
        let mut state = library();
        click(&mut state, "pin:artist:same");
        let kept = |state: &State| items(state, false).into_iter()
            .filter(|row| row.key.contains(':')).map(|row| (row.key, row.open)).collect::<Vec<_>>();
        let expected = |second, third| vec![
            ("artist:same".into(), "kept:0".into()), second, third,
        ];
        let list = || ("playlist:42".into(), "playlist:0".into());
        let album = || ("album:same".into(), "kept:1".into());
        assert_eq!(kept(&state), expected(list(), album()));
        click(&mut state, "library-sort:alphabetical");
        assert_eq!(kept(&state), expected(album(), list()));
        click(&mut state, "library-sort:creator");
        assert_eq!(kept(&state), expected(list(), album()));
        assert_eq!(state.settings.library_sort, Sort::Creator);
    }

    #[test]
    fn view_actions_select_distinct_layouts_and_close_popover() {
        let mut state = library();
        for (action, view, art, columns) in [
            ("library-view:compact", LibraryView::Compact, 0., 1),
            ("library-view:list", LibraryView::List, 48., 1),
            ("library-view:grid", LibraryView::Grid, 96., 2),
        ] {
            click(&mut state, "library-sort");
            assert!(state.library_menu);
            click(&mut state, action);
            assert!(!state.library_menu);
            assert_eq!(state.settings.library_view, view);
            assert_eq!(layout(state.settings.library_view), (art, columns));
        }
        click(&mut state, "library-sort");
        click(&mut state, "library-menu-close");
        assert!(!state.library_menu);
    }

    #[test]
    fn menu_only_offers_play_for_actions_that_play_the_selected_item() {
        let mut state = library();
        let song = Track {
            id: "song".into(), title: "Song".into(), artist: "Artist".into(),
            artist_id: None, album: None, album_id: None, artwork_url: None, duration_ms: 0,
        };
        state.collection.liked.push(song.clone());
        state.collection.playlists[0].tracks.push(song.clone());
        state.saved.push(song.clone());
        let row = |state: &State, key: &str| -> Item {
            items(state, false).into_iter().find(|row| row.key == key).unwrap()
        };
        for (key, open) in [("liked", "liked"), ("downloads", "downloads"), ("playlist:42", "playlist:0")] {
            assert_eq!(row(&state, key).menu(),
                [(open.into(), "native-open"), (format!("pin:{key}"), "native-pin")]);
            click(&mut state, open);
            assert_eq!(row(&state, key).menu()[1], ("page-play".into(), "common-play"));
            assert_eq!(click(&mut state, "page-play"), [Command::PlayList { tracks: vec![song.clone()], index: 0 }]);
            state.page = Page::Search;
        }
        state.collection.liked.clear();
        state.page = Page::Liked;
        assert!(!row(&state, "liked").menu().iter().any(|(_, label)| *label == "common-play"));
        for (key, index) in [("artist:same", 0), ("album:same", 1)] {
            assert_eq!(row(&state, key).menu()[1], (format!("tile-play:kept:{index}"), "common-play"));
        }
        let target = Target::Album("same".into());
        let action = row(&state, "album:same").menu()[1].0.clone();
        assert_eq!(click(&mut state, &action), [Command::Open(target.clone())]);
        assert_eq!(state.page, Page::Liked);
        assert_eq!(state.apply(Event::Opened {
            target, result: Ok(Content::Album(Album {
                id: "same".into(), title: "Alpha".into(), artist: "Zoe".into(), artist_id: None,
                year: String::new(), artwork_url: None, tracks: vec![song.clone()],
            })),
        }), [Command::PlayList { tracks: vec![song], index: 0 }]);
    }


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
