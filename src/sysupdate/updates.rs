//! The system update engine behind Settings' "Zohara Update" page.
//!
//! This is the operating system's updates: everything that comes from pacman (the system, Zohara's own packages, and
//! the apps that were installed from the Arch repositories). Apps from Flathub are updated in Zohara Store, which has
//! its own, separate engine; the two programs share no code and can be used one without the other.
//!
//! Every action is a click:
//!
//! - Available updates are found with a private copy of the package databases, so looking for updates never touches
//!   the system (`check_pacman_pinned`).
//! - System packages are updated together: on Arch, updating a few of them and not the rest can leave libraries out of
//!   step and break programs. Zohara's own packages can be updated one at a time.
//!
//! Going back: pacman keeps every package it installed in `/var/cache/pacman/pkg`, so an older version is one
//! `pacman -U` away, and `/var/log/pacman.log` says exactly what the last update changed, which is what "Undo the last
//! update" reverses. Restore points (snapshots) bring back the whole system.

use super::manifest;
use super::ownership;
use super::x11_gate::{self, Gate};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

/// Updates and undo queue behind each other here (pacman allows one change at a time; a second would fail on its lock).
static PACKAGE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const CACHE_DIR: &str = "/var/cache/pacman/pkg";
const PACMAN_LOG: &str = "/var/log/pacman.log";

// ── What's available ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct PkgUpdate {
    pub name: String,
    pub old: String,
    pub new: String,
}

impl PkgUpdate {
    pub fn is_zohara(&self) -> bool {
        self.name.starts_with("zohara-")
    }
}

#[derive(Debug, Default, Clone)]
pub struct UpdateSet {
    /// Zohara's own packages: can be updated one at a time.
    pub zohara: Vec<PkgUpdate>,
    /// Everything else from pacman that this page installs: updated together.
    pub system: Vec<PkgUpdate>,
    /// Of `system`: the person's own apps from the official repositories. Counted on the page, not listed.
    pub apps_along: HashSet<String>,
    /// Of `system`: Store apps that have to be updated too, or the system update could not be installed.
    pub forced: Vec<String>,
    /// Store apps with a newer version that the system update leaves alone.
    pub left_to_store: Vec<String>,
    /// Sources that couldn't be checked (offline, tool missing).
    pub errors: Vec<String>,
    /// Programs Zohara recommends that this computer doesn't have yet (not counted as updates).
    pub recommended: super::recommended::Offer,
    /// What has to be said (or done) about Plasma's X11 session before updating.
    pub plasma_x11: Gate,
}

impl UpdateSet {
    pub fn total(&self) -> usize {
        self.zohara.len() + self.system.len()
    }

    /// Whether installing all of `system` needs a restart to take effect.
    pub fn system_needs_restart(&self) -> bool {
        needs_restart(&self.system)
    }
}

pub fn needs_restart(pkgs: &[PkgUpdate]) -> bool {
    pkgs.iter().any(|p| {
        let n = p.name.as_str();
        n == "linux"
            || n == "systemd"
            || n.starts_with("nvidia")
            || ["-zen", "-lts", "-hardened", "-rt"].iter().any(|s| n.starts_with("linux") && n.ends_with(s) && !n.contains("headers") && !n.contains("docs"))
    })
}

/// `checkupdates` output: `name old -> new`, one per line.
pub fn parse_checkupdates(text: &str) -> Vec<PkgUpdate> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (name, old, arrow, new) = (f.next()?, f.next()?, f.next()?, f.next()?);
            (arrow == "->").then(|| PkgUpdate { name: name.into(), old: old.into(), new: new.into() })
        })
        .collect()
}

/// Checks against the approved date instead of live Arch: `checkupdates`
/// reads the system's mirrorlist, so this repeats what it does with a
/// pacman.conf whose mirrorlist is the pinned one (nothing on the system is touched).
/// The updates on offer, and whether installing them takes Plasma's X11 session away from this computer.
#[derive(Default)]
struct Found {
    updates: Vec<PkgUpdate>,
    removes_plasma_x11: bool,
    apps_along: HashSet<String>,
    forced: Vec<String>,
    left_to_store: Vec<String>,
}

fn check_pacman_pinned() -> Result<Found, String> {
    let signed = manifest::fetch_verified()?;
    let m = &signed.manifest;
    let decision = manifest::decide(manifest::current_pinned_date().as_deref(), m, env!("CARGO_PKG_VERSION"))?;
    // Already on the approved date: the archive snapshot for that day never changes, so the databases this computer already
    // synced for it are reused (nothing is downloaded from the Archive). They must still
    // be CHECKED: a failed update leaves the mirror moved to the new date but the packages old, and skipping the archive
    // repositories then reported "nothing to update" for exactly the update that had just failed.
    let up_to_date = decision == manifest::Decision::UpToDate;

    let dir = std::env::temp_dir().join(format!("zohara-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("db")).map_err(|e| format!("Couldn't prepare the update check ({e})"))?;
    let result = (|| {
        let list = dir.join("mirrorlist");
        let conf = dir.join("pacman.conf");
        let system_conf = std::fs::read_to_string("/etc/pacman.conf").map_err(|e| format!("Couldn't read pacman.conf ({e})"))?;
        // Up to date: the archive repositories are read from the databases this computer already synced for that day (a file
        // server, so nothing is downloaded from the Archive). Otherwise: from the approved day's mirror.
        let list_text = if up_to_date { "Server = file:///var/lib/pacman/sync\n".to_string() } else { manifest::mirrorlist(m) };
        std::fs::write(&list, list_text).map_err(|e| e.to_string())?;
        let check_conf = manifest::conf_with_mirrorlist(&system_conf, &list.to_string_lossy());
        std::fs::write(&conf, check_conf).map_err(|e| e.to_string())?;
        // Same trick as checkupdates: a private copy of the databases that
        // shares the installed-package list. The sync only downloads into that
        // private folder, so pacman's download sandbox is switched off: under
        // fakeroot it can't apply Landlock or switch to the `alpm` user, and
        // the check failed on real installs ("Landlock ruleset could not be applied").
        std::os::unix::fs::symlink("/var/lib/pacman/local", dir.join("db/local")).map_err(|e| e.to_string())?;
        let (conf, db) = (conf.to_string_lossy().into_owned(), dir.join("db").to_string_lossy().into_owned());
        let sync = Command::new("fakeroot")
            .args(["--", "pacman", "--disable-sandbox", "--config", &conf, "--dbpath", &db, "--logfile", "/dev/null", "-Sy"])
            .output()
            .map_err(|_| "Checking for system updates needs fakeroot, which isn't installed".to_string())?;
        if !sync.status.success() {
            // Say what pacman said, so "are you online?" is not a guess.
            let said = String::from_utf8_lossy(&sync.stderr);
            let last = said.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            return Err(if last.is_empty() {
                "Couldn't check for system updates. Are you online?".to_string()
            } else {
                format!("Couldn't check for system updates ({}).", last.chars().take(200).collect::<String>())
            });
        }
        let mut q = Command::new("pacman");
        q.args(["--config", &conf, "--dbpath", &db, "-Qu"]);
        if !m.held_packages.is_empty() {
            q.args(["--ignore", &m.held_packages.join(",")]);
        }
        let o = q.output().map_err(|e| e.to_string())?;
        // The same test the root script uses: the new day's repositories no longer have it, and it matters here (installed,
        // or somebody is still signed in to it).
        let has = |op: &str| Command::new("pacman").args(["--config", &conf, "--dbpath", &db, op, "kwin-x11"]).output().map(|o| o.status.success());
        let gone = !has("-Si").map_err(|e| e.to_string())?;
        let removes_plasma_x11 = gone && (has("-Qq").map_err(|e| e.to_string())? || x11_gate::in_use_under(Path::new("/proc")));
        // -Qu exits 1 when there is nothing to update.
        let mut updates = parse_checkupdates(&String::from_utf8_lossy(&o.stdout));
        updates.retain(|u| !m.held_packages.contains(&u.name));
        let db_args = ["--config", conf.as_str(), "--dbpath", db.as_str()];
        let facts = ownership::facts(&db_args);
        let wanted: Vec<String> = updates.iter().filter(|u| facts.stores(&u.name)).map(|u| u.name.clone()).collect();
        let (left_to_store, forced) = ownership::settle(wanted, |apps| {
            let ignore: Vec<&str> = m.held_packages.iter().chain(apps).map(String::as_str).collect();
            let o = Command::new("pacman")
                .args(db_args)
                .args(["-Su", "--print", "--noconfirm", "--ignore", &ignore.join(",")])
                .env("LC_ALL", "C")
                .output()
                .map_err(|e| e.to_string())?;
            if o.status.success() {
                Ok(())
            } else {
                Err(format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
            }
        });
        updates.retain(|u| !left_to_store.contains(&u.name));
        let theirs: Vec<String> = updates.iter().filter(|u| facts.moves_with_system(&u.name)).map(|u| u.name.clone()).collect();
        let apps_along = ownership::with_launcher(&theirs);
        Ok(Found { updates, removes_plasma_x11, apps_along, forced, left_to_store })
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn check_pacman() -> Result<Found, String> {
    if manifest::enabled() {
        return check_pacman_pinned();
    }
    let o = Command::new("checkupdates").output().map_err(|_| "Checking for system updates needs pacman-contrib, which isn't installed".to_string())?;
    match o.status.code() {
        Some(0) => Ok(Found { updates: parse_checkupdates(&String::from_utf8_lossy(&o.stdout)), ..Default::default() }),
        Some(2) => Ok(Found::default()),
        _ => {
            let e = String::from_utf8_lossy(&o.stderr);
            let last = e.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error");
            Err(format!("Couldn't check for system updates ({last}). Are you online?"))
        }
    }
}

/// Looks for updates everywhere. Slow (network); call off the UI thread.
pub fn check_all() -> UpdateSet {
    let mut set = UpdateSet::default();
    let mut removes = false;
    match check_pacman() {
        Ok(found) => {
            let (zohara, system): (Vec<_>, Vec<_>) = found.updates.into_iter().partition(PkgUpdate::is_zohara);
            removes = found.removes_plasma_x11 && !system.is_empty();
            set.zohara = zohara;
            set.system = system;
            set.apps_along = found.apps_along;
            set.forced = found.forced;
            set.left_to_store = found.left_to_store;
        }
        Err(e) => set.errors.push(e),
    }
    set.plasma_x11 = x11_gate::current(removes);
    set.recommended = super::recommended::check();
    set
}

// ── Running things, with live output ───────────────────────────────────────

fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() < 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._+-".contains(&b))
}

/// Runs `cmd`, sending each output line to `tx`. pkexec's "dismissed" codes
/// become a friendly message.
pub fn run_logged(mut cmd: Command, tx: &Sender<String>) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("{e}"))?;
    let stderr = child.stderr.take();
    let tx2 = tx.clone();
    let err_thread = std::thread::spawn(move || {
        if let Some(e) = stderr {
            for l in BufReader::new(e).lines().map_while(Result::ok) {
                let _ = tx2.send(l);
            }
        }
    });
    if let Some(out) = child.stdout.take() {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send(l);
        }
    }
    let _ = err_thread.join();
    let status = child.wait().map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err("The password prompt was cancelled, so nothing was changed.".into()),
        Some(X11_IN_USE | X11_NOT_AGREED) => Err("Nothing was updated. The details above say why.".into()),
        _ => Err("It didn't finish. The details above say why.".into()),
    }
}

fn pkexec(args: &[&str]) -> Command {
    let mut c = Command::new("pkexec");
    c.args(args);
    c
}

/// What runs as root for a pinned system update. Arguments: Settings' program, the signed list, its signature, `yes` when the
/// person agreed to lose Plasma (X11), then the arguments of the upgrade.
///
/// It re-verifies and moves the date, refreshes the keyring, deals with Plasma's X11 session if the new day's repositories no
/// longer have it (Plasma 6.8 removed `kwin-x11` and `plasma-x11-session`; pacman would stop on them), then upgrades.
///
/// - Nothing changes under someone who is signed in to Plasma (X11) (exit `X11_IN_USE`; looked at again just before the
///   removal, because the download is long), and the session is not removed from a computer that offers it unless the person
///   was told (exit `X11_NOT_AGREED`).
/// - The X11 packages are removed only when a copy of each is in the cache, and only after every package of the new day has
///   been downloaded (resolved against a private copy of the package database without them), so a failed download costs
///   nobody their session. pacman's lock is held meanwhile, so nothing else can install new-day packages on the old system.
/// - Whenever it stops without having changed the installed packages, the old day's mirror list and package lists are put
///   back from a copy (no network needed), and removed X11 packages are reinstalled. A half-moved computer would let a later
///   install pull the new day's packages onto the old system.
/// - Whenever Plasma (X11) is not on the sign-in screen at the end, sign-in settings that name it move to Plasma (Wayland).
/// - A closed output pipe (Settings closed or crashed) does not kill the upgrade.
const PINNED_ROOT_SCRIPT: &str = r#"store="$1"; m="$2"; s="$3"; agreed="$4"; shift 4
list=/etc/pacman.d/mirrorlist
db=/var/lib/pacman
cache=/var/cache/pacman/pkg
session=/usr/share/xsessions/plasmax11.desktop
trap '' PIPE
x11="$(pacman -Qq plasma-x11-session kwin-x11 2>/dev/null)"
# a freshly installed system has no package lists yet (without them Plasma (X11) could not be put back). They are only
# fetched from a mirror list that names an approved day: lists of live Arch would be newer than the day pinned next.
mkdir -p "$db/sync" || exit 1
if [ -n "$x11" ] && [ ! -f "$db/sync/core.db" ] && grep -q '^# zohara-approved-date:' "$list"; then pacman -Sy --noconfirm --disable-download-timeout || echo 'The package lists could not be fetched yet.'; fi
work="$(mktemp -d)" || exit 1
mkdir "$work/old" "$work/new" && cp -a "$list" "$work/old/mirrorlist" && cp -a "$db/sync" "$work/old/sync" || { rm -rf "$work"; exit 1; }
base=; gone=; copies=; removed=; locked=
in_use() { pgrep -x kwin_x11 >/dev/null 2>&1 || pgrep -x startplasma-x11 >/dev/null 2>&1; }
waits() {
  echo 'Plasma (X11) is in use and this update removes it. Sign out, choose Plasma (Wayland), Cinnamon or Xfce on the sign-in screen, then update again.'
  exit 3
}
finish() {
  code=$?
  trap - EXIT
  [ -n "$locked" ] && rm -f "$db/db.lck"
  if [ "$code" != 0 ] && { [ -z "$base" ] || [ "$(pacman -Q)" = "$base" ]; }; then
    # lists that were not there before belong to the new day
    for f in "$db/sync"/*; do [ ! -f "$f" ] || [ -e "$work/old/sync/${f##*/}" ] || rm -f "$f"; done
    cat "$work/old/mirrorlist" > "$list" && cp -a "$work/old/sync/." "$db/sync/" && echo 'Nothing was updated: this computer stays on its previous day.'
    if [ -n "$removed" ]; then
      [ -z "$copies" ] || pacman -U --noconfirm $copies
      pacman -Qq $gone >/dev/null 2>&1 || pacman -S --noconfirm --needed $gone
      if pacman -Qq $gone >/dev/null 2>&1; then echo 'Plasma (X11) was put back.'; else echo 'Plasma (X11) could not be put back. Choose Plasma (Wayland) on the sign-in screen.'; fi
    fi
  fi
  [ -f "$session" ] || "$store" --leave-plasma-x11 || echo 'Check the sign-in screen: choose Plasma (Wayland) there.'
  rm -rf "$work"
  exit "$code"
}
trap finish EXIT
trap 'exit 130' HUP INT TERM
# a spare copy of Plasma (X11), fetched while the mirror list still names the day it came from
if [ -n "$x11" ]; then pacman -Sw --noconfirm --disable-download-timeout $x11 || echo 'A spare copy of Plasma (X11) could not be downloaded.'; fi
"$store" --pin-date "$m" "$s" && pacman -Sy --noconfirm --needed archlinux-keyring || exit 1
base="$(pacman -Q)"
if ! pacman -Si kwin-x11 >/dev/null 2>&1; then
  in_use && waits
  gone="$(pacman -Qq plasma-x11-session kwin-x11 2>/dev/null)"
  if [ -n "$gone" ]; then
    if [ -f "$session" ] && [ "$agreed" != yes ]; then
      echo 'This update removes Plasma (X11). Check for updates again, read what it says, then update.'; exit 4
    fi
    (set -C; : > "$db/db.lck") 2>/dev/null || { echo 'Another program is installing packages. Try again when it has finished.'; exit 1; }
    locked=yes
    cp -a "$db/local" "$db/sync" "$work/new/" || exit 1
    for p in $gone; do
      v="$(pacman -Q "$p" | cut -d' ' -f2)"
      for f in "$cache/$p-$v"-*.pkg.tar.zst "$cache/$p-$v"-*.pkg.tar.xz; do [ -f "$f" ] && break; done
      # without a copy the update still goes on: refusing would keep this computer on the old day for ever
      if [ -f "$f" ]; then copies="$copies $f"; else echo "No spare copy of $p is saved here."; fi
      rm -rf "$work/new/local/$p-$v"
    done
    echo 'Downloading the update before anything is removed...'
    pacman "$@" -w --dbpath "$work/new" || exit 1
    in_use && waits
    rm -f "$db/db.lck"; locked=
    echo 'Plasma no longer has an X11 session here: removing it. Settings > Display > X11 support adds another X11 desktop.'
    pacman -Rn --noconfirm $gone || exit 1
    removed=yes
  fi
fi
base="$(pacman -Q)"
pacman "$@" || exit $?
exit 0
"#;

/// Exit code of the script when the update waited because Plasma (X11) is in use.
const X11_IN_USE: i32 = 3;
/// Exit code of the script when the update removes Plasma (X11) and the person had not been asked.
const X11_NOT_AGREED: i32 = 4;

/// The arguments of the full upgrade. `--disable-download-timeout`: archive.archlinux.org is often slow, and pacman's default
/// gives up on any file that moves under 1 byte per second for 10 seconds ("Operation too slow"), which failed whole updates of
/// 400+ packages with nothing installed. A slow download just takes longer instead.
fn upgrade_args(held: &str) -> Vec<String> {
    let mut a: Vec<String> = vec!["-Su".into(), "--noconfirm".into(), "--disable-download-timeout".into()];
    if !held.is_empty() {
        a.extend(["--ignore".to_string(), held.to_string()]);
    }
    a
}

/// The system update on an approved-date system, as one administrator prompt:
/// verify the signed manifest and move the mirror to its date, refresh the
/// keyring (so new packages verify), then a full upgrade. pacman's own hooks
/// (snap-pac) save a restore point before and after.
fn apply_system_pinned(x11_agreed: bool, left_to_store: &[String], tx: &Sender<String>) -> Result<(), String> {
    let _ = tx.send("Checking that this update was approved…".into());
    let signed = manifest::fetch_verified()?;
    manifest::decide(manifest::current_pinned_date().as_deref(), &signed.manifest, env!("CARGO_PKG_VERSION"))?;

    // Store apps stay as they are: the Store updates them.
    let held = signed.manifest.held_packages.iter().chain(left_to_store).map(String::as_str).collect::<Vec<_>>().join(",");
    let upgrade = upgrade_args(&held);
    let upgrade: Vec<&str> = upgrade.iter().map(String::as_str).collect();
    // The date is pinned by the time these run, so the refresh is safe; the
    // check still guards against anyone editing the arguments unsafely later.
    if !manifest::sync_args_safe(&["-Sy", "--noconfirm", "--needed", "archlinux-keyring"], true) || !manifest::sync_args_safe(&upgrade, true) {
        return Err("Refused: an update step wasn't safe.".into());
    }

    let dir = std::env::temp_dir().join(format!("zohara-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| format!("Couldn't prepare the update ({e})"))?;
    }
    let (m_path, s_path) = (dir.join("manifest.json"), dir.join("manifest.json.minisig"));
    let run = (|| {
        std::fs::write(&m_path, &signed.body).map_err(|e| e.to_string())?;
        std::fs::write(&s_path, &signed.sig).map_err(|e| e.to_string())?;
        let script = PINNED_ROOT_SCRIPT;
        let mut c = pkexec(&["sh", "-c", script, "sh", "/usr/bin/zohara-settings", &m_path.to_string_lossy(), &s_path.to_string_lossy()]);
        c.arg(if x11_agreed { "yes" } else { "no" });
        c.args(&upgrade);
        run_logged(c, tx)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    run
}

/// Installs what was chosen. `system` updates all of pacman's packages
/// (Zohara's included); otherwise only the named Zohara packages are updated.
/// `x11_agreed`: the person was told that this update removes Plasma (X11) and chose to go on.
pub fn apply(system: bool, system_pending: bool, zohara: &[String], x11_agreed: bool, left_to_store: &[String], tx: &Sender<String>) -> Result<(), String> {
    // Queue behind any update or undo already running here (pacman
    // allows one at a time; a second would fail on its database lock).
    let _guard = PACKAGE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if zohara.iter().chain(left_to_store).any(|n| !safe_name(n)) {
        return Err("A package name looked wrong, so nothing was changed.".into());
    }
    let mut failures: Vec<String> = Vec::new();

    if system {
        let _ = tx.send("Updating the system…".into());
        let done = if manifest::enabled() { apply_system_pinned(x11_agreed, left_to_store, tx) } else { run_logged(pkexec(&["pacman", "-Syu", "--noconfirm", "--disable-download-timeout"]), tx) };
        match done {
            Ok(()) => mark_post_update(),
            Err(e) => failures.push(e),
        }
    } else if !zohara.is_empty() {
        // Zohara's apps are built for the approved system date. While the
        // system is behind it, they are updated together with it.
        if manifest::enabled() && system_pending {
            return Err("Update the system together with Zohara's apps: they're built for the newest approved system.".into());
        }
        let _ = tx.send(format!("Updating {}…", zohara.join(", ")));
        // On the approved date `-Sy` changes nothing in the official
        // repositories, it only finds the new Zohara packages. This must be
        // "actually pinned right now", nothing weaker: earlier this also
        // accepted "pinning isn't enabled at all" as safe, which is backwards
        // — an unpinned system (pinning off, or on but not yet applied)
        // tracks live repositories, where `-Sy` without `-u` is exactly the
        // partial-upgrade risk sync_args_safe exists to catch.
        let pinned = manifest::current_pinned_date().is_some();
        if !manifest::sync_args_safe(&["-Sy", "--noconfirm"], pinned) {
            return Err("Refused: refreshing the package lists without a full upgrade could break the system.".into());
        }
        let mut c = pkexec(&["sh", "-c", "pacman -Sy --noconfirm && exec pacman -S --noconfirm --needed \"$@\"", "sh"]);
        c.args(zohara);
        if let Err(e) = run_logged(c, tx) {
            failures.push(e);
        }
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// Whether a newer kernel (or other core piece) is installed than the one running.
pub fn restart_pending() -> bool {
    let release = Command::new("uname").arg("-r").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    !release.is_empty() && !Path::new("/usr/lib/modules").join(&release).exists()
}

// ── Going back ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Cached {
    pub name: String,
    /// `pkgver-pkgrel`, like pacman prints it.
    pub version: String,
    pub path: PathBuf,
}

/// `foo-bar-1.2.3-1-x86_64.pkg.tar.zst` -> (`foo-bar`, `1.2.3-1`).
pub fn parse_cache_filename(file: &str) -> Option<(String, String)> {
    let stem = [".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz", ".pkg.tar"].iter().find_map(|s| file.strip_suffix(s))?;
    let mut parts = stem.rsplitn(3, '-');
    let _arch = parts.next()?;
    let rel = parts.next()?;
    let rest = parts.next()?;
    let (name, ver) = rest.rsplit_once('-')?;
    Some((name.into(), format!("{ver}-{rel}")))
}

pub fn vercmp(a: &str, b: &str) -> Ordering {
    let o = Command::new("vercmp").args([a, b]).output();
    match o.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).as_deref() {
        Some("-1") => Ordering::Less,
        Some("1") => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

pub fn installed_version(pkg: &str) -> Option<String> {
    let o = Command::new("pacman").args(["-Q", pkg]).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).split_whitespace().nth(1).map(str::to_string)).flatten()
}

/// Older copies of `pkg` still in pacman's cache, newest first.
pub fn older_versions(pkg: &str) -> Vec<Cached> {
    let Some(current) = installed_version(pkg) else { return Vec::new() };
    let mut found: Vec<Cached> = std::fs::read_dir(CACHE_DIR)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let (name, version) = parse_cache_filename(&file)?;
            (name == pkg && vercmp(&version, &current) == Ordering::Less).then(|| Cached { name, version, path: e.path() })
        })
        .collect();
    found.sort_by(|a, b| vercmp(&b.version, &a.version));
    found.dedup_by(|a, b| a.version == b.version);
    found
}

/// Installs the given cached package files (an older version).
pub fn downgrade(files: &[PathBuf], tx: &Sender<String>) -> Result<(), String> {
    let _guard = PACKAGE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if files.is_empty() {
        return Err("Nothing to go back to.".into());
    }
    let _ = tx.send("Going back to the earlier version…".into());
    let mut c = pkexec(&["pacman", "-U", "--noconfirm"]);
    c.args(files);
    run_logged(c, tx)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Upgrade {
    pub name: String,
    pub old: String,
    pub new: String,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Transaction {
    pub when: String,
    pub upgraded: Vec<Upgrade>,
    pub downgraded: usize,
}

/// Groups `/var/log/pacman.log` into transactions.
pub fn parse_pacman_log(text: &str) -> Vec<Transaction> {
    let mut out = Vec::new();
    let mut cur: Option<Transaction> = None;
    for line in text.lines() {
        let Some((stamp, rest)) = line.strip_prefix('[').and_then(|l| l.split_once("] ")) else { continue };
        if let Some(what) = rest.strip_prefix("[ALPM] ") {
            if what == "transaction started" {
                cur = Some(Transaction { when: stamp.replace('T', " ").chars().take(16).collect(), ..Default::default() });
            } else if what == "transaction completed" {
                if let Some(t) = cur.take() {
                    out.push(t);
                }
            } else if let Some(t) = cur.as_mut() {
                if let Some(u) = what.strip_prefix("upgraded ") {
                    // name (old -> new)
                    if let Some((name, ver)) = u.split_once(" (") {
                        if let Some((old, new)) = ver.trim_end_matches(')').split_once(" -> ") {
                            t.upgraded.push(Upgrade { name: name.into(), old: old.into(), new: new.into() });
                        }
                    }
                } else if what.starts_with("downgraded ") {
                    t.downgraded += 1;
                }
            }
        }
    }
    out
}

/// The newest update that hasn't been undone, if any.
pub fn last_update() -> Option<Transaction> {
    let text = std::fs::read_to_string(PACMAN_LOG).ok()?;
    let all = parse_pacman_log(&text);
    // The Store's own app updates are not "the last update" of this page.
    let facts = ownership::facts(&[]);
    let idx = all.iter().rposition(|t| t.upgraded.iter().any(|u| !facts.stores(&u.name)))?;
    // Something was downgraded after it: it was already undone.
    if all[idx + 1..].iter().any(|t| t.downgraded > 0) {
        return None;
    }
    Some(all[idx].clone())
}

/// Cached files for the versions an update replaced, and names that are missing.
pub fn files_to_undo(t: &Transaction) -> (Vec<PathBuf>, Vec<String>) {
    let mut files = Vec::new();
    let mut missing = Vec::new();
    for u in &t.upgraded {
        let hit = std::fs::read_dir(CACHE_DIR).into_iter().flatten().flatten().find(|e| {
            parse_cache_filename(&e.file_name().to_string_lossy()).map(|(n, v)| n == u.name && v == u.old).unwrap_or(false)
        });
        match hit {
            Some(e) => files.push(e.path()),
            None => missing.push(format!("{} {}", u.name, u.old)),
        }
    }
    (files, missing)
}


// ── System snapshots (Btrfs restore points) ────────────────────────────────

/// What `zohara-snapshots status` reports.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapStatus {
    /// The system is on Btrfs.
    pub supported: bool,
    /// The snapshot area is mounted and snapper is configured.
    pub configured: bool,
    /// A snapshot is taken around every package change.
    pub auto: bool,
    pub limit: u32,
}

pub fn parse_snap_status(text: &str) -> SnapStatus {
    let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    SnapStatus {
        supported: v["supported"].as_bool().unwrap_or(false),
        configured: v["configured"].as_bool().unwrap_or(false),
        auto: v["auto"].as_bool().unwrap_or(true),
        limit: v["limit"].as_u64().unwrap_or(10) as u32,
    }
}

pub fn snapshot_status() -> SnapStatus {
    let out = Command::new("zohara-snapshots").arg("status").output();
    match out {
        Ok(o) => parse_snap_status(&String::from_utf8_lossy(&o.stdout)),
        Err(_) => SnapStatus { supported: false, configured: false, auto: false, limit: 10 },
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub number: u32,
    /// `single`, `pre` (before a change) or `post` (after it).
    pub kind: String,
    pub date: String,
    pub description: String,
}

impl Snapshot {
    /// A name a person can read: "Before: pacman -Syu".
    pub fn title(&self) -> String {
        let d = self.description.trim();
        match self.kind.as_str() {
            "pre" => format!("Before: {}", if d.is_empty() { "a change" } else { d }),
            "post" => format!("After: {}", if d.is_empty() { "a change" } else { d }),
            _ => if d.is_empty() { format!("Restore point {}", self.number) } else { d.to_string() },
        }
    }
}

fn json_u32(v: &serde_json::Value) -> Option<u32> {
    v.as_u64().map(|n| n as u32).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// `snapper --jsonout list`: an object whose value is the array of snapshots.
/// Snapshot 0 is the running system and is left out. Newest first.
pub fn parse_snapshots(text: &str) -> Vec<Snapshot> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    let arr = match &v {
        serde_json::Value::Array(a) => Some(a),
        serde_json::Value::Object(o) => o.values().find_map(|x| x.as_array()),
        _ => None,
    };
    let mut out: Vec<Snapshot> = arr
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let number = json_u32(&s["number"])?;
            (number > 0).then(|| Snapshot {
                number,
                kind: s["type"].as_str().unwrap_or("single").to_string(),
                date: s["date"].as_str().unwrap_or("").to_string(),
                description: s["description"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.number.cmp(&a.number));
    out
}

const SNAP_COLUMNS: &str = "number,type,pre-number,date,description,cleanup";

/// Lists snapshots. Without `admin` this is silent (works for administrators);
/// with it, asks for the password.
pub fn list_snapshots(admin: bool) -> Result<Vec<Snapshot>, String> {
    let out = if admin {
        Command::new("pkexec").args(["zohara-snapshots", "list-json"]).output()
    } else {
        Command::new("snapper").args(["--jsonout", "-c", "root", "list", "--columns", SNAP_COLUMNS]).output()
    }
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(if admin { "Couldn't read the restore points.".into() } else { "needs a password".into() });
    }
    Ok(parse_snapshots(&String::from_utf8_lossy(&out.stdout)))
}

/// Makes snapshot `n` the system (takes effect after a restart).
pub fn restore_snapshot(n: u32, tx: &Sender<String>) -> Result<(), String> {
    let _ = tx.send(format!("Restoring the system to restore point {n}…"));
    run_logged(pkexec(&["zohara-snapshots", "restore", &n.to_string()]), tx)
}

/// Deletes one restore point (snapper, as administrator). Snapshot 0 is the running system and is never accepted.
pub fn delete_snapshot(n: u32, tx: &Sender<String>) -> Result<(), String> {
    if n == 0 {
        return Err("That is the running system, not a restore point.".into());
    }
    let _ = tx.send(format!("Deleting restore point {n}…"));
    run_logged(pkexec(&["snapper", "--no-dbus", "-c", "root", "delete", &n.to_string()]), tx)
}

// ── Notifications for the background check ─────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct UpdateState {
    /// What we last told the user about, so the same updates aren't announced twice.
    #[serde(default)]
    last_notified: String,
}

fn state_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into())).join(".config"));
    base.join("zohara").join("settings-update-state.json")
}

fn load_state() -> UpdateState {
    std::fs::read_to_string(state_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_state(s: &UpdateState) {
    let p = state_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(p, t);
    }
}

/// A fingerprint of what's available, so a notification is sent once per set of updates.
pub fn signature(set: &UpdateSet) -> String {
    let mut parts: Vec<String> = set.zohara.iter().chain(&set.system).map(|p| format!("{}={}", p.name, p.new)).collect();
    parts.sort();
    // being told to leave Plasma (X11) is news of its own
    format!("{}|{:?}", parts.join(","), set.plasma_x11)
}

/// What the notification says, `None` when there is nothing to tell.
pub fn notice(set: &UpdateSet) -> Option<(&'static str, String)> {
    let n = set.total();
    let ready = format!("{n} update{} ready", if n == 1 { "" } else { "s" });
    match set.plasma_x11 {
        Gate::Blocked => Some(("Leave Plasma (X11) to update", "The next update removes Plasma (X11). Sign out, choose Plasma (Wayland), then update.".into())),
        Gate::Warn => Some(("Updates available", format!("{ready}. They remove Plasma (X11): open Zohara Update to read what to do."))),
        Gate::Coming if n > 0 => Some(("Updates available", format!("{ready}. Plasma (X11) is going away: open Zohara Update to read more."))),
        Gate::Coming => Some(("Plasma (X11) is going away", "A coming update removes it. Use Plasma (Wayland), or add Cinnamon or Xfce in Zohara Update.".into())),
        _ if n == 0 => None,
        _ if !set.zohara.is_empty() => Some(("Updates available", format!("{ready}, including Zohara itself."))),
        _ => Some(("Updates available", format!("{ready} to install."))),
    }
}

/// A check that failed and found nothing (offline) is not news, and must not make the last news look new again.
fn learned_nothing(set: &UpdateSet) -> bool {
    !set.errors.is_empty() && set.total() == 0
}

/// One notification for whatever is new since last time; clicking it opens the Updates page.
/// Runs from `zohara-settings --check-updates` on a timer; touches no GTK state.
pub fn notify_pending(set: &UpdateSet) {
    if learned_nothing(set) {
        return;
    }
    let Some((title, body)) = notice(set) else {
        let mut st = load_state();
        st.last_notified.clear();
        save_state(&st);
        return;
    };
    let sig = signature(set);
    let mut st = load_state();
    if st.last_notified == sig {
        return;
    }
    st.last_notified = sig;
    save_state(&st);

    let out = Command::new("notify-send")
        .args(["-a", "Zohara Update", "-i", "system-software-update", "--action=open=Open Zohara Update", "--wait", "-t", "30000", title, &body])
        .output();
    if let Ok(o) = out {
        if String::from_utf8_lossy(&o.stdout).trim() == "open" {
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).args(["--page", "Zohara Update"]).spawn();
            }
        }
    }
}

// ── Did the update break anything? ─────────────────────────────────────────
//
// After a system update, once the computer has restarted (or straight away if
// no restart was needed), Settings runs its own health check. If the
// desktop is unhealthy it offers the restore points, one click away.

fn marker_path() -> PathBuf {
    state_path().with_file_name("post-update-check")
}

/// Remembers that a system update finished and should be health-checked.
pub fn mark_post_update() {
    let p = marker_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, "");
}

/// A check is due once the computer has restarted since the update, or when
/// no restart is pending (nothing to wait for).
pub fn check_due(marker_secs: u64, boot_secs: u64, restart_pending: bool) -> bool {
    marker_secs < boot_secs || !restart_pending
}

fn boot_time_secs() -> u64 {
    std::fs::read_to_string("/proc/stat").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("btime ")?.trim().parse().ok())).unwrap_or(0)
}

/// True (and clears the marker) when a post-update health check is due.
pub fn take_post_update_check() -> bool {
    let p = marker_path();
    let Ok(meta) = std::fs::metadata(&p) else { return false };
    let secs = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    if check_due(secs, boot_time_secs(), restart_pending()) {
        let _ = std::fs::remove_file(p);
        true
    } else {
        false
    }
}

#[derive(Debug, PartialEq)]
pub struct Health {
    pub healthy: bool,
    /// What failed, in words for the user.
    pub problems: Vec<String>,
}

/// `zohara-settings --health-json` output.
pub fn parse_health(text: &str) -> Option<Health> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let healthy = v["healthy"].as_bool()?;
    let mut problems: Vec<String> = v["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["pass"].as_bool() == Some(false))
        .map(|c| match c["name"].as_str().unwrap_or("") {
            "system_state" => "The system didn't finish starting cleanly".to_string(),
            "login_manager" => "The login screen isn't running".to_string(),
            "desktop" => "The desktop isn't running".to_string(),
            "audio" => "No sound device was found".to_string(),
            "network" => "There's no network connection".to_string(),
            other => format!("A check failed ({other})"),
        })
        .collect();
    problems.extend(
        v["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["severity"].as_str() == Some("Critical"))
            .filter_map(|i| i["title"].as_str().map(str::to_string)),
    );
    Some(Health { healthy, problems })
}

/// Runs the check (slow); call off the UI thread. `None` if it couldn't run.
pub fn run_health() -> Option<Health> {
    // Exit code 1 just means "not healthy"; the JSON still comes on stdout.
    let o = Command::new("zohara-settings").arg("--health-json").output().ok()?;
    parse_health(&String::from_utf8_lossy(&o.stdout))
}

#[cfg(test)]
mod health_tests {
    use super::*;

    #[test]
    fn healthy_report() {
        let h = parse_health(r#"{"healthy":true,"checks":[{"name":"desktop","pass":true,"detail":""}],"issues":[]}"#).unwrap();
        assert_eq!(h, Health { healthy: true, problems: vec![] });
    }

    #[test]
    fn unhealthy_report_lists_problems() {
        let h = parse_health(r#"{"healthy":false,"checks":[{"name":"desktop","pass":false,"detail":"x"},{"name":"audio","pass":true,"detail":""}],"issues":[{"severity":"Critical","title":"Disk full"},{"severity":"Info","title":"meh"}]}"#).unwrap();
        assert!(!h.healthy);
        assert_eq!(h.problems, vec!["The desktop isn't running".to_string(), "Disk full".to_string()]);
    }

    #[test]
    fn garbage_is_not_a_report() {
        assert!(parse_health("").is_none());
        assert!(parse_health("{}").is_none());
    }

    #[test]
    fn check_waits_for_the_restart() {
        assert!(!check_due(200, 100, true)); // updated after boot, restart still pending
        assert!(check_due(100, 200, true)); // restarted since
        assert!(check_due(200, 100, false)); // no restart needed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_update_script_is_valid_and_downloads_before_it_removes() {
        let sc = PINNED_ROOT_SCRIPT;
        let ok = Command::new("sh").args(["-n", "-c", sc]).status().map(|s| s.success()).unwrap_or(false);
        assert!(ok, "sh -n rejected the script");
        let pos = |needle: &str| sc.find(needle).unwrap_or_else(|| panic!("missing {needle}"));
        assert!(pos("--pin-date") < pos("archlinux-keyring"));
        assert!(pos("pgrep -x kwin_x11") < pos("-w --dbpath"));
        assert!(pos("pacman -Sw") < pos("--pin-date"));
        assert!(pos("-w --dbpath") < pos("pacman -Rn --noconfirm"));
    }

    #[derive(Clone, Copy)]
    struct Case {
        x11_gone: bool,
        installed: bool,
        in_use: bool,
        agreed: bool,
        keyring_ok: bool,
        download_ok: bool,
        /// 0 works, 1 fails and changes nothing, 2 fails after changing packages
        upgrade: u8,
        /// both X11 packages are in the cache
        copies: bool,
        /// somebody signs in to Plasma (X11) while the download runs
        late_login: bool,
        /// another program holds pacman's lock
        locked: bool,
        /// a freshly installed system: no package lists at all
        fresh: bool,
        /// the mirror list follows live Arch
        unpinned: bool,
    }

    const GOOD: Case = Case { x11_gone: true, installed: true, in_use: false, agreed: true, keyring_ok: true, download_ok: true, upgrade: 0, copies: true, late_login: false, locked: false, fresh: false, unpinned: false };

    const OLD_LIST: &str = "# zohara-approved-date: 2026/10/13\nold day\n";

    struct Ran {
        code: i32,
        log: String,
        list: String,
        sync: String,
        lock_left: bool,
        session_left: bool,
        /// package lists of the new day that were not there before
        new_lists_left: bool,
    }

    /// Runs the real script text with stand-ins for pacman, pgrep and Settings' helper, against temporary system folders.
    fn run_script(name: &str, c: Case) -> Ran {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("zohara-script-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["db/local/kwin-x11-6.7.5-3", "db/local/plasma-x11-session-6.7.5-3", "cache"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let d = dir.display().to_string();
        std::fs::write(dir.join("mirrorlist"), if c.unpinned { "live\n" } else { OLD_LIST }).unwrap();
        if !c.fresh {
            std::fs::create_dir_all(dir.join("db/sync")).unwrap();
            std::fs::write(dir.join("db/sync/core.db"), "old core\n").unwrap();
            std::fs::write(dir.join("db/sync/extra.db"), "old lists\n").unwrap();
        }
        std::fs::write(dir.join("cache/kwin-x11-6.7.5-3-x86_64.pkg.tar.zst"), "").unwrap();
        if c.copies {
            std::fs::write(dir.join("cache/plasma-x11-session-6.7.5-3-x86_64.pkg.tar.zst"), "").unwrap();
        }
        if c.locked {
            std::fs::write(dir.join("db/db.lck"), "").unwrap();
        }
        if c.installed {
            std::fs::write(dir.join("session"), "").unwrap();
        }
        std::fs::write(dir.join("pkgs"), "old\n").unwrap();
        let fake = |file: &str, body: String| {
            let p = dir.join(file);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        fake("store", format!("echo \"store $1\" >> '{d}/log'; if [ \"$1\" = --pin-date ]; then echo 'new day' > '{d}/mirrorlist'; echo 'new lists' > '{d}/db/sync/extra.db'; echo added > '{d}/db/sync/added.db'; fi; exit 0"));
        let names = if c.installed { format!("[ -f '{d}/removed' ] && exit 1; printf 'plasma-x11-session\\nkwin-x11\\n'") } else { "true".to_string() };
        let upgrade = match c.upgrade {
            0 => format!("echo new > '{d}/pkgs'; exit 0"),
            1 => "exit 1".to_string(),
            _ => format!("echo half > '{d}/pkgs'; exit 1"),
        };
        fake("pacman", format!(
            "echo \"pacman $*\" >> '{d}/log'\ncase \"$*\" in\n  *archlinux-keyring*) exit {keyring} ;;\n  '-Sy --noconfirm --disable-download-timeout') echo 'old core' > '{d}/db/sync/core.db'; echo 'old lists' > '{d}/db/sync/extra.db' ;;\n  '-Si kwin-x11') exit {si} ;;\n  '-Qq plasma-x11-session kwin-x11') {names}; exit 0 ;;\n  '-Q') cat '{d}/pkgs' ;;\n  '-Q '*) echo \"$2 6.7.5-3\" ;;\n  *' -w --dbpath '*) for last; do :; done; [ -d \"$last/local/kwin-x11-6.7.5-3\" ] && echo 'X11 still in the private database' >> '{d}/log'; [ -f '{d}/db/db.lck' ] || echo 'downloaded without the lock' >> '{d}/log'; touch '{d}/downloaded'; exit {dl} ;;\n  '-Rn --noconfirm '*) [ -f '{d}/db/db.lck' ] && echo 'removing while locked' >> '{d}/log'; rm -f '{d}/session'; touch '{d}/removed' ;;\n  '-U --noconfirm '*) [ $# = 4 ] || exit 1; touch '{d}/session'; rm -f '{d}/removed' ;;\n  '-S --noconfirm --needed '*) [ -f '{d}/db/sync/core.db' ] || exit 1; touch '{d}/session'; rm -f '{d}/removed' ;;\n  -Su*) {upgrade} ;;\nesac\nexit 0",
            keyring = if c.keyring_ok { 0 } else { 1 },
            si = if c.x11_gone { 1 } else { 0 },
            dl = if c.download_ok { 0 } else { 1 },
        ));
        let pgrep = if c.late_login { format!("[ -f '{d}/downloaded' ]") } else { format!("exit {}", if c.in_use { 0 } else { 1 }) };
        fake("pgrep", pgrep);
        let mut script = PINNED_ROOT_SCRIPT.to_string();
        for (from, to) in [
            ("list=/etc/pacman.d/mirrorlist", format!("list='{d}/mirrorlist'")),
            ("db=/var/lib/pacman\n", format!("db='{d}/db'\n")),
            ("cache=/var/cache/pacman/pkg", format!("cache='{d}/cache'")),
            ("session=/usr/share/xsessions/plasmax11.desktop", format!("session='{d}/session'")),
        ] {
            assert!(script.contains(from), "{from}");
            script = script.replace(from, &to);
        }
        let path = format!("{d}:{}", std::env::var("PATH").unwrap_or_default());
        let agreed = if c.agreed { "yes" } else { "no" };
        let status = Command::new("sh")
            .args(["-c", &script, "sh", &format!("{d}/store"), "manifest", "signature", agreed, "-Su", "--noconfirm"])
            .env("PATH", path)
            .output()
            .unwrap()
            .status;
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
        let ran = Ran {
            code: status.code().unwrap_or(-1),
            log: read("log"),
            list: read("mirrorlist"),
            sync: read("db/sync/extra.db"),
            lock_left: dir.join("db/db.lck").exists(),
            session_left: dir.join("session").exists(),
            new_lists_left: dir.join("db/sync/added.db").exists(),
        };
        let _ = std::fs::remove_dir_all(&dir);
        ran
    }

    fn at(r: &Ran, needle: &str) -> usize {
        r.log.find(needle).unwrap_or_else(|| panic!("missing {needle} in {}", r.log))
    }

    fn stayed_on_the_old_day(r: &Ran) {
        assert_ne!(r.code, 0, "{}", r.log);
        assert_eq!((r.list.as_str(), r.sync.as_str()), (OLD_LIST, "old lists\n"), "{}", r.log);
        assert!(!r.log.contains("--leave-plasma-x11") || !r.session_left, "{}", r.log);
        assert!(!r.new_lists_left, "a list of the new day stayed behind: {}", r.log);
    }

    #[test]
    fn an_update_waits_while_plasma_x11_is_in_use() {
        for (name, installed) in [("busy", true), ("busy-bare", false)] {
            let r = run_script(name, Case { in_use: true, installed, ..GOOD });
            assert_eq!(r.code, X11_IN_USE, "{}", r.log);
            stayed_on_the_old_day(&r);
            assert!(!r.log.contains("-Rn") && !r.log.contains("-Su"), "{}", r.log);
        }
    }

    #[test]
    fn signing_in_during_the_download_still_keeps_the_session() {
        let r = run_script("late", Case { late_login: true, ..GOOD });
        assert_eq!(r.code, X11_IN_USE, "{}", r.log);
        stayed_on_the_old_day(&r);
        assert!(r.log.contains("-w --dbpath") && !r.log.contains("-Rn"), "{}", r.log);
        assert!(r.session_left && !r.lock_left);
    }

    #[test]
    fn plasma_x11_is_not_removed_without_asking() {
        let r = run_script("unasked", Case { agreed: false, ..GOOD });
        assert_eq!(r.code, X11_NOT_AGREED, "{}", r.log);
        stayed_on_the_old_day(&r);
        assert!(!r.log.contains("-Rn"), "{}", r.log);
    }

    #[test]
    fn a_missing_spare_copy_never_keeps_a_computer_on_the_old_day() {
        let r = run_script("nocopy", Case { copies: false, ..GOOD });
        assert_eq!(r.code, 0, "{}", r.log);
        assert_eq!(r.list, "new day\n");
        assert!(r.log.contains("-Rn ") && !r.lock_left, "{}", r.log);
    }

    #[test]
    fn without_a_full_spare_copy_a_failed_upgrade_fetches_plasma_x11_again() {
        let r = run_script("nocopy-fail", Case { copies: false, upgrade: 1, ..GOOD });
        stayed_on_the_old_day(&r);
        assert!(at(&r, "-Rn ") < at(&r, "-S --noconfirm --needed plasma-x11-session kwin-x11"), "{}", r.log);
        assert!(r.session_left, "{}", r.log);
    }

    #[test]
    fn a_freshly_installed_system_without_package_lists_updates() {
        for installed in [false, true] {
            let r = run_script("fresh", Case { fresh: true, installed, copies: false, ..GOOD });
            assert_eq!(r.code, 0, "{}", r.log);
            assert_eq!(r.list, "new day\n");
            // the lists are only fetched early when there is a Plasma (X11) that might have to come back
            assert_eq!(r.log.contains("pacman -Sy --noconfirm --disable-download-timeout\n"), installed, "{}", r.log);
        }
    }

    #[test]
    fn another_programs_lock_is_respected_and_left_alone() {
        let r = run_script("locked", Case { locked: true, ..GOOD });
        stayed_on_the_old_day(&r);
        assert!(!r.log.contains("-w --dbpath") && !r.log.contains("-Rn"), "{}", r.log);
        assert!(r.lock_left, "someone else's lock was removed");
    }

    #[test]
    fn a_full_update_downloads_removes_upgrades_then_moves_the_sign_in_settings() {
        let r = run_script("good", GOOD);
        assert_eq!(r.code, 0, "{}", r.log);
        assert_eq!(r.list, "new day\n");
        for never in ["still in the private database", "downloaded without the lock", "removing while locked", "pacman -U "] {
            assert!(!r.log.contains(never), "{never}: {}", r.log);
        }
        assert!(at(&r, "-Sw --noconfirm --disable-download-timeout plasma-x11-session kwin-x11") < at(&r, "store --pin-date"));
        assert!(at(&r, "-w --dbpath") < at(&r, "-Rn --noconfirm plasma-x11-session kwin-x11"));
        assert!(at(&r, "-Rn ") < at(&r, "pacman -Su --noconfirm\n"));
        assert!(at(&r, "pacman -Su --noconfirm\n") < at(&r, "store --leave-plasma-x11"));
        assert!(!r.lock_left);
    }

    #[test]
    fn a_failed_download_costs_nobody_their_session() {
        let r = run_script("download", Case { download_ok: false, ..GOOD });
        stayed_on_the_old_day(&r);
        assert!(!r.log.contains("-Rn") && r.session_left && !r.lock_left, "{}", r.log);
    }

    #[test]
    fn a_failed_upgrade_puts_plasma_x11_and_the_old_day_back() {
        let r = run_script("upgrade", Case { upgrade: 1, ..GOOD });
        stayed_on_the_old_day(&r);
        assert!(at(&r, "-Rn ") < at(&r, "pacman -U --noconfirm"));
        assert!(r.log.contains("kwin-x11-6.7.5-3-x86_64.pkg.tar.zst") && r.log.contains("plasma-x11-session-6.7.5-3-x86_64.pkg.tar.zst"), "{}", r.log);
        assert!(r.session_left && !r.log.contains("--leave-plasma-x11"), "{}", r.log);
    }

    #[test]
    fn a_half_done_upgrade_is_left_on_the_new_day_to_be_retried() {
        let r = run_script("half", Case { upgrade: 2, ..GOOD });
        assert_ne!(r.code, 0);
        assert_eq!(r.list, "new day\n", "{}", r.log);
        assert!(!r.log.contains("pacman -U "), "{}", r.log);
        // the session is gone, so nothing may still point at it
        assert!(r.log.contains("store --leave-plasma-x11"), "{}", r.log);
    }

    #[test]
    fn a_retry_without_x11_still_moves_the_sign_in_settings() {
        let r = run_script("retry", Case { installed: false, ..GOOD });
        assert_eq!(r.code, 0, "{}", r.log);
        assert!(!r.log.contains("-Rn") && r.log.contains("store --leave-plasma-x11"), "{}", r.log);
    }

    #[test]
    fn a_failed_first_step_stops_the_update_and_restores_the_day() {
        let r = run_script("keyring", Case { keyring_ok: false, ..GOOD });
        stayed_on_the_old_day(&r);
        assert!(!r.log.contains("-Rn") && !r.log.contains("-Su "), "{}", r.log);
    }

    #[test]
    fn an_update_that_keeps_x11_is_not_blocked_by_it() {
        let r = run_script("keeps", Case { x11_gone: false, in_use: true, agreed: false, ..GOOD });
        assert_eq!(r.code, 0, "{}", r.log);
        assert!(r.log.contains("pacman -Su --noconfirm") && !r.log.contains("-Rns"), "{}", r.log);
    }

    #[test]
    fn live_lists_are_never_fetched_before_the_day_is_pinned() {
        let r = run_script("unpinned", Case { fresh: true, unpinned: true, copies: false, ..GOOD });
        assert_eq!(r.code, 0, "{}", r.log);
        assert!(!r.log.contains("pacman -Sy --noconfirm --disable-download-timeout\n"), "{}", r.log);
    }

    #[test]
    fn checkupdates_lines() {
        let u = parse_checkupdates("zohara-settings 0.1.0-1 -> 0.1.0.20260925-1\nlinux-zen 6.10.1-1 -> 6.10.2-1\ngarbage\n");
        assert_eq!(u.len(), 2);
        assert!(u[0].is_zohara() && !u[1].is_zohara());
        assert!(needs_restart(&u[1..]) && !needs_restart(&u[..1]));
        assert!(!needs_restart(&[PkgUpdate { name: "linux-zen-headers".into(), old: "1".into(), new: "2".into() }]));
    }


    #[test]
    fn cache_names() {
        assert_eq!(parse_cache_filename("zohara-settings-0.1.0.5-1-x86_64.pkg.tar.zst"), Some(("zohara-settings".into(), "0.1.0.5-1".into())));
        assert_eq!(parse_cache_filename("lib32-mesa-1:25.1.4-2-x86_64.pkg.tar.zst"), Some(("lib32-mesa".into(), "1:25.1.4-2".into())));
        assert_eq!(parse_cache_filename("foo-1-1-any.pkg.tar.xz"), Some(("foo".into(), "1-1".into())));
        assert_eq!(parse_cache_filename("foo-1-1-any.pkg.tar.zst.sig"), None);
        assert_eq!(parse_cache_filename("download-abc"), None);
    }

    #[test]
    fn pacman_log_transactions() {
        let log = "\
[2026-09-25T10:00:00+0000] [PACMAN] Running 'pacman -Syu'
[2026-09-25T10:00:05+0000] [ALPM] transaction started
[2026-09-25T10:00:06+0000] [ALPM] upgraded foo (1.0-1 -> 1.1-1)
[2026-09-25T10:00:07+0000] [ALPM] upgraded bar-baz (2:3-1 -> 2:4-1)
[2026-09-25T10:00:08+0000] [ALPM] transaction completed
[2026-09-25T11:00:00+0000] [ALPM] transaction started
[2026-09-25T11:00:01+0000] [ALPM] installed qux (1-1)
[2026-09-25T11:00:02+0000] [ALPM] transaction completed
";
        let t = parse_pacman_log(log);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].upgraded.len(), 2);
        assert_eq!(t[0].upgraded[1], Upgrade { name: "bar-baz".into(), old: "2:3-1".into(), new: "2:4-1".into() });
        assert_eq!(t[0].when, "2026-09-25 10:00");
        assert!(t[1].upgraded.is_empty());
    }


    #[test]
    fn snapshot_json() {
        let json = r#"{"root":[
            {"number":0,"type":"single","date":"","description":"current","cleanup":""},
            {"number":3,"type":"pre","pre-number":"","date":"Fri 25 Sep 2026","description":"pacman -Syu","cleanup":"number"},
            {"number":"4","type":"post","pre-number":3,"date":"Fri 25 Sep 2026","description":"linux-zen","cleanup":"number"},
            {"number":1,"type":"single","date":"Thu","description":"Fresh install","cleanup":"number"}]}"#;
        let s = parse_snapshots(json);
        assert_eq!(s.iter().map(|x| x.number).collect::<Vec<_>>(), [4, 3, 1]);
        assert_eq!(s[0].title(), "After: linux-zen");
        assert_eq!(s[1].title(), "Before: pacman -Syu");
        assert_eq!(s[2].title(), "Fresh install");
        assert!(parse_snapshots("not json").is_empty());
        let st = parse_snap_status(r#"{"supported":true,"configured":false,"auto":false,"limit":12}"#);
        assert!(st.supported && !st.configured && !st.auto && st.limit == 12);
    }

    #[test]
    fn names_are_checked() {
        assert!(safe_name("zohara-settings") && safe_name("org.mozilla.firefox") && safe_name("g++"));
        assert!(!safe_name("") && !safe_name("a b") && !safe_name("a;b") && !safe_name("$(x)"));
    }

    #[test]
    fn a_failed_check_is_not_news() {
        let mut s = UpdateSet::default();
        assert!(!learned_nothing(&s));
        s.errors.push("offline".into());
        assert!(learned_nothing(&s));
        s.zohara.push(PkgUpdate { name: "zohara-a".into(), old: "1".into(), new: "2".into() });
        assert!(!learned_nothing(&s));
    }

    /// What this computer would be shown. Reads only (private package lists). `cargo test check_here -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn check_here() {
        let s = check_all();
        let names = |v: &[PkgUpdate]| v.iter().map(|u| u.name.clone()).collect::<Vec<_>>();
        println!("errors: {:?}", s.errors);
        println!("zohara: {:?}", names(&s.zohara));
        println!("system ({}): {:?}", s.system.len(), names(&s.system));
        println!("counted apps: {:?}\nforced: {:?}\nleft to the Store: {:?}", s.apps_along, s.forced, s.left_to_store);
        println!("last update: {:?}", last_update().map(|t| (t.when, t.upgraded.len())));
    }

    #[test]
    fn signature_is_stable() {
        let mut s = UpdateSet::default();
        s.system.push(PkgUpdate { name: "b".into(), old: "1".into(), new: "2".into() });
        s.zohara.push(PkgUpdate { name: "zohara-a".into(), old: "1".into(), new: "2".into() });
        assert_eq!(signature(&s), "b=2,zohara-a=2|Clear");
    }

    #[test]
    fn the_upgrade_never_gives_up_on_a_slow_download_and_still_holds_packages() {
        let a = upgrade_args("");
        assert_eq!(a, vec!["-Su", "--noconfirm", "--disable-download-timeout"]);
        let h = upgrade_args("mesa,foo");
        assert_eq!(&h[3..], ["--ignore", "mesa,foo"]);
        let refs: Vec<&str> = h.iter().map(String::as_str).collect();
        assert!(manifest::sync_args_safe(&refs, true));
    }
}
