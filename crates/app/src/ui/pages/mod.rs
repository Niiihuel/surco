mod detail;
mod home;
mod search;
mod section;

use std::time::Duration;

use gpui_kit::{
    component::{
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use surco_core::Track;
use surco_engine::backend::Target;
use surco_engine::i18n;
use surco_engine::state::{Page, State};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn};
use crate::theme::{
    encore, ACCENT, ACCENT_HOVER, BG_CANVAS, BG_ELEVATED, BG_HOVER, BG_SURFACE, BORDER,
    CONTROL_RADIUS, PANEL_RADIUS, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::{button, cover, format_time, skeleton, text};

pub(crate) fn render_page(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    match &app.bridge.state.page {
        Page::Search if app.bridge.state.at_home() => Some(home::render(app, window, cx)),
        Page::Search => Some(search::render_search(app, cx)),
        Page::Browse => Some(search::render_browse(app, cx)),
        Page::Section(section) => Some(section::render(section.clone(), app, cx)),
        Page::Artist(_) | Page::Album(_) | Page::Song(_) | Page::Mix(_) => {
            Some(detail::render_catalog(app, window, cx))
        }
        Page::Liked | Page::Downloads | Page::Playlist(_) | Page::Library => {
            Some(detail::render_collection(app, window, cx))
        }
        Page::Profile | Page::News | Page::Patches => {
            Some(detail::render_account_pages(app, window, cx))
        }
        Page::Loading(target) => {
            let round = matches!(target, Target::Artist(_));
            Some(skeleton::detail_page_skeleton(round, app.bridge.state.motion))
        }
        Page::Failed(_, message) => {
            let msg = message.clone();
            Some(
                div()
                    .p_6()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .p_5()
                            .rounded(px(PANEL_RADIUS))
                            .bg(rgb(BG_ELEVATED))
                            .child(div().text_xl().font_weight(FontWeight::BOLD).child(text("desktop-open-failed")))
                            .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(msg))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(button("back", text("common-back"), cx))
                                    .child(button("home", text("desktop-home"), cx)),
                            ),
                    ),
            )
        }
        _ => None,
    }
}

pub(super) fn section_heading(title: impl Into<SharedString>) -> Div {
    div()
        .text_lg()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT_PRIMARY))
        .pt_2()
        .child(title.into())
}

fn card_play_action(action: &str) -> Option<String> {
    if action.strip_prefix("section-card:").is_some_and(|id| !id.is_empty()) {
        return Some(format!("tile-play:{action}"));
    }
    let (route, index) = action.split_once(':')?;
    index.parse::<usize>().ok()?;
    // Only expose Play where the engine's tile-play route can actually start playback.
    let playable = matches!(
        route,
        "artist" | "album" | "page-album" | "page-single" | "kept" | "news"
            | "pick-artist" | "fav-artist" | "pick-album" | "more-album" | "heard" | "today"
    ) || route.strip_prefix("fans-").and_then(|rest| rest.strip_suffix("-album"))
        .is_some_and(|shelf| shelf.parse::<usize>().is_ok());
    playable.then(|| format!("tile-play:{action}"))
}

/// Spotify-style media card with smooth 200ms hover glide (`.Fsmfu0OPeDuZT7x2AmOA`):
/// card background smoothly crossfades to `#1F1F1F`, `#1ED760` 48px Play button glides UP 8px
/// while fading in, and covers render Spotify's sweeping shimmer wave while downloading.
pub(super) fn media_card(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    artwork_url: Option<&str>,
    round_art: bool,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    let hover_key = format!("card:{action}");
    let hover_key_cb = hover_key.clone();
    let hover = app.card_hover_progress(&hover_key, std::time::Instant::now());
    let play_action = card_play_action(&action).filter(|_| hover > 0.01);
    let art = app.cover(artwork_url);
    let art_loading = art.is_none() && artwork_url.is_some_and(|u| app.bridge.state.cover_coming(u));

    let bg_alpha = (hover * 255.0).round() as u32;
    let card_bg = rgba((encore::BACKGROUND_HIGHLIGHT << 8) | bg_alpha);

    let art_box = div()
        .relative()
        .size(px(156.))
        .overflow_hidden()
        .bg(rgb(BG_ELEVATED))
        .shadow_md()
        .when(round_art, |d| d.rounded_full())
        .when(!round_art, |d| d.rounded(px(encore::RADIUS_LG)))
        .child(if let Some(image) = art {
            img(image).size_full().object_fit(ObjectFit::Cover).when(round_art, |i| i.rounded_full()).when(!round_art, |i| i.rounded(px(encore::RADIUS_LG))).into_any_element()
        } else if art_loading {
            skeleton::shimmer_cover(format!("skel:card:{action}"), px(156.), round_art, app.bridge.state.motion)
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(glyph(if round_art { "profile" } else { "music" }, 40., TEXT_MUTED))
                .into_any_element()
        })
        .children(play_action.map(|play_action| {
            div()
                .id("media-card-play")
                .absolute()
                .right_2()
                .bottom(px(8.0 * hover))
                .size(px(encore::CONTROL_BASE))
                .rounded_full()
                .bg(rgb(ACCENT))
                .hover(|s| s.bg(rgb(ACCENT_HOVER)))
                .shadow_lg()
                .opacity(hover)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.dispatch(UiAction::Clicked { id: play_action.clone() }, cx);
                }))
                .child(glyph("play", 18., BG_CANVAS))
        }));

    div()
        .id(id)
        .w(px(176.))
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
        .child(art_box)
        .child(
            div()
                .id("media-card-title")
                .self_start()
                .max_w_full()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .hover(|s| s.underline())
                .truncate()
                .child(title.into()),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .truncate()
                .child(subtitle.into()),
        )
}

/// Spotify-style full-bleed tinted Hero Header (Artist / Album / Playlist / Mix / Liked / Downloads).
pub(super) fn hero_header(
    tint: Option<surco_engine::Color>,
    eyebrow: impl Into<SharedString>,
    title: impl Into<SharedString>,
    meta: impl Into<SharedString>,
    art: Option<std::sync::Arc<Image>>,
    round_art: bool,
    fallback_icon: Option<&'static str>,
) -> Div {
    let top_color = tint.map_or(rgba(0x3B3E44CC), |c| {
        rgba(
            ((u32::from(c.r)) << 24)
                | ((u32::from(c.g)) << 16)
                | ((u32::from(c.b)) << 8)
                | 0x99,
        )
    });

    let art_tile = div()
        .size(px(192.))
        .flex_shrink_0()
        .overflow_hidden()
        .shadow_2xl()
        .bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT))
        .when(round_art, |d| d.rounded_full())
        .when(!round_art, |d| d.rounded(px(encore::RADIUS_BASE)))
        .flex()
        .items_center()
        .justify_center()
        .child(if let Some(image) = art {
            img(image).size_full().object_fit(ObjectFit::Cover).when(round_art, |i| i.rounded_full()).when(!round_art, |i| i.rounded(px(encore::RADIUS_BASE))).into_any_element()
        } else if let Some(icon) = fallback_icon {
            glyph(icon, 52., TEXT_PRIMARY).into_any_element()
        } else {
            glyph("music", 52., TEXT_SECONDARY).into_any_element()
        });

    div()
        .w_full()
        .px_6()
        .pt_8()
        .pb_6()
        .bg(linear_gradient(
            180.0,
            linear_color_stop(top_color, 0.0),
            linear_color_stop(rgb(BG_SURFACE), 1.0),
        ))
        .flex()
        .items_end()
        .gap_6()
        .child(art_tile)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(eyebrow.into()),
                )
                .child(
                    div()
                        .text_size(px(46.))
                        .line_height(px(52.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .truncate()
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(meta.into()),
                ),
        )
}

/// Spotify 56px circular bright-accent (`#1ED760`) Play/Pause CTA button.
pub(super) fn hero_play_button(
    id: &'static str,
    playing_here: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let tip: SharedString = if playing_here {
        text("common-pause").into()
    } else {
        text("common-play").into()
    };
    div()
        .id(id)
        .size(px(encore::CONTROL_LG))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(ACCENT))
        .hover(|s| s.bg(rgb(ACCENT_HOVER)))
        .active(|s| s.bg(rgb(encore::BRIGHT_ACCENT_PRESS)))
        .shadow_lg()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(glyph(
            if playing_here { "pause" } else { "play" },
            22.,
            BG_CANVAS,
        ))
}

/// Spotify Tracklist column header row (`# | Título | Álbum | ⏱`).
pub(super) fn tracklist_header(show_album: bool) -> Div {
    div()
        .w_full()
        .px_4()
        .pb_2()
        .mb_2()
        .border_b_1()
        .border_color(rgb(BORDER))
        .flex()
        .items_center()
        .gap_4()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(TEXT_SECONDARY))
        .child(div().w(px(28.)).text_center().child("#"))
        .child(div().flex_1().min_w_0().child(text("common-title")))
        .when(show_album, |d| {
            d.child(div().w(px(210.)).child(text("common-album")))
        })
        // Spacer matching the hover like-circle column
        .child(div().w(px(32.)))
        .child(
            div()
                .w(px(48.))
                .flex()
                .justify_end()
                .child(glyph("clock", 15., TEXT_SECONDARY)),
        )
        // Spacer matching the hover more (...) column
        .child(div().w(px(32.)))
}

/// Spotify Encore Tracklist Row (`.OJ5cWLDrUtmvvt79mGNM`):
/// - 56px height, 4px radius, `#FFFFFF1A` hover background
/// - Index swaps to crisp white Play icon on row hover
/// - Active playing track title & index highlight in Encore `#1ED760`
/// - Right side shows clean duration at rest; Like circle & `···` context menu reveal smoothly on row hover!
pub(super) fn track_row(
    row_id: String,
    index: usize,
    track: &Track,
    art: Option<std::sync::Arc<Image>>,
    is_current: bool,
    is_playing: bool,
    is_liked: bool,
    show_album: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let group_id: SharedString = format!("tr:{row_id}").into();
    let click_id = row_id.clone();
    let like_id = format!("do:like:{row_id}");
    let more_id = format!("more:{row_id}");
    let context_id = more_id.clone();

    let title_color = if is_current {
        rgb(encore::TEXT_BRIGHT_ACCENT)
    } else {
        rgb(TEXT_PRIMARY)
    };
    let duration = track_duration(track.duration_ms);
    let like_tip = if is_liked {
        text("desktop-remove-like")
    } else {
        text("common-like")
    };
    let more_tip: SharedString = text("common-song-options").into();

    let more_btn = div()
        .id(SharedString::from(format!("more-btn:{row_id}")))
        .size(px(28.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .tooltip(move |window, cx| Tooltip::new(more_tip.clone()).build(window, cx))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                app.open_menu_at(more_id.clone(), event.position, cx);
            }),
        )
        .child(glyph("more", 16., TEXT_SECONDARY));

    div()
        .id(SharedString::from(format!("track-row-ctx:{row_id}")))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                app.open_menu_at(context_id.clone(), event.position, cx);
            }),
        )
        .group(group_id.clone())
        .h(px(encore::ROW_HEIGHT))
        .w_full()
        .px_4()
        .rounded(px(CONTROL_RADIUS))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .flex()
        .items_center()
        .gap_4()
        .child(
            div()
                .id(SharedString::from(format!("row-play:{row_id}")))
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .gap_4()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: click_id.clone() }, cx);
                }))
                .child(
                    div()
                        .relative()
                        .w(px(28.))
                        .h(px(28.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(1.)
                                .group_hover(group_id.clone(), |s| s.opacity(0.))
                                .child(if is_current && is_playing {
                                    let motion = cx.entity().read(cx).bridge.state.motion;
                                    playing_bars(&row_id, motion).into_any_element()
                                } else {
                                    div()
                                        .text_sm()
                                        .text_color(if is_current {
                                            rgb(encore::TEXT_BRIGHT_ACCENT)
                                        } else {
                                            rgb(TEXT_SECONDARY)
                                        })
                                        .child(format!("{}", index + 1))
                                        .into_any_element()
                                }),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.)
                                .group_hover(group_id.clone(), |s| s.opacity(1.))
                                .child(glyph(
                                    if is_current && is_playing { "pause" } else { "play" },
                                    14.,
                                    TEXT_PRIMARY,
                                )),
                        ),
                )
                .child(cover(art, px(40.)))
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
                                .text_color(title_color)
                                .truncate()
                                .child(track.title.clone()),
                        )
                        .child({
                            let artist_action = format!("do:artist:{row_id}");
                            div()
                                .id(SharedString::from(format!("row-artist:{row_id}")))
                                .text_xs()
                                .text_color(rgb(TEXT_SECONDARY))
                                .group_hover(group_id.clone(), |s| s.text_color(rgb(TEXT_PRIMARY)))
                                .hover(|s| s.underline())
                                .cursor_pointer()
                                .truncate()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.dispatch(UiAction::Clicked { id: artist_action.clone() }, cx);
                                }))
                                .child(track.artist.clone())
                        }),
                )
                .when(show_album, |d| {
                    d.child(
                        div()
                            .w(px(210.))
                            .text_xs()
                            .text_color(rgb(TEXT_SECONDARY))
                            .group_hover(group_id.clone(), |s| s.text_color(rgb(TEXT_PRIMARY)))
                            .truncate()
                            .child(track.album.clone().unwrap_or_default()),
                    )
                }),
        )
        .child(
            div()
                .w(px(32.))
                .flex()
                .justify_center()
                .opacity(if is_liked { 1. } else { 0. })
                .group_hover(group_id.clone(), |s| s.opacity(1.))
                .child(icon_btn(
                    like_id,
                    if is_liked { "added-circle" } else { "add-circle" },
                    like_tip,
                    16.,
                    28.,
                    is_liked,
                    false,
                    cx,
                )),
        )
        .child(
            div()
                .w(px(48.))
                .text_right()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .child(duration),
        )
        .child(
            div()
                .w(px(32.))
                .flex()
                .justify_center()
                .opacity(0.)
                .group_hover(group_id, |s| s.opacity(1.))
                .child(more_btn),
        )
}

/// Animated 3-bar Spotify playing indicator in Encore `#1ED760`, static when reduced motion is on.
fn playing_bars(row_id: &str, motion: bool) -> Div {
    let bars = [
        (0, 480u64, 4.0f32, 13.0f32, 8.0f32),
        (1, 620, 6.0, 14.0, 13.0),
        (2, 540, 3.0, 11.0, 6.0),
    ];
    div()
        .h(px(14.))
        .flex()
        .items_end()
        .gap(px(2.))
        .children(bars.into_iter().map(|(i, ms, min_h, max_h, still_h)| {
            let bar = div()
                .w(px(3.))
                .rounded_full()
                .bg(rgb(encore::TEXT_BRIGHT_ACCENT));
            if motion {
                bar.with_animation(
                    SharedString::from(format!("eq-bar:{row_id}:{i}")),
                    Animation::new(Duration::from_millis(ms))
                        .repeat()
                        .with_easing(pulsating_between(min_h, max_h)),
                    |el, h| el.h(px(h)),
                )
                .into_any_element()
            } else {
                bar.h(px(still_h)).into_any_element()
            }
        }))
}

pub(super) fn track_duration(duration_ms: u64) -> String {
    if duration_ms == 0 {
        "—".to_owned()
    } else {
        format_time(duration_ms as f64 / 1000.0)
    }
}

pub(super) fn tracks_meta(tracks: &[Track]) -> String {
    let count = tracks.len();
    let total_secs: u64 = tracks.iter().map(|t| t.duration_ms / 1000).sum();
    let mins = total_secs / 60;
    let count_str = match i18n::current() {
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
    };
    if mins >= 60 {
        format!("{count_str} · {} h {} min", mins / 60, mins % 60)
    } else if mins > 0 {
        format!("{count_str} · {mins} min")
    } else {
        count_str
    }
}

pub(super) fn is_current_track(state: &State, track_id: &str) -> bool {
    state.current().is_some_and(|cur| cur.id == track_id)
}

#[cfg(test)]
mod tests {
    use super::{card_play_action, track_duration};
    use surco_core::{Album, AlbumRef, Track};
    use surco_engine::{
        backend::{Command, Content, Event, Target},
        state::{Page, State},
        UiAction,
    };

    #[test]
    fn card_hover_play_fetches_and_plays_without_opening_the_tile() {
        let mut state = State::default();
        state.found.albums.push(AlbumRef {
            id: "release".into(),
            title: "Release".into(),
            artist: None,
            year: String::new(),
            artwork_url: None,
        });
        let album = Album {
            id: "release".into(),
            title: "Release".into(),
            artist: "Artist".into(),
            artist_id: None,
            year: String::new(),
            artwork_url: None,
            tracks: vec![Track {
                id: "song".into(),
                title: "Song".into(),
                artist: "Artist".into(),
                artist_id: None,
                album: None,
                album_id: None,
                artwork_url: None,
                duration_ms: 1000,
            }],
        };
        let before = state.page.clone();
        let target = Target::Album("release".into());
        let opened = || Event::Opened {
            target: target.clone(),
            result: Ok(Content::Album(album.clone())),
        };

        let play_id = card_play_action("album:0").expect("album cards have a Play route");
        assert_eq!(state.update(&UiAction::Clicked { id: play_id }), vec![Command::Open(target.clone())]);
        assert_eq!(state.page, before);
        assert_eq!(state.apply(opened()), vec![Command::PlayList { tracks: album.tracks.clone(), index: 0 }]);
        assert_eq!(state.page, before);

        let tile_id = "album:0".into();
        assert_eq!(state.update(&UiAction::Clicked { id: tile_id }), vec![Command::Open(target.clone())]);
        assert_eq!(state.page, Page::Loading(target.clone()));
        assert!(!state.apply(opened()).iter().any(|cmd| matches!(cmd, Command::PlayList { .. })));
        assert!(matches!(state.page, Page::Album(ref opened) if opened.id == album.id));
    }

    #[test]
    fn card_hover_collection_playlist_has_no_unsupported_play_action() {
        assert_eq!(card_play_action("playlist:0"), None);
    }

    #[test]
    fn formats_track_duration_and_zero_placeholder() {
        assert_eq!(track_duration(0), "—");
        assert_eq!(track_duration(65_000), "1:05");
        assert_eq!(track_duration(240_900), "4:00");
    }
}
