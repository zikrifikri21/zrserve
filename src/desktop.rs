//! Code shared by the window (zrserve-gui) and the tray process (zrserve-tray).

use crate::{
    apps_file, config_path,
    platform::{Quiet, exe, local_time},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const LOGO: &[u8] = include_bytes!("../assets/logo.png");

// ---------- instance ----------

/// `instance` from the config; empty for a regular installation.
pub fn instance() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let table: Option<toml::Table> = fs::read_to_string(config_path::find())
            .ok()
            .and_then(|t| t.parse().ok());
        let name = table
            .and_then(|t| t.get("instance")?.as_str().map(str::to_owned))
            .unwrap_or_default();
        name.chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect()
    })
}

/// Name for a Windows object or registry value that installations must not share.
pub fn named(base: &str) -> String {
    match instance() {
        "" => base.to_owned(),
        name => format!("{base}-{name}"),
    }
}

// ---------- logo ----------

/// (width, height, RGBA pixels)
pub fn logo_rgba() -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(LOGO));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    (info.color_type == png::ColorType::Rgba).then_some((info.width, info.height, pixels))
}

/// The logo centred on a square canvas, for tray and window icons: (side, RGBA pixels).
pub fn square_logo() -> Option<(u32, Vec<u8>)> {
    let (width, height, pixels) = logo_rgba()?;
    let side = width.max(height) as usize;
    let mut square = vec![0u8; side * side * 4];
    let (left, top) = ((side - width as usize) / 2, (side - height as usize) / 2);
    let row = width as usize * 4;
    for (y, line) in pixels.chunks_exact(row).enumerate() {
        let at = ((top + y) * side + left) * 4;
        square[at..at + row].copy_from_slice(line);
    }
    Some((side as u32, square))
}

// ---------- commands ----------

// Output goes to a file rather than a pipe: services that stay alive inherit the pipe
// handle, so reading it would never finish.
pub fn cli(config: &Path, log: &str, args: &[String]) -> String {
    let run = || -> std::io::Result<String> {
        let state = config.with_file_name("state");
        fs::create_dir_all(&state)?;
        let file = state.join(log);
        let out = fs::File::create(&file)?;
        Command::new(sibling(&exe("zrserve")))
            .args(args)
            .env("ZRSERVE_CONFIG", config)
            .stdin(Stdio::null())
            .stderr(out.try_clone()?)
            .stdout(out)
            .quiet()
            .status()?;
        fs::read_to_string(file)
    };
    run().unwrap_or_else(|e| format!("error: {e}"))
}

pub fn sibling(exe: &str) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(exe)
}

/// Run one command; if writing hosts needs Administrator, ask through UAC.
pub fn command(config: &Path, log: &str, args: &[String]) -> String {
    let mut out = cli(config, log, args);
    if out.contains("needs Administrator rights") {
        out += &elevate_hosts(config);
    }
    out
}

/// Write hosts behind a UAC prompt; only this step needs Administrator.
#[cfg(windows)]
fn elevate_hosts(config: &Path) -> String {
    let quote = |p: &Path| p.display().to_string().replace('\'', "''");
    let script = format!(
        "$p = Start-Process -FilePath '{}' -ArgumentList 'hosts', '\"{}\"' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode",
        quote(&sibling("zrserve.exe")),
        quote(config)
    );
    let ok = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .quiet()
        .status()
        .is_ok_and(|s| s.success());
    elevated(ok)
}

/// Write hosts behind the macOS password prompt.
#[cfg(unix)]
fn elevate_hosts(config: &Path) -> String {
    let shell = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', r"'\''"));
    let command = format!("{} hosts {}", shell(&sibling("zrserve")), shell(config));
    // inside an AppleScript string, backslash and double quote need a backslash
    let script = format!(
        "do shell script \"{}\" with administrator privileges",
        command.replace('\\', r"\\").replace('"', "\\\"")
    );
    let ok = Command::new("osascript")
        .args(["-e", &script])
        .status()
        .is_ok_and(|s| s.success());
    elevated(ok)
}

fn elevated(ok: bool) -> String {
    if ok {
        "hosts updated (Administrator)".into()
    } else {
        "hosts NOT updated".into()
    }
}

/// Marker file: the window reloads the status when its modification time changes.
pub fn changed_marker(config: &Path) -> PathBuf {
    config.with_file_name("state").join("changed")
}

pub fn mark_changed(config: &Path) {
    let _ = fs::write(changed_marker(config), "");
}

// ---------- preferences ----------

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub database: String,
    /// A detected terminal id, or the path of another program.
    pub terminal: String,
    pub start_services: bool,
    pub close_to_tray: bool,
    pub language: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            database: if cfg!(windows) { "heidisql" } else { "tableplus" }.into(),
            terminal: if cfg!(windows) { "cmd" } else { "terminal" }.into(),
            start_services: false,
            close_to_tray: true,
            language: "en".into(),
        }
    }
}

impl Prefs {
    fn file(config: &Path) -> PathBuf {
        config.with_file_name("state").join("gui.toml")
    }

    pub fn load(config: &Path) -> Self {
        fs::read_to_string(Self::file(config))
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config: &Path) -> Result<(), String> {
        let file = Self::file(config);
        fs::create_dir_all(file.parent().ok_or("path has no parent folder")?).map_err(|e| e.to_string())?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        fs::write(file, text).map_err(|e| e.to_string())
    }
}

// ---------- cron ----------

/// The scheduler lives as long as the tray process.
pub fn scheduler(config: &Path, skip_current_minute: bool) {
    let config = config.to_owned();
    thread::spawn(move || {
        let mut last = skip_current_minute.then(|| {
            let [_, _, day, hour, minute] = local_time();
            (day, hour, minute)
        });
        loop {
            let [month, weekday, day, hour, minute] = local_time();
            if last != Some((day, hour, minute)) {
                last = Some((day, hour, minute));
                for job in apps_file::load(&config).unwrap_or_default().job {
                    let due = apps_file::cron_matches(&job.schedule, minute, hour, day, month, weekday);
                    if job.enabled && due == Some(true) {
                        let config = config.clone();
                        thread::spawn(move || {
                            cli(
                                &config,
                                &format!("gui-job-{}.log", job.name),
                                &["job".into(), job.name.clone()],
                            )
                        });
                    }
                }
            }
            thread::sleep(Duration::from_secs(10));
        }
    });
}

// ---------- Windows ----------

#[cfg(windows)]
pub mod win {
    type Handle = isize;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowExW(parent: Handle, after: Handle, class: *const u16, title: *const u16) -> Handle;
        fn ShowWindow(window: Handle, command: i32) -> i32;
        fn SetForegroundWindow(window: Handle) -> i32;
        fn IsIconic(window: Handle) -> i32;
        fn PostMessageW(window: Handle, message: u32, w: usize, l: isize) -> i32;
        fn PostThreadMessageW(thread: u32, message: u32, w: usize, l: isize) -> i32;
        fn GetMessageW(message: *mut [u64; 6], window: Handle, first: u32, last: u32) -> i32;
        fn TranslateMessage(message: *const [u64; 6]) -> i32;
        fn DispatchMessageW(message: *const [u64; 6]) -> isize;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(security: *const u8, owner: i32, name: *const u16) -> Handle;
        fn CreateEventW(security: *const u8, manual: i32, state: i32, name: *const u16) -> Handle;
        fn SetEvent(event: Handle) -> i32;
        fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GetLastError() -> u32;
        fn GetLocalTime(time: *mut [u16; 8]);
    }

    pub const WINDOW_CLASS: &str = "zrserve-window";
    const QUIT_EVENT: &str = "Local\\zrserve-tray-quit";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// year, month, weekday, day, hour, minute, second, millisecond
    pub fn local_time() -> [u16; 8] {
        let mut t = [0u16; 8];
        // SAFETY: the buffer is the size of SYSTEMTIME
        unsafe { GetLocalTime(&mut t) };
        t
    }

    /// Our window, matched by exact title and class so a folder with the same name does not count.
    fn find() -> Option<Handle> {
        let (title, class) = (wide("zrserve"), wide(&crate::desktop::named(WINDOW_CLASS)));
        // SAFETY: strings are NUL terminated and outlive the call
        let window = unsafe { FindWindowExW(0, 0, class.as_ptr(), title.as_ptr()) };
        (window != 0).then_some(window)
    }

    pub fn show_window() {
        if let Some(w) = find() {
            // SAFETY: the handle was just found; this function tolerates stale handles
            unsafe {
                ShowWindow(w, if IsIconic(w) != 0 { 9 } else { 5 });
                SetForegroundWindow(w);
            }
        }
    }

    pub fn close_window() {
        if let Some(w) = find() {
            // SAFETY: WM_CLOSE takes no parameters
            unsafe { PostMessageW(w, 0x0010, 0, 0) };
        }
    }

    pub fn already_running(name: &str) -> bool {
        let name = wide(name);
        // SAFETY: the name is NUL terminated; the handle is deliberately kept open until exit
        unsafe {
            CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            GetLastError() == 183
        }
    }

    fn quit_event() -> Handle {
        let name = wide(&crate::desktop::named(QUIT_EVENT));
        // SAFETY: the name is NUL terminated
        unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) }
    }

    /// Ask the tray process to exit.
    pub fn quit_tray() {
        // SAFETY: the event handle is valid
        unsafe { SetEvent(quit_event()) };
    }

    /// Windows message loop for the tray icon; ends after quit_tray().
    pub fn message_loop() {
        let event = quit_event();
        // SAFETY: only reads the current thread id
        let main = unsafe { GetCurrentThreadId() };
        std::thread::spawn(move || {
            // SAFETY: the event handle lives as long as the process; WM_QUIT takes no parameters
            unsafe {
                WaitForSingleObject(event, u32::MAX);
                PostThreadMessageW(main, 0x0012, 0, 0);
            }
        });
        let mut message = [0u64; 6];
        // SAFETY: the buffer is the size of MSG (48 bytes on x64)
        unsafe {
            while GetMessageW(&mut message, 0, 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
