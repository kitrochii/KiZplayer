use crate::lang::{msg, tr};
use crate::{app::*, catalog::*};
use eframe::egui::{self, Color32 as C, *};
mod accounts;
mod dialogs;
mod layout;
use layout::{layout, zoom_limit, BASE_ZOOM};
pub(crate) mod export;
pub(crate) mod library;
pub(crate) mod replace;
mod studio;
mod symbols;
mod terminal;
mod transport;
mod widgets;
use widgets::*;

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
    msg::ART_PIXEL,
    msg::ART_MOSAIC,
    msg::ART_ASCII,
    msg::ART_DOTS,
    msg::ART_HATCHING,
    msg::ART_SKETCH,
    msg::ART_ORIGINAL,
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
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.colors().apply(ctx);
        self.updates.poll(ctx, self.library.auto_update);
        if self.updates.installing() {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| ui.heading(tr(msg::INSTALLING_UPDATE)));
            });
            return;
        }
        if self.updates.restarting() {
            self.tray.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        App::update(self);
        let motion = if self.library.animations { 0.18 } else { 0. };
        if ctx.style().animation_time != motion {
            ctx.style_mut(|s| s.animation_time = motion)
        }
        self.service_events();
        let size = ctx.screen_rect().size();
        self.apply_zoom(ctx, size);
        self.export.poll(ctx);
        self.tray_events(ctx, frame);
        if self.tray.hidden || size.x < 1. || size.y < 1. {
            self.deck.end_preview();
            self.update_presence();
            return;
        }
        self.window_input(ctx, size);
        CentralPanel::default()
            .frame(Frame::NONE.fill(self.colors().background))
            .show(ctx, |ui| self.player_panels(ui));
        self.dialog_ui(ctx);
        self.update_presence();
    }
}

impl App {
    fn apply_zoom(&mut self, ctx: &Context, size: Vec2) {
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
                tr(msg::ZOOM),
                self.library.zoom * 100.
            ))
        }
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
    }

    fn tray_events(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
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
    }

    fn window_input(&mut self, ctx: &Context, size: Vec2) {
        let files = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !files.is_empty() {
            self.dropped_files(files)
        }
        if self.dialog.is_none()
            && !self.solo
            && !self.studio
            && !(layout(size).narrow && self.narrow_cover)
        {
            self.library_shortcuts(ctx);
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
                &[msg::COVER, msg::MUSIC, msg::STUDIO],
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
            &[msg::PLAYER, msg::STUDIO],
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
                msg::SWAP_PANELS,
                muted(ui),
            )
        {
            self.library.flip = !self.library.flip;
            self.dirty()
        }
    }
    fn credits(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let a = self.accent();
        let painter = ui.painter();
        let question =
            painter.layout_no_wrap(tr(msg::COVER_QUESTION).into(), face(11.8, false), muted(ui));
        let action = painter.layout_no_wrap(tr(msg::CHANGE_STYLE).into(), face(11.8, true), a);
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
                &format!("{} · {}", tr(msg::LYRICS_CREDIT), tr(source)),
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
}
