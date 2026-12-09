fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // build.rs runs on the build machine; the target decides
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // the icon shown for the .exe files in Explorer, the taskbar and shortcuts
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/zrserve.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/zrserve.ico")
            .compile()
            .expect("embedding the icon failed");
    }
    // Common Controls 6: required for the placeholder text in the window's input boxes
    println!("cargo:rustc-link-arg-bin=zrserve-gui=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=zrserve-gui=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
}
