//! Zohara Extensions (repository zohara-extensions): the main switch, which extensions are on, and what each may do.
//!
//! This app writes `~/.config/zohara/extensions.json`; the program that runs the extensions only reads it, and follows a change at once.
//! Off means off: that program ends, with every extension, and the entry that starts it at sign-in is removed. A file that is missing or
//! damaged counts as off on both sides.

use crate::backend::desktop_session::as_administrator;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PACKAGE: &str = "zohara-extensions";
const PROGRAM: &str = "/usr/bin/zohara-extensions";
const AUTOSTART: &str = "[Desktop Entry]
Type=Application
Name=Zohara Extensions
Comment=Runs the extensions that are on in Settings
Exec=/usr/bin/zohara-extensions run
TryExec=/usr/bin/zohara-extensions
NoDisplay=true
";

/// Where everything is.
#[derive(Clone)]
struct Places {
    choices: PathBuf,
    autostart: PathBuf,
    status: PathBuf,
    installed: PathBuf,
    apis: Vec<PathBuf>,
}

impl Places {
    fn usual() -> Self {
        let folder = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = folder("HOME").unwrap_or_else(|| "/nonexistent".into());
        let config = folder("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let runtime = folder("XDG_RUNTIME_DIR").unwrap_or_else(|| "/nonexistent".into());
        Self {
            choices: config.join("zohara/extensions.json"),
            autostart: config.join("autostart/zohara-extensions.desktop"),
            status: runtime.join("zohara-extensions/status.json"),
            installed: "/usr/share/zohara/extensions".into(),
            // the administrator's own takes the place of the system's, as in the program itself
            apis: vec!["/etc/zohara/extensions-api.json".into(), "/usr/share/zohara/extensions-api.json".into()],
        }
    }
}

/// One permission, in the words of the system's own list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub id: String,
    pub title: String,
    pub explain: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub publisher: String,
    pub on: bool,
    /// The permissions it asks for.
    pub asks: BTreeSet<String>,
    /// The ones it has.
    pub allowed: BTreeSet<String>,
    /// The ones that nobody has decided about yet: not here, and not in the Store's window when it was installed. After an update that asks for
    /// more, these are what is new. It goes on without them.
    pub undecided: Vec<String>,
    /// The servers it speaks with, if it uses the internet.
    pub hosts: Vec<String>,
    pub running: bool,
    /// Why it is not running although it is on.
    pub problem: Option<String>,
    /// It is a look for the on-screen keyboard of Zohara's own desktop, and not a program.
    pub theme: Option<Theme>,
}

/// What the list shows of a keyboard theme, for a dark desktop and for a light one. The keyboard itself reads and checks the whole file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Theme {
    pub dark: Option<Sample>,
    pub light: Option<Sample>,
}

/// A few keys in the theme's colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub board: Rgb,
    pub key: Rgb,
    pub letter: Rgb,
    pub special: Rgb,
    pub enter: Rgb,
    pub corner: u8,
}

pub type Rgb = [u8; 3];

/// Everything the pages show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub enabled: bool,
    pub permissions: Vec<Permission>,
    pub extensions: Vec<Extension>,
}

impl Now {
    /// The keyboard themes, by name.
    pub fn themes(&self) -> impl Iterator<Item = &Extension> {
        self.extensions.iter().filter(|e| e.theme.is_some())
    }

    /// The extensions that are programs.
    pub fn programs(&self) -> impl Iterator<Item = &Extension> {
        self.extensions.iter().filter(|e| e.theme.is_none())
    }

    /// The theme in use. If a file has more than one on, the keyboard takes the first by id.
    pub fn theme(&self) -> Option<&Extension> {
        self.themes().filter(|e| e.on).min_by(|a, b| a.id.cmp(&b.id))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Manifest {
    id: String,
    name: String,
    summary: String,
    publisher: String,
    #[serde(default)]
    needs: BTreeMap<String, u32>,
    #[serde(default)]
    can_use: BTreeMap<String, u32>,
    #[serde(default)]
    hosts: Vec<String>,
    keyboard_theme: Option<String>,
}

fn rgb(v: &Value) -> Option<Rgb> {
    let digits = v.as_str()?.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn theme(file: &Path) -> Theme {
    let all = read_json(file).unwrap_or_default();
    let corners = &all["keys"]["corners"];
    // one number for all corners, or four
    let corner = corners.as_u64().or_else(|| corners[0].as_u64()).unwrap_or(8).min(29) as u8;
    let sample = |mode: &str| {
        let c = &all[mode];
        // one colour for all rows, or one for each
        let key = rgb(&c["key"]).or_else(|| rgb(&c["key"][0]))?;
        let special = rgb(&c["special"])?;
        Some(Sample { board: rgb(&c["board"])?, key, letter: rgb(&c["letter"])?, special, enter: rgb(&c["enter"]).unwrap_or(special), corner })
    };
    Theme { dark: sample("dark"), light: sample("light") }
}

fn read_json(file: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// The choices, or an empty file's when there are none that can be read.
fn choices(file: &Path) -> Map<String, Value> {
    match read_json(file) {
        Some(Value::Object(m)) if m.get("format") == Some(&json!(1)) => m,
        _ => Map::from_iter([("format".to_string(), json!(1)), ("enabled".to_string(), json!(false))]),
    }
}

/// Changes one thing in the file and leaves the rest as it is, also what a newer version wrote there.
fn change(file: &Path, how: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
    let mut all = choices(file);
    how(&mut all);
    let text = serde_json::to_string_pretty(&Value::Object(all)).map_err(|e| e.to_string())?;
    write(file, &text)
}

/// Written beside and moved, so that the other program never reads half of it.
fn write(file: &Path, text: &str) -> Result<(), String> {
    let folder = file.parent().ok_or("no folder")?;
    let new = file.with_extension("new");
    std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&new, text)).and_then(|()| std::fs::rename(&new, file)).map_err(|e| format!("{}: {e}", file.display()))
}

fn of<'a>(all: &'a mut Map<String, Value>, id: &str) -> &'a mut Map<String, Value> {
    fn object<'a>(at: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
        let value = at.entry(key).or_insert_with(|| json!({}));
        if !value.is_object() {
            *value = json!({});
        }
        value.as_object_mut().expect("made one above")
    }
    object(object(all, "extensions"), id)
}

fn names(list: &Value) -> BTreeSet<String> {
    list.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

fn allowed(choice: &Value) -> BTreeSet<String> {
    names(&choice["allow"])
}

/// What the person was asked about, whatever the answer. The Store writes `asked` when it installs, and this app when something is decided here.
fn asked(choice: &Value) -> BTreeSet<String> {
    names(&choice["asked"]).union(&allowed(choice)).cloned().collect()
}

fn now_at(p: &Places) -> Now {
    let choices = Value::Object(choices(&p.choices));
    let apis = p.apis.iter().find(|f| f.exists()).and_then(|f| read_json(f)).unwrap_or_default();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let permissions = apis["apis"].as_object().into_iter().flatten();
    let permissions = permissions
        .map(|(id, api)| Permission { id: id.clone(), title: text(&api["permission"]["title"]), explain: text(&api["permission"]["explain"]) })
        .collect();
    let status = read_json(&p.status).unwrap_or_default();
    let folders = std::fs::read_dir(&p.installed).into_iter().flatten().flatten().map(|e| e.path());
    let mut extensions: Vec<Extension> = folders
        .filter_map(|folder| {
            let m: Manifest = serde_json::from_value(read_json(&folder.join("extension.json"))?).ok()?;
            // the program takes only one whose folder has its name
            if folder.file_name()?.to_str()? != m.id {
                return None;
            }
            let (choice, state) = (&choices["extensions"][&m.id], &status["extensions"][&m.id]);
            let asks: BTreeSet<String> = m.needs.into_keys().chain(m.can_use.into_keys()).collect();
            Some(Extension {
                // a name of a file in its folder; anything else has no sample to show
                theme: m.keyboard_theme.map(|file| if file.contains('/') { Theme::default() } else { theme(&folder.join(file)) }),
                on: choice["on"] == json!(true),
                undecided: asks.difference(&asked(choice)).cloned().collect(),
                asks,
                hosts: m.hosts,
                allowed: allowed(choice),
                running: state["running"] == json!(true),
                problem: state["why"].as_str().map(String::from),
                id: m.id,
                name: m.name,
                summary: m.summary,
                publisher: m.publisher,
            })
        })
        .collect();
    extensions.sort_by_key(|e| e.name.to_lowercase());
    Now { enabled: choices["enabled"] == json!(true), permissions, extensions }
}

pub fn now() -> Now {
    now_at(&Places::usual())
}

/// Switches one extension on or off.
pub fn set_on(id: &str, on: bool) -> Result<(), String> {
    change(&Places::usual().choices, |all| {
        of(all, id).insert("on".into(), json!(on));
    })
}

fn set_theme_at(p: &Places, id: Option<&str>) -> Result<(), String> {
    let themes: Vec<String> = now_at(p).themes().map(|e| e.id.clone()).collect();
    change(&p.choices, |all| {
        for theme in themes {
            of(all, &theme).insert("on".into(), json!(Some(theme.as_str()) == id));
        }
    })
}

/// Gives the on-screen keyboard this theme and no other, or its normal look.
pub fn set_theme(id: Option<&str>) -> Result<(), String> {
    set_theme_at(&Places::usual(), id)
}

fn set_allowed_at(file: &Path, id: &str, permissions: &[String], allow: bool) -> Result<(), String> {
    change(file, |all| {
        let choice = of(all, id);
        let mut has = allowed(&Value::Object(choice.clone()));
        for p in permissions {
            if allow {
                has.insert(p.clone());
            } else {
                has.remove(p);
            }
        }
        let mut decided = asked(&Value::Object(choice.clone()));
        decided.extend(permissions.iter().cloned());
        choice.insert("allow".into(), json!(has));
        choice.insert("asked".into(), json!(decided));
    })
}

/// Gives an extension permissions, or takes them back.
pub fn set_allowed(id: &str, permissions: &[String], allow: bool) -> Result<(), String> {
    set_allowed_at(&Places::usual().choices, id, permissions, allow)
}

pub fn is_installed() -> bool {
    Path::new(PROGRAM).is_file()
}

/// Whether the switch can work here: the program is installed, or the channel this computer follows has its package. Until then no page shows
/// anything about extensions. The channel is asked once per run.
pub fn is_offered() -> bool {
    static OFFERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    is_installed()
        || *OFFERED.get_or_init(|| {
            Command::new("pacman").args(["-Si", PACKAGE]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
        })
}

/// The main switch. On installs the program the first time; the package lists already on the computer are used, as for the desktop.
pub fn set_enabled(on: bool) -> Result<(), String> {
    let p = Places::usual();
    if !on {
        return turn_off(&p, Duration::from_secs(4));
    }
    if !is_installed() {
        as_administrator(&["pacman", "-S", "--needed", "--noconfirm", PACKAGE])?;
        if !is_installed() {
            return Err("It was installed, but its program is missing.".into());
        }
    }
    turn_on(&p)?;
    start();
    Ok(())
}

fn turn_on(p: &Places) -> Result<(), String> {
    write(&p.autostart, AUTOSTART)?;
    change(&p.choices, |all| {
        all.insert("enabled".into(), json!(true));
    })
}

/// The program sees the file change and ends itself with all extensions. It is an error if it is still there after `patience`.
fn turn_off(p: &Places, patience: Duration) -> Result<(), String> {
    change(&p.choices, |all| {
        all.insert("enabled".into(), json!(false));
    })?;
    if let Err(e) = std::fs::remove_file(&p.autostart) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("{}: {e}", p.autostart.display()));
        }
    }
    let until = Instant::now() + patience;
    while p.status.exists() && is_running() {
        if Instant::now() > until {
            return Err("It is off, but something is still running. Sign out to end it.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Whether a process of this person is the program.
fn is_running() -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|p| {
        // an update replaces the file of a program that still runs
        std::fs::read_link(p.path().join("exe")).is_ok_and(|exe| exe.to_string_lossy().trim_end_matches(" (deleted)") == PROGRAM)
    })
}

/// Starts it for this session; the next sign-in does it by itself. A second one ends by itself.
fn start() {
    let started = Command::new("setsid").args(["-f", PROGRAM, "run"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if let Err(e) = started {
        log::warn!("extensions: {e}");
    }
}

/// The Store on its Extensions page.
pub fn open_store() {
    if let Ok(mut child) = Command::new("zohara-store").args(["--page", "extensions"]).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOUCH: &str = "os.zohara.touch-controls";

    fn places(name: &str) -> Places {
        let root = std::env::temp_dir().join(format!("zs-extensions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Places {
            choices: root.join("config/extensions.json"),
            autostart: root.join("autostart/zohara-extensions.desktop"),
            status: root.join("run/status.json"),
            installed: root.join("installed"),
            apis: vec![root.join("etc.json"), root.join("api.json")],
        };
        let folder = p.installed.join(TOUCH);
        std::fs::create_dir_all(&folder).unwrap();
        // as the package has it
        std::fs::write(
            folder.join("extension.json"),
            r#"{"format":1,"id":"os.zohara.touch-controls","name":"Touch controls","summary":"Buttons","publisher":"Zohara","version":"0.1.0","run":"touch-controls","needs":{"overlay":1,"keys":1}}"#,
        )
        .unwrap();
        std::fs::write(&p.apis[1], r#"{"format":1,"apis":{"overlay":{"permission":{"title":"Show controls","explain":"Draws"},"versions":{}},"keys":{"permission":{"title":"Press keys","explain":"Presses"},"versions":{}}}}"#).unwrap();
        p
    }

    fn set(p: &Places, on: bool) {
        change(&p.choices, |all| {
            of(all, TOUCH).insert("on".into(), json!(on));
        })
        .unwrap();
    }

    #[test]
    fn everything_starts_off() {
        let p = places("off");
        let now = now_at(&p);
        assert!(!now.enabled);
        assert_eq!(now.permissions.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Press keys", "Show controls"]);
        let touch = &now.extensions[0];
        assert!(!touch.on && touch.allowed.is_empty() && !touch.running);
        assert_eq!(touch.asks.iter().collect::<Vec<_>>(), ["keys", "overlay"]);
        for damaged in ["", "[]", "{", r#"{"format":2,"enabled":true}"#] {
            write(&p.choices, damaged).unwrap();
            assert!(!now_at(&p).enabled, "{damaged}");
        }
    }

    #[test]
    fn the_file_is_what_the_program_reads() {
        let p = places("file");
        turn_on(&p).unwrap();
        set(&p, true);
        set_allowed_at(&p.choices, TOUCH, &["overlay".into(), "keys".into()], true).unwrap();
        // word for word the example in docs/ARCHITECTURE.md of zohara-extensions
        assert_eq!(read_json(&p.choices).unwrap(), json!({"format": 1, "enabled": true, "extensions": {TOUCH: {"on": true, "allow": ["keys", "overlay"], "asked": ["keys", "overlay"]}}}));
        assert!(std::fs::read_to_string(&p.autostart).unwrap().contains("Exec=/usr/bin/zohara-extensions run"));
    }

    #[test]
    fn off_removes_what_starts_it_and_keeps_the_rest() {
        let p = places("rest");
        write(&p.choices, r#"{"format":1,"enabled":true,"later":{"a":1},"extensions":{"os.zohara.touch-controls":{"on":true,"allow":["keys","sound"],"later":2}}}"#).unwrap();
        write(&p.autostart, AUTOSTART).unwrap();
        set_allowed_at(&p.choices, TOUCH, &["keys".into()], false).unwrap();
        turn_off(&p, Duration::ZERO).unwrap();
        assert!(!p.autostart.exists());
        turn_off(&p, Duration::ZERO).unwrap();
        assert_eq!(
            read_json(&p.choices).unwrap(),
            json!({"format": 1, "enabled": false, "later": {"a": 1}, "extensions": {TOUCH: {"on": true, "allow": ["sound"], "asked": ["keys", "sound"], "later": 2}}})
        );
    }

    /// The Store asked before it installed; an update that wants more is another matter.
    #[test]
    fn only_what_was_never_asked_is_a_question() {
        let p = places("asked");
        let undecided = |p: &Places| now_at(p).extensions[0].undecided.join(" ");
        assert_eq!(undecided(&p), "keys overlay");
        // the Store's window, with one of them switched off there
        write(&p.choices, r#"{"format":1,"enabled":true,"extensions":{"os.zohara.touch-controls":{"on":false,"allow":["overlay"],"asked":["keys","overlay"]}}}"#).unwrap();
        assert_eq!(undecided(&p), "");
        let file = p.installed.join(TOUCH).join("extension.json");
        let more = std::fs::read_to_string(&file).unwrap().replace(r#""keys":1}"#, r#""keys":1,"network":1},"hosts":["example.org"]"#);
        std::fs::write(&file, more).unwrap();
        assert_eq!((undecided(&p), now_at(&p).extensions[0].hosts.join(" ")), ("network".into(), "example.org".into()));
        assert!(!now_at(&p).extensions[0].allowed.contains("network"), "it does not have it until somebody says so");
        set_allowed_at(&p.choices, TOUCH, &["network".into()], false).unwrap();
        assert_eq!(undecided(&p), "", "no is an answer too");
        // from before the Store asked: what it has was decided
        write(&p.choices, r#"{"format":1,"enabled":true,"extensions":{"os.zohara.touch-controls":{"on":true,"allow":["keys","overlay"]}}}"#).unwrap();
        assert_eq!(undecided(&p), "network");
    }

    #[test]
    fn one_keyboard_theme_at_a_time() {
        let p = places("themes");
        let install = |name: &str, colours: &str| {
            let folder = p.installed.join(format!("os.zohara.keyboard-{name}"));
            std::fs::create_dir_all(&folder).unwrap();
            let about = json!({"format": 1, "id": format!("os.zohara.keyboard-{name}"), "name": name, "summary": "A look", "publisher": "Zohara", "version": "1.0", "keyboard-theme": "theme.json"});
            std::fs::write(folder.join("extension.json"), about.to_string()).unwrap();
            std::fs::write(folder.join("theme.json"), format!(r#"{{"format":1,"keys":{{"corners":[20,6,20,6]}},"dark":{colours}}}"#)).unwrap();
        };
        install("a", r##"{"board":"#010203","key":["#040506","#000000","#000000"],"letter":"#ffffff","special":"#070809"}"##);
        install("b", "7");
        let now = now_at(&p);
        assert_eq!((now.themes().count(), now.programs().count(), now.theme()), (2, 1, None));
        let sample = Sample { board: [1, 2, 3], key: [4, 5, 6], letter: [255; 3], special: [7, 8, 9], enter: [7, 8, 9], corner: 20 };
        assert_eq!(now.extensions[0].theme, Some(Theme { dark: Some(sample), light: None }));
        assert_eq!(now.extensions[1].theme, Some(Theme::default()), "a damaged one is still in the list");

        set(&p, true);
        let chosen = |p: &Places| now_at(p).theme().map(|e| e.name.clone());
        for name in ["a", "b", "a"] {
            set_theme_at(&p, Some(&format!("os.zohara.keyboard-{name}"))).unwrap();
            assert_eq!(chosen(&p).as_deref(), Some(name));
            assert_eq!(now_at(&p).themes().filter(|e| e.on).count(), 1);
        }
        set_theme_at(&p, None).unwrap();
        assert_eq!(chosen(&p), None);
        assert!(now_at(&p).programs().all(|e| e.on), "the others are left as they are");
    }

    #[test]
    fn what_runs_and_why_not() {
        let p = places("runs");
        write(&p.status, r#"{"format":1,"extensions":{"os.zohara.touch-controls":{"running":false,"why":"It stopped 3 times in a minute"}},"apis":{}}"#).unwrap();
        assert_eq!(now_at(&p).extensions[0].problem.as_deref(), Some("It stopped 3 times in a minute"));
        // a folder with another name is not an extension
        std::fs::rename(p.installed.join(TOUCH), p.installed.join("other")).unwrap();
        assert!(now_at(&p).extensions.is_empty());
    }
}
