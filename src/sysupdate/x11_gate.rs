//! Plasma's X11 session is going away: KDE removed it in Plasma 6.8, so the update that brings 6.8 removes it from this
//! computer. Nobody loses it without being told, and nobody loses it while they are using it:
//!
//! - it is on the sign-in screen and no update removes it yet: say that it is going away;
//! - the update on offer removes it: say so and ask before updating;
//! - someone is signed in to it: the system update waits until they sign in to something else.
//!
//! The same rule is checked again inside the administrator script (`updates::PINNED_ROOT_SCRIPT`), so a stale page cannot get
//! past it. Cinnamon and Xfce are separate desktops and are never blocked.

use std::path::Path;

/// The sign-in screen's entry for Plasma (X11), from the package `plasma-x11-session`.
pub const SESSION_ENTRY: &str = "/usr/share/xsessions/plasmax11.desktop";

/// Process names that only exist while someone is signed in to Plasma (X11). The kernel keeps 15 characters of a name.
const SESSION_PROCESSES: [&str; 2] = ["kwin_x11", "startplasma-x11"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Gate {
    /// Nothing to say.
    #[default]
    Clear,
    /// Plasma (X11) can be signed in to here, and a later update will remove it.
    Coming,
    /// The update on offer removes Plasma (X11): ask first.
    Warn,
    /// The update on offer removes Plasma (X11) and someone is signed in to it: it waits.
    Blocked,
}

/// `removes`: the update on offer takes Plasma's X11 window manager away. `entry`: Plasma (X11) is on the sign-in screen.
/// `in_use`: someone is signed in to it now.
pub fn decide(removes: bool, entry: bool, in_use: bool) -> Gate {
    match (removes, entry, in_use) {
        (true, _, true) => Gate::Blocked,
        (true, true, false) => Gate::Warn,
        (true, false, false) => Gate::Clear,
        (false, true, _) | (false, false, true) => Gate::Coming,
        (false, false, false) => Gate::Clear,
    }
}

/// Who is signed in to Plasma (X11), as user numbers, read from a `/proc` folder.
pub fn users_under(proc_dir: &Path) -> Vec<u32> {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(proc_dir) else { return Vec::new() };
    let mut users: Vec<u32> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter(|e| std::fs::read_to_string(e.path().join("comm")).is_ok_and(|name| SESSION_PROCESSES.contains(&name.trim_end())))
        .filter_map(|e| e.metadata().ok().map(|m| m.uid()))
        .collect();
    users.sort_unstable();
    users.dedup();
    users
}

/// Whether any person on this computer is signed in to Plasma (X11).
pub fn in_use_under(proc_dir: &Path) -> bool {
    !users_under(proc_dir).is_empty()
}

/// Plasma (X11) is in use, but not by the account running this program: signing out here would not help.
pub fn only_others(users: &[u32], me: u32) -> bool {
    !users.is_empty() && !users.contains(&me)
}

/// `only_others` for this computer now.
pub fn held_by_another_account() -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(me) = std::fs::metadata("/proc/self").map(|m| m.uid()) else { return false };
    only_others(&users_under(Path::new("/proc")), me)
}

pub const OTHER_ACCOUNT: &str = "Another account on this computer is signed in to Plasma (X11), and this update removes it, so the system update is waiting.\n\nSign that account out (or restart the computer), then check for updates again.";

/// The gate for this computer now. `removes` comes from the update check.
pub fn current(removes: bool) -> Gate {
    decide(removes, Path::new(SESSION_ENTRY).exists(), in_use_under(Path::new("/proc")))
}

// ── Afterwards: the sign-in screen must not point at a session that is gone ────

/// `Session=` lines that open Plasma (X11) are changed to `wayland`; `None` when nothing had to change.
pub fn repoint(text: &str, wayland: &str) -> Option<String> {
    let mut changed = false;
    let out: String = text
        .split('\n')
        .map(|line| match line.split_once('=') {
            Some((key, value)) if key.trim() == "Session" => {
                let file = value.trim().rsplit('/').next().unwrap_or("");
                if file == "plasmax11" || file == "plasmax11.desktop" {
                    changed = true;
                    format!("Session={wayland}")
                } else {
                    line.to_string()
                }
            }
            _ => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    changed.then_some(out)
}

/// Runs as root (`zohara-settings --leave-plasma-x11`, from the update script after the X11 packages are removed): automatic
/// sign-in and the sign-in screen's remembered choice move to Plasma (Wayland).
pub fn root_leave() -> Result<usize, String> {
    let mut files: Vec<(std::path::PathBuf, &str)> = vec![("/etc/sddm.conf".into(), "plasma")];
    if let Ok(dir) = std::fs::read_dir("/etc/sddm.conf.d") {
        files.extend(dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "conf")).map(|p| (p, "plasma")));
    }
    files.push(("/var/lib/sddm/state.conf".into(), "/usr/share/wayland-sessions/plasma.desktop"));
    let mut changed = 0;
    let mut failed = Vec::new();
    for (path, wayland) in files {
        match repoint_file(&path, wayland) {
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

fn repoint_file(path: &Path, wayland: &str) -> std::io::Result<bool> {
    rewrite_file(path, |text| repoint(text, wayland))
}

/// Changes one file through a new file beside it (so a full disk cannot leave it cut off), keeping its owner and mode. Anything
/// that is not a plain file is left alone: root must not follow a link out of a folder another account can write to.
/// `change` returns the new text, or nothing when the file is fine as it is.
pub(crate) fn rewrite_file(path: &Path, change: impl FnOnce(&str) -> Option<String>) -> std::io::Result<bool> {
    use std::io::Write;
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Ok(false) };
    if !meta.file_type().is_file() {
        return Ok(false);
    }
    let Some(new) = change(&std::fs::read_to_string(path)?) else { return Ok(false) };
    let mut name = path.as_os_str().to_owned();
    name.push(".zohara-new");
    let tmp = std::path::PathBuf::from(name);
    let _ = std::fs::remove_file(&tmp);
    let result = (|| {
        // create_new never follows a link that appeared in between
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(new.as_bytes())?;
        f.set_permissions(meta.permissions())?;
        std::os::unix::fs::fchown(&f, Some(meta.uid()), Some(meta.gid()))?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map(|()| true)
}

impl Gate {
    pub fn title(self) -> &'static str {
        match self {
            Gate::Clear => "",
            Gate::Coming => "Plasma (X11) is going away",
            Gate::Warn => "This update removes Plasma (X11)",
            Gate::Blocked => "Leave Plasma (X11) before updating",
        }
    }

    pub fn explanation(self) -> &'static str {
        match self {
            Gate::Clear => "",
            Gate::Coming => "KDE removed the X11 session in Plasma 6.8, so a coming update removes Plasma (X11) from this computer. Sign in with Plasma (Wayland) from now on. If you need a full X11 desktop, add Cinnamon or Xfce below.",
            Gate::Warn => "Plasma 6.8 has no X11 session, so Plasma (X11) leaves the sign-in screen with this update. Your files stay. Afterwards sign in with Plasma (Wayland). If you need a full X11 desktop, add Cinnamon or Xfce below first.",
            Gate::Blocked => "Plasma (X11) is in use on this computer, and this update removes it, so the system update is waiting.\n\n1. If you need a full X11 desktop, add Cinnamon or Xfce below.\n2. Sign out.\n3. On the sign-in screen, open the Desktop Session menu (bottom left) and choose Plasma (Wayland), Cinnamon or Xfce.\n4. Come back here and update.",
        }
    }

    pub fn blocks_update(self) -> bool {
        self == Gate::Blocked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_loses_the_session_they_are_using() {
        assert_eq!(decide(true, true, true), Gate::Blocked);
        // signed in even though the login entry is already gone (a half-done earlier update)
        assert_eq!(decide(true, false, true), Gate::Blocked);
        assert!(decide(true, true, true).blocks_update());
    }

    #[test]
    fn those_who_can_pick_it_are_asked_first() {
        assert_eq!(decide(true, true, false), Gate::Warn);
        assert!(!Gate::Warn.blocks_update());
    }

    #[test]
    fn those_who_never_had_it_see_nothing() {
        // a fresh install has kwin-x11 but no Plasma (X11) entry
        assert_eq!(decide(true, false, false), Gate::Clear);
        assert_eq!(decide(false, false, false), Gate::Clear);
    }

    #[test]
    fn people_are_told_before_the_update_exists() {
        assert_eq!(decide(false, true, false), Gate::Coming);
        assert_eq!(decide(false, true, true), Gate::Coming);
        assert!(!Gate::Coming.blocks_update());
    }

    #[test]
    fn sign_in_files_keep_their_mode_and_links_are_left_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("zohara-x11files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (real, link) = (dir.join("state.conf"), dir.join("link.conf"));
        std::fs::write(&real, "Session=plasmax11\n").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(!repoint_file(&link, "plasma").unwrap());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "Session=plasmax11\n");
        assert!(repoint_file(&real, "plasma").unwrap());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "Session=plasma\n");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!repoint_file(&dir.join("absent"), "plasma").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signing_out_only_helps_when_it_is_your_own_session() {
        assert!(!only_others(&[], 1000));
        assert!(!only_others(&[1000, 1001], 1000));
        assert!(only_others(&[1001], 1000));
    }

    #[test]
    fn sign_in_settings_move_to_wayland_and_nothing_else_changes() {
        let auto = "[Autologin]\nUser=a\nSession=plasmax11\nRelogin=false\n";
        assert_eq!(repoint(auto, "plasma").unwrap(), "[Autologin]\nUser=a\nSession=plasma\nRelogin=false\n");
        let last = "[Last]\nSession=/usr/share/xsessions/plasmax11.desktop\nUser=a\n";
        assert_eq!(repoint(last, "/usr/share/wayland-sessions/plasma.desktop").unwrap(), "[Last]\nSession=/usr/share/wayland-sessions/plasma.desktop\nUser=a\n");
        for untouched in ["Session=plasma\n", "Session=cinnamon.desktop\n", "Session=/usr/share/xsessions/xfce.desktop", "# Session=plasmax11\n", "Current=plasmax11\n", ""] {
            assert_eq!(repoint(untouched, "plasma"), None, "{untouched:?}");
        }
    }

    #[test]
    fn finds_a_signed_in_session_in_proc() {
        let dir = std::env::temp_dir().join(format!("zohara-x11gate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let add = |sub: &str, comm: &str| {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
            std::fs::write(dir.join(sub).join("comm"), format!("{comm}\n")).unwrap();
        };
        add("10", "kwin_wayland");
        add("11", "Xwayland");
        add("12", "cinnamon");
        add("self", "kwin_x11"); // not a process folder
        assert!(!in_use_under(&dir), "Wayland and Cinnamon are never blocked");
        add("13", "startplasma-x11");
        assert!(in_use_under(&dir));
        std::fs::remove_dir_all(dir.join("13")).unwrap();
        add("14", "kwin_x11");
        assert!(in_use_under(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
