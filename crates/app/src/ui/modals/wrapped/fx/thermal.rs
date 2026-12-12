//! Scalar fields and eight-stop false-color ramps ported 1:1 from the Wrapped '26 design study.
//! Every field operates in the reference 402 × 874 pt coordinate frame and maps intensity 0..1
//! through the slide's theme ramp (`Lilac`, `Coral`, or `Lime`).

use std::{f32::consts::TAU, sync::OnceLock};

use super::raster::{byte, for_row_bands, smooth, Raster, RasterSize};

const REF_W: f32 = 402.0;
const REF_H: f32 = 874.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldKind {
    Blobs,
    Arcs,
    Fan,
    Rings,
    SubtleGlows,
    RadialWarp,
    /// Home card: arcs in the card's own proportions, as wrapped.dhaiwat.com's hero card.
    Card,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RampTheme {
    Lilac,
    Coral,
    Lime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ThermalSpec {
    pub field: FieldKind,
    pub theme: RampTheme,
    /// Fixed-point intensity multiplier in hundredths (e.g. `88` = 0.88).
    pub gain_pct: u8,
    /// Softly clears the area directly behind the top chrome bar so controls stay legible.
    pub clear_top_bar: bool,
}

impl ThermalSpec {
    pub(crate) const fn new(
        field: FieldKind,
        theme: RampTheme,
        gain_pct: u8,
        clear_top_bar: bool,
    ) -> Self {
        Self {
            field,
            theme,
            gain_pct,
            clear_top_bar,
        }
    }
}

/// Nine stops (ground + ramp-1..8) from `bundle.js:71`.
const RAMP_STOPS: [f32; 9] = [0.0, 0.10, 0.24, 0.38, 0.48, 0.58, 0.72, 0.88, 1.0];

const LILAC_RAMP: [u32; 9] = [
    0x1c1c1c, 0x2b234b, 0x5138c7, 0x6a82df, 0x6ba584, 0x568320, 0x6f9b41, 0xbdefe8, 0xe3c976,
];
const CORAL_RAMP: [u32; 9] = [
    0x1c1c1c, 0x4f262a, 0xa03936, 0xb76038, 0x849b3d, 0x3ad457, 0x2eaf9b, 0x4891ee, 0xa9fffa,
];
const LIME_RAMP: [u32; 9] = [
    0x1c1c1c, 0x2c4423, 0x4e792a, 0x856a3d, 0xc34d5f, 0xa85597, 0x7e69f0, 0xa1bcf8, 0xb5e4fb,
];

const COUNT: usize = 256;
type Lut = [[u8; 4]; COUNT];

fn build_lut(colors: &[u32; 9]) -> Lut {
    std::array::from_fn(|index| {
        let p = index as f32 / 255.0;
        let mut k = 0usize;
        while k < RAMP_STOPS.len() - 2 && p > RAMP_STOPS[k + 1] {
            k += 1;
        }
        let f = ((p - RAMP_STOPS[k]) / (RAMP_STOPS[k + 1] - RAMP_STOPS[k])).clamp(0., 1.);
        let a = colors[k];
        let b = colors[k + 1];
        let ch = |shift: u32| {
            let ca = f32::from((a >> shift) as u8);
            let cb = f32::from((b >> shift) as u8);
            byte(ca + (cb - ca) * f)
        };
        // Straight BGRA with smooth alpha fade-in from untouched ground (#1c1c1c).
        [
            ch(0),
            ch(8),
            ch(16),
            byte(255. * smooth(index as f32 / 36.)),
        ]
    })
}

impl RampTheme {
    fn lut(self) -> &'static Lut {
        static LUTS: OnceLock<[Lut; 3]> = OnceLock::new();
        let all = LUTS.get_or_init(|| {
            [
                build_lut(&LILAC_RAMP),
                build_lut(&CORAL_RAMP),
                build_lut(&LIME_RAMP),
            ]
        });
        &all[self as usize]
    }

    fn corner_glow_rgb(self) -> ([f32; 3], [f32; 3]) {
        let hex = |h: u32| {
            [
                f32::from((h >> 16) as u8),
                f32::from((h >> 8) as u8),
                f32::from(h as u8),
            ]
        };
        match self {
            Self::Lilac => (hex(0x2e2454), hex(0x422e8e)),
            Self::Coral => (hex(0x382124), hex(0x8f3842)),
            Self::Lime => (hex(0x303621), hex(0x526527)),
        }
    }
}

fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    smooth((v - a) / (b - a))
}

impl ThermalSpec {
    pub(super) fn paint(self, size: RasterSize, seconds: f32, raster: &mut Raster) {
        raster.resize(size);
        if self.field == FieldKind::SubtleGlows {
            paint_subtle_glows(size, self.theme, seconds, raster);
            return;
        }
        let gain = f32::from(self.gain_pct) / 100.0;
        match self.field {
            FieldKind::Blobs => blobs(size, seconds, &mut raster.field),
            FieldKind::Arcs => arcs(size, seconds, &mut raster.field),
            FieldKind::Fan => fan(size, seconds, &mut raster.field),
            FieldKind::Rings => rings(size, seconds, &mut raster.field),
            FieldKind::RadialWarp => warp(size, seconds, &mut raster.field),
            FieldKind::Card => card(size, seconds, &mut raster.field),
            FieldKind::SubtleGlows => unreachable!(),
        }

        let w = size.width as usize;
        let h = size.height as usize;
        let lut = self.theme.lut();
        let clear_top_bar = self.clear_top_bar;
        for_row_bands(&mut raster.field, w, |first, band| {
            for (r, row) in band.chunks_exact_mut(w).enumerate() {
                let yf = ((first + r) as f32 + 0.5) / h.max(1) as f32;
                // Keep the top-bar region clean behind controls when requested.
                // Fade out smoothly inside y < 12.5% (top bar sits around y = 6..12%).
                let top_atten = if clear_top_bar {
                    0.28 + 0.72 * smoothstep(0.055, 0.165, yf)
                } else {
                    1.0
                };
                for (x, cell) in row.iter_mut().enumerate() {
                    let mut v = *cell * gain;
                    if clear_top_bar && yf < 0.17 {
                        // Extra clearing around the centered now-playing pill / brand mark.
                        let xf = (x as f32 + 0.5) / w.max(1) as f32;
                        let center_clear = 1.0
                            - 0.55
                                * smoothstep(0.42, 0.12, (xf - 0.5).abs())
                                * smoothstep(0.16, 0.06, yf);
                        v *= top_atten * center_clear;
                    }
                    *cell = v.clamp(0., 1.);
                }
            }
        });
        let field = &raster.field;
        for_row_bands(&mut raster.bgra, w, |first, band| {
            for (i, pixel) in band.iter_mut().enumerate() {
                *pixel = lut[byte(field[first * w + i] * 255.) as usize];
            }
        });

        let blur_step = match self.field {
            FieldKind::RadialWarp => 1,
            FieldKind::Card => 3,
            _ => 2,
        };
        raster.soften(size, blur_step);
    }
}

fn grid_ref(size: RasterSize, values: &mut [f32], f: impl Fn(f32, f32) -> f32 + Sync) {
    let width = size.width as usize;
    let sx = REF_W / size.width.max(1) as f32;
    let sy = REF_H / size.height.max(1) as f32;
    for_row_bands(values, width, |first, band| {
        for (y, strip) in band.chunks_exact_mut(width).enumerate() {
            let ry = ((first + y) as f32 + 0.5) * sy;
            for (x, cell) in strip.iter_mut().enumerate() {
                *cell = f((x as f32 + 0.5) * sx, ry).clamp(0., 1.);
            }
        }
    });
}

/// Ported 1:1 from `FIELDS.blobs` (`bundle.js:137-155`).
fn blobs(size: RasterSize, t: f32, values: &mut [f32]) {
    struct BlobPre {
        sx: f32,
        sy: f32,
        rx: f32,
        ry: f32,
        amp: f32,
        c: f32,
        n: f32,
        ph: f32,
    }
    const SHAPES: [(f32, f32, f32, f32, f32, f32); 7] = [
        (20., 160., 280., 120., -0.44, 1.02),
        (205., 55., 280., 105., -0.38, 0.88),
        (385., -20., 250., 100., -0.30, 0.78),
        (10., 685., 290., 115., 0.42, 0.85),
        (185., 790., 330., 130., 0.46, 1.08),
        (360., 872., 290., 125., 0.30, 1.00),
        (-10., 895., 210., 150., 0.0, 0.40),
    ];
    let w = TAU * t / 9.2;
    let pre: [BlobPre; 7] = std::array::from_fn(|i| {
        let (sx, sy, rx, ry, rot, amp) = SHAPES[i];
        let (n, c) = rot.sin_cos();
        BlobPre {
            sx,
            sy,
            rx,
            ry,
            amp,
            c,
            n,
            ph: i as f32 * 1.9,
        }
    });
    grid_ref(size, values, |mut x, mut y| {
        x += 20. * (y / 64. + w * 0.5).sin();
        y += 16. * (x / 52. - w * 0.4).sin();
        let mut v = 0.0f32;
        for b in &pre {
            let ox = 7. * (w + b.ph).sin();
            let oy = 5. * (w * 0.8 + b.ph).cos();
            let dx = x - b.sx - ox * b.c + oy * b.n;
            let dy = y - b.sy - ox * b.n - oy * b.c;
            let u = (dx * b.c + dy * b.n) / b.rx;
            let q = (-dx * b.n + dy * b.c) / b.ry;
            let e = u * u + q * q;
            if e < 1.0 {
                let a = b.amp * (1.0 - e.sqrt());
                v += a * a * a;
            }
        }
        let v = v.cbrt().min(1.0);
        // Keep central reading band clean (y 280..600).
        let center_mask = 1.0 - smoothstep(240., 310., y) * (1.0 - smoothstep(575., 645., y));
        v * v * (3. - 2. * v) * center_mask
    });
}

/// Ported 1:1 from `FIELDS.arcs` (`bundle.js:94-111`).
fn arcs(size: RasterSize, t: f32, values: &mut [f32]) {
    let period = 0.078;
    let curve = 0.67;
    let cycle = 5.4;
    let birth = 0.20;
    let hot = 0.32;
    grid_ref(size, values, |x_pt, y_pt| {
        let x = x_pt / REF_W - 0.5;
        let y = y_pt / REF_H - 0.5;
        let d = y.abs();
        let v = d + curve * x * x;
        if v < birth {
            return 0.;
        }
        let half = 1.2 * v - 0.13;
        let lobe = 1.0 - smoothstep(half * 0.55, half * 1.1, x.abs());
        let heat = smoothstep(birth, birth + hot, v);
        let wave = 0.5 + 0.5 * (TAU * (v / period - t / cycle)).cos();
        let haze = smoothstep(0.43, 0.52, d) * 0.26;
        (lobe * heat * (0.1 + 0.9 * wave * (0.3 + 0.62 * heat)))
            .max(haze * (0.6 + 0.4 * wave))
            .clamp(0., 1.)
    });
}

/// Arcs born at the top and bottom edges, laid out in the card's own pixels so they never
/// stretch with its aspect: the dip is a share of the height, the pitch is in height units.
fn card(size: RasterSize, t: f32, values: &mut [f32]) {
    let (w, h) = (size.width as f32, size.height as f32);
    let width = size.width as usize;
    let period = 0.12;
    let cycle = 5.4;
    let birth = 0.22;
    for_row_bands(values, width, |first, band| {
        for (r, row) in band.chunks_exact_mut(width).enumerate() {
            let d = (((first + r) as f32 + 0.5) / h - 0.5).abs();
            for (x, cell) in row.iter_mut().enumerate() {
                let x = (x as f32 + 0.5) / w - 0.5;
                let v = d + 0.6 * x * x;
                if v < birth {
                    *cell = 0.;
                    continue;
                }
                let heat = smoothstep(birth, birth + 0.30, v);
                let sides = 1.0 - smoothstep(0.28, 0.5, x.abs()) * 0.6;
                let wave = 0.5 + 0.5 * (TAU * (v / period - t / cycle)).cos();
                *cell = (heat * sides * (0.12 + 0.88 * wave * (0.35 + 0.65 * heat))).clamp(0., 1.);
            }
        }
    });
}

/// Ported 1:1 from `FIELDS.fan` (`bundle.js:169-177`) — bottom-only leaning petals for `AgeTease`.
fn fan(size: RasterSize, t: f32, values: &mut [f32]) {
    let pitch = 112.0;
    let lean = 0.50;
    let cycle = 5.4;
    let top = 690.0;
    let depth = 175.0;
    grid_ref(size, values, |x, y| {
        // Subtle dark violet corner haze at upper-left like 100.5 s in the video.
        let top_haze = (1.0 - smoothstep(0., 210., (x - 40.).hypot(y - 35.))) * 0.24;
        let h = (y - (top - 0.17 * x)) / depth;
        if h <= 0.0 {
            return top_haze;
        }
        let h = h.min(1.0);
        let u = x + lean * (REF_H - y);
        let stripe = 0.5 + 0.5 * (TAU * (u / pitch - t / cycle)).cos();
        let v = h.powf(0.8) * (0.16 + 0.84 * stripe) - (1.0 - stripe) * 0.25 * (1.0 - h);
        v.clamp(0., 1.).max(top_haze)
    });
}

/// Ported 1:1 from `FIELDS.rings` (`bundle.js:115-134`).
fn rings(size: RasterSize, t: f32, values: &mut [f32]) {
    struct Shape {
        x: f32,
        y: f32,
        r: f32,
        w: f32,
        fill: bool,
        ripple: f32,
        amp: f32,
    }
    const SHAPES: [Shape; 4] = [
        Shape {
            x: 40.,
            y: -650.,
            r: 850.,
            w: 105.,
            fill: false,
            ripple: 0.10,
            amp: 1.0,
        },
        Shape {
            x: 480.,
            y: 990.,
            r: 400.,
            w: 70.,
            fill: true,
            ripple: 0.16,
            amp: 1.0,
        },
        Shape {
            x: -40.,
            y: 900.,
            r: 120.,
            w: 90.,
            fill: true,
            ripple: 0.0,
            amp: 0.2,
        },
        Shape {
            x: 200.,
            y: -120.,
            r: 110.,
            w: 90.,
            fill: true,
            ripple: 0.0,
            amp: 0.2,
        },
    ];
    let pitch = 72.0;
    let speed = 24.0;
    grid_ref(size, values, |x, y| {
        let mut v = 0.0f32;
        for s in &SHAPES {
            let d = (x - s.x).hypot(y - s.y);
            let u = (d - s.r) / s.w;
            let mut a = if s.fill {
                0.86 * (1.0 - smoothstep(-1.0, 0.0, u)) + 0.14 * (1.0 - smoothstep(-2.2, -1.0, u))
            } else {
                let au = u.abs();
                if au > 1.0 {
                    continue;
                }
                0.86 * (1.0 - smoothstep(0.5, 1.0, au)) + 0.14 * (-u * u * 14.0).exp()
            };
            if s.ripple > 0.0 {
                a *= 1.0 - s.ripple
                    + s.ripple * (0.5 + 0.5 * (TAU * ((d - speed * t) / pitch)).cos());
            }
            a *= s.amp;
            if a > v {
                v = a;
            }
        }
        v
    });
}

/// Soft corner radial glows (`.w26-glows`, `bundle.css:42-45`) for atmospheric dark slides.
fn paint_subtle_glows(size: RasterSize, theme: RampTheme, t: f32, raster: &mut Raster) {
    let (rest, peak) = theme.corner_glow_rgb();
    let breathe = 0.72 + 0.28 * (TAU * t / 3.8).sin();
    let sx = REF_W / size.width.max(1) as f32;
    let sy = REF_H / size.height.max(1) as f32;
    let w = size.width as usize;
    for y in 0..size.height as usize {
        let ry = (y as f32 + 0.5) * sy;
        let row = y * w;
        for x in 0..w {
            let rx = (x as f32 + 0.5) * sx;
            let g1 = (1.0 - (rx / 180.).hypot(ry / 180.)).clamp(0., 1.).powi(2) * 0.55;
            let g2 = (1.0 - ((rx - REF_W) / 210.).hypot((ry - REF_H) / 210.))
                .clamp(0., 1.)
                .powi(2)
                * 0.75
                * breathe;
            let g3 = (1.0 - (rx / 170.).hypot((ry - REF_H) / 170.))
                .clamp(0., 1.)
                .powi(2)
                * 0.50;
            let a = (g1 + g2 + g3).clamp(0., 1.);
            raster.field[row + x] = a;
            let mix_peak = if a > 0.001 {
                (g2 / a).clamp(0., 1.)
            } else {
                0.
            };
            let r = rest[0] + (peak[0] - rest[0]) * mix_peak;
            let g = rest[1] + (peak[1] - rest[1]) * mix_peak;
            let b = rest[2] + (peak[2] - rest[2]) * mix_peak;
            raster.bgra[row + x] = [byte(b), byte(g), byte(r), byte(a * 255.)];
        }
    }
}

/// Comet streaks radiating from vanishing point `(201, 446)` for `Bonus`.
fn warp(size: RasterSize, seconds: f32, values: &mut [f32]) {
    let dx = 1. / size.width.max(1) as f32;
    let dy = 1. / size.height.max(1) as f32;
    for (y, strip) in values.chunks_exact_mut(size.width as usize).enumerate() {
        let yf = (y as f32 + 0.5) * dy;
        let edge_y = 2. * yf - 1.;
        for (x, heat) in strip.iter_mut().enumerate() {
            let xf = (x as f32 + 0.5) * dx;
            let edge_x = 2. * xf - 1.;
            *heat = 0.36 * smooth((0.84 * edge_x * edge_x + 0.80 * edge_y * edge_y - 0.31) / 1.10);
        }
    }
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
    let cx = w * (201. / REF_W);
    let cy = h * (446. / REF_H);
    for (index, (aim_x, aim_y, gain)) in lanes.into_iter().enumerate() {
        let axis_x = aim_x * w - cx;
        let axis_y = aim_y * h - cy;
        let reach = axis_x.hypot(axis_y);
        let vx = axis_x / reach;
        let vy = axis_y / reach;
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
        let (left, right) = bounds(cx, vx, w);
        let (top, bottom) = bounds(cy, vy, h);
        let intensity = gain * smooth(progress * 6.) * smooth((1. - progress) * 12.);
        for y in top..bottom {
            for x in left..right {
                let ox = x as f32 - cx;
                let oy = y as f32 - cy;
                let along = (ox * vx + oy * vy - tail) / length;
                let cross = (oy * vx - ox * vy).abs();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `SURCO_CARD_DUMP=<dir> cargo test -p surco card_dump` writes frames to look at.
    #[test]
    fn card_dump() {
        let Ok(dir) = std::env::var("SURCO_CARD_DUMP") else {
            return;
        };
        for (w, h) in [(360., 196.), (660., 220.)] {
            for t in [0., 1.8] {
                let size = RasterSize::fit(w, h, 1.);
                let mut raster = Raster::default();
                ThermalSpec::new(FieldKind::Card, RampTheme::Lilac, 100, false).paint(
                    size,
                    t,
                    &mut raster,
                );
                let img = image::RgbaImage::from_fn(size.width, size.height, |x, y| {
                    let [b, g, r, a] = raster.bgra[(y * size.width + x) as usize];
                    let k = |c: u8| {
                        ((u16::from(c) * u16::from(a) + 0x12 * u16::from(255 - a)) / 255) as u8
                    };
                    image::Rgba([k(r), k(g), k(b), 255])
                });
                let img = image::imageops::resize(
                    &img,
                    w as u32,
                    h as u32,
                    image::imageops::FilterType::Triangle,
                );
                img.save(format!("{dir}/card-{w}-{t}.png")).unwrap();
            }
        }
    }

    #[test]
    fn ramps_start_at_ground_and_preserve_theme_identity() {
        let lime = RampTheme::Lime.lut();
        let coral = RampTheme::Coral.lut();
        let lilac = RampTheme::Lilac.lut();
        assert_eq!(lime[0], [28, 28, 28, 0]);
        // Lime mid-ramp hits red (#c34d5f -> high R channel at index [2]).
        assert!(
            lime[122][2] > lime[122][1],
            "lime ramp mid-stop should be warm red"
        );
        assert_ne!(lime[140], coral[140]);
        assert_ne!(coral[140], lilac[140]);
    }

    /// `cargo test -p surco --lib --release -- --ignored --nocapture blobs_hd_timing`
    #[test]
    #[ignore]
    fn blobs_hd_timing() {
        let size = RasterSize {
            width: 540,
            height: 1170,
        };
        let spec = ThermalSpec::new(FieldKind::Blobs, RampTheme::Lilac, 90, true);
        let mut raster = Raster::default();
        spec.paint(size, 0.5, &mut raster);
        let started = std::time::Instant::now();
        spec.paint(size, 0.7, &mut raster);
        println!(
            "blobs {}x{}: {:.2} ms",
            size.width,
            size.height,
            started.elapsed().as_secs_f64() * 1e3
        );
    }

    #[test]
    fn fan_stays_in_lower_band() {
        let size = RasterSize {
            width: 80,
            height: 176,
        };
        let mut raster = Raster::default();
        ThermalSpec::new(FieldKind::Fan, RampTheme::Lilac, 90, true).paint(size, 0.5, &mut raster);
        let mid =
            (size.height as usize * 35 / 100) * size.width as usize + (size.width as usize / 2);
        assert!(
            raster.field[mid] < 0.05,
            "fan should stay out of upper/mid area"
        );
    }

    #[test]
    fn all_fields_are_bounded_repeatable_and_reuse_workspace() {
        let size = RasterSize {
            width: 80,
            height: 176,
        };
        for field in [
            FieldKind::Blobs,
            FieldKind::Arcs,
            FieldKind::Fan,
            FieldKind::Rings,
            FieldKind::SubtleGlows,
            FieldKind::RadialWarp,
            FieldKind::Card,
        ] {
            let spec = ThermalSpec::new(field, RampTheme::Lilac, 90, true);
            let mut raster = Raster::default();
            spec.paint(size, 0.71, &mut raster);
            let prev = raster.bgra.clone();
            let field_ptr = raster.field.as_ptr();
            let px_ptr = raster.bgra.as_ptr();
            assert!(raster.field.iter().all(|v| (0. ..=1.).contains(v)));
            spec.paint(size, 1.53, &mut raster);
            assert_ne!(raster.bgra, prev);
            spec.paint(size, 0.71, &mut raster);
            assert_eq!(raster.bgra, prev);
            assert_eq!(raster.field.as_ptr(), field_ptr);
            assert_eq!(raster.bgra.as_ptr(), px_ptr);
        }
    }
}
