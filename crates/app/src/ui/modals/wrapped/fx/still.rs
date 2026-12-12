//! One-off field renders at an exact pixel size, for exported images.

use super::{
    raster::{Raster, RasterSize},
    ThermalSpec,
};

/// The field at exactly `width × height`, as straight RGBA bytes (the raster itself is BGRA).
pub(in crate::ui::modals::wrapped) fn field_rgba(
    spec: ThermalSpec,
    width: u32,
    height: u32,
    seconds: f32,
) -> Vec<u8> {
    let mut raster = Raster::default();
    spec.paint(RasterSize { width, height }, seconds, &mut raster);
    raster
        .bgra
        .iter()
        .flat_map(|&[b, g, r, a]| [r, g, b, a])
        .collect()
}
