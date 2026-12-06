use std::sync::{Arc, OnceLock};

use gpui_kit::{prelude::*, *};

use crate::theme::read_local_encore;

pub(super) static GENRES: [Genre; 12] = [
    Genre::new("Rock", "rock", 0xE91429, "rock"),
    Genre::new("Pop", "pop", 0x148A08, "pop"),
    Genre::new("Electronic", "electronic", 0x0D72EC, "electronic"),
    Genre::new("Hip-Hop", "hip hop", 0xBC5900, "hip-hop"),
    Genre::new("Jazz", "jazz", 0x477D95, "jazz"),
    Genre::new("Indie", "indie", 0xE91429, "indie"),
    Genre::new("Classical", "classical", 0x7D4B32, "classical"),
    Genre::new("Lo-Fi", "lofi", 0x503750, "lofi"),
    Genre::new("Latin", "latin", 0xE1118C, "latin"),
    Genre::new("Metal", "metal", 0x767676, "metal"),
    Genre::new("Folk", "folk", 0x006450, "folk"),
    Genre::new("Soul & R&B", "r&b soul", 0xDC148C, "soul-rnb"),
];

pub(super) struct Genre {
    pub label: &'static str,
    pub query: &'static str,
    pub color: u32,
    cover_key: &'static str,
    artwork: OnceLock<Option<Arc<Image>>>,
}

impl Genre {
    const fn new(
        label: &'static str,
        query: &'static str,
        color: u32,
        cover_key: &'static str,
    ) -> Self {
        Self {
            label,
            query,
            color,
            cover_key,
            artwork: OnceLock::new(),
        }
    }

    pub fn cover(&self, side: f32) -> Option<Img> {
        let artwork = self.artwork.get_or_init(|| {
            let bytes = read_local_encore(&format!("genre-{}.jpg", self.cover_key), 1024 * 1024)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(1536);
            limits.max_image_height = Some(1536);
            let mut reader = image::ImageReader::with_format(
                std::io::Cursor::new(&bytes),
                image::ImageFormat::Jpeg,
            );
            reader.limits(limits);
            let (width, height) = reader.into_dimensions().ok()?;
            if width == 0 || width != height || width > 1536 || !bytes.ends_with(b"\xff\xd9") {
                return None;
            }
            Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
        });
        artwork.as_ref().map(|artwork| {
            img(artwork.clone())
                .size(px(side))
                .object_fit(ObjectFit::Cover)
                .rounded(px(4.))
        })
    }
}
