//! Wrapped’s foil pack, collectible artist cards, and artist ranking.

use std::{
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use gpui_kit::{component::button::{Button, ButtonVariants}, prelude::*, *};
use surco_core::ArtistRef;
use surco_engine::wrapped::Ranked;

use crate::icons::bundled_glyph;

use super::{
    chrome::equalizer,
    swipe_hint,
    super::{
        fx::{
            demo_art::{self, CoverArt},
            pack_light, still_foil, text_art,
        },
        motion::{self, phase, PackRip},
        slides::grouped,
        story::{art, WrappedStory},
        tokens::{SlidePalette, TypeRole, WHITE},
    },
};

const CARD_REF_W: f32 = 325.0;
const CARD_REF_H: f32 = 455.0;
const PACK_REF_W: f32 = 353.0;
const PACK_REF_H: f32 = 524.0;
static CARD_GLINT: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../../../assets/wrapped/card-glint.png").to_vec(),
    ))
});

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui::modals::wrapped) enum PackAction {
    Rip { tear: f32 },
    Flip,
    Advance { from: usize, dir: f32, offset: f32, back: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui::modals::wrapped) enum DragSurface {
    Sleeve,
    Stack,
    Ranking,
    ArtistCard,
    Summary,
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

    pub(in crate::ui::modals::wrapped) fn rip(&mut self, now: Instant, tear: f32) -> bool {
        if self.opened {
            return false;
        }
        self.opened = true;
        self.step = 0;
        self.flipped = false;
        self.last_action = Some((PackAction::Rip { tear }, now));
        true
    }

    pub(in crate::ui::modals::wrapped) fn flip(&mut self, now: Instant) {
        if !self.opened {
            self.rip(now, 0.);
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
        self.deal(count, forward, 0.0, now)
    }

    pub(in crate::ui::modals::wrapped) fn deal(
        &mut self, count: usize, forward: bool, offset: f32, now: Instant,
    ) -> bool {
        if !self.opened {
            return self.rip(now, 0.);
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
        let back = self.flipped;
        self.step = next;
        self.flipped = false;
        self.last_action = Some((
            PackAction::Advance {
                from,
                dir: if forward { 1. } else { -1. },
                offset,
                back,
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
            PackAction::Rip { .. } => elapsed < motion::PACK_RIP,
            PackAction::Flip => elapsed < motion::FLIP + 0.05,
            PackAction::Advance { .. } => {
                elapsed < motion::MYSTERY_SPIN.max(motion::CARD_DEAL_STEP) + 0.12
            }
        }
    }
}

pub(in crate::ui::modals::wrapped) fn sleeve_tear(drag: Point<Pixels>, width: Pixels) -> f32 {
    let (distance, direction) = if drag.x.abs() > drag.y.abs() {
        (drag.x.abs(), f32::from(drag.x).signum())
    } else {
        ((-drag.y).max(px(0.)) * 1.5, 1.)
    };
    direction * ((f32::from(distance) - 6.) / (f32::from(width) * 0.55).max(1.)).clamp(0., 1.)
}

fn sleeve_dimensions(width: Pixels, available: Pixels) -> (f32, f32) {
    let scale = (f32::from(width) * 0.85 / PACK_REF_W)
        .min((f32::from(available) - 46.0).max(1.0) / PACK_REF_H)
        .min(1.0);
    (PACK_REF_W * scale, PACK_REF_H * scale)
}

/// Full interactive Foil Card Pack (~88% width, 353×524) -> Tear Strip -> 5 Collectible Trading Cards.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn artist_pack_view(
    year: u16,
    artists: &[Ranked<ArtistRef>],
    artist_covers: &[Option<CoverArt>],
    song_covers: &[Option<CoverArt>],
    foil: Option<Arc<RenderImage>>,
    pack: &PackState,
    drag: Point<Pixels>,
    t: f32,
    now: Instant,
    motion_on: bool,
    width: Pixels,
    avail_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let count = artists.len().min(5);
    let avail_h = f32::from(avail_height);
    let (sleeve_w, sleeve_h) = sleeve_dimensions(width, avail_height);
    let foil = foil.unwrap_or_else(still_foil);
    let enter = phase(t, (0.06, 0.62));
    let pack_top = (avail_h - sleeve_h - 28.) * 0.5 + (avail_h + sleeve_h) * 0.5 * (1. - enter);

    // TradingCard 325×455 scaled to leave room for heading, stack offsets (36.8, 38), & controls.
    let stack_pad_x = 38.0;
    let stack_pad_y = 40.0;
    let settled_card_scale = ((f32::from(width) - stack_pad_x * 0.6) / CARD_REF_W)
        .min(((avail_h - 134.0).max(220.0)) / (CARD_REF_H + stack_pad_y))
        .clamp(0.55, 1.0);

    if !pack.opened {
        let held = if motion_on { sleeve_tear(drag, px(sleeve_w)) } else { 0. };
        // Until the listener grabs it, the swipe demo's hand pulls the strip open a little.
        let demo = (motion_on && held == 0. && t > PACK_HINT_AT)
            .then(|| motion::swipe_demo(t - PACK_HINT_AT));
        let tear = demo.map_or(held, |demo| demo.lift * 0.4);
        let artwork = if tear != 0. {
            let rip = PackRip::held(tear);
            let opening = foil_opening(year, count, sleeve_w, sleeve_h, foil, 0., 0., &rip);
            div().child(opening.light).child(opening.shell)
        } else {
            foil_sleeve(year, count, sleeve_w, sleeve_h, Some(foil))
        };
        let sleeve = div()
            .id("wrapped-foil-pack")
            .absolute()
            .left(relative(0.5))
            .ml(px(-sleeve_w * 0.5))
            .top(px(pack_top))
            .w(px(sleeve_w))
            .h(px(sleeve_h))
            .opacity(enter)
            .cursor_grab()
            .child(artwork);
        return div()
            .w_full()
            .h(avail_height)
            .relative()
            .child(drag_surface(sleeve, DragSurface::Sleeve, cx))
            .child(
                div().absolute().w_full().top(px(pack_top + sleeve_h + 12.))
                    .text_center().opacity(enter * (1. - held.abs()))
                    .child(gesture_hint("Deslizá para abrir")),
            )
            .children(demo.into_iter().flat_map(|demo| {
                // The fingertip runs along the strip, from its left end across the pack.
                let left = (f32::from(width) - sleeve_w) * 0.5;
                let strip = 17. * sleeve_w / PACK_REF_W;
                swipe_hint::touch(
                    (left + sleeve_w * (0.14 + 0.62 * demo.hand), pack_top + strip * 1.6),
                    demo,
                )
            }));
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

    let rip = match action {
        Some(PackAction::Rip { tear }) if motion_on && elapsed < motion::PACK_RIP => {
            Some(PackRip::released(elapsed, tear))
        }
        _ => None,
    };
    let deck_rise = rip.as_ref().map_or(1., |rip| rip.cards);
    let stack_depths = active_idx.min(4);
    let stack_width = CARD_REF_W + stack_depths as f32 * 9.2 + 2.;
    let settled_card_scale = settled_card_scale.min(f32::from(width) / stack_width);
    let stage_h = (CARD_REF_H + stack_depths as f32 * 9.0 + 10.0) * settled_card_scale;
    let card_top = 4.0 + (1.0 - deck_rise) * 64.0 * settled_card_scale;
    let opening = rip.as_ref().map(|rip| {
        let fall_distance = avail_h - pack_top + 132.;
        foil_opening(
            year, count, sleeve_w, sleeve_h, foil, pack_top, fall_distance, rip,
        )
    });
    let spread = rip.as_ref().map_or(1., |rip| 0.32 + 0.68 * rip.spread);
    let mut card_scale = settled_card_scale * (0.87 + 0.13 * deck_rise);
    if let Some(opening) = &opening {
        let spread_depth = stack_depths as f32 * spread;
        let stack_width = CARD_REF_W + spread_depth * 9.2 + 2.;
        let stack_height = CARD_REF_H + spread_depth * 9.0 + 2.;
        let stage_top = (avail_h - stage_h) * 0.5 + if rank == 1 { 32. } else { 9. };
        // The stack can widen once there's room for its bottom edge above the sleeve.
        let covered_scale = opening.mouth / stack_width;
        let exposed_scale = (opening.lip - stage_top - card_top - 3.) / stack_height;
        card_scale = card_scale.min(covered_scale.max(exposed_scale));
    }
    let card_w = CARD_REF_W * card_scale;
    let card_h = CARD_REF_H * card_scale;

    // 2D-simulated 320 ms flip (`abs(cos θ)`, edge-on at 67 ms).
    let (show_back, flip_scale) = if motion_on && action == Some(PackAction::Flip) {
        let (crossed, scale) = motion::card_flip(elapsed);
        (if crossed { pack.flipped } else { !pack.flipped }, scale)
    } else {
        (pack.flipped, 1.)
    };

    // #1 Mystery obsidian spin + 4-point prismatic sparkles reveal.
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

    // Deal timing: top card flies off left in 167 ms (`ease-in`); stack steps up in 283 ms (`ease-out`).
    let step_up = if motion_on && matches!(action, Some(PackAction::Advance { .. })) {
        motion::ease_out((elapsed / motion::CARD_DEAL_STEP).clamp(0., 1.))
    } else {
        1.0
    };
    let outgoing = match action {
        Some(PackAction::Advance { from, dir, offset, back }) if motion_on && elapsed < motion::CARD_DEAL_OUT => {
            let p = motion::ease_in((elapsed / motion::CARD_DEAL_OUT).clamp(0., 1.));
            let fade = 1.0 - ((elapsed - 0.107) / 0.060).clamp(0., 1.);
            artists.get(from).map(|old| (from, old, dir, offset, back, p, fade))
        }
        _ => None,
    };

    let heading = if is_number_one && mystery_revealed {
        let mins = (artist.listened_seconds / 60).max(1);
        div()
            .flex_shrink_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .pb(px(4.))
            .opacity(sparkle)
            .child(
                TypeRole::Headline
                    .apply(div(), width)
                    .text_size(px(21.))
                    .line_height(px(24.))
                    .text_color(SlidePalette::Lavender.ink())
                    .child("Tu top artista"),
            )
            .child(
                TypeRole::Body
                    .apply(div(), width)
                    .w(width * 0.90)
                    .text_size(px(12.5))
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
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .h(px(30.))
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
        mystery_card_face(year, card_scale)
    } else {
        trading_card(
            year,
            rank,
            artist,
            active_cover,
            active_song_cover,
            card_scale,
            show_back,
        )
    };

    let cur_w = card_w * flip_scale * spin_scale;
    // Offset stack slightly left so the +9.2/depth stack behind is visually centered.
    let base_shift_x = -(stack_depths as f32) * 4.6 * card_scale * spread;

    let stage = div()
        .relative()
        .flex_shrink_0()
        .w_full()
        .h(px(stage_h))
        .when(rip.is_none() && !is_number_one, |stage| stage.overflow_hidden())
        // Stacked cards behind: offset +9.2 pt right and +9 pt down per slot (`bundle.css:247`).
        .children((1..=stack_depths).rev().map(|depth| {
            let d = depth as f32 + (1.0 - step_up);
            let dx = 9.2 * d * card_scale * spread;
            let dy = (9.0 * d * spread + 2.0) * card_scale;
            let peek_idx = active_idx.saturating_sub(depth);
            let is_locked = peek_idx == 0;
            div()
                .absolute()
                .left(relative(0.5))
                .ml(px(-card_w * 0.5 + base_shift_x + dx))
                .top(px(card_top + dy))
                .w(px(card_w))
                .h(px(card_h))
                .rounded_tl(px(120.0 * card_scale))
                .rounded_tr(px(12.0 * card_scale))
                .rounded_b(px(12.0 * card_scale))
                .overflow_hidden()
                .bg(rgb(if is_locked { 0x121212 } else { 0x362286 }))
                .shadow_lg()
                .when(!is_locked, |card| {
                    card.child(
                        img(demo_art::trading_card_bg(false))
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                })
                .child(spine_canvas(card_scale, false, is_locked))
        }))
        .child(drag_surface(
            div()
                .id("wrapped-active-card")
                .absolute()
                .left(relative(0.5))
                .ml(px(-cur_w * 0.5 + base_shift_x + 9.2 * (1.0 - step_up) * card_scale)
                    + if rip.is_none() { drag.x } else { px(0.) })
                .top(px(card_top + 9.0 * (1.0 - step_up) * card_scale))
                .w(px(cur_w))
                .h(px(card_h))
                .overflow_hidden()
                .cursor_grab()
                .child(div().relative().left(px((cur_w - card_w) * 0.5)).child(visible_face)),
            DragSurface::Stack,
            cx,
        ))
        .when(is_number_one && mystery_revealed && !show_back, |stage| {
            stage.children([
                (-0.50, 0.45, 39., 0.06),
                (0.50, 0.14, 32., 0.20),
                (0.39, 0.99, 43., 0.34),
            ].into_iter().map(|(x, y, height, delay)| {
                let fade = motion::ease_out((sparkle - delay) / (1. - delay));
                let height = height * card_scale * (0.86 + 0.14 * fade);
                let width = height * (108. / 156.);
                img(Arc::clone(&CARD_GLINT))
                    .absolute()
                    .left(relative(0.5))
                    .ml(px(cur_w * x - width * 0.5) + drag.x)
                    .top(px(card_top + card_h * y - height * 0.5))
                    .w(px(width))
                    .h(px(height))
                    .object_fit(ObjectFit::Fill)
                    .opacity(fade * fade * flip_scale)
            }))
        })
        // Continue the swipe from the released position, clearing the next card.
        .children(outgoing.map(|(from_idx, old_artist, dir, offset, back, p, fade)| {
            div()
                .absolute()
                .left(relative(0.5))
                .ml(px(-card_w * 0.5 + base_shift_x + offset + dir * 420.0 * card_scale * p))
                .top(px(card_top - 15.0 * card_scale * p))
                .opacity(fade)
                .child(trading_card(
                    year,
                    from_idx + 1,
                    old_artist,
                    artist_covers.get(from_idx).cloned().flatten(),
                    song_covers.get(from_idx).cloned().flatten(),
                    card_scale,
                    back,
                ))
        }));

    let hint = if pack.step + 1 < count {
        "Tocá para girar · Deslizá a la derecha para seguir"
    } else {
        "Tocá para girar"
    };
    let labels = rip.as_ref().map_or(1., |rip| rip.labels);
    let hint_in = rip.as_ref().map_or(1., |rip| rip.hint);
    let deck = div()
        .w_full()
        .h(avail_height)
        .relative()
        .flex()
        .flex_col()
        .justify_center()
        .items_center()
        .gap(px(8.))
        .child(heading.relative().top(px(7. * (1. - labels))).opacity(labels))
        .child(stage)
        .child(gesture_hint(hint).relative().top(px(4. * (1. - hint_in))).opacity(hint_in));

    if let Some(opening) = opening {
        div()
            .w_full()
            .h(avail_height)
            .relative()
            .child(opening.light)
            .child(
                div().absolute().left_0().top_0()
                    .w(width)
                    .h(px((opening.lip + 2.).clamp(0., avail_h)))
                    .overflow_hidden()
                    .child(deck),
            )
            .child(opening.shell)
    } else {
        deck
    }
}

/// Seconds after the pack lands before the demo hand starts.
const PACK_HINT_AT: f32 = 1.4;

fn gesture_hint(text: &'static str) -> Div {
    div()
        .flex_shrink_0()
        .text_size(px(13.))
        .line_height(px(16.))
        .text_color(rgba(0xfaf9f6cf))
        .child(text)
}

pub(in crate::ui::modals::wrapped) fn drag_surface<E: InteractiveElement + ParentElement>(
    element: E,
    surface: DragSurface,
    cx: &mut Context<WrappedStory>,
) -> E {
    let story = cx.weak_entity();
    element
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |story, event: &MouseDownEvent, _, cx| {
                story.start_drag(surface, event.position, cx);
            }),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let moving = story.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture
                            && event.pressed_button == Some(MouseButton::Left)
                        {
                            let _ = moving.update(cx, |story, cx| {
                                story.move_drag(surface, event.position, cx)
                            });
                        }
                    });
                    let released = story.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            let handled = released
                                .update(cx, |story, cx| {
                                    story.end_drag(surface, Some(event.position), bounds.size.width, window, cx)
                                })
                                .unwrap_or(false);
                            if handled {
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        }
                    });
                    if surface == DragSurface::Ranking {
                        // Rows keep ordinary touch taps; the story handles horizontal pan gestures here.
                        return;
                    }
                    let touched = story.clone();
                    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let handled = touched
                            .update(cx, |story, cx| match event.phase {
                                TouchPhase::Started => {
                                    bounds.contains(&event.start_position)
                                        && story.start_drag(
                                            surface,
                                            event.start_position,
                                            cx,
                                        )
                                }
                                TouchPhase::Moved => {
                                    story.move_drag(surface, event.position, cx)
                                }
                                TouchPhase::Ended => {
                                    story.end_drag(surface, Some(event.position), bounds.size.width, window, cx)
                                }
                                TouchPhase::Cancelled => {
                                    story.end_drag(surface, None, bounds.size.width, window, cx)
                                }
                            })
                            .unwrap_or(false);
                        if handled {
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
}

/// Artist ranking and the collectible pages that follow it.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn top_artists_carousel(
    year: u16,
    artists: &[Ranked<ArtistRef>],
    artist_covers: &[Option<CoverArt>],
    song_covers: &[Option<CoverArt>],
    page: usize,
    offset: (f32, Pixels),
    flipped: bool,
    flip_at: Instant,
    now: Instant,
    motion_on: bool,
    playing_song_id: Option<&str>,
    is_playing: bool,
    t: f32,
    width: Pixels,
    avail_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let count = artists.len().min(5);
    let pages = count + 1;
    let page = page.min(pages.saturating_sub(1));
    let ink = SlidePalette::Lavender.ink();
    let title_in = phase(t, motion::TITLE);
    let avail_h = f32::from(avail_height);
    // Reserve guaranteed space for title (32 px), dots (28 px), and two gaps (24 px).
    let max_card_h = (avail_h - 75.0).max(60.0);
    let max_card_w = (f32::from(width) * 0.94).min(438.0);
    let card_scale = (max_card_w / CARD_REF_W)
        .min(max_card_h / CARD_REF_H)
        .min(1.0);
    let card_w = px(CARD_REF_W * card_scale);
    let card_h = px(CARD_REF_H * card_scale);
    let stride = card_w + px(16.);
    let (pages_offset, mut drag_offset) = offset;
    if pages_offset == 0. && ((page == 0 && drag_offset > px(0.))
        || (page == count && drag_offset < px(0.)))
    {
        drag_offset *= 0.28;
    }
    let offset = stride * pages_offset + drag_offset;

    let eq = equalizer(Duration::from_secs_f32(t), is_playing);
    let title_text = if page == 0 {
        "Tus top artistas".to_owned()
    } else {
        format!("N.º {page}")
    };

    let render_page = |index: usize, cx: &mut Context<WrappedStory>| -> AnyElement {
        let is_active = index == page;
        if index == 0 {
            let row_height = ((f32::from(card_h) - (count.saturating_sub(1) as f32 * 7.0))
                / count.max(1) as f32)
                .clamp(34.0, 64.0);
            let photo = px((row_height - 8.0).min(56.0));
            let rows = div()
                .w(card_w)
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(7.))
                .children(
                    artists
                        .iter()
                        .take(count)
                        .enumerate()
                        .map(|(index, artist)| {
                            let appear = phase(t, (0.22 + index as f32 * motion::ROW_STAGGER, 0.40));
                            let song_id = artist.preview.as_ref().map(|track| track.id.clone());
                            let selected = song_id
                                .as_deref()
                                .is_some_and(|id| playing_song_id == Some(id));
                            let row_playing = selected && is_playing;
                            let color = if selected { rgb(WHITE) } else { ink };
                            let portrait = artist_covers.get(index).cloned().flatten();

                            div()
                                .id(("wrapped-top-artist-row", index))
                                .relative()
                                .top(px(9.0 * (1.0 - appear)))
                                .opacity(appear)
                                .w_full()
                                .h(px(row_height))
                                .flex()
                                .items_center()
                                .gap(px(11.))
                                .when(is_active && song_id.is_some(), |row| {
                                    row.cursor_pointer().on_click(cx.listener(
                                        move |story, event: &ClickEvent, _, cx| {
                                            if event.standard_click() {
                                                if let Some(song) = song_id.clone() {
                                                    story.toggle_row_song(index, song, cx);
                                                }
                                            }
                                            cx.stop_propagation();
                                        },
                                    ))
                                })
                                .child(
                                    div()
                                        .w(px(19.))
                                        .flex_shrink_0()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(color)
                                        .child((index + 1).to_string()),
                                )
                                .child(art(portrait, photo, photo, photo * 0.5))
                                .child(
                                    TypeRole::Body
                                        .apply(div(), width)
                                        .flex_1()
                                        .min_w_0()
                                        .text_left()
                                        .font_weight(FontWeight::BOLD)
                                        .text_size(px((row_height * 0.34).clamp(14.0, 21.0)))
                                        .line_height(px((row_height * 0.40).clamp(15.0, 24.0)))
                                        .text_color(color)
                                        .child(artist.item.name.clone()),
                                )
                                .child(
                                    div()
                                        .w(px(16.))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .children(row_playing.then(|| {
                                            div().flex().items_end().gap(px(2.)).h(px(12.)).children(
                                                eq.map(|h| {
                                                    div()
                                                        .w(px(2.))
                                                        .h(px(h * 0.85))
                                                        .rounded_full()
                                                        .bg(rgb(WHITE))
                                                }),
                                            )
                                        }))
                                        .children((!row_playing && artist.preview.is_some()).then(
                                            || {
                                                bundled_glyph(
                                                    "play",
                                                    11.,
                                                    if selected { WHITE } else { 0x8e95f7 },
                                                )
                                            },
                                        )),
                                )
                        }),
                );
            return rows.into_any_element();
        }

        let idx = index - 1;
        let flipped = is_active && flipped;
        let flip_elapsed = now.duration_since(flip_at).as_secs_f32();
        let (show_back, flip_scale) = if is_active && motion_on && flip_elapsed < motion::FLIP {
            let (crossed, sc) = motion::card_flip(flip_elapsed);
            (if crossed { flipped } else { !flipped }, sc)
        } else {
            (flipped, 1.0)
        };
        let cur_w = card_w * flip_scale;

        if let Some(artist) = artists.get(idx) {
            div()
                .id(("wrapped-artist-carousel-card", idx))
                .flex_shrink_0()
                .w(card_w)
                .h(card_h)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div().w(cur_w).h(card_h).overflow_hidden().child(
                        div()
                            .relative()
                            .left((cur_w - card_w) * 0.5)
                            .child(trading_card(
                                year,
                                idx + 1,
                                artist,
                                artist_covers.get(idx).cloned().flatten(),
                                song_covers.get(idx).cloned().flatten(),
                                card_scale,
                                show_back,
                            )),
                    ),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        }
    };

    let stage = div()
        .id("wrapped-artists-carousel")
        .relative()
        .w_full()
        .h(card_h)
        .flex_shrink_0()
        .cursor_grab()
        .children((0..pages).filter_map(|index| {
            let x = stride * (index as f32 - page as f32) + offset;
            if x.abs() > (width + card_w) * 0.5 + px(18.) {
                return None;
            }
            Some(div()
                .absolute()
                .left(relative(0.5))
                .ml(x - card_w * 0.5)
                .top_0()
                .w(card_w)
                .h(card_h)
                .flex()
                .items_center()
                .justify_center()
                .child(render_page(index, cx)))
        }));
    let surface = if page == 0 { DragSurface::Ranking } else { DragSurface::ArtistCard };

    let dots = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .children((0..pages).map(|dot| {
            let active = dot == page;
            let label = if dot == 0 {
                "Ver ranking".to_owned()
            } else {
                format!("Ver artista n.º {dot}")
            };
            Button::new(("wrapped-artists-dot", dot))
                .ghost()
                .p_0()
                .size(px(22.))
                .accessibility_label(label)
                .toggled(active)
                .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.set_artists_page(dot, px(0.), cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .w(px(if active { 15. } else { 7. }))
                        .h(px(7.))
                        .rounded_full()
                        .bg(rgba(if active { 0xfaf9f6ff } else { 0xfaf9f64d })),
                )
        }));

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_shrink_0()
                .relative()
                .top(px(10. * (1. - title_in)))
                .opacity(title_in)
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(21.))
                        .line_height(px(25.))
                        .text_color(ink)
                        .child(title_text),
                ),
        )
        .child(drag_surface(stage, surface, cx))
        .child(dots)
}

/// Sealed holographic Foil Card Pack (`353×524` scaled, vertical `"WRAPPED2026"` lockup on right).
fn foil_sleeve(
    year: u16,
    count: usize,
    width: f32,
    height: f32,
    foil: Option<Arc<RenderImage>>,
) -> Div {
    let s = width / PACK_REF_W;
    let ink = rgb(0x080808);
    let lockup = text_art::vertical_lockup("WRAPPED", &year.to_string(), 0x080808, 4);
    let lockup_w = (50.0 * s).clamp(28., 56.);
    let lockup_h = (lockup_w / lockup.aspect).min(height * 0.62);
    let lockup_w = lockup_h * lockup.aspect;

    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .bg(rgb(0xd8e0e4))
        .children(foil.map(|image| {
            img(image)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
        }))
        // Top tear strip (17 pt) + crimped seam.
        .child(crimp_strip(17. * s))
        .child(
            div()
                .absolute()
                .top(px(17. * s))
                .left_0()
                .right_0()
                .h(px(1.))
                .bg(rgba(0x08080840)),
        )
        // Bottom crimped band (24 pt).
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .child(crimp_strip(24. * s)),
        )
        // Giant condensed title on the left (`Tu / artista / top`).
        .child(
            div()
                .absolute()
                .left(px(18. * s))
                .top(px(42. * s))
                .flex()
                .flex_col()
                .font_family(TypeRole::Condensed.family())
                .font_weight(FontWeight::BLACK)
                .text_size(px(100. * s))
                .line_height(px(86. * s))
                .text_left()
                .text_color(ink)
                .child("Tu")
                .child("artista")
                .child("top"),
        )
        // Right edge: Surco 7-bar brand mark + vertical rotated `"WRAPPED2026"`.
        .child(
            div()
                .absolute()
                .right(px(8. * s))
                .top(px(36. * s))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10. * s))
                .child(bundled_glyph("brand-mark", (32. * s).clamp(20., 36.), 0x080808))
                .child(
                    img(lockup.image.clone())
                        .w(px(lockup_w))
                        .h(px(lockup_h))
                        .object_fit(ObjectFit::Fill),
                ),
        )
        // Bottom caption (`SOBRE DE TARJETAS` / `n.º 1-5`).
        .child(
            div()
                .absolute()
                .left(px(20. * s))
                .right(px(14. * s))
                .bottom(px(34. * s))
                .flex()
                .items_end()
                .justify_between()
                .border_t_1()
                .border_color(rgba(0x0808083a))
                .pt(px(8. * s))
                .text_color(ink)
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px((13.5 * s).clamp(9., 15.)))
                        .line_height(px((14. * s).clamp(10., 16.)))
                        .child("SOBRE DE TARJETAS"),
                )
                .child(
                    div()
                        .font_family(TypeRole::Body.family())
                        .font_weight(FontWeight::BOLD)
                        .text_size(px((13.5 * s).clamp(9., 15.)))
                        .line_height(px((14. * s).clamp(10., 16.)))
                        .child(format!("n.º 1–{count}")),
                ),
        )
}

struct FoilOpening {
    light: Div,
    shell: Div,
    lip: f32,
    mouth: f32,
}

#[allow(clippy::too_many_arguments)]
fn foil_opening(
    year: u16,
    count: usize,
    width: f32,
    height: f32,
    foil: Arc<RenderImage>,
    top: f32,
    fall_distance: f32,
    rip: &PackRip,
) -> FoilOpening {
    let scale = width / PACK_REF_W;
    let shrink = 1. - 0.13 * rip.recoil * (1. - rip.drop);
    let body_w = width * shrink;
    let body_h = height * shrink;
    let seam = 17. * scale;
    let body_seam = seam * shrink;
    let lip = top + (height - body_h) * 0.22 + fall_distance * rip.drop + body_seam;
    let tear = rip.tear.abs();
    let from_left = rip.tear >= 0.;
    let drift = (24. * rip.drop - 5. * rip.recoil) * scale * rip.tear.signum();
    let body_left = (width - body_w) * 0.5 + drift;
    let seam_top = lip - body_seam;
    let attached_left = if from_left { body_w * tear } else { 0. };
    let glow_h = scale * (24. + 110. * tear + 132. * rip.lift);
    let glow_x = if from_left { tear * 0.5 } else { 1. - tear * 0.5 };
    let glow_w = width * (0.18 + 1.30 * tear);
    let position = || div()
        .absolute()
        .left(relative(0.5))
        .ml(px(-width * 0.5))
        .top_0()
        .w(px(width));
    let light = position()
        .children((rip.light > 0.).then(|| {
            img(pack_light())
                .absolute()
                .left(px(width * glow_x - glow_w * 0.5 + drift))
                .w(px(glow_w))
                .top(px(lip - glow_h * 0.55))
                .h(px(glow_h))
                .opacity(rip.light)
                .object_fit(ObjectFit::Fill)
        }));
    let shell = position()
        .child(
            div().absolute().left(px(body_left))
                .top(px(lip)).w(px(body_w)).h(px((body_h - body_seam).max(1.)))
                .overflow_hidden()
                .child(
                    div().absolute().top(px(-body_seam)).left_0()
                        .child(foil_sleeve(year, count, body_w, body_h, Some(foil.clone()))),
                ),
        )
        .children((tear < 1.).then(|| {
            div()
                .absolute()
                .left(px(body_left + attached_left))
                .top(px(seam_top))
                .w(px(body_w * (1. - tear)))
                .h(px(body_seam))
                .overflow_hidden()
                .child(
                    div().absolute().left(px(-attached_left)).top_0().w(px(body_w))
                        .child(
                            img(foil.clone()).absolute().top_0().left_0()
                                .w(px(body_w)).h(px(body_h)).object_fit(ObjectFit::Fill),
                        )
                        .child(crimp_strip(body_seam)),
                )
        }))
        .children((tear > 0. && rip.strip_exit < 1.).then(|| {
            let width = body_w + (width - body_w) * rip.lift;
            let top = top - scale * (126. * rip.lift + 365. * rip.strip_exit);
            let bend = scale * (20. + 94. * tear) * tear * (1. - rip.lift);
            let slope = scale * (34. * rip.lift + 21. * rip.strip_exit);
            div()
                .absolute()
                .left(relative(0.5))
                .ml(px(-width * 0.5 - 37. * scale * rip.strip_exit * rip.tear.signum()))
                .top(px(top))
                .w(px(width))
                .h(px(body_seam))
                .opacity(1. - rip.strip_exit.powi(3))
                .child(lifting_strip(foil, rip.tear, bend, slope))
        }));
    FoilOpening {
        light,
        shell,
        lip,
        mouth: (body_w - 2. * drift.abs() - 4.).max(1.),
    }
}

/// The free end bends away from the sleeve while the tear front stays anchored at the seam.
fn lifting_strip(foil: Arc<RenderImage>, tear: f32, bend: f32, slope: f32) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            const SEGMENTS: usize = 14;
            let fraction = tear.abs();
            let x_on_sleeve = |x: f32| if tear > 0. { x } else { 1. - x };
            let w = bounds.size.width;
            let h = bounds.size.height;
            let at = |u: f32, y: f32| {
                let x = u * fraction;
                let fold = (1. - u).powf(1.45);
                point(
                    bounds.left() + w * x_on_sleeve(x + fold * fraction * 0.12 * (bend / 110.)),
                    bounds.top() + h * y - px(bend * fold + slope * (0.5 - x)),
                )
            };
            let size = foil.size(0);
            let image_w = usize::from(size.width);
            let row = usize::from(size.height) / 60;
            let pixels = foil.as_bytes(0).unwrap_or_default();
            let color = |u: f32| -> Hsla {
                let x = (image_w.saturating_sub(1) as f32 * x_on_sleeve(u * fraction)) as usize;
                let offset = (row * image_w + x) * 4;
                match pixels.get(offset..offset + 3) {
                    Some([b, g, r]) => rgb(u32::from_be_bytes([0, *r, *g, *b])).into(),
                    _ => rgb(0xbcc2ec).into(),
                }
            };
            for segment in 0..SEGMENTS {
                let left = segment as f32 / SEGMENTS as f32;
                let right = ((segment + 1) as f32 / SEGMENTS as f32 + 0.004).min(1.);
                let mut foil_panel = PathBuilder::fill();
                foil_panel.move_to(at(left, 0.));
                foil_panel.line_to(at(right, 0.));
                foil_panel.line_to(at(right, 1.));
                foil_panel.line_to(at(left, 1.));
                foil_panel.close();
                if let Ok(path) = foil_panel.build() {
                    window.paint_path(path, linear_gradient(
                        if tear > 0. { 90. } else { 270. },
                        linear_color_stop(color(left), 0.),
                        linear_color_stop(color(right), 1.),
                    ));
                }
            }
            for (y, ink) in [(0.10, 0xffffffb8), (0.32, 0x141b2445), (0.53, 0xffffff88), (0.82, 0x2017355a)] {
                let mut line = PathBuilder::stroke((h * 0.065).max(px(0.55)));
                line.move_to(at(0., y));
                for segment in 1..=SEGMENTS {
                    line.line_to(at(segment as f32 / SEGMENTS as f32, y));
                }
                if let Ok(line) = line.build() {
                    window.paint_path(line, rgba(ink));
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

fn crimp_strip(height: f32) -> Div {
    div()
        .h(px(height))
        .w_full()
        .flex()
        .flex_col()
        .justify_between()
        .bg(rgba(0x141b241e))
        .children((0..5).map(|i| {
            div()
                .w_full()
                .h(px(1.))
                .bg(rgba(if i % 2 == 0 { 0xffffff7a } else { 0x08080828 }))
        }))
}

/// Paints the exact S-curve TradingCard spine (`59.6` -> `39.3` between `y=170` and `y=205`)
/// from `bundle.css:260-261` via GPUI `PathBuilder::cubic_bezier_to`.
fn spine_canvas(s: f32, back: bool, locked: bool) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.left());
            let y0 = f32::from(bounds.top());
            let pt = |rx: f32, ry: f32| point(px(x0 + rx * s), px(y0 + ry * s));
            let mut path = PathBuilder::fill();
            if !back {
                // M265.3 0 H325 V455 H285.6 V205 C285.6 187 265.3 188 265.3 170 Z
                path.move_to(pt(265.3, 0.0));
                path.line_to(pt(325.0, 0.0));
                path.line_to(pt(325.0, 455.0));
                path.line_to(pt(285.6, 455.0));
                path.line_to(pt(285.6, 205.0));
                path.cubic_bezier_to(pt(265.3, 170.0), pt(285.6, 187.0), pt(265.3, 188.0));
                path.close();
            } else {
                // M59.6 0 H0 V455 H39.3 V205 C39.3 187 59.6 188 59.6 170 Z
                path.move_to(pt(59.6, 0.0));
                path.line_to(pt(0.0, 0.0));
                path.line_to(pt(0.0, 455.0));
                path.line_to(pt(39.3, 455.0));
                path.line_to(pt(39.3, 205.0));
                path.cubic_bezier_to(pt(59.6, 170.0), pt(39.3, 187.0), pt(59.6, 188.0));
                path.close();
            }
            if let Ok(built) = path.build() {
                window.paint_path(
                    built,
                    if locked {
                        rgba(0x3a3a3aff)
                    } else {
                        rgba(0xffffff38)
                    },
                );
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Twelve subtle micro-glitter dots for the #1 TradingCard (`bundle.css:286`).
fn card_glitter_canvas() -> Canvas<()> {
    const DOTS: [(f32, f32, f32, bool); 12] = [
        (0.78, 0.09, 1.4, false),
        (0.70, 0.17, 1.2, true),
        (0.62, 0.26, 1.6, false),
        (0.55, 0.33, 1.2, true),
        (0.46, 0.41, 1.4, false),
        (0.40, 0.52, 1.2, false),
        (0.31, 0.60, 1.5, true),
        (0.24, 0.71, 1.2, false),
        (0.15, 0.80, 1.4, false),
        (0.66, 0.30, 1.2, false),
        (0.36, 0.47, 1.2, true),
        (0.20, 0.64, 1.2, false),
    ];
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.left());
            let y0 = f32::from(bounds.top());
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            for (fx, fy, r, gold) in DOTS {
                let cx = x0 + w * fx;
                let cy = y0 + h * fy;
                let mut path = PathBuilder::fill();
                path.move_to(point(px(cx), px(cy - r)));
                path.line_to(point(px(cx + r), px(cy)));
                path.line_to(point(px(cx), px(cy + r)));
                path.line_to(point(px(cx - r), px(cy)));
                path.close();
                if let Ok(built) = path.build() {
                    window.paint_path(
                        built,
                        if gold {
                            rgba(0xe9c572e6)
                        } else {
                            rgba(0xffffffe6)
                        },
                    );
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Matte black locked card shown while spinning before #1 reveals (`w26-card--locked`).
fn mystery_card_face(year: u16, s: f32) -> Div {
    let w = CARD_REF_W * s;
    let h = CARD_REF_H * s;
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .rounded_tl(px(120.0 * s))
        .rounded_tr(px(12.0 * s))
        .rounded_b(px(12.0 * s))
        .overflow_hidden()
        .bg(rgb(0x121212))
        .shadow_lg()
        .child(spine_canvas(s, false, true))
        .child(
            div()
                .absolute()
                .left(px(284.9 * s))
                .top(px(16.6 * s))
                .child(bundled_glyph("brand-mark", 22.0 * s, 0x888888)),
        )
        .child(
            div()
                .absolute()
                .left(px(110. * s))
                .top(px(195. * s))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6. * s))
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px(24. * s))
                        .text_color(rgba(0xfaf9f688))
                        .child("N.º 1"),
                )
                .child(
                    div()
                        .font_family(TypeRole::Condensed.family())
                        .text_size(px(14. * s))
                        .text_color(rgba(0xfaf9f655))
                        .child(year.to_string()),
                ),
        )
}

/// Exact 1:1 `TradingCard` (`325×455` scaled by `s`, r120 arch corner, 225 circular portrait
/// with 3.5 pt chrome ring, S-curve spine 59.6->39.3 with rotated Surco mark + lockup,
/// 60 pt gradient name, hairline rule, stat grid, glitter on #1).
#[allow(clippy::too_many_arguments)]
fn trading_card(
    year: u16,
    rank: usize,
    artist: &Ranked<ArtistRef>,
    cover: Option<CoverArt>,
    song_cover: Option<CoverArt>,
    s: f32,
    back: bool,
) -> Div {
    let w = CARD_REF_W * s;
    let h = CARD_REF_H * s;
    let mins = (artist.listened_seconds / 60).max(1);
    let score = (artist.plays * 3 + mins).clamp(120, 999);
    let active_months = artist.monthly.iter().filter(|&&c| c > 0).count().max(1);

    // Rotated spine typography (`card-ink = #101214`).
    let lockup = text_art::vertical_lockup(&year.to_string(), "WRAPPED", 0x101214, 3);
    let role_lbl = text_art::vertical_label("TOP ARTISTA", 0x101214);
    let rank_lbl = text_art::vertical_label(&format!("N.º {rank}"), 0x101214);
    let lockup_w = 28.0 * s;
    let lockup_h = (lockup_w / lockup.aspect).min(126.0 * s);
    let lockup_w = lockup_h * lockup.aspect;
    let role_w = 9.5 * s;
    let role_h = (role_w / role_lbl.aspect).min(110.0 * s);
    let rank_w = 9.5 * s;
    let rank_h = (rank_w / rank_lbl.aspect).min(46.0 * s);

    let (disc_x, lock_x, lbl_x) = if back {
        (15.9 * s, 14.0 * s, 15.0 * s)
    } else {
        (284.9 * s, 282.0 * s, 300.0 * s)
    };

    let mut card = div()
        .relative()
        .w(px(w))
        .h(px(h))
        .when(!back, |d| {
            d.rounded_tl(px(120.0 * s))
                .rounded_tr(px(12.0 * s))
                .rounded_b(px(12.0 * s))
        })
        .when(back, |d| {
            d.rounded_tl(px(12.0 * s))
                .rounded_tr(px(120.0 * s))
                .rounded_b(px(12.0 * s))
        })
        .overflow_hidden()
        .shadow_lg()
        // Exact multi-radial + vertical linear gradient background (`bundle.css:249-256`).
        .child(
            img(demo_art::trading_card_bg(back))
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill),
        )
        // Exact S-curve spine (`59.6` -> `39.3`).
        .child(spine_canvas(s, back, false))
        // Surco 7-bar brand mark disc on spine (`23.6 × 23.6`).
        .child(
            div()
                .absolute()
                .left(px(disc_x))
                .top(px(16.6 * s))
                .size(px(23.6 * s))
                .flex()
                .items_center()
                .justify_center()
                .child(bundled_glyph("brand-mark", 21.0 * s, 0x101214)),
        )
        // Rotated `2026 WRAPPED` italic lockup on spine.
        .child(
            img(lockup.image.clone())
                .absolute()
                .left(px(lock_x))
                .top(px(44.0 * s))
                .w(px(lockup_w))
                .h(px(lockup_h))
                .object_fit(ObjectFit::Fill),
        )
        // Rotated `TOP ARTISTA` & `N.º X` on lower narrow spine.
        .child(
            img(role_lbl.image.clone())
                .absolute()
                .left(px(lbl_x))
                .top(px(230.6 * s))
                .w(px(role_w))
                .h(px(role_h))
                .object_fit(ObjectFit::Fill),
        )
        .child(
            img(rank_lbl.image.clone())
                .absolute()
                .left(px(lbl_x))
                .top(px(396.0 * s))
                .w(px(rank_w))
                .h(px(rank_h))
                .object_fit(ObjectFit::Fill),
        );

    if !back {
        // FRONT FACE: 225 circular portrait at (21.6, 21.4) with 3.5 pt chrome ring.
        let photo_dia = 225.0 * s;
        let inner_dia = (225.0 - 7.0) * s;
        let name_sprite = text_art::gradient_artist_name(&artist.item.name, 0xd8f8f5, 0xe8dbf7);
        // 60 pt cap height (44 pt ink height), reduced if name would exceed 252 pt width.
        let max_name_w = 252.0 * s;
        let base_name_h = 46.0 * s;
        let natural_w = base_name_h * name_sprite.aspect;
        let (name_w, name_h) = if natural_w > max_name_w {
            (max_name_w, max_name_w / name_sprite.aspect)
        } else {
            (natural_w, base_name_h)
        };

        card = card
            .child(
                div()
                    .absolute()
                    .left(px(21.6 * s))
                    .top(px(21.4 * s))
                    .size(px(photo_dia))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(art(cover, px(inner_dia), px(inner_dia), px(inner_dia * 0.5)))
                    .child(
                        img(demo_art::chrome_ring())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    ),
            )
            // Single-line 60 pt condensed gradient artist name at (17.9, 279).
            .child(
                img(name_sprite.image.clone())
                    .absolute()
                    .left(px(17.9 * s))
                    .top(px(279.0 * s + (48.0 * s - name_h) * 0.5))
                    .w(px(name_w))
                    .h(px(name_h))
                    .object_fit(ObjectFit::Fill),
            )
            // Hairline divider `#e1dfff` at (16.6, 370.9), width 252.7.
            .child(
                div()
                    .absolute()
                    .left(px(16.6 * s))
                    .top(px(370.9 * s))
                    .w(px(252.7 * s))
                    .h(px(1.0))
                    .bg(rgb(0xe1dfff)),
            )
            // Front stats grid at (16.9, 384.2), column pitch 106.7 pt.
            .child(
                div()
                    .absolute()
                    .left(px(16.9 * s))
                    .top(px(384.2 * s))
                    .w(px(252.0 * s))
                    .flex()
                    .text_left()
                    .child(
                        div()
                            .w(px(106.7 * s))
                            .flex_shrink_0()
                            .child(card_stat("MINUTOS", grouped(mins), 30.0 * s, s)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(card_stat("REPRODUCCIONES", grouped(artist.plays), 30.0 * s, s)),
                    ),
            );
    } else {
        // BACK FACE: Artist name at (74.3, 50), rule at (59.6, 198.6), 2×2 stats at (59.6, 218.6),
        // TOP CANCIÓN at (60.3, 380.9) with 55×55 square cover.
        let top_song_title = artist
            .preview
            .as_ref()
            .map(|t| t.title.clone())
            .unwrap_or_else(|| "Tu favorita".into());
        card = card
            .child(
                div()
                    .absolute()
                    .left(px(74.3 * s))
                    .top(px(46.0 * s))
                    .w(px(228.0 * s))
                    .font_family(TypeRole::Condensed.family())
                    .font_weight(FontWeight::BLACK)
                    .text_size(px((48.0 * s).clamp(24., 48.)))
                    .line_height(px((48.0 * s).clamp(24., 48.)))
                    .text_left()
                    .text_color(rgb(0xebf0f6))
                    .line_clamp(3)
                    .child(artist.item.name.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(59.6 * s))
                    .top(px(198.6 * s))
                    .w(px(249.3 * s))
                    .h(px(1.0))
                    .bg(rgb(0xe1dfff)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(59.6 * s))
                    .top(px(218.6 * s))
                    .w(px(250.0 * s))
                    .flex()
                    .flex_col()
                    .gap(px(24.0 * s))
                    .text_left()
                    .child(
                        div()
                            .flex()
                            .child(
                                div()
                                    .w(px(129.0 * s))
                                    .flex_shrink_0()
                                    .child(card_stat("MINUTOS", grouped(mins), 26.0 * s, s)),
                            )
                            .child(div().flex_1().min_w_0().child(card_stat(
                                "REPRODUCCIONES",
                                grouped(artist.plays),
                                26.0 * s,
                                s,
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .child(div().w(px(129.0 * s)).flex_shrink_0().child(card_stat(
                                "MESES ACTIVOS",
                                format!("{active_months}/12"),
                                26.0 * s,
                                s,
                            )))
                            .child(div().flex_1().min_w_0().child(card_stat(
                                "PODER",
                                format!("{score}"),
                                26.0 * s,
                                s,
                            ))),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(60.3 * s))
                    .top(px(380.9 * s))
                    .w(px(248.0 * s))
                    .flex()
                    .items_center()
                    .gap(px(13.6 * s))
                    .text_left()
                    .child(art(song_cover, px(55.0 * s), px(55.0 * s), px(0.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4. * s))
                            .child(
                                div()
                                    .font_family(TypeRole::Display.family())
                                    .text_size(px((7.5 * s).clamp(7., 10.)))
                                    .text_color(rgb(0xddfae8))
                                    .child("TOP CANCIÓN"),
                            )
                            .child(
                                div()
                                    .font_family(TypeRole::Condensed.family())
                                    .font_weight(FontWeight::BLACK)
                                    .text_size(px((16.0 * s).clamp(11., 18.)))
                                    .line_height(px((18.0 * s).clamp(12., 20.)))
                                    .text_color(rgb(0xebf0f6))
                                    .truncate()
                                    .child(top_song_title),
                            ),
                    ),
            );
    }

    if rank == 1 {
        card = card.child(card_glitter_canvas());
    }
    card
}

fn card_stat(label: &'static str, value: String, val_size: f32, s: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0 * s))
        .child(
            div()
                .font_family(TypeRole::Display.family())
                .text_size(px((9.0 * s).clamp(7.5, 10.5)))
                .line_height(px((10.0 * s).clamp(8.5, 11.5)))
                .text_color(rgb(0xddfae8))
                .child(label),
        )
        .child(
            div()
                .font_family(TypeRole::Condensed.family())
                .font_weight(FontWeight::BLACK)
                .text_size(px(val_size.clamp(16., 32.)))
                .line_height(px((val_size * 0.85).clamp(16., 28.)))
                .text_color(rgb(0xddfae8))
                .truncate()
                .child(value),
        )
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{point, px, sleeve_tear, PackAction, PackState};

    #[test]
    fn the_tear_tracks_distance_and_mirrors_with_the_drag() {
        let width = px(320.);
        let start = sleeve_tear(point(px(36.), px(0.)), width);
        let middle = sleeve_tear(point(px(112.), px(0.)), width);
        assert!(0. < start && start < middle && middle < 1.);
        assert_eq!(sleeve_tear(point(px(-112.), px(0.)), width), -middle);
        assert_eq!(sleeve_tear(point(px(220.), px(0.)), width), 1.);
        assert_eq!(sleeve_tear(point(px(0.), px(100.)), width), 0.);
    }

    #[test]
    fn card_pack_rips_open_flips_and_counts_down_from_fifth_to_first() {
        let now = Instant::now();
        let mut pack = PackState::default();
        assert!(!pack.opened);
        assert!(pack.rip(now, 0.));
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

    #[test]
    fn a_dealt_card_keeps_its_released_position_and_visible_face() {
        let now = Instant::now();
        let mut pack = PackState::default();
        pack.rip(now, 0.);
        pack.flip(now);
        assert!(pack.deal(5, true, 82.0, now));
        assert_eq!(pack.last_action, Some((PackAction::Advance {
            from: 4, dir: 1.0, offset: 82.0, back: true,
        }, now)));
        assert!(!pack.flipped);
    }
}
