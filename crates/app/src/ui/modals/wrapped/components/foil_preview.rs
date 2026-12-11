//! Sleeve aspect proportions (353 × 524 = 87.8% of 402 pt) shared between the foil generator
//! and the Artist Card Pack.

use gpui_kit::{size, Pixels, Size};

pub(in crate::ui::modals::wrapped) fn dimensions(width: Pixels, height: Pixels) -> Size<Pixels> {
    let aspect = 524. / 353.;
    let width = (width * 0.88).min(height * (0.62 / aspect));
    size(width, width * aspect)
}
