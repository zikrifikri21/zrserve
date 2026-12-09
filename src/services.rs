//! Start, stop and status. zrserve only stops processes it started itself.

use crate::{Config, Result, sites, ssl};
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use zrserve::platform::{Quiet, exe, kill_tree, pick, process_path, same_file};

struct Service {
    name: String,
    port: u16,
    exe: PathBuf,
}

fn services(config: &Config) -> Result<Vec<Service>> {
    let p = &config.ports;
    let mut out = Vec::new();
    // empty = not installed or not selected
    let exe_in = |tool: &str, file: &str| config.bin(tool).map(|d| d.join(file)).unwrap_or_default();
    for kind in &config.services {
        let mut add = |name: &str, port, exe| {
            out.push(Service {
                name: name.into(),
                port,
                exe,
            })
        };
        match kind.as_str() {
            "nginx" => add("nginx", p.http, exe_in("nginx", pick("nginx.exe", "bin/nginx"))),
            "php" => {
                let cgi = exe_in("php", pick("php-cgi.exe", "bin/php-cgi"));
                for i in 0..p.php_workers {
                    add(&format!("php-{i}"), p.php + i, cgi.clone());
                }
            }
            "mysql" => add("mysql", p.mysql, exe_in("mysql", &format!("bin/{}", exe("mysqld")))),
            "postgresql" => add(
                "postgresql",
                p.postgresql,
                exe_in("postgresql", &format!("bin/{}", exe("postgres"))),
            ),
            // on Windows Mailpit is a loose folder in bin/, on macOS a Homebrew tool like the others
            "mailpit" if cfg!(windows) => add("mailpit", p.mailpit, config.base.join("bin/mailpit/mailpit.exe")),
            "mailpit" => add("mailpit", p.mailpit, exe_in("mailpit", "bin/mailpit")),
            other => return Err(format!("unknown service: {other}").into()),
        }
    }
    Ok(out)
}

/// "php" covers php-0, php-1 and so on.
fn matches(name: &str, only: Option<&str>) -> bool {
    only.is_none_or(|o| name == o || name.strip_prefix(o).is_some_and(|rest| rest.starts_with('-')))
}

fn selected(config: &Config, only: Option<&str>) -> Result<Vec<Service>> {
    let mut all = services(config)?;
    all.retain(|s| matches(&s.name, only));
    if all.is_empty() {
        return Err(format!("unknown service: {}", only.unwrap_or("-")).into());
    }
    Ok(all)
}

pub fn is_running(config: &Config, only: &str) -> bool {
    selected(config, Some(only)).is_ok_and(|all| all.iter().any(|s| ours(config, s).is_some()))
}

fn listening(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

fn wait(timeout: u64, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > Duration::from_secs(timeout) {
            return false;
        }
        sleep(Duration::from_millis(200));
    }
    true
}

fn pid_file(config: &Config, name: &str) -> PathBuf {
    config.state.join("run").join(format!("{name}.pid"))
}

/// PID of a live process we own. The exe path is compared because Windows reuses PIDs.
fn ours(config: &Config, s: &Service) -> Option<u32> {
    // without an exe there is nothing to compare against
    if !s.exe.is_file() {
        return None;
    }
    let pid: u32 = fs::read_to_string(pid_file(config, &s.name))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    // NOTE: one child process per check; use the system API if it feels slow
    same_file(&process_path(pid)?, &s.exe).then_some(pid)
}

fn log(config: &Config, name: &str) -> PathBuf {
    config.state.join("logs").join(format!("{name}.log"))
}

fn detached(config: &Config, s: &Service) -> Result<Command> {
    let out = fs::File::create(log(config, &s.name))?;
    let mut command = Command::new(&s.exe);
    command
        .stdin(Stdio::null())
        .stderr(out.try_clone()?)
        .stdout(out)
        .detached();
    Ok(command)
}

fn nginx(config: &Config) -> Result<Command> {
    let mut command = Command::new(config.bin("nginx")?.join(pick("nginx.exe", "bin/nginx")));
    let prefix = format!("{}/", sites::slash(&config.state.join("nginx")));
    command.args(["-p", &prefix, "-c", "conf/nginx.conf"]);
    Ok(command)
}

fn data_dir<'a>(config: &'a Config, kind: &str) -> Result<&'a PathBuf> {
    let dir = config.data.get(kind).ok_or(format!("[data] {kind} is not set"))?;
    if !dir.is_dir() {
        return Err(format!("data folder not found: {}", dir.display()).into());
    }
    // PostgreSQL rejects a data folder from another major version; say so clearly
    if kind == "postgresql" {
        let made = fs::read_to_string(dir.join("PG_VERSION")).unwrap_or_default();
        let version = config.versions.get(kind).map(String::as_str).unwrap_or_default();
        if !version.starts_with(&format!("postgresql-{}.", made.trim())) {
            return Err(format!(
                "data folder was made by PostgreSQL {}, which does not match {version}",
                made.trim()
            )
            .into());
        }
    }
    Ok(dir)
}

fn launch(config: &Config, s: &Service) -> Result<u32> {
    let p = &config.ports;
    let child = match s.name.as_str() {
        "nginx" => {
            let prefix = nginx(config)?.get_args().map(|a| a.to_owned()).collect::<Vec<_>>();
            detached(config, s)?.args(prefix).spawn()?
        }
        "mysql" => {
            let mut command = detached(config, s)?;
            if cfg!(windows) {
                // --defaults-file must be the first argument
                command.arg(format!(
                    "--defaults-file={}",
                    sites::slash(&config.bin("mysql")?.join("my.ini"))
                ));
            } else {
                // a short socket path (macOS limits them to 104 characters) that does not clash with another MySQL
                command
                    .args(["--no-defaults", "--max_allowed_packet=512M", "--mysqlx=OFF"])
                    .arg(format!("--socket=/tmp/zrserve-mysql-{}.sock", p.mysql));
            }
            command
                .arg(format!("--datadir={}", sites::slash(data_dir(config, "mysql")?)))
                .arg(format!("--port={}", p.mysql))
                .arg("--bind-address=127.0.0.1")
                .arg("--console")
                .spawn()?
        }
        "postgresql" => {
            // through pg_ctl: postgres refuses to run directly as Administrator or root
            let data = data_dir(config, "postgresql")?;
            let status = Command::new(s.exe.with_file_name(exe("pg_ctl")))
                .arg("start")
                .arg("-D")
                .arg(data)
                .arg("-l")
                .arg(log(config, &s.name))
                .args(["-o", &format!("-p {}", p.postgresql)])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .quiet()
                .status()?;
            if !status.success() {
                return Err("pg_ctl failed".into());
            }
            let pid = fs::read_to_string(data.join("postmaster.pid"))?;
            return Ok(pid.lines().next().ok_or("postmaster.pid is empty")?.trim().parse()?);
        }
        "mailpit" => detached(config, s)?
            .args(["--smtp", &format!("127.0.0.1:{}", p.smtp)])
            .args(["--listen", &format!("127.0.0.1:{}", p.mailpit)])
            .spawn()?,
        _ => detached(config, s)?
            .args(["-b", &format!("127.0.0.1:{}", s.port)])
            // 0 = do not exit after 500 requests
            .env("PHP_FCGI_MAX_REQUESTS", "0")
            .spawn()?,
    };
    Ok(child.id())
}

/// Write the Nginx config, then test it with `nginx -t`.
fn generate(config: &Config) -> Result<Vec<sites::Site>> {
    let found = sites::discover(config)?;
    let prefix = config.state.join("nginx");
    for dir in ["conf", "logs", "temp"] {
        fs::create_dir_all(prefix.join(dir))?;
    }
    // a certificate failure must not take HTTP down
    let certs = match config.ports.https {
        0 => None,
        _ => match ssl::ensure(config, &found) {
            Ok(()) => Some(ssl::dir(config)),
            Err(e) => {
                eprintln!("warning: HTTPS disabled: {e}");
                None
            }
        },
    };
    if certs.is_some() && !ssl::is_trusted(config) {
        if cfg!(windows) {
            println!("note: Windows does not trust the HTTPS certificate yet (Preferences > Trust HTTPS certificate)");
        } else {
            println!("note: macOS does not trust the HTTPS certificate yet (Preferences > Trust HTTPS certificate)");
        }
    }
    if cfg!(not(windows)) {
        // the Nginx that ships with Homebrew keeps these two files outside the program folder
        let conf = prefix.join("conf");
        fs::write(conf.join("mime.types"), include_str!("../assets/nginx/mime.types"))?;
        fs::write(
            conf.join("fastcgi_params"),
            include_str!("../assets/nginx/fastcgi_params"),
        )?;
    }
    let conf = sites::nginx_conf(config, &found, &config.bin("nginx")?, certs.as_deref());
    fs::write(prefix.join("conf/nginx.conf"), conf)?;
    let test = nginx(config)?.arg("-t").output()?;
    if !test.status.success() {
        return Err(format!("config nginx salah:\n{}", String::from_utf8_lossy(&test.stderr)).into());
    }
    Ok(found)
}

fn update_hosts(config: &Config, found: &[sites::Site]) {
    // failing to write hosts must not stop the other services
    if let Err(e) = sites::write_hosts(config, found) {
        eprintln!("warning: {e}");
    }
}

pub fn start(config: &Config, only: Option<&str>) -> Result<()> {
    let targets = selected(config, only)?;
    for dir in ["run", "logs"] {
        fs::create_dir_all(config.state.join(dir))?;
    }
    if targets.iter().any(|s| s.name == "nginx" && s.exe.is_file()) {
        let found = generate(config)?;
        update_hosts(config, &found);
    }
    let mut failed = false;
    for s in targets {
        if !s.exe.is_file() {
            println!("{:<12} not installed; add it on the Versions page", s.name);
            continue;
        }
        if ours(config, &s).is_some() {
            println!("{:<12} already running", s.name);
            continue;
        }
        let https = config.ports.https;
        let busy = if listening(s.port) {
            Some(s.port)
        } else {
            (s.name == "nginx" && https != 0 && listening(https)).then_some(https)
        };
        if let Some(port) = busy {
            println!("{:<12} FAILED: port {port} is used by another program", s.name);
            failed = true;
            continue;
        }
        let result = launch(config, &s).and_then(|pid| {
            fs::write(pid_file(config, &s.name), pid.to_string())?;
            // an old database (especially during recovery) can take well over 30 seconds
            if wait(180, || listening(s.port)) {
                Ok(())
            } else {
                Err(format!("port {} did not open", s.port).into())
            }
        });
        match result {
            Ok(()) => println!("{:<12} running on port {}", s.name, s.port),
            Err(e) => {
                println!(
                    "{:<12} FAILED: {e} (see {})",
                    s.name,
                    sites::slash(&log(config, &s.name))
                );
                failed = true;
            }
        }
    }
    if failed {
        Err("some services failed".into())
    } else {
        Ok(())
    }
}

fn shutdown(config: &Config, s: &Service, pid: u32) -> Result<()> {
    let mut command = match s.name.as_str() {
        "nginx" => {
            let mut c = nginx(config)?;
            c.args(["-s", "quit"]);
            c
        }
        // mysqladmin reads the root password from the MYSQL_PWD variable
        "mysql" => {
            let mut c = Command::new(s.exe.with_file_name(exe("mysqladmin")));
            c.args(["--no-defaults", "--protocol=tcp", "-h127.0.0.1", "-uroot"])
                .arg(format!("-P{}", s.port))
                .arg("shutdown");
            c
        }
        "postgresql" => {
            let mut c = Command::new(s.exe.with_file_name(exe("pg_ctl")));
            c.args(["stop", "-m", "fast", "-D"])
                .arg(data_dir(config, "postgresql")?);
            c
        }
        _ => kill_tree(pid),
    };
    let out = command.output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned().into());
    }
    // databases are never force killed
    if wait(60, || ours(config, s).is_none()) {
        Ok(())
    } else {
        Err("did not stop yet".into())
    }
}

pub fn stop(config: &Config, only: Option<&str>) -> Result<()> {
    let mut failed = false;
    for s in selected(config, only)?.iter().rev() {
        let Some(pid) = ours(config, s) else {
            println!("{:<12} not started by zrserve", s.name);
            continue;
        };
        match shutdown(config, s, pid) {
            Ok(()) => {
                fs::remove_file(pid_file(config, &s.name))?;
                println!("{:<12} stopped", s.name);
            }
            Err(e) => {
                println!("{:<12} FAILED: {e}", s.name);
                failed = true;
            }
        }
    }
    if failed {
        Err("some services did not stop".into())
    } else {
        Ok(())
    }
}

pub fn status(config: &Config) -> Result<()> {
    for s in services(config)? {
        let state = match (ours(config, &s), listening(s.port)) {
            _ if !s.exe.is_file() => "not installed",
            (Some(_), true) => "running",
            (Some(_), false) => "process alive, port closed",
            (None, true) => "port used by another program",
            (None, false) => "stopped",
        };
        println!("{:<12} {:<6} {state}", s.name, s.port);
    }
    Ok(())
}

pub fn reload(config: &Config) -> Result<()> {
    if config.bin("nginx").is_err() {
        println!("{:<12} not installed; add it on the Versions page", "nginx");
        return Ok(());
    }
    let found = generate(config)?;
    update_hosts(config, &found);
    let running = services(config)?
        .iter()
        .any(|s| s.name == "nginx" && ours(config, s).is_some());
    if running {
        let out = nginx(config)?.args(["-s", "reload"]).output()?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned().into());
        }
        println!("nginx reloaded");
    }
    println!("{} sites", found.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn service_filter() {
        assert!(matches("php-1", Some("php")) && matches("php-1", Some("php-1")) && matches("mysql", None));
        assert!(!matches("php-1", Some("php-0")) && !matches("postgresql", Some("post")));
    }
}
