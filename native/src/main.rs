#![windows_subsystem = "windows"]
mod app;
mod background;
mod browser;
mod catalog;
mod child;
mod demo;
mod equalizer;
mod lang;
mod player;
mod presence;
mod services;
mod spectrum;
#[cfg(windows)]
mod startup;
mod storage;
mod tray;
mod ui;
mod updates;
use eframe::egui;

const VERSION: &str = env!("KIZPLAYER_VERSION");
const APP_NAME: &str = env!("KIZPLAYER_NAME");
const APP_TITLE: &str = concat!(env!("KIZPLAYER_NAME"), " ", env!("KIZPLAYER_VERSION"));

fn logo() -> image::RgbaImage {
    let ico = include_bytes!("../../player.ico");
    image::load_from_memory(ico)
        .or_else(|_| image::load_from_memory(&ico[22..]))
        .unwrap()
        .into_rgba8()
}
fn main() {
    #[cfg(windows)]
    if let Some(ok) = updates::windows::helper() {
        std::process::exit(i32::from(!ok));
    }
    #[cfg(windows)]
    let dx12 = startup::init();
    #[cfg(not(windows))]
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(catalog::data().join("native-error.log"), info.to_string());
    }));
    let image = logo();
    let (width, height) = image.dimensions();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_inner_size([1110., 815.])
            .with_min_inner_size([500., 540.])
            .with_icon(egui::IconData {
                rgba: image.into_raw(),
                width,
                height,
            }),
        centered: true,
        ..Default::default()
    };
    #[cfg(windows)]
    let options = startup::renderer(options, dx12);
    if let Err(err) = eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            ui::theme(&cc.egui_ctx);
            let app = app::App::new(cc.egui_ctx.clone());
            #[cfg(windows)]
            startup::ready();
            if updates::relaunch() {
                updates::signal()?;
            }
            Ok(Box::new(app))
        }),
    ) {
        #[cfg(windows)]
        startup::failed(dx12, &err.to_string());
        #[cfg(not(windows))]
        let _ = std::fs::write(catalog::data().join("startup.log"), err.to_string());
        std::process::exit(1);
    }
}
