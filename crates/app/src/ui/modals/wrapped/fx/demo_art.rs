//! Deterministic procedural artwork for Wrapped demo mode and TradingCard/Avatar surfaces.
//! All textures are synthesized in memory in BGRA byte order for GPUI's `RenderImage` atlas.

use std::{
    collections::HashMap,
    f32::consts::{PI, TAU},
    sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError},
};

use gpui_kit::{div, img, Div, Image, ObjectFit, ParentElement, Pixels, RenderImage, Styled, StyledImage, rgb};
use image::{Frame, Rgba, RgbaImage};
use smallvec::smallvec;

use super::raster::{byte, smooth};

/// Either a network/library `Image` decoded by GPUI or an in-memory procedural `RenderImage`.
#[derive(Clone)]
pub(in crate::ui::modals::wrapped) enum CoverArt {
    Loaded(Arc<Image>),
    Procedural(Arc<RenderImage>),
}

impl CoverArt {
    pub(in crate::ui::modals::wrapped) fn from_loaded(image: Option<Arc<Image>>) -> Option<Self> {
        image.map(Self::Loaded)
    }
}

/// Renders a cover box with either loaded artwork, procedural demo art, or a dark placeholder.
pub(in crate::ui::modals::wrapped) fn paint_cover(
    image: Option<CoverArt>,
    width: Pixels,
    height: Pixels,
    radius: Pixels,
) -> Div {
    let frame = div()
        .w(width)
        .h(height)
        .flex_shrink_0()
        .rounded(radius)
        .overflow_hidden()
        .bg(rgb(0x232323));
    match image {
        Some(CoverArt::Loaded(image)) => frame.child(
            img(image)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(radius),
        ),
        Some(CoverArt::Procedural(image)) => frame.child(
            img(image)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(radius),
        ),
        None => frame,
    }
}

/// Generates or retrieves a cached 256×256 procedural cover for demo tracks, albums, or mosaic tiles.
pub(in crate::ui::modals::wrapped) fn demo_cover(key: &str) -> Arc<RenderImage> {
    static CACHE: LazyLock<Mutex<HashMap<String, Arc<RenderImage>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(existing) = cache.get(key) {
        return existing.clone();
    }
    let image = Arc::new(RenderImage::new(smallvec![Frame::new(render_cover(key))]));
    cache.insert(key.to_owned(), image.clone());
    image
}

/// Generates or retrieves a cached 256×256 procedural portrait for demo artists.
pub(in crate::ui::modals::wrapped) fn demo_avatar(key: &str) -> Arc<RenderImage> {
    static CACHE: LazyLock<Mutex<HashMap<String, Arc<RenderImage>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(existing) = cache.get(key) {
        return existing.clone();
    }
    let image = Arc::new(RenderImage::new(smallvec![Frame::new(render_avatar(key))]));
    cache.insert(key.to_owned(), image.clone());
    image
}

/// Exact TradingCard front or back multi-stop radial + vertical gradient from `bundle.css`.
pub(in crate::ui::modals::wrapped) fn trading_card_bg(back: bool) -> Arc<RenderImage> {
    static FRONT: OnceLock<Arc<RenderImage>> = OnceLock::new();
    static BACK: OnceLock<Arc<RenderImage>> = OnceLock::new();
    let slot = if back { &BACK } else { &FRONT };
    slot.get_or_init(|| {
        let pixels = render_trading_card_bg(back);
        Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]))
    })
    .clone()
}

/// Exact `conic-gradient(from 0deg, #f9f8f6, #3b3c3d 25%, #f9f8f6 50%, #7e726c 75%, #f9f8f6)`
/// 3.5 pt chrome ring for the 225 pt TradingCard circular portrait.
pub(in crate::ui::modals::wrapped) fn chrome_ring() -> Arc<RenderImage> {
    static RING: OnceLock<Arc<RenderImage>> = OnceLock::new();
    RING.get_or_init(|| {
        let pixels = render_chrome_ring(256);
        Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]))
    })
    .clone()
}

/// Chromatic avatar ring (`ring-ice` -> `ring-cyan` -> `ring-periwinkle` -> `ring-magenta` -> `ring-red`).
pub(in crate::ui::modals::wrapped) fn chromatic_ring() -> Arc<RenderImage> {
    static RING: OnceLock<Arc<RenderImage>> = OnceLock::new();
    RING.get_or_init(|| {
        let pixels = render_chromatic_ring(220);
        Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]))
    })
    .clone()
}

#[derive(Clone, Copy)]
struct CoverRecipe {
    bg_a: [f32; 3],
    bg_b: [f32; 3],
    accent_a: [f32; 3],
    accent_b: [f32; 3],
    motif: u8,
    angle: f32,
}

fn hex_rgb(hex: u32) -> [f32; 3] {
    [
        f32::from((hex >> 16) as u8),
        f32::from((hex >> 8) as u8),
        f32::from(hex as u8),
    ]
}

fn recipe_for(key: &str) -> CoverRecipe {
    // Named palettes for the core demo_2026 tracks & albums so each iconic release has a signature look.
    if key.contains("brillas") || key.contains("Solstis") {
        return CoverRecipe {
            bg_a: hex_rgb(0x1f0b2e),
            bg_b: hex_rgb(0xb83358),
            accent_a: hex_rgb(0xffa94d),
            accent_b: hex_rgb(0xffd8a8),
            motif: 0,
            angle: 0.45,
        };
    }
    if key.contains("puente") || key.contains("Bocanada") {
        return CoverRecipe {
            bg_a: hex_rgb(0x0b1638),
            bg_b: hex_rgb(0x2852c4),
            accent_a: hex_rgb(0x4de8e0),
            accent_b: hex_rgb(0x9b8ef5),
            motif: 1,
            angle: -0.35,
        };
    }
    if key.contains("el-tesoro") || key.contains("O'Konor") {
        return CoverRecipe {
            bg_a: hex_rgb(0x151c33),
            bg_b: hex_rgb(0x3a4a8c),
            accent_a: hex_rgb(0xf26444),
            accent_b: hex_rgb(0xf5d06c),
            motif: 2,
            angle: 0.25,
        };
    }
    if key.contains("tuyo") || key.contains("Tuyo") {
        return CoverRecipe {
            bg_a: hex_rgb(0x2a1410),
            bg_b: hex_rgb(0x9e3b24),
            accent_a: hex_rgb(0xe8a849),
            accent_b: hex_rgb(0x3cb88a),
            motif: 3,
            angle: -0.5,
        };
    }
    if key.contains("cavalo") || key.contains("Cavalo") {
        return CoverRecipe {
            bg_a: hex_rgb(0x13261f),
            bg_b: hex_rgb(0x2f6b56),
            accent_a: hex_rgb(0xe89b5a),
            accent_b: hex_rgb(0xf2e3c6),
            motif: 4,
            angle: 0.6,
        };
    }
    if key.contains("si-me-voy") || key.contains("Pierrot") {
        return CoverRecipe {
            bg_a: hex_rgb(0x2b1238),
            bg_b: hex_rgb(0x7a2468),
            accent_a: hex_rgb(0xf5c842),
            accent_b: hex_rgb(0x38d6c4),
            motif: 5,
            angle: 0.8,
        };
    }

    // Deterministic vibrant recipes for extra CoverGrid mosaic tiles & any other demo key.
    let palettes: [(u32, u32, u32, u32); 12] = [
        (0x1b1538, 0x5c3bd6, 0x7ef2c8, 0xf2c94c),
        (0x38121d, 0xc7384d, 0xff9f43, 0xffeaa7),
        (0x0d2622, 0x1d8a6f, 0xc9f56c, 0x6ce5f5),
        (0x2b1636, 0x9932cc, 0xff6b9d, 0x89d4ff),
        (0x101f3d, 0x2268c9, 0x5ef2ff, 0xf582ae),
        (0x301b0d, 0xb5531f, 0xf2d04e, 0x4ecdc4),
        (0x162414, 0x4c8a28, 0xd8f96c, 0xf2746b),
        (0x24132b, 0x6a43b8, 0xf287b7, 0xa8f0ff),
        (0x0f2533, 0x20799e, 0xffb36b, 0xf7f1e3),
        (0x33101e, 0xa82854, 0x6c8ef5, 0xf7d794),
        (0x1b2421, 0x3b7a68, 0xe87b64, 0xd4f781),
        (0x1f1430, 0x4c3fa8, 0xff7b54, 0x9bf6ff),
    ];
    let h = hash_str(key);
    let (a, b, c, d) = palettes[(h as usize) % palettes.len()];
    CoverRecipe {
        bg_a: hex_rgb(a),
        bg_b: hex_rgb(b),
        accent_a: hex_rgb(c),
        accent_b: hex_rgb(d),
        motif: ((h >> 8) % 6) as u8,
        angle: ((h >> 16) % 628) as f32 / 100.0,
    }
}

fn hash_str(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0., 1.);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn render_cover(key: &str) -> RgbaImage {
    let side = 256u32;
    let r = recipe_for(key);
    let (sa, ca) = r.angle.sin_cos();
    RgbaImage::from_fn(side, side, |px_x, px_y| {
        let x = (px_x as f32 + 0.5) / side as f32;
        let y = (px_y as f32 + 0.5) / side as f32;
        let dx = x - 0.5;
        let dy = y - 0.5;
        let rx = dx * ca - dy * sa;
        let ry = dx * sa + dy * ca;
        let grad = ((rx + 0.5) * 0.65 + (ry + 0.5) * 0.55).clamp(0., 1.);
        let mut col = lerp3(r.bg_a, r.bg_b, grad);

        match r.motif {
            // Solar eclipse + diagonal light beam
            0 => {
                let d = (x - 0.52).hypot(y - 0.44);
                let halo = smooth(1. - (d - 0.16).abs() / 0.22);
                let core = smooth(1. - d / 0.22);
                let beam = smooth(1. - ((x - 0.52) * 0.7 - (y - 0.44) * 0.7).abs() / 0.18)
                    * smooth(1. - d / 0.65);
                col = lerp3(col, r.accent_a, (halo * 0.78 + beam * 0.35).min(1.));
                col = lerp3(col, r.accent_b, core * 0.92);
                let inner_cut = smooth(1. - (x - 0.48).hypot(y - 0.41) / 0.14);
                col = lerp3(col, r.bg_a, inner_cut * 0.85);
            }
            // Flowing iridescent waves + luminous orb
            1 => {
                let wave1 = (x * TAU * 1.4 + (y * 5.0).sin() * 0.9).sin() * 0.5 + 0.5;
                let wave2 = (y * TAU * 1.8 - (x * 4.2).cos() * 0.8).cos() * 0.5 + 0.5;
                col = lerp3(col, r.accent_b, wave1 * 0.48);
                col = lerp3(col, r.accent_a, smooth((wave1 * wave2 - 0.25) / 0.55) * 0.72);
                let orb = smooth(1. - (x - 0.62).hypot(y - 0.36) / 0.24);
                col = lerp3(col, r.accent_a, orb * 0.65);
            }
            // Horizon dusk + concentric vinyl arcs + warm sun
            2 => {
                let sun = smooth(1. - (x - 0.5).hypot(y - 0.38) / 0.26);
                col = lerp3(col, r.accent_b, sun * 0.95);
                let horizon = smooth((y - 0.54 + 0.05 * (x * PI * 2.5).sin()) / 0.04);
                col = lerp3(col, r.bg_a, horizon * 0.72);
                let ridge = smooth((y - 0.66 - 0.08 * (x * PI * 3.0).cos()) / 0.03);
                col = lerp3(col, r.accent_a, ridge * 0.55);
                let ring = smooth(1. - ((x - 0.5).hypot(y - 0.5) - 0.36).abs() / 0.025);
                col = lerp3(col, r.accent_b, ring * 0.65);
            }
            // Bauhaus botanical arches
            3 => {
                let arch1 = smooth(1. - ((x - 0.35).hypot(y - 0.62) - 0.28).abs() / 0.09);
                let arch2 = smooth(1. - ((x - 0.70).hypot(y - 0.35) - 0.22).abs() / 0.08);
                let disc = smooth(1. - (x - 0.68).hypot(y - 0.66) / 0.20);
                col = lerp3(col, r.accent_a, arch1 * 0.85);
                col = lerp3(col, r.accent_b, arch2 * 0.80);
                col = lerp3(col, r.accent_a, disc * 0.75);
            }
            // Geometric prism & split stripes
            4 => {
                let diamond = (dx.abs() + dy.abs()) * 1.4;
                let outer = smooth(1. - (diamond - 0.45).abs() / 0.09);
                let inner = smooth(1. - diamond / 0.34);
                let stripes = ((rx * 18.0).sin() * 0.5 + 0.5) * smooth(1. - diamond / 0.65);
                col = lerp3(col, r.accent_a, outer * 0.85 + stripes * 0.22);
                col = lerp3(col, r.accent_b, inner * 0.82);
            }
            // Concentric carnival ripple rings + spotlight
            _ => {
                let d = dx.hypot(dy);
                let rings = (d * TAU * 4.5).cos() * 0.5 + 0.5;
                let mask = smooth(1. - d / 0.52);
                col = lerp3(col, r.accent_a, rings * mask * 0.72);
                let crescent = smooth(1. - (x - 0.44).hypot(y - 0.44) / 0.20)
                    * (1. - smooth(1. - (x - 0.53).hypot(y - 0.40) / 0.17));
                col = lerp3(col, r.accent_b, crescent * 0.92);
            }
        }

        // Subtle vignette and fine tactile grain so covers feel printed, not plastic.
        let vig = 1. - smooth((dx.hypot(dy) - 0.42) / 0.45) * 0.24;
        let grain = (((px_x.wrapping_mul(37) ^ px_y.wrapping_mul(91)) % 9) as f32 - 4.) * 1.3;
        Rgba([
            byte(col[2] * vig + grain),
            byte(col[1] * vig + grain),
            byte(col[0] * vig + grain),
            255,
        ])
    })
}

fn render_avatar(key: &str) -> RgbaImage {
    let side = 256u32;
    let (bg_a, bg_b, rim, glow) = if key.contains("Cerati") {
        (hex_rgb(0x0f1942), hex_rgb(0x4652d4), hex_rgb(0x7ef2ff), hex_rgb(0xb8a3ff))
    } else if key.contains("Mató") {
        (hex_rgb(0x2a1026), hex_rgb(0xa83254), hex_rgb(0xffa96b), hex_rgb(0x8e95f7))
    } else if key.contains("Larregui") {
        (hex_rgb(0x0c242e), hex_rgb(0x26828e), hex_rgb(0xe87be0), hex_rgb(0x82f5e6))
    } else if key.contains("Amarante") {
        (hex_rgb(0x2b170e), hex_rgb(0x9e4b28), hex_rgb(0xf7d070), hex_rgb(0x6cd4a5))
    } else {
        (hex_rgb(0x16241c), hex_rgb(0x3a7d5e), hex_rgb(0xf2c94c), hex_rgb(0x8e95f7))
    };

    RgbaImage::from_fn(side, side, |px_x, px_y| {
        let x = (px_x as f32 + 0.5) / side as f32;
        let y = (px_y as f32 + 0.5) / side as f32;

        // Studio backdrop with warm/cool split spotlight.
        let mut col = lerp3(bg_a, bg_b, (0.75 * x + 0.45 * (1. - y)).clamp(0., 1.));
        let spotlight = smooth(1. - (x - 0.52).hypot(y - 0.36) / 0.48);
        col = lerp3(col, glow, spotlight * 0.55);

        // Stylized backlit portrait silhouette (head + shoulders) with rim light.
        let head_d = ((x - 0.50) / 0.175).hypot((y - 0.38) / 0.205);
        let head = smooth((1.03 - head_d) / 0.06);
        let head_rim = smooth(1. - (head_d - 0.96).abs() / 0.14) * smooth((x - 0.42) / 0.35);

        let sh_d = ((x - 0.50) / 0.38).hypot((y - 0.88) / 0.32);
        let shoulders = smooth((1.02 - sh_d) / 0.05);
        let sh_rim = smooth(1. - (sh_d - 0.97).abs() / 0.12) * smooth((0.68 - y) / 0.25);

        let figure = head.max(shoulders);
        let dark_fig = lerp3(bg_a, [18., 16., 28.], 0.72);
        let lit_fig = lerp3(dark_fig, rim, (head_rim * 0.85 + sh_rim * 0.65).min(1.));
        col = lerp3(col, lit_fig, figure);

        // Soft studio rim bloom around silhouette.
        let aura = smooth(1. - (head_d - 1.12).abs() / 0.36) * (1. - figure);
        col = lerp3(col, rim, aura * 0.42);

        let grain = (((px_x.wrapping_mul(41) ^ px_y.wrapping_mul(83)) % 7) as f32 - 3.) * 1.2;
        Rgba([
            byte(col[2] + grain),
            byte(col[1] + grain),
            byte(col[0] + grain),
            255,
        ])
    })
}

/// Exact TradingCard multi-layer CSS gradient from `bundle.css:249-256`.
fn render_trading_card_bg(back: bool) -> RgbaImage {
    let (w, h) = (162u32, 228u32);
    let sky = hex_rgb(0x89b6ed);
    let periwinkle = hex_rgb(0x646fbd);
    let indigo = hex_rgb(0x362286);
    let violet = hex_rgb(0x5b48c3);
    let gold = hex_rgb(0xe9c572);
    let mint = hex_rgb(0xd0e5d1);
    let teal = hex_rgb(0x5e9281);
    let back_green = hex_rgb(0x8ab669);

    let over = |base: [f32; 3], top: [f32; 3], a: f32| -> [f32; 3] { lerp3(base, top, a.clamp(0., 1.)) };

    RgbaImage::from_fn(w, h, |px_x, px_y| {
        // Coordinates in reference 325 x 455 card space.
        let x = (px_x as f32 + 0.5) / w as f32 * 325.0;
        let y = (px_y as f32 + 0.5) / h as f32 * 455.0;
        let yf = y / 455.0;

        let mut col = if back {
            // linear-gradient(to bottom, periwinkle 0%, indigo 45%, violet 100%)
            if yf < 0.45 {
                lerp3(periwinkle, indigo, yf / 0.45)
            } else {
                lerp3(indigo, violet, (yf - 0.45) / 0.55)
            }
        } else {
            // linear-gradient(to bottom, sky 0..26%, periwinkle 44%, indigo 60..78%, violet 100%)
            if yf <= 0.26 {
                sky
            } else if yf <= 0.44 {
                lerp3(sky, periwinkle, (yf - 0.26) / 0.18)
            } else if yf <= 0.60 {
                lerp3(periwinkle, indigo, (yf - 0.44) / 0.16)
            } else if yf <= 0.78 {
                indigo
            } else {
                lerp3(indigo, violet, (yf - 0.78) / 0.22)
            }
        };

        let radial = |cx: f32, cy: f32, rx: f32, ry: f32| -> f32 {
            let d = ((x - cx) / rx).hypot((y - cy) / ry);
            (1.0 - d).clamp(0., 1.)
        };

        if back {
            // radial-gradient(170px 130px at 0% 100%, #8ab669, transparent 100%)
            col = over(col, back_green, radial(0., 455., 170., 130.));
        } else {
            // Bottom-to-top stacking matching CSS background order (last is bottom, first is top):
            // 1. radial(200x150 at 92% 4%, mint)
            col = over(col, mint, radial(325. * 0.92, 455. * 0.04, 200., 150.));
            // 2. radial(230x190 at 22% 0%, gold)
            col = over(col, gold, radial(325. * 0.22, 0., 230., 190.));
            // 3. radial(260x150 at 40% 88%, violet)
            col = over(col, violet, radial(325. * 0.40, 455. * 0.88, 260., 150.));
            // 4. radial(150x120 at 100% 100%, teal)
            col = over(col, teal, radial(325., 455., 150., 120.));
        }

        Rgba([byte(col[2]), byte(col[1]), byte(col[0]), 255])
    })
}

fn render_chrome_ring(side: u32) -> RgbaImage {
    let stops: [(f32, [f32; 3]); 5] = [
        (0.00, hex_rgb(0xf9f8f6)),
        (0.25, hex_rgb(0x3b3c3d)),
        (0.50, hex_rgb(0xf9f8f6)),
        (0.75, hex_rgb(0x7e726c)),
        (1.00, hex_rgb(0xf9f8f6)),
    ];
    let inner_r = 1.0 - (3.5 * 2.0 / 225.0);
    RgbaImage::from_fn(side, side, |px_x, px_y| {
        let x = (px_x as f32 + 0.5) / side as f32 * 2.0 - 1.0;
        let y = (px_y as f32 + 0.5) / side as f32 * 2.0 - 1.0;
        let r = x.hypot(y);
        let aa = 1.2 / side as f32;
        let outer = smooth((1.0 - r) / aa);
        let inner = smooth((r - inner_r) / aa);
        let alpha = (outer * inner).clamp(0., 1.);
        if alpha <= 0.001 {
            return Rgba([0, 0, 0, 0]);
        }
        // Conic angle starting from 12 o'clock clockwise (CSS `from 0deg`).
        let mut frac = (x.atan2(-y) / TAU).rem_euclid(1.0);
        frac = frac.clamp(0., 1.);
        let mut col = stops[0].1;
        for pair in stops.windows(2) {
            if frac >= pair[0].0 && frac <= pair[1].0 {
                let t = (frac - pair[0].0) / (pair[1].0 - pair[0].0);
                col = lerp3(pair[0].1, pair[1].1, t);
                break;
            }
        }
        Rgba([
            byte(col[2]),
            byte(col[1]),
            byte(col[0]),
            byte(alpha * 255.),
        ])
    })
}

fn render_chromatic_ring(side: u32) -> RgbaImage {
    let stops: [(f32, [f32; 3], f32); 7] = [
        (0.815, hex_rgb(0xbae4ed), 0.0),
        (0.830, hex_rgb(0xbae4ed), 1.0),
        (0.860, hex_rgb(0x39c9c4), 1.0),
        (0.910, hex_rgb(0x9491f6), 1.0),
        (0.950, hex_rgb(0xb6528b), 1.0),
        (0.975, hex_rgb(0xc44862), 0.9),
        (1.000, hex_rgb(0xc44862), 0.0),
    ];
    RgbaImage::from_fn(side, side, |px_x, px_y| {
        let x = (px_x as f32 + 0.5) / side as f32 * 2.0 - 1.0;
        let y = (px_y as f32 + 0.5) / side as f32 * 2.0 - 1.0;
        let r = x.hypot(y);
        if r <= 0.815 || r >= 1.0 {
            return Rgba([0, 0, 0, 0]);
        }
        let mut col = stops[0].1;
        let mut a = 0.0;
        for pair in stops.windows(2) {
            if r >= pair[0].0 && r <= pair[1].0 {
                let t = (r - pair[0].0) / (pair[1].0 - pair[0].0);
                col = lerp3(pair[0].1, pair[1].1, t);
                a = pair[0].2 + (pair[1].2 - pair[0].2) * t;
                break;
            }
        }
        Rgba([byte(col[2]), byte(col[1]), byte(col[0]), byte(a * 255.)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_covers_are_colorful_opaque_and_distinct() {
        let a = render_cover("demo:track:brillas");
        let b = render_cover("demo:track:puente");
        assert_eq!(a.dimensions(), (256, 256));
        assert_ne!(a.as_raw(), b.as_raw());
        assert!(a.pixels().all(|p| p[3] == 255));
        assert!(a.pixels().any(|p| p[0].abs_diff(p[2]) > 40));
    }

    #[test]
    fn trading_card_gradients_and_rings_have_expected_dimensions() {
        let front = render_trading_card_bg(false);
        let back = render_trading_card_bg(true);
        assert_eq!(front.dimensions(), (162, 228));
        assert_ne!(front.as_raw(), back.as_raw());
        let ring = render_chrome_ring(256);
        assert_eq!(ring.get_pixel(128, 128)[3], 0);
        assert!(ring.get_pixel(128, 2)[3] > 200);
    }
}
