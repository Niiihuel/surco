//! Scheduling, backpressure and atlas ownership for procedural textures.

use std::{
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use gpui_kit::{Context, Pixels, RenderImage, Size, Window};
use image::{Frame, RgbaImage};
use smallvec::smallvec;

use super::{
    foil::{self, Tilt},
    raster::{Raster, RasterSize},
    ThermalSpec,
};
use crate::ui::modals::wrapped::story::WrappedStory;

const TARGET_INTERVAL: Duration = Duration::from_millis(33);
// Borrow a bounded CPU workspace across stories. Neither reopening Wrapped nor moving the
// job to another worker requires new scalar, diffusion or BGRA scratch allocations.
static WORKSPACE: LazyLock<Mutex<Raster>> = LazyLock::new(|| Mutex::new(Raster::default()));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui::modals::wrapped) enum Effect {
    Thermal(ThermalSpec),
    Foil,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Surface {
    effect: Effect,
    size: RasterSize,
}

/// A single current drawable. Retiring a drawable always releases its atlas entry, including
/// when changing slides, hiding the window, or unmounting the story.
struct Slot<T>(Option<T>);

impl<T> Slot<T> {
    fn swap(&mut self, next: Option<T>, retire: impl FnOnce(T)) {
        if let Some(previous) = std::mem::replace(&mut self.0, next) {
            retire(previous);
        }
    }
}

/// Invalidates in-flight work when the slide or visibility changes.
#[derive(Clone, Copy, Debug, Default)]
struct Revision(u64);

impl Revision {
    fn invalidate(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }

    fn accepts(self, job: Self) -> bool {
        self.0 == job.0
    }
}

pub(in crate::ui::modals::wrapped) struct Effects {
    selection: Option<Surface>,
    revision: Revision,
    current: Slot<Arc<RenderImage>>,
    in_flight: bool,
    next_frame: Option<Instant>,
    running_since: Option<Instant>,
    played: Duration,
    closed: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            selection: None,
            revision: Revision::default(),
            current: Slot(None),
            in_flight: false,
            next_frame: None,
            running_since: None,
            played: Duration::ZERO,
            closed: false,
        }
    }
}

impl Effects {
    pub(in crate::ui::modals::wrapped) fn clear(&mut self, window: &mut Window) {
        self.revision.invalidate();
        self.selection = None;
        self.next_frame = None;
        self.running_since = None;
        self.played = Duration::ZERO;
        self.current.swap(None, |image| {
            let _ = window.drop_image(image);
        });
    }

    /// The frame on screen, still owned here.
    pub(in crate::ui::modals::wrapped) fn current(&self) -> Option<Arc<RenderImage>> {
        self.current.0.clone()
    }

    /// Hands the current frame to the caller, who becomes responsible for dropping it.
    pub(in crate::ui::modals::wrapped) fn take(&mut self) -> Option<Arc<RenderImage>> {
        self.current.0.take()
    }

    pub(in crate::ui::modals::wrapped) fn unmount(&mut self, window: &mut Window) {
        self.closed = true;
        self.clear(window);
    }

    pub(in crate::ui::modals::wrapped) fn window_changed(&mut self, window: &mut Window) {
        if !window.is_visible() {
            self.current.swap(None, |image| {
                let _ = window.drop_image(image);
            });
        }
        if !window.is_visible() || !window.is_window_active() {
            if let Some(start) = self.running_since.take() {
                self.played += start.elapsed();
                self.revision.invalidate();
                self.next_frame = None;
            }
        }
    }

    pub(in crate::ui::modals::wrapped) fn draw(
        &mut self,
        selection: Option<(Effect, Size<Pixels>)>,
        motion: bool,
        tilt: Tilt,
        window: &mut Window,
        cx: &mut Context<WrappedStory>,
    ) -> Option<Arc<RenderImage>> {
        if self.closed {
            return None;
        }
        let scale = window.scale_factor();
        let selection = selection.map(|(effect, view)| Surface {
            effect,
            size: RasterSize::fit(f32::from(view.width), f32::from(view.height), scale),
        });
        if self.selection != selection {
            self.clear(window);
            self.selection = selection;
        }
        let surface = selection?;
        let frame = self.current.0.clone();
        if !window.is_visible() || (!window.is_window_active() && frame.is_some()) {
            self.window_changed(window);
            return self.current.0.clone();
        }
        let now = Instant::now();
        let began = *self.running_since.get_or_insert(now);
        if !motion && frame.is_some() {
            return frame;
        }
        if self.next_frame.is_some_and(|deadline| now < deadline) {
            window.request_animation_frame();
            return frame;
        }
        if self.in_flight {
            return frame;
        }
        self.in_flight = true;
        let elapsed = if motion {
            (self.played + now.duration_since(began)).as_secs_f32()
        } else {
            0.
        };
        let revision = self.revision;
        cx.spawn_in(window, async move |story, cx| {
            let (image, spent) = cx
                .background_executor()
                .spawn(async move {
                    let mut worker = WORKSPACE.lock().unwrap_or_else(PoisonError::into_inner);
                    let started = Instant::now();
                    match surface.effect {
                        Effect::Thermal(preset) => preset.paint(surface.size, elapsed, &mut worker),
                        Effect::Foil => foil::paint(
                            surface.size,
                            if motion { tilt } else { Tilt::default() },
                            elapsed,
                            &mut worker,
                        ),
                    }
                    // RenderImage exposes an immutable borrowed slice, with no way to reclaim or
                    // update its backing Frame. Only the image published to GPUI needs fresh bytes.
                    let image = RgbaImage::from_raw(
                        surface.size.width,
                        surface.size.height,
                        worker.bgra.as_flattened().to_vec(),
                    )
                    .map(|pixels| Arc::new(RenderImage::new(smallvec![Frame::new(pixels)])));
                    (image, started.elapsed())
                })
                .await;
            let _ = cx.update(|window, cx| {
                let _ = story.update(cx, |story, cx| {
                    let effects = &mut story.effects;
                    if effects.closed {
                        return;
                    }
                    effects.in_flight = false;
                    if effects.revision.accepts(revision)
                        && window.is_visible()
                        && (window.is_window_active() || effects.current.0.is_none())
                    {
                        if let Some(image) = image {
                            effects.current.swap(Some(image), |previous| {
                                let _ = window.drop_image(previous);
                            });
                            effects.next_frame = Some(now + TARGET_INTERVAL.max(spent * 2));
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::{Revision, Slot};

    #[test]
    fn dropping_and_replacing_frames_retires_each_old_atlas_id_exactly_once() {
        let mut slot = Slot(None);
        let mut retired = Vec::new();
        for id in 0..1_000 {
            slot.swap(Some(id), |id| retired.push(id));
            assert_eq!(slot.0, Some(id));
        }
        slot.swap(None, |id| retired.push(id));
        slot.swap(None, |id| retired.push(id));
        assert_eq!(retired, (0..1_000).collect::<Vec<_>>());
    }

    #[test]
    fn results_for_another_slide_or_before_a_pause_cannot_replace_the_current_texture() {
        let mut revision = Revision::default();
        let old_slide = revision;
        revision.invalidate();
        assert!(!revision.accepts(old_slide));
        let new_slide = revision;
        assert!(revision.accepts(new_slide));
        revision.invalidate();
        assert!(!revision.accepts(new_slide));
    }
}
