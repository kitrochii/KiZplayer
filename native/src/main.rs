#![windows_subsystem = "windows"]
mod app;
mod catalog;
mod demo;
mod equalizer;
mod lang;
mod player;
mod presence;
mod services;
mod spectrum;
mod tray;
mod ui;
use eframe::egui;

fn logo() -> image::RgbaImage {
    let ico = include_bytes!("../../player.ico");
    image::load_from_memory(ico)
        .or_else(|_| image::load_from_memory(&ico[22..]))
        .unwrap()
        .into_rgba8()
}
fn main() {
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(catalog::data().join("native-error.log"), info.to_string());
    }));
    let image = logo();
    let (width, height) = image.dimensions();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("KiZplayer")
            .with_inner_size([1110., 815.])
            .with_min_inner_size([780., 610.])
            .with_icon(egui::IconData {
                rgba: image.into_raw(),
                width,
                height,
            }),
        centered: true,
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "KiZplayer",
        options,
        Box::new(|cc| {
            ui::theme(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc.egui_ctx.clone())))
        }),
    ) {
        let _ = std::fs::write(catalog::data().join("startup.log"), err.to_string());
    }
}
