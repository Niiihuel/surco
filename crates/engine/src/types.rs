//! Toolkit-agnostic UI value types shared between `surco-engine` and any UI frontend
//! (GPUI desktop now, native mobile + FFI in Phase 2).

use std::sync::Arc;

use base64::Engine as _;

/// Collapsed left library rail width in logical pixels.
pub const SIDE_RAIL_WIDTH: f32 = 72.0;

/// Default UI transition duration in milliseconds.
pub const MOTION_MOVE_MS: u64 = 220;

/// Straight sRGBA color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn to_rgba_u32(self) -> u32 {
        ((u32::from(self.r)) << 24)
            | ((u32::from(self.g)) << 16)
            | ((u32::from(self.b)) << 8)
            | u32::from(self.a)
    }

    pub fn to_rgb_u32(self) -> u32 {
        ((u32::from(self.r)) << 16) | ((u32::from(self.g)) << 8) | u32::from(self.b)
    }
}

/// 2D point in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Encoded image format for artwork, avatars, QR codes, and crop sources.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RasterImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
}

/// Decoded-metadata + raw encoded image bytes shared across frontends without UI toolkit coupling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterImage {
    pub digest: String,
    pub format: RasterImageFormat,
    pub len: u32,
    pub bytes: Arc<[u8]>,
    pub alt: String,
}

impl RasterImage {
    /// Constructs a `RasterImage` from raw encoded bytes.
    pub fn from_bytes(
        digest: String,
        format: RasterImageFormat,
        bytes: impl Into<Arc<[u8]>>,
        alt: impl Into<String>,
    ) -> Option<Self> {
        let bytes: Arc<[u8]> = bytes.into();
        let len = u32::try_from(bytes.len()).ok()?;
        if len == 0 {
            return None;
        }
        Some(Self {
            digest,
            format,
            len,
            bytes,
            alt: alt.into(),
        })
    }

    /// Compatibility constructor matching the previous base64 signature.
    pub fn new(
        digest: String,
        format: RasterImageFormat,
        len: u32,
        data_base64: Arc<str>,
        alt: impl Into<String>,
    ) -> Option<Self> {
        if len == 0 {
            return None;
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(data_base64.as_bytes())
            .ok()?;
        if decoded.is_empty() || u32::try_from(decoded.len()).ok() != Some(len) {
            return None;
        }
        let bytes: Arc<[u8]> = decoded.into();
        Some(Self {
            digest,
            format,
            len,
            bytes,
            alt: alt.into(),
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn shared_bytes(&self) -> Arc<[u8]> {
        self.bytes.clone()
    }
}

/// Raw RGBA video/backdrop frame produced by `clip::Screen`.
#[derive(Clone, Debug)]
pub struct SurfaceFrame {
    size: [usize; 2],
    rgba: Arc<[u8]>,
    pixels_per_point: f32,
}

impl SurfaceFrame {
    pub fn from_rgba(size: [usize; 2], rgba: &[u8], pixels_per_point: f32) -> Option<Self> {
        let expected = size[0].checked_mul(size[1])?.checked_mul(4)?;
        if expected == 0
            || rgba.len() != expected
            || !pixels_per_point.is_finite()
            || pixels_per_point <= 0.0
        {
            return None;
        }
        Some(Self {
            size,
            rgba: Arc::from(rgba),
            pixels_per_point,
        })
    }

    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    pub fn pixels_per_point(&self) -> f32 {
        self.pixels_per_point
    }
}

/// Track table sort order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSort {
    pub key: String,
    pub descending: bool,
}

impl TableSort {
    pub fn toggled(current: Option<Self>, key: &str) -> Option<Self> {
        match current {
            Some(sort) if sort.key == key && !sort.descending => Some(Self {
                key: sort.key,
                descending: true,
            }),
            Some(sort) if sort.key == key => None,
            _ => Some(Self {
                key: key.to_owned(),
                descending: false,
            }),
        }
    }
}

/// Frontend-agnostic user interaction dispatched into `State::update`.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    Clicked {
        id: String,
    },
    InputChanged {
        id: String,
        value: String,
    },
    Submitted {
        id: String,
        value: String,
    },
    CopyRequested {
        text: String,
    },
    PasteRequested {
        id: String,
    },
    AreaSliderChanged {
        id: String,
        x: f32,
        y: f32,
        committed: bool,
    },
    SliderChanged {
        id: String,
        fraction: f32,
        committed: bool,
    },
    DragStarted {
        id: String,
        position: Point,
    },
    DragMoved {
        id: String,
        position: Point,
        over: Option<String>,
    },
    Dropped {
        id: String,
        position: Point,
        target: Option<String>,
    },
    DragCancelled {
        id: String,
    },
}

/// Callback used by the backend/video worker threads to wake the active UI loop.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// No-op wake callback for headless/tests.
pub fn noop_wake() -> Wake {
    Arc::new(|| {})
}
