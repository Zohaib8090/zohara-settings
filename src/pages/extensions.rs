//! Apps > Extensions: the main switch and the installed extensions. Privacy & security > Extension permissions: every permission there is, and
//! which extensions have it. Both show the same file (`backend::extensions`) and follow each other.

use crate::backend::extensions::{self as ext, Extension, Now, Permission};
use crate::backend::worker::in_background;
use adw::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

fn plain(text: &str) -> glib::GString {
    glib::markup_escape_text(text)
}

fn message(from: &impl IsA<gtk4::Widget>, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_response("ok", "OK");
    d.present(Some(from));
}

/// Calls `show` with what is true now, and again whenever something changed, for as long as `on` is on the screen.
fn follow(on: &impl IsA<gtk4::Widget>, show: impl Fn(&Now) + 'static) -> Rc<dyn Fn()> {
    let last: Rc<RefCell<Option<Now>>> = Rc::default();
    let (show, busy) = (Rc::new(show), Rc::new(Cell::new(false)));
    let look: Rc<dyn Fn()> = Rc::new(move || {
        if busy.replace(true) {
            return;
        }
        let (last, show, busy) = (last.clone(), show.clone(), busy.clone());
        in_background(ext::now, move |now| {
            busy.set(false);
            if last.borrow().as_ref() != Some(&now) {
                show(&now);
                *last.borrow_mut() = Some(now);
            }
        });
    });
    look();
    let (weak, again) = (on.as_ref().downgrade(), look.clone());
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let Some(w) = weak.upgrade() else { return glib::ControlFlow::Break };
        if w.is_mapped() {
            again();
        }
        glib::ControlFlow::Continue
    });
    look
}

/// A switch that does something slow: it waits for the answer, and goes back when it did not work.
fn switch(row: &adw::SwitchRow, on: bool, apply: impl Fn(bool) -> Result<(), String> + Send + Clone + 'static) {
    row.set_active(on);
    let reverting = Rc::new(Cell::new(false));
    row.connect_active_notify(move |row| {
        if reverting.get() {
            return;
        }
        let (on, apply) = (row.is_active(), apply.clone());
        row.set_sensitive(false);
        let (row, reverting) = (row.clone(), reverting.clone());
        in_background(
            move || apply(on),
            move |result| {
                if let Err(e) = result {
                    reverting.set(true);
                    row.set_active(!on);
                    reverting.set(false);
                    message(&row, "Not changed", &e);
                }
                row.set_sensitive(true);
            },
        );
    });
}

const ABOUT: &str = "Small extra programs that work on top of whatever you are using, such as buttons on a touch screen that press keys";

fn main_subtitle(on: bool, installed: bool) -> &'static str {
    match (on, installed) {
        (true, _) => "On. Each extension below has its own switch",
        (false, true) => "Off. No extension runs, and nothing can ask for one",
        (false, false) => "Off. The first time is a small download that asks for the administrator password",
    }
}

fn state(e: &Extension) -> String {
    match (&e.problem, e.on, e.running) {
        (Some(why), true, false) => format!("Not running. {why}"),
        (_, true, true) if e.allowed.is_empty() => "Running, but it may do nothing yet: allow something below".into(),
        (_, true, true) => "Running".into(),
        (_, true, false) => "Starting…".into(),
        _ => e.summary.clone(),
    }
}

/// The names of the permissions `ids`, as a person reads them.
fn titles<'a>(ids: impl IntoIterator<Item = &'a String>, all: &'a [Permission]) -> Vec<&'a Permission> {
    ids.into_iter().filter_map(|id| all.iter().find(|p| p.id == *id)).collect()
}

/// Turning an extension on that asks for more than it has: what it wants, in words, before it runs.
fn ask(row: &adw::ExpanderRow, e: &Extension, permissions: &[Permission], answered: impl Fn(Option<bool>) + 'static) {
    let missing: Vec<String> = e.asks.difference(&e.allowed).cloned().collect();
    let words: Vec<String> = titles(&missing, permissions).iter().map(|p| format!("{}\n{}.", p.title, p.explain)).collect();
    let d = adw::AlertDialog::new(Some(&format!("What may {} do?", e.name)), Some(&format!("It asks for this:\n\n{}", words.join("\n\n"))));
    d.add_responses(&[("cancel", "Cancel"), ("without", "Turn on without"), ("allow", "Allow")]);
    d.set_response_appearance("allow", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    d.connect_response(None, move |_, answer| {
        answered(match answer {
            "allow" => Some(true),
            "without" => Some(false),
            _ => None,
        })
    });
    d.present(Some(row));
}

fn extension_row(e: &Extension, permissions: &[Permission], look: &Rc<dyn Fn()>) -> adw::ExpanderRow {
    let row = adw::ExpanderRow::new();
    row.set_title(&plain(&e.name));
    row.set_subtitle(&plain(&state(e)));
    let main = gtk4::Switch::new();
    main.set_valign(gtk4::Align::Center);
    main.set_active(e.on);
    main.set_tooltip_text(Some(&format!("Turn {} on or off", e.name)));
    row.add_suffix(&main);
    {
        let (row, e, permissions, look) = (row.clone(), e.clone(), permissions.to_vec(), look.clone());
        let reverting = Rc::new(Cell::new(false));
        main.connect_active_notify(move |main| {
            if reverting.get() {
                return;
            }
            let on = main.is_active();
            let go = {
                let (main, id, reverting, look) = (main.clone(), e.id.clone(), reverting.clone(), look.clone());
                let missing: Vec<String> = e.asks.difference(&e.allowed).cloned().collect();
                move |allow: Option<bool>| {
                    let back = {
                        let (main, reverting) = (main.clone(), reverting.clone());
                        move || {
                            reverting.set(true);
                            main.set_active(!on);
                            reverting.set(false);
                        }
                    };
                    let Some(allow) = allow else { return back() };
                    let (id, missing, look, from) = (id.clone(), missing.clone(), look.clone(), main.clone());
                    in_background(
                        move || {
                            if allow {
                                ext::set_allowed(&id, &missing, true)?;
                            }
                            ext::set_on(&id, on)
                        },
                        move |result| match result {
                            Ok(()) => look(),
                            Err(e) => {
                                back();
                                message(&from, "Not changed", &e);
                            }
                        },
                    );
                }
            };
            if on && !e.asks.is_subset(&e.allowed) {
                ask(&row, &e, &permissions, go);
            } else {
                go(Some(false));
            }
        });
    }
    for p in titles(&e.asks, permissions) {
        let one = adw::SwitchRow::new();
        one.set_title(&plain(&p.title));
        one.set_subtitle(&plain(&p.explain));
        let (id, permission) = (e.id.clone(), p.id.clone());
        switch(&one, e.allowed.contains(&p.id), move |on| ext::set_allowed(&id, std::slice::from_ref(&permission), on));
        row.add_row(&one);
    }
    let about = adw::ActionRow::new();
    about.set_title(&plain(&format!("Made by {}", e.publisher)));
    about.set_subtitle("Remove it in the Store");
    row.add_row(&about);
    row
}

fn store_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let open = gtk4::Button::with_label("Open the Store");
    open.set_valign(gtk4::Align::Center);
    open.connect_clicked(|_| ext::open_store());
    row.add_suffix(&open);
    row
}

/// The window with the switch and the list.
pub fn open(parent: &gtk4::Widget) {
    let win = adw::Window::builder().default_width(640).default_height(560).title("Extensions").build();
    if let Some(p) = parent.root().and_downcast::<gtk4::Window>() {
        win.set_transient_for(Some(&p));
        win.set_modal(true);
    }
    let page = adw::PreferencesPage::new();
    let top = adw::PreferencesGroup::new();
    top.set_description(Some(ABOUT));
    page.add(&top);
    let list = adw::PreferencesGroup::new();
    list.set_title("Your extensions");
    page.add(&list);

    let main_row: Rc<RefCell<Option<adw::SwitchRow>>> = Rc::default();
    let rows: Rc<RefCell<Vec<gtk4::Widget>>> = Rc::default();
    let look: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    let show = {
        let (top, list, look) = (top.clone(), list.clone(), look.clone());
        move |now: &Now| {
            let main = adw::SwitchRow::new();
            main.set_title("Zohara Extensions");
            main.set_subtitle(main_subtitle(now.enabled, ext::is_installed()));
            switch(&main, now.enabled, ext::set_enabled);
            main.connect_sensitive_notify(|r| {
                if !r.is_sensitive() {
                    r.set_subtitle(if r.is_active() { "Turning on…" } else { "Turning off…" });
                } else {
                    r.set_subtitle(main_subtitle(r.is_active(), ext::is_installed()));
                }
            });
            if let Some(old) = main_row.replace(Some(main.clone())) {
                top.remove(&old);
            }
            top.add(&main);

            // rows are made anew; one that was open stays open
            let mut open = Vec::new();
            for w in rows.borrow_mut().drain(..) {
                if let Some(e) = w.downcast_ref::<adw::ExpanderRow>() {
                    if e.is_expanded() {
                        open.push(e.title());
                    }
                }
                list.remove(&w);
            }
            list.set_visible(now.enabled);
            let look: Rc<dyn Fn()> = {
                let look = look.clone();
                Rc::new(move || {
                    let f = look.borrow().clone();
                    if let Some(f) = f {
                        f();
                    }
                })
            };
            for e in &now.extensions {
                let row = extension_row(e, &now.permissions, &look);
                row.set_expanded(open.contains(&row.title()));
                list.add(&row);
                rows.borrow_mut().push(row.upcast());
            }
            let more = if now.extensions.is_empty() {
                store_row("None yet", "Extensions come from the Store. A new one is off until you turn it on here")
            } else {
                store_row("Get more", "Extensions come from the Store")
            };
            list.add(&more);
            rows.borrow_mut().push(more.upcast());
        }
    };
    *look.borrow_mut() = Some(follow(&page, show));
    // the function to look again holds the rows, and the rows hold it
    win.connect_close_request(move |_| {
        look.borrow_mut().take();
        glib::Propagation::Proceed
    });

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    win.set_content(Some(&view));
    win.present();
}

fn how_many(n: usize) -> String {
    match n {
        0 => "No extension has this".into(),
        1 => "1 extension has this".into(),
        n => format!("{n} extensions have this"),
    }
}

/// For the Privacy & security page.
pub fn permissions_group() -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("Extension permissions");
    g.set_description(Some("Everything an extension can be allowed to do. A change counts at once."));
    let rows: Rc<RefCell<Vec<gtk4::Widget>>> = Rc::default();
    let group = g.clone();
    follow(&g, move |now| {
        let mut open = Vec::new();
        for w in rows.borrow_mut().drain(..) {
            if let Some(e) = w.downcast_ref::<adw::ExpanderRow>() {
                if e.is_expanded() {
                    open.push(e.title());
                }
            }
            group.remove(&w);
        }
        if !now.enabled {
            let row = adw::ActionRow::new();
            row.set_title("Extensions are off");
            row.set_subtitle("None can do anything until you turn them on");
            row.add_prefix(&gtk4::Image::from_icon_name("application-x-addon-symbolic"));
            row.add_suffix(&gtk4::Image::from_icon_name("go-next-symbolic"));
            row.set_activatable(true);
            row.connect_activated(|r| self::open(r.upcast_ref()));
            group.add(&row);
            rows.borrow_mut().push(row.upcast());
            return;
        }
        for p in &now.permissions {
            let row = adw::ExpanderRow::new();
            row.set_title(&plain(&p.title));
            let asking: Vec<&Extension> = now.extensions.iter().filter(|e| e.asks.contains(&p.id)).collect();
            let has = asking.iter().filter(|e| e.allowed.contains(&p.id)).count();
            row.set_subtitle(&plain(&format!("{}. {}", p.explain, how_many(has))));
            for e in &asking {
                let one = adw::SwitchRow::new();
                one.set_title(&plain(&e.name));
                one.set_subtitle(if e.on { "" } else { "This extension is off" });
                let (id, permission) = (e.id.clone(), p.id.clone());
                switch(&one, e.allowed.contains(&p.id), move |on| ext::set_allowed(&id, std::slice::from_ref(&permission), on));
                row.add_row(&one);
            }
            if asking.is_empty() {
                let none = adw::ActionRow::new();
                none.set_title("No installed extension asks for this");
                row.add_row(&none);
            }
            row.set_expanded(open.contains(&row.title()));
            group.add(&row);
            rows.borrow_mut().push(row.upcast());
        }
    });
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_row_says() {
        let mut e = Extension {
            id: "a.b".into(),
            name: "A".into(),
            summary: "Does a thing".into(),
            publisher: "Me".into(),
            on: false,
            asks: ["keys".to_string()].into(),
            allowed: Default::default(),
            running: false,
            problem: Some("It ended by itself".into()),
        };
        assert_eq!(state(&e), "Does a thing", "one that is off has no problem");
        e.on = true;
        assert_eq!(state(&e), "Not running. It ended by itself");
        (e.problem, e.running) = (None, true);
        assert!(state(&e).contains("may do nothing yet"));
        e.allowed = e.asks.clone();
        assert_eq!(state(&e), "Running");
    }
}
