//! Window contents. egui calls these every frame, so they only read state and record button presses.

use super::{App, DATABASE_APPS, PORTS, Page, SETUP_TOOLS, TOOLS, system};
use eframe::egui::{self, Align, Color32, Layout, RichText};
use zrserve::{
    apps_file,
    i18n::{self, LANGUAGES, t, tf},
};

const GREEN: Color32 = Color32::from_rgb(34, 197, 94);
const AMBER: Color32 = Color32::from_rgb(245, 158, 11);
const GREY: Color32 = Color32::from_rgb(160, 160, 170);

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::bottom("footer").show(ui, |ui| footer(app, ui));
    egui::Panel::top("header").show(ui, |ui| header(app, ui));
    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            match app.page {
                Page::Home => home(app, ui),
                Page::Services => services(app, ui),
                Page::Sites => sites(app, ui),
                Page::Preferences => preferences(app, ui),
                Page::Versions => versions(app, ui),
                Page::Apps => apps(app, ui),
                Page::Quick => quick(app, ui),
                Page::Setup => setup(app, ui),
            }
        });
    });
}

// ---------- small widgets ----------

fn button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(t(label))).clicked()
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(t(text)).strong());
}

fn note(ui: &mut egui::Ui, text: &str) {
    if !text.is_empty() {
        ui.label(RichText::new(text).small().weak());
    }
}

fn log(ui: &mut egui::Ui, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let shown = text.trim_end().lines().map(i18n::line).collect::<Vec<_>>().join("\n");
    ui.add_space(6.0);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(shown).monospace().small());
    });
}

fn input(ui: &mut egui::Ui, text: &mut String, width: f32, hint: &str) -> egui::Response {
    ui.add(egui::TextEdit::singleline(text).desired_width(width).hint_text(t(hint)))
}

// ---------- frame ----------

fn header(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if app.page != Page::Home {
            if ui.button("←").clicked() {
                app.go(Page::Home);
            }
            let title = match app.page {
                Page::Services => "Services",
                Page::Sites => "Sites",
                Page::Versions => "Versions",
                Page::Apps => "Apps & Cron",
                Page::Quick => "Quick App",
                Page::Setup => "Setup",
                _ => "Preferences",
            };
            ui.label(RichText::new(t(title)).strong().size(16.0));
        } else {
            ui.label(RichText::new("zrserve").strong());
            ui.label(RichText::new(t("Local Development Environment")).weak());
            let instance = zrserve::desktop::instance();
            if !instance.is_empty() {
                ui.label(RichText::new(format!("[{instance}]")).color(AMBER));
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| menu(app, ui));
    });
    ui.add_space(4.0);
}

fn menu(app: &mut App, ui: &mut egui::Ui) {
    ui.menu_button("⚙", |ui| {
        ui.label(RichText::new("WORKSPACE").small().weak());
        let mut go = None;
        for (label, page) in [
            ("Project", Page::Sites),
            ("Quick app", Page::Quick),
            ("Apps & Cron", Page::Apps),
            ("Setup", Page::Setup),
            ("Preferences", Page::Preferences),
        ] {
            if ui.button(t(label)).clicked() {
                go = Some(page);
            }
        }
        ui.menu_button(t("Versions"), |ui| {
            for (i, (_, label)) in TOOLS.iter().enumerate() {
                if ui.button(*label).clicked() {
                    app.show_versions(i);
                    ui.close();
                }
            }
        });
        ui.menu_button("zrserve", |ui| {
            for (code, name) in LANGUAGES {
                if ui.radio(app.prefs.language == code, name).clicked() {
                    let ctx = ui.ctx().clone();
                    app.set_language(&ctx, code);
                    ui.close();
                }
            }
        });
        if let Some(page) = go {
            app.go(page);
            ui.close();
        }
        ui.separator();
        if ui.button(t("Exit")).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    });
}

fn footer(app: &mut App, ui: &mut egui::Ui) {
    let (up, total) = app.running();
    let (color, text) = match up {
        _ if total == 0 => (GREY, t("Checking services…").to_owned()),
        0 => (GREY, t("All services stopped").to_owned()),
        n if n == total => (GREEN, t("Services running").to_owned()),
        n => (
            AMBER,
            tf("{} of {} services running", &[&n.to_string(), &total.to_string()]),
        ),
    };
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let response = ui.add(egui::Button::new(RichText::new(format!("● {text}")).color(color)).frame(false));
        if response.clicked() {
            app.go(Page::Services);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for pill in [
                "127.0.0.1".to_owned(),
                app.info.pill("nginx", "Nginx"),
                app.info.pill("php", "PHP"),
            ] {
                ui.label(RichText::new(pill).small().weak());
            }
        });
    });
    ui.add_space(4.0);
}

// ---------- pages ----------

fn home(app: &mut App, ui: &mut egui::Ui) {
    let (idle, any_up) = (app.idle(), app.running().0 > 0);
    ui.vertical_centered(|ui| {
        ui.add_space(12.0);
        if let Some(logo) = &app.logo {
            ui.add(egui::Image::new((logo.id(), egui::vec2(78.0, 54.0))));
        }
        ui.label(
            RichText::new(format!("{}zrserve", t("Welcome to ")))
                .strong()
                .size(25.0),
        );
        ui.label(
            RichText::new(t(
                "Your local development environment. Simple, fast, and ready to build.",
            ))
            .weak(),
        );
        ui.add_space(12.0);
        let labels = [
            if any_up { "Stop All" } else { "Start All" },
            "Web",
            "Database",
            "Terminal",
            "Root",
        ];
        // as many buttons per row as fit; the rows are centred
        let (width, gap) = (112.0, 8.0);
        let per_row = (((ui.available_width() + gap) / (width + gap)) as usize).clamp(1, labels.len());
        for row in labels.chunks(per_row) {
            ui.horizontal(|ui| {
                let used = row.len() as f32 * (width + gap) - gap;
                ui.add_space(((ui.available_width() - used) / 2.0).max(0.0));
                for label in row {
                    let primary = *label == "Start All" || *label == "Stop All";
                    let enabled = idle || !primary;
                    let text = RichText::new(t(label)).strong();
                    if ui
                        .add_enabled(enabled, egui::Button::new(text).min_size(egui::vec2(width, 36.0)))
                        .clicked()
                    {
                        home_action(app, label);
                    }
                }
            });
        }
        ui.add_space(6.0);
        note(ui, &app.feedback.clone());
    });
}

fn home_action(app: &mut App, label: &str) {
    let result = match label {
        "Start All" => return app.start_job(&["start"]),
        "Stop All" => return app.start_job(&["stop"]),
        "Web" => return app.go(Page::Sites),
        "Database" => system::database(&app.info, &app.prefs.database),
        "Terminal" => system::open_terminal(&app.info, &app.config, &app.prefs.terminal),
        _ => system::open_path(&app.info.root),
    };
    app.report_error(result);
}

fn services(app: &mut App, ui: &mut egui::Ui) {
    let idle = app.idle();
    ui.horizontal_wrapped(|ui| {
        for (label, command) in [
            ("Start All", "start"),
            ("Stop All", "stop"),
            ("Reload", "reload"),
            ("Refresh", ""),
        ] {
            if button(ui, label, idle) {
                app.start_job(if command.is_empty() {
                    &[]
                } else {
                    std::slice::from_ref(&command)
                });
            }
        }
        if !idle {
            ui.label(RichText::new(t("Working…")).weak());
        }
    });
    ui.add_space(6.0);
    for (name, port, state) in app.services() {
        let up = state == "running" || state.starts_with("process alive");
        let color = match state.as_str() {
            "running" => GREEN,
            "stopped" | "not installed" => GREY,
            _ => AMBER,
        };
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("●").color(color));
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).strong());
                    ui.label(
                        RichText::new(format!("port {port}  ·  {}", i18n::line(&state)))
                            .small()
                            .weak(),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (label, command) in [("Stop", "stop"), ("Restart", "restart"), ("Start", "start")] {
                        let enabled = if command == "start" {
                            !up && state != "not installed"
                        } else {
                            up
                        };
                        if button(ui, label, idle && enabled) {
                            app.start_job(&[command, &name]);
                        }
                    }
                });
            });
        });
    }
    log(ui, &app.report.log.clone());
}

fn sites(app: &mut App, ui: &mut egui::Ui) {
    let idle = app.idle();
    heading(ui, "Project folders");
    note(
        ui,
        t(
            "Every folder inside these becomes a site. The first one is used by Root and Quick App. Your files are not moved.",
        ),
    );
    let roots = app.info.roots.clone();
    for (i, root) in roots.iter().enumerate() {
        ui.label(root.display().to_string());
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Open folder", true) {
                let result = system::open_path(root);
                app.report_error(result);
            }
            if button(ui, "Change", idle) {
                app.pick_folder(Some(i));
            }
            if i > 0 && button(ui, "Make main", idle) {
                let mut reordered = roots.clone();
                reordered[..=i].rotate_right(1);
                app.save_roots(reordered);
            }
            if button(ui, "Remove", idle && roots.len() > 1) {
                let mut rest = roots.clone();
                rest.remove(i);
                app.save_roots(rest);
            }
        });
    }
    if button(ui, "Add folder", idle && app.folder.is_none()) {
        app.pick_folder(None);
    }
    note(ui, &app.feedback.clone());

    heading(ui, "Sites");
    input(ui, &mut app.fields.filter, 320.0, "Search sites");
    ui.add_space(6.0);
    let filter = app.fields.filter.to_lowercase();
    // rows: "<domain>   <folder or -> proxy>"
    let mut found: Vec<(String, String)> = app
        .report
        .sites
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(host, _)| host.contains('.') && host.contains(&filter))
        .map(|(host, target)| (host.to_owned(), target.trim().to_owned()))
        .collect();
    found.sort();
    for (host, target) in found {
        ui.horizontal_wrapped(|ui| {
            if ui.link(&host).clicked() {
                let result = system::open_url(&app.info.url(&host));
                app.report_error(result);
            }
            ui.label(RichText::new(target).small().weak());
        });
    }
    log(ui, &app.report.log.clone());
}

fn preferences(app: &mut App, ui: &mut egui::Ui) {
    let idle = app.idle();
    note(ui, t("Domain pattern, must contain {name}. Example: {name}.test"));
    ui.horizontal(|ui| {
        input(ui, &mut app.fields.format, 220.0, "{name}.test");
        if button(ui, "Apply", idle) {
            app.apply_format();
        }
    });
    note(ui, &app.feedback.clone());

    heading(ui, "Ports");
    egui::Grid::new("ports").num_columns(2).show(ui, |ui| {
        for (i, (_, label)) in PORTS.iter().enumerate() {
            ui.label(t(label));
            if let Some(value) = app.fields.ports.get_mut(i) {
                input(ui, value, 80.0, "");
            }
            ui.end_row();
        }
    });
    let changed: Vec<String> = PORTS
        .iter()
        .enumerate()
        .filter_map(|(i, (name, _))| {
            let value = app.fields.ports.get(i)?.trim().to_owned();
            (value != app.info.port(name).to_string()).then(|| format!("{name}={value}"))
        })
        .collect();
    if button(ui, "Apply ports", idle && !changed.is_empty()) {
        let mut args = vec!["ports"];
        args.extend(changed.iter().map(String::as_str));
        app.start_job(&args);
    }
    note(
        ui,
        t("Running services are restarted. Update DB_PORT in your projects' .env if you change a database port."),
    );
    note(
        ui,
        "A port below 1024 needs administrator rights on macOS; the default is 8080.",
    );
    log(ui, &app.report.log.clone());

    heading(ui, "Startup and tray");
    if ui
        .checkbox(
            &mut app.prefs.start_services,
            t("Start all services when zrserve opens"),
        )
        .changed()
    {
        app.save_prefs();
    }

    heading(ui, "Database button opens");
    ui.horizontal_wrapped(|ui| {
        for (id, label) in DATABASE_APPS {
            if ui.radio(app.prefs.database == id, label).clicked() {
                app.prefs.database = id.into();
                app.save_prefs();
            }
        }
    });
    if button(ui, "Open Mailpit", true) {
        let result = system::open_url(&format!("http://127.0.0.1:{}/", app.info.port("mailpit")));
        app.report_error(result);
    }

    heading(ui, "Terminal button opens");
    ui.horizontal_wrapped(|ui| {
        for (id, label, _) in system::terminals() {
            if ui.radio(app.prefs.terminal == id, label).clicked() {
                app.prefs.terminal = id.into();
                app.save_prefs();
            }
        }
    });
    note(ui, t("Or any other program"));
    ui.horizontal(|ui| {
        input(ui, &mut app.fields.terminal, 260.0, "App name, for example Alacritty");
        if button(ui, "Use", !app.fields.terminal.trim().is_empty()) {
            app.prefs.terminal = app.fields.terminal.trim().to_owned();
            app.save_prefs();
        }
    });
    if !system::terminals().iter().any(|t| t.0 == app.prefs.terminal) {
        ui.label(format!("● {}", app.prefs.terminal));
    }

    heading(ui, "HTTPS");
    note(
        ui,
        if app.info.https {
            t("The local certificate is trusted. Site links open with https://.")
        } else {
            "Trust the local certificate once so browsers accept https://. macOS will ask for your password. Firefox keeps its own list."
        },
    );
    ui.horizontal_wrapped(|ui| {
        if button(ui, "Trust HTTPS certificate", idle) {
            app.start_job(&["ssl"]);
        }
        if button(ui, "Remove certificate", idle && app.info.https) {
            app.start_job(&["ssl", "remove"]);
        }
    });

    heading(ui, "Updates");
    ui.horizontal_wrapped(|ui| {
        if button(ui, "Check for updates", idle) {
            app.start_job(&["update", "check"]);
        }
        if button(ui, "Update now", idle) {
            app.start_job(&["update"]);
        }
    });

    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        if button(ui, "Edit zrserve.toml", true) {
            let result = system::open_with("TextEdit", Some(&app.config));
            app.report_error(result);
        }
        if button(ui, "Open logs", true) {
            app.open_logs();
        }
    });
}

fn versions(app: &mut App, ui: &mut egui::Ui) {
    let (tool, label) = TOOLS[app.versions.tool.min(TOOLS.len() - 1)];
    let free = app.versions.job.is_none();
    let idle = app.idle() && free;
    ui.horizontal_wrapped(|ui| {
        for (i, (_, title)) in TOOLS.iter().enumerate() {
            if ui
                .add_enabled(free, egui::Button::new(*title).selected(i == app.versions.tool))
                .clicked()
            {
                app.show_versions(i);
            }
        }
    });
    ui.add_space(6.0);
    note(
        ui,
        "Tools come from Homebrew (brew.sh). Install one here and zrserve links it into its bin folder.",
    );
    ui.horizontal_wrapped(|ui| {
        if button(ui, "Open folder", true) {
            let folder = app.info.base.join("bin").join(tool);
            let _ = std::fs::create_dir_all(&folder);
            let result = system::open_path(&folder);
            app.report_error(result);
        }
        if button(ui, "Rescan", true) {
            app.refresh_installed();
        }
        if button(ui, "Show online versions", free && tool != "rust") {
            app.package_job("online", &["available", tool]);
        }
    });
    ui.horizontal(|ui| {
        let hint = match tool {
            "rust" => "stable or e.g. 1.90.0",
            "nginx" | "mailpit" => "latest",
            _ => "series, e.g. 8.4",
        };
        input(ui, &mut app.fields.version, 190.0, hint);
        let typed = app.fields.version.trim().to_owned();
        let ready = free && (!typed.is_empty() || matches!(tool, "nginx" | "mailpit"));
        if button(ui, "Install with Homebrew", ready) {
            let wanted = if typed.is_empty() { "latest" } else { &typed };
            app.package_job("install", &["install", tool, wanted]);
        }
    });
    if let Some((kind, _)) = &app.versions.job {
        let text = if *kind == "online" {
            "Asking the official site…"
        } else {
            "Working…"
        };
        ui.label(RichText::new(t(text)).color(Color32::from_rgb(14, 165, 233)));
    }
    if let Some(version) = app.versions.confirm.clone() {
        ui.colored_label(
            AMBER,
            tf(
                "Switch {} to {}? Each series has its own data folder, so databases from another series will not appear. A newer minor version in the same series upgrades the data and may not be reversible. Back up first.",
                &[label, &version],
            ),
        );
        ui.horizontal(|ui| {
            if button(ui, "Yes, switch", idle) {
                app.versions.confirm = None;
                app.start_job(&["use", tool, &version]);
            }
            if button(ui, "Cancel", true) {
                app.versions.confirm = None;
            }
        });
    }
    let database = matches!(tool, "mysql" | "postgresql");
    heading(ui, "Installed");
    for (name, selected) in app.versions.installed.clone() {
        ui.horizontal(|ui| {
            if button(ui, if selected { "In use" } else { "Use" }, idle && !selected) {
                app.versions.log.clear();
                if database {
                    app.versions.confirm = Some(name.clone());
                } else {
                    app.start_job(&["use", tool, &name]);
                }
            }
            ui.label(&name);
        });
    }
    if !app.versions.online.is_empty() {
        heading(ui, "Available online");
        for version in app.versions.online.clone() {
            ui.horizontal(|ui| {
                if button(ui, "Install with Homebrew", free) {
                    app.package_job("install", &["install", tool, &version]);
                }
                ui.label(&version);
            });
        }
    }
    let shown = if app.versions.log.is_empty() {
        app.report.log.clone()
    } else {
        app.versions.log.clone()
    };
    log(ui, &shown);
}

fn apps(app: &mut App, ui: &mut egui::Ui) {
    let idle = app.idle();
    heading(ui, "Applications");
    note(ui, t("Auto = started by Start All and stopped by Stop All."));
    for i in 0..app.apps.app.len() {
        let entry = app.apps.app[i].clone();
        let up = app
            .apps_status
            .lines()
            .any(|l| l == format!("app {} running", entry.name));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("●").color(if up { GREEN } else { GREY }));
            ui.label(RichText::new(&entry.name).strong());
            let mut auto = entry.auto;
            if ui.checkbox(&mut auto, t("Auto")).changed() {
                app.apps.app[i].auto = auto;
                app.save_apps();
            }
            for (label, verb, enabled) in [("Start", "start", !up), ("Stop", "stop", up)] {
                if button(ui, label, idle && enabled) {
                    app.start_job(&["app", verb, &entry.name]);
                }
            }
            if button(ui, "Remove", !up) {
                app.apps.app.remove(i);
                app.save_apps();
            }
        });
        note(ui, &format!("{}  >  {}", entry.dir, entry.command));
    }
    ui.horizontal_wrapped(|ui| {
        let [name, dir, command] = &mut app.fields.app;
        input(ui, name, 110.0, "name");
        input(ui, dir, 250.0, "folder");
        input(ui, command, 200.0, "command");
    });
    let [name, dir, command] = &app.fields.app;
    let ready = apps_file::valid_name(name)
        && !command.trim().is_empty()
        && std::path::Path::new(dir).is_dir()
        && !app.apps.app.iter().any(|a| a.name == *name);
    if button(ui, "Add", ready) {
        let [name, dir, command] = std::mem::take(&mut app.fields.app);
        app.apps.app.push(apps_file::App {
            name,
            dir,
            command,
            ..Default::default()
        });
        app.save_apps();
    }

    ui.add_space(12.0);
    heading(ui, "Cron jobs");
    note(
        ui,
        t("Jobs run only while zrserve is open (the tray counts). Schedule: minute hour day month weekday."),
    );
    for i in 0..app.apps.job.len() {
        let job = app.apps.job[i].clone();
        ui.horizontal_wrapped(|ui| {
            let mut enabled = job.enabled;
            if ui.checkbox(&mut enabled, &job.name).changed() {
                app.apps.job[i].enabled = enabled;
                app.save_apps();
            }
            ui.label(RichText::new(&job.schedule).monospace());
            if apps_file::cron_matches(&job.schedule, 0, 0, 1, 1, 0).is_none() {
                ui.colored_label(AMBER, t("invalid schedule"));
            }
            if button(ui, "Run now", idle) {
                app.start_job(&["job", &job.name]);
            }
            if button(ui, "Remove", true) {
                app.apps.job.remove(i);
                app.save_apps();
            }
        });
        note(ui, &format!("{}  >  {}", job.dir, job.command));
    }
    ui.horizontal_wrapped(|ui| {
        let [name, schedule, dir, command] = &mut app.fields.job;
        input(ui, name, 100.0, "name");
        input(ui, schedule, 90.0, "* * * * *");
        input(ui, dir, 220.0, "folder");
        input(ui, command, 150.0, "command");
    });
    let [name, schedule, dir, command] = &app.fields.job;
    let ready = apps_file::valid_name(name)
        && !command.trim().is_empty()
        && std::path::Path::new(dir).is_dir()
        && apps_file::cron_matches(schedule, 0, 0, 1, 1, 0).is_some()
        && !app.apps.job.iter().any(|j| j.name == *name);
    if button(ui, "Add", ready) {
        let [name, schedule, dir, command] = std::mem::take(&mut app.fields.job);
        app.apps.job.push(apps_file::Job {
            name,
            schedule,
            dir,
            command,
            enabled: true,
        });
        app.save_apps();
    }
    ui.add_space(8.0);
    if button(ui, "Open logs", true) {
        app.open_logs();
    }
    log(ui, &app.report.log.clone());
}

fn setup(app: &mut App, ui: &mut egui::Ui) {
    let working = app.versions.job.is_some();
    note(
        ui,
        t("Choose where your projects live and what to install. You can change all of this later."),
    );
    heading(ui, "Project folder");
    ui.label(app.info.root.display().to_string());
    if button(ui, "Change", app.folder.is_none()) {
        app.pick_folder(Some(0));
    }
    heading(ui, "Install with Homebrew");
    let brew = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .iter()
        .any(|p| std::path::Path::new(p).is_file());
    if !brew {
        ui.colored_label(
            AMBER,
            "Homebrew is not installed. Install it from https://brew.sh, then open Setup again.",
        );
    }
    for (i, (_, label)) in SETUP_TOOLS.iter().enumerate() {
        ui.checkbox(&mut app.fields.setup[i], *label);
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let tools: Vec<&'static str> = SETUP_TOOLS
            .iter()
            .zip(app.fields.setup)
            .filter_map(|((tool, _), on)| on.then_some(*tool))
            .collect();
        if button(ui, "Install selected", brew && !working && !tools.is_empty()) {
            app.setup_install(tools);
        }
        if button(ui, "Done", !working) {
            app.go(Page::Home);
        }
        if working {
            ui.label(RichText::new(t("Working…")).weak());
        }
    });
    note(ui, &app.feedback.clone());
    log(ui, &app.versions.log.clone());
}

fn quick(app: &mut App, ui: &mut egui::Ui) {
    ui.label(tf("New project in {}", &[&app.info.root.display().to_string()]));
    input(ui, &mut app.fields.project, 280.0, "project-name");
    ui.checkbox(
        &mut app.quick.database,
        t("Also create a MySQL database with the same name"),
    );
    ui.add_space(6.0);
    let ready = apps_file::valid_name(app.fields.project.trim());
    for (label, value) in app.quick.templates.clone() {
        if ui
            .add_enabled(ready, egui::Button::new(&label).min_size(egui::vec2(280.0, 28.0)))
            .clicked()
        {
            app.create_project(&label, &value);
        }
    }
    note(ui, &app.quick.message.clone());
    note(
        ui,
        "Built-in templates. Add your own in usr/sites.conf inside the base folder.",
    );
}
