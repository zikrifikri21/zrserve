//! Self-update from GitHub releases: `zrserve update check` and `zrserve update`.
//! Files in use cannot be deleted on Windows but can be renamed, so each one is moved aside to
//! `*.zrold` and the new one takes its name; the leftovers are removed on the next run.

use crate::Result;
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const LATEST: &str = "https://api.github.com/repos/zikrifikri21/zrserve/releases/latest";
const DOWNLOADS: &str = "https://github.com/zikrifikri21/zrserve/releases/download/";
const SUFFIX: &str = if cfg!(windows) {
    "-windows-x64.zip"
} else {
    "-macos-universal.zip"
};
const OLD: &str = "zrold";

struct Release {
    version: String,
    zip: String,
    sums: String,
}

fn numbers(v: &str) -> Vec<u32> {
    v.trim_start_matches('v')
        .split('.')
        .map(|n| n.parse().unwrap_or(0))
        .collect()
}

fn curl(extra: &[&str], url: &str) -> Result<Vec<u8>> {
    #[cfg(windows)]
    let program =
        PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32/curl.exe");
    #[cfg(not(windows))]
    let program = PathBuf::from("/usr/bin/curl");
    let out = Command::new(program)
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "20",
        ])
        .args(extra)
        .arg(url)
        .output()?;
    if !out.status.success() {
        return Err(format!("{url}: {}", String::from_utf8_lossy(&out.stderr).trim()).into());
    }
    Ok(out.stdout)
}

fn latest() -> Result<Release> {
    let json: Value = serde_json::from_slice(&curl(&["--max-time", "30"], LATEST)?)?;
    let version = json["tag_name"]
        .as_str()
        .ok_or("the release has no version")?
        .trim_start_matches('v')
        .to_owned();
    let asset = |wanted: &dyn Fn(&str) -> bool| {
        json["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["name"].as_str().is_some_and(wanted))
            .filter_map(|a| a["browser_download_url"].as_str())
            .find(|url| url.starts_with(DOWNLOADS))
            .map(str::to_owned)
    };
    Ok(Release {
        zip: asset(&|n| n.ends_with(SUFFIX)).ok_or("this release has no package for this system")?,
        sums: asset(&|n| n == "SHA256SUMS.txt").ok_or("this release has no checksums")?,
        version,
    })
}

fn newer(release: &Release) -> bool {
    numbers(&release.version) > numbers(env!("CARGO_PKG_VERSION"))
}

pub fn check() -> Result<()> {
    let release = latest()?;
    if newer(&release) {
        println!(
            "update available: {} (installed {})",
            release.version,
            env!("CARGO_PKG_VERSION")
        );
    } else {
        println!("up to date: {}", env!("CARGO_PKG_VERSION"));
    }
    Ok(())
}

fn sha256(file: &Path) -> Result<String> {
    #[cfg(windows)]
    let out = Command::new(
        env::var_os("SystemRoot")
            .map_or("C:\\Windows".into(), PathBuf::from)
            .join("System32/certutil.exe"),
    )
    .args(["-hashfile"])
    .arg(file)
    .arg("SHA256")
    .output()?;
    #[cfg(not(windows))]
    let out = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(file).output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // certutil prints the hash on its second line, shasum at the start of its first
    let line = if cfg!(windows) {
        text.lines().nth(1)
    } else {
        text.lines().next()
    };
    let hash = line.unwrap_or_default().split_whitespace().collect::<String>();
    Ok(hash.to_ascii_lowercase())
}

fn extract(zip: &Path, into: &Path) -> Result<()> {
    #[cfg(windows)]
    let mut command = {
        // the Windows tar refuses entries that escape the destination folder
        let mut c = Command::new(
            env::var_os("SystemRoot")
                .map_or("C:\\Windows".into(), PathBuf::from)
                .join("System32/tar.exe"),
        );
        c.arg("-xf").arg(zip).arg("-C").arg(into);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("/usr/bin/ditto");
        c.args(["-xk"]).arg(zip).arg(into);
        c
    };
    if !command.status()?.success() {
        return Err("extraction failed; the download may be damaged".into());
    }
    Ok(())
}

/// What gets replaced: on Windows the program folder, on macOS the whole `.app` (its signature covers every file).
fn install_target() -> Result<PathBuf> {
    let exe = env::current_exe()?.canonicalize()?;
    if cfg!(windows) {
        return Ok(exe.parent().ok_or("no program folder")?.to_path_buf());
    }
    exe.ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
        .ok_or_else(|| "zrserve is not running from zrserve.app; update it by hand".into())
}

fn aside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{OLD}"));
    PathBuf::from(name)
}

fn remove(path: &Path) {
    let _ = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
}

/// Remove what an earlier update moved aside. Cheap, so every command does it.
pub fn cleanup() {
    let Ok(target) = install_target() else { return };
    if cfg!(windows) {
        for entry in fs::read_dir(&target).into_iter().flatten().flatten() {
            if entry.path().extension().is_some_and(|e| e == OLD) {
                remove(&entry.path());
            }
        }
    } else {
        remove(&aside(&target));
    }
}

pub fn run() -> Result<()> {
    let release = latest()?;
    if !newer(&release) {
        println!("up to date: {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    println!("updating {} -> {}", env!("CARGO_PKG_VERSION"), release.version);
    let target = install_target()?;
    // same volume as the target, so the final step is a rename
    let parent = target.parent().ok_or("no parent folder")?;
    let work = parent.join(".zr-update");
    remove(&work);
    fs::create_dir_all(&work)?;
    let result = apply(&release, &target, &work);
    remove(&work);
    result?;
    println!("updated to {}; restart zrserve to use it", release.version);
    Ok(())
}

fn apply(release: &Release, target: &Path, work: &Path) -> Result<()> {
    let zip = work.join("package.zip");
    println!("downloading {}", release.zip);
    fs::write(&zip, curl(&["--max-time", "600"], &release.zip)?)?;
    let name = release.zip.rsplit('/').next().unwrap_or_default();
    let sums = String::from_utf8_lossy(&curl(&["--max-time", "60"], &release.sums)?).into_owned();
    let expected = sums
        .lines()
        .find(|l| l.split_whitespace().last() == Some(name))
        .and_then(|l| l.split_whitespace().next())
        .ok_or("the checksum list does not mention this package")?;
    if !sha256(&zip)?.eq_ignore_ascii_case(expected) {
        return Err("SHA-256 does not match, download discarded".into());
    }
    println!("SHA-256 matches");
    let new = work.join("new");
    fs::create_dir_all(&new)?;
    extract(&zip, &new)?;

    if cfg!(windows) {
        if !new.join("zrserve.exe").is_file() {
            return Err("the package does not contain zrserve.exe".into());
        }
        for entry in fs::read_dir(&new)?.flatten() {
            let dest = target.join(entry.file_name());
            if dest.exists() {
                remove(&aside(&dest));
                fs::rename(&dest, aside(&dest))?;
            }
            fs::rename(entry.path(), &dest)?;
        }
    } else {
        let app = new.join("zrserve.app");
        if !app.join("Contents/MacOS/zrserve-gui").is_file() {
            return Err("the package does not contain zrserve.app".into());
        }
        remove(&aside(target));
        fs::rename(target, aside(target))?;
        if let Err(e) = fs::rename(&app, target) {
            let _ = fs::rename(aside(target), target); // put the old one back
            return Err(e.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        assert!(numbers("v1.0.0") > numbers("0.99.0"));
        assert_eq!(numbers("0.3.0"), numbers("v0.3.0"));
    }
}
