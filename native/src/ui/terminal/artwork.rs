use super::*;

fn lit(style: usize, l: i32, i: usize, j: usize) -> bool {
    const GLYPHS: [[u8; 7]; 8] = [
        [0, 0, 0, 0, 0, 4, 0],
        [0, 4, 4, 0, 4, 4, 0],
        [0, 0, 0, 31, 0, 0, 0],
        [0, 0, 31, 0, 31, 0, 0],
        [0, 4, 4, 31, 4, 4, 0],
        [0, 17, 10, 4, 10, 17, 0],
        [10, 10, 31, 10, 31, 10, 10],
        [14, 17, 23, 21, 23, 16, 15],
    ];
    match style {
        2 => j < 7 && i < 7 && GLYPHS[l as usize / 32][j] & (64 >> i) != 0,
        3 => (i as i32 - 3).pow(2) + (j as i32 - 3).pow(2) <= 3 + l / 22,
        4 => (((i + j) % 8) as i32) < l / 33 || l > 165 && i.abs_diff(j).is_multiple_of(4),
        _ => false,
    }
}

pub(in crate::ui) fn raster(src: &image::RgbaImage, style: usize, n: u32, ink: C) -> ColorImage {
    use image::imageops::{resize, FilterType};
    if style == 6 {
        return ColorImage::from_rgba_unmultiplied(
            [src.width() as usize, src.height() as usize],
            src.as_raw(),
        );
    }
    let side = if style == 1 { n / 2 } else { n };
    let grid = resize(src, side, side, FilterType::Triangle);
    if style == 0 {
        return ColorImage::from_rgba_unmultiplied([side as usize; 2], grid.as_raw());
    }
    let size = if style == 1 { 7 } else { 8 };
    let pitch = side as usize * 8;
    let mut out = ColorImage::new([pitch; 2], C::BLACK);
    let luminance = |[r, g, b, _]: [u8; 4]| (r as i32 * 3 + g as i32 * 6 + b as i32) / 10;
    for (x, y, p) in grid.enumerate_pixels() {
        let l = luminance(p.0);
        let [r, g, b, _] = p.0;
        let color = match style {
            1 => C::from_rgb(r & 0xe0, g & 0xe0, b & 0xe0),
            4 => ink,
            5 => {
                let delta = |x: u32, y: u32| {
                    (l - luminance(grid.get_pixel(x.min(side - 1), y.min(side - 1)).0)).abs()
                };
                let edge = (delta(x + 1, y) + delta(x, y + 1)).min(255);
                let tone = |v: u8| ((v as i32 * 2 - l).clamp(0, 255) / 2 + edge * 2).min(255) as u8;
                C::from_rgb(tone(r), tone(g), tone(b))
            }
            _ => {
                let bright = |v: u8| (v as f32 * 1.3 + 12.) as u8;
                C::from_rgb(bright(r), bright(g), bright(b))
            }
        };
        let start = (y as usize * pitch + x as usize) * 8;
        for j in 0..size {
            let at = start + j * pitch;
            let row = &mut out.pixels[at..at + size];
            if matches!(style, 1 | 5) {
                row.fill(color);
                continue;
            }
            for (i, pixel) in row.iter_mut().enumerate() {
                if lit(style, l, i, j) {
                    *pixel = color;
                }
            }
        }
    }
    out
}

impl App {
    pub(super) fn artwork(&mut self, ui: &mut Ui, r: Rect, accent: C) {
        let key = self.current.key();
        let style = self.library.art % ART.len();
        let n = self.library.density.clamp(22, 94);
        let tag = style * 1000 + n as usize;
        if let Some(img) = self.artwork_cache.get(&key).map(|c| &c.image) {
            if !self
                .big_art
                .as_ref()
                .is_some_and(|(k, t, _)| k == &key && *t == tag)
            {
                let pixels = raster(img, style, n, export_ink(accent));
                let options = if style < 2 {
                    TextureOptions::NEAREST
                } else {
                    TextureOptions::LINEAR
                };
                self.big_art = Some((
                    key,
                    tag,
                    self.ctx.load_texture("terminal-art", pixels, options),
                ))
            }
            Image::from_texture(&self.big_art.as_ref().unwrap().2).paint_at(ui, r)
        } else {
            self.request_current_cover();
            let d = r.width() / 35.;
            let dot = (d - 2.).max(d * 0.6);
            for j in 0..25 {
                let height = (j as f32 * 0.61).sin() * 0.38 + 0.55;
                for k in 0..(height * 12.) as i32 {
                    let offset = vec2((j - 12) as f32 * d, (k as f32 - height * 6.) * d);
                    fill(ui, at(r.center() + offset, dot, dot), 0, accent);
                }
            }
        }
        if hit(ui, r)
            .on_hover_text(format!("{} · {}", tr(ART[style]), tr(msg::CHANGE_STYLE)))
            .clicked()
        {
            self.cycle()
        }
    }

    pub(in crate::ui) fn lyric_accent(&mut self, background: C) -> C {
        let theme = self.accent();
        if !self.library.adaptive_lyrics {
            return theme;
        }
        let key = self.current.key();
        let Some(art) = self.artwork_cache.get(&key).map(|c| &c.image) else {
            return theme;
        };
        if let Some((id, base, tint)) = &self.lyric_tint {
            if *id == key && *base == theme {
                return readable_tint(*tint, background);
            }
        }
        let tint = export::artwork_accent(art).unwrap_or(theme);
        self.lyric_tint = Some((key, theme, tint));
        readable_tint(tint, background)
    }
}

#[test]
fn raster_preserves_style_sizes_and_hatching_ink() {
    let source = image::RgbaImage::from_pixel(15, 9, image::Rgba([90, 210, 60, 255]));
    let ink = C::from_rgb(70, 160, 240);
    for (style, size) in [
        [24, 24],
        [96, 96],
        [192, 192],
        [192, 192],
        [192, 192],
        [192, 192],
        [15, 9],
    ]
    .into_iter()
    .enumerate()
    {
        let image = raster(&source, style, 24, ink);
        assert_eq!(image.size, size, "style {style}");
        assert_eq!(image.pixels.len(), size[0] * size[1]);
        if style == 4 {
            assert_eq!(image[(0, 0)], ink);
            assert_eq!(image[(4, 0)], C::BLACK);
        }
    }
}
