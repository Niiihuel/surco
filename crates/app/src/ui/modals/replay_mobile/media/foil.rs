//! Reflective foil and crimped seams for the Replay artist envelope.

use std::sync::{Arc, LazyLock};

use image::{Frame, Rgba, RgbaImage};
use smallvec::smallvec;

use super::*;

const INK: u32 = 0x181723;
const FOIL_RADIUS: f32 = 8.;
const CRIMP: f32 = 17.;

static FOIL: LazyLock<Arc<RenderImage>> =
    LazyLock::new(|| Arc::new(RenderImage::new(smallvec![Frame::new(surface())])));

pub(super) fn envelope(width: f32, height: f32, count: usize, label: SharedString) -> Div {
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded(px(FOIL_RADIUS))
        .bg(rgb(0xc9c5c4))
        .text_color(rgb(INK))
        .overflow_hidden()
        .shadow_lg()
        .child(texture(FOIL_RADIUS))
        .child(seam().absolute().top_0().left_0().right_0())
        .child(seam().absolute().bottom_0().left_0().right_0())
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(CRIMP + 4.))
                .h(px(1.))
                .bg(rgba(0xFFFFFF87)),
        )
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .justify_between()
                .px(px(width * 0.095))
                .py(px(CRIMP + 16.))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(glyph("replay", 17., INK))
                                .child(
                                    div().text_sm().font_weight(FontWeight::BOLD).child("Surco"),
                                ),
                        )
                        .child(div().text_xs().font_weight(FontWeight::BOLD).child(label)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .font_family("Dela Gothic One")
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(width * 0.34))
                                .line_height(px(width * 0.35))
                                .child(format!("{count:02}")),
                        )
                        .child(
                            div()
                                .font_family("Dela Gothic One")
                                .text_size(px(width * 0.115))
                                .line_height(px(width * 0.15))
                                .child(text("mobile-replay-artists-print")),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().h(px(1.)).flex_1().bg(rgba(0x18172383)))
                        .child(div().text_sm().font_weight(FontWeight::EXTRA_BOLD).child(
                            if count == 1 {
                                "#01".to_owned()
                            } else {
                                format!("#01–{count:02}")
                            },
                        )),
                ),
        )
}

pub(super) fn tear_strip(width: f32) -> Div {
    div()
        .relative()
        .w(px(width))
        .h(px(CRIMP + 3.))
        .rounded(px(4.))
        .overflow_hidden()
        .child(texture(4.))
        .child(seam())
}

fn texture(radius: f32) -> Img {
    img(FOIL.clone())
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Fill)
        .rounded(px(radius))
}

fn seam() -> Div {
    div()
        .h(px(CRIMP))
        .w_full()
        .flex()
        .justify_between()
        .bg(rgba(0x3040523D))
        .children((0..70).map(|i| {
            div()
                .h_full()
                .w(px(if i % 3 == 0 { 1.4 } else { 1. }))
                .bg(rgba(if i % 2 == 0 { 0xFFFFFF7A } else { 0x17202D42 }))
        }))
}

fn surface() -> RgbaImage {
    let width = 220;
    let height = 320;
    RgbaImage::from_fn(width, height, |x, y| {
        let a = x as f32 / width as f32;
        let b = y as f32 / height as f32;
        let ridge = a - 0.22 - 0.58 * b + 0.042 * (12. * b).sin();
        let sheen = (-31. * ridge * ridge).exp();
        let bands = 0.5 + 0.5 * (24. * (a + b * 0.32) + (b * 28.).sin() * 0.5).cos();
        let rim = ((18. * a.min(1. - a)).min(1.) * (21. * b.min(1. - b)).min(1.)).sqrt();
        let crease = (-1220. * (ridge + 0.08).powi(2)).exp();
        let shade = 163. + 53. * sheen + 24. * bands + 13. * crease - 40. * (1. - rim);
        let interference = 24. * ((a + b) * 8.).sin() * sheen;
        let detail = ((x.wrapping_mul(4813) ^ y.wrapping_mul(2659)) % 19) as f32 - 9.;
        let channel = |value: f32| ((value + detail).clamp(0., 255.)) as u8;
        Rgba([
            channel(shade + 13. - interference),
            channel(shade + 1. + interference),
            channel(shade + interference * 0.38),
            255,
        ])
    })
}
