//! The details screen of one installed app: how much space it uses (and clearing its cache or saved data), whether it
//! may show notifications, what a Flatpak app may do (network, files, sound, graphics, devices, Bluetooth, camera,
//! microphone), and uninstalling it. What each button does, and its tests, live in `backend::app_details`.

use crate::backend::app_details as ad;
use crate::backend::kconfig;
use crate::backend::worker::in_background;
use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;
use std::cell::Cell;
use std::rc::Rc;

/// Where an app comes from: decides what can be shown and changed.
#[derive(Clone)]
pub enum Kind {
    Flatpak(String),
    Pacman(String),
    /// A package built from the AUR.
    Aur(String),
    /// An AppImage installed through the Store (its id).
    AppImage(String),
    Other,
}

#[derive(Clone)]
pub struct Target {
    pub name: String,
    pub icon: Option<gtk4::gio::Icon>,
    pub version: String,
    pub kind: Kind,
    /// The launcher's file name: Plasma knows the app's notifications by it.
    pub desktop_id: String,
    /// Where the launcher is (the graphics choice is stored through it).
    pub desktop_path: String,
}

impl Target {
    fn flatpak_id(&self) -> Option<&str> {
        match &self.kind {
            Kind::Flatpak(id) => Some(id),
            _ => None,
        }
    }

}

fn message(from: &impl IsA<gtk4::Widget>, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_response("ok", "OK");
    d.present(Some(from));
}

fn switch_row(title: &str, subtitle: &str) -> adw::SwitchRow {
    let r = adw::SwitchRow::new();
    r.set_title(title);
    r.set_subtitle(subtitle);
    r.set_sensitive(false); // until the real state has been read
    r
}

/// Everything slow, read off the UI thread.
struct Loaded {
    app_size: Option<String>,
    data_bytes: u64,
    cache_bytes: u64,
    /// An ordinary app's folders in the person's own folders, each with its size, and the app's programs.
    folders: Vec<(ad::Found, u64)>,
    programs: Vec<String>,
    permissions: Option<ad::Context>,
    camera: Option<bool>,
    microphone: Option<bool>,
    notifications_portal: Option<bool>,
    running: bool,
}

fn load(kind: Kind, desktop_id: String) -> Loaded {
    let mut l = Loaded { app_size: None, data_bytes: 0, cache_bytes: 0, folders: Vec::new(), programs: Vec::new(), permissions: None, camera: None, microphone: None, notifications_portal: None, running: false };
    match &kind {
        Kind::Flatpak(id) => {
            l.app_size = ad::flatpak_app_size(id);
            if let Some(dir) = ad::flatpak_data_dir(id) {
                l.cache_bytes = ad::dir_size(&dir.join("cache"));
                l.data_bytes = ad::dir_size(&dir).saturating_sub(l.cache_bytes);
            }
            l.permissions = ad::effective_context(id);
            l.camera = ad::portal_state(id, ad::Portal::Camera);
            l.microphone = ad::portal_state(id, ad::Portal::Microphone);
            l.notifications_portal = ad::portal_state(id, ad::Portal::Notifications);
            l.running = ad::flatpak_running(id);
        }
        Kind::Pacman(pkg) | Kind::Aur(pkg) => {
            l.app_size = ad::pacman_app_size(pkg);
            fill_native(&mut l, ad::package_names(pkg, &desktop_id));
        }
        Kind::AppImage(slug) => {
            let file = crate::backend::community_apps::data_home().join("zohara-store/appimages").join(format!("{slug}.AppImage"));
            l.app_size = std::fs::metadata(file).ok().map(|m| ad::human_size(m.len()));
        }
        Kind::Other => fill_native(&mut l, ad::names_from_package_files("", "", &desktop_id)),
    }
    l
}

/// An ordinary app's folders, sizes and whether it is running, from the names its package gives.
fn fill_native(l: &mut Loaded, names: ad::Names) {
    l.folders = ad::native_folders(&names.all).into_iter().map(|f| {
        let size = ad::dir_size(&f.path);
        (f, size)
    }).collect();
    l.data_bytes = l.folders.iter().filter(|(f, _)| f.kind != ad::FolderKind::Cache).map(|(_, b)| *b).sum();
    l.cache_bytes = l.folders.iter().filter(|(f, _)| f.kind == ad::FolderKind::Cache).map(|(_, b)| *b).sum();
    let paths: Vec<std::path::PathBuf> = l.folders.iter().map(|(f, _)| f.path.clone()).collect();
    l.running = ad::program_running(&names.programs) || ad::in_use(&paths);
    l.programs = names.programs;
}

/// "~/.config/vlc" for the person's home.
fn tilde(p: &std::path::Path) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let s = p.to_string_lossy().to_string();
    match s.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => s,
    }
}

/// Opens the details of `target` over `parent`. `uninstall` (when the app can be removed) is called after the person
/// presses "Uninstall…"; it asks for confirmation itself.
pub fn open(parent: &impl IsA<gtk4::Widget>, target: Target, uninstall: Option<Rc<dyn Fn()>>) {
    let dialog = adw::Dialog::new();
    dialog.set_title(&target.name);
    dialog.set_content_width(580);
    dialog.set_content_height(680);

    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
    body.set_margin_top(12);
    body.set_margin_bottom(24);
    body.set_margin_start(18);
    body.set_margin_end(18);

    // Who this is.
    let head = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    let img = match &target.icon {
        Some(i) => gtk4::Image::from_gicon(i),
        None => gtk4::Image::from_icon_name("application-x-executable"),
    };
    img.set_pixel_size(64);
    head.append(&img);
    let titles = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    titles.set_valign(gtk4::Align::Center);
    let name = gtk4::Label::builder().label(&target.name).xalign(0.0).css_classes(vec!["title-2".to_string()]).build();
    let from = match &target.kind {
        Kind::Flatpak(id) => format!("Flatpak app · {id}"),
        Kind::Pacman(p) => format!("Installed from the system packages · {p}"),
        Kind::Aur(p) => format!("Built from the AUR (community-made) · {p}"),
        Kind::AppImage(_) => "AppImage · a single file kept in your own folder".to_string(),
        Kind::Other => "Installed manually".to_string(),
    };
    let sub = gtk4::Label::builder().label(format!("{from}{}", if target.version.is_empty() { String::new() } else { format!(" · {}", target.version) })).xalign(0.0).wrap(true).css_classes(vec!["dim-label".to_string()]).build();
    titles.append(&name);
    titles.append(&sub);
    head.append(&titles);
    body.append(&head);

    // Storage.
    let storage = adw::PreferencesGroup::new();
    storage.set_title("Storage");
    let size_row = adw::ActionRow::new();
    size_row.set_title("App");
    let size_label = gtk4::Label::new(Some("Counting…"));
    size_label.add_css_class("dim-label");
    size_row.add_suffix(&size_label);
    storage.add(&size_row);

    let data_row = adw::ActionRow::new();
    data_row.set_title("Saved data");
    data_row.set_subtitle("Settings, accounts and files the app keeps");
    let data_label = gtk4::Label::new(Some("Counting…"));
    data_label.add_css_class("dim-label");
    data_row.add_suffix(&data_label);
    let clear_data = gtk4::Button::with_label("Clear data…");
    clear_data.add_css_class("destructive-action");
    clear_data.set_valign(gtk4::Align::Center);
    clear_data.set_sensitive(false);
    // A Flatpak app's data is in its own folder. An ordinary app's folders are found from its package once loaded.
    clear_data.set_visible(target.flatpak_id().is_some());
    data_row.add_suffix(&clear_data);
    storage.add(&data_row);

    let cache_row = adw::ActionRow::new();
    cache_row.set_title("Cache");
    cache_row.set_subtitle("Temporary files the app can make again");
    let cache_label = gtk4::Label::new(Some("Counting…"));
    cache_label.add_css_class("dim-label");
    cache_row.add_suffix(&cache_label);
    let clear_cache = gtk4::Button::with_label("Clear cache");
    clear_cache.set_valign(gtk4::Align::Center);
    clear_cache.set_sensitive(false);
    cache_row.add_suffix(&clear_cache);
    storage.add(&cache_row);
    body.append(&storage);

    // Notifications.
    let notes = adw::PreferencesGroup::new();
    notes.set_title("Notifications");
    let notif = adw::SwitchRow::new();
    notif.set_title("Show notifications from this app");
    notif.set_subtitle("Pop-ups and the notification history. All your notification options are in Notifications");
    let notif_id = ad::notification_id(&target.desktop_id);
    let plasma_on = {
        let v = kconfig::read("plasmanotifyrc", &["Applications", &notif_id], "ShowPopups");
        v.as_deref() != Some("false")
    };
    notif.set_active(plasma_on);
    notes.add(&notif);
    body.append(&notes);

    // Graphics: on a laptop with two chips, which one this app uses (the same choice as the small button on its row).
    if crate::backend::gpu_pref::has_two_gpus() {
        use crate::backend::gpu_pref as pref;
        let gfx = adw::PreferencesGroup::new();
        gfx.set_title("Graphics");
        let dedicated = adw::SwitchRow::new();
        dedicated.set_title("Always use the dedicated graphics card");
        let gpu_path = std::path::PathBuf::from(&target.desktop_path);
        let flatpak_id = target.flatpak_id().map(String::from);
        let ready = flatpak_id.is_none() || pref::flatpak_gpu_ready();
        dedicated.set_subtitle(if ready {
            "Smoother games and heavy apps, but it uses more battery. Takes effect the next time the app is opened"
        } else {
            "This app can only use it once the NVIDIA part for Flatpak is installed: update your Flatpak apps and runtimes in the Store"
        });
        dedicated.set_active(match &flatpak_id {
            Some(id) => pref::flatpak_is_set(id),
            None => pref::is_set(&target.desktop_id, &gpu_path),
        });
        let try_now = adw::ActionRow::new();
        try_now.set_title("Open it now on the dedicated card");
        try_now.set_subtitle("Starts the app once with it, without changing the setting above");
        let try_btn = gtk4::Button::with_label("Open");
        try_btn.set_valign(gtk4::Align::Center);
        try_now.add_suffix(&try_btn);
        gfx.add(&dedicated);
        gfx.add(&try_now);
        body.append(&gfx);
        {
            let (flatpak_id, gpu_path, dialog) = (flatpak_id.clone(), gpu_path.clone(), dialog.clone());
            try_btn.connect_clicked(move |_| {
                let started = match &flatpak_id {
                    Some(id) => pref::flatpak_launch_now(id),
                    None => pref::launch_now(&gpu_path),
                };
                if let Err(e) = started {
                    message(&dialog, "Couldn't start the app", &e);
                }
            });
        }
        {
            let (desktop_id, dialog) = (target.desktop_id.clone(), dialog.clone());
            let undoing = Rc::new(Cell::new(false));
            dedicated.connect_active_notify(move |r| {
                if undoing.get() {
                    return;
                }
                let on = r.is_active();
                let saved = match &flatpak_id {
                    Some(app_id) => pref::flatpak_set(app_id, on),
                    None => pref::set(&desktop_id, &gpu_path, on),
                };
                if let Err(e) = saved {
                    undoing.set(true);
                    r.set_active(!on);
                    undoing.set(false);
                    message(&dialog, "Couldn't change it", &e);
                }
            });
        }
    }

    // What a Flatpak app may do.
    let perms = adw::PreferencesGroup::new();
    perms.set_title("Permissions");
    perms.set_description(Some("What this app is allowed to reach. Changes apply the next time the app is opened."));
    let network = switch_row("Network", "Use the internet and your local network");
    let sound = switch_row("Sound", "Play sound, and record when it has the microphone");
    let graphics = switch_row("Graphics acceleration", "Use the graphics card for smooth drawing and games");
    let devices = switch_row("All devices", "USB devices, game controllers and other hardware");
    let bluetooth = switch_row("Bluetooth", "Connect to Bluetooth devices");
    let camera = switch_row("Camera", "Allowed through the desktop");
    let microphone = switch_row("Microphone", "Allowed through the desktop");
    let files = adw::ComboRow::new();
    files.set_title("Files");
    files.set_subtitle("Which of your files it can see");
    files.set_model(Some(&gtk4::StringList::new(&["Only what you choose for it", "Your home folder", "Everything on this computer"])));
    files.set_sensitive(false);
    for r in [&network] {
        perms.add(r);
    }
    perms.add(&files);
    for r in [&sound, &graphics, &devices, &bluetooth, &camera, &microphone] {
        perms.add(r);
    }
    let reset = gtk4::Button::with_label("Back to the app's own permissions");
    reset.set_halign(gtk4::Align::Start);
    reset.set_sensitive(false);
    perms.set_visible(target.flatpak_id().is_some());
    body.append(&perms);
    // Folder by folder, and every other permission, in their own panel.
    let panel_refresh: Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    if let Some(id) = target.flatpak_id() {
        let panel = super::app_permissions::build(id, &dialog);
        body.append(&panel.widget);
        *panel_refresh.borrow_mut() = Some(panel.refresh.clone());
        body.append(&reset);
    }

    // Apps that are not fenced in can be put in a sandbox ("Restricted mode").
    if target.flatpak_id().is_none() && !target.desktop_id.is_empty() {
        body.append(&super::app_sandbox::build(&target, &dialog));
    }

    // Remove.
    if let Some(uninstall) = uninstall.clone() {
        let rm = gtk4::Button::with_label("Uninstall…");
        rm.add_css_class("destructive-action");
        rm.set_halign(gtk4::Align::Start);
        let dialog2 = dialog.clone();
        rm.connect_clicked(move |_| {
            dialog2.close();
            uninstall();
        });
        body.append(&rm);
    }

    let clamp = adw::Clamp::new();
    clamp.set_maximum_size(560);
    clamp.set_child(Some(&body));
    let scroll = gtk4::ScrolledWindow::builder().hscrollbar_policy(gtk4::PolicyType::Never).vexpand(true).build();
    scroll.set_child(Some(&clamp));
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroll));
    dialog.set_child(Some(&view));
    dialog.present(Some(parent));

    // ── Filling it in ──
    let running = Rc::new(Cell::new(false));
    let updating = Rc::new(Cell::new(true));
    let folders_state: Rc<std::cell::RefCell<Vec<(ad::Found, u64)>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
    let programs_state: Rc<std::cell::RefCell<Vec<String>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
    {
        let (kind, desktop_id) = (target.kind.clone(), target.desktop_id.clone());
        let (size_label, data_label, cache_label, data_row) = (size_label.clone(), data_label.clone(), cache_label.clone(), data_row.clone());
        let (folders_state, programs_state, is_flatpak) = (folders_state.clone(), programs_state.clone(), target.flatpak_id().is_some());
        let (clear_cache, clear_data, files, running, updating) = (clear_cache.clone(), clear_data.clone(), files.clone(), running.clone(), updating.clone());
        let (network, sound, graphics, devices, bluetooth, camera, microphone, reset, notif) =
            (network.clone(), sound.clone(), graphics.clone(), devices.clone(), bluetooth.clone(), camera.clone(), microphone.clone(), reset.clone(), notif.clone());
        in_background(
            move || load(kind, desktop_id),
            move |l| {
                size_label.set_text(&l.app_size.clone().unwrap_or_else(|| "Unknown".into()));
                *folders_state.borrow_mut() = l.folders.clone();
                *programs_state.borrow_mut() = l.programs.clone();
                if is_flatpak || l.data_bytes > 0 {
                    data_label.set_text(&ad::human_size(l.data_bytes));
                } else {
                    data_label.set_text("None found");
                    data_row.set_subtitle("This app keeps its files somewhere other than its usual folders, or has none");
                }
                cache_label.set_text(&if is_flatpak || l.cache_bytes > 0 { ad::human_size(l.cache_bytes) } else { "None found".to_string() });
                clear_cache.set_sensitive(l.cache_bytes > 0);
                if is_flatpak {
                    clear_data.set_sensitive(l.data_bytes > 0 || l.cache_bytes > 0);
                } else {
                    clear_data.set_visible(l.data_bytes > 0);
                    clear_data.set_sensitive(l.data_bytes > 0);
                }
                running.set(l.running);
                // A Flatpak app's notification choice also lives in the desktop's permission store.
                if l.notifications_portal == Some(false) {
                    updating.set(true);
                    notif.set_active(false);
                }
                if let Some(ctx) = &l.permissions {
                    updating.set(true);
                    for (row, sw) in [(&network, ad::Switch::Network), (&sound, ad::Switch::Sound), (&graphics, ad::Switch::Graphics), (&devices, ad::Switch::AllDevices), (&bluetooth, ad::Switch::Bluetooth)] {
                        row.set_active(sw.allowed_in(ctx));
                        row.set_sensitive(true);
                    }
                    files.set_selected(match ad::files_level(ctx) {
                        ad::Files::Chosen => 0,
                        ad::Files::Home => 1,
                        ad::Files::Everything => 2,
                    });
                    files.set_sensitive(true);
                    camera.set_active(l.camera == Some(true));
                    camera.set_subtitle(if l.camera.is_none() { "Asks the first time it needs it" } else { "Allowed through the desktop" });
                    camera.set_sensitive(true);
                    microphone.set_active(l.microphone == Some(true));
                    microphone.set_subtitle(if l.microphone.is_none() { "Asks the first time it needs it" } else { "Allowed through the desktop" });
                    microphone.set_sensitive(true);
                    reset.set_sensitive(true);
                }
                updating.set(false);
            },
        );
    }

    // Notifications.
    {
        let (id, flatpak, updating) = (notif_id.clone(), target.flatpak_id().map(String::from), updating.clone());
        notif.connect_active_notify(move |r| {
            if updating.get() {
                return;
            }
            let on = r.is_active();
            let (id, flatpak) = (id.clone(), flatpak.clone());
            kconfig::spawn(move || {
                kconfig::write_notify("plasmanotifyrc", &["Applications", &id], "ShowPopups", if on { "true" } else { "false" });
                if let Some(app) = flatpak {
                    let _ = ad::set_portal(&app, ad::Portal::Notifications, on);
                }
            });
        });
    }

    // Permissions: each switch applies at once and goes back if Flatpak refuses.
    if let Some(app) = target.flatpak_id().map(String::from) {
        for (row, sw) in [(network.clone(), ad::Switch::Network), (sound.clone(), ad::Switch::Sound), (graphics.clone(), ad::Switch::Graphics), (devices.clone(), ad::Switch::AllDevices), (bluetooth.clone(), ad::Switch::Bluetooth)] {
            let (app, updating, dialog, pr) = (app.clone(), updating.clone(), dialog.clone(), panel_refresh.clone());
            row.connect_active_notify(move |r| {
                if updating.get() {
                    return;
                }
                let on = r.is_active();
                let (app, r2, updating, dialog, pr) = (app.clone(), r.clone(), updating.clone(), dialog.clone(), pr.clone());
                in_background(
                    move || ad::set_switch(&app, sw, on),
                    move |res| {
                        if let Err(e) = res {
                            updating.set(true);
                            r2.set_active(!on);
                            updating.set(false);
                            message(&dialog, "Couldn't change it", &e);
                        }
                        // The full permission list and the folder list read the same settings.
                        if let Some(f) = pr.borrow().clone() {
                            f();
                        }
                    },
                );
            });
        }
        for (row, which) in [(camera.clone(), ad::Portal::Camera), (microphone.clone(), ad::Portal::Microphone)] {
            let (app, updating, dialog) = (app.clone(), updating.clone(), dialog.clone());
            row.connect_active_notify(move |r| {
                if updating.get() {
                    return;
                }
                let on = r.is_active();
                let (app, r2, updating, dialog) = (app.clone(), r.clone(), updating.clone(), dialog.clone());
                in_background(
                    move || ad::set_portal(&app, which, on),
                    move |res| {
                        if let Err(e) = res {
                            updating.set(true);
                            r2.set_active(!on);
                            updating.set(false);
                            message(&dialog, "Couldn't change it", &e);
                        }
                    },
                );
            });
        }
        {
            let (app, updating, dialog, pr) = (app.clone(), updating.clone(), dialog.clone(), panel_refresh.clone());
            files.connect_selected_notify(move |r| {
                if updating.get() {
                    return;
                }
                let level = match r.selected() {
                    1 => ad::Files::Home,
                    2 => ad::Files::Everything,
                    _ => ad::Files::Chosen,
                };
                let (app, dialog, pr) = (app.clone(), dialog.clone(), pr.clone());
                in_background(move || ad::set_files(&app, level), move |res| {
                    if let Err(e) = res {
                        message(&dialog, "Couldn't change it", &e);
                    }
                    if let Some(f) = pr.borrow().clone() {
                        f();
                    }
                });
            });
        }
        {
            let (app, dialog, pr) = (app.clone(), dialog.clone(), panel_refresh.clone());
            reset.connect_clicked(move |_| {
                let d = adw::AlertDialog::new(
                    Some("Go back to the app's own permissions?"),
                    Some("Everything you changed for this app is undone, including the choice of graphics card."),
                );
                d.add_responses(&[("cancel", "Cancel"), ("reset", "Go back")]);
                d.set_response_appearance("reset", adw::ResponseAppearance::Destructive);
                d.set_close_response("cancel");
                let (app, dialog2, pr) = (app.clone(), dialog.clone(), pr.clone());
                d.connect_response(None, move |_, r| {
                    if r != "reset" {
                        return;
                    }
                    let (app, dialog3, pr) = (app.clone(), dialog2.clone(), pr.clone());
                    in_background(move || ad::reset_permissions(&app), move |res| {
                        if let Some(f) = pr.borrow().clone() {
                            f();
                        }
                        match res {
                            Ok(()) => message(&dialog3, "Done", "The folder and permission lists show the app's own permissions again. Close and open the details to see the big switches too. The app picks them up the next time it opens."),
                            Err(e) => message(&dialog3, "Couldn't reset", &e),
                        }
                    });
                });
                d.present(Some(&dialog));
            });
        }
    }

    // Clearing.
    {
        let t = target.clone();
        let (cache_label, clear_cache, dialog, folders_state, programs_state) = (cache_label.clone(), clear_cache.clone(), dialog.clone(), folders_state.clone(), programs_state.clone());
        clear_cache.clone().connect_clicked(move |b| {
            if t.flatpak_id().is_some_and(ad::flatpak_running) {
                message(&dialog, "Close the app first", "It is open now, and clearing its cache while it runs could confuse it.");
                return;
            }
            b.set_sensitive(false);
            let paths: Vec<std::path::PathBuf> = folders_state.borrow().iter().map(|(f, _)| f.path.clone()).collect();
            if t.flatpak_id().is_none() && (ad::program_running(&programs_state.borrow()) || ad::in_use(&paths)) {
                message(&dialog, "Close the app first", "It is open now, and clearing its cache while it runs could confuse it.");
                return;
            }
            let kind = t.kind.clone();
            let cache_dirs: Vec<std::path::PathBuf> = folders_state.borrow().iter().filter(|(f, _)| f.kind == ad::FolderKind::Cache).map(|(f, _)| f.path.clone()).collect();
            let (label, b2) = (cache_label.clone(), b.clone());
            in_background(
                move || -> Result<u64, String> {
                    match &kind {
                        Kind::Flatpak(id) => {
                            let dir = ad::flatpak_data_dir(id).ok_or("That app can't be changed.")?.join("cache");
                            if dir.is_dir() { ad::clear_contents(&dir) } else { Ok(0) }
                        }
                        _ => {
                            let mut freed = 0;
                            for c in &cache_dirs {
                                freed += ad::clear_contents(c)?;
                            }
                            Ok(freed)
                        }
                    }
                },
                move |res| match res {
                    Ok(freed) => {
                        label.set_text(&format!("0 B (freed {})", ad::human_size(freed)));
                    }
                    Err(e) => {
                        label.set_text("Not all of it could be removed");
                        b2.set_sensitive(true);
                        let _ = e;
                    }
                },
            );
        });
    }
    if target.flatpak_id().is_none() {
        let (dialog, folders, programs, data_label) = (dialog.clone(), folders_state.clone(), programs_state.clone(), data_label.clone());
        clear_data.connect_clicked(move |b| clear_native_data(&dialog, folders.clone(), programs.clone(), data_label.clone(), b.clone()));
    }
    if let Some(app) = target.flatpak_id().map(String::from) {
        let (data_label, cache_label, dialog, data_row) = (data_label.clone(), cache_label.clone(), dialog.clone(), data_row.clone());
        clear_data.connect_clicked(move |b| {
            if ad::flatpak_running(&app) {
                message(&dialog, "Close the app first", "It is open now. Close it, then clear its data.");
                return;
            }
            let Some(dir) = ad::flatpak_data_dir(&app) else { return };
            let size = ad::human_size(ad::dir_size(&dir));
            let d = adw::AlertDialog::new(
                Some("Delete this app's saved data?"),
                Some(&format!("This deletes {size} of settings, accounts, downloads and files that “{app}” saved. It can't be undone. The app itself stays installed and starts fresh next time.")),
            );
            d.add_responses(&[("cancel", "Cancel"), ("clear", "Delete the data")]);
            d.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
            d.set_default_response(Some("cancel"));
            d.set_close_response("cancel");
            let (b2, data_label, cache_label, dialog2, dir) = (b.clone(), data_label.clone(), cache_label.clone(), dialog.clone(), dir.clone());
            let _ = &data_row;
            d.connect_response(None, move |_, r| {
                if r != "clear" {
                    return;
                }
                b2.set_sensitive(false);
                let (dir, b3, data_label, cache_label, dialog3) = (dir.clone(), b2.clone(), data_label.clone(), cache_label.clone(), dialog2.clone());
                in_background(
                    move || ad::clear_contents(&dir),
                    move |res| match res {
                        Ok(freed) => {
                            data_label.set_text(&format!("0 B (freed {})", ad::human_size(freed)));
                            cache_label.set_text("0 B");
                        }
                        Err(e) => {
                            b3.set_sensitive(true);
                            message(&dialog3, "Couldn't delete everything", &e);
                        }
                    },
                );
            });
            d.present(Some(&dialog));
        });
    }
}

/// "Clear data…" for an ordinary app: the folders found for it, each with a tick, moved to the Trash (not deleted).
fn clear_native_data(
    dialog: &adw::Dialog,
    folders: Rc<std::cell::RefCell<Vec<(ad::Found, u64)>>>,
    programs: Rc<std::cell::RefCell<Vec<String>>>,
    data_label: gtk4::Label,
    button: gtk4::Button,
) {
    let all_paths: Vec<std::path::PathBuf> = folders.borrow().iter().map(|(f, _)| f.path.clone()).collect();
    if ad::program_running(&programs.borrow()) || ad::in_use(&all_paths) {
        message(dialog, "Close the app first", "It is open now. Close it, then clear its data.");
        return;
    }
    let found: Vec<(ad::Found, u64)> = folders.borrow().iter().filter(|(f, _)| f.kind != ad::FolderKind::Cache).cloned().collect();
    if found.is_empty() {
        return;
    }
    let list = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    let mut checks: Vec<(gtk4::CheckButton, std::path::PathBuf)> = Vec::new();
    for (f, bytes) in &found {
        let what = match f.kind {
            ad::FolderKind::Config => "settings",
            ad::FolderKind::State => "state",
            _ => "data",
        };
        let c = gtk4::CheckButton::with_label(&format!("{}  ·  {}  ·  {what}", tilde(&f.path), ad::human_size(*bytes)));
        c.set_active(true);
        list.append(&c);
        checks.push((c, f.path.clone()));
    }
    let d = adw::AlertDialog::new(
        Some("Move this app's saved data to the Trash?"),
        Some("These are the folders found for it. Untick any you want to keep. They go to the Trash, so you can put them back from there; empty the Trash to get the space back."),
    );
    d.set_extra_child(Some(&list));
    d.add_responses(&[("cancel", "Cancel"), ("trash", "Move to Trash")]);
    d.set_response_appearance("trash", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    let dialog2 = dialog.clone();
    d.connect_response(None, move |_, r| {
        if r != "trash" {
            return;
        }
        let chosen: Vec<std::path::PathBuf> = checks.iter().filter(|(c, _)| c.is_active()).map(|(_, p)| p.clone()).collect();
        if chosen.is_empty() {
            return;
        }
        button.set_sensitive(false);
        let (folders, data_label, button, dialog3, chosen2) = (folders.clone(), data_label.clone(), button.clone(), dialog2.clone(), chosen.clone());
        in_background(
            move || ad::move_to_trash(&chosen),
            move |res| match res {
                Ok(()) => {
                    folders.borrow_mut().retain(|(f, _)| !chosen2.contains(&f.path));
                    let left: u64 = folders.borrow().iter().filter(|(f, _)| f.kind != ad::FolderKind::Cache).map(|(_, b)| *b).sum();
                    data_label.set_text(&if left == 0 { "In the Trash".to_string() } else { ad::human_size(left) });
                    button.set_visible(left > 0);
                    button.set_sensitive(left > 0);
                    message(&dialog3, "Moved to the Trash", "You can put it back from the Trash. Empty the Trash to get the space back.");
                }
                Err(e) => {
                    button.set_sensitive(true);
                    message(&dialog3, "Couldn't move it", &e);
                }
            },
        );
    });
    d.present(Some(dialog));
}

