//! Change ports with `zrserve ports name=number ...`.

use crate::{Config, Result, services};
use std::{collections::BTreeMap, fs, path::Path};

const NAMES: [&str; 7] = ["http", "https", "php", "mysql", "postgresql", "smtp", "mailpit"];

/// Reject out of range numbers and two services on the same port.
fn validate(ports: &BTreeMap<&str, u16>, php_workers: u16) -> Result<()> {
    let mut used: BTreeMap<u16, &str> = BTreeMap::new();
    for (&name, &port) in ports {
        // https = 0 means disabled
        if port == 0 && name == "https" {
            continue;
        }
        let count = if name == "php" { php_workers.max(1) } else { 1 };
        for i in 0..count {
            let p = port
                .checked_add(i)
                .filter(|&p| p != 0)
                .ok_or(format!("port {name} is out of range"))?;
            if let Some(other) = used.insert(p, name) {
                return Err(format!("port {p} is used twice: {other} and {name}").into());
            }
        }
    }
    Ok(())
}

/// Services that must restart when this port changes.
fn affected(name: &str) -> &'static [&'static str] {
    match name {
        "http" | "https" => &["nginx"],
        // the PHP upstream is written into the nginx config
        "php" => &["php", "nginx"],
        "mysql" => &["mysql"],
        "postgresql" => &["postgresql"],
        _ => &["mailpit"],
    }
}

/// Change `name = number` inside [ports] without touching other lines.
fn set_port(text: &str, name: &str, port: u16) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let entry = format!("{name} = {port}");
    match lines.iter().position(|l| l.trim() == "[ports]") {
        Some(start) => {
            let end = lines[start + 1..]
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .map_or(lines.len(), |i| start + 1 + i);
            let existing = (start + 1..end).find(|&i| lines[i].split('=').next().is_some_and(|k| k.trim() == name));
            match existing {
                Some(i) => lines[i] = entry,
                None => lines.insert(start + 1, entry),
            }
        }
        None => lines.extend([String::new(), "[ports]".into(), entry]),
    }
    lines.join("\n") + "\n"
}

pub fn change(config: &Config, path: &Path, pairs: &[String]) -> Result<()> {
    let p = &config.ports;
    let mut ports: BTreeMap<&str, u16> = NAMES
        .into_iter()
        .zip([p.http, p.https, p.php, p.mysql, p.postgresql, p.smtp, p.mailpit])
        .collect();
    let mut text = fs::read_to_string(path)?;
    let mut restart: Vec<&str> = Vec::new();
    for pair in pairs {
        let (name, value) = pair.split_once('=').ok_or(format!("use name=number, not {pair}"))?;
        let name = NAMES
            .into_iter()
            .find(|n| *n == name)
            .ok_or(format!("unknown port: {name}"))?;
        let value: u16 = value.parse().map_err(|_| format!("not a port number: {value}"))?;
        if ports.insert(name, value) != Some(value) {
            text = set_port(&text, name, value);
            restart.extend(affected(name));
        }
    }
    validate(&ports, p.php_workers)?;
    if restart.is_empty() {
        println!("no port changed");
        return Ok(());
    }
    // fixed order, no duplicates
    let restart: Vec<&str> = config
        .services
        .iter()
        .map(String::as_str)
        .filter(|s| restart.contains(s) && services::is_running(config, s))
        .collect();
    // stop BEFORE the config changes: mysqladmin and friends still use the old port
    for service in restart.iter().rev() {
        services::stop(config, Some(service))?;
    }
    fs::write(path, text)?;
    println!("ports saved");
    let new = crate::load()?;
    for service in &restart {
        services::start(&new, Some(service))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_rules() {
        let base = |http, mysql| BTreeMap::from([("http", http), ("https", 0), ("php", 9100), ("mysql", mysql)]);
        assert!(validate(&base(80, 3306), 2).is_ok());
        assert!(validate(&base(80, 80), 2).is_err());
        assert!(validate(&base(80, 9101), 2).is_err());
        assert!(validate(&base(0, 3306), 2).is_err());
        assert_eq!(
            set_port("[ports]\n# x\nhttp = 80\n[site.a]\nhttp = 1\n", "http", 8080),
            "[ports]\n# x\nhttp = 8080\n[site.a]\nhttp = 1\n"
        );
    }
}
