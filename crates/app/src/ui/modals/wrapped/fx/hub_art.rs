use std::sync::{Arc, OnceLock};

use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use smallvec::smallvec;

use super::{
    raster::{Raster, RasterSize},
    FieldKind, RampTheme, ThermalSpec,
};

#[derive(Clone, Copy)]
pub(in crate::ui::modals::wrapped) enum HubArt {
    Cover,
    Lime,
    Coral,
    Lavender,
    Warp,
}

impl HubArt {
    pub(in crate::ui::modals::wrapped) fn image(self) -> Arc<RenderImage> {
        use FieldKind as Field;
        use RampTheme as Ramp;

        static COVER: OnceLock<Arc<RenderImage>> = OnceLock::new();
        static LIME: OnceLock<Arc<RenderImage>> = OnceLock::new();
        static CORAL: OnceLock<Arc<RenderImage>> = OnceLock::new();
        static LAVENDER: OnceLock<Arc<RenderImage>> = OnceLock::new();
        static WARP: OnceLock<Arc<RenderImage>> = OnceLock::new();
        let (cache, field, theme, time, size) = match self {
            Self::Cover => (&COVER, Field::Blobs, Ramp::Lilac, 1.6, (1260, 540)),
            Self::Lime => (&LIME, Field::Blobs, Ramp::Lime, 0.7, (576, 480)),
            Self::Coral => (&CORAL, Field::Rings, Ramp::Coral, 1.2, (576, 480)),
            Self::Lavender => (&LAVENDER, Field::Arcs, Ramp::Lilac, 2.8, (576, 480)),
            Self::Warp => (&WARP, Field::RadialWarp, Ramp::Lilac, 2.0, (576, 480)),
        };
        Arc::clone(cache.get_or_init(|| {
            let (width, height) = size;
            let mut raster = Raster::default();
            ThermalSpec::new(field, theme, 90, false).paint(
                RasterSize { width, height },
                time,
                &mut raster,
            );
            let pixels = RgbaImage::from_fn(width, height, |x, y| {
                image::Rgba(raster.bgra[(y * width + x) as usize])
            });
            Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]))
        }))
    }
}
