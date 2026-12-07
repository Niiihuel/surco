use std::{cell::Cell, rc::Rc, sync::Arc, time::Instant};

use chrono::{Datelike, Timelike, Weekday};
use gpui_kit::{
    component::button::{Button, ButtonVariants},
    prelude::*,
    *,
};
use surco_engine::state::{
    greeting, Entry, MixKind, Page, HOME_CARD_PREVIEW, HOME_RELEASE_PREVIEW,
};
use surco_engine::{i18n, UiAction};

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{
    encore, ACCENT, ACCENT_AVATAR, ACCENT_HOVER, BG_CANVAS, BG_CONTROL, BG_ELEVATED, BG_SURFACE,
    CONTROL_RADIUS, PANEL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{button, cover, fade_in, primary_button, skeleton, text};

use super::{media_card, section::show_all};

mod filters;
use filters::{Available, Category};

const MIX_ACCENTS: &[u32] = &[0xD8895B, 0x4C8EDA, 0xA8B5C8, 0x62A87C, 0x4CA3DD, 0xD96B9B];
const TALL_GRADIENTS: &[(u32, u32)] = &[
    (0x3D2E48, 0x16141A),
    (0x4E5156, 0x1A1B1E),
    (0x2D454B, 0x141C1E),
];
const MOBILE_HEADER_ROW: f32 = 56.;
const MOBILE_HEADER_FADE: f32 = 112.;
const QUICK_TILES: usize = 8;

/// A Quick Access tile: a recent entry, or a library entry filling the slots the recents leave.
struct QuickTile {
    key: String,
    title: String,
    artwork: Option<String>,
    open: String,
    play: Option<String>,
    liked: bool,
}

pub(super) fn render(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let now = Instant::now();
    let wash = app.bridge.state.home_wash(now);
    // Preserve the engine's animated alpha, including the transition back to
    // the default wash when a Quick Access cover has no extracted tint.
    // Spotify's backdrop: the cover's color over gray, the tint fading in with the wash.
    let base = rgb(0x535353).blend(rgba(u32::from_be_bytes([
        wash.r,
        wash.g,
        wash.b,
        (wash.a as f32 / 150.0 * 255.0) as u8,
    ])));
    let sticky_bg = base.blend(rgba(0x00000099));
    let phone = crate::ui::mobile_layout();
    let top = if phone { crate::safe_area().0 } else { 0. };
    let mobile_header_height = top + MOBILE_HEADER_ROW;
    let stuck_state =
        window.use_keyed_state("home-sticky-pills", cx, |_, _| Rc::new(Cell::new(false)));
    let stuck = stuck_state.read(cx).clone();
    let pills_bottom = Rc::new(Cell::new(None::<Pixels>));
    let reduce_motion = app.bridge.state.settings.reduce_motion;

    let local_now = chrono::Local::now();
    let hour = local_now.hour();
    let greet = greeting(hour);
    let moment_title = localized_moment_title(local_now.weekday(), hour);

    let recent: Vec<_> = app
        .bridge
        .state
        .collection
        .recent
        .iter()
        .take(QUICK_TILES)
        .enumerate()
        .map(|(i, e)| {
            (
                i,
                Category::for_entry(e),
                e.title().to_owned(),
                e.artwork().clone(),
            )
        })
        .collect();
    let heard: Vec<_> = app
        .bridge
        .state
        .collection
        .heard
        .iter()
        .take(HOME_CARD_PREVIEW)
        .cloned()
        .collect();
    let mixes = app.bridge.state.mixes();
    let because = app.bridge.state.because.clone();
    let recent_picks = app.bridge.state.recent_picks.clone();
    let picked_artists = app.bridge.state.picked_artists.clone();
    let favorite_artists = app.bridge.state.favorite_artists.clone();
    let picked_albums = app.bridge.state.picked_albums.clone();
    let fans_of = app.bridge.state.fans_of.clone();
    let more_of = app.bridge.state.more_of.clone();
    let [tracks_loading, artists_loading, albums_loading] = app.bridge.state.picks_coming;
    let picks_loading = tracks_loading || artists_loading || albums_loading;
    let has_plays = !app.bridge.state.collection.plays.is_empty();
    let editorial_available = because.iter().take(3).any(|(_, tracks)| !tracks.is_empty());
    let available = Available {
        music: !heard.is_empty()
            || !recent_picks.is_empty()
            || !picked_albums.is_empty()
            || more_of
                .as_ref()
                .is_some_and(|(_, albums)| !albums.is_empty())
            || fans_of.iter().take(2).any(|(_, albums)| !albums.is_empty())
            || recent
                .iter()
                .any(|(_, category, _, _)| *category == Category::Music),
        mixes: !mixes.is_empty() || editorial_available,
        artists: !picked_artists.is_empty()
            || !favorite_artists.is_empty()
            || recent
                .iter()
                .any(|(_, category, _, _)| *category == Category::Artists),
    };
    let requested = cx.try_global::<Category>().copied().unwrap_or_default();
    let selected = available.selection(requested);
    // Keep the original recent indices: the engine resolves both navigation
    // and cover tints against the unfiltered collection.
    let recent: Vec<_> = recent
        .into_iter()
        .filter(|(_, category, _, _)| selected.includes(*category))
        .collect();
    let mut tiles: Vec<QuickTile> = recent
        .into_iter()
        .map(|(index, _, title, artwork)| QuickTile {
            key: index.to_string(),
            title,
            artwork,
            open: format!("recent:{index}"),
            play: Some(format!("tile-play:recent:{index}")),
            liked: false,
        })
        .collect();
    // Spotify's Quick Access is full: library entries fill the slots the recents leave.
    if tiles.len() < QUICK_TILES {
        let library = &app.bridge.state.collection;
        let shown_artists: Vec<&str> = app
            .bridge
            .state
            .collection
            .recent
            .iter()
            .take(QUICK_TILES)
            .filter_map(|entry| match entry {
                Entry::Artist(artist) => Some(artist.id.as_str()),
                Entry::Album(_) => None,
            })
            .collect();
        let mut fill = Vec::new();
        if selected.includes(Category::Music) && !library.liked.is_empty() {
            fill.push(QuickTile {
                key: "liked".into(),
                title: text("common-liked-songs").to_owned(),
                artwork: None,
                open: "liked".into(),
                play: None,
                liked: true,
            });
        }
        if selected.includes(Category::Music) {
            for (index, playlist) in library.playlists.iter().enumerate() {
                fill.push(QuickTile {
                    key: format!("playlist:{index}"),
                    title: playlist.name.clone(),
                    artwork: playlist.cover().cloned(),
                    open: format!("playlist:{index}"),
                    play: None,
                    liked: false,
                });
            }
        }
        if selected.includes(Category::Artists) {
            for (index, entry) in library.kept.iter().enumerate() {
                if let Entry::Artist(artist) = entry {
                    if !shown_artists.contains(&artist.id.as_str()) {
                        fill.push(QuickTile {
                            key: format!("kept:{index}"),
                            title: entry.title().to_owned(),
                            artwork: entry.artwork().clone(),
                            open: format!("kept:{index}"),
                            play: Some(format!("tile-play:kept:{index}")),
                            liked: false,
                        });
                    }
                }
            }
        }
        tiles.extend(fill);
    }
    tiles.truncate(QUICK_TILES);
    let show_mixes = selected.includes(Category::Mixes);
    let show_music = selected.includes(Category::Music);
    let show_artists = selected.includes(Category::Artists);

    // Quick Access starts below the fixed phone header or the scrolling desktop header.
    let mut top_section = div()
        .w_full()
        .px_6()
        .pt_5()
        .pb_5()
        .flex()
        .flex_col()
        .gap_4()
        .when(phone, |d| d.px_4().pt(px(mobile_header_height + 8.)).pb_4())
        .when(!phone, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(30.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(greet),
                    )
                    .when(has_plays, |d| {
                        d.child(
                            div()
                                .id("home-replay")
                                .px_3p5()
                                .py_1p5()
                                .rounded_full()
                                .bg(rgba(0xFFFFFF1A))
                                .hover(|s| s.bg(rgba(0xFFFFFF2A)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.dispatch(
                                        UiAction::Clicked {
                                            id: "replay".into(),
                                        },
                                        cx,
                                    );
                                }))
                                .child(glyph("replay", 13., TEXT_PRIMARY))
                                .child("Replay"),
                        )
                    }),
            )
        })
        .when(!phone, |d| {
            d.child({
                let pills_bottom = pills_bottom.clone();
                div()
                    .relative()
                    .child(category_pills(&available, selected, "home-pill", cx))
                    .child(
                        canvas(
                            move |bounds, _, _| pills_bottom.set(Some(bounds.bottom())),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .size_0(),
                    )
            })
        });

    if !tiles.is_empty() {
        // Spotify drops Quick Access to two columns when the centre pane is narrow.
        let columns = if !phone && width - 48. >= 4. * 200. + 3. * 8. {
            4
        } else {
            2
        };
        // Whole rows only, so no hole is left; fewer than one row shows as it is.
        let shown = if tiles.len() >= columns {
            tiles.len() - tiles.len() % columns
        } else {
            tiles.len()
        };
        let mut grid = div().flex().flex_col().gap_2();
        for chunk in tiles[..shown].chunks(columns) {
            let mut row = div().w_full().flex().gap_2();
            for tile in chunk {
                let art = if tile.liked {
                    div()
                        .size(px(52.))
                        .flex_shrink_0()
                        .rounded(px(CONTROL_RADIUS))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(linear_gradient(
                            135.0,
                            linear_color_stop(rgb(0x450AF5), 0.0),
                            linear_color_stop(rgb(0x8E8EE5), 1.0),
                        ))
                        .child(glyph("heart-fill", 20., TEXT_PRIMARY))
                } else {
                    cover(app.cover(tile.artwork.as_deref()), px(52.))
                };
                let open_id = tile.open.clone();
                let hover_id = open_id.clone();
                let group_id: SharedString = format!("quick:{}", tile.key).into();
                let play = tile.play.clone().map(|play_id| {
                    div()
                        .id(SharedString::from(format!("quick-play:{}", tile.key)))
                        .size(px(34.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(ACCENT))
                        .hover(|s| s.bg(rgb(ACCENT_HOVER)))
                        .shadow_lg()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(0.)
                        .group_hover(group_id.clone(), |s| s.opacity(1.))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.dispatch(
                                UiAction::Clicked {
                                    id: play_id.clone(),
                                },
                                cx,
                            );
                        }))
                        .child(glyph("play", 14., BG_CANVAS))
                });
                row = row.child(
                    div()
                        .id(SharedString::from(format!("quick-tile:{}", tile.key)))
                        .group(group_id.clone())
                        .flex_1()
                        .min_w_0()
                        .h(px(52.))
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .pr_2p5()
                        .rounded(px(CONTROL_RADIUS))
                        .overflow_hidden()
                        .bg(rgba(encore::BACKGROUND_TINTED_BASE))
                        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
                        .on_hover(cx.listener(move |app, entered: &bool, _, cx| {
                            app.point_at(entered.then_some(hover_id.as_str()), cx);
                        }))
                        .child(
                            div()
                                .id(SharedString::from(format!("quick-open:{}", tile.key)))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .cursor_pointer()
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.dispatch(
                                        UiAction::Clicked {
                                            id: open_id.clone(),
                                        },
                                        cx,
                                    );
                                }))
                                .child(art)
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .truncate()
                                        .child(tile.title.clone()),
                                ),
                        )
                        .children(play),
                );
            }
            for _ in chunk.len()..columns {
                row = row.child(div().flex_1());
            }
            grid = grid.child(row);
        }
        top_section = top_section.child(grid);
    }

    let mut body = div()
        .px_6()
        .when(phone, |d| d.px_4())
        .pb_8()
        .flex()
        .flex_col()
        .gap_7();

    // Featured "TU MOMENTO" hero banner with 2x2 collage art
    if let Some((moment_idx, moment_mix)) = mixes
        .iter()
        .enumerate()
        .find(|(_, m)| show_mixes && matches!(m.kind, MixKind::Moment))
    {
        let covers: Vec<_> = moment_mix
            .covers()
            .into_iter()
            .take(4)
            .filter_map(|u| app.cover(Some(u.as_str())))
            .collect();
        let art_widget = if covers.len() >= 4 {
            div()
                .size(px(116.))
                .flex_shrink_0()
                .rounded(px(CONTROL_RADIUS))
                .overflow_hidden()
                .shadow_xl()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .child(fade_in(
                            img(covers[0].clone())
                                .size(px(58.))
                                .rounded_tl(px(CONTROL_RADIUS))
                                .object_fit(ObjectFit::Cover),
                            &covers[0],
                        ))
                        .child(fade_in(
                            img(covers[1].clone())
                                .size(px(58.))
                                .rounded_tr(px(CONTROL_RADIUS))
                                .object_fit(ObjectFit::Cover),
                            &covers[1],
                        )),
                )
                .child(
                    div()
                        .flex()
                        .child(fade_in(
                            img(covers[2].clone())
                                .size(px(58.))
                                .rounded_bl(px(CONTROL_RADIUS))
                                .object_fit(ObjectFit::Cover),
                            &covers[2],
                        ))
                        .child(fade_in(
                            img(covers[3].clone())
                                .size(px(58.))
                                .rounded_br(px(CONTROL_RADIUS))
                                .object_fit(ObjectFit::Cover),
                            &covers[3],
                        )),
                )
                .into_any_element()
        } else {
            div()
                .rounded(px(CONTROL_RADIUS))
                .overflow_hidden()
                .shadow_xl()
                .child(cover(covers.into_iter().next(), px(116.)))
                .into_any_element()
        };

        let artists_line = moment_mix.artists(3).join(", ");
        let open_id = format!("made:{moment_idx}");
        let play_id = format!("tile-play:made:{moment_idx}");
        body = body.child(
            div()
                .id("home-moment-banner")
                .w_full()
                .p(px(if crate::ui::mobile_layout() { 16. } else { 20. }))
                .rounded(px(PANEL_RADIUS))
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgb(0xE08E45), 0.0),
                    linear_color_stop(rgb(0x7B4CE2), 1.0),
                ))
                .flex()
                .items_center()
                .gap_5()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: open_id.clone(),
                        },
                        cx,
                    );
                }))
                .child(art_widget)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(0xFFFFFFCC))
                                .child(text("desktop-moment").to_uppercase()),
                        )
                        .child(
                            div()
                                // A phone's banner is half as wide: the title steps down to stay on two lines.
                                .text_size(px(if crate::ui::mobile_layout() { 20. } else { 28. }))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(TEXT_PRIMARY))
                                .child(moment_title),
                        )
                        .when(!artists_line.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_sm()
                                    .text_color(rgba(0xFFFFFFDD))
                                    .truncate()
                                    .child(artists_line),
                            )
                        }),
                )
                .child(
                    div()
                        .id("home-moment-play")
                        .size(px(48.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(TEXT_PRIMARY))
                        .hover(|s| s.bg(rgb(0xEAEAEA)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .shadow_xl()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.dispatch(
                                UiAction::Clicked {
                                    id: play_id.clone(),
                                },
                                cx,
                            );
                        }))
                        .child(glyph("play", 20., BG_CANVAS)),
                ),
        );
    }

    // Horizontal Carousel: "Hecho para vos / Tus mixes"
    let card_mixes: Vec<_> = mixes
        .iter()
        .enumerate()
        .filter(|(_, m)| !matches!(m.kind, MixKind::Moment))
        .collect();
    if show_mixes && !card_mixes.is_empty() {
        let total = card_mixes.len();
        let mut cards = Vec::new();
        for (slot, (index, mix)) in card_mixes.into_iter().enumerate() {
            let (badge_title, card_title, subtitle) = match &mix.kind {
                MixKind::Artist(seed) => (
                    seed.artist.clone(),
                    format!("Mix · {}", seed.artist),
                    mix.artists(3).join(", "),
                ),
                MixKind::Repeat => (
                    text("desktop-mix-repeat").to_owned(),
                    text("desktop-mix-repeat").to_owned(),
                    text("desktop-mix-repeat-detail").to_owned(),
                ),
                MixKind::Moment => continue,
            };
            let art = app.cover(mix.tracks.first().and_then(|t| t.artwork_url.as_deref()));
            let stripe = MIX_ACCENTS[slot % MIX_ACCENTS.len()];
            let id = format!("made:{index}");
            let action = id.clone();
            let play_action = format!("tile-play:made:{index}");
            let hover_key = format!("mix:{index}");
            let hover_key_cb = hover_key.clone();
            let hover = app.card_hover_progress(&hover_key, now);
            let bg_alpha = (hover * 255.0).round() as u32;
            let card_bg = rgba((encore::BACKGROUND_HIGHLIGHT << 8) | bg_alpha);
            cards.push(
                div()
                    .id(SharedString::from(id))
                    .w(px(184.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2p5()
                    .rounded(px(encore::RADIUS_LG))
                    .bg(card_bg)
                    .cursor_pointer()
                    .on_hover(cx.listener(move |app, entered: &bool, _, cx| {
                        app.set_card_hover(&hover_key_cb, *entered, cx);
                    }))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                    }))
                    .child(
                        div()
                            .relative()
                            .size(px(164.))
                            .rounded(px(CONTROL_RADIUS))
                            .overflow_hidden()
                            .shadow_md()
                            .bg(rgb(BG_CONTROL))
                            .children(art.map(|image| {
                                fade_in(
                                    img(image.clone())
                                        .size_full()
                                        .object_fit(ObjectFit::Cover)
                                        .rounded(px(CONTROL_RADIUS)),
                                    &image,
                                )
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .p_2p5()
                                    .pb_3()
                                    .bg(linear_gradient(
                                        180.0,
                                        linear_color_stop(rgba(0x00000000), 0.0),
                                        linear_color_stop(rgba(0x000000D4), 1.0),
                                    ))
                                    .flex()
                                    .items_end()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgba(0xFFFFFFCC))
                                                    .child("MIX"),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(TEXT_PRIMARY))
                                                    .truncate()
                                                    .child(badge_title),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(px(3.))
                                            .bg(rgb(stripe))
                                            .font_family(crate::theme::DISPLAY_FONT)
                                            .text_xs()
                                            .text_color(rgb(BG_CANVAS))
                                            .child(format!("{:02}", slot + 1)),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .h(px(4.))
                                    .bg(rgb(stripe)),
                            )
                            .when(hover > 0.01, |d| {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("mix-play:{index}")))
                                        .absolute()
                                        .right_2()
                                        .bottom(px(6.0 + 8.0 * hover))
                                        .size(px(46.))
                                        .rounded_full()
                                        .bg(rgb(ACCENT))
                                        .hover(|s| s.bg(rgb(ACCENT_HOVER)))
                                        .shadow_xl()
                                        .opacity(hover)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            cx.stop_propagation();
                                            app.dispatch(
                                                UiAction::Clicked {
                                                    id: play_action.clone(),
                                                },
                                                cx,
                                            );
                                        }))
                                        .child(glyph("play", 18., BG_CANVAS)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("mix-title")
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .hover(|s| s.underline())
                            .truncate()
                            .child(card_title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_SECONDARY))
                            .truncate()
                            .child(subtitle),
                    )
                    .into_any_element(),
            );
        }
        body = body.child(horizontal_shelf(
            "shelf-mixes",
            ShelfHeader::plain(
                Some(text("desktop-made-for-you")),
                text("desktop-your-mixes"),
            )
            .section("mixes", total),
            cards,
            app,
            cx,
        ));
    }

    // Horizontal Carousel: "Volver a escuchar" (recently played tracks)
    if show_music && !heard.is_empty() {
        let mut cards = Vec::new();
        for (index, track) in heard.iter().enumerate() {
            cards.push(
                media_card(
                    format!("heard:{index}"),
                    track.title.clone(),
                    track.artist.clone(),
                    track.artwork_url.as_deref(),
                    false,
                    app,
                    cx,
                )
                .into_any_element(),
            );
        }
        body = body.child(horizontal_shelf(
            "shelf-heard",
            ShelfHeader::plain(None, text("desktop-listen-again"))
                .section("heard", app.bridge.state.collection.heard.len()),
            cards,
            app,
            cx,
        ));
    }

    // Horizontal Carousel: "Your favorite artists", the artists played most
    if show_artists && !favorite_artists.is_empty() {
        let mut cards = Vec::new();
        for (index, artist) in favorite_artists.iter().take(HOME_CARD_PREVIEW).enumerate() {
            cards.push(
                media_card(
                    format!("fav-artist:{index}"),
                    artist.name.clone(),
                    text("common-artist"),
                    artist.artwork_url.as_deref(),
                    true,
                    app,
                    cx,
                )
                .into_any_element(),
            );
        }
        body = body.child(horizontal_shelf(
            "shelf-favorite-artists",
            ShelfHeader::plain(None, text("desktop-favorite-artists"))
                .section("favorite-artists", favorite_artists.len()),
            cards,
            app,
            cx,
        ));
    }

    // Horizontal Carousel: "Artistas para descubrir" (circular artist portraits matching Image#9)
    if show_artists && !picked_artists.is_empty() {
        let mut cards = Vec::new();
        for (index, artist) in picked_artists.iter().take(HOME_CARD_PREVIEW).enumerate() {
            cards.push(
                media_card(
                    format!("pick-artist:{index}"),
                    artist.name.clone(),
                    text("common-artist"),
                    artist.artwork_url.as_deref(),
                    true,
                    app,
                    cx,
                )
                .into_any_element(),
            );
        }
        body = body.child(horizontal_shelf(
            "shelf-artists",
            ShelfHeader::plain(None, text("desktop-artists-to-discover"))
                .section("picked-artists", picked_artists.len()),
            cards,
            app,
            cx,
        ));
    } else if show_artists && (artists_loading || (selected == Category::All && picks_loading)) {
        body = body.child(skeleton::home_shelf_skeleton(
            "artists",
            6,
            true,
            app.bridge.state.motion,
        ));
    }

    // Horizontal Carousel: "Inspirado en lo que escuchaste hace poco / Recomendado para hoy"
    if show_music && !recent_picks.is_empty() {
        let mut cards = Vec::new();
        for (index, track) in recent_picks.iter().take(HOME_CARD_PREVIEW).enumerate() {
            cards.push(
                media_card(
                    format!("today:{index}"),
                    track.title.clone(),
                    track.artist.clone(),
                    track.artwork_url.as_deref(),
                    false,
                    app,
                    cx,
                )
                .into_any_element(),
            );
        }
        body = body.child(horizontal_shelf(
            "shelf-today",
            ShelfHeader::plain(
                Some(text("desktop-inspired-recent")),
                text("desktop-recommended-today"),
            )
            .section("today", recent_picks.len()),
            cards,
            app,
            cx,
        ));
    } else if show_music && (tracks_loading || (selected == Category::All && picks_loading)) {
        body = body.child(skeleton::home_shelf_skeleton(
            "today",
            6,
            false,
            app.bridge.state.motion,
        ));
    }

    // Editorial radios: "Made for you" preview cards in a two-column grid.
    if show_mixes && editorial_available {
        let mix_offset = usize::from(!app.bridge.state.mix.is_empty());
        let playing_now = app.bridge.state.player.playing;
        let current_id = app.bridge.state.current().map(|t| t.id.clone());
        let mut tall_cards = Vec::new();
        let mut artist_mix_slot = 0usize;
        for (idx, (seed, tracks)) in because.into_iter().enumerate() {
            if tracks.is_empty() {
                continue;
            }
            let mix_idx = mix_offset + artist_mix_slot;
            artist_mix_slot += 1;
            // Slot 0 previews the seed; slot n previews tracks[n - 1], capped at nine tracks.
            let slot_count = 1 + tracks.len().min(9);
            let slot_state = window.use_keyed_state(
                SharedString::from(format!("preview-slot:{idx}")),
                cx,
                |_, _| Rc::new(Cell::new(0usize)),
            );
            let slot_cell = slot_state.read(cx).clone();
            let slot = slot_cell.get() % slot_count;
            let slot_track = slot.checked_sub(1).and_then(|n| tracks.get(n));
            let (slot_title, slot_id, slot_art_src) = match slot_track {
                Some(t) => (t.title.clone(), t.id.clone(), t.artwork_url.clone()),
                None => (
                    seed.title.clone(),
                    seed.id.clone(),
                    seed.artwork_url.clone(),
                ),
            };
            let large_bg = slot_art_src
                .as_deref()
                .map(surco_engine::state::large_cover);
            let bg_art = app
                .cover(large_bg.as_deref())
                .or_else(|| app.cover(slot_art_src.as_deref()));
            let mini_art = app.cover(seed.artwork_url.as_deref());
            let (top_c, bot_c) = TALL_GRADIENTS[idx % TALL_GRADIENTS.len()];

            let mut artist_links: Vec<(String, String)> = Vec::new();
            for (slot, t) in tracks.iter().enumerate() {
                if !artist_links.iter().any(|(name, _)| name == &t.artist) {
                    artist_links.push((
                        t.artist.clone(),
                        format!("do:artist:because:{idx}:{}", slot + 1),
                    ));
                }
                if artist_links.len() >= 4 {
                    break;
                }
            }

            let open_mix_id = format!("made:{mix_idx}");
            let play_mix_id = format!("tile-play:made:{mix_idx}");
            let preview_id = format!("because:{idx}:{slot}");
            let like_id = format!("do:like:because:{idx}:{slot}");
            let more_id = format!("more:because:{idx}:{slot}");
            let slot_liked = app.bridge.state.is_liked(&slot_id);
            let playing_slot = playing_now && current_id.as_deref() == Some(slot_id.as_str());
            let playing_radio = playing_now
                && current_id
                    .as_deref()
                    .is_some_and(|cid| cid == seed.id || tracks.iter().any(|t| t.id == cid));
            let play_btn_action = if playing_radio {
                "play-pause".to_owned()
            } else {
                play_mix_id
            };
            let preview_btn_action = if playing_slot {
                "play-pause".to_owned()
            } else {
                preview_id
            };

            let mut artists_row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_1()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(TEXT_PRIMARY));
            let total_artists = artist_links.len();
            for (a_idx, (artist_name, artist_action)) in artist_links.into_iter().enumerate() {
                let suffix = if a_idx + 1 < total_artists { "," } else { "" };
                artists_row = artists_row.child(
                    div()
                        .id(SharedString::from(format!("tall-artist:{idx}:{a_idx}")))
                        .cursor_pointer()
                        .hover(|s| s.underline().text_color(rgb(TEXT_PRIMARY)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.dispatch(
                                UiAction::Clicked {
                                    id: artist_action.clone(),
                                },
                                cx,
                            );
                        }))
                        .child(format!("{artist_name}{suffix}")),
                );
            }

            let hover_key = format!("preview:{idx}");
            let hover_key_cb = hover_key.clone();
            // Playing cards stay expanded, as Spotify does; reduce-motion snaps inside set_card_hover.
            let hover = app.card_hover_progress(&hover_key, now);
            let expanded = if playing_radio { 1.0 } else { hover };
            let bg_layer = bg_art.map(|photo| {
                let layer = div()
                    .absolute()
                    .inset_0()
                    .rounded(px(PANEL_RADIUS))
                    .overflow_hidden()
                    .child(fade_in(
                        img(photo.clone())
                            .size_full()
                            .rounded(px(PANEL_RADIUS))
                            .object_fit(ObjectFit::Cover),
                        &photo,
                    ));
                if reduce_motion {
                    layer.into_any_element()
                } else {
                    layer
                        .with_animation(
                            SharedString::from(format!("preview-bg:{idx}:{slot}")),
                            Animation::new(encore::MOTION_SLOW).with_easing(ease_in_out),
                            |el, opacity| el.opacity(opacity),
                        )
                        .into_any_element()
                }
            });
            let prev_cell = slot_cell.clone();
            let prev_stepper = (slot > 0 && expanded >= 0.05).then(|| {
                div()
                    .id(SharedString::from(format!("preview-prev:{idx}")))
                    .absolute()
                    .left_4()
                    .top(px(224.))
                    .size(px(32.))
                    .rounded_full()
                    .bg(rgba(0x00000099))
                    .hover(|s| s.bg(rgba(0x000000CC)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(expanded)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        prev_cell.set(slot - 1);
                        cx.notify();
                    }))
                    .child(glyph("chevron-left", 16., TEXT_PRIMARY))
            });
            let next_cell = slot_cell.clone();
            let next_stepper = (expanded >= 0.05).then(|| {
                div()
                    .id(SharedString::from(format!("preview-next:{idx}")))
                    .absolute()
                    .right_4()
                    .top(px(224.))
                    .size(px(32.))
                    .rounded_full()
                    .bg(rgba(0x00000099))
                    .hover(|s| s.bg(rgba(0x000000CC)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(expanded)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        next_cell.set((slot + 1) % slot_count);
                        cx.notify();
                    }))
                    .child(glyph("chevron-right", 16., TEXT_PRIMARY))
            });

            let card = div()
                .id(SharedString::from(format!("tall-discovery:{idx}")))
                .relative()
                .w_full()
                .min_w_0()
                .h(px(480.))
                .p_5()
                .flex()
                .flex_col()
                .justify_between()
                .rounded(px(PANEL_RADIUS))
                .overflow_hidden()
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgb(top_c), 0.0),
                    linear_color_stop(rgb(bot_c), 1.0),
                ))
                .cursor_pointer()
                .on_hover(cx.listener(move |app, entered: &bool, _, cx| {
                    app.set_card_hover(&hover_key_cb, *entered, cx);
                }))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: open_mix_id.clone() }, cx);
                }))
                .children(bg_layer)
                .child(div().absolute().inset_0().rounded(px(PANEL_RADIUS)).bg(rgba(0x00000033)))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(160.))
                        .rounded_t(px(PANEL_RADIUS))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(rgba(0x00000080), 0.0),
                            linear_color_stop(rgba(0x00000000), 1.0),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(264.))
                        .rounded_b(px(PANEL_RADIUS))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(rgba(0x00000000), 0.0),
                            linear_color_stop(rgba(0x000000B3), 1.0),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .child(
                            div()
                                .rounded(px(4.))
                                .overflow_hidden()
                                .shadow_lg()
                                .child(cover(mini_art, px(72.))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("editorial-radio-title:{idx}")))
                                        .text_size(px(28.))
                                        .line_height(px(32.))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .hover(|s| s.underline())
                                        .line_clamp(2)
                                        .child(format!("{} Radio", seed.title)),
                                )
                                .child(
                                    div()
                                        .text_base()
                                        .text_color(rgba(0xFFFFFFB3))
                                        .child(format!("{} • Surco", text("common-playlist"))),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        // Spotify: the artists line rises as the controls slide in under it.
                        .child(artists_row)
                        .child(
                            div()
                                .h(px(72. * expanded))
                                .w_full()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .justify_end()
                                .pt(px(24.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .opacity(expanded)
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("tall-preview:{idx}")))
                                                .h(px(32.))
                                                .min_w_0()
                                                .max_w(px(220.))
                                                .px_3()
                                                .rounded_full()
                                                .bg(rgba(0x00000080))
                                                .hover(|s| s.bg(rgba(0x000000B3)))
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .text_base()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(TEXT_PRIMARY))
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                .on_click(cx.listener(move |app, _, _, cx| {
                                                    cx.stop_propagation();
                                                    app.dispatch(UiAction::Clicked { id: preview_btn_action.clone() }, cx);
                                                }))
                                                .child(glyph(
                                                    if playing_slot { "pause" } else { "volume-high" },
                                                    16.,
                                                    if playing_slot { ACCENT } else { TEXT_PRIMARY },
                                                ))
                                                .child(div().min_w_0().truncate().child(slot_title)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_4()
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!("tall-more:{idx}")))
                                                        .size(px(32.))
                                                        .rounded_full()
                                                        .hover(|s| s.bg(rgba(0xFFFFFF22)))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(move |app, ev: &MouseDownEvent, _, cx| {
                                                                cx.stop_propagation();
                                                                app.open_menu_at(more_id.clone(), ev.position, cx);
                                                            }),
                                                        )
                                                        .child(glyph("more", 24., TEXT_PRIMARY)),
                                                )
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!("tall-like:{idx}")))
                                                        .size(px(32.))
                                                        .rounded_full()
                                                        .hover(|s| s.bg(rgba(0xFFFFFF22)))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                        .on_click(cx.listener(move |app, _, _, cx| {
                                                            cx.stop_propagation();
                                                            app.dispatch(UiAction::Clicked { id: like_id.clone() }, cx);
                                                        }))
                                                        .child(glyph(
                                                            if slot_liked { "added-circle" } else { "add-circle" },
                                                            24.,
                                                            if slot_liked { ACCENT } else { TEXT_PRIMARY },
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!("tall-play:{idx}")))
                                                        .size(px(48.))
                                                        .rounded_full()
                                                        .bg(rgb(TEXT_PRIMARY))
                                                        .hover(|s| s.bg(rgb(0xF0F0F0)))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                        .on_click(cx.listener(move |app, _, _, cx| {
                                                            cx.stop_propagation();
                                                            app.dispatch(UiAction::Clicked { id: play_btn_action.clone() }, cx);
                                                        }))
                                                        .child(glyph(
                                                            if playing_radio { "pause" } else { "play" },
                                                            20.,
                                                            BG_CANVAS,
                                                        )),
                                                ),
                                        ),
                                ),
                        ),
                )
                .children(prev_stepper)
                .children(next_stepper)
                // GPUI clips Cover-fitted images rectangularly, so the photo's rounded bottom corners
                // show square; this 8px surface-coloured ring re-rounds the card's corners.
                .child(
                    div()
                        .absolute()
                        .top(px(-8.))
                        .left(px(-8.))
                        .right(px(-8.))
                        .bottom(px(-8.))
                        .rounded(px(PANEL_RADIUS + 8.))
                        .border(px(8.))
                        .border_color(rgb(BG_SURFACE)),
                );

            tall_cards.push(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_base()
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(text("desktop-made-for-you")),
                    )
                    .child(card)
                    .into_any_element(),
            );
        }
        if !tall_cards.is_empty() {
            let mut cells = tall_cards.into_iter();
            let mut grid = div().flex().flex_col().gap_6();
            // Two columns only when each card keeps room for its controls, as Spotify's grid does.
            let two = width - 48. >= 2. * 340. + 24.;
            while let Some(first) = cells.next() {
                let mut row = div().flex().flex_shrink_0().gap_6().child(first);
                if two {
                    row = row.child(
                        cells
                            .next()
                            .unwrap_or_else(|| div().flex_1().into_any_element()),
                    );
                }
                grid = grid.child(row);
            }
            body = body.child(grid);
        }
    }

    // Horizontal Carousel: "Discos para vos"
    if show_music && !picked_albums.is_empty() {
        let mut cards = Vec::new();
        for (index, album) in picked_albums.iter().take(HOME_CARD_PREVIEW).enumerate() {
            cards.push(
                media_card(
                    format!("pick-album:{index}"),
                    album.title.clone(),
                    album.artist.clone().unwrap_or_default(),
                    album.artwork_url.as_deref(),
                    false,
                    app,
                    cx,
                )
                .into_any_element(),
            );
        }
        body = body.child(horizontal_shelf(
            "shelf-albums",
            ShelfHeader::plain(None, text("desktop-albums-for-you"))
                .section("picked-albums", picked_albums.len()),
            cards,
            app,
            cx,
        ));
    }

    // Horizontal Carousel: "Más de <artista>" with circular artist portrait & clickable header (`Image #8`)
    if let Some((artist, albums)) = more_of.filter(|_| show_music) {
        if !albums.is_empty() {
            let artist_art = app.cover(artist.artwork_url.as_deref());
            let mut cards = Vec::new();
            for (index, album) in albums.iter().take(HOME_RELEASE_PREVIEW).enumerate() {
                cards.push(
                    media_card(
                        format!("more-album:{index}"),
                        album.title.clone(),
                        album.artist.clone().unwrap_or_default(),
                        album.artwork_url.as_deref(),
                        false,
                        app,
                        cx,
                    )
                    .into_any_element(),
                );
            }
            body = body.child(horizontal_shelf(
                "shelf-more-of",
                ShelfHeader::artist(text("desktop-more-of"), artist.name, &artist.id, artist_art)
                    .section(format!("more:{}", artist.id), albums.len()),
                cards,
                app,
                cx,
            ));
        }
    }

    // Horizontal Carousels: "Para fans de <artista>" with circular artist portrait & clickable header (`Image #8`)
    for (group_idx, (artist, albums)) in fans_of
        .into_iter()
        .take(if show_music { 2 } else { 0 })
        .enumerate()
    {
        if albums.is_empty() {
            continue;
        }
        let artist_art = app.cover(artist.artwork_url.as_deref());
        let mut cards = Vec::new();
        for (index, album) in albums.iter().take(HOME_RELEASE_PREVIEW).enumerate() {
            cards.push(
                media_card(
                    format!("fans-{group_idx}-album:{index}"),
                    album.title.clone(),
                    album.artist.clone().unwrap_or_default(),
                    album.artwork_url.as_deref(),
                    false,
                    app,
                    cx,
                )
                .into_any_element(),
            );
        }
        body = body.child(horizontal_shelf(
            if group_idx == 0 {
                "shelf-fans-0"
            } else {
                "shelf-fans-1"
            },
            ShelfHeader::artist(
                text("desktop-for-fans-of"),
                artist.name,
                &artist.id,
                artist_art,
            )
            .section(format!("fans:{group_idx}:{}", artist.id), albums.len()),
            cards,
            app,
            cx,
        ));
    }

    // Nothing to show yet, not even on its way: an invitation to choose, as Spotify's empty home.
    if selected == Category::All
        && !available.music
        && !available.artists
        && !available.mixes
        && !picks_loading
    {
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .py_6()
                .child(
                    div()
                        .text_size(px(28.))
                        .line_height(px(34.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .child(text("mobile-home-title")),
                )
                .child(
                    div()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("mobile-home-intro")),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_3()
                        .pt_3()
                        .child(primary_button(
                            "onboarding-taste",
                            text("common-onboarding-taste"),
                            cx,
                        ))
                        .child(button("browse", text("mobile-home-discover"), cx))
                        .child(button("import-open", text("common-import"), cx)),
                ),
        );
    }

    let content = div()
        .relative()
        .flex()
        .flex_col()
        .child(top_section)
        .child(body);
    // On a phone the page is the whole screen, without a pane's corners.
    let corner = px(if phone { 0. } else { PANEL_RADIUS });
    // The cover's backdrop behind the content, as Spotify's 332px layer; children do not clip to the rounded corners.
    let backdrop = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(332.))
        .bg(base)
        .rounded_t(corner)
        .child(div().size_full().rounded_t(corner).bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0x00000099), 0.0),
            linear_color_stop(rgb(BG_SURFACE), 1.0),
        )));
    let mobile_wash_height = mobile_header_height + MOBILE_HEADER_FADE;
    let backdrop = if phone {
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(mobile_wash_height))
            .bg(linear_gradient(
                180.,
                linear_color_stop(sticky_bg, mobile_header_height / mobile_wash_height),
                linear_color_stop(rgb(BG_SURFACE), 1.),
            ))
    } else {
        backdrop
    };
    let content = div().relative().child(backdrop).child(content);
    let observe = canvas(
        move |bounds, window, _| {
            if let Some(bottom) = pills_bottom.get() {
                let next = bottom <= bounds.top();
                if stuck.replace(next) != next {
                    window.on_next_frame(|window, _| window.refresh());
                    window.request_animation_frame();
                }
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0();

    let sticky_bar = (!phone && stuck_state.read(cx).get()).then(|| {
        let bar = div()
            .id("home-sticky-header")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(64.))
            .px_6()
            .rounded_t(corner)
            .bg(sticky_bg)
            .flex()
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(category_pills(&available, selected, "home-sticky-pill", cx));
        if reduce_motion {
            bar.into_any_element()
        } else {
            bar.with_animation(
                "home-sticky-fade",
                Animation::new(encore::MOTION_FAST).with_easing(ease_in_out),
                |el, opacity| el.opacity(opacity),
            )
            .into_any_element()
        }
    });

    let stage_scroll = window
        .use_keyed_state("home-stage", cx, |_, _| ScrollHandle::default())
        .read(cx)
        .clone();
    let mobile_header = phone.then(|| {
        mobile_home_header(
            app,
            &available,
            selected,
            sticky_bg,
            stage_scroll.clone(),
            top,
            window,
            cx,
        )
    });
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .when(!reduce_motion, |d| {
            d.child(crate::ui::smooth_wheel(
                "home-stage",
                stage_scroll.clone(),
                window,
                cx,
            ))
        })
        .child(
            div()
                .id("home-stage")
                .size_full()
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&stage_scroll)
                .child(content)
                .when(phone, |d| {
                    d.child(div().h(px(crate::ui::mobile::bottom_clearance(&app.bridge.state))))
                }),
        )
        // Read the marker only after the scroll viewport applies its offset.
        .when(!phone, |d| {
            d.child(crate::ui::page_scrollbar("home-stage-bar", &stage_scroll))
                .child(observe)
        })
        .children(sticky_bar)
        .children(mobile_header)
}

fn mobile_home_header(
    app: &mut SurcoApp,
    available: &Available,
    selected: Category,
    tint: Rgba,
    scroll: ScrollHandle,
    safe_top: f32,
    window: &Window,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let profile = &app.bridge.state.profile;
    let name = profile.shown().to_owned();
    let initial = profile.initial();
    let picture = profile.picture.clone();
    let image = app.cover(picture.as_deref());
    let touch = px(crate::ui::mobile::TOUCH_TARGET);
    let side_insets = window.insets().safe_area;
    let has_news = app.bridge.state.has_news();
    let at_news = app.bridge.state.page == Page::News;
    let avatar = div()
        .size(px(32.))
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(ACCENT_AVATAR))
        .flex()
        .items_center()
        .justify_center()
        .child(match image {
            Some(photo) => fade_in(
                img(photo.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_full(),
                &photo,
            )
            .into_any_element(),
            None => div()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(BG_CANVAS))
                .child(initial)
                .into_any_element(),
        });
    let background = canvas(
        move |bounds, _, _| {
            let depth = (-f32::from(scroll.offset().y) / MOBILE_HEADER_FADE).clamp(0., 1.);
            (bounds, tint.blend(rgb(BG_SURFACE).opacity(depth)))
        },
        |_, (bounds, color), window, _| window.paint_quad(fill(bounds, color)),
    )
    .absolute()
    .inset_0();
    div()
        .id("mobile-home-header")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(safe_top + MOBILE_HEADER_ROW))
        .pt(px(safe_top))
        .pl(side_insets.left.max(px(8.)))
        .pr(side_insets.right.max(px(8.)))
        .flex()
        .items_center()
        .gap_1()
        .block_mouse_except_scroll()
        .child(background)
        .child(
            Button::new("mobile-home-account")
                .text()
                .size(touch)
                .p_0()
                .flex_shrink_0()
                .accessibility_label(name)
                .child(avatar)
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "account".into(),
                        },
                        cx,
                    );
                })),
        )
        .child(
            div()
                .id("mobile-home-filters")
                .flex_1()
                .min_w_0()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .child(category_pills(available, selected, "mobile-home-pill", cx)),
        )
        .child(
            Button::new("mobile-home-news")
                .text()
                .size(touch)
                .p_0()
                .flex_shrink_0()
                .accessibility_label(text("desktop-news"))
                .child(
                    div()
                        .relative()
                        .child(glyph(
                            if at_news { "bell-fill" } else { "bell" },
                            22.,
                            TEXT_PRIMARY,
                        ))
                        .when(has_news, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(-2.))
                                    .right(px(-2.))
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(rgb(ACCENT_AVATAR)),
                            )
                        }),
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "news".into() }, cx);
                })),
        )
}

fn category_pills(
    available: &Available,
    selected: Category,
    id_prefix: &'static str,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let phone = crate::ui::mobile_layout();
    div()
        .flex()
        .gap_2()
        .when(!phone, |d| d.flex_wrap())
        .when(phone && id_prefix == "mobile-home-pill", |d| {
            d.child(crate::ui::modals::mobile_replay_entry(cx))
        })
        .children(available.categories().map(|category| {
            let active = selected == category;
            let chip = div()
                .h(px(32.))
                .px_3()
                .flex()
                .items_center()
                .rounded_full()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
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
                .when(!phone, |d| {
                    d.hover(|s| {
                        s.bg(if active {
                            rgb(0xEAEAEA)
                        } else {
                            rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)
                        })
                    })
                })
                .child(category.label(i18n::current()));
            let target = if phone {
                div()
                    .min_w(px(crate::ui::mobile::TOUCH_TARGET))
                    .h(px(crate::ui::mobile::TOUCH_TARGET))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(chip)
            } else {
                chip
            };
            target
                .id(SharedString::from(format!("{id_prefix}:{}", category.id())))
                .flex_shrink_0()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    if cx.try_global::<Category>().copied().unwrap_or_default() != category {
                        cx.set_global(category);
                        app.point_at(None, cx);
                        cx.notify();
                    }
                }))
        }))
}

struct ShelfHeader {
    eyebrow: Option<&'static str>,
    title: SharedString,
    action: Option<String>,
    avatar: Option<Arc<Image>>,
    section: Option<ShelfSection>,
}

struct ShelfSection {
    key: String,
    total: usize,
}

impl ShelfHeader {
    fn plain(eyebrow: Option<&'static str>, title: impl Into<SharedString>) -> Self {
        Self {
            eyebrow,
            title: title.into(),
            action: None,
            avatar: None,
            section: None,
        }
    }

    fn artist(
        eyebrow: &'static str,
        title: impl Into<SharedString>,
        artist_id: &str,
        avatar: Option<Arc<Image>>,
    ) -> Self {
        let mut header = Self::plain(Some(eyebrow), title);
        header.action = (!artist_id.is_empty()).then(|| format!("catalog-artist:{artist_id}"));
        header.avatar = avatar;
        header
    }

    fn section(mut self, key: impl Into<String>, total: usize) -> Self {
        self.section = Some(ShelfSection {
            key: key.into(),
            total,
        });
        self
    }
}

fn shelf_edges(offset: Pixels, max: Pixels) -> (bool, bool) {
    // Pixel ordering distinguishes signed zero; geometrically ±0 are the same edge.
    let max = f32::from(max).max(0.0);
    let offset = f32::from(offset).clamp(-max, 0.0);
    (offset < 0.0, offset > -max)
}

/// Single-row carousel with optional artist header, edge fades, and smooth arrow scrolling.
fn horizontal_shelf(
    id: &'static str,
    header: ShelfHeader,
    cards: Vec<AnyElement>,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let handle = app.shelf_scroll(id);
    let group_id: SharedString = format!("shelf-grp:{id}").into();

    let edges = shelf_edges(handle.offset().x, handle.max_offset().x);
    let mut header = header;
    let more = header
        .section
        .take()
        .filter(|section| section.total > cards.len() || (cards.len() > 1 && (edges.0 || edges.1)));
    let more = more.and_then(|section| show_all(&section.key, app, cx));
    let header_el = shelf_header(id, header, more, cx);
    let view = cx.entity().downgrade();
    // The strip updates its handle in prepaint, after Home renders. Observe
    // it after the strip so layout changes don't depend on an unrelated redraw.
    let after_layout = canvas(
        {
            let handle = handle.clone();
            move |_, window, _| {
                if edges != shelf_edges(handle.offset().x, handle.max_offset().x) {
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0();

    let scroll_strip = div()
        .id(SharedString::from(format!("shelf-scroll:{id}")))
        .w_full()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(&handle)
        .flex()
        .flex_nowrap()
        .gap_2()
        .children(cards);

    div().flex().flex_col().gap_2().child(header_el).child(
        div()
            .id(id)
            .group(group_id.clone())
            .relative()
            .w_full()
            .child(scroll_strip)
            .child(after_layout)
            .when(edges.0, |d| {
                d.child(shelf_arrow(id, group_id.clone(), &handle, false, cx))
            })
            .when(edges.1, |d| {
                d.child(shelf_arrow(id, group_id, &handle, true, cx))
            }),
    )
}

fn shelf_arrow(
    id: &'static str,
    hover_group: SharedString,
    handle: &ScrollHandle,
    right: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let (direction, icon, angle) = if right {
        ("right", "chevron-right", 270.0)
    } else {
        ("left", "chevron-left", 90.0)
    };
    let handle = handle.clone();
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .when(right, |d| d.right_0())
        .when(!right, |d| d.left_0())
        .w(px(52.))
        .flex()
        .items_center()
        .justify_center()
        .invisible()
        .group_hover(hover_group, |s| s.visible())
        .bg(linear_gradient(
            angle,
            linear_color_stop(rgb(BG_SURFACE), 0.0),
            linear_color_stop(rgba(BG_SURFACE << 8), 1.0),
        ))
        .child(
            div()
                .id(SharedString::from(format!("shelf-{direction}:{id}")))
                .size(px(32.))
                .rounded_full()
                .bg(rgba(0x000000B8))
                .hover(|s| s.bg(rgba(0x000000E8)))
                .shadow_xl()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    let current_x = f32::from(handle.offset().x);
                    let width = f32::from(handle.bounds().size.width).max(320.0);
                    let step = if right { -(width * 0.85) } else { width * 0.85 };
                    app.animate_shelf_scroll(id, current_x + step, cx);
                }))
                .child(glyph(icon, 16., TEXT_PRIMARY)),
        )
}

fn shelf_header(
    id: &'static str,
    header: ShelfHeader,
    more: Option<Stateful<Div>>,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let title_el = if let Some(action) = header.action.clone() {
        div()
            .id(SharedString::from(format!("shelf-title-link:{id}")))
            .text_2xl()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_PRIMARY))
            .cursor_pointer()
            .hover(|s| s.underline())
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
            }))
            .child(header.title)
            .into_any_element()
    } else {
        div()
            .text_2xl()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_PRIMARY))
            .child(header.title)
            .into_any_element()
    };

    div()
        .flex()
        .items_center()
        .gap_3()
        .when_some(header.action, |d, action| {
            d.child(
                div()
                    .id(SharedString::from(format!("shelf-artist-avatar:{id}")))
                    .size(px(48.))
                    .flex_shrink_0()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(rgb(BG_ELEVATED))
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                    }))
                    .child(if let Some(photo) = header.avatar {
                        img(photo)
                            .size_full()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
                    } else {
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(glyph("profile", 20., TEXT_SECONDARY))
                            .into_any_element()
                    }),
            )
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .flex_col()
                .gap_0p5()
                .when_some(header.eyebrow, |d, label| {
                    d.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(label))
                })
                .child(title_el),
        )
        .when_some(more, |row, link| row.child(link))
}

fn localized_moment_title(weekday: Weekday, hour: u32) -> String {
    let day = match weekday {
        Weekday::Mon => text("desktop-day-monday"),
        Weekday::Tue => text("desktop-day-tuesday"),
        Weekday::Wed => text("desktop-day-wednesday"),
        Weekday::Thu => text("desktop-day-thursday"),
        Weekday::Fri => text("desktop-day-friday"),
        Weekday::Sat => text("desktop-day-saturday"),
        Weekday::Sun => text("desktop-day-sunday"),
    };
    let part = match hour {
        5..=11 => text("desktop-moment-morning"),
        12..=18 => text("desktop-moment-afternoon"),
        19..=23 => text("desktop-moment-evening"),
        _ => text("desktop-moment-late"),
    };
    format!("Tu {day} {part}")
}

#[cfg(test)]
mod shelf_tests {
    use super::{px, shelf_edges};

    #[test]
    fn shelf_arrows_follow_the_measured_overflow() {
        assert_eq!(shelf_edges(px(0.), px(100.)), (false, true));
        assert_eq!(shelf_edges(px(-0.), px(100.)), (false, true));
        assert_eq!(shelf_edges(px(-50.), px(100.)), (true, true));
        assert_eq!(shelf_edges(px(-100.), px(100.)), (true, false));
        assert_eq!(shelf_edges(px(0.), px(0.)), (false, false));
        assert_eq!(shelf_edges(px(0.), px(2.)), (false, true));
        // Resizing can make a previously valid offset lie past the new end.
        assert_eq!(shelf_edges(px(-100.), px(2.)), (true, false));
        assert_eq!(shelf_edges(px(-100.), px(0.)), (false, false));
        assert_eq!(shelf_edges(px(-1.), px(100.)), (true, true));
    }
}
