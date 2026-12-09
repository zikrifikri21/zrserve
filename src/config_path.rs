use std::{env, path::PathBuf};

/// ZRSERVE_CONFIG, then the current directory, then the executable's directory and its parents
/// (so double-clicking from target/release still finds the config).
/// When none exists (a new user), a default config is created next to the executable.
pub fn find() -> PathBuf {
    if let Some(p) = env::var_os("ZRSERVE_CONFIG") {
        return PathBuf::from(p);
    }
    let here = PathBuf::from("zrserve.toml");
    if here.is_file() {
        return here;
    }
    env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.ancestors()
                .skip(1)
                .map(|d| d.join("zrserve.toml"))
                .find(|p| p.is_file())
        })
        .or_else(|| app_folder().map(|d| d.join("zrserve.toml")).filter(|p| p.is_file()))
        .or_else(first_run)
        .unwrap_or(here)
}

/// Where a new installation keeps its files. On macOS the program lives inside an app bundle,
/// so the data goes to Application Support instead of next to the executable.
fn app_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    return env::current_exe().ok()?.parent().map(ToOwned::to_owned);
    #[cfg(unix)]
    return Some(crate::platform::home().join("Library/Application Support/zrserve"));
}

fn first_run() -> Option<PathBuf> {
    let base = app_folder()?;
    // not writable (e.g. Program Files): let the "not found" error surface
    std::fs::create_dir_all(&base).ok()?;
    let file = base.join("zrserve.toml");
    let base = base.display().to_string().replace('\\', "/");
    std::fs::write(&file, default_config(&base, &www(&base))).ok()?;
    let _ = std::fs::create_dir_all(www(&base));
    Some(file)
}

/// For the installer: write the first config with a chosen base and project folder.
/// An existing config is never touched.
pub fn init(base: Option<&str>, www_folder: Option<&str>) -> std::io::Result<(PathBuf, bool)> {
    let folder = app_folder().ok_or_else(|| std::io::Error::other("no program folder"))?;
    let file = folder.join("zrserve.toml");
    if file.is_file() {
        return Ok((file, false));
    }
    std::fs::create_dir_all(&folder)?;
    let slash = |s: &str| s.replace('\\', "/");
    let own = slash(&folder.display().to_string());
    let base = base.map_or(own.clone(), slash);
    let www_folder = www_folder.map_or_else(|| www(&own), slash);
    std::fs::write(&file, default_config(&base, &www_folder))?;
    std::fs::create_dir_all(&www_folder)?;
    Ok((file, true))
}

/// Default project folder: next to the program on Windows, ~/Sites on macOS.
fn www(base: &str) -> String {
    #[cfg(windows)]
    return format!("{base}/www");
    #[cfg(unix)]
    return {
        let _ = base;
        format!("{}/Sites", crate::platform::home().display())
    };
}

/// No tool is installed yet; the first version downloaded is selected automatically.
pub fn default_config(base: &str, www: &str) -> String {
    // below 1024 a port needs administrator rights on macOS
    let http = if cfg!(windows) { 80 } else { 8080 };
    format!(
        r#"format = "{{name}}.test"
roots = ["{www}"]
# base folder holding bin/ (tools), data/ (databases), etc/ and usr/. May point at a Laragon folder.
base = "{base}"
services = ["nginx", "php", "mysql"]

[use]

[ports]
http = {http}
https = 0
php = 9100
php_workers = 2
mysql = 3306
postgresql = 5432
smtp = 1025
mailpit = 8025
"#
    )
}
