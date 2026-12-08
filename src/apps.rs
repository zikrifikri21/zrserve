//! Runs the user's apps and jobs with the selected versions on PATH.

use crate::{Config, Result, apps_file, packages};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn pid_file(config: &Config, name: &str) -> PathBuf {
    config.state.join("run").join(format!("app-{name}.pid"))
}

/// Process start time; together with the PID it identifies a process even if the PID is reused.
fn started(pid: u32) -> Option<String> {
    let script = format!("(Get-Process -Id {pid} -ErrorAction SilentlyContinue).StartTime.Ticks");
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|t| !t.is_empty())
}

fn running(config: &Config, name: &str) -> Option<u32> {
    let text = fs::read_to_string(pid_file(config, name)).ok()?;
    let (pid, ticks) = text.split_once(' ')?;
    let pid = pid.parse().ok()?;
    (started(pid)? == ticks).then_some(pid)
}

fn shell(config: &Config, dir: &str, line: &str, log: &Path, append: bool) -> Result<Command> {
    if !Path::new(dir).is_dir() {
        return Err(format!("folder not found: {dir}").into());
    }
    fs::create_dir_all(config.state.join("logs"))?;
    let out = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(log)?;
    let mut path = packages::tool_path(config);
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    let mut command = Command::new("cmd");
    command
        // raw_arg: quotes in the user's command are passed through untouched
        .raw_arg(format!("/S /C \"{line}\""))
        .current_dir(dir)
        .env("PATH", std::env::join_paths(path)?)
        .stdin(Stdio::null())
        .stderr(out.try_clone()?)
        .stdout(out);
    if let Some(toolchain) = config.versions.get("rust") {
        command.env("RUSTUP_TOOLCHAIN", toolchain);
    }
    Ok(command)
}

fn log(config: &Config, name: &str) -> PathBuf {
    config.state.join("logs").join(format!("app-{name}.log"))
}

pub fn start(config: &Config, file: &Path, name: &str) -> Result<()> {
    let all = apps_file::load(file)?;
    let app = all
        .app
        .iter()
        .find(|a| a.name == name)
        .ok_or(format!("unknown app: {name}"))?;
    if !apps_file::valid_name(name) {
        return Err("names may only use letters, numbers, - and _".into());
    }
    if running(config, name).is_some() {
        println!("{name:<12} already running");
        return Ok(());
    }
    fs::create_dir_all(config.state.join("run"))?;
    let child = shell(config, &app.dir, &app.command, &log(config, name), false)?
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .spawn()?;
    let ticks = started(child.id()).ok_or(format!("{name} stopped immediately, see the log"))?;
    fs::write(pid_file(config, name), format!("{} {ticks}", child.id()))?;
    println!("{name:<12} started");
    Ok(())
}

pub fn stop(config: &Config, name: &str) -> Result<()> {
    if let Some(pid) = running(config, name) {
        // /T: cmd and all of its children
        let out = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output()?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned().into());
        }
        println!("{name:<12} stopped");
    }
    let _ = fs::remove_file(pid_file(config, name));
    Ok(())
}

pub fn status(config: &Config, file: &Path) -> Result<()> {
    for app in apps_file::load(file)?.app {
        let state = if running(config, &app.name).is_some() {
            "running"
        } else {
            "stopped"
        };
        println!("app {} {state}", app.name);
    }
    Ok(())
}

/// Called by Start All: only apps marked as automatic.
pub fn start_auto(config: &Config, file: &Path) -> Result<()> {
    for app in apps_file::load(file)?.app.iter().filter(|a| a.auto) {
        if let Err(e) = start(config, file, &app.name) {
            println!("{:<12} FAILED: {e}", app.name);
        }
    }
    Ok(())
}

pub fn stop_all(config: &Config, file: &Path) -> Result<()> {
    for app in apps_file::load(file)?.app {
        if pid_file(config, &app.name).exists() {
            stop(config, &app.name)?;
        }
    }
    Ok(())
}

/// Run one job to completion; output is appended to its log.
pub fn job(config: &Config, file: &Path, name: &str) -> Result<()> {
    let all = apps_file::load(file)?;
    let job = all
        .job
        .iter()
        .find(|j| j.name == name)
        .ok_or(format!("unknown job: {name}"))?;
    if !apps_file::valid_name(name) {
        return Err("names may only use letters, numbers, - and _".into());
    }
    let file = config.state.join("logs").join(format!("job-{name}.log"));
    // NOTE: the log is dropped past 1 MB; rotate it if history ever matters
    let big = fs::metadata(&file).is_ok_and(|m| m.len() > 1_000_000);
    let status = shell(config, &job.dir, &job.command, &file, !big)?
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    println!("{name}: finished ({status})");
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::apps_file::cron_matches;

    #[test]
    fn cron_fields() {
        let at = |e| cron_matches(e, 30, 14, 8, 12, 2);
        assert_eq!(at("* * * * *"), Some(true));
        assert_eq!(at("*/15 14 * * *"), Some(true));
        assert_eq!(at("0,45 * * * *"), Some(false));
        assert_eq!(at("30 9-17 * * 1-5"), Some(true));
        assert_eq!(at("30 14 1 * 2"), Some(true));
        assert_eq!(at("30 14 1 * *"), Some(false));
        for bad in ["* * * *", "60 * * * *", "*/0 * * * *", "a * * * *"] {
            assert_eq!(at(bad), None, "{bad}");
        }
    }
}
