//! macOS helpers for the window: open apps and folders, choose a folder, terminals, Quick App scripts.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use zrserve::{
    apps_file,
    desktop::sibling,
    i18n::{t, tf},
    info::Info,
};

/// Run `open` with the given arguments; an app that is not installed becomes an error.
fn open(args: &[&std::ffi::OsStr], missing: &str) -> Result<(), String> {
    let out = Command::new("/usr/bin/open")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(tf("Not found: {}", &[missing]))
    }
}

pub fn open_path(path: &Path) -> Result<(), String> {
    open(&[path.as_os_str()], &path.display().to_string())
}

pub fn open_url(url: &str) -> Result<(), String> {
    open(&[url.as_ref()], url)
}

/// Open a file or folder with a named app, e.g. `open -a TablePlus`.
pub fn open_with(app: &str, file: Option<&Path>) -> Result<(), String> {
    let mut args: Vec<&std::ffi::OsStr> = vec!["-a".as_ref(), app.as_ref()];
    args.extend(file.map(Path::as_os_str));
    open(&args, app)
}

/// The macOS folder dialog; None when cancelled.
pub fn choose_folder(prompt: &str) -> Option<PathBuf> {
    let prompt = prompt.replace(['"', '\\'], "");
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", &format!("POSIX path of (choose folder with prompt \"{prompt}\")")])
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    // "/Users/me/Sites/" -> "/Users/me/Sites"
    let path = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        &path
    };
    (out.status.success() && !path.is_empty()).then(|| PathBuf::from(path))
}

// ---------- terminals ----------

/// (id, label, app name) of the terminals that are installed.
pub fn terminals() -> Vec<(&'static str, &'static str, &'static str)> {
    [
        ("terminal", "Terminal", "Terminal"),
        ("iterm", "iTerm", "iTerm"),
        ("warp", "Warp", "Warp"),
        ("ghostty", "Ghostty", "Ghostty"),
    ]
    .into_iter()
    .filter(|(id, _, app)| {
        *id == "terminal"
            || ["/Applications", "/System/Applications/Utilities"]
                .iter()
                .any(|dir| Path::new(&format!("{dir}/{app}.app")).exists())
    })
    .collect()
}

/// PATH and toolchain of the selected versions, as shell lines.
pub fn env_script(info: &Info) -> String {
    let bin = info.base.join("bin");
    let mut path: Vec<String> = ["nginx", "php", "mysql", "postgresql", "mailpit"]
        .into_iter()
        .filter(|tool| !info.version(tool).is_empty())
        .map(|tool| {
            bin.join(tool)
                .join(info.version(tool))
                .join("bin")
                .display()
                .to_string()
        })
        .collect();
    // an app started from Finder has a short PATH; Homebrew's folders hold composer, node and the rest
    path.extend(["/opt/homebrew/bin".into(), "/usr/local/bin".into()]);
    let mut script = format!("export PATH={}:\"$PATH\"\n", quote(&path.join(":")));
    if !info.version("rust").is_empty() {
        script += &format!("export RUSTUP_TOOLCHAIN={}\n", quote(info.version("rust")));
    }
    script
}

/// Single quotes for the shell.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn write_script(file: &Path, text: &str) -> Result<(), String> {
    fs::create_dir_all(file.parent().ok_or("path has no parent folder")?).map_err(|e| e.to_string())?;
    fs::write(file, text).map_err(|e| e.to_string())?;
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

/// Open a `.command` file in the chosen terminal.
fn run_in_terminal(file: &Path, choice: &str) -> Result<(), String> {
    let app = terminals()
        .into_iter()
        .find(|t| t.0 == choice)
        .map_or(choice, |t| t.2)
        .to_owned();
    open_with(&app, Some(file))
}

pub fn open_terminal(info: &Info, config: &Path, choice: &str) -> Result<(), String> {
    let file = config.with_file_name("state").join("terminal.command");
    // no login shell: it would put Homebrew's PATH in front of the selected versions
    let script = format!(
        "#!/bin/sh\n{}export ZRSERVE_CONFIG={}\ncd {} || exit 1\nexec \"${{SHELL:-/bin/zsh}}\"\n",
        env_script(info),
        quote(&config.display().to_string()),
        quote(&info.root.display().to_string())
    );
    write_script(&file, &script)?;
    run_in_terminal(&file, choice)
}

pub fn database(info: &Info, tool: &str) -> Result<(), String> {
    let web = |path: &str| open_url(&format!("http://localhost:{}/{path}/", info.http));
    match tool {
        "phpmyadmin" => web("phpMyAdmin"),
        "adminer" => web("adminer"),
        "sequelace" => open_with("Sequel Ace", None),
        "dbeaver" => open_with("DBeaver", None),
        _ => open_with("TablePlus", None),
    }
}

// ---------- Quick App ----------

/// Shell line for one template. "%s" is the project name, which was checked by `valid_name`.
pub fn command_for(value: &str, name: &str) -> String {
    let value = value.trim_start_matches('|').trim();
    let value = value
        .strip_prefix("cmd /c \"")
        .map_or(value, |v| v.trim_end_matches('"'));
    let value = value.replace("%s", name);
    if value.is_empty() {
        format!("mkdir -p \"{name}\"")
    } else if value.starts_with("http://") || value.starts_with("https://") {
        format!(
            "curl -fL -o /tmp/zr-quick.pkg \"{value}\" && mkdir -p \"{name}\" && tar -xf /tmp/zr-quick.pkg -C \"{name}\" --strip-components=1"
        )
    } else {
        value
    }
}

fn quick_script(config: &Path, info: &Info, template: &str, name: &str, database: bool) -> String {
    let mut script = format!("#!/bin/sh\n{}", env_script(info));
    script += &format!(
        "export ZRSERVE_CONFIG={}\ncd {} || exit 1\n{}\n",
        quote(&config.display().to_string()),
        quote(&info.root.display().to_string()),
        command_for(template, name)
    );
    script += "if [ $? -ne 0 ]; then echo; echo \"FAILED to create the project\"; read -r _; exit 1; fi\n";
    if database {
        let mysql = info
            .base
            .join("bin/mysql")
            .join(info.version("mysql"))
            .join("bin/mysql");
        script += &format!(
            "{} --protocol=tcp -h127.0.0.1 -P{} -uroot -e \"CREATE DATABASE IF NOT EXISTS \\`{name}\\`\" && echo \"Database {name} created\" || echo \"Database not created: MySQL is not running or root has a password\"\n",
            quote(&mysql.display().to_string()),
            info.mysql
        );
    }
    script += &format!(
        "echo\necho \"Done. Press Enter to register the domain.\"\nread -r _\n{} reload\n",
        quote(&sibling("zrserve").display().to_string())
    );
    script
}

pub fn create_project(
    config: &Path,
    info: &Info,
    terminal: &str,
    template: &str,
    name: &str,
    database: bool,
) -> Result<(), String> {
    if !apps_file::valid_name(name) {
        return Err(t("Names may only use letters, numbers, - and _").into());
    }
    if info.root.join(name).exists() {
        return Err(tf("Already exists: {}", &[&info.root.join(name).display().to_string()]));
    }
    let file = config.with_file_name("state").join("quick.command");
    write_script(&file, &quick_script(config, info, template, name, database))?;
    run_in_terminal(&file, terminal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_templates() {
        assert_eq!(command_for("", "a"), "mkdir -p \"a\"");
        assert_eq!(
            command_for("composer create-project x %s && cd %s", "a"),
            "composer create-project x a && cd a"
        );
        assert_eq!(
            command_for("|cmd /c \"npx create-next-app@latest %s", "a"),
            "npx create-next-app@latest a"
        );
        assert!(command_for("https://wordpress.org/latest.tar.gz", "a").starts_with("curl -fL"));
    }

    #[test]
    fn shell_quoting() {
        assert_eq!(quote("it's"), r"'it'\''s'");
        let info = Info {
            base: "/Users/me/Library/Application Support/zrserve".into(),
            ..Info::default()
        };
        assert!(env_script(&info).starts_with("export PATH='/opt/homebrew/bin"));
    }
}
