//! Xfce's settings, through `xfconf-query`: the daemon behind it tells the running parts of Xfce, so a change shows at once.

use super::Value;
use std::collections::{BTreeSet, HashMap};
use std::process::Command;

fn query(args: &[&str]) -> Result<String, String> {
    let out = Command::new("xfconf-query").args(args).env("LC_ALL", "C.UTF-8").output().map_err(|e| format!("xfconf-query could not be started ({e})"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().next().unwrap_or("Xfce did not take the change.").trim().to_string())
    }
}

/// The properties and values that `xfconf-query -lv` lists: the name, spaces, the value.
pub fn parse_list(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter(|l| l.starts_with('/'))
        .map(|l| match l.split_once(char::is_whitespace) {
            Some((name, value)) => (name.to_string(), value.trim_start().to_string()),
            None => (l.to_string(), String::new()),
        })
        .collect()
}

/// xfconf prints every type as plain text: `like` is a value of the type it has.
pub fn typed(text: &str, like: &Value) -> Option<Value> {
    Some(match like {
        Value::Bool(_) => Value::Bool(match text {
            "true" => true,
            "false" => false,
            _ => return None,
        }),
        Value::Int(_) => Value::Int(text.parse().ok()?),
        Value::Float(_) => Value::Float(text.replace(',', ".").parse().ok()?),
        Value::Text(_) => Value::Text(text.to_string()),
        Value::List(_) => return None,
    })
}

pub fn as_text(v: &Value) -> String {
    match v {
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Text(t) => t.clone(),
        Value::List(l) => l.join(","),
    }
}

/// A channel nothing was ever set in does not exist yet: that is an empty one.
pub fn channel(name: &str) -> HashMap<String, String> {
    query(&["-c", name, "-lv"]).map(|t| parse_list(&t)).unwrap_or_default()
}

#[derive(Default)]
pub struct Reader {
    there: Option<bool>,
    channels: HashMap<String, HashMap<String, String>>,
}

impl Reader {
    fn all(&mut self, name: &str) -> Option<&HashMap<String, String>> {
        // without the program (or its daemon) nothing can be changed either
        if !*self.there.get_or_insert_with(|| query(&["-l"]).is_ok()) {
            return None;
        }
        Some(self.channels.entry(name.to_string()).or_insert_with(|| channel(name)))
    }

    pub fn read(&mut self, name: &str, prop: &str, default: &Value) -> Option<Value> {
        let all = self.all(name)?;
        let value = |p: &str| all.get(p).and_then(|t| typed(t, default));
        let own = value(prop).unwrap_or_else(|| default.clone());
        Some(match screen_sleep(prop) {
            Some((sleep, usual)) => dark_after(value(sleep).unwrap_or(Value::Int(usual)), own),
            None => own,
        })
    }

    pub fn read_pictures(&mut self, what: &str, default: &Value) -> Option<Value> {
        let all = self.all("xfce4-desktop")?;
        let first = picture_places(all.keys().map(String::as_str), &[], 0, what).into_iter().find_map(|p| all.get(&p));
        Some(first.and_then(|t| typed(t, default)).unwrap_or_else(|| default.clone()))
    }
}

fn get(channel: &str, prop: &str) -> Option<String> {
    query(&["-c", channel, "-p", prop]).ok()
}

/// The screen goes dark in two steps: it sleeps, then it is off. One row stands for both, so the first is switched off as soon
/// as a time is chosen. The first step's property and the minutes it has while it is not set.
fn screen_sleep(prop: &str) -> Option<(&'static str, i64)> {
    match prop {
        "/xfce4-power-manager/dpms-on-ac-off" => Some(("/xfce4-power-manager/dpms-on-ac-sleep", 10)),
        "/xfce4-power-manager/dpms-on-battery-off" => Some(("/xfce4-power-manager/dpms-on-battery-sleep", 5)),
        _ => None,
    }
}

/// The step that comes first; 0 is never.
fn dark_after(sleep: Value, off: Value) -> Value {
    match (&sleep, &off) {
        (Value::Int(s), Value::Int(o)) if *s > 0 && (*o == 0 || s < o) => sleep,
        _ => off,
    }
}

pub fn save(channel: &str, prop: &str, ty: &str, value: &Value) -> Result<(), String> {
    if let Some((sleep, _)) = screen_sleep(prop) {
        query(&["-c", channel, "-p", sleep, "-n", "-t", ty, "-s", "0"])?;
    }
    // `-n` makes the property when it is not there; one that is there is changed
    query(&["-c", channel, "-p", prop, "-n", "-t", ty, "-s", &as_text(value)])?;
    match get(channel, prop).and_then(|t| typed(&t, value)) {
        Some(now) if now.same(value) => Ok(()),
        _ => Err("The change did not stay.".into()),
    }
}

pub fn remove(channel: &str, prop: &str) -> Result<(), String> {
    query(&["-c", channel, "-p", prop, "-r"]).map(|_| ())
}

// ── Wallpaper ──────────────────────────────────────────────────────────────

const BACKDROP: &str = "/backdrop/screen0/monitor";

/// Every place that has a wallpaper (`what`: `last-image`, `image-style`): the ones xfdesktop has made, and one for each
/// workspace of each connected screen, so a screen that was never set gets it too.
pub fn picture_places<'a>(known: impl Iterator<Item = &'a str>, screens: &[String], workspaces: usize, what: &str) -> Vec<String> {
    let mut out: BTreeSet<String> = known
        .filter_map(|p| p.strip_prefix(BACKDROP))
        .filter_map(|p| p.split_once("/workspace"))
        .filter_map(|(screen, rest)| Some(format!("{BACKDROP}{screen}/workspace{}/{what}", rest.split_once('/')?.0)))
        .collect();
    for s in screens {
        out.extend((0..workspaces).map(|w| format!("{BACKDROP}{s}/workspace{w}/{what}")));
    }
    out.into_iter().collect()
}

/// Connected outputs, by the names X gives them.
pub fn connected(xrandr: &str) -> Vec<String> {
    xrandr.lines().filter(|l| l.contains(" connected")).filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect()
}

pub fn save_pictures(what: &str, ty: &str, value: &Value) -> Result<(), String> {
    let known = channel("xfce4-desktop");
    let screens = Command::new("xrandr").arg("--query").output().map(|o| connected(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
    let workspaces = get("xfwm4", "/general/workspace_count").and_then(|t| t.parse().ok()).unwrap_or(4usize).clamp(1, 32);
    let places = picture_places(known.keys().map(String::as_str), &screens, workspaces, what);
    if places.is_empty() {
        return Err("Xfce's desktop has no screen to change yet.".into());
    }
    places.iter().try_for_each(|p| save("xfce4-desktop", p, ty, value))
}

// ── Mice and touchpads (Xfce keeps the settings of each by its name) ────────

#[derive(Debug, Clone, PartialEq)]
pub struct Pointer {
    pub name: String,
    pub touchpad: bool,
}

/// The name of a device in xfconf: letters, digits, `_` and `-`; a space becomes `_`, anything else is left out.
pub fn device_key(name: &str) -> String {
    name.chars()
        .filter_map(|c| match c {
            c if c.is_ascii_alphanumeric() || c == '_' || c == '-' => Some(c),
            ' ' => Some('_'),
            _ => None,
        })
        .collect()
}

/// Mice and touchpads in `/proc/bus/input/devices`. A touchpad says it has a finger tool button (`BTN_TOOL_FINGER`, bit 0x145)
/// and no direct touch (`INPUT_PROP_DIRECT`).
pub fn parse_pointers(text: &str) -> Vec<Pointer> {
    let mut out: Vec<Pointer> = Vec::new();
    for block in text.split("\n\n") {
        let field = |start: &str| block.lines().find_map(|l| l.strip_prefix(start)).map(str::trim);
        let Some(name) = field("N: Name=").map(|n| n.trim_matches('"').to_string()) else { continue };
        if !field("H: Handlers=").is_some_and(|h| h.split_whitespace().any(|w| w.starts_with("mouse"))) {
            continue;
        }
        let direct = field("B: PROP=").and_then(|p| u64::from_str_radix(p, 16).ok()).is_some_and(|p| p & 2 != 0);
        if direct || field("S: Sysfs=").is_some_and(|s| s.starts_with("/devices/virtual/")) {
            continue;
        }
        let p = Pointer { touchpad: field("B: KEY=").is_some_and(|k| has_bit(k, 0x145)), name };
        if !device_key(&p.name).is_empty() && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// The kernel's bit lists: hexadecimal words of 64 bits, the highest first.
fn has_bit(words: &str, bit: usize) -> bool {
    words
        .split_whitespace()
        .rev()
        .nth(bit / 64)
        .and_then(|w| u64::from_str_radix(w, 16).ok())
        .is_some_and(|w| w >> (bit % 64) & 1 == 1)
}

pub fn pointers() -> Vec<Pointer> {
    parse_pointers(&std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default())
}

// ── Keyboard layouts ───────────────────────────────────────────────────────

const KEYBOARD: &str = "keyboard-layout";

pub fn layouts() -> Option<Vec<(String, String)>> {
    let mut r = Reader::default();
    let mut text = |p: &str| r.read(KEYBOARD, p, &Value::from("")).and_then(|v| v.text().map(str::to_string));
    Some(super::keys::join_layouts(&text("/Default/XkbLayout")?, &text("/Default/XkbVariant")?))
}

pub fn save_layouts(layouts: &[(String, String)]) -> Result<(), String> {
    let (codes, variants) = super::keys::split_layouts(layouts);
    save(KEYBOARD, "/Default/XkbLayout", "string", &Value::Text(codes))?;
    save(KEYBOARD, "/Default/XkbVariant", "string", &Value::Text(variants))?;
    // "true" means the system's own layout is used and these are not
    save(KEYBOARD, "/Default/XkbDisable", "bool", &Value::Bool(layouts.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read_with_spaces_in_the_values() {
        let text = "Channel \"xsettings\" contains:\n/Gtk/FontName          Sans 10\n/Net/ThemeName         Adwaita-dark\n/Gtk/KeyThemeName      \n";
        let all = parse_list(text);
        assert_eq!(all["/Gtk/FontName"], "Sans 10");
        assert_eq!(all["/Net/ThemeName"], "Adwaita-dark");
        assert_eq!(all["/Gtk/KeyThemeName"], "");
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn text_becomes_the_type_of_the_row() {
        assert_eq!(typed("true", &true.into()), Some(Value::Bool(true)));
        assert_eq!(typed("yes", &true.into()), None);
        assert_eq!(typed("15", &0i64.into()), Some(Value::Int(15)));
        assert_eq!(typed("0,85", &1.0.into()), Some(Value::Float(0.85)), "a comma in some languages");
        assert_eq!(typed("15", &"".into()), Some(Value::from("15")));
    }

    #[test]
    fn a_wallpaper_goes_to_every_screen_and_workspace() {
        let known = [
            "/backdrop/screen0/monitoreDP-1/workspace0/last-image",
            "/backdrop/screen0/monitoreDP-1/workspace1/color-style",
            "/backdrop/screen0/xinerama-stretch",
            "/desktop-icons/style",
        ];
        let p = picture_places(known.into_iter(), &["HDMI-1".into()], 2, "last-image");
        assert_eq!(
            p,
            [
                "/backdrop/screen0/monitorHDMI-1/workspace0/last-image",
                "/backdrop/screen0/monitorHDMI-1/workspace1/last-image",
                "/backdrop/screen0/monitoreDP-1/workspace0/last-image",
                "/backdrop/screen0/monitoreDP-1/workspace1/last-image",
            ]
        );
        assert!(picture_places([].into_iter(), &[], 4, "last-image").is_empty());
        assert_eq!(connected("Screen 0: minimum\neDP-1 connected primary 1920x1080+0+0\nHDMI-1 disconnected\nDP-2 connected\n"), ["eDP-1", "DP-2"]);
    }

    #[test]
    fn the_screen_is_dark_from_the_first_step_on() {
        let after = |s: i64, o: i64| dark_after(s.into(), o.into());
        assert_eq!(after(10, 15), Value::Int(10));
        assert_eq!(after(10, 0), Value::Int(10), "off never, but asleep after ten");
        assert_eq!(after(0, 15), Value::Int(15));
        assert_eq!(after(0, 0), Value::Int(0));
    }

    const DEVICES: &str = "I: Bus=0011 Vendor=0001\nN: Name=\"AT Translated Set 2 keyboard\"\nS: Sysfs=/devices/platform/i8042/serio0/input/input3\nH: Handlers=sysrq kbd event3\nB: PROP=0\nB: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe\n\nI: Bus=0018\nN: Name=\"ELAN0501:00 04F3:3060 Touchpad\"\nS: Sysfs=/devices/pci0000:00/0000:00:15.1/i2c/input/input12\nH: Handlers=mouse1 event7\nB: PROP=5\nB: KEY=e520 10000 0 0 0 0\n\nI: Bus=0003\nN: Name=\"Logitech USB Receiver\"\nS: Sysfs=/devices/pci0000:00/usb1/input/input20\nH: Handlers=mouse0 event9\nB: PROP=0\nB: KEY=ffff0000 0 0 0 0\n\nI: Bus=0000\nN: Name=\"ydotoold virtual device\"\nS: Sysfs=/devices/virtual/input/input30\nH: Handlers=mouse2 event10\nB: KEY=ffff0000 0 0 0 0\n";

    #[test]
    fn mice_and_touchpads_are_told_apart() {
        let p = parse_pointers(DEVICES);
        assert_eq!(p.len(), 2, "{p:?}");
        assert_eq!(p[0], Pointer { name: "ELAN0501:00 04F3:3060 Touchpad".into(), touchpad: true });
        assert_eq!(p[1], Pointer { name: "Logitech USB Receiver".into(), touchpad: false });
        assert!(parse_pointers("").is_empty());
    }

    #[test]
    fn device_names_are_written_as_xfce_does() {
        assert_eq!(device_key("ELAN0501:00 04F3:3060 Touchpad"), "ELAN050100_04F33060_Touchpad");
        assert_eq!(device_key("Mouse (x) é"), "Mouse_x_");
    }
}
