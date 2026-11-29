// SPDX-License-Identifier: Apache-2.0
//
// Adapted from noFAYZ/zuno at commit 1fa9a9669e4a, src-tauri/src/equalizer.rs, licensed under
// Apache-2.0.
// Changed: the settings and the band table are public; the source reports 20 ms spans rather
// than its decoder's, which fixes rodio's resampling of it and of whatever plays next.

/*!
 * Ten-band graphic equaliser.
 *
 * A cascade of peaking biquads between the decoder and the deck.
 *
 * The settings are process-global rather than per-source. Two decks are live during a crossfade
 * and both have to sound the same, and a slider has to move the track *playing*, not the next
 * one — so a source reads shared state rather than capturing gains when it was built.
 */

use crate::meter::Meter;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use rodio::{ChannelCount, SampleRate, Source};

/// ISO octave centres. The familiar ten sliders.
pub const BAND_HZ: [f32; 10] =
    [31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0];
pub const BAND_COUNT: usize = BAND_HZ.len();

/**
 * Q for one-octave bands: `1 / (2 * sinh(ln2 / 2 * bandwidth))` with bandwidth 1.
 *
 * Wider (lower Q) and neighbouring sliders fight each other, so moving one visibly changes two;
 * narrower and a boost is a whistle rather than a tone control.
 */
const BAND_Q: f32 = std::f32::consts::SQRT_2;

/// Gains beyond this are not tone control any more, and the preamp cannot buy back the headroom.
const MAX_GAIN_DB: f32 = 12.0;

/**
 * Below this magnitude a sample is closer to silence than to signal — and closer to a
 * denormal than either.
 *
 * A recursive filter fed quiet audio rings its history down toward zero exponentially, which
 * means it eventually crosses into subnormal range and can sit there for a long stretch of a
 * fade-out or a quiet intro. x86 FPUs drop to a microcode path for subnormals that can cost an
 * order of magnitude more than a normal float op — on the real-time mixing thread, ten bands
 * deep, that is a stall a listener can hear as a stutter. Flushing below this floor costs
 * nothing audible and keeps every filter on the fast path.
 */
const DENORMAL_FLOOR: f32 = 1e-15;

#[inline]
fn flush_denormal(value: f32) -> f32 {
    if value.abs() < DENORMAL_FLOOR {
        0.0
    } else {
        value
    }
}

/// Gains in dB, each clamped to ±12 when set. `bands_db` follows `BAND_HZ`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqualizerValues {
    pub preamp_db: f32,
    pub bands_db: [f32; BAND_COUNT],
}

impl EqualizerValues {
    pub const FLAT: Self = Self { preamp_db: 0.0, bands_db: [0.0; BAND_COUNT] };

    /// Nothing to do — the filters are bypassed entirely rather than run at unity.
    fn is_flat(&self) -> bool {
        self.preamp_db == 0.0 && self.bands_db.iter().all(|gain| *gain == 0.0)
    }

    fn clamped(mut self) -> Self {
        self.preamp_db = self.preamp_db.clamp(-MAX_GAIN_DB, MAX_GAIN_DB);
        for gain in &mut self.bands_db {
            *gain = gain.clamp(-MAX_GAIN_DB, MAX_GAIN_DB);
        }
        self
    }
}

struct EqualizerState {
    /**
     * Bumped on every change.
     *
     * A live source checks this per sample — one relaxed atomic load, a few nanoseconds — and
     * only takes the lock when it actually moved. Locking per sample on the mixing thread would
     * put a mutex in the audio path, which is the one place it must not be.
     */
    generation: AtomicU64,
    values: Mutex<EqualizerValues>,
}

static EQUALIZER: EqualizerState = EqualizerState {
    generation: AtomicU64::new(0),
    values: Mutex::new(EqualizerValues::FLAT),
};

/// Applies to whatever is playing, immediately, and to every track loaded afterwards.
pub fn set_values(values: EqualizerValues) {
    if let Ok(mut guard) = EQUALIZER.values.lock() {
        *guard = values.clamped();
    }
    // Published after the write, so a source that sees the new generation sees the new values.
    EQUALIZER.generation.fetch_add(1, Ordering::Release);
}

pub fn values() -> EqualizerValues {
    EQUALIZER
        .values
        .lock()
        .map(|guard| *guard)
        .unwrap_or(EqualizerValues::FLAT)
}

/// What the equaliser does to a tone at `frequency`, in dB: the preamp plus each band's peaking
/// filter, the very ones the audio runs through at `sample_rate`. It draws the curve.
pub fn response_db(values: &EqualizerValues, frequency: f32, sample_rate: f32) -> f32 {
    let values = values.clamped();
    let omega = std::f32::consts::TAU * frequency / sample_rate;
    let bands: f32 = BAND_HZ
        .iter()
        .zip(values.bands_db)
        .map(|(hz, gain)| Biquad::peaking(*hz, sample_rate, gain).gain_db(omega))
        .sum();
    values.preamp_db + bands
}

/**
 * One peaking filter, direct form I.
 *
 * The coefficients are the RBJ cookbook's peaking EQ. Direct form I rather than II because it
 * holds its state in the input and output history, which stays well behaved when the
 * coefficients change under it — and here they change every time a slider moves, mid-note.
 */
#[derive(Clone, Copy)]
pub(crate) struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    const PASSTHROUGH: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
        x1: 0.0,
        x2: 0.0,
        y1: 0.0,
        y2: 0.0,
    };

    /// Lets a band through at its own level and turns the rest down: the RBJ cookbook's
    /// band-pass with a peak of 0 dB.
    pub(crate) fn band_pass(frequency: f32, sample_rate: f32, q: f32) -> Self {
        let omega = std::f32::consts::TAU * frequency.min(sample_rate * 0.45) / sample_rate;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self { b0: alpha / a0, b1: 0.0, b2: -alpha / a0, a1: (-2.0 * cos) / a0, a2: (1.0 - alpha) / a0, ..Self::PASSTHROUGH }
    }

    fn peaking(frequency: f32, sample_rate: f32, gain_db: f32) -> Self {
        // Above Nyquist there is nothing to boost, and the coefficients go to nonsense.
        if gain_db == 0.0 || frequency >= sample_rate / 2.0 {
            return Self::PASSTHROUGH;
        }

        let amplitude = 10f32.powf(gain_db / 40.0);
        let omega = std::f32::consts::TAU * frequency / sample_rate;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * BAND_Q);

        let a0 = 1.0 + alpha / amplitude;
        Self {
            b0: (1.0 + alpha * amplitude) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * amplitude) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / amplitude) / a0,
            // History is deliberately preserved by the caller; only the coefficients are new.
            ..Self::PASSTHROUGH
        }
    }

    #[inline]
    pub(crate) fn process(&mut self, input: f32) -> f32 {
        let output = self.b0 * input + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = input;
        self.y2 = self.y1;
        // The returned value feeds the next band's `input` in the cascade — flushing only the
        // stored state and handing back the raw one would carry the denormal straight into the
        // next filter's arithmetic instead of stopping it here.
        self.y1 = flush_denormal(output);
        self.y1
    }

    /// The filter's gain for a tone of `omega` radians a sample, in dB: |B(e^jω)| / |A(e^jω)|.
    fn gain_db(&self, omega: f32) -> f32 {
        let omega = f64::from(omega);
        let magnitude = |c0: f32, c1: f32, c2: f32| {
            let (c0, c1, c2) = (f64::from(c0), f64::from(c1), f64::from(c2));
            let real = c0 + c1 * omega.cos() + c2 * (2.0 * omega).cos();
            let imaginary = c1 * omega.sin() + c2 * (2.0 * omega).sin();
            real.hypot(imaginary)
        };
        (20.0 * (magnitude(self.b0, self.b1, self.b2) / magnitude(1.0, self.a1, self.a2)).log10()) as f32
    }

    /// Swaps in new coefficients without disturbing the sample history, so a slider moved during
    /// a note retunes the filter rather than restarting it with a click.
    fn retune(&mut self, next: Self) {
        self.b0 = next.b0;
        self.b1 = next.b1;
        self.b2 = next.b2;
        self.a1 = next.a1;
        self.a2 = next.a2;
    }
}

/// Whether both speakers play the same, and whether each track plays at its own gain.
static MONO: AtomicBool = AtomicBool::new(false);
static NORMALIZE: AtomicBool = AtomicBool::new(true);
/// Linear gain on top of the normalized one, as f32 bits: 1.0 is the reference itself.
static LOUDNESS: AtomicU32 = AtomicU32::new(0x3F80_0000);

/// Left and right folded into one signal on both channels, for every deck, from the next frame.
pub fn set_mono(on: bool) {
    MONO.store(on, Ordering::Relaxed);
}

/// Whether tracks play at the gain they were loaded with, or as they come.
pub fn set_normalize(on: bool) {
    NORMALIZE.store(on, Ordering::Relaxed);
}

/// How much louder or quieter than the reference normalized tracks play, in dB.
pub fn set_loudness(offset_db: f32) {
    LOUDNESS.store((10f32.powf(offset_db / 20.0)).to_bits(), Ordering::Relaxed);
}

/// Wraps a decoded stream in the equaliser. Cheap when flat: the filters are skipped entirely.
pub(crate) struct EqualizedSource<S> {
    inner: S,
    sample_rate: f32,
    /// Per channel, because a biquad's history is per signal — sharing one across an interleaved
    /// stream filters left against right and produces a mess.
    filters: Vec<[Biquad; BAND_COUNT]>,
    channel_index: usize,
    span_len: usize,
    preamp: f32,
    bypass: bool,
    generation: u64,
    /// After the filters: the levels shown are those of what is heard.
    meter: Meter,
    /// What the track is turned down by while tracks are normalized.
    gain: f32,
    /// The right sample of a folded frame, already read with its left.
    held: Option<f32>,
    /// Whether the next sample read opens a stereo frame.
    left: bool,
}

impl<S: Source> EqualizedSource<S> {
    pub(crate) fn new(inner: S, gain: f32) -> Self {
        let channels = inner.channels().get() as usize;
        let sample_rate = inner.sample_rate().get() as f32;
        let mut source = Self {
            inner,
            sample_rate,
            filters: vec![[Biquad::PASSTHROUGH; BAND_COUNT]; channels.max(1)],
            channel_index: 0,
            span_len: (sample_rate as usize / 50).max(1) * channels.max(1),
            preamp: 1.0,
            bypass: true,
            // Not the live generation: starting one behind forces the first sample to load
            // whatever the user already had set before this track began.
            generation: u64::MAX,
            meter: Meter::new(sample_rate, channels.max(1)),
            gain,
            held: None,
            left: true,
        };
        source.reload();
        source
    }

    /// The next sample at the track's gain; in mono, the mean of its stereo frame, twice.
    #[inline]
    fn pull(&mut self) -> Option<f32> {
        if let Some(held) = self.held.take() {
            return Some(held);
        }
        // Never above unity: there is no limiter to catch what a boost would push past full scale.
        let gain = if NORMALIZE.load(Ordering::Relaxed) { (self.gain * f32::from_bits(LOUDNESS.load(Ordering::Relaxed))).min(1.0) } else { 1.0 };
        let sample = self.inner.next()? * gain;
        if self.filters.len() != 2 {
            return Some(sample);
        }
        let left = self.left;
        self.left = !left;
        if left && MONO.load(Ordering::Relaxed) {
            // A stream that ends on a left sample plays it on both sides.
            let both = self.inner.next().map_or(sample, |right| (sample + right * gain) / 2.0);
            self.held = Some(both);
            self.left = true;
            return Some(both);
        }
        Some(sample)
    }

    fn reload(&mut self) {
        self.generation = EQUALIZER.generation.load(Ordering::Acquire);
        let values = values();
        self.bypass = values.is_flat();
        if self.bypass {
            return;
        }

        self.preamp = 10f32.powf(values.preamp_db / 20.0);
        for channel in &mut self.filters {
            for (band, filter) in channel.iter_mut().enumerate() {
                filter.retune(Biquad::peaking(BAND_HZ[band], self.sample_rate, values.bands_db[band]));
            }
        }
    }
}

impl<S: Source> Iterator for EqualizedSource<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let sample = self.pull()?;

        if self.generation != EQUALIZER.generation.load(Ordering::Acquire) {
            self.reload();
        }
        if self.bypass {
            self.meter.feed(sample);
            return Some(sample);
        }

        let channel = self.channel_index;
        self.channel_index = (self.channel_index + 1) % self.filters.len();

        let mut output = sample * self.preamp;
        for filter in &mut self.filters[channel] {
            output = filter.process(output);
        }
        self.meter.feed(output);
        Some(output)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S: Source> Source for EqualizedSource<S> {
    /**
     * 20 ms, whatever the decoder reports.
     *
     * rodio's mixer restarts its resampler at every span, and reads the rate and channel count
     * again only there. A decoder's spans are its packets, which rarely resample to a whole
     * number of frames — 1152 frames of 48 kHz MP3 are 1058.4 at 44.1 kHz — so every packet was
     * rounded up: the track ran 0.06% slow, with a discontinuity per packet. And a source with
     * no span at all, as Opus has, stopped the mixer looking for good, so every later track on
     * that deck was resampled as if it were the Opus one: 44.1 kHz audio played 8.8% fast.
     * 20 ms is a whole number of frames at every common rate, on both sides of the resampler.
     */
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        Some(self.span_len)
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(position)?;
        /*
         * The filter history describes audio from before the jump. Carrying it across is a
         * transient built from samples that are no longer adjacent — a thump on every seek.
         */
        for channel in &mut self.filters {
            for filter in channel.iter_mut() {
                filter.x1 = 0.0;
                filter.x2 = 0.0;
                filter.y1 = 0.0;
                filter.y2 = 0.0;
            }
        }
        self.channel_index = 0;
        (self.held, self.left) = (None, true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{flush_denormal, response_db, Biquad, EqualizerValues, BAND_COUNT, BAND_HZ, MAX_GAIN_DB};

    const RATE: f32 = 48_000.0;
    /// 20 Hz to 20 kHz, ten to an octave.
    fn audible() -> impl Iterator<Item = f32> {
        (0..100).map(|step| 20.0 * 2f32.powf(step as f32 / 10.0))
    }

    #[test]
    fn the_curve_is_flat_when_the_equaliser_is() {
        for frequency in audible() {
            assert!(response_db(&EqualizerValues::FLAT, frequency, RATE).abs() < 1e-4, "{frequency} Hz");
        }
        // The preamp alone lifts it all.
        let trimmed = EqualizerValues { preamp_db: -3.0, ..EqualizerValues::FLAT };
        assert!((response_db(&trimmed, 440.0, RATE) + 3.0).abs() < 1e-4);
    }

    #[test]
    fn a_band_peaks_at_its_gain_on_its_centre_and_fades_away_from_it() {
        let mut values = EqualizerValues::FLAT;
        values.bands_db[5] = 6.0;
        let peak = response_db(&values, BAND_HZ[5], RATE);
        assert!((peak - 6.0).abs() < 0.01, "{peak} dB at 1 kHz");
        assert!(audible().all(|frequency| response_db(&values, frequency, RATE) <= peak + 1e-3));
        assert!(response_db(&values, 62.0, RATE) < 0.1 && response_db(&values, 16_000.0, RATE) < 0.1);
        // Gains past the limit are drawn as they are heard: clamped.
        values.bands_db[5] = 40.0;
        assert!((response_db(&values, BAND_HZ[5], RATE) - MAX_GAIN_DB).abs() < 0.01);
    }

    #[test]
    fn a_cut_mirrors_the_same_boost() {
        let (mut boost, mut cut) = (EqualizerValues::FLAT, EqualizerValues::FLAT);
        (boost.bands_db[2], boost.bands_db[7]) = (5.0, 9.0);
        (cut.bands_db[2], cut.bands_db[7]) = (-5.0, -9.0);
        for frequency in audible() {
            let (up, down) = (response_db(&boost, frequency, RATE), response_db(&cut, frequency, RATE));
            // Within the rounding of single-precision coefficients far below a band.
            assert!((up + down).abs() < 0.01, "{frequency} Hz: {up} and {down}");
        }
    }

    /// A value below the floor lands on exact zero; an audible one passes through untouched,
    /// regardless of sign.
    #[test]
    fn denormals_are_flushed_to_exact_zero() {
        assert_eq!(flush_denormal(1e-20), 0.0, "well below the floor must flush");
        assert_eq!(flush_denormal(f32::MIN_POSITIVE / 2.0), 0.0, "an actual subnormal must flush");
        assert_eq!(flush_denormal(-1e-20), 0.0, "flushing must not care about sign");
        assert_eq!(flush_denormal(0.5), 0.5, "an audible value must pass through unchanged");
        assert_eq!(flush_denormal(-0.5), -0.5);
    }

    /// A filter fed silence after a transient must ring its state down to exact zero rather
    /// than lingering as a denormal — see `flush_denormal`.
    #[test]
    fn a_filter_settles_to_exact_zero_instead_of_ringing_forever() {
        let mut filter = Biquad::peaking(1_000.0, 48_000.0, 12.0);
        filter.process(1.0);
        for _ in 0..10_000 {
            filter.process(0.0);
        }
        assert_eq!(filter.y1, 0.0);
        assert_eq!(filter.y2, 0.0);
    }

    /// Runs a sine through a filter and returns its amplitude once the state has settled.
    fn response_at(mut filter: Biquad, frequency: f32, sample_rate: f32) -> f32 {
        let step = std::f32::consts::TAU * frequency / sample_rate;
        // Long enough for the transient to decay before anything is measured.
        for n in 0..4_000 {
            filter.process((n as f32 * step).sin());
        }
        let mut peak = 0.0f32;
        for n in 4_000..8_000 {
            peak = peak.max(filter.process((n as f32 * step).sin()).abs());
        }
        peak
    }

    /**
     * A band boosts its own centre and leaves the far end of the spectrum alone.
     *
     * The arithmetic is easy to get subtly wrong — a swapped sign or a missed `a0` division
     * produces a filter that still runs and still makes sound, just the wrong sound, which is
     * exactly the kind of bug that survives to a release.
     */
    #[test]
    fn a_band_boosts_its_own_centre_and_leaves_the_rest_alone() {
        let sample_rate = 48_000.0;
        let boosted = Biquad::peaking(1_000.0, sample_rate, 12.0);

        let at_centre = response_at(boosted, 1_000.0, sample_rate);
        // +12 dB is a gain of about 4. Generous bounds: this is checking the shape, not the ripple.
        assert!(
            at_centre > 3.5 && at_centre < 4.5,
            "+12 dB at the centre should be roughly 4x, got {at_centre}",
        );

        let far_below = response_at(boosted, 60.0, sample_rate);
        let far_above = response_at(boosted, 16_000.0, sample_rate);
        assert!(far_below < 1.2, "a 1 kHz band must not lift 60 Hz: {far_below}");
        assert!(far_above < 1.2, "a 1 kHz band must not lift 16 kHz: {far_above}");

        // A cut is the same filter with the gain the other way.
        let cut = response_at(Biquad::peaking(1_000.0, sample_rate, -12.0), 1_000.0, sample_rate);
        assert!(cut > 0.2 && cut < 0.3, "-12 dB should be roughly a quarter, got {cut}");
    }

    /// Zero gain must be exactly transparent, and a band above Nyquist must not produce garbage.
    #[test]
    fn nothing_to_do_means_nothing_is_done() {
        let flat = Biquad::peaking(1_000.0, 48_000.0, 0.0);
        assert_eq!(flat.b0, 1.0);
        assert_eq!(flat.b1, 0.0);
        assert_eq!(flat.a1, 0.0);

        // 16 kHz has no meaning at an 8 kHz sample rate; the coefficients would be nonsense.
        let above_nyquist = Biquad::peaking(16_000.0, 8_000.0, 12.0);
        assert_eq!(above_nyquist.b0, 1.0);
        let passed = response_at(above_nyquist, 1_000.0, 8_000.0);
        assert!((passed - 1.0).abs() < 0.01, "a disabled band is unity gain, got {passed}");
    }

    /// The mixer resamples span by span, so a span has to be a whole number of frames at the
    /// device's rate too: 20 ms is 960 frames at 48 kHz and 882 at 44.1 kHz.
    #[test]
    fn spans_are_twenty_milliseconds_whatever_the_source_reports() {
        use super::EqualizedSource;
        use rodio::buffer::SamplesBuffer;
        use rodio::{ChannelCount, SampleRate, Source};

        let source = |channels, rate| {
            let buffer = SamplesBuffer::new(
                ChannelCount::new(channels).unwrap(),
                SampleRate::new(rate).unwrap(),
                vec![0.0f32; 8],
            );
            EqualizedSource::new(buffer, 1.0)
        };
        assert_eq!(source(2, 48_000).current_span_len(), Some(960 * 2));
        assert_eq!(source(1, 44_100).current_span_len(), Some(882));
    }

    #[test]
    fn a_track_plays_at_its_gain_and_mono_folds_each_frame() {
        use super::EqualizedSource;
        use rodio::buffer::SamplesBuffer;
        use rodio::{ChannelCount, SampleRate};

        let played = |channels, samples: &[f32]| {
            let buffer = SamplesBuffer::new(ChannelCount::new(channels).unwrap(), SampleRate::new(48_000).unwrap(), samples.to_vec());
            EqualizedSource::new(buffer, 0.5).collect::<Vec<f32>>()
        };
        assert_eq!(played(2, &[1.0, 0.0, 0.5, 0.5]), [0.5, 0.0, 0.25, 0.25]);
        super::set_mono(true);
        let folded = (played(2, &[1.0, 0.0, 0.5, 0.5, 1.0]), played(1, &[1.0, 0.0]));
        super::set_mono(false);
        assert_eq!(folded, (vec![0.25, 0.25, 0.25, 0.25, 0.5, 0.5], vec![0.5, 0.0]), "a frame cut short is whole again, and one channel passes as it is");
        super::set_normalize(false);
        let plain = played(2, &[1.0, 0.0]);
        super::set_normalize(true);
        assert_eq!(plain, [1.0, 0.0]);
        super::set_loudness(-5.0);
        let quiet = played(1, &[1.0]);
        super::set_loudness(3.0);
        let capped = EqualizedSource::new(rodio::buffer::SamplesBuffer::new(ChannelCount::new(1).unwrap(), SampleRate::new(48_000).unwrap(), vec![1.0]), 0.9).next();
        super::set_loudness(0.0);
        assert!(quiet[0] < 0.5, "quiet lowers the track below its gain");
        assert_eq!(capped, Some(1.0), "a boost never goes past unity");
    }

    #[test]
    fn gains_are_clamped_and_flat_is_recognised() {
        assert!(EqualizerValues::FLAT.is_flat());
        assert_eq!(BAND_HZ.len(), BAND_COUNT);

        let mut shouted = EqualizerValues::FLAT;
        shouted.preamp_db = 99.0;
        shouted.bands_db[3] = -99.0;
        let clamped = shouted.clamped();
        assert_eq!(clamped.preamp_db, MAX_GAIN_DB);
        assert_eq!(clamped.bands_db[3], -MAX_GAIN_DB);
        assert!(!clamped.is_flat(), "a clamped setting is still a setting");

        // The preamp alone counts: a pure volume trim must not be optimised away as "flat".
        let mut trimmed = EqualizerValues::FLAT;
        trimmed.preamp_db = -3.0;
        assert!(!trimmed.is_flat());
    }
}
