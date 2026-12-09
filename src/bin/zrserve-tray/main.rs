//! Small resident process: tray icon and cron. Windows only; on macOS the window runs the cron jobs itself.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod windows;

fn main() {
    #[cfg(windows)]
    windows::main();
    #[cfg(not(windows))]
    eprintln!("zrserve-tray is only needed on Windows");
}
