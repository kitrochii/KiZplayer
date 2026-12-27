#[path = "build/locales.rs"]
mod locales;

const APP_NAME: &str = "KiZPlayer NEO";

fn main() {
    locales::generate();
    println!("cargo:rustc-env=KIZPLAYER_NAME={APP_NAME}");
    let version = env!("CARGO_PKG_VERSION").replace('+', "");
    println!("cargo:rustc-env=KIZPLAYER_VERSION={version}");
    println!("cargo:rerun-if-changed=../player.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../player.ico")
        .set("ProductName", APP_NAME)
        .set("FileDescription", APP_NAME)
        .set("OriginalFilename", "KiZPlayer-NEO.exe")
        .compile()
        .unwrap();
}
