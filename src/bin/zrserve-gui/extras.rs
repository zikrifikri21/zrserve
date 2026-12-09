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

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// Save the domain pattern to zrserve.toml without changing other lines.
pub fn set_format(config: &Path, format: &str) -> Result<(), String> {
    let rest = format.replace("{name}", "");
    if !format.contains("{name}") || !rest.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) {
        return Err(t("The pattern must contain {name}, for example {name}.test").into());
    }
    let text = fs::read_to_string(config).map_err(|e| e.to_string())?;
    let new: Vec<String> = text
        .lines()
        .map(|l| {
            if l.starts_with("format") {
                format!("format = \"{format}\"")
            } else {
                l.to_owned()
            }
        })
        .collect();
    fs::write(config, new.join("\n") + "\n").map_err(|e| e.to_string())
}

/// Replace `roots` (one line or several) in zrserve.toml without changing other lines.
pub fn set_roots(config: &Path, roots: &[PathBuf]) -> Result<(), String> {
    let text = fs::read_to_string(config).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.split('=').next().is_some_and(|k| k.trim() == "roots"))
        .ok_or("roots is missing in zrserve.toml")?;
    // the entry ends at the first line where it parses on its own
    let end = (start..lines.len())
        .find(|&end| lines[start..=end].join("\n").parse::<toml::Table>().is_ok())
        .ok_or("roots in zrserve.toml cannot be read")?;
    let list = roots
        .iter()
        .map(|r| toml::Value::String(r.display().to_string().replace('\\', "/")))
        .collect();
    let entry = format!("roots = {}", toml::Value::Array(list));
    let mut new = lines[..start].to_vec();
    new.push(&entry);
    new.extend(&lines[end + 1..]);
    fs::write(config, new.join("\n") + "\n").map_err(|e| e.to_string())
}

/// The parts of zrserve.toml the window needs.
#[derive(Default)]
pub struct Info {
    pub format: String,
    pub base: PathBuf,
    pub root: PathBuf,
    /// every project folder; `root` is the first one
    pub roots: Vec<PathBuf>,
    pub versions: toml::Table,
    pub https: bool,
    pub http: i64,
    pub mysql: i64,
    pub ports: toml::Table,
}

impl Info {
    pub fn read(config: &Path) -> Self {
        let t: toml::Table = fs::read_to_string(config)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or_default();
        let text = |v: Option<&toml::Value>| v.and_then(|v| v.as_str()).unwrap_or_default().to_owned();
        let roots: Vec<PathBuf> = t
            .get("roots")
            .and_then(|r| r.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(PathBuf::from))
            .collect();
        Info {
            format: text(t.get("format")),
            base: text(t.get("base").or_else(|| t.get("laragon"))).into(),
            root: roots.first().cloned().unwrap_or_default(),
            roots,
            https: t
                .get("ports")
                .and_then(|p| p.get("https"))
                .and_then(|v| v.as_integer())
                .is_some_and(|p| p > 0)
                && config.with_file_name("state").join("ssl/ca.trusted").is_file(),
            http: t
                .get("ports")
                .and_then(|p| p.get("http"))
                .and_then(|v| v.as_integer())
                .unwrap_or(80),
            mysql: t
                .get("ports")
                .and_then(|p| p.get("mysql"))
                .and_then(|v| v.as_integer())
                .unwrap_or(3306),
            ports: t.get("ports").and_then(|p| p.as_table()).cloned().unwrap_or_default(),
            versions: t.get("use").and_then(|u| u.as_table()).cloned().unwrap_or_default(),
        }
    }

    pub fn port(&self, name: &str) -> i64 {
        self.ports.get(name).and_then(|v| v.as_integer()).unwrap_or(0)
    }

    /// Site address; the port is only written when it is not the default.
    pub fn url(&self, host: &str) -> String {
        let (scheme, port, usual) = if self.https {
            ("https", self.port("https"), 443)
        } else {
            ("http", self.port("http"), 80)
        };
        if port == usual {
            format!("{scheme}://{host}/")
        } else {
            format!("{scheme}://{host}:{port}/")
        }
    }

    pub fn version(&self, tool: &str) -> &str {
        self.versions.get(tool).and_then(|v| v.as_str()).unwrap_or_default()
    }

    /// "php-8.4.1-Win32-vs17-x64" becomes "PHP 8.4.1"
    pub fn pill(&self, tool: &str, label: &str) -> String {
        format!("{label} {}", self.version(tool).split('-').nth(1).unwrap_or("?"))
    }
}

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

#[derive(Default)]
pub struct Quick {
    pub templates: Vec<(String, String)>,
    pub database: bool,
    pub message: String,
}

const DEFAULT_TEMPLATES: &str = include_str!("../../../assets/quickapps.conf");

/// The user's usr/sites.conf if present, otherwise the built-in list. "Name=command or URL", %s = project name.
pub fn templates(info: &Info) -> Quick {
    let text = fs::read_to_string(info.base.join("usr/sites.conf")).unwrap_or_else(|_| DEFAULT_TEMPLATES.to_owned());
    let mut quick = Quick::default();
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        match name.trim() {
            "AutoCreateDatabase" => quick.database = value.trim() == "true",
            "Cached" => {}
            name => quick.templates.push((name.to_owned(), value.trim().to_owned())),
        }
    }
    quick
}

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

#[cfg(test)]
mod roots_tests {
    use super::*;

    #[test]
    fn roots_replaced_without_touching_other_lines() {
        let file = std::env::temp_dir().join(format!("zrserve-roots-{}.toml", std::process::id()));
        fs::write(&file, "# keep\nroots = [\n  \"C:/a]\", # old\n]\nbase = \"C:/b\"\n").unwrap();
        set_roots(&file, &[PathBuf::from(r"D:\one"), PathBuf::from("D:/it's")]).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# keep\nroots = ") && text.ends_with("\nbase = \"C:/b\"\n") && !text.contains("old"));
        assert_eq!(
            Info::read(&file).roots,
            [PathBuf::from("D:/one"), PathBuf::from("D:/it's")]
        );
        fs::remove_file(file).unwrap();
    }
}
