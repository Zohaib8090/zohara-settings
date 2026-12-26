//! Which desktop this person is signed in to: Plasma, Cinnamon, Xfce or Zohara's own (experimental) one. Every page asks here
//! before it shows a setting, so a row always changes the desktop that is on the screen (docs/EVERY-DESKTOP.md).
//!
//! The session says it in `XDG_CURRENT_DESKTOP`; the sign-in screen also names the session (`DESKTOP_SESSION`). When neither
//! says anything (a service, another console), the desktop's own programs are looked for among this person's processes.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Desktop {
    Plasma,
    Cinnamon,
    Xfce,
    Zohara,
}

impl Desktop {
    pub const ALL: [Desktop; 4] = [Desktop::Plasma, Desktop::Cinnamon, Desktop::Xfce, Desktop::Zohara];

    pub fn title(self) -> &'static str {
        match self {
            Desktop::Plasma => "Plasma",
            Desktop::Cinnamon => "Cinnamon",
            Desktop::Xfce => "Xfce",
            Desktop::Zohara => "Zohara (experimental)",
        }
    }

    /// The program that is there for as long as the desktop is (the first 15 letters: the kernel keeps no more).
    pub fn program(self) -> &'static str {
        match self {
            Desktop::Plasma => "plasmashell",
            Desktop::Cinnamon => "cinnamon",
            Desktop::Xfce => "xfce4-session",
            Desktop::Zohara => "zohara-session",
        }
    }
}

/// The sign-in entry of the desktop in use, for automatic sign-in: the one the person came in by, else its usual one.
pub fn sign_in_entry(session: &str, desktop: Option<Desktop>) -> String {
    let file = session.trim().rsplit('/').next().unwrap_or("");
    let name = file.strip_suffix(".desktop").unwrap_or(file);
    if desktop.is_some() && from_session(name) == desktop {
        return name.to_string();
    }
    match desktop {
        Some(Desktop::Cinnamon) => "cinnamon",
        Some(Desktop::Xfce) => "xfce",
        Some(Desktop::Zohara) => "zohara",
        Some(Desktop::Plasma) | None => "plasma",
    }
    .to_string()
}

/// From `XDG_CURRENT_DESKTOP`: names with colons between them, the most exact one first.
pub fn from_names(names: &str) -> Option<Desktop> {
    names.split(':').find_map(|n| match n.trim().to_ascii_lowercase().as_str() {
        "zohara" => Some(Desktop::Zohara),
        "kde" => Some(Desktop::Plasma),
        "x-cinnamon" | "cinnamon" => Some(Desktop::Cinnamon),
        "xfce" => Some(Desktop::Xfce),
        _ => None,
    })
}

/// From the name of a sign-in entry: `cinnamon`, `/usr/share/xsessions/xfce.desktop`, `plasmax11`.
pub fn from_session(entry: &str) -> Option<Desktop> {
    let file = entry.trim().rsplit('/').next().unwrap_or("");
    match file.strip_suffix(".desktop").unwrap_or(file).to_ascii_lowercase().as_str() {
        "zohara" => Some(Desktop::Zohara),
        "plasma" | "plasmax11" | "plasmawayland" => Some(Desktop::Plasma),
        "cinnamon" | "cinnamon2d" | "cinnamon-wayland" => Some(Desktop::Cinnamon),
        "xfce" | "xfce-wayland" => Some(Desktop::Xfce),
        _ => None,
    }
}

/// From the names of running programs. Two desktops at once (two consoles) tell nothing.
pub fn from_programs<'a>(running: impl IntoIterator<Item = &'a str>) -> Option<Desktop> {
    let mut found = None;
    for name in running {
        for d in Desktop::ALL {
            if name == d.program() {
                if found.is_some_and(|f| f != d) {
                    return None;
                }
                found = Some(d);
            }
        }
    }
    found
}

/// The session's own word first. A desktop named there that is not one of the four (GNOME, Hyprland) is `None`, whatever the rest
/// says: guessing would change the settings of a desktop that is not on the screen.
pub fn detect(current: &str, session: &str, running: impl FnOnce() -> Vec<String>) -> Option<Desktop> {
    if !current.trim().is_empty() {
        return from_names(current);
    }
    if !session.trim().is_empty() {
        return from_session(session);
    }
    let names = running();
    from_programs(names.iter().map(String::as_str))
}

/// The names of the programs that belong to `uid`.
fn programs_of(proc: &Path, uid: u32) -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    std::fs::read_dir(proc)
        .map(|dir| {
            dir.flatten()
                .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
                .filter(|e| e.metadata().map(|m| m.uid() == uid).unwrap_or(false))
                .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
                .map(|s| s.trim().to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn my_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(u32::MAX)
}

/// The desktop in use. Looked at once: it cannot change while a program runs in it.
pub fn current() -> Option<Desktop> {
    static CURRENT: std::sync::OnceLock<Option<Desktop>> = std::sync::OnceLock::new();
    *CURRENT.get_or_init(|| {
        let var = |n: &str| std::env::var(n).unwrap_or_default();
        detect(&var("XDG_CURRENT_DESKTOP"), &var("DESKTOP_SESSION"), || programs_of(Path::new("/proc"), my_uid()))
    })
}

/// The desktops whose pages come from `backend::native`; `None` in Plasma (whose pages were there first) and on a desktop that
/// is not one of the four, where the pages stay as they were.
pub fn other_than_plasma() -> Option<Desktop> {
    current().filter(|d| *d != Desktop::Plasma)
}

/// Do Plasma's own settings change the desktop on the screen?
pub fn plasma_rows() -> bool {
    other_than_plasma().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_sign_in_comes_back_to_the_desktop_in_use() {
        assert_eq!(sign_in_entry("cinnamon-wayland", Some(Desktop::Cinnamon)), "cinnamon-wayland");
        assert_eq!(sign_in_entry("/usr/share/xsessions/xfce.desktop", Some(Desktop::Xfce)), "xfce");
        assert_eq!(sign_in_entry("", Some(Desktop::Xfce)), "xfce");
        assert_eq!(sign_in_entry("plasma", Some(Desktop::Zohara)), "zohara", "started by hand from Plasma");
        assert_eq!(sign_in_entry("hyprland", None), "plasma");
    }

    fn none() -> Vec<String> {
        Vec::new()
    }

    #[test]
    fn the_four_desktops_are_known_by_what_their_sessions_say() {
        assert_eq!(from_names("KDE"), Some(Desktop::Plasma));
        assert_eq!(from_names("X-Cinnamon"), Some(Desktop::Cinnamon));
        assert_eq!(from_names("XFCE"), Some(Desktop::Xfce));
        assert_eq!(from_names("Zohara"), Some(Desktop::Zohara));
        assert_eq!(from_names("Zohara:KDE"), Some(Desktop::Zohara), "the first name is the exact one");
        assert_eq!(from_names("GNOME"), None);
        assert_eq!(from_names(""), None);
    }

    #[test]
    fn sign_in_entries_are_known_by_name_or_path() {
        assert_eq!(from_session("cinnamon"), Some(Desktop::Cinnamon));
        assert_eq!(from_session("/usr/share/wayland-sessions/cinnamon-wayland.desktop"), Some(Desktop::Cinnamon));
        assert_eq!(from_session("/usr/share/xsessions/xfce.desktop"), Some(Desktop::Xfce));
        assert_eq!(from_session("plasmax11"), Some(Desktop::Plasma));
        assert_eq!(from_session("zohara"), Some(Desktop::Zohara));
        assert_eq!(from_session("hyprland"), None);
    }

    #[test]
    fn the_session_wins_over_the_entry_and_the_programs() {
        let plasma = || vec!["plasmashell".to_string()];
        assert_eq!(detect("XFCE", "cinnamon", plasma), Some(Desktop::Xfce));
        assert_eq!(detect("", "cinnamon", plasma), Some(Desktop::Cinnamon));
        assert_eq!(detect("", "", plasma), Some(Desktop::Plasma));
        assert_eq!(detect("", "", none), None);
    }

    #[test]
    fn an_unknown_desktop_is_never_taken_for_one_of_ours() {
        assert_eq!(detect("GNOME", "cinnamon", || vec!["plasmashell".into()]), None);
        assert_eq!(detect("", "sway", || vec!["xfce4-session".into()]), None);
    }

    #[test]
    fn programs_tell_the_desktop_unless_there_are_two() {
        assert_eq!(from_programs(["bash", "xfce4-session", "xfwm4"]), Some(Desktop::Xfce));
        assert_eq!(from_programs(["zohara-session", "zohara-shell"]), Some(Desktop::Zohara));
        assert_eq!(from_programs(["cinnamon", "cinnamon"]), Some(Desktop::Cinnamon));
        assert_eq!(from_programs(["cinnamon", "plasmashell"]), None);
        assert_eq!(from_programs(["bash"]), None);
        for d in Desktop::ALL {
            assert!(d.program().len() <= 15, "the kernel cuts {}", d.program());
        }
    }

    #[test]
    fn only_numbered_folders_of_this_person_are_programs() {
        let root = std::env::temp_dir().join(format!("zs-proc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (dir, name) in [("12", "cinnamon\n"), ("sys", "plasmashell\n")] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join("comm"), name).unwrap();
        }
        assert_eq!(programs_of(&root, my_uid()), vec!["cinnamon".to_string()]);
        assert!(programs_of(&root, my_uid().wrapping_add(1)).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
