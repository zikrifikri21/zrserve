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
        .or_else(first_run)
        .unwrap_or(here)
}

fn first_run() -> Option<PathBuf> {
    let base = env::current_exe().ok()?.parent()?.to_owned();
    let file = base.join("zrserve.toml");
    let base = base.display().to_string().replace('\\', "/");
    // not writable (e.g. Program Files): let the "not found" error surface
    std::fs::write(&file, default_config(&base)).ok()?;
    let _ = std::fs::create_dir_all(format!("{base}/www"));
    Some(file)
}

/// No tool is installed yet; the first version downloaded is selected automatically.
pub fn default_config(base: &str) -> String {
    format!(
        r#"format = "{{name}}.test"
roots = ["{base}/www"]
# base folder holding bin/ (tools), data/ (databases), etc/ and usr/. May point at a Laragon folder.
base = "{base}"
services = ["nginx", "php", "mysql"]

[use]

[ports]
http = 80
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
