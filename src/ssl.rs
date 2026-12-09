//! Local HTTPS: one zrserve CA (constrained to local domains) and one certificate for all sites.

use crate::{
    Config, Result,
    sites::{Site, slash},
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const CA_NAME: &str = "zrserve local CA";

pub fn dir(config: &Config) -> PathBuf {
    config.state.join("ssl")
}

#[cfg(unix)]
fn openssl(_config: &Config) -> Result<PathBuf> {
    // Homebrew's OpenSSL 3 first; the LibreSSL that ships with macOS also works
    [
        "/opt/homebrew/opt/openssl@3/bin/openssl",
        "/usr/local/opt/openssl@3/bin/openssl",
        "/usr/bin/openssl",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
    .ok_or_else(|| "openssl was not found".into())
}

#[cfg(windows)]
fn openssl(config: &Config) -> Result<PathBuf> {
    let bin = config.base.join("bin");
    let apache = fs::read_dir(bin.join("apache"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("bin"));
    apache
        .chain([bin.join("git/usr/bin"), bin.join("git/mingw64/bin")])
        .map(|d| d.join("openssl.exe"))
        .find(|p| p.is_file())
        .ok_or_else(|| "openssl.exe was not found in the bin folder".into())
}

fn run(config: &Config, args: &[&str]) -> Result<String> {
    let out = Command::new(openssl(config)?)
        .args(args)
        .current_dir(dir(config))
        // ignore the default config, which may point to a folder that does not exist
        .env("OPENSSL_CONF", dir(config).join("ca.cnf"))
        .output()?;
    if !out.status.success() {
        return Err(format!("openssl: {}", String::from_utf8_lossy(&out.stderr).trim()).into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Domains the CA may sign: the pattern suffix plus custom hosts outside that suffix.
fn permitted(format: &str, hosts: &[&str]) -> BTreeSet<String> {
    let suffix = format
        .rsplit_once("{name}")
        .and_then(|(_, rest)| rest.split_once('.'))
        .map(|(_, suffix)| suffix.to_ascii_lowercase());
    let mut out = BTreeSet::from(["localhost".to_owned()]);
    out.extend(suffix.clone());
    for host in hosts {
        if !suffix.as_ref().is_some_and(|s| host.ends_with(&format!(".{s}"))) {
            out.insert((*host).to_owned());
        }
    }
    out
}

fn ca_config(domains: &BTreeSet<String>) -> String {
    let names: String = domains.iter().map(|d| format!(",permitted;DNS:{d}")).collect();
    format!(
        "[req]\nprompt=no\ndistinguished_name=dn\nx509_extensions=v3\n[dn]\nCN={CA_NAME}\nO=zrserve\n[v3]\n\
         basicConstraints=critical,CA:TRUE,pathlen:0\nkeyUsage=critical,keyCertSign,cRLSign\n\
         subjectKeyIdentifier=hash\nnameConstraints=critical,permitted;IP:127.0.0.1/255.255.255.255{names}\n"
    )
}

fn leaf_config(hosts: &[&str]) -> String {
    let mut out = String::from(
        "[req]\nprompt=no\ndistinguished_name=dn\n[dn]\nCN=localhost\n[v3]\nbasicConstraints=CA:FALSE\n\
         keyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n\
         subjectAltName=@alt\n[alt]\nIP.1=127.0.0.1\nDNS.1=localhost\n",
    );
    for (i, host) in hosts.iter().enumerate() {
        out += &format!("DNS.{}={host}\n", i + 2);
    }
    out
}

fn same(path: &Path, text: &str) -> bool {
    fs::read_to_string(path).is_ok_and(|old| old == text)
}

fn older_than(path: &Path, days: u64) -> bool {
    let age = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok());
    age.is_none_or(|a| a > Duration::from_secs(days * 86_400))
}

/// Create or renew the certificate only when the domain list changed or expiry is near.
pub fn ensure(config: &Config, sites: &[Site]) -> Result<()> {
    let dir = dir(config);
    fs::create_dir_all(&dir)?;
    let hosts: Vec<&str> = sites.iter().map(|s| s.host.as_str()).collect();

    let ca = ca_config(&permitted(&config.format, &hosts));
    let new_ca =
        !same(&dir.join("ca.cnf"), &ca) || !dir.join("ca.crt").is_file() || older_than(&dir.join("ca.crt"), 3000);
    if new_ca {
        // the config is written to .new first so a failure is not treated as done
        fs::write(dir.join("ca.cnf"), &ca)?;
        let made = run(
            config,
            &[
                "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256", "-days", "3650", "-keyout", "ca.key",
                "-out", "ca.crt", "-config", "ca.cnf",
            ],
        );
        if made.is_err() {
            let _ = fs::remove_file(dir.join("ca.crt"));
        }
        made?;
        println!("new root certificate created");
        // the old CA's "trusted" marker no longer applies; keep it for later removal
        if dir.join("ca.trusted").is_file() {
            fs::rename(dir.join("ca.trusted"), dir.join("ca.old"))?;
        }
    }

    let leaf = leaf_config(&hosts);
    if new_ca
        || !same(&dir.join("site.cnf"), &leaf)
        || !dir.join("site.crt").is_file()
        || older_than(&dir.join("site.crt"), 700)
    {
        let _ = fs::remove_file(dir.join("site.cnf"));
        fs::write(dir.join("site.new"), &leaf)?;
        run(
            config,
            &[
                "req", "-newkey", "rsa:2048", "-nodes", "-keyout", "site.key", "-out", "site.csr", "-config",
                "site.new",
            ],
        )?;
        let serial = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos().to_string();
        run(
            config,
            &[
                "x509",
                "-req",
                "-sha256",
                "-days",
                "800",
                "-in",
                "site.csr",
                "-CA",
                "ca.crt",
                "-CAkey",
                "ca.key",
                "-set_serial",
                &serial,
                "-extfile",
                "site.new",
                "-extensions",
                "v3",
                "-out",
                "site.crt",
            ],
        )?;
        // make sure the name constraints really accept every site
        run(config, &["verify", "-CAfile", "ca.crt", "site.crt"])?;
        fs::rename(dir.join("site.new"), dir.join("site.cnf"))?;
    }
    Ok(())
}

fn thumbprint(config: &Config) -> Result<String> {
    let out = run(config, &["x509", "-in", "ca.crt", "-noout", "-fingerprint", "-sha1"])?;
    let hex = out.split_once('=').ok_or("cannot read the fingerprint")?.1;
    Ok(hex.trim().replace(':', "").to_ascii_lowercase())
}

/// The user's trust store: Windows "Root" store or the macOS login keychain.
#[cfg(windows)]
mod store {
    use super::*;

    fn certutil(args: &[&str]) -> Result<bool> {
        Ok(Command::new("certutil")
            .arg("-user")
            .args(args)
            .output()?
            .status
            .success())
    }

    pub fn has(thumbprint: &str) -> bool {
        certutil(&["-verifystore", "Root", thumbprint]).unwrap_or(false)
    }

    pub fn add(ca: &str) -> Result<bool> {
        certutil(&["-addstore", "Root", ca])
    }

    pub fn remove(thumbprint: &str) -> Result<bool> {
        certutil(&["-delstore", "Root", thumbprint])
    }
}

#[cfg(unix)]
mod store {
    use super::*;

    fn keychain() -> String {
        format!(
            "{}/Library/Keychains/login.keychain-db",
            zrserve::platform::home().display()
        )
    }

    fn security(args: &[&str]) -> Result<std::process::Output> {
        Ok(Command::new("security").args(args).output()?)
    }

    pub fn has(thumbprint: &str) -> bool {
        // the certificate is in the keychain AND marked as trusted
        let listed = security(&["find-certificate", "-a", "-Z", "-c", CA_NAME, &keychain()]).is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_ascii_lowercase()
                .contains(thumbprint)
        });
        listed
            && security(&["dump-trust-settings"])
                .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains(CA_NAME))
    }

    pub fn add(ca: &str) -> Result<bool> {
        Ok(
            security(&["add-trusted-cert", "-r", "trustRoot", "-k", &keychain(), ca])?
                .status
                .success(),
        )
    }

    pub fn remove(thumbprint: &str) -> Result<bool> {
        // -t also removes the trust settings of that certificate
        Ok(security(&[
            "delete-certificate",
            "-Z",
            &thumbprint.to_ascii_uppercase(),
            "-t",
            &keychain(),
        ])?
        .status
        .success())
    }
}

pub fn is_trusted(config: &Config) -> bool {
    thumbprint(config).is_ok_and(|t| store::has(&t))
}

/// Add the CA to the user's trust store. Windows shows its own confirmation dialog.
pub fn trust(config: &Config) -> Result<()> {
    let marker = dir(config).join("ca.trusted");
    if is_trusted(config) {
        fs::write(marker, thumbprint(config)?)?;
        println!("certificate already trusted");
        return Ok(());
    }
    // remove older zrserve CAs so they do not pile up
    let old = dir(config).join("ca.old");
    if old.is_file() {
        store::remove(fs::read_to_string(&old)?.trim())?;
        fs::remove_file(old)?;
    }
    let _ = fs::remove_file(&marker);
    #[cfg(windows)]
    println!("Windows will ask you to confirm; click Yes to trust \"{CA_NAME}\"");
    #[cfg(unix)]
    println!("macOS will ask for your password to trust \"{CA_NAME}\"");
    let ca = slash(&dir(config).join("ca.crt"));
    if !store::add(&ca)? || !is_trusted(config) {
        return Err("certificate not added (cancelled?)".into());
    }
    fs::write(marker, thumbprint(config)?)?;
    println!("certificate trusted; close and reopen your browser");
    Ok(())
}

pub fn untrust(config: &Config) -> Result<()> {
    let marker = dir(config).join("ca.trusted");
    let print = fs::read_to_string(&marker).or_else(|_| thumbprint(config))?;
    if !store::remove(print.trim())? {
        return Err("certificate was not removed".into());
    }
    let _ = fs::remove_file(marker);
    println!("certificate removed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::permitted;

    #[test]
    fn ca_is_limited_to_local_domains() {
        let list = |f, h: &[&str]| permitted(f, h).into_iter().collect::<Vec<_>>();
        assert_eq!(
            list("{name}.zik", &["a.zik", "shop.example"]),
            ["localhost", "shop.example", "zik"]
        );
        assert_eq!(list("{name}-dev.test", &["a-dev.test"]), ["localhost", "test"]);
        assert_eq!(list("dev.{name}", &["dev.a"]), ["dev.a", "localhost"]);
    }
}
