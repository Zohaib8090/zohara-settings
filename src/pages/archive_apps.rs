//! Settings > Apps > "Apps from archives": install a program that comes as a `.tar.gz` (or `.tar.xz`, `.tar.bz2`, `.tar.zst`),
//! see the ones installed this way, and remove them. The work is in `backend::archive_install`.

use crate::backend::archive_install as ai;
use crate::backend::worker::in_background;
use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;
use std::path::PathBuf;

fn message(w: &impl IsA<gtk4::Widget>, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.set_body_use_markup(false);
    d.add_response("ok", "OK");
    d.present(Some(w));
}

/// The group shown on the Apps page. It rebuilds itself after every change.
pub fn build() -> gtk4::Box {
    let holder = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    fill(&holder);
    holder
}

/// `/home/me/.local/share/x` -> `~/.local/share/x`.
fn tilde_path(p: &std::path::Path) -> String {
    let full = p.to_string_lossy().to_string();
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() && (full == h || full.starts_with(&format!("{h}/"))) => format!("~{}", &full[h.len()..]),
        _ => full,
    }
}

fn fill(holder: &gtk4::Box) {
    while let Some(c) = holder.first_child() {
        holder.remove(&c);
    }
    let g = adw::PreferencesGroup::new();
    g.set_title("Apps from archives");
    g.set_description(Some("For programs that come as a .tar.gz or similar file. Zohara looks inside first, unpacks the app into its own folder and adds it to the Start menu."));
    let pick = gtk4::Button::with_label("Install from an archive…");
    pick.add_css_class("suggested-action");
    pick.set_valign(gtk4::Align::Center);
    {
        let holder = holder.clone();
        pick.connect_clicked(move |_| choose_file(&holder));
    }
    // The button sits in its own row under the text: in the header it ran into the description.
    let add_row = adw::ActionRow::new();
    add_row.set_title("Add a program from an archive");
    add_row.set_subtitle("Pick the file; you can remove the program here later.");
    add_row.set_activatable(false);
    add_row.add_prefix(&gtk4::Image::from_icon_name("package-x-generic-symbolic"));
    add_row.add_suffix(&pick);
    g.add(&add_row);

    ai::tidy(&ai::Dirs::real());
    let installed = ai::list_installed(&ai::Dirs::real());
    if installed.is_empty() {
        let r = adw::ActionRow::new();
        r.set_title("Nothing installed from an archive yet");
        r.set_activatable(false);
        g.add(&r);
    }
    for app in installed {
        let r = adw::ActionRow::new();
        r.set_use_markup(false);
        r.set_title(&app.name);
        // ~/.local/share/zohara/archive-apps/name instead of /home/<user>/...; the whole path shows on hover.
        r.set_subtitle(&tilde_path(&app.dir));
        r.set_tooltip_text(Some(&app.dir.to_string_lossy()));
        r.set_activatable(false);
        let remove = gtk4::Button::with_label("Remove");
        remove.add_css_class("destructive-action");
        remove.set_valign(gtk4::Align::Center);
        {
            let (holder, slug, name) = (holder.clone(), app.slug.clone(), app.name.clone());
            remove.connect_clicked(move |b| confirm_remove(b, &holder, &slug, &name));
        }
        r.add_suffix(&remove);
        g.add(&r);
    }
    holder.append(&g);
}

fn confirm_remove(from: &gtk4::Button, holder: &gtk4::Box, slug: &str, name: &str) {
    let d = adw::AlertDialog::new(Some(&format!("Remove {name}?")), Some("Its folder and its Start menu entry are deleted. Files you made with it elsewhere are not touched."));
    d.set_body_use_markup(false);
    d.add_responses(&[("cancel", "Cancel"), ("remove", "Remove")]);
    d.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    let (holder, slug) = (holder.clone(), slug.to_string());
    d.connect_response(None, move |_, id| {
        if id != "remove" {
            return;
        }
        let (holder, s) = (holder.clone(), slug.clone());
        in_background(
            move || ai::remove(&s, &ai::Dirs::real()),
            move |r| {
                if let Err(e) = r {
                    message(&holder, "Couldn't remove it", &e);
                }
                fill(&holder);
            },
        );
    });
    d.present(Some(from));
}

fn choose_file(holder: &gtk4::Box) {
    let filter = gtk4::FileFilter::new();
    filter.set_name(Some("Archives (.tar.gz, .tar.xz, .tar.bz2, .tar.zst)"));
    for p in ["*.tar.gz", "*.tgz", "*.tar.xz", "*.txz", "*.tar.bz2", "*.tbz2", "*.tar.zst", "*.tar"] {
        filter.add_pattern(p);
    }
    let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
    filters.append(&filter);
    let dialog = gtk4::FileDialog::builder().title("Choose an archive").filters(&filters).build();
    let window = holder.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
    let holder = holder.clone();
    dialog.open(window.as_ref(), gtk4::gio::Cancellable::NONE, move |res| {
        if let Some(path) = res.ok().and_then(|f| f.path()) {
            inspect_and_offer(&holder, path);
        }
    });
}

fn inspect_and_offer(holder: &gtk4::Box, path: PathBuf) {
    let holder = holder.clone();
    let p = path.clone();
    in_background(move || ai::inspect(&p), move |res| match res {
        Err(e) => message(&holder, "Can't read this archive", &e),
        Ok(info) => {
            if let Some(problem) = &info.problem {
                message(&holder, "This archive was not unpacked", problem);
            } else if info.kind != ai::Kind::PortableApp {
                message(&holder, "Not an app Zohara can install this way", &ai::explain(&info));
            } else {
                offer_install(&holder, path, info);
            }
        }
    });
}

fn offer_install(holder: &gtk4::Box, path: PathBuf, info: ai::Inspection) {
    let d = adw::AlertDialog::new(
        Some(&format!("Install {}?", info.suggested_name)),
        Some(&format!("{} It takes about {} once unpacked.", ai::explain(&info), ai::readable_size(info.total_size))),
    );
    d.set_body_use_markup(false);
    let extra = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    let name = gtk4::Entry::new();
    name.set_text(&info.suggested_name);
    name.set_placeholder_text(Some("Name in the Start menu"));
    extra.append(&name);
    let program = gtk4::DropDown::from_strings(&info.candidates.iter().map(String::as_str).collect::<Vec<_>>());
    if info.candidates.len() > 1 {
        extra.append(&gtk4::Label::builder().label("Starts with:").halign(gtk4::Align::Start).build());
        extra.append(&program);
    }
    d.set_extra_child(Some(&extra));
    d.add_responses(&[("cancel", "Cancel"), ("install", "Install")]);
    d.set_response_appearance("install", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("install"));
    d.set_close_response("cancel");
    let holder2 = holder.clone();
    d.connect_response(None, move |_, id| {
        if id != "install" {
            return;
        }
        let exec = info.candidates.get(program.selected() as usize).cloned().unwrap_or_default();
        let job = Job { path: path.clone(), name: name.text().trim().to_string(), exec, different: Vec::new(), second: false };
        if job.name.is_empty() {
            message(&holder2, "Couldn't install the app", "Give the app a name.");
            return;
        }
        check_then_install(&holder2, job);
    });
    d.present(Some(holder));
}

/// What the person asked to install.
#[derive(Clone)]
struct Job {
    path: PathBuf,
    name: String,
    exec: String,
    /// Apps with the same program name that the person said are different apps.
    different: Vec<String>,
    /// The person asked for a second copy beside one installed another way.
    second: bool,
}

/// Installs straight away only when no copy of the app is here yet; otherwise asks what to do about the one that is.
fn check_then_install(holder: &gtk4::Box, job: Job) {
    let holder = holder.clone();
    let looked = job.clone();
    in_background(
        move || {
            ai::tidy(&ai::Dirs::real());
            ai::existing_copies(&looked.name, &looked.exec, &ai::Dirs::real(), &ai::other_menus())
        },
        move |copies| match copies.into_iter().find(|c| still_to_ask(c, &job)) {
            None => run_install(&holder, job, None),
            Some(ai::Existing::Archive { app, same_name }) => ask_replace(&holder, job, app, same_name),
            Some(copy @ ai::Existing::Elsewhere { .. }) => ask_second_copy(&holder, job, &copy),
        },
    );
}

/// Whether the person still has to be asked about this copy.
fn still_to_ask(copy: &ai::Existing, job: &Job) -> bool {
    match copy {
        ai::Existing::Archive { same_name: true, .. } => true,
        ai::Existing::Archive { app, .. } => !job.different.contains(&app.slug),
        ai::Existing::Elsewhere { .. } => !job.second,
    }
}

/// One app, one copy: swap the old one for the new one, or leave things as they are. When only the program inside is
/// called the same, it may be another app, so it can also be installed beside it.
fn ask_replace(holder: &gtk4::Box, job: Job, old: ai::Installed, same_name: bool) {
    let swap = format!(
        "The files in {} are swapped for the new ones, and the old copy goes to the Trash with anything saved inside that folder. Settings kept elsewhere in your home folder stay. Close the app first.",
        tilde_path(&old.dir)
    );
    let (title, body) = if same_name {
        (format!("{} is already installed", old.name), format!("Replace it with the copy from this archive? {swap}"))
    } else {
        (
            format!("Is this the same app as {}?", old.name),
            format!("{} starts a program with the same name. If this archive is a newer copy of it, replace it. {swap} If it is a different app, install it separately.", old.name),
        )
    };
    let d = adw::AlertDialog::new(Some(&title), Some(&body));
    d.set_body_use_markup(false);
    d.add_response("cancel", "Cancel");
    if !same_name {
        d.add_response("separate", "Install separately");
    }
    d.add_response("replace", &format!("Replace {}", old.name));
    d.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    let holder2 = holder.clone();
    d.connect_response(None, move |_, id| match id {
        "replace" => run_install(&holder2, job.clone(), Some(old.slug.clone())),
        // there may be other apps to ask about, or a copy installed another way: look again
        "separate" => {
            let mut next = job.clone();
            next.different.push(old.slug.clone());
            check_then_install(&holder2, next);
        }
        _ => {}
    });
    d.present(Some(holder));
}

/// The same app from another place cannot be replaced from here; a second copy is only made when asked for, and is
/// named so the two can be told apart.
fn ask_second_copy(holder: &gtk4::Box, job: Job, copy: &ai::Existing) {
    let (title, how) = ai::already_installed(copy);
    let second = format!("{} (archive)", job.name);
    let body = format!("{how} Installing this archive would add a second copy, shown as \"{second}\" in the Start menu. The first one stays as it is.");
    let d = adw::AlertDialog::new(Some(&title), Some(&body));
    d.set_body_use_markup(false);
    d.add_responses(&[("cancel", "Cancel"), ("second", "Add a second copy")]);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    let holder2 = holder.clone();
    d.connect_response(None, move |_, id| {
        if id == "second" {
            // the new name may itself be installed already: check again under it
            check_then_install(&holder2, Job { name: second.clone(), second: true, ..job.clone() });
        }
    });
    d.present(Some(holder));
}

fn run_install(holder: &gtk4::Box, job: Job, replacing: Option<String>) {
    let holder = holder.clone();
    let replaced = replacing.is_some();
    // unpacking a big app takes a while: say so, and do not take a second one meanwhile
    holder.set_sensitive(false);
    let busy = gtk4::Label::new(Some(&format!("Unpacking {}…", job.name)));
    busy.add_css_class("dim-label");
    busy.set_margin_top(8);
    holder.append(&busy);
    in_background(
        move || match replacing {
            Some(old) => ai::replace(&job.path, &job.exec, &old, &ai::Dirs::real()),
            None => ai::install(&job.path, &job.name, &job.exec, &ai::Dirs::real()),
        },
        move |r| {
            holder.set_sensitive(true);
            fill(&holder);
            match r {
                Ok(done) => {
                    let title = if replaced { format!("{} was replaced", done.name) } else { format!("{} is installed", done.name) };
                    let mut body = format!("{} is in the Start menu. You can remove it from this list later.", done.name);
                    if let Some(note) = &done.note {
                        body = format!("{body} {note}");
                    }
                    message(&holder, &title, &body);
                }
                Err(e) => message(&holder, "Couldn't install the app", &e),
            }
        },
    );
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn the_home_folder_is_shown_as_a_tilde() {
        std::env::set_var("HOME", "/home/me");
        assert_eq!(tilde_path(std::path::Path::new("/home/me/.local/share/zohara/archive-apps/toolbox")), "~/.local/share/zohara/archive-apps/toolbox");
        assert_eq!(tilde_path(std::path::Path::new("/home/mexico/x")), "/home/mexico/x", "only a real prefix counts");
        assert_eq!(tilde_path(std::path::Path::new("/opt/x")), "/opt/x");
    }
}
