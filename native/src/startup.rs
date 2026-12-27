use crate::{
    catalog,
    lang::{english, msg},
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

static READY: AtomicBool = AtomicBool::new(false);
static REPORTED: AtomicBool = AtomicBool::new(false);

fn log(message: &str) {
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(catalog::data().join("startup.log"))
    {
        let _ = writeln!(file, "{message}");
    }
}

pub fn init() -> bool {
    let dx12 = std::env::args_os().any(|a| a == "--dx12");
    let main_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        let _ = fs::write(catalog::data().join("native-error.log"), info.to_string());
        if std::thread::current().id() == main_thread {
            failed(dx12, &info.to_string());
        }
    }));
    if !std::env::args_os().any(|a| a == "--graphics-retry") {
        let _ = fs::write(catalog::data().join("startup.log"), "");
    }
    log(&format!(
        "KiZplayer {} / Windows x64 / {}",
        env!("CARGO_PKG_VERSION").replace('+', ""),
        if dx12 { "DirectX 12" } else { "OpenGL" }
    ));
    dx12
}

pub fn renderer(mut options: eframe::NativeOptions, dx12: bool) -> eframe::NativeOptions {
    if dx12 {
        options.renderer = eframe::Renderer::Wgpu;
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
        {
            setup.instance_descriptor.backends = wgpu::Backends::DX12;
            setup
                .instance_descriptor
                .backend_options
                .dx12
                .shader_compiler = wgpu::Dx12Compiler::Fxc;
            setup.power_preference = wgpu::PowerPreference::LowPower;
        }
    }
    options
}

pub fn ready() {
    READY.store(true, Ordering::Relaxed);
    log("Window and player initialized");
}

pub fn failed(dx12: bool, reason: &str) {
    if REPORTED.swap(true, Ordering::Relaxed) {
        return;
    }
    log(reason);
    if crate::updates::relaunch() && !READY.load(Ordering::Relaxed) {
        return;
    }
    // winit cannot safely recreate a failed event loop in the same process.
    if !dx12 && !READY.load(Ordering::Relaxed) {
        log("Retrying with DirectX 12");
        match std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .args(["--dx12", "--graphics-retry"])
                .spawn()
        }) {
            Ok(_) => return,
            Err(error) => log(&error.to_string()),
        }
    }
    let msg = format!(
        "{} / {}\n\n{}\n\n{} / {}: {}\n\n{}\n{}",
        msg::STARTUP_ERROR,
        english(msg::STARTUP_ERROR),
        reason.chars().take(500).collect::<String>(),
        msg::STARTUP_LOG,
        english(msg::STARTUP_LOG),
        catalog::data().join("startup.log").display(),
        msg::STARTUP_HELP,
        english(msg::STARTUP_HELP),
    );
    let wide: Vec<u16> = msg.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            windows_sys::w!("KiZplayer"),
            MB_ICONERROR | MB_OK,
        );
    }
}
