//! Pure-Rust scalar transitions and damped springs for panel slides, ambient tint washes,
//! and lyric glide animations — zero UI toolkit dependencies.

use std::time::{Duration, Instant};

/// Cubic ease-out scalar transition.
#[derive(Clone, Debug)]
pub struct ScalarTransition {
    from: f32,
    to: f32,
    started: Instant,
    duration: Duration,
}

impl ScalarTransition {
    pub fn new(initial: f32, now: Instant) -> Self {
        Self {
            from: initial,
            to: initial,
            started: now,
            duration: Duration::ZERO,
        }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn value(&self, now: Instant) -> f32 {
        if self.duration.is_zero() || now <= self.started {
            return if self.duration.is_zero() {
                self.to
            } else {
                self.from
            };
        }
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed >= self.duration {
            return self.to;
        }
        let t = (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0);
        // Smooth cubic ease-out: 1 - (1 - t)^3
        let eased = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * eased
    }

    pub fn is_active(&self, now: Instant) -> bool {
        !self.duration.is_zero() && now.saturating_duration_since(self.started) < self.duration
    }

    pub fn retarget_with_motion(
        &mut self,
        to: f32,
        now: Instant,
        duration: Duration,
        instant: bool,
    ) {
        let current = self.value(now);
        if instant || duration.is_zero() || (to - current).abs() < 1e-5 {
            self.from = to;
            self.to = to;
            self.started = now;
            self.duration = Duration::ZERO;
        } else {
            self.from = current;
            self.to = to;
            self.started = now;
            self.duration = duration;
        }
    }
}

/// Critically damped spring parameters derived from a settling duration.
#[derive(Clone, Copy, Debug)]
pub struct SpringMotion {
    omega: f32,
}

impl SpringMotion {
    /// Critically damped spring that settles within ~99% of its target in `duration`.
    pub fn settling_in(duration: Duration) -> Self {
        let secs = duration.as_secs_f32().max(0.01);
        // For critically damped spring, e^(-w*t)*(1 + w*t) < 0.005 around w*t ~= 7.4
        Self { omega: 7.4 / secs }
    }
}

/// Critically damped 1D spring.
#[derive(Clone, Debug)]
pub struct ScalarSpring {
    origin: f32,
    velocity: f32,
    target: f32,
    started: Instant,
    motion: SpringMotion,
}

impl ScalarSpring {
    pub fn new(initial: f32, now: Instant) -> Self {
        Self {
            origin: initial,
            velocity: 0.0,
            target: initial,
            started: now,
            motion: SpringMotion::settling_in(Duration::from_millis(300)),
        }
    }

    pub fn motion(mut self, motion: SpringMotion) -> Self {
        self.motion = motion;
        self
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn snap_to(&mut self, value: f32, now: Instant) {
        self.origin = value;
        self.velocity = 0.0;
        self.target = value;
        self.started = now;
    }

    pub fn release(&mut self, from: f32, velocity: f32, to: f32, now: Instant) {
        self.origin = from;
        self.velocity = velocity;
        self.target = to;
        self.started = now;
    }

    fn eval(&self, now: Instant) -> (f32, f32) {
        let dt = now.saturating_duration_since(self.started).as_secs_f32();
        let x0 = self.origin - self.target;
        if x0.abs() < 1e-4 && self.velocity.abs() < 1e-4 {
            return (self.target, 0.0);
        }
        let w = self.motion.omega;
        let decay = (-w * dt).exp();
        let c1 = x0;
        let c2 = self.velocity + w * x0;
        let displacement = (c1 + c2 * dt) * decay;
        let vel = (c2 - w * (c1 + c2 * dt)) * decay;
        if displacement.abs() < 0.005 && vel.abs() < 0.05 {
            (self.target, 0.0)
        } else {
            (self.target + displacement, vel)
        }
    }

    pub fn value(&self, now: Instant) -> f32 {
        self.eval(now).0
    }

    pub fn velocity(&self, now: Instant) -> f32 {
        self.eval(now).1
    }

    pub fn is_active(&self, now: Instant) -> bool {
        let (pos, vel) = self.eval(now);
        (pos - self.target).abs() >= 0.005 || vel.abs() >= 0.05
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_eases_and_settles() {
        let t0 = Instant::now();
        let mut tr = ScalarTransition::new(0.0, t0);
        tr.retarget_with_motion(1.0, t0, Duration::from_millis(200), false);
        assert!(tr.is_active(t0 + Duration::from_millis(50)));
        let mid = tr.value(t0 + Duration::from_millis(100));
        assert!(mid > 0.5 && mid < 1.0);
        assert_eq!(tr.value(t0 + Duration::from_millis(250)), 1.0);
        assert!(!tr.is_active(t0 + Duration::from_millis(250)));
    }

    #[test]
    fn spring_releases_and_settles() {
        let t0 = Instant::now();
        let mut spring = ScalarSpring::new(0.0, t0)
            .motion(SpringMotion::settling_in(Duration::from_millis(300)));
        spring.release(48.0, 0.0, 96.0, t0);
        assert_eq!(spring.value(t0), 48.0);
        assert!(spring.is_active(t0 + Duration::from_millis(50)));
        let settled = t0 + Duration::from_secs(2);
        assert!((spring.value(settled) - 96.0).abs() < 0.01);
        assert!(!spring.is_active(settled));
    }
}
