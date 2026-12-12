//! The story as a 1080×1920 share card: the slide's field, grain, and its title, number and detail.

use std::{
    io::Cursor,
    sync::{LazyLock, Mutex, PoisonError},
};

use cosmic_text::{
    fontdb, Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
};
use image::{ImageFormat, RgbaImage};

use super::{
    fx::{still::field_rgba, Effect},
    slides::{Slide, SlideCopy},
    tokens::DISPLAY_TTF,
    FieldKind, RampTheme, ThermalSpec,
};

const WIDTH: u32 = 1080;
const HEIGHT: u32 = 1920;
const MARGIN: i32 = 96;
const FOOTER_BOTTOM: i32 = 120;
const GROUND: u8 = 0x12;
/// A frozen field time, so the same story always shares the same card.
const FIELD_SECONDS: f32 = 8.;
const FIGTREE_REGULAR: &[u8] = include_bytes!("../../../../assets/fonts/Figtree-Regular.ttf");
const FIGTREE_BOLD: &[u8] = include_bytes!("../../../../assets/fonts/Figtree-Bold.ttf");
/// Space between the title, the number and the detail.
const GAPS: [i32; 2] = [48, 36];

type Engine = (FontSystem, SwashCache);

/// Own font system: fx keeps a private one, and the card needs the same faces.
static ENGINE: LazyLock<Mutex<Engine>> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    for font in [DISPLAY_TTF, FIGTREE_REGULAR, FIGTREE_BOLD] {
        db.load_font_data(font.to_vec());
    }
    let fonts = FontSystem::new_with_locale_and_db("es".into(), db);
    Mutex::new((fonts, SwashCache::new()))
});

#[derive(Clone, Copy)]
struct Style {
    family: &'static str,
    size: f32,
    leading: f32,
    weight: Weight,
    /// Straight RGB plus alpha.
    rgba: [u8; 4],
}

/// A text block laid out at the card width, centered, with its height in pixels.
struct Block {
    buffer: Buffer,
    height: i32,
    rgba: [u8; 4],
}

/// Renders the card as PNG bytes; `accent` is the slide's title color, `0xRRGGBB`.
pub(super) fn render(slide: Slide, copy: &SlideCopy, year: u16, accent: u32) -> Option<Vec<u8>> {
    let spec = match slide.effect() {
        Some(Effect::Thermal(spec)) => spec,
        _ => ThermalSpec::new(FieldKind::Arcs, RampTheme::Lilac, 90, false),
    };
    let mut canvas: Vec<u8> = [GROUND, GROUND, GROUND, 255].repeat((WIDTH * HEIGHT) as usize);
    compose_over(&mut canvas, &field_rgba(spec, WIDTH, HEIGHT, FIELD_SECONDS));
    grain(&mut canvas);

    let accent = [(accent >> 16) as u8, (accent >> 8) as u8, accent as u8, 255];
    let white = [0xfa, 0xf9, 0xf6, 255];
    let title = Style { family: "Archivo Black", size: 84., leading: 1.05, weight: Weight::NORMAL, rgba: accent };
    let number = Style { family: "Archivo Black", size: 220., leading: 1.0, weight: Weight::NORMAL, rgba: white };
    let detail = Style { family: "Figtree", size: 44., leading: 1.25, weight: Weight::NORMAL, rgba: [0xfa, 0xf9, 0xf6, 217] };
    let footer = Style { family: "Figtree", size: 40., leading: 1.2, weight: Weight::BOLD, rgba: white };

    let mut guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let (fonts, cache) = &mut *guard;
    let mut texts = vec![(copy.title.as_str(), title)];
    texts.extend(copy.number.as_deref().map(|text| (text, number)));
    texts.extend(copy.detail.as_deref().map(|text| (text, detail)));
    let blocks: Vec<Block> = texts
        .into_iter()
        .map(|(text, style)| layout(fonts, text, style))
        .collect();

    // The group is centered on 40% of the height.
    let total: i32 = blocks.iter().map(|block| block.height).sum::<i32>()
        + GAPS.iter().take(blocks.len().saturating_sub(1)).sum::<i32>();
    let mut top = (HEIGHT as f32 * 0.4) as i32 - total / 2;
    for (index, mut block) in blocks.into_iter().enumerate() {
        paint(&mut canvas, fonts, cache, &mut block, top);
        top += block.height + GAPS.get(index).copied().unwrap_or(0);
    }

    let mut footer_block = layout(fonts, &format!("Surco Wrapped {year}"), footer);
    let footer_top = HEIGHT as i32 - FOOTER_BOTTOM - footer_block.height;
    paint(&mut canvas, fonts, cache, &mut footer_block, footer_top);
    drop(guard);

    let image = RgbaImage::from_raw(WIDTH, HEIGHT, canvas)?;
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// Source-over of straight RGBA `field` onto `canvas`, whose pixels are opaque.
fn compose_over(canvas: &mut [u8], field: &[u8]) {
    for (dst, src) in canvas.chunks_exact_mut(4).zip(field.chunks_exact(4)) {
        let a = u32::from(src[3]);
        for channel in 0..3 {
            let mixed = u32::from(src[channel]) * a + u32::from(dst[channel]) * (255 - a);
            dst[channel] = ((mixed + 127) / 255) as u8;
        }
    }
}

/// Monochrome film grain of about ±6/255, hashed from the pixel position so renders repeat.
fn grain(canvas: &mut [u8]) {
    for (index, pixel) in canvas.chunks_exact_mut(4).enumerate() {
        let (x, y) = (index as u32 % WIDTH, index as u32 / WIDTH);
        let mut hash = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
        hash ^= hash >> 15;
        hash = hash.wrapping_mul(0x2C1B_3C6D);
        hash ^= hash >> 12;
        let noise = (hash % 13) as i32 - 6;
        for channel in &mut pixel[..3] {
            *channel = (i32::from(*channel) + noise).clamp(0, 255) as u8;
        }
    }
}

fn layout(fonts: &mut FontSystem, text: &str, style: Style) -> Block {
    let mut buffer = Buffer::new(fonts, Metrics::new(style.size, style.size * style.leading));
    buffer.set_size(Some((WIDTH as i32 - 2 * MARGIN) as f32), None);
    let attrs = Attrs::new()
        .family(Family::Name(style.family))
        .weight(style.weight);
    buffer.set_text(text, &attrs, Shaping::Advanced, Some(Align::Center));
    buffer.shape_until_scroll(fonts, false);
    let height = buffer
        .layout_runs()
        .map(|run| run.line_top + run.line_height)
        .fold(0., f32::max)
        .ceil() as i32;
    Block {
        buffer,
        height,
        rgba: style.rgba,
    }
}

/// Alpha-blends a laid-out block into the canvas, its top edge at `top`.
fn paint(canvas: &mut [u8], fonts: &mut FontSystem, cache: &mut SwashCache, block: &mut Block, top: i32) {
    let [r, g, b, a] = block.rgba;
    let base = Color::rgba(r, g, b, a);
    block.buffer.draw(fonts, cache, base, |x, y, w, h, color| {
        let alpha = u32::from(color.a());
        if alpha == 0 {
            return;
        }
        for row in y..y + h as i32 {
            let py = top + row;
            if !(0..HEIGHT as i32).contains(&py) {
                continue;
            }
            for col in x..x + w as i32 {
                let px = MARGIN + col;
                if !(0..WIDTH as i32).contains(&px) {
                    continue;
                }
                let at = (py as usize * WIDTH as usize + px as usize) * 4;
                for (channel, ink) in [color.r(), color.g(), color.b()].into_iter().enumerate() {
                    let dst = u32::from(canvas[at + channel]);
                    canvas[at + channel] =
                        ((u32::from(ink) * alpha + dst * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Slide, SlideCopy) {
        (
            Slide::Minutes,
            SlideCopy {
                title: "Escuchaste 48.213 minutos este año".into(),
                number: Some("48.213".into()),
                detail: Some("minutos de música".into()),
            },
        )
    }

    fn decode(png: &[u8]) -> RgbaImage {
        image::load_from_memory_with_format(png, ImageFormat::Png)
            .expect("the card is a PNG")
            .into_rgba8()
    }

    #[test]
    fn card_is_a_story_sized_png_with_text_drawn() {
        let (slide, copy) = sample();
        let png = render(slide, &copy, 2026, 0xc5f06d).expect("the card renders");
        let image = decode(&png);
        assert_eq!(image.dimensions(), (WIDTH, HEIGHT));
        // The accent title sits around 40% height; its band must not be flat.
        let (mut lo, mut hi) = (u8::MAX, u8::MIN);
        for y in 600..1000 {
            for x in 200..880 {
                let red = image.get_pixel(x, y)[0];
                lo = lo.min(red);
                hi = hi.max(red);
            }
        }
        assert!(hi - lo > 80, "the central band is flat: {lo}..{hi}");
    }

    /// `SURCO_SHARE_CARD_SAMPLE=<png path> cargo test -p surco --lib share_card` writes a sample.
    #[test]
    fn writes_a_sample_card_when_asked() {
        let Some(path) = std::env::var_os("SURCO_SHARE_CARD_SAMPLE") else {
            return;
        };
        let (slide, copy) = sample();
        let png = render(slide, &copy, 2026, 0xc5f06d).expect("the card renders");
        std::fs::write(path, png).expect("the sample is written");
    }
}
