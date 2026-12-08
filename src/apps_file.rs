//! zrserve-apps.toml: user defined apps and cron jobs. Used by the CLI and the window.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct AppsFile {
    #[serde(default)]
    pub app: Vec<App>,
    #[serde(default)]
    pub job: Vec<Job>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct App {
    pub name: String,
    pub dir: String,
    pub command: String,
    /// included in Start All
    #[serde(default)]
    pub auto: bool,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Job {
    pub name: String,
    pub dir: String,
    pub command: String,
    /// five cron fields: minute hour day month weekday
    pub schedule: String,
    #[serde(default)]
    pub enabled: bool,
}

pub fn path(config: &Path) -> PathBuf {
    config.with_file_name("zrserve-apps.toml")
}

pub fn load(config: &Path) -> Result<AppsFile, String> {
    let file = path(config);
    if !file.exists() {
        return Ok(AppsFile::default());
    }
    let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

/// The name is used for log and PID file names.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn field(spec: &str, value: u32, min: u32, max: u32) -> Option<bool> {
    let mut hit = false;
    for part in spec.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (r, s.parse::<u32>().ok().filter(|&s| s > 0)?),
            None => (part, 1),
        };
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (min, max),
            Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
            None => {
                let n = range.parse().ok()?;
                (n, if part.contains('/') { max } else { n })
            }
        };
        if from < min || to > max || from > to {
            return None;
        }
        hit |= (from..=to).contains(&value) && (value - from).is_multiple_of(step);
    }
    Some(hit)
}

/// `None` when the expression is invalid. Weekday 0 = Sunday.
pub fn cron_matches(expr: &str, minute: u32, hour: u32, day: u32, month: u32, weekday: u32) -> Option<bool> {
    let f: Vec<&str> = expr.split_whitespace().collect();
    let [m, h, d, mo, w] = f.as_slice() else { return None };
    let (m, h, mo) = (
        field(m, minute, 0, 59)?,
        field(h, hour, 0, 23)?,
        field(mo, month, 1, 12)?,
    );
    let (dom, dow) = (field(d, day, 1, 31)?, field(w, weekday, 0, 6)?);
    // cron rule: when both day-of-month and weekday are restricted, either one may match
    let date = if *d != "*" && *w != "*" { dom || dow } else { dom && dow };
    Some(m && h && mo && date)
}
