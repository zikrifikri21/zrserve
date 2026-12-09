//! Site discovery, Nginx vhost config, and zrserve's own block in the hosts file.

use crate::{Config, Result};
use std::{
    collections::BTreeSet,
    fmt, fs,
    path::{Path, PathBuf},
};
use zrserve::platform::{EOL, hosts_file};

/// Hosts block markers; every installation has its own block.
fn markers(instance: &str) -> (String, String) {
    let tag = if instance.is_empty() {
        String::new()
    } else {
        format!(":{instance}")
    };
    (format!("# zrserve{tag} begin"), format!("# zrserve{tag} end"))
}

pub struct Site {
    pub host: String,
    pub target: Target,
}

pub enum Target {
    Dir(PathBuf),
    Proxy(String),
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Target::Dir(d) => write!(f, "{}", slash(d)),
            Target::Proxy(url) => write!(f, "-> {url}"),
        }
    }
}

pub fn slash(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

// Every value below ends up in the Nginx config and hosts file, so it is filtered strictly.
fn valid_host(host: &str) -> bool {
    host.split('.')
        .all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

fn valid_proxy(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && !url.chars().any(|c| c.is_whitespace() || ";{}\"'$#\\".contains(c))
}

fn valid_path(path: &str) -> bool {
    !path.chars().any(|c| c.is_control() || c == '"' || c == '$')
}

pub fn discover(config: &Config) -> Result<Vec<Site>> {
    if !config.format.contains("{name}") {
        return Err("format must contain {name}".into());
    }

    // name -> folder (None for a proxy site without a folder)
    let mut names: Vec<(String, Option<PathBuf>)> = Vec::new();
    let mut seen = BTreeSet::new();
    for root in &config.roots {
        let mut dirs: Vec<PathBuf> = fs::read_dir(root)
            .map_err(|e| format!("{}: {e}", root.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            let Some(name) = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if !seen.insert(name.to_ascii_lowercase()) {
                eprintln!("skipped {}: name already used", slash(&dir));
                continue;
            }
            names.push((name, Some(dir)));
        }
    }
    for (name, o) in &config.site {
        if seen.insert(name.to_ascii_lowercase()) {
            if o.proxy.is_none() {
                eprintln!("[site.{name}] has neither a folder nor a proxy, skipped");
                continue;
            }
            names.push((name.clone(), None));
        }
    }

    let mut sites = Vec::new();
    let mut hosts = BTreeSet::new();
    for (name, dir) in names {
        let o = config
            .site
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&name))
            .map(|(_, o)| o);
        let host = o
            .and_then(|o| o.host.clone())
            .unwrap_or_else(|| config.format.replace("{name}", &name))
            .to_ascii_lowercase();
        if !valid_host(&host) {
            eprintln!("skipped {name}: invalid domain '{host}'");
            continue;
        }
        let target = match (o.and_then(|o| o.proxy.as_ref()), dir) {
            (Some(url), _) if valid_proxy(url) => Target::Proxy(url.clone()),
            (Some(url), _) => return Err(format!("[site.{name}] invalid proxy: {url}").into()),
            (None, Some(dir)) => {
                let dir = match o.and_then(|o| o.root.as_ref()) {
                    Some(sub) => dir.join(sub),
                    None if dir.join("public").is_dir() => dir.join("public"),
                    None => dir,
                };
                if !valid_path(&slash(&dir)) {
                    eprintln!("skipped {name}: the path contains forbidden characters");
                    continue;
                }
                Target::Dir(dir)
            }
            (None, None) => continue,
        };
        if !hosts.insert(host.clone()) {
            return Err(format!("domain used twice: {host}").into());
        }
        sites.push(Site { host, target });
    }
    Ok(sites)
}

pub fn nginx_conf(config: &Config, sites: &[Site], nginx: &Path, certs: Option<&Path>) -> String {
    // Homebrew keeps mime.types and fastcgi_params outside the program folder; zrserve writes its own copies
    let conf = if cfg!(windows) {
        slash(&nginx.join("conf"))
    } else {
        slash(&config.state.join("nginx/conf"))
    };
    let port = config.ports.http;
    let upstream: String = (0..config.ports.php_workers)
        .map(|i| format!("        server 127.0.0.1:{};\n", config.ports.php + i))
        .collect();
    // ssl_certificate sits in http {} so it applies to every server
    let https = config.ports.https;
    let (tls, listen_tls, default_tls) = match certs {
        Some(dir) => (
            format!(
                "    ssl_certificate \"{0}/site.crt\";\n    ssl_certificate_key \"{0}/site.key\";\n    ssl_protocols TLSv1.2 TLSv1.3;\n    ssl_session_cache shared:ssl:10m;\n",
                slash(dir)
            ),
            format!("        listen 127.0.0.1:{https} ssl;\n"),
            format!(" listen 127.0.0.1:{https} ssl default_server;"),
        ),
        None => Default::default(),
    };
    // Homebrew's Nginx has absolute default paths for its pid, logs and temporary files; keep ours in the state folder
    let (global, temp) = if cfg!(windows) {
        Default::default()
    } else {
        let state = slash(&config.state.join("nginx"));
        (
            format!("pid \"{state}/logs/nginx.pid\";\nerror_log \"{state}/logs/error.log\";\n"),
            ["client_body", "proxy", "fastcgi", "uwsgi", "scgi"]
                .map(|kind| format!("    {kind}_temp_path \"{state}/temp/{kind}\";\n"))
                .concat(),
        )
    };
    let mut out = format!(
        r#"# generated by zrserve, do not edit
worker_processes 1;
{global}events {{ worker_connections 1024; }}
http {{
{temp}    include "{conf}/mime.types";
    default_type application/octet-stream;
    client_max_body_size 2000M;
    server_names_hash_bucket_size 128;
    server_names_hash_max_size 4096;
    upstream php_upstream {{
{upstream}    }}
{tls}    server {{ listen 127.0.0.1:{port} default_server;{default_tls} return 404; }}
"#
    );
    let tools = config.base.join("etc/apps");
    if tools.is_dir() {
        // only these two folders are exposed, and only through localhost
        out += &format!(
            r#"    server {{
        listen 127.0.0.1:{port};
{listen_tls}        server_name localhost 127.0.0.1;
        root "{root}";
        index index.php;
        location / {{ return 404; }}
        location ~ ^/(phpMyAdmin|adminer)(/|$) {{
            location ~ \.php$ {{
                try_files $uri =404;
                include "{conf}/fastcgi_params";
                fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
                fastcgi_pass php_upstream;
            }}
        }}
    }}
"#,
            root = slash(&tools)
        );
    }
    for Site { host, target } in sites {
        let body = match target {
            Target::Proxy(url) => format!(
                r#"        location / {{
            proxy_pass {url};
            proxy_http_version 1.1;
            proxy_set_header Host $host;
            proxy_set_header X-Forwarded-For $remote_addr;
            proxy_set_header X-Forwarded-Proto $scheme;
            proxy_buffering off;
            proxy_read_timeout 3600s;
        }}
"#
            ),
            Target::Dir(dir) => format!(
                r#"        root "{root}";
        index index.html index.htm index.php;
        charset utf-8;
        location / {{ try_files $uri $uri/ /index.php$is_args$args; }}
        location ~ \.php$ {{
            try_files $uri =404;
            include "{conf}/fastcgi_params";
            fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
            fastcgi_pass php_upstream;
        }}
        location ~ /\.(?!well-known) {{ deny all; }}
"#,
                root = slash(dir)
            ),
        };
        out += &format!(
            "    server {{\n        listen 127.0.0.1:{port};\n{listen_tls}        server_name {host};\n{body}    }}\n"
        );
    }
    out + "}\n"
}

/// Replace only zrserve's block; other lines are kept.
fn merge_hosts(current: &str, sites: &[Site], instance: &str) -> Result<String> {
    let (begin, end) = markers(instance);
    let mut out = String::new();
    let mut inside = false;
    for line in current.lines() {
        match line.trim() {
            l if l == begin && !inside => inside = true,
            l if l == end && inside => inside = false,
            _ if !inside => {
                out += line;
                out += EOL;
            }
            _ => {}
        }
    }
    if inside {
        return Err("the zrserve block in the hosts file is not closed; fix it by hand".into());
    }
    out += &format!("{begin}{EOL}");
    for site in sites {
        out += &format!("127.0.0.1 {}{EOL}", site.host);
    }
    out += &format!("{end}{EOL}");
    Ok(out)
}

pub fn write_hosts(config: &Config, sites: &[Site]) -> Result<()> {
    let path = config.hosts.clone().unwrap_or_else(hosts_file);
    // read_to_string rejects non UTF-8 files, so content cannot be corrupted silently
    let current = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let new = merge_hosts(&current, sites, &config.instance)?;
    if new == current {
        return Ok(());
    }
    fs::create_dir_all(&config.state)?;
    let backup = config.state.join("hosts.bak");
    if !backup.exists() {
        fs::write(&backup, &current)?;
    }
    fs::write(&path, new).map_err(|e| format!("{}: {e} (needs Administrator rights)", path.display()))?;
    println!("hosts updated");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(host: &str) -> Site {
        Site {
            host: host.into(),
            target: Target::Proxy("http://127.0.0.1:1".into()),
        }
    }

    #[test]
    fn hosts_block_replaced_without_touching_other_lines() {
        let lines = |text: &str| text.replace('\n', EOL);
        let first = merge_hosts(&lines("127.0.0.1 localhost\n10.0.0.1 nas\n"), &[site("a.test")], "").unwrap();
        let second = merge_hosts(&first, &[site("b.zik")], "").unwrap();
        assert!(second.starts_with(&lines("127.0.0.1 localhost\n10.0.0.1 nas\n")));
        assert!(second.contains("127.0.0.1 b.zik"));
        assert!(!second.contains("a.test"));
        assert_eq!(merge_hosts(&second, &[site("b.zik")], "").unwrap(), second);
        // another installation's block is untouched
        let both = merge_hosts(&second, &[site("c.testing")], "testing").unwrap();
        assert!(both.contains("b.zik") && both.contains("# zrserve:testing begin") && both.contains("c.testing"));
        assert!(merge_hosts(&lines("# zrserve begin\nx\n"), &[], "").is_err());
    }

    #[test]
    fn rejects_config_injection() {
        assert!(valid_host("shop.example"));
        for bad in ["a;b.test", "a b.test", "a..test", "", "a.test\n"] {
            assert!(!valid_host(bad), "{bad:?}");
        }
        assert!(valid_proxy("http://127.0.0.1:8000"));
        assert!(!valid_proxy("http://x; root /"));
        assert!(!valid_path("C:/a\"b"));
    }
}
