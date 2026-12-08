fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Common Controls 6: required for the placeholder text in the window's input boxes
    println!("cargo:rustc-link-arg-bin=zrserve-gui=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=zrserve-gui=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
}
