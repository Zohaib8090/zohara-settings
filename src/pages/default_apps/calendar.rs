//! Default apps > Calendar: which app opens calendar files, and Zohara Calendar for whoever wants it. It is never installed
//! by itself: the row asks, and the person decides.

use super::{app_combo, message, same, set_default};
use crate::backend::calendar_app::{self as calendar, Offer};
use crate::backend::worker::in_background;
use adw::prelude::*;
use gtk4::gio;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const FILES: &str = "text/calendar";
const ICON: &str = "x-office-calendar-symbolic";

/// Apps made for calendar files. An `.ics` file is also plain text, so asking for every app that can open one would list the
/// text editors too.
fn apps() -> Vec<gio::AppInfo> {
    let mut out: Vec<gio::AppInfo> = Vec::new();
    for a in gio::AppInfo::recommended_for_type(FILES) {
        if a.should_show() && !out.iter().any(|b| same(&a, b)) {
            out.push(a);
        }
    }
    out.sort_by_key(|a| a.display_name().to_lowercase());
    out
}

fn is_zohara(a: &gio::AppInfo) -> bool {
    a.id().is_some_and(|i| i.as_str() == calendar::LAUNCHER)
}

/// The calendar app in use; `None` also when calendar files open in something that is not one, like a text editor.
fn current(apps: &[gio::AppInfo]) -> Option<gio::AppInfo> {
    let d = gio::AppInfo::default_for_type(FILES, false)?;
    apps.iter().find(|a| same(a, &d)).cloned()
}

struct Section {
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk4::Widget>>,
}

impl Section {
    fn add(&self, row: &impl IsA<gtk4::Widget>) {
        self.group.add(row);
        self.rows.borrow_mut().push(row.clone().upcast());
    }
}

pub fn fill_group(group: &adw::PreferencesGroup) {
    group.set_description(Some("The app that shows your events and opens calendar files (.ics)"));
    fill(&Rc::new(Section { group: group.clone(), rows: Default::default() }));
}

fn fill(s: &Rc<Section>) {
    for old in s.rows.take() {
        s.group.remove(&old);
    }
    let apps = apps();
    let here = apps.iter().any(is_zohara);
    if !apps.is_empty() {
        let current = current(&apps);
        let group = s.group.clone();
        s.add(&app_combo("Calendar", ICON, apps, current, move |app| {
            if let Err(e) = set_default(app, &[FILES]) {
                message(&group, "Default not changed", &e);
            }
        }));
    }
    if !here {
        offer_row(s);
    }
}

/// "Zohara Calendar", with the button that fits what this computer can do.
fn offer_row(s: &Rc<Section>) {
    let row = adw::ActionRow::new();
    row.set_title("Zohara Calendar");
    row.set_subtitle("Not installed");
    row.set_subtitle_lines(0);
    row.add_prefix(&gtk4::Image::from_icon_name(ICON));
    s.add(&row);

    let s = s.clone();
    in_background(calendar::offer, move |offer| {
        let button = |label: &str| {
            let b = gtk4::Button::with_label(label);
            b.set_valign(gtk4::Align::Center);
            row.add_suffix(&b);
            b
        };
        match offer {
            Offer::Ready => {
                row.set_subtitle("Not installed. Month, week and day views, reminders and Hijri dates");
                let (s, row) = (s.clone(), row.clone());
                button("Install").connect_clicked(move |b| ask(&s, &row, b));
            }
            Offer::NotYet => row.set_subtitle("Not available yet. Once your update channel has it, you can install it here"),
            Offer::NoLists => {
                row.set_subtitle("This computer has not looked for Zohara's apps yet. Check for updates first");
                button("Check for updates").connect_clicked(|b| crate::pages::goto(b, "Zohara Update"));
            }
        }
    });
}

fn ask(s: &Rc<Section>, row: &adw::ActionRow, button: &gtk4::Button) {
    let d = adw::AlertDialog::new(
        Some("Install Zohara Calendar?"),
        Some("It opens your calendar files too, unless you already use another calendar app. You will be asked for the administrator password."),
    );
    d.add_responses(&[("no", "Not now"), ("install", "Install")]);
    d.set_response_appearance("install", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("install"));
    d.set_close_response("no");
    let (s, row, button2) = (s.clone(), row.clone(), button.clone());
    d.connect_response(None, move |_, answer| {
        if answer != "install" {
            return;
        }
        button2.set_sensitive(false);
        row.set_subtitle("Installing…");
        let (s, row, button) = (s.clone(), row.clone(), button2.clone());
        in_background(calendar::install, move |result| match result {
            Ok(()) => when_seen(s, row, button, 0),
            Err(e) => {
                row.set_subtitle(&glib::markup_escape_text(&format!("Not installed. {e}")));
                button.set_sensitive(true);
            }
        });
    });
    d.present(Some(button));
}

/// The list of apps notices a new launcher a moment after it was installed.
fn when_seen(s: Rc<Section>, row: adw::ActionRow, button: gtk4::Button, tries: u32) {
    let apps = apps();
    match apps.iter().find(|a| is_zohara(a)) {
        Some(app) => {
            // Said explicitly: without it, a text editor chosen for text files would go on opening calendar files.
            if current(&apps).is_none_or(|c| is_zohara(&c)) {
                if let Err(e) = set_default(app, &[FILES]) {
                    log::warn!("calendar files: {e}");
                }
            }
            fill(&s);
        }
        None if tries < 20 => {
            glib::timeout_add_local_once(Duration::from_millis(250), move || when_seen(s, row, button, tries + 1));
        }
        None => {
            row.set_subtitle("Installed. Open Settings again to choose it here");
            button.set_visible(false);
        }
    }
}
