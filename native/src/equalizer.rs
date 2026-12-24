use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

pub const HZ: [u32; 5] = [60, 250, 1000, 4000, 12000];
pub const PRESETS: &[(&str, [i8; 5])] = &[
    ("Нейтральный", [0; 5]),
    ("kitrochii preset", [2, -1, 0, 1, 1]),
    ("Больше баса", [5, 2, 0, -1, 0]),
    ("Вокал", [-2, -1, 2, 3, 1]),
    ("Речь", [-5, -2, 2, 3, -2]),
    ("Рок", [3, 1, -1, 2, 3]),
    ("Электроника", [4, 0, -2, 1, 4]),
    ("Акустика", [0, 1, 2, 1, 2]),
    ("Ночной", [-5, -2, 0, -1, -4]),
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

// Peaking biquads, transposed direct form II. Each channel has independent history.
pub struct Equalizer {
    settings: Settings,
    last: u64,
    hz: f32,
    filters: [[f32; 5]; 5],
    state: Vec<[[f32; 2]; 5]>,
}
impl Equalizer {
    pub fn new(settings: Settings, hz: f32, channels: usize) -> Self {
        Self {
            settings,
            last: 0,
            hz,
            filters: Default::default(),
            state: vec![[[0.; 2]; 5]; channels],
        }
    }
    pub fn reset(&mut self) {
        self.state.fill([[0.; 2]; 5])
    }
    pub fn update(&mut self) {
        let next = self.settings.0.load(Ordering::Relaxed);
        if next == self.last {
            return;
        }
        self.last = next;
        for (i, &freq) in HZ.iter().enumerate() {
            let db = next.to_le_bytes()[i] as i8;
            if db == 0 || freq as f32 >= self.hz * 0.49 {
                self.filters[i] = [1., 0., 0., 0., 0.];
                for channel in &mut self.state {
                    channel[i] = [0.; 2];
                }
                continue;
            }
            let a = 10f32.powf(db as f32 / 40.);
            let (sin, cos) = (std::f32::consts::TAU * freq as f32 / self.hz).sin_cos();
            let alpha = sin / (2. * 0.9);
            let k = 1. / (1. + alpha / a);
            self.filters[i] = [
                (1. + alpha * a) * k,
                -2. * cos * k,
                (1. - alpha * a) * k,
                -2. * cos * k,
                (1. - alpha / a) * k,
            ];
        }
    }
    pub fn process(&mut self, channel: usize, mut x: f32) -> f32 {
        if self.last == 0 {
            return x;
        }
        for (state, &[b0, b1, b2, a1, a2]) in self.state[channel].iter_mut().zip(&self.filters) {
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
