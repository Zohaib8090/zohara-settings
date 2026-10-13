//! A sandbox ("Restricted mode") for apps that are not Flatpaks: apps installed from the system packages, the AUR, or
//! AppImages. They normally run with everything your account can touch. In Restricted mode the app is started inside
//! **bubblewrap** (the same technology Flatpak uses) with only what you allow: the internet, your files (nothing, read only,
//! or all), chosen folders, camera, sound, USB devices.
//!
//! How it works:
//!  * The choices are saved per app in `~/.config/zohara/sandbox/<launcher>.json`.
//!  * Turning it on adds a copy of the app's launcher to `~/.local/share/applications` whose `Exec` goes through
//!    `zohara-settings --sandbox-run <launcher> -- <the original command>`. A launcher in your own folder wins over the
//!    system one, so the menu, file associations and "Open with" all use it. Turning it off puts the original back.
//!  * `--sandbox-run` reads the choices, builds the bubblewrap command (`build_args`) and starts the app in it.
//!
//! Limits, said in the interface too: an app started some other way (from a terminal, by another program, at sign-in through
//! its own autostart entry) does not go through the launcher and is not restricted; and an app can misbehave when it cannot
//! see what it expects, which is why this is marked experimental.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const WRAPPER: &str = "/usr/bin/zohara-settings";
const MARK: &str = "X-Zohara-Sandbox";

// ── The choices ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HomeAccess {
    /// Your home folder is hidden; only the app's own settings and the folders you add are visible.
    #[default]
    Chosen,
    /// All of it, but it can't change anything outside its own settings and the folders you added with write access.
    ReadOnly,
    /// All of it.
    Everything,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub path: String,
    pub write: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default = "yes")]
    pub network: bool,
    #[serde(default)]
    pub home: HomeAccess,
    #[serde(default)]
    pub folders: Vec<Folder>,
    #[serde(default)]
    pub camera: bool,
    #[serde(default = "yes")]
    pub sound: bool,
    #[serde(default)]
    pub devices: bool,
    /// Names the app uses for its own folders under `.config`, `.local/share`, `.local/state` and `.cache`.
    #[serde(default)]
    pub own: Vec<String>,
}

impl Default for Profile {
    fn default() -> Self {
        Profile { network: true, home: HomeAccess::Chosen, folders: Vec::new(), camera: false, sound: true, devices: false, own: Vec::new() }
    }
}

/// A launcher id that is safe as a file name.
pub fn safe_id(id: &str) -> bool {
    id.ends_with(".desktop") && id.len() <= 200 && !id.starts_with('.') && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// A name used for the app's own folders: plain, no path parts.
fn safe_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 100 && !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// A folder the person may give an app: absolute, no parent parts, not the whole disk, no characters that could confuse.
pub fn safe_folder(p: &str) -> bool {
    p.starts_with('/') && p != "/" && p.len() <= 400 && !p.contains(['\n', '\r', '\0']) && !p.split('/').any(|s| s == "..")
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("zohara/sandbox")
}

pub fn profile_path_in(config: &Path, id: &str) -> Option<PathBuf> {
    safe_id(id).then(|| config.join(format!("{id}.json")))
}

pub fn load_profile(id: &str) -> Option<Profile> {
    load_profile_in(&config_dir(), id)
}

pub fn load_profile_in(config: &Path, id: &str) -> Option<Profile> {
    let text = std::fs::read_to_string(profile_path_in(config, id)?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_profile(id: &str, p: &Profile) -> Result<(), String> {
    save_profile_in(&config_dir(), id, p)
}

pub fn save_profile_in(config: &Path, id: &str, p: &Profile) -> Result<(), String> {
    let path = profile_path_in(config, id).ok_or("That launcher can't be restricted.")?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    // Clean what is written: only safe names and folders.
    let mut p = p.clone();
    p.own.retain(|n| safe_name(n));
    p.folders.retain(|f| safe_folder(&f.path));
    std::fs::write(path, serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

// ── The launcher ───────────────────────────────────────────────────────────

/// The program that starts an app in its sandbox. Always the installed one; tests may point to a build with
/// `ZOHARA_SANDBOX_WRAPPER=/path/to/zohara-settings`.
pub fn wrapper() -> String {
    std::env::var("ZOHARA_SANDBOX_WRAPPER").ok().filter(|s| s.starts_with('/') && !s.contains([' ', '\n', '"', '\\'])).unwrap_or_else(|| WRAPPER.to_string())
}

fn marker(id: &str) -> String {
    format!(" --sandbox-run {id} -- ")
}

/// `Exec=firefox %u` -> `Exec=/usr/bin/zohara-settings --sandbox-run firefox.desktop -- firefox %u`. Already wrapped lines are kept.
pub fn wrap_exec_line(line: &str, id: &str) -> String {
    match line.strip_prefix("Exec=") {
        Some(rest) if !rest.contains(&marker(id)) && !rest.trim().is_empty() => format!("Exec={}{}{}", wrapper(), marker(id), rest.trim_start()),
        _ => line.to_string(),
    }
}

/// Takes the sandbox wrapper off a line again, wherever the wrapper program lives.
pub fn unwrap_exec_line(line: &str, id: &str) -> String {
    let Some(rest) = line.strip_prefix("Exec=") else { return line.to_string() };
    let m = marker(id);
    match rest.find(&m) {
        Some(pos) if rest[..pos].ends_with("zohara-settings") => format!("Exec={}", &rest[pos + m.len()..]),
        _ => line.to_string(),
    }
}

/// The launcher text with every `Exec` (the main one and the actions) going through the sandbox, or back to the original.
pub fn rewrite_desktop(text: &str, id: &str, on: bool) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_main = false;
    let mut had_dbus = false;
    for line in text.lines() {
        let t = line.trim_end();
        if t.starts_with('[') {
            in_main = t == "[Desktop Entry]";
        }
        if t.starts_with(&format!("{MARK}=")) || t == "X-Zohara-WasDBusActivatable=true" {
            continue; // rewritten below
        }
        if in_main && t == "DBusActivatable=true" && on {
            had_dbus = true;
            out.push("DBusActivatable=false".into());
            continue;
        }
        if in_main && t == "DBusActivatable=false" && !on && text.lines().any(|l| l.trim() == "X-Zohara-WasDBusActivatable=true") {
            out.push("DBusActivatable=true".into());
            continue;
        }
        out.push(if on { wrap_exec_line(t, id) } else { unwrap_exec_line(t, id) });
    }
    if on {
        let at = out.iter().position(|l| l.trim() == "[Desktop Entry]").map(|i| i + 1).unwrap_or(0);
        out.insert(at, format!("{MARK}=true"));
        if had_dbus || text.lines().any(|l| l.trim() == "X-Zohara-WasDBusActivatable=true") {
            out.insert(at + 1, "X-Zohara-WasDBusActivatable=true".into());
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

pub fn is_wrapped(text: &str) -> bool {
    text.lines().any(|l| l.trim() == format!("{MARK}=true"))
}

pub fn user_applications_dir() -> PathBuf {
    let base = std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share"));
    base.join("applications")
}

pub fn is_enabled(id: &str) -> bool {
    is_enabled_in(&user_applications_dir(), id)
}

pub fn is_enabled_in(apps_dir: &Path, id: &str) -> bool {
    safe_id(id) && std::fs::read_to_string(apps_dir.join(id)).map(|t| is_wrapped(&t)).unwrap_or(false)
}

/// Turns Restricted mode on: saves the choices and puts the sandboxed launcher in the person's own folder.
pub fn enable(id: &str, system_launcher: &Path, profile: &Profile) -> Result<(), String> {
    enable_in(&user_applications_dir(), &config_dir(), id, system_launcher, profile)
}

pub fn enable_in(apps_dir: &Path, config: &Path, id: &str, system_launcher: &Path, profile: &Profile) -> Result<(), String> {
    if !safe_id(id) {
        return Err("That launcher can't be restricted.".into());
    }
    let user = apps_dir.join(id);
    // Build on the person's own copy when there is one (it may carry their graphics choice), else on the system one.
    let base = std::fs::read_to_string(&user).or_else(|_| std::fs::read_to_string(system_launcher)).map_err(|_| "Couldn't read the app's launcher.".to_string())?;
    save_profile_in(config, id, profile)?;
    std::fs::create_dir_all(user.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&user, rewrite_desktop(&base, id, true)).map_err(|e| format!("Couldn't write the launcher ({e})"))?;
    let _ = std::process::Command::new("update-desktop-database").arg(user.parent().unwrap()).stderr(std::process::Stdio::null()).status();
    Ok(())
}

/// Turns Restricted mode off: the original commands go back; the choices are kept for next time. A launcher that is then
/// the same as the system one is removed.
pub fn disable(id: &str, system_launcher: &Path) -> Result<(), String> {
    disable_in(&user_applications_dir(), id, system_launcher)
}

pub fn disable_in(apps_dir: &Path, id: &str, system_launcher: &Path) -> Result<(), String> {
    if !safe_id(id) {
        return Err("That launcher can't be changed.".into());
    }
    let user = apps_dir.join(id);
    let Ok(text) = std::fs::read_to_string(&user) else { return Ok(()) };
    let back = rewrite_desktop(&text, id, false);
    let same_as_system = std::fs::read_to_string(system_launcher).map(|s| s.trim_end() == back.trim_end()).unwrap_or(false);
    if same_as_system || system_launcher == user {
        // Our own copy only changed the command: nothing else to keep, unless it is the only copy.
        if system_launcher != user {
            let _ = std::fs::remove_file(&user);
        } else {
            std::fs::write(&user, back).map_err(|e| e.to_string())?;
        }
    } else {
        std::fs::write(&user, back).map_err(|e| e.to_string())?;
    }
    let _ = std::process::Command::new("update-desktop-database").arg(user.parent().unwrap()).stderr(std::process::Stdio::null()).status();
    Ok(())
}

// ── The bubblewrap command ─────────────────────────────────────────────────

/// What the computer looks like, so the command can be built (and tested) without touching the real one.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub home: PathBuf,
    pub runtime: PathBuf,
    pub wayland: Option<String>,
    pub xauthority: Option<PathBuf>,
    /// Top-level folders that are links (`/bin` -> `usr/bin`): (path, target).
    pub links: Vec<(String, String)>,
    /// Entries of `/dev`.
    pub dev: Vec<String>,
}

impl Env {
    pub fn real() -> Env {
        use std::os::unix::fs::MetadataExt;
        let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(1000);
        let links = ["/bin", "/sbin", "/lib", "/lib64"]
            .iter()
            .filter_map(|p| std::fs::read_link(p).ok().map(|t| (p.to_string(), t.to_string_lossy().to_string())))
            .collect();
        let dev = std::fs::read_dir("/dev").map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
        Env {
            home: PathBuf::from(std::env::var("HOME").unwrap_or_default()),
            runtime: std::env::var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(format!("/run/user/{uid}"))),
            wayland: std::env::var("WAYLAND_DISPLAY").ok().filter(|s| !s.is_empty() && !s.contains('/')),
            xauthority: std::env::var("XAUTHORITY").ok().filter(|s| s.starts_with('/')).map(PathBuf::from),
            links,
            dev,
        }
    }
}

/// Settings and look-and-feel files every app reads; shown to the app read only so it still matches the desktop.
const LOOK: [&str; 14] = [
    ".config/kdeglobals",
    ".config/gtk-3.0",
    ".config/gtk-4.0",
    ".config/Kvantum",
    ".config/fontconfig",
    ".config/dconf",
    ".config/kcminputrc",
    ".config/qt6ct",
    ".config/kioslaverc",
    ".local/share/icons",
    ".local/share/fonts",
    ".local/share/color-schemes",
    ".local/share/aurorae",
    ".local/share/plasma",
];

fn p(s: impl AsRef<Path>) -> String {
    s.as_ref().to_string_lossy().to_string()
}

fn push(args: &mut Vec<String>, flag: &str, a: impl AsRef<str>, b: impl AsRef<str>) {
    args.push(flag.to_string());
    args.push(a.as_ref().to_string());
    args.push(b.as_ref().to_string());
}

fn same(args: &mut Vec<String>, flag: &str, path: impl AsRef<Path>) {
    let s = p(path);
    push(args, flag, &s, &s);
}

/// The `bwrap` options (without the command) for these choices on this computer.
pub fn build_args(profile: &Profile, env: &Env) -> Vec<String> {
    let mut a: Vec<String> = ["--die-with-parent", "--unshare-pid", "--unshare-cgroup-try"].iter().map(|s| s.to_string()).collect();
    if !profile.network {
        a.push("--unshare-net".into());
    }
    a.push("--proc".into());
    a.push("/proc".into());

    // The system, read only. On Arch /bin, /sbin, /lib and /lib64 are links into /usr.
    same(&mut a, "--ro-bind", "/usr");
    for top in ["/bin", "/sbin", "/lib", "/lib64"] {
        if let Some((_, target)) = env.links.iter().find(|(l, _)| l == top) {
            push(&mut a, "--symlink", target, top);
        } else {
            same(&mut a, "--ro-bind-try", top);
        }
    }
    for dir in ["/etc", "/opt"] {
        same(&mut a, if dir == "/etc" { "--ro-bind" } else { "--ro-bind-try" }, dir);
    }
    same(&mut a, "--ro-bind-try", "/sys");
    same(&mut a, "--ro-bind-try", "/var/cache/fontconfig");

    // Devices: a small /dev, plus graphics, and only what was allowed.
    a.push("--dev".into());
    a.push("/dev".into());
    same(&mut a, "--dev-bind-try", "/dev/dri");
    for n in env.dev.iter().filter(|n| n.starts_with("nvidia")) {
        same(&mut a, "--dev-bind-try", format!("/dev/{n}"));
    }
    if profile.camera {
        for n in env.dev.iter().filter(|n| n.starts_with("video") || n.starts_with("media")) {
            same(&mut a, "--dev-bind-try", format!("/dev/{n}"));
        }
    }
    if profile.devices {
        same(&mut a, "--dev-bind-try", "/dev/input");
        same(&mut a, "--dev-bind-try", "/dev/bus/usb");
        for n in env.dev.iter().filter(|n| n.starts_with("hidraw")) {
            same(&mut a, "--dev-bind-try", format!("/dev/{n}"));
        }
    }

    // Temporary space, the display and the desktop's message bus.
    a.push("--tmpfs".into());
    a.push("/tmp".into());
    same(&mut a, "--ro-bind-try", "/tmp/.X11-unix");
    a.push("--tmpfs".into());
    a.push("/run".into());
    a.push("--perms".into());
    a.push("0700".into());
    a.push("--dir".into());
    a.push(p(&env.runtime));
    if let Some(w) = &env.wayland {
        same(&mut a, "--ro-bind-try", env.runtime.join(w));
    }
    same(&mut a, "--ro-bind-try", env.runtime.join("bus"));
    same(&mut a, "--ro-bind-try", "/run/dbus/system_bus_socket");
    same(&mut a, "--ro-bind-try", "/run/systemd/resolve"); // /etc/resolv.conf points here
    if let Some(x) = &env.xauthority {
        same(&mut a, "--ro-bind-try", x);
    }
    if profile.sound {
        same(&mut a, "--ro-bind-try", env.runtime.join("pipewire-0"));
        same(&mut a, "--ro-bind-try", env.runtime.join("pulse"));
    }

    // Your files.
    let home = p(&env.home);
    match profile.home {
        HomeAccess::Chosen => {
            a.push("--tmpfs".into());
            a.push(home.clone());
        }
        HomeAccess::ReadOnly => same(&mut a, "--ro-bind", &env.home),
        HomeAccess::Everything => same(&mut a, "--bind", &env.home),
    }
    if profile.home != HomeAccess::Everything {
        for rel in LOOK {
            same(&mut a, "--ro-bind-try", env.home.join(rel));
        }
        for name in profile.own.iter().filter(|n| safe_name(n)) {
            for base in [".config", ".local/share", ".local/state", ".cache"] {
                same(&mut a, "--bind-try", env.home.join(base).join(name));
            }
            for suffix in ["rc", "staterc"] {
                same(&mut a, "--bind-try", env.home.join(".config").join(format!("{name}{suffix}")));
            }
        }
        for f in profile.folders.iter().filter(|f| safe_folder(&f.path)) {
            same(&mut a, if f.write { "--bind-try" } else { "--ro-bind-try" }, &f.path);
        }
    }
    a.push("--chdir".into());
    a.push(home);
    a
}

/// Starts `command` inside the sandbox described by the app's saved choices. Does not return when it works.
/// Returns the exit code for the caller to use when it could not start.
pub fn run(id: &str, command: &[String]) -> i32 {
    use std::os::unix::process::CommandExt;
    if command.is_empty() {
        eprintln!("usage: zohara-settings --sandbox-run LAUNCHER.desktop -- COMMAND...");
        return 2;
    }
    let Some(profile) = load_profile(id) else {
        eprintln!("No Restricted mode choices are saved for {id}.");
        notify("Restricted mode", &format!("The choices for this app are missing, so it was not started. Open Settings > Apps to turn Restricted mode off or set it up again."));
        return 1;
    };
    if !Path::new("/usr/bin/bwrap").exists() {
        notify("Restricted mode", "The sandbox program (bubblewrap) is not installed, so the app was not started. Turn Restricted mode off in Settings > Apps, or install bubblewrap.");
        return 1;
    }
    let mut cmd = std::process::Command::new("/usr/bin/bwrap");
    cmd.args(build_args(&profile, &Env::real())).arg("--").args(command);
    if std::env::var("ZOHARA_SANDBOX_DRY").is_ok() {
        println!("{:?}", cmd);
        return 0;
    }
    let err = cmd.exec(); // only returns on failure
    eprintln!("Could not start the sandbox: {err}");
    notify("Restricted mode", "The app could not be started in the sandbox.");
    1
}

fn notify(title: &str, body: &str) {
    let _ = std::process::Command::new("notify-send").args(["-a", "Zohara Settings", "-i", "dialog-warning", title, body]).status();
}

#[cfg(test)]
mod tests {
    use super::*;

    const KATE: &str = "[Desktop Entry]\nType=Application\nName=Kate\nExec=kate -b %U\nIcon=kate\nDBusActivatable=true\n\n[Desktop Action new]\nName=New window\nExec=kate --new %U\n";

    #[test]
    fn every_command_of_a_launcher_goes_through_the_sandbox_and_comes_back_unchanged() {
        let on = rewrite_desktop(KATE, "org.kde.kate.desktop", true);
        let execs: Vec<&str> = on.lines().filter(|l| l.starts_with("Exec=")).collect();
        assert_eq!(execs.len(), 2);
        assert!(execs.iter().all(|l| l.starts_with("Exec=/usr/bin/zohara-settings --sandbox-run org.kde.kate.desktop -- ")));
        assert!(execs[0].ends_with("-- kate -b %U") && execs[1].ends_with("-- kate --new %U"), "field codes stay: {execs:?}");
        assert!(is_wrapped(&on));
        assert!(on.contains("DBusActivatable=false"), "a D-Bus started app would skip the launcher");
        // Doing it twice changes nothing more.
        assert_eq!(rewrite_desktop(&on, "org.kde.kate.desktop", true), on);
        // Off again: the original lines.
        let off = rewrite_desktop(&on, "org.kde.kate.desktop", false);
        assert_eq!(off.trim_end(), KATE.trim_end());
        assert!(!is_wrapped(&off));
    }

    #[test]
    fn a_different_launchers_wrapper_is_not_confused() {
        let on = rewrite_desktop("[Desktop Entry]\nExec=a\n", "a.desktop", true);
        let off_wrong = rewrite_desktop(&on, "b.desktop", false);
        assert!(off_wrong.contains("--sandbox-run a.desktop"), "only the launcher's own wrapper is undone");
    }

    #[test]
    fn unsafe_launcher_ids_and_folders_are_refused() {
        assert!(safe_id("org.kde.kate.desktop") && safe_id("zohara-appimage-x.desktop"));
        for bad in ["", "../x.desktop", "a/b.desktop", "a b.desktop", "x", ".hidden.desktop", "a;b.desktop"] {
            assert!(!safe_id(bad), "{bad:?}");
        }
        assert!(safe_folder("/home/a/Games") && safe_folder("/mnt/data"));
        for bad in ["", "/", "relative", "/a/../etc", "/a\nb", "~/x"] {
            assert!(!safe_folder(bad), "{bad:?}");
        }
    }

    #[test]
    fn choices_are_saved_and_unsafe_parts_are_dropped_on_the_way() {
        let p = Profile { own: vec!["kate".into(), "../etc".into(), "a b".into()], folders: vec![Folder { path: "/data".into(), write: true }, Folder { path: "/".into(), write: true }], ..Default::default() };
        let text = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&text).unwrap(), p);
        // Old or partial files still load with the safe defaults.
        let d: Profile = serde_json::from_str("{}").unwrap();
        assert!(d.network && d.sound && !d.camera && !d.devices && d.home == HomeAccess::Chosen);
    }

    fn env() -> Env {
        Env {
            home: "/home/me".into(),
            runtime: "/run/user/1000".into(),
            wayland: Some("wayland-0".into()),
            xauthority: Some("/run/user/1000/xauth_x".into()),
            links: vec![("/bin".into(), "usr/bin".into()), ("/sbin".into(), "usr/bin".into()), ("/lib".into(), "usr/lib".into()), ("/lib64".into(), "usr/lib".into())],
            dev: vec!["null".into(), "dri".into(), "nvidia0".into(), "nvidiactl".into(), "video0".into(), "media0".into(), "hidraw3".into(), "input".into(), "sda".into()],
        }
    }

    fn has(args: &[String], seq: &[&str]) -> bool {
        args.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(a, b)| a == b))
    }

    #[test]
    fn the_default_sandbox_hides_the_home_folder_the_camera_and_usb_but_keeps_the_internet_and_sound() {
        let a = build_args(&Profile::default(), &env());
        assert!(!a.contains(&"--unshare-net".to_string()));
        assert!(has(&a, &["--tmpfs", "/home/me"]), "the home folder is hidden");
        assert!(!a.iter().any(|x| x == "/dev/video0" || x == "/dev/media0"), "no camera");
        assert!(!a.iter().any(|x| x.starts_with("/dev/input") || x.starts_with("/dev/hidraw") || x.starts_with("/dev/bus")), "no USB or controllers");
        assert!(a.iter().any(|x| x == "/dev/nvidia0") && has(&a, &["--dev-bind-try", "/dev/dri", "/dev/dri"]), "graphics still work");
        assert!(has(&a, &["--ro-bind-try", "/run/user/1000/pipewire-0", "/run/user/1000/pipewire-0"]), "sound");
        assert!(has(&a, &["--ro-bind-try", "/run/user/1000/wayland-0", "/run/user/1000/wayland-0"]) && has(&a, &["--ro-bind-try", "/run/user/1000/bus", "/run/user/1000/bus"]));
        assert!(has(&a, &["--symlink", "usr/bin", "/bin"]) && has(&a, &["--ro-bind", "/usr", "/usr"]) && has(&a, &["--ro-bind", "/etc", "/etc"]));
        assert!(!a.iter().any(|x| x == "/dev/sda"), "disks are never shown");
        assert_eq!(a.last().map(String::as_str), Some("/home/me"), "ends with --chdir home");
    }

    #[test]
    fn each_choice_changes_exactly_what_it_says() {
        let mut p = Profile { network: false, camera: true, devices: true, sound: false, home: HomeAccess::ReadOnly, own: vec!["kate".into()], folders: vec![Folder { path: "/data/games".into(), write: true }, Folder { path: "/mnt/docs".into(), write: false }, Folder { path: "/".into(), write: true }], ..Default::default() };
        let a = build_args(&p, &env());
        assert!(a.contains(&"--unshare-net".to_string()), "internet off");
        assert!(a.iter().any(|x| x == "/dev/video0") && a.iter().any(|x| x == "/dev/hidraw3") && has(&a, &["--dev-bind-try", "/dev/input", "/dev/input"]));
        assert!(!a.iter().any(|x| x.ends_with("pipewire-0")), "sound off");
        assert!(has(&a, &["--ro-bind", "/home/me", "/home/me"]), "home read only");
        assert!(has(&a, &["--bind-try", "/home/me/.config/kate", "/home/me/.config/kate"]), "its own settings stay writable");
        assert!(has(&a, &["--bind-try", "/data/games", "/data/games"]) && has(&a, &["--ro-bind-try", "/mnt/docs", "/mnt/docs"]));
        assert!(!a.windows(3).any(|w| w[1] == "/" && w[2] == "/"), "the whole disk can never be added");
        p.home = HomeAccess::Everything;
        let all = build_args(&p, &env());
        assert!(has(&all, &["--bind", "/home/me", "/home/me"]));
        assert!(!all.iter().any(|x| x == "/data/games"), "no extra binds when everything is visible anyway");
    }

    #[test]
    fn turning_it_on_and_off_leaves_the_system_launcher_alone_and_cleans_up() {
        let root = std::env::temp_dir().join(format!("zohara-sbx-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (apps, cfg, sys) = (root.join("apps"), root.join("config"), root.join("sys"));
        std::fs::create_dir_all(&sys).unwrap();
        let sys_launcher = sys.join("org.kde.kate.desktop");
        std::fs::write(&sys_launcher, KATE).unwrap();

        let id = "org.kde.kate.desktop";
        assert!(!is_enabled_in(&apps, id));
        enable_in(&apps, &cfg, id, &sys_launcher, &Profile { network: false, own: vec!["kate".into()], ..Default::default() }).unwrap();
        assert!(is_enabled_in(&apps, id));
        assert!(!load_profile_in(&cfg, id).unwrap().network);
        assert_eq!(std::fs::read_to_string(&sys_launcher).unwrap(), KATE, "the system launcher is never touched");
        let mine = std::fs::read_to_string(apps.join(id)).unwrap();
        assert!(mine.contains("--sandbox-run org.kde.kate.desktop -- kate -b %U"));

        disable_in(&apps, id, &sys_launcher).unwrap();
        assert!(!is_enabled_in(&apps, id));
        assert!(!apps.join(id).exists(), "back to the system launcher: our copy is removed");
        assert!(load_profile_in(&cfg, id).is_some(), "the choices are kept for next time");

        // A copy with another change (a graphics choice) keeps that change when Restricted mode goes off.
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join(id), format!("{KATE}PrefersNonDefaultGPU=true\n")).unwrap();
        enable_in(&apps, &cfg, id, &sys_launcher, &Profile::default()).unwrap();
        disable_in(&apps, id, &sys_launcher).unwrap();
        let kept = std::fs::read_to_string(apps.join(id)).unwrap();
        assert!(kept.contains("PrefersNonDefaultGPU=true") && kept.contains("Exec=kate -b %U") && !kept.contains("sandbox-run"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Real bubblewrap: `cargo test sandbox::tests::live_ -- --ignored --test-threads=1 --nocapture`.
    /// Uses a marker file and a folder inside the real home (removed afterwards); nothing else is touched.
    #[test]
    #[ignore]
    fn live_the_sandbox_really_hides_files_blocks_the_network_and_keeps_own_settings() {
        use std::process::Command;
        if !Path::new("/usr/bin/bwrap").exists() {
            return;
        }
        let real = Env::real();
        let home = real.home.clone();
        let marker = home.join(".zohara-sbx-live-marker");
        let own = home.join(".config/zohara-sbx-live");
        let shared = home.join("zohara-sbx-live-shared");
        std::fs::write(&marker, "secret").unwrap();
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("note.txt"), "hello").unwrap();

        let sh = |p: &Profile, script: &str| -> (bool, String) {
            let o = Command::new("/usr/bin/bwrap").args(build_args(p, &real)).arg("--").args(["sh", "-c", script]).output().unwrap();
            (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
        };
        let base = Profile { own: vec!["zohara-sbx-live".into()], folders: vec![Folder { path: shared.to_string_lossy().to_string(), write: false }], ..Default::default() };
        let m = marker.to_string_lossy().to_string();

        // The default: the marker is hidden, the program still runs, the system is read only.
        let (ok, out) = sh(&base, &format!("echo started; test ! -e {m} && echo hidden; ls /usr/bin/sh >/dev/null && echo system-ok; touch /usr/x 2>&1 || echo usr-readonly"));
        println!("default: {out}");
        assert!(ok && out.contains("started") && out.contains("hidden") && out.contains("system-ok") && out.contains("usr-readonly"), "{out}");

        // Its own settings folder is writable and the write is visible outside; the read-only folder can be read but not written.
        let (ok, out) = sh(&base, &format!("echo kept > {}/saved && cat {}/note.txt && (echo no > {}/new 2>&1 || echo shared-readonly)", own.display(), shared.display(), shared.display()));
        println!("own+shared: {out}");
        assert!(ok && out.contains("hello") && out.contains("shared-readonly"), "{out}");
        assert_eq!(std::fs::read_to_string(own.join("saved")).unwrap().trim(), "kept", "the app's own settings are really saved");
        assert!(!shared.join("new").exists());

        // Internet off: only the loopback interface exists; on: the real ones are there.
        // (/proc/net/dev follows the program's own network space; /sys would still show the host's names.)
        let ifaces = "tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ' | sort | tr '\\n' ' '";
        let (_, off) = sh(&Profile { network: false, ..base.clone() }, ifaces);
        let (_, on) = sh(&base, ifaces);
        println!("net off: {off:?} on: {on:?}");
        assert_eq!(off.trim(), "lo", "{off}");
        assert!(on.split_whitespace().count() > 1, "with the internet allowed the real interfaces are there: {on}");

        // Camera and controllers only when allowed (/dev/video0 exists on this laptop only if it has a webcam).
        let (_, cam_off) = sh(&base, "ls /dev | grep -c '^video' || true");
        assert_eq!(cam_off.trim(), "0");
        let (_, disks) = sh(&Profile { devices: true, camera: true, ..base.clone() }, "ls /dev | grep -c '^sd\\|^nvme' || true");
        assert_eq!(disks.trim(), "0", "disks are never shown even with devices allowed");

        // Everything: the marker is visible.
        let (ok, out) = sh(&Profile { home: HomeAccess::Everything, ..base.clone() }, &format!("cat {m}"));
        assert!(ok && out.trim() == "secret", "{out}");
        let (ok, out) = sh(&Profile { home: HomeAccess::ReadOnly, ..base.clone() }, &format!("cat {m} && (echo x > {}/.zohara-sbx-live-new 2>&1 || echo home-readonly)", home.display()));
        assert!(ok && out.contains("secret") && out.contains("home-readonly"), "{out}");

        let _ = std::fs::remove_file(&marker);
        let _ = std::fs::remove_dir_all(&own);
        let _ = std::fs::remove_dir_all(&shared);
    }
}
