//! Accounts: the signed-in user's real name, picture and password; sign-in
//! and lock-screen options; and managing other users.
//!
//! User data comes from AccountsService (org.freedesktop.Accounts on the
//! system bus). Changes to other users, passwords and automatic sign-in run
//! through pkexec, so Plasma's normal admin prompt appears. Passwords are
//! passed to chpasswd on stdin, never on a command line.

use crate::backend::kconfig;
use crate::backend::worker::{block_on, in_background};
use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;
use std::io::Write;
use std::process::{Command, Stdio};

const ACCOUNTS: &str = "org.freedesktop.Accounts";
const USER_IFACE: &str = "org.freedesktop.Accounts.User";
const AUTOLOGIN_CONF: &str = "/etc/sddm.conf.d/zohara-autologin.conf";

#[derive(Clone, Default)]
struct User {
    path: String,
    name: String,
    real_name: String,
    icon: String,
    admin: bool,
    /// AccountsService: 0 normal password, 1 set at first sign-in, 2 no password.
    password_mode: i32,
    uid: u64,
}

async fn read_user(conn: &zbus::Connection, path: String) -> zbus::Result<User> {
    let p = zbus::Proxy::new(conn, ACCOUNTS, path.clone(), USER_IFACE).await?;
    Ok(User {
        name: p.get_property("UserName").await?,
        real_name: p.get_property("RealName").await.unwrap_or_default(),
        icon: p.get_property("IconFile").await.unwrap_or_default(),
        admin: p.get_property::<i32>("AccountType").await.unwrap_or(0) == 1,
        password_mode: p.get_property::<i32>("PasswordMode").await.unwrap_or(0),
        uid: p.get_property("Uid").await.unwrap_or(0),
        path,
    })
}

fn load_users() -> Result<Vec<User>, String> {
    block_on(async {
        let conn = zbus::Connection::system().await.map_err(|e| e.to_string())?;
        let reply = conn
            .call_method(Some(ACCOUNTS), "/org/freedesktop/Accounts", Some(ACCOUNTS), "ListCachedUsers", &())
            .await
            .map_err(|e| e.to_string())?;
        let paths: Vec<zbus::zvariant::OwnedObjectPath> = reply.body().deserialize().map_err(|e| e.to_string())?;
        let mut users = Vec::new();
        for p in paths {
            if let Ok(u) = read_user(&conn, p.as_str().to_string()).await {
                users.push(u);
            }
        }
        // ListCachedUsers only returns users who have signed in before; make sure we're included.
        let me = std::env::var("USER").unwrap_or_default();
        if !users.iter().any(|u| u.name == me) {
            if let Ok(r) = conn
                .call_method(Some(ACCOUNTS), "/org/freedesktop/Accounts", Some(ACCOUNTS), "FindUserByName", &me)
                .await
            {
                if let Ok(p) = r.body().deserialize::<zbus::zvariant::OwnedObjectPath>() {
                    if let Ok(u) = read_user(&conn, p.as_str().to_string()).await {
                        users.push(u);
                    }
                }
            }
        }
        users.sort_by_key(|u| u.uid);
        Ok(users)
    })
}

fn call_user(path: &str, method: &str, arg: &str) -> Result<(), String> {
    block_on(async {
        let conn = zbus::Connection::system().await.map_err(|e| e.to_string())?;
        conn.call_method(Some(ACCOUNTS), path, Some(USER_IFACE), method, &arg)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

/// Runs `script` as root through pkexec with positional args and optional stdin.
pub(crate) fn pkexec_sh(script: &str, args: &[&str], stdin: Option<String>) -> Result<(), String> {
    let mut cmd = Command::new("pkexec");
    cmd.args(["sh", "-c", script, "sh"]).args(args);
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    cmd.stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let (Some(data), Some(mut sin)) = (stdin, child.stdin.take()) {
        let _ = sin.write_all(data.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => Ok(()),
        // pkexec: 126 = dismissed, 127 = not authorized
        Some(126) | Some(127) => Err("Administrator approval was not given.".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

fn message(w: &impl IsA<gtk4::Widget>, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_response("ok", "OK");
    d.present(Some(w));
}

fn avatar(u: &User, size: i32) -> adw::Avatar {
    let a = adw::Avatar::new(size, Some(if u.real_name.is_empty() { &u.name } else { &u.real_name }), true);
    if !u.icon.is_empty() && std::path::Path::new(&u.icon).exists() {
        if let Ok(tex) = gtk4::gdk::Texture::from_filename(&u.icon) {
            a.set_custom_image(Some(&tex));
        }
    }
    a
}

fn password_entries() -> (gtk4::Box, gtk4::PasswordEntry, gtk4::PasswordEntry) {
    let b = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    let p1 = gtk4::PasswordEntry::builder().placeholder_text("New password").show_peek_icon(true).build();
    let p2 = gtk4::PasswordEntry::builder().placeholder_text("Confirm password").show_peek_icon(true).build();
    b.append(&p1);
    b.append(&p2);
    (b, p1, p2)
}

fn validate_password(p1: &str, p2: &str) -> Result<(), &'static str> {
    if p1.chars().count() < 8 {
        Err("Use at least 8 characters.")
    } else if p1 != p2 {
        Err("The passwords don't match.")
    } else {
        Ok(())
    }
}

/// Only a standard account may have no password: anyone at the computer could sign in as an administrator and take over.
pub fn may_be_passwordless(is_admin: bool) -> bool {
    !is_admin
}

/// Root script that removes a password. It checks again, on its own, that the account is not an administrator.
const NO_PASSWORD_SCRIPT: &str = "if id -nG -- \"$1\" | tr ' ' '\\n' | grep -qx wheel; then echo 'Administrators need a password.' >&2; exit 1; fi; passwd -d -- \"$1\"";

/// Root script for a new standard user without a password.
const NEW_PASSWORDLESS_SCRIPT: &str = "useradd -m -c \"$1\" -- \"$2\" && passwd -d -- \"$2\"";

fn change_password_dialog(w: &gtk4::Widget, user: &str) {
    let d = adw::AlertDialog::new(Some("Change password"), Some(&format!("Set a new password for {user}.")));
    let (b, p1, p2) = password_entries();
    // Your own password and a wallet in use: ask what happens to the wallet's password.
    let mine = user == std::env::var("USER").unwrap_or_default();
    let wallet_choice = (mine && crate::backend::wallet::is_enabled() && crate::backend::wallet::exists()).then(|| {
        let same = gtk4::CheckButton::with_label("Change the KDE Wallet password too (recommended)");
        let keep = gtk4::CheckButton::with_label("Keep the wallet password as it is");
        keep.set_group(Some(&same));
        same.set_active(true);
        same.set_margin_top(8);
        b.append(&same);
        b.append(&keep);
        same
    });
    d.set_extra_child(Some(&b));
    d.add_responses(&[("cancel", "Cancel"), ("save", "Change password")]);
    d.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    let (user, w2) = (user.to_string(), w.clone());
    d.connect_response(None, move |_, r| {
        if r != "save" {
            return;
        }
        let (a, b) = (p1.text().to_string(), p2.text().to_string());
        if let Err(e) = validate_password(&a, &b) {
            message(&w2, "Password not changed", e);
            return;
        }
        let (user, w3) = (user.clone(), w2.clone());
        let too = wallet_choice.as_ref().map(|c| c.is_active());
        in_background(
            move || pkexec_sh("chpasswd", &[], Some(format!("{user}:{a}\n"))),
            move |res| match res {
                Ok(()) => match too {
                    Some(true) => crate::pages::privacy::wallet_change_dialog(&w3, "your new sign-in password"),
                    Some(false) => {
                        crate::backend::wallet::set_reminder(false);
                        message(&w3, "Password changed", "Use your new password the next time you sign in. The wallet keeps its own password and asks for it. You can change that in Privacy & security.");
                    }
                    None if mine => message(&w3, "Password changed", "Use your new password the next time you sign in."),
                    None => message(&w3, "Password changed", "The new password works at the next sign-in. That person's KDE Wallet keeps its old password."),
                },
                Err(e) => message(&w3, "Password not changed", &e),
            },
        );
    });
    d.present(Some(w));
}

// ── Your account ───────────────────────────────────────────────────────────

fn me_group(me: &User, page: &gtk4::Box) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();

    let header = adw::ActionRow::new();
    header.set_title(&glib::markup_escape_text(if me.real_name.is_empty() { &me.name } else { &me.real_name }));
    header.set_subtitle(&format!("{} · {}", me.name, if me.admin { "Administrator" } else { "Standard account" }));
    header.add_prefix(&avatar(me, 64));
    header.set_activatable(false);
    g.add(&header);

    let name = adw::EntryRow::new();
    name.set_title("Full name");
    name.set_text(&me.real_name);
    name.set_show_apply_button(true);
    let path = me.path.clone();
    let page2 = page.clone();
    name.connect_apply(move |e| {
        let (text, path, page3, header) = (e.text().to_string(), path.clone(), page2.clone(), header.clone());
        in_background(
            move || call_user(&path, "SetRealName", &text).map(|_| text),
            move |res| match res {
                Ok(t) => header.set_title(&glib::markup_escape_text(&t)),
                Err(e) => message(&page3, "Name not changed", &e),
            },
        );
    });
    g.add(&name);

    let pic = adw::ActionRow::new();
    pic.set_title("Account picture");
    pic.set_subtitle("Shown on the sign-in and lock screens");
    let choose = gtk4::Button::with_label("Choose…");
    choose.set_valign(gtk4::Align::Center);
    let path = me.path.clone();
    let page2 = page.clone();
    choose.connect_clicked(move |b| {
        let dialog = gtk4::FileDialog::new();
        dialog.set_title("Choose an account picture");
        let filter = gtk4::FileFilter::new();
        filter.add_pixbuf_formats();
        filter.set_name(Some("Images"));
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let (path, page3) = (path.clone(), page2.clone());
        dialog.open(b.root().and_downcast_ref::<gtk4::Window>(), None::<&gtk4::gio::Cancellable>, move |res| {
            let Some(file) = res.ok().and_then(|f| f.path()) else { return };
            let (path, page4, file) = (path.clone(), page3.clone(), file.to_string_lossy().to_string());
            in_background(
                move || call_user(&path, "SetIconFile", &file),
                move |res| match res {
                    Ok(()) => message(&page4, "Picture updated", "Your new picture appears the next time you open this page."),
                    Err(e) => message(&page4, "Picture not changed", &e),
                },
            );
        });
    });
    pic.add_suffix(&choose);
    g.add(&pic);

    let pw = adw::ActionRow::new();
    pw.set_title("Password");
    let change = gtk4::Button::with_label("Change…");
    change.set_valign(gtk4::Align::Center);
    let user = me.name.clone();
    change.connect_clicked(move |b| change_password_dialog(b.upcast_ref(), &user));
    pw.add_suffix(&change);
    g.add(&pw);
    g
}

// ── Sign-in options ────────────────────────────────────────────────────────

fn autologin_user() -> Option<String> {
    let text = std::fs::read_to_string(AUTOLOGIN_CONF).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix("User=").map(str::to_string)).filter(|u| !u.is_empty())
}

fn signin_group(me: &User, page: &gtk4::Box) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("Sign-in options");
    let plasma = crate::backend::desktop_env::plasma_rows();

    let wake = adw::SwitchRow::new();
    wake.set_title("Require password after sleep");
    wake.set_subtitle("Lock the screen when the computer wakes up");
    wake.set_active(kconfig::read("kscreenlockerrc", &["Daemon"], "LockOnResume").as_deref() != Some("false"));
    wake.connect_active_notify(|r| {
        let v = if r.is_active() { "true" } else { "false" };
        kconfig::spawn(move || kconfig::write("kscreenlockerrc", &["Daemon"], "LockOnResume", v));
    });
    if plasma {
        g.add(&wake);
    }

    const MINUTES: [u32; 6] = [1, 2, 5, 10, 15, 30];
    let auto = adw::ComboRow::new();
    auto.set_title("Lock automatically after");
    let mut labels = vec!["Never".to_string()];
    labels.extend(MINUTES.iter().map(|m| if *m == 1 { "1 minute".into() } else { format!("{m} minutes") }));
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    auto.set_model(Some(&gtk4::StringList::new(&refs)));
    let enabled = kconfig::read("kscreenlockerrc", &["Daemon"], "Autolock").as_deref() != Some("false");
    let timeout: u32 = kconfig::read("kscreenlockerrc", &["Daemon"], "Timeout").and_then(|v| v.parse().ok()).unwrap_or(5);
    auto.set_selected(if enabled { MINUTES.iter().position(|m| *m == timeout).map_or(3, |i| i + 1) as u32 } else { 0 });
    auto.connect_selected_notify(|r| {
        let sel = r.selected() as usize;
        kconfig::spawn(move || {
            if sel == 0 {
                kconfig::write("kscreenlockerrc", &["Daemon"], "Autolock", "false");
            } else {
                kconfig::write("kscreenlockerrc", &["Daemon"], "Autolock", "true");
                kconfig::write("kscreenlockerrc", &["Daemon"], "Timeout", &MINUTES[sel - 1].to_string());
            }
        });
    });
    if plasma {
        g.add(&auto);
    }

    let al = adw::SwitchRow::new();
    al.set_title("Sign in automatically");
    al.set_subtitle("Skip the sign-in screen when the computer starts. Anyone with access to it can use your account");
    al.set_active(autologin_user().as_deref() == Some(me.name.as_str()));
    let (name, page2) = (me.name.clone(), page.clone());
    let reverting = std::rc::Rc::new(std::cell::Cell::new(false));
    al.connect_active_notify(move |r| {
        if reverting.get() {
            return;
        }
        let on = r.is_active();
        let (name, page3, r2, reverting) = (name.clone(), page2.clone(), r.clone(), reverting.clone());
        in_background(
            move || {
                if on {
                    // the desktop in use now, which is what the person expects to sign in to. Other settings files can
                    // name a session too and win over this one, so in Plasma or Zohara they are pointed the same way
                    let desktop = crate::backend::desktop_session::known();
                    let entry = crate::backend::desktop_env::sign_in_entry(&std::env::var("DESKTOP_SESSION").unwrap_or_default(), crate::backend::desktop_env::current());
                    let me = std::env::current_exe().ok().filter(|_| desktop.is_some());
                    let me = me.map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                    pkexec_sh(
                        &format!(
                            "mkdir -p /etc/sddm.conf.d && printf '[Autologin]\\nUser=%s\\nSession=%s\\n' \"$1\" \"$2\" > {AUTOLOGIN_CONF} \
                             && {{ [ -z \"$3\" ] || \"$3\" --use-desktop \"$2\" >/dev/null; }}"
                        ),
                        &[&name, desktop.map(|d| d.id()).unwrap_or(&entry), &me],
                        None,
                    )
                } else {
                    pkexec_sh(&format!("rm -f {AUTOLOGIN_CONF}"), &[], None)
                }
            },
            move |res| {
                if let Err(e) = res {
                    reverting.set(true);
                    r2.set_active(!on);
                    reverting.set(false);
                    message(&page3, "Setting not changed", &e);
                }
            },
        );
    });
    g.add(&al);
    g
}

// ── Other users ────────────────────────────────────────────────────────────

fn valid_username(u: &str) -> bool {
    let mut c = u.chars();
    matches!(c.next(), Some(f) if f.is_ascii_lowercase() || f == '_')
        && u.len() <= 32
        && u.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

fn suggest_username(full: &str) -> String {
    full.split_whitespace()
        .next()
        .unwrap_or("")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

fn add_user_dialog(page: &gtk4::Box, reload: std::rc::Rc<dyn Fn()>) {
    let d = adw::AlertDialog::new(Some("Add a user"), None);
    let form = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    let full = gtk4::Entry::builder().placeholder_text("Full name").build();
    let user = gtk4::Entry::builder().placeholder_text("Username").build();
    let (pw_box, p1, p2) = password_entries();
    let admin = gtk4::CheckButton::with_label("Administrator (can install apps and change system settings)");
    let nopass = gtk4::CheckButton::with_label("No password (anyone at this computer can sign in as this user)");
    let nopass_note = gtk4::Label::new(Some("A user without a password is always a standard user."));
    nopass_note.set_halign(gtk4::Align::Start);
    nopass_note.set_wrap(true);
    nopass_note.add_css_class("dim-label");
    nopass_note.set_visible(false);
    form.append(&full);
    form.append(&user);
    form.append(&pw_box);
    form.append(&nopass);
    form.append(&nopass_note);
    form.append(&admin);
    {
        // The two choices exclude each other, so an administrator can never end up without a password.
        let (pw_box, admin, nopass_note) = (pw_box.clone(), admin.clone(), nopass_note.clone());
        nopass.connect_toggled(move |n| {
            let on = n.is_active();
            pw_box.set_visible(!on);
            nopass_note.set_visible(on);
            if on {
                admin.set_active(false);
            }
            admin.set_sensitive(!on);
        });
    }
    {
        let user = user.clone();
        let edited = std::rc::Rc::new(std::cell::Cell::new(false));
        let e2 = edited.clone();
        user.connect_changed(move |u| {
            if u.has_focus() {
                e2.set(true);
            }
        });
        full.connect_changed(move |f| {
            if !edited.get() {
                user.set_text(&suggest_username(&f.text()));
            }
        });
    }
    d.set_extra_child(Some(&form));
    d.add_responses(&[("cancel", "Cancel"), ("add", "Add user")]);
    d.set_response_appearance("add", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    let page2 = page.clone();
    d.connect_response(None, move |_, r| {
        if r != "add" {
            return;
        }
        let (fname, uname) = (full.text().trim().to_string(), user.text().trim().to_string());
        let (a, b) = (p1.text().to_string(), p2.text().to_string());
        if !valid_username(&uname) {
            message(&page2, "User not added", "Usernames use lowercase letters, numbers, - and _, and start with a letter.");
            return;
        }
        let passwordless = nopass.is_active() && may_be_passwordless(admin.is_active());
        if !passwordless {
            if let Err(e) = validate_password(&a, &b) {
                message(&page2, "User not added", e);
                return;
            }
        }
        let groups = if admin.is_active() { "wheel" } else { "" };
        let (page3, reload) = (page2.clone(), reload.clone());
        in_background(
            move || {
                if passwordless {
                    pkexec_sh(NEW_PASSWORDLESS_SCRIPT, &[&fname, &uname], None)
                } else {
                    pkexec_sh(
                        "useradd -m -c \"$1\" ${3:+-G \"$3\"} -- \"$2\" && chpasswd",
                        &[&fname, &uname, groups],
                        Some(format!("{uname}:{a}\n")),
                    )
                }
            },
            move |res| match res {
                Ok(()) => reload(),
                Err(e) => message(&page3, "User not added", &e),
            },
        );
    });
    d.present(Some(page));
}

fn user_row(u: &User, page: &gtk4::Box, reload: std::rc::Rc<dyn Fn()>) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&glib::markup_escape_text(if u.real_name.is_empty() { &u.name } else { &u.real_name }));
    row.set_subtitle(&if u.password_mode == 2 { format!("{} · No password", u.name) } else { u.name.clone() });
    row.add_prefix(&avatar(u, 36));

    let kind = gtk4::DropDown::from_strings(&["Standard", "Administrator"]);
    kind.set_selected(u.admin as u32);
    kind.set_valign(gtk4::Align::Center);
    let (name, page2, reload2) = (u.name.clone(), page.clone(), reload.clone());
    let passwordless_now = u.password_mode == 2;
    let putting_back = std::rc::Rc::new(std::cell::Cell::new(false));
    kind.connect_selected_notify(move |k| {
        if putting_back.get() {
            return; // we moved the dropdown ourselves; nothing to do
        }
        let admin = k.selected() == 1;
        if admin && passwordless_now {
            // An administrator must have a password: ask for one first.
            putting_back.set(true);
            k.set_selected(0);
            putting_back.set(false);
            message(&page2, "Set a password first", &format!("{name} has no password. Give them a password before making them an administrator."));
            return;
        }
        let (name, page3, reload3) = (name.clone(), page2.clone(), reload2.clone());
        in_background(
            move || pkexec_sh(if admin { "gpasswd -a \"$1\" wheel" } else { "gpasswd -d \"$1\" wheel" }, &[&name], None),
            move |res| {
                if let Err(e) = res {
                    message(&page3, "Account type not changed", &e);
                }
                reload3();
            },
        );
    });
    row.add_suffix(&kind);

    let pw = gtk4::Button::from_icon_name("dialog-password-symbolic");
    pw.add_css_class("flat");
    pw.set_valign(gtk4::Align::Center);
    pw.set_tooltip_text(Some("Set password"));
    let name = u.name.clone();
    pw.connect_clicked(move |b| change_password_dialog(b.upcast_ref(), &name));
    row.add_suffix(&pw);

    // Remove the password (standard users only).
    let nopw = gtk4::Button::from_icon_name("changes-allow-symbolic");
    nopw.add_css_class("flat");
    nopw.set_valign(gtk4::Align::Center);
    if !may_be_passwordless(u.admin) {
        nopw.set_sensitive(false);
        nopw.set_tooltip_text(Some("Administrators need a password"));
    } else if u.password_mode == 2 {
        nopw.set_sensitive(false);
        nopw.set_tooltip_text(Some("This user already has no password"));
    } else {
        nopw.set_tooltip_text(Some("Let this user sign in without a password"));
    }
    let (name, page2, reload2) = (u.name.clone(), page.clone(), reload.clone());
    nopw.connect_clicked(move |_| {
        let d = adw::AlertDialog::new(
            Some(&format!("Let {name} sign in without a password?")),
            Some("Anyone at this computer will be able to sign in as this user and open their files. This is only offered for standard users."),
        );
        d.add_responses(&[("cancel", "Cancel"), ("remove", "Remove password")]);
        d.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        d.set_close_response("cancel");
        let (name, page3, reload3) = (name.clone(), page2.clone(), reload2.clone());
        d.connect_response(None, move |_, r| {
            if r != "remove" {
                return;
            }
            let (name, page4, reload4) = (name.clone(), page3.clone(), reload3.clone());
            in_background(
                move || pkexec_sh(NO_PASSWORD_SCRIPT, &[&name], None),
                move |res| {
                    if let Err(e) = res {
                        message(&page4, "Password not removed", &e);
                    }
                    reload4();
                },
            );
        });
        d.present(Some(&page2));
    });
    row.add_suffix(&nopw);

    let del = gtk4::Button::from_icon_name("user-trash-symbolic");
    del.add_css_class("flat");
    del.set_valign(gtk4::Align::Center);
    del.set_tooltip_text(Some("Remove user"));
    let (name, page2) = (u.name.clone(), page.clone());
    del.connect_clicked(move |_| {
        let d = adw::AlertDialog::new(
            Some(&format!("Remove {name}?")),
            Some("Their account can no longer sign in. Choose whether to also delete their files."),
        );
        d.add_responses(&[("cancel", "Cancel"), ("keep", "Remove, keep files"), ("delete", "Remove and delete files")]);
        d.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        d.set_close_response("cancel");
        let (name, page3, reload) = (name.clone(), page2.clone(), reload.clone());
        d.connect_response(None, move |_, r| {
            if r == "cancel" {
                return;
            }
            let delete_files = r == "delete";
            let (name, page4, reload) = (name.clone(), page3.clone(), reload.clone());
            in_background(
                move || pkexec_sh(if delete_files { "userdel -r -- \"$1\"" } else { "userdel -- \"$1\"" }, &[&name], None),
                move |res| {
                    if let Err(e) = res {
                        message(&page4, "User not removed", &e);
                    }
                    reload();
                },
            );
        });
        d.present(Some(&page2));
    });
    row.add_suffix(&del);
    row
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
            .label("Accounts")
            .halign(gtk4::Align::Start)
            .css_classes(vec!["win11-page-title".to_string()])
            .build(),
    );

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 24);
    root.append(&content);

    // Rebuilds the whole page from AccountsService; used after any change.
    let reload: std::rc::Rc<std::cell::RefCell<Option<std::rc::Rc<dyn Fn()>>>> = Default::default();
    let reload_fn: std::rc::Rc<dyn Fn()> = {
        let (content, root, reload) = (content.clone(), root.clone(), reload.clone());
        std::rc::Rc::new(move || {
            let (content, root, reload) = (content.clone(), root.clone(), reload.clone());
            in_background(load_users, move |res| {
                while let Some(c) = content.first_child() {
                    content.remove(&c);
                }
                let users = match res {
                    Ok(u) => u,
                    Err(e) => {
                        content.append(
                            &adw::StatusPage::builder()
                                .icon_name("dialog-warning-symbolic")
                                .title("Accounts unavailable")
                                .description(format!("The account service didn't respond: {e}"))
                                .build(),
                        );
                        return;
                    }
                };
                let again = reload.borrow().clone().expect("reload set");
                let me_name = std::env::var("USER").unwrap_or_default();
                if let Some(me) = users.iter().find(|u| u.name == me_name) {
                    content.append(&me_group(me, &root));
                    content.append(&signin_group(me, &root));
                    if let Some(d) = crate::backend::desktop_env::other_than_plasma() {
                        content.append(&super::native::sections(d, "Accounts"));
                    }
                }
                let others = adw::PreferencesGroup::new();
                others.set_title("Other users");
                let add = gtk4::Button::with_label("Add user");
                add.set_valign(gtk4::Align::Center);
                let (root2, again2) = (root.clone(), again.clone());
                add.connect_clicked(move |_| add_user_dialog(&root2, again2.clone()));
                let refresh = gtk4::Button::from_icon_name("view-refresh-symbolic");
                refresh.set_valign(gtk4::Align::Center);
                refresh.set_tooltip_text(Some("Reload the list of users"));
                refresh.update_property(&[gtk4::accessible::Property::Label("Reload users")]);
                let again3 = again.clone();
                refresh.connect_clicked(move |_| again3());
                let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
                buttons.append(&refresh);
                buttons.append(&add);
                others.set_header_suffix(Some(&buttons));
                let list: Vec<&User> = users.iter().filter(|u| u.name != me_name).collect();
                if list.is_empty() {
                    let r = adw::ActionRow::new();
                    r.set_title("No other users");
                    others.add(&r);
                }
                for u in list {
                    others.add(&user_row(u, &root, again.clone()));
                }
                content.append(&others);
            });
        })
    };
    *reload.borrow_mut() = Some(reload_fn.clone());
    reload_fn();

    scroll.set_child(Some(&root));
    scroll.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_standard_users_may_be_passwordless() {
        assert!(may_be_passwordless(false));
        assert!(!may_be_passwordless(true));
    }

    #[test]
    fn the_root_scripts_guard_administrators() {
        assert!(NO_PASSWORD_SCRIPT.contains("grep -qx wheel"));
        assert!(NO_PASSWORD_SCRIPT.contains("passwd -d"));
        assert!(NEW_PASSWORDLESS_SCRIPT.contains("useradd") && !NEW_PASSWORDLESS_SCRIPT.contains("wheel"));
    }
}
