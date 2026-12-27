#[path = "build/locales.rs"]
mod locales;

fn main() {
    locales::generate();
    println!("cargo:rerun-if-changed=../player.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../player.ico")
        .set("ProductName", "KiZplayer")
        .set("FileDescription", "KiZplayer")
        .compile()
        .unwrap();
}
