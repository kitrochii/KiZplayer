use super::*;

// Draw in a 24-point square so glyphs don't depend on system symbol fonts.
struct Pen<'a>(&'a Painter, Pos2, f32, C);
impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.1 + vec2(x - 12., y - 12.) * self.2
    }
    fn line(&self, points: &[(f32, f32)]) {
        self.0.add(Shape::line(
            points.iter().map(|&(x, y)| self.p(x, y)).collect(),
            Stroke::new(1.9 * self.2, self.3),
        ));
    }
    fn solid(&self, points: &[(f32, f32)]) {
        self.0.add(Shape::convex_polygon(
            points.iter().map(|&(x, y)| self.p(x, y)).collect(),
            self.3,
            Stroke::NONE,
        ));
    }
    fn bar(&self, x: f32, y: f32, w: f32, h: f32) {
        self.0.rect_filled(
            Rect::from_min_size(self.p(x, y), vec2(w, h) * self.2),
            self.2,
            self.3,
        );
    }
    fn dot(&self, x: f32, y: f32, r: f32) {
        self.0.circle_filled(self.p(x, y), r * self.2, self.3);
    }
}

pub(super) fn service(ui: &Ui, center: Pos2, size: f32, source: usize, color: C) {
    let b = Pen(ui.painter(), center, size / 24., color);
    match source {
        ALL => {
            for x in [3., 13.] {
                for y in [3., 13.] {
                    b.bar(x, y, 8., 8.);
                }
            }
        }
        0 => {
            for radius in [10., 6.6] {
                b.0.circle_stroke(center, radius * b.2, Stroke::new(1.65 * b.2, color));
            }
            b.solid(&[(10., 8.), (16., 12.), (10., 16.)]);
        }
        1 => {
            b.line(&[
                (2., 18.),
                (11., 3.),
                (14., 8.),
                (7., 19.),
                (2., 19.),
                (2., 18.),
            ]);
            b.solid(&[(10., 19.), (15.5, 10.), (21.5, 19.)]);
        }
        2 => {
            for (i, h) in [4., 7., 6., 10., 12.].into_iter().enumerate() {
                b.bar(0.5 + i as f32 * 2., 17.5 - h, 1.35, h);
            }
            b.dot(14., 11.5, 6.);
            b.dot(19.5, 14., 3.5);
            b.bar(10., 11., 10., 6.5);
        }
        3 => {
            for (i, h) in [5., 10., 7., 13., 17.].into_iter().enumerate() {
                for j in 0..(h as i32 / 3) {
                    b.bar(1. + i as f32 * 4.5, 18. - j as f32 * 3., 3.8, 2.2);
                }
            }
        }
        4 => {
            b.0.circle_stroke(center, 10. * b.2, Stroke::new(1.65 * b.2, color));
            b.solid(&[(9., 7.), (17., 5.5), (17., 8.), (9., 9.5)]);
            for (x, y) in [(9., 16.), (15.5, 14.5)] {
                b.bar(x, 7., 1.5, y - 7.);
                b.dot(x - 1., y, 2.4);
            }
        }
        5 => b.solid(&[(1., 18.), (8., 6.), (23., 6.), (16., 18.)]),
        _ => icon(ui, center, MUSIC, size * 0.75, color),
    }
}

pub(super) fn actions(ui: &mut Ui, accent: C) -> Option<usize> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    let mut clicked = None;
    for (i, name) in ["Сеть и диагностика", "Повторить", "Заменить", "Пропустить"]
        .iter()
        .enumerate()
    {
        let p = row.center() + vec2((i as f32 - 1.5) * 60., 0.);
        let r = at(p, 46., 42.);
        let response = ui
            .interact(r, ui.id().with(("action", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tr(name));
        let hot = response.hovered() || response.has_focus();
        fill(ui, r, 13, if hot { accent } else { soft(ui) });
        let b = Pen(ui.painter(), p, 1., if hot { bg(ui) } else { accent });
        match i {
            0 => {
                b.0.circle_stroke(p, 9., Stroke::new(1.7_f32, b.3));
                b.line(&[(3., 12.), (21., 12.)]);
                for sign in [-1., 1.] {
                    b.line(&[
                        (12., 3.),
                        (12. + sign * 3., 7.),
                        (12. + sign * 4., 12.),
                        (12. + sign * 3., 17.),
                        (12., 21.),
                    ]);
                }
            }
            1 => {
                let points: Vec<_> = (0..=32)
                    .map(|j| {
                        let a = 3.55 + j as f32 * 5.4 / 32.;
                        (12. + 8. * a.cos(), 12. + 8. * a.sin())
                    })
                    .collect();
                b.line(&points);
                b.line(&[(4., 3.), (4., 9.), (10., 9.)]);
            }
            2 => {
                b.line(&[(3., 8.), (20., 8.), (15., 3.)]);
                b.line(&[(21., 16.), (4., 16.), (9., 21.)]);
            }
            _ => {
                b.solid(&[(5., 4.), (16., 12.), (5., 20.)]);
                b.bar(17., 4., 2.5, 16.);
            }
        }
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}
