use std::borrow::Cow;

use gpui_kit::{component::theme::{Theme, ThemeMode}, px, rgb, App, Result};

pub const BG_CANVAS: u32 = 0x000000;
pub const BG_SURFACE: u32 = 0x121212;
pub const BG_ELEVATED: u32 = 0x181818;
pub const BG_HOVER: u32 = 0x282828;
pub const ACCENT: u32 = 0x1DB954;
pub const TEXT_PRIMARY: u32 = 0xFFFFFF;
pub const TEXT_SECONDARY: u32 = 0xB3B3B3;
pub const TEXT_MUTED: u32 = 0x727272;
pub const BORDER: u32 = 0x282828;
pub const PANEL_RADIUS: f32 = 6.0;
pub const CONTROL_RADIUS: f32 = 4.0;
pub const UI_FONT: &str = "Figtree";
pub const DISPLAY_FONT: &str = "Dela Gothic One";

pub fn install(cx: &mut App) -> Result<()> {
    let fonts: [&[u8]; 4] = [
        include_bytes!("../assets/fonts/Figtree-Regular.ttf"),
        include_bytes!("../assets/fonts/Figtree-Medium.ttf"),
        include_bytes!("../assets/fonts/Figtree-Bold.ttf"),
        include_bytes!("../assets/fonts/DelaGothicOne-Regular.ttf"),
    ];
    cx.text_system().add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())?;
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = UI_FONT.into();
        theme.radius = px(CONTROL_RADIUS);
        theme.radius_lg = px(PANEL_RADIUS);
        theme.colors.background = rgb(BG_CANVAS).into();
        theme.colors.foreground = rgb(TEXT_PRIMARY).into();
        theme.colors.border = rgb(BORDER).into();
        theme.colors.input = rgb(BG_ELEVATED).into();
        theme.colors.muted = rgb(BG_SURFACE).into();
        theme.colors.list_hover = rgb(BG_HOVER).into();
        theme.colors.secondary_hover = rgb(BG_HOVER).into();
        theme.colors.muted_foreground = rgb(TEXT_SECONDARY).into();
        theme.colors.primary = rgb(ACCENT).into();
        theme.colors.primary_foreground = rgb(BG_CANVAS).into();
        theme.colors.slider_bar = rgb(ACCENT).into();
        theme.colors.slider_thumb = rgb(TEXT_PRIMARY).into();
    });
    Ok(())
}
