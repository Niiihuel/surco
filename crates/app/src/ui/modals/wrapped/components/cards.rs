//! Collectible Artist Card Pack (03:48–04:12) and Top Artists Carousel (04:13–04:19).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{prelude::*, *};
use surco_core::ArtistRef;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui::modals::wrapped) enum PackAction {
    Rip,
    Flip,
    Advance { from: usize, dir: f32 },
}

/// Interactive state for the holographic Foil Card Pack & 5-card collectible deck.
#[derive(Clone, Debug, Default)]
pub(in crate::ui::modals::wrapped) struct PackState {
    pub opened: bool,
    /// `0` shows artist #5 (or last); `count - 1` shows artist #1.
    pub step: usize,
    pub flipped: bool,
    pub last_action: Option<(PackAction, Instant)>,
}

impl PackState {
    pub(in crate::ui::modals::wrapped) fn artist_index(&self, count: usize) -> usize {
        if count == 0 {
            return 0;
        }
        count.saturating_sub(1 + self.step).min(count - 1)
    }

    pub(in crate::ui::modals::wrapped) fn rip(&mut self, now: Instant) -> bool {
        if self.opened {
            return false;
        }
        self.opened = true;
        self.step = 0;
        self.flipped = false;
        self.last_action = Some((PackAction::Rip, now));
        true
    }

    pub(in crate::ui::modals::wrapped) fn flip(&mut self, now: Instant) {
        if !self.opened {
            self.rip(now);
            return;
        }
        self.flipped = !self.flipped;
        self.last_action = Some((PackAction::Flip, now));
    }

    pub(in crate::ui::modals::wrapped) fn turn(
        &mut self,
        count: usize,
        forward: bool,
        now: Instant,
    ) -> bool {
        if !self.opened {
            return self.rip(now);
        }
        if count <= 1 {
            return false;
        }
        let next = if forward {
            if self.step + 1 >= count {
                return false;
            }
            self.step + 1
        } else {
            if self.step == 0 {
                return false;
            }
            self.step - 1
        };
        let from = self.artist_index(count);
        self.step = next;
        self.flipped = false;
        self.last_action = Some((
            PackAction::Advance {
                from,
                dir: if forward { 1. } else { -1. },
            },
            now,
        ));
        true
    }

    pub(in crate::ui::modals::wrapped) fn is_animating(&self, now: Instant) -> bool {
        let Some((action, at)) = self.last_action else {
            return false;
        };
        let elapsed = now.duration_since(at).as_secs_f32();
        match action {
            PackAction::Rip => elapsed < motion::PACK_RIP + 0.1,
            PackAction::Flip => elapsed < motion::FLIP + 0.05,
            PackAction::Advance { .. } => elapsed < motion::MYSTERY_SPIN + 0.15,
        }
    }
}

/// Top of the silver holographic foil pack peeking from the bottom edge on `ArtistsTease` (03:50–03:52).
pub(in crate::ui::modals::wrapped) fn peeking_foil_pack(
    year: u16,
    foil: Option<Arc<RenderImage>>,
    t: f32,
    width: Pixels,
) -> Div {
    let rise = phase(t, (0.55, 0.70));
    let w = (f32::from(width) * 0.84).clamp(240., 336.);
    div()
        .w(px(w))
        .h(px(110.))
        .relative()
        .top(px(90. * (1. - rise)))
        .opacity(rise)
        .rounded_t(px(4.))
        .overflow_hidden()
        .bg(rgb(0xd4d8dc))
        .children(foil.map(|image| {
            img(image)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
        }))
        .child(crimp_strip(16.))
        .child(
            div()
                .relative()
                .flex()
                .justify_between()
                .items_start()
                .px(px(22.))
                .pt(px(26.))
                .text_color(rgb(0x121212))
                .child(
                    div()
                        .font_family(TypeRole::Condensed.family())
                        .font_weight(FontWeight::BLACK)
                        .text_size(px(46.))
                        .line_height(px(42.))
                        .child("Tu artista"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(bundled_glyph("brand-mark", 18., 0x121212))
                        .child(
                            div()
                                .font_family(TypeRole::Condensed.family())
                                .font_weight(FontWeight::BLACK)
                                .text_size(px(16.))
                                .child(format!("WRAPPED {year}")),
                        ),
                ),
        )
}

/// Full interactive Foil Card Pack -> Tear Strip -> 5 Collectible Trading Cards (03:54–04:12).
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn artist_pack_view(
    year: u16,
    artists: &[Ranked<ArtistRef>],
    artist_covers: &[Option<Arc<Image>>],
    song_covers: &[Option<Arc<Image>>],
    foil: Option<Arc<RenderImage>>,
    pack: &PackState,
    now: Instant,
    motion_on: bool,
    width: Pixels,
    frame_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let count = artists.len().min(5);
    let sleeve_w = (f32::from(width) * 0.86)
        .min(f32::from(frame_height) * 0.44)
        .clamp(224., 318.);
    let sleeve_h = sleeve_w * 1.44;
    let card_w = sleeve_w * 0.92;
    let card_h = card_w * 1.38;

    if !pack.opened {
        return div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .id("wrapped-foil-pack")
                    .cursor_pointer()
                    .shadow_lg()
                    .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                        if event.standard_click() {
                            story.rip_pack(cx);
                        }
                        cx.stop_propagation();
                    }))
                    .child(foil_sleeve(year, count, sleeve_w, sleeve_h, foil)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(WHITE))
                            .child("Deslizá o tocá para abrir"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgba(0xfaf9f699))
                            .child("*momento ASMR*"),
                    ),
            );
    }

    let active_idx = pack.artist_index(count);
    let Some(artist) = artists.get(active_idx) else {
        return div();
    };
    let rank = active_idx + 1;
    let elapsed = pack
        .last_action
        .map(|(_, at)| now.duration_since(at).as_secs_f32())
        .unwrap_or(10.);
    let action = pack.last_action.map(|(a, _)| a);

    // Rip-open transition (03:56): top tear strip flies away, sleeve drops, deck rises.
    let rip_time = if motion_on && action == Some(PackAction::Rip) {
        elapsed
    } else {
        motion::PACK_RIP
    };
    let tear_fly = motion::ease_out((rip_time / 0.42).clamp(0., 1.));
    let sleeve_drop = ((rip_time - 0.55) / 0.45).clamp(0., 1.).powi(2);
    let deck_rise = motion::ease_out(((rip_time - 0.35) / 0.52).clamp(0., 1.));

    // 3D Flip projection (`abs(cos θ)`).
    let (show_back, flip_scale) = if motion_on && action == Some(PackAction::Flip) {
        let (crossed, scale) = motion::card_flip(elapsed);
        (if crossed { pack.flipped } else { !pack.flipped }, scale)
    } else {
        (pack.flipped, 1.)
    };

    // #1 Mystery obsidian spin + 4-point sparkles reveal (04:08–04:11).
    let is_number_one = rank == 1;
    let (mystery_revealed, spin_scale, sparkle) = if is_number_one
        && motion_on
        && matches!(action, Some(PackAction::Advance { .. }))
        && elapsed < motion::MYSTERY_SPIN
    {
        motion::mystery_spin(elapsed)
    } else {
        (true, 1., if is_number_one { 1. } else { 0. })
    };

    // Outgoing ejected card (03:59, 04:07).
    let outgoing = match action {
        Some(PackAction::Advance { from, dir }) if motion_on && elapsed < 0.22 => {
            let p = (elapsed / 0.22).powi(2);
            artists.get(from).map(|old| (from, old, dir, p))
        }
        _ => None,
    };

    let heading = if is_number_one && mystery_revealed {
        let mins = (artist.listened_seconds / 60).max(1);
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .opacity(sparkle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(bundled_glyph("sparkle", 16., 0x8e95f7))
                    .child(
                        TypeRole::Headline
                            .apply(div(), width)
                            .text_size(px(21.))
                            .line_height(px(24.))
                            .text_color(SlidePalette::Lavender.ink())
                            .child("Tu top artista"),
                    )
                    .child(bundled_glyph("sparkle", 16., 0x7fe0c6)),
            )
            .child(
                TypeRole::Body
                    .apply(div(), width)
                    .w(relative(0.90))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(rgba(0xfaf9f6d9))
                    .child(format!(
                        "Te hizo compañía por {} minutos y {} reproducciones este año.",
                        grouped(mins),
                        grouped(artist.plays)
                    )),
            )
    } else {
        div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(34.))
            .child(
                TypeRole::Headline
                    .apply(div(), width)
                    .text_size(px(20.))
                    .line_height(px(24.))
                    .text_color(SlidePalette::Lavender.ink())
                    .child(format!("N.º {rank}")),
            )
    };

    let active_cover = artist_covers.get(active_idx).cloned().flatten();
    let active_song_cover = song_covers.get(active_idx).cloned().flatten();
    let visible_face = if is_number_one && !mystery_revealed {
        mystery_card_face(year, card_w, card_h)
    } else {
        trading_card(
            year,
            rank,
            artist,
            active_cover,
            active_song_cover,
            foil.clone(),
            card_w,
            card_h,
            show_back,
        )
    };

    let cur_w = card_w * flip_scale * spin_scale;
    let card_top = 12. + (1. - deck_rise) * 70.;

    let stage = div()
        .relative()
        .w_full()
        .h(px(card_h + 26.))
        .overflow_hidden()
        // Stacked cards peeking behind the top card (03:58, 04:00).
        .children((1..=active_idx.min(2)).rev().map(|depth| {
            let peek_rank = rank - depth;
            let spine = spine_color(peek_rank);
            div()
                .absolute()
                .left(relative(0.5))
                .ml(px(-card_w * 0.5 + depth as f32 * 13.))
                .top(px(card_top + depth as f32 * 6.))
                .w(px(card_w))
                .h(px(card_h - depth as f32 * 12.))
                .opacity(deck_rise * (0.92 - depth as f32 * 0.16))
                .rounded_tl(px(36.))
                .rounded_tr(px(14.))
                .rounded_b(px(14.))
                .bg(rgb(0x1b1a24))
                .border_r(px(18.))
                .border_color(rgb(spine))
                .shadow_md()
        }))
        // Active collectible card (click to 3D-flip!).
        .child(
            div()
                .id("wrapped-active-card")
                .absolute()
                .left(relative(0.5))
                .ml(px(-cur_w * 0.5))
                .top(px(card_top))
                .w(px(cur_w))
                .h(px(card_h))
                .overflow_hidden()
                .opacity(deck_rise)
                .cursor_pointer()
                .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.flip_pack_card(cx);
                    }
                    cx.stop_propagation();
                }))
                .child(
                    div()
                        .relative()
                        .left(px((cur_w - card_w) * 0.5))
                        .child(visible_face),
                ),
        )
        // Four-point holographic sparkles bursting around #1 (04:10–04:11).
        .when(is_number_one && mystery_revealed && sparkle > 0.1, |d| {
            d.child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .ml(px(-card_w * 0.52))
                    .top(px(card_top + card_h * 0.44))
                    .opacity(sparkle)
                    .child(bundled_glyph("sparkle", 24., 0x8e95f7)),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .ml(px(card_w * 0.36))
                    .top(px(card_top + card_h * 0.16))
                    .opacity(sparkle)
                    .child(bundled_glyph("sparkle", 20., 0x7fe0c6)),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .ml(px(card_w * 0.24))
                    .top(px(card_top + card_h * 0.78))
                    .opacity(sparkle)
                    .child(bundled_glyph("sparkle", 28., 0xa8f8fd)),
            )
        })
        // Outgoing ejected card sliding off screen.
        .children(outgoing.map(|(from_idx, old_artist, dir, p)| {
            div()
                .absolute()
                .left(relative(0.5))
                .ml(px(-card_w * 0.5 - dir * p * (card_w + 80.)))
                .top(px(card_top - 12. * p))
                .opacity(1. - p)
                .child(trading_card(
                    year,
                    from_idx + 1,
                    old_artist,
                    artist_covers.get(from_idx).cloned().flatten(),
                    song_covers.get(from_idx).cloned().flatten(),
                    foil.clone(),
                    card_w,
                    card_h,
                    false,
                ))
        }))
        // Ripping foil sleeve dropping away & tear strip flying off (03:56).
        .when(rip_time < motion::PACK_RIP, |d| {
            d.child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .ml(px(-sleeve_w * 0.5))
                    .top(px(6. + sleeve_drop * (sleeve_h + 70.)))
                    .opacity(1. - sleeve_drop)
                    .child(foil_sleeve(year, count, sleeve_w, sleeve_h, foil.clone())),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .ml(px(-sleeve_w * 0.5 + 32. * tear_fly))
                    .top(px(6. - 42. * tear_fly - 48. * sleeve_drop))
                    .w(px(sleeve_w))
                    .h(px(20.))
                    .rounded(px(3.))
                    .overflow_hidden()
                    .bg(rgb(0xd4d8dc))
                    .opacity(1. - sleeve_drop)
                    .child(crimp_strip(20.)),
            )
        });

    let controls = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .id("wrapped-pack-prev")
                        .cursor_pointer()
                        .px_2p5()
                        .py_1()
                        .rounded_full()
                        .bg(rgba(0xffffff1a))
                        .opacity(if pack.step > 0 { 1. } else { 0.3 })
                        .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                            if event.standard_click() {
                                story.turn_pack(false, cx);
                            }
                            cx.stop_propagation();
                        }))
                        .child(bundled_glyph("chevron-left", 14., WHITE)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgba(0xfaf9f6c8))
                        .child("Tocá para girar"),
                )
                .child(
                    div()
                        .id("wrapped-pack-next")
                        .cursor_pointer()
                        .px_2p5()
                        .py_1()
                        .rounded_full()
                        .bg(rgba(0xffffff1a))
                        .opacity(if pack.step + 1 < count { 1. } else { 0.3 })
                        .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                            if event.standard_click() {
                                story.turn_pack(true, cx);
                            }
                            cx.stop_propagation();
                        }))
                        .child(bundled_glyph("chevron-right", 14., WHITE)),
                ),
        )
        .when(pack.step + 1 < count, |d| {
            d.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgba(0xfaf9f699))
                    .child("Deslizá o avanzá para ver la siguiente"),
            )
        });

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .child(heading)
        .child(stage)
        .child(controls)
}

/// Top Artists horizontal carousel (video 04:13–04:19):
/// Page 0 = Overview card (5 overlapping descending circular portraits + numbered lavender list);
/// Pages 1..=count = individual collectible Artist Trading Cards (N.º 1 .. N.º 5).
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn top_artists_carousel(
    year: u16,
    artists: &[Ranked<ArtistRef>],
    artist_covers: &[Option<Arc<Image>>],
    song_covers: &[Option<Arc<Image>>],
    foil: Option<Arc<RenderImage>>,
    page: usize,
    playing_song_id: Option<&str>,
    is_playing: bool,
    t: f32,
    width: Pixels,
    frame_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let count = artists.len().min(5);
    let pages = count + 1;
    let page = page.min(pages.saturating_sub(1));
    let ink = SlidePalette::Lavender.ink();
    let title_in = phase(t, motion::TITLE);
    let card_w = (f32::from(width) * 0.86)
        .min(f32::from(frame_height) * 0.44)
        .clamp(224., 318.);
    let card_h = (card_w * 1.38).min(f32::from(frame_height) * 0.56);
    let eq = equalizer(Duration::from_secs_f32(t), is_playing);

    let title_text = if page == 0 {
        "Tus top artistas".to_owned()
    } else {
        format!("N.º {page}")
    };

    let main_card: AnyElement = if page == 0 {
        // Overview card (04:14): dark glass panel + 5 overlapping circular portraits + list 1..5.
        let portrait_h = (card_h * 0.46).clamp(132., 196.);
        let slots: [(f32, f32, f32); 5] = [
            (0.05, 0.04, 0.42), // #1 top-left large circle
            (0.49, 0.08, 0.36), // #2 top-right medium-large
            (0.08, 0.48, 0.30), // #3 mid-left
            (0.42, 0.48, 0.26), // #4 center
            (0.71, 0.48, 0.24), // #5 right
        ];
        let portraits = div().relative().w_full().h(px(portrait_h)).children(
            slots.into_iter().enumerate().filter_map(|(i, (fx, fy, fs))| {
                let cover = artist_covers.get(i)?.clone();
                let appear = phase(t, (0.14 + i as f32 * 0.08, 0.36));
                let dia = card_w * fs;
                Some(
                    div()
                        .absolute()
                        .left(px(card_w * fx))
                        .top(px(portrait_h * fy + 14. * (1. - appear)))
                        .opacity(appear)
                        .rounded_full()
                        .border_2()
                        .border_color(rgba(0xfaf9f6aa))
                        .shadow_lg()
                        .child(art(cover, px(dia), px(dia), px(dia * 0.5))),
                )
            }),
        );
        div()
            .w(px(card_w))
            .min_h(px(card_h))
            .rounded(px(18.))
            .bg(rgba(0x1c1c20e0))
            .border_1()
            .border_color(rgba(0xfaf9f620))
            .px(px(16.))
            .py(px(14.))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(10.))
            .child(portraits)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .children(artists.iter().take(5).enumerate().map(|(index, artist)| {
                        let appear = phase(t, (0.28 + index as f32 * motion::ROW_STAGGER, 0.34));
                        let song_id = artist.preview.as_ref().map(|track| track.id.clone());
                        let is_current = song_id
                            .as_deref()
                            .is_some_and(|id| playing_song_id == Some(id));
                        let row_playing = is_current && is_playing;
                        div()
                            .id(("wrapped-top-artist-row", index))
                            .relative()
                            .top(px(10. * (1. - appear)))
                            .opacity(appear)
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(10.))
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
                                    .w(px(16.))
                                    .flex_shrink_0()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_current { rgb(WHITE) } else { ink })
                                    .child((index + 1).to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_left()
                                    .font_family(TypeRole::Display.family())
                                    .text_size(px(16.))
                                    .line_height(px(19.))
                                    .text_color(if is_current { rgb(WHITE) } else { ink })
                                    .truncate()
                                    .child(artist.item.name.clone()),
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
                                bundled_glyph("play", 10., if is_current { WHITE } else { 0x8e95f7 })
                                    .into_any_element()
                            })
                    })),
            )
            .into_any_element()
    } else {
        let idx = (page - 1).min(count.saturating_sub(1));
        if let Some(artist) = artists.get(idx) {
            let song_id = artist.preview.as_ref().map(|track| track.id.clone());
            div()
                .id(("wrapped-artist-carousel-card", idx))
                .cursor_pointer()
                .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        if let Some(song) = song_id.clone() {
                            story.toggle_row_song(idx, song, cx);
                        }
                    }
                    cx.stop_propagation();
                }))
                .child(trading_card(
                    year,
                    idx + 1,
                    artist,
                    artist_covers.get(idx).cloned().flatten(),
                    song_covers.get(idx).cloned().flatten(),
                    foil,
                    card_w,
                    card_h,
                    false,
                ))
                .into_any_element()
        } else {
            div().into_any_element()
        }
    };

    let dots = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .pt(px(6.))
        .child(
            div()
                .id("wrapped-artists-prev")
                .cursor_pointer()
                .p_1()
                .opacity(if page > 0 { 0.9 } else { 0.25 })
                .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.turn_artists_page(false, cx);
                    }
                    cx.stop_propagation();
                }))
                .child(bundled_glyph("chevron-left", 14., WHITE)),
        )
        .child(div().flex().items_center().gap(px(6.)).children(
            (0..pages).map(|dot| {
                let active = dot == page;
                div()
                    .id(("wrapped-artists-dot", dot))
                    .cursor_pointer()
                    .w(px(if active { 14. } else { 6. }))
                    .h(px(6.))
                    .rounded_full()
                    .bg(rgba(if active { 0xfaf9f6ff } else { 0xfaf9f64d }))
                    .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                        if event.standard_click() {
                            story.set_artists_page(dot, cx);
                        }
                        cx.stop_propagation();
                    }))
            }),
        ))
        .child(
            div()
                .id("wrapped-artists-next")
                .cursor_pointer()
                .p_1()
                .opacity(if page + 1 < pages { 0.9 } else { 0.25 })
                .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.turn_artists_page(true, cx);
                    }
                    cx.stop_propagation();
                }))
                .child(bundled_glyph("chevron-right", 14., WHITE)),
        );

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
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
                        .child(title_text),
                ),
        )
        .child(main_card)
        .child(dots)
}

fn foil_sleeve(
    year: u16,
    count: usize,
    width: f32,
    height: f32,
    foil: Option<Arc<RenderImage>>,
) -> Div {
    let ink = rgb(0x14131c);
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded(px(4.))
        .overflow_hidden()
        .bg(rgb(0xd4d8dc))
        .children(foil.map(|image| {
            img(image)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
        }))
        .child(crimp_strip(16.))
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .child(crimp_strip(16.)),
        )
        // Perforated tear-strip line right under the top crimp.
        .child(
            div()
                .absolute()
                .top(px(22.))
                .left_0()
                .right_0()
                .h(px(1.))
                .bg(rgba(0x14131c44)),
        )
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .justify_between()
                .px(px(width * 0.085))
                .py(px(30.))
                .text_color(ink)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .justify_between()
                        .items_start()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .font_family(TypeRole::Condensed.family())
                                .font_weight(FontWeight::BLACK)
                                .text_size(px(width * 0.255))
                                .line_height(px(width * 0.23))
                                .text_left()
                                .child("Tu")
                                .child("artista")
                                .child("top"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(6.))
                                .pt(px(4.))
                                .child(bundled_glyph("brand-mark", 20., 0x14131c))
                                .child(
                                    div()
                                        .font_family(TypeRole::Condensed.family())
                                        .font_weight(FontWeight::BLACK)
                                        .text_size(px(18.))
                                        .line_height(px(18.))
                                        .child("WRAPPED"),
                                )
                                .child(
                                    div()
                                        .font_family(TypeRole::Display.family())
                                        .text_size(px(15.))
                                        .line_height(px(16.))
                                        .child(year.to_string()),
                                ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_end()
                        .justify_between()
                        .border_t_1()
                        .border_color(rgba(0x14131c44))
                        .pt(px(10.))
                        .child(
                            div()
                                .font_size_11()
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .child("SOBRE DE TARJETAS"),
                        )
                        .child(
                            div()
                                .font_size_11()
                                .font_weight(FontWeight::BOLD)
                                .child(format!("n.º 1–{count}")),
                        ),
                ),
        )
}

fn crimp_strip(height: f32) -> Div {
    div()
        .h(px(height))
        .w_full()
        .flex()
        .justify_between()
        .bg(rgba(0x2836452e))
        .children((0..56).map(|i| {
            div()
                .h_full()
                .w(px(if i % 3 == 0 { 1.4 } else { 1. }))
                .bg(rgba(if i % 2 == 0 { 0xffffff7a } else { 0x141b2438 }))
        }))
}

/// Obsidian mystery card shown while spinning before #1 reveals (04:08–04:09).
fn mystery_card_face(year: u16, width: f32, height: f32) -> Div {
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded_tl(px(40.))
        .rounded_tr(px(14.))
        .rounded_b(px(14.))
        .overflow_hidden()
        .bg(linear_gradient(
            145.,
            linear_color_stop(rgb(0x141418), 0.),
            linear_color_stop(rgb(0x262436), 1.),
        ))
        .border_1()
        .border_color(rgba(0x8e95f755))
        .flex()
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(bundled_glyph("sparkle", 34., 0x8e95f7))
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px(18.))
                        .text_color(rgba(0xfaf9f6aa))
                        .child("N.º 1"),
                ),
        )
        .child(card_spine(year, 1, 999, 0x9b9ba6, true))
}

/// Front & back of a collectible Wrapped 2026 Artist Trading Card (03:58–04:11).
#[allow(clippy::too_many_arguments)]
fn trading_card(
    year: u16,
    rank: usize,
    artist: &Ranked<ArtistRef>,
    cover: Option<Arc<Image>>,
    song_cover: Option<Arc<Image>>,
    foil: Option<Arc<RenderImage>>,
    width: f32,
    height: f32,
    back: bool,
) -> Div {
    let spine = spine_color(rank);
    let score = (artist.plays * 3 + artist.listened_seconds / 60).clamp(120, 999);
    let mins = (artist.listened_seconds / 60).max(1);
    let active_months = artist.monthly.iter().filter(|&&c| c > 0).count().max(1);
    let card_bg = if rank == 1 || back {
        linear_gradient(
            148.,
            linear_color_stop(rgb(0x7d89f2), 0.),
            linear_color_stop(rgb(0x3a4999), 1.),
        )
    } else if rank == 2 {
        linear_gradient(
            148.,
            linear_color_stop(rgb(0x5d7ce6), 0.),
            linear_color_stop(rgb(0x252d5c), 1.),
        )
    } else {
        linear_gradient(
            152.,
            linear_color_stop(rgb(0x23242c), 0.),
            linear_color_stop(rgb(0x13141a), 1.),
        )
    };

    let main_body = if back {
        // Back of trading card (04:05): artist name, 2x2 stat grid, TOP CANCIÓN chip.
        let top_song_title = artist
            .preview
            .as_ref()
            .map(|t| t.title.clone())
            .unwrap_or_else(|| "Tu favorita".into());
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(16.))
            .py(px(18.))
            .flex()
            .flex_col()
            .justify_between()
            .text_left()
            .child(
                div()
                    .font_family(TypeRole::Display.family())
                    .text_size(px((width * 0.115).clamp(20., 30.)))
                    .line_height(px((width * 0.125).clamp(22., 34.)))
                    .text_color(rgb(WHITE))
                    .line_clamp(2)
                    .child(artist.item.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(stat_cell("REPRODUCCIONES", grouped(artist.plays)))
                            .child(stat_cell("MINUTOS", grouped(mins))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(stat_cell("MESES ACTIVOS", format!("{active_months}/12")))
                            .child(stat_cell("PODER", format!("{score}/1000"))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .p(px(8.))
                    .rounded(px(8.))
                    .bg(rgba(0x12121266))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(art(song_cover, px(34.), px(34.), px(4.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(9.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(0xfaf9f6aa))
                                    .child("TOP CANCIÓN"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(WHITE))
                                    .truncate()
                                    .child(top_song_title),
                            ),
                    ),
            )
    } else {
        // Front of trading card (03:58, 04:04, 04:11): circular artist photo + bold name + bottom metrics.
        let photo = (width * 0.56).clamp(112., 172.);
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(16.))
            .py(px(16.))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .pt(px(6.))
                    .child(
                        div()
                            .p(px(3.))
                            .rounded_full()
                            .bg(linear_gradient(
                                135.,
                                linear_color_stop(rgb(0xfaf4de), 0.),
                                linear_color_stop(rgb(spine), 1.),
                            ))
                            .shadow_lg()
                            .child(art(cover, px(photo), px(photo), px(photo * 0.5))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .text_left()
                    .child(
                        div()
                            .font_family(TypeRole::Display.family())
                            .text_size(px((width * 0.115).clamp(20., 30.)))
                            .line_height(px((width * 0.125).clamp(22., 34.)))
                            .text_color(rgb(WHITE))
                            .line_clamp(2)
                            .child(artist.item.name.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_between()
                            .gap(px(8.))
                            .border_t_1()
                            .border_color(rgba(0xfaf9f633))
                            .pt(px(8.))
                            .child(stat_cell("REPRODUCCIONES", grouped(artist.plays)))
                            .child(stat_cell("MINUTOS", grouped(mins))),
                    ),
            )
    };

    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded_tl(px(40.))
        .rounded_tr(px(14.))
        .rounded_b(px(14.))
        .overflow_hidden()
        .bg(card_bg)
        .border_1()
        .border_color(rgba(0xfaf9f62e))
        .shadow_lg()
        // Subtle iridescent foil sheen across #1 and card backs.
        .children(foil.filter(|_| rank == 1 || back).map(|image| {
            img(image)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(if rank == 1 { 0.24 } else { 0.14 })
        }))
        .child({
            let row = div().relative().size_full().flex();
            if back {
                row.child(card_spine(year, rank, score, spine, false))
                    .child(main_body)
            } else {
                row.child(main_body)
                    .child(card_spine(year, rank, score, spine, true))
            }
        })
}

fn card_spine(year: u16, rank: usize, score: u64, color: u32, right_side: bool) -> Div {
    let dark = rgb(0x141418);
    div()
        .w(px(34.))
        .h_full()
        .flex_shrink_0()
        .bg(rgb(color))
        .when(right_side, |d| d.rounded_tr(px(13.)).rounded_br(px(13.)))
        .when(!right_side, |d| d.rounded_tl(px(39.)).rounded_bl(px(13.)))
        .py(px(12.))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .text_color(dark)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(bundled_glyph("brand-mark", 15., 0x141418))
                .child(
                    div()
                        .font_family(TypeRole::Condensed.family())
                        .font_weight(FontWeight::BLACK)
                        .text_size(px(10.))
                        .child(year.to_string()),
                ),
        )
        .child(
            div()
                .font_family(TypeRole::Condensed.family())
                .font_weight(FontWeight::BLACK)
                .text_size(px(11.))
                .child(format!("#{rank}")),
        )
        .child(
            div()
                .font_family(TypeRole::Display.family())
                .text_size(px(10.))
                .child(score.to_string()),
        )
}

fn stat_cell(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(9.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xfaf9f6aa))
                .child(label),
        )
        .child(
            div()
                .font_family(TypeRole::Display.family())
                .text_size(px(16.))
                .line_height(px(18.))
                .text_color(rgb(WHITE))
                .truncate()
                .child(value),
        )
}

fn spine_color(rank: usize) -> u32 {
    match rank {
        1 => 0x8e95f7,
        2 => 0x7fe0c6,
        3 => 0xc5f06d,
        4 => 0x9b8ef5,
        _ => 0x7fe0c6,
    }
}

trait SmallFontHelper: Styled + Sized {
    fn font_size_11(self) -> Self {
        self.text_size(px(11.))
    }
}
impl SmallFontHelper for Div {}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::PackState;

    #[test]
    fn card_pack_rips_open_flips_and_counts_down_from_fifth_to_first() {
        let now = Instant::now();
        let mut pack = PackState::default();
        assert!(!pack.opened);
        assert!(pack.rip(now));
        assert!(pack.opened);
        assert_eq!(pack.artist_index(5), 4); // N.º 5
        pack.flip(now);
        assert!(pack.flipped);
        assert!(pack.turn(5, true, now));
        assert!(!pack.flipped, "turning resets flip to front face");
        assert_eq!(pack.artist_index(5), 3); // N.º 4
        for expected in [2, 1, 0] {
            assert!(pack.turn(5, true, now));
            assert_eq!(pack.artist_index(5), expected);
        }
        assert!(!pack.turn(5, true, now));
    }
}
