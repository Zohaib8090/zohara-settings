//! Which desktop the next sign-in starts: Plasma, or Zohara's own (experimental) session when its package is installed.
//!
//! The choice lives in the sign-in program's settings (SDDM), which only the administrator may change: automatic sign-in
//! (`[Autologin] Session=`) and the sign-in screen's remembered choice (`/var/lib/sddm/state.conf`). The change is made
//! by `zohara-settings --use-desktop NAME`, run through the administrator prompt.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Desktop {
    Plasma,
    Zohara,
}

impl Desktop {
    pub const ALL: [Desktop; 2] = [Desktop::Plasma, Desktop::Zohara];

    /// The name of its sign-in entry.
    pub fn id(self) -> &'static str {
        match self {
            Desktop::Plasma => "plasma",
            Desktop::Zohara => "zohara",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Desktop::Plasma => "Plasma",
            Desktop::Zohara => "Zohara (experimental)",
        }
    }

    /// From a `Session=` value: a name or a path, with or without `.desktop`.
    pub fn from_entry(value: &str) -> Option<Self> {
        let file = value.trim().rsplit('/').next().unwrap_or("");
        match file.strip_suffix(".desktop").unwrap_or(file) {
            "plasma" => Some(Desktop::Plasma),
            "zohara" => Some(Desktop::Zohara),
            _ => None,
        }
    }
}

pub const ENTRIES: &str = "/usr/share/wayland-sessions";

fn entry(entries: &Path, d: Desktop) -> PathBuf {
    entries.join(format!("{}.desktop", d.id()))
}

/// Is the Zohara session installed on this computer?
pub fn installed() -> bool {
    entry(Path::new(ENTRIES), Desktop::Zohara).is_file()
}

/// Whether there is anything to choose or to install: the session is here, or this computer follows the alpha channel,
/// the only one that has its package.
pub fn offered() -> bool {
    installed() || crate::sysupdate::channel::current() == "alpha"
}

pub const PACKAGE: &str = "zohara-compositor";
/// The session, the program that takes screenshots and the one that shows older (X11) programs. The package lists already
/// on the computer are used: a bare `pacman -Sy` is never safe on Arch.
const INSTALL: [&str; 7] = ["pacman", "-S", "--needed", "--noconfirm", PACKAGE, "grim", "xwayland-satellite"];
/// Sign-in goes back to Plasma first; when that fails nothing is removed. `$0` is this program.
const REMOVE: &str = "\"$0\" --use-desktop plasma && pacman -R --noconfirm zohara-compositor";

/// What the end of a command run through the administrator prompt means.
fn outcome(code: Option<i32>, stderr: &str) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err("Administrator approval was not given.".into()),
        _ if stderr.contains("target not found") => {
            Err("Your update channel does not list it yet. Open Update, check for updates, then try again.".into())
        }
        _ if stderr.contains("unable to lock database") => {
            Err("Another update or installation is running. Wait for it to finish, then try again.".into())
        }
        _ if stderr.contains("failed retrieving file") || stderr.contains("failed to retrieve") => {
            Err("The download did not work. Check the internet connection, then try again.".into())
        }
        _ if stderr.trim().is_empty() => Err("Something went wrong. Try again.".into()),
        _ => Err(stderr.trim().to_string()),
    }
}

fn as_administrator(args: &[&str]) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let out = Command::new("pkexec")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    outcome(out.status.code(), &String::from_utf8_lossy(&out.stderr))
}

fn me() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

/// Downloads and installs Zohara's desktop. Plasma stays, and stays what the next sign-in starts.
pub fn install() -> Result<(), String> {
    as_administrator(&INSTALL)?;
    if installed() { Ok(()) } else { Err("It was installed, but its sign-in entry is missing.".into()) }
}

/// Removes it again; not from inside it.
pub fn remove() -> Result<(), String> {
    if known() == Some(Desktop::Zohara) {
        return Err("You are using it now. Sign in to Plasma first.".into());
    }
    as_administrator(&["sh", "-c", REMOVE, &me()?])
}

/// Chooses what the next sign-in starts.
pub fn choose(d: Desktop) -> Result<(), String> {
    as_administrator(&[&me()?, "--use-desktop", d.id()])
}

/// The desktop in use, from `XDG_CURRENT_DESKTOP`; `None` for one that is neither (Cinnamon, Xfce).
pub fn known_from(current_desktop: &str) -> Option<Desktop> {
    // the Zohara start script sets it, also when started by hand
    let names: Vec<String> = current_desktop.split(':').map(str::to_ascii_lowercase).collect();
    if names.iter().any(|n| n == "zohara") {
        Some(Desktop::Zohara)
    } else if names.iter().any(|n| n == "kde") {
        Some(Desktop::Plasma)
    } else {
        None
    }
}

pub fn known() -> Option<Desktop> {
    known_from(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

/// `Session=` lines in `section` changed to `value`; `None` when nothing had to change.
pub fn set_session(text: &str, section: &str, value: &str) -> Option<String> {
    let mut inside = false;
    let mut changed = false;
    let out: Vec<String> = text
        .split('\n')
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                inside = trimmed == format!("[{section}]");
            }
            match line.split_once('=') {
                // an empty value means "no automatic sign-in session set" and is left alone
                Some((key, old)) if inside && key.trim() == "Session" && !old.trim().is_empty() && old.trim() != value => {
                    changed = true;
                    format!("Session={value}")
                }
                _ => line.to_string(),
            }
        })
        .collect();
    changed.then(|| out.join("\n"))
}

/// The session automatic sign-in uses, from the settings files in the order SDDM reads them (the last one wins).
/// `None` when no file names a user to sign in: then there is no automatic sign-in.
pub fn autologin_session<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<Desktop> {
    let (mut user, mut session) = (false, None);
    for text in texts {
        let mut inside = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                inside = line == "[Autologin]";
            } else if let Some((key, value)) = line.split_once('=') {
                match (inside, key.trim()) {
                    (true, "User") => user = !value.trim().is_empty(),
                    (true, "Session") if !value.trim().is_empty() => session = Some(Desktop::from_entry(value)),
                    _ => {}
                }
            }
        }
    }
    session.filter(|_| user).flatten()
}

/// The settings files of SDDM that the administrator owns, in the order they are read.
fn settings_files(etc: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(etc.join("sddm.conf.d"))
        .map(|dir| dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "conf")).collect())
        .unwrap_or_default();
    files.sort();
    files.push(etc.join("sddm.conf"));
    files
}

/// What to show at first: automatic sign-in's session when there is one, else the desktop in use. The sign-in screen's
/// own memory cannot be read without the administrator, so the page always lets the choice be applied.
pub fn shown_first() -> Desktop {
    let texts: Vec<String> = settings_files(Path::new("/etc")).iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect();
    autologin_session(texts.iter().map(String::as_str)).or_else(known).unwrap_or(Desktop::Plasma)
}

/// Points automatic sign-in and the sign-in screen at `to`, for the settings under `etc` and the sign-in screen's memory
/// in `state`. Returns how many files changed.
pub fn apply_in(etc: &Path, state: &Path, entries: &Path, to: Desktop) -> Result<usize, String> {
    let target = entry(entries, to);
    if !target.is_file() {
        return Err(format!("{} is not installed, so nothing was changed.", to.title()));
    }
    let mut changed = 0;
    let mut failed = Vec::new();
    let last = target.to_string_lossy().to_string();
    let mut files: Vec<(PathBuf, &str, String)> =
        settings_files(etc).into_iter().map(|p| (p, "Autologin", to.id().to_string())).collect();
    files.push((state.to_path_buf(), "Last", last));
    for (path, section, value) in files {
        match crate::sysupdate::x11_gate::rewrite_file(&path, |text| set_session(text, section, &value)) {
            Ok(true) => changed += 1,
            Ok(false) => {}
            Err(e) => failed.push(format!("{}: {e}", path.display())),
        }
    }
    if failed.is_empty() {
        Ok(changed)
    } else {
        Err(failed.join("; "))
    }
}

/// Runs as root (`zohara-settings --use-desktop NAME`).
pub fn root_apply(name: &str) -> Result<usize, String> {
    let to = Desktop::ALL.into_iter().find(|d| d.id() == name).ok_or_else(|| format!("there is no desktop called {name}"))?;
    apply_in(Path::new("/etc"), Path::new("/var/lib/sddm/state.conf"), Path::new(ENTRIES), to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_known_by_name_or_path() {
        assert_eq!(Desktop::from_entry("plasma"), Some(Desktop::Plasma));
        assert_eq!(Desktop::from_entry("/usr/share/wayland-sessions/zohara.desktop"), Some(Desktop::Zohara));
        assert_eq!(Desktop::from_entry("cinnamon"), None);
        assert_eq!(Desktop::from_entry(""), None);
    }

    #[test]
    fn only_the_session_line_of_its_section_changes() {
        let text = "[General]\nSession=x\n\n[Autologin]\nUser=a\nSession=plasma\nRelogin=false\n";
        let new = set_session(text, "Autologin", "zohara").unwrap();
        assert_eq!(new, "[General]\nSession=x\n\n[Autologin]\nUser=a\nSession=zohara\nRelogin=false\n");
        assert_eq!(set_session(&new, "Autologin", "zohara"), None);
        assert_eq!(set_session("[Autologin]\nSession=\n", "Autologin", "zohara"), None);
        assert_eq!(set_session("[Last]\nUser=a\n", "Last", "/x"), None);
    }

    #[test]
    fn the_last_file_wins() {
        let a = "[Autologin]\nUser=a\nSession=plasma\n";
        let b = "[Autologin]\nSession=zohara\n";
        assert_eq!(autologin_session([a, b]), Some(Desktop::Zohara));
        assert_eq!(autologin_session([b, a]), Some(Desktop::Plasma));
        assert_eq!(autologin_session([a, "[Autologin]\nSession=cinnamon\n"]), None);
        assert_eq!(autologin_session(["[General]\nUser=a\nSession=zohara\n"]), None);
        // no user: nobody is signed in automatically, whatever the session line says
        assert_eq!(autologin_session([b]), None);
        assert_eq!(autologin_session([a, "[Autologin]\nUser=\n"]), None);
    }

    #[test]
    fn the_running_desktop() {
        assert_eq!(known_from("Zohara"), Some(Desktop::Zohara));
        assert_eq!(known_from("KDE"), Some(Desktop::Plasma));
        assert_eq!(known_from("X-Cinnamon"), None);
        assert_eq!(known_from(""), None);
    }

    #[test]
    fn changing_over_and_back() {
        let root = std::env::temp_dir().join(format!("zs-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (etc, entries) = (root.join("etc"), root.join("entries"));
        std::fs::create_dir_all(etc.join("sddm.conf.d")).unwrap();
        std::fs::create_dir_all(&entries).unwrap();
        std::fs::write(entries.join("plasma.desktop"), "x").unwrap();
        std::fs::write(etc.join("sddm.conf.d/auto.conf"), "[Autologin]\nUser=a\nSession=plasma\n").unwrap();
        std::fs::write(etc.join("sddm.conf"), "[Theme]\nCurrent=breeze\n").unwrap();
        let state = root.join("state.conf");
        std::fs::write(&state, "[Last]\nSession=/usr/share/wayland-sessions/plasma.desktop\nUser=a\n").unwrap();

        // not installed: nothing changes
        assert!(apply_in(&etc, &state, &entries, Desktop::Zohara).is_err());
        assert!(std::fs::read_to_string(&state).unwrap().contains("plasma.desktop"));

        std::fs::write(entries.join("zohara.desktop"), "x").unwrap();
        assert_eq!(apply_in(&etc, &state, &entries, Desktop::Zohara), Ok(2));
        assert!(std::fs::read_to_string(etc.join("sddm.conf.d/auto.conf")).unwrap().contains("Session=zohara"));
        assert!(std::fs::read_to_string(&state).unwrap().contains(&format!("Session={}", entries.join("zohara.desktop").display())));
        assert_eq!(std::fs::read_to_string(etc.join("sddm.conf")).unwrap(), "[Theme]\nCurrent=breeze\n");
        assert_eq!(apply_in(&etc, &state, &entries, Desktop::Plasma), Ok(2));
        assert!(std::fs::read_to_string(etc.join("sddm.conf.d/auto.conf")).unwrap().contains("Session=plasma"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_install_says_what_to_do() {
        assert_eq!(outcome(Some(0), "warning: x"), Ok(()));
        assert!(outcome(Some(126), "").unwrap_err().contains("approval"));
        assert!(outcome(Some(1), "error: target not found: zohara-compositor").unwrap_err().contains("check for updates"));
        assert!(outcome(Some(1), "error: failed to init transaction (unable to lock database)").unwrap_err().contains("Wait"));
        assert!(outcome(Some(1), "error: failed retrieving file 'a' from github.com").unwrap_err().contains("internet"));
        assert!(!outcome(None, " ").unwrap_err().is_empty());
        assert_eq!(outcome(Some(1), " error: odd \n"), Err("error: odd".into()));
    }

    #[test]
    fn installing_never_refreshes_the_lists_and_removing_goes_back_to_plasma_first() {
        assert!(!INSTALL.iter().any(|a| a.starts_with("-Sy")));
        assert!(INSTALL.contains(&PACKAGE) && REMOVE.ends_with(PACKAGE));
        assert!(REMOVE.find("--use-desktop plasma &&").unwrap() < REMOVE.find("pacman -R").unwrap());
    }

    #[test]
    fn a_link_is_not_followed() {
        let root = std::env::temp_dir().join(format!("zs-desktop-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::create_dir_all(root.join("entries")).unwrap();
        std::fs::write(root.join("entries/zohara.desktop"), "x").unwrap();
        std::fs::write(root.join("target"), "[Last]\nSession=plasma\n").unwrap();
        std::os::unix::fs::symlink(root.join("target"), root.join("state.conf")).unwrap();
        assert_eq!(apply_in(&root.join("etc"), &root.join("state.conf"), &root.join("entries"), Desktop::Zohara), Ok(0));
        assert_eq!(std::fs::read_to_string(root.join("target")).unwrap(), "[Last]\nSession=plasma\n");
        let _ = std::fs::remove_dir_all(&root);
    }
}
