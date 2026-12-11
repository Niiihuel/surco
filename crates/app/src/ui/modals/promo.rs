//! Spotify-style promo cards for updates, news and notices: a grainy mesh gradient card with
//! centered black type, one black pill, and "Close" under the card.

use std::{cell::RefCell, sync::Arc};

use smallvec::smallvec;

use super::*;

/// The gradient a card is washed in. Each kind of notice keeps its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wash {
    /// Teal into lilac into coral, as Spotify's own promos.
    Aurora,
    /// Peach, coral and gold.
    Ember,
    /// Lime, mint and lagoon blue.
    Lagoon,
    /// Lilac, rose and periwinkle.
    Orchid,
}

impl Wash {
    /// Color pools: where each sits on the card (0 to 1), its color, and how far it spreads.
    fn pools(self) -> [(f32, f32, u32, f32); 6] {
        match self {
            Self::Aurora => [
                (0.0, 0.35, 0x4fd0d4, 0.5),
                (0.45, 0.1, 0x8c86ff, 0.42),
                (1.0, 0.05, 0xff6a55, 0.5),
                (0.95, 0.7, 0xb59bff, 0.45),
                (0.2, 0.95, 0xe4f6ff, 0.5),
                (0.6, 0.5, 0xc6c0ff, 0.35),
            ],
            Self::Ember => [
                (0.0, 0.1, 0xff9d5c, 0.5),
                (0.9, 0.0, 0xff5c7a, 0.5),
                (0.55, 0.5, 0xffc9a8, 0.4),
                (0.05, 0.95, 0xffd767, 0.5),
                (1.0, 0.9, 0xd36bff, 0.45),
                (0.45, 0.85, 0xfff1e2, 0.35),
            ],
            Self::Lagoon => [
                (0.0, 0.05, 0xc9f56c, 0.5),
                (0.95, 0.15, 0x3ecfc0, 0.45),
                (0.5, 0.55, 0xeafff4, 0.4),
                (0.05, 0.85, 0x7fe3a0, 0.45),
                (1.0, 0.95, 0x3f9dff, 0.5),
                (0.55, 0.05, 0x9ff0d8, 0.35),
            ],
            Self::Orchid => [
                (0.05, 0.1, 0xa9a0ff, 0.5),
                (0.95, 0.05, 0xf99498, 0.5),
                (0.5, 0.5, 0xf3ebff, 0.4),
                (0.0, 0.9, 0x7a8cff, 0.5),
                (0.95, 0.85, 0xff9bd2, 0.45),
                (0.5, 1.0, 0xffe0f0, 0.35),
            ],
        }
    }

    /// Paints the wash into BGRA bytes, `width` by `height`.
    fn paint(self, width: u32, height: u32) -> Vec<u8> {
        let pools = self.pools();
        let mut bytes = Vec::with_capacity((width * height * 4) as usize);
        for py in 0..height {
            for px in 0..width {
                let (u, v) = (px as f32 / width as f32, py as f32 / height as f32);
                // A gentle sideways sway gives the soft vertical streaks of the reference.
                let x = u + 0.035 * (v * 7. + u * 3.).sin();
                let (mut color, mut total) = ([0f32; 3], 0f32);
                for &(cx, cy, hex, spread) in &pools {
                    let d = (x - cx).powi(2) + ((v - cy) * 0.8).powi(2);
                    let weight = (-d / (0.55 * spread * spread)).exp() + 1e-4;
                    total += weight;
                    for (channel, shift) in color.iter_mut().zip([16, 8, 0]) {
                        *channel += weight * ((hex >> shift) & 0xff) as f32;
                    }
                }
                // Film grain: a hashed speck per pixel, the same on every paint.
                let hash = (px.wrapping_mul(73_856_093) ^ py.wrapping_mul(19_349_663)).wrapping_mul(2_654_435_761);
                let grain = ((hash >> 24) as f32 / 255. - 0.5) * 22.;
                let [r, g, b] = color.map(|channel| (channel / total + grain).clamp(0., 255.) as u8);
                bytes.extend_from_slice(&[b, g, r, 255]);
            }
        }
        bytes
    }
}

thread_local! {
    static WASHES: RefCell<Vec<(Wash, u32, u32, Arc<RenderImage>)>> = RefCell::default();
}

/// Fills its parent with `wash`, painted once per size and kept.
fn wash_art(wash: Wash, radius: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let (width, height) = (
                f32::from(bounds.size.width).round().max(1.) as u32,
                f32::from(bounds.size.height).round().max(1.) as u32,
            );
            let image = WASHES.with_borrow_mut(|washes| {
                let slot = washes.iter().position(|(kept, ..)| *kept == wash);
                if let Some(index) = slot.filter(|&i| (washes[i].1, washes[i].2) == (width, height)) {
                    return Some(washes[index].3.clone());
                }
                let pixels = image::RgbaImage::from_raw(width, height, wash.paint(width, height))?;
                let image = Arc::new(RenderImage::new(smallvec![image::Frame::new(pixels)]));
                if let Some(index) = slot {
                    let (.., old) = washes.swap_remove(index);
                    let _ = window.drop_image(old);
                }
                washes.push((wash, width, height, image.clone()));
                Some(image)
            });
            if let Some(image) = image {
                let _ = window.paint_image(bounds, bounds, Corners::all(px(radius)), image, 0, false);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// What a promo card says and does.
pub(super) struct Promo {
    pub wash: Wash,
    pub title: SharedString,
    pub body: SharedString,
    /// Large text between the body and the button, such as a room code.
    pub badge: Option<SharedString>,
    /// Shown as a thin black bar under the body while something downloads.
    pub progress: Option<f32>,
    /// The black pill: its click id, label and whether it can be pressed.
    pub cta: Option<(&'static str, SharedString, bool)>,
    /// Small line under the pill; with a URL it opens it.
    pub note: Option<(SharedString, Option<String>)>,
    /// "Close" under the card. None for notices that must be acted on.
    pub close: Option<&'static str>,
}

/// The promo over a dimmed app, centered, with the mark above and "Close" below.
pub(super) fn render(promo: Promo, motion: bool, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let phone = crate::ui::mobile_layout();
    let viewport = window.viewport_size();
    let width = if phone { (f32::from(viewport.width) - 48.).max(240.) } else { 420. };
    let height = (width * 1.32).min(f32::from(viewport.height) - 180.).max(360.);
    let dispatch = |id: &'static str| {
        move |app: &mut SurcoApp, _: &ClickEvent, _: &mut Window, cx: &mut Cx<'_>| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx)
        }
    };
    let ink = rgb(0x000000);
    let content = div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_center()
        .px(px(if phone { 24. } else { 36. }))
        .gap(px(14.))
        .text_color(ink)
        .child(
            div()
                .text_size(px(if phone { 28. } else { 31. }))
                .line_height(px(if phone { 32. } else { 35. }))
                .font_weight(FontWeight::EXTRA_BOLD)
                .child(promo.title),
        )
        .child(
            div()
                .text_size(px(15.))
                .line_height(px(21.))
                .text_color(rgb(0x121212))
                .child(promo.body),
        )
        .when_some(promo.progress, |view, done| {
            view.child(
                div()
                    .w(px(180.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgba(0x0000002e))
                    .child(div().h_full().rounded_full().bg(ink).w(relative(done.clamp(0., 1.)))),
            )
        })
        .when_some(promo.badge, |view, badge| {
            view.child(
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child(badge),
            )
        })
        .when_some(promo.cta, |view, (id, label, enabled)| {
            view.child(
                div()
                    .id(id)
                    .mt(px(8.))
                    .h(px(54.))
                    .px(px(38.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(ink)
                    .text_color(rgb(0xffffff))
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child(label.to_uppercase())
                    .when(!enabled, |pill| pill.opacity(0.45))
                    .when(enabled, |pill| {
                        pill.cursor_pointer()
                            .hover(|s| s.bg(rgb(0x242424)))
                            .on_click(cx.listener(dispatch(id)))
                    }),
            )
        })
        .when_some(promo.note, |view, (note, url)| {
            view.child(
                div()
                    .id("promo-note")
                    .text_size(px(13.))
                    .when_some(url, |line, url| {
                        line.underline().cursor_pointer().on_click(move |_, _, cx| cx.open_url(&url))
                    })
                    .child(note),
            )
        });
    let card = div()
        .id("promo-card")
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded(px(10.))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(wash_art(promo.wash, 10.))
        .child(content);
    let column = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(18.))
        .child(glyph("brand-mark", 30., 0xffffff))
        .child(fade_in(card, "anim:promo".to_string(), motion, false))
        .when_some(promo.close, |column, close| {
            column.child(
                div()
                    .id("promo-close")
                    .px_4()
                    .py_2()
                    .cursor_pointer()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xffffff))
                    .child(text("common-close"))
                    .on_click(cx.listener(dispatch(close))),
            )
        });
    let mut backdrop = div()
        .id("promo-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x000000d9))
        .flex()
        .items_center()
        .justify_center()
        .child(column);
    if let Some(close) = promo.close {
        backdrop = backdrop.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: close.into() }, cx)),
        );
    }
    div().absolute().inset_0().child(backdrop)
}

#[cfg(test)]
mod tests {
    use super::Wash;

    #[test]
    fn every_wash_paints_opaque_bgra_of_its_size() {
        for wash in [Wash::Aurora, Wash::Ember, Wash::Lagoon, Wash::Orchid] {
            let bytes = wash.paint(8, 5);
            assert_eq!(bytes.len(), 8 * 5 * 4);
            assert!(bytes.chunks(4).all(|px| px[3] == 255));
        }
    }

    /// `SURCO_WASH_DUMP=<dir> cargo test -p surco wash_dump` writes each wash as a PNG to look at.
    #[test]
    fn wash_dump() {
        let Some(dir) = std::env::var_os("SURCO_WASH_DUMP") else {
            return;
        };
        for wash in [Wash::Aurora, Wash::Ember, Wash::Lagoon, Wash::Orchid] {
            let mut bytes = wash.paint(420, 554);
            bytes.chunks_mut(4).for_each(|px| px.swap(0, 2));
            image::RgbaImage::from_raw(420, 554, bytes)
                .unwrap()
                .save(std::path::Path::new(&dir).join(format!("{wash:?}.png")))
                .unwrap();
        }
    }
}
