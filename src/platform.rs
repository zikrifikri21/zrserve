//! The few places where Windows and Unix (macOS) differ, so the rest of the code does not need `cfg`.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// Executable file name: `nginx` becomes `nginx.exe` on Windows.
pub fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// Pick the Windows or the Unix spelling of a path inside a tool folder.
pub fn pick<'a>(windows: &'a str, unix: &'a str) -> &'a str {
    if cfg!(windows) { windows } else { unix }
}

pub trait Quiet {
    /// No console window (Windows); a no-op elsewhere.
    fn quiet(&mut self) -> &mut Self;
    /// Keep running after zrserve exits, without a window, in its own process group.
    fn detached(&mut self) -> &mut Self;
}

impl Quiet for Command {
    fn quiet(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            self.creation_flags(0x0800_0000);
        }
        self
    }

    fn detached(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
            self.creation_flags(0x0800_0200);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            self.process_group(0);
        }
        self
    }
}

/// Path of the executable behind a PID, if the process is alive.
pub fn process_path(pid: u32) -> Option<String> {
    #[cfg(windows)]
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!("(Get-Process -Id {pid} -ErrorAction SilentlyContinue).Path"),
        ])
        .output()
        .ok()?;
    // macOS prints the full path for `comm`
    #[cfg(unix)]
    let out = Command::new("ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|p| !p.is_empty())
}

/// Process start time; together with the PID it identifies a process even if the PID is reused.
pub fn process_started(pid: u32) -> Option<String> {
    #[cfg(windows)]
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!("(Get-Process -Id {pid} -ErrorAction SilentlyContinue).StartTime.Ticks"),
        ])
        .output()
        .ok()?;
    #[cfg(unix)]
    let out = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|t| !t.is_empty())
}

/// Command that ends a process and everything it started.
pub fn kill_tree(pid: u32) -> Command {
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        c.args(["/PID", &pid.to_string(), "/T", "/F"]);
        c
    }
    #[cfg(unix)]
    {
        // services are started in their own process group, so the group id is the PID
        let mut c = Command::new("kill");
        c.args(["-TERM", "--", &format!("-{pid}")]);
        c
    }
}

/// Same file, ignoring case on Windows and following links on Unix.
pub fn same_file(a: &str, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let slash = |p: &str| p.replace('\\', "/");
        slash(a).eq_ignore_ascii_case(&slash(&b.display().to_string()))
    }
    #[cfg(unix)]
    {
        match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }
}

/// The hosts file.
pub fn hosts_file() -> PathBuf {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(root).join("System32/drivers/etc/hosts")
    }
    #[cfg(unix)]
    PathBuf::from("/etc/hosts")
}

/// Line ending of the hosts file.
pub const EOL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// The user's home folder (Unix).
#[cfg(unix)]
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Local time as (month, weekday, day, hour, minute); weekday 0 = Sunday.
pub fn local_time() -> [u32; 5] {
    #[cfg(windows)]
    {
        let [_, month, weekday, day, hour, minute, ..] = crate::desktop::win::local_time().map(u32::from);
        [month, weekday, day, hour, minute]
    }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct Tm {
            sec: i32,
            min: i32,
            hour: i32,
            mday: i32,
            mon: i32,
            year: i32,
            wday: i32,
            yday: i32,
            isdst: i32,
            gmtoff: i64,
            zone: *const u8,
        }
        unsafe extern "C" {
            fn time(out: *mut i64) -> i64;
            fn localtime_r(seconds: *const i64, out: *mut Tm) -> *mut Tm;
        }
        // SAFETY: Tm matches `struct tm` on macOS and Linux (64 bit); localtime_r fills it completely
        let tm = unsafe {
            let now = time(std::ptr::null_mut());
            let mut tm: Tm = std::mem::zeroed();
            localtime_r(&now, &mut tm);
            tm
        };
        [tm.mon + 1, tm.wday, tm.mday, tm.hour, tm.min].map(|v| v.max(0) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_is_plausible() {
        let [month, weekday, day, hour, minute] = local_time();
        assert!((1..=12).contains(&month) && weekday <= 6 && (1..=31).contains(&day) && hour < 24 && minute < 60);
        assert_eq!(exe("nginx").ends_with(".exe"), cfg!(windows));
    }

    #[test]
    fn this_process_is_found() {
        let path = process_path(std::process::id()).expect("own path");
        assert!(same_file(&path, &std::env::current_exe().unwrap()));
        assert!(process_started(std::process::id()).is_some());
    }
}
