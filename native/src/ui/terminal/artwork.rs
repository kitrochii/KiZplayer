use super::*;

const ICE: C = C::from_rgb(197, 219, 255);

pub(in crate::ui) fn raster(src: &image::RgbaImage, style: usize, n: u32) -> ColorImage {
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
    let mut out = ColorImage::new([side as usize * 8; 2], C::BLACK);
    let luminance = |x: u32, y: u32| {
        let [r, g, b, _] = grid.get_pixel(x.min(side - 1), y.min(side - 1)).0;
        (r as i32 * 3 + g as i32 * 6 + b as i32) / 10
    };
    for (x, y, p) in grid.enumerate_pixels() {
        let [r, g, b, _] = p.0;
        let l = luminance(x, y);
        let edge = ((l - luminance(x + 1, y)).abs() + (l - luminance(x, y + 1)).abs()).min(255);
        let bright = |v: u8| (v as f32 * 1.3 + 12.) as u8;
        let color = C::from_rgb(bright(r), bright(g), bright(b));
        for j in 0..8usize {
            for i in 0..8usize {
                let value = match style {
                    1 if i < 7 && j < 7 => C::from_rgb(r & 0xe0, g & 0xe0, b & 0xe0),
                    2 if j < 7 && i < 7 && GLYPHS[l as usize / 32][j] & (64 >> i) != 0 => color,
                    3 if (i as i32 - 3).pow(2) + (j as i32 - 3).pow(2) <= 3 + l / 22 => color,
                    4 if (((i + j) % 8) as i32) < l / 33 || l > 165 && (i + 8 - j) % 4 == 0 => ICE,
                    5 => {
                        let tone = |v: u8| {
                            ((v as i32 * 2 - l).clamp(0, 255) / 2 + edge * 2).clamp(0, 255) as u8
                        };
                        C::from_rgb(tone(r), tone(g), tone(b))
                    }
                    _ => C::BLACK,
                };
                out[(x as usize * 8 + i, y as usize * 8 + j)] = value
            }
        }
    }
    out
}

impl App {
    pub(super) fn artwork(&mut self, ui: &mut Ui, r: Rect) {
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
                let mut pixels = raster(img, style, n);
                if style == 4 {
                    let color = export_ink(self.accent());
                    for pixel in &mut pixels.pixels {
                        if *pixel == ICE {
                            *pixel = color;
                        }
                    }
                }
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
            if self.needs_cover(&self.current, &key) {
                self.request_cover(&self.current.clone());
            }
            for j in 0..25 {
                let d = r.width() / 35.;
                let dot = (d - 2.).max(d * 0.6);
                let height = (j as f32 * 0.61).sin() * 0.38 + 0.55;
                for k in 0..(height * 12.) as i32 {
                    let offset = vec2((j - 12) as f32 * d, (k as f32 - height * 6.) * d);
                    fill(ui, at(r.center() + offset, dot, dot), 0, self.accent());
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
fn raster_keeps_original_size_only_for_the_original_style() {
    let source = image::RgbaImage::from_pixel(15, 9, image::Rgba([90, 210, 60, 255]));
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
        let image = raster(&source, style, 24);
        assert_eq!(image.size, size, "style {style}");
        assert_eq!(image.pixels.len(), size[0] * size[1]);
    }
}
