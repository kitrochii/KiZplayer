use crate::lang::{msg, tr};
use crate::{app::*, catalog::*};
use eframe::egui::{self, Color32 as C, *};
mod accounts;
mod dialogs;
mod header;
mod karaoke;
mod layout;
use layout::{zoom_limit, BASE_ZOOM};
pub(crate) mod export;
pub(crate) mod library;
pub(crate) mod replace;
mod studio;
mod symbols;
mod terminal;
mod transport;
mod widgets;
pub(crate) use widgets::action_button;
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
const SOURCE_ORDER: [usize; SOURCES.len()] = [ALL, 0, 2, 5, 1, 3, 4];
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
        } else {
            self.window_input(ctx, size);
            CentralPanel::default()
                .frame(Frame::NONE.fill(self.colors().background))
                .show(ctx, |ui| self.player_panels(ui));
            self.dialog_ui(ctx);
        }
        self.update_presence();
    }
}

impl App {
    fn apply_zoom(&mut self, ctx: &Context, size: Vec2) {
        let current_zoom = ctx.zoom_factor();
        let relative = current_zoom / BASE_ZOOM;
        let delta = ctx.input(|i| {
            if !i.modifiers.ctrl {
                return None;
            }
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
        if self.dialog.is_some() {
            return;
        }
        if !self.solo && !self.studio && !(self.narrow_cover && layout::is_narrow(size)) {
            self.library_shortcuts(ctx);
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let [toggle, back, forward, exit, open, search] = ctx.input(|i| {
            [
                i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Escape),
                i.modifiers.ctrl && i.key_pressed(Key::O),
                i.modifiers.ctrl && i.key_pressed(Key::F),
            ]
        });
        if toggle {
            self.toggle()
        }
        if back {
            self.seek(self.pos() - 5.)
        }
        if forward {
            self.seek(self.pos() + 5.)
        }
        if exit {
            self.focus = false;
            self.narrow_cover = false;
            self.solo = false;
            self.studio = false;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false))
        }
        if open {
            self.file_dialog()
        }
        if search {
            self.go(Page::Search)
        }
    }
}
