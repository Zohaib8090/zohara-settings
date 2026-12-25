//! Zohara Agent (repo `zohara-agent`; it was called ZO-AI, then Zohara Chat): installing, opening and removing the app from
//! Settings.
//!
//! Settings only manages the package (`zohara-agent`) and starts the app; the AI itself, its keys and its chats live in the app.
//! Everything here blocks (pacman, a polkit prompt), so callers run it with `worker::in_background`.

use std::process::{Command, Stdio};

pub const PACKAGE: &str = "zohara-agent";
/// The program, by its full path: an older copy in the home folder must not be started in its place.
pub const PROGRAM: &str = "/usr/bin/zohara-agent";

/// Is the app installed on this computer?
pub fn installed() -> bool {
    std::path::Path::new(PROGRAM).exists()
}

/// Do this computer's package lists have the app (its update channel offers it)? Asked once per run.
pub fn offered() -> bool {
    static OFFERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFFERED.get_or_init(|| {
        Command::new("pacman").args(["-Si", PACKAGE]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    })
}

/// The installed package version (`pacman -Q`), if the package is there.
pub fn version() -> Option<String> {
    let out = Command::new("pacman").args(["-Q", PACKAGE]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

/// The version the computer's package lists offer (`pacman -Si`), if the channel has the package. Reads the lists already on
/// the computer; nothing is downloaded.
pub fn offered_version() -> Option<String> {
    let out = Command::new("pacman").args(["-Si", PACKAGE]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_si_version(&String::from_utf8_lossy(&out.stdout))
}

/// `Version         : 0.1.0-2` in `pacman -Si` output -> `0.1.0-2`.
fn parse_si_version(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim() == "Version").then(|| v.trim().to_string()).filter(|v| !v.is_empty())
    })
}

/// Is `candidate` newer than `installed`? Decided by pacman's own `vercmp`; false when it cannot be asked.
fn is_newer(installed: &str, candidate: &str) -> bool {
    Command::new("vercmp")
        .args([candidate, installed])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
        .unwrap_or(false)
}

/// The newer version the package lists offer, or None when the installed one is the newest they know.
pub fn update_available() -> Option<String> {
    let installed = version()?;
    let offered = offered_version()?;
    is_newer(&installed, &offered).then_some(offered)
}

/// `zohara-agent 0.1.0-1` -> `0.1.0-1`.
fn parse_version(line: &str) -> Option<String> {
    let mut it = line.split_whitespace();
    if it.next()? != PACKAGE {
        return None;
    }
    it.next().map(str::to_string)
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err("Administrator approval was not given.".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

/// Turns a pacman failure into a sentence the person can act on.
fn explain(err: String) -> String {
    if err.contains("target not found") {
        "Zohara Agent is not in your update channel yet. Update the system first (Settings > Zohara Update), or switch to the alpha channel there.".into()
    } else if err.is_empty() {
        "Something went wrong. Try again.".into()
    } else {
        err
    }
}

/// Installs the package (administrator prompt). Uses the package lists already on the computer: a bare `pacman -Sy` is never
/// safe on Arch, so a missing package says to update first. The package takes the place of the older `zohara-ai` and
/// `zohara-chat`; `--ask 4` answers pacman's "remove the conflicting package?" with yes, which `--noconfirm` alone refuses.
pub fn install() -> Result<(), String> {
    run(Command::new("pkexec").args(INSTALL)).map_err(explain)
}

const INSTALL: [&str; 7] = ["pacman", "-S", "--needed", "--noconfirm", "--ask", "4", PACKAGE];

/// The command that updates only this package. The package lists are refreshed first only when the computer's mirror is pinned
/// to an approved day (then a refresh changes nothing official); on any other computer a bare `pacman -Sy` is never safe on
/// Arch, so the lists already there are used and Zohara Update is the place that refreshes them.
fn update_args(pinned: bool) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    if pinned && crate::sysupdate::manifest::sync_args_safe(&["-Sy", "--noconfirm"], true) {
        s(&["sh", "-c", "pacman -Sy --noconfirm --disable-download-timeout && pacman -S --noconfirm --needed zohara-agent"])
    } else {
        s(&["pacman", "-S", "--noconfirm", "--needed", PACKAGE])
    }
}

/// Updates just Zohara Agent (administrator prompt), separately from the system update. Returns (version before, version after).
pub fn update() -> Result<(Option<String>, Option<String>), String> {
    let before = version();
    let pinned = crate::sysupdate::manifest::current_pinned_date().is_some();
    run(Command::new("pkexec").args(update_args(pinned))).map_err(explain)?;
    Ok((before, version()))
}

/// Removes the package (administrator prompt). Chats, projects and settings in the home folder stay.
pub fn remove() -> Result<(), String> {
    run(Command::new("pkexec").args(["pacman", "-R", "--noconfirm", PACKAGE])).map_err(explain)
}

/// Starts the app, detached from Settings.
pub fn open() -> Result<(), String> {
    Command::new(PROGRAM)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| "The app could not be started.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_read_from_pacman_output() {
        assert_eq!(parse_version("zohara-agent 0.1.0-1\n").as_deref(), Some("0.1.0-1"));
        assert_eq!(parse_version("other-pkg 1.0-1\n"), None);
        assert_eq!(parse_version("zohara-ai 0.1.0-1\n"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn the_offered_version_is_read_from_pacman_info() {
        let si = "Repository      : zohara-alpha\nName            : zohara-agent\nVersion         : 0.1.0-2\nDescription     : x: y\n";
        assert_eq!(parse_si_version(si).as_deref(), Some("0.1.0-2"));
        assert_eq!(parse_si_version("Name : zohara-agent\n"), None);
    }

    #[test]
    fn an_update_never_refreshes_the_lists_unless_the_day_is_pinned() {
        let plain = update_args(false);
        assert_eq!(plain, vec!["pacman", "-S", "--noconfirm", "--needed", "zohara-agent"]);
        assert!(!update_args(false).join(" ").contains("-Sy"));
        let pinned = update_args(true);
        assert_eq!(pinned[0], "sh");
        assert!(pinned[2].contains("pacman -Sy") && pinned[2].ends_with("zohara-agent"));
    }

    #[test]
    fn a_missing_package_points_to_updates() {
        assert!(explain("error: target not found: zohara-agent".into()).contains("Zohara Update"));
        assert_eq!(explain("boom".into()), "boom");
        assert!(!explain(String::new()).is_empty());
    }
}
