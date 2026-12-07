//! A stable-fluids simulation for the import card's background, run on the CPU at a low resolution.
//!
//! GPUI cannot run custom shaders, so the card shows this field as a small RGBA image that the GPU
//! scales up with smooth sampling. The look follows the "Liquid Ether" background: colored streaks
//! where the fluid moves, and transparent cells where it is still.

/// Grid width in cells. Small enough that a step costs well under a millisecond.
pub(crate) const W: usize = 64;
/// Grid height in cells, close to the card's aspect ratio.
pub(crate) const H: usize = 40;

/// Longest step in seconds. Longer steps would let the fluid skip across cells in one move.
const MAX_DT: f32 = 1.0 / 30.0;
/// Radius of the pointer's push, in cells. About an eighth of the card's height.
const CURSOR_RADIUS: f32 = 8.0;
/// Push per cell of pointer travel. Tuned so a brisk stroke leaves a visible streak.
const MOUSE_FORCE: f32 = 20.0;
/// Seconds after a pointer move during which the stroke drives the fluid instead of autoplay.
const STROKE_WINDOW: f32 = 1.0;
/// Radians of Lissajous phase per second for the autoplay path.
const AUTOPLAY_RATE: f32 = 0.8;
/// Enough Jacobi passes for the pressure to settle at this grid size.
const JACOBI_ITERATIONS: usize = 24;
/// Liquid Ether's default. Higher values keep streaks alive for longer.
const PERSISTENCE: f32 = 0.75;
/// Scales speed to a color level. Tuned so autoplay streaks reach about 0.6 to 0.9.
const INTENSITY: f32 = 0.7;
/// Above this level the color compresses toward full strength, so bright streaks do not clip.
const KNEE: f32 = 0.75;

/// The fluid's velocity field, pressure and the scratch space a step needs.
pub(crate) struct Liquid {
    /// Horizontal velocity in cells per second, indexed by `j * W + i`.
    u: Vec<f32>,
    /// Vertical velocity in cells per second, indexed the same way.
    v: Vec<f32>,
    /// Advection output, swapped with `u` and `v` so a step allocates nothing.
    next_u: Vec<f32>,
    next_v: Vec<f32>,
    /// Pressure from the last projection. Starting from it makes each solve converge faster.
    pressure: Vec<f32>,
    next_pressure: Vec<f32>,
    divergence: Vec<f32>,
    /// Phase of the autoplay path.
    pub(crate) phase: f32,
    /// Where the pointer is, in fractions of the card (0 to 1 on each axis).
    pub(crate) pointer: Option<(f32, f32)>,
    /// Where the pointer was at the last step, to measure the stroke's travel.
    pub(crate) previous: Option<(f32, f32)>,
    /// Simulation time of the last pointer move.
    pub(crate) last_pointer: Option<f32>,
    /// Simulation time in seconds.
    pub(crate) time: f32,
}

impl Default for Liquid {
    fn default() -> Self {
        let cells = W * H;
        Self {
            u: vec![0.; cells],
            v: vec![0.; cells],
            next_u: vec![0.; cells],
            next_v: vec![0.; cells],
            pressure: vec![0.; cells],
            next_pressure: vec![0.; cells],
            divergence: vec![0.; cells],
            phase: 0.,
            pointer: None,
            previous: None,
            last_pointer: None,
            time: 0.,
        }
    }
}

impl Liquid {
    /// Moves the stroke to `at`, a point in card fractions, and restarts its one-second window.
    pub(crate) fn pointer_at(&mut self, at: (f32, f32)) {
        self.pointer = Some(at);
        self.last_pointer = Some(self.time);
    }

    /// Ends the stroke, so autoplay takes over again.
    pub(crate) fn pointer_left(&mut self) {
        self.pointer = None;
        self.previous = None;
    }

    /// Advances the fluid by `dt` seconds, clamped to `MAX_DT`.
    pub(crate) fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0., MAX_DT);
        self.time += dt;
        self.apply_force(dt);
        self.advect(dt);
        self.project();
        // Motion halves in about 7 seconds with the default persistence.
        let decay = 0.5f32.powf(dt / (0.35 + PERSISTENCE.powi(2) * 12.0));
        for x in self.u.iter_mut().chain(self.v.iter_mut()) {
            *x *= decay;
        }
    }

    /// Runs `seconds` of steps, so a still frame already shows the fluid moving.
    pub(crate) fn settle(&mut self, seconds: f32) {
        for _ in 0..(seconds / MAX_DT).round() as u32 {
            self.step(MAX_DT);
        }
    }

    /// Writes the field as BGRA bytes, one 4-byte pixel per cell. Still cells have alpha 0.
    pub(crate) fn colorize(&self, out: &mut Vec<u8>) {
        out.clear();
        out.reserve(W * H * 4);
        let scale = INTENSITY * 1.25 / (0.84 * W.max(H) as f32);
        for (u, v) in self.u.iter().zip(&self.v) {
            let mut level = u.hypot(*v) * scale;
            if level > KNEE {
                level = KNEE + 0.25 * ((level - KNEE) * 4.).tanh();
            }
            let level = level.clamp(0., 1.);
            let [r, g, b] = palette(level);
            out.extend_from_slice(&[to_byte(b), to_byte(g), to_byte(r), to_byte(level)]);
        }
    }

    /// Pushes the fluid where the stroke or the autoplay path is. Its travel this step sets the push,
    /// so a faster stroke pushes harder and a change of frame rate does not change the total push.
    fn apply_force(&mut self, dt: f32) {
        let stroke = self.pointer.filter(|_| {
            self.last_pointer
                .is_some_and(|t| self.time - t <= STROKE_WINDOW)
        });
        let (center, travel, gust) = match stroke {
            Some(now) => {
                let before = self.previous.unwrap_or(now);
                self.previous = Some(now);
                (now, (now.0 - before.0, now.1 - before.1), 1.)
            }
            None => {
                // Forget the old stroke, so the next one does not jump from where it was.
                self.previous = None;
                self.phase += dt * AUTOPLAY_RATE;
                let at = |phase: f32| {
                    (
                        0.5 + 0.41 * phase.sin(),
                        0.5 + 0.41 * (phase * 1.7 + 1.3).sin(),
                    )
                };
                let now = at(self.phase);
                let before = at(self.phase - dt * AUTOPLAY_RATE);
                // Gusts swell and ease, so the autoplay path does not stir at a constant strength.
                let gust = 0.3 + 0.7 * (0.5 + 0.5 * (2.6 * self.phase).sin()).powi(2);
                (now, (now.0 - before.0, now.1 - before.1), gust)
            }
        };
        let (fx, fy) = (
            travel.0 * W as f32 * MOUSE_FORCE * gust,
            travel.1 * H as f32 * MOUSE_FORCE * gust,
        );
        let (cx, cy) = (center.0 * W as f32, center.1 * H as f32);
        for j in 0..H {
            for i in 0..W {
                let dx = (i as f32 + 0.5 - cx) / CURSOR_RADIUS;
                let dy = (j as f32 + 0.5 - cy) / CURSOR_RADIUS;
                let weight = (-6. * (dx * dx + dy * dy)).exp();
                self.u[j * W + i] += fx * weight;
                self.v[j * W + i] += fy * weight;
            }
        }
    }

    /// Moves the velocity along itself, tracing each cell back to where its motion started.
    fn advect(&mut self, dt: f32) {
        for j in 0..H {
            for i in 0..W {
                let k = j * W + i;
                let (x, y) = (i as f32 - dt * self.u[k], j as f32 - dt * self.v[k]);
                self.next_u[k] = sample(&self.u, x, y);
                self.next_v[k] = sample(&self.v, x, y);
            }
        }
        std::mem::swap(&mut self.u, &mut self.next_u);
        std::mem::swap(&mut self.v, &mut self.next_v);
        self.close_walls();
    }

    /// Removes the divergent part of the velocity, so the fluid only swirls and never piles up.
    fn project(&mut self) {
        divergence(&self.u, &self.v, &mut self.divergence);
        for _ in 0..JACOBI_ITERATIONS {
            for j in 0..H {
                for i in 0..W {
                    let k = j * W + i;
                    let [left, right, up, down] = neighbors(&self.pressure, i, j);
                    self.next_pressure[k] = 0.25 * (left + right + up + down - self.divergence[k]);
                }
            }
            std::mem::swap(&mut self.pressure, &mut self.next_pressure);
        }
        for j in 0..H {
            for i in 0..W {
                let k = j * W + i;
                let [left, right, up, down] = neighbors(&self.pressure, i, j);
                self.u[k] -= 0.5 * (right - left);
                self.v[k] -= 0.5 * (down - up);
            }
        }
        self.close_walls();
    }

    /// Keeps the velocity pointing along the card's edges, so the fluid stays inside.
    fn close_walls(&mut self) {
        for j in 0..H {
            self.u[j * W] = 0.;
            self.u[j * W + W - 1] = 0.;
        }
        for i in 0..W {
            self.v[i] = 0.;
            self.v[(H - 1) * W + i] = 0.;
        }
    }
}

/// The pressure at the four neighbors of a cell. At a wall the cell stands in for the missing
/// neighbor, which keeps the pressure's slope at the wall at zero.
fn neighbors(pressure: &[f32], i: usize, j: usize) -> [f32; 4] {
    let k = j * W + i;
    let left = if i > 0 { k - 1 } else { k };
    let right = if i + 1 < W { k + 1 } else { k };
    let up = if j > 0 { k - W } else { k };
    let down = if j + 1 < H { k + W } else { k };
    [
        pressure[left],
        pressure[right],
        pressure[up],
        pressure[down],
    ]
}

/// The divergence of the velocity at each cell. Velocity beyond the walls counts as zero.
fn divergence(u: &[f32], v: &[f32], out: &mut [f32]) {
    for j in 0..H {
        for i in 0..W {
            let k = j * W + i;
            let right = if i + 1 < W { u[k + 1] } else { 0. };
            let left = if i > 0 { u[k - 1] } else { 0. };
            let down = if j + 1 < H { v[k + W] } else { 0. };
            let up = if j > 0 { v[k - W] } else { 0. };
            out[k] = 0.5 * (right - left + down - up);
        }
    }
}

/// Reads a field at a fractional cell position with bilinear weights. Positions past the edge clamp to it.
fn sample(field: &[f32], x: f32, y: f32) -> f32 {
    let x = x.clamp(0., (W - 1) as f32);
    let y = y.clamp(0., (H - 1) as f32);
    let (i0, j0) = (x as usize, y as usize);
    let (i1, j1) = ((i0 + 1).min(W - 1), (j0 + 1).min(H - 1));
    let (tx, ty) = (x - i0 as f32, y - j0 as f32);
    let top = field[j0 * W + i0] * (1. - tx) + field[j0 * W + i1] * tx;
    let bottom = field[j1 * W + i0] * (1. - tx) + field[j1 * W + i1] * tx;
    top * (1. - ty) + bottom * ty
}

/// The color for a level: violet at 0, pink at 0.5, lavender at 1.
fn palette(level: f32) -> [f32; 3] {
    let violet = hex(0x5227FF);
    let pink = hex(0xFF9FFC);
    let lavender = hex(0xB497CF);
    if level < 0.5 {
        mix(violet, pink, smoothstep(0., 0.5, level))
    } else {
        mix(pink, lavender, smoothstep(0.5, 1., level))
    }
}

fn hex(value: u32) -> [f32; 3] {
    [
        (value >> 16 & 0xFF) as f32 / 255.,
        (value >> 8 & 0xFF) as f32 / 255.,
        (value & 0xFF) as f32 / 255.,
    ]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn to_byte(channel: f32) -> u8 {
    (channel.clamp(0., 1.) * 255. + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn max_speed(liquid: &Liquid) -> f32 {
        liquid
            .u
            .iter()
            .zip(&liquid.v)
            .map(|(u, v)| u.hypot(*v))
            .fold(0., f32::max)
    }

    #[test]
    fn settled_field_moves_and_is_nearly_divergence_free() {
        let mut liquid = Liquid::default();
        liquid.settle(2.);
        let speed = max_speed(&liquid);
        assert!(speed > 0., "the autoplay path should stir the fluid");
        let mut div = vec![0.; W * H];
        divergence(&liquid.u, &liquid.v, &mut div);
        let mean = div.iter().map(|d| d.abs()).sum::<f32>() / (W * H) as f32;
        assert!(
            mean < 0.05 * speed,
            "mean divergence {mean} should be small against speed {speed}"
        );
    }

    #[test]
    fn fresh_liquid_is_transparent() {
        let mut out = Vec::new();
        Liquid::default().colorize(&mut out);
        assert!(out.chunks_exact(4).all(|px| px[3] == 0));
    }

    #[test]
    fn colorize_writes_four_bytes_per_cell() {
        let mut liquid = Liquid::default();
        liquid.settle(1.);
        let mut out = Vec::new();
        liquid.colorize(&mut out);
        assert_eq!(out.len(), W * H * 4);
    }
}
