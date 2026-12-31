mod pages;
mod backend;
mod theme;
mod search;
mod wheel;
mod sysupdate;

use gtk4::prelude::*;
use libadwaita as adw;

use std::rc::Rc;
use std::cell::RefCell;
use std::sync::OnceLock;
use tokio::runtime::Runtime;

static TOKIO_RUNTIME: OnceLock<Runtime> = OnceLock::new();

pub fn tokio_runtime() -> &'static Runtime {
    TOKIO_RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to initialize Tokio runtime")
    })
}

// CSS is now loaded from data/win11.css via include_str! so the file can be
// edited with normal CSS tooling, and a future light-theme variant can be
// loaded conditionally. The macro embeds the file contents at compile time,
// so no runtime path lookup is needed.
const WIN11_CSS: &str = include_str!("../data/win11.css");

/// Page requested with `--page <label>` (used by the health-check notification).
static START_PAGE: OnceLock<String> = OnceLock::new();

fn main() -> glib::ExitCode {
    backend::diag::init();
    let args: Vec<String> = std::env::args().collect();

    // A double-clicked Windows program (Gaming > Windows games > "Open Windows programs with a double-click").
    if args.iter().any(|a| a == "--install-proton") {
        std::process::exit(backend::windows_apps::install_proton_with_notices());
    }
    if let Some(i) = args.iter().position(|a| a == "--run-windows") {
        let file = args.get(i + 1).cloned().unwrap_or_default();
        let once = backend::windows_apps::once_from_args(&args);
        std::process::exit(backend::windows_apps::run_file_once(&file, &once));
    }
    // After a Windows installer: add what it installed to the app menu (started by the double-click handler).
    if args.iter().any(|a| a == "--sync-windows-menu") {
        let pid = args.iter().position(|a| a == "--wait").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok());
        std::process::exit(backend::windows_menu::run_after(pid));
    }
    // Right-click > Zohara > Install as an app (on a .tar.gz and friends)
    if let Some(i) = args.iter().position(|a| a == "--install-archive") {
        let file = args.get(i + 1).cloned().unwrap_or_default();
        std::process::exit(backend::archive_install::install_from_file_manager(&file));
    }
    // `zohara-settings --check-mac-app PATH`: say whether a Mac or iPhone app has a chance here (reads only, runs nothing)
    if let Some(i) = args.iter().position(|a| a == "--check-mac-app") {
        let path = args.get(i + 1).cloned().unwrap_or_default();
        let r = backend::mac_check::check(std::path::Path::new(&path));
        println!("{}\n\n{}", backend::mac_check::headline(&r), backend::mac_check::explain(&r));
        std::process::exit(0);
    }
    // Right-click > Zohara > Add as a game
    if let Some(i) = args.iter().position(|a| a == "--add-game") {
        let file = args.get(i + 1).cloned().unwrap_or_default();
        std::process::exit(pages::my_games::add_from_file_manager(&file));
    }
    // The page that stands in for a settings program of Cinnamon or Xfce (data/desktop-settings/settings-command)
    if let Some(i) = args.iter().position(|a| a == "--settings-app") {
        let command = args.get(i + 1).cloned().unwrap_or_default();
        match backend::settings_apps::page_for(&command, args.get(i + 2..).unwrap_or_default()) {
            Some(page) => println!("{page}"),
            None => std::process::exit(1),
        }
        std::process::exit(0);
    }
    // Background health check (systemd user timer): no window, just notify.
    if args.iter().any(|a| a == "--health-check") {
        std::process::exit(backend::health::background_check());
    }
    // Machine-readable health report for the update pipeline (Store, VM tests, canary).
    if args.iter().any(|a| a == "--health-json") {
        std::process::exit(backend::health::json_report());
    }
    // Tray indicators for microphone / camera / location use: no window.
    if args.iter().any(|a| a == "--privacy-indicator") {
        std::process::exit(backend::privacy_indicator::run());
    }
    // Equalizer service hooks (zohara-equalizer.service): no window.
    if args.iter().any(|a| a == "--eq-activate") {
        backend::equalizer::activate();
        std::process::exit(0);
    }
    if args.iter().any(|a| a == "--eq-deactivate") {
        backend::equalizer::deactivate();
        std::process::exit(0);
    }
    // Voice typing (Meta+H): no window, just listen and type.
    if args.iter().any(|a| a == "--dictate") {
        std::process::exit(backend::dictation::run());
    }
    // Taskbar keyboard button: show or hide the on-screen keyboard, no window.
    if args.iter().any(|a| a == "--toggle-keyboard") {
        std::process::exit(backend::touch_keyboard::toggle());
    }
    // First-login setup on a touch screen (autostart): turn on the keyboard and add its taskbar button.
    if args.iter().any(|a| a == "--touch-setup") {
        std::process::exit(backend::touch_keyboard::touch_setup());
    }
    // A web app set to "Ask every time": ask which account is using it, then open it.
    if let Some(i) = args.iter().position(|a| a == "--webapp") {
        match args.get(i + 1) {
            Some(id) => std::process::exit(pages::web_apps::chooser(id)),
            None => {
                eprintln!("usage: zohara-settings --webapp ID");
                std::process::exit(2);
            }
        }
    }
    // KDE Wallet is off in the live session only (autostart).
    if args.iter().any(|a| a == "--wallet-default") {
        std::process::exit(backend::wallet::apply_default());
    }
    // Did KDE Wallet unlock at sign-in? (autostart)
    if args.iter().any(|a| a == "--wallet-check") {
        std::process::exit(backend::wallet::check_after_sign_in());
    }
    // The Zohara logo on the start button (autostart, once).
    if args.iter().any(|a| a == "--branding") {
        std::process::exit(backend::branding::run_once());
    }
    // Automatic time zone (a systemd user timer runs this): find the zone from the internet connection and set it.
    if args.iter().any(|a| a == "--auto-timezone") {
        std::process::exit(backend::autotz::run_once());
    }
    // Background check for system updates (a systemd user timer runs this): a desktop notification, no window.
    if args.iter().any(|a| a == "--check-updates") {
        if pages::updates::active_pause_message().is_none() {
            let found = sysupdate::updates::check_all();
            sysupdate::updates::notify_pending(&found);
            // a newer Proton-GE than the one in use (a notice only; the person presses Update)
            backend::proton::notify_if_newer();
        }
        std::process::exit(0);
    }
    // Root helper for the system update (run through pkexec by the Zohara Update page): checks the signed approval
    // list itself, then moves the package mirror to the approved date.
    if let Some(i) = args.iter().position(|a| a == "--pin-date") {
        let (Some(m), Some(s)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: zohara-settings --pin-date MANIFEST SIGNATURE");
            std::process::exit(2);
        };
        match sysupdate::manifest::root_pin(m, s, env!("CARGO_PKG_VERSION")) {
            Ok(msg) => {
                println!("{msg}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    // Root helper: which desktop the next sign-in starts (Personalization > Desktop).
    if let Some(i) = args.iter().position(|a| a == "--use-desktop") {
        let name = args.get(i + 1).cloned().unwrap_or_default();
        match backend::desktop_session::root_apply(&name) {
            Ok(n) => {
                println!("Sign-in settings changed: {n}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    // Root helper: after an update removed Plasma (X11), sign-in settings that pointed at it move to Plasma (Wayland).
    if args.iter().any(|a| a == "--leave-plasma-x11") {
        match sysupdate::x11_gate::root_leave() {
            Ok(n) => {
                println!("Sign-in settings moved to Plasma (Wayland): {n}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    // Root helper: rewrite the package mirrorlist with the extra download routes (see sysupdate::manifest::Routes).
    if args.iter().any(|a| a == "--apply-routes") {
        match sysupdate::manifest::root_apply_routes() {
            Ok(msg) => {
                println!("{msg}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    let rt = tokio_runtime();
    let _rt_guard = rt.enter();

    // Programs a Windows installer put in the Windows folders get their menu entries (quiet, in the background).
    std::thread::spawn(|| {
        backend::windows_menu::sync();
    });
    let app = adw::Application::builder()
        .application_id("os.zohara.Settings")
        .flags(gtk4::gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    app.connect_activate(build_ui);
    // `--page <label>` can come from a second launch that hands off to the window
    // already running (the health notification, Welcome). This runs in the running
    // instance, so reuse its window instead of opening another one.
    app.connect_command_line(|app, cmd| {
        let args = cmd.arguments();
        let page = args
            .iter()
            .position(|a| a == "--page")
            .and_then(|i| args.get(i + 1))
            .map(|p| p.to_string_lossy().into_owned());
        match app.active_window() {
            Some(mut window) => {
                // a window over the main one can be the active one, and only the main one knows the pages
                while let Some(under) = window.transient_for() {
                    window = under;
                }
                window.present();
                if let Some(page) = page {
                    let _ = gtk4::prelude::WidgetExt::activate_action(&window, "win.goto", Some(&page.to_variant()));
                }
            }
            None => {
                if let Some(page) = page {
                    let _ = START_PAGE.set(page);
                }
                app.activate();
            }
        }
        0
    });
    // Our own flags are handled above (or by the handler); GTK ignores what it doesn't know.
    let code = app.run_with_args(&args);
    pages::shortcuts::release_global_shortcuts();
    log::info!("Zohara Settings exiting");
    code
}

// ΓöÇΓöÇ Page registry (single source of truth) ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ

struct PageDef {
    label: &'static str,
    icon:  &'static str,
    /// Not shown as its own sidebar row. Still a real, fully routable page
    /// (goto() and build_page_inner() both key off PAGES, not the sidebar) --
    /// just reached from its parent page instead of the top level, the same
    /// way Mouse/Touchpad/Keyboard/Printers already only show up inside
    /// Bluetooth & devices, not the sidebar. Kept in PAGES at all rather
    /// than removed so nothing else has to change to reach them.
    hidden: bool,
    /// The sidebar page this one is reached from (the PAGES index of its
    /// parent). Sub-pages have no sidebar row of their own, so the header's
    /// back button is shown for them and jumps here; `None` for every page
    /// that has a sidebar row.
    parent: Option<usize>,
}

static PAGES: &[PageDef] = &[
    PageDef { label: "Home",                 icon: "user-home-symbolic",                          hidden: false, parent: None },
    PageDef { label: "System",               icon: "computer-symbolic",                           hidden: false, parent: None },
    PageDef { label: "Bluetooth & devices",  icon: "bluetooth-symbolic",                           hidden: false, parent: None },
    PageDef { label: "Network & internet",   icon: "network-wireless-symbolic",                    hidden: false, parent: None },
    PageDef { label: "Personalization",      icon: "preferences-desktop-symbolic",                 hidden: false, parent: None },
    PageDef { label: "Apps",                 icon: "application-x-executable-symbolic",            hidden: false, parent: None },
    PageDef { label: "Accounts",             icon: "system-users-symbolic",                        hidden: false, parent: None },
    PageDef { label: "Time & language",      icon: "preferences-system-time-symbolic",             hidden: false, parent: None },
    PageDef { label: "Gaming",               icon: "applications-games-symbolic",                  hidden: false, parent: None },
    PageDef { label: "Accessibility",        icon: "preferences-desktop-accessibility-symbolic",   hidden: false, parent: None },
    PageDef { label: "Privacy & security",   icon: "security-high-symbolic",                       hidden: false, parent: None },
    PageDef { label: "Zohara Update",        icon: "system-software-update-symbolic",              hidden: false, parent: None },
    // Reached from System's "Settings" group (system_links_group in system.rs).
    PageDef { label: "Display",              icon: "video-display-symbolic",                       hidden: true, parent: Some(1) },
    PageDef { label: "Sound",                icon: "audio-speakers-symbolic",                      hidden: true, parent: Some(1) },
    PageDef { label: "Notifications",        icon: "preferences-system-notifications-symbolic",    hidden: true, parent: Some(1) },
    PageDef { label: "Power & battery",      icon: "battery-level-80-symbolic",                    hidden: true, parent: Some(1) },
    PageDef { label: "Storage",              icon: "drive-harddisk-symbolic",                      hidden: true, parent: Some(1) },
    // Reached from Bluetooth & devices' "Other devices" group (already existed).
    PageDef { label: "Mouse",                icon: "input-mouse-symbolic",                         hidden: true, parent: Some(2) },
    PageDef { label: "Touchpad",             icon: "input-touchpad-symbolic",                      hidden: true, parent: Some(2) },
    PageDef { label: "Keyboard",             icon: "input-keyboard-symbolic",                      hidden: true, parent: Some(2) },
    PageDef { label: "Printers",             icon: "printer-symbolic",                             hidden: true, parent: Some(2) },
    // Reached from Apps' own "Default apps" row (already existed).
    PageDef { label: "Default apps",         icon: "preferences-desktop-default-applications-symbolic", hidden: true, parent: Some(5) },
    PageDef { label: "About",                icon: "help-about-symbolic",                          hidden: false, parent: None },
    PageDef { label: "Zohara Link",          icon: "zohara-settings-link",                               hidden: false, parent: None },
    PageDef { label: "Zohara Agent",            icon: "zohara-settings-agent",                             hidden: false, parent: None },
    PageDef { label: "Troubleshoot",         icon: "system-help-symbolic",                         hidden: false, parent: None },
];

/// The order the sidebar rows are added in, as `PAGES` indices (rows keep their index as their name, so moving a row
/// here changes nothing else): Network & internet above Bluetooth & devices, Zohara's own pages after Privacy & security, then
/// Troubleshoot and About.
fn sidebar_order() -> Vec<usize> {
    let zohara_group = ["Zohara Update", "Zohara Link", "Zohara Agent"];
    let closing = ["Troubleshoot", "About"];
    let at = |l: &str| PAGES.iter().position(|p| p.label == l);
    let mut order: Vec<usize> = (0..PAGES.len()).filter(|&i| !zohara_group.contains(&PAGES[i].label) && !closing.contains(&PAGES[i].label)).collect();
    let row = |l: &str| order.iter().position(|&i| PAGES[i].label == l);
    if let (Some(network), Some(bluetooth)) = (row("Network & internet"), row("Bluetooth & devices")) {
        order.swap(network, bluetooth);
    }
    order.extend(zohara_group.iter().filter_map(|l| at(l)));
    order.extend(closing.iter().filter_map(|l| at(l)));
    order
}

/// The name a sidebar row shows. The pages keep their `PAGES` label as their key (search, `--page`, notifications); only the
/// row is shortened: the update page is just "Update", since it is part of the operating system.
fn sidebar_label(label: &str) -> &str {
    if label == "Zohara Update" { "Update" } else { label }
}

/// Build a page, isolating failures: a page that panics while being built
/// shows an explanation (and is logged with a crash report) instead of
/// closing Settings.
fn build_page(index: usize) -> gtk4::Widget {
    let label = PAGES[index].label;
    backend::diag::set_current_page(label);
    match backend::diag::guard(label, || build_page_inner(index)) {
        Ok(w) => {
            pages::let_labels_wrap(&w);
            let moved = pages::adopt_orphan_rows(&w);
            if moved > 0 {
                log::info!("{label}: {moved} row(s) were outside a list and were moved into one");
            }
            w
        }
        Err(msg) => {
            let details = gtk4::Button::with_label("Open Troubleshoot");
            details.add_css_class("pill");
            details.set_halign(gtk4::Align::Center);
            details.connect_clicked(|b| pages::goto(b, "Troubleshoot"));
            adw::StatusPage::builder()
                .icon_name("dialog-error-symbolic")
                .title(format!("{label} couldn't be opened"))
                .description(format!(
                    "Something went wrong while loading this page, so it was stopped to keep the rest of Settings working.

{}",
                    glib::markup_escape_text(&msg)
                ))
                .child(&details)
                .build()
                .upcast()
        }
    }
}

fn build_page_inner(index: usize) -> gtk4::Widget {
    match index {
        0  => pages::home::build(),
        1  => pages::system::build(),
        2  => pages::bluetooth::build(),
        3  => pages::network::build(),
        4  => pages::personalization::build(),
        5  => pages::apps::build(),
        6  => pages::accounts::build(),
        7  => pages::time_language::build(),
        8  => pages::gaming::build(),
        9  => pages::accessibility::build(),
        10 => pages::privacy::build(),
        11 => pages::updates::build(),
        12 => pages::display::build(),
        13 => pages::sound::build(),
        14 => pages::notifications::build(),
        15 => pages::power::build(),
        16 => pages::storage::build(),
        17 => pages::mouse::build(),
        18 => pages::touchpad::build(),
        19 => pages::keyboard::build(),
        20 => pages::printers::build(),
        21 => pages::default_apps::build(),
        22 => pages::advanced::build(),
        23 => pages::zohara_link::build(),
        24 => pages::zohara_ai::build(),
        25 => pages::troubleshoot::build(),
        _  => unreachable!("Page index {} out of range", index),
    }
}

// ΓöÇΓöÇ UI ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ

/// What the account card in the sidebar says: the root account, an administrator (a member of `wheel`, the group that
/// may use sudo and approve system changes, the same test the Accounts page uses), or an ordinary local account.
fn account_label(uid: u32, groups: &[String]) -> &'static str {
    if uid == 0 {
        "Root account"
    } else if groups.iter().any(|g| g == "wheel") {
        "Administrator account"
    } else {
        "Local account"
    }
}

fn current_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(u32::MAX)
}

fn current_groups() -> Vec<String> {
    std::process::Command::new("id")
        .arg("-nG")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().map(String::from).collect())
        .unwrap_or_default()
}

fn build_ui(app: &adw::Application) {
    // Read the connection status now, off the UI thread, so the Network page shows it as soon as it opens.
    pages::network_extra::prefetch_status();
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_decoration_layout(Some("icon:minimize,maximize,close"));
        // Respect the system light/dark preference instead of forcing dark.
        // The previous behaviour called set_gtk_application_prefer_dark_theme(true)
        // here, which made the Settings app ignore the user's Color mode toggle
        // on the Personalization page. The CSS in data/win11.css is dark-only,
        // so a future light theme would need to be loaded conditionally.
    }

    // Load the static stylesheet first (it declares fallback accent/background
    // named colors), then the theme engine's provider on top of it — that one
    // is registered at a higher priority, so the user's Personalization
    // choices (persisted in ~/.config/zohara/theme.json) win.
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(WIN11_CSS);
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        theme::apply(&display);
    }

    let page_cache: Rc<RefCell<Vec<Option<gtk4::Widget>>>> =
        Rc::new(RefCell::new(vec![None; PAGES.len()]));

    // ΓöÇΓöÇ Main Layout Split ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
    let root_h_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);

    // ΓöÇΓöÇ Left Navigation Sidebar ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
    let sidebar_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    sidebar_box.set_css_classes(&["win11-sidebar"]);
    sidebar_box.set_size_request(260, -1);

    // 1. User Profile Header Card
    let user_name = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "user".to_string());
    let user_card = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    user_card.set_css_classes(&["win11-user-card"]);

    let avatar_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    avatar_box.set_css_classes(&["win11-avatar-circle"]);
    let avatar_icon = gtk4::Image::from_icon_name("avatar-default-symbolic");
    avatar_icon.set_pixel_size(26);
    avatar_icon.set_valign(gtk4::Align::Center);
    avatar_icon.set_halign(gtk4::Align::Center);
    avatar_box.append(&avatar_icon);
    user_card.append(&avatar_box);

    let user_texts = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
    user_texts.set_valign(gtk4::Align::Center);
    let u_name = gtk4::Label::builder()
        .label(&user_name)
        .halign(gtk4::Align::Start)
        .css_classes(vec!["win11-user-name".to_string()])
        .build();
    let u_email = gtk4::Label::builder()
        .label(account_label(current_uid(), &current_groups()))
        .halign(gtk4::Align::Start)
        .css_classes(vec!["win11-user-email".to_string()])
        .build();
    user_texts.append(&u_name);
    user_texts.append(&u_email);
    user_card.append(&user_texts);
    sidebar_box.append(&user_card);

    // 2. Navigation Items List
    let nav_list = gtk4::ListBox::new();
    nav_list.set_css_classes(&["win11-nav-list"]);
    nav_list.set_selection_mode(gtk4::SelectionMode::Single);

    // One list: Home..Privacy, then Zohara Update, Zohara Link and Zohara Agent as ordinary rows (they are part of the operating
    // system, not a separate "Zohara" section), and Troubleshoot and About closing the list. No dividers or headings.
    for i in sidebar_order() {
        let page_def = &PAGES[i];
        // Not a sidebar row -- still fully routable (see goto()/build_page(),
        // both keyed off PAGES directly), just reached from its parent page.
        if page_def.hidden {
            continue;
        }
        // Zohara Agent's page only shows where the app can be had (see `pages::zohara_ai::visible`).
        if page_def.label == "Zohara Agent" && !pages::zohara_ai::visible() {
            continue;
        }

        let row_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        let icon = gtk4::Image::from_icon_name(page_def.icon);
        icon.set_pixel_size(18);

        // Icon accent color styling. Matched on the label, not position: a
        // match on `i` silently ran out at index 11 (Zohara Update) and left
        // every later row with no color class at all -- exactly the
        // "some icons colorful, some plain white" inconsistency reported on
        // real hardware. Every *visible* row gets an explicit class now.
        let accent = match page_def.label {
            "Home" => "accent-orange",
            "System" => "accent-blue",
            "Bluetooth & devices" => "accent-blue",
            "Network & internet" => "accent-blue",
            "Personalization" => "accent-orange",
            "Apps" => "accent-blue",
            "Accounts" => "accent-green",
            "Time & language" => "accent-blue",
            "Gaming" => "accent-purple",
            "Accessibility" => "accent-blue",
            "Privacy & security" => "accent-blue",
            "Zohara Update" => "accent-cyan",
            "About" => "accent-blue",
            "Zohara Link" => "accent-green",
            "Zohara Agent" => "accent-purple",
            "Troubleshoot" => "accent-orange",
            _ => "accent-blue",
        };
        icon.set_css_classes(&[accent]);

        let lbl = gtk4::Label::builder()
            .label(sidebar_label(page_def.label))
            .halign(gtk4::Align::Start)
            .hexpand(true)
            .build();

        row_box.append(&icon);
        row_box.append(&lbl);

        let row = gtk4::ListBoxRow::builder()
            .child(&row_box)
            .build();
        row.set_widget_name(&i.to_string());
        nav_list.append(&row);
    }

    let nav_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .vexpand(true)
        .child(&nav_list)
        .build();
    sidebar_box.append(&nav_scroll);
    root_h_box.append(&sidebar_box);

    // ΓöÇΓöÇ Right Main Content Area ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
    let main_content_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    main_content_box.set_hexpand(true);
    main_content_box.set_vexpand(true);

    // Centered Top Header Bar with Windows 11 Pill Search Bar
    let header = adw::HeaderBar::new();

    let search_entry = gtk4::SearchEntry::builder()
        .placeholder_text("Find a setting")
        .css_classes(vec!["win11-search".to_string()])
        .build();
    // The search pill is as wide as it likes up to 420 px and shrinks when the window is narrow (it used to keep 320 px, which
    // held the whole window wide).
    search_entry.set_width_chars(4);
    let search_clamp = adw::Clamp::builder().maximum_size(420).tightening_threshold(300).hexpand(true).child(&search_entry).build();
    header.set_title_widget(Some(&search_clamp));
    main_content_box.append(&header);

    // Back button for sub-pages (Display, Sound, Mouse, ...). Those pages
    // have no sidebar row of their own, so once you drill into one the
    // sidebar deselects and there was no way back except re-clicking the
    // parent page's rows. Shown only while a sub-page is on screen; clicking
    // it activates `win.goto` on the parent, which also re-selects the
    // parent's sidebar row (the normal goto path). The click handler is
    // connected after the window exists (it needs the `win.goto` action).
    let back_button = gtk4::Button::from_icon_name("go-previous-symbolic");
    back_button.set_tooltip_text(Some("Back"));
    back_button.add_css_class("flat");
    back_button.set_visible(false);
    header.pack_start(&back_button);

    // Content container
    let content_stack = gtk4::Stack::new();
    content_stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    content_stack.set_transition_duration(150);
    content_stack.set_vexpand(true);
    content_stack.set_hexpand(true);
    // A Stack is as wide as its widest child unless told otherwise, and every page refuses to scroll sideways: the window could
    // not be made narrower than the widest page ever opened. Only the page on screen counts.
    content_stack.set_hhomogeneous(false);

    // Which page is currently on screen (a PAGES index), so the back button
    // knows where to go without having to guess from the stack's children.
    let current_page: Rc<RefCell<usize>> = Rc::new(RefCell::new(0));

    // Build-or-fetch and show a page, and update the back button. The one
    // place page switching happens: the sidebar's row handler and the
    // `goto` action (including the back button itself) both come through
    // here, so the back button can never show on a top-level page or stay
    // stale after a switch.
    let show_page: Rc<dyn Fn(usize)> = {
        let stack = content_stack.clone();
        let cache = page_cache.clone();
        let back = back_button.clone();
        let current = current_page.clone();
        Rc::new(move |idx: usize| {
            let page_tag = format!("page_{}", idx);
            {
                let mut cache = cache.borrow_mut();
                if cache[idx].is_none() {
                    let widget = build_page(idx);
                    stack.add_named(&widget, Some(&page_tag));
                    cache[idx] = Some(widget);
                }
            }
            stack.set_visible_child_name(&page_tag);
            back.set_visible(PAGES[idx].parent.is_some());
            *current.borrow_mut() = idx;
        })
    };

    // Load initial page (Home, index 0)
    show_page(0);

    // Safety net: a page that cannot fit a narrow window scrolls sideways instead of keeping the window wide. The pages scroll
    // up and down themselves, so this one only moves left and right.
    let narrow_guard = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .min_content_width(320)
        .propagate_natural_width(false)
        .hexpand(true)
        .vexpand(true)
        .child(&content_stack)
        .build();
    main_content_box.append(&narrow_guard);
    root_h_box.append(&main_content_box);

    // "Find a setting": results for single options, not only pages. Choosing one opens its page and flashes the row.
    {
        let stack = content_stack.clone();
        let entry = search_entry.clone();
        search::attach(
            &search_entry,
            |page| PAGES.iter().find(|p| p.label == page).map(|p| p.icon).unwrap_or("preferences-system-symbolic"),
            move |hit| {
                pages::goto(&entry, hit.page);
                if hit.title != hit.page {
                    let stack = stack.clone();
                    let title = hit.title;
                    // The page is built by now; give GTK a moment to show it before looking for the row.
                    glib::idle_add_local_once(move || {
                        if let Some(page) = stack.visible_child() {
                            search::reveal(&page, title);
                        }
                    });
                }
            },
        );
    }

    // ΓöÇΓöÇ Row Navigation Switching ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
    let show_for_row = show_page.clone();
    nav_list.connect_row_activated(move |_, row| {
        let idx: usize = match row.widget_name().parse() {
            Ok(i) if i < PAGES.len() => i,
            _ => return,
        };
        show_for_row(idx);
    });

    if let Some(first_row) = nav_list.row_at_index(0) {
        nav_list.select_row(Some(&first_row));
    }

    // ΓöÇΓöÇ Window Setup ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Settings")
        .default_width(1120)
        .default_height(760)
        .content(&root_h_box)
        .build();
    // Add the class, never `css_classes(...)` in the builder: that replaces the whole list, and with it the "csd" and
    // "background" classes GTK puts on the window itself, which are what give it its rounded corners and its shadow.
    window.add_css_class("win11-window");

    // Ctrl+F or Ctrl+/ from anywhere in the window goes to "Find a setting".
    {
        let entry = search_entry.clone();
        let keys = gtk4::EventControllerKey::new();
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, state| {
            let wanted = matches!(key, gtk4::gdk::Key::f | gtk4::gdk::Key::F | gtk4::gdk::Key::slash);
            if !wanted || !state.contains(gtk4::gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            entry.grab_focus();
            entry.select_region(0, -1);
            glib::Propagation::Stop
        });
        window.add_controller(keys);
    }

    // Lets any page open another one: `pages::goto(widget, "Mouse")`.
    // idx is PAGES's own index, which no longer lines up with the sidebar
    // ListBox's row positions now that hidden pages don't get a row at all
    // -- row_at_index(idx) would silently jump to the wrong page for
    // anything after a hidden one. Rows still carry their true PAGES index
    // in widget_name (set when built above), so look a matching row up by
    // that instead of assuming position; a hidden target has no row to
    // select, so just switch the content directly.
    let nav_for_goto = nav_list.clone();
    let show_for_goto = show_page.clone();
    let goto = gtk4::gio::SimpleAction::new("goto", Some(glib::VariantTy::STRING));
    goto.connect_activate(move |_, param| {
        let Some(label) = param.and_then(|p| p.get::<String>()) else { return };
        // the list of extensions is a window over Apps
        let extension = pages::extensions::page_of(&label).map(|id| id.map(String::from));
        let label = if extension.is_some() { "Apps".to_string() } else { label };
        let Some(idx) = PAGES.iter().position(|p| p.label == label) else { return };

        let mut found_row = None;
        let mut child = nav_for_goto.first_child();
        while let Some(c) = child {
            if let Some(row) = c.downcast_ref::<gtk4::ListBoxRow>() {
                if row.widget_name() == idx.to_string() {
                    found_row = Some(row.clone());
                    break;
                }
            }
            child = c.next_sibling();
        }

        if let Some(row) = found_row {
            nav_for_goto.select_row(Some(&row));
            row.activate();
        } else {
            // Hidden page: no sidebar row to activate, switch directly.
            show_for_goto(idx);
            nav_for_goto.unselect_all();
        }
        if let Some(id) = extension {
            pages::extensions::open_at(nav_for_goto.upcast_ref(), id.as_deref());
        }
    });
    window.add_action(&goto);

    // Back = goto the current page's parent. The parent always has a
    // sidebar row, so the normal goto path re-selects it too.
    {
        let window_for_back = window.clone();
        let current_for_back = current_page.clone();
        back_button.connect_clicked(move |_| {
            let idx = *current_for_back.borrow();
            if let Some(parent) = PAGES.get(idx).and_then(|p| p.parent) {
                let label = PAGES[parent].label;
                let _ = gtk4::prelude::WidgetExt::activate_action(
                    &window_for_back,
                    "win.goto",
                    Some(&label.to_variant()),
                );
            }
        });
    }

    wheel::scrolls_the_page(&window);
    window.present();

    if let Some(page) = START_PAGE.get() {
        let _ = gtk4::prelude::WidgetExt::activate_action(&window, "win.goto", Some(&page.to_variant()));
    }

    // Offer the report if the previous run crashed.
    if let Some(report) = backend::diag::take_previous_crash() {
        use adw::prelude::*;
        let d = adw::AlertDialog::new(
            Some("Settings closed unexpectedly last time"),
            Some("A crash report was saved. You can review it and include it in a problem report from Troubleshoot."),
        );
        d.add_responses(&[("dismiss", "Dismiss"), ("open", "Open Troubleshoot")]);
        d.set_response_appearance("open", adw::ResponseAppearance::Suggested);
        let w = window.clone();
        d.connect_response(None, move |_, r| {
            if r == "open" {
                let _ = gtk4::prelude::WidgetExt::activate_action(&w, "win.goto", Some(&"Troubleshoot".to_variant()));
            }
        });
        d.present(Some(&window));
        log::info!("previous crash report: {}", report.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_card_says_root_administrator_or_local() {
        let g = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(account_label(0, &g(&["root"])), "Root account");
        assert_eq!(account_label(0, &g(&["root", "wheel"])), "Root account", "root wins");
        assert_eq!(account_label(1000, &g(&["me", "wheel", "audio"])), "Administrator account");
        assert_eq!(account_label(1000, &g(&["me", "users"])), "Local account");
        assert_eq!(account_label(1000, &[]), "Local account");
    }

    fn top(q: &str) -> Vec<&'static str> {
        search::find(search::ENTRIES, q, 8).into_iter().map(|e| e.title).collect()
    }

    #[test]
    fn search_finds_single_options_not_just_pages() {
        // The cases from the request: "wifi" must lead to the Wi-Fi setting, however it is typed.
        assert_eq!(top("wifi")[0], "Wi-Fi");
        assert_eq!(top("Wi-Fi")[0], "Wi-Fi");
        assert_eq!(top("wi fi")[0], "Wi-Fi");
        assert_eq!(top("hotspot")[0], "Mobile hotspot");
        assert_eq!(top("bluetooth")[0], "Bluetooth");
        assert_eq!(top("firewall")[0], "Firewall");
        assert!(top("ethernet").contains(&"Network adapters"));
        // Words people use for a setting that is named differently on the page.
        assert!(top("screen timeout").contains(&"Turn off screen after"));
        assert!(top("wallpaper").contains(&"Background"));
        assert!(top("dark mode").contains(&"Choose your mode"));
        assert!(top("microphone").contains(&"Input device"));
        assert_eq!(top("check for updates")[0], "Zohara Update");
        assert!(top("go back").contains(&"Undo the last update"));
    }

    #[test]
    fn search_ignores_nothing_and_matches_nothing_for_nonsense() {
        assert!(top("").is_empty());
        assert!(top("   ").is_empty());
        assert!(top("qzxjvk").is_empty());
        // Every word must match: a second unrelated word removes the result.
        assert!(top("wifi qzxjvk").is_empty());
    }

    #[test]
    fn the_update_row_says_update_and_the_others_keep_their_names() {
        assert_eq!(sidebar_label("Zohara Update"), "Update");
        assert_eq!(sidebar_label("Zohara Link"), "Zohara Link");
        assert_eq!(sidebar_label("Zohara Agent"), "Zohara Agent");
        assert_eq!(sidebar_label("Home"), "Home");
    }

    #[test]
    fn the_sidebar_lists_network_above_bluetooth() {
        let rows: Vec<&str> = sidebar_order().into_iter().filter(|&i| !PAGES[i].hidden).map(|i| PAGES[i].label).collect();
        assert_eq!(&rows[..4], &["Home", "System", "Network & internet", "Bluetooth & devices"]);
        assert_eq!(&rows[rows.len() - 2..], &["Troubleshoot", "About"]);
        // every page still appears exactly once
        let mut all = sidebar_order();
        all.sort();
        assert_eq!(all, (0..PAGES.len()).collect::<Vec<_>>());
    }

    #[test]
    fn the_window_keeps_its_rounded_corners() {
        // A builder's css_classes(...) wipes the classes that round the window (see build_ui). No window may use it.
        let mut files = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|f| f.unwrap().path()));
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for kind in ["adw::ApplicationWindow", "adw::Window", "gtk4::Window"] {
                for part in text.split(&format!("{kind}::builder()")).skip(1) {
                    let builder = part.split(".build()").next().unwrap_or("");
                    assert!(!builder.contains("css_classes("), "{kind} in {} sets css_classes in its builder", path.display());
                }
            }
        }
    }

    #[test]
    fn every_entry_points_at_a_real_page() {
        for e in search::ENTRIES {
            assert!(PAGES.iter().any(|p| p.label == e.page), "'{}' points at unknown page '{}'", e.title, e.page);
        }
        for p in PAGES {
            // Every page, including hidden ones (Display, Sound, ...), can itself be found.
            assert!(search::ENTRIES.iter().any(|e| e.title == p.label && e.page == p.label), "page '{}' cannot be found by search", p.label);
        }
    }

    #[test]
    fn search_on_another_desktop_finds_its_rows_and_not_plasmas() {
        use backend::desktop_env::Desktop;
        for d in [Desktop::Cinnamon, Desktop::Xfce, Desktop::Zohara] {
            let all: &'static [search::Entry] = search::entries_for(Some(d)).leak();
            let top = |q: &str| search::find(all, q, 8).into_iter().map(|e| (e.title, e.page)).collect::<Vec<_>>();
            assert!(top("sticky").contains(&("Sticky keys", "Accessibility")), "{d:?}");
            assert!(top("turn the screen off").iter().any(|(_, p)| *p == "Power & battery"), "{d:?}");
            // Plasma's cube is its own effect; Zohara's desktop has one as a choice of how desktops change
            assert_eq!(top("desktop cube").iter().any(|(t, _)| *t == "Changing desktops"), d == Desktop::Zohara, "{d:?}: {:?}", top("desktop cube"));
            assert!(!top("desktop cube").iter().any(|(t, _)| *t == "Desktop cube"), "{d:?}: only Plasma has that row");
            assert_eq!(top("wifi")[0].0, "Wi-Fi", "what is the same everywhere stays");
            for e in all {
                assert!(PAGES.iter().any(|p| p.label == e.page), "{}", e.page);
            }
            for (i, e) in all.iter().enumerate() {
                assert!(!all[..i].iter().any(|o| o.title == e.title && o.page == e.page), "{d:?}: {} twice on {}", e.title, e.page);
            }
        }
        assert_eq!(search::entries_for(None).len(), search::ENTRIES.len());
    }

    #[test]
    fn every_entry_is_on_its_page() {
        // Drift guard: a row that was renamed in a page file but not in the index would open the page and highlight
        // nothing. The title must appear in the page sources.
        let mut all = String::new();
        for sub in ["src/pages", "src/sysupdate"] {
            for f in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(sub)).unwrap() {
                all.push_str(&std::fs::read_to_string(f.unwrap().path()).unwrap_or_default());
            }
        }
        let missing: Vec<&str> = search::ENTRIES.iter().filter(|e| e.title != e.page && !all.contains(&format!("\"{}\"", e.title))).map(|e| e.title).collect();
        assert!(missing.is_empty(), "in the search index but not in any page file: {missing:?}");
    }
}
