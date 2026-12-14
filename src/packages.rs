//! Tool versions: list, download from official sources, extract, select, and make Windows default.
//! Downloads and extraction use the curl.exe, tar.exe and certutil.exe shipped with Windows.

use crate::{Config, Result, services, sites::slash};
#[cfg(windows)]
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use zrserve::platform::exe;

#[cfg(unix)]
mod brew;
#[cfg(unix)]
pub use brew::{available, extract, install, set_default};

pub struct Tool {
    pub name: &'static str,
    /// subfolder of <base>/bin
    dir: &'static str,
    /// file that must exist for a folder to count as a valid installation
    probe: &'static str,
    /// folder name prefix, for directories shared by two tools (java and maven)
    #[cfg_attr(unix, allow(dead_code))] // only used to write the Windows PATH
    prefix: &'static str,
    /// subfolder added to PATH
    path: &'static [&'static str],
    service: Option<&'static str>,
}

const fn tool(
    name: &'static str,
    dir: &'static str,
    probe: &'static str,
    prefix: &'static str,
    path: &'static [&'static str],
    service: Option<&'static str>,
) -> Tool {
    Tool {
        name,
        dir,
        probe,
        prefix,
        path,
        service,
    }
}

#[cfg(unix)]
const TOOLS: &[Tool] = &[
    tool("nginx", "nginx", "bin/nginx", "", &["bin"], Some("nginx")),
    tool("php", "php", "bin/php-cgi", "", &["bin"], Some("php")),
    tool("mysql", "mysql", "bin/mysqld", "", &["bin"], Some("mysql")),
    tool(
        "postgresql",
        "postgresql",
        "bin/postgres",
        "",
        &["bin"],
        Some("postgresql"),
    ),
    tool("mailpit", "mailpit", "bin/mailpit", "", &["bin"], Some("mailpit")),
    tool("python", "python", "libexec/bin/python", "", &["libexec/bin"], None),
    tool("kotlin", "kotlin", "bin/kotlinc", "", &["bin"], None),
    // Rust is managed by rustup (toolchains live in ~/.rustup), not by a folder in bin
    tool("rust", "rust", "", "", &[], None),
];

#[cfg(windows)]
const TOOLS: &[Tool] = &[
    tool("nginx", "nginx", "nginx.exe", "", &[""], Some("nginx")),
    tool("php", "php", "php-cgi.exe", "", &[""], Some("php")),
    tool("mysql", "mysql", "bin/mysqld.exe", "", &["bin"], Some("mysql")),
    tool(
        "postgresql",
        "postgresql",
        "bin/postgres.exe",
        "",
        &["bin"],
        Some("postgresql"),
    ),
    tool("java", "java", "bin/java.exe", "jdk", &["bin"], None),
    tool("maven", "java", "bin/mvn.cmd", "apache-maven", &["bin"], None),
    tool("gradle", "gradle", "bin/gradle.bat", "", &["bin"], None),
    tool("nodejs", "nodejs", "node.exe", "", &[""], None),
    tool("kotlin", "kotlin", "bin/kotlinc.bat", "", &["bin"], None),
    tool("python", "python", "python.exe", "", &["", "Scripts"], None),
    tool("bun", "bun", "bun.exe", "bun-", &[""], None),
    // Rust is managed by rustup (toolchains live in ~/.rustup), not by a folder in bin
    tool("rust", "rust", "", "", &[], None),
];

pub fn find(name: &str) -> Result<&'static Tool> {
    TOOLS
        .iter()
        .find(|t| t.name == name)
        .ok_or_else(|| format!("unknown tool: {name}").into())
}

fn home(config: &Config, tool: &Tool) -> PathBuf {
    config.base.join("bin").join(tool.dir)
}

/// Folder of one version. "bun" means a bun.exe placed directly in bin/bun.
fn folder_of(config: &Config, tool: &Tool, folder: &str) -> PathBuf {
    let home = home(config, tool);
    if tool.name == "bun" && folder == "bun" {
        home
    } else {
        home.join(folder)
    }
}

// ---------- Rust through rustup ----------

/// Where rustup puts cargo and itself. A process started before rustup was installed lacks it in PATH.
fn cargo_bin() -> Option<PathBuf> {
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
        let user = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
        Some(PathBuf::from(user).join(".cargo"))
    })?;
    Some(home.join("bin"))
}

fn rustup_program() -> PathBuf {
    cargo_bin()
        .map(|dir| dir.join(exe("rustup")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| "rustup".into())
}

fn rustup(args: &[&str]) -> Result<std::process::Output> {
    Command::new(rustup_program())
        .args(args)
        .output()
        .map_err(|e| format!("cannot run rustup ({e}); install a Rust version first").into())
}

/// Toolchain names from the output of `rustup toolchain list`.
fn toolchains(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| {
            ["stable", "beta", "nightly"].iter().any(|c| n.starts_with(c))
                || n.starts_with(|c: char| c.is_ascii_digit())
        })
        .map(str::to_owned)
        .collect()
}

fn rustup_run(args: &[&str]) -> Result<()> {
    let out = rustup(args)?;
    // rustup writes progress to stderr
    print!(
        "{}{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    if out.status.success() {
        Ok(())
    } else {
        Err("rustup failed".into())
    }
}

fn install_rust(version: &str) -> Result<()> {
    if !valid_version(version) && !matches!(version, "stable" | "beta" | "nightly") {
        return Err(format!("enter a version number, stable, beta or nightly: {version}").into());
    }
    let first = rustup(&["--version"]).is_err();
    if first {
        bootstrap_rustup()?;
    }
    println!("rustup is installing {version}");
    rustup_run(&[
        "toolchain",
        "install",
        version,
        "--profile",
        "minimal",
        "--component",
        "clippy,rustfmt",
        "--no-self-update",
    ])?;
    if first {
        // so that cargo works in every new terminal, not only in the ones zrserve opens
        rustup_run(&["default", version])?;
        println!("Rust is ready; open a new terminal and run: cargo --version");
    }
    Ok(())
}

/// The official rustup installer, checked against its published SHA-256.
fn bootstrap_rustup() -> Result<()> {
    let arch = std::env::consts::ARCH;
    let target = if cfg!(windows) {
        "x86_64-pc-windows-msvc".to_owned()
    } else {
        format!("{arch}-apple-darwin")
    };
    let url = format!(
        "https://static.rust-lang.org/rustup/dist/{target}/{}",
        exe("rustup-init")
    );
    let file = std::env::temp_dir().join(exe(&format!("zrserve-rustup-init-{}", std::process::id())));
    println!("rustup is not installed; downloading {url}");
    fetch(&url, &file)?;
    let result = run_rustup_init(&url, &file);
    let _ = fs::remove_file(&file);
    result
}

fn run_rustup_init(url: &str, file: &Path) -> Result<()> {
    verify(file, "SHA256", &format!("{url}.sha256"), "rustup-init")?;
    let mut command = Command::new(file);
    command.args(["-y", "--default-toolchain", "none", "--profile", "minimal"]);
    #[cfg(windows)]
    if !has_msvc() {
        // the MSVC toolchain needs Visual Studio's linker; the GNU one brings its own
        println!("Visual Studio C++ tools not found: using the GNU toolchain");
        command.args(["--default-host", "x86_64-pc-windows-gnu"]);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(0o700))?;
        println!("note: building needs Apple's command line tools (xcode-select --install)");
    }
    if !command.status()?.success() {
        return Err("rustup-init failed".into());
    }
    Ok(())
}

#[cfg(windows)]
fn has_msvc() -> bool {
    let Some(programs) = std::env::var_os("ProgramFiles(x86)") else {
        return false;
    };
    Command::new(PathBuf::from(programs).join("Microsoft Visual Studio/Installer/vswhere.exe"))
        .args([
            "-latest",
            "-products",
            "*",
            "-property",
            "installationPath",
            "-requires",
        ])
        .arg("Microsoft.VisualStudio.Component.VC.Tools.x86.x64")
        .output()
        .is_ok_and(|o| !o.stdout.is_empty())
}

fn installed(config: &Config, tool: &Tool) -> Vec<String> {
    if tool.name == "rust" {
        return rustup(&["toolchain", "list"])
            .map(|o| toolchains(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or_default();
    }
    #[cfg(unix)]
    brew::sync(tool, &home(config, tool));
    let mut names: Vec<String> = fs::read_dir(home(config, tool))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join(tool.probe).is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if tool.name == "bun" && home(config, tool).join(tool.probe).is_file() {
        names.push("bun".into());
    }
    names.sort();
    names
}

/// PATH folders of every selected version.
pub fn tool_path(config: &Config) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for tool in TOOLS {
        if let Some(folder) = config.versions.get(tool.name) {
            let root = folder_of(config, tool, folder);
            out.extend(
                tool.path
                    .iter()
                    .map(|sub| if sub.is_empty() { root.clone() } else { root.join(sub) }),
            );
        }
    }
    out.push(config.base.join("bin/composer"));
    if config.versions.contains_key("rust") {
        out.extend(cargo_bin());
    }
    out
}

/// "installed <folder> [*]" and "zip <file>" lines, also read by the window.
pub fn list(config: &Config, only: Option<&str>) -> Result<()> {
    for tool in TOOLS.iter().filter(|t| only.is_none_or(|o| o == t.name)) {
        if only.is_none() {
            println!("# {}", tool.name);
        }
        for name in installed(config, tool) {
            let mark = if config.versions.get(tool.name) == Some(&name) {
                " *"
            } else {
                ""
            };
            println!("installed {name}{mark}");
        }
        for entry in fs::read_dir(home(config, tool)).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            let fits = match tool.name {
                "java" => lower.contains("jdk"),
                "maven" => lower.contains("maven"),
                _ => true,
            };
            if lower.ends_with(".zip") && fits {
                println!("zip {name}");
            }
        }
    }
    Ok(())
}

// ---------- Composer ----------

/// PHP projects need Composer and PHP does not ship it: the official phar into <base>/bin/composer.
#[cfg(windows)]
fn composer(config: &Config) -> Result<()> {
    let dir = config.base.join("bin/composer");
    if dir.join("composer.bat").is_file() {
        println!("composer is already installed");
        return Ok(());
    }
    fs::create_dir_all(&dir)?;
    let url = "https://getcomposer.org/download/latest-stable/composer.phar";
    let part = dir.join(".zr-download.part");
    println!("downloading {url}");
    fetch(url, &part)?;
    verify(&part, "SHA256", &format!("{url}.sha256sum"), "composer.phar")?;
    fs::rename(&part, dir.join("composer.phar"))?;
    fs::write(
        dir.join("composer.bat"),
        "@echo off\r\nphp \"%~dp0composer.phar\" %*\r\n",
    )?;
    println!("installed: composer");
    Ok(())
}

/// PHP is usable without it, so a failure here only warns.
#[cfg(windows)]
fn add_composer(config: &Config) {
    if let Err(e) = composer(config) {
        println!("composer was not installed ({e}); try: zrserve install composer latest");
    }
}

// ---------- official sources ----------

#[cfg(unix)]
fn fetch(url: &str, file: &Path) -> Result<()> {
    let out = Command::new("/usr/bin/curl")
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "20",
            "-o",
        ])
        .arg(file)
        .arg(url)
        .output()?;
    if !out.status.success() {
        return Err(format!("{url}: {}", String::from_utf8_lossy(&out.stderr).trim()).into());
    }
    Ok(())
}

#[cfg(windows)]
fn fetch(url: &str, file: &Path) -> Result<()> {
    curl(&["-o", &slash(file)], url).map(drop)
}

#[cfg(unix)]
fn hash(file: &Path, _sha256: &str) -> Result<String> {
    let out = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(file).output()?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase())
}

/// `value` is the checksum itself or the https URL of a checksum file that names `name`.
fn verify(part: &Path, algorithm: &str, value: &str, name: &str) -> Result<()> {
    let expected = if value.starts_with("https://") {
        let sums_file = part.with_extension("sums");
        fetch(value, &sums_file)?;
        let sums = fs::read_to_string(&sums_file)?;
        fs::remove_file(&sums_file)?;
        // SHASUMS has many lines; a .sha* file holds a single value
        let line = sums.lines().find(|l| l.ends_with(name)).or_else(|| sums.lines().next());
        line.and_then(|l| l.split_whitespace().next())
            .unwrap_or_default()
            .to_owned()
    } else {
        value.to_owned()
    };
    if !hash(part, algorithm)?.eq_ignore_ascii_case(&expected) {
        fs::remove_file(part)?;
        return Err(format!("{algorithm} does not match, download discarded").into());
    }
    println!("{algorithm} matches");
    Ok(())
}

#[cfg(windows)]
fn system(exe: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32").join(exe)
}

#[cfg(windows)]
fn curl(extra: &[&str], url: &str) -> Result<Vec<u8>> {
    let out = Command::new(system("curl.exe"))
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

#[cfg(windows)]
fn text(url: &str) -> Result<String> {
    Ok(String::from_utf8_lossy(&curl(&["--max-time", "60"], url)?).into_owned())
}

#[cfg(windows)]
fn json(url: &str) -> Result<Value> {
    Ok(serde_json::from_str(&text(url)?)?)
}

/// Digits and dots only, so input cannot redirect the URL.
fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn numbers(v: &str) -> Vec<u32> {
    v.split('.').filter_map(|p| p.parse().ok()).collect()
}

/// Newest first, one entry per group (the first `depth` numbers).
#[cfg(windows)]
fn latest_per(mut versions: Vec<String>, depth: usize) -> Vec<String> {
    versions.retain(|v| valid_version(v));
    versions.sort_by_key(|v| std::cmp::Reverse(numbers(v)));
    versions.dedup_by_key(|v| numbers(v).into_iter().take(depth).collect::<Vec<_>>());
    versions
}

/// Every `<before>X<after>` fragment in a page.
#[cfg(windows)]
fn between(page: &str, before: &str, after: &str) -> Vec<String> {
    page.split(before)
        .skip(1)
        .filter_map(|part| part.split_once(after).map(|(v, _)| v.to_owned()))
        .collect()
}

#[cfg(windows)]
pub fn available(tool: &str) -> Result<()> {
    for v in listing(tool)? {
        println!("{v}");
    }
    Ok(())
}

#[cfg(windows)]
fn listing(tool: &str) -> Result<Vec<String>> {
    let strings = |v: &Value, f: &dyn Fn(&Value) -> Option<String>| -> Vec<String> {
        v.as_array().into_iter().flatten().filter_map(f).collect()
    };
    let mut found = match find(tool)?.name {
        "nodejs" => latest_per(
            strings(&json("https://nodejs.org/dist/index.json")?, &|r| {
                r["version"].as_str().map(|v| v.trim_start_matches('v').to_owned())
            }),
            1,
        ),
        "php" => {
            let releases = json("https://windows.php.net/downloads/releases/releases.json")?;
            let all = releases
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(_, r)| r["version"].as_str());
            latest_per(all.map(str::to_owned).collect(), 2)
        }
        "java" => {
            let info = json("https://api.adoptium.net/v3/info/available_releases")?;
            latest_per(
                strings(&info["available_releases"], &|v| v.as_u64().map(|v| v.to_string())),
                1,
            )
        }
        "gradle" => latest_per(
            strings(&json("https://services.gradle.org/versions/all")?, &|r| {
                let stable = r["snapshot"] == false
                    && r["nightly"] == false
                    && r["broken"] == false
                    && r["rcFor"] == ""
                    && r["milestoneFor"] == "";
                r["version"].as_str().filter(|_| stable).map(str::to_owned)
            }),
            2,
        ),
        "maven" => latest_per(
            between(
                &text("https://archive.apache.org/dist/maven/maven-3/")?,
                "href=\"",
                "/\"",
            ),
            2,
        ),
        // Maven Central has every release and, unlike the GitHub API, no rate limit
        "kotlin" => latest_per(
            between(
                &text("https://repo1.maven.org/maven2/org/jetbrains/kotlin/kotlin-compiler/maven-metadata.xml")?,
                "<version>",
                "</version>",
            ),
            2,
        ),
        "python" => latest_per(python_releases()?.into_iter().map(|r| r.0).collect(), 2),
        "nginx" => latest_per(
            between(
                &text("https://nginx.org/en/download.html")?,
                "/download/nginx-",
                ".zip\"",
            ),
            2,
        ),
        "postgresql" => strings(&json("https://www.postgresql.org/versions.json")?, &|r| {
            let major = r["major"].as_str()?;
            (r["supported"] == true).then(|| format!("{major}.{}", r["latestMinor"].as_str().unwrap_or("0")))
        })
        .into_iter()
        .rev()
        .collect(),
        // GitHub release tags: "bun-v1.2.3" and "1.90.0"
        "bun" => latest_per(
            strings(
                &json("https://api.github.com/repos/oven-sh/bun/releases?per_page=40")?,
                &|r| {
                    r["tag_name"]
                        .as_str()
                        .and_then(|t| t.strip_prefix("bun-v"))
                        .map(str::to_owned)
                },
            ),
            2,
        ),
        // MySQL has no release API: take the official tags, then check that the Windows zip exists
        "mysql" => {
            let tags = strings(
                &json("https://api.github.com/repos/mysql/mysql-server/git/matching-refs/tags/mysql-")?,
                &|r| {
                    r["ref"]
                        .as_str()
                        .and_then(|t| t.strip_prefix("refs/tags/mysql-"))
                        .map(|v| v.trim_start_matches("cluster-").to_owned())
                },
            );
            // NOTE: one per major series, except 8.x which offers the 8.4 and 8.0 LTS lines
            let mut seen = Vec::new();
            let mut tries = std::collections::BTreeMap::new();
            let mut ready = Vec::new();
            let three = tags.into_iter().filter(|v| numbers(v).len() == 3).collect();
            for v in latest_per(three, 3) {
                let n = numbers(&v);
                if n[0] < 5 || matches!(n[0], 6 | 7) || (n[0] == 8 && !matches!(n[1], 0 | 4)) {
                    continue;
                }
                let key = (n[0], if n[0] == 8 { n[1] } else { 0 });
                let exists = || {
                    source("mysql", &v)
                        .is_ok_and(|d| d.urls.iter().any(|u| curl(&["--head", "--max-time", "20"], u).is_ok()))
                };
                // at most 8 attempts per series so that listing cannot hang
                let count = tries.entry(key).or_insert(0);
                *count += 1;
                if !seen.contains(&key) && *count <= 8 && exists() {
                    seen.push(key);
                    ready.push(v);
                }
            }
            ready
        }
        "rust" => latest_per(
            strings(
                &json("https://api.github.com/repos/rust-lang/rust/releases?per_page=40")?,
                &|r| r["tag_name"].as_str().map(str::to_owned),
            ),
            2,
        ),
        other => return Err(format!("{other}: no online list, type the version number").into()),
    };
    found.truncate(12);
    if tool == "rust" {
        found.insert(0, "stable".into());
    }
    Ok(found)
}

/// (version, zip URL, SHA-256) of every 64-bit CPython in python.org's own index.
#[cfg(windows)]
fn python_releases() -> Result<Vec<(String, String, String)>> {
    const INDEX: &str = "https://www.python.org/ftp/python/";
    let mut page = Some("index-windows.json".to_owned());
    let mut found = Vec::new();
    // the index is split into a few pages; the limit stops a loop
    for _ in 0..8 {
        let Some(name) = page.take() else { break };
        let data = json(&format!("{INDEX}{name}"))?;
        for r in data["versions"].as_array().into_iter().flatten() {
            let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
            let (version, url) = (text(&r["sort-version"]), text(&r["url"]));
            // leaves out 32-bit, ARM, free-threaded and test builds, and pre-releases
            if valid_version(&version)
                && url.starts_with(INDEX)
                && url.ends_with(&format!("/python-{version}-amd64.zip"))
            {
                found.push((version, url, text(&r["hash"]["sha256"])));
            }
        }
        page = data["next"].as_str().filter(|n| !n.contains('/')).map(str::to_owned);
    }
    Ok(found)
}

#[cfg(windows)]
struct Download {
    urls: Vec<String>,
    /// (algorithm, value or URL of the checksum file)
    checksum: Option<(&'static str, String)>,
}

#[cfg(windows)]
fn source(tool: &str, v: &str) -> Result<Download> {
    if !valid_version(v) {
        return Err(format!("a version may only contain digits and dots: {v}").into());
    }
    let series = || v.split('.').take(2).collect::<Vec<_>>().join(".");
    let plain = |url: String| Download {
        urls: vec![url],
        checksum: None,
    };
    Ok(match find(tool)?.name {
        "nodejs" => Download {
            urls: vec![format!("https://nodejs.org/dist/v{v}/node-v{v}-win-x64.zip")],
            checksum: Some(("SHA256", format!("https://nodejs.org/dist/v{v}/SHASUMS256.txt"))),
        },
        "gradle" => {
            let url = format!("https://services.gradle.org/distributions/gradle-{v}-bin.zip");
            Download {
                checksum: Some(("SHA256", format!("{url}.sha256"))),
                urls: vec![url],
            }
        }
        "kotlin" => {
            let url = format!("https://github.com/JetBrains/kotlin/releases/download/v{v}/kotlin-compiler-{v}.zip");
            Download {
                checksum: Some(("SHA256", format!("{url}.sha256"))),
                urls: vec![url],
            }
        }
        "python" => {
            let (_, url, sum) = python_releases()?
                .into_iter()
                .find(|r| r.0 == v)
                .ok_or(format!("Python {v} has no official zip; pick one from the online list"))?;
            Download {
                urls: vec![url],
                checksum: Some(("SHA256", sum)),
            }
        }
        "maven" => {
            let url = format!("https://archive.apache.org/dist/maven/maven-3/{v}/binaries/apache-maven-{v}-bin.zip");
            Download {
                checksum: Some(("SHA512", format!("{url}.sha512"))),
                urls: vec![url],
            }
        }
        "java" => {
            let list = json(&format!(
                "https://api.adoptium.net/v3/assets/latest/{v}/hotspot?os=windows&architecture=x64&image_type=jdk"
            ))?;
            let package = &list[0]["binary"]["package"];
            let url = package["link"]
                .as_str()
                .ok_or("no JDK for that version (enter a major number such as 21)")?;
            let sum = package["checksum"].as_str().ok_or("JDK checksum is missing")?;
            Download {
                urls: vec![url.into()],
                checksum: Some(("SHA256", sum.into())),
            }
        }
        "php" => {
            let base = "https://windows.php.net/downloads/releases";
            let releases = json(&format!("{base}/releases.json"))?;
            let current = releases
                .as_object()
                .into_iter()
                .flatten()
                .find(|(_, r)| r["version"] == v)
                .and_then(|(_, r)| {
                    r.as_object()?
                        .iter()
                        .find(|(k, _)| k.starts_with("nts-") && k.ends_with("x64"))
                });
            match current {
                Some((_, build)) => Download {
                    urls: vec![format!(
                        "{base}/{}",
                        build["zip"]["path"].as_str().ok_or("PHP download path is empty")?
                    )],
                    checksum: build["zip"]["sha256"].as_str().map(|s| ("SHA256", s.to_owned())),
                },
                None => {
                    // old releases are in the archive; their file names carry varying compiler versions
                    let page = text(&format!("{base}/archives/"))?;
                    let start = format!("php-{v}-nts-Win32-");
                    let compiler = between(&page, &start, "-x64.zip")
                        .into_iter()
                        .find(|c| c.len() <= 5 && c.chars().all(|c| c.is_ascii_alphanumeric()))
                        .ok_or(format!("PHP {v} is not in the official archive"))?;
                    plain(format!("{base}/archives/{start}{compiler}-x64.zip"))
                }
            }
        }
        "mysql" => Download {
            urls: vec![
                format!(
                    "https://cdn.mysql.com/Downloads/MySQL-{}/mysql-{v}-winx64.zip",
                    series()
                ),
                format!("https://cdn.mysql.com/archives/mysql-{}/mysql-{v}-winx64.zip", series()),
            ],
            checksum: None,
        },
        "postgresql" => plain(format!(
            "https://get.enterprisedb.com/postgresql/postgresql-{v}-1-windows-x64-binaries.zip"
        )),
        "nginx" => plain(format!("https://nginx.org/download/nginx-{v}.zip")),
        "bun" => {
            let base = format!("https://github.com/oven-sh/bun/releases/download/bun-v{v}");
            Download {
                urls: vec![format!("{base}/bun-windows-x64.zip")],
                checksum: Some(("SHA256", format!("{base}/SHASUMS256.txt"))),
            }
        }
        other => return Err(format!("{other}: download it manually from the official site").into()),
    })
}

#[cfg(windows)]
fn hash(file: &Path, algorithm: &str) -> Result<String> {
    let out = Command::new(system("certutil.exe"))
        .arg("-hashfile")
        .arg(file)
        .arg(algorithm)
        .output()?;
    let line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .nth(1)
        .unwrap_or_default()
        .replace(' ', "");
    Ok(line.to_ascii_lowercase())
}

#[cfg(windows)]
pub fn install(config: &Config, name: &str, version: &str) -> Result<()> {
    if name == "composer" {
        return composer(config);
    }
    let tool = find(name)?;
    if name == "rust" {
        return install_rust(version);
    }
    let newest;
    let version = if version == "latest" {
        newest = listing(name)?.into_iter().next().ok_or("no online version found")?;
        println!("latest is {newest}");
        newest.as_str()
    } else {
        version
    };
    let download = source(name, version)?;
    let dir = home(config, tool);
    fs::create_dir_all(&dir)?;
    let part = dir.join(".zr-download.part");
    let mut url = None;
    let mut last = String::new();
    for candidate in &download.urls {
        println!("downloading {candidate}");
        match curl(&["-o", &slash(&part)], candidate) {
            Ok(_) => {
                url = Some(candidate);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let url = url.ok_or(format!("download failed: {last}"))?;
    let file = url.rsplit('/').next().unwrap_or("paket.zip").replace("%2B", "+");

    match &download.checksum {
        Some((algorithm, value)) => verify(&part, algorithm, value, &file)?,
        None => println!("note: this source has no checksum; HTTPS only"),
    }
    // Bun uses one zip name for every version, so the version is added
    let file = if name == "bun" {
        format!("bun-{version}-windows-x64.zip")
    } else {
        file
    };
    let zip = dir.join(&file);
    fs::rename(&part, &zip)?;
    extract(config, name, &file)?;
    if name == "php" {
        add_composer(config);
    }
    Ok(())
}

// ---------- extraction ----------

#[cfg(windows)]
pub fn extract(config: &Config, name: &str, file: &str) -> Result<()> {
    let tool = find(name)?;
    if Path::new(file).file_name().and_then(|f| f.to_str()) != Some(file) {
        return Err("the zip name must not contain folders".into());
    }
    let dir = home(config, tool);
    let zip = dir.join(file);
    let temp = dir.join(".zr-extract");
    if temp.exists() {
        fs::remove_dir_all(&temp)?;
    }
    fs::create_dir_all(&temp)?;
    println!("extracting {file}");
    // the Windows tar refuses entries that escape the destination folder
    let status = Command::new(system("tar.exe"))
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(&temp)
        .status()?;
    if !status.success() {
        return Err("extraction failed; the zip may be damaged".into());
    }
    let entries: Vec<PathBuf> = fs::read_dir(&temp)?.flatten().map(|e| e.path()).collect();
    let single = match entries.as_slice() {
        [only] if only.is_dir() => Some(only.clone()),
        _ => None,
    };
    let root = single.clone().unwrap_or_else(|| temp.clone());
    // the top folder gives the name unless missing or generic (PostgreSQL: "pgsql")
    let stem = file.strip_suffix(".zip").unwrap_or(file);
    let folder = match single.as_ref().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
        Some(top) if top != "pgsql" && top != "kotlinc" && !top.starts_with("bun-windows") => top.to_owned(),
        _ => stem.to_owned(),
    };
    let target = dir.join(&folder);
    let result = if !root.join(tool.probe).is_file() {
        Err(format!("this zip is not {name} for Windows ({} is missing)", tool.probe).into())
    } else if target.exists() {
        Err(format!("already exists: {}", slash(&target)).into())
    } else {
        fs::rename(&root, &target).map_err(Into::into)
    };
    if temp.exists() {
        fs::remove_dir_all(&temp)?;
    }
    result.and_then(|()| prepare(name, &target))?;
    println!("installed: {}", slash(&target));
    Ok(())
}

/// Official PHP and MySQL zips ship without a settings file.
#[cfg(windows)]
fn prepare(name: &str, folder: &Path) -> Result<()> {
    if name == "php" && !folder.join("php.ini").exists() {
        let mut ini = fs::read_to_string(folder.join("php.ini-development"))?;
        ini += &format!(
            "\n; added by zrserve\nextension_dir=\"{}\"\n",
            slash(&folder.join("ext"))
        );
        for e in [
            "curl",
            "fileinfo",
            "gd",
            "gd2",
            "gmp",
            "intl",
            "mbstring",
            "exif",
            "mysqli",
            "openssl",
            "pdo_mysql",
            "pdo_pgsql",
            "pdo_sqlite",
            "pgsql",
            "sqlite3",
            "xsl",
            "zip",
        ] {
            if folder.join(format!("ext/php_{e}.dll")).is_file() {
                ini += &format!("extension=php_{e}.dll\n");
            }
        }
        if folder.join("ext/php_opcache.dll").is_file() {
            ini += "zend_extension=php_opcache.dll\n";
        }
        fs::write(folder.join("php.ini"), ini)?;
    }
    if name == "python" {
        // the official zip has the pip module but no pip.exe; a batch file keeps the folder movable
        let scripts = folder.join("Scripts");
        fs::create_dir_all(&scripts)?;
        for file in ["pip.bat", "pip3.bat"] {
            if !scripts.join("pip.exe").is_file() {
                fs::write(scripts.join(file), "@\"%~dp0..\\python.exe\" -m pip %*\r\n")?;
            }
        }
    }
    if name == "mysql" && !folder.join("my.ini").exists() {
        fs::write(folder.join("my.ini"), "[mysqld]\nmax_allowed_packet=512M\n")?;
    }
    Ok(())
}

// ---------- version selection ----------

/// Change `key = "value"` inside [section] without touching other lines.
fn set_key(text: &str, section: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let header = format!("[{section}]");
    let entry = format!("{key} = \"{value}\"");
    match lines.iter().position(|l| l.trim() == header) {
        Some(start) => {
            let end = lines[start + 1..]
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .map_or(lines.len(), |i| start + 1 + i);
            let existing = (start + 1..end).find(|&i| lines[i].split('=').next().is_some_and(|k| k.trim() == key));
            match existing {
                Some(i) => lines[i] = entry,
                None => lines.insert(start + 1, entry),
            }
        }
        None => lines.extend([String::new(), header, entry]),
    }
    lines.join("\n") + "\n"
}

/// One data folder per series: a database must not be opened by another series.
fn series(name: &str, folder: &str) -> Result<String> {
    let version = folder
        .split('-')
        .find(|p| p.starts_with(|c: char| c.is_ascii_digit()) && p.contains('.'))
        .ok_or(format!("cannot read a version number from the folder name: {folder}"))?;
    let n = numbers(version);
    Ok(match (name, n.as_slice()) {
        ("postgresql", [major, ..]) => major.to_string(),
        ("mysql", [8, 0, ..]) => "8".into(),
        ("mysql", [9, ..]) => "9".into(),
        ("mysql", [major, minor, ..]) => format!("{major}.{minor}"),
        _ => return Err(format!("unrecognised version: {folder}").into()),
    })
}

/// Prepare the data folder for a new version; a non-empty one is left alone.
fn data_dir(config: &Config, name: &str, folder: &str) -> Result<PathBuf> {
    let dir = config
        .base
        .join("data")
        .join(format!("{name}-{}", series(name, folder)?));
    let bin = config.base.join("bin").join(name).join(folder).join("bin");
    let empty = fs::read_dir(&dir).map_or(true, |mut d| d.next().is_none());
    if empty {
        println!("creating a new data folder: {}", slash(&dir));
        fs::create_dir_all(dir.parent().ok_or("data folder has no parent")?)?;
        let status = if name == "mysql" {
            Command::new(bin.join(exe("mysqld")))
                .args(["--no-defaults", "--initialize-insecure"])
                .arg(format!("--datadir={}", slash(&dir)))
                .status()?
        } else {
            Command::new(bin.join(exe("initdb")))
                .arg("-D")
                .arg(&dir)
                .args(["-U", "postgres", "-A", "trust", "-E", "UTF8"])
                .status()?
        };
        if !status.success() {
            return Err("could not create the data folder".into());
        }
    }
    Ok(dir)
}

pub fn select(config: &Config, path: &Path, name: &str, folder: &str) -> Result<()> {
    let tool = find(name)?;
    if !installed(config, tool).iter().any(|f| f == folder) {
        return Err(format!("not installed: {folder}").into());
    }
    let mut new = set_key(&fs::read_to_string(path)?, "use", name, folder);
    if matches!(name, "mysql" | "postgresql") {
        let data = data_dir(config, name, folder)?;
        new = set_key(&new, "data", name, &slash(&data));
    }
    // the old service must stop BEFORE the config changes, or its process is orphaned
    let restart = match tool.service {
        Some(service) if services::is_running(config, service) => {
            services::stop(config, Some(service))?;
            Some(service)
        }
        _ => None,
    };
    fs::write(path, new)?;
    println!("{name} is now {folder}");
    #[cfg(windows)]
    if name == "php" {
        add_composer(config);
    }
    if let Some(service) = restart {
        services::start(&crate::load()?, Some(service))?;
    }
    Ok(())
}

/// Reusing a Laragon folder: select what is installed there and leave its databases where they are.
pub fn adopt(config: &Config, path: &Path) -> Result<()> {
    let mut text = fs::read_to_string(path)?;
    for name in ["nginx", "php", "mysql", "postgresql"] {
        let found = installed(config, find(name)?);
        let Some(folder) = found.last() else { continue };
        if matches!(name, "mysql" | "postgresql") {
            let data = config.base.join("data").join(name);
            let used = fs::read_dir(&data).is_ok_and(|mut d| d.next().is_some());
            // with several versions it is unknown which one the data belongs to
            if found.len() != 1 || !used {
                println!("{name}: choose the version on the Versions page");
                continue;
            }
            text = set_key(&text, "data", name, &slash(&data));
        }
        text = set_key(&text, "use", name, folder);
        println!("{name} is now {folder}");
    }
    fs::write(path, text)?;
    Ok(())
}

/// After installing: if the tool has no selected version yet, select one.
pub fn select_first(config: &Config, path: &Path, name: &str) -> Result<()> {
    // Composer has no versions to choose from
    if name == "composer" || config.versions.contains_key(name) {
        return Ok(());
    }
    match installed(config, find(name)?).pop() {
        Some(folder) => select(config, path, name, &folder),
        None => Ok(()),
    }
}

// ---------- Windows default ----------

#[cfg(windows)]
fn normal(path: &str) -> String {
    let mut p = path.replace('\\', "/").to_ascii_lowercase();
    while p.contains("//") {
        p = p.replace("//", "/");
    }
    p.trim_end_matches('/').to_owned()
}

/// Replace this tool's PATH entries; other entries and their order are kept.
#[cfg(windows)]
fn rewrite_path(old: &str, owned_prefix: &str, new: &[String]) -> String {
    let prefix = normal(owned_prefix);
    let mine = |e: &str| normal(e).starts_with(&prefix);
    let entries: Vec<&str> = old.split(';').filter(|e| !e.is_empty()).collect();
    let at = entries.iter().position(|e| mine(e)).unwrap_or(0);
    let mut out: Vec<String> = entries.iter().filter(|e| !mine(e)).map(|e| e.to_string()).collect();
    out.splice(at.min(out.len())..at.min(out.len()), new.iter().cloned());
    out.join(";")
}

#[cfg(windows)]
fn powershell(script: &str, env: &[(&str, &str)]) -> Result<String> {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .envs(env.iter().copied())
        .output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned().into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

/// Write the user's PATH (and JAVA_HOME). The previous value is backed up.
#[cfg(windows)]
pub fn set_default(config: &Config, name: &str) -> Result<()> {
    let tool = find(name)?;
    let folder = config.versions.get(name).ok_or(format!("[use] {name} is not set"))?;
    if name == "rust" {
        rustup_run(&["default", folder])?;
        println!("rust {folder} is now the rustup default");
        return Ok(());
    }
    let home_dir = home(config, tool);
    let root = folder_of(config, tool, folder);
    if !root.join(tool.probe).is_file() {
        return Err(format!("not installed: {folder}").into());
    }
    let windows = |p: &Path| p.display().to_string().replace('/', "\\");
    let new: Vec<String> = tool
        .path
        .iter()
        .map(|sub| windows(&if sub.is_empty() { root.clone() } else { root.join(sub) }))
        .collect();

    // read unexpanded so %VAR% entries are not turned into fixed values
    let read = "[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment').GetValue('Path','','DoNotExpandEnvironmentNames')";
    let old = powershell(read, &[])?;
    fs::create_dir_all(&config.state)?;
    let backup = config.state.join("path.bak");
    if !backup.exists() {
        fs::write(&backup, &old)?;
    }
    let owned = format!("{}/{}", slash(&home_dir), tool.prefix);
    let path = rewrite_path(&old, &owned, &new);
    powershell(
        "$k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment',$true); $k.SetValue('Path',$env:ZR_PATH,'ExpandString')",
        &[("ZR_PATH", &path)],
    )?;
    if name == "java" {
        powershell(
            "[Environment]::SetEnvironmentVariable('JAVA_HOME',$env:ZR_HOME,'User')",
            &[("ZR_HOME", &windows(&root))],
        )?;
        println!("JAVA_HOME = {}", windows(&root));
    }
    // deleting a missing variable still makes Windows notify other programs
    powershell(
        "[Environment]::SetEnvironmentVariable('ZRSERVE_REFRESH',$null,'User')",
        &[],
    )?;
    println!(
        "{name} {folder} is now the Windows default; open a new terminal. Old PATH: {}",
        slash(&backup)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_key_touches_only_its_line() {
        let text = "a = 1\n[use]\n# komentar\nphp = \"old\"\n[data]\nphp = \"x\"\n";
        let out = set_key(text, "use", "php", "new");
        assert_eq!(out, "a = 1\n[use]\n# komentar\nphp = \"new\"\n[data]\nphp = \"x\"\n");
        assert!(set_key(&out, "use", "java", "jdk-21").contains("[use]\njava = \"jdk-21\"\n"));
        assert!(set_key("a = 1\n", "use", "php", "v").ends_with("[use]\nphp = \"v\"\n"));
    }

    #[cfg(windows)]
    #[test]
    fn path_rewrite_keeps_other_entries() {
        let old = r"C:\x;D:\l\bin\java\jdk-21\\bin;D:\l\bin\java\apache-maven-3\bin;%Y%\z";
        let out = rewrite_path(old, "D:/l/bin/java/jdk", &[r"D:\l\bin\java\jdk-26\bin".into()]);
        assert_eq!(
            out,
            r"C:\x;D:\l\bin\java\jdk-26\bin;D:\l\bin\java\apache-maven-3\bin;%Y%\z"
        );
        assert_eq!(rewrite_path("C:\\x", "D:/l/bin/php/", &["P".into()]), "P;C:\\x");
    }

    #[test]
    fn rustup_listing() {
        let out = "stable-x86_64-pc-windows-msvc (active, default)\n1.90.0-x86_64-pc-windows-msvc\n";
        assert_eq!(
            toolchains(out),
            ["stable-x86_64-pc-windows-msvc", "1.90.0-x86_64-pc-windows-msvc"]
        );
        assert!(toolchains("no installed toolchains\n").is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn newest_per_series() {
        let v = ["1.2.3", "1.10.0", "1.2.9", "2.0-rc1"].map(String::from).to_vec();
        assert_eq!(latest_per(v, 2), ["1.10.0", "1.2.9"]);
    }

    #[test]
    fn versions_and_series() {
        assert!(valid_version("8.4.1") && !valid_version("8.4/../x") && !valid_version(""));
        assert_eq!(series("mysql", "mysql-8.0.30-winx64").unwrap(), "8");
        assert_eq!(series("mysql", "mysql-8.4.2-winx64").unwrap(), "8.4");
        assert_eq!(series("postgresql", "postgresql-16.3-1").unwrap(), "16");
    }
}
