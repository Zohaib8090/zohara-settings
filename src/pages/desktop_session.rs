//! Personalization > Desktop: installs Zohara's own (experimental) desktop, chooses which desktop the next sign-in starts,
//! and removes it again. Shown when it is installed, or when this computer follows the alpha channel, which has it.

use crate::backend::desktop_session::{self as session, Desktop};
use crate::backend::worker::in_background;
use adw::prelude::*;
use libadwaita as adw;

fn button(label: &str) -> gtk4::Button {
    let b = gtk4::Button::with_label(label);
    b.set_valign(gtk4::Align::Center);
    b
}

fn text_row(title: &str, text: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(text);
    row.set_subtitle_lines(0);
    row
}

pub fn open(parent_row: &adw::ActionRow) {
    let content = super::personalization::dialog_content_box();

    // not installed yet: one button
    let get = adw::PreferencesGroup::new();
    get.set_title("Try Zohara's own desktop");
    get.set_description(Some("A new desktop made for Zohara OS, still being tested. Plasma stays installed, and you can go back at any time."));
    let get_row = text_row("Zohara (experimental)", "Not installed. A small download; asks for the administrator password");
    let get_button = button("Install");
    get_button.add_css_class("suggested-action");
    get_row.add_suffix(&get_button);
    get.add(&get_row);
    content.append(&get);

    // installed: the choice
    let choice = adw::PreferencesGroup::new();
    choice.set_title("At the next sign-in");
    choice.set_description(Some("Your files and programs are the same in both. Nothing changes until you sign out or restart."));
    choice.add(&text_row("In use now", crate::backend::desktop_env::current().map(|d| d.title()).unwrap_or("Another desktop")));

    let row = adw::ComboRow::new();
    row.set_title("Desktop");
    let names = Desktop::ALL.map(Desktop::title);
    row.set_model(Some(&gtk4::StringList::new(&names)));
    let first = session::shown_first();
    row.set_selected(Desktop::ALL.iter().position(|x| *x == first).unwrap_or(0) as u32);
    choice.add(&row);

    // a button, and not applied on choosing: what the sign-in screen has in mind cannot be read, so applying what is
    // already shown must be possible
    let apply = text_row("Use at the next sign-in", "Asks for the administrator password");
    let apply_button = button("Apply");
    apply.add_suffix(&apply_button);
    choice.add(&apply);
    content.append(&choice);

    let about = adw::PreferencesGroup::new();
    about.set_title("About Zohara (experimental)");
    about.add(&text_row("An early version", "Things can still go wrong, and some settings here only work in Plasma. If it cannot start, Plasma starts instead. New versions come with your normal updates."));
    about.add(&text_row("Going back to Plasma", "Choose Plasma here, or on the sign-in screen open the session menu (bottom left). In Zohara, Ctrl+Alt+Backspace returns to the sign-in screen."));
    let remove_row = text_row("Remove Zohara (experimental)", "Sign-in goes back to Plasma. Your files stay");
    let remove_button = button("Remove");
    remove_button.add_css_class("destructive-action");
    remove_row.add_suffix(&remove_button);
    about.add(&remove_row);
    content.append(&about);

    let show = {
        let (get, choice, remove_row) = (get.clone(), choice.clone(), remove_row.clone());
        move || {
            let here = session::installed();
            get.set_visible(!here);
            choice.set_visible(here);
            remove_row.set_visible(here);
        }
    };
    show();

    {
        let (row, get_row, apply, show) = (row.clone(), get_row.clone(), apply.clone(), show.clone());
        get_button.connect_clicked(move |b| {
            b.set_sensitive(false);
            get_row.set_subtitle("Installing… this can take a few minutes");
            let (row, get_row, apply, show, b) = (row.clone(), get_row.clone(), apply.clone(), show.clone(), b.clone());
            in_background(session::install, move |result| {
                match result {
                    Ok(()) => {
                        // the likely next wish; still only a press of Apply changes sign-in
                        row.set_selected(Desktop::ALL.iter().position(|d| *d == Desktop::Zohara).unwrap_or(0) as u32);
                        apply.set_subtitle("Installed. Press Apply to use it");
                    }
                    Err(e) => get_row.set_subtitle(&glib::markup_escape_text(&format!("Not installed. {e}"))),
                }
                b.set_sensitive(true);
                show();
            });
        });
    }
    {
        let (row, apply) = (row.clone(), apply.clone());
        apply_button.connect_clicked(move |button| {
            let Some(&wanted) = Desktop::ALL.get(row.selected() as usize) else { return };
            button.set_sensitive(false);
            apply.set_subtitle("Applying…");
            let (apply, button) = (apply.clone(), button.clone());
            in_background(
                move || session::choose(wanted),
                move |result| {
                    match result {
                        Ok(()) => apply.set_subtitle(&format!("Saved: {}. Sign out or restart to switch", wanted.title())),
                        Err(e) => apply.set_subtitle(&glib::markup_escape_text(&format!("Not changed. {e}"))),
                    }
                    button.set_sensitive(true);
                },
            );
        });
    }
    {
        let (row, get_row) = (row.clone(), get_row.clone());
        remove_button.connect_clicked(move |b| {
            b.set_sensitive(false);
            remove_row.set_subtitle("Removing…");
            let (row, get_row, remove_row, show, b) = (row.clone(), get_row.clone(), remove_row.clone(), show.clone(), b.clone());
            in_background(session::remove, move |result| {
                match result {
                    Ok(()) => {
                        row.set_selected(0);
                        get_row.set_subtitle("Removed. You can install it again here");
                        remove_row.set_subtitle("Sign-in goes back to Plasma. Your files stay");
                    }
                    Err(e) => remove_row.set_subtitle(&glib::markup_escape_text(&format!("Not removed. {e}"))),
                }
                b.set_sensitive(true);
                show();
            });
        });
    }

    super::personalization::open_settings_window_sized(parent_row, "Desktop", &content, 560, 620);
}
