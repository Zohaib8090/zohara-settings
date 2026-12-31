//! Zohara's own desktop. Its settings are three things:
//!
//! * `~/.config/zohara/compositor.toml`: the compositor looks at it every second. It refuses the whole file for one key it does
//!   not know, so after a change its answer is waited for (`zohara-settings-notice` in the runtime directory), and a file it
//!   refuses is put back as it was.
//! * `~/.config/zohara/desktop.toml`: the shell's bars and look.
//! * What the compositor has switched on now (night light, sticky keys, text size), over its control socket.

use super::{toml_file, toml_file::Change, Place, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// The compositor reads no more than this.
const MOST_BYTES: usize = 64 * 1024;
/// It looks at the file every second.
const PATIENCE: Duration = Duration::from_millis(3500);
const STEP: Duration = Duration::from_millis(100);

/// Two rows changed at the same moment must not write over each other.
static WRITING: Mutex<()> = Mutex::new(());

fn config(name: &str) -> PathBuf {
    config_dir().join("zohara").join(name)
}

fn config_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = tests::folder() {
        return d;
    }
    match std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(d) if d.is_absolute() => d,
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"),
    }
}

/// The compositor's file.
pub fn compositor_file() -> PathBuf {
    config("compositor.toml")
}

/// Where the shell keeps the bars and the look. Not there until a size was chosen.
pub fn shell_file() -> PathBuf {
    config("desktop.toml")
}

/// A file of this session in the runtime directory: `zohara-access-wayland-1`.
fn runtime(name: &str) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(d) = tests::folder() {
        return Some(d.join(format!("{name}-test-1")));
    }
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let display = std::env::var("WAYLAND_DISPLAY").ok().filter(|d| !d.is_empty() && !d.contains('/'))?;
    Some(dir.join(format!("{name}-{display}")))
}

/// What the compositor says in one of its state files.
pub fn state_file(name: &str) -> Option<String> {
    std::fs::read_to_string(runtime(name)?).ok()
}

/// The bars and the look the desktop comes with, as its package leaves them. A desktop that has this file also answers
/// `zohara-shell --check-settings`; an older one would open a second shell for it.
const SHELL_OWN: &str = "/usr/share/zohara/desktop.toml";

/// The same, but not in the tests: they must say the same on a computer that has the desktop.
fn shell_own() -> &'static Path {
    Path::new(if cfg!(test) { "/nonexistent" } else { SHELL_OWN })
}

/// The shell's file, or what the shell does while nobody has chosen anything.
pub fn shell_text() -> Option<String> {
    let own = || std::fs::read_to_string(shell_own()).ok();
    match std::fs::read_to_string(shell_file()) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => own(),
        Err(_) => None,
    }
}

/// Changes `desktop.toml` with `edit`. The shell is asked first whether it would use the result.
pub fn change_shell(edit: impl Fn(&str) -> Result<String, String>) -> Result<(), String> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let file = shell_file();
    let text = shell_text().ok_or_else(|| format!("{} could not be read.", file.display()))?;
    let new = edit(&text)?;
    if new == text && file.is_file() {
        return Ok(());
    }
    if shell_own().is_file() {
        let dir = file.parent().ok_or("There is no folder for the settings.")?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{} could not be made ({e}).", dir.display()))?;
        let trial = dir.join(format!(".desktop.toml.check.{}", std::process::id()));
        let said = std::fs::write(&trial, &new).and_then(|()| std::process::Command::new("zohara-shell").arg("--check-settings").arg(&trial).output());
        let _ = std::fs::remove_file(&trial);
        let said = said.map_err(|e| format!("The desktop could not be asked about it ({e})."))?;
        if !said.status.success() {
            return Err(format!("The desktop does not take it: {}", String::from_utf8_lossy(&said.stderr).trim()));
        }
    }
    write_whole(&file, &new)
}

pub fn compositor_text() -> String {
    std::fs::read_to_string(config("compositor.toml")).unwrap_or_default()
}

/// Whether this compositor says what it thinks of its settings file. Those that do know every key in `zohara_rows`.
pub fn answers() -> bool {
    runtime("zohara-settings-notice").is_some_and(|p| p.is_file())
}

// ── What is written ────────────────────────────────────────────────────────

/// Written to a new file that takes the old one's place, so nobody reads half of it. A link stays a link.
fn write_whole(path: &Path, text: &str) -> Result<(), String> {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = real.parent().ok_or("There is no folder for the settings.")?;
    let fail = |e: std::io::Error| format!("{} could not be written ({e}).", real.display());
    std::fs::create_dir_all(dir).map_err(fail)?;
    let new = dir.join(format!(".{}.{}", real.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let done = (|| {
        std::fs::write(&new, text)?;
        if let Ok(old) = std::fs::metadata(&real) {
            std::fs::set_permissions(&new, old.permissions())?;
        }
        std::fs::rename(&new, &real)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done.map_err(fail)
}

/// The compositor's answer: `None` while it uses all of the file, else its reason.
#[derive(Debug, Clone, PartialEq)]
pub struct Trouble {
    pub refused: bool,
    pub why: String,
}

pub fn parse_notice(text: &str) -> Option<Trouble> {
    let mut lines = text.lines();
    let refused = match lines.next()?.trim() {
        "refused" => true,
        "partly" => false,
        _ => return None,
    };
    let why = lines.skip(1).collect::<Vec<_>>().join(" ");
    Some(Trouble { refused, why: why.split_whitespace().collect::<Vec<_>>().join(" ") })
}

fn notice() -> Option<(SystemTime, Option<Trouble>)> {
    let path = runtime("zohara-settings-notice")?;
    let when = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    Some((when, parse_notice(&std::fs::read_to_string(&path).ok()?)))
}

/// `(table, key, value)`: `None` takes the key out, so the desktop's own choice counts again.
pub fn change_compositor(changes: &[(&str, &str, Option<Value>)]) -> Result<(), String> {
    change_with(|text| {
        let named: Vec<(Vec<&str>, &str, &Option<Value>)> = changes.iter().map(|(t, k, v)| (t.split('.').collect(), written(text, t, k), v)).collect();
        let list: Vec<Change> = named.iter().map(|(t, k, v)| Change::new(t, k, v.as_ref())).collect();
        toml_file::edit(text, &list)
    })
}

/// `place` may stand in the file under its other name; both at once are refused.
fn written<'a>(text: &str, table: &str, key: &'a str) -> &'a str {
    match (table, key) {
        ("windows", "place") if toml_file::read(text, table, "placement").is_some() => "placement",
        _ => key,
    }
}

/// Changes `compositor.toml` with `edit`, and waits for the compositor to use it.
pub fn change_with(edit: impl Fn(&str) -> Result<String, String>) -> Result<(), String> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = config("compositor.toml");
    let old = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{} could not be read ({e}).", path.display())),
    };
    let before = notice();
    if let Some((_, Some(Trouble { refused: true, why }))) = &before {
        return Err(format!("The desktop refuses {} as it is, so nothing in it counts: {why}", path.display()));
    }
    let text = old.clone().unwrap_or_default();
    let new = edit(&text).map_err(|e| format!("{} was left as it is. {e}", path.display()))?;
    if new == text {
        return Ok(());
    }
    if new.len() > MOST_BYTES {
        return Err(format!("{} would be larger than the desktop reads.", path.display()));
    }
    write_whole(&path, &new)?;
    // an older compositor that says nothing: the file is all that can be checked
    let Some((was, trouble)) = before else { return Ok(()) };
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        std::thread::sleep(STEP);
        let Some((now, said)) = notice() else { continue };
        if now == was {
            continue;
        }
        return match said {
            Some(t) if t.refused || trouble.as_ref() != Some(&t) => {
                match &old {
                    Some(o) => write_whole(&path, o)?,
                    None => std::fs::remove_file(&path).map_err(|e| format!("{} could not be put back ({e}).", path.display()))?,
                }
                Err(format!("The desktop did not take it, so it was put back: {}", t.why))
            }
            _ => Ok(()),
        };
    }
    Err("The change is written, but the desktop has not said that it uses it.".into())
}

/// `None` for the keys the desktop comes with.
pub fn save_shortcut(name: &str, keys: Option<String>) -> Result<(), String> {
    change_compositor(&[("shortcuts", name, keys.map(Value::Text))])
}

/// A line to the compositor's control socket.
pub fn tell(line: &str) -> Result<(), String> {
    let path = runtime("zohara-control").ok_or("Zohara's desktop is not running.")?;
    let socket = std::os::unix::net::UnixDatagram::unbound().map_err(|e| e.to_string())?;
    socket.send_to(line.as_bytes(), &path).map(|_| ()).map_err(|e| format!("Zohara's desktop did not answer ({e})."))
}

// ── Reading and changing rows ──────────────────────────────────────────────

/// `sticky-keys on` in `zohara-access`; the night light has a file of its own, and so has the text size.
pub fn live_value(word: &str, access: &str, night: &str, text_size: &str) -> Option<Value> {
    let on_off = |t: &str| match t.trim() {
        "on" => Some(Value::Bool(true)),
        "off" => Some(Value::Bool(false)),
        _ => None,
    };
    match word {
        "night-light" => on_off(night),
        "text-scale" => text_size.lines().next()?.trim().parse().ok().map(Value::Float),
        "colour-filter" => word_in(access, word).map(|v| Value::Text(v.to_string())),
        _ => word_in(access, word).and_then(on_off),
    }
}

fn word_in<'a>(access: &'a str, word: &str) -> Option<&'a str> {
    access.lines().find_map(|l| l.strip_prefix(word)?.strip_prefix(' ')).map(str::trim)
}

fn live_now(word: &str) -> Option<Value> {
    let file = |n: &str| state_file(n).unwrap_or_default();
    live_value(word, &file("zohara-access"), &file("zohara-night-light"), &file("zohara-text-size"))
}

/// The value of a row in the text of its file: what is written, or what the desktop does without it. `None`: not for this file.
pub fn value_in(text: &str, place: &Place) -> Option<Value> {
    match place {
        Place::Toml { table, key, default, .. } => Some(toml_file::read(text, table, written(text, table, key)).unwrap_or_else(|| default.clone())),
        Place::Shell { path, key, default } => {
            // two bars cannot all go to the same edge: with more than one, each is placed in Desktop sizes
            if (*path, *key) == ("bar", "edge") && toml_file::how_many(text, path) > 1 {
                return None;
            }
            toml_file::read(text, path, key).or_else(|| default.clone())
        }
        Place::Part { part, key, default } => Some(toml_file::read_part(text, part, key)?.unwrap_or_else(|| default.clone())),
        _ => None,
    }
}

/// The text of the file with the row's value in it. An empty text takes the key out: the desktop's own choice counts again.
pub fn with_value(text: &str, place: &Place, value: &Value) -> Result<String, String> {
    let kept = (value.text() != Some("")).then_some(value);
    match place {
        Place::Toml { table, key, .. } => {
            toml_file::edit(text, &[Change::new(&table.split('.').collect::<Vec<_>>(), written(text, table, key), kept)])
        }
        Place::Shell { path, key, .. } => {
            let table: Vec<&str> = path.split('.').collect();
            let mut changes = vec![Change::new(&table, key, kept)];
            // the quiet hours are a pair: the shell refuses one without the other
            let (other, usual) = match *key {
                "quiet_from" => ("quiet_to", Value::from("07:00")),
                "quiet_to" => ("quiet_from", Value::from("22:00")),
                _ => ("", Value::Bool(false)),
            };
            if !other.is_empty() && (kept.is_none() || toml_file::read(text, path, other).is_none()) {
                changes.push(Change::new(&table, other, kept.map(|_| &usual)));
            }
            // the middle menu is the Windows 11 way, where the Start button is in the middle too; the corner has both
            // at the start. The switch for the bar can still be set by itself afterwards.
            if (*path, *key) == ("launcher", "style") {
                let middle = match value.text() {
                    Some("centred") => Some(Value::Bool(true)),
                    Some("grid") => Some(Value::Bool(false)),
                    _ => None,
                };
                if let Some(middle) = middle {
                    changes.push(Change::new(&["taskbar"], "centred", Some(&middle)));
                }
            }
            toml_file::edit(text, &changes)
        }
        Place::Part { part, key, .. } => toml_file::edit_part(text, part, key, kept),
        _ => Err("Not a setting in a file.".into()),
    }
}

#[derive(Default)]
pub struct Reader {
    compositor: Option<String>,
    shell: Option<Option<String>>,
    answers: Option<bool>,
}

impl Reader {
    pub fn read(&mut self, place: &Place) -> Option<Value> {
        match place {
            Place::Toml { new, .. } => {
                if *new && !*self.answers.get_or_insert_with(answers) {
                    return None;
                }
                value_in(self.compositor.get_or_insert_with(compositor_text), place)
            }
            Place::Shell { .. } | Place::Part { .. } => value_in(self.shell.get_or_insert_with(shell_text).as_deref()?, place),
            Place::Live { word } => live_now(word),
            _ => None,
        }
    }
}

pub fn save(place: &Place, value: &Value) -> Result<(), String> {
    match place {
        Place::Toml { .. } => change_with(|text| with_value(text, place, value)),
        Place::Shell { .. } | Place::Part { .. } => change_shell(|text| with_value(text, place, value)),
        Place::Live { word } => {
            let how = match value {
                Value::Bool(b) => if *b { "on" } else { "off" }.to_string(),
                Value::Float(f) => format!("{f:.2}"),
                Value::Text(t) => t.clone(),
                _ => return Err("That cannot be sent to the desktop.".into()),
            };
            tell(&format!("{word} {how}"))?;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                if live_now(word).is_some_and(|now| now.same(value)) {
                    return Ok(());
                }
                std::thread::sleep(STEP);
            }
            Err("Zohara's desktop did not make the change.".into())
        }
        _ => Err("Not a setting of Zohara's desktop.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compositors_answer_is_read() {
        assert_eq!(parse_notice(""), None);
        let t = parse_notice("refused\n/home/me/.config/zohara/compositor.toml\nunknown field `x`,\n  expected one of\n").unwrap();
        assert!(t.refused);
        assert_eq!(t.why, "unknown field `x`, expected one of");
        assert!(!parse_notice("partly\n/x\ngestures.up\n").unwrap().refused);
        assert_eq!(parse_notice("something else\n"), None);
    }

    #[test]
    fn what_is_switched_on_now_is_read_from_the_state_files() {
        let access = "sticky-keys on\nslow-keys off\nmagnifier 2\ncolour-filter grey\nanimations on\n";
        let v = |w| live_value(w, access, "off\n", "1.25\nset\n");
        assert_eq!(v("sticky-keys"), Some(true.into()));
        assert_eq!(v("slow-keys"), Some(false.into()));
        assert_eq!(v("bounce-keys"), None, "a build that does not have it");
        assert_eq!(v("colour-filter"), Some("grey".into()));
        assert_eq!(v("night-light"), Some(false.into()));
        assert_eq!(v("text-scale"), Some(1.25.into()));
        assert_eq!(live_value("night-light", "", "", ""), None);
    }

    #[test]
    fn a_key_with_two_names_keeps_the_one_it_has() {
        assert_eq!(written("[windows]\nplacement = \"center\"\n", "windows", "place"), "placement");
        assert_eq!(written("[windows]\nshake = true\n", "windows", "place"), "place");
        assert_eq!(written("", "power", "lid_close"), "lid_close");
    }

    thread_local! {
        static FOLDER: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    }

    /// The folder that a test uses for the files. Not the environment: that is one for all tests, and they run together.
    pub(super) fn folder() -> Option<PathBuf> {
        FOLDER.with(|f| f.borrow().clone())
    }

    #[test]
    fn a_refused_file_is_put_back_and_a_good_one_stays() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let dir = std::env::temp_dir().join(format!("zohara-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("zohara")).unwrap();
        FOLDER.with(|f| *f.borrow_mut() = Some(dir.clone()));
        let file = dir.join("zohara/compositor.toml");
        let said = dir.join("zohara-settings-notice-test-1");

        // no answer to be had: written, and that is all
        change_compositor(&[("windows", "shake", Some(false.into()))]).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[windows]\nshake = false\n");

        // a stand-in for the compositor: it refuses the key "bad"
        std::fs::write(&said, "").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let (f, s, st) = (file.clone(), said.clone(), stop.clone());
        // read before the thread starts: a slow start would take the first change for how it was
        let mut last = std::fs::read_to_string(&f).unwrap_or_default();
        let looks = std::thread::spawn(move || {
            while !st.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(50));
                let now = std::fs::read_to_string(&f).unwrap_or_default();
                if now != last {
                    // in one go, as the compositor does it: half an answer reads as "taken"
                    let half = s.with_extension("half");
                    std::fs::write(&half, if now.contains("bad") { "refused\n/x\nunknown field `bad`\n" } else { "" }).unwrap();
                    std::fs::rename(&half, &s).unwrap();
                    last = now;
                }
            }
        });
        change_compositor(&[("windows", "shake", Some(true.into()))]).unwrap();
        let good = std::fs::read_to_string(&file).unwrap();
        assert_eq!(good, "[windows]\nshake = true\n");
        let err = change_compositor(&[("windows", "bad", Some(true.into()))]).unwrap_err();
        assert!(err.contains("put back") && err.contains("unknown field"), "{err}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), good);
        std::thread::sleep(Duration::from_millis(200));

        // a file that is refused as it stands is not touched
        std::fs::write(&said, "refused\n/x\nmine\n").unwrap();
        assert!(change_compositor(&[("windows", "shake", Some(false.into()))]).unwrap_err().contains("mine"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), good);

        // the shell's file is only changed where there is one
        let shell = Place::Shell { path: "look", key: "mode", default: None };
        assert_eq!(Reader::default().read(&shell), None);
        assert!(save(&shell, &"light".into()).is_err());
        std::fs::write(dir.join("zohara/desktop.toml"), "schema = 1\n[look]\nmode = \"dark\" # night\n").unwrap();
        save(&shell, &"light".into()).unwrap();
        assert_eq!(Reader::default().read(&shell), Some("light".into()));
        assert!(std::fs::read_to_string(dir.join("zohara/desktop.toml")).unwrap().ends_with("mode = \"light\" # night\n"));

        stop.store(true, Ordering::Relaxed);
        looks.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quiet_hours_come_and_go_as_a_pair() {
        let place = |key| Place::Shell { path: "notifications", key, default: Some("".into()) };
        let on = with_value("schema = 1\n", &place("quiet_from"), &"21:30".into()).unwrap();
        assert_eq!(value_in(&on, &place("quiet_from")), Some("21:30".into()));
        assert_eq!(value_in(&on, &place("quiet_to")), Some("07:00".into()));
        let on = with_value(&on, &place("quiet_to"), &"06:00".into()).unwrap();
        assert_eq!(value_in(&on, &place("quiet_from")), Some("21:30".into()));
        let off = with_value(&on, &place("quiet_from"), &"".into()).unwrap();
        assert!(!off.contains("quiet_"), "{off}");
    }

    #[test]
    fn an_empty_choice_takes_the_key_out() {
        let place = Place::Shell { path: "ui.menu", key: "icon", default: Some("".into()) };
        let set = with_value("schema = 1\n", &place, &40i64.into()).unwrap();
        assert_eq!(value_in(&set, &place), Some(40i64.into()));
        assert_eq!(value_in(&with_value(&set, &place, &"".into()).unwrap(), &place), Some("".into()));
    }
}
