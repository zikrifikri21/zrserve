//! What the windows need from zrserve.toml, and the small edits they make to it. Shared by every platform.

use crate::i18n::t;
use std::{
    fs,
    path::{Path, PathBuf},
};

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

#[derive(Default)]
pub struct Quick {
    pub templates: Vec<(String, String)>,
    pub database: bool,
    pub message: String,
}

const DEFAULT_TEMPLATES: &str = include_str!("../assets/quickapps.conf");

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

#[cfg(test)]
mod tests {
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
