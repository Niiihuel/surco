use gpui_kit::{component::Selectable, prelude::*, *};
use surco_engine::i18n;
use surco_engine::state::{SearchFilter, Searched};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{
    encore, BG_ELEVATED, CONTROL_RADIUS, DISPLAY_FONT, PANEL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{button, cover, primary_button, text};

use super::{is_current_track, media_card, section_heading, track_row};

const BROWSE_GENRES: &[(&str, &str, u32)] = &[
    ("Rock", "rock", 0xE91429),
    ("Pop", "pop", 0x148A08),
    ("Electronic", "electronic", 0x0D73EC),
    ("Hip-Hop", "hip hop", 0xBC5900),
    ("Jazz", "jazz", 0x477D95),
    ("Indie", "indie", 0xE91429),
    ("Classical", "classical", 0x7D4B32),
    ("Lo-Fi", "lofi", 0x503750),
    ("Latin", "latin", 0xE1118C),
    ("Metal", "metal", 0x777777),
    ("Folk", "folk", 0x006450),
    ("Soul & R&B", "r&b soul", 0xDC148C),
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
        .p_6()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xl().font_weight(FontWeight::BOLD).child(submitted))
                .child(
                    div().flex().gap_1().children(filters.into_iter().map(|(f, id, label)| {
                        let btn = button(id, label, cx);
                        if filter == f { btn.selected(true) } else { btn }
                    })),
                ),
        );

    if searching {
        return page.child(crate::ui::skeleton::search_results_skeleton(app.bridge.state.motion));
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
        let playing_now = app.bridge.state.player.playing;
        let mut list = div().flex().flex_col();
        for (index, track) in found.tracks.iter().take(25).enumerate() {
            let art = app.cover(track.artwork_url.as_deref());
            let is_cur = is_current_track(&app.bridge.state, &track.id);
            let is_liked = app.bridge.state.is_liked(&track.id);
            list = list.child(track_row(
                format!("track:{index}"),
                index,
                track,
                art,
                is_cur,
                playing_now,
                is_liked,
                true,
                cx,
            ));
        }
        page = page.child(section_heading(text("common-songs-heading"))).child(list);
    }

    // Artists shelf
    if matches!(filter, SearchFilter::All | SearchFilter::Artists) && !found.artists.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, artist) in found.artists.iter().take(10).enumerate() {
            shelf = shelf.child(media_card(
                format!("artist:{index}"),
                artist.name.clone(),
                text("common-artists"),
                artist.artwork_url.as_deref(),
                true,
                app,
                cx,
            ));
        }
        page = page.child(section_heading(text("common-artists"))).child(shelf);
    }

    // Albums shelf
    if matches!(filter, SearchFilter::All | SearchFilter::Albums) && !found.albums.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, album) in found.albums.iter().take(10).enumerate() {
            shelf = shelf.child(media_card(
                format!("album:{index}"),
                album.title.clone(),
                album.artist.clone().unwrap_or_default(),
                album.artwork_url.as_deref(),
                false,
                app,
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
        .take(8)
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

    let (browse_heading, recent_heading, clear_label) = match i18n::current() {
        i18n::Language::English => ("Browse all", "Recent searches", "Clear all"),
        i18n::Language::Spanish => ("Explorar todo", "Búsquedas recientes", "Borrar todo"),
    };

    let mut page = div().flex().flex_col().gap_5();

    if !recent.is_empty() {
        let mut row = div().flex().flex_wrap().gap_2();
        for (index, label) in recent {
            let open_id = format!("recent-search:{index}");
            let remove_id = format!("recent-search-remove:{index}");
            row = row.child(
                div()
                    .h(px(36.))
                    .max_w_full()
                    .pl_3p5()
                    .pr_1p5()
                    .rounded_full()
                    .bg(rgb(BG_ELEVATED))
                    .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .id(SharedString::from(format!("browse-recent:{index}")))
                            .min_w_0()
                            .truncate()
                            .cursor_pointer()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(TEXT_PRIMARY))
                            .hover(|s| s.underline())
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: open_id.clone() }, cx);
                            }))
                            .child(label),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("browse-recent-rm:{index}")))
                            .size(px(24.))
                            .flex_shrink_0()
                            .rounded_full()
                            .hover(|s| s.bg(rgba(0xFFFFFF1F)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: remove_id.clone() }, cx);
                            }))
                            .child(glyph("close", 12., TEXT_SECONDARY)),
                    ),
            );
        }
        page = page
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(recent_heading))
                    .child(
                        div()
                            .id("browse-recent-clear")
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT_SECONDARY))
                            .hover(|s| s.underline().text_color(rgb(TEXT_PRIMARY)))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: "recent-search-clear".into(),
                                    },
                                    cx,
                                );
                            }))
                            .child(clear_label),
                    ),
            )
            .child(row);
    }

    let mut genres = div().flex().flex_wrap().gap_4();
    for (label, slug, color_hex) in BROWSE_GENRES {
        let id = format!("browse:{slug}");
        let action = id.clone();
        genres = genres.child(
            div()
                .id(SharedString::from(id))
                .relative()
                .w(px(210.))
                .max_w_full()
                .h(px(124.))
                .p_4()
                .rounded(px(PANEL_RADIUS))
                .overflow_hidden()
                .bg(rgb(*color_hex))
                .hover(|s| s.opacity(0.92))
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                }))
                .child(
                    div()
                        .pr_10()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(*label),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(-14.))
                        .bottom(px(-14.))
                        .size(px(84.))
                        .rounded(px(CONTROL_RADIUS))
                        .bg(rgba(0x00000038))
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(glyph("music", 34., TEXT_PRIMARY)),
                ),
        );
    }

    page.child(
        div()
            .text_2xl()
            .font_family(DISPLAY_FONT)
            .font_weight(FontWeight::BOLD)
            .child(browse_heading),
    )
    .child(genres)
}
