use super::*;

// Размеры в логических точках уже учитывают масштаб системы.
pub(super) struct LayoutSize {
    pub(super) narrow: bool,
    top: f32,
    width: f32,
    height: f32,
    gap: f32,
    transport: f32,
}
pub(super) fn layout(size: Vec2) -> LayoutSize {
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
        .on_hover_text(tr(msg::RESIZE_HINT));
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
pub(super) const BASE_ZOOM: f32 = 1.15;
pub(super) fn zoom_limit(size: Vec2) -> f32 {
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

impl App {
    pub(super) fn player_panels(&mut self, ui: &mut Ui) {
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
            let divider = |width: f32| x + gap / 2. + if flip { space - width } else { width };
            let center = pos2(divider(width(self.library.cover_share)), top + h / 2.);
            let (hot, share) = splitter(ui, at(center, gap.max(16.), h), x + gap / 2., space, flip);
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
            ui.ctx().animate_bool(Id::new("solo"), self.solo)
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
            center(ui, bar.center(), tr(msg::UPDATE_READY), 13., bg(ui));
            if hit(ui, bar).clicked() {
                self.narrow_cover = false;
                self.solo = false;
                self.studio = true;
                self.studio_tab = 5;
            }
        }
    }
}
