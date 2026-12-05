//! KDE Wallet: on/off, whether it unlocked at sign-in, changing its password and starting over.
//!
//! The wallet unlocks by itself when it is on and its password is the sign-in password: PAM (pam_kwallet) hands it
//! to the wallet service, which also creates the wallet on the first sign-in if there is none. Apps such as Claude
//! keep their sign-in there, so it is on unless the person turns it off (the live session is the exception).
//!
//! Off means: the wallet service refuses to start (no "create a wallet" window), and the Chromium-family browsers
//! are told to keep their saved passwords in their own basic store instead of the wallet (`--password-store=basic`
//! in each browser's flags file, which the Arch browser launchers read at start).
//!
//! KDE gives programs no way to hand a wallet a new password: changing it always goes through KDE's own window.

use crate::backend::kconfig;
use crate::backend::worker::block_on;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The wallet PAM unlocks: KDE's local wallet.
const WALLET: &str = "kdewallet";
const SECRETS: &str = "org.freedesktop.secrets";
/// Everything that makes up the wallet on disk.
const WALLET_FILES: [&str; 3] = ["kdewallet.kwl", "kdewallet.salt", "kdewallet_attributes.json"];

const RC: &str = "kwalletrc";
pub const FLAG: &str = "--password-store=basic";
/// Flags files of the browsers Zohara offers (the launchers read `$XDG_CONFIG_HOME/<name>`).
const FLAG_FILES: [&str; 4] = ["brave-origin-flags.conf", "brave-flags.conf", "chromium-flags.conf", "chrome-flags.conf"];

fn config_dir() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"))
}

/// On unless the person turned it off.
pub fn is_enabled() -> bool {
    kconfig::read(RC, &["Wallet"], "Enabled").map(|v| v != "false").unwrap_or(true)
}

/// The text of a flags file with our flag added (`on == false`) or removed (`on == true`). Other lines are kept.
pub fn flags_with(text: &str, wallet_on: bool) -> String {
    let mut lines: Vec<&str> = text.lines().filter(|l| l.trim() != FLAG).collect();
    if !wallet_on {
        lines.push(FLAG);
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn wallet_dir() -> PathBuf {
    std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".local/share")).join("kwalletd")
}

/// There is a wallet to unlock, change or reset.
pub fn exists() -> bool {
    wallet_dir().join(WALLET_FILES[0]).is_file()
}

/// The live USB session: it signs in by itself and nothing in it is kept.
pub fn is_live() -> bool {
    Path::new("/run/archiso").exists()
}

/// Whether SDDM signs somebody in without a password. `texts` in the order SDDM reads them: the last `User=` of an
/// `[Autologin]` section wins.
pub fn autologin_in(texts: &[String]) -> bool {
    let mut user = String::new();
    for text in texts {
        let mut inside = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                inside = line == "[Autologin]";
            } else if inside {
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim() == "User" {
                        user = v.trim().to_string();
                    }
                }
            }
        }
    }
    !user.is_empty()
}

pub fn signs_in_by_itself() -> bool {
    let mut files = Vec::new();
    for dir in ["/usr/lib/sddm/sddm.conf.d", "/etc/sddm.conf.d"] {
        let mut here: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        here.sort();
        files.extend(here);
    }
    files.push(PathBuf::from("/etc/sddm.conf"));
    let texts: Vec<String> = files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).collect();
    autologin_in(&texts)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lock {
    Unlocked,
    Locked,
    /// The wallet service isn't running, or doesn't know the wallet.
    Unknown,
}

/// Asks the running wallet service. Never starts it and never makes it ask for a password.
pub fn lock_state() -> Lock {
    let locked: zbus::Result<Option<bool>> = block_on(async {
        let conn = zbus::Connection::session().await?;
        let bus = zbus::fdo::DBusProxy::new(&conn).await?;
        if !bus.name_has_owner(SECRETS.try_into()?).await? {
            return Ok(None);
        }
        let path = format!("/org/freedesktop/secrets/collection/{WALLET}");
        let props = zbus::fdo::PropertiesProxy::builder(&conn).destination(SECRETS)?.path(path)?.build().await?;
        let v = props.get("org.freedesktop.Secret.Collection".try_into()?, "Locked").await?;
        Ok(Some(bool::try_from(v)?))
    });
    match locked {
        Ok(Some(true)) => Lock::Locked,
        Ok(Some(false)) => Lock::Unlocked,
        _ => Lock::Unknown,
    }
}

/// Opens KDE's own "new wallet password" window (it asks for the current one first if the wallet is locked).
pub fn open_change_password() -> Result<(), String> {
    block_on(async {
        let conn = zbus::Connection::session().await.map_err(|e| e.to_string())?;
        conn.call_method(
            Some("org.kde.kwalletd6"),
            "/modules/kwalletd6",
            Some("org.kde.KWallet"),
            "changePassword",
            &(WALLET, 0i64, "Zohara Settings"),
        )
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
    })
}

/// Moves the wallet's files into a new folder `backup-<stamp>` next to them. Nothing is deleted.
pub fn set_aside(dir: &Path, stamp: &str) -> std::io::Result<PathBuf> {
    if !dir.join(WALLET_FILES[0]).is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "There is no wallet to reset."));
    }
    let mut to = dir.join(format!("backup-{stamp}"));
    let mut n = 1;
    while to.exists() {
        n += 1;
        to = dir.join(format!("backup-{stamp}-{n}"));
    }
    std::fs::create_dir(&to)?;
    let mut moved: Vec<&str> = Vec::new();
    for name in WALLET_FILES {
        if !dir.join(name).exists() {
            continue;
        }
        if let Err(e) = std::fs::rename(dir.join(name), to.join(name)) {
            // All or nothing: put back what already moved.
            for m in moved {
                let _ = std::fs::rename(to.join(m), dir.join(m));
            }
            return Err(e);
        }
        moved.push(name);
    }
    Ok(to)
}

fn running(name: &str) -> bool {
    Command::new("pgrep").args(["-x", "-u", &uid(), name]).output().map(|o| o.status.success()).unwrap_or(false)
}

fn uid() -> String {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid().to_string()).unwrap_or_default()
}

/// Stops the wallet services, so that nothing writes the old wallet back while it is being moved.
fn stop_services() -> bool {
    for name in ["kwalletd6", "ksecretd"] {
        let _ = Command::new("pkill").args(["-x", "-u", &uid(), name]).status();
    }
    for _ in 0..50 {
        if !running("kwalletd6") && !running("ksecretd") {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// "I forgot the wallet password": the old wallet is set aside, and the next sign-in with a password creates a new,
/// empty one with that password. Returns the folder the old one is in.
pub fn reset() -> Result<PathBuf, String> {
    if !stop_services() {
        return Err("The wallet service did not stop, so nothing was changed.".into());
    }
    let stamp = Command::new("date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or("Could not read the date.")?;
    let to = set_aside(&wallet_dir(), &stamp).map_err(|e| e.to_string())?;
    set_reminder(true);
    Ok(to)
}

fn quiet_flag() -> PathBuf {
    config_dir().join("zohara/wallet-no-reminder")
}

/// Whether to say at sign-in that the wallet stayed locked. Off for somebody who keeps a different password on purpose.
pub fn set_reminder(on: bool) {
    let p = quiet_flag();
    if on {
        let _ = std::fs::remove_file(p);
    } else {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
        let _ = std::fs::write(p, "quiet\n");
    }
}

fn reminder_wanted() -> bool {
    !quiet_flag().exists()
}

/// Autostart: the wallet is on by default. Only the live session switches it off, because it signs in without a
/// password and would show a "create a wallet" window.
pub fn apply_default() -> i32 {
    if is_live() && !exists() {
        set_enabled(false);
    }
    0
}

/// Whether a still-locked wallet means something is wrong after this sign-in.
pub fn worth_checking(enabled: bool, wallet: bool, live: bool, autologin: bool, wanted: bool) -> bool {
    enabled && wallet && !live && !autologin && wanted
}

/// Autostart: after a sign-in with a password, a wallet that is still locked has another password. Say so once,
/// with a button that leads to the fix.
pub fn check_after_sign_in() -> i32 {
    if !worth_checking(is_enabled(), exists(), is_live(), signs_in_by_itself(), reminder_wanted()) {
        return 0;
    }
    // PAM hands over the password early in the session; give it time before judging.
    for _ in 0..15 {
        std::thread::sleep(Duration::from_secs(2));
        if lock_state() == Lock::Unlocked {
            return 0;
        }
    }
    if lock_state() != Lock::Locked {
        return 0;
    }
    let out = Command::new("notify-send")
        .args(["-a", "Zohara Settings", "-i", "dialog-password", "--action=fix=Fix", "--action=quiet=Don't remind me", "--wait", "-u", "critical"])
        .args(["KDE Wallet did not unlock", "Its password may differ from your sign-in password, so apps can ask you to sign in again."])
        .output();
    if let Ok(o) = out {
        match String::from_utf8_lossy(&o.stdout).trim() {
            "fix" => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = Command::new(exe).args(["--page", "Privacy & security"]).spawn().and_then(|mut c| c.wait());
                }
            }
            "quiet" => set_reminder(false),
            _ => {}
        }
    }
    0
}

pub fn set_enabled(on: bool) -> bool {
    kconfig::write_typed(RC, &["Wallet"], "Enabled", "bool", if on { "true" } else { "false" });
    if !on {
        // First-run window off too, and stop a wallet service that is already running.
        kconfig::write_typed(RC, &["Wallet"], "First Use", "bool", "false");
        let _ = Command::new("kquitapp6").arg("kwalletd6").status();
    }
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    for name in FLAG_FILES {
        let path = dir.join(name);
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        // Leave browsers that were never set up alone when the wallet is being switched back on.
        if on && !path.exists() {
            continue;
        }
        let new = flags_with(&old, on);
        if new.is_empty() {
            let _ = std::fs::remove_file(&path);
        } else if std::fs::write(&path, new).is_err() {
            return false;
        }
    }
    is_enabled() == on
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_sign_in_is_the_last_user_named() {
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!autologin_in(&t(&["[Autologin]\nSession=plasma\n"])));
        assert!(autologin_in(&t(&["[Autologin]\nUser=a\n"])));
        assert!(!autologin_in(&t(&["[Autologin]\nUser=a\n", "[Autologin]\nUser=\n"])));
        assert!(autologin_in(&t(&["[Autologin]\nUser=a\n", "[Theme]\nUser=\n"])));
        assert!(!autologin_in(&t(&["[Users]\nUser=a\n"])));
    }

    #[test]
    fn only_a_password_sign_in_to_an_installed_system_is_checked() {
        assert!(worth_checking(true, true, false, false, true));
        assert!(!worth_checking(false, true, false, false, true));
        assert!(!worth_checking(true, false, false, false, true));
        assert!(!worth_checking(true, true, true, false, true));
        assert!(!worth_checking(true, true, false, true, true));
        assert!(!worth_checking(true, true, false, false, false));
    }

    #[test]
    fn reset_moves_the_wallet_aside_and_deletes_nothing() {
        let d = std::env::temp_dir().join(format!("zwallet-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(set_aside(&d, "x").is_err());
        for n in WALLET_FILES {
            std::fs::write(d.join(n), n).unwrap();
        }
        std::fs::write(d.join("other.kwl"), "o").unwrap();
        let to = set_aside(&d, "x").unwrap();
        for n in WALLET_FILES {
            assert!(!d.join(n).exists());
            assert_eq!(std::fs::read_to_string(to.join(n)).unwrap(), n);
        }
        assert!(d.join("other.kwl").exists());
        // A second reset with the same time keeps the first backup.
        std::fs::write(d.join(WALLET_FILES[0]), "new").unwrap();
        let second = set_aside(&d, "x").unwrap();
        assert_ne!(to, second);
        assert_eq!(std::fs::read_to_string(to.join(WALLET_FILES[0])).unwrap(), WALLET_FILES[0]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Reads this computer's wallet state: `cargo test wallet::tests::check_here -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn check_here() {
        println!("exists={} enabled={} live={} autologin={} lock={:?}", exists(), is_enabled(), is_live(), signs_in_by_itself(), lock_state());
    }

    #[test]
    fn flag_is_added_once_and_removed_cleanly() {
        assert_eq!(flags_with("", false), "--password-store=basic\n");
        assert_eq!(flags_with("--password-store=basic\n", false), "--password-store=basic\n");
        assert_eq!(flags_with("--ozone-platform=wayland\n", false), "--ozone-platform=wayland\n--password-store=basic\n");
        assert_eq!(flags_with("--ozone-platform=wayland\n--password-store=basic\n", true), "--ozone-platform=wayland\n");
        assert_eq!(flags_with("--password-store=basic\n", true), "");
        assert_eq!(flags_with("", true), "");
    }
}
