//! The screens of the desktops that are not Plasma: how each is shown now, and changing it the way that desktop keeps it.
//!
//! * Cinnamon: its window manager answers over D-Bus (`muffin`). It asks "keep these settings?" by itself.
//! * Xfce: `xrandr` changes the screen at once; what is there then is written to Xfce's `displays` channel, which it shows again
//!   at the next sign-in.
//! * Zohara: `[screens."NAME"]` in `compositor.toml`. The modes come from the kernel, which names the sizes and no rates.

use super::{muffin, toml_file, toml_file::Change as Edit, xfce, zohara, Value};
use crate::backend::desktop_env::Desktop;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Screen {
    /// The connector: `eDP-1`.
    pub name: String,
    pub model: Option<String>,
    pub enabled: bool,
    pub primary: bool,
    /// Width, height, hertz (0: not known). The largest first.
    pub modes: Vec<(i64, i64, f64)>,
    pub current: usize,
    /// The sizes text and windows can be shown at. Empty: not a setting of one screen on this desktop.
    pub scales: Vec<f64>,
    pub scale: f64,
    /// Quarter turns to the left.
    pub rotation: u32,
    /// Where it stands on the desktop.
    pub place: (i64, i64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Mode(i64, i64, f64),
    Scale(f64),
    Rotation(u32),
    Enabled(bool),
    Primary,
}

impl Screen {
    /// Its size on the desktop. `scaled`: the desktop counts in points, not in pixels.
    pub fn size(&self, scaled: bool) -> (i64, i64) {
        let Some(&(w, h, _)) = self.modes.get(self.current) else { return (0, 0) };
        let by = if scaled && self.scale > 0.0 { self.scale } else { 1.0 };
        let (w, h) = ((w as f64 / by).round() as i64, (h as f64 / by).round() as i64);
        if self.rotation % 2 == 1 { (h, w) } else { (w, h) }
    }
}

/// Whether the desktop puts its own "keep these settings?" on the screen.
pub fn asks_itself(desktop: Desktop) -> bool {
    desktop == Desktop::Cinnamon
}

/// Which of the settings a desktop has for one screen.
pub fn has_primary(desktop: Desktop) -> bool {
    matches!(desktop, Desktop::Cinnamon | Desktop::Xfce)
}

pub fn load(desktop: Desktop) -> Result<Vec<Screen>, String> {
    match desktop {
        Desktop::Plasma => Err("Plasma's screens are read elsewhere.".into()),
        Desktop::Cinnamon => muffin::load().map(|s| s.screens),
        Desktop::Xfce => xrandr(&["--query"]).map(|t| parse_xrandr(&t)),
        Desktop::Zohara => Ok(zohara_screens(Path::new("/sys/class/drm"), &zohara::compositor_text())),
    }
}

pub fn apply(desktop: Desktop, name: &str, change: &Change) -> Result<(), String> {
    match desktop {
        Desktop::Plasma => Err("Plasma's screens are changed elsewhere.".into()),
        Desktop::Cinnamon => muffin::apply(|screens, scaled| with_change(screens, name, change, scaled)),
        Desktop::Xfce => {
            let new = with_change(&load(desktop)?, name, change, false)?;
            show_xfce(&new)
        }
        Desktop::Zohara => zohara::change_with(|text| {
            let table = ["screens", name];
            let edit = |key, value: Value| toml_file::edit(text, &[Edit::new(&table, key, Some(&value))]);
            match change {
                Change::Mode(w, h, hz) if *hz > 0.0 => edit("mode", Value::Text(format!("{w}x{h}@{hz}"))),
                Change::Mode(w, h, _) => edit("mode", Value::Text(format!("{w}x{h}"))),
                Change::Scale(s) => edit("scale", Value::Float(*s)),
                Change::Rotation(r) => edit("rotate", Value::Int((*r as i64 % 4) * 90)),
                Change::Enabled(on) => edit("enabled", Value::Bool(*on)),
                Change::Primary => Err("Zohara's desktop has no main screen: the bars are on every one.".into()),
            }
        }),
    }
}

/// Where each screen stands, after they were moved by hand.
pub fn arrange(desktop: Desktop, places: &[(String, i64, i64)]) -> Result<(), String> {
    let moved = |screens: &[Screen]| -> Vec<Screen> {
        screens
            .iter()
            .cloned()
            .map(|mut s| {
                if let Some((_, x, y)) = places.iter().find(|(n, ..)| *n == s.name) {
                    s.place = (*x, *y);
                }
                s
            })
            .collect()
    };
    match desktop {
        Desktop::Plasma => Err("Plasma's screens are changed elsewhere.".into()),
        Desktop::Cinnamon => muffin::apply(|screens, _| Ok(moved(screens))),
        Desktop::Xfce => show_xfce(&moved(&load(desktop)?)),
        Desktop::Zohara => zohara::change_with(|text| {
            places.iter().try_fold(text.to_string(), |text, (name, x, y)| toml_file::edit(&text, &[Edit::numbers(&["screens", name.as_str()], "position", &[*x, *y])]))
        }),
    }
}

/// The screens with one change made, and the others moved so that none lies over another and no gap is left.
pub fn with_change(screens: &[Screen], name: &str, change: &Change, scaled: bool) -> Result<Vec<Screen>, String> {
    let mut new = screens.to_vec();
    let at = new.iter().position(|s| s.name == name).ok_or("That screen is no longer there.")?;
    let size = |s: &Screen| if s.enabled { s.size(scaled) } else { (0, 0) };
    let (old_size, old_place) = (size(&new[at]), new[at].place);
    match change {
        Change::Mode(w, h, hz) => {
            new[at].current = new[at]
                .modes
                .iter()
                .position(|m| (m.0, m.1) == (*w, *h) && (m.2 - hz).abs() < 0.02)
                .ok_or("The screen does not have that resolution any more.")?
        }
        Change::Scale(s) => new[at].scale = *s,
        Change::Rotation(r) => new[at].rotation = r % 4,
        Change::Primary => {
            for (i, s) in new.iter_mut().enumerate() {
                s.primary = i == at;
            }
        }
        Change::Enabled(false) => {
            if new.iter().filter(|s| s.enabled).count() < 2 {
                return Err("This is the only screen that is on.".into());
            }
            new[at].enabled = false;
            if std::mem::take(&mut new[at].primary) {
                if let Some(s) = new.iter_mut().find(|s| s.enabled) {
                    s.primary = true;
                }
            }
        }
        Change::Enabled(true) => {
            // to the right of the others
            let right = new.iter().filter(|s| s.enabled).map(|s| s.place.0 + s.size(scaled).0).max().unwrap_or(0);
            new[at].enabled = true;
            new[at].place = (right, 0);
            return Ok(new);
        }
    }
    let new_size = size(&new[at]);
    let (dx, dy) = (new_size.0 - old_size.0, new_size.1 - old_size.1);
    for (i, s) in new.iter_mut().enumerate().filter(|(_, s)| s.enabled) {
        if i != at && s.place.0 >= old_place.0 + old_size.0 {
            s.place.0 += dx;
        } else if i != at && s.place.1 >= old_place.1 + old_size.1 {
            s.place.1 += dy;
        }
    }
    let left = new.iter().filter(|s| s.enabled).map(|s| s.place.0).min().unwrap_or(0);
    let top = new.iter().filter(|s| s.enabled).map(|s| s.place.1).min().unwrap_or(0);
    for s in &mut new {
        s.place = (s.place.0 - left, s.place.1 - top);
    }
    Ok(new)
}

// ── Xfce ───────────────────────────────────────────────────────────────────

const TURNS: [&str; 4] = ["normal", "left", "inverted", "right"];

fn xrandr<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> Result<String, String> {
    let out = Command::new("xrandr").args(args).env("LC_ALL", "C").output().map_err(|e| format!("xrandr could not be started ({e})."))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).to_string());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err.lines().next().unwrap_or("The screen refused it.").trim().to_string())
}

/// `eDP-1 connected primary 1920x1080+0+0 left (normal left ...) 344mm x 194mm`, then a line for each size with its rates:
/// `   1920x1080     60.00*+  48.00`.
pub fn parse_xrandr(text: &str) -> Vec<Screen> {
    let mut out: Vec<Screen> = Vec::new();
    let mut reading = false;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if !line.starts_with(' ') {
            let name = words.next().unwrap_or("");
            reading = words.next() == Some("connected");
            if !reading {
                continue;
            }
            let before: Vec<&str> = words.take_while(|w| !w.starts_with('(')).collect();
            let place = before.iter().find_map(|w| geometry(w));
            out.push(Screen {
                name: name.to_string(),
                enabled: place.is_some(),
                primary: before.contains(&"primary"),
                scale: 1.0,
                rotation: before.iter().find_map(|w| TURNS.iter().position(|t| t == w)).unwrap_or(0) as u32,
                place: place.unwrap_or((0, 0)),
                ..Default::default()
            });
            continue;
        }
        let (Some(screen), true) = (out.last_mut(), reading) else { continue };
        // `1920x1080i` (interlaced) sizes need more than a size and a rate to be asked for
        let Some((w, h)) = words.next().and_then(|w| w.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) else { continue };
        for word in line.split_whitespace().skip(1) {
            let Ok(hz) = word.trim_end_matches(['*', '+']).parse::<f64>() else { continue };
            if word.contains('*') {
                screen.current = screen.modes.len();
            }
            if screen.modes.contains(&(w, h, hz)) && !word.contains('*') {
                continue;
            }
            screen.modes.push((w, h, hz));
        }
    }
    out
}

/// `1920x1080+1366+0`
fn geometry(word: &str) -> Option<(i64, i64)> {
    let (size, rest) = word.split_once('+')?;
    let (x, y) = rest.split_once('+')?;
    size.split_once('x')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

/// One command for all screens, so they change together.
pub fn xrandr_args(screens: &[Screen]) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    for s in screens {
        args.extend(["--output".into(), s.name.clone()]);
        let Some(&(w, h, hz)) = s.modes.get(s.current).filter(|_| s.enabled) else {
            args.push("--off".into());
            continue;
        };
        args.extend(["--mode".into(), format!("{w}x{h}")]);
        if hz > 0.0 {
            args.extend(["--rate".into(), format!("{hz}")]);
        }
        args.extend(["--pos".into(), format!("{}x{}", s.place.0, s.place.1), "--rotate".into(), TURNS[s.rotation as usize % 4].into()]);
        if s.primary {
            args.push("--primary".into());
        }
    }
    args
}

/// What Xfce keeps of a screen: the property under `/Default/NAME`, its type and value.
pub fn xfce_properties(s: &Screen) -> Vec<(&'static str, &'static str, Value)> {
    let mut out = vec![("Active", "bool", Value::Bool(s.enabled))];
    let Some(&(w, h, hz)) = s.modes.get(s.current).filter(|_| s.enabled) else { return out };
    out.extend([
        ("Resolution", "string", Value::Text(format!("{w}x{h}"))),
        ("RefreshRate", "double", Value::Float(hz)),
        ("Rotation", "int", Value::Int(s.rotation as i64 % 4 * 90)),
        ("Reflection", "string", Value::from("0")),
        ("Primary", "bool", Value::Bool(s.primary)),
        ("Position/X", "int", Value::Int(s.place.0)),
        ("Position/Y", "int", Value::Int(s.place.1)),
    ]);
    out
}

fn show_xfce(screens: &[Screen]) -> Result<(), String> {
    xrandr(&xrandr_args(screens))?;
    for s in screens {
        for (prop, ty, value) in xfce_properties(s) {
            xfce::save("displays", &format!("/Default/{}/{prop}", s.name), ty, &value).map_err(|e| format!("It is changed, but Xfce will not remember it: {e}"))?;
        }
    }
    // the set of screens used at sign-in; another one may have been chosen before
    xfce::save("displays", "/ActiveProfile", "string", &Value::from("Default"))
}

// ── Zohara ─────────────────────────────────────────────────────────────────

/// Its compositor takes 1 to 3 in quarters.
pub const QUARTERS: [f64; 9] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0];

/// Screens that are plugged in, as the kernel lists them (`card1-HDMI-A-1`), with what the settings file asks of them.
pub fn zohara_screens(drm: &Path, settings: &str) -> Vec<Screen> {
    let mut out: Vec<Screen> = Vec::new();
    for entry in std::fs::read_dir(drm).into_iter().flatten().flatten() {
        let file = entry.file_name().to_string_lossy().to_string();
        let Some((_, name)) = file.split_once('-') else { continue };
        let read = |f: &str| std::fs::read_to_string(entry.path().join(f)).unwrap_or_default();
        if read("status").trim() != "connected" || out.iter().any(|s| s.name == name) {
            continue;
        }
        let mut modes: Vec<(i64, i64, f64)> = Vec::new();
        for m in read("modes").lines().filter_map(|m| m.trim().split_once('x')).filter_map(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?, 0.0))) {
            if !modes.contains(&m) {
                modes.push(m);
            }
        }
        let get = |key: &str| toml_file::read_at(settings, &["screens", name], key);
        let mode = get("mode").and_then(|v| v.text().and_then(parse_mode));
        // a mode with a rate that was asked for stays in the list as it is
        if let Some(m) = mode.filter(|m| !modes.contains(m)) {
            modes.push(m);
        }
        let numbers: Option<Vec<i64>> = match get("position") {
            Some(Value::List(l)) => l.iter().map(|n| n.parse().ok()).collect(),
            _ => None,
        };
        out.push(Screen {
            name: name.to_string(),
            enabled: get("enabled") != Some(Value::Bool(false)),
            current: mode.and_then(|m| modes.iter().position(|x| *x == m)).unwrap_or(0),
            scale: get("scale").or_else(|| toml_file::read(settings, "display", "scale")).and_then(|v| v.number()).unwrap_or(1.0),
            scales: QUARTERS.to_vec(),
            rotation: get("rotate").and_then(|v| v.number()).unwrap_or(0.0) as u32 / 90 % 4,
            place: match numbers.as_deref() {
                Some([x, y]) => (*x, *y),
                _ => (0, 0),
            },
            modes,
            ..Default::default()
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// `1920x1080@60` or `1920x1080`
fn parse_mode(text: &str) -> Option<(i64, i64, f64)> {
    let (size, hz) = text.split_once('@').unwrap_or((text, "0"));
    let (w, h) = size.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?, hz.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XRANDR: &str = "Screen 0: minimum 320 x 200, current 3286 x 1080, maximum 16384 x 16384\n\
eDP-1 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 344mm x 194mm\n   1920x1080    144.03*+  60.01  \n   1280x720      60.00  \n\
HDMI-1 connected 768x1366+1920+0 left (normal left inverted right x axis y axis) 410mm x 230mm\n   1366x768      59.79*+\n   1920x1080i    60.00\n\
DP-1 disconnected (normal left inverted right x axis y axis)\n   800x600       60.00\n\
DP-2 connected (normal left inverted right x axis y axis)\n   1280x1024     60.02 +\n";

    fn two() -> Vec<Screen> {
        parse_xrandr(XRANDR)
    }

    #[test]
    fn screens_are_read_from_xrandr() {
        let s = two();
        assert_eq!(s.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["eDP-1", "HDMI-1", "DP-2"]);
        assert!(s[0].primary && s[0].enabled && s[1].enabled && !s[2].enabled);
        assert_eq!((s[0].modes.len(), s[0].modes[s[0].current]), (3, (1920, 1080, 144.03)));
        assert_eq!((s[1].rotation, s[1].place, s[1].modes.len()), (1, (1920, 0), 1));
        assert_eq!(s[1].size(false), (768, 1366));
    }

    #[test]
    fn the_other_screens_move_with_a_change_of_size() {
        let s = with_change(&two(), "eDP-1", &Change::Mode(1280, 720, 60.0), false).unwrap();
        assert_eq!(s[1].place, (1280, 0));
        let s = with_change(&two(), "eDP-1", &Change::Rotation(1), false).unwrap();
        assert_eq!(s[1].place, (1080, 0));
        let s = with_change(&two(), "eDP-1", &Change::Scale(2.0), true).unwrap();
        assert_eq!(s[1].place, (960, 0));
        assert!(with_change(&two(), "eDP-1", &Change::Mode(1, 1, 1.0), false).is_err());
        assert!(with_change(&two(), "DP-9", &Change::Primary, false).is_err());
    }

    #[test]
    fn a_screen_goes_off_and_on_and_the_last_one_stays() {
        let s = with_change(&two(), "eDP-1", &Change::Enabled(false), false).unwrap();
        assert!(!s[0].enabled && s[1].primary);
        assert_eq!(s[1].place, (0, 0), "no gap is left");
        assert!(with_change(&s, "HDMI-1", &Change::Enabled(false), false).is_err());
        let s = with_change(&two(), "DP-2", &Change::Enabled(true), false).unwrap();
        assert_eq!(s[2].place, (1920 + 768, 0));
    }

    #[test]
    fn xrandr_is_told_about_all_screens_at_once() {
        let args = xrandr_args(&two()).join(" ");
        assert_eq!(
            args,
            "--output eDP-1 --mode 1920x1080 --rate 144.03 --pos 0x0 --rotate normal --primary \
             --output HDMI-1 --mode 1366x768 --rate 59.79 --pos 1920x0 --rotate left --output DP-2 --off"
        );
    }

    #[test]
    fn xfce_gets_what_its_own_program_would_write() {
        let s = two();
        let p = xfce_properties(&s[1]);
        assert!(p.contains(&("Resolution", "string", "1366x768".into())) && p.contains(&("Rotation", "int", 90i64.into())));
        assert!(p.contains(&("Position/X", "int", 1920i64.into())));
        assert_eq!(xfce_properties(&s[2]), [("Active", "bool", false.into())]);
    }

    #[test]
    fn modes_are_read_as_the_compositor_writes_them() {
        assert_eq!(parse_mode("1920x1080@59.94"), Some((1920, 1080, 59.94)));
        assert_eq!(parse_mode("1920x1080"), Some((1920, 1080, 0.0)));
        assert_eq!(parse_mode("big"), None);
    }
}
