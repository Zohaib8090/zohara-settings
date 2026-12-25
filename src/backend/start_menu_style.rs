//! Which Start menu the taskbar has: Plasma's own, or the Zohara menu. The Zohara menu is a separate program
//! (zohara-shell); it is switched with its `zohara-menu` command, which also swaps the button on the taskbar.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

/// Every widget that is a Start menu button. Scripts that touch "the start menu" must know all of them.
pub const LAUNCHERS: [&str; 4] = ["org.kde.plasma.kickoff", "org.kde.plasma.kicker", "org.kde.plasma.kickerdash", "org.zohara.startbutton"];

/// A JavaScript condition: the widget type in `var` is a Start menu button.
pub fn is_launcher_js(var: &str) -> String {
    LAUNCHERS.map(|l| format!("{var} == \"{l}\"")).join(" || ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MenuStyle {
    Classic,
    Zohara,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The Zohara menu is not installed (or Plasma did not answer): only the classic menu can be had.
    Unavailable,
    Classic,
    Zohara,
}

/// `zohara-menu status` prints on, off or unavailable.
pub fn parse_status(out: &str) -> State {
    match out.trim() {
        "on" => State::Zohara,
        "off" => State::Classic,
        _ => State::Unavailable,
    }
}

fn command() -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("PATH").unwrap_or_default();
    // a copy installed for this person comes first, then one installed for everyone
    std::iter::once(PathBuf::from(home).join(".local/bin"))
        .chain(std::env::split_paths(&path))
        .map(|d| d.join("zohara-menu"))
        .find(|p| p.is_file())
}

pub fn state() -> State {
    let Some(cmd) = command() else { return State::Unavailable };
    Command::new(cmd).arg("status").output().map(|o| parse_status(&String::from_utf8_lossy(&o.stdout))).unwrap_or(State::Unavailable)
}

/// Switches the menu. Asking for the classic menu where the Zohara one is not installed is already done.
pub fn set(style: MenuStyle) -> Result<(), String> {
    let Some(cmd) = command() else {
        return match style {
            MenuStyle::Classic => Ok(()),
            MenuStyle::Zohara => Err("The Zohara menu is not installed.".to_string()),
        };
    };
    let arg = match style {
        MenuStyle::Zohara => "on",
        MenuStyle::Classic => "off",
    };
    let o = Command::new(cmd).arg(arg).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&o.stderr).trim().to_string();
    Err(if why.is_empty() { "The Start menu could not be changed.".to_string() } else { why })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_words_are_understood() {
        assert_eq!(parse_status("on\n"), State::Zohara);
        assert_eq!(parse_status("off\n"), State::Classic);
        assert_eq!(parse_status("unavailable\n"), State::Unavailable);
        assert_eq!(parse_status(""), State::Unavailable);
    }

    #[test]
    fn the_launcher_condition_names_every_button() {
        let js = is_launcher_js("t");
        for l in LAUNCHERS {
            assert!(js.contains(&format!("t == \"{l}\"")), "{l}");
        }
    }
}
