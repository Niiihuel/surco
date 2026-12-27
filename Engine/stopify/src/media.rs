//! What the audio and the videos of every platform have in common.

/// The middle of each band of the equalizer, in hertz.
pub const BANDS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// How far a band goes up or down, in decibels.
pub const MOST_GAIN: f32 = 12.0;
/// Pictures per second of a [`Clip`].
pub const RATE: u32 = 24;
/// Ten seconds: longer ones are cut there.
pub const MOST_FRAMES: usize = RATE as usize * 10;

/// The pictures of one loop, as JPEG.
#[derive(Debug)]
pub struct Clip {
    pub frames: Vec<Vec<u8>>,
}
