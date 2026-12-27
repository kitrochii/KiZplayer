use rodio::{source::SeekError, Source};
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const N: usize = 2048;
pub const BANDS: usize = 48;
struct Window {
    samples: Box<[f32; N]>,
    ready: bool,
    clear: bool,
}
type SharedWindow = Arc<Mutex<Window>>;

pub struct Tap<S> {
    eq: crate::equalizer::Equalizer,
    inner: S,
    shared: SharedWindow,
    window: Box<[f32; N]>,
    index: usize,
    channel: usize,
    channels: usize,
    sum: f32,
    scale: f32,
}
impl<S: Source> Iterator for Tap<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let sample = self.inner.next()?;
        if self.channel == 0 && self.index.is_multiple_of(256) {
            self.eq.update()
        }
        let sample = self.eq.process(self.channel, sample);
        self.sum += sample;
        self.channel += 1;
        if self.channel == self.channels {
            self.window[self.index] = self.sum * self.scale;
            self.sum = 0.;
            self.channel = 0;
            self.index += 1;
            if self.index == N {
                // Аудиопоток отдаёт только целое окно и никогда не ждёт отрисовки.
                if let Ok(mut block) = self.shared.try_lock() {
                    std::mem::swap(&mut block.samples, &mut self.window);
                    block.ready = true;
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
        self.inner.try_seek(pos)?;
        self.eq.reset();
        self.index = 0;
        self.channel = 0;
        self.sum = 0.;
        if let Ok(mut block) = self.shared.try_lock() {
            block.ready = false;
            block.clear = true;
        }
        Ok(())
    }
}
pub struct Spectrum {
    pub eq: crate::equalizer::Settings,
    fft: Arc<dyn Fft<f32>>,
    samples: Option<SharedWindow>,
    buffer: Vec<Complex32>,
    scratch: Vec<Complex32>,
    weights: Vec<f32>,
    peaks: [f32; BANDS],
    levels: [f32; BANDS],
    bins: [usize; BANDS + 1],
}
impl Default for Spectrum {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(N);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        Self {
            eq: Default::default(),
            fft,
            scratch,
            samples: None,
            buffer: vec![Complex32::default(); N],
            weights: (0..N)
                .map(|i| 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos())
                .collect(),
            peaks: [0.; BANDS],
            levels: [0.; BANDS],
            bins: [0; BANDS + 1],
        }
    }
}
impl Spectrum {
    pub fn reset(&mut self) {
        self.samples = None;
        self.peaks.fill(0.);
        self.levels.fill(0.)
    }
    pub fn tap<S: Source>(&mut self, source: S) -> Tap<S> {
        self.reset();
        let hz = source.sample_rate() as f32;
        let channels = source.channels() as usize;
        self.bins = std::array::from_fn(|i| {
            ((45. * 360f32.powf(i as f32 / BANDS as f32) * N as f32 / hz) as usize)
                .clamp(1, N / 2 - 1)
        });
        let shared = Arc::new(Mutex::new(Window {
            samples: Box::new([0.; N]),
            ready: false,
            clear: false,
        }));
        self.samples = Some(shared.clone());
        Tap {
            eq: crate::equalizer::Equalizer::new(self.eq.clone(), hz, channels),
            channels,
            inner: source,
            shared,
            window: Box::new([0.; N]),
            index: 0,
            channel: 0,
            sum: 0.,
            scale: 1. / channels as f32,
        }
    }
    pub fn bands(&mut self, playing: bool) -> [f32; BANDS] {
        let Some(mut block) = self.samples.as_ref().and_then(|s| s.try_lock().ok()) else {
            return self.levels;
        };
        if std::mem::take(&mut block.clear) {
            self.peaks.fill(0.);
            self.levels.fill(0.);
        }
        if !playing {
            return self.levels;
        }
        let fresh = std::mem::take(&mut block.ready);
        if fresh {
            for i in 0..N {
                self.buffer[i] = Complex32::new(block.samples[i] * self.weights[i], 0.)
            }
        }
        drop(block);
        if fresh {
            self.analyze();
        }
        for (level, &peak) in self.levels.iter_mut().zip(&self.peaks) {
            *level = peak.max(*level * 0.82);
        }
        self.levels
    }
    fn analyze(&mut self) {
        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        for i in 0..BANDS {
            let lo = self.bins[i];
            let hi = self.bins[i + 1].max(lo + 1);
            let peak = self.buffer[lo..hi]
                .iter()
                .map(|v| v.norm_sqr())
                .fold(0., f32::max)
                .sqrt();
            self.peaks[i] = ((1. + peak * (1. + i as f32 * 0.07)).ln() / 5.4).clamp(0., 1.);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use rodio::{buffer::SamplesBuffer, source::SineWave};

    #[test]
    fn tap_preserves_signal_and_follows_frequency() {
        let mut spec = Spectrum::default();
        let mut peaks = Vec::new();
        for hz in [220., 4000.] {
            let src = SineWave::new(hz);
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

    #[test]
    fn redraw_keeps_frame_decay_without_repeating_the_fft() {
        let mut spec = Spectrum::default();
        let mut samples: Vec<_> = SineWave::new(1000.).take(N).collect();
        samples.resize(N * 2, 0.);
        let mut tap = spec.tap(SamplesBuffer::new(1, 48_000, samples));
        tap.by_ref().take(N).for_each(drop);
        assert_eq!(spec.bands(false), [0.; BANDS]);
        let peak = spec.bands(true);
        assert!(peak.iter().any(|&v| v > 0.));
        tap.by_ref().take(N - 1).for_each(drop);
        let marker = Complex32::new(-1., 1.);
        spec.buffer[0] = marker;
        assert_eq!(spec.bands(true), peak);
        assert_eq!(spec.buffer[0], marker);
        tap.next().unwrap();
        let mut expected = peak;
        for _ in 0..120 {
            expected = expected.map(|v| v * 0.82);
            assert_eq!(spec.bands(true), expected);
            assert_eq!(spec.bands(false), expected);
        }
    }

    #[test]
    fn seek_and_track_changes_discard_old_windows() {
        let mut spec = Spectrum::default();
        let mut tap = spec.tap(SamplesBuffer::new(1, 48_000, vec![1.; N * 3]));
        tap.by_ref().take(N).for_each(drop);
        assert!(spec.bands(true).iter().any(|&v| v > 0.));
        tap.by_ref().take(N + 30).for_each(drop);
        tap.try_seek(Duration::ZERO).unwrap();
        assert_eq!(spec.bands(false), [0.; BANDS]);
        assert_eq!(spec.bands(true), [0.; BANDS]);
        tap.by_ref().take(N - 1).for_each(drop);
        assert_eq!(spec.bands(true), [0.; BANDS]);
        let opposite = [0.5, -0.5].repeat(N);
        let stereo = spec.tap(SamplesBuffer::new(2, 48_000, opposite.clone()));
        assert_eq!(stereo.collect::<Vec<_>>(), opposite);
        tap.next().unwrap();
        assert_eq!(spec.bands(true), [0.; BANDS]);
    }
}
