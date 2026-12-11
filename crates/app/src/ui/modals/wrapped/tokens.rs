use std::borrow::Cow;

use gpui_kit::{px, rgb, App, Div, FontWeight, Pixels, Result, Rgba, SharedString, Styled};


/// The story ground, sampled from the reference recording (85 of 109 dark frames read #1c1c1c; #121212 is the app's home screen).
pub(super) const SURFACE: Rgba = Rgba {
    r: 28. / 255.,
    g: 28. / 255.,
    b: 28. / 255.,
    a: 1.,
};
pub(super) const WHITE: u32 = 0xfaf9f6;
pub(super) const CONTROL: Pixels = px(48.);
pub(super) const PILL_RADIUS: Pixels = px(24.);
pub(super) const FRAME_RADIUS: Pixels = px(14.);
pub(super) const DISPLAY_TTF: &[u8] =
    include_bytes!("../../../../assets/fonts/ArchivoBlack-Regular.ttf");
pub(super) const CONDENSED_TTF: &[u8] =
    include_bytes!("../../../../assets/fonts/BarlowCondensed-Black.ttf");

/// Accent colors stay independent of the story's charcoal surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlidePalette {
    Lime,
    Lavender,
    Coral,
    Foil,
}

impl SlidePalette {
    pub(super) fn ink(self) -> Rgba {
        rgb(self.hex())
    }

    pub(super) const fn hex(self) -> u32 {
        match self {
            Self::Lime => 0xc5f06d,
            Self::Lavender => 0x8e95f7,
            Self::Coral => 0xf08a80,
            Self::Foil => 0xd9d4ea,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum TypeRole {
    Display,
    Headline,
    Condensed,
    Body,
    Control,
}

impl TypeRole {
    pub(super) fn family(self) -> SharedString {
        match self {
            Self::Display | Self::Headline => "Archivo Black".into(),
            Self::Condensed => "Barlow Condensed".into(),
            // The bundled face, never the local Encore overlay: Wrapped carries no outside brand type.
            Self::Body | Self::Control => "Figtree".into(),
        }
    }

    pub(super) fn apply(self, element: Div, width: Pixels) -> Div {
        let width = f32::from(width);
        let (size, leading, weight) = match self {
            Self::Display => ((width * 0.183).clamp(28., 92.), 1.00, FontWeight::NORMAL),
            Self::Headline => ((width * 0.076).clamp(22., 34.), 1.16, FontWeight::NORMAL),
            Self::Condensed => ((width * 0.106).clamp(24., 52.), 1.02, FontWeight::BLACK),
            Self::Body => (15., 1.38, FontWeight::NORMAL),
            Self::Control => (13., 1.20, FontWeight::BOLD),
        };
        element
            .font_family(self.family())
            .font_weight(weight)
            .text_size(px(size))
            .line_height(px(size * leading))
    }
}

pub(crate) fn install_fonts(cx: &App) -> Result<()> {
    let fonts: [&[u8]; 2] = [DISPLAY_TTF, CONDENSED_TTF];
    cx.text_system()
        .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())
}

/// A physical-pixel rule, expressed in GPUI logical pixels.
pub(super) fn hairline(scale: f32) -> Pixels {
    px(1. / scale.max(1.))
}
