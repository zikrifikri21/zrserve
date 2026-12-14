<p align="center">
  <img src="assets/logo.png" alt="zrserve logo" width="160">
</p>

<h1 align="center">zrserve</h1>

A small, native local development environment for Windows and macOS: Nginx, PHP, MySQL, PostgreSQL and Mailpit,
with per-project domains, local HTTPS, version management, cron jobs and project templates.

- **Light.** On Windows the window is drawn with Win32 and GDI+ (about 6 MB of private memory); the tray process about 1 MB.
- **Portable.** A few executables and a folder. No installer, no background service.
- **Careful.** It binds to `127.0.0.1` only and stops only the processes it started.
- **Languages:** English, Bahasa Indonesia, 日本語.

## Requirements

- Windows 10 or 11, x64
- [Microsoft Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist) (needed by PHP and MySQL)

macOS (11 or newer, Apple Silicon or Intel) is described in [macOS](#macos). Linux is not supported.

## Getting started

1. Download `zrserve-v<version>-windows-x64-setup.exe` from the
   [latest release](https://github.com/zikrifikri21/zrserve/releases/latest) and run it. It asks where to install
   (per user by default; pick any writable folder) and which tools to download. If Laragon is found, you can keep using
   its folders in place or start fresh. Prefer no installer? Unpack the `windows-x64.zip` into a writable folder
   (not `Program Files`) and run `zrserve-gui.exe`.
2. Open **Versions** any time to add or switch tools. The first version of each tool is selected automatically.
3. Click **Start All**. Every folder in `www` is served as `http://<folder>.test`.

The installer is an Inno Setup `.exe`; there is no `.msi`. Apache is not supported.

Writing the Windows hosts file needs Administrator rights; the window asks through a UAC prompt for that step only.

## macOS

macOS uses [Homebrew](https://brew.sh) as its package source instead of downloading zips.

1. Download `zrserve-v<version>-macos-universal.dmg`, open it and drag `zrserve.app` to Applications
   (a `.zip` with the same app is also published; there is no `.pkg`).
   The app is not notarised: the first time, right-click it and choose **Open**, or run
   `xattr -dr com.apple.quarantine /Applications/zrserve.app`.
2. On first start the **Setup** page asks for the project folder and which tools to install (Nginx, PHP, MySQL,
   PostgreSQL, Mailpit). This runs `brew install` and links the result into zrserve's `bin` folder.
   You can add more later on **Versions**.
3. Put projects in `~/Sites`, then click **Start All**. Every folder is served as `http://<folder>.test:8080`.

Notes:

- Settings and state live in `~/Library/Application Support/zrserve`. The command line tool is inside the app:
  `/Applications/zrserve.app/Contents/MacOS/zrserve`.
- The default HTTP port is 8080, because ports below 1024 need administrator rights on macOS.
- Writing `/etc/hosts` asks for your password; trusting the HTTPS certificate asks for it too (login keychain).
  Firefox keeps its own certificate list.
- There is no tray icon: cron jobs run while the window is open. Java, Node.js, Gradle, Maven and Bun are
  not managed on macOS; use Homebrew for those. Rust is still handled by rustup.

## Features

| Area | What you get |
|---|---|
| Sites | One domain per folder, custom pattern such as `{name}.test`, per-site proxy and host overrides |
| Versions | PHP, MySQL, PostgreSQL, Nginx, Java, Maven, Gradle, Node.js, Bun, Python, Kotlin, Rust (through rustup, installed for you if missing); Nginx, PHP, MySQL, PostgreSQL, Mailpit, Python, Kotlin, Rust (macOS, through Homebrew and rustup) |
| HTTPS | A local certificate authority restricted to your local domains (needs OpenSSL; macOS has it built in) |
| Automation | Long-running apps, cron jobs, start with Windows |
| Terminal | Windows: Command Prompt, Windows Terminal, PowerShell, Git Bash, Cmder, WezTerm, Alacritty or any other program. macOS: Terminal, iTerm, Warp, Ghostty or any app |
| Quick App | Blank, WordPress, Laravel, Next.js, Symfony, CakePHP; extend with `usr/sites.conf` |

## Command line

```
zrserve <sites|status|reload|hosts>
zrserve <start|stop|restart> [service]
zrserve ports http=8080 mysql=3307
zrserve <list|available> [tool]
zrserve install <tool> <version>
zrserve use <tool> <folder>
zrserve update [check]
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
- HeidiSQL, Mailpit and OpenSSL are not downloaded by zrserve; place them in `bin/` yourself. Composer comes with PHP.
- The window has no screen reader support.

## License

[MIT](LICENSE). Bundled [Phosphor Icons](https://phosphoricons.com) are MIT licensed
([notice](assets/phosphor/LICENSE)). Nginx, PHP, MySQL and the other tools are downloaded from their publishers and
keep their own licences. zrserve is not affiliated with Laragon.
