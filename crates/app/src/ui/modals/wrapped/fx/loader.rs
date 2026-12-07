use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use cosmic_text::{fontdb, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache};
use gpui_kit::{canvas, point, px, size, Bounds, Canvas, Corners, Pixels, RenderImage, Styled};
use image::{imageops, Frame, Rgba, RgbaImage};
use smallvec::smallvec;

use super::super::motion::{ease, COUNT};
use super::super::tokens::{SlidePalette, TypeRole, DISPLAY_TTF};

const GLYPHS: [&str; 11] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "%"];
// Rasterized at three times the old 80 px so the scaled glyphs stay crisp on HiDPI screens,
// on a canvas wide enough for the percent sign, which used to be clipped on its right.
const SCALE: f32 = 3.;
const WIDTH: u32 = 480;
const HEIGHT: u32 = 300;
const GAP: f32 = 3. * SCALE;

struct Glyph {
    width: f32,
    image: Arc<RenderImage>,
}

/// A small reusable atlas of the ten digits and percent sign. Drawing with independent x and
/// y scales keeps the loader's wide ink proportions without changing the other display text.
pub(in crate::ui::modals::wrapped) struct LoaderArt([Glyph; 11]);

pub(in crate::ui::modals::wrapped) fn load() -> Arc<LoaderArt> {
    static ATLAS: OnceLock<Arc<LoaderArt>> = OnceLock::new();
    ATLAS
        .get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_font_data(DISPLAY_TTF.to_vec());
            let mut fonts = FontSystem::new_with_locale_and_db("es".into(), db);
            let mut cache = SwashCache::new();
            Arc::new(LoaderArt(
                GLYPHS.map(|label| raster(label, &mut fonts, &mut cache)),
            ))
        })
        .clone()
}

fn raster(label: &str, fonts: &mut FontSystem, cache: &mut SwashCache) -> Glyph {
    let mut bitmap = RgbaImage::new(WIDTH, HEIGHT);
    let mut buffer = Buffer::new(fonts, Metrics::new(80. * SCALE, HEIGHT as f32));
    buffer.set_size(Some(WIDTH as f32), Some(HEIGHT as f32));
    let family = TypeRole::Display.family();
    buffer.set_text(
        label,
        &Attrs::new().family(Family::Name(family.as_ref())),
        Shaping::Advanced,
        None,
    );
    let tint = SlidePalette::Lime.ink();
    let channel = |value: f32| (value * 255.).round() as u8;
    let bgra = Color::rgb(channel(tint.b), channel(tint.g), channel(tint.r));
    buffer.draw(fonts, cache, bgra, |x, y, w, h, color| {
        let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
            return;
        };
        for row in y..(y + h).min(HEIGHT) {
            for col in x..(x + w).min(WIDTH) {
                bitmap.put_pixel(col, row, Rgba(color.as_rgba()));
            }
        }
    });

    let mut left = WIDTH;
    let mut top = HEIGHT;
    let mut right = 0;
    let mut bottom = 0;
    for (x, y, _) in bitmap
        .enumerate_pixels()
        .filter(|(_, _, pixel)| pixel[3] > 0)
    {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    let width = right.saturating_sub(left).max(1);
    let height = bottom.saturating_sub(top).max(1);
    let ink = imageops::crop_imm(
        &bitmap,
        left.min(WIDTH - 1),
        top.min(HEIGHT - 1),
        width,
        height,
    )
    .to_image();
    Glyph {
        width: width as f32,
        image: Arc::new(RenderImage::new(smallvec![Frame::new(ink)])),
    }
}

fn digit_indices(percent: u8) -> impl Iterator<Item = usize> {
    let percent = usize::from(percent.min(100));
    [
        (percent == 100).then_some(1),
        (percent >= 10).then_some((percent / 10) % 10),
        Some(percent % 10),
        Some(10),
    ]
    .into_iter()
    .flatten()
}

pub(in crate::ui::modals::wrapped) fn paint(
    art: Arc<LoaderArt>,
    percent: u8,
    frame_width: Pixels,
) -> Canvas<()> {
    let unit_width = |percent| {
        digit_indices(percent)
            .map(|i| art.0[i].width + GAP)
            .sum::<f32>()
            - GAP
    };
    let unit = frame_width * (0.549 / unit_width(84));
    let width = unit * unit_width(percent);
    let height = frame_width * 0.122;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let mut x = bounds.left();
            for index in digit_indices(percent) {
                let glyph = &art.0[index];
                let width = unit * glyph.width;
                let place = Bounds::new(point(x, bounds.top()), size(width, bounds.size.height));
                let _ = window.paint_image(
                    place,
                    place,
                    Corners::all(px(0.)),
                    glyph.image.clone(),
                    0,
                    false,
                );
                x += width + unit * GAP;
            }
        },
    )
    .w(width)
    .h(height)
}

pub(in crate::ui::modals::wrapped) const DURATION: Duration = Duration::from_millis(9_670);

pub(in crate::ui::modals::wrapped) fn progress(elapsed: Duration) -> u8 {
    // The capture holds at 33, 75 and 84 before the final jump. Smooth only the short counts
    // between those beats, keeping the reading time of the held numerals.
    let time = elapsed.as_secs_f32();
    for (start, end, from, to) in [
        (0., 0.22, 0, 33),
        (1.30, 1.45, 33, 75),
        (6.94, 7.07, 75, 84),
        (8.53, 9.14, 84, 100),
    ] {
        if time <= start {
            return from;
        }
        if time < end {
            return from
                + (f32::from(to - from)
                    * ease(COUNT, ((time - start) / (end - start)).clamp(0., 1.)))
                .floor() as u8;
        }
    }
    100
}

#[cfg(test)]
mod tests {
    use super::{progress, Duration};

    #[test]
    fn loader_keeps_the_recorded_holds_and_reaches_one_hundred() {
        assert_eq!(
            [0, 500, 2_000, 7_400, 9_200].map(|ms| progress(Duration::from_millis(ms))),
            [0, 33, 75, 84, 100]
        );
        let samples: Vec<_> = (0..=9_670)
            .step_by(10)
            .map(|ms| progress(Duration::from_millis(ms)))
            .collect();
        assert!(samples.windows(2).all(|pair| pair[0] <= pair[1]));
    }
}
