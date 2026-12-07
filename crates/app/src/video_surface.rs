//! Video playback surface bridging `surco_engine::clip::Screen` RGBA frames into GPUI `RenderImage`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{RenderImage, Window};
use image::{Frame, RgbaImage};
use smallvec::smallvec;
use surco_engine::clip::{Fit, Screen, Showing};
use surco_engine::state::{Page, State};
use surco_engine::{SurfaceFrame, Wake};

const ACTIVE_PACE: Duration = Duration::from_millis(33);
const PEEK_PACE: Duration = Duration::from_millis(125);

#[derive(Default)]
pub struct VideoSurface {
    screen: Option<Screen>,
    frame: Option<Arc<RenderImage>>,
    backdrop: Option<Arc<RenderImage>>,
    painted_frame: Option<Arc<RenderImage>>,
    painted_backdrop: Option<Arc<RenderImage>>,
}

impl VideoSurface {
    /// Synchronizes video decoding with engine playback state and latches any newly decoded
    /// foreground or backdrop frames. Returns `true` when a new frame was latched.
    pub fn sync(&mut self, state: &State, wake: &Wake) -> bool {
        let Some((key, footage, showing)) = state.screening() else {
            let had_any = self.screen.is_some() || self.frame.is_some() || self.backdrop.is_some();
            self.screen = None;
            self.frame = None;
            self.backdrop = None;
            return had_any;
        };

        let fit = if state.mobile && state.page == Page::Playing && showing != Showing::Large {
            Fit::Cover {
                width: 288.,
                height: 512.,
            }
        } else {
            fit_for(showing, state.right_width)
        };
        let pace = if showing != Showing::Large && state.peeks() {
            PEEK_PACE
        } else {
            ACTIVE_PACE
        };

        if self.screen.as_ref().is_none_or(|s| s.key != key) {
            let wake_cb = wake.clone();
            self.frame = None;
            self.backdrop = None;
            self.screen = Some(Screen::start(
                key,
                footage.clone(),
                showing,
                fit,
                move || {
                    (wake_cb)();
                },
            ));
        }

        let mut latched = false;
        if let Some(screen) = &self.screen {
            let position = state.playhead_ms(Instant::now()) as f64 / 1000.0;
            screen.follow(state.player.playing, position, fit, pace);
            if let Some(raw) = screen.take() {
                if let Some(rendered) = surface_to_render_image(&raw) {
                    self.frame = Some(rendered);
                    latched = true;
                }
            }
            if let Some(raw) = screen.take_backdrop() {
                if let Some(rendered) = surface_to_render_image(&raw) {
                    self.backdrop = Some(rendered);
                    latched = true;
                }
            }
        }
        latched
    }

    pub fn frame(&self) -> Option<Arc<RenderImage>> {
        self.frame.clone()
    }

    pub fn backdrop(&self) -> Option<Arc<RenderImage>> {
        self.backdrop.clone()
    }

    pub fn prepare_draw(&mut self, window: &mut Window) {
        retire_image(&mut self.painted_frame, &self.frame, window);
        retire_image(&mut self.painted_backdrop, &self.backdrop, window);
    }
}

fn retire_image(
    painted: &mut Option<Arc<RenderImage>>,
    next: &Option<Arc<RenderImage>>,
    window: &mut Window,
) {
    if painted
        .as_ref()
        .zip(next.as_ref())
        .is_some_and(|(left, right)| Arc::ptr_eq(left, right))
    {
        return;
    }
    // Streamed images have a fresh atlas key for each frame. Release the last drawn image.
    if let Some(previous) = std::mem::replace(painted, next.clone()) {
        let _ = window.drop_image(previous);
    }
}

fn fit_for(showing: Showing, panel_width: f32) -> Fit {
    match showing {
        Showing::Loop | Showing::Small => {
            let side = (panel_width - 24.0).clamp(180.0, 320.0);
            Fit::Cover {
                width: side,
                height: side,
            }
        }
        Showing::Large => Fit::Whole {
            width: 960.0,
            room: (1280.0, 720.0),
        },
    }
}

/// Converts a straight-RGBA `SurfaceFrame` into a BGRA GPUI `RenderImage`.
/// GPUI's `RenderImage` reads `image::Frame` pixel buffers in BGRA byte order.
pub fn surface_to_render_image(frame: &SurfaceFrame) -> Option<Arc<RenderImage>> {
    let [width, height] = frame.size();
    let width = u32::try_from(width).ok()?;
    let height = u32::try_from(height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let rgba = frame.rgba();
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }
    let mut bgra = Vec::with_capacity(expected);
    for px in rgba.chunks_exact(4) {
        bgra.push(px[2]); // B
        bgra.push(px[1]); // G
        bgra.push(px[0]); // R
        bgra.push(px[3]); // A
    }
    let buffer = RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use surco_engine::noop_wake;

    #[test]
    fn converts_rgba_surface_frame_to_bgra_render_image() {
        let raw = SurfaceFrame::from_rgba([2, 1], &[10, 20, 30, 255, 200, 150, 100, 128], 1.0)
            .expect("valid surface frame");
        let rendered = surface_to_render_image(&raw).expect("converted render image");
        let size = rendered.size(0);
        assert_eq!(size.width.0, 2);
        assert_eq!(size.height.0, 1);
        let bytes = rendered.as_bytes(0).expect("frame bytes");
        assert_eq!(&bytes[0..4], &[30, 20, 10, 255]);
        assert_eq!(&bytes[4..8], &[100, 150, 200, 128]);
    }

    #[test]
    fn sync_clears_state_when_no_footage_is_screening() {
        let mut surface = VideoSurface::default();
        let state = State::default();
        assert!(!surface.sync(&state, &noop_wake()));
        assert!(surface.frame().is_none());
        assert!(surface.backdrop().is_none());
    }
}
