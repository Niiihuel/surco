//! The soft box behind a text block: a rounded rectangle with a feathered edge, rasterized once
//! per size and drawn under the text.

use std::sync::Arc;

use gpui_kit::{
    div, img, px, Div, IntoElement, ObjectFit, ParentElement, Pixels, RenderImage, Size, Styled,
    StyledImage, Window,
};
use image::{Frame, RgbaImage};
use smallvec::smallvec;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui::modals::wrapped) struct GlowStyle {
    pub fill: u32,       // 0xRRGGBB
    pub alpha: f32,      // peak opacity 0..1
    pub radius: f32,     // corner radius, logical px
    pub inner_fade: f32, // soft band inside the edge, logical px
    pub outer_fade: f32, // soft band outside the edge, logical px
}

/// Device-space box size, device scale, then the style's fields as bit patterns.
type Key = (u32, u32, u32, u32, u32, u32, u32, u32);

/// Keeps exactly one rasterized image alive; a new size or style frees the old image.
#[derive(Default)]
pub(in crate::ui::modals::wrapped) struct GlowBox {
    cached: Option<(Key, Arc<RenderImage>)>,
}

impl GlowBox {
    /// `size` is the box in logical px, without the outer fade.
    pub(in crate::ui::modals::wrapped) fn image(
        &mut self,
        size: Size<Pixels>,
        style: GlowStyle,
        window: &mut Window,
    ) -> Arc<RenderImage> {
        let scale = window.scale_factor();
        let width = (f32::from(size.width) * scale).round() as u32;
        let height = (f32::from(size.height) * scale).round() as u32;
        let key = (
            width,
            height,
            scale.to_bits(),
            style.fill,
            style.alpha.to_bits(),
            style.radius.to_bits(),
            style.inner_fade.to_bits(),
            style.outer_fade.to_bits(),
        );
        if let Some((cached, image)) = &self.cached {
            if *cached == key {
                return image.clone();
            }
        }
        let pixels = rasterize(width, height, scale, style);
        let image = Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]));
        if let Some((_, old)) = self.cached.replace((key, image.clone())) {
            let _ = window.drop_image(old);
        }
        image
    }

    /// Hands the current image to the caller (the leaving page) without freeing it.
    pub(in crate::ui::modals::wrapped) fn take(&mut self) -> Option<Arc<RenderImage>> {
        self.cached.take().map(|(_, image)| image)
    }

    pub(in crate::ui::modals::wrapped) fn clear(&mut self, window: &mut Window) {
        if let Some((_, image)) = self.cached.take() {
            let _ = window.drop_image(image);
        }
    }
}

/// Covers the box plus the outer fade on every side, so the box lines up with the parent.
fn rasterize(width: u32, height: u32, scale: f32, style: GlowStyle) -> RgbaImage {
    let pad = (style.outer_fade * scale).ceil() as u32;
    let (inner, mut outer) = (
        (style.inner_fade * scale).max(0.),
        (style.outer_fade * scale).max(0.),
    );
    if inner == 0. && outer == 0. {
        // shortcut: zero fades get a 1 device px antialias band, upgrade if hairline edges look jagged.
        outer = 1.;
    }
    let (half_w, half_h) = (width as f32 / 2., height as f32 / 2.);
    let radius = (style.radius * scale).clamp(0., half_w.min(half_h));
    let center = (pad as f32 + half_w, pad as f32 + half_h);
    let alpha = style.alpha.clamp(0., 1.);
    let [r, g, b] = [
        (style.fill >> 16) as u8,
        (style.fill >> 8) as u8,
        style.fill as u8,
    ];

    RgbaImage::from_fn(width + 2 * pad, height + 2 * pad, |x, y| {
        let p = (x as f32 + 0.5 - center.0, y as f32 + 0.5 - center.1);
        let q = (p.0.abs() - (half_w - radius), p.1.abs() - (half_h - radius));
        let distance = q.0.max(0.).hypot(q.1.max(0.)) + q.0.max(q.1).min(0.) - radius;
        let coverage = profile(distance, inner, outer);
        let a = (alpha * coverage * 255.).round() as u8;
        // Straight alpha in BGRA, the byte order GPUI's atlas expects.
        image::Rgba([b, g, r, a])
    })
}

/// 1 inside the edge, 0 past the outer fade, smoothstep across the feathered band.
fn profile(distance: f32, inner: f32, outer: f32) -> f32 {
    if distance <= -inner {
        return 1.;
    }
    if distance >= outer {
        return 0.;
    }
    let t = (distance + inner) / (inner + outer);
    1. - t * t * (3. - 2. * t)
}

/// The glow image stretched over the box and its fade margins, positioned over the parent.
pub fn backdrop(image: Arc<RenderImage>, style: GlowStyle) -> impl IntoElement {
    let fade = px(style.outer_fade);
    img(image)
        .absolute()
        .top(-fade)
        .left(-fade)
        .right(-fade)
        .bottom(-fade)
        .object_fit(ObjectFit::Fill)
}

/// Grain clipped to a rounded box, so the texture stays inside the glow.
pub fn grain_clip(texture: Arc<RenderImage>, radius: f32) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .child(super::grain::overlay(texture))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: GlowStyle = GlowStyle {
        fill: 0x102030,
        alpha: 0.6,
        radius: 16.,
        inner_fade: 8.,
        outer_fade: 12.,
    };

    #[test]
    fn margin_is_the_outer_fade_on_every_side() {
        let image = rasterize(200, 100, 2., STYLE);
        assert_eq!(image.dimensions(), (200 + 2 * 24, 100 + 2 * 24));
    }

    #[test]
    fn box_centre_has_the_peak_alpha_and_the_corner_is_clear() {
        let image = rasterize(200, 100, 2., STYLE);
        let centre = image.get_pixel(124, 74);
        assert_eq!(centre[3], (0.6f32 * 255.).round() as u8);
        assert_eq!(image.get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn alpha_rises_toward_the_centre_along_the_middle_row() {
        let image = rasterize(200, 100, 2., STYLE);
        let row: Vec<u8> = (0..124).map(|x| image.get_pixel(x, 74)[3]).collect();
        assert!(row.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn pixels_are_bgra_with_straight_alpha() {
        let image = rasterize(200, 100, 2., STYLE);
        assert_eq!(image.get_pixel(124, 74).0[..3], [0x30, 0x20, 0x10]);
    }
}
