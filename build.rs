fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Rune's view and layout code runs deep on the main thread; unoptimised builds overflow
    // Windows' default 1 MiB main-thread stack. Reserve 8 MiB (only touched pages are committed).
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
    // The .exe's own icon and version info, as Explorer and Task Manager show them.
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=icons/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/icon.ico")
            .set("FileDescription", "Elgato Control Center")
            .set("ProductName", "Elgato Control Center");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}
