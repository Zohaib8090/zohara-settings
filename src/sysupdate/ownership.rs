//! Which pacman updates are Zohara Store's and which are this page's.
//!
//! The Store handles applications; Settings handles the system. Of pacman's packages:
//!
//! - an app from Chaotic-AUR that the person installed on purpose is the **Store's**: it is not listed here and the system
//!   update leaves it alone;
//! - a package Zohara ships (`data/shipped-packages.txt`) is the **system's**, until the person removes it. Installed again
//!   after that, it is the Store's;
//! - Zohara's own packages are always the system's;
//! - apps from the official Arch repositories are built for the approved day, so they **move with the system** (holding
//!   them back while their libraries change would break them). They are counted on the page, not listed;
//! - a Store app that would stop the system update (a dependency would break) is updated with it, and the page says so.
//!
//! The Store has the same rule in its own code (the two programs share none).

use std::collections::{HashMap, HashSet};
use std::process::{Command, Stdio};

const SHIPPED: &str = include_str!("../../data/shipped-packages.txt");
/// The repository whose apps follow their own releases, not the approved day.
const STORE_REPO: &str = "chaotic-aur";
const OFFICIAL: [&str; 3] = ["core", "extra", "multilib"];

pub fn shipped() -> HashSet<&'static str> {
    SHIPPED.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

/// Packages `/var/log/pacman.log` says were removed at least once.
pub fn removed_once(log: &str) -> HashSet<String> {
    log.lines()
        .filter_map(|l| l.split_once("] [ALPM] removed ")?.1.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

/// `pacman -Sl` lines (`repo name version …`) -> name to repository. The first repository that has a name wins, as in pacman.
pub fn repos_of(sl: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for l in sl.lines() {
        let mut f = l.split_whitespace();
        if let (Some(repo), Some(name)) = (f.next(), f.next()) {
            m.entry(name.to_string()).or_insert_with(|| repo.to_string());
        }
    }
    m
}

/// What is known about this computer's packages.
#[derive(Debug, Default)]
pub struct Facts {
    pub explicit: HashSet<String>,
    pub repo: HashMap<String, String>,
    pub removed: HashSet<String>,
}

impl Facts {
    /// Installed on purpose by the person: not one of Zohara's, and not as shipped.
    pub fn persons_own(&self, name: &str) -> bool {
        !name.starts_with("zohara-") && self.explicit.contains(name) && (!shipped().contains(name) || self.removed.contains(name))
    }

    /// The Store updates this one.
    pub fn stores(&self, name: &str) -> bool {
        self.persons_own(name) && self.repo.get(name).is_some_and(|r| r == STORE_REPO)
    }

    /// The person's own package from the official repositories: it moves with the system.
    pub fn moves_with_system(&self, name: &str) -> bool {
        self.persons_own(name) && self.repo.get(name).is_some_and(|r| OFFICIAL.contains(&r.as_str()))
    }
}

fn output(args: &[&str]) -> String {
    Command::new("pacman").args(args).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Reads this computer. `db_args` point pacman at the package lists to ask (the private copy made by the update check).
pub fn facts(db_args: &[&str]) -> Facts {
    let with = |op: &[&str]| output(&[db_args, op].concat());
    Facts {
        explicit: with(&["-Qeq"]).lines().map(|l| l.trim().to_string()).collect(),
        repo: repos_of(&with(&["-Sl"])),
        removed: removed_once(&std::fs::read_to_string("/var/log/pacman.log").unwrap_or_default()),
    }
}

/// Which of `names` have an entry in the application menu.
pub fn with_launcher(names: &[String]) -> HashSet<String> {
    if names.is_empty() {
        return HashSet::new();
    }
    let args: Vec<&str> = std::iter::once("-Ql").chain(names.iter().map(String::as_str)).collect();
    output(&args)
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(_, p)| p.starts_with("/usr/share/applications/") && p.ends_with(".desktop"))
        .filter(|(_, p)| std::fs::read_to_string(p).is_ok_and(|t| shown_in_menu(&t)))
        .map(|(n, _)| n.to_string())
        .collect()
}

fn shown_in_menu(desktop: &str) -> bool {
    !desktop.lines().take_while(|l| !l.starts_with("[Desktop Action")).any(|l| matches!(l.trim(), "NoDisplay=true" | "Hidden=true"))
}

/// Of the `held` apps, those pacman's complaint names as being in the way of the upgrade.
pub fn in_the_way(complaint: &str, held: &[String]) -> Vec<String> {
    held.iter()
        .filter(|h| {
            complaint.lines().any(|l| {
                // "installing x (2) breaks dependency 'x=1' required by APP"
                l.split_once("required by ").is_some_and(|(before, who)| {
                    who.trim() == h.as_str()
                        // "unable to satisfy dependency 'APP>=2' required by y"
                        || before.split('\'').nth(1).is_some_and(|d| d.split(['<', '>', '=']).next() == Some(h.as_str()))
                })
            })
        })
        .cloned()
        .collect()
}

/// Holds back as many of `wanted` as the upgrade allows. `try_with(held)` is a dry run: `Err` carries pacman's complaint.
/// Returns (held back, must be updated with the system).
pub fn settle(wanted: Vec<String>, try_with: impl Fn(&[String]) -> Result<(), String>) -> (Vec<String>, Vec<String>) {
    let (mut held, mut forced) = (wanted, Vec::new());
    while !held.is_empty() {
        let Err(complaint) = try_with(&held) else { break };
        let blocking = in_the_way(&complaint, &held);
        if blocking.is_empty() {
            // a failure that holding apps back does not explain: the update itself will say it
            break;
        }
        held.retain(|h| !blocking.contains(h));
        forced.extend(blocking);
    }
    (held, forced)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn facts() -> Facts {
        Facts {
            explicit: s(&["brave-origin-bin", "claude-desktop", "vlc", "zohara-store", "mesa"]).into_iter().collect(),
            repo: repos_of("extra vlc 1\nextra mesa 1\nchaotic-aur brave-origin-bin 1\nchaotic-aur claude-desktop 1\nchaotic-aur vlc 2\nchaotic-aur libdep 1\nzohara-alpha zohara-store 1\n"),
            removed: HashSet::new(),
        }
    }

    #[test]
    fn shipped_apps_are_the_systems_until_removed_once() {
        let mut f = facts();
        assert!(shipped().contains("brave-origin-bin"));
        assert!(!f.stores("brave-origin-bin"));
        f.removed = removed_once("[2026-12-01T10:00:00+0500] [ALPM] removed brave-origin-bin (1:1.0-1)\n[2026-12-01T10:01:00+0500] [ALPM] installed brave-origin-bin (1:1.1-1)\n");
        assert!(f.stores("brave-origin-bin"));
    }

    #[test]
    fn apps_the_person_added() {
        let f = facts();
        assert!(f.stores("claude-desktop"));
        assert!(!f.stores("vlc"), "the official repository wins over chaotic-aur");
        assert!(f.moves_with_system("vlc"));
        assert!(!f.moves_with_system("mesa"), "shipped");
        assert!(!f.stores("libdep"), "only a dependency");
        assert!(!f.stores("zohara-store"));
    }

    #[test]
    fn only_apps_that_block_the_upgrade_are_taken_along() {
        let complaint = "error: failed to prepare transaction (could not satisfy dependencies)\n:: installing icu (79-1) breaks dependency 'icu=78' required by claude-desktop\n";
        let (held, forced) = settle(s(&["claude-desktop", "visual-studio-code-bin"]), |h| if h.contains(&"claude-desktop".to_string()) { Err(complaint.into()) } else { Ok(()) });
        assert_eq!(held, s(&["visual-studio-code-bin"]));
        assert_eq!(forced, s(&["claude-desktop"]));
        assert_eq!(in_the_way(":: unable to satisfy dependency 'tool>=2' required by plasma-desktop", &s(&["tool", "too"])), s(&["tool"]));
        let (held, forced) = settle(s(&["a"]), |_| Err("error: something else".into()));
        assert_eq!((held, forced), (s(&["a"]), s(&[])));
    }
}
