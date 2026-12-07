//! Music showcase components: CoverGrid mosaic zoom (02:28–02:45), descending TopTracks
//! (02:46–02:51), interactive Record Crate (03:14–03:24), and TopAlbums Collage (03:26–03:27).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{prelude::*, *};
use surco_core::{AlbumRef, Track};
use surco_engine::wrapped::Ranked;

use crate::icons::bundled_glyph;

use super::{
    chrome::equalizer,
    super::{
        motion::{self, phase},
        slides::grouped,
        story::{art, WrappedStory},
        tokens::{SlidePalette, TypeRole, WHITE},
    },
};

/// State for the interactive Record Crate (03:14–03:24):
/// `step == 0` is the "2026" front sleeve; `1..=count` reveal `#count` down to `#1`.
#[derive(Clone, Debug)]
pub(in crate::ui::modals::wrapped) struct CrateState {
    pub step: usize,
    pub from: Option<(usize, f32)>,
    pub changed_at: Instant,
}

impl CrateState {
    pub(in crate::ui::modals::wrapped) fn new(now: Instant) -> Self {
        Self {
            step: 0,
            from: None,
            changed_at: now,
        }
    }

    pub(in crate::ui::modals::wrapped) fn advance(
        &mut self,
        count: usize,
        forward: bool,
        now: Instant,
    ) -> bool {
        let max_step = count;
        if max_step == 0 {
            return false;
        }
        let next = if forward {
            if self.step >= max_step {
                return false;
            }
            self.step + 1
        } else {
            if self.step == 0 {
                return false;
            }
            self.step - 1
        };
        self.from = Some((self.step, if forward { 1. } else { -1. }));
        self.step = next;
        self.changed_at = now;
        true
    }

    /// Which album index in `report.top_albums` is currently facing the listener (None on "2026").
    pub(in crate::ui::modals::wrapped) fn album_index(&self, count: usize) -> Option<usize> {
        if self.step == 0 || count == 0 {
            return None;
        }
        Some(count.saturating_sub(self.step).min(count - 1))
    }
}

/// CoverGrid mosaic zoom into a featured Top Song (#3, #2, or #1 — video 02:28–02:45).
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn cover_grid_reveal(
    rank_label: &'static str,
    song: &Ranked<Track>,
    target_cover: Option<Arc<Image>>,
    mosaic_covers: &[Option<Arc<Image>>],
    t: f32,
    width: Pixels,
    frame_height: Pixels,
    full_bleed_top: bool,
) -> Div {
    let ink = SlidePalette::Coral.ink();
    let (mosaic_alpha, focus_scale) = motion::cover_grid_zoom(t);
    let side = (width * if full_bleed_top { 0.88 } else { 0.74 }).min(frame_height * 0.42);
    let cur_side = side * focus_scale;
    let text_in = phase(t, (motion::MOSAIC_ZOOM * 0.78, 0.45));
    let detail_in = phase(t, (motion::MOSAIC_ZOOM + 0.20, 0.35));
    let w = f32::from(width);
    let cell = (w * 0.175).clamp(44., 68.);
    let gap = 7.;
    let stride = cell + gap;
    // Mosaic pans outward slightly as the center cell zooms to full size.
    let spread = 1. + (focus_scale - 0.34) * 1.45;
    let mut tiles = Vec::with_capacity(25);
    if mosaic_alpha > 0.01 {
        let total = mosaic_covers.len().max(1);
        for row in 0..5 {
            for col in 0..5 {
                if row == 2 && col == 2 {
                    continue;
                }
                let dx = (col as f32 - 2.) * stride * spread;
                let dy = (row as f32 - 2.) * stride * spread;
                let dist = ((col as f32 - 2.).hypot(row as f32 - 2.) / 3.0).clamp(0., 1.);
                let idx = (row * 5 + col) % total;
                let tile_cover = mosaic_covers.get(idx).cloned().flatten();
                tiles.push(
                    div()
                        .absolute()
                        .left(relative(0.5))
                        .top(relative(0.5))
                        .ml(px(dx - cell * 0.5))
                        .mt(px(dy - cell * 0.5))
                        .opacity(mosaic_alpha * (0.72 - 0.48 * dist).max(0.08))
                        .child(art(tile_cover, px(cell), px(cell), px(4.))),
                );
            }
        }
    }

    let stage = div()
        .relative()
        .w_full()
        .h(side + px(16.))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .children(tiles)
        .child(
            div()
                .relative()
                .shadow_lg()
                .child(art(target_cover, cur_side, cur_side, px(6.))),
        );

    let insight = if rank_label == "Tu top canción" {
        format!(
            "La reprodujiste {} veces este año. Imposible sacártela de la cabeza.",
            grouped(song.plays)
        )
    } else {
        format!(
            "La reprodujiste {} veces y fue parte clave de tu año.",
            grouped(song.plays)
        )
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(stage)
        .child(
            div()
                .relative()
                .top(px(14. * (1. - text_in)))
                .opacity(text_in)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .pt(px(6.))
                .child(
                    TypeRole::Body
                        .apply(div(), width)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(14.))
                        .text_color(ink)
                        .child(rank_label),
                )
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(26.))
                        .line_height(px(30.))
                        .text_color(ink)
                        .child(song.item.title.clone()),
                )
                .child(
                    TypeRole::Body
                        .apply(div(), width)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(15.))
                        .text_color(ink)
                        .child(song.item.artist.clone()),
                ),
        )
        .child(
            TypeRole::Body
                .apply(div(), width)
                .w(relative(0.88))
                .pt(px(6.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(rgba(0xfaf9f6d4))
                .opacity(detail_in)
                .child(insight),
        )
}

/// Exact `Tus top canciones` slide (video 02:46–02:51): descending cover sizes (100/84/70/60/52%),
/// no horizontal divider lines, coral Display titles, white artists, click any song to play/pause.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn top_tracks_slide(
    tracks: &[Ranked<Track>],
    covers: &[Option<Arc<Image>>],
    active_index: usize,
    playing_song_id: Option<&str>,
    is_playing: bool,
    t: f32,
    width: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let ink = SlidePalette::Coral.ink();
    let title_in = phase(t, motion::TITLE);
    let base_cover = (f32::from(width) * 0.255).clamp(72., 98.);
    let scales = [1.00f32, 0.84, 0.72, 0.62, 0.54];
    let eq = equalizer(Duration::from_secs_f32(t), is_playing);

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .relative()
                .top(px(14. * (1. - title_in)))
                .opacity(title_in)
                .pb(px(6.))
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(24.))
                        .line_height(px(28.))
                        .text_color(ink)
                        .child("Tus top canciones"),
                ),
        )
        .children(
            tracks
                .iter()
                .take(5)
                .enumerate()
                .map(|(index, ranked)| {
                    let appear = phase(t, (0.16 + index as f32 * motion::ROW_STAGGER, 0.36));
                    let side = base_cover * scales[index];
                    let cover = covers.get(index).cloned().flatten();
                    let is_current = playing_song_id == Some(ranked.item.id.as_str())
                        || (playing_song_id.is_none() && index == active_index);
                    let row_playing = is_current && is_playing;
                    let song_id = ranked.item.id.clone();
                    let title_size = (20. - index as f32 * 1.1).max(15.);

                    div()
                        .id(("wrapped-top-track", index))
                        .relative()
                        .top(px(18. * (1. - appear)))
                        .opacity(appear)
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(2.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                            if event.standard_click() {
                                story.toggle_row_song(index, song_id.clone(), cx);
                            }
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .w(px(16.))
                                .flex_shrink_0()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if is_current { rgb(WHITE) } else { ink })
                                .child((index + 1).to_string()),
                        )
                        .child(
                            div()
                                .w(px(base_cover))
                                .flex_shrink_0()
                                .flex()
                                .justify_start()
                                .child(
                                    div()
                                        .relative()
                                        .child(art(cover, px(side), px(side), px(4.)))
                                        .when(is_current, |d| {
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .right(px(4.))
                                                    .bottom(px(4.))
                                                    .size(px(22.))
                                                    .rounded_full()
                                                    .bg(rgba(0x121212cc))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(if row_playing {
                                                        div()
                                                            .flex()
                                                            .items_end()
                                                            .gap(px(1.5))
                                                            .h(px(10.))
                                                            .children(eq.map(|h| {
                                                                div()
                                                                    .w(px(2.))
                                                                    .h(px(h * 0.72))
                                                                    .rounded_full()
                                                                    .bg(rgb(WHITE))
                                                            }))
                                                            .into_any_element()
                                                    } else {
                                                        bundled_glyph("play", 10., WHITE).into_any_element()
                                                    }),
                                            )
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .text_left()
                                .child(
                                    div()
                                        .font_family(TypeRole::Display.family())
                                        .text_size(px(title_size))
                                        .line_height(px(title_size * 1.15))
                                        .text_color(if is_current { rgb(WHITE) } else { ink })
                                        .truncate()
                                        .child(ranked.item.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgba(0xfaf9f6cc))
                                        .truncate()
                                        .child(ranked.item.artist.clone()),
                                ),
                        )
                }),
        )
}

/// Interactive Record Crate (video 03:14–03:24): "2026" front sleeve -> #5 -> #4 -> #3 -> #2 -> #1.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn album_crate(
    year: u16,
    distinct_albums: u32,
    albums: &[Ranked<AlbumRef>],
    covers: &[Option<Arc<Image>>],
    crate_state: &CrateState,
    now: Instant,
    motion_on: bool,
    width: Pixels,
    frame_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let ink = SlidePalette::Lavender.ink();
    let count = albums.len().min(5);
    let side = (f32::from(width) * 0.68).min(f32::from(frame_height) * 0.34).clamp(170., 258.);
    let elapsed = if motion_on {
        now.duration_since(crate_state.changed_at).as_secs_f32()
    } else {
        1.
    };
    let settle = motion::ease_out((elapsed / motion::CRATE_SETTLE).clamp(0., 1.));
    let eject = (elapsed / motion::CRATE_EJECT).clamp(0., 1.).powi(2);
    let active_album = crate_state.album_index(count);
    let next_album = if crate_state.step < count {
        Some(count - 1 - crate_state.step)
    } else {
        None
    };

    let sleeve_art = |step: usize| -> Div {
        if step == 0 || count == 0 {
            year_front_sleeve(year, side)
        } else {
            let idx = count.saturating_sub(step).min(count - 1);
            art(covers.get(idx).cloned().flatten(), px(side), px(side), px(6.))
        }
    };

    let back_peek_2 = (crate_state.step + 2 <= count).then(|| {
        let idx = count.saturating_sub(crate_state.step + 2).min(count - 1);
        div()
            .absolute()
            .left(relative(0.5))
            .ml(px(-side * 0.5 + 14.))
            .top(px(0.))
            .opacity(0.45)
            .child(art(
                covers.get(idx).cloned().flatten(),
                px(side * 0.92),
                px(side * 0.92),
                px(6.),
            ))
    });
    let back_peek_1 = next_album.map(|idx| {
        div()
            .absolute()
            .left(relative(0.5))
            .ml(px(-side * 0.5 + 8. * (1. - settle * 0.3)))
            .top(px(8.))
            .opacity(0.75)
            .child(art(
                covers.get(idx).cloned().flatten(),
                px(side * 0.96),
                px(side * 0.96),
                px(6.),
            ))
    });
    let outgoing = crate_state.from.filter(|_| eject < 1.).map(|(from_step, dir)| {
        div()
            .absolute()
            .left(relative(0.5))
            .ml(px(-side * 0.5 + dir * eject * (side + 70.)))
            .top(px(16. - 14. * eject))
            .opacity(1. - eject)
            .child(sleeve_art(from_step))
    });
    let front_card = div()
        .id("wrapped-crate-front")
        .absolute()
        .left(relative(0.5))
        .ml(px(-side * 0.5 + 10. * (1. - settle)))
        .top(px(16. - 6. * (1. - settle)))
        .cursor_pointer()
        .shadow_lg()
        .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
            if event.standard_click() {
                story.turn_crate(true, cx);
            }
            cx.stop_propagation();
        }))
        .child(sleeve_art(crate_state.step));

    let stage = div()
        .relative()
        .w_full()
        .h(px(side + 28.))
        .overflow_hidden()
        .children(back_peek_2)
        .children(back_peek_1)
        .child(front_card)
        .children(outgoing);

    let nav_hint = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .pt(px(6.))
        .child(
            div()
                .id("wrapped-crate-prev")
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_full()
                .bg(rgba(0xffffff18))
                .opacity(if crate_state.step > 0 { 1. } else { 0.3 })
                .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.turn_crate(false, cx);
                    }
                    cx.stop_propagation();
                }))
                .child(bundled_glyph("chevron-left", 14., WHITE)),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgba(0xfaf9f6b8))
                .child(if crate_state.step == 0 {
                    "← Deslizá para explorar →".to_owned()
                } else {
                    format!("{}/{count}", crate_state.step)
                }),
        )
        .child(
            div()
                .id("wrapped-crate-next")
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_full()
                .bg(rgba(0xffffff18))
                .opacity(if crate_state.step < count { 1. } else { 0.3 })
                .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.turn_crate(true, cx);
                    }
                    cx.stop_propagation();
                }))
                .child(bundled_glyph("chevron-right", 14., WHITE)),
        );

    let caption = match active_album.and_then(|idx| albums.get(idx).map(|a| (idx, a))) {
        None => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .child(
                TypeRole::Headline
                    .apply(div(), width)
                    .text_size(px(28.))
                    .line_height(px(32.))
                    .text_color(ink)
                    .child(format!("Reprodujiste\n{} álbumes", grouped(distinct_albums.into()))),
            )
            .child(
                TypeRole::Body
                    .apply(div(), width)
                    .w(relative(0.86))
                    .text_size(px(14.))
                    .text_color(rgba(0x8e95f7e6))
                    .child("Explorá tu biblioteca para encontrar tu número uno."),
            ),
        Some((idx, album)) => {
            let rank = idx + 1;
            let place = if rank == 1 {
                "Tu top álbum".to_owned()
            } else {
                format!("Tu álbum n.º {rank}")
            };
            let mins = (album.listened_seconds / 60).max(1);
            let detail = format!(
                "Lo escuchaste durante {} minutos ({} reproducciones).",
                grouped(mins),
                grouped(album.plays)
            );
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(5.))
                .opacity(0.35 + 0.65 * settle)
                .child(
                    TypeRole::Body
                        .apply(div(), width)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(14.))
                        .text_color(ink)
                        .child(place),
                )
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(25.))
                        .line_height(px(29.))
                        .text_color(ink)
                        .child(album.item.title.clone()),
                )
                .children(album.item.artist.clone().map(|artist| {
                    TypeRole::Body
                        .apply(div(), width)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(15.))
                        .text_color(ink)
                        .child(artist)
                }))
                .child(
                    TypeRole::Body
                        .apply(div(), width)
                        .w(relative(0.88))
                        .pt(px(6.))
                        .text_size(px(13.))
                        .text_color(rgba(0xfaf9f6cc))
                        .child(detail),
                )
        }
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(stage)
        .child(nav_hint)
        .child(caption)
}

/// The "2026" concentric-ring front cover sleeve of the Record Crate (03:14).
fn year_front_sleeve(year: u16, side: f32) -> Div {
    div()
        .relative()
        .size(px(side))
        .rounded(px(6.))
        .overflow_hidden()
        .bg(rgb(0x161426))
        .border_1()
        .border_color(rgba(0x8e95f755))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(side * 0.84))
                .rounded_full()
                .border(px(12.))
                .border_color(rgba(0x5b60c455))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(side * 0.56))
                        .rounded_full()
                        .border(px(10.))
                        .border_color(rgba(0x8e95f788))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .font_family(TypeRole::Display.family())
                                .text_size(px((side * 0.165).clamp(24., 42.)))
                                .text_color(rgb(0xa4a9ff))
                                .child(year.to_string()),
                        ),
                ),
        )
}

/// Overlapping 5-cover collage + lavender numbered list (video 03:26–03:27).
pub(in crate::ui::modals::wrapped) fn top_albums_collage(
    albums: &[Ranked<AlbumRef>],
    covers: &[Option<Arc<Image>>],
    playing_song_id: Option<&str>,
    is_playing: bool,
    t: f32,
    width: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let ink = SlidePalette::Lavender.ink();
    let title_in = phase(t, motion::TITLE);
    let w = f32::from(width);
    let collage_h = (w * 0.64).clamp(176., 230.);
    let eq = equalizer(Duration::from_secs_f32(t), is_playing);
    // Five overlapping cover slots matching 03:26 composition.
    let slots: [(f32, f32, f32); 5] = [
        (0.06, 0.02, 0.36), // #1 top-left
        (0.38, 0.12, 0.38), // #2 center-right large
        (0.18, 0.42, 0.28), // #3 bottom-left
        (0.47, 0.50, 0.24), // #4 bottom-center
        (0.68, 0.42, 0.24), // #5 right
    ];
    let collage = div()
        .relative()
        .w_full()
        .h(px(collage_h))
        .children(slots.into_iter().enumerate().filter_map(|(i, (fx, fy, fs))| {
            let cover = covers.get(i)?.clone();
            let appear = phase(t, (0.12 + i as f32 * 0.08, 0.38));
            let size = w * fs;
            Some(
                div()
                    .absolute()
                    .left(px(w * fx))
                    .top(px(collage_h * fy + 16. * (1. - appear)))
                    .opacity(appear)
                    .shadow_lg()
                    .child(art(cover, px(size), px(size), px(4.))),
            )
        }));

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .relative()
                .top(px(12. * (1. - title_in)))
                .opacity(title_in)
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(23.))
                        .line_height(px(27.))
                        .text_color(ink)
                        .child("Tus top álbumes"),
                ),
        )
        .child(collage)
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pt(px(4.))
                .children(albums.iter().take(5).enumerate().map(|(index, album)| {
                    let appear = phase(t, (0.28 + index as f32 * motion::ROW_STAGGER, 0.34));
                    let song_id = album.preview.as_ref().map(|track| track.id.clone());
                    let is_current = song_id
                        .as_deref()
                        .is_some_and(|id| playing_song_id == Some(id));
                    let row_playing = is_current && is_playing;
                    div()
                        .id(("wrapped-top-album", index))
                        .relative()
                        .top(px(12. * (1. - appear)))
                        .opacity(appear)
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                            if event.standard_click() {
                                if let Some(song) = song_id.clone() {
                                    story.toggle_row_song(index, song, cx);
                                }
                            }
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .w(px(18.))
                                .flex_shrink_0()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if is_current { rgb(WHITE) } else { ink })
                                .child((index + 1).to_string()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .text_left()
                                .child(
                                    div()
                                        .font_family(TypeRole::Display.family())
                                        .text_size(px(16.))
                                        .line_height(px(19.))
                                        .text_color(if is_current { rgb(WHITE) } else { ink })
                                        .truncate()
                                        .child(album.item.title.clone()),
                                )
                                .children(album.item.artist.clone().map(|artist| {
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgba(0xfaf9f6c8))
                                        .truncate()
                                        .child(artist)
                                })),
                        )
                        .child(if row_playing {
                            div()
                                .flex()
                                .items_end()
                                .gap(px(2.))
                                .h(px(12.))
                                .children(eq.map(|h| {
                                    div()
                                        .w(px(2.))
                                        .h(px(h * 0.85))
                                        .rounded_full()
                                        .bg(rgb(WHITE))
                                }))
                                .into_any_element()
                        } else {
                            bundled_glyph("play", 11., if is_current { WHITE } else { 0x8e95f7 })
                                .into_any_element()
                        })
                })),
        )
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::CrateState;

    #[test]
    fn crate_starts_on_year_cover_and_counts_down_from_fifth_to_first_album() {
        let now = Instant::now();
        let mut state = CrateState::new(now);
        assert_eq!(state.album_index(5), None);
        assert!(state.advance(5, true, now));
        assert_eq!(state.album_index(5), Some(4)); // #5
        for expected in [3, 2, 1, 0] {
            assert!(state.advance(5, true, now));
            assert_eq!(state.album_index(5), Some(expected));
        }
        assert!(!state.advance(5, true, now));
        assert!(state.advance(5, false, now));
        assert_eq!(state.album_index(5), Some(1));
    }
}
