pub mod live;
pub mod wallpaper_gallery;
pub mod home;
pub mod system;
pub mod bluetooth;
pub mod drives;
pub mod native;
pub mod network;
pub mod network_extra;
pub mod wifi_check;
pub mod speedtest;
pub mod personalization;
pub mod themes;
pub mod look_reset;
pub mod lighting;
pub mod desktop_session;
pub mod preview;
pub mod lockscreen;
pub mod text_input;
pub mod start_menu;
pub mod apps;
pub mod android_apps;
pub mod archive_apps;
pub mod mac_apps;
pub mod x11_support;
pub mod offline_maps;
pub mod web_apps;
pub mod accounts;
pub mod time_language;
pub mod troubleshoot;
pub mod gaming;
pub mod game_libraries;
pub mod launcher_settings;
pub mod my_games;
pub mod steam_settings;
pub mod accessibility;
pub mod app_details;
pub mod app_overview;
pub mod app_permissions;
pub mod printers;
pub mod swap_group;
pub mod privacy;
pub mod updates;
pub mod display;
pub mod display_layout;
pub mod equalizer;
pub mod extensions;
pub mod sound;
pub mod notifications;
pub mod power;
pub mod storage;
pub mod input_devices;
pub mod mouse;
pub mod touchpad;
pub mod keyboard;
pub mod shortcuts;
pub mod default_apps;
pub mod advanced;
pub mod zohara_link;
pub mod zohara_ai;

/// Switch the Settings window to the page with this sidebar label.
pub fn goto(widget: &impl gtk4::prelude::IsA<gtk4::Widget>, label: &str) {
    use gtk4::prelude::*;
    use gtk4::glib::prelude::ToVariant;
    let _ = widget.as_ref().activate_action("win.goto", Some(&label.to_variant()));
}

/// An `ActionRow` only reacts to clicks and Enter while it sits inside a `ListBox` (the list is what turns a click
/// into "row activated"). Rows laid out in a plain `Box` highlight on hover but do nothing when clicked, so such
/// a row gets a one-row list of its own. Rows added to an `adw::PreferencesGroup` do not need this.
pub fn in_list(row: &impl gtk4::prelude::IsA<gtk4::Widget>) -> gtk4::ListBox {
    use gtk4::prelude::*;
    let list = gtk4::ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.set_css_classes(&["win11-action-list"]);
    list.append(row);
    list
}

/// Rows outside a list never react to clicks (see `in_list`), and a page that appends its rows to a plain `Box` ends
/// up with rows that highlight on hover and do nothing: Display's Resolution and Scale, Sound's Output and Input
/// pickers, the Wi-Fi expander and others were all like that. This walks a freshly built page and moves every such
/// row into a list, keeping consecutive rows together in one list so they still look like one card. Rows that already
/// sit in a list (every `PreferencesGroup`, `in_list`) are left alone. Returns how many rows it had to move.
/// Whether a label is worth wrapping: a short word ("On", "System") makes no page too wide, and broken in two it reads
/// as nonsense.
fn can_break(text: &str) -> bool {
    text.chars().count() > 12
}

/// A label that cannot wrap or shorten itself makes the whole page at least as wide as its text, so on a narrow window the
/// page ran past the edge of the window. This walks a freshly built page and lets every such label wrap (labels that
/// already wrap or end in "..." are left alone). At the normal window width nothing changes: a label only wraps when it
/// has less room than its text needs. Returns how many labels were changed.
pub fn let_labels_wrap(root: &gtk4::Widget) -> usize {
    use gtk4::prelude::*;
    let mut changed = 0;
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(l) = w.downcast_ref::<gtk4::Label>() {
            // a button's own caption stays on one line ("Update all" must not break into "Upd-ate all")
            let in_button = l.parent().map(|p| p.is::<gtk4::Button>()).unwrap_or(false);
            if !in_button && !l.wraps() && l.ellipsize() == gtk4::pango::EllipsizeMode::None && !l.is_single_line_mode() && can_break(&l.text()) {
                l.set_wrap(true);
                l.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
                changed += 1;
            }
        }
        let mut c = w.first_child();
        while let Some(child) = c {
            c = child.next_sibling();
            stack.push(child);
        }
    }
    changed
}

pub fn adopt_orphan_rows(root: &gtk4::Widget) -> usize {
    use gtk4::prelude::*;
    let is_orphan = |w: &gtk4::Widget| w.is::<gtk4::ListBoxRow>() && w.ancestor(gtk4::ListBox::static_type()).is_none();

    // Collect every Box first: the tree changes while rows are moved.
    let mut boxes: Vec<gtk4::Box> = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(b) = w.downcast_ref::<gtk4::Box>() {
            boxes.push(b.clone());
        }
        let mut c = w.first_child();
        while let Some(child) = c {
            c = child.next_sibling();
            stack.push(child);
        }
    }

    let mut moved = 0;
    for b in boxes {
        // Runs of consecutive orphan rows among this box's direct children.
        let mut runs: Vec<Vec<gtk4::Widget>> = Vec::new();
        let mut current: Vec<gtk4::Widget> = Vec::new();
        let mut c = b.first_child();
        while let Some(child) = c {
            c = child.next_sibling();
            if is_orphan(&child) {
                current.push(child);
            } else if !current.is_empty() {
                runs.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            runs.push(current);
        }
        for run in runs {
            let list = gtk4::ListBox::new();
            list.set_selection_mode(gtk4::SelectionMode::None);
            list.set_css_classes(&["win11-action-list"]);
            // Take the place of the run's first row, then move the rows in.
            let prev = run[0].prev_sibling();
            b.remove(&run[0]);
            b.insert_child_after(&list, prev.as_ref());
            list.append(&run[0]);
            for row in &run[1..] {
                b.remove(row);
                list.append(row);
            }
            moved += run.len();
        }
    }
    moved
}

#[cfg(test)]
mod wrap_tests {
    #[test]
    fn short_words_are_left_whole() {
        assert!(!super::can_break("On"));
        assert!(!super::can_break("System"));
        assert!(super::can_break("Videos play smoothly and use less battery."));
    }
}
