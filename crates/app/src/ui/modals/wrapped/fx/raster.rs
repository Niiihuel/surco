//! Bounded CPU workspace shared by the thermal and foil generators.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RasterSize {
    pub(super) width: u32,
    pub(super) height: u32,
}

impl RasterSize {
    /// Keeps the viewport's aspect ratio and quantizes it to avoid resizing the buffers while
    /// a window is being dragged by a few logical pixels at a time.
    pub(super) fn fit(width: f32, height: f32) -> Self {
        let width = width.max(1.);
        let height = height.max(1.);
        let scale = (160. / width.min(height)).min(352. / width.max(height));
        let quantize = |dimension: f32| (((dimension * scale / 4.).round() as u32) * 4).max(4);
        Self {
            width: quantize(width),
            height: quantize(height),
        }
    }

    pub(super) fn len(self) -> usize {
        self.width as usize * self.height as usize
    }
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

    /// Separable five-tap binomial blur. Dilation widens the color transitions in the softer
    /// fields, while the one-texel kernel preserves the thin edges of the fast streaks.
    pub(super) fn diffuse(&mut self, size: RasterSize, step: usize) {
        self.diffusion.resize(size.len(), [0; 4]);
        let width = size.width as usize;
        let height = size.height as usize;
        for (src, dst) in self
            .bgra
            .chunks_exact(width)
            .zip(self.diffusion.chunks_exact_mut(width))
        {
            for (x, pixel) in dst.iter_mut().enumerate() {
                *pixel = kernel(
                    src[x.saturating_sub(2 * step)],
                    src[x.saturating_sub(step)],
                    src[x],
                    src[(x + step).min(width - 1)],
                    src[(x + 2 * step).min(width - 1)],
                );
            }
        }
        for (y, row) in self.bgra.chunks_exact_mut(width).enumerate() {
            let a = y.saturating_sub(2 * step) * width;
            let b = y.saturating_sub(step) * width;
            let c = y * width;
            let d = (y + step).min(height - 1) * width;
            let e = (y + 2 * step).min(height - 1) * width;
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = kernel(
                    self.diffusion[a + x],
                    self.diffusion[b + x],
                    self.diffusion[c + x],
                    self.diffusion[d + x],
                    self.diffusion[e + x],
                );
            }
        }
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
        assert_eq!(
            RasterSize::fit(384., 848.),
            RasterSize {
                width: 160,
                height: 352
            }
        );
        assert_eq!(
            RasterSize::fit(848., 384.),
            RasterSize {
                width: 352,
                height: 160
            }
        );
        assert_eq!(
            RasterSize::fit(1., 8_000.),
            RasterSize {
                width: 4,
                height: 352
            }
        );
    }
}
