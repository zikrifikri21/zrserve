//! zrserve window. Windows draws with GDI+, macOS with egui; the service work is done by the zrserve CLI next to it.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    win::main();
    #[cfg(target_os = "macos")]
    mac::main();
    #[cfg(not(any(windows, target_os = "macos")))]
    eprintln!("zrserve-gui supports Windows and macOS only");
}
