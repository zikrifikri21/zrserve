mod apps;
mod packages;
mod ports;
mod services;
mod sites;
mod ssl;
mod update;

use serde::Deserialize;
use std::{collections::BTreeMap, env, fs, path::PathBuf, process::ExitCode};
use zrserve::{apps_file, config_path};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: String,
    pub roots: Vec<PathBuf>,
    /// Folder holding bin/, data/, etc/ and usr/. "laragon" is accepted for older configs.
    #[serde(alias = "laragon")]
    pub base: PathBuf,
    pub services: Vec<String>,
    #[serde(rename = "use")]
    pub versions: BTreeMap<String, String>,
    #[serde(default)]
    pub data: BTreeMap<String, PathBuf>,
    pub ports: Ports,
    #[serde(default)]
    pub site: BTreeMap<String, SiteOverride>,
    /// Hosts file; defaults to the Windows one.
    pub hosts: Option<PathBuf>,
    /// Name of an additional installation; separates its hosts block, window, tray and startup entry.
    #[serde(default)]
    pub instance: String,
    #[serde(skip)]
    pub state: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ports {
    pub http: u16,
    /// 0 = HTTPS off
    #[serde(default)]
    pub https: u16,
    pub php: u16,
    pub php_workers: u16,
    pub mysql: u16,
    pub postgresql: u16,
    pub smtp: u16,
    pub mailpit: u16,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct SiteOverride {
    pub host: Option<String>,
    pub root: Option<String>,
    pub proxy: Option<String>,
}

impl Config {
    /// Folder of the selected version, e.g. <base>/bin/php/php-8.4.1
    pub fn bin(&self, tool: &str) -> Result<PathBuf> {
        let version = self.versions.get(tool).ok_or(format!("[use] {tool} is not set"))?;
        let dir = self.base.join("bin").join(tool).join(version);
        if !dir.is_dir() {
            return Err(format!("folder not found: {}", dir.display()).into());
        }
        Ok(dir)
    }
}

fn config_file() -> Result<PathBuf> {
    // `hosts <config>` is how the window calls us through UAC, which does not carry the environment
    let explicit = env::args_os()
        .nth(2)
        .filter(|_| env::args().nth(1).as_deref() == Some("hosts"));
    Ok(std::path::absolute(
        explicit.map(PathBuf::from).unwrap_or_else(config_path::find),
    )?)
}

pub fn load() -> Result<Config> {
    let path = config_file()?;
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut config: Config = toml::from_str(&text)?;
    if !config.instance.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("instance may only use letters, numbers and -".into());
    }
    config.state = path.parent().ok_or("config has no parent folder")?.join("state");
    Ok(config)
}

fn run() -> Result<()> {
    let command = env::args().nth(1).unwrap_or_default();
    const COMMANDS: [&str; 19] = [
        "list",
        "sites",
        "start",
        "stop",
        "status",
        "restart",
        "reload",
        "hosts",
        "available",
        "install",
        "extract",
        "use",
        "default",
        "ssl",
        "app",
        "job",
        "ports",
        "update",
        "init",
    ];
    if !COMMANDS.contains(&command.as_str()) {
        println!(
            "usage: zrserve <sites|status|reload|hosts>
       zrserve <start|stop|restart> [service]
       zrserve ports name=number ...
       zrserve <list|available> [tool]
       zrserve install <tool> <version>
       zrserve extract <tool> <file.zip>
       zrserve use <tool> <folder>
       zrserve default <tool>
       zrserve ssl <trust|untrust>
       zrserve app <start|stop|status> [name]
       zrserve job <name>
       zrserve update [check]
       zrserve init [--base <folder> --www <folder>]"
        );
        return Ok(());
    }
    update::cleanup();
    if command == "update" {
        return if env::args().nth(2).as_deref() == Some("check") {
            update::check()
        } else {
            update::run()
        };
    }
    if command == "init" {
        return init();
    }
    let config = load()?;
    let only = env::args().nth(2);
    let only = only.as_deref();
    let tool = || only.ok_or("name the tool");
    let second = env::args().nth(3);
    let value = || second.as_deref().ok_or("missing argument");
    match command.as_str() {
        "list" => packages::list(&config, only),
        "available" => packages::available(tool()?),
        "install" => packages::install(&config, tool()?, value()?)
            .and_then(|()| packages::select_first(&config, &config_file()?, tool()?)),
        "extract" => packages::extract(&config, tool()?, value()?)
            .and_then(|()| packages::select_first(&config, &config_file()?, tool()?)),
        "use" => packages::select(&config, &config_file()?, tool()?, value()?),
        "default" => packages::set_default(&config, tool()?),
        "ssl" if only == Some("remove") => ssl::untrust(&config),
        "ssl" => {
            ssl::ensure(&config, &sites::discover(&config)?)?;
            ssl::trust(&config)?;
            services::reload(&config)
        }
        "sites" => {
            for s in sites::discover(&config)? {
                println!("{:<40} {}", s.host, s.target);
            }
            Ok(())
        }
        "app" => match (only, second.as_deref()) {
            (Some("status"), _) => apps::status(&config, &config_file()?),
            (Some("start"), Some(name)) => apps::start(&config, &config_file()?, name),
            (Some("stop"), Some(name)) => apps::stop(&config, name),
            _ => Err("usage: zrserve app <start|stop|status> [name]".into()),
        },
        "job" => apps::job(&config, &config_file()?, tool()?),
        "ports" => ports::change(&config, &config_file()?, &env::args().skip(2).collect::<Vec<_>>()),
        "start" => {
            let result = services::start(&config, only);
            if only.is_none() {
                apps::start_auto(&config, &config_file()?)?;
            }
            result
        }
        "stop" => {
            if only.is_none() {
                apps::stop_all(&config, &config_file()?)?;
            }
            services::stop(&config, only)
        }
        "restart" => services::stop(&config, only).and_then(|()| services::start(&config, only)),
        "status" => services::status(&config),
        "hosts" => sites::write_hosts(&config, &sites::discover(&config)?),
        _ => services::reload(&config),
    }
}

/// Used by the Windows installer: write the first config; `--base` reuses an existing Laragon folder.
fn init() -> Result<()> {
    let args: Vec<String> = env::args().skip(2).collect();
    let option = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
    };
    let (file, created) = config_path::init(option("--base"), option("--www"))?;
    if !created {
        println!("{} already exists; left as it is", file.display());
        return Ok(());
    }
    println!("created {}", file.display());
    if option("--base").is_some() {
        packages::adopt(&load()?, &config_file()?)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_config_is_valid() {
        let c: super::Config = toml::from_str(&crate::config_path::default_config("D:/x", "D:/x/www")).unwrap();
        assert!(c.versions.is_empty() && c.ports.https == 0 && c.format == "{name}.test");
    }
}
