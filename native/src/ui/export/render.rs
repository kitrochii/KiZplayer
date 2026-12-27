mod lyrics;

use super::{Job, WIDTH};
use crate::{
    catalog::Res,
    lang::msg,
    spectrum::BANDS,
    ui::{
        clock, font_bytes,
        terminal::{captions, raster},
        C,
    },
};
use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use image::{Rgb, RgbImage};
use lyrics::LyricLayout;

const DARK: [u8; 3] = [0; 3];
const ICE: C = C::from_rgb(197, 219, 255);
const CENTER: f32 = WIDTH as f32 * 0.5;

pub(super) struct Renderer<'a> {
    job: &'a Job,
    font: FontArc,
    canvas: RgbImage,
    duration: f64,
    lyrics: LyricLayout,
    spectrum: SpectrumLayout,
}

struct SpectrumLayout {
    base: u32,
    height: u32,
    bar_width: u32,
    start: u32,
    font_size: f32,
    heights: [u32; BANDS],
    second: Option<u64>,
}

impl<'a> Renderer<'a> {
    pub(super) fn new(job: &'a Job, duration: f64) -> Res<Self> {
        let font =
            FontArc::try_from_vec(font_bytes("consolab.ttf").map_err(|_| msg::FONT_MISSING)?)
                .map_err(|_| msg::FONT_ERROR)?;
        let h = job.h;
        let mut canvas = RgbImage::new(WIDTH, h);
        let side = ((h as f32 * 0.599) as u32).min(648);
        let left = (WIDTH - side) / 2;
        let y = (h - side - ((side as f32 * 0.54) as u32)) / 2;
        let ly = y + side + 22;
        let lh = (side as f32 * 0.255) as u32;
        let info = ly + lh + 20;
        let ih = (side as f32 * 0.226) as u32;
        let sz = side as f32 * 0.036;
        let (cover, lyrics) = captions(job.captions);
        for (top, height, label) in [(y, side, cover), (ly, lh, lyrics), (info, ih, "")] {
            border(&mut canvas, left, top, side, height, job.colors.edge);
            if !label.is_empty() {
                block(&mut canvas, 302, top - 2, 116, 6, DARK);
                text(
                    &mut canvas,
                    &font,
                    label,
                    CENTER,
                    top as f32,
                    sz,
                    job.colors.accent,
                )
            }
        }
        let pixels = raster(&job.art, job.style, job.density.clamp(22, 94), ICE);
        let raw = pixels
            .pixels
            .iter()
            .flat_map(|c| [c.r(), c.g(), c.b()])
            .collect();
        let art = RgbImage::from_raw(pixels.width() as u32, pixels.height() as u32, raw).unwrap();
        let filter = if job.style < 2 {
            image::imageops::FilterType::Nearest
        } else {
            image::imageops::FilterType::Triangle
        };
        let art = image::imageops::resize(&art, side - 30, side - 30, filter);
        image::imageops::replace(&mut canvas, &art, (left + 15) as i64, (y + 15) as i64);
        let title_size =
            sz.min((side - 30) as f32 / (job.title.chars().count().max(1) as f32 * 0.58));
        text(
            &mut canvas,
            &font,
            &job.title,
            CENTER,
            info as f32 + sz,
            title_size,
            job.colors.text,
        );
        text(
            &mut canvas,
            &font,
            crate::APP_NAME,
            CENTER,
            (info + ih) as f32 - sz * 0.8,
            sz * 0.87,
            job.colors.accent,
        );
        let font_size = sz * job.scale.clamp(0.8, 1.45);
        let lyrics = LyricLayout::new(ly, lh, side, font_size);
        let base = info + ih - (2.45 * sz) as u32;
        let bar_width = (side - 52) / BANDS as u32;
        let spectrum = SpectrumLayout {
            base,
            height: base - info - (1.65 * sz) as u32,
            bar_width,
            start: (WIDTH - bar_width * BANDS as u32) / 2,
            font_size: sz,
            heights: [0; BANDS],
            second: None,
        };
        Ok(Self {
            job,
            font,
            canvas,
            duration,
            lyrics,
            spectrum,
        })
    }

    pub(super) fn frame(&mut self, time: f64, levels: [f32; BANDS]) -> &[u8] {
        let left = (WIDTH - self.lyrics.side) / 2;
        let width = self.lyrics.side - 6;
        let bars = &mut self.spectrum;
        for (i, (level, old)) in levels.iter().zip(&mut bars.heights).enumerate() {
            let height = (level * bars.height as f32).max(2.) as u32;
            if height == *old {
                continue;
            }
            let color = if height > *old {
                self.job.colors.accent
            } else {
                DARK
            };
            block(
                &mut self.canvas,
                bars.start + i as u32 * bars.bar_width,
                bars.base - height.max(*old),
                bars.bar_width,
                height.abs_diff(*old),
                color,
            );
            *old = height;
        }
        let second = time as u64;
        if bars.second != Some(second) {
            bars.second = Some(second);
            block(
                &mut self.canvas,
                left + 3,
                bars.base,
                width,
                (1.16 * bars.font_size) as u32,
                DARK,
            );
            text(
                &mut self.canvas,
                &self.font,
                &format!("{}  /  {}", clock(time), clock(self.duration)),
                CENTER,
                bars.base as f32 + bars.font_size * 0.6,
                bars.font_size * 0.94,
                self.job.colors.accent,
            );
        }
        self.lyrics
            .draw(self.job, &mut self.canvas, &self.font, time, self.duration);
        self.canvas.as_raw()
    }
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
