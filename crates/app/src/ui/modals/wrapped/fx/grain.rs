use std::sync::{Arc, OnceLock};

use gpui_kit::{canvas, point, px, size, Bounds, Canvas, Corners, Pixels, RenderImage, Styled};
use image::{Frame, Rgba, RgbaImage};
use smallvec::smallvec;

const TILE: u32 = 128;
const OPACITY: u8 = 13; // 5.1% alpha in the atlas texture.

/// This is first called on the background executor. Each story reuses the same immutable tile.
pub(in crate::ui::modals::wrapped) fn texture() -> Arc<RenderImage> {
    static TEXTURE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    TEXTURE
        .get_or_init(|| {
            let pixels = RgbaImage::from_fn(TILE, TILE, |x, y| {
                let luma = sample(x, y);
                // Gray has the same bytes in RGBA and GPUI's BGRA atlas.
                Rgba([luma, luma, luma, OPACITY])
            });
            Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]))
        })
        .clone()
}

fn sample(x: u32, y: u32) -> u8 {
    let mut hash = (x % TILE + TILE * (y % TILE)) ^ 0xbd83_3a5d;
    hash = (hash ^ (hash >> 16)).wrapping_mul(0x7feb_352d);
    hash = (hash ^ (hash >> 15)).wrapping_mul(0x846c_a68b);
    ((hash ^ (hash >> 16)) >> 25) as u8
}

/// Repeats one atlas sprite in device pixels so the print stays fine on every display.
pub(in crate::ui::modals::wrapped) fn overlay(image: Arc<RenderImage>) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let tile = px(TILE as f32 / window.scale_factor().max(1.));
            let mut y = bounds.top();
            while y < bounds.bottom() {
                let mut x = bounds.left();
                while x < bounds.right() {
                    let tile_bounds = Bounds::new(point(x, y), size(tile, tile));
                    let visible = bounds.intersect(&tile_bounds);
                    let _ = window.paint_image(
                        visible,
                        tile_bounds,
                        Corners::all(Pixels::ZERO),
                        image.clone(),
                        0,
                        false,
                    );
                    x += tile;
                }
                y += tile;
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grain_repeats_without_changing_its_samples() {
        let samples = (0..TILE).map(|y| sample(0, y)).collect::<Vec<_>>();
        assert_eq!(
            samples,
            (0..TILE)
                .map(|y| sample(TILE, y + TILE))
                .collect::<Vec<_>>()
        );
        assert!(samples.windows(2).any(|pair| pair[0] != pair[1]));
    }
}
