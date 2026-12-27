use super::{
    terminal::{raster, reveal, wrap},
    *,
};
use crate::spectrum::Spectrum;
use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use image::{Rgb, RgbImage};
use rodio::{Decoder, Source};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

const FPS: usize = 24;
const FORMATS: [(&str, u32); 4] = [
    ("Терминал", 1080),
    ("4:5", 900),
    ("9:16", 1280),
    ("1:1", 720),
];
const DARK: [u8; 3] = [0; 3];

struct Palette {
    accent: [u8; 3],
    edge: [u8; 3],
    dim: [u8; 3],
    text: [u8; 3],
}

pub(super) fn artwork_accent(art: &image::RgbaImage) -> Option<C> {
    // Vote by hue so light and dark shades of one color reinforce each other.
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
}
impl Export {
    pub(super) fn poll(&mut self, ctx: &Context) {
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(result) => {
                    self.status = result
                        .err()
                        .unwrap_or_else(|| "Готово · MP4 сохранён".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(160));
                    return;
                }
                Err(_) => self.status = "Экспорт прерван".into(),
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
        ui.heading(tr("Экспорт видео"));
        if self.export.running.is_some() {
            let p = self.export.progress.load(Ordering::Relaxed);
            ui.add(ProgressBar::new(p as f32 / 1000.).show_percentage());
            if ui.button(tr("Отменить")).clicked() {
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
            .checkbox(
                &mut self.library.adaptive_export,
                tr("Адаптивные цвета по обложке"),
            )
            .changed()
        {
            self.dirty();
        }
        let track = self.current.clone();
        let key = track.key();
        let ready = track.cached().filter(|p| p.is_file());
        let disabled = if matches!(track.source.as_str(), "it" | "dz") {
            "Превью нельзя экспортировать"
        } else if ready.is_none() {
            "Сначала запустите трек для загрузки аудио"
        } else if self.artwork_cache.get(&key).is_none() {
            "Добавьте обложку в Студии"
        } else if self.lyrics.source == "Ищем текст…" {
            "Поиск текста…"
        } else {
            ""
        };
        let h = FORMATS[self.export.format].1;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    disabled.is_empty(),
                    Button::new(RichText::new(tr("Сохранить MP4")).color(bg(ui)))
                        .fill(self.accent())
                        .corner_radius(15),
                )
                .clicked()
            {
                let title = format!("{} — {}", track.artist, track.title);
                let mut file = title.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
                file.push_str(".mp4");
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(tr("Видео MP4"), &["mp4"])
                    .set_file_name(&file)
                    .save_file()
                {
                    let out = path.with_extension("mp4");
                    let audio = ready.unwrap();
                    if out == audio {
                        self.export.status = "Выберите другой файл".into();
                        return;
                    }
                    let Some(art) = self.artwork_cache.get(&key).map(|c| &c.image) else {
                        return;
                    };
                    let (tx, rx) = mpsc::channel();
                    self.export.cancel.store(false, Ordering::Relaxed);
                    self.export.progress.store(0, Ordering::Relaxed);
                    self.export.running = Some(rx);
                    let job = Job {
                        lyric_colors: (self.library.adaptive_lyrics
                            && !self.library.adaptive_export)
                            .then(|| Palette::new(self.accent(), Some(art))),
                        colors: Palette::new(
                            self.accent(),
                            self.library.adaptive_export.then_some(art),
                        ),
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
            ui.small(format!("720 × {h}  ·  {FPS} fps"));
        });
        if !disabled.is_empty() {
            ui.small(tr(disabled));
        } else if !self.export.status.is_empty() {
            ui.label(tr(&self.export.status));
        } else if self.lyrics.lines.is_empty() {
            ui.small(tr("Без текста · добавьте LRC для синхронизации"));
        }
    }
}

struct LyricLayout {
    top: u32,
    bottom: u32,
    side: u32,
    font_size: f32,
    limit: usize,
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
fn block(canvas: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, color: [u8; 3]) {
    for j in y..(y + h).min(canvas.height()) {
        for i in x..(x + w).min(canvas.width()) {
            canvas.put_pixel(i, j, Rgb(color))
        }
    }
}
fn border(img: &mut RgbImage, left: u32, top: u32, w: u32, h: u32, edge: [u8; 3]) {
    for y in [top, top + h - 2] {
        block(img, left + 4, y, w - 8, 2, edge)
    }
    for x in [left, left + w - 2] {
        block(img, x, top + 3, 2, h - 6, edge)
    }
}
fn text(img: &mut RgbImage, font: &FontArc, s: &str, center: f32, y: f32, sz: f32, color: [u8; 3]) {
    let font = font.as_scaled(PxScale::from(sz));
    let width: f32 = s.chars().map(|c| font.h_advance(font.glyph_id(c))).sum();
    let mut x = (center - width / 2.).round();
    for c in s.chars() {
        let mut glyph = font.scaled_glyph(c);
        glyph.position = point(x.round(), (y + font.ascent() - font.height() / 2.).round());
        x += font.h_advance(glyph.id);
        if let Some(shape) = font.outline_glyph(glyph) {
            let bounds = shape.px_bounds();
            shape.draw(|dx, dy, v| {
                let x = (bounds.min.x as i32 + dx as i32) as u32;
                let y = (bounds.min.y as i32 + dy as i32) as u32;
                if let Some(p) = img.get_pixel_mut_checked(x, y) {
                    for (ch, n) in p.0.iter_mut().zip(color) {
                        *ch = (*ch as f32 * (1. - v) + v * n as f32).round() as u8
                    }
                }
            })
        }
    }
}
impl Job {
    fn encode(&self) -> Res<()> {
        let tmp = self
            .out
            .with_extension(format!("{}.part.mp4", std::process::id()));
        let result = self
            .render(&tmp)
            .and_then(|_| fs::rename(&tmp, &self.out).map_err(|e| e.to_string()));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    fn render(&self, tmp: &PathBuf) -> Res<()> {
        let font = FontArc::try_from_vec(
            font_bytes("consolab.ttf").map_err(|_| "Не найден моноширинный шрифт")?,
        )
        .map_err(|_| "Ошибка шрифта")?;
        let decoder = Decoder::try_from(fs::File::open(&self.audio).map_err(|_| "Нет аудио")?)
            .map_err(|_| "Формат аудио не поддерживается")?;
        let duration = decoder
            .total_duration()
            .ok_or("Неизвестная длина записи")?
            .as_secs_f64();
        let frames = (duration * FPS as f64).ceil() as usize;
        if frames == 0 {
            return Err("Пустая запись".into());
        }
        let rate = decoder.sample_rate() as usize;
        let channels = decoder.channels() as usize;
        let mut spectrum = Spectrum::default();
        let mut audio = spectrum.tap(decoder);
        let h = self.h;
        let mut canvas = RgbImage::new(720, h);
        let side = ((h as f32 * 0.599) as u32).min(648);
        let left = (720 - side) / 2;
        let y = (h - side - ((side as f32 * 0.54) as u32)) / 2;
        let ly = y + side + 22;
        let lh = (side as f32 * 0.255) as u32;
        let info = ly + lh + 20;
        let ih = (side as f32 * 0.226) as u32;
        let sz = side as f32 * 0.036;
        for (top, height, label) in [(y, side, "COVER"), (ly, lh, "LYRICS"), (info, ih, "")] {
            border(&mut canvas, left, top, side, height, self.colors.edge);
            if self.captions && !label.is_empty() {
                block(&mut canvas, 302, top - 2, 116, 6, DARK);
                text(
                    &mut canvas,
                    &font,
                    label,
                    360.,
                    top as f32,
                    sz,
                    self.colors.accent,
                )
            }
        }
        let pixels = raster(&self.art, self.style, self.density.clamp(22, 94));
        let raw = pixels
            .pixels
            .iter()
            .flat_map(|c| [c.r(), c.g(), c.b()])
            .collect();
        let art = RgbImage::from_raw(pixels.width() as u32, pixels.height() as u32, raw).unwrap();
        let filter = if self.style < 2 {
            image::imageops::FilterType::Nearest
        } else {
            image::imageops::FilterType::Triangle
        };
        let art = image::imageops::resize(&art, side - 30, side - 30, filter);
        image::imageops::replace(&mut canvas, &art, (left + 15) as i64, (y + 15) as i64);
        let title_size =
            sz.min((side - 30) as f32 / (self.title.chars().count().max(1) as f32 * 0.58));
        text(
            &mut canvas,
            &font,
            &self.title,
            360.,
            info as f32 + sz,
            title_size,
            self.colors.text,
        );
        text(
            &mut canvas,
            &font,
            "KiZplayer",
            360.,
            (info + ih) as f32 - sz * 0.8,
            sz * 0.87,
            self.colors.accent,
        );
        let font_size = sz * self.scale.clamp(0.8, 1.45);
        let layout = LyricLayout {
            top: ly,
            bottom: ly + lh,
            side,
            font_size,
            limit: ((side - 40) as f32 / (font_size * 0.56)) as usize,
        };
        let mut process = encoder()
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                &format!("720x{h}"),
                "-r",
                &FPS.to_string(),
                "-i",
                "pipe:0",
                "-i",
            ])
            .arg(&self.audio)
            .args([
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
                "-shortest",
            ])
            .arg(tmp)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Не удалось запустить FFmpeg")?;
        let mut stdin = process.stdin.take().unwrap();
        let mut consumed = 0;
        let mut error = None;
        for frame in 0..frames {
            if self.cancel.load(Ordering::Relaxed) {
                error = Some("Экспорт отменён");
                break;
            }
            let t = frame as f64 / FPS as f64;
            let target = (frame + 1) * rate / FPS * channels;
            for _ in consumed..target {
                if audio.next().is_none() {
                    break;
                }
            }
            consumed = target;
            let levels = spectrum.bands(true);
            let base = info + ih - (2.45 * sz) as u32;
            let bh = base - info - (1.65 * sz) as u32;
            let bw = (side - 52) / levels.len() as u32;
            let start = 360 - bw * levels.len() as u32 / 2;
            block(
                &mut canvas,
                left + 3,
                base - bh,
                side - 6,
                bh + (1.16 * sz) as u32,
                DARK,
            );
            for (i, level) in levels.iter().enumerate() {
                let n = (level * bh as f32).max(2.) as u32;
                block(
                    &mut canvas,
                    start + i as u32 * bw,
                    base - n,
                    bw,
                    n,
                    self.colors.accent,
                )
            }
            text(
                &mut canvas,
                &font,
                &format!("{}  /  {}", clock(t), clock(duration)),
                360.,
                base as f32 + sz * 0.6,
                sz * 0.94,
                self.colors.accent,
            );
            block(&mut canvas, left + 3, ly + 14, side - 6, lh - 18, DARK);
            self.draw_words(&mut canvas, &font, t, duration, &layout);
            if stdin.write_all(canvas.as_raw()).is_err() {
                error = Some("Ошибка записи MP4");
                break;
            }
            self.progress
                .store((frame * 1000 / frames) as u32, Ordering::Relaxed)
        }
        drop(stdin);
        if error.is_some() {
            let _ = process.kill();
        }
        let status = process.wait().map_err(|e| e.to_string())?;
        if let Some(msg) = error {
            return Err(msg.into());
        }
        if !status.success() {
            return Err("FFmpeg не завершил запись MP4".into());
        }
        Ok(())
    }
    fn draw_words(
        &self,
        canvas: &mut RgbImage,
        font: &FontArc,
        t: f64,
        dur: f64,
        layout: &LyricLayout,
    ) {
        let rows = &self.words.lines;
        let colors = self.lyric_colors.as_ref().unwrap_or(&self.colors);
        if rows.is_empty() {
            return;
        }
        let step = dur / rows.len() as f64;
        let current = if self.words.timed {
            rows.partition_point(|l| l.0 <= t).saturating_sub(1)
        } else {
            ((t / step) as usize).min(rows.len() - 1)
        };
        let time = |i: usize| {
            if self.words.timed {
                rows.get(i).map(|s| s.0).unwrap_or(dur)
            } else {
                i as f64 * step
            }
        };
        let fraction =
            (t - time(current)) / ((time(current + 1) - time(current)) * 0.82).clamp(0.15, 6.);
        let shown = reveal(&rows[current].1, fraction, self.mode);
        let sz = layout.font_size;
        let mut y = layout.bottom as f32 - sz * 0.88;
        for i in (0..=current).rev() {
            let s = if i == current { &shown } else { &rows[i].1 };
            let parts = wrap(if s.is_empty() { "♪" } else { s }, layout.limit);
            for (k, line) in parts.iter().rev().enumerate() {
                if y < layout.top as f32 + 15. + sz * 0.45 {
                    return;
                }
                let w = line.chars().count() as f32 * sz * 0.55;
                let span = (layout.side as f32 - w) * 0.5 - 18.;
                let cx = 360.
                    + match self.align {
                        0 => -span,
                        2 => span,
                        _ => 0.,
                    };
                text(
                    canvas,
                    font,
                    line,
                    cx,
                    y,
                    sz,
                    if i == current {
                        colors.text
                    } else {
                        colors.dim
                    },
                );
                if i == current && k == 0 && t.fract() < 0.74 {
                    block(
                        canvas,
                        (cx + w / 2. + 1.) as u32,
                        (y - sz * 0.5) as u32,
                        (sz * 0.42) as u32,
                        sz as u32,
                        colors.accent,
                    )
                }
                y -= sz * 1.14;
            }
            if i == current {
                y -= sz * 0.55
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cover_colors() {
        let mut art = image::RgbaImage::from_pixel(20, 20, image::Rgba([90, 90, 90, 255]));
        let theme = ACCENTS[5];
        assert_eq!(
            Palette::new(theme, Some(&art)).edge,
            Palette::new(theme, None).edge
        );
        for pixel in art.pixels_mut().take(200) {
            pixel.0 = [90, 5, 15, 255];
        }
        art.put_pixel(19, 19, image::Rgba([0, 255, 255, 255]));
        let p = Palette::new(theme, Some(&art));
        assert!(p.edge[0] > p.edge[1] && p.text[0] > p.text[1]);
        assert!(p.text.iter().all(|v| *v >= 200));
    }
    #[test]
    #[ignore = "renders the bundled demo with local FFmpeg"]
    fn render_mp4() {
        let t = Track::demo();
        let path = std::env::temp_dir().join(format!("kiz-check-{}.mp4", std::process::id()));
        let job = Job {
            lyric_colors: None,
            colors: Palette::new(ACCENTS[1], None),
            audio: audio(&t).unwrap(),
            out: path.clone(),
            title: format!("{} — {}", t.artist, t.title),
            h: 1080,
            words: lyrics(&t, LyricLookup::Offline).unwrap(),
            art: cover(&t, None).unwrap(),
            style: 0,
            density: 54,
            scale: 1.,
            align: 1,
            mode: 0,
            captions: true,
            progress: Default::default(),
            cancel: Default::default(),
        };
        job.encode().unwrap();
        let size = fs::metadata(&path).unwrap().len();
        let decoded = encoder()
            .args(["-v", "error", "-xerror", "-i"])
            .arg(&path)
            .args(["-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"])
            .status()
            .unwrap();
        fs::remove_file(path).unwrap();
        assert!(size > 100_000 && decoded.success());
    }
}
