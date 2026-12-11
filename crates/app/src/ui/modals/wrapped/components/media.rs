//! Wrapped's song reveals, ranked lists, and interactive album sleeves.

use std::time::{Duration, Instant};

use gpui_kit::{prelude::*, *};
use surco_core::{AlbumRef, Track};
use surco_engine::wrapped::Ranked;

use crate::icons::bundled_glyph;

use super::{
    chrome::equalizer,
    super::{
        fx::demo_art::CoverArt,
        motion::{self, phase, CoverGridFrame},
        slides::grouped,
        story::{art, StoryAction, WrappedStory},
        tokens::{SlidePalette, TypeRole, WHITE},
    },
};

/// Fixed per-slot `(jx_pt, jr_deg)` jitter for `Crate` (`bundle.css:213`, `Crate/README.md`).
/// Belongs to the slot, never to the sleeve, so the stack does not shimmer when sleeves cycle.
const CRATE_SLOTS: [(f32, f32); 6] = [
    (0.0, 0.0),
    (6.0, -1.0),
    (-5.0, 0.8),
    (8.0, 0.6),
    (-7.0, -0.9),
    (5.0, 0.7),
];

/// State for the interactive Record Crate:
/// `step == 0` is the "2026" front sleeve; `1..=count` reveal `#count` down to `#1`.
#[derive(Clone, Debug)]
pub(in crate::ui::modals::wrapped) struct CrateState {
    pub step: usize,
    pub previous_step: usize,
    from: Option<SleeveThrow>,
    pub changed_at: Instant,
    pub interacted: bool,
    drag_start_x: Option<f32>,
    pub drag_dx: f32,
    return_dx: f32,
}

#[derive(Clone, Copy, Debug)]
struct SleeveThrow {
    step: usize,
    start_dx: f32,
    direction: f32,
}

impl CrateState {
    pub(in crate::ui::modals::wrapped) fn new(now: Instant) -> Self {
        Self {
            step: 0,
            previous_step: 0,
            from: None,
            changed_at: now - Duration::from_secs(10),
            interacted: false,
            drag_start_x: None,
            drag_dx: 0.0,
            return_dx: 0.0,
        }
    }

    pub(in crate::ui::modals::wrapped) fn advance(
        &mut self,
        count: usize,
        forward: bool,
        now: Instant,
    ) -> bool {
        if count == 0 {
            return false;
        }
        let next = (self.step + if forward { 1 } else { count }) % (count + 1);
        self.throw_to(next, 0.0, if forward { -1.0 } else { 1.0 }, now);
        true
    }

    fn throw_to(&mut self, next: usize, start_dx: f32, direction: f32, now: Instant) {
        self.previous_step = self.step;
        self.from = Some(SleeveThrow { step: self.step, start_dx, direction });
        self.step = next;
        self.changed_at = now;
        self.interacted = true;
        self.drag_start_x = None;
        self.drag_dx = 0.0;
        self.return_dx = 0.0;
    }

    pub(in crate::ui::modals::wrapped) fn begin_drag(&mut self, x: f32) {
        self.drag_start_x = Some(x);
        self.drag_dx = 0.0;
        self.return_dx = 0.0;
        self.interacted = true;
    }

    pub(in crate::ui::modals::wrapped) fn dragging(&self) -> bool {
        self.drag_start_x.is_some()
    }

    pub(in crate::ui::modals::wrapped) fn transitioning(&self, now: Instant) -> bool {
        let duration = if self.from.is_some() {
            motion::CRATE_TEXT_OUT + motion::CRATE_TEXT_BLANK + motion::CRATE_TEXT_IN
        } else {
            motion::CRATE_SETTLE
        };
        now.duration_since(self.changed_at).as_secs_f32() < duration
    }

    pub(in crate::ui::modals::wrapped) fn move_drag(&mut self, x: f32) -> bool {
        let Some(start) = self.drag_start_x else {
            return false;
        };
        self.drag_dx = x - start;
        true
    }

    pub(in crate::ui::modals::wrapped) fn end_drag(
        &mut self,
        count: usize,
        x: f32,
        scale: f32,
        now: Instant,
    ) -> bool {
        let Some(start) = self.drag_start_x else {
            return false;
        };
        let dx = x - start;
        let threshold = 50.0 * scale.max(0.5);
        if count == 0 || dx.abs() <= threshold {
            self.cancel_drag(now);
            false
        } else {
            self.throw_to((self.step + 1) % (count + 1), dx, dx.signum(), now);
            true
        }
    }

    pub(in crate::ui::modals::wrapped) fn cancel_drag(&mut self, now: Instant) -> bool {
        if self.drag_start_x.take().is_none() {
            return false;
        }
        if self.drag_dx != 0.0 {
            self.return_dx = std::mem::take(&mut self.drag_dx);
            self.from = None;
            self.changed_at = now;
        }
        true
    }

    /// Which album index in `report.top_albums` is facing the listener (`None` on "2026").
    pub(in crate::ui::modals::wrapped) fn album_index(&self, count: usize) -> Option<usize> {
        Self::album_for_step(self.step, count)
    }

    fn album_for_step(step: usize, count: usize) -> Option<usize> {
        if step == 0 || count == 0 {
            return None;
        }
        Some(count.saturating_sub(step).min(count - 1))
    }
}

/// Full-bleed hero artwork + `w26-scrim` dark gradient for `TopSong2` and `TopSong`.
pub(in crate::ui::modals::wrapped) fn full_bleed_song_backdrop(
    cover: Option<CoverArt>,
    frame_width: Pixels,
    frame_height: Pixels,
    radius: Pixels,
) -> Div {
    div()
        .absolute()
        .inset_0()
        .size_full()
        .rounded(radius)
        .overflow_hidden()
        .child(art(cover, frame_width, frame_height, px(0.)))
        // Multi-band `w26-scrim`: clear above 10%, 0.69 by 43%, 0.87 from 64% down.
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(relative(0.10))
                .h(relative(0.54))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x12121200), 0.),
                    linear_color_stop(rgba(0x121212de), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(relative(0.64))
                .bottom_0()
                .bg(rgba(0x121212de)),
        )
}

/// A staggered wall of real sleeves that gives way to the ranked song.
pub(in crate::ui::modals::wrapped) fn cover_grid_overlay(
    target_cover: CoverArt,
    mosaic_covers: &[CoverArt],
    frame: CoverGridFrame,
    frame_width: Pixels,
    frame_height: Pixels,
) -> Div {
    let width = f32::from(frame_width);
    let height = f32::from(frame_height);
    let radius = if width / height > 0.66 { 2 } else { 1 };
    let columns = radius * 2 + 1;
    let spacing = (width / (columns as f32 + 0.4)).min(height / 5.6);

    struct Sleeve {
        cover: CoverArt,
        x: f32,
        y: f32,
        side: f32,
        opacity: f32,
    }

    let through = 1.0 - frame.plane_opacity;
    let scale = frame.camera_scale * spacing + (width - 4.4 * spacing).max(0.0) * through;
    let mut sleeves = Vec::with_capacity(columns as usize * 7);
    for row in -3_i32..=3 {
        let stagger = if row % 2 == 0 { 0.0 } else { 0.17 * row.signum() as f32 };
        let row_index = (row + 3) as usize;
        for column in -radius..=radius {
            let is_target = row == 0 && column == 0;
            let cover_index = row_index * 3 + row_index / 2 + (column + radius) as usize;
            let cover = if is_target {
                target_cover.clone()
            } else if let Some(cover) = mosaic_covers.get(cover_index % mosaic_covers.len().max(1)) {
                cover.clone()
            } else {
                continue;
            };
            let x = column as f32 + stagger;
            let y = row as f32 * 0.93;
            let (side, opacity) = motion::cover_grid_tile((x - frame.focus.0).hypot(y - frame.focus.1));
            let side = side * scale;
            let left = width * 0.5 + x * scale - side * 0.5;
            let top = height * 0.5 + y * scale - side * 0.5;
            if left + side <= 0.0 || left >= width || top + side <= 0.0 || top >= height {
                continue;
            }
            sleeves.push(Sleeve {
                cover,
                x: left,
                y: top,
                side,
                opacity,
            });
        }
    }
    sleeves.sort_by(|a, b| a.side.total_cmp(&b.side));

    div()
        .absolute()
        .inset_0()
        .size_full()
        .overflow_hidden()
        .bg(rgb(0x11121a))
        .opacity(frame.plane_opacity)
        .children(sleeves.into_iter().map(|sleeve| {
            div()
                .absolute()
                .left(px(sleeve.x))
                .top(px(sleeve.y))
                .opacity(sleeve.opacity)
                .child(art(Some(sleeve.cover), px(sleeve.side), px(sleeve.side), px(8.)))
        }))
}

/// Content body for `TopSong3` (~88% square cover over blobs) and `TopSong2`/`TopSong`
/// (metadata over full-bleed cover backdrop + scrim).
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn song_reveal_body(
    rank_label: &'static str,
    song: &Ranked<Track>,
    target_cover: Option<CoverArt>,
    t: f32,
    width: Pixels,
    avail_height: Pixels,
    full_bleed: bool,
) -> Div {
    let ink = SlidePalette::Coral.ink();
    let reveal_start = motion::MOSAIC_ZOOM;
    let text_in = phase(t, (reveal_start, 0.45));
    let detail_in = phase(t, (reveal_start + 0.30, 0.35));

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

    let meta = div()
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
        );

    let insight_el = TypeRole::Body
        .apply(div(), width)
        .w(relative(0.88))
        .pt(px(4.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(rgba(0xfaf9f6d4))
        .opacity(detail_in)
        .child(insight);

    if full_bleed {
        return div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .child(meta)
            .child(insight_el);
    }

    // The featured sleeve retains the same corner radius as its tile in the mosaic.
    let side = (width * 0.88).min(avail_height * 0.56);
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .opacity(motion::revealed_song_cover(t))
                .shadow_lg()
                .child(art(target_cover, side, side, px(8.))),
        )
        .child(meta)
        .child(insight_el)
}

/// Exact `Tus top canciones` slide: stepped cover sizes (100/90/80/70/60%),
/// square corners (`radius = 0`), coral Display titles, click any song to play/pause.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn top_tracks_slide(
    tracks: &[Ranked<Track>],
    covers: &[Option<CoverArt>],
    active_index: usize,
    playing_song_id: Option<&str>,
    is_playing: bool,
    t: f32,
    width: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let ink = SlidePalette::Coral.ink();
    let title_in = phase(t, motion::TITLE);
    let base_cover = (f32::from(width) * 0.275).clamp(74., 104.);
    let scales = [1.00f32, 0.90, 0.80, 0.70, 0.60];
    let eq = equalizer(Duration::from_secs_f32(t), is_playing);

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex_shrink_0()
                .relative()
                .top(px(14. * (1. - title_in)))
                .opacity(title_in)
                .pb(px(6.))
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(22.))
                        .line_height(px(26.))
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
                    let title_size = (19. - index as f32 * 0.8).max(15.);

                    div()
                        .id(("wrapped-top-track", index))
                        .relative()
                        .top(px(18. * (1. - appear)))
                        .opacity(appear)
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(1.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                            if event.standard_click() {
                                story.toggle_row_song(index, song_id.clone(), cx);
                            }
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .w(px(18.))
                                .flex_shrink_0()
                                .text_size(px(15.))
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
                                        .child(art(cover, px(side), px(side), px(0.)))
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
                                                        bundled_glyph("play", 10., WHITE)
                                                            .into_any_element()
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

/// Draws a soft contact shadow polygon rotated by `deg` degrees for a record sleeve.
fn rotated_sleeve_shadow(cx: f32, cy: f32, side: f32, deg: f32, alpha: f32) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if alpha <= 0.01 {
                return;
            }
            let ox = f32::from(bounds.left()) + cx;
            let oy = f32::from(bounds.top()) + cy + 3.0;
            let half = side * 0.5;
            let (s, c) = deg.to_radians().sin_cos();
            let corners = [(-half, -half), (half, -half), (half, half), (-half, half)];
            let mut path = PathBuilder::fill();
            for (i, (lx, ly)) in corners.into_iter().enumerate() {
                let p = point(px(ox + lx * c - ly * s), px(oy + lx * s + ly * c));
                if i == 0 {
                    path.move_to(p);
                } else {
                    path.line_to(p);
                }
            }
            path.close();
            if let Ok(built) = path.build() {
                let ab = (alpha.clamp(0., 1.) * 0.42 * 255.).round() as u32;
                window.paint_path(built, rgba(ab));
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// The album stack follows the listener's drag and cycles its sleeves on release.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn album_crate(
    year: u16,
    distinct_albums: u32,
    albums: &[Ranked<AlbumRef>],
    covers: &[Option<CoverArt>],
    crate_state: &CrateState,
    slide_t: f32,
    timer: f32,
    now: Instant,
    motion_on: bool,
    width: Pixels,
    avail_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let ink = SlidePalette::Lavender.ink();
    let count = albums.len().min(5);
    // Leave space for the gesture hint and album caption in short windows.
    let max_stage_h = (f32::from(avail_height) - 155.0).max(145.0);
    let scale = (f32::from(width) * 0.76 / 257.0)
        .min(max_stage_h / 320.0)
        .min(1.6);
    let side = 257.0 * scale;
    let stack_step = 7.3 * scale;
    let max_back = count;
    let top_pad = (max_back as f32) * stack_step + 12.0 * scale;
    let stage_h = side + top_pad + 10.0 * scale;
    let stage_w = f32::from(width);

    let elapsed = if motion_on {
        now.duration_since(crate_state.changed_at).as_secs_f32()
    } else {
        10.0
    };
    let settle_p = motion::ease_out((elapsed / motion::CRATE_SETTLE).clamp(0., 1.));
    let eject_p = motion::ease_in((elapsed / motion::CRATE_EJECT).clamp(0., 1.));
    let eject_alpha = 1.0 - (elapsed / motion::CRATE_EJECT).clamp(0., 1.);

    // 1.15 s nudge gesture hint once the slide timer finishes (while untouched).
    let (nudge_dx, nudge_deg) = if motion_on && !crate_state.interacted && slide_t > timer {
        let (dx, deg) = motion::crate_nudge(slide_t - timer);
        (dx * scale, deg)
    } else {
        (0.0, 0.0)
    };

    let sleeve_art = |step: usize| -> Div {
        if step == 0 || count == 0 {
            year_front_sleeve(year, side)
        } else {
            let idx = count.saturating_sub(step).min(count - 1);
            art(covers.get(idx).cloned().flatten(), px(side), px(side), px(0.))
        }
    };

    let base_left = (stage_w - side) * 0.5;
    let base_top = top_pad;

    // Up to 5 sleeves behind the front one, drawn back-to-front with fixed slot jitter & 7.3 pt rise.
    let back_sleeves: Vec<Div> = (1..=max_back)
        .rev()
        .filter_map(|slot| {
            let future_step = (crate_state.step + slot) % (count + 1);
            if eject_alpha > 0.01 && crate_state.from.is_some_and(|old| old.step == future_step) {
                return None;
            }
            let (jx, jr) = CRATE_SLOTS[slot.min(CRATE_SLOTS.len() - 1)];
            let (prev_jx, _) = CRATE_SLOTS[(slot + 1).min(CRATE_SLOTS.len() - 1)];
            // Step smoothly from slot+1 into slot over 250 ms (`ease-out`).
            let cur_jx = prev_jx + (jx - prev_jx) * settle_p;
            let cur_slot = (slot as f32 + (1.0 - settle_p)).min(max_back as f32);
            let x = base_left + cur_jx * scale;
            let y = base_top - cur_slot * stack_step;
            Some(div()
                .absolute()
                .inset_0()
                .child(rotated_sleeve_shadow(
                    x + side * 0.5,
                    y + side * 0.5,
                    side,
                    jr,
                    0.95,
                ))
                .child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .shadow_md()
                        .child(sleeve_art(future_step)),
                ))
        })
        .collect();

    // Front sleeve: settles from (+8 pt, -8 pt, -1°) in 250 ms, follows drag 1:1 with 0.05°/pt tilt.
    let settle = if crate_state.from.is_some() { 1.0 - settle_p } else { 0.0 };
    let recover = crate_state.return_dx * (1.0 - settle_p);
    let front_dx = crate_state.drag_dx + recover + nudge_dx + 8.0 * scale * settle;
    let front_deg = (crate_state.drag_dx + recover) * 0.05 + nudge_deg - settle;
    let front_x = base_left + front_dx;
    let front_y = base_top - 8.0 * scale * settle + (front_deg.abs() * 0.35 * scale);

    let drag_scale = scale;
    let front_card = div()
        .id("wrapped-crate-front")
        .absolute()
        .left(px(front_x))
        .top(px(front_y))
        .cursor_grab()
        .shadow_lg()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|story, event: &MouseDownEvent, _, cx| {
                if story.crate_drag_start(f32::from(event.position.x), cx) {
                    cx.stop_propagation();
                }
            }),
        )
        .child(sleeve_art(crate_state.step))
        .child(crate_touch_drag(cx.weak_entity(), drag_scale));

    // Thrown outgoing sleeve: flies off (-460 pt, -20 pt, -22°) and fades in 170 ms.
    let outgoing = crate_state
        .from
        .filter(|_| eject_alpha > 0.01)
        .map(|throw| {
            let x = base_left + throw.start_dx + throw.direction * 460.0 * scale * eject_p;
            let y = base_top - 20.0 * scale * eject_p;
            let deg = throw.start_dx * 0.05 + throw.direction * 22.0 * eject_p;
            div()
                .absolute()
                .inset_0()
                .child(rotated_sleeve_shadow(
                    x + side * 0.5,
                    y + side * 0.5,
                    side,
                    deg,
                    eject_alpha,
                ))
                .child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .opacity(eject_alpha)
                        .child(sleeve_art(throw.step)),
                )
        });

    let stage = div()
        .relative()
        .flex_shrink_0()
        .w_full()
        .h(px(stage_h))
        .overflow_hidden()
        .on_mouse_move(cx.listener(|story, event: &MouseMoveEvent, _, cx| {
            story.crate_drag_move(f32::from(event.position.x), cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |story, event: &MouseUpEvent, _, cx| {
                if story.crate_drag_end(f32::from(event.position.x), drag_scale, cx) {
                    cx.stop_propagation();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |story, event: &MouseUpEvent, _, cx| {
                story.crate_drag_end(f32::from(event.position.x), drag_scale, cx);
            }),
        )
        .children(back_sleeves)
        .child(rotated_sleeve_shadow(
            front_x + side * 0.5,
            front_y + side * 0.5,
            side,
            front_deg,
            1.0,
        ))
        .child(front_card)
        .children(outgoing);

    let arrow = |turn: f32| {
        bundled_glyph("arrow-up", 11., 0xfaf9f6)
            .opacity(0.85)
            .with_transformation(Transformation::rotate(radians(turn)))
    };
    let swipe_hint = div()
        .pt(px(4.))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(13.))
        .text_color(rgba(0xfaf9f6d9))
        .child(arrow(-std::f32::consts::FRAC_PI_2))
        .child("Deslizá para explorar")
        .child(arrow(std::f32::consts::FRAC_PI_2));

    // Opacity-only caption swap: 83 ms out -> 130 ms blank -> 367 ms in (zero vertical motion!).
    let (show_new, text_alpha) = if motion_on && crate_state.from.is_some() {
        motion::crate_text_transition(elapsed)
    } else {
        (true, 1.0)
    };
    let shown_step = if show_new {
        crate_state.step
    } else {
        crate_state.previous_step
    };
    let shown_album = CrateState::album_for_step(shown_step, count);

    let caption = match shown_album.and_then(|idx| albums.get(idx).map(|a| (idx, a))) {
        None => div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .opacity(text_alpha)
            .child(
                TypeRole::Headline
                    .apply(div(), width)
                    .text_size(px(24.))
                    .line_height(px(28.7))
                    .text_color(ink)
                    .child(format!(
                        "Reprodujiste\n{} álbumes",
                        grouped(distinct_albums.into())
                    )),
            )
            .child(
                TypeRole::Body
                    .apply(div(), width)
                    .w(relative(0.86))
                    .text_size(px(14.5))
                    .text_color(ink)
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
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(5.))
                .opacity(text_alpha)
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
                        .text_size(px(24.))
                        .line_height(px(28.7))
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
                        .text_size(px(13.5))
                        .text_color(ink)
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
        .child(swipe_hint)
        .child(div().w_full().min_h(px(108.)).flex().justify_center().child(caption))
}

fn crate_touch_drag(story: WeakEntity<WrappedStory>, scale: f32) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let story = story.clone();
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let delta = event.position - event.start_position;
                let dx = delta.x.abs();
                let dy = delta.y.abs();
                let handled = story.update(cx, |story, cx| match event.phase {
                    TouchPhase::Started if bounds.contains(&event.start_position) => {
                        story.crate_drag_start(f32::from(event.start_position.x), cx)
                    }
                    TouchPhase::Moved => {
                        let x = if dx > dy { event.position.x } else { event.start_position.x };
                        story.crate_drag_move(f32::from(x), cx)
                    }
                    TouchPhase::Ended if dy > px(48.) && dy > dx * 1.25 => {
                        if !story.crate_drag_cancel(cx) {
                            return false;
                        }
                        let action = if delta.y < px(0.) { StoryAction::Next } else { StoryAction::Previous };
                        story.perform(action, window, cx);
                        true
                    }
                    TouchPhase::Ended if dx > dy * 1.25 => {
                        story.crate_drag_end(f32::from(event.position.x), scale, cx)
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => story.crate_drag_cancel(cx),
                    _ => false,
                }).unwrap_or(false);
                if handled {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// The "2026" concentric-ring front cover sleeve of the Record Crate (square corners).
fn year_front_sleeve(year: u16, side: f32) -> Div {
    div()
        .relative()
        .size(px(side))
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

/// The covers and their slots use the same scale so the collage stays clear of the ranking.
pub(in crate::ui::modals::wrapped) fn top_albums_collage(
    albums: &[Ranked<AlbumRef>],
    covers: &[Option<CoverArt>],
    playing_song_id: Option<&str>,
    is_playing: bool,
    t: f32,
    width: Pixels,
    avail_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let ink = SlidePalette::Lavender.ink();
    let title_in = phase(t, motion::TITLE);
    let rows = albums.len().min(5);
    let collage_budget = (f32::from(avail_height) - rows as f32 * 48.0 - 56.0).max(64.0);
    let w = f32::from(width).min(435.0).min(collage_budget / 0.72);
    let collage_h = w * 0.72;
    let eq = equalizer(Duration::from_secs_f32(t), is_playing);
    let slots: [(f32, f32, f32); 5] = [
        (0.06, 0.05, 0.41),
        (0.45, 0.02, 0.40),
        (0.64, 0.30, 0.30),
        (0.15, 0.35, 0.27),
        (0.40, 0.39, 0.28),
    ];
    let collage = div()
        .relative()
        .flex_shrink_0()
        .w(px(w))
        .h(px(collage_h))
        .overflow_hidden()
        .children(slots.into_iter().enumerate().filter_map(|(i, (fx, fy, fs))| {
            let cover = covers.get(i)?.clone();
            let appear = phase(t, (0.12 + i as f32 * 0.08, 0.38));
            let size = w * fs;
            Some(
                div()
                    .absolute()
                    .left(px(w * fx))
                    .top(px(w * fy + 8. * (1. - appear)))
                    .opacity(appear)
                    .shadow_lg()
                    .rounded(px(6.))
                    .child(art(cover, px(size), px(size), px(6.))),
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
                .flex_shrink_0()
                .relative()
                .top(px(12. * (1. - title_in)))
                .opacity(title_in)
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(22.))
                        .line_height(px(26.))
                        .text_color(ink)
                        .child("Tus top álbumes"),
                ),
        )
        .child(collage)
        .child(
            div()
                .w_full()
                .max_w(px(480.))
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
                                        .text_size(px(12.5))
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

    use super::{CrateState, CRATE_SLOTS};

    #[test]
    fn crate_cycles_from_year_sleeve_through_fifth_to_first_and_back() {
        let now = Instant::now();
        let mut state = CrateState::new(now);
        assert_eq!(state.album_index(5), None);
        for (step, expected) in [(1, 4), (2, 3), (3, 2), (4, 1), (5, 0)] {
            assert!(state.advance(5, true, now));
            assert_eq!(state.step, step);
            assert_eq!(state.album_index(5), Some(expected));
        }
        assert!(state.advance(5, true, now));
        assert_eq!(state.album_index(5), None);
        assert!(state.advance(5, false, now));
        assert_eq!(state.album_index(5), Some(0));
    }

    #[test]
    fn crate_drag_past_50pt_threshold_throws_and_short_drag_snaps_back() {
        let now = Instant::now();
        let mut state = CrateState::new(now);
        state.begin_drag(200.0);
        state.move_drag(170.0); // -30 pt: below 50 pt threshold
        assert!(!state.end_drag(5, 170.0, 1.0, now));
        assert_eq!(state.step, 0);
        assert_eq!(state.return_dx, -30.0);

        state.begin_drag(200.0);
        assert!(!state.end_drag(5, 200.0, 1.0, now));
        assert_eq!(state.step, 0);

        state.begin_drag(200.0);
        state.move_drag(130.0); // -70 pt: throws forward
        assert!(state.end_drag(5, 130.0, 1.0, now));
        assert_eq!(state.step, 1);
        assert_eq!(CRATE_SLOTS[1], (6.0, -1.0));

        state.begin_drag(130.0);
        assert!(state.end_drag(5, 205.0, 1.0, now));
        assert_eq!(state.step, 2);
        let last_throw = state.from.expect("rightward swipe throws its sleeve");
        assert_eq!(last_throw.start_dx, 75.0);
        assert_eq!(last_throw.direction, 1.0);
    }
}
