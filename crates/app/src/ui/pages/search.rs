//! Spotify-style filter chips, responsive Top result and Songs, and Browse All genre cards.
//! The Search styling is informed by REA `xpui-routes-search.5906c0c3.css`.

use std::time::Instant;

use gpui_kit::{component::tooltip::Tooltip, prelude::*, *};
use surco_core::Track;
use surco_engine::i18n;
use surco_engine::state::{SearchFilter, Searched, SEARCH_CARD_PREVIEW, SEARCH_SONGS_PREVIEW, SEARCH_TOP_SONGS};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn};
use crate::theme::{
    encore, ACCENT, ACCENT_HOVER, BG_CANVAS, BG_ELEVATED, CONTROL_RADIUS, DISPLAY_FONT,
    PANEL_RADIUS, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{cover, text};

use super::{is_current_track, media_card, section::preview_heading, section_heading, track_duration, track_row};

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
        (SearchFilter::Artists, "search-filter:artists", text("common-artists")),
        (SearchFilter::Albums, "search-filter:albums", text("common-albums")),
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
        return page.child(crate::ui::skeleton::search_results_skeleton(
            app.bridge.state.motion,
        ));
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
    if filter == SearchFilter::All && !found.tracks.is_empty() {
        let top = &found.tracks[0];
        let art = app.cover(top.artwork_url.as_deref());
        let hover = app.card_hover_progress("search-top-result", Instant::now());
        let top_bg = if hover > 0.01 {
            let mix = hover;
            let c = (0x18 as f32 + (0x28 - 0x18) as f32 * mix).round() as u32;
            rgb((c << 16) | (c << 8) | c)
        } else {
            rgb(0x181818)
        };
        let is_cur = is_current_track(&app.bridge.state, &top.id);
        let top_play_action = if is_cur && playing_now {
            "play-pause"
        } else {
            "track:0"
        };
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
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "track:0".into() }, cx);
            }))
            .child(
                div()
                    .size(px(92.))
                    .rounded(px(CONTROL_RADIUS))
                    .overflow_hidden()
                    .shadow_xl()
                    .child(cover(art, px(92.))),
            )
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
                            .child(top.title.clone()),
                    )
                    .child(
                        div()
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
                            .child(div().flex_shrink_0().text_color(rgb(TEXT_SECONDARY)).child("•"))
                            .child(
                                div()
                                    .id("search-top-artist")
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .hover(|s| s.underline())
                                    .truncate()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        cx.stop_propagation();
                                        app.dispatch(
                                            UiAction::Clicked {
                                                id: "do:artist:track:0".into(),
                                            },
                                            cx,
                                        );
                                    }))
                                    .child(top.artist.clone()),
                            ),
                    ),
            )
            .when(hover > 0.01 || (is_cur && playing_now), |d| {
                let opacity = if is_cur && playing_now { 1.0 } else { hover };
                let bottom = 12.0 + 8.0 * opacity;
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
                                    id: top_play_action.into(),
                                },
                                cx,
                            );
                        }))
                        .child(glyph(
                            if is_cur && playing_now { "pause" } else { "play" },
                            18.,
                            BG_CANVAS,
                        )),
                )
            });

        let mut top_songs = div().flex().flex_col();
        for (index, track) in found.tracks.iter().take(SEARCH_TOP_SONGS).enumerate() {
            top_songs = top_songs.child(top_song_row(format!("track:{index}"), track, app, cx));
        }

        page = page.child(
            top_results_layout()
                .child(
                    top_result_column()
                        .child(section_heading(top_label))
                        .child(top_card),
                )
                .child(
                    top_songs_column()
                        .child(preview_heading(text("common-songs-heading"),
                            (found.tracks.len() > SEARCH_TOP_SONGS).then_some("search-songs"), app, cx))
                        .child(top_songs),
                ),
        );
    } else if matches!(filter, SearchFilter::Tracks) && !found.tracks.is_empty() {
        let mut list = div().flex().flex_col();
        for (index, track) in found.tracks.iter().take(SEARCH_SONGS_PREVIEW).enumerate() {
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
        page = page
            .child(preview_heading(text("common-songs-heading"),
                (found.tracks.len() > SEARCH_SONGS_PREVIEW).then_some("search-songs"), app, cx))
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
            .child(preview_heading(text("common-artists"),
                (found.artists.len() > SEARCH_CARD_PREVIEW).then_some("search-artists"), app, cx))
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
            .child(preview_heading(text("common-albums"),
                (found.albums.len() > SEARCH_CARD_PREVIEW).then_some("search-albums"), app, cx))
            .child(shelf);
    }

    page
}

// Put the play affordance over the cover rather than reserving an index column.
// The fixed controls leave room for the title in a pane flanked by both sidebars.
pub(super) fn top_song_row(
    row_id: String,
    track: &Track,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let group: SharedString = format!("tr:{row_id}").into();
    let artist_id = format!("do:artist:{row_id}");
    let artist_element_id = SharedString::from(format!("row-artist:{row_id}"));
    let like_id = format!("do:like:{row_id}");
    let more_id = format!("more:{row_id}");
    let more_element_id = SharedString::from(format!("more-btn:{row_id}"));
    let more_click = more_id.clone();
    let liked = app.bridge.state.is_liked(&track.id);
    let current = is_current_track(&app.bridge.state, &track.id);
    let playing = current && app.bridge.state.player.playing;
    let art = app.cover(track.artwork_url.as_deref());

    div()
        .id(SharedString::from(format!("track-row-ctx:{row_id}")))
        .group(group.clone())
        .w_full()
        .h(px(encore::ROW_HEIGHT))
        .px_2()
        .gap_1()
        .rounded(px(CONTROL_RADIUS))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .flex()
        .items_center()
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                app.open_menu_at(more_id.clone(), event.position, cx);
            }),
        )
        .child(
            div()
                .id(SharedString::from(format!("row-play:{row_id}")))
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: row_id.clone() }, cx);
                }))
                .child(
                    div()
                        .relative()
                        .size(px(40.))
                        .flex_shrink_0()
                        .child(cover(art, px(40.)))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(CONTROL_RADIUS))
                                .bg(rgba(0x00000099))
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(if playing { 1. } else { 0. })
                                .group_hover(group.clone(), |s| s.opacity(1.))
                                .child(glyph(if playing { "pause" } else { "play" }, 14., TEXT_PRIMARY)),
                        ),
                )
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
                                .text_color(rgb(if current { encore::TEXT_BRIGHT_ACCENT } else { TEXT_PRIMARY }))
                                .truncate()
                                .child(track.title.clone()),
                        )
                        .child(
                            div()
                                .id(artist_element_id)
                                .text_xs()
                                .text_color(rgb(TEXT_SECONDARY))
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .truncate()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.dispatch(UiAction::Clicked { id: artist_id.clone() }, cx);
                                }))
                                .child(track.artist.clone()),
                        ),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .opacity(if liked { 1. } else { 0. })
                .group_hover(group.clone(), |s| s.opacity(1.))
                .child(icon_btn(
                    like_id,
                    if liked { "added-circle" } else { "add-circle" },
                    if liked { text("desktop-remove-like") } else { text("common-like") },
                    16., 28., liked, false, cx,
                )),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .child(track_duration(track.duration_ms)),
        )
        .child(
            div()
                .id(more_element_id)
                .size(px(28.))
                .flex_shrink_0()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.))
                .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
                .tooltip(|window, cx| Tooltip::new(text("common-song-options")).build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        app.open_menu_at(more_click.clone(), event.position, cx);
                    }),
                )
                .child(glyph("more", 16., TEXT_SECONDARY)),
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

#[cfg(test)]
mod tests {
    use gpui_kit::{px, FlexWrap, Styled};

    use super::{top_result_column, top_results_layout, top_songs_column};

    #[test]
    fn search_top_results_wrap_before_songs_controls_squeeze() {
        assert_eq!(top_results_layout().style().flex_wrap, Some(FlexWrap::Wrap));
        for (mut column, preferred_width) in [(top_result_column(), 260.), (top_songs_column(), 320.)] {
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
