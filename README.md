<p align="center">
  <img src="assets/logo.png" alt="zrserve logo" width="160">
</p>

<h1 align="center">zrserve</h1>

A small, native local development environment for Windows: Nginx, PHP, MySQL, PostgreSQL and Mailpit,
with per-project domains, local HTTPS, version management, cron jobs and project templates.

- **Light.** The window is drawn with Win32 and GDI+ (about 6 MB of private memory); the tray process about 1 MB.
- **Portable.** Three executables and a folder. No installer, no background service.
- **Careful.** It binds to `127.0.0.1` only and stops only the processes it started.
- **Languages:** English, Bahasa Indonesia, 日本語.

## Requirements

- Windows 10 or 11, x64
- [Microsoft Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist) (needed by PHP and MySQL)

macOS and Linux are not supported yet.

## Getting started

1. Download the zip from the [latest release](https://github.com/zikrifikri21/zrserve/releases/latest) and unpack it
   into a writable folder (not `Program Files`).
2. Run `zrserve-gui.exe`. A `zrserve.toml` and a `www` folder are created on first start.
3. Open **Versions** and download Nginx, PHP and MySQL. The first version of each tool is selected automatically.
4. Click **Start All**. Every folder in `www` is served as `http://<folder>.test`.

Writing the Windows hosts file needs Administrator rights; the window asks through a UAC prompt for that step only.

## Features

| Area | What you get |
|---|---|
| Sites | One domain per folder, custom pattern such as `{name}.test`, per-site proxy and host overrides |
| Versions | PHP, MySQL, PostgreSQL, Nginx, Java, Maven, Gradle, Node.js, Bun, Rust (through rustup), Python |
| HTTPS | A local certificate authority restricted to your local domains (needs `openssl.exe`) |
| Automation | Long-running apps, cron jobs, start with Windows |
| Terminal | Command Prompt, Windows Terminal, PowerShell, Git Bash, Cmder, WezTerm, Alacritty or any other program |
| Quick App | Blank, WordPress, Laravel, Next.js, Symfony, CakePHP; extend with `usr/sites.conf` |

## Command line

```
zrserve <sites|status|reload|hosts>
zrserve <start|stop|restart> [service]
zrserve ports http=8080 mysql=3307
zrserve <list|available> [tool]
zrserve install <tool> <version>
zrserve use <tool> <folder>
```

## Configuration

See [`zrserve.example.toml`](zrserve.example.toml). `base` is the folder holding `bin/`, `data/`, `etc/` and `usr/`;
it can point at an existing Laragon folder to reuse its binaries. Set `instance = "name"` to run a second installation
beside the first (use different ports).

## Building from source

```
cargo build --release
cargo test
```

## Known limitations

- Nginx, MySQL and PostgreSQL downloads are verified by HTTPS only; their sources publish no usable checksum.
- HeidiSQL, Mailpit, Composer and OpenSSL are not downloaded by zrserve; place them in `bin/` yourself.
- The window has no screen reader support.

## License

[MIT](LICENSE). Bundled [Phosphor Icons](https://phosphoricons.com) are MIT licensed
([notice](assets/phosphor/LICENSE)). Nginx, PHP, MySQL and the other tools are downloaded from their publishers and
keep their own licences. zrserve is not affiliated with Laragon.
