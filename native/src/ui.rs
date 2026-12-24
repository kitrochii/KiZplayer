use crate::lang::tr;
use crate::{app::*, catalog::*};
use eframe::egui::{self, Color32 as C, *};
mod accounts;
pub(crate) mod export;
pub(crate) mod replace;
mod symbols;
mod terminal;

mod colors;
use colors::*;
const ACCENTS: [C; 6] = [
    C::from_rgb(189, 183, 255),
    C::from_rgb(250, 142, 156),
    C::from_rgb(192, 165, 255),
    C::from_rgb(134, 203, 255),
    C::from_rgb(255, 202, 122),
    C::from_rgb(120, 227, 182),
];
const ART: [&str; 7] = [
    "Пиксельное фото",
    "Блочная мозаика",
    "Цветные символы",
    "Цветные точки",
    "Контрастная штриховка",
    "Эскиз",
    "Оригинал",
];
const PLUS: &str = "\u{e710}";
const CLOSE: &str = "\u{e711}";
const SEARCH: &str = "\u{e721}";
const MUSIC: &str = "\u{e8d6}";

fn font_bytes(file: &str) -> std::io::Result<Vec<u8>> {
    if cfg!(windows) {
        return std::fs::read(format!("C:/Windows/Fonts/{file}"));
    }
    let name = match file {
        "seguisb.ttf" => "DejaVuSans-Bold.ttf",
        "consola.ttf" => "DejaVuSansMono.ttf",
        "consolab.ttf" => "DejaVuSansMono-Bold.ttf",
        _ => "DejaVuSans.ttf",
    };
    std::fs::read(root().join("fonts").join(name)).or_else(|_| {
        std::fs::read(std::path::Path::new("/usr/share/fonts/truetype/dejavu").join(name))
    })
}
pub fn theme(ctx: &Context) {
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let mut f = FontDefinitions::default();
    for (name, file, family) in [
        ("ui", "segoeui.ttf", FontFamily::Proportional),
        ("bold", "seguisb.ttf", FontFamily::Name("bold".into())),
        ("mono", "consola.ttf", FontFamily::Monospace),
        ("strong", "consolab.ttf", FontFamily::Name("strong".into())),
        ("icons", "segmdl2.ttf", FontFamily::Name("icons".into())),
    ] {
        let mut fonts = f.families[&FontFamily::Proportional].clone();
        if let Ok(bytes) = font_bytes(file) {
            f.font_data
                .insert(name.into(), FontData::from_owned(bytes).into());
            fonts.insert(0, name.into())
        }
        f.families.insert(family, fonts);
    }
    ctx.set_fonts(f);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(7., 6.);
        s.spacing.button_padding = vec2(11., 7.);
        s.spacing.scroll.bar_width = 4.;
    });
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
fn at(p: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_center_size(p, vec2(w, h))
}
fn fill(ui: &Ui, r: Rect, rad: u8, c: C) {
    ui.painter().rect_filled(r, rad, c);
}
fn face(s: f32, bold: bool) -> FontId {
    if bold {
        FontId::new(s, FontFamily::Name("bold".into()))
    } else {
        FontId::proportional(s)
    }
}
fn label(ui: &Ui, p: Pos2, w: f32, text: &str, s: f32, bold: bool, c: C) {
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: w.max(1.),
            max_rows: 1,
            break_anywhere: true,
            ..Default::default()
        },
        ..egui::text::LayoutJob::simple_singleline(text.to_string(), face(s, bold), c)
    };
    let g = ui.painter().layout_job(job);
    ui.painter().galley(p - vec2(0., g.size().y / 2.), g, c)
}
fn center(ui: &Ui, p: Pos2, text: &str, size: f32, c: C) {
    ui.painter()
        .text(p, Align2::CENTER_CENTER, tr(text), face(size, false), c);
}
fn icon(ui: &Ui, p: Pos2, s: &str, size: f32, c: C) {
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
fn skip_icon(ui: &Ui, p: Pos2, direction: f32, c: C) {
    let points = (0..=22)
        .map(|i| {
            let angle = i as f32 * 0.225 - 0.5;
            p + vec2(-direction * angle.sin(), -angle.cos()) * 8.5
        })
        .collect();
    let stroke = Stroke::new(1.4_f32, c);
    ui.painter().add(Shape::line(points, stroke));
    let tip = p + vec2(4.5 * direction, -7.5);
    ui.painter()
        .line_segment([tip, tip - vec2(4.5 * direction, -1.5)], stroke);
    ui.painter()
        .line_segment([tip, tip - vec2(1.5 * direction, 4.5)], stroke);
    center(ui, p, "5", 9.5, c);
}
fn hit(ui: &mut Ui, r: Rect) -> Response {
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    ui.interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
fn tool(ui: &mut Ui, p: Pos2, s: &str, tip: &str, c: C) -> bool {
    let b = hit(ui, at(p, 30., 30.)).on_hover_text(tr(tip));
    if b.hovered() {
        fill(ui, b.rect, 15, soft(ui))
    }
    icon(ui, p, s, 15., if b.hovered() { fg(ui) } else { c });
    b.clicked()
}
fn pill(ui: &mut Ui, r: Rect, text: &str, c: C) -> bool {
    let b = hit(ui, r);
    fill(ui, r, 18, if b.hovered() { hover(ui) } else { soft(ui) });
    center(ui, r.center(), tr(text), 13., c);
    b.clicked()
}
fn tabs(ui: &mut Ui, r: Rect, names: &[&str], selected: usize, tint: C) -> Option<usize> {
    fill(ui, r, 20, soft(ui));
    let mut clicked = None;
    let w = (r.width() - 6.) / names.len() as f32;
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
        fill(
            ui,
            rect(r.left() + 3. + pos * w, r.top() + 3., w, r.height() - 6.),
            17,
            tint,
        );
    }
    for (i, name) in names.iter().enumerate() {
        let area = rect(
            r.left() + 3. + i as f32 * w,
            r.top() + 3.,
            w,
            r.height() - 6.,
        );
        let b = hit(ui, area);
        if selected != i && b.hovered() {
            fill(ui, area, 17, C::from_white_alpha(12))
        }
        center(
            ui,
            area.center(),
            tr(name),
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
fn child(ui: &mut Ui, r: Rect, id: &str) -> Ui {
    let mut sub = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    sub.set_clip_rect(r.intersect(ui.clip_rect()));
    sub
}
fn clock(t: f64) -> String {
    format!("{:02}:{:02}", t as u64 / 60, t as u64 % 60)
}
fn slider(ui: &mut Ui, r: Rect, value: f32, a: C, thick: bool) -> Option<f32> {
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
// Logical points already include the system DPI. Resize panes, not the font atlas.
struct LayoutSize {
    narrow: bool,
    top: f32,
    width: f32,
    height: f32,
    gap: f32,
    transport: f32,
}
fn layout(size: Vec2) -> LayoutSize {
    let narrow = size.x < 780.;
    let gap = if narrow {
        8.
    } else {
        ((size.y - 540.) / 30. + 8.).clamp(8., 14.).round()
    };
    let top = (size.y * 0.028).clamp(8., 32.) + 35. + gap;
    let transport = if narrow { 154. } else { 108. };
    let footer = if narrow { 48. } else { 66. };
    let cols = if narrow { 1. } else { 2. };
    let width = ((size.x - 2. * gap - (cols - 1.) * gap) / cols)
        .floor()
        .min(810.);
    let height = (size.y - top - gap - transport - footer)
        .min(width * 1.65)
        .floor()
        .max(200.);
    LayoutSize {
        narrow,
        top,
        width,
        height,
        gap,
        transport,
    }
}
fn split_width(space: f32, share: f32) -> f32 {
    (space * share).round().clamp(300., space - 370.)
}
fn splitter(ui: &mut Ui, handle: Rect, start: f32, space: f32, flip: bool) -> (bool, Option<f32>) {
    let drag = ui
        .interact(handle, Id::new("panel_split"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .on_hover_text(tr("Потяните для изменения ширины. Двойной щелчок — авто."));
    let anchor = drag.id.with("offset");
    if drag.drag_started() {
        let offset = ui
            .input(|i| i.pointer.press_origin())
            .map_or(0., |p| p.x - handle.center().x);
        ui.data_mut(|d| d.insert_temp(anchor, offset));
    }
    let share = if drag.double_clicked() {
        Some(0.)
    } else if drag.dragged() || drag.drag_stopped() {
        drag.interact_pointer_pos().map(|p| {
            let offset = ui.data(|d| d.get_temp::<f32>(anchor)).unwrap_or_default();
            let left = (p.x - offset - start) / space;
            let ratio = if flip { 1. - left } else { left };
            let width = split_width(space, ratio);
            if (width - space / 2.).abs() <= 4. {
                0.5
            } else {
                width / space
            }
        })
    } else {
        None
    };
    (drag.hovered() || drag.dragged(), share)
}

#[test]
fn drag_panels_and_reset() {
    let ctx = Context::default();
    let mut share = 0.5;
    let mut frame = |x, button: Option<bool>| {
        let pos = pos2(x, 200.);
        let mut input = RawInput::default();
        input.events.push(egui::Event::PointerMoved(pos));
        if let Some(pressed) = button {
            input.events.push(egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let handle = at(pos2(share * 1000., 200.), 12., 300.);
                if let (_, Some(next)) = splitter(ui, handle, 0., 1000., false) {
                    share = next;
                }
            });
        });
        share
    };
    frame(505., None);
    frame(505., Some(true));
    frame(585., None);
    assert_eq!(frame(585., Some(false)), 0.58);
    frame(580., Some(true));
    frame(580., Some(false));
    frame(580., Some(true));
    assert_eq!(frame(580., Some(false)), 0.);
}
// Persist percentages relative to the UI baseline, independently of monitor DPI.
const BASE_ZOOM: f32 = 1.15;
fn zoom_limit(size: Vec2) -> f32 {
    ((size.x / 500.).min(size.y / 540.) * 10. + 0.001)
        .floor()
        .clamp(10., 20.)
        / 10.
}
#[test]
fn responsive_bounds() {
    for (width, height) in [
        (500., 540.),
        (640., 600.),
        (779., 815.),
        (780., 540.),
        (780., 610.),
        (1280., 720.),
        (1366., 768.),
        (1920., 1080.),
        (2560., 1440.),
        (3840., 2160.),
        (1024., 1600.),
        (3440., 1440.),
    ] {
        let size = vec2(width, height);
        for zoom in [1., zoom_limit(size)] {
            let size = size / (zoom * BASE_ZOOM);
            let l = layout(size);
            let total = if l.narrow {
                l.width
            } else {
                l.width * 2. + l.gap
            };
            assert!(total <= size.x && l.width >= 360.);
            if !l.narrow {
                for ratio in [0.1, 0.5, 0.95] {
                    let cover = split_width(l.width * 2., ratio);
                    assert!(cover >= 300. && l.width * 2. - cover >= 370.);
                }
            }
            assert!(l.top + l.height + l.gap + l.transport + 46. <= size.y);
            assert!(l.height >= 200.);
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.colors().apply(ctx);
        App::update(self);
        let motion = if self.library.animations { 0.18 } else { 0. };
        if ctx.style().animation_time != motion {
            ctx.style_mut(|s| s.animation_time = motion)
        }
        self.service_events();
        let size = ctx.screen_rect().size();
        let current_zoom = ctx.zoom_factor();
        let relative = current_zoom / BASE_ZOOM;
        let delta = ctx.input(|i| {
            if i.modifiers.ctrl {
                if i.key_pressed(Key::Num0) {
                    Some(1.)
                } else if i.key_pressed(Key::Plus)
                    || i.key_pressed(Key::Equals)
                    || i.raw_scroll_delta.y > 0.
                {
                    Some(relative + 0.1)
                } else if i.key_pressed(Key::Minus) || i.raw_scroll_delta.y < 0. {
                    Some(relative - 0.1)
                } else {
                    None
                }
            } else {
                None
            }
        });
        if let Some(next) = delta {
            self.library.zoom = next.clamp(0.9, zoom_limit(size * current_zoom));
            self.zoom_pending = true;
            self.dirty();
            self.notify(format!(
                "{}  {:.0}%",
                tr("Масштаб"),
                self.library.zoom * 100.
            ))
        }
        // Apply the saved zoom once. A resize can only relax an explicit enlargement,
        // never shrink below 100% or overwrite the user's saved preference.
        let overflow = relative > 1.001 && (size.x * BASE_ZOOM < 498. || size.y * BASE_ZOOM < 538.);
        if size.x > 1. && size.y > 1. && (self.zoom_pending || overflow) {
            let requested = if self.zoom_pending {
                self.library.zoom
            } else {
                relative
            };
            self.zoom_pending = false;
            let zoom = BASE_ZOOM * requested.clamp(0.9, zoom_limit(size * current_zoom));
            if (zoom - current_zoom).abs() > 0.003 {
                ctx.set_zoom_factor(zoom);
                ctx.request_repaint();
            }
        }
        self.export.poll(ctx);
        while let Ok(action) = self.tray.events.try_recv() {
            use crate::tray::Action::*;
            match action {
                Toggle => self.toggle(),
                Open => {
                    self.tray.set_hidden(frame, false);
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Quit => {
                    self.tray.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        self.tray.playback(self.playing());
        if ctx.input(|i| i.viewport().close_requested())
            && self.tray.available()
            && !self.tray.quitting
            && self.tray.set_hidden(frame, true)
        {
            self.save_session();
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        if self.tray.hidden || size.x < 1. || size.y < 1. {
            self.deck.end_preview();
            self.update_presence();
            return;
        }
        let files = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !files.is_empty() {
            self.files(files)
        }
        if self.dialog.is_none() && !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(Key::Space)) {
                self.toggle()
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.seek(self.pos() - 5.)
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.seek(self.pos() + 5.)
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.focus = false;
                self.narrow_cover = false;
                self.solo = false;
                self.studio = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false))
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::O)) {
                self.file_dialog()
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F)) {
                self.go(Page::Search)
            }
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(self.colors().background))
            .show(ctx, |ui| {
                let win = ui.max_rect();
                let LayoutSize {
                    narrow,
                    width: w,
                    height: h,
                    top,
                    gap,
                    transport,
                } = layout(win.size());
                let collapsed = self.library.hide_lyrics || self.lyrics.missing();
                let auto = terminal::panel_width(w, h, collapsed);
                let space = 2. * w;
                let total = if narrow { w } else { space + gap };
                let x = (win.center().x - total / 2.).round();
                let width = |share: f32| {
                    if narrow {
                        auto
                    } else if share > 0. {
                        split_width(space, share)
                    } else {
                        auto.max(300.).max(space - 810.)
                    }
                };
                if !narrow && !self.solo && self.dialog.is_none() {
                    let flip = self.library.flip;
                    let divider =
                        |width: f32| x + gap / 2. + if flip { space - width } else { width };
                    let center = pos2(divider(width(self.library.cover_share)), top + h / 2.);
                    let (hot, share) =
                        splitter(ui, at(center, gap.max(16.), h), x + gap / 2., space, flip);
                    if let Some(share) = share {
                        self.library.cover_share = share;
                        if !ui.input(|i| i.pointer.primary_down()) {
                            self.dirty();
                        }
                        if share > 0. {
                            let badge = at(pos2(divider(width(share)), center.y - 52.), 96., 26.);
                            let pct = (share * 100.).round() as i32;
                            let left = if flip { 100 - pct } else { pct };
                            let layer = ui
                                .ctx()
                                .layer_painter(LayerId::new(Order::Tooltip, Id::new("ratio")));
                            layer.rect_filled(badge, 12, self.accent());
                            layer.text(
                                badge.center(),
                                Align2::CENTER_CENTER,
                                format!("{left}% · {}%", 100 - left),
                                face(12., true),
                                bg(ui),
                            );
                        }
                    }
                    fill(
                        ui,
                        at(
                            pos2(divider(width(self.library.cover_share)), center.y),
                            3.,
                            if hot { 64. } else { 36. },
                        ),
                        2,
                        if hot { self.accent() } else { rail(ui) },
                    );
                }
                let display_w = width(self.library.cover_share);
                let browser_w = if narrow { w } else { space - display_w };
                self.header(ui, rect(x, top - gap - 35., total, 35.), narrow);
                let display_x = if narrow {
                    win.center().x - display_w / 2.
                } else if self.library.flip {
                    x + total - display_w
                } else {
                    x
                };
                let browser_x = if narrow || self.library.flip {
                    x
                } else {
                    x + total - browser_w
                };
                let display = rect(display_x, top, display_w, h);
                let browser = rect(browser_x, top, browser_w, h);
                let focus = if !narrow && self.library.animations {
                    ctx.animate_bool(Id::new("solo"), self.solo)
                } else {
                    self.solo as u8 as f32
                };
                let focus_h = if narrow {
                    h
                } else {
                    (win.height() - top - gap - transport - 48.).max(h)
                };
                let focus_w = if collapsed {
                    terminal::panel_width(w, focus_h, true)
                } else {
                    total
                };
                let target = rect(win.center().x - focus_w / 2., top, focus_w, focus_h);
                let display = Rect::from_min_max(
                    display.min.lerp(target.min, focus),
                    display.max.lerp(target.max, focus),
                );
                if !self.solo && !(narrow && self.narrow_cover) {
                    let mut pane = child(ui, browser, "pane");
                    pane.multiply_opacity(1. - focus);
                    let ui = &mut pane;
                    fill(ui, browser, 16, panel_color(ui));
                    let mut sub = child(ui, browser, "browser");
                    if self.studio {
                        self.studio_panel(&mut sub, browser.shrink(18.))
                    } else {
                        self.browser(&mut sub, browser.shrink(15.))
                    }
                }
                if !narrow || self.solo || self.narrow_cover {
                    self.terminal(ui, display, self.solo || self.narrow_cover || focus > 0.);
                }
                let controls = rect(x, display.bottom() + gap, total, transport);
                self.transport(ui, controls, narrow);
                if !self.solo && !narrow && focus < 0.05 {
                    self.credits(ui, controls.center().x, controls.bottom() + 18.);
                }
                if pill(
                    ui,
                    at(win.right_bottom() - vec2(43., 23.), 56., 30.),
                    if self.library.english { "RU" } else { "EN" },
                    self.accent(),
                ) {
                    self.library.english = !self.library.english;
                    crate::lang::set(self.library.english);
                    self.tray.translate();
                    self.dirty();
                }
                if let Some((msg, _)) = &self.toast {
                    let bar = at(
                        pos2(win.center().x, controls.top() - 32.),
                        (msg.chars().count() as f32 * 8. + 36.).min(total),
                        38.,
                    );
                    fill(ui, bar, 14, self.accent());
                    center(ui, bar.center(), tr(msg), 13., bg(ui));
                } else if self.updates.ready() && !self.studio {
                    let bar = at(
                        pos2(win.center().x, controls.top() - 32.),
                        390_f32.min(total),
                        38.,
                    );
                    fill(ui, bar, 14, self.accent());
                    center(
                        ui,
                        bar.center(),
                        tr("Обновление готово · Нужен перезапуск"),
                        13.,
                        bg(ui),
                    );
                    if hit(ui, bar).clicked() {
                        self.narrow_cover = false;
                        self.solo = false;
                        self.studio = true;
                        self.studio_tab = 5;
                    }
                }
            });
        self.dialog_ui(ctx);
        self.update_presence();
    }
}
impl App {
    fn heart(&mut self, ui: &mut Ui, p: Pos2, t: &Track) {
        let liked = self.liked(t);
        let b = hit(ui, at(p, 29., 31.)).on_hover_text(tr(if liked {
            "Убрать из избранного"
        } else {
            "В избранное"
        }));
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
        let outline = (0..=32)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 32.;
                p + vec2(
                    16. * a.sin().powi(3),
                    -13. * a.cos() + 5. * (2. * a).cos() + 2. * (3. * a).cos() + (4. * a).cos()
                        - 2.,
                ) * scale
            })
            .collect::<Vec<_>>();
        if liked {
            let mut mesh = Mesh::default();
            mesh.colored_vertex(p, c);
            for &v in &outline {
                mesh.colored_vertex(v, c)
            }
            for i in 1..33 {
                mesh.add_triangle(0, i, i + 1)
            }
            ui.painter().add(Shape::mesh(mesh));
        }
        ui.painter()
            .add(Shape::line(outline, Stroke::new(1.5_f32, c)));
        if b.clicked() {
            self.like(t.clone())
        }
    }
    fn accent(&self) -> C {
        self.colors().accent
    }
    fn tint(&self) -> C {
        self.colors().selection()
    }
    fn thumb(&mut self, ui: &Ui, t: &Track, r: Rect) {
        if let Some(tex) = self.covers.get(&t.key()) {
            Image::from_texture(tex).corner_radius(7).paint_at(ui, r)
        } else {
            self.request_cover(t);
            fill(ui, r, 7, soft(ui));
            icon(ui, r.center(), MUSIC, r.width() * 0.39, self.accent())
        }
    }
    fn header(&mut self, ui: &mut Ui, r: Rect, narrow: bool) {
        let p = r.left_center();
        let mark = ui.painter().text(
            p,
            Align2::LEFT_CENTER,
            "KiZ",
            face(23., true),
            self.accent(),
        );
        ui.painter().text(
            mark.right_center(),
            Align2::LEFT_CENTER,
            "player",
            face(22., true),
            fg(ui),
        );
        if hit(ui, rect(p.x, p.y - 17., 98., 34.))
            .on_hover_text(concat!("KiZplayer ", env!("CARGO_PKG_VERSION")).replace('+', ""))
            .clicked()
        {
            self.go(Page::Home)
        }
        let end = r.right_center();
        if narrow {
            if let Some(i) = tabs(
                ui,
                at(end - vec2(123., 0.), 246., 35.),
                &["Обложка", "Музыка", "Студия"],
                if self.solo || self.narrow_cover {
                    0
                } else if self.studio {
                    2
                } else {
                    1
                },
                self.tint(),
            ) {
                self.solo = false;
                self.narrow_cover = i == 0;
                self.studio = i == 2;
            }
            return;
        }
        if let Some(i) = tabs(
            ui,
            at(end - vec2(111., 0.), 144., 35.),
            &["Плеер", "Студия"],
            if self.solo {
                usize::MAX
            } else {
                self.studio as usize
            },
            self.tint(),
        ) {
            self.solo = !self.solo && i == self.studio as usize;
            self.studio = i == 1;
        }
        if !self.solo
            && tool(
                ui,
                end - vec2(15., 0.),
                "\u{e8a1}",
                "Поменять панели местами",
                muted(ui),
            )
        {
            self.library.flip = !self.library.flip;
            self.dirty()
        }
    }
    fn browser(&mut self, ui: &mut Ui, r: Rect) {
        let x = r.left();
        let w = r.width();
        let a = self.accent();
        let tab = match self.page {
            Page::Home | Page::Search => 0,
            _ => 1,
        };
        if let Some(i) = tabs(
            ui,
            rect(x, r.top(), w, 36.),
            &["Поиск", "Плейлисты"],
            tab,
            self.tint(),
        ) {
            self.go(match i {
                0 => {
                    if self.query.is_empty() {
                        Page::Home
                    } else {
                        Page::Search
                    }
                }
                _ => Page::Liked,
            })
        }
        let y = r.top() + 65.;
        if tab == 0 {
            let source = self.library.source.min(SOURCES.len() - 1);
            let mut picker = child(ui, rect(x, y - 17., 116., 36.), "sources");
            picker.style_mut().visuals.widgets.inactive.corner_radius = 16.into();
            picker.style_mut().spacing.interact_size.y = 34.;
            picker.style_mut().spacing.button_padding.x = 8.;
            ComboBox::from_id_salt("provider")
                .width(114.)
                .selected_text(RichText::new(tr(SOURCES[source])).size(12.))
                .show_ui(&mut picker, |ui| {
                    for i in [ALL, 0, 2, 5, 1, 3, 4] {
                        ui.selectable_value(&mut self.library.source, i, tr(SOURCES[i]));
                    }
                });
            if self.library.source != source {
                self.dirty();
                if !self.query.is_empty() {
                    self.search()
                } else {
                    self.page = Page::Home
                }
            }
            let query = rect(x + 119., y - 17., w - 161., 34.);
            fill(ui, query, 17, soft(ui));
            let input = ui.put(
                query.shrink2(vec2(11., 5.)),
                TextEdit::singleline(&mut self.query)
                    .font(face(14., true))
                    .text_color(fg(ui))
                    .hint_text(
                        RichText::new(tr("Трек или ссылка…"))
                            .color(muted(ui))
                            .size(13.),
                    )
                    .margin(vec2(0., 3.))
                    .frame(false),
            );
            if self.focus_search {
                input.request_focus();
                self.focus_search = false
            }
            let p = pos2(r.right() - 17., y);
            let b = hit(ui, at(p, 34., 34.));
            ui.painter()
                .circle_filled(p, 17., if b.hovered() { fg(ui) } else { a });
            icon(ui, p, SEARCH, 15., bg(ui));
            if b.clicked() || input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.search();
                if self.query.trim().is_empty() {
                    self.go(Page::Home)
                }
            }
            let count;
            label(
                ui,
                pos2(x + 3., y + 36.),
                w - 40.,
                if self.searching {
                    tr("Ищем музыку…")
                } else if self.page == Page::Search && !self.results.is_empty() {
                    count = format!("{}: {}", tr("Найдено"), self.results.len());
                    &count
                } else {
                    tr("Лайк → Плейлисты → Избранное")
                },
                11.7,
                false,
                muted(ui),
            );
            if tool(
                ui,
                pos2(r.right() - 16., y + 36.),
                "\u{e838}",
                "Открыть аудиофайлы · Ctrl+O",
                muted(ui),
            ) {
                self.file_dialog()
            }
        } else {
            let picker_w = w
                - 76.
                - if matches!(self.page, Page::List(_)) {
                    108.
                } else {
                    74.
                };
            let mut area = child(ui, rect(x + 76., y - 17., picker_w, 35.), "choose_list");
            area.spacing_mut().interact_size.y = 34.;
            area.spacing_mut().item_spacing.y = 4.;
            area.visuals_mut().selection.bg_fill = self.tint();
            let current = match self.page {
                Page::List(i) => self.library.lists[i].name.clone(),
                Page::Queue => tr("Очередь").into(),
                Page::Files => tr("Мои файлы").into(),
                _ => format!("♥  {}  ·  {}", tr("Избранное"), self.library.liked.len()),
            };
            ComboBox::from_id_salt("library")
                .width(picker_w)
                .truncate()
                .height(258.)
                .selected_text(current)
                .show_ui(&mut area, |ui| {
                    ui.set_width(picker_w - 16.);
                    ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                    for (page, name) in [
                        (Page::Liked, "Избранное"),
                        (Page::Queue, "Очередь"),
                        (Page::Files, "Мои файлы"),
                    ] {
                        ui.selectable_value(
                            &mut self.page,
                            page,
                            format!(
                                "{}  ·  {}",
                                tr(name),
                                match page {
                                    Page::Liked => self.library.liked.len(),
                                    Page::Queue => self.queue.len(),
                                    _ => self.library.files.len(),
                                }
                            ),
                        );
                    }
                    if !self.library.lists.is_empty() {
                        ui.separator();
                    }
                    for (i, l) in self.library.lists.iter().enumerate() {
                        ui.selectable_value(
                            &mut self.page,
                            Page::List(i),
                            format!("{}  ·  {}", l.name, l.tracks.len()),
                        );
                    }
                });
            if let Page::List(i) = self.page {
                if tool(
                    ui,
                    pos2(r.right() - 84., y),
                    "\u{e70f}",
                    "Переименовать",
                    muted(ui),
                ) {
                    self.name = self.library.lists[i].name.clone();
                    self.dialog = Some(Dialog::Rename(i))
                }
                if tool(
                    ui,
                    pos2(r.right() - 50., y),
                    "\u{e74d}",
                    "Удалить плейлист",
                    muted(ui),
                ) {
                    self.dialog = Some(Dialog::Delete(i))
                }
            } else if tool(
                ui,
                pos2(r.right() - 50., y),
                "\u{e8b7}",
                "Открыть файлы",
                muted(ui),
            ) {
                self.file_dialog()
            }
            if tool(ui, pos2(r.right() - 16., y), PLUS, "Новый плейлист", a) {
                self.name.clear();
                self.dialog = Some(Dialog::Create(None))
            }
            let button = rect(x, y - 17., 68., 34.);
            let play = hit(ui, button).on_hover_text(tr("Слушать вперемешку"));
            fill(ui, button, 17, if play.hovered() { fg(ui) } else { a });
            let p = button.center() - vec2(13., 0.);
            ui.painter().add(Shape::convex_polygon(
                vec![p + vec2(-4., -7.), p + vec2(7., 0.), p + vec2(-4., 7.)],
                bg(ui),
                Stroke::NONE,
            ));
            // Draw the crossed arrows explicitly: the Linux icon fallback is ⇆.
            let c = button.center() + vec2(11., 0.);
            let stroke = Stroke::new(1.9_f32, bg(ui));
            for sign in [-1_f32, 1.] {
                let point = |dx, dy: f32| c + vec2(dx, sign * dy);
                ui.painter().add(Shape::line(
                    vec![
                        point(-10., -6.),
                        point(-6., -6.),
                        point(4., 6.),
                        point(10., 6.),
                    ],
                    stroke,
                ));
                ui.painter().add(Shape::line(
                    vec![point(7., 3.), point(10., 6.), point(7., 9.)],
                    stroke,
                ));
            }
            if play.clicked() {
                self.shuffle_play()
            }
            let half = (w - 8.) / 2.;
            if pill(ui, rect(x, y + 25., half, 32.), tr("Импорт по ссылке"), a) {
                self.dialog = Some(Dialog::Import)
            }
            let cache_rect = rect(x + half + 8., y + 25., half, 32.);
            if let Some(job) = &mut self.cache {
                let finished = job.finished;
                let text = if finished {
                    tr("Ошибки загрузки").to_owned()
                } else if job.cancel {
                    tr("Остановка…").to_owned()
                } else {
                    format!("{} / {}  ×", job.total - job.pending.len(), job.total)
                };
                if pill(ui, cache_rect, &text, a) {
                    if finished {
                        self.dialog = Some(Dialog::CacheReport)
                    } else {
                        job.cancel = true
                    }
                }
            } else if pill(ui, cache_rect, tr("Кэшировать всё"), a) {
                self.cache_tracks(self.tracks());
            }
        }
        // Avoid cloning hundreds of strings on every spectrum frame.
        let search_page = self.page == Page::Search;
        let tracks = if search_page {
            std::mem::take(&mut self.results)
        } else {
            self.tracks()
        };
        let top = y + if tab == 1 { 65. } else { 53. };
        let mut list = child(ui, rect(x, top, w, r.bottom() - top), "results");
        list.spacing_mut().item_spacing.y = 0.;
        if tracks.is_empty() {
            let msg = if tab == 1 {
                "Список пуст"
            } else if self.searching {
                "Поиск…"
            } else {
                "Ничего не найдено"
            };
            center(&list, list.max_rect().center(), msg, 14., muted(ui));
            return;
        }
        let mut remove = None;
        ScrollArea::vertical()
            .id_salt(("results", tab, self.search_id))
            .show_rows(&mut list, 51., tracks.len(), |ui, range| {
                for i in range {
                    let selected = self.library.selected(&tracks[i]).clone();
                    let t = &selected;
                    let on = self.current.same(t);
                    let (row, _) = ui.allocate_exact_size(vec2(w - 5., 51.), Sense::hover());
                    let cy = row.center().y;
                    let edge = row.right();
                    let removable = tab == 1 && self.page != Page::Liked;
                    let main = rect(
                        row.left(),
                        cy - 23.,
                        row.width() - if removable { 65. } else { 34. },
                        46.,
                    );
                    let button = ui
                        .interact(main, ui.id().with(("play", i)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if on || button.hovered() {
                        fill(ui, main, 10, if on { self.tint() } else { soft(ui) })
                    }
                    self.thumb(ui, t, rect(x + 6., cy - 17., 34., 34.));
                    label(
                        ui,
                        pos2(x + 50., cy - 9.),
                        main.width() - 105.,
                        &t.title,
                        13.4,
                        true,
                        fg(ui),
                    );
                    label(
                        ui,
                        pos2(x + 50., cy + 9.),
                        main.width() - 104.,
                        &format!("{} · {}", t.artist, tr(t.origin())),
                        11.7,
                        false,
                        muted(ui),
                    );
                    if t.duration > 0 {
                        center(
                            ui,
                            pos2(main.right() - 26., cy),
                            &clock(t.duration as f64),
                            11.4,
                            muted(ui),
                        )
                    }
                    if button.clicked() {
                        self.select_queue(tracks.clone(), i);
                        if on && self.deck.active() {
                            self.toggle()
                        } else {
                            self.start_exact(t.clone())
                        }
                    }
                    button.context_menu(|ui| {
                        if !t.same(&tracks[i]) && ui.button(tr("Вернуть оригинал")).clicked()
                        {
                            let active = self.original().same(&tracks[i]);
                            self.library.replacements.remove(&tracks[i].key());
                            self.library.local_choices.remove(&tracks[i].key());
                            if active {
                                self.start_exact(tracks[i].clone());
                            }
                            self.save_choice();
                            ui.close_menu();
                        }
                        if matches!(self.page, Page::List(_) | Page::Queue | Page::Liked)
                            && ui.button(tr("Заменить трек…")).clicked()
                        {
                            let original = if on && self.original().same(&tracks[i]) {
                                self.replacement_query()
                            } else {
                                &tracks[i]
                            };
                            self.dialog =
                                Some(replace::Picker::track(self.page, i, original, &self.ctx));
                            ui.close_menu()
                        }
                        if ui.button(tr("В плейлист…")).clicked() {
                            self.dialog = Some(Dialog::Add(tracks[i].clone()));
                            ui.close_menu()
                        }
                        if ui.button(tr("В очередь")).clicked() {
                            self.queue.push(tracks[i].clone());
                            ui.close_menu()
                        }
                        if ui
                            .button(tr(if self.liked(&tracks[i]) {
                                "Убрать из избранного"
                            } else {
                                "В избранное"
                            }))
                            .clicked()
                        {
                            self.like(tracks[i].clone());
                            ui.close_menu()
                        }
                    });
                    let p = pos2(edge - 14., cy);
                    self.heart(
                        ui,
                        if removable { p - vec2(31., 0.) } else { p },
                        &tracks[i],
                    );
                    if removable && tool(ui, p, CLOSE, "Убрать из списка", muted(ui))
                    {
                        remove = Some(i)
                    }
                }
            });
        if search_page {
            self.results = tracks;
        }
        if let Some(i) = remove {
            match self.page {
                Page::List(n) => {
                    self.library.lists[n].tracks.remove(i);
                }
                Page::Queue => {
                    self.queue.remove(i);
                    self.reset_shuffle();
                    self.cursor = self.cursor.and_then(|j| {
                        if j == i {
                            None
                        } else if j > i {
                            Some(j - 1)
                        } else {
                            Some(j)
                        }
                    });
                }
                Page::Files => {
                    self.library.files.remove(i);
                }
                Page::Liked => {
                    self.library.liked.remove(i);
                }
                _ => {}
            }
            self.dirty()
        }
    }
    fn transport(&mut self, ui: &mut Ui, r: Rect, narrow: bool) {
        fill(ui, r, 16, panel_color(ui));
        let a = self.accent();
        let t = self.current.clone();
        let y = r.top() + 36.;
        let cx = r.center().x;
        let x = r.left() + 18.;
        let end = r.right() - 18.;
        self.thumb(ui, &t, rect(x, y - 23., 46., 46.));
        if let Some(link) = t.link() {
            if hit(ui, rect(x, y - 23., 46., 46.))
                .on_hover_text(tr("Открыть трек"))
                .clicked()
            {
                ui.ctx().open_url(OpenUrl::new_tab(link))
            }
        }
        let artist = if self.deck.tab.is_some() {
            tr(if self.busy {
                "Ожидание вкладки…"
            } else {
                "Звук в браузере"
            })
        } else if self.busy {
            tr("Загрузка…")
        } else {
            &t.artist
        };
        let width = |text: &str, size, bold| {
            ui.painter()
                .layout_no_wrap(text.into(), face(size, bold), fg(ui))
                .size()
                .x
        };
        let text_width = width(&t.title, 15.5, true)
            .max(width(artist, 12.8, false))
            .min(if narrow {
                (end - x - 313.).max(1.)
            } else {
                (cx - x - 270.).max(1.)
            });
        let heart_x = x + 59. + text_width.ceil() + 24.;
        self.heart(ui, pos2(heart_x, y), &self.original().clone());
        label(
            ui,
            pos2(x + 59., y - 10.),
            text_width.ceil(),
            &t.title,
            15.5,
            true,
            fg(ui),
        );
        label(
            ui,
            pos2(x + 59., y + 11.),
            text_width.ceil(),
            artist,
            12.8,
            false,
            muted(ui),
        );
        if tool(
            ui,
            pos2(heart_x + 32., y),
            PLUS,
            "Добавить в плейлист",
            muted(ui),
        ) {
            self.dialog = Some(Dialog::Add(self.original().clone()))
        }
        let meta_y = y;
        let y = if narrow { r.top() + 84. } else { y };
        if tool(ui, pos2(cx - 101., y), "\u{e892}", "Предыдущий", muted(ui)) {
            self.step(-1)
        }
        for sign in [-1., 1.] {
            let p = pos2(cx + sign * 54., y);
            let b = hit(ui, at(p, 34., 34.)).on_hover_text(tr(if sign < 0. {
                "Назад на 5 секунд"
            } else {
                "Вперёд на 5 секунд"
            }));
            skip_icon(ui, p, sign, if b.hovered() { fg(ui) } else { muted(ui) });
            if b.clicked() {
                self.seek(self.pos() + sign as f64 * 5.)
            }
        }
        let play = at(pos2(cx, y), 51., 41.);
        let b = hit(ui, play).on_hover_text(tr(if self.busy {
            "Отменить"
        } else {
            "Пуск / пауза · Пробел"
        }));
        fill(
            ui,
            play,
            16,
            if b.hovered() { hover(ui) } else { self.tint() },
        );
        if self.busy {
            icon(ui, play.center(), CLOSE, 15., fg(ui))
        } else if self.playing() {
            for off in [-4., 4.] {
                fill(ui, at(pos2(cx + off, y), 4., 15.), 1, fg(ui))
            }
        } else {
            ui.painter().add(Shape::convex_polygon(
                vec![
                    pos2(cx - 5., y - 8.),
                    pos2(cx - 5., y + 8.),
                    pos2(cx + 8., y),
                ],
                fg(ui),
                Stroke::NONE,
            ));
        }
        if b.clicked() {
            self.toggle()
        }
        if tool(ui, pos2(cx + 101., y), "\u{e893}", "Следующий", muted(ui)) {
            self.step(1)
        }
        if tool(
            ui,
            pos2(if narrow { cx - 153. } else { end - 223. }, y),
            "\u{e8b1}",
            "Перемешать",
            if self.library.shuffle { a } else { muted(ui) },
        ) {
            self.library.shuffle = !self.library.shuffle;
            self.reset_shuffle();
            self.dirty()
        }
        let p = pos2(if narrow { cx + 153. } else { end - 190. }, y);
        let tip = match self.library.repeat {
            Repeat::Off => "Повтор выключен",
            Repeat::All => "Повтор плейлиста",
            Repeat::One => "Повтор трека",
        };
        let repeat = hit(ui, at(p, 30., 30.)).on_hover_text(tr(tip));
        if repeat.hovered() {
            fill(ui, repeat.rect, 15, soft(ui))
        }
        let color = if self.library.repeat != Repeat::Off {
            a
        } else if repeat.hovered() {
            fg(ui)
        } else {
            muted(ui)
        };
        let stroke = Stroke::new(1.45_f32, color);
        for sign in [-1., 1.] {
            let v = |x, y| p + vec2(x, y) * sign;
            ui.painter().add(Shape::line(
                vec![
                    v(-8., 1.),
                    v(-8., -3.),
                    v(-7., -5.),
                    v(-5., -6.),
                    v(6., -6.),
                ],
                stroke,
            ));
            ui.painter().add(Shape::line(
                vec![v(3., -9.), v(6., -6.), v(3., -3.)],
                stroke,
            ));
        }
        if self.library.repeat == Repeat::One {
            ui.painter()
                .text(p, Align2::CENTER_CENTER, "1", face(10., true), color);
        }
        if repeat.clicked() {
            self.library.repeat = self.library.repeat.next();
            self.dirty()
        }
        let y = meta_y;
        {
            if tool(
                ui,
                pos2(end - 154., y),
                if self.library.volume == 0. {
                    "\u{e74f}"
                } else {
                    "\u{e767}"
                },
                "Звук",
                muted(ui),
            ) {
                if self.library.volume == 0. {
                    self.volume(self.stored_volume)
                } else {
                    self.volume(0.)
                }
            }
            if let Some(v) = slider(
                ui,
                rect(end - 133., y - 12., 52., 24.),
                self.library.volume,
                a,
                true,
            ) {
                self.volume(v)
            }
            let mut percent = (self.library.volume * 100.).round() as u8;
            let bounds = rect(end - 76., y - 14., 46., 28.);
            let mut field = child(ui, bounds, "volume-percent");
            field.spacing_mut().button_padding = vec2(1., 1.);
            field.spacing_mut().interact_size = bounds.size();
            field.style_mut().override_font_id = Some(face(12.5, true));
            let idle = &mut field.visuals_mut().widgets.inactive;
            idle.weak_bg_fill = C::TRANSPARENT;
            idle.bg_stroke = Stroke::NONE;
            idle.fg_stroke.color = if percent == 0 { muted(ui) } else { a };
            let value = field
                .put(
                    bounds,
                    DragValue::new(&mut percent)
                        .range(0..=100)
                        .speed(1.)
                        .suffix("%"),
                )
                .on_hover_text(tr("Громкость · нажмите для ввода или тяните"));
            if value.changed() {
                self.volume(percent as f32 / 100.);
            }
        }
        if tool(
            ui,
            pos2(end - 10., y),
            if self.focus { "\u{e73f}" } else { "\u{e740}" },
            "Полный экран · Esc",
            muted(ui),
        ) {
            self.focus = !self.focus;
            self.ctx
                .send_viewport_cmd(ViewportCommand::Fullscreen(self.focus))
        }
        let pos = self.pos();
        let dur = self.deck.duration;
        let sy = r.bottom() - 26.;
        for (xx, time) in [(x + 18., pos), (end - 18., dur)] {
            ui.painter().text(
                pos2(xx, sy),
                Align2::CENTER_CENTER,
                clock(time),
                FontId::monospace(12.5),
                muted(ui),
            );
        }
        if let Some(v) = slider(
            ui,
            rect(x + 53., sy - 12., end - x - 106., 24.),
            (pos / dur.max(1.)) as f32,
            a,
            false,
        ) {
            self.seek(dur * v as f64)
        }
    }
    fn credits(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let a = self.accent();
        let painter = ui.painter();
        let question = painter.layout_no_wrap(
            tr("Обложка выглядит не так?").into(),
            face(11.8, false),
            muted(ui),
        );
        let action = painter.layout_no_wrap(tr("Сменить стиль").into(), face(11.8, true), a);
        let gap = 6.;
        let start = x - (question.size().x + gap + action.size().x) / 2.;
        let link = Rect::from_min_size(
            pos2(start + question.size().x + gap, y - action.size().y / 2.),
            action.size(),
        );
        painter.galley(pos2(start, y - question.size().y / 2.), question, muted(ui));
        painter.galley(link.min, action, a);
        if hit(ui, link.expand(3.))
            .on_hover_text(tr(ART[self.library.art % ART.len()]))
            .clicked()
        {
            self.cycle()
        }
        let source = &self.lyrics.source;
        if !self.lyrics.lines.is_empty() {
            center(
                ui,
                pos2(x, y + 18.),
                &format!("{} · {}", tr("Текст предоставлен"), tr(source)),
                11.4,
                muted(ui),
            )
        }
        let project = ui.painter().text(
            pos2(x, y + 36.),
            Align2::CENTER_CENTER,
            "KiZplayer · GitHub",
            face(11.5, false),
            a,
        );
        if hit(ui, project.expand(3.)).clicked() {
            self.ctx
                .open_url(OpenUrl::new_tab("https://github.com/kitrochii/KiZplayer"))
        }
    }
    fn cycle(&mut self) {
        self.library.art = (self.library.art + 1) % ART.len();
        self.dirty()
    }
    fn eq_presets(&mut self, ui: &mut Ui) {
        use crate::equalizer::PRESETS;
        let eq = self.library.eq;
        let custom = self
            .library
            .active_preset
            .clone()
            .filter(|name| self.library.eq_presets.get(name) == Some(&eq));
        let title = custom.as_deref().unwrap_or_else(|| {
            PRESETS
                .iter()
                .find(|(_, gains)| *gains == eq)
                .map_or(tr("Вручную"), |(name, _)| tr(name))
        });
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("eq-presets")
                .width((ui.available_width() - 140.).clamp(130., 240.))
                .height(350.)
                .selected_text(title)
                .show_ui(ui, |ui| {
                    for &(name, gains) in PRESETS {
                        if ui
                            .selectable_label(custom.is_none() && eq == gains, tr(name))
                            .clicked()
                        {
                            self.library.eq = gains;
                            self.library.active_preset = None;
                        }
                    }
                    if !self.library.eq_presets.is_empty() {
                        ui.separator();
                        for (name, gains) in &self.library.eq_presets {
                            if ui
                                .selectable_label(custom.as_ref() == Some(name), name.as_str())
                                .clicked()
                            {
                                self.library.eq = *gains;
                                self.library.active_preset = Some(name.clone());
                            }
                        }
                    }
                });
            if ui.button(tr("Сохранить как…")).clicked() {
                self.preset_name = Some(String::new());
            }
            if let Some(name) = &custom {
                if ui.button(tr("Удалить")).clicked() {
                    self.library.eq_presets.remove(name);
                    self.library.active_preset = None;
                    self.dirty();
                }
            }
        });
        if let Some(mut name) = self.preset_name.take() {
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut name)
                        .desired_width(135.)
                        .char_limit(26)
                        .hint_text(tr("Название")),
                );
                let key = name.trim();
                let allowed = !key.is_empty()
                    && !PRESETS.iter().any(|(n, _)| {
                        n.eq_ignore_ascii_case(key) || tr(n).eq_ignore_ascii_case(key)
                    });
                let label = if self.library.eq_presets.contains_key(key) {
                    "Перезаписать"
                } else {
                    "Сохранить"
                };
                if ui.add_enabled(allowed, Button::new(tr(label))).clicked() {
                    self.library.eq_presets.insert(key.into(), self.library.eq);
                    self.library.active_preset = Some(key.into());
                    self.dirty();
                    close = true;
                }
                close |= ui.button(tr("Отменить")).clicked();
            });
            if !close {
                self.preset_name = Some(name);
            }
        }
    }
    fn studio_panel(&mut self, ui: &mut Ui, r: Rect) {
        let mut area = child(ui, r, "studio");
        let a = self.accent();
        let names = ["Звук", "Вид", "Текст", "Видео", "Сервисы", "Система"];
        let columns = if r.width() < 420. { 3 } else { 6 };
        area.spacing_mut().item_spacing.y = 5.;
        for (row, group) in names.chunks(columns).enumerate() {
            let (bar, _) = area.allocate_exact_size(vec2(r.width(), 33.), Sense::hover());
            let selected = self.studio_tab.wrapping_sub(row * columns);
            let choice = area
                .push_id(row, |ui| tabs(ui, bar, group, selected, self.tint()))
                .inner;
            if let Some(i) = choice {
                self.studio_tab = row * columns + i;
            }
        }
        area.add_space(7.);
        ScrollArea::vertical()
            .id_salt(("settings", self.studio_tab))
            .auto_shrink([false, false])
            .show(&mut area, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                ui.spacing_mut().button_padding = vec2(12., 6.);
                ui.spacing_mut().interact_size.y = 29.;
                ui.visuals_mut().selection.bg_fill = self.tint();
                match self.studio_tab {
                    0 => {
                        ui.horizontal(|ui| {
                            ui.heading(tr("Эквалайзер"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button(tr("Сброс")).clicked() {
                                    self.library.active_preset = None;
                                    self.library.eq = [0; 5]
                                }
                            });
                        });
                        self.eq_presets(ui);
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 32.) / 5.;
                            for (i, hz) in crate::equalizer::HZ.into_iter().enumerate() {
                                ui.allocate_ui_with_layout(
                                    vec2(w, 130.),
                                    Layout::top_down(Align::Center),
                                    |ui| {
                                        let (r, b) = ui.allocate_exact_size(
                                            vec2(w, 130.),
                                            Sense::click_and_drag(),
                                        );
                                        let b = b.on_hover_cursor(CursorIcon::ResizeVertical);
                                        let c = r.center();
                                        let gain = &mut self.library.eq[i];
                                        if b.double_clicked() {
                                            *gain = 0
                                        } else if let Some(p) = b.interact_pointer_pos() {
                                            *gain =
                                                ((c.y - p.y) * 12. / 39.).round().clamp(-12., 12.)
                                                    as i8;
                                        }
                                        let dy = -(*gain as f32) * 39. / 12.;
                                        fill(ui, at(c, 5., 83.), 3, rail(ui));
                                        fill(
                                            ui,
                                            at(c + vec2(0., dy / 2.), 5., dy.abs() + 1.),
                                            3,
                                            a,
                                        );
                                        fill(
                                            ui,
                                            at(c + vec2(0., dy), 24., 9.),
                                            5,
                                            if b.hovered() || b.dragged() {
                                                fg(ui)
                                            } else {
                                                a
                                            },
                                        );
                                        center(
                                            ui,
                                            c - vec2(0., 57.),
                                            &format!("{gain:+} dB"),
                                            12.,
                                            a,
                                        );
                                        let freq = if hz < 1000 {
                                            format!("{hz} Hz")
                                        } else {
                                            format!("{} kHz", hz / 1000)
                                        };
                                        center(ui, c + vec2(0., 57.), &freq, 12., muted(ui));
                                    },
                                );
                            }
                        });
                        self.deck.spectrum.eq.set(self.library.eq);
                        ui.separator();
                        ui.heading(tr("Качество загрузки"));
                        ui.horizontal_wrapped(|ui| {
                            for (i, name) in
                                [tr("Лучшее"), "96 kbps", "64 kbps"].into_iter().enumerate()
                            {
                                ui.selectable_value(&mut self.library.quality, i as u8, name);
                            }
                        });
                        ui.small(tr(
                            "Для новых загрузок YouTube Music, SoundCloud и Bandcamp.",
                        ));
                    }
                    4 => {
                        ui.heading(tr("Подключение"));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr("Сеть и диагностика")).clicked() {
                                self.dialog = Some(Dialog::Network)
                            }
                            if ui.button(tr("Вход через браузер")).clicked() {
                                self.dialog = Some(Dialog::Accounts);
                            }
                        });
                        ui.separator();
                        self.services_panel(ui);
                    }
                    3 => self.export_panel(ui),
                    5 => {
                        if self.updates.panel(ui, &mut self.library.auto_update, a) {
                            self.dirty();
                        }
                        if self.updates.restart {
                            self.tray.quitting = true;
                            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                        }
                        ui.separator();
                        ui.heading(tr("Интерфейс"));
                        ui.checkbox(&mut self.library.captions, tr("Подписи COVER и LYRICS"));
                        ui.checkbox(&mut self.library.animations, tr("Анимации интерфейса"));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Масштаб"));
                            let screen = ui.ctx().screen_rect().size() * ui.ctx().zoom_factor();
                            let max = zoom_limit(screen);
                            let current = ui.ctx().zoom_factor() / BASE_ZOOM;
                            if ui.button("−").clicked() {
                                self.zoom_pending = true;
                                self.library.zoom = (current - 0.1).max(0.9)
                            }
                            if ui
                                .button(format!("{:.0}%", current * 100.))
                                .on_hover_text("Ctrl + 0")
                                .clicked()
                            {
                                self.zoom_pending = true;
                                self.library.zoom = 1.
                            }
                            if ui.button("+").clicked() {
                                self.zoom_pending = true;
                                self.library.zoom = (current + 0.1).min(max)
                            }
                            ui.small("Ctrl + / −");
                        });
                        ui.separator();
                        ui.heading(tr("Панели"));
                        ui.horizontal_wrapped(|ui| {
                            for (value, text) in [
                                (0., "Авто"),
                                (0.4, "40 / 60"),
                                (0.5, "50 / 50"),
                                (0.6, "60 / 40"),
                            ] {
                                ui.selectable_value(&mut self.library.cover_share, value, tr(text));
                            }
                        });
                        ui.checkbox(&mut self.library.flip, tr("Поменять панели местами"));
                    }
                    1 => {
                        self.theme_settings(ui);
                        ui.separator();
                        ui.heading(tr("Обложка"));
                        ui.horizontal_wrapped(|ui| {
                            for (i, name) in ART.iter().enumerate() {
                                ui.selectable_value(&mut self.library.art, i, tr(name));
                            }
                        });
                        ui.add(
                            Slider::new(&mut self.library.density, 22..=94)
                                .text(tr("Ширина сетки")),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr("Выбрать изображение")).clicked() {
                                self.choose_cover(false)
                            }
                            if self.library.custom_art.contains_key(&self.current.key())
                                && ui.button(tr("Вернуть обложку")).clicked()
                            {
                                self.choose_cover(true)
                            }
                        });
                    }
                    _ => {
                        ui.heading(tr("Текст"));
                        if ui
                            .checkbox(
                                &mut self.library.adaptive_lyrics,
                                tr("Цвет текста по обложке"),
                            )
                            .changed()
                        {
                            self.dirty();
                        }
                        if ui
                            .checkbox(&mut self.library.hide_lyrics, tr("Скрыть текст в плеере"))
                            .changed()
                        {
                            self.dirty();
                        }
                        ui.horizontal_wrapped(|ui| {
                            for (i, s) in ["По буквам", "По словам", "Целиком"].iter().enumerate()
                            {
                                ui.selectable_value(&mut self.library.reveal, i, tr(s));
                            }
                        });
                        ui.horizontal(|ui| {
                            for (i, s) in ["Слева", "По центру", "Справа"].iter().enumerate()
                            {
                                ui.selectable_value(&mut self.library.align, i, tr(s));
                            }
                        });
                        ui.add(
                            Slider::new(&mut self.library.scale, 0.8..=1.45)
                                .text(tr("Размер текста")),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr("Открыть LRC / TXT")).clicked() {
                                self.import_lyrics()
                            }
                            if ui.button(tr("Весь текст")).clicked() {
                                self.dialog = Some(Dialog::Lyrics)
                            }
                            if ui
                                .add_enabled(!self.finder.pending, Button::new(tr("Автопоиск")))
                                .clicked()
                            {
                                self.refresh_lyrics(true)
                            }
                        });
                    }
                }
            });
        if ui.input(|i| i.pointer.any_released() || i.key_pressed(Key::Enter)) {
            self.dirty()
        }
    }
    fn dialog_ui(&mut self, ctx: &Context) {
        let Some(mut dlg) = self.dialog.take() else {
            return;
        };
        let mut close = false;
        let mut next = None;
        let modal = Modal::new(Id::new(("dialog",std::mem::discriminant(&dlg)))).show(ctx, |ui| {
            let width:f32=if matches!(dlg,Dialog::Replace(_)|Dialog::Import|Dialog::CacheReport|Dialog::Lyrics|Dialog::Accounts){440.}else{365.};
            ui.set_width(width.min(ctx.screen_rect().width()-36.));
            // A short previous dialog must not cap a new scroll area's height.
            ui.set_max_height((ctx.screen_rect().height()-40.).max(150.));
            ui.spacing_mut().interact_size.y=30.;
            ui.spacing_mut().item_spacing = vec2(9., 11.);
            let title = match &dlg {
                Dialog::Replace(_)=>"Заменить трек",
                Dialog::Network=>"Сеть и диагностика",
                Dialog::Accounts=>"Вход через браузер",
                Dialog::Unavailable(..)=>"Не удалось загрузить трек",
                Dialog::CacheReport=>"Ошибки загрузки",
                Dialog::Import => "Импорт по ссылке",
                Dialog::Lyrics => "Текст песни",
                Dialog::Create(_) => "Создать плейлист",
                Dialog::Rename(_) => "Переименовать",
                Dialog::Delete(_) => "Удалить плейлист?",
                Dialog::Add(_) => "Добавить в плейлист",
            };
            let (header,_)=ui.allocate_exact_size(vec2(ui.available_width(),32.),Sense::hover());
            let url=match &dlg{Dialog::Unavailable(t,_)=>t.link(),_=>None};
            let heading=tr(title);
            let font=face(18.,true);
            if let (Some(url),Some((prefix,word)))=(url,heading.rsplit_once(' ')){
                let width=ui.painter().layout_no_wrap(heading.into(),font.clone(),fg(ui)).size().x;
                let start=header.center()-vec2(width/2.,0.);
                let text=ui.painter().text(start,Align2::LEFT_CENTER,format!("{prefix} "),font.clone(),fg(ui));
                let link=ui.painter().text(text.right_center(),Align2::LEFT_CENTER,word,font,self.accent());
                let b=hit(ui,link.expand(3.)).on_hover_text(tr("Открыть трек"));
                ui.painter().line_segment([link.left_bottom(),link.right_bottom()],Stroke::new(1_f32,if b.hovered(){fg(ui)}else{self.accent()}));
                if b.clicked(){ctx.open_url(OpenUrl::new_tab(url));}
            }else{
                ui.painter().text(header.center(),Align2::CENTER_CENTER,heading,font,fg(ui));
            }
            if ui.put(at(header.right_center()-vec2(15.,0.),30.,30.),Button::new("×")).clicked(){close=true;}
            ui.separator();
            ScrollArea::vertical().id_salt(("dialog-body",std::mem::discriminant(&dlg)))
                .max_height((ctx.screen_rect().height()-105.).max(100.)).show(ui,|ui|ui.vertical_centered(|ui|{
            match &mut dlg {
                Dialog::Accounts=>close |= self.accounts_panel(ui),
                Dialog::Import => {
                    close |= self.import_panel(ui);
                    if self.dialog.is_some(){next=self.dialog.take();close=true;}
                }
                Dialog::Replace(picker)=>{
                    if let Some(t)=picker.show(ui,self){
                        self.deck.end_preview();
                        picker.apply(self,t);
                        close=true;
                    }
                }
                Dialog::Network=>{
                    ui.label(tr("Локальный HTTP-прокси VPN"));
                    ui.small(tr("Укажите порт HTTP или Mixed из приложения VPN. Оставьте пустым для системных настроек. Расширение браузера не меняет сеть плеера."));
                    ui.small(tr("VPN в режиме TUN: порт не нужен. Если мешает системный прокси, включите «Напрямую». Маршрут задаёт VPN."));
                    if ui.checkbox(&mut self.library.direct,tr("Напрямую, без системного прокси")).changed(){
                        network(self.library.proxy_port,self.library.fallback,self.library.direct);
                        self.dirty();
                    }
                    ui.horizontal(|ui|{
                        ui.label("127.0.0.1 :");
                        ui.add_enabled(!self.checking&&!self.library.direct,TextEdit::singleline(&mut self.proxy_input).hint_text("7890").desired_width(95.).char_limit(5));
                    });
                    let port=if self.proxy_input.is_empty(){Some(0)}else{self.proxy_input.parse::<u16>().ok().filter(|n|*n!=0)};
                    if port.is_none(){ui.colored_label(self.accent(),tr("Порт от 1 до 65535"));}
                    if ui.checkbox(&mut self.library.fallback,tr("Искать замену автоматически")).changed(){
                        network(self.library.proxy_port,self.library.fallback,self.library.direct);
                        self.dirty();
                    }
                    ui.small(tr("Проверка временно скачает по одной записи из трёх каталогов."));
                    ui.horizontal_wrapped(|ui|{
                        for run in [false,true]{
                            let name=if run{"Применить и проверить"}else{"Сохранить"};
                            if ui.add_enabled(!self.checking&&port.is_some(),Button::new(tr(name))).clicked(){
                                self.library.proxy_port=port.unwrap();
                                network(self.library.proxy_port,self.library.fallback,self.library.direct);
                                self.dirty();
                                if run{self.check_network()}else{self.report.clear();close=true;}
                            }
                        }
                    });
                    if self.checking{ui.label(tr("Проверяем поиск и загрузку…"));}
                    for (service,status) in &self.report{
                        ui.label(format!("{service}: {}",tr(status)));
                    }
                    if !self.report.is_empty() && ui.button(tr("Скопировать отчёт")).clicked(){
                        ctx.copy_text(self.report.iter().map(|(s,v)|format!("{s}: {}",tr(v))).collect::<Vec<_>>().join("\n"));
                    }
                }
                Dialog::Unavailable(t,reason)=>{
                    if let Some(left)=self.skip_seconds(){
                        ui.small(format!("{} {left} {}",tr("Следующий трек через"),tr("сек.")));
                    }
                    ui.label(RichText::new(format!("{} — {}",t.artist,t.title)).strong());
                    ui.label(RichText::new(tr(reason)).color(muted(ui)));
                    if crate::browser::target(t).is_some() && ui.button(tr("Вход через браузер")).clicked(){
                        next=Some(Dialog::Accounts);close=true;
                    }
                    if let Some(action)=symbols::actions(ui,self.accent()){
                        match action{
                            0=>next=Some(Dialog::Network),
                            1=>self.start_exact(t.clone()),
                            2=>next=Some(replace::Picker::alternate(t,self.replacement_query(),&self.ctx)),
                            _=>if self.queue.len()>1{self.step(1)},
                        }
                        close=true;
                    }
                }
                Dialog::CacheReport=>{
                    if let Some(job)=&self.cache{
                        ScrollArea::vertical().min_scrolled_height(190.).max_height(240.).show(ui,|ui|{
                            for (t,error) in &job.failed{
                                let title=format!("{} — {}",t.artist,t.title);
                                if let Some(url)=t.link(){ui.hyperlink_to(title,url);}else{ui.label(title);}
                                ui.small(tr(error));
                            }
                        });
                        if ui.button(tr("Повторить")).clicked(){
                            let tracks=job.failed.iter().map(|(t,_)|t.clone()).collect();
                            self.cache=None;
                            self.cache_tracks(tracks);
                            close=true
                        }
                    }
                }
                Dialog::Lyrics => {
                    let list_height=(ctx.screen_rect().height()-if self.finder.status.is_empty(){256.}else{297.}).clamp(160.,590.);
                    let title=ui.add(TextEdit::singleline(&mut self.finder.title).hint_text(tr("Название песни")).desired_width(f32::INFINITY).char_limit(180));
                    ui.horizontal(|ui|{
                        let artist=ui.add(TextEdit::singleline(&mut self.finder.artist).hint_text(tr("Исполнитель (необязательно)")).desired_width(ui.available_width()-183.).char_limit(150));
                        if ui.add_enabled(!self.finder.pending && !self.finder.title.trim().is_empty(),Button::new(tr("Найти"))).clicked()
                            || ((title.lost_focus() || artist.lost_focus()) && ui.input(|i|i.key_pressed(Key::Enter))) {
                            self.find_words();
                        }
                        if ui.add_enabled(!self.finder.pending,Button::new(tr("Автопоиск"))).clicked(){
                            self.refresh_lyrics(true);
                        }
                    });
                    if !self.finder.status.is_empty(){ui.label(tr(&self.finder.status));}
                    if !self.finder.results.is_empty(){
                        let mut pick=None;
                        ScrollArea::vertical().id_salt("lyric_choices").min_scrolled_height(list_height+40.).max_height(list_height+40.).auto_shrink([false,false]).show(ui,|ui|{
                            for (i,c) in self.finder.results.iter().enumerate(){
                                let kind=if c.timed{"LRC"}else{"TXT"};
                                if ui.button(format!("{kind} · {} · {} — {}",clock(c.duration as f64),c.artist,c.title)).clicked(){pick=Some(i);}
                            }
                        });
                        if let Some(i)=pick{self.select_words(i);}
                        return;
                    }
                    if self.lyrics.lines.is_empty() {
                        if ui.button(tr("Открыть LRC / TXT")).clicked() { self.import_lyrics(); }
                        return;
                    }
                    let pos = self.pos();
                    let tint = self.lyric_accent(ui.visuals().window_fill);
                    let mut jump = None;
                    let active = self
                        .lyrics
                        .lines
                        .partition_point(|s| s.0 <= pos)
                        .saturating_sub(1);
                    ScrollArea::vertical().min_scrolled_height(list_height).max_height(list_height).auto_shrink([false,false]).show(ui, |ui| {
                        for (i, (time, line)) in self.lyrics.lines.iter().enumerate() {
                            if self.lyrics.timed {
                                if ui
                                    .selectable_label(
                                        active == i,
                                        {
                                            let label = RichText::new(format!("{}   {}", clock(*time), line));
                                            if self.library.adaptive_lyrics && active==i { label.color(tint) } else { label }
                                        },
                                    )
                                    .clicked()
                                {
                                    jump = Some(*time)
                                }
                            } else if self.library.adaptive_lyrics {
                                ui.colored_label(tint,line);
                            } else {
                                ui.label(line);
                            }
                        }
                    });
                    if let Some(time) = jump {
                        self.seek(time);
                        close = true
                    }
                    if ui.button(tr("Открыть LRC / TXT")).clicked() {
                        self.import_lyrics()
                    }
                }
                Dialog::Create(_) | Dialog::Rename(_) => {
                    let input = ui.add(
                        TextEdit::singleline(&mut self.name)
                            .hint_text(tr("Название"))
                            .char_limit(55)
                            .desired_width(345.),
                    );
                    input.request_focus();
                    let name = self.name.trim().to_owned();
                    if (ui.button(tr("Сохранить")).clicked()
                        || ctx.input(|i| i.key_pressed(Key::Enter)))
                        && !name.is_empty()
                    {
                        if let Dialog::Rename(i) = dlg {
                            self.library.lists[i].name = name
                        } else if let Dialog::Create(t) = &dlg {
                            self.library.lists.push(List {
                                name,
                                tracks: t.clone().into_iter().collect(),
                            });
                            if t.is_none() {
                                self.go(Page::List(self.library.lists.len() - 1))
                            }
                        }
                        close = true
                    }
                }
                Dialog::Add(t) => {
                    ui.label(format!("{} — {}", t.artist, t.title));
                    ScrollArea::vertical().max_height(255.).show(ui, |ui| {
                        for l in &mut self.library.lists {
                            let exists = l.tracks.iter().any(|x| x.same(t));
                            if ui.add_enabled(!exists, Button::new(&l.name)).clicked() {
                                l.tracks.push(t.clone());
                                close = true
                            }
                        }
                    });
                    if ui.button(tr("+ Новый плейлист")).clicked() {
                        self.name.clear();
                        next = Some(Dialog::Create(Some(t.clone())));
                        close = true
                    }
                }
                Dialog::Delete(i) => {
                    ui.label(&self.library.lists[*i].name);
                    if ui.button(tr("Удалить")).clicked() {
                        self.library.lists.remove(*i);
                        self.go(Page::Home);
                        close = true
                    }
                }
            }
            }));
        });
        if close || modal.should_close() {
            if let Dialog::Replace(picker) = &dlg {
                self.deck.end_preview();
                if picker.from_import() {
                    next = Some(Dialog::Import)
                }
            }
            if matches!(dlg, Dialog::CacheReport)
                && self.cache.as_ref().is_some_and(|job| job.finished)
            {
                self.cache = None;
            }
            self.dialog = next;
            self.dirty()
        } else {
            self.dialog = Some(dlg)
        }
    }
}
