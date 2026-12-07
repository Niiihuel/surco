//! Time curves for Replay's camera, chapter entrances, and physical objects.

use std::f32::consts::PI;

pub(super) const PAGE: f32 = 0.380;
pub(super) const ENTER: f32 = 0.650;
pub(super) const COUNT: f32 = 1.950;
pub(super) const FLIP: f32 = 0.320;
pub(super) const PACK: f32 = 1.420;
pub(super) const SLEEVE: f32 = 0.420;
pub(super) const LENS: f32 = 1.287;
pub(super) const YEAR: f32 = 1.300;

pub(in crate::ui::modals) fn progress(elapsed: f32, start: f32, duration: f32) -> f32 {
    ((elapsed - start) / duration).clamp(0., 1.)
}

pub(super) fn enter(p: f32) -> f32 {
    bezier(p, [0.30, 0.95, 0.85, 1.])
}

pub(super) fn push(p: f32) -> f32 {
    bezier(p, [0.24, 0.55, 0.37, 1.])
}

pub(super) fn camera(p: f32) -> f32 {
    bezier(p, [0.65, 0., 0.35, 1.])
}

pub(super) fn count(p: f32) -> f32 {
    bezier(p, [0.45, 0., 0.40, 1.])
}

/// Find the parameter at the requested horizontal time before evaluating the vertical curve.
pub(in crate::ui::modals) fn bezier(x: f32, [x1, y1, x2, y2]: [f32; 4]) -> f32 {
    if !(0. < x && x < 1.) {
        return x.clamp(0., 1.);
    }
    let cubic = |t: f32, a: f32, b: f32| {
        3. * (1. - t).powi(2) * t * a + 3. * (1. - t) * t * t * b + t.powi(3)
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let t = (lo + hi) * 0.5;
        if cubic(t, x1, x2) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    cubic((lo + hi) * 0.5, y1, y2)
}

pub(super) fn card_projection(elapsed: f32) -> (bool, f32) {
    let angle = PI * bezier(progress(elapsed, 0., FLIP), [0.25, 0.8, 0.30, 1.]);
    (angle >= PI * 0.5, angle.cos().abs().max(0.025))
}

pub(super) fn mix(from: f32, to: f32, p: f32) -> f32 {
    from + (to - from) * p
}

#[cfg(test)]
mod tests {
    use super::{camera, card_projection, count, enter, push, FLIP};

    #[test]
    fn curves_are_bounded_monotone_and_reach_both_keyframes() {
        for curve in [camera, count, enter, push] {
            assert_eq!(curve(0.), 0.);
            assert_eq!(curve(1.), 1.);
            for sample in 0..100 {
                assert!(curve(sample as f32 / 100.) <= curve((sample + 1) as f32 / 100.));
            }
        }
    }

    #[test]
    fn only_the_visible_face_changes_through_the_flip() {
        assert_eq!(card_projection(0.), (false, 1.));
        assert_eq!(card_projection(FLIP), (true, 1.));
    }
}
