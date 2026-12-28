//! The terminal each desktop opens for its shortcut and for programs that need one. Every desktop keeps it in a place of its own.

use super::{cinnamon, toml_file, zohara, Value};
use crate::backend::desktop_env::Desktop;
use std::path::{Path, PathBuf};

const CINNAMON: &str = "org.cinnamon.desktop.default-applications.terminal";

/// The program's name now, without a folder: `kitty`.
pub fn current(desktop: Desktop) -> Option<String> {
    let text = match desktop {
        Desktop::Plasma => None,
        Desktop::Cinnamon => cinnamon::get(CINNAMON, "exec").and_then(cinnamon::to_value).and_then(|v| v.text().map(str::to_string)),
        Desktop::Xfce => std::fs::read_to_string(helpers_rc()).ok().and_then(|t| chosen(&t)).or(Some("xfce4-terminal".into())),
        Desktop::Zohara => toml_file::read(&zohara::compositor_text(), "programs", "terminal").and_then(|v| v.text().map(str::to_string)),
    }?;
    Some(name(&text).to_string()).filter(|n| !n.is_empty())
}

pub fn save(desktop: Desktop, program: &str) -> Result<(), String> {
    let short = name(program);
    match desktop {
        Desktop::Plasma => Err("Plasma keeps it elsewhere.".into()),
        Desktop::Cinnamon => {
            cinnamon::set(CINNAMON, "exec", &cinnamon::quote(short))?;
            cinnamon::set(CINNAMON, "exec-arg", &cinnamon::quote(before_a_command(short)))
        }
        Desktop::Xfce => {
            if !Path::new("/usr/share/xfce4/helpers").join(format!("{short}.desktop")).is_file() {
                return Err(format!("Xfce does not know {short} as a terminal."));
            }
            let file = helpers_rc();
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&file, with_terminal(&text, short)).map_err(|e| e.to_string())
        }
        Desktop::Zohara => zohara::change_compositor(&[("programs", "terminal", Some(Value::from(short)))]),
    }
}

fn name(program: &str) -> &str {
    program.split_whitespace().next().unwrap_or("").rsplit('/').next().unwrap_or("")
}

/// What stands before the command a terminal is to run.
fn before_a_command(terminal: &str) -> &'static str {
    match terminal {
        "gnome-terminal" | "kgx" | "ptyxis" | "velocitty" | "foot" | "kitty" => "--",
        "xfce4-terminal" | "terminator" | "mate-terminal" => "-x",
        _ => "-e",
    }
}

fn helpers_rc() -> PathBuf {
    let config = match std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(d) if d.is_absolute() => d,
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"),
    };
    config.join("xfce4/helpers.rc")
}

const KEY: &str = "TerminalEmulator=";

fn chosen(text: &str) -> Option<String> {
    text.lines().find_map(|l| l.strip_prefix(KEY)).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// The file with that one line changed or added.
fn with_terminal(text: &str, terminal: &str) -> String {
    let line = format!("{KEY}{terminal}");
    let mut lines: Vec<&str> = text.lines().collect();
    match lines.iter().position(|l| l.starts_with(KEY)) {
        Some(i) => lines[i] = &line,
        None => lines.push(&line),
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_terminals_line_changes() {
        let text = "WebBrowser=firefox\nTerminalEmulator=xterm\n# mine\n";
        assert_eq!(chosen(text).as_deref(), Some("xterm"));
        assert_eq!(with_terminal(text, "kitty"), "WebBrowser=firefox\nTerminalEmulator=kitty\n# mine\n");
        assert_eq!(with_terminal("", "kitty"), "TerminalEmulator=kitty\n");
        assert_eq!(chosen("TerminalEmulatorDismissed=true\n"), None);
    }

    #[test]
    fn a_program_is_known_by_its_name() {
        assert_eq!(name("/usr/bin/kitty --single-instance"), "kitty");
        assert_eq!(name("foot"), "foot");
        assert_eq!(name(""), "");
        assert_eq!((before_a_command("konsole"), before_a_command("gnome-terminal")), ("-e", "--"));
    }
}
