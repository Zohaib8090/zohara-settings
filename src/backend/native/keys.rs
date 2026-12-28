//! Shortcuts and keyboard layouts, in the spelling each desktop uses: `<Super><Shift>l` in Cinnamon and Xfce, `Super+Shift+l`
//! in Zohara's own.

use super::{cinnamon, toml_file, xfce, zohara, Value};
use crate::backend::desktop_env::Desktop;

/// A key with the ones held with it. `key` is its X name: `l`, `Left`, `XF86AudioPlay`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
    pub key: String,
}

impl Chord {
    fn hold(&mut self, name: &str) -> bool {
        match name.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "primary" | "ctl" => self.ctrl = true,
            "alt" | "mod1" => self.alt = true,
            "shift" | "shft" => self.shift = true,
            "super" | "mod4" | "meta" | "win" => self.logo = true,
            _ => return false,
        }
        true
    }

    /// `<Super><Shift>l`
    pub fn from_gtk(text: &str) -> Option<Self> {
        let mut c = Chord::default();
        let mut rest = text.trim();
        while let Some(r) = rest.strip_prefix('<') {
            let (name, r) = r.split_once('>')?;
            if !c.hold(name) {
                return None;
            }
            rest = r;
        }
        c.key = rest.to_string();
        (!rest.is_empty()).then_some(c)
    }

    pub fn to_gtk(&self) -> String {
        let mut out = String::new();
        for (held, name) in [(self.logo, "<Super>"), (self.ctrl, "<Primary>"), (self.alt, "<Alt>"), (self.shift, "<Shift>")] {
            if held {
                out.push_str(name);
            }
        }
        out + &self.key
    }

    /// `Super+Shift+l`
    pub fn from_plus(text: &str) -> Option<Self> {
        let mut c = Chord::default();
        let mut parts = text.split('+').map(str::trim).peekable();
        while let Some(p) = parts.next() {
            if parts.peek().is_none() {
                c.key = p.to_string();
            } else if !c.hold(p) {
                return None;
            }
        }
        (!c.key.is_empty()).then_some(c)
    }

    pub fn to_plus(&self) -> String {
        let mut words: Vec<&str> = [(self.logo, "Super"), (self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")]
            .into_iter()
            .filter(|(h, _)| *h)
            .map(|(_, n)| n)
            .collect();
        words.push(&self.key);
        words.join("+")
    }

    /// For people: "Super + Shift + L", as Zohara's own list of shortcuts words them.
    pub fn words(&self) -> String {
        Chord { key: key_name(&self.key), ..self.clone() }.to_plus().replace('+', " + ")
    }

    fn same(&self, other: &Chord) -> bool {
        (self.ctrl, self.alt, self.shift, self.logo) == (other.ctrl, other.alt, other.shift, other.logo) && self.key.eq_ignore_ascii_case(&other.key)
    }

    /// A key that types something, held with nothing that programs leave alone, would never type again.
    pub fn usable(&self) -> bool {
        self.ctrl || self.alt || self.logo || self.key.starts_with("XF86") || self.key == "Print" || is_function_key(&self.key)
    }

    /// The media keys of a keyboard, which stay when a person chooses another key.
    fn media(&self) -> bool {
        self.key.starts_with("XF86")
    }
}

/// A key's name as it stands on a keyboard.
fn key_name(name: &str) -> String {
    let known = match name {
        "Return" => "Enter",
        "BackSpace" => "Backspace",
        "Escape" => "Esc",
        "Prior" | "Page_Up" => "Page Up",
        "Next" | "Page_Down" => "Page Down",
        "Print" => "Print Screen",
        "space" => "Space",
        "grave" => "`",
        "minus" => "-",
        "equal" => "=",
        "plus" => "Plus",
        "period" => ".",
        "comma" => ",",
        "slash" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "apostrophe" => "'",
        "bracketleft" => "[",
        "bracketright" => "]",
        "XF86AudioPlay" => "Play key",
        "XF86AudioNext" => "Next key",
        "XF86AudioPrev" => "Previous key",
        "XF86AudioStop" => "Stop key",
        _ => {
            return match name.strip_prefix("XF86") {
                Some(rest) => format!("{rest} key"),
                None if name.chars().count() == 1 => name.to_uppercase(),
                None => name.replace('_', " "),
            }
        }
    };
    known.to_string()
}

/// The two overviews had other names before Cinnamon gave them their own.
fn older_name(key: &str) -> Option<&'static str> {
    match key {
        "toggle-window-selection" => Some("switch-to-workspace-down"),
        "toggle-workspace-selection" => Some("switch-to-workspace-up"),
        _ => None,
    }
}

/// The key under the name that the Cinnamon installed here has for it.
fn name_here<'a>(schema: &str, key: &'a str) -> &'a str {
    match older_name(key) {
        Some(old) if cinnamon::get(schema, key).is_none() => old,
        _ => key,
    }
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=35).contains(&n)))
}

/// Something a shortcut does: what a person reads, and the desktop's name for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub group: &'static str,
    pub title: &'static str,
    pub id: Id,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Id {
    Gs { schema: &'static str, key: &'static str },
    /// `kind`: `/xfwm4` (a window action) or `/commands` (a command line).
    Xf { kind: &'static str, action: &'static str },
    /// The name in `[shortcuts]`, and the words the compositor lists it with.
    Zohara { name: &'static str, words: &'static str },
}

const WM: &str = "org.cinnamon.desktop.keybindings.wm";
const MEDIA: &str = "org.cinnamon.desktop.keybindings.media-keys";
const LAYOUTS: &str = "xfce4-keyboard-shortcuts";

pub fn actions(desktop: Desktop) -> Vec<Action> {
    let gs = |group, title, schema, key| Action { group, title, id: Id::Gs { schema, key } };
    let wm = |title, action| Action { group: "Windows", title, id: Id::Xf { kind: "/xfwm4", action } };
    let zo = |group, title, name, words| Action { group, title, id: Id::Zohara { name, words } };
    match desktop {
        Desktop::Plasma => Vec::new(),
        Desktop::Cinnamon => vec![
            gs("Programs", "Terminal", MEDIA, "terminal"),
            gs("Programs", "Home folder", MEDIA, "home"),
            gs("Programs", "Web browser", MEDIA, "www"),
            gs("Programs", "Run a command", WM, "panel-run-dialog"),
            gs("Desktop", "Show the desktop", WM, "show-desktop"),
            gs("Desktop", "Lock the screen", MEDIA, "screensaver"),
            gs("Desktop", "Log out", MEDIA, "logout"),
            gs("Desktop", "Window overview", WM, "toggle-window-selection"),
            gs("Desktop", "Workspace overview", WM, "toggle-workspace-selection"),
            gs("Desktop", "Workspace on the left", WM, "switch-to-workspace-left"),
            gs("Desktop", "Workspace on the right", WM, "switch-to-workspace-right"),
            gs("Windows", "Next window", WM, "switch-windows"),
            gs("Windows", "Close window", WM, "close"),
            gs("Windows", "Maximize, or back", WM, "toggle-maximized"),
            gs("Windows", "Minimize", WM, "minimize"),
            gs("Windows", "Full screen", WM, "toggle-fullscreen"),
            gs("Windows", "Left half of the screen", WM, "push-tile-left"),
            gs("Windows", "Right half of the screen", WM, "push-tile-right"),
            gs("Windows", "Move window to the workspace on the left", WM, "move-to-workspace-left"),
            gs("Windows", "Move window to the workspace on the right", WM, "move-to-workspace-right"),
            gs("Screenshots", "Picture of the screen", MEDIA, "screenshot"),
            gs("Screenshots", "Picture of a part", MEDIA, "area-screenshot"),
            gs("Screenshots", "Picture of the window", MEDIA, "window-screenshot"),
            gs("Typing", "Next keyboard layout", WM, "switch-input-source"),
        ],
        Desktop::Xfce => {
            let cmd = |group, title, action| Action { group, title, id: Id::Xf { kind: "/commands", action } };
            vec![
                cmd("Programs", "Run a command", "xfce4-appfinder --collapsed"),
                cmd("Programs", "Find a program", "xfce4-appfinder"),
                cmd("Programs", "Terminal", "exo-open --launch TerminalEmulator"),
                cmd("Programs", "Home folder", "thunar"),
                cmd("Desktop", "Lock the screen", "xflock4"),
                cmd("Desktop", "Log out", "xfce4-session-logout"),
                wm("Show the desktop", "show_desktop_key"),
                wm("Next window", "cycle_windows_key"),
                wm("Close window", "close_window_key"),
                wm("Maximize, or back", "maximize_window_key"),
                wm("Minimize", "hide_window_key"),
                wm("Full screen", "fullscreen_key"),
                wm("Left half of the screen", "tile_left_key"),
                wm("Right half of the screen", "tile_right_key"),
                wm("Window menu", "popup_menu_key"),
                wm("Workspace on the left", "left_workspace_key"),
                wm("Workspace on the right", "right_workspace_key"),
            ]
        }
        Desktop::Zohara => vec![
            zo("Programs", "Terminal", "terminal", "Terminal"),
            zo("Programs", "Home folder", "files", "Files"),
            zo("Programs", "Run a command", "run", "Run a command"),
            zo("Desktop", "Start menu (also Super alone)", "start-menu", "Start menu (also Super alone)"),
            zo("Desktop", "Keyboard on the taskbar's programs", "taskbar-keys", "Keyboard on the taskbar's programs"),
            zo("Desktop", "Keyboard on the taskbar's status end", "tray-keys", "Keyboard on the taskbar's status end"),
            zo("Desktop", "Window overview", "overview", "Overview of the windows"),
            zo("Desktop", "Show the desktop", "show-desktop", "Show the desktop, or bring the windows back"),
            zo("Desktop", "Quick settings", "quick-settings", "Quick settings"),
            zo("Desktop", "Notifications", "notifications", "Notifications"),
            zo("Desktop", "Clipboard history", "clipboard", "Clipboard history"),
            zo("Desktop", "Emoji", "emoji", "Emoji"),
            zo("Desktop", "Displays", "displays", "Displays"),
            zo("Desktop", "Change the wallpaper", "wallpaper", "Change the wallpaper"),
            zo("Desktop", "Power menu", "power-menu", "Power menu"),
            zo("Desktop", "Lock the screen", "lock", "Lock the screen"),
            zo("Desktop", "List of the shortcuts", "shortcuts", "This list"),
            zo("Windows", "Next window", "next-window", "Next window"),
            zo("Windows", "Next window of the same program", "next-program-window", "Next window of the same program"),
            zo("Windows", "Window switcher that stays open", "sticky-switcher", "Window switcher that stays open"),
            zo("Windows", "Close window", "close", "Close"),
            zo("Windows", "Pick a window and force it to close", "force-close", "Pick a window and force it to close"),
            zo("Windows", "Maximize, or back", "maximise", "Maximise, or back"),
            zo("Windows", "Minimize", "minimise", "Minimise"),
            zo("Windows", "Smaller: from full screen, maximised or half", "lower", "Smaller: from full screen, maximised or half"),
            zo("Windows", "Full screen", "fullscreen", "Full screen"),
            zo("Windows", "Left half of the screen", "snap-left", "Left half"),
            zo("Windows", "Right half of the screen", "snap-right", "Right half"),
            zo("Windows", "Snap layouts", "snap-layouts", "Snap layouts"),
            zo("Windows", "Full height, or back", "maximise-vertical", "Full height, or back"),
            zo("Windows", "Full width, or back", "maximise-horizontal", "Full width, or back"),
            zo("Windows", "Window menu", "window-menu", "Window menu"),
            zo("Windows", "Move with the arrow keys", "move-window", "Move with the arrow keys"),
            zo("Windows", "Resize with the arrow keys", "resize-window", "Resize with the arrow keys"),
            zo("Windows", "Keep above the others", "keep-above", "Keep above the others"),
            zo("Windows", "Keep below the others", "keep-below", "Keep below the others"),
            zo("Windows", "Show on every desktop", "all-desktops", "Show on every desktop"),
            zo("Windows", "To the screen on the left", "screen-left", "To the screen on the left"),
            zo("Windows", "To the screen on the right", "screen-right", "To the screen on the right"),
            zo("Desktops", "Desktop on the left", "desktop-left", "Desktop before"),
            zo("Desktops", "Desktop on the right", "desktop-right", "Desktop after"),
            zo("Desktops", "New desktop", "new-desktop", "New desktop"),
            zo("Desktops", "Close this desktop", "close-desktop", "Close this desktop"),
            zo("Desktops", "Desktop shown before", "last-desktop", "Desktop shown before"),
            zo("Desktops", "Take the window to the desktop before", "carry-left", "Take the window to the desktop before"),
            zo("Desktops", "Take the window to the desktop after", "carry-right", "Take the window to the desktop after"),
            zo("Screenshots", "Picture of the screen", "screenshot", "The whole screen"),
            zo("Screenshots", "Picture of a part", "screenshot-area", "A part of the screen"),
            zo("Screenshots", "Picture of the window", "screenshot-window", "The window in use"),
            zo("Screenshots", "Pick a colour from the screen", "pick-colour", "Pick a colour from the screen"),
            zo("Screenshots", "Record the screen, or stop", "record", "Record the screen, or stop"),
            zo("Screenshots", "Record this screen at once, or stop", "record-screen", "Record this screen at once, or stop"),
            zo("Screenshots", "Save the instant replay", "replay-save", "Save the instant replay"),
            zo("Screenshots", "Instant replay on or off", "replay-toggle", "Instant replay on or off"),
            zo("Seeing and typing", "Magnifier: larger", "magnify-in", "Magnifier: larger"),
            zo("Seeing and typing", "Magnifier: smaller", "magnify-out", "Magnifier: smaller"),
            zo("Seeing and typing", "Magnifier: off", "magnify-reset", "Magnifier: off"),
            zo("Seeing and typing", "Next colour filter", "colour-filter", "Next colour filter"),
            zo("Seeing and typing", "Night light", "night-light", "Night light"),
            zo("Seeing and typing", "On-screen keyboard", "on-screen-keyboard", "On-screen keyboard"),
            zo("Seeing and typing", "Accessibility", "accessibility", "Accessibility"),
            zo("Seeing and typing", "Next keyboard layout", "next-layout", "Next keyboard layout"),
            zo("Seeing and typing", "Rotation lock", "rotation-lock", "Rotation lock"),
            zo("Sound and light", "Volume up", "volume-up", "Volume up"),
            zo("Sound and light", "Volume down", "volume-down", "Volume down"),
            zo("Sound and light", "Volume up a little", "volume-up-fine", "Volume up a little"),
            zo("Sound and light", "Volume down a little", "volume-down-fine", "Volume down a little"),
            zo("Sound and light", "Sound off or on", "volume-mute", "Sound off or on"),
            zo("Sound and light", "Microphone off or on", "mic-mute", "Microphone off or on"),
            zo("Sound and light", "Play or pause", "media-play-pause", "Play or pause"),
            zo("Sound and light", "Pause", "media-pause", "Pause"),
            zo("Sound and light", "Next track", "media-next", "Next track"),
            zo("Sound and light", "Previous track", "media-previous", "Previous track"),
            zo("Sound and light", "Stop", "media-stop", "Stop"),
            zo("Sound and light", "Brighter screen", "brightness-up", "Brighter screen"),
            zo("Sound and light", "Darker screen", "brightness-down", "Darker screen"),
            zo("Sound and light", "Screen a little brighter", "brightness-up-fine", "Screen a little brighter"),
            zo("Sound and light", "Screen a little darker", "brightness-down-fine", "Screen a little darker"),
            zo("Sound and light", "Brighter keyboard", "keyboard-light-up", "Brighter keyboard"),
            zo("Sound and light", "Darker keyboard", "keyboard-light-down", "Darker keyboard"),
            zo("Sound and light", "Keyboard light off or on", "keyboard-light-toggle", "Keyboard light off or on"),
            zo("Sound and light", "Touchpad off or on", "touchpad-toggle", "Touchpad off or on"),
            zo("Sound and light", "Touchpad on", "touchpad-on", "Touchpad on"),
            zo("Sound and light", "Touchpad off", "touchpad-off", "Touchpad off"),
        ],
    }
}

/// `group TAB words TAB keys...` lines of the compositor's list of shortcuts: the keys of `words`.
pub fn listed(text: &str, words: &str) -> Vec<String> {
    text.lines()
        .find_map(|l| {
            let mut cells = l.split('\t');
            let _group = cells.next()?;
            (cells.next()? == words).then(|| cells.map(str::to_string).collect())
        })
        .unwrap_or_default()
}

/// The keys of each action now, as a person reads them; `None` for an action this desktop does not have.
pub fn load(actions: &[Action]) -> Vec<Option<Vec<String>>> {
    let xf = xfce::channel(LAYOUTS);
    let zohara = zohara::state_file("zohara-shortcuts");
    actions
        .iter()
        .map(|a| match &a.id {
            Id::Gs { schema, key } => match cinnamon::get(schema, name_here(schema, key)).and_then(cinnamon::to_value)? {
                Value::List(l) => Some(l.iter().filter_map(|t| Chord::from_gtk(t)).map(|c| c.words()).collect()),
                _ => None,
            },
            Id::Xf { kind, action } => (!xf.is_empty()).then(|| xf_chords(&xf, kind, action).iter().map(Chord::words).collect()),
            Id::Zohara { words, .. } => zohara.as_deref().map(|t| listed(t, words).iter().map(|k| k.replace('+', " + ")).collect()),
        })
        .collect()
}

fn xf_base(all: &std::collections::HashMap<String, String>, kind: &str) -> String {
    let own = format!("{kind}/custom");
    // Xfce uses its own list from the first change on; until then the one it comes with
    if all.keys().any(|k| k.starts_with(&format!("{own}/<"))) { own } else { format!("{kind}/default") }
}

fn xf_chords(all: &std::collections::HashMap<String, String>, kind: &str, action: &str) -> Vec<Chord> {
    let base = format!("{}/", xf_base(all, kind));
    let mut names: Vec<&str> = all.iter().filter(|(_, v)| *v == action).filter_map(|(k, _)| k.strip_prefix(&base)).collect();
    names.sort_unstable();
    names.into_iter().filter_map(Chord::from_gtk).collect()
}

/// Gives `action` the keys `chord` (the media keys it has stay), or with `None` what the desktop comes with.
pub fn save(actions: &[Action], action: &Action, chord: Option<&Chord>) -> Result<(), String> {
    if let Some(c) = chord {
        if !c.usable() {
            return Err("Hold Ctrl, Alt or Super with it, or programs could not type it.".into());
        }
        if let Some(other) = taken(actions, action, c) {
            return Err(format!("{} already does \"{other}\".", c.words()));
        }
    }
    match &action.id {
        Id::Gs { schema, key } => {
            let key = name_here(schema, key);
            let Some(c) = chord else { return cinnamon::reset(schema, key) };
            let old = match cinnamon::get(schema, key).and_then(cinnamon::to_value) {
                Some(Value::List(l)) => l,
                _ => return Err("Cinnamon does not have this shortcut.".into()),
            };
            cinnamon::set(schema, key, &cinnamon::to_text(&Value::List(replaced(&old, c))))
        }
        Id::Xf { kind, action } => save_xfce(kind, action, chord),
        Id::Zohara { name, .. } => zohara::save_shortcut(name, chord.map(Chord::to_plus)),
    }
}

/// The new keys first, then the media keys that were there.
pub fn replaced(old: &[String], new: &Chord) -> Vec<String> {
    let media = old.iter().filter(|t| Chord::from_gtk(t).is_some_and(|c| c.media() && !c.same(new)));
    std::iter::once(new.to_gtk()).chain(media.cloned()).collect()
}

fn taken(actions: &[Action], but: &Action, chord: &Chord) -> Option<&'static str> {
    let words = chord.words();
    let now = load(actions);
    actions.iter().zip(now).find(|(a, keys)| *a != but && keys.as_ref().is_some_and(|k| k.contains(&words))).map(|(a, _)| a.title)
}

fn save_xfce(kind: &str, action: &str, chord: Option<&Chord>) -> Result<(), String> {
    let all = xfce::channel(LAYOUTS);
    let own = format!("{kind}/custom");
    if xf_base(&all, kind) != own {
        return Err("Xfce has not made its list of shortcuts yet. Sign out and in once, then try again.".into());
    }
    let new: Vec<String> = match chord {
        Some(c) => vec![c.to_gtk()],
        None => {
            let base = format!("{kind}/default/");
            all.iter().filter(|(_, v)| *v == action).filter_map(|(k, _)| k.strip_prefix(&base)).map(str::to_string).collect()
        }
    };
    if new.is_empty() {
        return Err("Xfce comes without a key for this.".into());
    }
    for (name, _) in all.iter().filter(|(k, v)| *v == action && k.starts_with(&format!("{own}/"))) {
        xfce::remove(LAYOUTS, name)?;
    }
    new.iter().try_for_each(|n| xfce::save(LAYOUTS, &format!("{own}/{n}"), "string", &Value::from(action)))
}

// ── Layouts ────────────────────────────────────────────────────────────────

/// `us,pk` and `,snd` as pairs.
pub fn join_layouts(codes: &str, variants: &str) -> Vec<(String, String)> {
    let mut v = variants.split(',').map(str::trim);
    codes.split(',').map(str::trim).map(|c| (c.to_string(), v.next().unwrap_or("").to_string())).filter(|(c, _)| !c.is_empty()).collect()
}

pub fn split_layouts(layouts: &[(String, String)]) -> (String, String) {
    let codes: Vec<&str> = layouts.iter().map(|(c, _)| c.as_str()).collect();
    let variants: Vec<&str> = layouts.iter().map(|(_, v)| v.as_str()).collect();
    let variants = if variants.iter().all(|v| v.is_empty()) { String::new() } else { variants.join(",") };
    (codes.join(","), variants)
}

/// The keyboard layouts of `desktop`, or `None` where this version of it keeps them elsewhere.
pub fn layouts(desktop: Desktop) -> Option<Vec<(String, String)>> {
    match desktop {
        Desktop::Plasma => None,
        Desktop::Cinnamon => cinnamon::layouts(),
        Desktop::Xfce => xfce::layouts(),
        Desktop::Zohara => {
            let text = zohara::compositor_text();
            let get = |k: &str| toml_file::read(&text, "keyboard", k).and_then(|v| v.text().map(str::to_string));
            match get("layout").filter(|l| !l.is_empty()) {
                Some(l) => Some(join_layouts(&l, &get("variant").unwrap_or_default())),
                // the session takes Plasma's while its own file says nothing
                None => Some(join_layouts(&std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_default(), &std::env::var("XKB_DEFAULT_VARIANT").unwrap_or_default())),
            }
        }
    }
}

pub fn save_layouts(desktop: Desktop, layouts: &[(String, String)]) -> Result<(), String> {
    match desktop {
        Desktop::Plasma => Err("Plasma's layouts are kept elsewhere.".into()),
        Desktop::Cinnamon => cinnamon::save_layouts(layouts),
        Desktop::Xfce => xfce::save_layouts(layouts),
        Desktop::Zohara => {
            let (codes, variants) = split_layouts(layouts);
            zohara::change_compositor(&[("keyboard", "layout", Some(Value::Text(codes))), ("keyboard", "variant", Some(Value::Text(variants)))])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn both_spellings_are_the_same_keys() {
        let c = Chord::from_gtk("<Super><Shift>l").unwrap();
        assert_eq!(c.to_plus(), "Super+Shift+l");
        assert_eq!(Chord::from_plus("Super+Shift+l").unwrap(), c);
        assert_eq!(c.words(), "Super + Shift + L");
        assert_eq!(Chord::from_gtk("<Primary><Alt>Delete").unwrap(), Chord::from_gtk("<Control><Mod1>Delete").unwrap());
        assert_eq!(Chord::from_gtk("Print").unwrap().to_gtk(), "Print");
        assert_eq!(Chord::from_gtk("XF86AudioPlay").unwrap().words(), "Play key");
        for bad in ["", "<Super>", "<Hyper>a", "<Super"] {
            assert_eq!(Chord::from_gtk(bad), None, "{bad}");
        }
        assert_eq!(Chord::from_plus("Fn+x"), None);
    }

    #[test]
    fn a_key_that_types_needs_another_held() {
        for (text, ok) in [("a", false), ("<Shift>a", false), ("<Super>a", true), ("Print", true), ("F5", true), ("Find", false), ("XF86Mail", true)] {
            assert_eq!(Chord::from_gtk(text).unwrap().usable(), ok, "{text}");
        }
    }

    #[test]
    fn new_keys_take_the_place_of_old_ones_but_not_of_media_keys() {
        let old: Vec<String> = ["<Super>e", "XF86Explorer"].iter().map(|s| s.to_string()).collect();
        assert_eq!(replaced(&old, &Chord::from_gtk("<Super>f").unwrap()), ["<Super>f", "XF86Explorer"]);
        assert_eq!(replaced(&[], &Chord::from_gtk("<Super>f").unwrap()), ["<Super>f"]);
        assert_eq!(replaced(&old, &Chord::from_gtk("XF86Explorer").unwrap()), ["XF86Explorer"]);
    }

    #[test]
    fn xfce_keys_come_from_its_own_list_once_there_is_one() {
        let mut all: HashMap<String, String> = [("/xfwm4/default/<Alt>F4", "close_window_key"), ("/commands/default/<Alt>F2", "xfce4-appfinder --collapsed")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert_eq!(xf_chords(&all, "/xfwm4", "close_window_key")[0].to_gtk(), "<Alt>F4");
        all.insert("/xfwm4/custom/<Super>q".into(), "close_window_key".into());
        all.insert("/xfwm4/custom/override".into(), "true".into());
        let own = xf_chords(&all, "/xfwm4", "close_window_key");
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].to_gtk(), "<Super>q");
        assert_eq!(xf_chords(&all, "/commands", "xfce4-appfinder --collapsed").len(), 1);
    }

    #[test]
    fn the_compositors_list_is_read_by_its_words() {
        let text = "Programs\tTerminal\tSuper+Enter\nWindows\tClose\tAlt+F4\tSuper+Q\n";
        assert_eq!(listed(text, "Close"), ["Alt+F4", "Super+Q"]);
        assert!(listed(text, "Emoji").is_empty());
    }

    #[test]
    fn layouts_and_variants_stay_together() {
        let both = join_layouts("us, pk,", ",snd");
        assert_eq!(both, [("us".to_string(), "".to_string()), ("pk".to_string(), "snd".to_string())]);
        assert_eq!(split_layouts(&both), ("us,pk".to_string(), ",snd".to_string()));
        assert_eq!(split_layouts(&join_layouts("us,de", "")), ("us,de".to_string(), String::new()));
        assert!(join_layouts("", "").is_empty());
    }

    #[test]
    fn actions_are_named_once() {
        for d in Desktop::ALL {
            let all = actions(d);
            for (i, a) in all.iter().enumerate() {
                assert!(all[i + 1..].iter().all(|b| b.id != a.id && b.title != a.title), "{d:?}: {}", a.title);
            }
        }
    }
}
