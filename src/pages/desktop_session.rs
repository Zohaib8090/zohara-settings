//! Personalization > Desktop: which desktop the next sign-in starts. Shown only when Zohara's own session is installed.

use crate::backend::desktop_session::{self as session, Desktop};
use crate::backend::worker::in_background;
use adw::prelude::*;
use libadwaita as adw;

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
    now.set_subtitle(session::known().map(Desktop::title).unwrap_or("Another desktop"));
    group.add(&now);

    let row = adw::ComboRow::new();
    row.set_title("Desktop");
    let names = Desktop::ALL.map(Desktop::title);
    row.set_model(Some(&gtk4::StringList::new(&names)));
    let first = session::shown_first();
    row.set_selected(Desktop::ALL.iter().position(|x| *x == first).unwrap_or(0) as u32);
    group.add(&row);

    // a button, and not applied on choosing: what the sign-in screen has in mind cannot be read, so applying what is
    // already shown must be possible
    let apply = adw::ActionRow::new();
    apply.set_title("Use at the next sign-in");
    apply.set_subtitle("Asks for the administrator password");
    let button = gtk4::Button::with_label("Apply");
    button.set_valign(gtk4::Align::Center);
    apply.add_suffix(&button);
    group.add(&apply);
    content.append(&group);

    {
        let (row, apply) = (row.clone(), apply.clone());
        button.connect_clicked(move |button| {
            let Some(&wanted) = Desktop::ALL.get(row.selected() as usize) else { return };
            button.set_sensitive(false);
            apply.set_subtitle("Applying…");
            let (apply, button) = (apply.clone(), button.clone());
            in_background(
                move || use_desktop(wanted),
                move |result| {
                    match result {
                        Ok(()) => apply.set_subtitle(&format!("Saved: {}. Sign out or restart to switch", wanted.title())),
                        Err(e) => apply.set_subtitle(&format!("Not changed. {e}")),
                    }
                    button.set_sensitive(true);
                },
            );
        });
    }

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

    super::personalization::open_settings_window_sized(parent_row, "Desktop", &content, 560, 580);
}
