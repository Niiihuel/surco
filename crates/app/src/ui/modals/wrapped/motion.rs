//! Time curves measured frame by frame on the reference capture (60 fps).

use std::f32::consts::PI;

use gpui_kit::Rgba;

use super::super::replay_mobile::motion::{bezier, progress};

pub(super) type Curve = [f32; 4];
// Shared client curves (docs/wrapped-motion-spec.md, "Shared curves").
pub(super) const FADE_IN: Curve = [0., 0., 0.7, 1.];
pub(super) const MOVE_IN: Curve = [0.6, 0., 0., 1.];
// Measured on the 60 fps recording.
pub(super) const PAGE_PUSH: Curve = [0.24, 0.55, 0.37, 1.];
pub(super) const ENTRANCE: Curve = [0.3, 0.95, 0.85, 1.];
pub(super) const IN_OUT: Curve = [0.65, 0., 0.35, 1.];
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
pub(super) const PACK_RIP: f32 = 1.25;
pub(super) const MYSTERY_SPIN: f32 = 1.15;
pub(super) const CRATE_EJECT: f32 = 0.17;
pub(super) const CRATE_SETTLE: f32 = 0.26;
pub(super) const MOSAIC_ZOOM: f32 = 1.25;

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
    bezier(p, curve)
}

pub(super) fn ease_out(p: f32) -> f32 {
    ease(ENTRANCE, p)
}

pub(super) fn ease_in_out(p: f32) -> f32 {
    ease(IN_OUT, p)
}

/// Eased progress of a `(delay, duration)` phase at `t` seconds into the slide.
pub(super) fn phase(t: f32, (delay, duration): (f32, f32)) -> f32 {
    ease_out(progress(t, delay, duration))
}

/// `(opacity, offset_y)` of an entering slide layer `t` seconds after it was revealed.
pub(super) fn layer_enter(t: f32) -> (f32, f32) {
    let p = progress(t, 0., LAYER_ENTER);
    (ease(FADE_IN, p), LAYER_SHIFT * (1. - ease(MOVE_IN, p)))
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
    let eased = bezier(p, [0.42, 0., 0.22, 1.]);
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

/// Horizontal 3D flip projection (`abs(cos θ)`): returns `(show_back, width_scale)`.
pub(super) fn card_flip(elapsed: f32) -> (bool, f32) {
    let p = progress(elapsed, 0., FLIP);
    let angle = PI * bezier(p, [0.25, 0.8, 0.30, 1.]);
    (angle >= PI * 0.5, angle.cos().abs().max(0.03))
}

/// Full 360° mystery-card spin for the #1 top artist reveal (04:08–04:10):
/// returns `(revealed_front, width_scale, sparkle_progress)`.
pub(super) fn mystery_spin(elapsed: f32) -> (bool, f32, f32) {
    let p = progress(elapsed, 0., MYSTERY_SPIN);
    let eased = bezier(p, [0.30, 0.90, 0.40, 1.]);
    let angle = std::f32::consts::TAU * eased;
    let cos = angle.cos();
    let revealed = p >= 0.52;
    let sparkle = progress(elapsed, MYSTERY_SPIN * 0.55, MYSTERY_SPIN * 0.45);
    (revealed, cos.abs().max(0.04), ease_out(sparkle))
}

/// CoverGrid mosaic zoom (02:28, 02:35, 02:40): returns `(mosaic_opacity, focus_scale)`.
pub(super) fn cover_grid_zoom(t: f32) -> (f32, f32) {
    let zoom = ease_in_out(progress(t, 0., MOSAIC_ZOOM));
    let mosaic_fade = 1. - progress(t, MOSAIC_ZOOM * 0.65, 0.42);
    (mosaic_fade, 0.34 + 0.66 * zoom)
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
}
