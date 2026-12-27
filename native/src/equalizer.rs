use crate::lang::msg;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

pub const HZ: [u32; 5] = [60, 250, 1000, 4000, 12000];
pub const PRESETS: &[(&str, [i8; 5])] = &[
    (msg::EQ_FLAT, [0; 5]),
    ("kitrochii preset", [2, -1, 0, 1, 1]),
    (msg::EQ_BASS, [5, 2, 0, -1, 0]),
    (msg::EQ_VOCALS, [-2, -1, 2, 3, 1]),
    (msg::EQ_SPEECH, [-5, -2, 2, 3, -2]),
    (msg::EQ_ROCK, [3, 1, -1, 2, 3]),
    (msg::EQ_ELECTRONIC, [4, 0, -2, 1, 4]),
    (msg::EQ_ACOUSTIC, [0, 1, 2, 1, 2]),
    (msg::EQ_NIGHT, [-5, -2, 0, -1, -4]),
];

#[test]
fn factory_presets() {
    let mut names = std::collections::HashSet::new();
    for (name, gains) in PRESETS {
        assert!(names.insert(name));
        assert!(gains.iter().all(|v| (-12..=12).contains(v)));
    }
    assert!(PRESETS.contains(&("kitrochii preset", [2, -1, 0, 1, 1])));
}
#[derive(Clone, Default)]
pub struct Settings(Arc<AtomicU64>);
impl Settings {
    pub fn set(&self, db: [i8; 5]) {
        let mut bytes = [0; 8];
        for (byte, gain) in bytes.iter_mut().zip(db) {
            *byte = gain.clamp(-12, 12) as u8;
        }
        self.0.store(u64::from_le_bytes(bytes), Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Default)]
struct Filter {
    frequency: u32,
    coefficients: [f32; 5],
    state: [f32; 2],
}

pub struct Equalizer {
    settings: Settings,
    last: u64,
    hz: f32,
    active: usize,
    channels: Vec<[Filter; HZ.len()]>,
}
impl Equalizer {
    pub fn new(settings: Settings, hz: f32, channels: usize) -> Self {
        Self {
            settings,
            last: 0,
            hz,
            active: 0,
            channels: vec![[Filter::default(); HZ.len()]; channels],
        }
    }
    pub fn reset(&mut self) {
        for filter in self.channels.iter_mut().flatten() {
            filter.state = [0.; 2];
        }
    }
    pub fn update(&mut self) {
        let next = self.settings.0.load(Ordering::Relaxed);
        if next == self.last {
            return;
        }
        self.last = next;
        let mut filters = [Filter::default(); HZ.len()];
        let mut active = 0;
        for (freq, gain) in HZ.into_iter().zip(next.to_le_bytes()) {
            let db = gain as i8;
            if db == 0 || freq as f32 >= self.hz * 0.49 {
                continue;
            }
            let a = 10f32.powf(db as f32 / 40.);
            let (sin, cos) = (std::f32::consts::TAU * freq as f32 / self.hz).sin_cos();
            let alpha = sin / (2. * 0.9);
            let k = 1. / (1. + alpha / a);
            filters[active] = Filter {
                frequency: freq,
                state: [0.; 2],
                coefficients: [
                    (1. + alpha * a) * k,
                    -2. * cos * k,
                    (1. - alpha * a) * k,
                    -2. * cos * k,
                    (1. - alpha / a) * k,
                ],
            };
            active += 1;
        }
        // При смене набора полос сохраняем историю каждой частоты отдельно для каждого канала.
        for channel in &mut self.channels {
            let mut updated = filters;
            for filter in &mut updated[..active] {
                if let Some(previous) = channel[..self.active]
                    .iter()
                    .find(|old| old.frequency == filter.frequency)
                {
                    filter.state = previous.state;
                }
            }
            *channel = updated;
        }
        self.active = active;
    }
    pub fn process(&mut self, channel: usize, mut x: f32) -> f32 {
        if self.active == 0 {
            return x;
        }
        for filter in &mut self.channels[channel][..self.active] {
            let state = &mut filter.state;
            let [b0, b1, b2, a1, a2] = filter.coefficients;
            let y = b0 * x + state[0];
            state[0] = b1 * x - a1 * y + state[1];
            state[1] = b2 * x - a2 * y;
            x = y;
        }
        x.clamp(-1., 1.)
    }
}

#[test]
fn live_gain_and_channel_isolation() {
    let settings = Settings::default();
    let mut eq = Equalizer::new(settings.clone(), 48000., 2);
    assert_eq!(eq.process(0, 0.2), 0.2);
    settings.set([0, 0, 6, 0, 0]);
    eq.update();
    for n in 0..4800 {
        let x = (n as f32 * std::f32::consts::TAU / 48.).sin() * 0.1;
        let y = eq.process(0, x);
        assert_eq!(eq.process(1, 0.), 0.);
        if n > 2400 {
            assert!((y - 1.995 * x).abs() < 0.001)
        }
    }
    settings.set([0; 5]);
    eq.update();
    assert_eq!(eq.process(0, 0.1), 0.1);
}

#[test]
fn inactive_bands_are_skipped_and_do_not_leak_history() {
    let settings = Settings::default();
    let mut eq = Equalizer::new(settings.clone(), 16_000., 2);
    settings.set([0, 0, 0, 0, 10]);
    eq.update();
    assert_eq!(eq.active, 0);
    settings.set([4, 0, -2, 0, 10]);
    eq.update();
    assert_eq!(eq.active, 2);
    eq.process(0, 0.5);
    let history = eq.channels[0][1].state;
    assert_ne!(history, [0.; 2]);
    settings.set([0, 0, -2, 0, 0]);
    eq.update();
    assert_eq!(eq.active, 1);
    assert_eq!(eq.channels[0][0].frequency, 1000);
    assert_eq!(eq.channels[0][0].state, history);
    assert_eq!(eq.process(1, 0.), 0.);
    settings.set([4, 0, 0, 0, 0]);
    eq.update();
    assert_eq!(eq.process(0, 0.), 0.);
    eq.process(0, 0.5);
    eq.reset();
    assert_eq!(eq.process(0, 0.), 0.);
}
