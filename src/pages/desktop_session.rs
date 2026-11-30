//! Personalization > Desktop: which desktop the next sign-in starts. Shown only when Zohara's own session is installed.

use crate::backend::desktop_session::{self as session, Desktop};
use crate::backend::worker::in_background;
use adw::prelude::*;
use libadwaita as adw;

/// The choice made on this page, so that it can be shown again (the sign-in screen's own memory is not readable).
fn memory() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config/zohara/next-desktop"))
}

fn remembered() -> Option<Desktop> {
    std::fs::read_to_string(memory()?).ok().and_then(|t| Desktop::from_entry(&t))
}

fn remember(d: Desktop) {
    if let Some(path) = memory() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, d.id());
    }
}

fn use_desktop(d: Desktop) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = std::process::Command::new("pkexec").arg(me).args(["--use-desktop", d.id()]).output().map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err("Administrator approval was not given.".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

pub fn open(parent_row: &adw::ActionRow) {
    let content = super::personalization::dialog_content_box();

    let group = adw::PreferencesGroup::new();
    group.set_title("At the next sign-in");
    group.set_description(Some("Your files and programs are the same in both. Nothing changes until you sign out or restart."));

    let now = adw::ActionRow::new();
    now.set_title("In use now");
    now.set_subtitle(session::running().title());
    group.add(&now);

    let row = adw::ComboRow::new();
    row.set_title("Desktop");
    let names = Desktop::ALL.map(Desktop::title);
    row.set_model(Some(&gtk4::StringList::new(&names)));
    let current = session::chosen(remembered());
    let index = |d: Desktop| Desktop::ALL.iter().position(|x| *x == d).unwrap_or(0) as u32;
    row.set_selected(index(current));
    row.set_subtitle("Choosing asks for the administrator password");
    group.add(&row);
    content.append(&group);

    let about = adw::PreferencesGroup::new();
    about.set_title("About Zohara (experimental)");
    let early = adw::ActionRow::new();
    early.set_title("An early version");
    early.set_subtitle("Much of Plasma is not there yet: system tray, most settings pages and old X11 programs among it. If it cannot start, Plasma starts instead.");
    early.set_subtitle_lines(0);
    about.add(&early);
    let back = adw::ActionRow::new();
    back.set_title("Going back to Plasma");
    back.set_subtitle("Choose Plasma here, or on the sign-in screen open the session menu (bottom left). In Zohara, Ctrl+Alt+Backspace returns to the sign-in screen.");
    back.set_subtitle_lines(0);
    about.add(&back);
    content.append(&about);

    let shown = std::rc::Rc::new(std::cell::Cell::new(current));
    row.connect_selected_notify(move |r| {
        let Some(&wanted) = Desktop::ALL.get(r.selected() as usize) else { return };
        if wanted == shown.get() {
            return;
        }
        r.set_sensitive(false);
        r.set_subtitle("Applying…");
        let (r, shown) = (r.clone(), shown.clone());
        in_background(
            move || use_desktop(wanted),
            move |result| {
                match result {
                    Ok(()) => {
                        remember(wanted);
                        shown.set(wanted);
                        r.set_subtitle("Saved. Sign out or restart to switch");
                    }
                    Err(e) => {
                        r.set_subtitle(&format!("Not changed. {e}"));
                        r.set_selected(Desktop::ALL.iter().position(|x| *x == shown.get()).unwrap_or(0) as u32);
                    }
                }
                r.set_sensitive(true);
            },
        );
    });

    super::personalization::open_settings_window_sized(parent_row, "Desktop", &content, 560, 520);
}
