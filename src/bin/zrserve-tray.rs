//! Small resident process: tray icon and cron. The window only runs while it is open.
#![windows_subsystem = "windows"]

use std::{
    fs,
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    thread,
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};
use zrserve::desktop::{Prefs, command, mark_changed, named, sibling, square_logo, win};
use zrserve::{config_path, desktop, i18n};

// NOTE: only serialises tray commands; use a cross-process mutex if tray and window collide often
static BUSY: Mutex<()> = Mutex::new(());

fn run(config: &Path, args: &[String]) {
    let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    command(config, "tray.log", args);
    mark_changed(config);
}

fn open_window() {
    // single window: if one exists, the new process just brings it forward
    let _ = Command::new(sibling("zrserve-gui.exe")).spawn();
}

fn tray(config: &Path, table: &toml::Table) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let item = |id: &str, text: &str| MenuItem::with_id(id, i18n::t(text), true, None);
    menu.append(&item("open", "Open zrserve"))?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&item("start", "Start All"))?;
    menu.append(&item("stop", "Stop All"))?;
    let services = table.get("services").and_then(|v| v.as_array());
    for name in services.into_iter().flatten().filter_map(|v| v.as_str()) {
        let sub = Submenu::new(name, true);
        for (verb, label) in [("start", "Start"), ("restart", "Restart"), ("stop", "Stop")] {
            sub.append(&item(&format!("{verb}:{name}"), label))?;
        }
        menu.append(&sub)?;
    }
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&item("mailpit", "Open Mailpit"))?;
    menu.append(&item("exit", "Exit"))?;

    let config = config.to_owned();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| match event.id.0.as_str() {
        "open" => open_window(),
        "mailpit" => {
            let port = fs::read_to_string(&config)
                .ok()
                .and_then(|t| t.parse::<toml::Table>().ok())
                .and_then(|t| t.get("ports")?.get("mailpit")?.as_integer())
                .unwrap_or(8025);
            let _ = Command::new("explorer")
                .arg(format!("http://127.0.0.1:{port}/"))
                .spawn();
        }
        // services are deliberately left running
        "exit" => {
            win::close_window();
            win::quit_tray();
        }
        id => {
            let args: Vec<String> = id.split(':').map(str::to_owned).collect();
            let config = config.clone();
            thread::spawn(move || run(&config, &args));
        }
    })));
    TrayIconEvent::set_event_handler(Some(|event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            open_window();
        }
    }));

    let mut builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(named("zrserve"));
    if let Some((side, pixels)) = square_logo() {
        builder = builder.with_icon(tray_icon::Icon::from_rgba(pixels, side, side)?);
    }
    Ok(builder.build()?)
}

fn main() {
    let config = std::path::absolute(config_path::find()).unwrap_or_default();
    // called by the Quick App script once the project exists
    if std::env::args().any(|a| a == "--reload") {
        run(&config, &["reload".into()]);
        return;
    }
    // restarted for a language change: do not start services again
    let restarted = std::env::args().any(|a| a == "--restarted");
    i18n::set(&Prefs::load(&config).language);
    if win::already_running(&named("Local\\zrserve-tray")) {
        return;
    }
    let table: toml::Table = fs::read_to_string(&config)
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or_default();
    let _icon = match tray(&config, &table) {
        Ok(icon) => icon,
        Err(e) => {
            let _ = fs::write(config.with_file_name("state").join("tray.log"), format!("tray: {e}\n"));
            return;
        }
    };
    desktop::scheduler(&config, restarted);
    if !restarted && Prefs::load(&config).start_services {
        let config = config.clone();
        thread::spawn(move || run(&config, &["start".into()]));
    }
    win::message_loop();
}
