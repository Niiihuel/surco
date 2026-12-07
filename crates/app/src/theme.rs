//! Spotify Encore Dark Theme tokens translated directly to GPUI.
//! From the Spotify Web Player CSS associated with REA capture `ev_ccf05e3…`.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use gpui_kit::{
    component::{
        scroll::ScrollbarMode,
        theme::{Theme, ThemeMode},
    },
    px, rgb, rgba, App, Result,
};

/// Encore dark theme color, spacing, radius, control-size, and motion tokens.
#[allow(dead_code)]
pub mod encore {
    use super::Duration;

    // --background-* (.encore-dark-theme .encore-base-set)
    pub const BACKGROUND_PRESS: u32 = 0x000000;
    pub const BACKGROUND_BASE: u32 = 0x121212;
    pub const BACKGROUND_HIGHLIGHT: u32 = 0x1F1F1F;
    pub const BACKGROUND_ELEVATED_BASE: u32 = 0x1F1F1F;
    pub const BACKGROUND_ELEVATED_HIGHLIGHT: u32 = 0x2A2A2A;
    pub const BACKGROUND_ELEVATED_PRESS: u32 = 0x191919;
    pub const BACKGROUND_TINTED_BASE: u32 = 0xFFFFFF1A;
    pub const BACKGROUND_TINTED_HIGHLIGHT: u32 = 0xFFFFFF24;
    pub const BACKGROUND_TINTED_PRESS: u32 = 0xFFFFFF36;
    pub const ROW_SELECTED_BG: u32 = 0xFFFFFF4D;

    // --text-* & --essential-* & --decorative-*
    pub const TEXT_BASE: u32 = 0xFFFFFF;
    pub const TEXT_SUBDUED: u32 = 0xB3B3B3;
    pub const TEXT_BRIGHT_ACCENT: u32 = 0x1ED760;
    pub const TEXT_NEGATIVE: u32 = 0xF3727F;
    pub const TEXT_WARNING: u32 = 0xFFA42B;
    pub const TEXT_ANNOUNCEMENT: u32 = 0x539DF5;
    pub const ESSENTIAL_SUBDUED: u32 = 0x7C7C7C;
    pub const DECORATIVE_SUBDUED: u32 = 0x292929;

    // .encore-bright-accent-set (Primary circular Play CTA)
    pub const BRIGHT_ACCENT_BASE: u32 = 0x1ED760;
    pub const BRIGHT_ACCENT_HIGHLIGHT: u32 = 0x3BE477;
    pub const BRIGHT_ACCENT_PRESS: u32 = 0x1ABC54;

    // --encore-corner-radius-*
    pub const RADIUS_SM: f32 = 2.0;
    pub const RADIUS_BASE: f32 = 4.0;
    pub const RADIUS_LG: f32 = 6.0;
    pub const RADIUS_XL: f32 = 8.0;
    pub const RADIUS_2XL: f32 = 16.0;

    pub const RADIUS_ROUNDED: f32 = 9999.0;

    // --encore-spacing-*: tighter-5 through looser-6, in logical pixels.
    pub const SPACING_PX: [f32; 12] = [2., 4., 6., 8., 12., 16., 20., 24., 32., 40., 48., 64.];
    pub const SPACING_LARGE_PX: [f32; 12] =
        [2., 4., 6., 8., 12., 16., 24., 32., 48., 64., 96., 128.];

    // --encore-text-size-*: smaller-3 through larger-5 (CSS rem, not device pixels).
    pub const TEXT_SCALE_REM: [f32; 10] =
        [0.5625, 0.6875, 0.8125, 1., 1.125, 1.25, 1.5, 2., 2.5, 3.];
    pub const TEXT_SCALE_LARGE_REM: [f32; 10] = [0.625, 0.75, 0.875, 1., 1.25, 1.5, 2., 3., 4., 6.];

    // --encore-overlay-box-shadow, as GPUI logical pixels and packed RGBA.
    pub const OVERLAY_SHADOW_Y: f32 = 4.0;
    pub const OVERLAY_SHADOW_BLUR: f32 = 12.0;
    pub const OVERLAY_SHADOW_COLOR: u32 = 0x0000004D;

    // --encore-control-size-* & layout heights
    pub const CONTROL_SM: f32 = 32.0;
    pub const CONTROL_BASE: f32 = 48.0;
    pub const CONTROL_LG: f32 = 56.0;
    pub const ROW_HEIGHT: f32 = 56.0;
    pub const NOW_PLAYING_BAR_HEIGHT: f32 = 72.0;
    pub const TOP_BAR_HEIGHT: f32 = 64.0;
    pub const CONTEXT_MENU_BG: u32 = 0x282828;

    // --encore-shortest-* / --encore-short-* motion durations
    pub const MOTION_SHORTEST_1: Duration = Duration::from_millis(50);
    pub const MOTION_SHORTEST_2: Duration = Duration::from_millis(100);
    pub const MOTION_FAST: Duration = Duration::from_millis(150);
    pub const MOTION_BASE: Duration = Duration::from_millis(200);
    pub const MOTION_ENTER: Duration = Duration::from_millis(250);
    pub const MOTION_SLOW: Duration = Duration::from_millis(300);
    pub const MOTION_PRODUCTIVE: [f32; 4] = [0.3, 0., 0., 1.];
    pub const MOTION_DECELERATE: [f32; 4] = [0., 0., 0.2, 1.];
    pub const MOTION_ACCELERATE: [f32; 4] = [0.8, 0., 1., 1.];
}

pub const BG_CANVAS: u32 = encore::BACKGROUND_PRESS;
pub const BG_SURFACE: u32 = encore::BACKGROUND_BASE;
pub const BG_ELEVATED: u32 = encore::BACKGROUND_ELEVATED_BASE;
pub const BG_CONTROL: u32 = 0x242424;
pub const BG_HOVER: u32 = encore::BACKGROUND_ELEVATED_HIGHLIGHT;
pub const ACCENT: u32 = encore::BRIGHT_ACCENT_BASE;
pub const ACCENT_HOVER: u32 = encore::BRIGHT_ACCENT_HIGHLIGHT;
pub const ACCENT_AVATAR: u32 = 0x149B88;
pub const TEXT_PRIMARY: u32 = encore::TEXT_BASE;
pub const TEXT_SECONDARY: u32 = encore::TEXT_SUBDUED;
pub const TEXT_MUTED: u32 = encore::ESSENTIAL_SUBDUED;
pub const PANEL_RADIUS: f32 = encore::RADIUS_XL;
pub const CONTROL_RADIUS: f32 = encore::RADIUS_BASE;
pub const UI_FONT: FontFamily = FontFamily(&UI_FAMILY, "Figtree");
pub const DISPLAY_FONT: FontFamily = FontFamily(&DISPLAY_FAMILY, "Dela Gothic One");
static UI_FAMILY: OnceLock<&'static str> = OnceLock::new();
static DISPLAY_FAMILY: OnceLock<&'static str> = OnceLock::new();

/// Resolves the current font role for GPUI's `font_family` style builder.
#[derive(Clone, Copy)]
pub struct FontFamily(&'static OnceLock<&'static str>, &'static str);

impl From<FontFamily> for gpui_kit::SharedString {
    fn from(role: FontFamily) -> Self {
        role.0.get().copied().unwrap_or(role.1).into()
    }
}

/// Resolves the local Encore assets directory:
/// 1. Explicit `SURCO_ENCORE_ASSETS` env var (empty string disables local overlay; must be absolute).
/// 2. Gitignored `.encore-assets/` in cwd, next to the binary, or at the workspace root.
fn encore_assets_root() -> Option<PathBuf> {
    if let Some(raw) = std::env::var_os("SURCO_ENCORE_ASSETS") {
        let path = PathBuf::from(raw);
        return (path.is_absolute() && path.is_dir()).then_some(path);
    }
    let candidates = [
        std::env::current_dir()
            .ok()
            .map(|d| d.join(".encore-assets")),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(".encore-assets"))),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.encore-assets")),
    ];
    candidates.into_iter().flatten().find(|dir| dir.is_dir())
}

/// Reads one bounded file from the local Encore overlay; never fetches from the network.
pub(crate) fn read_local_encore(name: &str, limit: u64) -> Option<Vec<u8>> {
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return None;
    }
    let root = encore_assets_root()?;
    let path = root.join(name);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    ((bytes.len() as u64) <= limit).then_some(bytes)
}

fn load_encore_fonts(cx: &App, names: &[&str]) -> bool {
    let fonts = names
        .iter()
        .map(|name| {
            let bytes = read_local_encore(name, 1024 * 1024)?;
            // Spotify Mix UI/Title are converted sfnt fonts, not WOFF2 containers.
            bytes
                .starts_with(b"\x00\x01\x00\x00")
                .then_some(Cow::Owned(bytes))
        })
        .collect::<Option<Vec<_>>>();
    fonts.is_some_and(|fonts| cx.text_system().add_fonts(fonts).is_ok())
}

pub fn install(cx: &mut App) -> Result<()> {
    let fonts: [&[u8]; 4] = [
        include_bytes!("../assets/fonts/Figtree-Regular.ttf"),
        include_bytes!("../assets/fonts/Figtree-Medium.ttf"),
        include_bytes!("../assets/fonts/Figtree-Bold.ttf"),
        include_bytes!("../assets/fonts/DelaGothicOne-Regular.ttf"),
    ];
    cx.text_system()
        .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())?;
    crate::ui::modals::wrapped::tokens::install_fonts(cx)?;
    UI_FAMILY.get_or_init(|| {
        if load_encore_fonts(cx, &["SpotifyMixUI-Regular.ttf", "SpotifyMixUI-Bold.ttf"]) {
            "Spotify Mix UI"
        } else {
            UI_FONT.1
        }
    });
    DISPLAY_FAMILY.get_or_init(|| {
        if load_encore_fonts(
            cx,
            &[
                "SpotifyMixUITitle-Bold.ttf",
                "SpotifyMixUITitle-Extrabold.ttf",
            ],
        ) {
            "Spotify Mix UI Title"
        } else {
            DISPLAY_FONT.1
        }
    });
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = UI_FONT.into();
        theme.radius = px(CONTROL_RADIUS);
        theme.radius_lg = px(PANEL_RADIUS);
        theme.focus_ring = false;
        theme.colors.background = rgb(BG_CANVAS).into();
        theme.colors.foreground = rgb(TEXT_PRIMARY).into();
        theme.colors.popover = rgb(encore::CONTEXT_MENU_BG).into();
        theme.colors.popover_foreground = rgba(0xFFFFFFE6).into();
        theme.colors.border = rgba(0xFFFFFF1A).into();
        theme.colors.input = rgb(BG_ELEVATED).into();
        theme.colors.muted = rgb(BG_SURFACE).into();
        theme.colors.list_hover = rgba(encore::BACKGROUND_TINTED_BASE).into();
        theme.colors.list_active = rgba(encore::BACKGROUND_TINTED_BASE).into();
        theme.colors.secondary_hover = rgb(BG_HOVER).into();
        theme.colors.muted_foreground = rgb(TEXT_SECONDARY).into();
        theme.colors.primary = rgb(ACCENT).into();
        theme.colors.primary_foreground = rgb(BG_CANVAS).into();
        theme.colors.ring = rgb(0x555555).into();
        theme.colors.slider_bar = rgb(TEXT_PRIMARY).into();
        theme.colors.slider_thumb = rgb(TEXT_PRIMARY).into();
        theme.colors.scrollbar = rgba(0x00000000).into();
        theme.colors.scrollbar_thumb = rgba(0xFFFFFF4D).into();
        theme.colors.scrollbar_thumb_hover = rgba(0xFFFFFF80).into();
        theme.scrollbar_mode = ScrollbarMode::Hover;
    });
    Ok(())
}
