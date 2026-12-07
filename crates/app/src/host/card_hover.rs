use std::time::{Duration, Instant};

use crate::theme::encore::MOTION_PRODUCTIVE;

/// Hover motion for GPUI cards only; engine slides and washes keep their own easing.
pub(super) struct CardHoverTransition {
    from: f32,
    to: f32,
    started: Instant,
    duration: Duration,
}

impl CardHoverTransition {
    pub(super) fn new(initial: f32, now: Instant) -> Self {
        Self {
            from: initial,
            to: initial,
            started: now,
            duration: Duration::ZERO,
        }
    }

    pub(super) fn target(&self) -> f32 {
        self.to
    }

    pub(super) fn value(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed >= self.duration {
            return self.to;
        }
        if elapsed.is_zero() {
            return self.from;
        }
        let time = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        self.from + (self.to - self.from) * productive_easing(time)
    }

    pub(super) fn is_active(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < self.duration
    }

    pub(super) fn retarget_with_motion(
        &mut self,
        to: f32,
        now: Instant,
        duration: Duration,
        instant: bool,
    ) {
        self.from = self.value(now);
        self.to = to;
        self.started = now;
        self.duration = if instant || (self.from - to).abs() < 1e-5 {
            Duration::ZERO
        } else {
            duration
        };
    }
}

fn productive_easing(time: f32) -> f32 {
    fn cubic(t: f32, p1: f32, p2: f32) -> f32 {
        let rest = 1.0 - t;
        3.0 * rest * rest * t * p1 + 3.0 * rest * t * t * p2 + t * t * t
    }

    let [x1, y1, x2, y2] = MOTION_PRODUCTIVE;
    // CSS time is the curve's x coordinate, not its parameter. Invert x before sampling y.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let t = (low + high) * 0.5;
        if cubic(t, x1, x2) < time {
            low = t;
        } else {
            high = t;
        }
    }
    cubic((low + high) * 0.5, y1, y2)
}
