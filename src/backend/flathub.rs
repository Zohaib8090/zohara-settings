//! Flathub, which Flatpak may know **twice**: once for the whole computer and once for this person. Every command that
//! only says `flathub` then fails ("Remote 'flathub' found in multiple installations"), so each one here names which.

use std::process::{Command, Stdio};

const URL: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// One place Flathub is set up in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Remote {
    /// `--system` or `--user`
    pub scope: &'static str,
    pub on: bool,
}

/// `flatpak remotes --show-disabled --columns=name,options`: lines like `flathub<TAB>user,disabled`. The computer-wide one
/// comes first.
pub fn parse(text: &str) -> Vec<Remote> {
    let mut found: Vec<Remote> = text
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            if f.next()? != "flathub" {
                return None;
            }
            let options: Vec<&str> = f.next()?.split(',').collect();
            let scope = if options.contains(&"system") { "--system" } else if options.contains(&"user") { "--user" } else { return None };
            Some(Remote { scope, on: !options.contains(&"disabled") })
        })
        .collect();
    found.sort_by_key(|r| r.scope != "--system");
    found
}

/// Where Flathub is set up; empty when it is not (or Flatpak is missing).
pub fn remotes() -> Vec<Remote> {
    Command::new("flatpak")
        .args(["remotes", "--show-disabled", "--columns=name,options"])
        .stdin(Stdio::null())
        .output()
        .map(|o| parse(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// The commands that make the switch show `on`: every copy follows it; with none yet, the computer-wide one is added.
pub fn switch_commands(found: &[Remote], on: bool) -> Vec<Vec<&'static str>> {
    if found.is_empty() {
        return if on { vec![vec!["remote-add", "--system", "--if-not-exists", "flathub", URL]] } else { Vec::new() };
    }
    let change = if on { "--enable" } else { "--disable" };
    found.iter().filter(|r| r.on != on).map(|r| vec!["remote-modify", r.scope, change, "flathub"]).collect()
}

fn run(args: &[&str]) -> Result<(), String> {
    let out = Command::new("flatpak").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|_| "Flatpak could not be started.".to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(explain(&String::from_utf8_lossy(&out.stderr)))
    }
}

/// What to tell the person, from what flatpak printed.
pub fn explain(stderr: &str) -> String {
    let low = stderr.to_lowercase();
    if ["not authorized", "not allowed", "authentication", "dismissed"].iter().any(|w| low.contains(w)) {
        return "Administrator approval was not given.".into();
    }
    if ["could not resolve", "couldn't resolve", "could not connect", "network is unreachable", "timed out"].iter().any(|w| low.contains(w)) {
        return "Flathub could not be reached. Check your internet connection.".into();
    }
    let line = stderr.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.is_empty() {
        "Something went wrong. Try again.".into()
    } else {
        line.chars().take(200).collect()
    }
}

/// Turns Flathub on or off everywhere it is set up. The computer-wide change goes first (it may ask for the password), so a
/// refusal leaves everything as it was.
pub fn switch(on: bool) -> Result<(), String> {
    for c in switch_commands(&remotes(), on) {
        run(&c)?;
    }
    Ok(())
}

/// Which copy to install from: the computer-wide one when it is on, else this person's.
pub fn scope_to_use(found: &[Remote]) -> Option<&'static str> {
    found.iter().find(|r| r.on).map(|r| r.scope)
}

/// Installs a Flathub app, naming the copy of Flathub. `turn_on`: add or switch on Flathub first if no copy is usable
/// (an installer that skipped it offline, or a switch that was left off).
pub fn install(app_id: &str, turn_on: bool) -> Result<(), String> {
    let mut found = remotes();
    if scope_to_use(&found).is_none() && turn_on {
        // one copy is enough: the first (computer-wide) one
        let first: Vec<Remote> = found.iter().take(1).copied().collect();
        for c in switch_commands(&first, true) {
            run(&c)?;
        }
        found = remotes();
    }
    let Some(scope) = scope_to_use(&found) else {
        return Err("Flathub is turned off. Turn it on in Apps > App sources.".into());
    };
    run(&["install", scope, "-y", "--noninteractive", "flathub", app_id])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM_ON: Remote = Remote { scope: "--system", on: true };
    const USER_ON: Remote = Remote { scope: "--user", on: true };
    const SYSTEM_OFF: Remote = Remote { scope: "--system", on: false };
    const USER_OFF: Remote = Remote { scope: "--user", on: false };

    #[test]
    fn both_copies_are_seen_with_the_computer_wide_one_first() {
        let found = parse("flathub\tuser,disabled\nartcraft\tuser,no-enumerate\nflathub-beta\tsystem\nflathub\tsystem\n");
        assert_eq!(found, [SYSTEM_ON, USER_OFF]);
        assert!(parse("").is_empty());
    }

    #[test]
    fn the_switch_changes_every_copy_that_differs() {
        assert_eq!(switch_commands(&[SYSTEM_ON, USER_ON], false), [vec!["remote-modify", "--system", "--disable", "flathub"], vec!["remote-modify", "--user", "--disable", "flathub"]]);
        assert_eq!(switch_commands(&[SYSTEM_ON, USER_OFF], true), [vec!["remote-modify", "--user", "--enable", "flathub"]]);
        assert!(switch_commands(&[SYSTEM_OFF], false).is_empty());
        assert_eq!(switch_commands(&[], true)[0][..2], ["remote-add", "--system"]);
        assert!(switch_commands(&[], false).is_empty());
    }

    #[test]
    fn installing_names_a_copy_that_is_on() {
        assert_eq!(scope_to_use(&[SYSTEM_ON, USER_ON]), Some("--system"));
        assert_eq!(scope_to_use(&[SYSTEM_OFF, USER_ON]), Some("--user"));
        assert_eq!(scope_to_use(&[SYSTEM_OFF, USER_OFF]), None);
    }

    #[test]
    fn errors_say_what_really_happened() {
        assert_eq!(explain("error: Flatpak system operation ConfigureRemote not allowed for user"), "Administrator approval was not given.");
        assert!(explain("error: Could not resolve hostname").contains("internet"));
        assert_eq!(explain("x\nerror: Remote 'flathub' found in multiple installations\n"), "error: Remote 'flathub' found in multiple installations");
    }

    /// Real flatpak: needs both copies set up (run in a container).
    #[test]
    #[ignore]
    fn live_the_switch_works_with_two_copies() {
        assert_eq!(remotes().len(), 2, "the test setup needs Flathub twice");
        switch(false).expect("off");
        assert!(remotes().iter().all(|r| !r.on));
        assert!(install("org.example.DoesNotExist", false).unwrap_err().contains("turned off"));
        switch(true).expect("on");
        assert!(remotes().iter().all(|r| r.on));
        let e = install("org.example.DoesNotExist", false).unwrap_err();
        assert!(!e.contains("multiple installations"), "{e}");
    }
}
