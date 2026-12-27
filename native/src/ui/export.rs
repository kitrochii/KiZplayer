mod encode;
mod render;

#[cfg(test)]
mod tests;

use super::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

const WIDTH: u32 = 720;
const FPS: usize = 24;
const FORMATS: [(&str, u32); 4] = [
    (msg::TERMINAL, 1080),
    ("4:5", 900),
    ("9:16", 1280),
    ("1:1", 720),
];

struct Palette {
    accent: [u8; 3],
    edge: [u8; 3],
    dim: [u8; 3],
    text: [u8; 3],
}

pub(super) fn artwork_accent(art: &image::RgbaImage) -> Option<C> {
    let mut bins = [[0f32; 4]; 24];
    for pixel in art.pixels().step_by((art.len() / 4 / 12000).max(1)) {
        let [r, g, b, a] = pixel.0;
        let hsv = egui::ecolor::Hsva::from_rgb([r, g, b].map(|v| v as f32 / 255.));
        let weight = hsv.s * hsv.v * a as f32 / 255.;
        if weight < 0.1 {
            continue;
        }
        let bin = &mut bins[((hsv.h * 24.).round() as usize) % 24];
        bin[0] += weight;
        for (sum, v) in bin[1..].iter_mut().zip([r, g, b]) {
            *sum += weight * v as f32;
        }
    }
    let best = bins.iter().max_by(|a, b| a[0].total_cmp(&b[0])).unwrap();
    if best[0] > 0. {
        let peak = best[1..].iter().copied().fold(0., f32::max);
        let [r, g, b] = std::array::from_fn(|i| (115. + 140. * best[i + 1] / peak) as u8);
        return Some(C::from_rgb(r, g, b));
    }
    None
}

impl Palette {
    fn new(theme: C, art: Option<&image::RgbaImage>) -> Self {
        let tint = art
            .and_then(artwork_accent)
            .unwrap_or_else(|| export_ink(theme));
        let accent = [tint.r(), tint.g(), tint.b()];
        Self {
            accent,
            edge: accent.map(|v| (v as f32 * 0.52) as u8),
            dim: accent.map(|v| (v as f32 * 0.55 + 53.) as u8),
            text: accent.map(|v| 170 + v / 3),
        }
    }
}

#[derive(Default)]
pub(crate) struct Export {
    format: usize,
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    running: Option<mpsc::Receiver<Res<()>>>,
    status: String,
    availability: Option<Availability>,
}

struct Availability {
    key: String,
    checked: Instant,
    ready: bool,
}

impl Export {
    fn cached_audio_ready(&mut self, key: &str, track: &Track) -> bool {
        if let Some(last) = &self.availability {
            if last.key == key && last.checked.elapsed() < Duration::from_secs(1) {
                return last.ready;
            }
        }
        let ready = track.cached().is_some_and(|path| path.is_file());
        self.availability = Some(Availability {
            key: key.to_owned(),
            checked: Instant::now(),
            ready,
        });
        ready
    }

    pub(super) fn poll(&mut self, ctx: &Context) {
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(result) => self.status = result.err().unwrap_or_else(|| msg::MP4_SAVED.into()),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(160));
                    return;
                }
                Err(_) => self.status = msg::EXPORT_INTERRUPTED.into(),
            }
            self.running = None
        }
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}

impl App {
    pub(super) fn export_panel(&mut self, ui: &mut Ui) {
        ui.heading(tr(msg::EXPORT_VIDEO));
        if self.export.running.is_some() {
            let p = self.export.progress.load(Ordering::Relaxed);
            ui.add(ProgressBar::new(p as f32 / 1000.).show_percentage());
            if ui.button(tr(msg::CANCEL)).clicked() {
                self.export.cancel.store(true, Ordering::Relaxed)
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, (name, _)) in FORMATS.iter().enumerate() {
                ui.selectable_value(&mut self.export.format, i, tr(name));
            }
        });
        if ui
            .checkbox(&mut self.library.adaptive_export, tr(msg::ADAPTIVE_COLORS))
            .changed()
        {
            self.dirty();
        }
        let key = self.current.key();
        let disabled = self.export_blocker(&key);
        let h = FORMATS[self.export.format].1;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    disabled.is_empty(),
                    Button::new(RichText::new(tr(msg::SAVE_MP4)).color(bg(ui)))
                        .fill(self.accent())
                        .corner_radius(15),
                )
                .clicked()
            {
                self.save_video(&key, h);
            }
            ui.small(format!("{WIDTH} × {h}  ·  {FPS} fps"));
        });
        if !disabled.is_empty() {
            ui.small(tr(disabled));
        } else if !self.export.status.is_empty() {
            ui.label(tr(&self.export.status));
        } else if self.lyrics.lines.is_empty() {
            ui.small(tr(msg::ADD_LYRICS_HINT));
        }
    }

    fn export_blocker(&mut self, key: &str) -> &'static str {
        if matches!(self.current.source.as_str(), "it" | "dz") {
            msg::NO_PREVIEW_EXPORT
        } else if self.deck.opened_path().is_none()
            && !self.export.cached_audio_ready(key, &self.current)
        {
            msg::LOAD_AUDIO_FIRST
        } else if self.artwork_cache.get(key).is_none() {
            msg::ADD_COVER_HINT
        } else if self.lyrics.source == msg::LOOKING_FOR_LYRICS {
            msg::LYRICS_SEARCH
        } else {
            ""
        }
    }

    fn save_video(&mut self, key: &str, h: u32) {
        let title = self.current.display_title();
        let mut file = title.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
        file.push_str(".mp4");
        let Some(path) = rfd::FileDialog::new()
            .add_filter(tr(msg::MP4_VIDEO), &["mp4"])
            .set_file_name(&file)
            .save_file()
        else {
            return;
        };
        let out = path.with_extension("mp4");
        let Some(audio) = self
            .deck
            .opened_path()
            .map(PathBuf::from)
            .or_else(|| self.current.cached())
            .filter(|p| p.is_file())
        else {
            self.export.availability = None;
            self.export.status = msg::LOAD_AUDIO_FIRST.into();
            return;
        };
        if out == audio {
            self.export.status = msg::PICK_ANOTHER_FILE.into();
            return;
        }
        let Some(art) = self.artwork_cache.get(key).map(|c| &c.image) else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.export.cancel.store(false, Ordering::Relaxed);
        self.export.progress.store(0, Ordering::Relaxed);
        self.export.running = Some(rx);
        let job = Job {
            lyric_colors: (self.library.adaptive_lyrics && !self.library.adaptive_export)
                .then(|| Palette::new(self.accent(), Some(art))),
            colors: Palette::new(self.accent(), self.library.adaptive_export.then_some(art)),
            audio,
            out,
            title,
            h,
            words: self.lyrics.clone(),
            art: art.clone(),
            style: self.library.art,
            density: self.library.density,
            scale: self.library.scale,
            align: self.library.align,
            mode: self.library.reveal,
            captions: self.library.captions,
            progress: self.export.progress.clone(),
            cancel: self.export.cancel.clone(),
        };
        std::thread::spawn(move || {
            let _ = tx.send(job.encode());
        });
    }
}

struct Job {
    lyric_colors: Option<Palette>,
    colors: Palette,
    audio: PathBuf,
    out: PathBuf,
    title: String,
    h: u32,
    words: Lyrics,
    art: image::RgbaImage,
    style: usize,
    density: u32,
    scale: f32,
    align: usize,
    mode: usize,
    captions: bool,
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
}
