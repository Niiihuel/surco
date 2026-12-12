//! The home's Wrapped card: the `Card` arcs field, repainted from the clock while it is on screen.

use std::{
    cell::RefCell,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{canvas, Canvas, Corners, Pixels, RenderImage, Styled};
use image::{Frame, RgbaImage};
use smallvec::smallvec;

use super::{
    raster::{Raster, RasterSize},
    FieldKind, RampTheme, ThermalSpec,
};

/// The arcs drift slowly; 30 frames a second is smooth and keeps the home cheap.
const INTERVAL: Duration = Duration::from_millis(33);

struct Painted {
    size: RasterSize,
    at: Instant,
    image: Arc<RenderImage>,
}

#[derive(Default)]
struct State {
    began: Option<Instant>,
    raster: Raster,
    painted: Option<Painted>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    /// Still fields outside the story, one per spec: repainted only when their size changes.
    static STILLS: RefCell<Vec<(ThermalSpec, RasterSize, Arc<RenderImage>)>> = RefCell::default();
}

/// Fills its parent with `spec` frozen at its first frame. Costs one paint per size, then nothing.
pub(crate) fn still_art(spec: ThermalSpec, radius: Pixels) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let size = RasterSize::fit(
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
                window.scale_factor(),
            );
            let image = STILLS.with_borrow_mut(|stills| {
                let slot = stills.iter().position(|(kept, ..)| *kept == spec);
                if let Some(index) = slot.filter(|&index| stills[index].1 == size) {
                    return Some(stills[index].2.clone());
                }
                let mut raster = Raster::default();
                spec.paint(size, 0., &mut raster);
                let pixels = RgbaImage::from_raw(size.width, size.height, raster.bgra.as_flattened().to_vec())?;
                let image = Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]));
                if let Some(index) = slot {
                    let (.., old) = stills.swap_remove(index);
                    let _ = window.drop_image(old);
                }
                stills.push((spec, size, image.clone()));
                Some(image)
            });
            if let Some(image) = image {
                let _ = window.paint_image(bounds, bounds, Corners::all(radius), image, 0, false);
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Fills its parent. `motion` false holds the first frame (reduced motion).
pub(in crate::ui::modals::wrapped) fn card_art(motion: bool, radius: Pixels) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let size = RasterSize::fit(
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
                window.scale_factor(),
            );
            let now = Instant::now();
            let animate = motion && window.is_window_active();
            let image = STATE.with_borrow_mut(|state| {
                let began = *state.began.get_or_insert(now);
                let stale = state.painted.as_ref().is_none_or(|painted| {
                    painted.size != size || (animate && now - painted.at >= INTERVAL)
                });
                if stale {
                    let seconds = if motion {
                        (now - began).as_secs_f32()
                    } else {
                        0.
                    };
                    ThermalSpec::new(FieldKind::Card, RampTheme::Lilac, 100, false).paint(
                        size,
                        seconds,
                        &mut state.raster,
                    );
                    let image = RgbaImage::from_raw(
                        size.width,
                        size.height,
                        state.raster.bgra.as_flattened().to_vec(),
                    )
                    .map(|pixels| Arc::new(RenderImage::new(smallvec![Frame::new(pixels)])));
                    if let Some(image) = image {
                        let fresh = Painted {
                            size,
                            at: now,
                            image,
                        };
                        // Each frame is its own atlas entry: retire the last one.
                        if let Some(old) = state.painted.replace(fresh) {
                            let _ = window.drop_image(old.image);
                        }
                    }
                }
                state.painted.as_ref().map(|painted| painted.image.clone())
            });
            if let Some(image) = image {
                let _ = window.paint_image(bounds, bounds, Corners::all(radius), image, 0, false);
            }
            if animate {
                window.request_animation_frame();
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
