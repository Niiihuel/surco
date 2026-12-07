//! Spotify-style filter chips, responsive Top result and Songs, and Browse All genre cards.
//! The Search styling is informed by REA `xpui-routes-search.5906c0c3.css`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::{prelude::*, *};
use surco_core::search::{pick_top_result, TopPick};
use surco_core::Track;
use surco_engine::i18n;
use surco_engine::state::{
    SearchFilter, Searched, SEARCH_CARD_PREVIEW, SEARCH_SONGS_PREVIEW, SEARCH_TOP_SONGS,
};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{
    encore, ACCENT, ACCENT_HOVER, BG_CANVAS, BG_ELEVATED, CONTROL_RADIUS, DISPLAY_FONT,
    PANEL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::genres::GENRES;
use crate::ui::text;

use super::detail::{track_table, Table};
use super::{is_current_track, media_card, section::preview_heading, section_heading};

pub(super) fn render_search(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let searching = app.bridge.state.searching;
    let error = app.bridge.state.search_error.clone();
    let filter = app.bridge.state.search_filter;
    let found = app.bridge.state.found.clone();

    let songs_label = match i18n::current() {
        i18n::Language::English => "Songs",
        i18n::Language::Spanish => "Canciones",
    };
    let filters = [
        (SearchFilter::All, "search-filter:all", text("common-all")),
        (SearchFilter::Tracks, "search-filter:tracks", songs_label),
        (
            SearchFilter::Artists,
            "search-filter:artists",
            text("common-artists"),
        ),
        (
            SearchFilter::Albums,
            "search-filter:albums",
            text("common-albums"),
        ),
    ];

    let filter_bar = div()
        .flex()
        .flex_wrap()
        .gap_2()
        .children(filters.into_iter().map(|(f, id, label)| {
            let active = filter == f;
            div()
                .id(id)
                .h(px(32.))
                .px_3p5()
                .rounded_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .bg(if active {
                    rgb(TEXT_PRIMARY)
                } else {
                    rgba(encore::BACKGROUND_TINTED_BASE)
                })
                .text_color(if active {
                    rgb(BG_CANVAS)
                } else {
                    rgb(TEXT_PRIMARY)
                })
                .hover(|s| {
                    s.bg(if active {
                        rgb(0xEAEAEA)
                    } else {
                        rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)
                    })
                })
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: id.into() }, cx);
                }))
                .child(label)
        }));

    let mut page = div().p_6().flex().flex_col().gap_6().child(filter_bar);

    if searching {
        let motion = app.bridge.state.motion;
        let skel = |id| super::skeleton::shimmer_box(id, px(144.).into(), px(22.), 6., motion);
        return match filter {
            SearchFilter::All => page
                .child(
                    top_results_layout()
                        .child(
                            top_result_column()
                                .child(skel("search-top-heading"))
                                .child(super::skeleton::search_top_skeleton(motion)),
                        )
                        .child(
                            top_songs_column()
                                .child(skel("search-tracks-heading"))
                                .child(super::skeleton::search_track_skeleton(
                                    SEARCH_TOP_SONGS,
                                    motion,
                                )),
                        ),
                )
                .child(super::skeleton::home_shelf_skeleton(
                    "sr-artists",
                    SEARCH_CARD_PREVIEW,
                    true,
                    motion,
                ))
                .child(super::skeleton::home_shelf_skeleton(
                    "sr-albums",
                    SEARCH_CARD_PREVIEW,
                    false,
                    motion,
                )),
            SearchFilter::Tracks => page.child(skel("search-tracks-heading")).child(
                super::skeleton::search_track_skeleton(SEARCH_TOP_SONGS, motion),
            ),
            SearchFilter::Artists => page.child(super::skeleton::home_shelf_skeleton(
                "sr-artists",
                SEARCH_CARD_PREVIEW,
                true,
                motion,
            )),
            SearchFilter::Albums => page.child(super::skeleton::home_shelf_skeleton(
                "sr-albums",
                SEARCH_CARD_PREVIEW,
                false,
                motion,
            )),
        };
    }
    if let Some(err) = error {
        return page.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(err));
    }
    if found.tracks.is_empty() && found.artists.is_empty() && found.albums.is_empty() {
        return page.child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("common-no-results")),
        );
    }

    let playing_now = app.bridge.state.player.playing;
    let top_label = match i18n::current() {
        i18n::Language::English => "Top result",
        i18n::Language::Spanish => "Resultado principal",
    };

    // Top result and the first four songs share a row when the pane has room.
    if filter == SearchFilter::All {
        if let Some(pick) = pick_top_result(&app.bridge.state.query, &found) {
            let hover = app.card_hover_progress("search-top-result", Instant::now());
            let top_bg = if hover > 0.01 {
                let mix = hover;
                let c = (0x18 as f32 + (0x28 - 0x18) as f32 * mix).round() as u32;
                rgb((c << 16) | (c << 8) | c)
            } else {
                rgb(0x181818)
            };

            let (art_url, circular, title, card_action, play_action, is_cur, subtitle_el) =
                match pick {
                    TopPick::Artist(idx) => {
                        let artist = &found.artists[idx];
                        let sub = div().flex().items_center().gap_2().text_sm().child(
                            div()
                                .flex_shrink_0()
                                .text_color(rgb(TEXT_SECONDARY))
                                .child(text("common-artist")),
                        );
                        (
                            artist.artwork_url.clone(),
                            true,
                            artist.name.clone(),
                            format!("artist:{idx}"),
                            format!("tile-play:artist:{idx}"),
                            false,
                            sub,
                        )
                    }
                    TopPick::Album(idx) => {
                        let album = &found.albums[idx];
                        let mut sub = div().flex().items_center().gap_2().text_sm().child(
                            div()
                                .flex_shrink_0()
                                .text_color(rgb(TEXT_SECONDARY))
                                .child(text("common-album")),
                        );
                        if let Some(artist) = album.artist.as_ref().filter(|a| !a.is_empty()) {
                            sub = sub
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_color(rgb(TEXT_SECONDARY))
                                        .child("•"),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .truncate()
                                        .child(artist.clone()),
                                );
                        }
                        (
                            album.artwork_url.clone(),
                            false,
                            album.title.clone(),
                            format!("album:{idx}"),
                            format!("tile-play:album:{idx}"),
                            false,
                            sub,
                        )
                    }
                    TopPick::Track(idx) => {
                        let top = &found.tracks[idx];
                        let is_cur = is_current_track(&app.bridge.state, &top.id);
                        let artist_click = format!("do:artist:track:{idx}");
                        let sub = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .child(songs_label),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .child("•"),
                            )
                            .child(
                                div()
                                    .id("search-top-artist")
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .hover(|s| s.underline())
                                    .truncate()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        cx.stop_propagation();
                                        app.dispatch(
                                            UiAction::Clicked {
                                                id: artist_click.clone(),
                                            },
                                            cx,
                                        );
                                    }))
                                    .child(top.artist.clone()),
                            );
                        let play_id = if is_cur && playing_now {
                            "play-pause".to_owned()
                        } else {
                            format!("track:{idx}")
                        };
                        (
                            top.artwork_url.clone(),
                            false,
                            top.title.clone(),
                            format!("track:{idx}"),
                            play_id,
                            is_cur,
                            sub,
                        )
                    }
                };

            let art_url = art_url.as_deref();
            let art = app.cover(art_url);
            let artwork_box = super::skeleton::artwork(
                "search-top-art",
                art,
                art_url.is_some_and(|url| app.bridge.state.cover_coming(url)),
                92.,
                if circular { 46. } else { CONTROL_RADIUS },
                app.bridge.state.motion,
            )
            .shadow_xl();

            let top_card = div()
                .id("search-top-result")
                .relative()
                .w_full()
                .min_h(px(224.))
                .p_5()
                .rounded(px(PANEL_RADIUS))
                .bg(top_bg)
                .cursor_pointer()
                .flex()
                .flex_col()
                .justify_between()
                .gap_4()
                .on_hover(cx.listener(|app, entered: &bool, _, cx| {
                    app.set_card_hover("search-top-result", *entered, cx);
                }))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: card_action.clone(),
                        },
                        cx,
                    );
                }))
                .child(artwork_box)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap_1p5()
                        .pr(px(56.))
                        .child(
                            div()
                                .id("search-top-title")
                                .font_family(DISPLAY_FONT)
                                .text_size(px(28.))
                                .line_height(px(34.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(TEXT_PRIMARY))
                                .hover(|s| s.underline())
                                .truncate()
                                .child(title),
                        )
                        .child(subtitle_el),
                )
                .when(hover > 0.01 || (is_cur && playing_now), |d| {
                    let opacity = if is_cur && playing_now { 1.0 } else { hover };
                    let bottom = 12.0 + 8.0 * opacity;
                    let play_action = play_action.clone();
                    d.child(
                        div()
                            .id("search-top-play")
                            .absolute()
                            .right_5()
                            .bottom(px(bottom))
                            .size(px(encore::CONTROL_BASE))
                            .rounded_full()
                            .bg(rgb(ACCENT))
                            .hover(|s| s.bg(rgb(ACCENT_HOVER)))
                            .shadow_xl()
                            .opacity(opacity)
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: play_action.clone(),
                                    },
                                    cx,
                                );
                            }))
                            .child(glyph(
                                if is_cur && playing_now {
                                    "pause"
                                } else {
                                    "play"
                                },
                                18.,
                                BG_CANVAS,
                            )),
                    )
                });

            let mut layout = top_results_layout().child(
                top_result_column()
                    .child(section_heading(top_label))
                    .child(top_card),
            );
            if !found.tracks.is_empty() {
                let top: Vec<(usize, Track)> = found
                    .tracks
                    .iter()
                    .take(SEARCH_TOP_SONGS)
                    .cloned()
                    .enumerate()
                    .collect();
                let top_songs = songs_list(app, &top, "track", "top", window, cx);
                layout = layout.child(
                    top_songs_column()
                        .child(preview_heading(
                            text("common-songs-heading"),
                            (found.tracks.len() > SEARCH_TOP_SONGS).then_some("search-songs"),
                            app,
                            cx,
                        ))
                        .child(top_songs),
                );
            }
            page = page.child(layout);
        }
    } else if matches!(filter, SearchFilter::Tracks) && !found.tracks.is_empty() {
        let rows_data: Vec<(usize, surco_core::Track)> = found
            .tracks
            .iter()
            .take(SEARCH_SONGS_PREVIEW)
            .cloned()
            .enumerate()
            .collect();
        let list = songs_list(app, &rows_data, "track", "preview", window, cx);
        page = page
            .child(preview_heading(
                text("common-songs-heading"),
                (found.tracks.len() > SEARCH_SONGS_PREVIEW).then_some("search-songs"),
                app,
                cx,
            ))
            .child(list);
    }

    // Artists shelf
    if matches!(filter, SearchFilter::All | SearchFilter::Artists) && !found.artists.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, artist) in found.artists.iter().take(SEARCH_CARD_PREVIEW).enumerate() {
            shelf = shelf.child(media_card(
                format!("artist:{index}"),
                artist.name.clone(),
                text("common-artist"),
                artist.artwork_url.as_deref(),
                true,
                app,
                cx,
            ));
        }
        page = page
            .child(preview_heading(
                text("common-artists"),
                (found.artists.len() > SEARCH_CARD_PREVIEW).then_some("search-artists"),
                app,
                cx,
            ))
            .child(shelf);
    }

    // Albums shelf
    if matches!(filter, SearchFilter::All | SearchFilter::Albums) && !found.albums.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, album) in found.albums.iter().take(SEARCH_CARD_PREVIEW).enumerate() {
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
        page = page
            .child(preview_heading(
                text("common-albums"),
                (found.albums.len() > SEARCH_CARD_PREVIEW).then_some("search-albums"),
                app,
                cx,
            ))
            .child(shelf);
    }

    page
}

/// A search's list of songs: a cover, the title and artist, and the length, with no head, index,
/// album or date. The table takes the width the list drew at last frame (600 until it has drawn).
pub(super) fn songs_list(
    app: &mut SurcoApp,
    rows: &[(usize, Track)],
    row: &'static str,
    key: &str,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let measured = window.use_keyed_state(
        SharedString::from(format!("search-songs-width:{key}")),
        cx,
        |_, _| Rc::new(Cell::new(600.)),
    );
    let width = measured.read(cx).get();
    let cell = measured.read(cx).clone();
    let table = Table {
        row,
        cover: true,
        index: false,
        header: false,
        sortable: false,
        albums: false,
        dates: false,
    };
    track_table(app, None, rows, table, 0., width, cx)
        .relative()
        .child(
            canvas(
                move |bounds, _, _| cell.set(f32::from(bounds.size.width)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
}

fn top_results_layout() -> Div {
    // Flex wraps against the actual center pane, including when either sidebar is resized.
    div().w_full().flex().flex_wrap().gap_6()
}

fn top_result_column() -> Div {
    top_results_column(260., 2.)
}

fn top_songs_column() -> Div {
    top_results_column(320., 3.)
}

fn top_results_column(preferred_width: f32, grow: f32) -> Div {
    // Use a preferred width, not a minimum: a column alone on its line can fit a
    // pane narrower than its basis, and grows to fill that line when there is room.
    div()
        .flex()
        .flex_col()
        .gap_3()
        .flex_basis(px(preferred_width))
        .flex_grow(grow)
        .flex_shrink_1()
        .min_w_0()
}

const BROWSE_COLUMN_MIN: f32 = 160.;
const BROWSE_DESKTOP_GAP: f32 = 16.;

fn browse_columns(content_width: f32) -> u16 {
    let columns = (content_width + BROWSE_DESKTOP_GAP) / (BROWSE_COLUMN_MIN + BROWSE_DESKTOP_GAP);
    (columns as u16).clamp(1, GENRES.len() as u16)
}

pub(crate) fn render_browse(
    app: &mut SurcoApp,
    pane_width: f32,
    cx: &mut Context<SurcoApp>,
) -> Div {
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
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: open_id.clone(),
                                    },
                                    cx,
                                );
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
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: remove_id.clone(),
                                    },
                                    cx,
                                );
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

    let phone = crate::ui::mobile_layout();
    let (columns, gap, height, cover_size) = if phone {
        (2, 12., 100., 60.)
    } else {
        let content_width = pane_width - 2. * crate::ui::center::PAGE_GUTTER;
        let columns = browse_columns(content_width);
        let gap_width = f32::from(columns - 1) * BROWSE_DESKTOP_GAP;
        let tile_width = (content_width - gap_width) / f32::from(columns);
        let height = (tile_width * (124. / 210.)).clamp(104., 144.);
        // Leave the top 40 px for the title and 4 px below the artwork.
        (columns, BROWSE_DESKTOP_GAP, height, height - 44.)
    };
    let mut genres = div().w_full().grid().grid_cols(columns).gap(px(gap));
    for genre in &GENRES {
        let id = format!("browse:{}", genre.query);
        let action = id.clone();
        let artwork = match genre.cover(cover_size) {
            Some(cover) => div()
                .right_2()
                .bottom_1()
                .rounded(px(4.))
                .shadow_sm()
                .child(cover),
            None => record(genre.color, cover_size + 12.)
                .right(px(-18.))
                .bottom(px(-18.)),
        };
        let tile = div()
            .id(SharedString::from(id))
            .relative()
            .min_w_0()
            .h(px(height))
            .p_4()
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .bg(rgb(genre.color))
            .hover(|s| s.opacity(0.92))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
            }))
            .child(artwork.absolute())
            .child(
                div()
                    .relative()
                    .text_size(px(if phone { 16. } else { 20. }))
                    .line_height(px(if phone { 20. } else { 24. }))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(genre.label),
            );
        genres = genres.child(tile);
    }

    page.child(
        div()
            .when(phone, |d| d.text_base())
            .when(!phone, |d| d.text_2xl().font_family(DISPLAY_FONT))
            .font_weight(FontWeight::BOLD)
            .child(browse_heading),
    )
    .child(genres)
}

/// A record: black vinyl, a groove ring and a label in the tile's own colour.
fn record(label: u32, size: f32) -> Div {
    let ring = |fraction: f32| {
        div()
            .absolute()
            .size(px(size * fraction))
            .left(px(size * (1. - fraction) / 2.))
            .top(px(size * (1. - fraction) / 2.))
            .rounded_full()
            .border_1()
            .border_color(rgba(0xFFFFFF14))
    };
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0x111111))
        .shadow_lg()
        .child(ring(0.82))
        .child(ring(0.64))
        .child(
            div()
                .absolute()
                .size(px(size * 0.36))
                .left(px(size * 0.32))
                .top(px(size * 0.32))
                .rounded_full()
                .bg(rgb(label))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(size * 0.07)).rounded_full().bg(rgb(0x111111))),
        )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, FlexWrap, Styled};

    use super::{browse_columns, top_result_column, top_results_layout, top_songs_column, GENRES};

    #[test]
    fn browse_columns_are_limited_by_available_pane_width_and_genre_count() {
        assert_eq!(browse_columns(240.), 1);
        assert_eq!(browse_columns(336.), 2);
        assert_eq!(browse_columns(511.), 2);
        assert_eq!(browse_columns(512.), 3);
        assert_eq!(browse_columns(688.), 4);
        assert_eq!(usize::from(browse_columns(3840.)), GENRES.len());
    }

    #[test]
    fn search_top_results_wrap_before_songs_controls_squeeze() {
        assert_eq!(top_results_layout().style().flex_wrap, Some(FlexWrap::Wrap));
        for (mut column, preferred_width) in
            [(top_result_column(), 260.), (top_songs_column(), 320.)]
        {
            let style = column.style();
            // Flex line breaking uses these preferred sizes plus the gap. On its own
            // line each column must also be able to fill (or shrink to) the pane.
            assert_eq!(style.flex_basis, Some(px(preferred_width).into()));
            assert_eq!(style.min_size.width, Some(px(0.).into()));
            assert_eq!(style.flex_shrink, Some(1.));
            assert!(style.flex_grow.unwrap_or_default() > 0.);
        }
    }
}
