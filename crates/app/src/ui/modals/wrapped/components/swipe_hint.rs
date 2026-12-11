//! The first song's "swipe up" demo: the page dims, a hand presses and drags it up, and lets go.

use gpui_kit::{prelude::*, *};

use crate::icons::bundled_glyph;

use super::super::{
    motion::{phase, swipe_demo, SwipeDemo},
    tokens::{TypeRole, WHITE},
};

/// Frame-height fractions measured from the reference: the fingertip at rest, the caption's top,
/// and the climb.
const REST: f32 = 0.585;
const CAPTION: f32 = 0.645;
const CLIMB: f32 = 0.165;
const HAND: f32 = 44.;
/// The fingertip inside the hand glyph (its path tilts 25 degrees about the centre).
const TIP: (f32, f32) = (8.4, 7.3);
const DISC: f32 = 52.;

/// `s` seconds since the hint began. Returns the overlay and how far the page above it is lifted.
pub(in crate::ui::modals::wrapped) fn swipe_hint(
    s: f32,
    motion: bool,
    width: Pixels,
    height: Pixels,
) -> (Div, Pixels) {
    let (w, h) = (f32::from(width), f32::from(height));
    let appear = phase(s, (0., 0.45));
    let demo = if motion {
        // The demo starts once the page has dimmed.
        swipe_demo((s - 0.45).max(0.))
    } else {
        SwipeDemo {
            press: 0.,
            ring: 0.,
            hand: 0.,
            lift: 0.,
        }
    };
    let climb = h * CLIMB;
    let tip = (w / 2., h * REST - climb * demo.hand);
    let overlay = div()
        .absolute()
        .inset_0()
        .opacity(appear)
        .bg(rgba(0x000000a8))
        .children(touch(tip, demo))
        .child(
            TypeRole::Body
                .apply(div(), width)
                .absolute()
                .left_0()
                .right_0()
                .top(px(h * CAPTION))
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(220.))
                        .text_center()
                        .text_size(px(15.))
                        .line_height(px(19.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(WHITE))
                        .child("Deslizá hacia arriba para descubrir más"),
                ),
        );
    (overlay, px(climb * demo.lift))
}

/// The demo finger at `tip` (frame points): the disc and ring it presses, and the hand.
pub(in crate::ui::modals::wrapped) fn touch(tip: (f32, f32), demo: SwipeDemo) -> [AnyElement; 3] {
    let disc = DISC * (0.7 + 0.3 * demo.press);
    // The fingertip rests on the disc's lower half, as in the reference.
    let centre = (tip.0 - 2., tip.1 - DISC * 0.34);
    [
        div()
            .absolute()
            .left(px(centre.0 - disc / 2.))
            .top(px(centre.1 - disc / 2.))
            .size(px(disc))
            .rounded_full()
            .bg(rgba(0xffffff00 | (demo.press * 72.) as u32))
            .border(px(3.))
            .border_color(rgba(0xe6e6e600 | (demo.ring * 255.) as u32))
            .into_any_element(),
        // A soft shadow keeps the white hand legible over light foil.
        bundled_glyph("hand-point", HAND, 0x000000)
            .absolute()
            .left(px(tip.0 - TIP.0 + 1.))
            .top(px(tip.1 - TIP.1 + 2.))
            .opacity(0.35)
            .into_any_element(),
        bundled_glyph("hand-point", HAND, WHITE)
            .absolute()
            .left(px(tip.0 - TIP.0))
            .top(px(tip.1 - TIP.1))
            .into_any_element(),
    ]
}
