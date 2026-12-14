//! zrserve window for macOS, drawn with egui. All service work is done by the zrserve CLI next to it.

mod pages;
mod system;

use eframe::egui;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, SystemTime},
};
use zrserve::{
    apps_file::{self, AppsFile},
    config_path,
    desktop::{self, Prefs, changed_marker, cli, command},
    i18n::{self, t, tf},
    info::{Info, Quick, set_format, set_roots, templates},
};

/// Tools shown on the Versions page: (tool, label, formula name used in the hint).
const TOOLS: [(&str, &str); 8] = [
    ("nginx", "Nginx"),
    ("php", "PHP"),
    ("mysql", "MySQL"),
    ("postgresql", "PostgreSQL"),
    ("mailpit", "Mailpit"),
    ("python", "Python"),
    ("kotlin", "Kotlin"),
    ("rust", "Rust"),
];

/// (tool, label) of the ports shown in Preferences.
const PORTS: [(&str, &str); 7] = [
    ("http", "Nginx HTTP"),
    ("https", "Nginx HTTPS (0 = off)"),
    ("php", "PHP (first worker)"),
    ("mysql", "MySQL"),
    ("postgresql", "PostgreSQL"),
    ("smtp", "Mailpit SMTP"),
    ("mailpit", "Mailpit web"),
];

/// Offered on the first-run Setup page.
const SETUP_TOOLS: [(&str, &str); 5] = [
    ("nginx", "Nginx"),
    ("php", "PHP"),
    ("mysql", "MySQL"),
    ("postgresql", "PostgreSQL"),
    ("mailpit", "Mailpit"),
];

const DATABASE_APPS: [(&str, &str); 4] = [
    ("tableplus", "TablePlus"),
    ("sequelace", "Sequel Ace"),
    ("dbeaver", "DBeaver"),
    ("phpmyadmin", "phpMyAdmin"),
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
    Setup,
}

#[derive(Default)]
struct Report {
    log: String,
    status: String,
    sites: String,
}

#[derive(Default)]
struct Versions {
    tool: usize,
    installed: Vec<(String, bool)>,
    online: Vec<String>,
    log: String,
    /// database version waiting for confirmation
    confirm: Option<String>,
    /// install or online listing in progress
    job: Option<(&'static str, mpsc::Receiver<String>)>,
}

/// Text boxes.
#[derive(Default)]
struct Fields {
    format: String,
    ports: Vec<String>,
    filter: String,
    version: String,
    project: String,
    terminal: String,
    app: [String; 3],
    job: [String; 4],
    setup: [bool; 5],
}

pub struct App {
    ctx: egui::Context,
    config: PathBuf,
    info: Info,
    prefs: Prefs,
    page: Page,
    report: Report,
    pending: Option<mpsc::Receiver<Report>>,
    /// the config changed on disk while we were busy
    stale: bool,
    seen: Option<SystemTime>,
    feedback: String,
    versions: Versions,
    quick: Quick,
    apps: AppsFile,
    apps_status: String,
    fields: Fields,
    folder: Option<mpsc::Receiver<(Option<usize>, Option<PathBuf>)>>,
    logo: Option<egui::TextureHandle>,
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

/// Exists once the first-run Setup page has been left.
fn setup_marker(config: &Path) -> PathBuf {
    config.parent().unwrap_or(Path::new(".")).join("state/setup-done")
}

fn modified(config: &Path) -> Option<SystemTime> {
    fs::metadata(changed_marker(config)).and_then(|m| m.modified()).ok()
}

/// Work on another thread, then wake the window.
fn spawn<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    });
    rx
}

impl App {
    fn new(ctx: &egui::Context, config: PathBuf) -> Self {
        let info = Info::read(&config);
        let mut app = App {
            ctx: ctx.clone(),
            prefs: Prefs::load(&config),
            seen: modified(&config),
            config,
            page: Page::Home,
            report: Report::default(),
            pending: None,
            stale: false,
            feedback: String::new(),
            versions: Versions::default(),
            quick: Quick::default(),
            apps: AppsFile::default(),
            apps_status: String::new(),
            fields: Fields::default(),
            folder: None,
            logo: zrserve::desktop::logo_rgba().map(|(w, h, pixels)| {
                let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
                ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
            }),
            info,
        };
        app.fields.format = app.info.format.clone();
        app.fill_ports();
        app.fields.setup = [true, true, true, false, false];
        if !setup_marker(&app.config).exists() {
            app.page = Page::Setup;
            app.start_job(&[]);
            return app;
        }
        if app.prefs.start_services {
            app.start_job(&["start"]);
        } else {
            app.start_job(&[]);
        }
        app
    }

    fn idle(&self) -> bool {
        self.pending.is_none()
    }

    fn fill_ports(&mut self) {
        self.fields.ports = PORTS.iter().map(|(name, _)| self.info.port(name).to_string()).collect();
    }

    fn start_job(&mut self, args: &[&str]) {
        if self.pending.is_some() {
            return;
        }
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        self.feedback = if args.is_empty() {
            t("Checking services…").into()
        } else {
            tf("Running: {}…", &[&args.join(" ")])
        };
        let config = self.config.clone();
        self.pending = Some(spawn(&self.ctx, move || run(&config, &args)));
    }

    fn package_job(&mut self, kind: &'static str, args: &[&str]) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let config = self.config.clone();
        self.versions.job = Some((kind, spawn(&self.ctx, move || cli(&config, "gui-package.log", &args))));
    }

    /// Collect the results of finished threads and notice changes made elsewhere.
    fn poll(&mut self) {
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
        if let Some((index, folder)) = self.folder.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.folder = None;
            if let Some(folder) = folder {
                self.picked_folder(index, folder);
            }
        }
        if let Some(report) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.pending = None;
            self.feedback = match report
                .log
                .lines()
                .find(|l| l.contains("FAILED") || l.contains("error") || l.contains("NOT updated"))
            {
                Some(problem) => i18n::line(problem).split_whitespace().collect::<Vec<_>>().join(" "),
                None if report.log.is_empty() => t("Choose an action to get started.").into(),
                None => t("Done.").into(),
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
        let now = modified(&self.config);
        if now != self.seen {
            self.seen = now;
            self.stale = self.pending.is_some();
            self.start_job(&[]);
        }
    }

    /// Installs the ticked tools one after the other; the result lands in the Versions log.
    fn setup_install(&mut self, tools: Vec<&'static str>) {
        let config = self.config.clone();
        self.versions.log.clear();
        self.versions.job = Some((
            "install",
            spawn(&self.ctx, move || {
                tools
                    .iter()
                    .map(|tool| {
                        cli(
                            &config,
                            "gui-package.log",
                            &["install".into(), (*tool).into(), "latest".into()],
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(
                        "
",
                    )
            }),
        ));
    }

    fn go(&mut self, page: Page) {
        if self.page == Page::Setup && page != Page::Setup {
            let marker = setup_marker(&self.config);
            if let Some(folder) = marker.parent() {
                let _ = fs::create_dir_all(folder);
            }
            let _ = fs::write(marker, "");
        }
        match page {
            Page::Home => self.info = Info::read(&self.config),
            Page::Apps => self.load_apps(),
            Page::Quick => self.quick = templates(&self.info),
            Page::Versions => self.refresh_installed(),
            _ => {}
        }
        self.page = page;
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

    fn show_versions(&mut self, tool: usize) {
        if self.versions.job.is_none() {
            self.versions = Versions {
                tool,
                ..Versions::default()
            };
            self.fields.version.clear();
        }
        self.go(Page::Versions);
    }

    fn refresh_installed(&mut self) {
        let tool = TOOLS[self.versions.tool.min(TOOLS.len() - 1)].0;
        let out = cli(&self.config, "gui-list.log", &["list".into(), tool.into()]);
        self.versions.installed = out
            .lines()
            .filter_map(|l| l.strip_prefix("installed "))
            .map(|l| match l.strip_suffix(" *") {
                Some(name) => (name.to_owned(), true),
                None => (l.to_owned(), false),
            })
            .collect();
    }

    fn apply_format(&mut self) {
        match set_format(&self.config, self.fields.format.trim()) {
            Ok(()) => {
                self.info = Info::read(&self.config);
                self.start_job(&["reload"]);
            }
            Err(e) => self.feedback = e,
        }
    }

    fn save_prefs(&mut self) {
        let result = self.prefs.save(&self.config);
        self.report_error(result);
    }

    fn set_language(&mut self, ctx: &egui::Context, code: &str) {
        self.prefs.language = code.into();
        i18n::set(code);
        fonts(ctx, code);
        self.save_prefs();
    }

    fn save_roots(&mut self, roots: Vec<PathBuf>) {
        match set_roots(&self.config, &roots) {
            Ok(()) => {
                self.info = Info::read(&self.config);
                self.start_job(&["reload"]);
            }
            Err(e) => self.feedback = e,
        }
    }

    /// The folder dialog blocks, so it runs on its own thread.
    fn pick_folder(&mut self, index: Option<usize>) {
        if self.folder.is_none() {
            self.folder = Some(spawn(&self.ctx, move || {
                (index, system::choose_folder(t("Choose a project folder")))
            }));
        }
    }

    fn picked_folder(&mut self, index: Option<usize>, folder: PathBuf) {
        let mut roots = self.info.roots.clone();
        let key = |p: &Path| p.display().to_string().trim_end_matches('/').to_lowercase();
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

    fn open_logs(&mut self) {
        let result = system::open_path(&self.config.with_file_name("state").join("logs"));
        self.report_error(result);
    }

    fn create_project(&mut self, template: &str, value: &str) {
        let name = self.fields.project.trim().to_owned();
        self.quick.message = match system::create_project(
            &self.config,
            &self.info,
            &self.prefs.terminal,
            value,
            &name,
            self.quick.database,
        ) {
            Ok(()) => tf(
                "Creating {} with {}. Follow the progress in the console window.",
                &[&name, template],
            ),
            Err(e) => e,
        };
    }
}

/// egui has no Japanese glyphs of its own: borrow the system font when it is needed.
fn fonts(ctx: &egui::Context, language: &str) {
    let mut definitions = egui::FontDefinitions::default();
    if language == "ja" {
        let found = [
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
        ]
        .iter()
        .find_map(|path| fs::read(path).ok());
        if let Some(bytes) = found {
            definitions
                .font_data
                .insert("system-japanese".into(), Arc::new(egui::FontData::from_owned(bytes)));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                if let Some(list) = definitions.families.get_mut(&family) {
                    list.push("system-japanese".into());
                }
            }
        }
    }
    ctx.set_fonts(definitions);
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        // the tray on Windows tells the window about changes with a marker file; here it is polled
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        pages::draw(self, ui);
    }
}

pub fn main() {
    let config = std::path::absolute(config_path::find()).unwrap_or_default();
    let prefs = Prefs::load(&config);
    i18n::set(&prefs.language);
    // cron jobs run while the window is open
    desktop::scheduler(&config, true);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("zrserve")
        .with_inner_size([700.0, 480.0])
        .with_min_inner_size([460.0, 340.0]);
    if let Some((side, rgba)) = desktop::square_logo() {
        viewport = viewport.with_icon(egui::IconData {
            rgba,
            width: side,
            height: side,
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let language = prefs.language.clone();
    let result = eframe::run_native(
        "zrserve",
        options,
        Box::new(move |cc| {
            fonts(&cc.egui_ctx, &language);
            Ok(Box::new(App::new(&cc.egui_ctx, config)))
        }),
    );
    if let Err(e) = result {
        eprintln!("zrserve: {e}");
    }
}
