//! Vivid holographic iridescent foil with saturated mint/teal/orchid/lavender streaks,
//! specular sweep, and top/bottom crimped seams matching the Wrapped '26 CardPack.

use std::{
    f32::consts::TAU,
    sync::{Arc, OnceLock},
};

use gpui_kit::RenderImage;
use image::{Frame, Rgba, RgbaImage};
use smallvec::smallvec;

use super::raster::{byte, for_row_bands, smooth, Raster, RasterSize};

/// Reflector angles normalized to ±1. Quantization avoids work for subpixel pointer drift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ui::modals::wrapped) struct Tilt {
    x: i8,
    y: i8,
}

impl Tilt {
    pub(in crate::ui::modals::wrapped) fn new(x: f32, y: f32) -> Self {
        let axis = |value: f32| (value.clamp(-1., 1.) * 64.).round() as i8;
        Self {
            x: axis(x),
            y: axis(y),
        }
    }

    pub(in crate::ui::modals::wrapped) fn axes(self) -> (f32, f32) {
        (f32::from(self.x) / 64., f32::from(self.y) / 64.)
    }
}

/// A parked reflection for the teaser and the first frame of the sealed pack.
pub(in crate::ui::modals::wrapped) fn still_foil() -> Arc<RenderImage> {
    static IMAGE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            // No window here; 2× is the scale this teaser is laid out at.
            let size = RasterSize::fit(353., 524., 2.);
            let mut raster = Raster::default();
            paint(size, Tilt::default(), 0., &mut raster);
            let pixels = RgbaImage::from_fn(size.width, size.height, |x, y| {
                Rgba(raster.bgra[(y * size.width + x) as usize])
            });
            Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]))
        })
        .clone()
}

/// Diffused light from inside the opened sleeve. Reuse the same small texture throughout the rip.
pub(in crate::ui::modals::wrapped) fn pack_light() -> Arc<RenderImage> {
    static IMAGE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            let pixels = RgbaImage::from_fn(96, 64, |x, y| {
                let x = (x as f32 + 0.5) / 48. - 1.;
                let y = (y as f32 + 0.5) / 32. - 1.;
                let alpha = smooth(1. - x * x - y * y).powi(2);
                Rgba([255, 153, 176, byte(alpha * 158.)])
            });
            Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]))
        })
        .clone()
}

/// Paints an opaque BGRA holographic foil texture suitable for `RenderImage`.
pub(super) fn paint(size: RasterSize, tilt: Tilt, seconds: f32, raster: &mut Raster) {
    raster.resize(size);
    let (tilt_x, tilt_y) = tilt.axes();
    let (shine, drift) = (seconds.rem_euclid(8.4) * (TAU / 8.4)).sin_cos();
    let dx = 1. / size.width as f32;
    let dy = 1. / size.height as f32;
    let width = size.width as usize;
    for_row_bands(&mut raster.bgra, width, |first, band| {
        for (r, strip) in band.chunks_exact_mut(width).enumerate() {
            let row = first + r;
            let y = (row as f32 + 0.5) * dy;
            let edge = y.min(1. - y);
            let seam = smooth((0.060 - edge) / 0.014);
            let seam_phase = y * 340.;
            let bend = (y * TAU + drift * 0.35).sin();
            let cross = (y * TAU * 1.45 + tilt_y * 1.5).cos();
            let fold = (0.58 - y).abs();
            let gleam_y = y - 0.48 - 0.19 * tilt_y;
            for (col, pixel) in strip.iter_mut().enumerate() {
                let x = (col as f32 + 0.5) * dx;
                let pleat = x + 0.11 * bend + 0.058 * cross + tilt_x * 0.14;

                // High-saturation holographic prism bands (mint/teal center, orchid/magenta diagonals,
                // bright lavender/cyan folds matching `bundle.css:290-293` & video 235.5 s).
                let mint = ridge(pleat - 0.48 - (y - 0.5) * 0.25, 0.24)
                    .max(ridge(pleat - 0.12 + y * 0.14, 0.16) * 0.92);
                let teal = ridge(pleat - 0.50 - (y - 0.5) * 0.25, 0.12);
                let orchid = ridge(pleat - 0.78 + (y - 0.32).abs() * 0.44, 0.28)
                    .max(ridge(pleat - 0.22 + (y - 0.68).abs() * 0.36, 0.22) * 0.78);
                let violet = ridge(pleat - 0.24 - fold * 0.26, 0.24) * (0.40 + 0.60 * y);
                let gold = ridge(pleat - 0.36 + y * 0.30 + tilt_y * 0.09, 0.18);

                let beam =
                    x - (0.48 + tilt_x * 0.31 + gleam_y * (0.46 + tilt_y * 0.27) + shine * 0.052);
                let reflection =
                    34. * ridge(beam, 0.30) * ridge(gleam_y, 0.72) + 18. * ridge(beam + 0.04, 0.085);
                let crimp = seam * (10. + 18. * (seam_phase + 0.36 * x).cos());
                let lip = 12. * ridge(edge - 0.060, 0.011);
                let rim = 22. * ridge(x.min(1. - x), 0.032);
                let sheen = reflection + crimp + lip - rim;
                let grain = ((col.wrapping_mul(37) ^ row.wrapping_mul(79)) % 7) as f32 - 3.;

                // Saturated silver-foil base with stronger chromatic separation.
                let base = 216. + sheen + grain;
                let r = base - 94. * mint - 58. * teal + 34. * orchid - 24. * violet + 24. * gold;
                let g = base + 26. * mint - 14. * teal - 82. * orchid - 42. * violet + 14. * gold;
                let b = base + 22. * mint + 24. * teal + 28. * orchid + 36. * violet - 46. * gold;
                *pixel = [byte(b), byte(g), byte(r), 255];
            }
        }
    });
}

fn ridge(distance: f32, width: f32) -> f32 {
    smooth(1. - distance.abs() / width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foil_is_opaque_saturated_and_tracks_both_tilt_axes() {
        let size = RasterSize {
            width: 72,
            height: 113,
        };
        let mut raster = Raster::default();
        paint(size, Tilt::default(), 2., &mut raster);
        let original = raster.bgra.clone();
        assert!(original.iter().all(|pixel| pixel[3] == 255));
        assert!(original
            .iter()
            .any(|pixel| pixel[1].abs_diff(pixel[2]) > 55));
        for tilt in [Tilt::new(0.7, 0.), Tilt::new(0., -0.7)] {
            paint(size, tilt, 2., &mut raster);
            assert_ne!(raster.bgra, original);
        }
        paint(size, Tilt::default(), 3., &mut raster);
        assert_ne!(raster.bgra, original);
        paint(size, Tilt::default(), 2., &mut raster);
        assert_eq!(raster.bgra, original);
        assert_eq!(Tilt::new(99., -3.).axes(), (1., -1.));
    }
}
