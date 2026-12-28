//! Storage: real drives and partitions (lsblk) with mount / eject for
//! removable media (udisks2), what's using space in the home folder, and
//! cleanup of trash, app caches and the pacman package cache. Storage Sense
//! uses Plasma's own trash time limit plus a systemd user tmpfiles rule for
//! ~/.cache, so the cleanup keeps running without Settings being open.
//! System restore points (Btrfs snapshots) are managed here too.

use crate::backend::kconfig;
use crate::backend::worker::in_background;
use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::process::Command;

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn trash_dir() -> PathBuf {
    let data = std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".local/share"));
    data.join("Trash")
}

fn cache_dir() -> PathBuf {
    std::env::var("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".cache"))
}

fn tmpfiles_rule() -> PathBuf {
    let cfg = std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".config"));
    cfg.join("user-tmpfiles.d").join("zohara-storage-sense.conf")
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.0} KB", b / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", b / 1_048_576.0),
        _ => format!("{:.1} GB", b / 1_073_741_824.0),
    }
}

fn du(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    Command::new("du")
        .args(["-sb", "--"])
        .arg(path)
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

fn run_ok(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).status().map(|s| s.success()).unwrap_or(false)
}

fn error_dialog(w: &impl IsA<gtk4::Widget>, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_response("ok", "OK");
    d.present(Some(w));
}

/// Ask for confirmation, then run `action` on a worker thread.
fn confirm(
    w: &impl IsA<gtk4::Widget>,
    title: &str,
    body: &str,
    verb: &str,
    action: impl Fn() + Send + Clone + 'static,
    after: impl Fn() + Clone + 'static,
) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_responses(&[("cancel", "Cancel"), ("go", verb)]);
    d.set_response_appearance("go", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.connect_response(None, move |_, r| {
        if r == "go" {
            let (action, after) = (action.clone(), after.clone());
            in_background(action, move |_| after());
        }
    });
    d.present(Some(w));
}

// ── Drives ─────────────────────────────────────────────────────────────────

fn lsblk() -> Vec<Value> {
    Command::new("lsblk")
        .args(["-J", "-b", "-o", "NAME,PATH,TYPE,SIZE,FSTYPE,LABEL,MOUNTPOINT,FSSIZE,FSUSED,RM,HOTPLUG,TRAN,MODEL"])
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
        .and_then(|v| v["blockdevices"].as_array().cloned())
        .unwrap_or_default()
}

fn num(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0)
}

fn flag(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| v.as_str() == Some("1") || v.as_u64() == Some(1))
}

fn partitions(disk: &Value) -> Vec<Value> {
    let children = disk["children"].as_array().cloned().unwrap_or_default();
    if children.is_empty() && !disk["fstype"].is_null() {
        vec![disk.clone()]
    } else {
        children.into_iter().filter(|c| !c["fstype"].is_null() && c["fstype"].as_str() != Some("swap")).collect()
    }
}

fn drives_group(page: &gtk4::Box) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("Drives");
    let refresh = gtk4::Button::from_icon_name("view-refresh-symbolic");
    refresh.add_css_class("flat");
    refresh.set_tooltip_text(Some("Refresh"));
    g.set_header_suffix(Some(&refresh));

    let rows: std::rc::Rc<std::cell::RefCell<Vec<gtk4::Widget>>> = Default::default();
    let fill = {
        let (g, rows, page) = (g.clone(), rows.clone(), page.clone());
        std::rc::Rc::new(move || {
            for r in rows.borrow_mut().drain(..) {
                g.remove(&r);
            }
            let disks: Vec<Value> = lsblk()
                .into_iter()
                .filter(|d| matches!(d["type"].as_str(), Some("disk")) && !d["name"].as_str().unwrap_or("").starts_with("zram"))
                .collect();
            if disks.is_empty() {
                let r = adw::ActionRow::new();
                r.set_title("No drives detected");
                g.add(&r);
                rows.borrow_mut().push(r.upcast());
            }
            for disk in disks {
                let removable = flag(&disk["rm"]) || flag(&disk["hotplug"]) || disk["tran"].as_str() == Some("usb");
                let model = disk["model"].as_str().unwrap_or("").trim().to_string();
                let exp = adw::ExpanderRow::new();
                exp.set_title(&glib::markup_escape_text(if model.is_empty() { disk["name"].as_str().unwrap_or("Drive") } else { &model }));
                exp.set_subtitle(&format!(
                    "{} · {}",
                    human(num(&disk["size"])),
                    if removable { "Removable" } else { "Internal" }
                ));
                exp.add_prefix(&gtk4::Image::from_icon_name(if removable {
                    "drive-removable-media-symbolic"
                } else {
                    "drive-harddisk-symbolic"
                }));
                exp.set_expanded(true);

                for part in partitions(&disk) {
                    let dev = part["path"].as_str().unwrap_or_default().to_string();
                    let mount = part["mountpoint"].as_str().map(str::to_string);
                    let label = part["label"].as_str().filter(|l| !l.is_empty()).map(str::to_string);
                    let row = adw::ActionRow::new();
                    row.set_title(&glib::markup_escape_text(&match (&label, &mount) {
                        (Some(l), _) => l.clone(),
                        (None, Some(m)) => m.clone(),
                        _ => dev.clone(),
                    }));
                    let fs = part["fstype"].as_str().unwrap_or("");
                    match &mount {
                        Some(m) => {
                            let (size, used) = (num(&part["fssize"]), num(&part["fsused"]));
                            row.set_subtitle(&format!(
                                "{} free of {} · {fs} · {}",
                                human(size.saturating_sub(used)),
                                human(size),
                                glib::markup_escape_text(m)
                            ));
                            if size > 0 {
                                let bar = gtk4::LevelBar::for_interval(0.0, 1.0);
                                bar.set_value(used as f64 / size as f64);
                                bar.set_size_request(120, -1);
                                bar.set_valign(gtk4::Align::Center);
                                row.add_suffix(&bar);
                            }
                            let open = gtk4::Button::from_icon_name("folder-open-symbolic");
                            open.add_css_class("flat");
                            open.set_valign(gtk4::Align::Center);
                            open.set_tooltip_text(Some("Open in file manager"));
                            let m2 = m.clone();
                            open.connect_clicked(move |_| {
                                let _ = Command::new("xdg-open").arg(&m2).spawn();
                            });
                            row.add_suffix(&open);
                        }
                        None => row.set_subtitle(&format!("{} · {fs} · Not mounted", human(num(&part["size"])))),
                    }

                    // Only offer mount/unmount for removable media; system partitions stay untouched.
                    if removable {
                        let btn = gtk4::Button::with_label(if mount.is_some() { "Unmount" } else { "Mount" });
                        btn.set_valign(gtk4::Align::Center);
                        let (dev2, mounted, fill_page) = (dev.clone(), mount.is_some(), page.clone());
                        btn.connect_clicked(move |b| {
                            b.set_sensitive(false);
                            let dev3 = dev2.clone();
                            let page2 = fill_page.clone();
                            in_background(
                                move || {
                                    let verb = if mounted { "unmount" } else { "mount" };
                                    Command::new("udisksctl")
                                        .args([verb, "-b", &dev3])
                                        .output()
                                        .map(|o| (o.status.success(), String::from_utf8_lossy(&o.stderr).trim().to_string()))
                                        .unwrap_or((false, "udisksctl is not available".into()))
                                },
                                move |(ok, err)| {
                                    if !ok {
                                        error_dialog(&page2, "Couldn't change the drive", if err.contains("busy") {
                                            "Something is still using this drive. Close any files or windows from it and try again."
                                        } else {
                                            err.as_str()
                                        });
                                    }
                                    page2.activate_action("storage.refresh", None).ok();
                                },
                            );
                        });
                        row.add_suffix(&btn);
                    }
                    exp.add_row(&row);
                }

                if removable {
                    let eject = adw::ActionRow::new();
                    eject.set_title("Safely remove");
                    eject.set_subtitle("Unmount everything on this drive and power it off");
                    let btn = gtk4::Button::from_icon_name("media-eject-symbolic");
                    btn.set_valign(gtk4::Align::Center);
                    let disk_dev = disk["path"].as_str().unwrap_or_default().to_string();
                    let mounted: Vec<String> = partitions(&disk)
                        .iter()
                        .filter(|p| p["mountpoint"].is_string())
                        .filter_map(|p| p["path"].as_str().map(str::to_string))
                        .collect();
                    let page2 = page.clone();
                    btn.connect_clicked(move |b| {
                        b.set_sensitive(false);
                        let (disk_dev, mounted, page3) = (disk_dev.clone(), mounted.clone(), page2.clone());
                        in_background(
                            move || {
                                mounted.iter().all(|p| run_ok("udisksctl", &["unmount", "-b", p]))
                                    && run_ok("udisksctl", &["power-off", "-b", &disk_dev])
                            },
                            move |ok| {
                                if !ok {
                                    error_dialog(
                                        &page3,
                                        "Couldn't remove the drive",
                                        "Something is still using it. Close any files or windows from it and try again.",
                                    );
                                }
                                page3.activate_action("storage.refresh", None).ok();
                            },
                        );
                    });
                    eject.add_suffix(&btn);
                    exp.add_row(&eject);
                }
                g.add(&exp);
                rows.borrow_mut().push(exp.upcast());
            }
        })
    };
    fill();

    let actions = gtk4::gio::SimpleActionGroup::new();
    let refresh_action = gtk4::gio::SimpleAction::new("refresh", None);
    {
        let fill = fill.clone();
        refresh_action.connect_activate(move |_, _| fill());
    }
    actions.add_action(&refresh_action);
    page.insert_action_group("storage", Some(&actions));
    refresh.connect_clicked(move |_| fill());
    g
}

// ── Home folder usage ──────────────────────────────────────────────────────

fn usage_group() -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("What's using space");
    g.set_description(Some("Your home folder"));
    let loading = adw::ActionRow::new();
    loading.set_title("Measuring…");
    g.add(&loading);

    let dirs: Vec<(&'static str, &'static str, PathBuf)> = vec![
        ("Documents", "folder-documents-symbolic", home().join("Documents")),
        ("Downloads", "folder-download-symbolic", home().join("Downloads")),
        ("Pictures", "folder-pictures-symbolic", home().join("Pictures")),
        ("Videos", "folder-videos-symbolic", home().join("Videos")),
        ("Music", "folder-music-symbolic", home().join("Music")),
        ("Desktop", "user-desktop-symbolic", home().join("Desktop")),
        ("App data and caches", "application-x-executable-symbolic", cache_dir()),
        ("Trash", "user-trash-symbolic", trash_dir()),
    ];
    let g2 = g.clone();
    in_background(
        move || {
            let mut sized: Vec<(&'static str, &'static str, PathBuf, u64)> =
                dirs.into_iter().map(|(n, i, p)| { let s = du(&p); (n, i, p, s) }).collect();
            sized.sort_by(|a, b| b.3.cmp(&a.3));
            sized
        },
        move |sized| {
            g2.remove(&loading);
            let max = sized.iter().map(|d| d.3).max().unwrap_or(1).max(1);
            for (name, icon, path, size) in sized {
                let row = adw::ActionRow::new();
                row.set_title(name);
                row.set_subtitle(&human(size));
                row.add_prefix(&gtk4::Image::from_icon_name(icon));
                let bar = gtk4::LevelBar::for_interval(0.0, 1.0);
                bar.set_value(size as f64 / max as f64);
                bar.set_size_request(140, -1);
                bar.set_valign(gtk4::Align::Center);
                row.add_suffix(&bar);
                if path.exists() && name != "Trash" {
                    row.set_activatable(true);
                    row.add_suffix(&gtk4::Image::from_icon_name("go-next-symbolic"));
                    row.connect_activated(move |_| {
                        let _ = Command::new("xdg-open").arg(&path).spawn();
                    });
                }
                g2.add(&row);
            }
        },
    );
    g
}

// ── Cleanup ────────────────────────────────────────────────────────────────

fn cleanup_row(
    title: &str,
    icon: &str,
    measure: fn() -> u64,
    confirm_title: &'static str,
    confirm_body: &'static str,
    clean: fn() -> bool,
) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle("Measuring…");
    row.add_prefix(&gtk4::Image::from_icon_name(icon));
    let btn = gtk4::Button::with_label("Clean up");
    btn.set_valign(gtk4::Align::Center);
    btn.set_sensitive(false);
    row.add_suffix(&btn);

    let update = {
        let (row, btn) = (row.clone(), btn.clone());
        move || {
            let (row, btn) = (row.clone(), btn.clone());
            in_background(measure, move |size| {
                row.set_subtitle(&if size == 0 { "Nothing to clean up".to_string() } else { format!("{} can be freed", human(size)) });
                btn.set_sensitive(size > 0);
            });
        }
    };
    update();
    btn.connect_clicked(move |b| {
        let update = update.clone();
        let b2 = b.clone();
        confirm(
            b,
            confirm_title,
            confirm_body,
            "Clean up",
            move || {
                clean();
            },
            move || {
                b2.set_sensitive(false);
                update();
            },
        );
    });
    row
}

/// "disk space saved: 1.09 GiB" from a `paccache` dry run -> bytes (0 when there is nothing to remove).
pub fn parse_paccache_saved(out: &str) -> u64 {
    let Some(i) = out.rfind("disk space saved:") else { return 0 };
    let rest = out[i + "disk space saved:".len()..].trim_start();
    let mut it = rest.split_whitespace();
    let num: f64 = it.next().and_then(|n| n.parse().ok()).unwrap_or(0.0);
    let unit = it.next().unwrap_or("B").trim_end_matches(')');
    let mult = match unit {
        "KiB" => 1024.0,
        "MiB" => 1_048_576.0,
        "GiB" => 1_073_741_824.0,
        "TiB" => 1_099_511_627_776.0,
        _ => 1.0,
    };
    (num * mult) as u64
}

/// What "Remove old package versions" would free: older versions of installed packages (keeping one previous
/// version) plus cached files of packages that are no longer installed. Read-only dry runs.
fn pkg_cache_size() -> u64 {
    let run = |args: &[&str]| {
        Command::new("paccache").args(args).output().map(|o| parse_paccache_saved(&String::from_utf8_lossy(&o.stdout))).unwrap_or(0)
    };
    run(&["-dk1"]) + run(&["-duk0"])
}

fn clean_pkg_cache() -> bool {
    // Keep one previous version of each package so restore/rollback still works. Both steps run even when the first
    // finds nothing (paccache exits non-zero then), in one administrator prompt.
    run_ok("pkexec", &["sh", "-c", "paccache -rk1; paccache -ruk0; rm -rf /var/cache/pacman/pkg/download-*; exit 0"])
}

fn trash_size() -> u64 {
    du(&trash_dir().join("files"))
}

fn empty_trash() -> bool {
    if run_ok("kioclient6", &["emptytrash"]) {
        return true;
    }
    let t = trash_dir();
    for sub in ["files", "info", "expunged"] {
        let _ = std::fs::remove_dir_all(t.join(sub));
        let _ = std::fs::create_dir_all(t.join(sub));
    }
    true
}

/// Cache files not changed for a day. Newer ones may belong to running apps, so they stay.
fn cache_size() -> u64 {
    let out = Command::new("find")
        .args([&cache_dir().to_string_lossy().to_string(), "-mindepth", "1", "-type", "f", "-mtime", "+0", "-printf", "%s\\n"])
        .output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.trim().parse::<u64>().ok()).sum()).unwrap_or(0)
}

fn clear_cache() -> bool {
    let dir = cache_dir().to_string_lossy().to_string();
    let files = run_ok("find", &[&dir, "-mindepth", "1", "-type", "f", "-mtime", "+0", "-delete"]);
    // Folders left empty by that.
    let _ = run_ok("find", &[&dir, "-mindepth", "1", "-type", "d", "-empty", "-delete"]);
    files
}

// ── Flatpak ────────────────────────────────────────────────────────────────

fn flatpak_installed() -> bool {
    Command::new("flatpak").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Application ids of the Flatpaks that are open right now.
fn flatpak_running() -> Vec<String> {
    Command::new("flatpak")
        .args(["ps", "--columns=application"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

/// The `cache` folder of every Flatpak app that is not open (an open app may be using its cache).
fn flatpak_cache_dirs() -> Vec<PathBuf> {
    let running = flatpak_running();
    let Ok(apps) = std::fs::read_dir(home().join(".var/app")) else { return Vec::new() };
    apps.flatten()
        .filter(|e| !running.contains(&e.file_name().to_string_lossy().to_string()))
        .map(|e| e.path().join("cache"))
        .filter(|p| p.is_dir())
        .collect()
}

fn flatpak_cache_size() -> u64 {
    flatpak_cache_dirs().iter().map(|d| du(d)).sum()
}

fn clear_flatpak_cache() -> bool {
    for dir in flatpak_cache_dirs() {
        let Ok(items) = std::fs::read_dir(&dir) else { continue };
        for item in items.flatten() {
            let p = item.path();
            let _ = if p.is_dir() && !p.is_symlink() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }
    true
}

/// "org.freedesktop.Platform.GL32.default  26.08" pairs from the list `flatpak uninstall --unused` prints
/// before it asks (lines like ` 1.   <tab>id<tab>branch<tab>r`).
pub fn parse_unused(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let n = it.next()?;
            if !n.ends_with('.') || n.trim_end_matches('.').parse::<u32>().is_err() {
                return None;
            }
            Some((it.next()?.to_string(), it.next()?.to_string()))
        })
        .collect()
}

/// "668.9 MB", "4.5 kB", "30 bytes", "1,2 GB" (Flatpak writes sizes with GLib's decimal units) -> bytes.
pub fn parse_flatpak_size(text: &str) -> u64 {
    let t = text.replace('\u{a0}', " ");
    let mut it = t.split_whitespace();
    let num: f64 = it.next().map(|n| n.replace(',', ".")).and_then(|n| n.parse().ok()).unwrap_or(0.0);
    let mult = match it.next().unwrap_or("bytes") {
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => 1.0,
    };
    (num * mult) as u64
}

fn unused_runtimes() -> Vec<(String, String)> {
    use std::io::Write;
    use std::process::Stdio;
    // Without -y, flatpak lists what it would remove and asks; answer "n" so nothing is touched.
    let Ok(mut child) = Command::new("flatpak").args(["uninstall", "--unused"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return Vec::new();
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"n\n");
    }
    child.wait_with_output().map(|o| parse_unused(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

/// Size of the unused runtimes (what Flatpak reports for each, so shared data may make it a little high).
fn unused_runtimes_size() -> u64 {
    let unused = unused_runtimes();
    if unused.is_empty() {
        return 0;
    }
    let out = Command::new("flatpak").args(["list", "--runtime", "--columns=application,branch,size"]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut total = 0;
    for l in text.lines() {
        let mut f = l.split('\t');
        let (Some(id), Some(branch), Some(size)) = (f.next(), f.next(), f.next()) else { continue };
        let key = (id.trim().to_string(), branch.trim().to_string());
        if unused.contains(&key) && !seen.contains(&key) {
            total += parse_flatpak_size(size);
            seen.push(key);
        }
    }
    // The runtimes were listed but their sizes were not readable: still offer the cleanup.
    total.max(1)
}

fn remove_unused_runtimes() -> bool {
    run_ok("flatpak", &["uninstall", "--unused", "-y"])
}

fn cleanup_group() -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("Clean up");
    g.add(&cleanup_row(
        "Trash",
        "user-trash-symbolic",
        trash_size,
        "Empty the trash?",
        "Everything in the trash will be deleted permanently.",
        empty_trash,
    ));
    g.add(&cleanup_row(
        "App caches",
        "application-x-executable-symbolic",
        cache_size,
        "Clear app caches?",
        "Cached files that haven't changed in the last day will be removed. Apps rebuild them as needed.",
        clear_cache,
    ));
    g.add(&cleanup_row(
        "Old package versions",
        "system-software-install-symbolic",
        pkg_cache_size,
        "Remove old package versions?",
        "Keeps the most recent previous version of each package, so you can still roll back an update. Packages that are no longer installed are removed from the cache.",
        clean_pkg_cache,
    ));
    if flatpak_installed() {
        g.add(&cleanup_row(
            "Flatpak app caches",
            "application-x-addon-symbolic",
            flatpak_cache_size,
            "Clear Flatpak app caches?",
            "Temporary files that Flatpak apps keep in their own cache folders will be removed. Your documents and app settings stay. Apps that are open are skipped, and apps rebuild what they need.",
            clear_flatpak_cache,
        ));
        g.add(&cleanup_row(
            "Unused Flatpak runtimes",
            "package-x-generic-symbolic",
            unused_runtimes_size,
            "Remove unused Flatpak runtimes?",
            "Runtimes and extensions that no installed Flatpak app needs any more will be removed. You may be asked for your password.",
            remove_unused_runtimes,
        ));
    }
    g
}

// ── Storage Sense ──────────────────────────────────────────────────────────

const SENSE_DAYS: [u32; 4] = [7, 14, 30, 60];

fn sense_trash_group() -> String {
    trash_dir().to_string_lossy().to_string()
}

fn sense_days() -> Option<u32> {
    let text = std::fs::read_to_string(tmpfiles_rule()).ok()?;
    text.split_whitespace().find_map(|w| w.strip_suffix('d')?.parse().ok())
}

/// The bin of Cinnamon cleans itself by its own setting; Xfce and Zohara's desktop have none, so only the caches are cleaned.
fn set_bin(days: Option<u32>) {
    use crate::backend::desktop_env::{current, Desktop};
    use crate::backend::native::cinnamon;
    const PRIVACY: &str = "org.cinnamon.desktop.privacy";
    match current() {
        Some(Desktop::Cinnamon) => {
            let done = days.map_or(Ok(()), |d| cinnamon::set(PRIVACY, "old-files-age", &d.to_string()));
            let done = done.and_then(|_| cinnamon::set(PRIVACY, "remove-old-trash-files", if days.is_some() { "true" } else { "false" }));
            if let Err(e) = done {
                log::warn!("Storage Sense: the bin of Cinnamon: {e}");
            }
        }
        Some(Desktop::Xfce) | Some(Desktop::Zohara) => {}
        _ => {
            let group = sense_trash_group();
            if let Some(d) = days {
                kconfig::write("ktrashrc", &[&group], "Days", &d.to_string());
            }
            kconfig::write("ktrashrc", &[&group], "UseTimeLimit", if days.is_some() { "true" } else { "false" });
        }
    }
}

fn set_sense(days: Option<u32>) {
    set_bin(days);
    match days {
        Some(d) => {
            let rule = tmpfiles_rule();
            if let Some(dir) = rule.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // systemd-tmpfiles-clean (user timer) ages out cache files older than `d` days.
            let _ = std::fs::write(&rule, format!("# Managed by Zohara Settings (Storage Sense)\ne %h/.cache - - - {d}d\n"));
        }
        None => {
            let _ = std::fs::remove_file(tmpfiles_rule());
        }
    }
}

fn sense_group() -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("Storage Sense");

    let enabled = sense_days();
    let sw = adw::SwitchRow::new();
    sw.set_title("Clean up automatically");
    use crate::backend::desktop_env::{current, Desktop};
    let bin_too = !matches!(current(), Some(Desktop::Xfce) | Some(Desktop::Zohara));
    sw.set_subtitle(if bin_too { "Delete old files from the trash and app caches" } else { "Delete old files from the app caches. The trash of this desktop is emptied by hand" });
    sw.add_prefix(&gtk4::Image::from_icon_name("edit-clear-all-symbolic"));
    sw.set_active(enabled.is_some());

    let days = adw::ComboRow::new();
    days.set_title("Remove files older than");
    let labels: Vec<String> = SENSE_DAYS.iter().map(|d| format!("{d} days")).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    days.set_model(Some(&gtk4::StringList::new(&refs)));
    days.set_selected(SENSE_DAYS.iter().position(|d| Some(*d) == enabled).unwrap_or(2) as u32);
    days.set_sensitive(enabled.is_some());

    {
        let days = days.clone();
        sw.connect_active_notify(move |r| {
            days.set_sensitive(r.is_active());
            let d = r.is_active().then(|| SENSE_DAYS[days.selected() as usize]);
            kconfig::spawn(move || set_sense(d));
        });
    }
    days.connect_selected_notify(|r| {
        let d = SENSE_DAYS[r.selected() as usize];
        kconfig::spawn(move || set_sense(Some(d)));
    });
    g.add(&sw);
    g.add(&days);
    g
}

// ── System restore points (Btrfs snapshots) ────────────────────────────────

/// Runs `zohara-snapshots ARGS` as administrator. `Ok(None)`: the password prompt was dismissed.
fn snapshots_admin(args: &[&str]) -> Result<Option<String>, String> {
    let o = Command::new("pkexec").arg("zohara-snapshots").args(args).output().map_err(|e| format!("pkexec: {e}"))?;
    match o.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&o.stdout).into_owned())),
        Some(126) | Some(127) => Ok(None),
        _ => {
            let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
            Err(if e.is_empty() { "zohara-snapshots failed".into() } else { e })
        }
    }
}

/// How many snapshots to keep; a pair (before + after an update) counts as two.
const SNAPSHOT_LIMITS: [u32; 4] = [6, 10, 20, 30];

fn info_row(title: &str, sub: &str, icon: &str) -> adw::ActionRow {
    let r = adw::ActionRow::new();
    r.set_title(title);
    r.set_subtitle(sub);
    r.add_prefix(&gtk4::Image::from_icon_name(icon));
    r
}

fn snapshots_group() -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("System restore points");
    g.set_description(Some(
        "Zohara saves a restore point before and after every update. If an update goes wrong, restore one from Zohara Store › Updates, or from the boot menu.",
    ));
    let status: Value = Command::new("zohara-snapshots")
        .arg("status")
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice(&o.stdout).ok())
        .unwrap_or(Value::Null);
    if !status["supported"].as_bool().unwrap_or(false) {
        g.add(&info_row("Not available", "This computer isn't on the Btrfs file system, which restore points need. A fresh install with Btrfs (the default) turns them on.", "dialog-information-symbolic"));
        return g;
    }
    if !status["configured"].as_bool().unwrap_or(false) {
        g.add(&info_row("Setting up…", "It finishes the next time you restart.", "emblem-synchronizing-symbolic"));
        return g;
    }

    // Automatic restore points around every update.
    let auto = adw::SwitchRow::new();
    auto.set_title("Save restore points automatically");
    auto.set_subtitle("Before and after every update or install");
    auto.add_prefix(&gtk4::Image::from_icon_name("document-open-recent-symbolic"));
    auto.set_active(status["auto"].as_bool().unwrap_or(true));
    let reverting = Rc::new(Cell::new(false));
    {
        let reverting = reverting.clone();
        auto.connect_active_notify(move |r| {
            if reverting.get() {
                return;
            }
            let on = r.is_active();
            let (r2, rev) = (r.clone(), reverting.clone());
            in_background(
                move || snapshots_admin(&["auto", if on { "on" } else { "off" }]),
                move |res| {
                    if !matches!(res, Ok(Some(_))) {
                        rev.set(true);
                        r2.set_active(!on);
                        rev.set(false);
                    }
                },
            );
        });
    }
    g.add(&auto);

    // How many to keep.
    let limit = status["limit"].as_u64().unwrap_or(10) as u32;
    let keep = adw::ComboRow::new();
    keep.set_title("Keep");
    keep.set_subtitle("Older ones are deleted automatically to save space");
    let labels: Vec<String> = SNAPSHOT_LIMITS.iter().map(|n| format!("{n} restore points (about {} updates)", n / 2)).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    keep.set_model(Some(&gtk4::StringList::new(&refs)));
    let start = SNAPSHOT_LIMITS.iter().position(|n| *n == limit).unwrap_or(1) as u32;
    keep.set_selected(start);
    let prev = Rc::new(Cell::new(start));
    {
        let (prev, reverting) = (prev.clone(), reverting.clone());
        keep.connect_selected_notify(move |r| {
            if reverting.get() {
                return;
            }
            let idx = r.selected();
            let Some(n) = SNAPSHOT_LIMITS.get(idx as usize).copied() else { return };
            let (r2, prev2, rev) = (r.clone(), prev.clone(), reverting.clone());
            in_background(
                move || snapshots_admin(&["set-limit", &n.to_string()]),
                move |res| {
                    if matches!(res, Ok(Some(_))) {
                        prev2.set(idx);
                    } else {
                        rev.set(true);
                        r2.set_selected(prev2.get());
                        rev.set(false);
                    }
                },
            );
        });
    }
    g.add(&keep);

    // How much space they use.
    let space = info_row("Space used", "Check how much disk the restore points take", "drive-harddisk-symbolic");
    let check = gtk4::Button::with_label("Check");
    check.set_valign(gtk4::Align::Center);
    {
        let space = space.clone();
        check.connect_clicked(move |b| {
            b.set_sensitive(false);
            space.set_subtitle("Measuring…");
            let (space, b) = (space.clone(), b.clone());
            in_background(
                || snapshots_admin(&["size"]),
                move |res| {
                    b.set_sensitive(true);
                    match res {
                        Ok(Some(out)) => {
                            let v: Value = serde_json::from_str(out.trim()).unwrap_or(Value::Null);
                            let excl = v["exclusive"].as_u64().unwrap_or(0);
                            space.set_subtitle(&format!("About {}. Deleting all of them would free that much.", human(excl)));
                        }
                        Ok(None) => space.set_subtitle("Password prompt cancelled"),
                        Err(e) => space.set_subtitle(&glib::markup_escape_text(&e)),
                    }
                },
            );
        });
    }
    space.add_suffix(&check);
    g.add(&space);

    // Free space now.
    let prune = info_row("Delete old restore points", "Keeps only the 3 newest", "edit-delete-symbolic");
    let del = gtk4::Button::with_label("Delete…");
    del.set_valign(gtk4::Align::Center);
    del.connect_clicked(|b| {
        confirm(
            b,
            "Delete old restore points?",
            "Only the 3 newest are kept. You won't be able to go back to the older ones.",
            "Delete",
            || {
                let _ = snapshots_admin(&["prune", "3"]);
            },
            || {},
        );
    });
    prune.add_suffix(&del);
    g.add(&prune);
    g
}

pub fn build() -> gtk4::Widget {
    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .build();

    let root = gtk4::Box::new(gtk4::Orientation::Vertical, 24);
    root.set_margin_start(28);
    root.set_margin_end(28);
    root.set_margin_top(20);
    root.set_margin_bottom(32);

    root.append(
        &gtk4::Label::builder()
            .label("Storage")
            .halign(gtk4::Align::Start)
            .css_classes(vec!["win11-page-title".to_string()])
            .build(),
    );
    root.append(&drives_group(&root));
    root.append(&usage_group());
    root.append(&cleanup_group());
    root.append(&snapshots_group());
    root.append(&sense_group());

    scroll.set_child(Some(&root));
    scroll.upcast()
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;

    #[test]
    fn paccache_dry_run_sizes_are_read() {
        assert_eq!(parse_paccache_saved("==> finished dry run: 15 candidates (disk space saved: 1.09 GiB)"), (1.09f64 * 1_073_741_824.0) as u64);
        assert_eq!(parse_paccache_saved("==> finished dry run: 2 candidates (disk space saved: 523.40 MiB)"), (523.40f64 * 1_048_576.0) as u64);
        assert_eq!(parse_paccache_saved("==> no candidate packages found for pruning"), 0);
        assert_eq!(parse_paccache_saved(""), 0);
    }

    #[test]
    fn unused_flatpak_runtimes_are_read_from_the_prompt() {
        let text = "\n 1.\t   \torg.freedesktop.Platform.Compat.i386\t26.08\tr\n 2.\t   \torg.freedesktop.Platform.GL32.default\t26.08-extra\tr\n\nProceed with these changes to the system installation? [Y/n]: n\n";
        assert_eq!(
            parse_unused(text),
            vec![("org.freedesktop.Platform.Compat.i386".to_string(), "26.08".to_string()), ("org.freedesktop.Platform.GL32.default".to_string(), "26.08-extra".to_string())]
        );
        assert!(parse_unused("Nothing unused to uninstall\n").is_empty());
    }

    #[test]
    fn flatpak_sizes_are_read() {
        assert_eq!(parse_flatpak_size("668.9\u{a0}MB"), 668_900_000);
        assert_eq!(parse_flatpak_size("1,2 GB"), 1_200_000_000);
        assert_eq!(parse_flatpak_size("4.5 kB"), 4500);
        assert_eq!(parse_flatpak_size("30 bytes"), 30);
        assert_eq!(parse_flatpak_size(""), 0);
    }
}
