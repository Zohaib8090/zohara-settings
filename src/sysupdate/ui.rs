//! The operating system's update page inside Settings: see what's new, update, and go back if an update didn't turn
//! out well. All clicks. Apps from Flathub are handled by Zohara Store, a separate program.

use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender, TryRecvError};
use std::time::Duration;

use super::channel;
use super::updates::{self, SnapStatus, Snapshot, Transaction, UpdateSet};
use super::x11_gate::Gate;

/// Set by a restore, which always needs a restart (unlike an update).
static FORCE_RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct Page {
    status_title: gtk4::Label,
    status_sub: gtk4::Label,
    spinner: gtk4::Spinner,
    update_all: gtk4::Button,
    update_sel: gtk4::Button,
    recheck: gtk4::Button,
    groups: gtk4::Box,
    history: gtk4::Box,
    /// Plasma (X11) is going away: what to do about it. Hidden when there is nothing to say.
    x11: gtk4::Box,
    /// The gate the card shows, and whether another account holds the session.
    x11_shown: Cell<(Gate, bool)>,
    set: RefCell<UpdateSet>,
    sel_zohara: RefCell<HashSet<String>>,
    sel_system: Cell<bool>,
    /// Recommended programs that are ticked (they start ticked).
    sel_rec: RefCell<HashSet<String>>,
    busy: Cell<bool>,
}

/// Runs `f` on a worker thread and hands its result to `done` on the UI thread.
fn background<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    let mut done = Some(done);
    glib::timeout_add_local(Duration::from_millis(80), move || match rx.try_recv() {
        Ok(v) => {
            if let Some(d) = done.take() {
                d(v);
            }
            glib::ControlFlow::Break
        }
        Err(TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

/// Zohara's system updates are the Arch Linux packages of an approved day, read from archive.archlinux.org. When that one
/// server cannot be reached from the person's network, pacman only prints timeouts; this says what it means and what to do.
pub const ARCHIVE_HINT: &str = "The Arch Linux Archive (archive.archlinux.org), where Zohara's system updates come from, could not be reached from this connection. Nothing was changed. Try again in a while, or on another network (for example your phone's hotspot).";

/// One line of pacman output that shows the archive could not be reached.
pub fn is_archive_trouble(line: &str) -> bool {
    line.contains("archive.archlinux.org") && (line.contains("timed out") || line.contains("failed retrieving") || line.contains("Could not resolve") || line.contains("Could not connect"))
}

/// The page's content. `scroll_to_end` jumps the surrounding scrolled window to its bottom (the restore points are
/// there); the caller owns the scrolling.
pub fn build_content(scroll_to_end: impl Fn() + 'static) -> gtk4::Widget {
    let inner = gtk4::Box::new(gtk4::Orientation::Vertical, 16);

    // Shown when the health check after an update finds a problem.
    let banner = adw::Banner::new("");
    banner.set_button_label(Some("Go back"));
    banner.set_revealed(false);
    inner.append(&banner);
    if updates::take_post_update_check() {
        let banner = banner.clone();
        background(updates::run_health, move |h| {
            if let Some(h) = h.filter(|h| !h.healthy) {
                let what = if h.problems.is_empty() { "Something doesn't look right".to_string() } else { h.problems.join(". ") };
                banner.set_title(&format!("The last update may have caused a problem. {what}."));
                banner.set_revealed(true);
            }
        });
    }

    // Status card with the main buttons.
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    card.add_css_class("card");
    card.set_margin_bottom(4);
    let card_in = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    card_in.set_margin_top(16);
    card_in.set_margin_bottom(16);
    card_in.set_margin_start(18);
    card_in.set_margin_end(18);
    let head = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    let spinner = gtk4::Spinner::new();
    head.append(&spinner);
    let status_title = gtk4::Label::new(Some("Checking for updates…"));
    status_title.add_css_class("title-3");
    status_title.set_xalign(0.0);
    status_title.set_hexpand(true);
    head.append(&status_title);
    let recheck = gtk4::Button::from_icon_name("view-refresh-symbolic");
    recheck.set_tooltip_text(Some("Check again"));
    recheck.add_css_class("flat");
    head.append(&recheck);
    card_in.append(&head);
    let status_sub = gtk4::Label::new(None);
    status_sub.set_xalign(0.0);
    status_sub.set_wrap(true);
    status_sub.add_css_class("dim-label");
    card_in.append(&status_sub);
    // A wrapping row: on a narrow window the second button drops below the first instead of running past the edge.
    let buttons = gtk4::FlowBox::new();
    buttons.set_selection_mode(gtk4::SelectionMode::None);
    buttons.set_min_children_per_line(1);
    buttons.set_max_children_per_line(2);
    buttons.set_column_spacing(8);
    buttons.set_row_spacing(8);
    buttons.set_homogeneous(false);
    buttons.set_halign(gtk4::Align::Start);
    buttons.set_margin_top(6);
    let update_all = gtk4::Button::with_label("Update all");
    update_all.add_css_class("suggested-action");
    update_all.add_css_class("pill");
    update_all.set_sensitive(false);
    let update_sel = gtk4::Button::with_label("Update selected");
    update_sel.add_css_class("pill");
    update_sel.set_sensitive(false);
    buttons.append(&update_all);
    buttons.append(&update_sel);
    card_in.append(&buttons);
    card.append(&card_in);
    inner.append(&card);

    // Which update channel this computer follows. Wired up below, once the page exists (a change re-checks).
    let chan_group = adw::PreferencesGroup::new();
    let chan_row = adw::ComboRow::new();
    chan_row.set_title("Update channel");
    chan_row.set_subtitle(channel::CHANNELS[channel::index_of(channel::current()) as usize].2);
    chan_row.set_model(Some(&gtk4::StringList::new(&channel::CHANNELS.map(|c| c.1))));
    chan_row.set_selected(channel::index_of(channel::current()));
    chan_group.add(&chan_row);
    let routes_row = adw::ActionRow::new();
    routes_row.set_title("Download routes");
    routes_row.set_subtitle("Other servers to use when the Arch Linux Archive cannot be reached from your connection");
    routes_row.set_activatable(true);
    routes_row.add_suffix(&gtk4::Image::from_icon_name("go-next-symbolic"));
    routes_row.connect_activated(|r| super::routes_ui::open(r.upcast_ref()));
    chan_group.add(&routes_row);
    inner.append(&chan_group);

    let x11 = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    x11.set_visible(false);
    inner.append(&x11);

    let groups = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    inner.append(&groups);
    let history = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    inner.append(&history);

    banner.connect_button_clicked(move |_| scroll_to_end());

    let page = Rc::new(Page {
        status_title,
        status_sub,
        spinner,
        update_all: update_all.clone(),
        update_sel: update_sel.clone(),
        recheck: recheck.clone(),
        groups,
        history,
        x11,
        x11_shown: Cell::new((Gate::Clear, false)),
        set: RefCell::new(UpdateSet::default()),
        sel_zohara: RefCell::new(HashSet::new()),
        sel_system: Cell::new(false),
        sel_rec: RefCell::new(HashSet::new()),
        busy: Cell::new(false),
    });

    {
        let p = page.clone();
        recheck.connect_clicked(move |_| check(&p));
    }
    {
        let p = page.clone();
        update_all.connect_clicked(move |b| {
            let set = p.set.borrow().clone();
            let (sys, z) = (!set.system.is_empty(), set.zohara.iter().map(|u| u.name.clone()).collect());
            install(&p, b.upcast_ref(), sys, z);
        });
    }
    {
        let p = page.clone();
        update_sel.connect_clicked(move |b| {
            let sys = p.sel_system.get() && !p.set.borrow().system.is_empty();
            let z = p.sel_zohara.borrow().iter().cloned().collect();
            install(&p, b.upcast_ref(), sys, z);
        });
    }

    wire_channel_picker(&page, &chan_row);

    check(&page);
    load_history(&page);
    inner.upcast()
}

// ── Update channel ─────────────────────────────────────────────────────────

/// Choosing beta or alpha asks first; any switch runs the channel tool in the background and then checks again, so the
/// list shows what that channel offers. A refused or failed switch puts the picker back to where it was.
fn wire_channel_picker(page: &Rc<Page>, row: &adw::ComboRow) {
    let shown = Rc::new(Cell::new(row.selected()));
    let silent = Rc::new(Cell::new(false)); // true while the picker is being put back, so that does not start a switch
    let p = page.clone();
    row.connect_selected_notify(move |r| {
        if silent.get() {
            return;
        }
        let want = r.selected();
        if want == shown.get() {
            return;
        }
        let (id, name, about) = channel::CHANNELS[(want as usize).min(channel::CHANNELS.len() - 1)];
        let revert = {
            let (r, shown, silent) = (r.clone(), shown.clone(), silent.clone());
            move || {
                silent.set(true);
                r.set_selected(shown.get());
                silent.set(false);
            }
        };
        let go = {
            let (r, shown, silent, p) = (r.clone(), shown.clone(), silent.clone(), p.clone());
            move || {
                r.set_sensitive(false);
                r.set_subtitle(&format!("Switching to {name}…"));
                let (r2, shown2, silent2, p2) = (r.clone(), shown.clone(), silent.clone(), p.clone());
                background(move || channel::set(id), move |res| {
                    r2.set_sensitive(true);
                    match res {
                        Ok(()) => {
                            shown2.set(channel::index_of(id));
                            r2.set_subtitle(about);
                            check(&p2);
                        }
                        Err(why) => {
                            silent2.set(true);
                            r2.set_selected(shown2.get());
                            silent2.set(false);
                            r2.set_subtitle(channel::CHANNELS[shown2.get() as usize].2);
                            message(r2.upcast_ref(), "Update channel not changed", &why);
                        }
                    }
                });
            }
        };
        if id == "stable" {
            go();
            return;
        }
        let d = adw::AlertDialog::new(
            Some(&format!("Switch to {name}?")),
            Some(&format!("{about}\n\nYou can go back to Stable at any time. Updates already installed stay installed.")),
        );
        d.add_response("cancel", "Cancel");
        d.add_response("switch", &format!("Switch to {name}"));
        d.set_response_appearance("switch", adw::ResponseAppearance::Suggested);
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let go = Rc::new(RefCell::new(Some(go)));
        d.connect_response(None, move |_, resp| {
            if resp == "switch" {
                if let Some(g) = go.borrow_mut().take() {
                    g();
                }
            } else {
                revert();
            }
        });
        d.present(Some(r));
    });
}

// ── Checking ───────────────────────────────────────────────────────────────

fn check(page: &Rc<Page>) {
    if page.busy.get() {
        return;
    }
    page.busy.set(true);
    page.spinner.start();
    page.recheck.set_sensitive(false);
    page.update_all.set_sensitive(false);
    page.update_sel.set_sensitive(false);
    page.status_title.set_text("Checking for updates…");
    page.status_sub.set_text("");
    let p = page.clone();
    background(updates::check_all, move |set| {
        p.busy.set(false);
        p.spinner.stop();
        p.recheck.set_sensitive(true);
        // Everything starts ticked.
        *p.sel_zohara.borrow_mut() = set.zohara.iter().map(|u| u.name.clone()).collect();
        p.sel_system.set(!set.system.is_empty());
        *p.sel_rec.borrow_mut() = set.recommended.new.iter().map(|i| i.package.clone()).collect();
        *p.set.borrow_mut() = set;
        render(&p);
    });
}

fn update_summary(page: &Rc<Page>) {
    let set = page.set.borrow();
    let n_sel = page.sel_zohara.borrow().len() + if page.sel_system.get() { set.system.len() } else { 0 };
    let total = set.total();
    // While Plasma (X11) is in use nothing can be installed: Zohara's own apps wait for the system update anyway.
    let free = !page.busy.get() && !set.plasma_x11.blocks_update();
    page.update_all.set_label(&format!("Update all ({total})"));
    page.update_all.set_sensitive(total > 0 && free);
    page.update_sel.set_label(&format!("Update selected ({n_sel})"));
    page.update_sel.set_sensitive(n_sel > 0 && n_sel < total && free);
}

fn render(page: &Rc<Page>) {
    while let Some(c) = page.groups.first_child() {
        page.groups.remove(&c);
    }
    let set = page.set.borrow().clone();
    let total = set.total();
    if total == 0 && set.errors.is_empty() {
        page.status_title.set_text("Everything is up to date");
        page.status_sub.set_text("Zohara and your system are on the latest versions.");
    } else if total == 0 {
        page.status_title.set_text("Couldn't check for updates");
    } else {
        page.status_title.set_text(&format!("{total} update{} available", if total == 1 { "" } else { "s" }));
        page.status_sub.set_text(if set.system_needs_restart() { "Restart your computer after the system update to finish it." } else { "Choose what to update, or update everything." });
    }
    if !set.errors.is_empty() {
        page.status_sub.set_text(&set.errors.join("\n"));
    }
    update_summary(page);
    render_x11(page, set.plasma_x11);

    let check_row = |title: &str, sub: &str, active: bool, on_toggle: Box<dyn Fn(bool)>| {
        let row = adw::ActionRow::new();
        row.set_title(&glib::markup_escape_text(title));
        row.set_subtitle(&glib::markup_escape_text(sub));
        let check = gtk4::CheckButton::new();
        check.set_active(active);
        check.set_valign(gtk4::Align::Center);
        check.connect_toggled(move |c| on_toggle(c.is_active()));
        row.add_prefix(&check);
        row.set_activatable_widget(Some(&check));
        row
    };

    if !set.zohara.is_empty() {
        let g = adw::PreferencesGroup::new();
        g.set_title("Zohara");
        g.set_description(Some("Settings, the Store and other Zohara apps. Each can be updated on its own."));
        for u in &set.zohara {
            let (p, name) = (page.clone(), u.name.clone());
            g.add(&check_row(
                &u.name,
                &format!("{} → {}", u.old, u.new),
                true,
                Box::new(move |on| {
                    if on {
                        p.sel_zohara.borrow_mut().insert(name.clone());
                    } else {
                        p.sel_zohara.borrow_mut().remove(&name);
                    }
                    update_summary(&p);
                }),
            ));
        }
        page.groups.append(&g);
    }

    if !set.system.is_empty() {
        let g = adw::PreferencesGroup::new();
        g.set_title("System");
        let ex = adw::ExpanderRow::new();
        let n = set.system.len() - set.apps_along.len();
        ex.set_title(&format!("System updates ({n} package{})", if n == 1 { "" } else { "s" }));
        ex.set_subtitle(if set.system_needs_restart() { "Updated together to keep everything working. Needs a restart." } else { "Updated together to keep everything working" });
        let check = gtk4::CheckButton::new();
        check.set_active(true);
        check.set_valign(gtk4::Align::Center);
        let p = page.clone();
        check.connect_toggled(move |c| {
            p.sel_system.set(c.is_active());
            update_summary(&p);
        });
        ex.add_prefix(&check);
        for u in set.system.iter().filter(|u| !set.apps_along.contains(&u.name)) {
            let r = adw::ActionRow::new();
            r.set_title(&glib::markup_escape_text(&u.name));
            r.set_subtitle(&glib::markup_escape_text(&format!("{} → {}", u.old, u.new)));
            ex.add_row(&r);
        }
        g.add(&ex);
        let note = |title: String, sub: &str| {
            let r = adw::ActionRow::new();
            r.set_title(&glib::markup_escape_text(&title));
            r.set_subtitle(&glib::markup_escape_text(sub));
            r.add_prefix(&gtk4::Image::from_icon_name("dialog-information-symbolic"));
            g.add(&r);
        };
        match set.apps_along.len() {
            0 => {}
            1 => note("1 installed app is updated too".into(), "So that it keeps working with the new system."),
            n => note(format!("{n} installed apps are updated too"), "So that they keep working with the new system."),
        }
        if !set.forced.is_empty() {
            let why = if set.forced.len() == 1 { "The system update cannot be installed without updating this app." } else { "The system update cannot be installed without updating these apps." };
            note(format!("Also updating: {}", set.forced.join(", ")), why);
        }
        page.groups.append(&g);
    }

    render_recommended(page, &set, &check_row);
}

/// The card about Plasma (X11). It is rebuilt only when what it says changes, so the "Add an X11 desktop" progress in it
/// survives a "Check again".
fn render_x11(page: &Rc<Page>, gate: Gate) {
    let other = gate == Gate::Blocked && crate::sysupdate::x11_gate::held_by_another_account();
    if page.x11_shown.get() == (gate, other) {
        return;
    }
    page.x11_shown.set((gate, other));
    while let Some(c) = page.x11.first_child() {
        page.x11.remove(&c);
    }
    page.x11.set_visible(gate != Gate::Clear);
    if gate == Gate::Clear {
        return;
    }
    let g = adw::PreferencesGroup::new();
    g.set_title(gate.title());
    g.set_description(Some(if other { crate::sysupdate::x11_gate::OTHER_ACCOUNT } else { gate.explanation() }));
    if gate == Gate::Blocked && !other {
        let out = gtk4::Button::with_label("Sign out…");
        out.add_css_class("pill");
        out.set_halign(gtk4::Align::Start);
        // Plasma's own question, so open work is not lost without asking
        out.connect_clicked(|b| {
            let asked = Command::new("qdbus6").args(["org.kde.LogoutPrompt", "/LogoutPrompt", "promptLogout"]).status().map(|s| s.success()).unwrap_or(false);
            if !asked {
                message(b.upcast_ref(), "Sign out from the menu", "Open the application menu and choose Log Out.");
            }
        });
        g.add(&out);
    }
    page.x11.append(&g);
    page.x11.append(&crate::pages::x11_support::build(true));
}

/// "New for your computer": programs Zohara recommends that this computer doesn't have. All ticked; whatever is left
/// unticked when the button is pressed is remembered as skipped. Below it, the ones skipped earlier, to bring back.
fn render_recommended(page: &Rc<Page>, set: &UpdateSet, check_row: &dyn Fn(&str, &str, bool, Box<dyn Fn(bool)>) -> adw::ActionRow) {
    use super::recommended;
    if !set.recommended.new.is_empty() {
        let g = adw::PreferencesGroup::new();
        g.set_title("New for your computer");
        g.set_description(Some("Programs Zohara now recommends. Untick any you don't want and they won't be offered again."));
        let button = gtk4::Button::new();
        button.add_css_class("pill");
        button.set_valign(gtk4::Align::Center);
        let relabel = {
            let (page, button) = (page.clone(), button.clone());
            move || {
                let n = page.sel_rec.borrow().len();
                button.set_label(&if n == 0 { "Skip these".to_string() } else { format!("Install selected ({n})") });
                button.set_css_classes(if n == 0 { &["pill"] } else { &["pill", "suggested-action"] });
            }
        };
        relabel();
        for item in &set.recommended.new {
            let (p, pkg, relabel) = (page.clone(), item.package.clone(), relabel.clone());
            g.add(&check_row(
                &item.title,
                &item.why,
                true,
                Box::new(move |on| {
                    if on {
                        p.sel_rec.borrow_mut().insert(pkg.clone());
                    } else {
                        p.sel_rec.borrow_mut().remove(&pkg);
                    }
                    relabel();
                }),
            ));
        }
        let action = adw::ActionRow::new();
        action.add_suffix(&button);
        g.add(&action);
        {
            let (page, new) = (page.clone(), set.recommended.new.clone());
            button.connect_clicked(move |b| {
                if page.busy.get() {
                    return;
                }
                let ticked: Vec<String> = new.iter().filter(|i| page.sel_rec.borrow().contains(&i.package)).map(|i| i.package.clone()).collect();
                let unticked: Vec<String> = new.iter().filter(|i| !page.sel_rec.borrow().contains(&i.package)).map(|i| i.package.clone()).collect();
                // New programs are built for the newest approved system, so the system comes first.
                if !ticked.is_empty() && !page.set.borrow().system.is_empty() {
                    message(b.upcast_ref(), "Update the system first", "New programs are built for the newest system. Press Update all, then install these.");
                    return;
                }
                run_job(&page, b.upcast_ref(), "Installing", move |tx| {
                    let pinned = super::manifest::current_pinned_date().is_some();
                    recommended::install(&ticked, &unticked, pinned, tx)
                });
            });
        }
        page.groups.append(&g);
    }

    if !set.recommended.skipped.is_empty() {
        let g = adw::PreferencesGroup::new();
        let ex = adw::ExpanderRow::new();
        ex.set_title(&format!("Skipped ({})", set.recommended.skipped.len()));
        ex.set_subtitle("Programs you chose not to install. You can bring any of them back.");
        for item in &set.recommended.skipped {
            let r = adw::ActionRow::new();
            r.set_title(&glib::markup_escape_text(&item.title));
            r.set_subtitle(&glib::markup_escape_text(&item.why));
            let again = gtk4::Button::with_label("Offer again");
            again.set_valign(gtk4::Align::Center);
            let (page, pkg) = (page.clone(), item.package.clone());
            again.connect_clicked(move |_| {
                recommended::unskip(&pkg);
                check(&page);
            });
            r.add_suffix(&again);
            ex.add_row(&r);
        }
        g.add(&ex);
        page.groups.append(&g);
    }
}

// ── Installing ─────────────────────────────────────────────────────────────

fn message(parent: &gtk4::Widget, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_response("ok", "OK");
    d.present(Some(parent));
}

/// Shows a window with live output while `work` runs, then reports the result.
fn run_job(page: &Rc<Page>, parent: &gtk4::Widget, title: &str, work: impl FnOnce(&Sender<String>) -> Result<(), String> + Send + 'static) {
    page.busy.set(true);
    update_summary(page);

    let dialog = adw::Dialog::new();
    dialog.set_title(title);
    dialog.set_content_width(620);
    dialog.set_can_close(false);
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    body.set_margin_top(14);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);
    let head = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    let spinner = gtk4::Spinner::new();
    spinner.start();
    head.append(&spinner);
    let status = gtk4::Label::new(Some("Working… this can take a few minutes."));
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.set_hexpand(true);
    head.append(&status);
    body.append(&head);
    let log = gtk4::TextBuffer::new(None);
    let view = gtk4::TextView::with_buffer(&log);
    view.set_editable(false);
    view.set_monospace(true);
    view.set_cursor_visible(false);
    let sc = gtk4::ScrolledWindow::new();
    sc.set_min_content_height(240);
    sc.set_child(Some(&view));
    body.append(&sc);
    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    actions.set_halign(gtk4::Align::End);
    let restart = gtk4::Button::with_label("Restart now");
    restart.add_css_class("suggested-action");
    restart.set_visible(false);
    restart.connect_clicked(|_| {
        let _ = Command::new("systemctl").arg("reboot").spawn();
    });
    let close = gtk4::Button::with_label("Close");
    close.set_sensitive(false);
    actions.append(&restart);
    actions.append(&close);
    body.append(&actions);
    dialog.set_child(Some(&body));
    {
        let d = dialog.clone();
        close.connect_clicked(move |_| {
            d.set_can_close(true);
            d.close();
        });
    }
    dialog.present(Some(parent));

    let (tx, rx) = channel::<String>();
    let (done_tx, done_rx) = channel::<Result<(), String>>();
    std::thread::spawn(move || {
        let r = work(&tx);
        let _ = done_tx.send(r);
    });

    let page = page.clone();
    let archive_trouble = std::cell::Cell::new(false);
    glib::timeout_add_local(Duration::from_millis(100), move || {
        while let Ok(line) = rx.try_recv() {
            if is_archive_trouble(&line) {
                archive_trouble.set(true);
            }
            let mut end = log.end_iter();
            log.insert(&mut end, &format!("{line}\n"));
            let mark = log.create_mark(None, &log.end_iter(), false);
            view.scroll_to_mark(&mark, 0.0, false, 0.0, 0.0);
            log.delete_mark(&mark);
        }
        match done_rx.try_recv() {
            Ok(result) => {
                spinner.stop();
                spinner.set_visible(false);
                match result {
                    Ok(()) => {
                        let must = FORCE_RESTART.swap(false, std::sync::atomic::Ordering::SeqCst) || updates::restart_pending();
                        status.set_text(if must { "Done. Restart your computer to finish." } else { "Done." });
                        restart.set_visible(must);
                    }
                    Err(e) if archive_trouble.get() => status.set_text(&format!("{ARCHIVE_HINT}\n\n{e}")),
                    Err(e) => status.set_text(&format!("Something went wrong.\n{e}")),
                }
                close.set_sensitive(true);
                dialog.set_can_close(true);
                page.busy.set(false);
                check(&page);
                load_history(&page);
                glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}

fn install(page: &Rc<Page>, from: &gtk4::Widget, system: bool, zohara: Vec<String>) {
    let pending = !page.set.borrow().system.is_empty();
    let left_to_store = page.set.borrow().left_to_store.clone();
    if page.busy.get() {
        return;
    }
    let gate = page.set.borrow().plasma_x11;
    if gate.blocks_update() {
        message(from, gate.title(), gate.explanation());
        return;
    }
    let go = {
        let (page, from) = (page.clone(), from.clone());
        move |x11_agreed: bool| run_job(&page, &from, "Updating", move |tx| updates::apply(system, pending, &zohara, x11_agreed, &left_to_store, tx))
    };
    if !(system && gate == Gate::Warn) {
        go(false);
        return;
    }
    let d = adw::AlertDialog::new(Some(gate.title()), Some(gate.explanation()));
    d.set_body_use_markup(false);
    d.add_responses(&[("cancel", "Cancel"), ("update", "Update and remove Plasma (X11)")]);
    d.set_response_appearance("update", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    let go = RefCell::new(Some(go));
    d.connect_response(None, move |_, r| {
        if r == "update" {
            if let Some(go) = go.borrow_mut().take() {
                go(true);
            }
        }
    });
    d.present(Some(from));
}

// ── Going back ─────────────────────────────────────────────────────────────

struct HistoryData {
    last: Option<Transaction>,
    zohara: Vec<String>,
    snap: SnapStatus,
    /// `None`: they exist but listing them needs a password.
    snaps: Option<Vec<Snapshot>>,
}

fn load_history(page: &Rc<Page>) {
    let p = page.clone();
    background(
        || {
            let zohara = Command::new("pacman")
                .arg("-Qq")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.starts_with("zohara-")).map(String::from).collect())
                .unwrap_or_default();
            let snap = updates::snapshot_status();
            let snaps = if snap.configured { updates::list_snapshots(false).ok() } else { Some(Vec::new()) };
            HistoryData { last: updates::last_update(), zohara, snap, snaps }
        },
        move |h| render_history(&p, h),
    );
}

fn render_history(page: &Rc<Page>, h: HistoryData) {
    while let Some(c) = page.history.first_child() {
        page.history.remove(&c);
    }
    let g = adw::PreferencesGroup::new();
    g.set_title("Go back");
    g.set_description(Some("If an update didn't turn out well, you can return to the version you had before."));

    // Undo the last update.
    let undo = adw::ActionRow::new();
    undo.set_title("Undo the last update");
    match &h.last {
        Some(t) => undo.set_subtitle(&glib::markup_escape_text(&format!("{} package{} updated on {}", t.upgraded.len(), if t.upgraded.len() == 1 { "" } else { "s" }, t.when))),
        None => undo.set_subtitle("There's no recent update to undo"),
    }
    undo.add_prefix(&gtk4::Image::from_icon_name("edit-undo-symbolic"));
    let undo_btn = gtk4::Button::with_label("Undo…");
    undo_btn.set_valign(gtk4::Align::Center);
    undo_btn.set_sensitive(h.last.is_some());
    undo.add_suffix(&undo_btn);
    g.add(&undo);
    if let Some(t) = h.last.clone() {
        let p = page.clone();
        undo_btn.connect_clicked(move |b| {
            let (files, missing) = updates::files_to_undo(&t);
            let parent: gtk4::Widget = b.clone().upcast();
            if !missing.is_empty() {
                message(&parent, "Can't undo this update", &format!("These earlier versions are no longer saved on this computer:\n{}", missing.join("\n")));
                return;
            }
            let d = adw::AlertDialog::new(Some("Undo the last update?"), Some(&format!("{} package{} will go back to the version you had before. Your files and settings aren't touched.", files.len(), if files.len() == 1 { "" } else { "s" })));
            d.add_responses(&[("cancel", "Cancel"), ("undo", "Undo update")]);
            d.set_response_appearance("undo", adw::ResponseAppearance::Destructive);
            let (p2, parent2) = (p.clone(), parent.clone());
            d.connect_response(None, move |_, r| {
                if r == "undo" {
                    let files = files.clone();
                    run_job(&p2, &parent2, "Going back", move |tx| updates::downgrade(&files, tx));
                }
            });
            d.present(Some(&parent));
        });
    }

    // Zohara apps, one by one.
    if !h.zohara.is_empty() {
        let ex = adw::ExpanderRow::new();
        ex.set_title("Zohara apps");
        ex.set_subtitle("Return one of them to an earlier version");
        ex.add_prefix(&gtk4::Image::from_icon_name("system-software-install-symbolic"));
        for name in &h.zohara {
            let row = adw::ActionRow::new();
            row.set_title(&glib::markup_escape_text(name));
            row.set_subtitle(&glib::markup_escape_text(&updates::installed_version(name).unwrap_or_default()));
            let b = gtk4::Button::with_label("Go back…");
            b.set_valign(gtk4::Align::Center);
            let (p, n) = (page.clone(), name.clone());
            b.connect_clicked(move |b| pick_pacman_version(&p, b.upcast_ref(), &n));
            row.add_suffix(&b);
            ex.add_row(&row);
        }
        g.add(&ex);
    }

    page.history.append(&g);
    page.history.append(&restore_group(page, &h));
}

/// Whole-system restore points (Btrfs snapshots).
fn restore_group(page: &Rc<Page>, h: &HistoryData) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("Restore the whole system");
    g.set_description(Some("A restore point is saved automatically before and after every update. Restoring one puts apps and system files back as they were; your own files in Home aren't touched."));

    let info = |title: &str, sub: &str, icon: &str| {
        let r = adw::ActionRow::new();
        r.set_title(title);
        r.set_subtitle(sub);
        r.add_prefix(&gtk4::Image::from_icon_name(icon));
        r
    };
    if !h.snap.supported {
        g.add(&info("System restore is off", "This computer wasn't installed with Btrfs, which restore points need. A fresh install with Btrfs (the default) turns it on.", "dialog-information-symbolic"));
        return g;
    }
    if !h.snap.configured {
        g.add(&info("Setting up system restore…", "It finishes the next time you restart.", "emblem-synchronizing-symbolic"));
        return g;
    }

    let ex = adw::ExpanderRow::new();
    ex.set_title("Restore points");
    ex.add_prefix(&gtk4::Image::from_icon_name("document-open-recent-symbolic"));
    g.add(&ex);
    match &h.snaps {
        Some(list) => fill_restore_points(page, &ex, list),
        None => {
            ex.set_subtitle("Show them to choose one");
            let show = gtk4::Button::with_label("Show…");
            show.set_valign(gtk4::Align::Center);
            let (p, ex2) = (page.clone(), ex.clone());
            show.connect_clicked(move |b| {
                b.set_sensitive(false);
                let (p, ex, b) = (p.clone(), ex2.clone(), b.clone());
                background(|| updates::list_snapshots(true), move |r| {
                    b.set_sensitive(true);
                    match r {
                        Ok(list) => {
                            b.set_visible(false);
                            fill_restore_points(&p, &ex, &list);
                        }
                        Err(e) => ex.set_subtitle(&glib::markup_escape_text(&e)),
                    }
                });
            });
            ex.add_suffix(&show);
        }
    }
    g
}

fn fill_restore_points(page: &Rc<Page>, ex: &adw::ExpanderRow, list: &[Snapshot]) {
    ex.set_subtitle(&format!("{} saved", list.len()));
    if list.is_empty() {
        let r = adw::ActionRow::new();
        r.set_title("None yet");
        ex.add_row(&r);
    }
    for s in list.iter().take(30) {
        let row = adw::ActionRow::new();
        row.set_title(&glib::markup_escape_text(&s.title()));
        row.set_subtitle(&glib::markup_escape_text(&s.date));
        let b = gtk4::Button::with_label("Restore…");
        b.set_valign(gtk4::Align::Center);
        let (p, n, title) = (page.clone(), s.number, s.title());
        b.connect_clicked(move |b| {
            let d = adw::AlertDialog::new(
                Some("Restore the system to this point?"),
                Some(&format!("“{title}”. Apps and system files go back as they were then, and you'll restart your computer. Your own files in Home aren't touched. Anything installed or changed since will be undone.")),
            );
            d.add_responses(&[("cancel", "Cancel"), ("restore", "Restore")]);
            d.set_response_appearance("restore", adw::ResponseAppearance::Destructive);
            let (p2, parent) = (p.clone(), b.clone().upcast::<gtk4::Widget>());
            d.connect_response(None, move |_, r| {
                if r == "restore" {
                    run_job(&p2, &parent, "Restoring", move |tx| {
                        let res = updates::restore_snapshot(n, tx);
                        if res.is_ok() {
                            FORCE_RESTART.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                        res
                    });
                }
            });
            d.present(Some(b));
        });
        row.add_suffix(&b);

        let del = gtk4::Button::from_icon_name("user-trash-symbolic");
        del.add_css_class("flat");
        del.set_valign(gtk4::Align::Center);
        del.set_tooltip_text(Some("Delete this restore point"));
        let (p, n, title) = (page.clone(), s.number, s.title());
        del.connect_clicked(move |b| {
            let d = adw::AlertDialog::new(
                Some("Delete this restore point?"),
                Some(&format!("“{title}” is removed and its disk space is freed. You can no longer go back to that point. Other restore points and your files aren't touched.")),
            );
            d.add_responses(&[("cancel", "Cancel"), ("delete", "Delete")]);
            d.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
            let (p2, parent) = (p.clone(), b.clone().upcast::<gtk4::Widget>());
            d.connect_response(None, move |_, r| {
                if r == "delete" {
                    run_job(&p2, &parent, "Deleting", move |tx| updates::delete_snapshot(n, tx));
                }
            });
            d.present(Some(b));
        });
        row.add_suffix(&del);
        ex.add_row(&row);
    }
}

const MAX_CHOICES: usize = 5;

fn pick_pacman_version(page: &Rc<Page>, from: &gtk4::Widget, name: &str) {
    let (name2, from2, page2) = (name.to_string(), from.clone(), page.clone());
    from.set_sensitive(false);
    let from_btn = from.clone();
    background(
        {
            let n = name.to_string();
            move || updates::older_versions(&n)
        },
        move |versions| {
            from_btn.set_sensitive(true);
            if versions.is_empty() {
                message(&from2, "No earlier version saved", &format!("{name2} has no earlier version stored on this computer."));
                return;
            }
            let versions: Vec<_> = versions.into_iter().take(MAX_CHOICES).collect();
            let d = adw::AlertDialog::new(Some(&format!("Go back to which version of {name2}?")), Some("Choose the version to return to."));
            d.add_response("cancel", "Cancel");
            for (i, v) in versions.iter().enumerate() {
                d.add_response(&format!("v{i}"), &v.version);
            }
            let (page3, from3) = (page2.clone(), from2.clone());
            d.connect_response(None, move |_, r| {
                if let Some(i) = r.strip_prefix('v').and_then(|s| s.parse::<usize>().ok()) {
                    if let Some(v) = versions.get(i) {
                        let files = vec![v.path.clone()];
                        run_job(&page3, &from3, "Going back", move |tx| updates::downgrade(&files, tx));
                    }
                }
            });
            d.present(Some(&from2));
        },
    );
}


#[cfg(test)]
mod archive_hint_tests {
    use super::*;

    #[test]
    fn the_timeouts_of_the_archive_are_recognised_and_other_lines_are_not() {
        assert!(is_archive_trouble("error: failed retrieving file 'core.db' from archive.archlinux.org : Connection timed out after 10000 milliseconds"));
        assert!(is_archive_trouble("error: failed retrieving file 'x' from archive.archlinux.org : Could not resolve host: archive.archlinux.org"));
        assert!(!is_archive_trouble("error: failed retrieving file 'x' from github.com : Connection timed out"), "other servers are not the archive");
        assert!(!is_archive_trouble(":: Synchronizing package databases..."));
        assert!(ARCHIVE_HINT.contains("Nothing was changed") && ARCHIVE_HINT.contains("hotspot"));
    }
}
