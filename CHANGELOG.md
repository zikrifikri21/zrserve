# Changelog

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
