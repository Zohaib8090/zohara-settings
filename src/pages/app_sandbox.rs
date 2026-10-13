//! Restricted mode for apps that are not Flatpaks (system packages, the AUR, AppImages): the switch that puts the app in a
//! sandbox and the choices for what it may use. What it does, and its tests, live in `backend::sandbox`.

use super::app_details::{Kind, Target};
use crate::backend::app_details as ad;
use crate::backend::sandbox::{self as sb, Folder, HomeAccess, Profile};
use crate::backend::worker::in_background;
use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn message(from: &impl IsA<gtk4::Widget>, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_response("ok", "OK");
    d.present(Some(from));
}

/// The person's ordinary folders and what they are called, from `~/.config/user-dirs.dirs` (they may be translated).
fn user_folders() -> Vec<(&'static str, PathBuf)> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let text = std::fs::read_to_string(home.join(".config/user-dirs.dirs")).unwrap_or_default();
    let find = |key: &str, fallback: &str| -> PathBuf {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .map(|v| v.trim().trim_matches('"').replace("$HOME", &home.to_string_lossy()))
            .filter(|v| v.starts_with('/'))
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(fallback))
    };
    vec![
        ("Downloads", find("XDG_DOWNLOAD_DIR", "Downloads")),
        ("Documents", find("XDG_DOCUMENTS_DIR", "Documents")),
        ("Pictures", find("XDG_PICTURES_DIR", "Pictures")),
        ("Music", find("XDG_MUSIC_DIR", "Music")),
        ("Videos", find("XDG_VIDEOS_DIR", "Videos")),
        ("Desktop", find("XDG_DESKTOP_DIR", "Desktop")),
    ]
}

/// The names an app uses for its own settings folders, so Restricted mode can keep them.
fn own_names(kind: &Kind, desktop_id: &str, app_name: &str) -> Vec<String> {
    let mut names: Vec<String> = match kind {
        Kind::Pacman(pkg) | Kind::Aur(pkg) => ad::package_names(pkg, desktop_id).all,
        _ => Vec::new(),
    };
    let stem = desktop_id.trim_end_matches(".desktop");
    for n in [stem.to_string(), stem.rsplit('.').next().unwrap_or(stem).to_string(), app_name.to_lowercase().replace(' ', "-")] {
        if !n.is_empty() && !names.contains(&n) {
            names.push(n);
        }
    }
    names
}

fn access_index(f: Option<&Folder>) -> u32 {
    match f {
        None => 0,
        Some(f) if !f.write => 1,
        Some(_) => 2,
    }
}

const ACCESS: [&str; 3] = ["No access", "Read only", "Read and write"];

fn set_folder(profile: &mut Profile, path: &str, access: u32) {
    profile.folders.retain(|f| f.path != path);
    match access {
        1 => profile.folders.push(Folder { path: path.to_string(), write: false }),
        2 => profile.folders.push(Folder { path: path.to_string(), write: true }),
        _ => {}
    }
}

pub fn build(target: &Target, dialog: &adw::Dialog) -> gtk4::Box {
    let widget = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
    let id = target.desktop_id.clone();
    let usable = sb::safe_id(&id) && Path::new("/usr/bin/bwrap").exists();

    let main = adw::PreferencesGroup::new();
    main.set_title("Restricted mode (experimental)");
    main.set_description(Some(
        "This app is not fenced in: it can use everything your account can. Restricted mode runs it in a sandbox, like a Flatpak app, with only what you allow below. It applies when the app is opened from the menu; an app started another way (from a terminal, or by another program) is not restricted. If the app misbehaves, turn it off.",
    ));
    let enabled = adw::SwitchRow::new();
    enabled.set_title("Run this app in a sandbox");
    enabled.set_subtitle(if usable { "Takes effect the next time the app is opened" } else { "Needs the “bubblewrap” program, which is not installed" });
    enabled.set_sensitive(usable);
    enabled.set_active(usable && sb::is_enabled(&id));
    main.add(&enabled);
    widget.append(&main);

    let profile: Rc<RefCell<Profile>> = Rc::new(RefCell::new(sb::load_profile(&id).unwrap_or_default()));

    // The choices, shown while it is on.
    let choices = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
    choices.set_visible(enabled.is_active());
    widget.append(&choices);

    let access = adw::PreferencesGroup::new();
    access.set_title("What it may use");
    let net = adw::SwitchRow::new();
    net.set_title("Internet");
    net.set_subtitle("Use the internet and your local network");
    let sound = adw::SwitchRow::new();
    sound.set_title("Sound and microphone");
    sound.set_subtitle("Play sound, and record when it is allowed");
    let camera = adw::SwitchRow::new();
    camera.set_title("Camera");
    camera.set_subtitle("Use webcams");
    let devices = adw::SwitchRow::new();
    devices.set_title("USB devices and game controllers");
    devices.set_subtitle("Use input devices, controllers and USB hardware");
    let home = adw::ComboRow::new();
    home.set_title("Your files");
    home.set_subtitle("How much of your home folder it can see");
    home.set_model(Some(&gtk4::StringList::new(&["Only its own settings and the folders below", "Everything, read only", "Everything"])));
    for r in [&net, &sound, &camera, &devices] {
        access.add(r);
    }
    access.add(&home);
    choices.append(&access);

    let folders = adw::PreferencesGroup::new();
    folders.set_title("Folders");
    folders.set_description(Some("Folders it can use besides its own settings. If it forgets its settings, add its folder here."));
    choices.append(&folders);
    let folder_rows: Rc<RefCell<Vec<gtk4::Widget>>> = Rc::default();

    let loading = Rc::new(Cell::new(true));
    let save: Rc<dyn Fn()> = {
        let (profile, id, dialog, enabled, loading) = (profile.clone(), id.clone(), dialog.clone(), enabled.clone(), loading.clone());
        Rc::new(move || {
            if loading.get() || !enabled.is_active() {
                return;
            }
            let p = profile.borrow().clone();
            let (id, dialog) = (id.clone(), dialog.clone());
            in_background(move || sb::save_profile(&id, &p), move |res| {
                if let Err(e) = res {
                    message(&dialog, "Couldn't save it", &e);
                }
            });
        })
    };

    // Draws the folder rows from the saved choices.
    let redraw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    let fill: Rc<dyn Fn()> = {
        let (folders, folder_rows, profile, save, redraw, dialog) = (folders.clone(), folder_rows.clone(), profile.clone(), save.clone(), redraw.clone(), dialog.clone());
        Rc::new(move || {
            for w in folder_rows.borrow_mut().drain(..) {
                folders.remove(&w);
            }
            let again = redraw.borrow().clone();
            let standard = user_folders();
            for (label, path) in &standard {
                let p = path.to_string_lossy().to_string();
                let row = adw::ComboRow::new();
                row.set_title(label);
                row.set_model(Some(&gtk4::StringList::new(&ACCESS)));
                row.set_selected(access_index(profile.borrow().folders.iter().find(|f| f.path == p)));
                let (profile, save) = (profile.clone(), save.clone());
                let loaded = Rc::new(Cell::new(false));
                let l2 = loaded.clone();
                row.connect_selected_notify(move |r| {
                    if !l2.get() {
                        return;
                    }
                    set_folder(&mut profile.borrow_mut(), &p, r.selected());
                    save();
                });
                loaded.set(true);
                folders.add(&row);
                folder_rows.borrow_mut().push(row.upcast());
            }
            // Folders added by hand.
            let standard_paths: Vec<String> = standard.iter().map(|(_, p)| p.to_string_lossy().to_string()).collect();
            let custom: Vec<Folder> = profile.borrow().folders.iter().filter(|f| !standard_paths.contains(&f.path)).cloned().collect();
            for f in custom {
                let row = adw::ComboRow::new();
                row.set_title(&glib::markup_escape_text(&f.path));
                row.set_model(Some(&gtk4::StringList::new(&ACCESS)));
                row.set_selected(access_index(Some(&f)));
                let remove = gtk4::Button::from_icon_name("user-trash-symbolic");
                remove.add_css_class("flat");
                remove.set_valign(gtk4::Align::Center);
                row.add_suffix(&remove);
                let loaded = Rc::new(Cell::new(false));
                {
                    let (profile, save, path, l2) = (profile.clone(), save.clone(), f.path.clone(), loaded.clone());
                    row.connect_selected_notify(move |r| {
                        if l2.get() {
                            set_folder(&mut profile.borrow_mut(), &path, r.selected());
                            save();
                        }
                    });
                }
                {
                    let (profile, save, path, again) = (profile.clone(), save.clone(), f.path.clone(), again.clone());
                    remove.connect_clicked(move |_| {
                        set_folder(&mut profile.borrow_mut(), &path, 0);
                        save();
                        if let Some(a) = &again {
                            a();
                        }
                    });
                }
                loaded.set(true);
                folders.add(&row);
                folder_rows.borrow_mut().push(row.upcast());
            }
            let add = adw::ActionRow::new();
            add.set_title("Add a folder…");
            add.add_prefix(&gtk4::Image::from_icon_name("folder-new-symbolic"));
            let add_btn = gtk4::Button::with_label("Choose");
            add_btn.set_valign(gtk4::Align::Center);
            add.add_suffix(&add_btn);
            {
                let (profile, save, again, dialog) = (profile.clone(), save.clone(), again.clone(), dialog.clone());
                add_btn.connect_clicked(move |b| {
                    let chooser = gtk4::FileDialog::new();
                    chooser.set_title("Choose a folder for the app");
                    let (profile, save, again, dialog) = (profile.clone(), save.clone(), again.clone(), dialog.clone());
                    let parent = b.root().and_downcast::<gtk4::Window>();
                    chooser.select_folder(parent.as_ref(), None::<&gtk4::gio::Cancellable>, move |res| {
                        let Some(path) = res.ok().and_then(|f| f.path()) else { return };
                        let path = path.to_string_lossy().to_string();
                        if !sb::safe_folder(&path) {
                            message(&dialog, "Can't use that folder", "Choose a folder inside your home folder or another disk, not the whole computer.");
                            return;
                        }
                        set_folder(&mut profile.borrow_mut(), &path, 2);
                        save();
                        if let Some(a) = &again {
                            a();
                        }
                    });
                });
            }
            folders.add(&add);
            folder_rows.borrow_mut().push(add.upcast());
        })
    };
    *redraw.borrow_mut() = Some(fill.clone());

    // Show the saved choices.
    {
        let p = profile.borrow().clone();
        net.set_active(p.network);
        sound.set_active(p.sound);
        camera.set_active(p.camera);
        devices.set_active(p.devices);
        home.set_selected(match p.home {
            HomeAccess::Chosen => 0,
            HomeAccess::ReadOnly => 1,
            HomeAccess::Everything => 2,
        });
    }
    fill();
    loading.set(false);

    for (row, which) in [(&net, 0), (&sound, 1), (&camera, 2), (&devices, 3)] {
        let (profile, save, loading) = (profile.clone(), save.clone(), loading.clone());
        row.connect_active_notify(move |r| {
            if loading.get() {
                return;
            }
            {
                let mut p = profile.borrow_mut();
                let on = r.is_active();
                match which {
                    0 => p.network = on,
                    1 => p.sound = on,
                    2 => p.camera = on,
                    _ => p.devices = on,
                }
            }
            save();
        });
    }
    {
        let (profile, save, loading) = (profile.clone(), save.clone(), loading.clone());
        home.connect_selected_notify(move |r| {
            if loading.get() {
                return;
            }
            profile.borrow_mut().home = match r.selected() {
                1 => HomeAccess::ReadOnly,
                2 => HomeAccess::Everything,
                _ => HomeAccess::Chosen,
            };
            save();
        });
    }

    // The switch itself.
    {
        let (profile, choices, dialog, id) = (profile.clone(), choices.clone(), dialog.clone(), id.clone());
        let (kind, name, path) = (target.kind.clone(), target.name.clone(), target.desktop_path.clone());
        let busy = Rc::new(Cell::new(false));
        enabled.connect_active_notify(move |sw| {
            if busy.get() {
                return;
            }
            let on = sw.is_active();
            sw.set_sensitive(false);
            let (profile, choices, dialog, id, kind, name, path, busy, sw2) = (profile.clone(), choices.clone(), dialog.clone(), id.clone(), kind.clone(), name.clone(), path.clone(), busy.clone(), sw.clone());
            let mut p = profile.borrow().clone();
            in_background(
                move || {
                    if on {
                        if p.own.is_empty() {
                            p.own = own_names(&kind, &id, &name);
                        }
                        sb::enable(&id, Path::new(&path), &p).map(|_| Some(p))
                    } else {
                        sb::disable(&id, Path::new(&path)).map(|_| None)
                    }
                },
                move |res| {
                    sw2.set_sensitive(true);
                    match res {
                        Ok(saved) => {
                            if let Some(p) = saved {
                                *profile.borrow_mut() = p;
                            }
                            choices.set_visible(on);
                        }
                        Err(e) => {
                            busy.set(true);
                            sw2.set_active(!on);
                            busy.set(false);
                            message(&dialog, "Couldn't change it", &e);
                        }
                    }
                },
            );
        });
    }
    widget
}
