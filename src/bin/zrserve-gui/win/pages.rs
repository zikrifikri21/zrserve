//! Window contents. Every paint also registers click areas and input fields.

use super::canvas::*;
use super::extras::{self, Info};
use super::{Action, App, Field, Page, WindowCommand};
use std::{collections::HashMap, path::Path};
use zrserve::apps_file;
use zrserve::i18n::{self, LANGUAGES, tf};

pub const TITLE_H: f32 = 42.0;
const HEADER_H: f32 = 40.0;
const FOOTER_H: f32 = 38.0;
const PAD: f32 = 14.0;
const GAP: f32 = 8.0;

const PLAY: &str = "\u{e3d0}";
const STOP: &str = "\u{e46c}";
const GLOBE: &str = "\u{e288}";
const DATABASE: &str = "\u{e1de}";
const TERMINAL: &str = "\u{eae8}";
const FOLDER: &str = "\u{e24a}";
const GEAR: &str = "\u{e270}";
const HELP: &str = "\u{e3e8}";
const MINIMIZE: &str = "\u{e32a}";
const MAXIMIZE: &str = "\u{e45e}";
const RESTORE: &str = "\u{e1ca}";
const CLOSE: &str = "\u{e4f6}";
const BACK: &str = "\u{e138}";
const NEXT: &str = "\u{e13a}";

pub struct Hit {
    pub rect: Rect,
    pub action: Action,
}

pub struct Edit {
    pub field: Field,
    pub rect: Rect,
    pub hint: &'static str,
}

/// Result of one paint.
#[derive(Default)]
pub struct Frame {
    pub hits: Vec<Hit>,
    pub edits: Vec<Edit>,
    /// how far the page and the menu can still scroll
    pub max_scroll: f32,
    pub max_menu_scroll: f32,
    /// the "zrserve" row and the language panel in the menu, opened on hover
    pub language_row: Option<Rect>,
    pub language_panel: Option<Rect>,
}

/// Minimal flow layout: widgets go left to right and wrap when out of room.
struct Ui<'a> {
    c: Canvas,
    app: &'a App,
    frame: Frame,
    left: f32,
    right: f32,
    x: f32,
    y: f32,
    row: f32,
    clip: Option<Rect>,
}

impl Ui<'_> {
    fn hovered(&self, r: &Rect) -> bool {
        contains(r, self.app.mouse) && self.clip.is_none_or(|c| contains(&c, self.app.mouse))
    }

    /// Register a click area, clipped to the visible region.
    fn hit(&mut self, mut r: Rect, action: impl Fn(&mut App) + 'static) {
        if let Some(c) = self.clip {
            let (top, bottom) = (r.Y.max(c.Y), (r.Y + r.Height).min(c.Y + c.Height));
            if bottom <= top {
                return;
            }
            (r.Y, r.Height) = (top, bottom - top);
        }
        // focus ring for keyboard use
        if self.app.focus == Some(self.frame.hits.len()) {
            self.c
                .outline(rect(r.X - 1.0, r.Y - 1.0, r.Width + 2.0, r.Height + 2.0), 8.0, SKY);
        }
        self.frame.hits.push(Hit {
            rect: r,
            action: Box::new(action),
        });
    }

    fn place(&mut self, w: f32, h: f32) -> Rect {
        if self.x > self.left && self.x + w > self.right {
            self.newline();
        }
        let r = rect(self.x, self.y, w, h);
        self.x += w + GAP;
        self.row = self.row.max(h);
        r
    }

    fn newline(&mut self) {
        if self.row > 0.0 {
            self.y += self.row + 6.0;
        }
        (self.x, self.row) = (self.left, 0.0);
    }

    fn gap(&mut self, h: f32) {
        self.newline();
        self.y += h;
    }

    fn label(&mut self, text: &str, font: Font, size: f32, color: u32) {
        let w = self.c.width(text, font, size);
        let r = self.place(w, 24.0);
        self.c.text(text, font, size, color, r.X, r.Y + 12.0);
    }

    fn heading(&mut self, text: &str) {
        self.newline();
        self.label(text, Font::Semibold, 13.0, S900);
        self.newline();
    }

    fn note(&mut self, text: &str, size: f32, color: u32) {
        self.newline();
        let h = self.c.paragraph(
            text,
            Font::Regular,
            size,
            color,
            self.left,
            self.y,
            self.right - self.left,
        );
        self.y += h + 6.0;
    }

    fn log(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.gap(8.0);
        let shown = text.trim_end().lines().map(i18n::line).collect::<Vec<_>>().join("\n");
        let width = self.right - self.left;
        let (x, y) = (self.left + 10.0, self.y + 8.0);
        // the background box is drawn once the height is known
        let h = self.c.height(&shown, Font::Mono, 11.0, width - 20.0);
        self.c.fill(rect(self.left, self.y, width, h + 16.0), 10.0, S50);
        self.c.paragraph(&shown, Font::Mono, 11.0, S700, x, y, width - 20.0);
        self.y += h + 22.0;
    }

    fn button_at(&mut self, r: Rect, label: &str, enabled: bool, selected: bool, action: impl Fn(&mut App) + 'static) {
        let over = enabled && self.hovered(&r);
        let fill = if selected {
            S800
        } else if over {
            S200
        } else {
            S100
        };
        self.c.fill(r, 8.0, fill);
        let color = if selected {
            BG
        } else if enabled {
            S700
        } else {
            S400
        };
        let w = self.c.width(label, Font::Regular, 12.0);
        self.c.text(
            label,
            Font::Regular,
            12.0,
            color,
            r.X + (r.Width - w) / 2.0,
            r.Y + r.Height / 2.0,
        );
        if enabled {
            self.hit(r, action);
        }
    }

    fn button(&mut self, label: &str, enabled: bool, action: impl Fn(&mut App) + 'static) {
        let w = self.c.width(label, Font::Regular, 12.0) + 22.0;
        let r = self.place(w, 26.0);
        self.button_at(r, label, enabled, false, action);
    }

    fn check(&mut self, label: &str, on: bool, round: bool, action: impl Fn(&mut App) + 'static) {
        let w = 22.0 + self.c.width(label, Font::Regular, 12.0);
        let r = self.place(w, 24.0);
        let mark = rect(r.X, r.Y + 5.0, 14.0, 14.0);
        let radius = if round { 7.0 } else { 4.0 };
        self.c.fill(mark, radius, if on { S800 } else { BG });
        self.c.outline(mark, radius, if on { S800 } else { S300 });
        if on && round {
            self.c.fill(rect(mark.X + 4.0, mark.Y + 4.0, 6.0, 6.0), 3.0, BG);
        } else if on {
            self.c.icon("\u{e182}", 11.0, BG, mark.X + 7.0, mark.Y + 7.0);
        }
        self.c.text(label, Font::Regular, 12.0, S700, r.X + 21.0, r.Y + 12.0);
        self.hit(r, action);
    }

    fn input(&mut self, field: Field, width: f32, hint: &'static str) {
        let r = self.place(width.min(self.right - self.left), 28.0);
        self.c.fill(r, 8.0, S50);
        self.c.outline(r, 8.0, S200);
        let inner = rect(r.X + 9.0, r.Y + 6.0, r.Width - 18.0, 17.0);
        // a native text box cannot be partially clipped, so show it only when fully visible
        if self
            .clip
            .is_none_or(|c| inner.Y >= c.Y && inner.Y + inner.Height <= c.Y + c.Height)
        {
            self.frame.edits.push(Edit {
                field,
                rect: inner,
                hint,
            });
        }
    }

    fn icon_button(&mut self, glyph: &str, cx: f32, cy: f32, hover: u32, action: impl Fn(&mut App) + 'static) {
        let r = rect(cx - 15.0, cy - 15.0, 30.0, 30.0);
        let over = self.hovered(&r);
        if over {
            self.c.fill(r, 8.0, S100);
        }
        self.c.icon(glyph, 17.0, if over { hover } else { S500 }, cx, cy);
        self.hit(r, action);
    }
}

pub fn draw(c: Canvas, app: &App, width: f32, height: f32) -> Frame {
    let mut ui = Ui {
        c,
        app,
        frame: Frame::default(),
        left: PAD,
        right: width - PAD,
        x: PAD,
        y: 0.0,
        row: 0.0,
        clip: None,
    };
    c.fill(rect(0.0, 0.0, width, height), 0.0, BG);

    title_bar(&mut ui, width);
    header(&mut ui, width);

    // page content, scrollable
    let top = TITLE_H + HEADER_H;
    let area = rect(0.0, top, width, (height - top - FOOTER_H).max(0.0));
    ui.c.clip(Some(area));
    ui.clip = Some(area);
    (ui.x, ui.y, ui.row) = (ui.left, top + 4.0 - app.scroll, 0.0);
    match app.page {
        Page::Home => home(&mut ui, width, area),
        Page::Services => services(&mut ui),
        Page::Sites => sites(&mut ui),
        Page::Preferences => preferences(&mut ui),
        Page::Versions => versions(&mut ui),
        Page::Apps => apps(&mut ui),
        Page::Quick => quick(&mut ui),
    }
    ui.newline();
    let content = ui.y + app.scroll - top + 8.0;
    ui.frame.max_scroll = (content - area.Height).max(0.0);
    ui.c.clip(None);
    ui.clip = None;
    if ui.frame.max_scroll > 0.0 {
        let thumb = (area.Height * area.Height / content).max(24.0);
        let at = top + (area.Height - thumb) * (app.scroll / ui.frame.max_scroll).min(1.0);
        ui.c.fill(rect(width - 6.0, at, 4.0, thumb), 2.0, S300);
    }

    footer(&mut ui, width, height);
    if app.menu {
        menu(&mut ui, width, height);
    }
    ui.c.outline(rect(0.0, 0.0, width, height), 0.0, S200);
    ui.frame
}

fn title_bar(ui: &mut Ui, width: f32) {
    let c = ui.c;
    c.logo(rect(12.0, 12.5, 24.0, 17.0));
    let mut x = 44.0 + c.text("zrserve", Font::Semibold, 13.5, S900, 44.0, 21.0) + 8.0;
    if width > 560.0 {
        x += c.text("/", Font::Regular, 12.0, S300, x, 21.0) + 8.0;
        x += c.text("Local Development Environment", Font::Regular, 12.0, S500, x, 21.0) + 8.0;
        let instance = zrserve::desktop::instance();
        if !instance.is_empty() {
            c.text(&format!("[{instance}]"), Font::Semibold, 12.0, AMBER, x, 21.0);
        }
    }
    ui.icon_button(CLOSE, width - 27.0, 21.0, ROSE, |a| {
        a.command = Some(WindowCommand::Close)
    });
    let glyph = if ui.app.maximized { RESTORE } else { MAXIMIZE };
    ui.icon_button(glyph, width - 61.0, 21.0, S900, |a| {
        a.command = Some(WindowCommand::Maximize)
    });
    ui.icon_button(MINIMIZE, width - 95.0, 21.0, S900, |a| {
        a.command = Some(WindowCommand::Minimize)
    });
    c.fill(rect(0.0, TITLE_H, width, 1.0), 0.0, S100);
}

fn header(ui: &mut Ui, width: f32) {
    let cy = TITLE_H + 22.0;
    if ui.app.page != Page::Home {
        ui.icon_button(BACK, PAD + 12.0, cy, S900, |a| a.go(Page::Home));
        let title = match ui.app.page {
            Page::Services => "Services",
            Page::Sites => "Sites",
            Page::Versions => "Versions",
            Page::Apps => "Apps & Cron",
            Page::Quick => "Quick App",
            _ => "Preferences",
        };
        ui.c.text(title, Font::Semibold, 15.0, S900, PAD + 34.0, cy);
    }
    ui.icon_button(GEAR, width - 29.0, cy, S900, |a| {
        a.menu = !a.menu;
        a.menu_scroll = 0.0;
        a.language_menu = false;
        // the click areas change, so keyboard focus starts over
        a.focus = None;
    });
    ui.icon_button(HELP, width - 63.0, cy, S900, |a| {
        a.go(Page::Home);
        a.feedback = "Start All starts the services. Web lists your sites. Click the status at the bottom left to control each service.".into();
    });
}

fn footer(ui: &mut Ui, width: f32, height: f32) {
    let c = ui.c;
    let (up, total) = ui.app.running();
    let (color, text) = match up {
        _ if total == 0 => (S300, "Checking services…".to_owned()),
        0 => (S300, "All services stopped".to_owned()),
        n if n == total => (GREEN, "Services running".to_owned()),
        n => (
            AMBER,
            tf("{} of {} services running", &[&n.to_string(), &total.to_string()]),
        ),
    };
    let cy = height - FOOTER_H / 2.0;
    c.fill(rect(0.0, height - FOOTER_H, width, FOOTER_H), 0.0, BG);
    c.fill(rect(0.0, height - FOOTER_H, width, 1.0), 0.0, S100);
    c.fill(rect(PAD, cy - 4.0, 8.0, 8.0), 4.0, color);
    let w = c.text(&text, Font::Semibold, 12.0, S700, PAD + 16.0, cy);
    ui.hit(rect(PAD, cy - 12.0, w + 18.0, 24.0), |a| a.go(Page::Services));
    if width > 520.0 {
        let info = &ui.app.info;
        let mut right = width - PAD;
        for pill in [
            info.pill("php", "PHP"),
            info.pill("nginx", "Nginx"),
            "127.0.0.1".to_owned(),
        ] {
            let w = c.width(&pill, Font::Regular, 11.0) + 18.0;
            let r = rect(right - w, cy - 11.5, w, 23.0);
            c.fill(r, 12.0, S50);
            c.outline(r, 12.0, S200);
            c.text(&pill, Font::Regular, 11.0, S700, r.X + 9.0, cy);
            right -= w + GAP;
        }
    }
}

fn home(ui: &mut Ui, width: f32, area: Rect) {
    let c = ui.c;
    let buttons = [
        (PLAY, "Start All"),
        (GLOBE, "Web"),
        (DATABASE, "Database"),
        (TERMINAL, "Terminal"),
        (FOLDER, "Root"),
    ];
    // all buttons are as wide as the longest label (differs per language)
    let longest = buttons
        .iter()
        .map(|b| b.1)
        .chain(["Stop All"])
        .map(|l| c.width(l, Font::Semibold, 12.5))
        .fold(0.0, f32::max);
    let button: (f32, f32) = ((longest + 26.0 + GAP + 20.0).max(112.0), 42.0);
    let per_row = (((width - 2.0 * PAD + GAP) / (button.0 + GAP)) as usize).clamp(1, buttons.len());
    let rows = buttons.len().div_ceil(per_row) as f32;
    // short window: hide the logo and subtitle so the buttons stay visible
    let tall = area.Height > 260.0;
    let block = if tall { 150.0 } else { 40.0 } + rows * (button.1 + GAP) + 20.0;
    // centred in the whole area below the title, not just below the gear button
    let mut y = area.Y + ((area.Height - HEADER_H - block) / 2.0).max(0.0) - ui.app.scroll;
    if tall {
        c.logo(rect((width - 78.0) / 2.0, y, 78.0, 54.0));
        y += 66.0;
    }
    let (first, second) = (
        c.width("Welcome to ", Font::Semibold, 25.0),
        c.width("zrserve", Font::Semibold, 25.0),
    );
    let left = (width - first - second) / 2.0;
    c.text("Welcome to ", Font::Semibold, 25.0, S900, left, y + 17.0);
    c.text("zrserve", Font::Semibold, 25.0, SKY, left + first, y + 17.0);
    y += 40.0;
    if tall {
        let note = "Your local development environment. Simple, fast, and ready to build.";
        let w = c.width(note, Font::Regular, 12.0);
        c.text(note, Font::Regular, 12.0, S500, (width - w) / 2.0, y + 6.0);
        y += 32.0;
    }
    let (idle, any_up) = (ui.app.idle(), ui.app.running().0 > 0);
    for (row_index, row) in buttons.chunks(per_row).enumerate() {
        let row_width = row.len() as f32 * (button.0 + GAP) - GAP;
        for (i, &(glyph, label)) in row.iter().enumerate() {
            let primary = row_index == 0 && i == 0;
            let (glyph, label) = if primary && any_up {
                (STOP, "Stop All")
            } else {
                (glyph, label)
            };
            let enabled = idle || !primary;
            let r = rect(
                (width - row_width) / 2.0 + i as f32 * (button.0 + GAP),
                y,
                button.0,
                button.1,
            );
            let over = enabled && ui.hovered(&r);
            let lifted = rect(r.X, r.Y - if over { 2.0 } else { 0.0 }, r.Width, r.Height);
            if over {
                c.fill(
                    rect(lifted.X + 2.0, lifted.Y + 6.0, lifted.Width - 4.0, lifted.Height - 2.0),
                    11.0,
                    0x0A000000,
                );
            }
            c.fill(lifted, 11.0, BG);
            c.outline(lifted, 11.0, if over { S300 } else { S200 });
            let text = c.width(label, Font::Semibold, 12.5);
            let start = lifted.X + (lifted.Width - 26.0 - GAP - text) / 2.0;
            let cy = lifted.Y + lifted.Height / 2.0;
            c.fill(
                rect(start, cy - 13.0, 26.0, 26.0),
                8.0,
                if primary { S800 } else { S100 },
            );
            c.icon(
                glyph,
                if primary { 13.0 } else { 16.0 },
                if primary { BG } else { S500 },
                start + 13.0,
                cy,
            );
            c.text(
                label,
                Font::Semibold,
                12.5,
                if enabled { S800 } else { S400 },
                start + 26.0 + GAP,
                cy,
            );
            if enabled {
                ui.hit(r, move |a| a.home_action(label));
            }
        }
        y += button.1 + GAP;
    }
    let message = &ui.app.feedback;
    let w = c.width(message, Font::Regular, 11.0).min(width - 2.0 * PAD);
    c.paragraph(message, Font::Regular, 11.0, S400, (width - w) / 2.0, y + 4.0, w + 4.0);
    ui.y = y + 24.0;
}

fn services(ui: &mut Ui) {
    let idle = ui.app.idle();
    for (label, command) in [
        ("Start All", "start"),
        ("Stop All", "stop"),
        ("Reload", "reload"),
        ("Refresh", ""),
    ] {
        ui.button(label, idle, move |a| {
            let args: &[&str] = if command.is_empty() {
                &[]
            } else {
                std::slice::from_ref(&command)
            };
            a.start_job(args);
        });
    }
    if !idle {
        ui.label("Working…", Font::Regular, 12.0, S400);
    }
    ui.gap(6.0);
    const ACTIONS: [(&str, &str); 3] = [("Start", "start"), ("Restart", "restart"), ("Stop", "stop")];
    let widths = ACTIONS.map(|(label, _)| ui.c.width(label, Font::Regular, 12.0) + 22.0);
    let buttons = widths.iter().sum::<f32>() + 2.0 * GAP;
    for (name, port, state) in ui.app.services() {
        let up = state == "running" || state.starts_with("process alive");
        let color = match state.as_str() {
            "running" => GREEN,
            "stopped" | "not installed" => S300,
            _ => AMBER,
        };
        let detail = format!("port {port}  ·  {}", i18n::line(&state));
        let info = 34.0 + ui.c.width(&detail, Font::Regular, 11.0).max(120.0);
        // one row if it fits, otherwise the buttons move below the description
        let width = ui.right - ui.left;
        let stacked = info + buttons + 24.0 > width;
        let card = rect(ui.left, ui.y, width, if stacked { 84.0 } else { 50.0 });
        ui.c.fill(card, 12.0, BG);
        ui.c.outline(card, 12.0, S200);
        ui.c.fill(rect(card.X + 14.0, card.Y + 21.0, 8.0, 8.0), 4.0, color);
        ui.c.text(&name, Font::Semibold, 13.0, S900, card.X + 32.0, card.Y + 17.0);
        ui.c.text(&detail, Font::Regular, 11.0, S500, card.X + 32.0, card.Y + 34.0);
        let (mut x, y) = if stacked {
            (card.X + 32.0, card.Y + 48.0)
        } else {
            (card.X + card.Width - buttons - 12.0, card.Y + 12.0)
        };
        // in a very narrow window the button widths shrink evenly
        let room = card.X + card.Width - 12.0 - x;
        let shrink = (room / buttons).min(1.0);
        for ((label, command), w) in ACTIONS.into_iter().zip(widths) {
            let enabled = if command == "start" {
                !up && state != "not installed"
            } else {
                up
            };
            let name = name.clone();
            ui.button_at(rect(x, y, w * shrink, 26.0), label, idle && enabled, false, move |a| {
                a.start_job(&[command, &name])
            });
            x += w * shrink + GAP;
        }
        ui.y += card.Height + GAP;
    }
    ui.log(&ui.app.report.log.clone());
}

fn project_folders(ui: &mut Ui) {
    let idle = ui.app.idle();
    ui.heading("Project folders");
    ui.note(
        "Every folder inside these becomes a site. The first one is used by Root and Quick App. Your files are not moved.",
        11.0,
        S400,
    );
    let roots = ui.app.info.roots.clone();
    for (i, root) in roots.iter().enumerate() {
        ui.note(&root.display().to_string(), 12.0, S700);
        let folder = root.clone();
        ui.button("Open folder", true, move |a| {
            let result = extras::explorer(&folder);
            a.report_error(result);
        });
        ui.button("Change", idle, move |a| {
            a.command = Some(WindowCommand::PickFolder(Some(i)))
        });
        if i > 0 {
            let mut reordered = roots.clone();
            reordered[..=i].rotate_right(1);
            ui.button("Make main", idle, move |a| a.save_roots(reordered.clone()));
        }
        let mut rest = roots.clone();
        rest.remove(i);
        ui.button("Remove", idle && !rest.is_empty(), move |a| a.save_roots(rest.clone()));
    }
    ui.newline();
    ui.button("Add folder", idle, |a| {
        a.command = Some(WindowCommand::PickFolder(None))
    });
    ui.note(&ui.app.feedback.clone(), 11.0, S500);
}

fn sites(ui: &mut Ui) {
    project_folders(ui);
    ui.gap(8.0);
    ui.heading("Sites");
    ui.input(Field::Filter, 320.0, "Search sites");
    ui.gap(6.0);
    let filter = ui.app.value(Field::Filter).to_lowercase();
    // rows: "<domain>   <folder or -> proxy>"
    let mut sites: Vec<(&str, &str)> = ui
        .app
        .report
        .sites
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(host, _)| host.contains('.') && host.contains(&filter))
        .collect();
    sites.sort();
    for (host, target) in sites {
        ui.newline();
        let w = ui.c.width(host, Font::Regular, 13.5);
        let r = ui.place(w, 22.0);
        let over = ui.hovered(&r);
        ui.c.text(host, Font::Regular, 13.5, SKY, r.X, r.Y + 11.0);
        if over {
            ui.c.fill(rect(r.X, r.Y + 20.0, w, 1.0), 0.0, SKY);
        }
        let url = ui.app.info.url(host);
        ui.hit(r, move |a| {
            let result = extras::open("explorer", Some(Path::new(&url)));
            a.report_error(result);
        });
        ui.label(target.trim(), Font::Regular, 10.5, S400);
    }
    ui.log(&ui.app.report.log.clone());
}

pub const PORTS: [(&str, &str); 7] = [
    ("http", "Nginx HTTP"),
    ("https", "Nginx HTTPS (0 = off)"),
    ("php", "PHP (first worker)"),
    ("mysql", "MySQL"),
    ("postgresql", "PostgreSQL"),
    ("smtp", "Mailpit SMTP"),
    ("mailpit", "Mailpit web"),
];

const DATABASE_TOOLS: [(&str, &str); 4] = [
    ("heidisql", "HeidiSQL"),
    ("dbeaver", "DBeaver"),
    ("phpmyadmin", "phpMyAdmin"),
    ("adminer", "Adminer"),
];

/// `zrserve ports` arguments for fields that differ from the config.
pub fn changed_ports(info: &Info, fields: &HashMap<Field, String>) -> Vec<String> {
    PORTS
        .iter()
        .enumerate()
        .filter_map(|(i, (name, _))| {
            let value = fields.get(&Field::Port(i))?.trim();
            (value != info.port(name).to_string()).then(|| format!("{name}={value}"))
        })
        .collect()
}

fn preferences(ui: &mut Ui) {
    let idle = ui.app.idle();
    ui.note("Domain pattern, must contain {name}. Example: {name}.test", 12.0, S700);
    ui.input(Field::Format, 220.0, "{name}.test");
    ui.button("Apply", idle, |a| a.apply_format());
    ui.note(&ui.app.feedback.clone(), 11.0, S500);

    ui.gap(8.0);
    ui.heading("Ports");
    for (i, (_, label)) in PORTS.iter().enumerate() {
        ui.newline();
        let r = ui.place(150.0, 28.0);
        ui.c.text(label, Font::Regular, 12.0, S700, r.X, r.Y + 14.0);
        ui.input(Field::Port(i), 80.0, "");
    }
    ui.newline();
    let changed = !changed_ports(&ui.app.info, &ui.app.fields).is_empty();
    ui.button("Apply ports", idle && changed, |a| {
        let mut args = vec!["ports".to_owned()];
        args.extend(changed_ports(&a.info, &a.fields));
        a.start_job(&args.iter().map(String::as_str).collect::<Vec<_>>());
    });
    ui.note(
        "Running services are restarted. Update DB_PORT in your projects' .env if you change a database port.",
        11.0,
        S400,
    );
    ui.log(&ui.app.report.log.clone());

    ui.gap(8.0);
    ui.heading("Startup and tray");
    ui.check(
        "Run zrserve when Windows starts (hidden in the tray)",
        ui.app.startup,
        false,
        |a| a.toggle_startup(),
    );
    ui.newline();
    ui.check(
        "Start all services when zrserve opens",
        ui.app.prefs.start_services,
        false,
        |a| {
            a.prefs.start_services = !a.prefs.start_services;
            a.save_prefs();
        },
    );
    ui.newline();
    ui.check(
        "Keep the tray icon after closing the window",
        ui.app.prefs.close_to_tray,
        false,
        |a| {
            a.prefs.close_to_tray = !a.prefs.close_to_tray;
            a.save_prefs();
        },
    );

    ui.gap(8.0);
    ui.heading("Database button opens");
    for (id, label) in DATABASE_TOOLS {
        ui.check(label, ui.app.prefs.database == id, true, move |a| {
            a.prefs.database = id.into();
            a.save_prefs();
        });
    }
    ui.newline();
    ui.button("Open Mailpit", true, |a| {
        let url = format!("http://127.0.0.1:{}/", a.info.port("mailpit"));
        let result = extras::open("explorer", Some(Path::new(&url)));
        a.report_error(result);
    });

    ui.gap(8.0);
    ui.heading("Terminal button opens");
    for i in 0..ui.app.terminals.len() {
        let (id, label) = (ui.app.terminals[i].id, ui.app.terminals[i].label);
        ui.check(label, ui.app.prefs.terminal == id, true, move |a| {
            a.prefs.terminal = id.into();
            a.save_prefs();
        });
    }
    ui.newline();
    ui.note("Or any other program", 11.0, S500);
    ui.input(Field::Terminal, 300.0, "C:\\path\\to\\terminal.exe");
    let path = ui.app.value(Field::Terminal).trim().trim_matches('"').to_owned();
    let usable = path.to_ascii_lowercase().ends_with(".exe") && Path::new(&path).is_file();
    ui.button("Use", usable, move |a| {
        a.prefs.terminal = path.clone();
        a.save_prefs();
    });
    if !ui.app.terminals.iter().any(|t| t.id == ui.app.prefs.terminal) {
        let current = ui.app.prefs.terminal.clone();
        ui.check(&current, true, true, |_| {});
    }

    ui.gap(8.0);
    ui.heading("HTTPS");
    ui.note(
        if ui.app.info.https {
            "The local certificate is trusted. Site links open with https://."
        } else {
            "Trust the local certificate once so browsers accept https://. Windows will ask you to confirm."
        },
        12.0,
        S700,
    );
    ui.button("Trust HTTPS certificate", idle, |a| a.start_job(&["ssl"]));
    ui.button("Remove certificate", idle && ui.app.info.https, |a| {
        a.start_job(&["ssl", "remove"])
    });

    ui.gap(8.0);
    ui.heading("Updates");
    ui.button("Check for updates", idle, |a| a.start_job(&["update", "check"]));
    ui.button("Update now", idle, |a| a.start_job(&["update"]));

    ui.gap(12.0);
    ui.button("Edit zrserve.toml", true, |a| {
        let result = extras::open("notepad", Some(&a.config));
        a.report_error(result);
    });
    ui.button("Open logs", true, |a| a.open_logs());
}

fn versions(ui: &mut Ui) {
    let v = &ui.app.versions;
    let Some(&(tool, label, dir, url)) = super::TOOLS.iter().find(|t| t.0 == v.tool) else {
        return;
    };
    let free = v.job.is_none();
    let idle = ui.app.idle() && free;
    for (name, title, ..) in super::TOOLS {
        let w = ui.c.width(title, Font::Regular, 12.0) + 22.0;
        let r = ui.place(w, 26.0);
        ui.button_at(r, title, free, name == tool, move |a| a.show_versions(name));
    }
    ui.gap(6.0);
    // rustup keeps Rust toolchains in the user profile
    let folder = if tool == "rust" {
        let home = std::env::var_os("RUSTUP_HOME").map(std::path::PathBuf::from);
        home.unwrap_or_else(|| Path::new(&std::env::var_os("USERPROFILE").unwrap_or_default()).join(".rustup"))
            .join("toolchains")
    } else {
        ui.app.info.base.join("bin").join(dir)
    };
    ui.button("Official download page", true, move |a| {
        let result = extras::open("explorer", Some(Path::new(url)));
        a.report_error(result);
    });
    let target = folder.clone();
    ui.button("Open folder", true, move |a| {
        // a new user does not have the folder yet
        let _ = std::fs::create_dir_all(&target);
        let result = extras::explorer(&target);
        a.report_error(result);
    });
    ui.button("Rescan", true, |a| a.refresh_installed());
    if tool != "python" && tool != "mysql" {
        ui.button("Show online versions", free, move |a| {
            a.package_job("online", &["available", tool])
        });
    }
    ui.newline();
    if tool != "python" {
        let hint = match tool {
            "java" => "major, e.g. 17",
            "rust" => "stable or e.g. 1.90.0",
            _ => "exact version, e.g. 8.4.3",
        };
        ui.input(Field::Version, 190.0, hint);
        let typed = ui.app.value(Field::Version).trim().to_owned();
        ui.button("Download", free && !typed.is_empty(), move |a| {
            a.package_job("install", &["install", tool, &typed])
        });
    } else {
        ui.note(
            "Python: download manually, then extract it into this folder.",
            12.0,
            S700,
        );
    }
    if let Some((kind, _)) = &v.job {
        let done = std::fs::metadata(folder.join(".zr-download.part"))
            .map(|m| m.len() / 1_000_000)
            .ok();
        let text = match done {
            Some(mb) => tf("Downloading… {} MB", &[&mb.to_string()]),
            None if *kind == "online" => "Asking the official site…".into(),
            None => "Working…".into(),
        };
        ui.note(&text, 12.0, SKY);
    }
    if let Some(version) = v.confirm.clone() {
        ui.note(&tf("Switch {} to {}? Each series has its own data folder, so databases from another series will not appear. A newer minor version in the same series upgrades the data and may not be reversible. Back up first.", &[label, &version]), 12.0, AMBER);
        ui.button("Yes, switch", idle, move |a| {
            a.versions.confirm = None;
            a.start_job(&["use", tool, &version]);
        });
        ui.button("Cancel", true, |a| a.versions.confirm = None);
    }
    let database = matches!(tool, "mysql" | "postgresql");
    let service = database || matches!(tool, "php" | "nginx");
    ui.gap(6.0);
    ui.heading("Installed");
    for (name, selected) in &v.installed {
        ui.newline();
        let chosen = name.clone();
        let r = ui.place(64.0, 26.0);
        ui.button_at(
            r,
            if *selected { "In use" } else { "Use" },
            idle && !selected,
            false,
            move |a| {
                a.versions.log.clear();
                if database {
                    a.versions.confirm = Some(chosen.clone());
                } else {
                    a.start_job(&["use", tool, &chosen]);
                }
            },
        );
        ui.label(name, Font::Regular, 12.0, S700);
        if *selected && !database && tool != "nginx" {
            ui.button("Set as Windows default", idle, move |a| {
                a.versions.log.clear();
                a.start_job(&["default", tool]);
            });
        }
    }
    if !v.zips.is_empty() {
        ui.gap(6.0);
        ui.heading("Downloaded zip files");
        for zip in &v.zips {
            ui.newline();
            let file = zip.clone();
            ui.button("Extract", free, move |a| {
                a.package_job("extract", &["extract", tool, &file])
            });
            ui.label(zip, Font::Regular, 12.0, S700);
        }
    }
    if !v.online.is_empty() {
        ui.gap(6.0);
        ui.heading("Available online");
        for version in &v.online {
            ui.newline();
            let wanted = version.clone();
            ui.button("Download", free, move |a| {
                a.package_job("install", &["install", tool, &wanted])
            });
            ui.label(version, Font::Regular, 12.0, S700);
        }
    }
    let log = if v.log.is_empty() && service {
        &ui.app.report.log
    } else {
        &v.log
    };
    ui.log(&log.clone());
}

fn apps(ui: &mut Ui) {
    let idle = ui.app.idle();
    ui.heading("Applications");
    ui.note("Auto = started by Start All and stopped by Stop All.", 11.0, S400);
    for (i, app) in ui.app.apps.app.iter().enumerate() {
        ui.newline();
        let up = ui
            .app
            .apps_status
            .lines()
            .any(|l| l == format!("app {} running", app.name));
        let r = ui.place(150.0, 26.0);
        ui.c.fill(rect(r.X, r.Y + 9.0, 8.0, 8.0), 4.0, if up { GREEN } else { S300 });
        ui.c.text(&app.name, Font::Semibold, 12.5, S900, r.X + 14.0, r.Y + 13.0);
        ui.check("Auto", app.auto, false, move |a| {
            if let Some(app) = a.apps.app.get_mut(i) {
                app.auto = !app.auto;
            }
            a.save_apps();
        });
        for (label, verb, enabled) in [("Start", "start", !up), ("Stop", "stop", up)] {
            let name = app.name.clone();
            ui.button(label, idle && enabled, move |a| a.start_job(&["app", verb, &name]));
        }
        ui.button("Remove", !up, move |a| a.remove_app(i));
        ui.note(&format!("{}  >  {}", app.dir, app.command), 10.5, S400);
    }
    ui.newline();
    ui.input(Field::App(0), 110.0, "name");
    ui.input(Field::App(1), 250.0, "folder");
    ui.input(Field::App(2), 200.0, "command");
    let name = ui.app.value(Field::App(0));
    let ready = apps_file::valid_name(name)
        && !ui.app.value(Field::App(2)).trim().is_empty()
        && Path::new(ui.app.value(Field::App(1))).is_dir()
        && !ui.app.apps.app.iter().any(|a| a.name == name);
    ui.button("Add", ready, |a| a.add_app());

    ui.gap(12.0);
    ui.heading("Cron jobs");
    ui.note(
        "Jobs run only while zrserve is open (the tray counts). Schedule: minute hour day month weekday.",
        11.0,
        S400,
    );
    for (i, job) in ui.app.apps.job.iter().enumerate() {
        ui.newline();
        ui.check(&job.name, job.enabled, false, move |a| {
            if let Some(job) = a.apps.job.get_mut(i) {
                job.enabled = !job.enabled;
            }
            a.save_apps();
        });
        ui.label(&job.schedule, Font::Mono, 11.5, S700);
        if apps_file::cron_matches(&job.schedule, 0, 0, 1, 1, 0).is_none() {
            ui.label("invalid schedule", Font::Regular, 11.0, AMBER);
        }
        let name = job.name.clone();
        ui.button("Run now", idle, move |a| a.start_job(&["job", &name]));
        ui.button("Remove", true, move |a| a.remove_job(i));
        ui.note(&format!("{}  >  {}", job.dir, job.command), 10.5, S400);
    }
    ui.newline();
    ui.input(Field::Job(0), 100.0, "name");
    ui.input(Field::Job(1), 90.0, "* * * * *");
    ui.input(Field::Job(2), 220.0, "folder");
    ui.input(Field::Job(3), 150.0, "command");
    let name = ui.app.value(Field::Job(0));
    let ready = apps_file::valid_name(name)
        && !ui.app.value(Field::Job(3)).trim().is_empty()
        && Path::new(ui.app.value(Field::Job(2))).is_dir()
        && apps_file::cron_matches(ui.app.value(Field::Job(1)), 0, 0, 1, 1, 0).is_some()
        && !ui.app.apps.job.iter().any(|j| j.name == name);
    ui.button("Add", ready, |a| a.add_job());
    ui.gap(8.0);
    ui.button("Open logs", true, |a| a.open_logs());
    ui.log(&ui.app.report.log.clone());
}

fn quick(ui: &mut Ui) {
    ui.note(
        &tf("New project in {}", &[&ui.app.info.root.display().to_string()]),
        12.0,
        S700,
    );
    ui.input(Field::Project, 280.0, "project-name");
    ui.newline();
    ui.check(
        "Also create a MySQL database with the same name",
        ui.app.quick.database,
        false,
        |a| a.quick.database = !a.quick.database,
    );
    ui.gap(6.0);
    let ready = apps_file::valid_name(ui.app.value(Field::Project).trim());
    for (label, value) in &ui.app.quick.templates {
        ui.newline();
        let r = ui.place(280.0, 28.0);
        let (label_copy, value) = (label.clone(), value.clone());
        ui.button_at(r, label, ready, false, move |a| a.create_project(&label_copy, &value));
    }
    ui.note(&ui.app.quick.message.clone(), 12.0, S500);
    ui.note("Built-in templates. Add your own in usr\\sites.conf.", 11.0, S400);
}

/// Gear menu, drawn last so it sits above the page.
fn menu(ui: &mut Ui, width: f32, height: f32) {
    const W: f32 = 236.0;
    const ROW: f32 = 22.0;
    let workspace = ["zrserve", "Project", "Quick app", "Apps & Cron", "Versions", "Tools"];
    let services = [
        "PHP",
        "Java (JDK)",
        "MySQL",
        "Nginx",
        "Node.js",
        "PostgreSQL",
        "Python",
        "Gradle",
        "Maven",
        "Bun",
        "Rust",
        "Mailpit",
    ];
    let rows = services.len().div_ceil(2) as f32;
    let content = 8.0
        + 18.0
        + workspace.len() as f32 * ROW
        + 8.0
        + 18.0
        + services.len().div_ceil(2) as f32 * ROW
        + 8.0
        + 2.0 * ROW
        + 8.0;
    let top = TITLE_H + HEADER_H;
    let shown = content.min(height - top - 8.0);
    ui.frame.max_menu_scroll = content - shown;
    let frame = rect(width - W - PAD, top, W, shown);
    // a click outside the menu only closes it
    ui.frame.hits.clear();
    ui.frame.edits.clear();
    ui.c.fill(rect(frame.X + 2.0, frame.Y + 8.0, W - 4.0, shown), 14.0, 0x14000000);
    ui.c.fill(frame, 12.0, BG);
    ui.c.outline(frame, 12.0, S200);
    ui.c.clip(Some(frame));
    ui.clip = Some(frame);

    let mut y = frame.Y + 8.0 - ui.app.menu_scroll;
    let item = |ui: &mut Ui, text: &'static str, x: f32, y: f32, w: f32| {
        let r = rect(x, y, w, ROW);
        if ui.hovered(&r) {
            ui.c.fill(r, 7.0, S100);
        }
        ui.c.text(text, Font::Regular, 12.0, S700, x + 8.0, y + ROW / 2.0);
        ui.c.icon(NEXT, 10.0, S400, x + w - 11.0, y + ROW / 2.0);
        ui.hit(r, move |a| a.menu_action(text));
    };
    let heading = |ui: &mut Ui, text: &str, y: f32| {
        ui.c.text(text, Font::Semibold, 10.0, S400, frame.X + 16.0, y + 9.0);
    };
    heading(ui, "WORKSPACE", y);
    y += 18.0;
    let language_row = rect(frame.X + 8.0, y, W - 16.0, ROW);
    for label in workspace {
        item(ui, label, frame.X + 8.0, y, W - 16.0);
        y += ROW;
    }
    ui.frame.language_row = (ui.app.menu_scroll < ROW).then_some(language_row);
    ui.c.fill(rect(frame.X + 12.0, y + 4.0, W - 24.0, 1.0), 0.0, S100);
    y += 8.0;
    heading(ui, "SERVICES", y);
    y += 18.0;
    let half = (W - 16.0) / 2.0;
    for (i, label) in services.into_iter().enumerate() {
        item(
            ui,
            label,
            frame.X + 8.0 + (i % 2) as f32 * half,
            y + (i / 2) as f32 * ROW,
            half,
        );
    }
    y += rows * ROW;
    ui.c.fill(rect(frame.X + 12.0, y + 4.0, W - 24.0, 1.0), 0.0, S100);
    y += 8.0;
    for label in ["Preferences", "Exit"] {
        item(ui, label, frame.X + 8.0, y, W - 16.0);
        y += ROW;
    }
    ui.c.clip(None);
    ui.clip = None;
    if ui.app.language_menu {
        languages(ui, frame.X, language_row.Y);
    }
}

/// Small panel left of the menu: language choices only.
fn languages(ui: &mut Ui, menu_left: f32, top: f32) {
    const W: f32 = 140.0;
    const ROW: f32 = 24.0;
    let panel = rect(
        (menu_left - W - 4.0).max(4.0),
        top.max(TITLE_H + HEADER_H),
        W,
        LANGUAGES.len() as f32 * ROW + 12.0,
    );
    ui.frame.language_panel = Some(panel);
    ui.c.fill(
        rect(panel.X + 2.0, panel.Y + 6.0, W - 4.0, panel.Height),
        12.0,
        0x14000000,
    );
    ui.c.fill(panel, 10.0, BG);
    ui.c.outline(panel, 10.0, S200);
    for (i, (code, name)) in LANGUAGES.into_iter().enumerate() {
        let r = rect(panel.X + 6.0, panel.Y + 6.0 + i as f32 * ROW, W - 12.0, ROW);
        if ui.hovered(&r) {
            ui.c.fill(r, 7.0, S100);
        }
        ui.c.text(name, Font::Regular, 12.0, S700, r.X + 8.0, r.Y + ROW / 2.0);
        if ui.app.prefs.language == code {
            ui.c.icon("\u{e182}", 12.0, SKY, r.X + r.Width - 12.0, r.Y + ROW / 2.0);
        }
        ui.hit(r, move |a| a.set_language(code));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_edited_ports_are_sent() {
        let info = Info {
            ports: "http = 80\nmysql = 3306".parse().unwrap(),
            ..Info::default()
        };
        let mut fields = HashMap::new();
        fields.insert(Field::Port(0), "80".to_owned());
        fields.insert(Field::Port(3), " 3307 ".to_owned());
        assert_eq!(changed_ports(&info, &fields), ["mysql=3307"]);
    }
}
