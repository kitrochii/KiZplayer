use rodio::{source::SeekError, Source};
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const N: usize = 2048;
pub const BANDS: usize = 48;
type Samples = Arc<Mutex<[f32; N]>>;

// The audio thread only publishes complete mono windows and never waits for the UI.
pub struct Tap<S> {
    eq: crate::equalizer::Equalizer,
    inner: S,
    shared: Samples,
    window: Box<[f32; N]>,
    index: usize,
    channel: usize,
    channels: usize,
}
impl<S: Source> Iterator for Tap<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let sample = self.inner.next()?;
        if self.channel == 0 && self.index % 256 == 0 {
            self.eq.update()
        }
        let sample = self.eq.process(self.channel, sample);
        if self.channel == 0 {
            self.window[self.index] = 0.
        }
        self.window[self.index] += sample / self.channels as f32;
        self.channel += 1;
        if self.channel == self.channels {
            self.channel = 0;
            self.index += 1;
            if self.index == N {
                if let Ok(mut block) = self.shared.try_lock() {
                    block.copy_from_slice(&self.window[..])
                }
                self.index = 0;
            }
        }
        Some(sample)
    }
}
impl<S: Source> Source for Tap<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> u16 {
        self.inner.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.eq.reset();
        self.index = 0;
        self.channel = 0;
        self.inner.try_seek(pos)
    }
}
pub struct Spectrum {
    pub eq: crate::equalizer::Settings,
    fft: Arc<dyn Fft<f32>>,
    samples: Samples,
    buffer: Vec<Complex32>,
    scratch: Vec<Complex32>,
    weights: Vec<f32>,
    levels: [f32; BANDS],
    hz: f32,
}
impl Default for Spectrum {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(N);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        Self {
            eq: Default::default(),
            fft,
            scratch,
            samples: Arc::new(Mutex::new([0.; N])),
            buffer: vec![Complex32::default(); N],
            weights: (0..N)
                .map(|i| 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos())
                .collect(),
            levels: [0.; BANDS],
            hz: 44100.,
        }
    }
}
impl Spectrum {
    pub fn reset(&mut self) {
        self.samples = Arc::new(Mutex::new([0.; N]));
        self.levels.fill(0.)
    }
    pub fn tap<S: Source>(&mut self, source: S) -> Tap<S> {
        self.reset();
        self.hz = source.sample_rate() as f32;
        Tap {
            eq: crate::equalizer::Equalizer::new(
                self.eq.clone(),
                self.hz,
                source.channels() as usize,
            ),
            channels: source.channels() as usize,
            inner: source,
            shared: self.samples.clone(),
            window: Box::new([0.; N]),
            index: 0,
            channel: 0,
        }
    }
    pub fn bands(&mut self, playing: bool) -> [f32; BANDS] {
        if !playing {
            return self.levels;
        }
        if let Ok(samples) = self.samples.try_lock() {
            for i in 0..N {
                self.buffer[i] = Complex32::new(samples[i] * self.weights[i], 0.)
            }
        } else {
            return self.levels;
        }
        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        let bin = |i: usize| {
            ((45. * 360f32.powf(i as f32 / BANDS as f32) * N as f32 / self.hz) as usize)
                .clamp(1, N / 2 - 1)
        };
        for i in 0..BANDS {
            let lo = bin(i);
            let hi = bin(i + 1).max(lo + 1);
            let peak = self.buffer[lo..hi]
                .iter()
                .map(|v| v.norm_sqr())
                .fold(0., f32::max)
                .sqrt();
            let level = ((1. + peak * (1. + i as f32 * 0.07)).ln() / 5.4).clamp(0., 1.);
            self.levels[i] = level.max(self.levels[i] * 0.82);
        }
        self.levels
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tap_preserves_signal_and_follows_frequency() {
        let mut spec = Spectrum::default();
        let mut peaks = Vec::new();
        for hz in [220., 4000.] {
            let src = rodio::source::SineWave::new(hz);
            let original: Vec<_> = src.clone().take(N).collect();
            assert_eq!(spec.tap(src).take(N).collect::<Vec<_>>(), original);
            let levels = spec.bands(true);
            peaks.push(
                levels
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap()
                    .0,
            );
        }
        assert!(peaks[0] + 15 < peaks[1])
    }
}
