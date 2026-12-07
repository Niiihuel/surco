//! Scalar fields and color transfer functions for Wrapped's thermal auras.

use std::{f32::consts::TAU, sync::OnceLock};

use super::raster::{byte, smooth, Raster, RasterSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui::modals::wrapped) enum ThermalPreset {
    EdgeBlobs,
    ConcentricRipples,
    CornerArcs,
    RadialWarp,
    Portal,
}

// Display-referred samples of the BT.709 capture: 90.0/92.7 (coral, violet, cyan),
// 103.2 (indigo, green, pale cyan), 114.0 (blue, ice, warm fringe), 285.0 (warp halo).
// Buffer order at the GPUI boundary is BGRA. The weakest samples fade into #1c1c1c.
const STOPS: [(u8, u32); 14] = [
    (0, 0x1c1c1c),
    (25, 0x282246),
    (53, 0x4435a0),
    (70, 0x666ce0),
    (88, 0x3d8af1),
    (111, 0x30bcc8),
    (130, 0xa5f8fd),
    (145, 0x537f36),
    (169, 0xc5f06d),
    (191, 0xe7d65f),
    (212, 0xd98342),
    (229, 0xd7605d),
    (247, 0xa75d91),
    (255, 0xcd61b3),
];

const COUNT: usize = 256;
type Lut = [[u8; 4]; COUNT];

fn palette() -> Lut {
    std::array::from_fn(|index| {
        let right = STOPS
            .partition_point(|&(stop, _)| usize::from(stop) < index)
            .max(1);
        let (lo, a) = STOPS[right - 1];
        let (hi, b) = STOPS[right];
        let t = (index as f32 - f32::from(lo)) / f32::from(hi - lo);
        let rgb = |color: u32, channel| f32::from((color >> channel) as u8);
        let channel = |shift| byte(rgb(a, shift) + t * (rgb(b, shift) - rgb(a, shift)));
        [
            channel(0),
            channel(8),
            channel(16),
            byte(255. * smooth(index as f32 / 48.)),
        ]
    })
}

// A contour can double back through the spectrum. Interpolate the measured bands in color
// space so the transitions don't sweep through unrelated hues on their way back to cyan.
fn transfer(ramp: &Lut, stops: &[(u8, u8)]) -> Lut {
    std::array::from_fn(|index| {
        let right = stops
            .partition_point(|&(stop, _)| usize::from(stop) < index)
            .max(1);
        let (lo, a) = stops[right - 1];
        let (hi, b) = stops[right];
        let t = (index as f32 - f32::from(lo)) / f32::from(hi - lo);
        let from = ramp[usize::from(a)];
        let to = ramp[usize::from(b)];
        std::array::from_fn(|channel| {
            byte(f32::from(from[channel]) + t * (f32::from(to[channel]) - f32::from(from[channel])))
        })
    })
}

impl ThermalPreset {
    fn lut(self) -> &'static Lut {
        static LUTS: OnceLock<[Lut; 5]> = OnceLock::new();
        let luts = LUTS.get_or_init(|| {
            let ramp = palette();
            [
                transfer(
                    &ramp,
                    &[
                        (0, 0),
                        (23, 11),
                        (48, 145),
                        (86, 229),
                        (111, 247),
                        (139, 70),
                        (174, 130),
                        (220, 111),
                        (255, 113),
                    ],
                ),
                transfer(
                    &ramp,
                    &[
                        (0, 0),
                        (40, 25),
                        (94, 53),
                        (153, 70),
                        (197, 124),
                        (221, 145),
                        (255, 145),
                    ],
                ),
                transfer(
                    &ramp,
                    &[
                        (0, 0),
                        (30, 17),
                        (66, 229),
                        (101, 145),
                        (134, 88),
                        (181, 88),
                        (255, 130),
                    ],
                ),
                transfer(
                    &ramp,
                    &[
                        (0, 0),
                        (42, 25),
                        (92, 53),
                        (161, 88),
                        (213, 130),
                        (255, 160),
                    ],
                ),
                // Portal ring (03:28): warm red-orange rim fading through lime green to blue-violet core.
                transfer(
                    &ramp,
                    &[
                        (0, 0),
                        (28, 229),
                        (72, 145),
                        (126, 169),
                        (176, 88),
                        (218, 229),
                        (255, 191),
                    ],
                ),
            ]
        });
        &luts[self as usize]
    }

    pub(super) fn paint(self, size: RasterSize, seconds: f32, raster: &mut Raster) {
        raster.resize(size);
        let phase = seconds.rem_euclid(6.4) * (TAU / 6.4);
        let pulse = phase.sin();
        let drift = phase.cos();
        match self {
            Self::EdgeBlobs => blobs(size, pulse, drift, &mut raster.field),
            Self::ConcentricRipples => ripples(size, pulse, drift, &mut raster.field),
            Self::CornerArcs => arcs(size, pulse, drift, &mut raster.field),
            Self::RadialWarp => warp(size, seconds, &mut raster.field),
            Self::Portal => portal(size, pulse, drift, &mut raster.field),
        }
        let lut = self.lut();
        for (pixel, &heat) in raster.bgra.iter_mut().zip(&raster.field) {
            *pixel = lut[byte(heat * 255.) as usize];
        }
        raster.diffuse(
            size,
            if matches!(
                self,
                Self::EdgeBlobs | Self::ConcentricRipples | Self::Portal
            ) {
                2
            } else {
                1
            },
        );
    }
}

fn grid(size: RasterSize, values: &mut [f32], mut row: impl FnMut(f32, f32) -> f32) {
    let dx = 1. / size.width as f32;
    let dy = 1. / size.height as f32;
    for (y, strip) in values.chunks_exact_mut(size.width as usize).enumerate() {
        let y = (y as f32 + 0.5) * dy;
        for (x, heat) in strip.iter_mut().enumerate() {
            *heat = row((x as f32 + 0.5) * dx, y).clamp(0., 1.);
        }
    }
}

/// Squared-distance ellipses avoid square roots and let opposing lobes overlap smoothly.
struct Blob {
    center: (f32, f32),
    matrix: [f32; 3],
    heat: f32,
}

impl Blob {
    fn new(center: (f32, f32), radii: (f32, f32), tilt: f32, heat: f32) -> Self {
        let (s, c) = tilt.sin_cos();
        let rx = 1. / radii.0.powi(2);
        let ry = 1. / radii.1.powi(2);
        Self {
            center,
            matrix: [
                c * c * rx + s * s * ry,
                2. * s * c * (rx - ry),
                s * s * rx + c * c * ry,
            ],
            heat,
        }
    }

    fn sample(&self, x: f32, y: f32) -> f32 {
        // Work in units of frame height so rotation preserves the lobe's physical thickness.
        let x = (x - self.center.0) * (384. / 848.);
        let y = y - self.center.1;
        let [xx, xy, yy] = self.matrix;
        self.heat * smooth(1. - (xx * x * x + xy * x * y + yy * y * y))
    }
}

fn blobs(size: RasterSize, pulse: f32, drift: f32, values: &mut [f32]) {
    // At 90 s the upper-left core is around (0.13, 0.09), and the lower halo first
    // reaches the right edge at y≈0.75. Its second lobe is mostly below the frame.
    let lobes = [
        Blob::new(
            (0.13 + 0.046 * pulse, 0.074 + 0.009 * drift),
            (0.245, 0.103),
            -0.31 + 0.04 * pulse,
            1.,
        ),
        Blob::new((0.42, 0.029 + 0.013 * pulse), (0.18, 0.084), -0.58, 0.68),
        Blob::new(
            (0.90 + 0.055 * drift, 0.944 - 0.020 * pulse),
            (0.37, 0.105),
            -0.51 + 0.045 * drift,
            1.,
        ),
        Blob::new(
            (0.75 + 0.043 * pulse, 0.820 + 0.011 * drift),
            (0.19, 0.043),
            -0.34,
            0.53,
        ),
        Blob::new((0.41, 1.032), (0.24, 0.074), -0.49, 0.90),
    ];
    grid(size, values, |x, y| {
        let top = y < 0.5;
        let group = if top { &lobes[..2] } else { &lobes[2..] };
        group
            .iter()
            .map(|lobe| lobe.sample(x, y))
            .fold(0., f32::max)
    });
}

fn band(distance: f32, width: f32) -> f32 {
    smooth(1. - distance.abs() / width)
}

fn ripples(size: RasterSize, pulse: f32, drift: f32, values: &mut [f32]) {
    // Central crossings at 103.2 s are near 0.08, 0.19, 0.29 and 0.76, 0.87, 0.95.
    grid(size, values, |x, y| {
        let offset = x - 0.5 - drift * 0.016;
        let bend = offset * offset;
        let rim = 1. - 0.32 * smooth((offset.abs() - 0.26) / 0.24);
        if y < 0.5 {
            let outer = band(y - (0.083 + 0.34 * bend + 0.011 * pulse), 0.12) * rim;
            let middle = band(y - (0.199 + 0.47 * bend + 0.011 * pulse), 0.061)
                * smooth(1.17 - offset.abs() * 2.55);
            let inner =
                band(y - (0.286 + 0.37 * bend), 0.044) * smooth(0.92 - offset.abs() * 3.0) * 0.4;
            let fringe = band(y - (-0.023 + 0.20 * bend), 0.078) * 0.81;
            outer.max(middle * 0.94).max(inner).max(fringe)
        } else {
            let inner = band(y - (0.763 - 0.44 * bend + 0.008 * drift), 0.064)
                * smooth(1.2 - offset.abs() * 2.32);
            let middle = band(y - (0.874 - 0.40 * bend + 0.01 * pulse), 0.075) * rim;
            let outer = band(y - (0.952 - 0.31 * bend), 0.080) * rim;
            (inner * 0.97).max(middle).max(outer * 0.88)
        }
    });
}

fn arcs(size: RasterSize, pulse: f32, drift: f32, values: &mut [f32]) {
    // Two separate ribbons, with a wide blue core followed by a narrower ice-cyan edge.
    grid(size, values, |x, y| {
        let x2 = x * x;
        let slope = 0.014 * pulse + x * 0.016 * drift;
        let (inner, outer) = if y < 0.5 {
            (
                band(y - (0.145 - 0.155 * x2 + slope), 0.123),
                band(y - (0.287 - 0.163 * x2 + slope), 0.068),
            )
        } else {
            (
                band(y - (1.085 - 0.163 * x2 - slope), 0.096),
                band(y - (1.041 - 0.287 * x2 - slope), 0.062),
            )
        };
        (inner * 0.70).max(outer)
    });
}

fn warp(size: RasterSize, seconds: f32, values: &mut [f32]) {
    grid(size, values, |x, y| {
        let edge_x = 2. * x - 1.;
        let edge_y = 2. * y - 1.;
        0.39 * smooth((0.84 * edge_x * edge_x + 0.80 * edge_y * edge_y - 0.31) / 1.10)
    });
    // Vanishing point and strongly lit lanes sampled from the 285 s frame. Offscreen
    // endpoints keep the outer ends full bleed as each comet accelerates away.
    let lanes = [
        (0.02, 0.125, 0.74),
        (0.34, -0.05, 0.57),
        (0.72, 0.063, 1.12),
        (0.96, -0.034, 1.18),
        (0.95, 0.187, 0.83),
        (0.99, 0.37, 0.50),
        (1.05, 0.485, 0.52),
        (1.08, 0.71, 0.62),
        (0.87, 0.69, 0.83),
        (0.70, 0.97, 1.22),
        (0.47, 1.08, 0.55),
        (-0.07, 0.94, 0.96),
        (-0.04, 0.79, 0.98),
        (-0.04, 0.356, 0.57),
        (0.08, 0.28, 0.47),
    ];
    let w = size.width as f32;
    let h = size.height as f32;
    let cx = w * 0.51;
    let cy = h * 0.51;
    for (index, (aim_x, aim_y, gain)) in lanes.into_iter().enumerate() {
        let axis_x = aim_x * w - cx;
        let axis_y = aim_y * h - cy;
        let reach = axis_x.hypot(axis_y);
        let dx = axis_x / reach;
        let dy = axis_y / reach;
        let offset = 0.67 + (index * 7 % 11) as f32 * 0.013;
        let progress = (seconds * (0.12 + (index % 5) as f32 * 0.014) + offset).rem_euclid(1.);
        let distance = reach * (0.16 + 1.19 * progress * progress.sqrt());
        let length = reach * (0.16 + 0.55 * progress);
        let tail = distance - length;
        let spread = 1.35 + 0.035 * distance;
        let bounds = |center: f32, direction: f32, limit: f32| {
            let a = center + direction * tail;
            let b = center + direction * distance;
            (
                (a.min(b) - spread).floor().clamp(0., limit) as usize,
                (a.max(b) + spread + 1.).ceil().clamp(0., limit) as usize,
            )
        };
        let (left, right) = bounds(cx, dx, w);
        let (top, bottom) = bounds(cy, dy, h);
        let intensity = gain * smooth(progress * 6.) * smooth((1. - progress) * 12.);
        for y in top..bottom {
            for x in left..right {
                let ox = x as f32 - cx;
                let oy = y as f32 - cy;
                let along = (ox * dx + oy * dy - tail) / length;
                let cross = (oy * dx - ox * dy).abs();
                let taper = (0.2 + 0.8 * along.clamp(0., 1.)) * spread;
                let heat = intensity
                    * smooth(along)
                    * smooth((1. - along) * 11.)
                    * smooth(1. - cross / taper);
                let cell = &mut values[y * size.width as usize + x];
                *cell = cell.max(heat.min(1.));
            }
        }
    }
}

/// Vertical stadium/capsule glowing ring (03:28 "Tu lugar musical").
fn portal(size: RasterSize, pulse: f32, drift: f32, values: &mut [f32]) {
    let aspect = size.width as f32 / size.height.max(1) as f32;
    grid(size, values, |x, y| {
        let px = (x - 0.5) * aspect;
        let py = y - 0.5;
        // Capsule spine runs vertically around center; signed distance gives the stadium contour.
        let spine = 0.21 + 0.012 * pulse;
        let clamped_y = py.clamp(-spine, spine);
        let dist = px.hypot(py - clamped_y);
        let radius = 0.165 + 0.014 * drift;
        let inner_ring = band(dist - radius, 0.088);
        let outer_ring = band(dist - (radius + 0.085), 0.115) * 0.78;
        inner_ring.max(outer_ring)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut_preserves_reference_anchors_and_fades_in_cold_values() {
        let ramp = palette();
        assert_eq!(ramp[0], [28, 28, 28, 0]);
        assert_eq!(ramp[130], [253, 248, 165, 255]);
        assert_eq!(ramp[255], [179, 97, 205, 255]);
        assert!(ramp[..49].windows(2).all(|pair| pair[0][3] <= pair[1][3]));
        assert!(ramp[24][3] > 0 && ramp[24][3] < 255);
    }

    #[test]
    fn fields_are_bounded_repeatable_and_animate_without_reallocating_workspace() {
        let size = RasterSize {
            width: 81,
            height: 183,
        };
        for preset in [
            ThermalPreset::EdgeBlobs,
            ThermalPreset::ConcentricRipples,
            ThermalPreset::CornerArcs,
            ThermalPreset::RadialWarp,
            ThermalPreset::Portal,
        ] {
            let mut raster = Raster::default();
            preset.paint(size, 0.71, &mut raster);
            let previous = raster.bgra.clone();
            let field = raster.field.as_ptr();
            let pixels = raster.bgra.as_ptr();
            assert!(raster.field.iter().all(|value| (0. ..=1.).contains(value)));
            assert!(raster.field.iter().any(|&value| value > 0.4));
            preset.paint(size, 1.53, &mut raster);
            assert_ne!(raster.bgra, previous);
            preset.paint(size, 0.71, &mut raster);
            assert_eq!(raster.bgra, previous);
            assert_eq!(raster.field.as_ptr(), field);
            assert_eq!(raster.bgra.as_ptr(), pixels);
        }
    }
}
