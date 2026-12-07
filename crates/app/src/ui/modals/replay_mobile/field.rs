//! Low-resolution spectral fields. The GPU upscales the cached, softly shaded frames.

use std::{
    f32::consts::TAU,
    sync::{Arc, OnceLock},
};

use image::{Delay, Frame, Rgba, RgbaImage};
use smallvec::SmallVec;

use super::*;

const WIDTH: u32 = 96;
const HEIGHT: u32 = 208;
const FRAMES: usize = 108;
const FRAME_MS: u32 = 50;
const GROUND: u32 = 0x100f17;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Arcs,
    Rings,
    Waves,
    Fan,
    Portal,
}

impl Field {
    const fn index(self) -> usize {
        match self {
            Self::Arcs => 0,
            Self::Rings => 1,
            Self::Waves => 2,
            Self::Fan => 3,
            Self::Portal => 4,
        }
    }

    const fn stops(self) -> [u32; 9] {
        match self {
            Self::Arcs | Self::Rings => [
                GROUND, 0x211b3d, 0x433498, 0x6b68de, 0x4768bb, 0x459e89, 0x7bb344, 0xc1e9b4,
                0xffd58a,
            ],
            Self::Waves | Self::Portal => [
                GROUND, 0x221d48, 0x3d329c, 0x614ec2, 0x5285a3, 0x419f7b, 0x6cb13f, 0xb7eedc,
                0xf5cc70,
            ],
            Self::Fan => [
                GROUND, 0x281d3c, 0x5444a3, 0x7065c9, 0x7660c9, 0x3c8d95, 0x4caf78, 0xaadac5,
                0xffd19b,
            ],
        }
    }

    fn sample(self, x: f32, y: f32, phase: f32) -> f32 {
        match self {
            Self::Rings => {
                let top = y + 0.155 * (x + 0.20).powi(2);
                let bottom = 1. - y + 0.22 * (x - 0.57).powi(2);
                let swell = 0.026 * phase.sin();
                band(top - 0.135 - swell, 0.101, 0.94)
                    .max(band(bottom - 0.122 + swell, 0.122, 1.))
                    .max(band(top - 0.26 - swell, 0.065, 0.45))
            }
            Self::Waves => {
                let top = y + 0.47 * x + 0.058 * (7. * x + phase).sin();
                let bottom = 1. - y - 0.50 * x + 0.058 * (8. * x - phase).sin();
                let top_width = 0.095 + 0.022 * (5. * x - phase).cos();
                let bottom_width = 0.100 + 0.022 * (4. * x + phase).cos();
                band(top - 0.12, top_width, 1.).max(band(bottom - 0.095, bottom_width, 0.96))
            }
            Self::Fan => {
                let lift = smooth((y - 0.67 + 0.12 * x) * 3.7);
                let beam = 0.5 + 0.5 * (TAU * (3.6 * x + 2.8 * y) - phase).cos();
                (lift * (0.16 + 0.91 * beam.powf(2.2))).clamp(0., 1.)
            }
            Self::Portal => {
                let height_in_widths = HEIGHT as f32 / WIDTH as f32;
                let radius = 0.325;
                let center = 0.5 + 0.018 * phase.sin();
                let end = ((y - center).abs() * height_in_widths - 0.43).max(0.);
                let distance = (x * x + end * end).sqrt() - radius;
                let glow = 0.86 + 0.14 * (phase - y * TAU).cos();
                // One tight highlight at the lip and a soft shoulder outside the aperture.
                band(distance - 0.005, 0.013, 0.67)
                    .max(band(distance - 0.107, 0.105, glow) * smooth(distance * 32.))
            }
            Self::Arcs => {
                let edge = (y - 0.5).abs();
                let curved = edge + 0.25 * x * x;
                let envelope = smooth((edge - 0.22) * 4.);
                let wave = 0.5 + 0.5 * (TAU * curved / 0.125 - phase).cos();
                (0.19 + 0.68 * wave.powi(2)) * envelope
            }
        }
    }
}

struct Texture {
    still: Arc<RenderImage>,
    playing: bool,
    animated: Option<Arc<RenderImage>>,
}

static STILLS: [OnceLock<Arc<RenderImage>>; 5] = [const { OnceLock::new() }; 5];
static LOOPS: [OnceLock<Arc<RenderImage>>; 5] = [const { OnceLock::new() }; 5];

/// Render a sharp-edged field that can be clipped by its enclosing poster.
pub(super) fn view(
    scope: &'static str,
    field: Field,
    play: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Stateful<Img> {
    let slot = field.index();
    let state = window.use_keyed_state((SharedString::from(scope), slot), cx, |_, _| Texture {
        still: STILLS[slot]
            .get_or_init(|| {
                Arc::new(RenderImage::new(SmallVec::from_buf([frame(
                    field,
                    FRAMES / 6,
                )])))
            })
            .clone(),
        playing: false,
        animated: None,
    });
    let (playing, pending) = {
        let value = state.read(cx);
        let image = if play {
            value.animated.as_ref().unwrap_or(&value.still)
        } else {
            &value.still
        };
        (image.clone(), play && !value.playing)
    };
    if pending {
        state.update(cx, |value, _| value.playing = true);
        let weak = state.downgrade();
        cx.spawn(async move |app, cx| {
            let image = cx
                .background_executor()
                .spawn(async move {
                    LOOPS[slot]
                        .get_or_init(|| {
                            let frames: SmallVec<[Frame; 1]> =
                                (0..FRAMES).map(|i| frame(field, i)).collect();
                            Arc::new(RenderImage::new(frames))
                        })
                        .clone()
                })
                .await;
            let _ = app.update(cx, |_, cx| {
                let _ = weak.update(cx, |state, _| state.animated = Some(image));
                cx.notify();
            });
        })
        .detach();
    }
    img(playing)
        .id((SharedString::from(scope), slot))
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Fill)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn band(distance: f32, width: f32, strength: f32) -> f32 {
    let offset = distance / width;
    (-2.4 * offset * offset).exp() * strength
}

fn frame(field: Field, index: usize) -> Frame {
    let stops = field
        .stops()
        .map(|color| [(color >> 16) as u8, (color >> 8) as u8, color as u8]);
    let lut: [[u8; 3]; 256] = std::array::from_fn(|i| {
        let location = i as f32 * 8. / 255.;
        let left = (location as usize).min(stops.len() - 2);
        std::array::from_fn(|c| {
            motion::mix(
                f32::from(stops[left][c]),
                f32::from(stops[left + 1][c]),
                location - left as f32,
            ) as u8
        })
    });
    let index = index % FRAMES;
    let phase = TAU * index as f32 / FRAMES as f32;
    let mut noise = 761_223 ^ (index as u32 / 2).wrapping_mul(46_853);
    let pixels = RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let heat = field.sample(
            (x as f32 + 0.5) / WIDTH as f32 - 0.5,
            (y as f32 + 0.5) / HEIGHT as f32,
            phase,
        );
        let [r, g, b] = lut[(heat.clamp(0., 1.) * 255.) as usize];
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let grain = (noise % 9) as i16 - 4;
        let shade = |channel| (i16::from(channel) + grain).clamp(0, 255) as u8;
        Rgba([shade(b), shade(g), shade(r), 255])
    });
    Frame::from_parts(pixels, 0, 0, Delay::from_numer_denom_ms(FRAME_MS, 1))
}

#[cfg(test)]
mod tests {
    use super::{frame, Field, FRAMES, HEIGHT, WIDTH};

    #[test]
    fn the_fields_loop_and_each_has_its_own_geometry() {
        for field in [
            Field::Arcs,
            Field::Rings,
            Field::Waves,
            Field::Fan,
            Field::Portal,
        ] {
            let start = frame(field, 0);
            assert_eq!(start.buffer().dimensions(), (WIDTH, HEIGHT));
            assert_eq!(start.buffer(), frame(field, FRAMES).buffer());
            assert_ne!(start.buffer(), frame(field, FRAMES / 3).buffer());
        }
        assert_ne!(
            frame(Field::Fan, 0).buffer(),
            frame(Field::Portal, 0).buffer()
        );
    }
}
