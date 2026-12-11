//! Rasterized typography helpers for effects GPUI's element model cannot express directly:
//! - Horizontal display stretch (125% wide `Minutes` figure) + soft bloom halo
//! - Vertical 90°-CW rotated italic lockups (solid + outlined) for `ArtistPack` & `TradingCard` spine
//! - Gradient-filled condensed artist names for `TradingCard` front

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use cosmic_text::{fontdb, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight};
use gpui_kit::{canvas, point, px, size, Bounds, Canvas, Corners, RenderImage, Rgba, Styled};
use image::{imageops, Frame, Rgba as ImgRgba, RgbaImage};
use smallvec::smallvec;

use super::raster::byte;
use crate::ui::modals::wrapped::tokens::{CONDENSED_TTF, DISPLAY_TTF};

pub(in crate::ui::modals::wrapped) struct TextSprite {
    pub image: Arc<RenderImage>,
    /// Native aspect ratio (`width / height`) of the cropped sprite.
    pub aspect: f32,
}

type SpriteCache<K> = LazyLock<Mutex<HashMap<K, Arc<TextSprite>>>>;

fn with_font_system<R>(f: impl FnOnce(&mut FontSystem, &mut SwashCache) -> R) -> R {
    static ENGINE: LazyLock<Mutex<(FontSystem, SwashCache)>> = LazyLock::new(|| {
        let mut db = fontdb::Database::new();
        db.load_font_data(DISPLAY_TTF.to_vec());
        db.load_font_data(CONDENSED_TTF.to_vec());
        let fonts = FontSystem::new_with_locale_and_db("es".into(), db);
        let cache = SwashCache::new();
        Mutex::new((fonts, cache))
    });
    let mut guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let (fonts, cache) = &mut *guard;
    f(fonts, cache)
}

fn render_alpha_mask(
    text: &str,
    family: &str,
    font_size: f32,
    italic: bool,
    bold: bool,
) -> (Vec<u8>, u32, u32) {
    with_font_system(|fonts, cache| {
        let est_w = ((text.chars().count().max(1) as f32) * font_size * 1.15 + font_size * 2.0)
            .ceil()
            .clamp(64., 2400.) as u32;
        let est_h = (font_size * 2.0).ceil().clamp(64., 600.) as u32;
        let mut alpha = vec![0u8; (est_w * est_h) as usize];
        let mut buffer = Buffer::new(fonts, Metrics::new(font_size, est_h as f32));
        buffer.set_size(Some(est_w as f32), Some(est_h as f32));
        let mut attrs = Attrs::new().family(Family::Name(family));
        if italic {
            attrs = attrs.style(Style::Italic);
        }
        if bold {
            attrs = attrs.weight(Weight::BLACK);
        }
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.draw(fonts, cache, Color::rgb(255, 255, 255), |x, y, w, h, color| {
            let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
                return;
            };
            let a = color.a();
            if a == 0 {
                return;
            }
            for row in y..(y + h).min(est_h) {
                let row_off = (row * est_w) as usize;
                for col in x..(x + w).min(est_w) {
                    let slot = &mut alpha[row_off + col as usize];
                    if a > *slot {
                        *slot = a;
                    }
                }
            }
        });
        (alpha, est_w, est_h)
    })
}

fn crop_bounds(alpha: &[u8], w: u32, h: u32) -> (u32, u32, u32, u32) {
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0u32, 0u32);
    for y in 0..h {
        let off = (y * w) as usize;
        for x in 0..w {
            if alpha[off + x as usize] > 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right <= left || bottom <= top {
        return (0, 0, 1, 1);
    }
    (left, top, right - left, bottom - top)
}

/// Converts an alpha mask to an outline-only mask with stroke thickness `stroke` pixels.
fn outline_mask(alpha: &[u8], w: u32, h: u32, stroke: i32) -> Vec<u8> {
    let mut dilated = vec![0u8; (w * h) as usize];
    let r2 = stroke * stroke;
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mut max_a = 0u8;
            for dy in -stroke..=stroke {
                let ny = y + dy;
                if ny < 0 || ny >= h as i32 {
                    continue;
                }
                let off = (ny as u32 * w) as usize;
                for dx in -stroke..=stroke {
                    if dx * dx + dy * dy > r2 {
                        continue;
                    }
                    let nx = x + dx;
                    if nx < 0 || nx >= w as i32 {
                        continue;
                    }
                    let a = alpha[off + nx as usize];
                    if a > max_a {
                        max_a = a;
                    }
                }
            }
            dilated[(y as u32 * w + x as u32) as usize] = max_a;
        }
    }
    dilated
        .iter()
        .zip(alpha.iter())
        .map(|(&d, &orig)| d.saturating_sub(orig))
        .collect()
}

/// Rotates an `RgbaImage` 90 degrees clockwise (for vertical right-edge lockups & card spines).
fn rotate_90_cw(src: &RgbaImage) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    RgbaImage::from_fn(sh, sw, |x, y| *src.get_pixel(y, sh - 1 - x))
}

/// Renders a wide `Archivo Black` number sprite (e.g. `"26.488"`) plus optional soft bloom halo.
/// Quantized to 6 bloom steps so settled hero figures never churn the GPU atlas.
pub(in crate::ui::modals::wrapped) fn wide_minutes_sprite(
    text: &str,
    ink: Rgba,
    glow_strength: f32,
) -> Arc<TextSprite> {
    static CACHE: SpriteCache<(String, u32, u8)> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let rgb_key = ((byte(ink.r * 255.) as u32) << 16)
        | ((byte(ink.g * 255.) as u32) << 8)
        | (byte(ink.b * 255.) as u32);
    let glow_bucket = (glow_strength.clamp(0., 1.) * 5.).round() as u8;
    let key = (text.to_owned(), rgb_key, glow_bucket);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }
    if cache.len() >= 32 {
        cache.clear();
    }

    let (alpha, w, h) = render_alpha_mask(text, "Archivo Black", 96., false, false);
    let (lx, ly, cw, ch) = crop_bounds(&alpha, w, h);
    let pad = 22u32;
    let out_w = cw + pad * 2;
    let out_h = ch + pad * 2;
    let [r, g, b] = [byte(ink.r * 255.), byte(ink.g * 255.), byte(ink.b * 255.)];

    // Build tight alpha field with padding for the bloom halo.
    let mut padded = vec![0f32; (out_w * out_h) as usize];
    for y in 0..ch {
        let src_off = ((ly + y) * w + lx) as usize;
        let dst_off = ((y + pad) * out_w + pad) as usize;
        for x in 0..cw as usize {
            padded[dst_off + x] = f32::from(alpha[src_off + x]) / 255.0;
        }
    }

    let glow_alpha = if glow_bucket > 0 {
        let mut blur = padded.clone();
        box_blur(&mut blur, out_w as usize, out_h as usize, 9);
        box_blur(&mut blur, out_w as usize, out_h as usize, 9);
        blur
    } else {
        vec![0.; (out_w * out_h) as usize]
    };

    let glow_gain = f32::from(glow_bucket) / 5.0 * 0.45;
    let pixels = RgbaImage::from_fn(out_w, out_h, |x, y| {
        let idx = (y * out_w + x) as usize;
        let fg = padded[idx];
        let halo = (glow_alpha[idx] * glow_gain).clamp(0., 1.);
        let a = fg.max(halo).clamp(0., 1.);
        // GPUI expects straight BGRA.
        ImgRgba([b, g, r, byte(a * 255.)])
    });

    let sprite = Arc::new(TextSprite {
        aspect: out_w as f32 / out_h.max(1) as f32,
        image: Arc::new(RenderImage::new(smallvec![Frame::new(pixels)])),
    });
    cache.insert(key, sprite.clone());
    sprite
}

struct DigitGlyph {
    width: f32,
    height: f32,
    bottom_aligned: bool,
    image: Arc<RenderImage>,
}

/// Pre-rasterized `0..9` and `.` glyphs for a tier color so counting frames do zero rasterization
/// and zero GPU atlas uploads (`1.24x` wide display stretch, identical to the settled sprite).
fn digit_atlas(rgb_hex: u32) -> Arc<[DigitGlyph; 11]> {
    static ATLASES: LazyLock<Mutex<HashMap<u32, Arc<[DigitGlyph; 11]>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut map = ATLASES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hit) = map.get(&rgb_hex) {
        return hit.clone();
    }
    const LABELS: [&str; 11] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "."];
    let [r, g, b] = [
        (rgb_hex >> 16) as u8,
        (rgb_hex >> 8) as u8,
        rgb_hex as u8,
    ];
    let glyphs: [DigitGlyph; 11] = std::array::from_fn(|i| {
        let (alpha, w, h) = render_alpha_mask(LABELS[i], "Archivo Black", 96., false, false);
        let (lx, ly, cw, ch) = crop_bounds(&alpha, w, h);
        let img = RgbaImage::from_fn(cw, ch, |x, y| {
            let a = alpha[((ly + y) * w + lx + x) as usize];
            ImgRgba([b, g, r, a])
        });
        DigitGlyph {
            width: cw as f32,
            height: ch as f32,
            bottom_aligned: i == 10,
            image: Arc::new(RenderImage::new(smallvec![Frame::new(img)])),
        }
    });
    let arc = Arc::new(glyphs);
    map.insert(rgb_hex, arc.clone());
    arc
}

/// Paints a wide (`1.24x`) counting figure with zero per-frame rasterization or atlas churn.
pub(in crate::ui::modals::wrapped) fn paint_wide_counter(
    text: &str,
    ink_hex: u32,
    cap_height: f32,
    max_width: f32,
) -> Canvas<()> {
    let atlas = digit_atlas(ink_hex);
    let indices: Vec<usize> = text
        .chars()
        .filter_map(|c| match c {
            '0'..='9' => Some((c as u8 - b'0') as usize),
            '.' => Some(10),
            _ => None,
        })
        .collect();
    let ref_h = atlas[0].height.max(1.0);
    let gap = 5.0;
    let stretch = 1.24;
    let total_units: f32 = indices
        .iter()
        .map(|&i| atlas[i].width * stretch + gap)
        .sum::<f32>()
        .max(1.0)
        - gap;
    let mut scale = cap_height / ref_h;
    if total_units * scale > max_width {
        scale = max_width / total_units;
    }
    let draw_w = total_units * scale;
    let draw_h = ref_h * scale;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let mut x = f32::from(bounds.left());
            let top = f32::from(bounds.top());
            let h = f32::from(bounds.size.height);
            for &idx in &indices {
                let g = &atlas[idx];
                let gw = g.width * stretch * scale;
                let gh = (g.height * scale).min(h);
                let gy = if g.bottom_aligned {
                    top + h - gh
                } else {
                    top + (h - gh) * 0.5
                };
                let place = Bounds::new(point(px(x), px(gy)), size(px(gw), px(gh)));
                let _ = window.paint_image(
                    place,
                    place,
                    Corners::all(px(0.)),
                    g.image.clone(),
                    0,
                    false,
                );
                x += gw + gap * scale;
            }
        },
    )
    .w(px(draw_w))
    .h(px(draw_h))
}

/// Renders a 90° CW vertical italic lockup: `solid_word` filled + `outlined_word` stroked.
/// Used on `ArtistPack` (`"WRAPPED"` + `"2026"`) and `TradingCard` spine (`"2026"` + `"WRAPPED"`).
pub(in crate::ui::modals::wrapped) fn vertical_lockup(
    solid_word: &str,
    outlined_word: &str,
    ink_hex: u32,
    stroke_px: i32,
) -> Arc<TextSprite> {
    static CACHE: SpriteCache<(String, String, u32, i32)> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let key = (
        solid_word.to_owned(),
        outlined_word.to_owned(),
        ink_hex,
        stroke_px,
    );
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }

    let font_size = 112.0;
    let (a1, w1, h1) = render_alpha_mask(solid_word, "Barlow Condensed", font_size, true, true);
    let (lx1, ly1, cw1, ch1) = crop_bounds(&a1, w1, h1);
    let (a2_raw, w2, h2) =
        render_alpha_mask(outlined_word, "Barlow Condensed", font_size, true, true);
    let a2 = outline_mask(&a2_raw, w2, h2, stroke_px.max(2));
    let (lx2, ly2, cw2, ch2) = crop_bounds(&a2, w2, h2);

    let gap = 14u32;
    let total_w = cw1 + gap + cw2 + 8;
    let total_h = ch1.max(ch2) + 8;
    let [r, g, b] = [
        (ink_hex >> 16) as u8,
        (ink_hex >> 8) as u8,
        ink_hex as u8,
    ];
    let mut horiz = RgbaImage::new(total_w, total_h);

    let y_off1 = (total_h - ch1) / 2;
    for y in 0..ch1 {
        let src = ((ly1 + y) * w1 + lx1) as usize;
        for x in 0..cw1 {
            let a = a1[src + x as usize];
            if a > 0 {
                horiz.put_pixel(4 + x, y_off1 + y, ImgRgba([b, g, r, a]));
            }
        }
    }
    let y_off2 = (total_h - ch2) / 2;
    let x_off2 = 4 + cw1 + gap;
    for y in 0..ch2 {
        let src = ((ly2 + y) * w2 + lx2) as usize;
        for x in 0..cw2 {
            let a = a2[src + x as usize];
            if a > 0 {
                horiz.put_pixel(x_off2 + x, y_off2 + y, ImgRgba([b, g, r, a]));
            }
        }
    }

    let vert = rotate_90_cw(&horiz);
    let (vw, vh) = vert.dimensions();
    let sprite = Arc::new(TextSprite {
        aspect: vw as f32 / vh.max(1) as f32,
        image: Arc::new(RenderImage::new(smallvec![Frame::new(vert)])),
    });
    cache.insert(key, sprite.clone());
    sprite
}

/// Renders a crisp 90° CW vertical uppercase label (`TOP ARTISTA`, `N.º 1`) for the TradingCard spine.
pub(in crate::ui::modals::wrapped) fn vertical_label(text: &str, ink_hex: u32) -> Arc<TextSprite> {
    static CACHE: SpriteCache<(String, u32)> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let key = (text.to_owned(), ink_hex);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }

    let (alpha, w, h) = render_alpha_mask(text, "Archivo Black", 44., false, false);
    let (lx, ly, cw, ch) = crop_bounds(&alpha, w, h);
    let [r, g, b] = [
        (ink_hex >> 16) as u8,
        (ink_hex >> 8) as u8,
        ink_hex as u8,
    ];
    let horiz = RgbaImage::from_fn(cw + 4, ch + 4, |x, y| {
        if x < 2 || y < 2 || x >= cw + 2 || y >= ch + 2 {
            return ImgRgba([0, 0, 0, 0]);
        }
        let a = alpha[((ly + y - 2) * w + lx + x - 2) as usize];
        ImgRgba([b, g, r, a])
    });
    let vert = rotate_90_cw(&horiz);
    let (vw, vh) = vert.dimensions();
    let sprite = Arc::new(TextSprite {
        aspect: vw as f32 / vh.max(1) as f32,
        image: Arc::new(RenderImage::new(smallvec![Frame::new(vert)])),
    });
    cache.insert(key, sprite.clone());
    sprite
}

/// Renders a single-line condensed artist name with a horizontal gradient (`from_hex` -> `to_hex`).
pub(in crate::ui::modals::wrapped) fn gradient_artist_name(
    text: &str,
    from_hex: u32,
    to_hex: u32,
) -> Arc<TextSprite> {
    static CACHE: SpriteCache<(String, u32, u32)> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let key = (text.to_owned(), from_hex, to_hex);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }

    let (alpha, w, h) = render_alpha_mask(text, "Barlow Condensed", 128., false, true);
    let (lx, ly, cw, ch) = crop_bounds(&alpha, w, h);
    let from = [
        f32::from((from_hex >> 16) as u8),
        f32::from((from_hex >> 8) as u8),
        f32::from(from_hex as u8),
    ];
    let to = [
        f32::from((to_hex >> 16) as u8),
        f32::from((to_hex >> 8) as u8),
        f32::from(to_hex as u8),
    ];
    let cropped = RgbaImage::from_fn(cw + 4, ch + 4, |x, y| {
        if x < 2 || y < 2 || x >= cw + 2 || y >= ch + 2 {
            return ImgRgba([0, 0, 0, 0]);
        }
        let a = alpha[((ly + y - 2) * w + lx + x - 2) as usize];
        let t = (x - 2) as f32 / cw.max(1) as f32;
        let r = byte(from[0] + (to[0] - from[0]) * t);
        let g = byte(from[1] + (to[1] - from[1]) * t);
        let b = byte(from[2] + (to[2] - from[2]) * t);
        ImgRgba([b, g, r, a])
    });
    let final_img = if cw > 900 {
        imageops::resize(&cropped, 900, (ch + 4) * 900 / (cw + 4), imageops::FilterType::Triangle)
    } else {
        cropped
    };
    let (fw, fh) = final_img.dimensions();
    let sprite = Arc::new(TextSprite {
        aspect: fw as f32 / fh.max(1) as f32,
        image: Arc::new(RenderImage::new(smallvec![Frame::new(final_img)])),
    });
    cache.insert(key, sprite.clone());
    sprite
}

/// Fast separable box blur on a scalar field for the `Minutes` halo bloom.
fn box_blur(buf: &mut [f32], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let mut tmp = vec![0f32; buf.len()];
    let inv = 1.0 / (2 * radius + 1) as f32;
    for y in 0..h {
        let row = y * w;
        let mut sum = 0f32;
        for dx in -(radius as isize)..=(radius as isize) {
            let sx = dx.clamp(0, (w - 1) as isize) as usize;
            sum += buf[row + sx];
        }
        for x in 0..w {
            tmp[row + x] = sum * inv;
            let add_x = (x + radius + 1).min(w - 1);
            let sub_x = x.saturating_sub(radius);
            sum += buf[row + add_x] - buf[row + sub_x];
        }
    }
    for x in 0..w {
        let mut sum = 0f32;
        for dy in -(radius as isize)..=(radius as isize) {
            let sy = dy.clamp(0, (h - 1) as isize) as usize;
            sum += tmp[sy * w + x];
        }
        for y in 0..h {
            buf[y * w + x] = sum * inv;
            let add_y = (y + radius + 1).min(h - 1);
            let sub_y = y.saturating_sub(radius);
            sum += tmp[add_y * w + x] - tmp[sub_y * w + x];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_lockup_rotates_to_tall_aspect() {
        let sprite = vertical_lockup("WRAPPED", "2026", 0x080808, 4);
        assert!(sprite.aspect < 0.5, "vertical lockup should be tall: {}", sprite.aspect);
    }

    #[test]
    fn gradient_name_and_minutes_sprites_have_wide_aspect() {
        let name = gradient_artist_name("Gustavo Cerati", 0xd8f8f5, 0xe8dbf7);
        assert!(name.aspect > 1.5);
        let mins = wide_minutes_sprite("26.488", Rgba { r: 0.78, g: 0.94, b: 0.42, a: 1. }, 0.8);
        assert!(mins.aspect > 2.0);
    }
}
