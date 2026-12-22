fn main() {
    println!("cargo:rerun-if-changed=assets/rust-browser.ico");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = tauri_winres::WindowsResource::new();
        res.set_icon("assets/rust-browser.ico");
        res.set("ProductName", "Rust Browser");
        res.set("FileDescription", "Rust Browser");
        if let Err(err) = res.compile() {
            panic!("Windows ikon kaynağı derlenemedi: {err}");
        }
    }
}
