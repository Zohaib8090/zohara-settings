//! Apps > Extensions: the main switch and the installed extensions. Privacy & security > Extension permissions: every permission there is, and
//! which extensions have it. Both show the same file (`backend::extensions`) and follow each other.

use crate::backend::extensions::{self as ext, Extension, Now, Permission, Sample, Setting};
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

/// Hides `w` until it is known that extensions can be installed on this computer.
pub fn only_if_offered(w: &impl IsA<gtk4::Widget>) {
    let w = w.as_ref().clone();
    w.set_visible(false);
    in_background(ext::is_offered, move |yes| w.set_visible(yes));
}

/// Calls `show` with what is true now, and again whenever something changed, for as long as `on` is on the screen.
fn follow(on: &impl IsA<gtk4::Widget>, show: impl Fn(&Now) + 'static) -> Rc<dyn Fn()> {
    let last: Rc<RefCell<Option<Now>>> = Rc::default();
    // a row shows its own option: made anew while somebody pulls its slider, it would slip out of their hand
    let rows_of = |now: &Now| {
        let mut now = now.clone();
        now.extensions.iter_mut().flat_map(|e| &mut e.options).for_each(|(_, value)| *value = Default::default());
        now
    };
    let (show, busy) = (Rc::new(show), Rc::new(Cell::new(false)));
    let look: Rc<dyn Fn()> = Rc::new(move || {
        if busy.replace(true) {
            return;
        }
        let (last, show, busy) = (last.clone(), show.clone(), busy.clone());
        in_background(ext::now, move |now| {
            busy.set(false);
            let rows = rows_of(&now);
            if last.borrow().as_ref() != Some(&rows) {
                show(&now);
                *last.borrow_mut() = Some(rows);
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
        (false, true) => "Off. None of it runs",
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
    // buttons side by side: what it asks for is long, and has to be read without scrolling
    d.set_prefer_wide_layout(true);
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

/// Writes an option, and says so when that does not work.
fn set_option(from: &impl IsA<gtk4::Widget>, id: &str, option: &str, value: serde_json::Value) {
    let (id, option, from) = (id.to_owned(), option.to_owned(), from.clone().upcast::<gtk4::Widget>());
    in_background(
        move || ext::set_option(&id, &option, value),
        move |result| {
            if let Err(e) = result {
                message(&from, "Not changed", &e);
            }
        },
    );
}

/// One thing that can be set for an extension: a list, a slider or a switch.
fn option_row(id: &str, option: &Setting, now: &serde_json::Value) -> adw::ActionRow {
    let row: adw::ActionRow = if !option.choices.is_empty() {
        let row = adw::ComboRow::new();
        row.set_model(Some(&gtk4::StringList::new(&option.choices.iter().map(|c| c.title.as_str()).collect::<Vec<_>>())));
        row.set_selected(option.choices.iter().position(|c| *now == *c.id).unwrap_or(0) as u32);
        let (id, option) = (id.to_owned(), option.clone());
        row.connect_selected_notify(move |row| {
            if let Some(chosen) = option.choices.get(row.selected() as usize) {
                set_option(row, &id, &option.id, chosen.id.as_str().into());
            }
        });
        row.upcast()
    } else if let Some((from, to)) = option.range() {
        let row = adw::ActionRow::new();
        let scale = gtk4::Scale::with_range(gtk4::Orientation::Horizontal, from as f64, to as f64, 1.0);
        scale.set_size_request(240, -1);
        scale.set_valign(gtk4::Align::Center);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk4::PositionType::Right);
        let unit = option.unit.clone();
        scale.set_format_value_func(move |_, v| format!("{v:.0}{unit}"));
        scale.set_value(now.as_i64().unwrap_or(from) as f64);
        scale.update_property(&[gtk4::accessible::Property::Label(&option.title)]);
        let (id, option) = (id.to_owned(), option.id.clone());
        let waiting: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
        scale.connect_value_changed(move |scale| {
            // once it rests for a moment, and not at every step of the way
            if let Some(before) = waiting.borrow_mut().take() {
                before.remove();
            }
            let (scale, id, option, done) = (scale.clone(), id.clone(), option.clone(), waiting.clone());
            let later = glib::timeout_add_local_once(Duration::from_millis(150), move || {
                done.borrow_mut().take();
                set_option(&scale, &id, &option, (scale.value().round() as i64).into());
            });
            *waiting.borrow_mut() = Some(later);
        });
        row.add_suffix(&scale);
        row
    } else {
        let row = adw::SwitchRow::new();
        row.set_active(now.as_bool().unwrap_or(false));
        let (id, option) = (id.to_owned(), option.id.clone());
        row.connect_active_notify(move |row| set_option(row, &id, &option, row.is_active().into()));
        row.upcast()
    };
    row.set_title(&plain(&option.title));
    row.set_subtitle(&plain(&option.explain));
    row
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
    for (option, now) in &e.options {
        row.add_row(&option_row(&e.id, option, now));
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

/// Three keys and Enter in a theme's colours.
fn sample(s: Sample) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder().content_width(84).content_height(36).valign(gtk4::Align::Center).build();
    area.set_draw_func(move |_, cr, w, h| {
        let colour = |[r, g, b]: ext::Rgb| cr.set_source_rgb(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
        let rounded = |x: f64, y: f64, w: f64, h: f64, r: f64| {
            use std::f64::consts::FRAC_PI_2;
            cr.new_sub_path();
            for (i, (cx, cy)) in [(x + w - r, y + r), (x + w - r, y + h - r), (x + r, y + h - r), (x + r, y + r)].into_iter().enumerate() {
                let from = (i as f64 - 1.0) * FRAC_PI_2;
                cr.arc(cx, cy, r, from, from + FRAC_PI_2);
            }
            cr.close_path();
        };
        let (w, h) = (f64::from(w), f64::from(h));
        colour(s.board);
        rounded(0.0, 0.0, w, h, 6.0);
        let _ = cr.fill();
        // a real key is 52 high; these are 20
        let corner = (f64::from(s.corner) * 20.0 / 52.0).min(8.0);
        for (i, (wide, back)) in [(16.0, s.special), (16.0, s.key), (16.0, s.key), (16.0, s.enter)].into_iter().enumerate() {
            let x = 4.0 + i as f64 * 20.0;
            colour(back);
            rounded(x, 8.0, wide, 20.0, corner);
            let _ = cr.fill();
            if back == s.key && (i == 1 || i == 2) {
                colour(s.letter);
                cr.rectangle(x + 5.0, 17.0, 6.0, 2.0);
                let _ = cr.fill();
            }
        }
    });
    area
}

/// One of the looks to choose from. `chosen` is told when this one is.
fn theme_row(title: &str, subtitle: &str, on: bool, group: Option<&gtk4::CheckButton>, chosen: impl Fn(&gtk4::CheckButton) + 'static) -> (adw::ActionRow, gtk4::CheckButton) {
    let row = adw::ActionRow::new();
    row.set_title(&plain(title));
    row.set_subtitle(&plain(subtitle));
    let check = gtk4::CheckButton::new();
    check.set_valign(gtk4::Align::Center);
    check.set_group(group);
    check.set_active(on);
    // after it was set: only a person's choice counts
    check.connect_toggled(move |c| {
        if c.is_active() {
            chosen(c);
        }
    });
    row.add_prefix(&check);
    row.set_activatable_widget(Some(&check));
    (row, check)
}

fn theme_rows(now: &Now, look: &Rc<dyn Fn()>) -> Vec<adw::ActionRow> {
    let in_use = now.theme().map(|e| e.id.as_str());
    let choose = |id: Option<String>| {
        let look = look.clone();
        move |from: &gtk4::CheckButton| {
            let (id, look, from) = (id.clone(), look.clone(), from.clone());
            in_background(
                move || ext::set_theme(id.as_deref()),
                move |result| match result {
                    Ok(()) => look(),
                    Err(e) => message(&from, "Not changed", &e),
                },
            );
        }
    };
    let (normal, group) = theme_row("Normal", "The look it comes with", in_use.is_none(), None, choose(None));
    let mut rows = vec![normal];
    let dark = adw::StyleManager::default().is_dark();
    for e in now.themes() {
        let about = match &e.problem {
            Some(why) => format!("It cannot be used. {why}"),
            None => e.summary.clone(),
        };
        let (row, _) = theme_row(&e.name, &about, in_use == Some(e.id.as_str()), Some(&group), choose(Some(e.id.clone())));
        if let Some(s) = e.theme.and_then(|t| if dark { t.dark } else { t.light }) {
            row.add_suffix(&sample(s));
        }
        rows.push(row);
    }
    rows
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
    let keyboard = adw::PreferencesGroup::new();
    keyboard.set_title("Keyboard theme");
    keyboard.set_description(Some("How the on-screen keyboard of Zohara's own desktop looks. Other desktops have a keyboard of their own"));
    page.add(&keyboard);

    let main_row: Rc<RefCell<Option<adw::SwitchRow>>> = Rc::default();
    let rows: Rc<RefCell<Vec<gtk4::Widget>>> = Rc::default();
    let themes: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let look: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    let show = {
        let (top, list, keyboard, look) = (top.clone(), list.clone(), keyboard.clone(), look.clone());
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
            for e in now.programs() {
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

            for old in themes.borrow_mut().drain(..) {
                keyboard.remove(&old);
            }
            keyboard.set_visible(now.enabled && now.themes().next().is_some());
            for row in theme_rows(now, &look) {
                keyboard.add(&row);
                themes.borrow_mut().push(row);
            }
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
    only_if_offered(&g);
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
            theme: None,
            options: Vec::new(),
        };
        assert_eq!(state(&e), "Does a thing", "one that is off has no problem");
        e.on = true;
        assert_eq!(state(&e), "Not running. It ended by itself");
        (e.problem, e.running) = (None, true);
        assert!(state(&e).contains("may do nothing yet"));
        e.allowed = e.asks.clone();
        assert_eq!(state(&e), "Running");
    }

    /// Every widget below `root` of one kind.
    fn all<T: IsA<gtk4::Widget>>(root: &impl IsA<gtk4::Widget>) -> Vec<T> {
        let (mut found, mut next) = (Vec::new(), root.as_ref().first_child());
        while let Some(w) = next {
            found.extend(w.clone().downcast::<T>().ok());
            found.extend(all::<T>(&w));
            next = w.next_sibling();
        }
        found
    }

    fn run_for(ms: u64) {
        let done = Rc::new(Cell::new(false));
        let d = done.clone();
        glib::timeout_add_local_once(Duration::from_millis(ms), move || d.set(true));
        while !done.get() {
            glib::MainContext::default().iteration(true);
        }
    }

    fn picture(name: &str) {
        run_for(900);
        let Some(folder) = std::env::var_os("PICTURES") else { return };
        let file = std::path::Path::new(&folder).join(format!("{name}.png"));
        let _ = std::process::Command::new("import").args(["-window", "root"]).arg(file).status();
    }

    fn choices() -> serde_json::Value {
        let file = std::path::Path::new(&std::env::var_os("XDG_CONFIG_HOME").unwrap()).join("zohara/extensions.json");
        serde_json::from_str(&std::fs::read_to_string(file).unwrap_or_default()).unwrap_or_default()
    }

    /// Without the program, and without a channel that has it, there is nothing to see.
    #[test]
    #[ignore = "needs a screen and tests/extensions-test.sh"]
    fn live_not_offered() {
        adw::init().unwrap();
        let (page, group) = (adw::PreferencesPage::new(), permissions_group());
        page.add(&group);
        let win = adw::Window::builder().content(&page).build();
        win.present();
        run_for(2500);
        assert!(!ext::is_offered() && !group.is_visible());
    }

    /// The real pages, pressed the way a person does. tests/extensions-test.sh prepares the computer for it.
    #[test]
    #[ignore = "needs a screen and tests/extensions-test.sh"]
    fn live_extensions() {
        adw::init().unwrap();
        let behind = adw::Window::builder().default_width(640).default_height(560).build();
        let row = |title: &str, root: &adw::Window| {
            let rows = all::<adw::PreferencesRow>(root);
            rows.into_iter().find(|r| r.title() == title).unwrap_or_else(|| panic!("no row {title}"))
        };
        let anchor = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        behind.set_content(Some(&anchor));
        open(anchor.upcast_ref());
        run_for(500);
        let win = gtk4::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<adw::Window>().ok()).find(|w| w.title().as_deref() == Some("Extensions")).unwrap();
        picture("1-off");
        assert!(!row("Zohara Extensions", &win).downcast::<adw::SwitchRow>().unwrap().is_active(), "off by default");

        row("Zohara Extensions", &win).downcast::<adw::SwitchRow>().unwrap().set_active(true);
        run_for(2500);
        assert_eq!(choices()["enabled"], true);
        let autostart = std::path::Path::new(&std::env::var_os("XDG_CONFIG_HOME").unwrap()).join("autostart/zohara-extensions.desktop");
        assert!(autostart.exists());
        picture("2-on");

        // the first time it asks what the extension may do
        let touch = || row("Touch controls", &win).downcast::<adw::ExpanderRow>().unwrap();
        all::<gtk4::Switch>(&touch())[0].set_active(true);
        run_for(700);
        let dialog = win.visible_dialog().and_downcast::<adw::AlertDialog>().expect("a question");
        picture("3-question");
        assert_eq!(choices()["extensions"], serde_json::Value::Null, "nothing before the answer");
        dialog.emit_by_name_with_details::<()>("response", glib::Quark::from_str("allow"), &[&"allow"]);
        dialog.force_close();
        run_for(2500);
        assert_eq!(choices()["extensions"]["os.zohara.touch-controls"], serde_json::json!({"on": true, "allow": ["keys", "overlay"]}));
        touch().set_expanded(true);
        picture("4-allowed");

        // one look for the keyboard at a time, and the normal one again
        let check = |title: &str| all::<gtk4::CheckButton>(&row(title, &win)).remove(0);
        assert!(check("Normal").is_active());
        check("Blueprint").activate();
        run_for(1500);
        assert_eq!(choices()["extensions"]["os.zohara.keyboard-blueprint"]["on"], true);
        check("Desk keys").activate();
        run_for(1500);
        assert_eq!(choices()["extensions"]["os.zohara.keyboard-blueprint"]["on"], false);
        assert_eq!(choices()["extensions"]["os.zohara.keyboard-desk-keys"]["on"], true);
        assert!(check("Desk keys").is_active() && !check("Blueprint").is_active() && !check("Normal").is_active());
        touch().set_expanded(false);
        win.set_default_size(640, 900);
        row("Desk keys", &win).grab_focus();
        picture("4b-keyboard-themes");
        check("Normal").activate();
        run_for(1500);
        assert_eq!(choices()["extensions"]["os.zohara.keyboard-desk-keys"]["on"], false);

        // what can be set for an extension, by hand and with the rows staying as they are
        win.set_default_size(640, 620);
        let sounds = row("Key sounds", &win).downcast::<adw::ExpanderRow>().unwrap();
        sounds.set_expanded(true);
        let of_sounds = |title: &str| all::<adw::ActionRow>(&sounds).into_iter().find(|r| r.title() == title).unwrap_or_else(|| panic!("no option {title}"));
        let sound = of_sounds("Sound").downcast::<adw::ComboRow>().unwrap();
        let volume = all::<gtk4::Scale>(&of_sounds("Volume")).remove(0);
        let up = of_sounds("When a key comes up").downcast::<adw::SwitchRow>().unwrap();
        assert_eq!((sound.selected(), volume.value(), up.is_active()), (0, 60.0, true));
        sound.set_selected(4);
        for step in 1..=30 {
            volume.set_value(60.0 + f64::from(step));
            run_for(5);
        }
        up.set_active(false);
        run_for(2500);
        assert_eq!(choices()["extensions"]["os.zohara.key-sounds"], serde_json::json!({"options": {"sound": "typewriter", "volume": 90, "up": false}}));
        assert!(sound.is_mapped() && volume.is_mapped(), "the rows were not made anew");
        run_for(300);
        up.grab_focus();
        picture("4c-options");
        sounds.set_expanded(false);

        // the other place shows the same, by permission
        let page = adw::PreferencesPage::new();
        page.add(&permissions_group());
        let privacy = adw::Window::builder().default_width(640).default_height(560).title("Privacy").content(&page).build();
        privacy.present();
        run_for(1500);
        let keys = row("Press keys", &privacy).downcast::<adw::ExpanderRow>().unwrap();
        keys.set_expanded(true);
        picture("5-permissions");
        let one = all::<adw::SwitchRow>(&keys).into_iter().find(|r| r.title() == "Touch controls").unwrap();
        assert!(one.is_active());
        one.set_active(false);
        run_for(1500);
        assert_eq!(choices()["extensions"]["os.zohara.touch-controls"]["allow"], serde_json::json!(["overlay"]));
        privacy.close();

        row("Zohara Extensions", &win).downcast::<adw::SwitchRow>().unwrap().set_active(false);
        run_for(2500);
        assert_eq!(choices()["enabled"], false);
        assert!(!autostart.exists(), "nothing starts at the next sign-in");
        assert_eq!(choices()["extensions"]["os.zohara.touch-controls"]["on"], true, "what was chosen is kept for the next time");
        assert!(!row("Zohara Extensions", &win).downcast::<adw::SwitchRow>().unwrap().is_active());
        picture("6-off-again");
    }
}
