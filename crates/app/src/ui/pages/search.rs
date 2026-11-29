use gpui_kit::{component::Selectable, prelude::*, *};
use surco_engine::state::{SearchFilter, Searched};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, DISPLAY_FONT, PANEL_RADIUS, TEXT_SECONDARY};
use crate::ui::{button, cover, primary_button, text};

use super::{is_current_track, media_card, section_heading, track_row};

const BROWSE_GENRES: &[(&str, &str)] = &[
    ("Rock", "rock"),
    ("Pop", "pop"),
    ("Electronic", "electronic"),
    ("Hip-Hop", "hip hop"),
    ("Jazz", "jazz"),
    ("Indie", "indie"),
    ("Classical", "classical"),
    ("Lo-Fi", "lofi"),
    ("Latin", "latin"),
    ("Metal", "metal"),
    ("Folk", "folk"),
    ("Soul & R&B", "r&b soul"),
];

pub(super) fn render_search(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let submitted = app
        .bridge
        .state
        .submitted
        .clone()
        .unwrap_or_else(|| text("common-search").to_owned());
    let searching = app.bridge.state.searching;
    let error = app.bridge.state.search_error.clone();
    let filter = app.bridge.state.search_filter;
    let found = app.bridge.state.found.clone();

    let filters = [
        (SearchFilter::All, "search-filter:all", text("common-all")),
        (SearchFilter::Tracks, "search-filter:tracks", "Songs"),
        (SearchFilter::Artists, "search-filter:artists", text("common-artists")),
        (SearchFilter::Albums, "search-filter:albums", text("common-albums")),
    ];

    let mut page = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xl().font_family(DISPLAY_FONT).child(submitted))
                .child(
                    div().flex().gap_1().children(filters.into_iter().map(|(f, id, label)| {
                        let btn = button(id, label, cx);
                        if filter == f { btn.selected(true) } else { btn }
                    })),
                ),
        );

    if searching {
        return page.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child("Searching…"));
    }
    if let Some(err) = error {
        return page.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(err));
    }
    if found.tracks.is_empty() && found.artists.is_empty() && found.albums.is_empty() {
        return page.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(text("common-no-results")));
    }

    // Top result highlight when viewing All and we have at least one track
    if filter == SearchFilter::All {
        if let Some(top) = found.tracks.first() {
            let art = app.cover(top.artwork_url.as_deref());
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .p_4()
                    .rounded(px(PANEL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(cover(art, px(84.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child("Top result"))
                            .child(div().text_xl().font_weight(FontWeight::BOLD).truncate().child(top.title.clone()))
                            .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).truncate().child(top.artist.clone())),
                    )
                    .child(primary_button("track:0", format!("▶ {}", text("common-play")), cx)),
            );
        }
    }

    // Tracks list
    if matches!(filter, SearchFilter::All | SearchFilter::Tracks) && !found.tracks.is_empty() {
        let mut list = div().flex().flex_col().gap_0p5();
        for (index, track) in found.tracks.iter().take(25).enumerate() {
            let art = app.cover(track.artwork_url.as_deref());
            let is_cur = is_current_track(&app.bridge.state, &track.id);
            let is_liked = app.bridge.state.is_liked(&track.id);
            let is_saved = app.bridge.state.is_saved(&track.id);
            list = list.child(track_row(
                format!("track:{index}"),
                index,
                track,
                art,
                is_cur,
                is_liked,
                is_saved,
                true,
                false,
                cx,
            ));
        }
        page = page.child(section_heading("Songs")).child(list);
    }

    // Artists shelf
    if matches!(filter, SearchFilter::All | SearchFilter::Artists) && !found.artists.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, artist) in found.artists.iter().take(10).enumerate() {
            let art = app.cover(artist.artwork_url.as_deref());
            shelf = shelf.child(media_card(
                format!("artist:{index}"),
                artist.name.clone(),
                text("common-artists"),
                art,
                true,
                cx,
            ));
        }
        page = page.child(section_heading(text("common-artists"))).child(shelf);
    }

    // Albums shelf
    if matches!(filter, SearchFilter::All | SearchFilter::Albums) && !found.albums.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, album) in found.albums.iter().take(10).enumerate() {
            let art = app.cover(album.artwork_url.as_deref());
            shelf = shelf.child(media_card(
                format!("album:{index}"),
                album.title.clone(),
                album.artist.clone().unwrap_or_default(),
                art,
                false,
                cx,
            ));
        }
        page = page.child(section_heading(text("common-albums"))).child(shelf);
    }

    page
}

pub(super) fn render_browse(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let recent: Vec<(usize, String)> = app
        .bridge
        .state
        .collection
        .searches
        .iter()
        .take(10)
        .enumerate()
        .map(|(i, s)| {
            let label = match s {
                Searched::Query(q) => q.clone(),
                Searched::Track { track } => format!("{} · {}", track.title, track.artist),
                Searched::Entry(entry) => entry.title().to_owned(),
            };
            (i, label)
        })
        .collect();

    let mut page = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(div().text_2xl().font_family(DISPLAY_FONT).child(text("common-search")));

    if !recent.is_empty() {
        let mut row = div().flex().flex_wrap().gap_2();
        for (index, label) in recent {
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(button(format!("recent-search:{index}"), label, cx))
                    .child(button(format!("recent-search-remove:{index}"), "×", cx)),
            );
        }
        page = page
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading("Recent searches"))
                    .child(button("recent-search-clear", "Clear", cx)),
            )
            .child(row);
    }

    let mut genres = div().flex().flex_wrap().gap_3();
    for (label, slug) in BROWSE_GENRES {
        let id = format!("browse:{slug}");
        let action = id.clone();
        genres = genres.child(
            div()
                .id(SharedString::from(id))
                .w(px(164.))
                .h(px(76.))
                .p_3()
                .rounded(px(PANEL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .hover(|s| s.bg(rgb(BG_HOVER)))
                .cursor_pointer()
                .flex()
                .items_end()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                }))
                .child(div().font_weight(FontWeight::BOLD).child(*label)),
        );
    }

    page.child(section_heading("Browse genres")).child(genres)
}
