//! Window logic without drawing: config, external tools, startup, database, Quick App.

use super::terminal;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use zrserve::apps_file;
use zrserve::desktop::{CREATE_NO_WINDOW, named, sibling};
use zrserve::i18n::{t, tf};
pub use zrserve::info::{Info, Quick, set_format, set_roots, templates};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

pub fn open(program: impl AsRef<std::ffi::OsStr>, arg: Option<&Path>) -> Result<(), String> {
    let mut command = Command::new(program);
    command.args(arg);
    command.spawn().map(drop).map_err(|e| e.to_string())
}

pub fn explorer(path: &Path) -> Result<(), String> {
    // explorer does not understand forward slashes
    open(
        "explorer",
        Some(Path::new(&path.display().to_string().replace('/', "\\"))),
    )
}

/// PATH and JAVA_HOME of the selected versions, as batch lines.
pub fn env_script(info: &Info) -> String {
    let bin = info.base.join("bin");
    let windows = |p: PathBuf| p.display().to_string().replace('/', "\\");
    let mut path = Vec::new();
    for (tool, dir, sub) in [
        ("nginx", "nginx", ""),
        ("php", "php", ""),
        ("mysql", "mysql", "bin"),
        ("postgresql", "postgresql", "bin"),
        ("java", "java", "bin"),
        ("maven", "java", "bin"),
        ("gradle", "gradle", "bin"),
        ("nodejs", "nodejs", ""),
        ("python", "python", ""),
        ("bun", "bun", ""),
        ("kotlin", "kotlin", "bin"),
    ] {
        if !info.version(tool).is_empty() {
            // "bun" = a bun.exe placed directly in bin/bun
            let flat = tool == "bun" && info.version(tool) == "bun";
            let root = if flat {
                bin.join(dir)
            } else {
                bin.join(dir).join(info.version(tool))
            };
            path.push(windows(if sub.is_empty() { root } else { root.join(sub) }));
        }
    }
    path.push(windows(bin.join("composer")));
    // added here because a window opened before Rust was installed does not have it yet
    if let Some(user) = std::env::var_os("USERPROFILE").filter(|_| !info.version("rust").is_empty()) {
        path.push(windows(Path::new(&user).join(r".cargo\bin").to_path_buf()));
    }
    let mut script = String::from("@echo off\r\n");
    let user = info.base.join("usr/user.cmd");
    if user.is_file() {
        script += &format!("call \"{}\"\r\n", windows(user));
    }
    script += &format!("set \"PATH={};%PATH%\"\r\n", path.join(";"));
    if !info.version("java").is_empty() {
        script += &format!(
            "set \"JAVA_HOME={}\"\r\n",
            windows(bin.join("java").join(info.version("java")))
        );
    }
    if !info.version("rust").is_empty() {
        script += &format!("set \"RUSTUP_TOOLCHAIN={}\"\r\n", info.version("rust"));
    }
    script += "echo on\r\n";
    script
}

/// cmd.exe forgets its history when closed. If Cmder is present, its Clink keeps it,
/// in the same file Cmder uses. Only for the interactive terminal, not for scripts.
pub fn history_script(info: &Info) -> String {
    let cmder = info.base.join("bin/cmder");
    let clink = cmder.join("vendor/clink/clink_x64.exe");
    if !clink.is_file() {
        return String::new();
    }
    let windows = |p: PathBuf| p.display().to_string().replace('/', "\\");
    format!(
        "@\"{}\" inject --quiet --profile \"{}\"\r\n",
        windows(clink),
        windows(cmder.join("config"))
    )
}

fn reg(args: &[&str]) -> bool {
    Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn startup_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", &named("zrserve")])
}

pub fn set_startup(on: bool) -> Result<(), String> {
    let ok = if on {
        let value = format!("\"{}\"", sibling("zrserve-tray.exe").display());
        reg(&[
            "add",
            RUN_KEY,
            "/v",
            &named("zrserve"),
            "/t",
            "REG_SZ",
            "/d",
            &value,
            "/f",
        ])
    } else {
        reg(&["delete", RUN_KEY, "/v", &named("zrserve"), "/f"])
    };
    if ok {
        Ok(())
    } else {
        Err(t("Could not change the startup setting").into())
    }
}

// ---------- database ----------

pub fn database(info: &Info, tool: &str) -> Result<(), String> {
    let web = |path: &str| {
        open(
            "explorer",
            Some(Path::new(&format!("http://localhost:{}/{path}/", info.http))),
        )
    };
    match tool {
        "phpmyadmin" => web("phpMyAdmin"),
        "adminer" => web("adminer"),
        _ => {
            let exe = info.base.join("bin").join(tool).join(format!("{tool}.exe"));
            if !exe.is_file() {
                return Err(tf("Not found: {}", &[&exe.display().to_string()]));
            }
            open(exe, None)
        }
    }
}

// ---------- Quick App ----------

/// Batch line for one template.
fn command_for(value: &str, name: &str) -> String {
    let value = value.trim_start_matches('|').trim();
    let value = value
        .strip_prefix("cmd /c \"")
        .map_or(value, |v| v.trim_end_matches('"'));
    let value = value.replace("%s", name);
    if value.is_empty() {
        format!("mkdir \"{name}\"")
    } else if value.starts_with("http://") || value.starts_with("https://") {
        format!(
            "curl.exe -fL -o \"%TEMP%\\zr-quick.pkg\" \"{value}\" && mkdir \"{name}\" && %SystemRoot%\\System32\\tar.exe -xf \"%TEMP%\\zr-quick.pkg\" -C \"{name}\" --strip-components=1"
        )
    } else {
        // a new cmd so that composer/npm batch files do not end the script
        format!("cmd /S /C \"{value}\"")
    }
}

fn quick_script(info: &Info, template: &str, name: &str, database: bool) -> String {
    let mut script = env_script(info);
    script += &format!(
        "@echo off\r\ncd /d \"{}\"\r\n{}\r\n",
        info.root.display().to_string().replace('/', "\\"),
        command_for(template, name)
    );
    script += "if errorlevel 1 (echo. & echo FAILED to create the project & pause & exit /b 1)\r\n";
    if database {
        let mysql = info
            .base
            .join("bin/mysql")
            .join(info.version("mysql"))
            .join("bin/mysql.exe");
        script += &format!(
            "\"{}\" --protocol=tcp -h127.0.0.1 -P{} -uroot -e \"CREATE DATABASE IF NOT EXISTS `{name}`\" && echo Database {name} created || echo Database not created: MySQL is not running or root has a password\r\n",
            mysql.display().to_string().replace('/', "\\"),
            info.mysql
        );
    }
    script += "echo.\r\necho Done. Press any key to register the domain.\r\npause >nul\r\n";
    script += &format!("start \"\" \"{}\" --reload\r\n", sibling("zrserve-tray.exe").display());
    script
}

pub fn create_project(config: &Path, info: &Info, template: &str, name: &str, database: bool) -> Result<(), String> {
    if !apps_file::valid_name(name) {
        return Err(t("Names may only use letters, numbers, - and _").into());
    }
    if info.root.join(name).exists() {
        return Err(tf("Already exists: {}", &[&info.root.join(name).display().to_string()]));
    }
    let script = quick_script(info, template, name, database);
    let file = config.with_file_name("state").join("quick.cmd");
    fs::create_dir_all(file.parent().ok_or("path has no parent folder")?).map_err(|e| e.to_string())?;
    fs::write(&file, script).map_err(|e| e.to_string())?;
    terminal::console(&info.root, "/C", &file)
        .env("ZRSERVE_CONFIG", config)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Info, command_for, templates};

    #[test]
    fn built_in_templates_without_laragon() {
        let quick = templates(&Info {
            base: "Z:/does-not-exist".into(),
            ..Info::default()
        });
        assert!(quick.database && quick.templates.len() == 6 && quick.templates.iter().any(|t| t.0 == "Laravel"));
    }

    #[test]
    fn quick_templates() {
        assert_eq!(command_for("", "a"), "mkdir \"a\"");
        assert_eq!(
            command_for("composer create-project x %s && cd %s", "a"),
            "cmd /S /C \"composer create-project x a && cd a\""
        );
        assert_eq!(
            command_for("|cmd /c \"npx create-next-app@latest %s", "a"),
            "cmd /S /C \"npx create-next-app@latest a\""
        );
        assert!(command_for("https://wordpress.org/latest.tar.gz", "a").starts_with("curl.exe -fL"));
    }
}
