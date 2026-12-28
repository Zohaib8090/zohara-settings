//! Stands in for the settings programs of Cinnamon and Xfce (docs/EVERY-DESKTOP.md). Their packages stay whole: the package of
//! this app puts a folder of commands with the same names in front of theirs in those sessions, and menu entries with the same
//! names in front of theirs. Here is which page each command opens, and the switch that gives them back.

use crate::backend::desktop_env::Desktop;
use std::path::{Path, PathBuf};

/// The folder of commands that `/etc/profile.d/zohara-desktop-settings.sh` puts first in `PATH`.
const COMMANDS: &str = "/usr/lib/zohara/settings-bin";

pub fn installed() -> bool {
    Path::new(COMMANDS).is_dir()
}

/// While this file is there, their own programs open.
fn marker() -> PathBuf {
    let config = match std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(d) if d.is_absolute() => d,
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"),
    };
    config.join("zohara/keep-desktop-settings")
}

pub fn keeps_own() -> bool {
    marker().exists()
}

pub fn keep_own(keep: bool) -> Result<(), String> {
    set_marker(&marker(), keep).map_err(|e| e.to_string())
}

fn set_marker(file: &Path, keep: bool) -> std::io::Result<()> {
    if keep {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        return std::fs::write(file, "The settings programs of Cinnamon and Xfce open themselves, not Zohara Settings.\n");
    }
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The page that does what `command` with `args` would, or `None` when only the program itself can.
pub fn page_for(command: &str, args: &[String]) -> Option<&'static str> {
    let first = args.first().map(String::as_str);
    if command == "cinnamon-settings" {
        return match first {
            None => Some("Home"),
            Some(module) => cinnamon_module(module),
        };
    }
    // a part of another window, the small screen chooser of Super+P, or an answer in a terminal
    if first.is_some_and(|a| a.starts_with('-')) {
        return None;
    }
    Some(match command {
        "cinnamon-settings-users" => "Accounts",
        "xfce4-settings-manager" => "Home",
        "xfce4-appearance-settings" | "xfwm4-settings" | "xfwm4-workspace-settings" | "xfdesktop-settings" => "Personalization",
        "xfce4-display-settings" => "Display",
        "xfce4-keyboard-settings" => "Keyboard",
        "xfce4-mouse-settings" => "Mouse",
        "xfce4-accessibility-settings" => "Accessibility",
        "xfce4-mime-settings" => "Default apps",
        "xfce4-power-manager-settings" => "Power & battery",
        "xfce4-notifyd-config" => "Notifications",
        "xfce4-screensaver-preferences" => "Accounts",
        _ => return None,
    })
}

fn cinnamon_module(module: &str) -> Option<&'static str> {
    Some(match module {
        "accessibility" | "universal-access" => "Accessibility",
        "backgrounds" | "effects" | "fonts" | "hotcorner" | "themes" | "windows" | "workspaces" => "Personalization",
        "calendar" => "Time & language",
        "default" => "Default apps",
        "display" | "nightlight" => "Display",
        "info" => "About",
        "keyboard" => "Keyboard",
        "mouse" => "Mouse",
        "network" => "Network & internet",
        "notifications" => "Notifications",
        "power" => "Power & battery",
        "privacy" => "Privacy & security",
        "screensaver" | "user" => "Accounts",
        "sound" => "Sound",
        "startup" => "Apps",
        // applets, desklets, extensions, panel, actions, gestures, thunderbolt, color, wacom, general, desktop: only Cinnamon's
        _ => return None,
    })
}

/// What only their own programs can do: title, note, and the program with its whole path, so it is never ours that opens.
pub fn only_theirs(desktop: Desktop) -> &'static [(&'static str, &'static str, &'static [&'static str])] {
    const CINNAMON: &str = "/usr/bin/cinnamon-settings";
    match desktop {
        Desktop::Cinnamon => &[
            ("Panels", "Add, move and take away panels", &[CINNAMON, "panel"]),
            ("Applets", "The parts of a panel, and more of them to download", &[CINNAMON, "applets"]),
            ("Desklets", "Small programs on the desktop", &[CINNAMON, "desklets"]),
            ("Extensions", "Changes to how Cinnamon works", &[CINNAMON, "extensions"]),
            ("Themes to download", "", &[CINNAMON, "themes"]),
            ("Changing backgrounds", "A folder of pictures, one after the other", &[CINNAMON, "backgrounds"]),
            ("Icons on the desktop", "", &[CINNAMON, "desktop"]),
            ("Touchpad gestures", "", &[CINNAMON, "gestures"]),
            ("Your own shortcuts", "Keys for a command you choose", &[CINNAMON, "keyboard"]),
        ],
        Desktop::Xfce => &[
            ("Panels", "Add, move and take away panels and what is on them", &["/usr/bin/xfce4-panel", "--preferences"]),
            ("Icons and menus of the desktop", "", &["/usr/bin/xfdesktop-settings"]),
            ("Fine points of windows", "", &["/usr/bin/xfwm4-tweaks-settings"]),
            ("Your own shortcuts", "Keys for a command you choose", &["/usr/bin/xfce4-keyboard-settings"]),
            ("Sets of screens", "Remembered for each place you work", &["/usr/bin/xfce4-display-settings"]),
            ("Session", "What starts, and the saved session", &["/usr/bin/xfce4-session-settings"]),
            ("Every setting there is", "For people who know what they are looking for", &["/usr/bin/xfce4-settings-editor"]),
        ],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(line: &str) -> Option<&'static str> {
        let words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        page_for(&words[0], &words[1..])
    }

    #[test]
    fn their_commands_open_our_pages() {
        for (line, wanted) in [
            ("cinnamon-settings", Some("Home")),
            ("cinnamon-settings display", Some("Display")),
            ("cinnamon-settings sound -t 1", Some("Sound")),
            ("cinnamon-settings themes", Some("Personalization")),
            ("cinnamon-settings-users", Some("Accounts")),
            ("xfce4-settings-manager", Some("Home")),
            ("xfce4-display-settings", Some("Display")),
            ("xfdesktop-settings", Some("Personalization")),
        ] {
            assert_eq!(page(line), wanted, "{line}");
        }
    }

    #[test]
    fn what_we_cannot_do_stays_with_them() {
        for line in [
            "cinnamon-settings applets",
            "cinnamon-settings panel 1",
            "cinnamon-settings extensions",
            "cinnamon-settings --help",
            "xfce4-display-settings -m",
            "xfce4-display-settings --minimal",
            "xfce4-mouse-settings --socket-id=12",
            "xfce4-settings-manager --version",
            "xfwm4-tweaks-settings",
            "xfce4-settings-editor",
            "rm -rf",
        ] {
            assert_eq!(page(line), None, "{line}");
        }
    }

    #[test]
    fn every_page_named_is_one_we_have() {
        let main = include_str!("../main.rs");
        let me = include_str!("settings_apps.rs");
        for l in me.lines().take_while(|l| !l.contains("mod tests")).filter(|l| l.contains(" => \"")) {
            let page = l.rsplit(" => \"").next().unwrap().split('"').next().unwrap();
            assert!(main.contains(&format!("PageDef {{ label: \"{page}\"")), "{page}");
        }
    }

    #[test]
    fn the_switch_is_a_file_that_comes_and_goes() {
        let dir = std::env::temp_dir().join(format!("zohara-marker-{}", std::process::id()));
        let file = dir.join("zohara/keep-desktop-settings");
        set_marker(&file, false).unwrap();
        set_marker(&file, true).unwrap();
        assert!(file.exists());
        set_marker(&file, true).unwrap();
        set_marker(&file, false).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn their_own_programs_are_named_with_their_whole_path() {
        for d in Desktop::ALL {
            for (title, _, command) in only_theirs(d) {
                assert!(command[0].starts_with("/usr/bin/"), "{title}");
                // from the folder of ours they would only come back here
                assert!(!command[0].starts_with(COMMANDS));
            }
        }
    }
}
