# Changelog

## 0.6.0

- Composer is installed together with PHP (official phar, SHA-256 checked); `zrserve install composer latest` adds it to an existing setup.
- Python can be downloaded from the python.org index, with pip.
- Kotlin compiler added (needs Java).
- Rust can be installed on a machine without rustup: the official rustup-init is downloaded and checked first.

## 0.5.1

### Fixed
- Checking for updates failed with HTTP 403 on networks that share an IP address, because GitHub limits anonymous
  API requests. The latest version is now read from the release page redirect, which has no such limit.

## 0.5.0

### Added
- Windows installer (`zrserve-v<version>-windows-x64-setup.exe`): choose the folder and which tools to download
  (Nginx, PHP, MySQL, PostgreSQL, Node.js, Bun, Java, Maven, Gradle). When Laragon is found, either keep using its
  folders in place (programs, databases and www stay where they are) or start fresh.
- macOS disk image (`.dmg`) and a Setup page on first start: project folder and tools to install with Homebrew
- `zrserve install <tool> latest` on Windows, and `zrserve init [--base <folder> --www <folder>]`

## 0.4.1

### Fixed
- The Windows executables now carry the zrserve icon (Explorer, taskbar, shortcuts)

## 0.4.0

### Added
- Self-update: `zrserve update check` and `zrserve update`, also under Preferences > Updates. Downloads the latest
  release, verifies its SHA-256 and replaces the program files in place (the whole `.app` on macOS). Restart afterwards.

## 0.3.0

### Added
- macOS version (Apple Silicon and Intel): native window, command line tool, Homebrew as package source,
  `/etc/hosts` and keychain handling, `.app` bundle. Not yet tried on real hardware.

### Fixed
- Writing the hosts file no longer skips the administrator prompt after the English messages change

## 0.2.0

### Added
- Add, change, reorder and remove project folders on the Sites page

## 0.1.1

- Fix: the Terminal button and Quick App console could close immediately

- Choose which terminal the Terminal button opens, including any other program
- Command history is kept in Command Prompt when Cmder is present

## 0.1.0

First release, for Windows x64.

- Start, stop and restart Nginx, PHP, MySQL, PostgreSQL and Mailpit
- Per-project domains and local HTTPS
- Version management with downloads from official sources
- Apps, cron jobs, Quick App templates
- Native window and tray in English, Indonesian and Japanese
