//! A small drawing of Zohara's desktop at the top of Personalization: the wallpaper, a window with its title bar, and the
//! taskbar with its parts, as the settings say now. It is read from the two settings files and drawn again when they
//! change, so a change on the page is seen at once. It is a picture of the choices, not of the screen.

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

use gtk4::gdk::prelude::GdkCairoContextExt;
use gtk4::prelude::*;

use crate::backend::native::{self, toml_file, Value};

/// The screen the drawing stands for, in points.
const SCREEN: (f64, f64) = (960.0, 540.0);
/// How high the drawing is on the page.
const HEIGHT: i32 = 300;

/// What part of the desktop a drawing is about: the page of an area shows its own part, larger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Focus {
    Desktop,
    Bar,
    Window,
    Menu,
}

/// The Start menu as the settings have it.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub width: f64,
    pub height: f64,
    pub columns: usize,
    pub icon: f64,
    pub radius: f64,
    pub recommended: bool,
    /// Where it opens: `grid` (the corner), `centred` or `full`.
    pub style: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub dark: bool,
    pub accent: (f64, f64, f64),
    pub edge: String,
    pub thickness: f64,
    pub floating: bool,
    pub margin: f64,
    /// As long as its parts need, not the whole edge.
    pub short: bool,
    pub align: String,
    pub hidden: bool,
    pub parts: Vec<String>,
    pub words: bool,
    /// The programs' pictures on their buttons.
    pub icons: bool,
    /// The start button and programs in the middle.
    pub centred: bool,
    pub buttons_left: bool,
    pub title_height: f64,
    pub button_size: f64,
    pub radius: f64,
    pub wallpaper: String,
    pub menu: Menu,
}

/// `#rrggbb` as parts of one; the usual blue for anything else.
fn colour(text: &str) -> (f64, f64, f64) {
    let hex = text.trim_start_matches('#');
    let part = |at: usize| hex.get(at..at + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).map(|v| f64::from(v) / 255.0);
    match (hex.len(), part(0), part(2), part(4)) {
        (6, Some(r), Some(g), Some(b)) => (r, g, b),
        _ => (0.21, 0.52, 0.89),
    }
}

/// What the files say, with the desktop's usual for what they leave out. `shell` is `desktop.toml`, `compositor` is
/// `compositor.toml`.
pub fn look(shell: &str, compositor: &str) -> Look {
    let text = |file: &str, table: &str, key: &str, usual: &str| match toml_file::read(file, table, key) {
        Some(Value::Text(t)) => t,
        _ => usual.to_string(),
    };
    let number = |file: &str, table: &str, key: &str, usual: f64| match toml_file::read(file, table, key) {
        Some(Value::Int(n)) => n as f64,
        _ => usual,
    };
    let yes = |file: &str, table: &str, key: &str| matches!(toml_file::read(file, table, key), Some(Value::Bool(true)));
    Look {
        dark: text(shell, "look", "mode", "dark") != "light",
        accent: colour(&text(shell, "look", "accent", "")),
        edge: text(shell, "bar", "edge", "bottom"),
        thickness: number(shell, "bar", "size", 48.0).clamp(24.0, 128.0),
        floating: yes(shell, "bar", "floating"),
        margin: number(shell, "bar", "margin", 8.0).clamp(0.0, 128.0),
        short: text(shell, "bar", "length", "fill") == "fit",
        align: text(shell, "bar", "align", "center"),
        hidden: text(shell, "bar", "visibility", "always") == "auto-hide",
        parts: toml_file::bars(shell).into_iter().next().map(|(_, p)| p).unwrap_or_else(|| ["launcher-button", "tasks", "spacer", "clock"].map(String::from).to_vec())
            .into_iter()
            // switched off in Taskbar and clock
            .filter(|p| {
                let key = match p.as_str() {
                    "task-view" => "task_view",
                    "workspaces" => "desktop_numbers",
                    _ => return true,
                };
                !matches!(toml_file::read(shell, "taskbar", key), Some(Value::Bool(false)))
            })
            .collect(),
        words: text(shell, "taskbar", "labels", "title") != "none",
        icons: !matches!(toml_file::read(shell, "taskbar", "icons"), Some(Value::Bool(false))),
        centred: yes(shell, "taskbar", "centred"),
        buttons_left: text(shell, "windows", "buttons", "right") == "left",
        title_height: number(shell, "ui.titlebar", "height", 32.0).clamp(16.0, 64.0),
        button_size: number(shell, "ui.buttons", "size", 20.0).clamp(8.0, 48.0),
        radius: number(shell, "look.glass", "radius", 10.0).clamp(0.0, 32.0),
        wallpaper: text(compositor, "appearance", "wallpaper", ""),
        menu: Menu {
            width: number(shell, "launcher", "width", 520.0).clamp(320.0, 1600.0),
            height: number(shell, "ui.menu", "height", 520.0).clamp(320.0, 1400.0),
            columns: number(shell, "ui.menu", "columns", 4.0).clamp(2.0, 10.0) as usize,
            icon: number(shell, "ui.menu", "icon", 32.0).clamp(12.0, 96.0),
            radius: number(shell, "ui.menu", "radius", number(shell, "look.glass", "radius", 10.0)).clamp(0.0, 32.0),
            recommended: !matches!(toml_file::read(shell, "launcher", "recommended"), Some(Value::Bool(false))),
            style: text(shell, "launcher", "style", "grid"),
        },
    }
}

/// The parts with the start button and programs taken to the middle, as the desktop does it: what stood before them,
/// a space, them, a space, all else.
fn in_middle(parts: &[String]) -> Vec<String> {
    let middle = |p: &str| matches!(p, "launcher-button" | "task-view" | "search" | "workspaces" | "tasks" | "pinned-apps");
    if !parts.iter().any(|p| p == "launcher-button" || p == "tasks") {
        return parts.to_vec();
    }
    let first = parts.iter().position(|p| middle(p)).unwrap_or(0);
    let (before, rest) = parts.split_at(first);
    let mut built: Vec<String> = before.iter().filter(|p| *p != "spacer").cloned().collect();
    built.push("spacer".into());
    built.extend(rest.iter().filter(|p| middle(p)).cloned());
    built.push("spacer".into());
    built.extend(rest.iter().filter(|p| !middle(p) && *p != "spacer").cloned());
    built
}

/// How long a part is along the bar, in thicknesses of the bar.
fn length_of(part: &str, words: bool) -> f64 {
    match part {
        "tasks" => if words { 5.0 } else { 2.4 },
        "spacer" => 0.0,
        "separator" => 0.2,
        "clock" => 1.7,
        "calendar" | "system-monitor" => 2.6,
        "search" | "window-title" => 2.6,
        "media" => 3.2,
        "workspaces" => 2.4,
        "show-desktop" => 0.2,
        _ => 0.8,
    }
}

fn rounded(cr: &gtk4::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn fill(cr: &gtk4::cairo::Context, (r, g, b): (f64, f64, f64), a: f64) {
    cr.set_source_rgba(r, g, b, a);
    let _ = cr.fill();
}

fn words(cr: &gtk4::cairo::Context, text: &str, x: f64, y: f64, size: f64, colour: (f64, f64, f64)) {
    cr.set_source_rgb(colour.0, colour.1, colour.2);
    cr.set_font_size(size);
    cr.move_to(x, y + size * 0.35);
    let _ = cr.show_text(text);
}

/// The part of the screen a drawing of `focus` shows: x, y, width and height in the points of `SCREEN`.
fn region(look: &Look, focus: Focus) -> (f64, f64, f64, f64) {
    let (w, h) = SCREEN;
    let margin = if look.floating { look.margin } else { 0.0 };
    let deep = look.thickness + margin + 60.0;
    match focus {
        Focus::Desktop | Focus::Menu => (0.0, 0.0, w, h),
        Focus::Window => (200.0, 70.0, 560.0, 360.0),
        Focus::Bar => match look.edge.as_str() {
            "top" => (0.0, 0.0, w, deep),
            "left" => (0.0, 0.0, deep + 140.0, h),
            "right" => (w - deep - 140.0, 0.0, deep + 140.0, h),
            _ => (0.0, h - deep, w, deep),
        },
    }
}

/// The Start menu, open beside the bar. Its size is the chosen one, held to what fits this small screen.
fn draw_menu(cr: &gtk4::cairo::Context, look: &Look, panel: (f64, f64, f64), ink: (f64, f64, f64)) {
    let (w, h) = SCREEN;
    let margin = if look.floating { look.margin } else { 0.0 };
    let t = look.thickness + margin;
    let full = look.menu.style == "full";
    let side_bar = matches!(look.edge.as_str(), "left" | "right");
    let mw = if full { w - 20.0 - if side_bar { t } else { 0.0 } } else { (look.menu.width * 0.75).clamp(260.0, w - t - 20.0) };
    let mh = if full { h - 20.0 - if side_bar { 0.0 } else { t } } else { (look.menu.height * 0.75).clamp(240.0, h - t - 20.0) };
    let columns = if full { 10 } else { look.menu.columns };
    let (mut x, mut y) = match look.edge.as_str() {
        "top" => (10.0, t + 8.0),
        "left" => (t + 8.0, 10.0),
        "right" => (w - t - mw - 8.0, 10.0),
        _ => (10.0, h - t - mh - 8.0),
    };
    if full || look.menu.style == "centred" {
        if side_bar {
            y = (h - mh) / 2.0;
        } else {
            x = (w - mw) / 2.0;
        }
    }
    rounded(cr, x, y, mw, mh, look.menu.radius);
    fill(cr, panel, 0.97);
    rounded(cr, x + 14.0, y + 14.0, mw - 28.0, 30.0, 8.0);
    fill(cr, ink, 0.10);
    words(cr, "Search apps...", x + 26.0, y + 29.0, 13.0, ink);
    let side = (look.menu.icon * 0.75).clamp(10.0, 60.0);
    let cell = (mw - 28.0) / columns as f64;
    let footer = y + mh - 36.0;
    let bottom = footer - if look.menu.recommended { side + 46.0 } else { 0.0 };
    let tiles = |top: f64, until: f64| {
        let mut ty = top;
        while ty + side + 18.0 <= until {
            for c in 0..columns {
                let cx = x + 14.0 + cell * c as f64 + cell / 2.0;
                rounded(cr, cx - side / 2.0, ty, side.min(cell - 6.0), side, 6.0);
                fill(cr, if c == 0 { look.accent } else { (0.55, 0.57, 0.62) }, 0.9);
                rounded(cr, cx - (cell * 0.3), ty + side + 6.0, cell * 0.6, 6.0, 3.0);
                fill(cr, ink, 0.3);
            }
            ty += side + 30.0;
        }
    };
    tiles(y + 58.0, bottom);
    if look.menu.recommended {
        words(cr, "Recommended", x + 16.0, bottom + 10.0, 13.0, ink);
        tiles(bottom + 24.0, footer);
    }
    words(cr, "User", x + 16.0, footer + 18.0, 13.0, ink);
    words(cr, "Power", x + mw - 60.0, footer + 18.0, 13.0, ink);
}

/// Draws the screen in a box of `SCREEN` points; the caller scales it.
fn draw(cr: &gtk4::cairo::Context, look: &Look, picture: Option<&gtk4::gdk_pixbuf::Pixbuf>, focus: Focus) {
    let (w, h) = SCREEN;
    let (panel, ink, window) = if look.dark {
        ((0.22, 0.23, 0.28), (0.95, 0.95, 0.97), (0.16, 0.17, 0.21))
    } else {
        ((0.95, 0.95, 0.97), (0.12, 0.12, 0.14), (1.0, 1.0, 1.0))
    };
    cr.rectangle(0.0, 0.0, w, h);
    fill(cr, (0.10, 0.11, 0.14), 1.0);
    if let Some(picture) = picture {
        // as "fill the screen": covering it, the middle kept
        let by = (w / f64::from(picture.width())).max(h / f64::from(picture.height()));
        let _ = cr.save();
        cr.rectangle(0.0, 0.0, w, h);
        cr.clip();
        cr.translate((w - f64::from(picture.width()) * by) / 2.0, (h - f64::from(picture.height()) * by) / 2.0);
        cr.scale(by, by);
        cr.set_source_pixbuf(picture, 0.0, 0.0);
        let _ = cr.paint();
        let _ = cr.restore();
    }

    // a window
    let (x, y, ww, wh) = (230.0, 100.0, 500.0, 300.0);
    rounded(cr, x, y, ww, wh, look.radius);
    fill(cr, window, 1.0);
    let title = look.title_height;
    rounded(cr, x, y, ww, title, look.radius);
    fill(cr, panel, 1.0);
    words(cr, "A window", x + ww / 2.0 - 45.0, y + title / 2.0, (title * 0.42).min(22.0), ink);
    let dot = look.button_size.min(title - 4.0) / 2.0;
    for i in 0..3 {
        let along = 14.0 + dot + f64::from(i) * (dot * 2.0 + 10.0);
        let at = if look.buttons_left { x + along } else { x + ww - along };
        cr.arc(at, y + title / 2.0, dot, 0.0, 2.0 * PI);
        fill(cr, if i == 0 { (0.91, 0.35, 0.35) } else { (0.55, 0.57, 0.62) }, 1.0);
    }
    for (i, length) in [300.0, 370.0, 230.0].into_iter().enumerate() {
        rounded(cr, x + 40.0, y + title + 40.0 + i as f64 * 40.0, length, 14.0, 7.0);
        fill(cr, ink, 0.18);
    }
    rounded(cr, x + 40.0, y + wh - 70.0, 130.0, 38.0, 9.0);
    fill(cr, look.accent, 1.0);

    // the taskbar
    let side = look.edge == "left" || look.edge == "right";
    let along = if side { h } else { w };
    let t = look.thickness;
    let margin = if look.floating { look.margin } else { 0.0 };
    let need: f64 = look.parts.iter().map(|p| length_of(p, look.words) * t + 10.0).sum::<f64>() + 10.0;
    let length = if look.short { need.min(along - 2.0 * margin) } else { along - 2.0 * margin };
    let start = match (look.short, look.align.as_str()) {
        (true, "center") => (along - length) / 2.0,
        (true, "end") => along - length - margin,
        _ => margin,
    };
    // a hiding bar shows as a thin line at its edge
    let seen = if look.hidden { 4.0 } else { t };
    let (bx, by, bw, bh) = match look.edge.as_str() {
        "top" => (start, margin, length, seen),
        "left" => (margin, start, seen, length),
        "right" => (w - margin - seen, start, seen, length),
        _ => (start, h - margin - seen, length, seen),
    };
    if focus == Focus::Menu {
        draw_menu(cr, look, panel, ink);
    }
    rounded(cr, bx, by, bw, bh, if look.floating { look.radius } else { 0.0 });
    fill(cr, panel, 0.94);
    if look.hidden {
        return;
    }
    let parts = if look.centred { in_middle(&look.parts) } else { look.parts.clone() };
    let spacers = parts.iter().filter(|p| *p == "spacer").count().max(1) as f64;
    let room = ((length - need) / spacers).max(0.0);
    // in the middle of the bar, not of what the other parts leave
    let spaced: Vec<usize> = parts.iter().enumerate().filter(|(_, p)| *p == "spacer").map(|(i, _)| i).collect();
    let taken = |some: &[String]| some.iter().map(|p| length_of(p, look.words && !side) * t + 10.0).sum::<f64>();
    let shift = match spaced[..] {
        [near, far] if look.centred => ((taken(&parts[far + 1..]) - taken(&parts[..near])) / 2.0).clamp(-room, room),
        _ => 0.0,
    };
    let mut at = 10.0;
    for (i, part) in parts.iter().enumerate() {
        let long = if part == "spacer" { if spaced.first() == Some(&i) { room + shift } else if look.centred { room - shift } else { room } } else { length_of(part, look.words && !side) * t };
        // a side bar is narrow: parts are stacked and none is longer than a square and a half
        let long = if side && part != "spacer" { long.min(t * 1.4) } else { long };
        let (px, py, pw, ph) = if side { (bx, by + at, t, long) } else { (bx + at, by, long, t) };
        let (mx, my) = (px + pw / 2.0, py + ph / 2.0);
        match part.as_str() {
            "spacer" => {}
            "separator" => {
                if side { cr.rectangle(px + t * 0.2, my, t * 0.6, 2.0) } else { cr.rectangle(mx, py + t * 0.2, 2.0, t * 0.6) }
                fill(cr, ink, 0.4);
            }
            "tasks" => {
                for i in 0..2 {
                    let half = if side { ph / 2.0 } else { pw / 2.0 };
                    let (ix, iy) = if side { (px + t * 0.22, py + i as f64 * half + 4.0) } else { (px + i as f64 * half + 4.0, py + t * 0.22) };
                    if look.icons || side || !look.words {
                        rounded(cr, ix, iy, t * 0.56, t * 0.56, 5.0);
                        fill(cr, if i == 0 { look.accent } else { (0.55, 0.57, 0.62) }, 1.0);
                    }
                    if look.words && !side {
                        words(cr, if i == 0 { "Files" } else { "Browser" }, ix + t * 0.7, py + t / 2.0, (t * 0.3).min(20.0), ink);
                    }
                    let (ux, uy) = if side { (bx + t - 5.0, iy + t * 0.1) } else { (ix + t * 0.1, by + t - 5.0) };
                    if side { cr.rectangle(ux, uy, 3.0, t * 0.36) } else { cr.rectangle(ux, uy, t * 0.36, 3.0) }
                    fill(cr, look.accent, 1.0);
                }
            }
            other => {
                if other == "launcher-button" {
                    // four squares, drawn: not every font has the sign
                    let side = (t * 0.2).min(14.0);
                    for (dx, dy) in [(-1.0, -1.0), (0.1, -1.0), (-1.0, 0.1), (0.1, 0.1)] {
                        cr.rectangle(mx + dx * side, my + dy * side, side * 0.9, side * 0.9);
                        fill(cr, ink, 0.9);
                    }
                    at += long + 10.0;
                    continue;
                }
                let text = match other {
                    "clock" => Some("10:30"),
                    "calendar" => Some("Tue 29 Dec"),
                    "system-monitor" => Some("CPU RAM"),
                    "search" => Some("Search"),
                    "window-title" => Some("A window"),
                    "media" => Some("Song  ||"),
                    "workspaces" => Some("1 2 3 4"),
                    _ => None,
                };
                match text {
                    Some(text) if !side || other == "clock" => {
                        let size = (t * 0.3).min(26.0);
                        cr.set_font_size(size);
                        let wide = cr.text_extents(text).map(|e| e.width()).unwrap_or(0.0);
                        words(cr, text, mx - wide / 2.0, my, size, ink);
                    }
                    _ => {
                        cr.arc(mx, my, (t * 0.14).min(9.0), 0.0, 2.0 * PI);
                        fill(cr, ink, 0.75);
                    }
                }
            }
        }
        at += long + 10.0;
    }
}

fn files() -> (String, String) {
    (native::zohara::shell_text().unwrap_or_default(), std::fs::read_to_string(native::zohara::compositor_file()).unwrap_or_default())
}

/// The drawing, which keeps itself up to date while it is on the screen.
pub fn widget(focus: Focus) -> gtk4::Widget {
    let area = gtk4::DrawingArea::new();
    area.set_hexpand(true);
    area.set_tooltip_text(Some("How the desktop looks with these settings"));

    type State = (Look, Option<gtk4::gdk_pixbuf::Pixbuf>);
    let load = |path: &str| (!path.is_empty()).then(|| gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(path, 640, 640, true).ok()).flatten();
    let (shell, compositor) = files();
    let first = look(&shell, &compositor);
    // a bar along the top or bottom is a strip: no empty room above and below it
    let strip = focus == Focus::Bar && first.edge != "left" && first.edge != "right";
    area.set_content_height(if strip { HEIGHT * 2 / 5 } else { HEIGHT });
    let picture = load(&first.wallpaper);
    let state: Rc<RefCell<State>> = Rc::new(RefCell::new((first, picture)));

    let shown = state.clone();
    area.set_draw_func(move |_, cr, width, height| {
        let state = shown.borrow();
        let (x, y, w, h) = region(&state.0, focus);
        let by = (f64::from(width) / w).min(f64::from(height) / h);
        cr.translate((f64::from(width) - w * by) / 2.0, (f64::from(height) - h * by) / 2.0);
        cr.scale(by, by);
        cr.translate(-x, -y);
        rounded(cr, x, y, w, h, 24.0);
        cr.clip();
        draw(cr, &state.0, state.1.as_ref(), focus);
        // an edge, so that the screen is told apart from the page
        rounded(cr, x, y, w, h, 24.0);
        cr.set_source_rgba(0.5, 0.52, 0.6, 0.6);
        cr.set_line_width(4.0);
        let _ = cr.stroke();
    });

    let weak = area.downgrade();
    glib::timeout_add_local(std::time::Duration::from_millis(400), move || {
        let Some(area) = weak.upgrade() else { return glib::ControlFlow::Break };
        if area.is_mapped() {
            let (shell, compositor) = files();
            let new = look(&shell, &compositor);
            if new != state.borrow().0 {
                let picture = if new.wallpaper == state.borrow().0.wallpaper { state.borrow().1.clone() } else { load(&new.wallpaper) };
                *state.borrow_mut() = (new, picture);
                area.queue_draw();
            }
        }
        glib::ControlFlow::Continue
    });
    area.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_is_drawn_as_the_desktop_builds_it() {
        let parts = ["separator", "launcher-button", "tasks", "spacer", "clock"].map(String::from);
        assert_eq!(in_middle(&parts), ["separator", "spacer", "launcher-button", "tasks", "spacer", "clock"]);
        let l = look("[taskbar]\ncentred = true\nicons = false\n[launcher]\nstyle = \"centred\"\n", "");
        assert!(l.centred && !l.icons);
        assert_eq!(l.menu.style, "centred");
    }

    #[test]
    fn empty_files_are_the_desktop_as_it_comes() {
        let look = look("", "");
        assert!(look.dark && !look.floating && !look.hidden && look.words && !look.buttons_left);
        assert_eq!((look.edge.as_str(), look.thickness), ("bottom", 48.0));
        assert_eq!(look.parts.len(), 4);
    }

    #[test]
    fn each_area_shows_its_own_part_of_the_screen() {
        let l = look("[[bar]]\nedge = \"bottom\"\n[ui.menu]\ncolumns = 6\n", "");
        assert_eq!(l.menu.columns, 6);
        assert!(l.menu.recommended);
        let (_, y, w, h) = region(&l, Focus::Bar);
        assert_eq!((y + h, w), (SCREEN.1, SCREEN.0), "the bar's part ends where the screen does");
        assert!(region(&l, Focus::Window).2 < SCREEN.0);
        assert_eq!(region(&l, Focus::Menu), (0.0, 0.0, SCREEN.0, SCREEN.1));
    }

    #[test]
    fn what_is_chosen_is_drawn() {
        let shell = "[look]\nmode = \"light\"\naccent = \"#ff0000\"\n[windows]\nbuttons = \"left\"\n[[bar]]\nedge = \"top\"\nsize = 900\nfloating = true\nvisibility = \"auto-hide\"\n[[bar.part]]\ntype = \"clock\"\n";
        let l = look(shell, "[appearance]\nwallpaper = \"/a.png\"\n");
        assert!(!l.dark && l.floating && l.hidden && l.buttons_left);
        assert_eq!(l.accent, (1.0, 0.0, 0.0));
        assert_eq!((l.edge.as_str(), l.thickness, l.wallpaper.as_str()), ("top", 128.0, "/a.png"), "a thickness out of range is held in it");
        assert_eq!(l.parts, ["clock"]);
    }

    #[test]
    fn a_broken_file_or_colour_is_not_a_crash() {
        assert_eq!(look("[[[", "=").edge, "bottom");
        assert_eq!(colour("#12"), colour("red"));
    }
}
