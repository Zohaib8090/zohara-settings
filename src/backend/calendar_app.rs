//! Zohara Calendar: is it here, can this computer have it, and installing it. Nothing installs it by itself: only the
//! person's press on Settings > Default apps > Calendar does.
//!
//! Everything here blocks (pacman, the administrator prompt), so callers run it with `worker::in_background`.

use std::process::{Command, Stdio};

pub const PACKAGE: &str = "zohara-calendar";
/// Its launcher, which is also how the app is recognised when it was not installed as a package.
pub const LAUNCHER: &str = "os.zohara.Calendar.desktop";

/// Whether this computer can have it, going by the package lists already on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Ready,
    /// The update channel does not have it (yet).
    NotYet,
    /// There is no list of Zohara's packages on this computer, as on a fresh install before the first update check.
    NoLists,
}

/// Reads `pacman -Sl` (`repository name version …`). Only Zohara's own repositories count: a package that happens to have
/// the same name elsewhere is somebody else's. The first repository with the name is the one pacman would install from.
fn offer_from(lists: &str) -> Offer {
    let mut zohara_known = false;
    for line in lists.lines() {
        let mut f = line.split_whitespace();
        let (Some(repository), Some(name)) = (f.next(), f.next()) else { continue };
        let ours = repository.starts_with("zohara");
        zohara_known |= ours;
        if name == PACKAGE {
            return if ours { Offer::Ready } else { Offer::NotYet };
        }
    }
    if zohara_known { Offer::NotYet } else { Offer::NoLists }
}

pub fn offer() -> Offer {
    let out = Command::new("pacman").arg("-Sl").env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output();
    offer_from(&out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
}

/// The package lists already on the computer are used: a bare `pacman -Sy` is never safe on Arch.
const INSTALL: [&str; 5] = ["pacman", "-S", "--needed", "--noconfirm", PACKAGE];

/// What the end of the install, run through the administrator prompt, means.
fn outcome(code: Option<i32>, stderr: &str) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err("Administrator approval was not given.".into()),
        _ if stderr.contains("target not found") => Err("Your update channel does not have it yet.".into()),
        _ if stderr.contains("unable to lock database") => Err("Another update or installation is running. Wait for it to finish, then try again.".into()),
        _ if stderr.contains("failed retrieving file") || stderr.contains("failed to retrieve") => {
            Err("The download did not work. Check the internet connection, then try again.".into())
        }
        _ => match stderr.lines().rev().map(str::trim).find(|l| !l.is_empty()) {
            Some(last) => Err(last.to_string()),
            None => Err("Something went wrong. Try again.".into()),
        },
    }
}

pub fn install() -> Result<(), String> {
    let out = Command::new("pkexec")
        .args(INSTALL)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    outcome(out.status.code(), &String::from_utf8_lossy(&out.stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_ready_when_a_zohara_channel_has_it() {
        assert_eq!(offer_from("core glibc 2-1 [installed]\nzohara-stable zohara-calendar 0.1.0-1\n"), Offer::Ready);
        assert_eq!(offer_from("zohara-alpha zohara-calendar 0.1.0-1 [installed]\n"), Offer::Ready);
    }

    #[test]
    fn a_channel_without_it_says_not_yet() {
        assert_eq!(offer_from("core glibc 2-1\nzohara-stable zohara-store 1-1\n"), Offer::NotYet);
        // a longer name is another package
        assert_eq!(offer_from("zohara-stable zohara-calendar-sync 1-1\n"), Offer::NotYet);
    }

    #[test]
    fn the_same_name_from_somebody_else_is_never_offered() {
        assert_eq!(offer_from("zohara-stable zohara-store 1-1\nchaotic-aur zohara-calendar 9-1\n"), Offer::NotYet);
        // pacman would take the first one, so this must not be offered either
        assert_eq!(offer_from("chaotic-aur zohara-calendar 9-1\nzohara-stable zohara-calendar 1-1\n"), Offer::NotYet);
    }

    #[test]
    fn a_computer_without_zohara_lists_is_told_to_check_for_updates() {
        assert_eq!(offer_from(""), Offer::NoLists);
        assert_eq!(offer_from("core glibc 2-1\nextra vlc 3-1\n"), Offer::NoLists);
    }

    #[test]
    fn only_the_one_fixed_package_is_installed_and_the_lists_are_not_refreshed() {
        assert_eq!(INSTALL, ["pacman", "-S", "--needed", "--noconfirm", "zohara-calendar"]);
    }

    #[test]
    fn failures_are_said_in_plain_words() {
        assert!(outcome(Some(0), "warning: something").is_ok());
        assert!(outcome(Some(126), "").unwrap_err().contains("approval"));
        assert!(outcome(Some(1), "error: target not found: zohara-calendar\n").unwrap_err().contains("not have it yet"));
        assert!(outcome(Some(1), "error: failed to init transaction (unable to lock database)\n").unwrap_err().contains("Another update"));
        assert!(outcome(Some(1), "error: failed retrieving file 'x' from y\n").unwrap_err().contains("internet"));
        assert_eq!(outcome(Some(1), "error: one\nerror: two\n\n").unwrap_err(), "error: two");
        assert!(!outcome(None, "").unwrap_err().is_empty());
    }
}
