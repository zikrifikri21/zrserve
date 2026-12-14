//! macOS: Homebrew is the package source. Every installed formula is linked as
//! `<base>/bin/<tool>/<tool>-<version>`, so the rest of zrserve sees the same folder layout as on Windows.

use super::{Config, Result, Tool, find, home, install_rust, numbers, valid_version};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

fn brew() -> Result<PathBuf> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .ok_or_else(|| "Homebrew is not installed; see https://brew.sh".into())
}

/// Homebrew's name for a tool and a series: php and 8.4 give php@8.4.
fn formula(tool: &str, version: &str) -> Result<String> {
    if version.is_empty() || version == "latest" || !matches!(tool, "php" | "mysql" | "postgresql" | "python") {
        return Ok(tool.to_owned());
    }
    if !valid_version(version) {
        return Err(format!("a version may only contain digits and dots: {version}").into());
    }
    Ok(format!("{tool}@{version}"))
}

/// Link the installed formulas of one tool into its folder and drop links that lead nowhere.
pub(super) fn sync(tool: &Tool, home: &Path) {
    let Ok(brew) = brew() else { return };
    let Some(opt) = brew.parent().and_then(Path::parent).map(|prefix| prefix.join("opt")) else {
        return;
    };
    if fs::create_dir_all(home).is_err() {
        return;
    }
    for entry in fs::read_dir(home).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_symlink() && !path.exists() {
            let _ = fs::remove_file(path);
        }
    }
    let versioned = format!("{}@", tool.name);
    for entry in fs::read_dir(opt).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != tool.name && !name.starts_with(&versioned) {
            continue;
        }
        // opt/<formula> points to the current keg, e.g. Cellar/php@8.4/8.4.3
        let Ok(keg) = fs::canonicalize(entry.path()) else {
            continue;
        };
        let Some(version) = keg.file_name().and_then(|v| v.to_str()) else {
            continue;
        };
        let link = home.join(format!("{}-{version}", tool.name));
        if link.symlink_metadata().is_err() {
            let _ = symlink(&keg, link);
        }
    }
}

pub fn available(tool: &str) -> Result<()> {
    find(tool)?;
    match tool {
        "rust" => {
            println!("stable");
            Ok(())
        }
        "nginx" | "mailpit" | "kotlin" => {
            println!("latest");
            Ok(())
        }
        _ => {
            let out = Command::new(brew()?)
                .args(["search", &format!("/^{tool}(@[0-9.]+)?$/")])
                .env("HOMEBREW_NO_AUTO_UPDATE", "1")
                .output()?;
            let text = String::from_utf8_lossy(&out.stdout);
            let mut found: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter_map(|name| {
                    name.strip_prefix(&format!("{tool}@"))
                        .or((name == tool).then_some("latest"))
                })
                .filter(|v| *v == "latest" || valid_version(v))
                .collect();
            // newest first
            found.sort_by_key(|v| std::cmp::Reverse(numbers(v)));
            found.iter().for_each(|v| println!("{v}"));
            Ok(())
        }
    }
}

pub fn install(config: &Config, name: &str, version: &str) -> Result<()> {
    if name == "rust" {
        return install_rust(version);
    }
    if name == "composer" {
        return brew_install("composer");
    }
    let tool = find(name)?;
    let formula = formula(name, version)?;
    brew_install(&formula)?;
    sync(tool, &home(config, tool));
    if name == "php" && brew_install("composer").is_err() {
        println!("composer was not installed; try: zrserve install composer latest");
    }
    Ok(())
}

fn brew_install(formula: &str) -> Result<()> {
    println!("Homebrew is installing {formula}");
    let status = Command::new(brew()?)
        .args(["install", formula])
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
        .env("HOMEBREW_NO_ENV_HINTS", "1")
        .status()?;
    if !status.success() {
        return Err(format!("brew install {formula} failed").into());
    }
    println!("installed: {formula}");
    Ok(())
}

pub fn extract(_: &Config, _: &str, _: &str) -> Result<()> {
    Err("macOS installs tools through Homebrew; use install".into())
}

pub fn set_default(_: &Config, _: &str) -> Result<()> {
    Err("not available on macOS; the Terminal button opens a shell with the selected versions".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_names() {
        assert_eq!(formula("php", "8.4").unwrap(), "php@8.4");
        assert_eq!(formula("php", "latest").unwrap(), "php");
        assert_eq!(formula("nginx", "1.27").unwrap(), "nginx");
        assert_eq!(formula("mysql", "").unwrap(), "mysql");
        assert!(formula("mysql", "8.4; rm -rf").is_err());
    }
}
