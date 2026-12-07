//! Sleeve aspect proportions shared between the foil generator and the Artist Card Pack.

use gpui_kit::{size, Pixels, Size};

pub(in crate::ui::modals::wrapped) fn dimensions(width: Pixels, height: Pixels) -> Size<Pixels> {
    let width = (width * 0.868).min(height * (0.607 / 1.52));
    size(width, width * 1.52)
}
