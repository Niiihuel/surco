//! Bounded CPU workspace shared by the thermal and foil generators.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RasterSize {
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Below this many texels the thread handoff costs more than the work.
const PARALLEL_MIN_LEN: usize = 20_000;

impl RasterSize {
    /// Targets 0.75 of the physical pixels, so the upscale stays soft, capped at 540 × 1170 texels.
    /// Quantizing to multiples of four avoids resizing the buffers while a window is dragged by a
    /// few logical pixels at a time.
    pub(super) fn fit(width: f32, height: f32, scale: f32) -> Self {
        let width = width.max(1.);
        let height = height.max(1.);
        let cap = (540. / width.min(height)).min(1170. / width.max(height));
        let factor = (0.75 * scale).min(cap);
        // Truncating keeps the long side within its cap (1170 is not a multiple of four).
        let quantize = |dimension: f32| (((dimension * factor / 4.) as u32) * 4).max(4);
        Self {
            width: quantize(width),
            height: quantize(height),
        }
    }

    pub(super) fn len(self) -> usize {
        self.width as usize * self.height as usize
    }
}

/// Splits `data` into contiguous bands of whole rows and runs `f(first_row, band)` on each band
/// in its own scoped thread. Small rasters run inline on the calling thread.
pub(super) fn for_row_bands<T: Send>(
    data: &mut [T],
    width: usize,
    f: impl Fn(usize, &mut [T]) + Sync,
) {
    let width = width.max(1);
    let rows = data.len() / width;
    let workers = workers(data.len()).min(rows);
    if workers <= 1 {
        f(0, data);
    } else {
        let rows_per_band = rows.div_ceil(workers);
        std::thread::scope(|scope| {
            for (index, band) in data.chunks_mut(rows_per_band * width).enumerate() {
                let f = &f;
                scope.spawn(move || f(index * rows_per_band, band));
            }
        });
    }
}

fn workers(len: usize) -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    if len < PARALLEL_MIN_LEN {
        return 1;
    }
    *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(8)))
}

#[derive(Default)]
pub(super) struct Raster {
    pub(super) field: Vec<f32>,
    pub(super) bgra: Vec<[u8; 4]>,
    diffusion: Vec<[u8; 4]>,
}

impl Raster {
    pub(super) fn resize(&mut self, size: RasterSize) {
        self.field.resize(size.len(), 0.);
        self.bgra.resize(size.len(), [0; 4]);
    }

    /// Blurs to a standard deviation of `base_step` reference pixels (160 px short side), scaled
    /// to this raster. Cascades doubling dilations because each pass adds `step²` of variance;
    /// one huge dilation would ghost.
    pub(super) fn soften(&mut self, size: RasterSize, base_step: usize) {
        let k = (size.width.min(size.height) as f32 / 160.).max(1.);
        let target = (base_step as f32 * k).powi(2);
        let mut variance = 0.;
        let mut step = 1;
        while variance < target {
            self.diffuse(size, step);
            variance += (step * step) as f32;
            step *= 2;
        }
    }

    /// Separable five-tap binomial blur. Dilation widens the color transitions in the softer
    /// fields, while the one-texel kernel preserves the thin edges of the fast streaks.
    fn diffuse(&mut self, size: RasterSize, step: usize) {
        self.diffusion.resize(size.len(), [0; 4]);
        let width = size.width as usize;
        let height = size.height as usize;
        let src = &self.bgra;
        for_row_bands(&mut self.diffusion, width, |first, band| {
            for (r, dst) in band.chunks_exact_mut(width).enumerate() {
                let row = &src[(first + r) * width..][..width];
                for (x, pixel) in dst.iter_mut().enumerate() {
                    *pixel = kernel(
                        row[x.saturating_sub(2 * step)],
                        row[x.saturating_sub(step)],
                        row[x],
                        row[(x + step).min(width - 1)],
                        row[(x + 2 * step).min(width - 1)],
                    );
                }
            }
        });
        let diffusion = &self.diffusion;
        for_row_bands(&mut self.bgra, width, |first, band| {
            for (r, row) in band.chunks_exact_mut(width).enumerate() {
                let y = first + r;
                let a = y.saturating_sub(2 * step) * width;
                let b = y.saturating_sub(step) * width;
                let c = y * width;
                let d = (y + step).min(height - 1) * width;
                let e = (y + 2 * step).min(height - 1) * width;
                for (x, pixel) in row.iter_mut().enumerate() {
                    *pixel = kernel(
                        diffusion[a + x],
                        diffusion[b + x],
                        diffusion[c + x],
                        diffusion[d + x],
                        diffusion[e + x],
                    );
                }
            }
        });
    }
}

fn kernel(a: [u8; 4], b: [u8; 4], c: [u8; 4], d: [u8; 4], e: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|i| {
        let sum = u16::from(a[i])
            + 4 * u16::from(b[i])
            + 6 * u16::from(c[i])
            + 4 * u16::from(d[i])
            + u16::from(e[i]);
        ((sum + 8) >> 4) as u8
    })
}

pub(super) fn smooth(value: f32) -> f32 {
    let value = value.clamp(0., 1.);
    value * value * (3. - 2. * value)
}

pub(super) fn byte(value: f32) -> u8 {
    value.round().clamp(0., 255.) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_bounds_are_preserved_in_both_orientations() {
        let size = |width, height| RasterSize { width, height };
        assert_eq!(RasterSize::fit(384., 848., 1.), size(288, 636));
        assert_eq!(RasterSize::fit(848., 384., 1.), size(636, 288));
        // Retina: 0.75 × 2 would be 1.5×, so the long side hits the 1170 cap first.
        assert_eq!(RasterSize::fit(384., 848., 2.), size(528, 1168));
        assert_eq!(RasterSize::fit(848., 384., 2.), size(1168, 528));
        // Square at 2×: the short side hits the 540 cap.
        assert_eq!(RasterSize::fit(1_000., 1_000., 2.), size(540, 540));
        assert_eq!(RasterSize::fit(1., 8_000., 1.), size(4, 1168));
    }

    #[test]
    fn parallel_bands_cover_every_row_once() {
        let width = 150;
        let mut data = vec![0usize; width * 200];
        for_row_bands(&mut data, width, |first, band| {
            for (r, row) in band.chunks_exact_mut(width).enumerate() {
                row.fill(first + r + 1);
            }
        });
        for (index, cell) in data.iter().enumerate() {
            assert_eq!(*cell, index / width + 1);
        }
    }
}
