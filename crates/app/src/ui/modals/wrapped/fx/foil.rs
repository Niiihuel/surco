//! Iridescent foil with shallow folds, moving reflection bands and sealed edges.

use std::f32::consts::TAU;

use super::raster::{byte, smooth, Raster, RasterSize};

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

/// Paints an opaque BGRA texture suitable for `RenderImage`.
pub(super) fn paint(size: RasterSize, tilt: Tilt, seconds: f32, raster: &mut Raster) {
    raster.resize(size);
    let (tilt_x, tilt_y) = tilt.axes();
    let (shine, drift) = (seconds.rem_euclid(8.4) * (TAU / 8.4)).sin_cos();
    let dx = 1. / size.width as f32;
    let dy = 1. / size.height as f32;
    for (row, strip) in raster
        .bgra
        .chunks_exact_mut(size.width as usize)
        .enumerate()
    {
        let y = (row as f32 + 0.5) * dy;
        let edge = y.min(1. - y);
        let seam = smooth((0.066 - edge) / 0.016);
        let seam_phase = y * 318.;
        let bend = (y * TAU + drift * 0.31).sin();
        let cross = (y * TAU * 1.35 + tilt_y * 1.4).cos();
        let fold = (0.61 - y).abs();
        let gleam_y = y - 0.48 - 0.19 * tilt_y;
        for (col, pixel) in strip.iter_mut().enumerate() {
            let x = (col as f32 + 0.5) * dx;
            let pleat = x + 0.12 * bend + 0.064 * cross + tilt_x * 0.12;
            let cyan = ridge(pleat - 0.48 - y * 0.16, 0.30)
                .max(ridge(pleat - 0.07 + y * 0.08, 0.17) * 0.90);
            let pink = ridge(pleat - 0.79 + (y - 0.31).abs() * 0.48, 0.31);
            let violet = ridge(pleat - 0.21 - fold * 0.27, 0.23) * (0.35 + 0.65 * y);
            let gold = ridge(pleat - 0.37 + y * 0.31 + tilt_y * 0.09, 0.22);

            let beam =
                x - (0.47 + tilt_x * 0.31 + gleam_y * (0.48 + tilt_y * 0.27) + shine * 0.047);
            let reflection =
                22. * ridge(beam, 0.36) * ridge(gleam_y, 0.69) + 9. * ridge(beam + 0.05, 0.095);
            let crimp = seam * (8. + 13. * (seam_phase + 0.36 * x).cos());
            let lip = 9. * ridge(edge - 0.066, 0.013);
            let rim = 15. * ridge(x.min(1. - x), 0.038);
            let sheen = reflection + crimp + lip - rim;
            let grain = ((col.wrapping_mul(37) ^ row.wrapping_mul(79)) % 7) as f32 - 3.;
            // Mid-body silver and crimp highlights sampled from the unprinted regions at
            // 235.5 s. The reflective blue/cyan bands cool the base without dropping alpha.
            let silver = 218. + sheen + grain;
            *pixel = [
                byte(silver + 9. + 15. * violet - 26. * gold),
                byte(silver + 5. - 53. * pink - 28. * violet + 6. * cyan),
                byte(silver - 61. * cyan + 6. * pink - 21. * violet + 7. * gold),
                255,
            ];
        }
    }
}

fn ridge(distance: f32, width: f32) -> f32 {
    smooth(1. - distance.abs() / width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foil_is_opaque_repeatable_and_its_reflection_tracks_both_tilt_axes() {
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
            .any(|pixel| pixel[1].abs_diff(pixel[2]) > 25));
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
