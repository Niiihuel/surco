//! Time curves measured frame by frame on the reference capture (60 fps).

use std::f32::consts::PI;

use gpui_kit::Rgba;

pub(super) type Curve = [f32; 4];
// Shared client curves (docs/wrapped-motion-spec.md, "Shared curves").
pub(super) const FADE_IN: Curve = [0., 0., 0.7, 1.];
pub(super) const MOVE_IN: Curve = [0.6, 0., 0., 1.];
// Measured on the 60 fps recording.
pub(super) const PAGE_PUSH: Curve = [0.24, 0.55, 0.37, 1.];
pub(super) const ENTRANCE: Curve = [0.3, 0.95, 0.85, 1.];
pub(super) const IN_OUT: Curve = [0.65, 0., 0.35, 1.];
pub(super) const EASE_IN: Curve = [0.5, 0., 0.9, 0.4];
pub(super) const FLIP_CURVE: Curve = [0.25, 0.8, 0.3, 1.];
pub(super) const COUNT: Curve = [0.45, 0., 0.4, 1.];

/// The outgoing slide leaves upward over the incoming one, which stays still. Measured 380 ms.
pub(super) const PAGE: f32 = 0.38;
/// The thermal field blooms in from its edge after the page settles.
pub(super) const FIELD: (f32, f32) = (0.08, 0.95);
pub(super) const TITLE: (f32, f32) = (0.10, 0.45);
pub(super) const DETAIL: (f32, f32) = (0.80, 0.35);
pub(super) const ROW_STAGGER: f32 = 0.14;
pub(super) const ROW_CYCLE: f32 = 3.2;
pub(super) const ROLL: f32 = 1.95;
/// The overlay rise, 300 ms.
pub(super) const FOOTER: f32 = 0.30;
pub(super) const FLIP: f32 = 0.32;
pub(super) const PACK_RIP: f32 = 1.22;
pub(super) const MYSTERY_SPIN: f32 = 1.15;
pub(super) const CRATE_EJECT: f32 = 0.17;
pub(super) const CRATE_SETTLE: f32 = 0.25;
pub(super) const CRATE_TEXT_OUT: f32 = 0.083;
pub(super) const CRATE_TEXT_BLANK: f32 = 0.130;
pub(super) const CRATE_TEXT_IN: f32 = 0.367;
pub(super) const CRATE_NUDGE: f32 = 1.15;
pub(super) const CARD_DEAL_OUT: f32 = 0.167;
pub(super) const CARD_DEAL_STEP: f32 = 0.283;
pub(super) const CAROUSEL_SETTLE: f32 = 0.28;
pub(super) const COVER_GRID_ROAM: f32 = 0.72;
pub(super) const COVER_GRID_ZOOM: f32 = 0.617;
pub(super) const COVER_GRID_HOLD: f32 = 0.367;
pub(super) const COVER_GRID_EXIT: f32 = 0.300;
pub(super) const COVER_GRID_EXIT_START: f32 = COVER_GRID_ROAM + COVER_GRID_ZOOM + COVER_GRID_HOLD;
pub(super) const MOSAIC_ZOOM: f32 = COVER_GRID_EXIT_START + COVER_GRID_EXIT;

/// Slide content layer entrance, measured in the client. The client's exit (fade after 333 ms,
/// −30 px) is left out: the 380 ms page push carries the old page off before it would show.
pub(super) const LAYER_ENTER: f32 = 0.667;
pub(super) const LAYER_SHIFT: f32 = 30.;
/// Overlay rise measured in the client: 8 dp over 300 ms (`FOOTER`).
pub(super) const OVERLAY_RISE: f32 = 8.;

pub(super) fn page(p: f32) -> f32 {
    ease(PAGE_PUSH, p)
}

pub(super) fn ease(curve: Curve, p: f32) -> f32 {
    let [x1, y1, x2, y2] = curve;
    if !(0. < p && p < 1.) {
        return p.clamp(0., 1.);
    }
    let cubic = |t: f32, a: f32, b: f32| {
        3. * (1. - t).powi(2) * t * a + 3. * (1. - t) * t * t * b + t.powi(3)
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let t = (lo + hi) * 0.5;
        if cubic(t, x1, x2) < p {
            lo = t;
        } else {
            hi = t;
        }
    }
    cubic((lo + hi) * 0.5, y1, y2)
}

fn progress(elapsed: f32, start: f32, duration: f32) -> f32 {
    ((elapsed - start) / duration).clamp(0., 1.)
}

pub(super) fn ease_out(p: f32) -> f32 {
    ease(ENTRANCE, p)
}

pub(super) fn ease_in_out(p: f32) -> f32 {
    ease(IN_OUT, p)
}

pub(super) fn ease_in(p: f32) -> f32 {
    ease(EASE_IN, p)
}

/// Eased progress of a `(delay, duration)` phase at `t` seconds into the slide.
pub(super) fn phase(t: f32, (delay, duration): (f32, f32)) -> f32 {
    ease_out(progress(t, delay, duration))
}

/// One loop of the swipe-up demo, measured from the reference at 74-77.5 s.
pub(super) const SWIPE_LOOP: f32 = 3.2;

/// The demo hand at `s` seconds into a loop: it rests, presses (a disc grows under the
/// fingertip, then a ring), drags the page up, lets go (the page springs back) and returns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SwipeDemo {
    /// 0..1: the disc under the fingertip.
    pub press: f32,
    /// 0..1: the ring around the disc.
    pub ring: f32,
    /// 0..1 of the full climb the hand has made.
    pub hand: f32,
    /// 0..1 of the full climb the page is lifted: it follows the hand most of the way.
    pub lift: f32,
}

pub(super) fn swipe_demo(s: f32) -> SwipeDemo {
    let s = s.rem_euclid(SWIPE_LOOP);
    let held = 1. - progress(s, 2.2, 0.2);
    let climb = ease_in_out(progress(s, 1.0, 1.0));
    let back = ease_in_out(progress(s, 2.4, 0.6));
    let spring = ease_out(progress(s, 2.2, 0.35));
    SwipeDemo {
        press: ease_out(progress(s, 0.5, 0.25)) * held,
        ring: ease_out(progress(s, 0.8, 0.15)) * held,
        hand: climb * (1. - back),
        lift: 0.85 * climb * (1. - spring),
    }
}

/// `(opacity, offset_y)` of an entering slide layer `t` seconds after it was revealed.
pub(super) fn layer_enter(t: f32) -> (f32, f32) {
    let p = progress(t, 0., LAYER_ENTER);
    (ease(FADE_IN, p), LAYER_SHIFT * (1. - ease(MOVE_IN, p)))
}

/// The envelope remains opaque while the cards rise behind its opening.
pub(super) struct PackRip {
    /// Signed fraction of the seam torn. Positive starts at the left edge.
    pub tear: f32,
    pub lift: f32,
    pub strip_exit: f32,
    pub recoil: f32,
    pub drop: f32,
    pub cards: f32,
    pub spread: f32,
    pub labels: f32,
    pub hint: f32,
    pub light: f32,
}

impl PackRip {
    pub(super) fn held(tear: f32) -> Self {
        Self {
            tear,
            lift: 0.,
            strip_exit: 0.,
            recoil: 0.,
            drop: 0.,
            cards: 0.,
            spread: 0.,
            labels: 0.,
            hint: 0.,
            light: tear.abs() * 0.55,
        }
    }

    pub(super) fn released(t: f32, tear: f32) -> Self {
        let remaining = 1. - tear.abs();
        let finish = 0.28 * remaining;
        let direction = if tear < 0. { -1. } else { 1. };
        let tear = direction * (tear.abs() + remaining * phase(t, (0., finish.max(0.01))));
        let delay = finish * 0.55;
        let lift = phase(t, (finish, 0.31));
        let strip_exit = ease_in(progress(t, 0.30 + delay, 0.43));
        let fall = progress(t, 0.39 + delay, 0.52);
        let drop = fall.powf(1.9);
        Self {
            tear,
            lift,
            strip_exit,
            recoil: lift,
            drop,
            cards: ease([0.26, 0.78, 0.40, 1.08], progress(t, 0.28 + delay, 0.58)),
            spread: phase(t, (0.52 + delay, 0.43)),
            labels: phase(t, (0.68 + delay, 0.32)),
            hint: phase(t, (0.80 + delay, 0.26)),
            light: (0.55 * tear.abs() + 0.45 * lift) * (1. - fall),
        }
    }
}

/// Each stage: goal, start second on the whole-second clock, duration. Each counts from the previous goal.
const STAGES: [(u64, f32, f32); 4] = [
    (500, 0.0, 1.69),
    (2_000, 2.0, 0.70),
    (10_000, 3.0, 0.68),
    (u64::MAX, 4.0, 2.0),
];
const POP: f32 = 0.28;

const TEAL: u32 = 0x7fe0c6;
const LAVENDER: u32 = 0x8e95f7;
const LIME: u32 = 0xc5f06d;
const INK: [u32; 4] = [TEAL, TEAL, LAVENDER, LIME];
const PRAISE: [&str; 4] = ["Bien hecho", "Buen trabajo", "Bravo", "Estupendo"];

pub(super) struct Count {
    pub value: u64,
    pub praise: &'static str,
    /// Opacity of the praise line, which fades in again whenever it changes.
    pub praise_in: f32,
    pub ink: Rgba,
    /// Subtle scale multiplier (1.0..1.08) that punches briefly on each milestone landing.
    pub pop: f32,
}

/// The last stage used for `total`: the first one whose goal reaches it. Later stages are skipped.
fn last_stage(total: u64) -> usize {
    STAGES
        .iter()
        .position(|&(goal, _, _)| goal >= total)
        .unwrap_or(STAGES.len() - 1)
}

/// The minutes counter climbs in monotone stages and lands on the exact total.
pub(super) fn minutes(t: f32, total: u64) -> Count {
    let last = last_stage(total);
    let pop = STAGES[..=last]
        .iter()
        .find_map(|&(_, start, duration)| {
            let settled_for = t - (start + duration);
            (0. ..POP)
                .contains(&settled_for)
                .then(|| 1. + 0.06 * (settled_for / POP * PI).sin())
        })
        .unwrap_or(1.);
    let word = (t.floor() as usize).min(last).min(PRAISE.len() - 1);
    let since_word = t - word as f32;
    let mut from = 0;
    for (stage, &(goal, start, duration)) in STAGES[..=last].iter().enumerate() {
        let goal = goal.min(total);
        let p = progress(t, start, duration);
        if p < 1. || stage == last {
            return Count {
                value: from + ((goal - from) as f32 * ease(COUNT, p)).round() as u64,
                praise: PRAISE[word],
                praise_in: ease_out(since_word / 0.30),
                ink: mix(
                    INK[word.saturating_sub(1)],
                    INK[word],
                    ease_out(since_word / 0.35),
                ),
                pop,
            };
        }
        from = goal;
    }
    unreachable!("the last stage always reaches the total")
}

pub(super) fn minutes_duration(total: u64) -> f32 {
    let (_, start, duration) = STAGES[last_stage(total)];
    start + duration
}

/// A slot-machine roll: the value climbs while each new digit drops in from below.
pub(super) fn roll(t: f32, target: u64) -> (u64, f32) {
    let p = progress(t, 0., ROLL);
    let exact = target as f32 * ease(COUNT, p);
    let value = exact.floor() as u64;
    let drift = if p >= 1. { 0. } else { 1. - exact.fract() };
    (value.min(target), drift)
}

/// Smooth date/time slot-machine roll from Jan 1, 12:00 a. m. to the listener's first play.
/// Returns `(month0, day1, hour24, minute, drift)` where `drift` is 0..1 vertical slot offset.
pub(super) fn date_roll(
    t: f32,
    target_month0: u32,
    target_day: u32,
    target_hour: u32,
    target_minute: u32,
) -> (u32, u32, u32, u32, f32) {
    let hold_start = 0.55;
    let duration = 1.65;
    if t <= hold_start {
        return (0, 1, 0, 0, 0.);
    }
    let p = progress(t, hold_start, duration);
    if p >= 1. {
        return (target_month0, target_day, target_hour, target_minute, 0.);
    }
    let eased = ease([0.42, 0., 0.22, 1.], p);
    let target_ordinal = (target_month0 * 30 + target_day.saturating_sub(1)) as f32;
    let cur_ordinal = target_ordinal * eased;
    let month0 = ((cur_ordinal / 30.).floor() as u32).min(11);
    let day = ((cur_ordinal as u32) % 30 + 1).min(28);
    let target_mins = (target_hour * 60 + target_minute) as f32;
    let cur_mins = (target_mins * eased).round() as u32;
    let hour = (cur_mins / 60).min(23);
    let minute = cur_mins % 60;
    let drift = 1. - (cur_ordinal * 0.85).fract();
    (month0, day, hour, minute, drift * 0.45)
}

/// Soft hero bloom behind the `Minutes` total (`bundle.js:340-343`):
/// starts 0.5 s after count lands, rises 1.3 s, holds 0.6 s, decays over 2.4 s.
pub(super) fn minutes_bloom(t: f32, total: u64) -> f32 {
    let since = t - minutes_duration(total) - 0.5;
    if since <= 0. {
        return 0.;
    }
    if since < 1.3 {
        ease_out(since / 1.3)
    } else if since < 1.9 {
        1.0
    } else if since < 4.3 {
        (1.0 - (since - 1.9) / 2.4).clamp(0., 1.)
    } else {
        0.18
    }
}

/// Opacity-only Crate caption swap (`Crate/README.md`):
/// fades old out in 83 ms, stays blank 130 ms, swaps to new at 213 ms, fades in over 367 ms.
pub(super) fn crate_text_transition(elapsed: f32) -> (bool, f32) {
    if elapsed < CRATE_TEXT_OUT {
        (false, 1.0 - (elapsed / CRATE_TEXT_OUT).clamp(0., 1.))
    } else if elapsed < CRATE_TEXT_OUT + CRATE_TEXT_BLANK {
        (true, 0.0)
    } else {
        let p = ((elapsed - CRATE_TEXT_OUT - CRATE_TEXT_BLANK) / CRATE_TEXT_IN).clamp(0., 1.);
        (true, p)
    }
}

/// Crate 1.15 s nudge gesture hint (`bundle.css:215-216`):
/// 0 -> (-10 pt, -1 deg) at 30%, (+10 pt, +1 deg) at 65%, back to 0 at 100%.
pub(super) fn crate_nudge(elapsed: f32) -> (f32, f32) {
    if elapsed <= 0. || elapsed >= CRATE_NUDGE {
        return (0., 0.);
    }
    let p = elapsed / CRATE_NUDGE;
    if p < 0.30 {
        let f = ease_in_out(p / 0.30);
        (-10. * f, -f)
    } else if p < 0.65 {
        let f = ease_in_out((p - 0.30) / 0.35);
        (-10. + 20. * f, -1. + 2. * f)
    } else {
        let f = ease_in_out((p - 0.65) / 0.35);
        (10. * (1. - f), 1. * (1. - f))
    }
}

/// Horizontal 2D-simulated flip projection (`abs(cos θ)`): returns `(show_back, width_scale)`.
pub(super) fn card_flip(elapsed: f32) -> (bool, f32) {
    let p = progress(elapsed, 0., FLIP);
    let angle = PI * ease(FLIP_CURVE, p);
    (angle >= PI * 0.5, angle.cos().abs().max(0.03))
}

/// Full 360° mystery-card spin for the #1 top artist reveal (04:08–04:10):
/// returns `(revealed_front, width_scale, sparkle_progress)`.
pub(super) fn mystery_spin(elapsed: f32) -> (bool, f32, f32) {
    let p = progress(elapsed, 0., MYSTERY_SPIN);
    let eased = ease([0.30, 0.90, 0.40, 1.], p);
    let angle = std::f32::consts::TAU * eased;
    let cos = angle.cos();
    let revealed = p >= 0.52;
    let sparkle = progress(elapsed, MYSTERY_SPIN * 0.55, MYSTERY_SPIN * 0.45);
    (revealed, cos.abs().max(0.04), ease_out(sparkle))
}

/// Camera and focus for the song reveal. The focus uses offsets in sleeve spacings.
#[derive(Clone, Copy, Debug)]
pub(super) struct CoverGridFrame {
    pub focus: (f32, f32),
    pub camera_scale: f32,
    pub plane_opacity: f32,
}

pub(super) fn cover_grid_frame(t: f32, rank: usize) -> Option<CoverGridFrame> {
    if t >= MOSAIC_ZOOM {
        return None;
    }
    if t < COVER_GRID_ROAM {
        let ((x, y), (mid_x, mid_y)): ((f32, f32), (f32, f32)) = match rank % 3 {
            0 => ((-1.0, -2.0), (1.0, -1.0)),
            1 => ((1.0, -2.0), (-1.0, -0.5)),
            _ => ((-1.0, 1.5), (1.0, 0.5)),
        };
        let first = (mid_x - x).hypot(mid_y - y);
        let last = mid_x.hypot(mid_y);
        let travel = progress(t, 0.0, COVER_GRID_ROAM) * (first + last);
        let focus = if travel < first {
            let p = travel / first;
            (x + (mid_x - x) * p, y + (mid_y - y) * p)
        } else {
            let left = (first + last - travel) / last;
            (mid_x * left, mid_y * left)
        };
        return Some(CoverGridFrame {
            focus,
            camera_scale: 1.0,
            plane_opacity: 1.0,
        });
    }

    let zoom = ease_in_out(progress(t, COVER_GRID_ROAM, COVER_GRID_ZOOM));
    let exit = progress(t, COVER_GRID_EXIT_START, COVER_GRID_EXIT).powi(2);
    Some(CoverGridFrame {
        focus: (0.0, 0.0),
        camera_scale: 1.0 + zoom + 2.4 * exit,
        plane_opacity: 1.0 - exit,
    })
}

/// The final cover comes in after the camera has passed through the mosaic.
pub(super) fn revealed_song_cover(t: f32) -> f32 {
    phase(t, (MOSAIC_ZOOM, 0.23))
}

/// Sleeve size as a fraction of its spacing, and opacity as the focus passes by.
pub(super) fn cover_grid_tile(distance: f32) -> (f32, f32) {
    let focus = 1.0 - ease_in_out(distance / 2.2);
    (0.69 + 0.28 * focus, 0.36 + 0.64 * focus)
}

fn mix(from: u32, to: u32, p: f32) -> Rgba {
    let channel = |color: u32, shift: u32| f32::from((color >> shift) as u8) / 255.;
    let lerp = |shift| channel(from, shift) + (channel(to, shift) - channel(from, shift)) * p;
    Rgba {
        r: lerp(16),
        g: lerp(8),
        b: lerp(0),
        a: 1.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURVES: [Curve; 6] = [
        FADE_IN, MOVE_IN, PAGE_PUSH, ENTRANCE, IN_OUT, COUNT,
    ];

    /// The cubic from (0, 0) to (1, 1) with inner control coordinates `a` and `b`, at parameter `t`.
    fn cubic_at(t: f32, a: f32, b: f32) -> f32 {
        3. * (1. - t).powi(2) * t * a + 3. * (1. - t) * t * t * b + t.powi(3)
    }

    #[test]
    fn named_curves_are_bounded_and_monotone() {
        for curve in CURVES {
            assert_eq!(ease(curve, 0.), 0.);
            assert_eq!(ease(curve, 1.), 1.);
            assert_eq!(ease(curve, -0.5), 0.);
            assert_eq!(ease(curve, 1.5), 1.);
            let mut last = 0.;
            for step in 0..=200 {
                let value = ease(curve, step as f32 / 200.);
                assert!(value >= last, "{curve:?} goes back at step {step}");
                last = value;
            }
        }
    }

    #[test]
    fn bisection_matches_the_analytic_curve() {
        for curve in CURVES {
            let [x1, y1, x2, y2] = curve;
            for step in 0..=100 {
                let s = step as f32 / 100.;
                let (x, y) = (cubic_at(s, x1, x2), cubic_at(s, y1, y2));
                assert!(
                    (ease(curve, x) - y).abs() < 2e-3,
                    "{curve:?} at x={x}: {} vs {y}",
                    ease(curve, x)
                );
            }
        }
    }

    #[test]
    fn slide_layers_rest_at_their_keyframes() {
        assert_eq!(layer_enter(0.), (0., LAYER_SHIFT));
        assert_eq!(layer_enter(1.0e6), (1., 0.));
    }

    #[test]
    fn pack_rip_continues_the_drag_and_clears_the_sleeve_before_settling() {
        let held = PackRip::held(-0.58);
        let released = PackRip::released(0., -0.58);
        assert_eq!(released.tear, held.tear);
        assert_eq!(released.lift, held.lift);
        assert_eq!(released.recoil, held.recoil);

        let open = PackRip::released(0.31, -0.58);
        assert_eq!(open.tear, -1.);
        assert!(open.lift > 0.);
        assert_eq!(open.cards, 0.);
        assert_eq!(open.drop, 0.);

        let clearing = PackRip::released(0.64, -0.58);
        assert!(clearing.strip_exit > 0. && clearing.drop > 0. && clearing.cards > 0.);
        assert_eq!(clearing.labels, 0.);

        let settled = PackRip::released(PACK_RIP, -0.58);
        assert_eq!(settled.strip_exit, 1.);
        assert_eq!(settled.drop, 1.);
        assert_eq!(settled.cards, 1.);
        assert_eq!(settled.spread, 1.);
        assert_eq!(settled.labels, 1.);
        assert_eq!(settled.hint, 1.);
    }

    #[test]
    fn minutes_count_up_without_freezing_and_land_on_the_total() {
        for total in [0, 320, 1_450, 6_800, 26_488] {
            let end = minutes_duration(total);
            let mut last = 0;
            let mut run_start = 0.;
            for step in 0..=(end / 0.01).ceil() as usize {
                let t = (step as f32 * 0.01).min(end);
                let value = minutes(t, total).value;
                assert!(value >= last, "{total}: the counter went back at {t}");
                assert!(value <= total, "{total}: overshoot at {t}");
                if step == 0 || value != last {
                    run_start = t;
                }
                if value < total {
                    assert!(
                        t - run_start <= 0.6,
                        "{total}: frozen from {run_start} to {t}"
                    );
                }
                last = value;
            }
            assert_eq!(last, total);
            assert_eq!(minutes(end, total).value, total);
        }
        assert_eq!(minutes_duration(320), 1.69);
    }

    #[test]
    fn the_long_total_holds_each_milestone_on_its_stage() {
        let total = 26_488;
        for (t, value) in [(2.0, 500), (3.0, 2_000), (3.9, 10_000)] {
            assert_eq!(minutes(t, total).value, value);
        }
        // "Estupendo" has faded in by 0.3 s after its second begins.
        assert_eq!(minutes(3.9, total).praise_in, 1.);
        assert_eq!(minutes(minutes_duration(total), total).praise, "Estupendo");
        assert_eq!(minutes(10., 320).praise, "Bien hecho");
    }

    #[test]
    fn small_totals_never_overshoot_their_last_stage() {
        for total in [0, 1, 240, 500, 1_999, 2_000] {
            let end = minutes_duration(total);
            for step in 0..=200 {
                assert!(minutes(end * step as f32 / 200., total).value <= total);
            }
            assert_eq!(minutes(end, total).value, total);
        }
    }

    #[test]
    fn the_roll_settles_on_the_target_without_drift() {
        assert_eq!(roll(0., 31), (0, 1.));
        assert_eq!(roll(ROLL, 31), (31, 0.));
        assert!(roll(ROLL * 0.5, 31).0 < 31);
    }

    #[test]
    fn date_roll_starts_at_january_first_and_lands_on_exact_target() {
        assert_eq!(date_roll(0.0, 4, 13, 15, 45), (0, 1, 0, 0, 0.));
        assert_eq!(date_roll(3.0, 4, 13, 15, 45), (4, 13, 15, 45, 0.));
    }

    #[test]
    fn card_flip_and_mystery_spin_are_bounded_and_switch_faces() {
        assert_eq!(card_flip(0.), (false, 1.));
        assert_eq!(card_flip(FLIP), (true, 1.));
        let (revealed_start, scale_start, _) = mystery_spin(0.);
        let (revealed_end, scale_end, sparkle_end) = mystery_spin(MYSTERY_SPIN);
        assert!(!revealed_start && scale_start > 0.9);
        assert!(revealed_end && scale_end > 0.9 && sparkle_end == 1.);
    }

    #[test]
    fn crate_text_transition_fades_out_blanks_and_fades_in_on_measured_timings() {
        let (swapped0, a0) = crate_text_transition(0.0);
        assert!(!swapped0 && (a0 - 1.0).abs() < 1e-4);
        let (swapped_mid, a_mid) = crate_text_transition(0.12);
        assert!(swapped_mid && a_mid == 0.0);
        let (swapped_in, a_in) = crate_text_transition(0.083 + 0.130 + 0.367);
        assert!(swapped_in && (a_in - 1.0).abs() < 1e-4);
    }

    #[test]
    fn crate_nudge_swings_left_right_and_settles_over_1150ms() {
        assert_eq!(crate_nudge(0.0), (0., 0.));
        let (dx_left, deg_left) = crate_nudge(CRATE_NUDGE * 0.30);
        assert!((dx_left + 10.).abs() < 0.2 && (deg_left + 1.).abs() < 0.05);
        let (dx_right, deg_right) = crate_nudge(CRATE_NUDGE * 0.65);
        assert!((dx_right - 10.).abs() < 0.2 && (deg_right - 1.).abs() < 0.05);
        assert_eq!(crate_nudge(CRATE_NUDGE), (0., 0.));
    }

    #[test]
    fn cover_grid_focus_lands_on_the_song_before_the_camera_push() {
        for rank in 0..3 {
            let start = cover_grid_frame(0.0, rank).expect("wall enters");
            let locked = cover_grid_frame(COVER_GRID_ROAM, rank).expect("song is in focus");
            assert_ne!(start.focus, locked.focus);
            assert_eq!(locked.focus, (0.0, 0.0));
            assert_eq!(locked.camera_scale, 1.0);
        }
    }

    #[test]
    fn cover_grid_retains_legible_sleeves_until_the_reveal() {
        let (resting_size, resting_opacity) = cover_grid_tile(3.0);
        let (focused_size, focused_opacity) = cover_grid_tile(0.0);
        assert!(resting_size > 0.65 && resting_size < focused_size);
        assert!(resting_opacity > 0.3 && resting_opacity < focused_opacity);
        let hold = cover_grid_frame(COVER_GRID_ROAM + COVER_GRID_ZOOM, 0).expect("hold");
        let halfway = cover_grid_frame(COVER_GRID_EXIT_START + COVER_GRID_EXIT * 0.5, 0)
            .expect("through the cover");
        let exit = cover_grid_frame(MOSAIC_ZOOM - 0.05, 0).expect("exit");
        assert_eq!(hold.camera_scale, 2.0);
        assert!((halfway.camera_scale - 2.6).abs() < 0.001);
        assert!((halfway.plane_opacity - 0.75).abs() < 0.001);
        assert_eq!(revealed_song_cover(MOSAIC_ZOOM - 0.04), 0.0);
        assert_eq!(revealed_song_cover(MOSAIC_ZOOM), 0.0);
        assert!(revealed_song_cover(MOSAIC_ZOOM + 0.10) > 0.4);
        assert!(exit.camera_scale > hold.camera_scale && exit.plane_opacity < hold.plane_opacity);
        assert!(cover_grid_frame(MOSAIC_ZOOM, 0).is_none());
    }

    #[test]
    fn swipe_demo_rests_drags_and_springs_back() {
        let rest = swipe_demo(0.2);
        assert_eq!((rest.press, rest.hand, rest.lift), (0., 0., 0.));
        let top = swipe_demo(2.1);
        assert!(top.press > 0.99 && top.ring > 0.99);
        assert!((top.hand - 1.).abs() < 0.01);
        assert!(top.lift > 0.8 && top.lift < top.hand);
        let released = swipe_demo(2.7);
        assert_eq!((released.press, released.lift), (0., 0.));
        assert!(released.hand > 0.);
        assert_eq!(swipe_demo(SWIPE_LOOP + 0.2), rest);
    }
}
