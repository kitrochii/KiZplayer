use super::*;
use std::sync::LazyLock;

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub(super) fn at(p: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_center_size(p, vec2(w, h))
}
pub(super) fn fill(ui: &Ui, r: Rect, rad: u8, c: C) {
    ui.painter().rect_filled(r, rad, c);
}
pub(super) fn face(s: f32, bold: bool) -> FontId {
    if bold {
        FontId::new(s, FontFamily::Name("bold".into()))
    } else {
        FontId::proportional(s)
    }
}
pub(super) fn title(ui: &Ui, p: Pos2, w: f32, text: &str, size: f32) -> f32 {
    label(ui, p, w, text, face(size, true), fg(ui))
}
pub(super) fn subtitle(ui: &Ui, p: Pos2, w: f32, text: &str, size: f32) -> f32 {
    label(ui, p, w, text, face(size, false), muted(ui))
}
fn label(ui: &Ui, p: Pos2, w: f32, text: &str, font: FontId, c: C) -> f32 {
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: w.max(1.),
            max_rows: 1,
            break_anywhere: true,
            ..Default::default()
        },
        ..egui::text::LayoutJob::simple_singleline(text.to_string(), font, c)
    };
    let g = ui.painter().layout_job(job);
    let width = if g.elided { w } else { g.size().x.min(w) };
    ui.painter().galley(p - vec2(0., g.size().y / 2.), g, c);
    width
}
pub(super) fn center(ui: &Ui, p: Pos2, text: &str, size: f32, c: C) {
    ui.painter()
        .text(p, Align2::CENTER_CENTER, tr(text), face(size, false), c);
}
pub(super) fn icon(ui: &Ui, p: Pos2, s: &str, size: f32, c: C) {
    #[cfg(not(windows))]
    let s = match s {
        PLUS => "+",
        CLOSE => "×",
        SEARCH => {
            let stroke = Stroke::new(1.5_f32, c);
            ui.painter()
                .circle_stroke(p - Vec2::splat(size * 0.11), size * 0.32, stroke);
            ui.painter().line_segment(
                [p + Vec2::splat(size * 0.12), p + Vec2::splat(size * 0.43)],
                stroke,
            );
            return;
        }
        MUSIC => "♫",
        "\u{e724}" => "➤",
        "\u{e8a1}" => "⇄",
        "\u{e838}" => "☷",
        "\u{e70f}" => "✎",
        "\u{e74d}" => "×",
        "\u{e8b7}" => "⊞",
        "\u{e73e}" => "✓",
        "\u{e892}" => "Ι◀",
        "\u{e893}" => "▶Ι",
        "\u{e8b1}" => "⇆",
        "\u{e74f}" => "⊗",
        "\u{e767}" => "◀))",
        "\u{e73f}" => "↙",
        "\u{e740}" => "↗",
        _ => s,
    };
    ui.painter().text(
        p,
        Align2::CENTER_CENTER,
        s,
        FontId::new(size, FontFamily::Name("icons".into())),
        c,
    );
}
pub(super) fn skip_icon(ui: &Ui, p: Pos2, direction: f32, c: C) {
    static ARC: LazyLock<[Vec2; 23]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let angle = i as f32 * 0.225 - 0.5;
            vec2(-angle.sin(), -angle.cos()) * 8.5
        })
    });
    let points = ARC.iter().map(|v| p + vec2(direction * v.x, v.y)).collect();
    let stroke = Stroke::new(1.4_f32, c);
    ui.painter().add(Shape::line(points, stroke));
    let tip = p + vec2(4.5 * direction, -7.5);
    ui.painter()
        .line_segment([tip, tip - vec2(4.5 * direction, -1.5)], stroke);
    ui.painter()
        .line_segment([tip, tip - vec2(1.5 * direction, 4.5)], stroke);
    center(ui, p, "5", 9.5, c);
}
pub(crate) fn action_button(ui: &mut Ui, name: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, Button::new(tr(name))).clicked()
}
pub(super) fn toggle(ui: &mut Ui, value: &mut bool, name: &str) -> bool {
    ui.checkbox(value, tr(name)).changed()
}
pub(super) fn hit(ui: &mut Ui, r: Rect) -> Response {
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    hit_id(ui, r, id)
}
pub(super) fn hit_id(ui: &Ui, r: Rect, id: Id) -> Response {
    ui.interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
pub(super) fn tool_button(ui: &mut Ui, p: Pos2, tip: &str) -> Response {
    let b = hit(ui, at(p, 30., 30.)).on_hover_text(tr(tip));
    if b.hovered() {
        fill(ui, b.rect, 15, soft(ui))
    }
    b
}
pub(super) fn tool(ui: &mut Ui, p: Pos2, s: &str, tip: &str, c: C) -> bool {
    let b = tool_button(ui, p, tip);
    icon(ui, p, s, 15., if b.hovered() { fg(ui) } else { c });
    b.clicked()
}
pub(super) fn pill(ui: &mut Ui, r: Rect, text: &str, c: C) -> bool {
    let b = hit(ui, r);
    fill(ui, r, 18, if b.hovered() { hover(ui) } else { soft(ui) });
    center(ui, r.center(), text, 13., c);
    b.clicked()
}
pub(super) fn tabs(
    ui: &mut Ui,
    r: Rect,
    names: &[&str],
    selected: usize,
    tint: C,
) -> Option<usize> {
    fill(ui, r, 20, soft(ui));
    let mut clicked = None;
    let w = (r.width() - 6.) / names.len() as f32;
    let tab = |i: f32| rect(r.left() + 3. + i * w, r.top() + 3., w, r.height() - 6.);
    if selected < names.len() {
        let time = ui.style().animation_time;
        let pos = if time > 0. {
            ui.ctx().animate_value_with_time(
                ui.id().with(("active-tab", names.len())),
                selected as f32,
                time,
            )
        } else {
            selected as f32
        };
        fill(ui, tab(pos), 17, tint);
    }
    for (i, name) in names.iter().enumerate() {
        let area = tab(i as f32);
        let b = hit(ui, area);
        if selected != i && b.hovered() {
            fill(ui, area, 17, C::from_white_alpha(12))
        }
        center(
            ui,
            area.center(),
            name,
            12.7,
            if selected == i || b.hovered() {
                fg(ui)
            } else {
                muted(ui)
            },
        );
        if b.clicked() {
            clicked = Some(i)
        }
    }
    clicked
}
pub(super) fn child(ui: &mut Ui, r: Rect, id: &str) -> Ui {
    let mut sub = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    sub.set_clip_rect(r.intersect(ui.clip_rect()));
    sub
}
pub(super) fn clock(t: f64) -> String {
    format!("{:02}:{:02}", t as u64 / 60, t as u64 % 60)
}
pub(super) fn slider(ui: &mut Ui, r: Rect, value: f32, a: C, thick: bool) -> Option<f32> {
    let b = ui
        .allocate_rect(r, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let v = b
        .interact_pointer_pos()
        .map(|p| ((p.x - r.left()) / r.width()).clamp(0., 1.));
    let x = r.left() + v.unwrap_or(value).clamp(0., 1.) * r.width();
    let y = r.center().y;
    let h = if thick { 5. } else { 2. };
    fill(ui, at(r.center(), r.width(), h), 3, rail(ui));
    fill(
        ui,
        rect(r.left(), y - h / 2., (x - r.left() - 4.).max(0.), h),
        3,
        a,
    );
    fill(ui, at(pos2(x, y), 9., h + 2.), 0, panel_color(ui));
    fill(
        ui,
        at(pos2(x, y), 3., if b.hovered() { 23. } else { 19. }),
        2,
        a,
    );
    v
}

impl App {
    pub(super) fn heart(&self, ui: &mut Ui, p: Pos2, t: &Track) -> bool {
        let liked = self.liked(t);
        let b =
            hit(ui, at(p, 29., 31.)).on_hover_text(tr(if liked { msg::UNLIKE } else { msg::LIKE }));
        let c = if liked || b.hovered() {
            self.accent()
        } else {
            muted(ui)
        };
        let scale = if self.library.animations {
            let amount = ui.ctx().animate_bool(b.id.with("liked"), liked);
            0.48 + 0.12 * (std::f32::consts::PI * amount).sin()
        } else {
            0.48
        };
        static HEART: LazyLock<[Vec2; 33]> = LazyLock::new(|| {
            std::array::from_fn(|i| {
                let a = i as f32 * std::f32::consts::TAU / 32.;
                vec2(
                    16. * a.sin().powi(3),
                    -13. * a.cos() + 5. * (2. * a).cos() + 2. * (3. * a).cos() + (4. * a).cos()
                        - 2.,
                )
            })
        });
        let outline = HEART.iter().map(|&v| p + v * scale).collect::<Vec<_>>();
        if liked {
            let mut mesh = Mesh::default();
            mesh.reserve_vertices(outline.len() + 1);
            mesh.reserve_triangles(outline.len() - 1);
            mesh.colored_vertex(p, c);
            for &v in &outline {
                mesh.colored_vertex(v, c)
            }
            for i in 1..outline.len() as u32 {
                mesh.add_triangle(0, i, i + 1)
            }
            ui.painter().add(Shape::mesh(mesh));
        }
        ui.painter()
            .add(Shape::line(outline, Stroke::new(1.5_f32, c)));
        b.clicked()
    }
    pub(super) fn accent(&self) -> C {
        self.colors().accent
    }
    pub(super) fn tint(&self) -> C {
        self.colors().selection()
    }
    pub(super) fn thumb(&self, ui: &Ui, t: &Track, r: Rect) -> Option<String> {
        let key = t.key();
        if let Some(cover) = self.artwork_cache.get(&key) {
            Image::from_texture(&cover.thumbnail)
                .corner_radius(7)
                .paint_at(ui, r);
            None
        } else {
            fill(ui, r, 7, soft(ui));
            icon(ui, r.center(), MUSIC, r.width() * 0.39, self.accent());
            self.needs_cover(t, &key).then_some(key)
        }
    }
}
