//! zrserve window: Win32 + GDI+. All service work is done by the zrserve.exe next to it.

mod canvas;
mod extras;
mod pages;
mod terminal;

use canvas::{Assets, Canvas, contains, wide};
use extras::Info;
use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::SystemTime,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Gdi::*,
        GdiPlus::{
            GdipCreateBitmapFromScan0, GdipCreateFromHDC, GdipCreateHICONFromBitmap, GdipDeleteGraphics,
            GdipDisposeImage,
        },
    },
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree},
        LibraryLoader::GetModuleHandleW,
    },
    UI::{
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::{BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW},
        WindowsAndMessaging::*,
    },
};
use zrserve::desktop::{Prefs, changed_marker, cli, command, named, sibling, square_logo, win};
use zrserve::{
    apps_file, config_path,
    i18n::{self, t, tf},
};

const WM_DONE: u32 = WM_APP + 1;
const WM_MOUSE_LEFT: u32 = 0x02A3;
const EM_SETCUEBANNER: u32 = 0x1501;
/// COLORREF (0x00BBGGRR) for the text box background (S50) and text (S800).
const EDIT_BACK: u32 = 0x00FCFAF8;
const EDIT_TEXT: u32 = 0x003B291E;

const TOOLS: [(&str, &str, &str, &str); 12] = [
    // (tool, label, folder in bin, official download page)
    ("php", "PHP", "php", "https://windows.php.net/download/"),
    ("mysql", "MySQL", "mysql", "https://dev.mysql.com/downloads/mysql/"),
    (
        "postgresql",
        "PostgreSQL",
        "postgresql",
        "https://www.enterprisedb.com/download-postgresql-binaries",
    ),
    ("nginx", "Nginx", "nginx", "https://nginx.org/en/download.html"),
    ("java", "Java (JDK)", "java", "https://adoptium.net/temurin/releases/"),
    ("maven", "Maven", "java", "https://maven.apache.org/download.cgi"),
    ("gradle", "Gradle", "gradle", "https://gradle.org/releases/"),
    ("nodejs", "Node.js", "nodejs", "https://nodejs.org/en/download"),
    (
        "python",
        "Python",
        "python",
        "https://www.python.org/downloads/windows/",
    ),
    (
        "kotlin",
        "Kotlin",
        "kotlin",
        "https://kotlinlang.org/docs/command-line.html",
    ),
    ("bun", "Bun", "bun", "https://github.com/oven-sh/bun/releases"),
    ("rust", "Rust", "rust", "https://www.rust-lang.org/tools/install"),
];

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Services,
    Sites,
    Preferences,
    Versions,
    Apps,
    Quick,
}

/// Input fields; each one is a native text box.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Field {
    Filter,
    Format,
    Port(usize),
    Version,
    Project,
    Terminal,
    App(usize),
    Job(usize),
}

/// Window commands run after the state change, because they send new messages.
#[derive(Clone, Copy)]
enum WindowCommand {
    Minimize,
    Maximize,
    Close,
    /// folder dialog: replace this project folder, or add one
    PickFolder(Option<usize>),
}

type Action = Box<dyn Fn(&mut App)>;

struct Report {
    log: String,
    status: String,
    sites: String,
}

#[derive(Default)]
struct Versions {
    tool: &'static str,
    installed: Vec<(String, bool)>,
    zips: Vec<String>,
    online: Vec<String>,
    log: String,
    /// database version waiting for confirmation
    confirm: Option<String>,
    /// download, extraction or online listing in progress
    job: Option<(&'static str, mpsc::Receiver<String>)>,
}

struct App {
    window: usize,
    config: PathBuf,
    info: Info,
    prefs: Prefs,
    terminals: Vec<terminal::Terminal>,
    startup: bool,
    report: Report,
    pending: Option<mpsc::Receiver<Report>>,
    /// the tray changed something while we were busy
    stale: bool,
    seen: Option<SystemTime>,
    page: Page,
    menu: bool,
    language_menu: bool,
    feedback: String,
    versions: Versions,
    quick: extras::Quick,
    apps: apps_file::AppsFile,
    apps_status: String,
    fields: HashMap<Field, String>,
    mouse: (f32, f32),
    focus: Option<usize>,
    scroll: f32,
    menu_scroll: f32,
    maximized: bool,
    command: Option<WindowCommand>,
    exit: bool,
}

fn run(config: &Path, args: &[String]) -> Report {
    let mut log = if args.is_empty() {
        String::new()
    } else {
        command(config, "gui.log", args)
    };
    if log.contains("used by another program") {
        log += "\n";
        log += t("Hint: close any other server stack that is using the same port.");
    }
    Report {
        log,
        status: cli(config, "gui.log", &["status".into()]),
        sites: cli(config, "gui.log", &["sites".into()]),
    }
}

/// Work on another thread, then wake the window.
fn spawn<T: Send + 'static>(window: usize, work: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(work());
        // SAFETY: PostMessage may be called from any thread, even with a stale handle
        unsafe { PostMessageW(window as HWND, WM_DONE, 0, 0) };
    });
    rx
}

fn modified(config: &Path) -> Option<SystemTime> {
    fs::metadata(changed_marker(config)).and_then(|m| m.modified()).ok()
}

impl App {
    fn new(config: PathBuf) -> Self {
        let info = Info::read(&config);
        let mut app = App {
            window: 0,
            prefs: Prefs::load(&config),
            terminals: terminal::detect(&info),
            startup: extras::startup_enabled(),
            seen: modified(&config),
            config,
            report: Report {
                log: String::new(),
                status: String::new(),
                sites: String::new(),
            },
            pending: None,
            stale: false,
            page: Page::Home,
            menu: false,
            language_menu: false,
            feedback: String::new(),
            versions: Versions::default(),
            quick: Default::default(),
            apps: Default::default(),
            apps_status: String::new(),
            fields: HashMap::new(),
            mouse: (-1.0, -1.0),
            focus: None,
            scroll: 0.0,
            menu_scroll: 0.0,
            maximized: false,
            command: None,
            exit: false,
            info,
        };
        app.fields.insert(Field::Format, app.info.format.clone());
        app.fill_ports();
        app
    }

    fn value(&self, field: Field) -> &str {
        self.fields.get(&field).map_or("", String::as_str)
    }

    fn idle(&self) -> bool {
        self.pending.is_none()
    }

    fn fill_ports(&mut self) {
        for (i, (name, _)) in pages::PORTS.iter().enumerate() {
            self.fields.insert(Field::Port(i), self.info.port(name).to_string());
        }
    }

    fn start_job(&mut self, args: &[&str]) {
        if self.pending.is_some() {
            return;
        }
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        self.feedback = if args.is_empty() {
            "Checking services…".into()
        } else {
            tf("Running: {}…", &[&args.join(" ")])
        };
        let config = self.config.clone();
        self.pending = Some(spawn(self.window, move || run(&config, &args)));
    }

    /// Collect the results of finished threads.
    fn receive(&mut self) {
        if let Some((kind, out)) = self
            .versions
            .job
            .as_ref()
            .and_then(|(k, rx)| rx.try_recv().ok().map(|o| (*k, o)))
        {
            self.versions.job = None;
            if kind == "online" && !out.contains("error:") {
                self.versions.online = out.lines().map(str::to_owned).collect();
            } else {
                self.versions.log = out;
                // the first version is selected automatically: reload config and status
                self.info = Info::read(&self.config);
                self.refresh_installed();
                self.start_job(&[]);
            }
        }
        let Some(report) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        self.pending = None;
        self.feedback = match report
            .log
            .lines()
            .find(|l| l.contains("FAILED") || l.contains("error") || l.contains("NOT updated"))
        {
            Some(problem) => i18n::line(problem).split_whitespace().collect::<Vec<_>>().join(" "),
            None if report.log.is_empty() => "Choose an action to get started.".into(),
            None => "Done.".into(),
        };
        // a bare refresh does not clear the last message
        let log = if report.log.is_empty() {
            std::mem::take(&mut self.report.log)
        } else {
            report.log.clone()
        };
        self.report = Report { log, ..report };
        // `use` and `ports` change the config
        self.info = Info::read(&self.config);
        self.fill_ports();
        if self.page == Page::Versions {
            self.refresh_installed();
        }
        if self.page == Page::Apps {
            self.load_apps();
        }
        if std::mem::take(&mut self.stale) {
            self.start_job(&[]);
        }
    }

    /// Called periodically: reload the status when the tray has run something.
    fn tick(&mut self) -> bool {
        let now = modified(&self.config);
        if now != self.seen {
            self.seen = now;
            self.stale = self.pending.is_some();
            self.start_job(&[]);
            return true;
        }
        // download progress
        self.page == Page::Versions && self.versions.job.is_some()
    }

    fn go(&mut self, page: Page) {
        match page {
            Page::Home => self.info = Info::read(&self.config),
            Page::Apps => self.load_apps(),
            Page::Quick => self.quick = extras::templates(&self.info),
            _ => {}
        }
        self.page = page;
        (self.scroll, self.focus, self.menu, self.language_menu) = (0.0, None, false, false);
    }

    /// (name, port, state) from `zrserve status`
    fn services(&self) -> Vec<(String, String, String)> {
        self.report
            .status
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let (name, port) = (parts.next()?, parts.next()?);
                port.parse::<u16>().ok()?;
                Some((name.into(), port.into(), parts.collect::<Vec<_>>().join(" ")))
            })
            .collect()
    }

    fn running(&self) -> (usize, usize) {
        let all = self.services();
        (all.iter().filter(|s| s.2 == "running").count(), all.len())
    }

    fn report_error(&mut self, result: Result<(), String>) {
        if let Err(e) = result {
            self.feedback = e;
        }
    }

    fn home_action(&mut self, label: &str) {
        let result = match label {
            "Start All" => return self.start_job(&["start"]),
            "Stop All" => return self.start_job(&["stop"]),
            "Web" => return self.go(Page::Sites),
            "Database" => extras::database(&self.info, &self.prefs.database),
            "Terminal" => terminal::open(
                &self.info,
                &self.config.with_file_name("state"),
                &self.terminals,
                &self.prefs.terminal,
            ),
            _ => extras::explorer(&self.info.root),
        };
        self.report_error(result);
    }

    fn set_language(&mut self, code: &str) {
        self.prefs.language = code.into();
        i18n::set(code);
        self.save_prefs();
        (self.menu, self.language_menu) = (false, false);
        // the tray menu is built once, so restart that process
        thread::spawn(|| {
            win::quit_tray();
            thread::sleep(std::time::Duration::from_millis(900));
            let _ = Command::new(sibling("zrserve-tray.exe")).arg("--restarted").spawn();
        });
    }

    fn menu_action(&mut self, label: &str) {
        // the menu stays open: this row only reveals the language choices
        if label == "zrserve" {
            self.language_menu = true;
            return;
        }
        self.menu = false;
        match label {
            "Project" => self.go(Page::Sites),
            "Mailpit" => self.go(Page::Services),
            "Quick app" => self.go(Page::Quick),
            "Apps & Cron" => self.go(Page::Apps),
            "Versions" => self.show_versions("php"),
            "Tools" | "Preferences" => self.go(Page::Preferences),
            "Exit" => {
                self.exit = true;
                self.command = Some(WindowCommand::Close);
            }
            _ => {
                if let Some(t) = TOOLS.iter().find(|t| t.1 == label) {
                    self.show_versions(t.0);
                }
            }
        }
    }

    fn show_versions(&mut self, tool: &'static str) {
        self.go(Page::Versions);
        // keep a running download visible
        if self.versions.job.is_none() {
            self.versions = Versions {
                tool,
                ..Versions::default()
            };
            self.fields.remove(&Field::Version);
            self.refresh_installed();
        }
    }

    fn refresh_installed(&mut self) {
        let out = cli(
            &self.config,
            "gui-list.log",
            &["list".into(), self.versions.tool.into()],
        );
        let v = &mut self.versions;
        v.installed = out
            .lines()
            .filter_map(|l| l.strip_prefix("installed "))
            .map(|l| match l.strip_suffix(" *") {
                Some(name) => (name.to_owned(), true),
                None => (l.to_owned(), false),
            })
            .collect();
        v.zips = out
            .lines()
            .filter_map(|l| l.strip_prefix("zip "))
            .map(str::to_owned)
            .collect();
    }

    fn package_job(&mut self, kind: &'static str, args: &[&str]) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let config = self.config.clone();
        self.versions.job = Some((kind, spawn(self.window, move || cli(&config, "gui-package.log", &args))));
    }

    fn save_roots(&mut self, roots: Vec<PathBuf>) {
        match extras::set_roots(&self.config, &roots) {
            Ok(()) => {
                self.info = Info::read(&self.config);
                self.start_job(&["reload"]);
            }
            Err(e) => self.feedback = e,
        }
    }

    fn picked_folder(&mut self, index: Option<usize>, folder: PathBuf) {
        let mut roots = self.info.roots.clone();
        let key = |p: &Path| {
            p.display()
                .to_string()
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_lowercase()
        };
        if roots.iter().any(|r| key(r) == key(&folder)) {
            self.feedback = t("That folder is already listed.").into();
            return;
        }
        match index.and_then(|i| roots.get_mut(i)) {
            Some(slot) => *slot = folder,
            None => roots.push(folder),
        }
        self.save_roots(roots);
    }

    fn apply_format(&mut self) {
        match extras::set_format(&self.config, self.value(Field::Format).trim()) {
            Ok(()) => {
                self.info = Info::read(&self.config);
                self.start_job(&["reload"]);
            }
            Err(e) => self.feedback = e,
        }
    }

    fn toggle_startup(&mut self) {
        let result = extras::set_startup(!self.startup);
        self.startup = extras::startup_enabled();
        self.report_error(result);
    }

    fn save_prefs(&mut self) {
        let result = self.prefs.save(&self.config);
        self.report_error(result);
    }

    fn open_logs(&mut self) {
        let result = extras::explorer(&self.config.with_file_name("state").join("logs"));
        self.report_error(result);
    }

    fn load_apps(&mut self) {
        match apps_file::load(&self.config) {
            Ok(apps) => self.apps = apps,
            Err(e) => self.feedback = e,
        }
        self.apps_status = cli(&self.config, "gui-apps.log", &["app".into(), "status".into()]);
    }

    fn save_apps(&mut self) {
        let result = toml::to_string_pretty(&self.apps)
            .map_err(|e| e.to_string())
            .and_then(|t| fs::write(apps_file::path(&self.config), t).map_err(|e| e.to_string()));
        self.report_error(result);
    }

    fn take(&mut self, field: Field) -> String {
        self.fields.remove(&field).unwrap_or_default()
    }

    fn add_app(&mut self) {
        let app = apps_file::App {
            name: self.take(Field::App(0)),
            dir: self.take(Field::App(1)),
            command: self.take(Field::App(2)),
            ..Default::default()
        };
        self.apps.app.push(app);
        self.save_apps();
    }

    fn add_job(&mut self) {
        let job = apps_file::Job {
            name: self.take(Field::Job(0)),
            schedule: self.take(Field::Job(1)),
            dir: self.take(Field::Job(2)),
            command: self.take(Field::Job(3)),
            enabled: true,
        };
        self.apps.job.push(job);
        self.save_apps();
    }

    fn remove_app(&mut self, i: usize) {
        if i < self.apps.app.len() {
            self.apps.app.remove(i);
            self.save_apps();
        }
    }

    fn remove_job(&mut self, i: usize) {
        if i < self.apps.job.len() {
            self.apps.job.remove(i);
            self.save_apps();
        }
    }

    fn create_project(&mut self, template: &str, value: &str) {
        let name = self.value(Field::Project).trim().to_owned();
        self.quick.message = match extras::create_project(&self.config, &self.info, value, &name, self.quick.database) {
            Ok(()) => tf(
                "Creating {} with {}. Follow the progress in the console window.",
                &[&name, template],
            ),
            Err(e) => e,
        };
    }
}

// ---------- window ----------

struct Control {
    field: Field,
    handle: HWND,
    hint: String,
    bounds: (i32, i32, i32, i32),
    visible: bool,
}

struct State {
    app: App,
    assets: Assets,
    frame: pages::Frame,
}

thread_local! {
    // Two separate stores: changing a text box sends messages that change the state.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static CONTROLS: RefCell<Vec<Control>> = const { RefCell::new(Vec::new()) };
    static EDIT_STYLE: RefCell<(HBRUSH, HFONT)> = const { RefCell::new((null_mut(), null_mut())) };
}

/// Borrow the state; None while it is already borrowed (nested message).
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

fn scale(window: HWND) -> f32 {
    // SAFETY: our own window handle
    unsafe { GetDpiForWindow(window) as f32 / 96.0 }
}

fn redraw(window: HWND) {
    // SAFETY: our own window handle
    unsafe { InvalidateRect(window, null(), 0) };
}

/// Run the window command requested by an action, outside the state borrow.
fn after(window: HWND) {
    let command = with(|s| s.app.command.take()).flatten();
    // the dialog sends messages of its own, so it opens outside the state borrow
    if let Some(WindowCommand::PickFolder(index)) = command
        && let Some(folder) = pick_folder(window, t("Choose a project folder"))
    {
        with(|s| s.app.picked_folder(index, folder));
    }
    // SAFETY: our own window handle
    unsafe {
        match command {
            Some(WindowCommand::Close) => {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
            Some(WindowCommand::Minimize) => {
                ShowWindow(window, SW_MINIMIZE);
            }
            Some(WindowCommand::Maximize) => {
                ShowWindow(window, if IsZoomed(window) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
            }
            Some(WindowCommand::PickFolder(_)) | None => {}
        }
    }
    redraw(window);
}

/// The Windows folder dialog; None when cancelled.
// NOTE: paths are limited to MAX_PATH, IFileOpenDialog if longer ones are needed
fn pick_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    let title = wide(title);
    let mut name = [0u16; 260];
    let mut path = [0u16; 260];
    // SAFETY: both buffers hold MAX_PATH characters; the returned list is freed once
    unsafe {
        let info = BROWSEINFOW {
            hwndOwner: owner,
            pszDisplayName: name.as_mut_ptr(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            ..std::mem::zeroed()
        };
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let found = SHGetPathFromIDListW(list, path.as_mut_ptr());
        CoTaskMemFree(list.cast());
        let length = path.iter().position(|&c| c == 0)?;
        (found != 0).then(|| String::from_utf16_lossy(&path[..length]).into())
    }
}

fn activate(window: HWND, index: usize) {
    // take the action out first so it may change the state
    with(|s| {
        if index < s.frame.hits.len() {
            let hit = s.frame.hits.swap_remove(index);
            s.frame.hits.clear();
            (hit.action)(&mut s.app);
        }
    });
    after(window);
}

fn edit_font(window: HWND) -> HFONT {
    let height = -(12.5 * scale(window)).round() as i32;
    // SAFETY: the font name is NUL terminated
    unsafe { CreateFontW(height, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr()) }
}

/// Match the text boxes to what the last paint asked for.
fn sync_controls(window: HWND) {
    let Some(wanted) = with(|s| {
        let k = scale(window);
        s.frame
            .edits
            .iter()
            .map(|e| {
                let r = &e.rect;
                let bounds = (
                    (r.X * k) as i32,
                    (r.Y * k) as i32,
                    (r.Width * k) as i32,
                    (r.Height * k) as i32,
                );
                (e.field, bounds, t(e.hint).to_owned(), s.app.value(e.field).to_owned())
            })
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    CONTROLS.with(|controls| {
        // nested messages do not need to sync again
        let Ok(mut controls) = controls.try_borrow_mut() else {
            return;
        };
        for c in controls.iter_mut() {
            if c.visible && !wanted.iter().any(|w| w.0 == c.field) {
                // SAFETY: control handle owned by this window
                unsafe { ShowWindow(c.handle, SW_HIDE) };
                c.visible = false;
            }
        }
        for (field, bounds, hint, value) in wanted {
            let index = controls.iter().position(|c| c.field == field).unwrap_or_else(|| {
                let id = controls.len();
                // SAFETY: the built-in EDIT class; strings are NUL terminated
                let handle = unsafe {
                    let style = WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32;
                    let handle = CreateWindowExW(
                        0,
                        wide("EDIT").as_ptr(),
                        null(),
                        style,
                        0,
                        0,
                        0,
                        0,
                        window,
                        (id + 100) as _,
                        GetModuleHandleW(null()),
                        null(),
                    );
                    let font = EDIT_STYLE.with_borrow(|s| s.1);
                    SendMessageW(handle, WM_SETFONT, font as WPARAM, 0);
                    handle
                };
                controls.push(Control {
                    field,
                    handle,
                    hint: String::new(),
                    bounds: (0, 0, 0, 0),
                    visible: false,
                });
                id
            });
            let c = &mut controls[index];
            if c.hint != hint {
                // SAFETY: the text is NUL terminated
                unsafe { SendMessageW(c.handle, EM_SETCUEBANNER, 1, wide(&hint).as_ptr() as LPARAM) };
                c.hint = hint;
            }
            // SAFETY: control handle owned by this window; the buffer matches the given length
            unsafe {
                let mut buffer = vec![0u16; GetWindowTextLengthW(c.handle) as usize + 1];
                let length = GetWindowTextW(c.handle, buffer.as_mut_ptr(), buffer.len() as i32);
                if String::from_utf16_lossy(&buffer[..length.max(0) as usize]) != value {
                    SetWindowTextW(c.handle, wide(&value).as_ptr());
                }
                if c.bounds != bounds {
                    c.bounds = bounds;
                    MoveWindow(c.handle, bounds.0, bounds.1, bounds.2, bounds.3, 1);
                }
                if !c.visible {
                    c.visible = true;
                    ShowWindow(c.handle, SW_SHOWNA);
                }
            }
        }
    });
}

/// A text box changed because the user typed.
fn typed(window: HWND, id: usize, handle: HWND) {
    let field = CONTROLS.with(|c| c.try_borrow().ok()?.get(id.checked_sub(100)?).map(|c| c.field));
    // while syncing changes the text itself the list is borrowed: ignore
    let Some(field) = field else { return };
    // SAFETY: the buffer matches the given length
    let value = unsafe {
        let mut buffer = vec![0u16; GetWindowTextLengthW(handle) as usize + 1];
        let length = GetWindowTextW(handle, buffer.as_mut_ptr(), buffer.len() as i32);
        String::from_utf16_lossy(&buffer[..length.max(0) as usize])
    };
    with(|s| s.app.fields.insert(field, value));
    redraw(window);
}

/// Paint into a memory bitmap and copy once to avoid flicker.
unsafe fn paint(window: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let screen = BeginPaint(window, &mut ps);
        let mut client: RECT = std::mem::zeroed();
        GetClientRect(window, &mut client);
        let (w, h) = (client.right.max(1), client.bottom.max(1));
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let previous = SelectObject(memory, bitmap);
        let mut g = null_mut();
        GdipCreateFromHDC(memory, &mut g);
        let k = scale(window);
        Canvas::prepare(g, k);
        let maximized = IsZoomed(window) != 0;
        with(|s| {
            s.app.maximized = maximized;
            let canvas = Canvas { g, assets: s.assets };
            s.frame = pages::draw(canvas, &s.app, w as f32 / k, h as f32 / k);
            // the content got shorter: pull the scroll position back
            if s.app.scroll > s.frame.max_scroll {
                s.app.scroll = s.frame.max_scroll;
                s.frame = pages::draw(canvas, &s.app, w as f32 / k, h as f32 / k);
            }
        });
        GdipDeleteGraphics(g);
        BitBlt(screen, 0, 0, w, h, memory, 0, 0, SRCCOPY);
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(window, &ps);
    }
    sync_controls(window);
}

fn point_of(l: LPARAM) -> (i32, i32) {
    ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32)
}

fn logical(window: HWND, l: LPARAM) -> (f32, f32) {
    let (x, y) = point_of(l);
    let k = scale(window);
    (x as f32 / k, y as f32 / k)
}

fn hit_at(point: (f32, f32)) -> Option<usize> {
    with(|s| s.frame.hits.iter().rposition(|h| contains(&h.rect, point))).flatten()
}

/// Frameless window: decide the resize edges and drag area ourselves.
unsafe fn hit_test(window: HWND, l: LPARAM) -> LRESULT {
    let (x, y) = point_of(l);
    let mut p = POINT { x, y };
    let mut client: RECT = unsafe { std::mem::zeroed() };
    unsafe {
        ScreenToClient(window, &mut p);
        GetClientRect(window, &mut client);
    }
    let k = scale(window);
    if unsafe { IsZoomed(window) } == 0 {
        let edge = (6.0 * k) as i32;
        let (left, right) = (p.x < edge, p.x >= client.right - edge);
        let (top, bottom) = (p.y < edge, p.y >= client.bottom - edge);
        let code = match (left, right, top, bottom) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            (true, ..) => HTLEFT,
            (_, true, ..) => HTRIGHT,
            (_, _, true, _) => HTTOP,
            (.., true) => HTBOTTOM,
            _ => HTCLIENT,
        };
        if code != HTCLIENT {
            return code as LRESULT;
        }
    }
    let point = (p.x as f32 / k, p.y as f32 / k);
    if point.1 < pages::TITLE_H && hit_at(point).is_none() {
        HTCAPTION as LRESULT
    } else {
        HTCLIENT as LRESULT
    }
}

/// Native right click menu: choose which service to run.
fn context_menu(window: HWND, at: POINT) {
    let Some((services, idle)) = with(|s| (s.app.services(), s.app.idle())) else {
        return;
    };
    // php-0 and php-1 are merged into "php"
    let mut groups: Vec<(String, usize, usize)> = Vec::new();
    for (name, _, state) in services {
        let name = name.split('-').next().unwrap_or_default().to_owned();
        let up = usize::from(state == "running" || state.starts_with("process alive"));
        match groups.iter_mut().find(|g| g.0 == name) {
            Some(g) => (g.1, g.2) = (g.1 + up, g.2 + 1),
            None => groups.push((name, up, 1)),
        }
    }
    let mut jobs: Vec<Vec<String>> = Vec::new();
    // SAFETY: the menu is created, shown and destroyed here
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        let add = |menu, text: &str, job: Vec<String>, enabled: bool, jobs: &mut Vec<Vec<String>>| {
            jobs.push(job);
            let flags = MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED };
            AppendMenuW(menu, flags, jobs.len(), wide(t(text)).as_ptr());
        };
        add(menu, "Start All", vec!["start".into()], idle, &mut jobs);
        add(menu, "Stop All", vec!["stop".into()], idle, &mut jobs);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        for (name, up, total) in groups {
            let sub = CreatePopupMenu();
            for (label, verb, enabled) in [
                ("Start", "start", up < total),
                ("Restart", "restart", up > 0),
                ("Stop", "stop", up > 0),
            ] {
                add(sub, label, vec![verb.into(), name.clone()], idle && enabled, &mut jobs);
            }
            let mark = if up == total {
                "●"
            } else if up > 0 {
                "◐"
            } else {
                "○"
            };
            AppendMenuW(menu, MF_POPUP, sub as usize, wide(&format!("{mark}  {name}")).as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, "Services page", Vec::new(), true, &mut jobs);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, window, null());
        DestroyMenu(menu);
        chosen as usize
    };
    if let Some(job) = chosen.checked_sub(1).and_then(|i| jobs.get(i)) {
        with(|s| {
            if job.is_empty() {
                s.app.go(Page::Services);
            } else {
                s.app.start_job(&job.iter().map(String::as_str).collect::<Vec<_>>());
            }
        });
        redraw(window);
    }
}

fn key(window: HWND, key: u16) {
    let count = with(|s| s.frame.hits.len()).unwrap_or(0);
    // SAFETY: only reads key state
    let backwards = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
    match key {
        VK_TAB if count > 0 => {
            with(|s| {
                let next = match s.app.focus {
                    Some(i) if backwards => (i + count - 1) % count,
                    Some(i) => (i + 1) % count,
                    None => 0,
                };
                s.app.focus = Some(next);
            });
        }
        VK_RETURN | VK_SPACE => {
            if let Some(i) = with(|s| s.app.focus).flatten() {
                activate(window, i);
            }
        }
        VK_ESCAPE => {
            with(|s| {
                if s.app.menu {
                    (s.app.menu, s.app.language_menu) = (false, false);
                } else {
                    s.app.go(Page::Home);
                }
            });
        }
        _ => return,
    }
    redraw(window);
}

fn scroll_by(window: HWND, delta: f32) {
    with(|s| {
        if s.app.menu {
            s.app.menu_scroll = (s.app.menu_scroll + delta).clamp(0.0, s.frame.max_menu_scroll.max(0.0));
        } else {
            s.app.scroll = (s.app.scroll + delta).clamp(0.0, s.frame.max_scroll);
        }
    });
    redraw(window);
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            // remove the Windows frame but keep snapping and resizing
            WM_NCCALCSIZE if w != 0 => {
                if IsZoomed(window) != 0 {
                    let params = &mut *(l as *mut NCCALCSIZE_PARAMS);
                    let dpi = GetDpiForWindow(window);
                    let pad = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let (fx, fy) = (
                        GetSystemMetricsForDpi(SM_CXFRAME, dpi) + pad,
                        GetSystemMetricsForDpi(SM_CYFRAME, dpi) + pad,
                    );
                    let r = &mut params.rgrc[0];
                    r.left += fx;
                    r.right -= fx;
                    r.top += fy;
                    r.bottom -= fy;
                }
                0
            }
            WM_NCHITTEST => hit_test(window, l),
            WM_GETMINMAXINFO => {
                let info = &mut *(l as *mut MINMAXINFO);
                let k = scale(window);
                info.ptMinTrackSize = POINT {
                    x: (460.0 * k) as i32,
                    y: (340.0 * k) as i32,
                };
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                paint(window);
                0
            }
            WM_SIZE => {
                redraw(window);
                0
            }
            WM_DPICHANGED => {
                let r = &*(l as *const RECT);
                SetWindowPos(
                    window,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let font = edit_font(window);
                EDIT_STYLE.with_borrow_mut(|s| {
                    DeleteObject(s.1);
                    s.1 = font;
                });
                CONTROLS.with_borrow(|controls| {
                    for c in controls {
                        SendMessageW(c.handle, WM_SETFONT, font as WPARAM, 1);
                    }
                });
                redraw(window);
                0
            }
            WM_MOUSEMOVE => {
                let point = logical(window, l);
                // repaint only when the highlight changes
                let changed = with(|s| {
                    let under = |p| s.frame.hits.iter().rposition(|h| contains(&h.rect, p));
                    let mut changed = under(s.app.mouse) != under(point);
                    s.app.mouse = point;
                    if s.app.menu {
                        let inside = |r: Option<canvas::Rect>| r.is_some_and(|r| contains(&r, point));
                        // the gap between menu and panel keeps it open; other menu rows close it
                        let open = inside(s.frame.language_row)
                            || (s.app.language_menu && (inside(s.frame.language_panel) || under(point).is_none()));
                        changed |= open != s.app.language_menu;
                        s.app.language_menu = open;
                    }
                    changed
                });
                if changed == Some(true) {
                    redraw(window);
                }
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                0
            }
            WM_MOUSE_LEFT => {
                with(|s| s.app.mouse = (-1.0, -1.0));
                redraw(window);
                0
            }
            WM_LBUTTONDOWN => {
                // take focus away from the text box
                SetFocus(window);
                with(|s| s.app.focus = None);
                0
            }
            WM_LBUTTONUP => {
                match hit_at(logical(window, l)) {
                    Some(i) => activate(window, i),
                    None => {
                        if with(|s| {
                            (
                                std::mem::take(&mut s.app.menu),
                                std::mem::take(&mut s.app.language_menu),
                            )
                                .0
                        }) == Some(true)
                        {
                            redraw(window);
                        }
                    }
                }
                0
            }
            WM_CONTEXTMENU => {
                let (x, y) = point_of(l);
                let mut at = POINT { x, y };
                if x == -1 && y == -1 {
                    GetCursorPos(&mut at);
                }
                context_menu(window, at);
                0
            }
            WM_MOUSEWHEEL => {
                let notches = ((w >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                scroll_by(window, -notches * 48.0);
                0
            }
            WM_KEYDOWN => {
                key(window, w as u16);
                0
            }
            WM_COMMAND => {
                if (w >> 16) as u32 == EN_CHANGE {
                    typed(window, w & 0xFFFF, l as HWND);
                }
                0
            }
            WM_CTLCOLOREDIT => {
                let dc = w as HDC;
                SetBkColor(dc, EDIT_BACK);
                SetTextColor(dc, EDIT_TEXT);
                EDIT_STYLE.with_borrow(|s| s.0 as LRESULT)
            }
            WM_DONE => {
                with(|s| s.app.receive());
                redraw(window);
                0
            }
            WM_TIMER => {
                if with(|s| s.app.tick()) == Some(true) {
                    redraw(window);
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

/// Taskbar icon built from the logo.
fn window_icon() -> HICON {
    let mut icon = null_mut();
    if let Some((side, mut pixels)) = square_logo() {
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        // SAFETY: the pixels live until the icon has been created
        unsafe {
            let mut bitmap = null_mut();
            GdipCreateBitmapFromScan0(
                side as i32,
                side as i32,
                side as i32 * 4,
                0x26200A,
                pixels.as_ptr(),
                &mut bitmap,
            );
            GdipCreateHICONFromBitmap(bitmap, &mut icon);
            GdipDisposeImage(bitmap.cast());
        }
    }
    icon
}

pub fn main() {
    // --tray: startup entry of an older version; the tray process alone is enough now
    let tray_only = std::env::args().any(|a| a == "--tray");
    if tray_only || !win::already_running(&named("Local\\zrserve-gui")) {
        let _ = Command::new(sibling("zrserve-tray.exe")).spawn();
    } else {
        win::show_window();
        return;
    }
    if tray_only {
        return;
    }
    let config = std::path::absolute(config_path::find()).unwrap_or_default();
    // SAFETY: standard Win32 sequence; strings are NUL terminated and structs fully initialised
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        Canvas::start();
        // needed by the folder dialog
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let instance = GetModuleHandleW(null());
        let class = wide(&named(win::WINDOW_CLASS));
        let definition = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: window_icon(),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&definition);
        let k = GetDpiForSystem() as f32 / 96.0;
        let (w, h) = ((700.0 * k) as i32, (480.0 * k) as i32);
        let (x, y) = (
            (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - h) / 2,
        );
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("zrserve").as_ptr(),
            style,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        EDIT_STYLE.set((CreateSolidBrush(EDIT_BACK), edit_font(window)));
        let closed = config.clone();
        let mut app = App::new(config);
        i18n::set(&app.prefs.language);
        app.window = window as usize;
        app.start_job(&[]);
        STATE.set(Some(State {
            app,
            assets: Assets::load(),
            frame: Default::default(),
        }));
        SetWindowPos(
            window,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
        ShowWindow(window, SW_SHOW);
        SetTimer(window, 1, 500, None);
        // results that finished before the state was ready
        PostMessageW(window, WM_DONE, 0, 0);

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            // Esc in a text box returns focus to the window
            if message.message == WM_KEYDOWN && message.hwnd != window && message.wParam == VK_ESCAPE as usize {
                SetFocus(window);
                continue;
            }
            if message.message == WM_KEYDOWN && message.hwnd != window && message.wParam == VK_TAB as usize {
                SetFocus(window);
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let exit = with(|s| s.app.exit) == Some(true);
        if exit || !Prefs::load(&closed).close_to_tray {
            win::quit_tray();
        }
    }
}
