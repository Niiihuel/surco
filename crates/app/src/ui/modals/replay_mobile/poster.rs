//! Raster output for the native share sheet. Layout and exports use the same recap data.

use std::sync::Arc;

use cosmic_text::{
    fontdb, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap,
};
use image::{codecs::png::PngEncoder, imageops, ImageEncoder, Rgba, RgbaImage};

use super::*;

const WIDTH: u32 = 720;
const HEIGHT: u32 = 1280;
const GUTTER: u32 = 52;

#[derive(Clone)]
pub(super) struct Poster {
    pub period: String,
    pub heading: String,
    pub rows: Vec<String>,
    pub covers: Vec<Option<Arc<[u8]>>>,
    pub tint: u32,
}

impl Poster {
    fn text(&self) -> String {
        format!(
            "Surco Replay · {}\n{}\n{}",
            self.period,
            self.heading,
            self.rows.join("\n")
        )
    }

    pub fn share(self, cx: &mut Cx<'_>) {
        let Some(share_image) = crate::SHARE_IMAGE.get().copied() else {
            share_text(self.text(), cx);
            return;
        };
        let fallback = self.text();
        cx.spawn(async move |app, cx| {
            let png = cx
                .background_executor()
                .spawn(async move { self.png() })
                .await;
            let _ = app.update(cx, |_, cx| {
                if !png.is_ok_and(|bytes| share_image(&bytes).is_ok()) {
                    share_text(fallback, cx);
                }
            });
        })
        .detach();
    }

    fn png(self) -> image::ImageResult<Vec<u8>> {
        let mut image = RgbaImage::from_pixel(WIDTH, HEIGHT, pixel(BG));
        fill(&mut image, GUTTER, 56, WIDTH - 2 * GUTTER, 3, self.tint);
        fill(&mut image, GUTTER, 1176, WIDTH - 2 * GUTTER, 3, PANEL);
        let mut painter = TextPainter::new(&mut image);
        painter.line("Surco Replay", GUTTER, 72, 51., PAPER, "Dela Gothic One");
        painter.line(&self.period, GUTTER, 158, 28., self.tint, "Figtree");
        painter.line(&self.heading, GUTTER, 223, 34., PAPER, "Figtree");
        let rows_y = if self.covers.is_empty() { 365 } else { 568 };
        for (index, row) in self.rows.iter().enumerate() {
            let y = rows_y + index as u32 * 90;
            fill(painter.image, GUTTER, y, WIDTH - 2 * GUTTER, 1, PANEL);
            painter.line(row, GUTTER, y + 13, 27., PAPER, "Figtree");
        }
        for (index, bytes) in self.covers.iter().enumerate() {
            let x = GUTTER + 123 * index as u32;
            let y = 385;
            fill(&mut image, x, y, 112, 112, PANEL);
            if let Some(art) = bytes
                .as_ref()
                .and_then(|bytes| image::load_from_memory(bytes).ok())
            {
                let thumb = art
                    .resize_to_fill(112, 112, imageops::FilterType::Triangle)
                    .to_rgba8();
                imageops::overlay(&mut image, &thumb, i64::from(x), i64::from(y));
            } else {
                for n in 0..3 {
                    fill(
                        &mut image,
                        x + 25,
                        y + 32 + n * 14,
                        62 - n * 11,
                        3,
                        self.tint,
                    );
                }
            }
        }
        let mut png = Vec::new();
        PngEncoder::new(&mut png).write_image(
            &image,
            WIDTH,
            HEIGHT,
            image::ExtendedColorType::Rgba8,
        )?;
        Ok(png)
    }
}

fn share_text(content: String, cx: &mut Cx<'_>) {
    if !crate::share(&content) {
        cx.write_to_clipboard(ClipboardItem::new_string(content));
    }
}

fn pixel(rgb: u32) -> Rgba<u8> {
    Rgba([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255])
}

fn fill(image: &mut RgbaImage, x: u32, y: u32, width: u32, height: u32, color: u32) {
    for py in y..y + height {
        for px in x..x + width {
            image.put_pixel(px, py, pixel(color));
        }
    }
}

struct TextPainter<'a> {
    image: &'a mut RgbaImage,
    fonts: FontSystem,
    cache: SwashCache,
}

impl<'a> TextPainter<'a> {
    fn new(image: &'a mut RgbaImage) -> Self {
        let mut db = fontdb::Database::new();
        db.load_font_data(include_bytes!("../../../../assets/fonts/Figtree-Bold.ttf").to_vec());
        db.load_font_data(
            include_bytes!("../../../../assets/fonts/DelaGothicOne-Regular.ttf").to_vec(),
        );
        Self {
            image,
            fonts: FontSystem::new_with_locale_and_db("en".into(), db),
            cache: SwashCache::new(),
        }
    }

    fn line(&mut self, text: &str, x: u32, y: u32, size: f32, tint: u32, family: &str) {
        let [red, green, blue, _] = pixel(tint).0;
        let width = WIDTH - x - GUTTER;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.2));
        buffer.set_size(Some(width as f32), Some(size * 1.2));
        buffer.set_wrap(Wrap::None);
        buffer.set_ellipsize(cosmic_text::Ellipsize::End(
            cosmic_text::EllipsizeHeightLimit::Lines(1),
        ));
        buffer.set_text(
            text,
            &Attrs::new().family(Family::Name(family)),
            Shaping::Advanced,
            None,
        );
        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            Color::rgb(red, green, blue),
            |dx, dy, w, h, color| {
                use image::Pixel as _;
                let (Ok(px), Ok(py)) = (u32::try_from(dx), u32::try_from(dy)) else {
                    return;
                };
                for row in py..(py + h).min(HEIGHT - y) {
                    for col in px..(px + w).min(width) {
                        self.image
                            .get_pixel_mut(x + col, y + row)
                            .blend(&Rgba(color.as_rgba()));
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{pixel, Poster, BG, GOLD, GUTTER, HEIGHT, WIDTH};

    #[test]
    fn an_export_paints_shaped_text_and_encodes_a_png() -> image::ImageResult<()> {
        let png = Poster {
            period: "2026".into(),
            heading: "Tus canciones".into(),
            rows: vec!["1. Un río y el mar".into()],
            covers: vec![None],
            tint: GOLD,
        }
        .png()?;
        let decoded = image::load_from_memory(&png)?.to_rgba8();
        assert_eq!(decoded.dimensions(), (WIDTH, HEIGHT));
        assert!((90..140).any(|y| (GUTTER..500).any(|x| decoded.get_pixel(x, y) != &pixel(BG))));
        Ok(())
    }
}
