//! The settings of the desktops that are not Plasma, in one form: a row says what it is called, what it can be, and *where* the
//! desktop itself keeps it. `pages::native` draws the rows; this part reads and changes the values.
//!
//! * Cinnamon keeps them in GSettings (`gsettings`), Xfce in xfconf (`xfconf-query`), Zohara's own desktop in
//!   `~/.config/zohara/compositor.toml`, `desktop.toml` and what its compositor answers while it runs.
//! * A place that is not on this computer (an older version, a part that is not installed) loads as nothing, and the page leaves
//!   the row out. A change is read back from the desktop: a row never says "changed" when nothing was.
//!
//! Loading and saving start programs or wait for the desktop: call them off the UI thread.

pub mod cinnamon;
pub mod cinnamon_rows;
pub mod installed;
pub mod keys;
pub mod muffin;
pub mod screens;
pub mod terminal;
pub mod toml_file;
pub mod xfce;
pub mod xfce_rows;
pub mod zohara;
pub mod zohara_rows;

use crate::backend::desktop_env::Desktop;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    List(Vec<String>),
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.to_string())
    }
}

impl Value {
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }
    /// Equal as the desktop sees it: 1 and 1.0 are the same number, and a fraction may come back a hair different.
    pub fn same(&self, other: &Value) -> bool {
        match (self.number(), other.number()) {
            (Some(a), Some(b)) => (a - b).abs() < 0.0051,
            _ => self == other,
        }
    }
}

/// Where a value is kept.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// Cinnamon: a key of a GSettings schema.
    Gs { schema: &'static str, key: &'static str },
    /// Cinnamon's panels: a list with one `ID:VALUE` (or `ID:MONITOR:VALUE`) for each panel; all panels are changed together.
    GsPanels { key: &'static str },
    /// Cinnamon's hot corners: `ACTION:HOVER:DELAY` for each corner, counted from the top left.
    GsCorner { corner: usize },
    /// Xfce: a property of an xfconf channel, its type, and what the desktop does while it is not set.
    Xf { channel: &'static str, prop: String, ty: &'static str, default: Value },
    /// Xfce's wallpaper: `last-image` or `image-style` of every screen and workspace, changed together.
    XfPictures { what: &'static str, ty: &'static str, default: Value },
    /// Zohara's compositor: a key of `compositor.toml`. `new`: older builds refuse the whole file for it, so it is only offered
    /// where the compositor answers what it thinks of the file.
    Toml { table: &'static str, key: &'static str, default: Value, new: bool },
    /// Zohara's shell: a key of `desktop.toml`, which exists once a look or a size was chosen.
    Shell { path: &'static str, key: &'static str, default: Option<Value> },
    /// Zohara's shell: a key of the parts of one kind (`[[bar.part]]` with this `type`), on every bar. Only there while such a
    /// part is on a bar.
    Part { part: &'static str, key: &'static str, default: Value },
    /// Zohara's compositor while it runs: a line of its state file, changed over its control socket.
    Live { word: &'static str },
}

/// What a row can be set to.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Switch { on: Value, off: Value },
    /// Names a person reads, and the values behind them.
    Choice(Vec<(String, Value)>),
    /// `scale`: the stored number is the shown one times this (minutes shown, seconds stored).
    Number { min: f64, max: f64, step: f64, scale: f64, whole: bool },
    /// Shown as a slider, with the names of its two ends.
    Slider { min: f64, max: f64, step: f64, ends: (&'static str, &'static str) },
    Text,
    /// A font and its size: `Sans 10`.
    Font,
    /// A picture file; `uri`: stored as `file://...`.
    Picture { uri: bool },
    /// A folder, chosen or switched off (empty).
    Folder,
    /// `#rrggbb`.
    Colour,
    /// Several names, written with commas between them.
    Names,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub note: String,
    pub kind: Kind,
    pub place: Place,
}

/// A program that has to be there for a section to do anything.
#[derive(Debug, Clone, PartialEq)]
pub struct Needs {
    pub program: &'static str,
    /// What the section says instead when it is not.
    pub without: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub note: String,
    pub rows: Vec<Row>,
    pub needs: Option<Needs>,
}

impl Section {
    pub fn needs(mut self, program: &'static str, without: &'static str) -> Self {
        self.needs = Some(Needs { program, without });
        self
    }
}

// ── Writing the tables short ───────────────────────────────────────────────

pub fn section(title: &str, note: &str, rows: Vec<Row>) -> Section {
    Section { title: title.into(), note: note.into(), rows, needs: None }
}

pub fn row(title: &str, note: &str, kind: Kind, place: Place) -> Row {
    Row { title: title.into(), note: note.into(), kind, place }
}

pub fn switch(title: &str, note: &str, place: Place) -> Row {
    row(title, note, Kind::Switch { on: true.into(), off: false.into() }, place)
}

/// On where the desktop's own setting says off ("Reduce animations").
pub fn switch_not(title: &str, note: &str, place: Place) -> Row {
    row(title, note, Kind::Switch { on: false.into(), off: true.into() }, place)
}

pub fn choice<V: Into<Value> + Clone>(title: &str, note: &str, options: &[(&str, V)], place: Place) -> Row {
    row(title, note, Kind::Choice(options.iter().map(|(l, v)| (l.to_string(), v.clone().into())).collect()), place)
}

pub fn number(title: &str, note: &str, (min, max, step): (f64, f64, f64), place: Place) -> Row {
    let whole = step.fract() == 0.0;
    row(title, note, Kind::Number { min, max, step, scale: 1.0, whole }, place)
}

pub fn slider(title: &str, note: &str, (min, max, step): (f64, f64, f64), ends: (&'static str, &'static str), place: Place) -> Row {
    row(title, note, Kind::Slider { min, max, step, ends }, place)
}

/// A size that the desktop chooses by itself while nothing is set: the empty text takes the key out of the file.
pub fn sizes(title: &str, note: &str, unset: &str, found: &[i64], place: Place) -> Row {
    let mut options: Vec<(String, Value)> = vec![(unset.into(), "".into())];
    options.extend(found.iter().map(|n| (n.to_string(), (*n).into())));
    row(title, note, Kind::Choice(options), place)
}

/// Names of files or folders, which are their own values. `default` is always one of them.
pub fn names(title: &str, note: &str, found: Vec<String>, default: &str, place: Place) -> Row {
    let mut found = found;
    if !found.iter().any(|n| n == default) {
        found.push(default.to_string());
        found.sort();
    }
    row(title, note, Kind::Choice(found.into_iter().map(|n| (n.clone(), Value::Text(n))).collect()), place)
}

/// Every half hour of the day, on a 24-hour clock; `value` makes the stored form of an hour and its minutes.
pub fn clock(title: &str, note: &str, value: impl Fn(u32, u32) -> Value, place: Place) -> Row {
    let halves = (0..48).map(|i| (i / 2, i % 2 * 30));
    row(title, note, Kind::Choice(halves.map(|(h, m)| (format!("{h:02}:{m:02}"), value(h, m))).collect()), place)
}

/// "Never" and a few times, stored as a number of `unit` (60: seconds, 1: minutes).
pub fn times(title: &str, note: &str, minutes: &[i64], unit: i64, place: Place) -> Row {
    let mut options: Vec<(String, Value)> = vec![("Never".into(), 0i64.into())];
    options.extend(minutes.iter().map(|m| {
        let label = match m {
            1 => "1 minute".to_string(),
            60 => "1 hour".to_string(),
            m if m % 60 == 0 => format!("{} hours", m / 60),
            m => format!("{m} minutes"),
        };
        (label, (m * unit).into())
    }));
    row(title, note, Kind::Choice(options), place)
}

// ── Pages ──────────────────────────────────────────────────────────────────

/// The sections of a page (its label in `PAGES`) on `desktop`. Empty: that desktop has nothing of its own for the page.
pub fn sections(desktop: Desktop, page: &str) -> Vec<Section> {
    match desktop {
        Desktop::Plasma => Vec::new(),
        Desktop::Cinnamon => cinnamon_rows::sections(page),
        Desktop::Xfce => xfce_rows::sections(page),
        Desktop::Zohara => zohara_rows::sections(page),
    }
}

/// Pages a desktop can have sections for.
pub const PAGES: [&str; 13] = [
    "Display", "Sound", "Notifications", "Power & battery", "Personalization", "Mouse", "Touchpad", "Keyboard", "Accessibility",
    "Time & language", "Privacy & security", "Network & internet", "Accounts",
];

pub fn program_exists(name: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin".into());
    std::env::split_paths(&path).any(|d| d.join(name).is_file())
}

/// The values the desktop has now, in the order of `places`; `None` for a place this computer does not have.
pub fn load(places: &[Place]) -> Vec<Option<Value>> {
    let mut cinnamon = cinnamon::Reader::default();
    let mut xfce = xfce::Reader::default();
    let mut zohara = zohara::Reader::default();
    places
        .iter()
        .map(|p| match p {
            Place::Gs { .. } | Place::GsPanels { .. } | Place::GsCorner { .. } => cinnamon.read(p),
            Place::Xf { channel, prop, default, .. } => xfce.read(channel, prop, default),
            Place::XfPictures { what, default, .. } => xfce.read_pictures(what, default),
            Place::Toml { .. } | Place::Shell { .. } | Place::Part { .. } | Place::Live { .. } => zohara.read(p),
        })
        .collect()
}

/// Changes one value and makes sure that the desktop has it. The error is a sentence for the person.
pub fn save(place: &Place, value: &Value) -> Result<(), String> {
    match place {
        Place::Gs { .. } | Place::GsPanels { .. } | Place::GsCorner { .. } => cinnamon::save(place, value),
        Place::Xf { channel, prop, ty, .. } => xfce::save(channel, prop, ty, value),
        Place::XfPictures { what, ty, .. } => xfce::save_pictures(what, ty, value),
        Place::Toml { .. } | Place::Shell { .. } | Place::Part { .. } | Place::Live { .. } => zohara::save(place, value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHERS: [Desktop; 3] = [Desktop::Cinnamon, Desktop::Xfce, Desktop::Zohara];

    #[test]
    fn every_row_is_whole_and_no_title_comes_twice_in_a_section() {
        for d in OTHERS {
            for page in PAGES {
                for s in sections(d, page) {
                    assert!(!s.title.is_empty(), "{d:?} {page}");
                    let mut seen = std::collections::HashSet::new();
                    for r in &s.rows {
                        assert!(seen.insert(r.title.clone()), "{d:?} {page} {}: {} twice", s.title, r.title);
                        match &r.kind {
                            Kind::Choice(o) => assert!(!o.is_empty(), "{}", r.title),
                            Kind::Number { min, max, step, .. } | Kind::Slider { min, max, step, .. } => {
                                assert!(min < max && *step > 0.0, "{}", r.title)
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn no_two_rows_of_a_page_change_the_same_place() {
        for d in OTHERS {
            for page in PAGES {
                let rows: Vec<Row> = sections(d, page).into_iter().flat_map(|s| s.rows).collect();
                for (i, a) in rows.iter().enumerate() {
                    for b in &rows[i + 1..] {
                        assert!(a.place != b.place, "{d:?} {page}: {} and {}", a.title, b.title);
                    }
                }
            }
        }
    }

    #[test]
    fn a_choice_can_be_read_whole() {
        for d in OTHERS {
            for r in PAGES.iter().flat_map(|p| sections(d, p)).flat_map(|s| s.rows) {
                let Kind::Choice(options) = &r.kind else { continue };
                // the row cuts off what is longer. The names of installed themes are what they are
                for (label, value) in options.iter().filter(|(l, v)| v.text() != Some(l.as_str())) {
                    assert!(label.chars().count() <= 22, "{d:?} {}: {label} ({value:?})", r.title);
                }
            }
        }
    }

    #[test]
    fn the_value_a_desktop_starts_with_fits_its_row() {
        for d in OTHERS {
            for page in PAGES {
                for r in sections(d, page).into_iter().flat_map(|s| s.rows) {
                    let default = match &r.place {
                        Place::Xf { default, .. } | Place::XfPictures { default, .. } | Place::Toml { default, .. } => default.clone(),
                        Place::Part { default, .. } => default.clone(),
                        Place::Shell { default: Some(v), .. } => v.clone(),
                        _ => continue,
                    };
                    let fits = match &r.kind {
                        Kind::Switch { on, off } => default.same(on) || default.same(off),
                        // a time that is not in the list is shown as it is
                        Kind::Choice(o) => o.iter().any(|(_, v)| std::mem::discriminant(v) == std::mem::discriminant(&default)),
                        Kind::Number { min, max, scale, .. } => default.number().is_some_and(|n| (*min..=*max).contains(&(n / scale))),
                        Kind::Slider { min, max, .. } => default.number().is_some_and(|n| (*min..=*max).contains(&n)),
                        Kind::Text | Kind::Font | Kind::Picture { .. } | Kind::Folder => default.text().is_some(),
                        Kind::Colour => default.text().is_some_and(|t| t.len() == 7 && t.starts_with('#')),
                        Kind::Names => matches!(default, Value::List(_)),
                    };
                    assert!(fits, "{d:?} {page}: {} starts with {default:?}", r.title);
                }
            }
        }
    }

    #[test]
    fn each_desktop_only_has_its_own_places() {
        for d in OTHERS {
            for r in PAGES.iter().flat_map(|p| sections(d, p)).flat_map(|s| s.rows) {
                let own = match r.place {
                    // shared by every desktop without one of its own for it
                    Place::Gs { schema: zohara_rows::PROGRAMS, .. } => Desktop::Zohara,
                    Place::Gs { .. } | Place::GsPanels { .. } | Place::GsCorner { .. } => Desktop::Cinnamon,
                    Place::Xf { .. } | Place::XfPictures { .. } => Desktop::Xfce,
                    _ => Desktop::Zohara,
                };
                assert_eq!(own, d, "{}", r.title);
            }
        }
        assert!(PAGES.iter().all(|p| sections(Desktop::Plasma, p).is_empty()));
    }

    #[test]
    fn the_pages_that_belong_to_the_desktop_are_there_on_each() {
        for d in OTHERS {
            for page in ["Display", "Notifications", "Power & battery", "Personalization", "Mouse", "Keyboard", "Accessibility"] {
                assert!(!sections(d, page).is_empty(), "{d:?} has nothing on {page}");
            }
        }
    }

    #[test]
    fn numbers_are_the_same_in_either_form() {
        assert!(Value::Int(1).same(&Value::Float(1.0)));
        assert!(Value::Float(0.3).same(&Value::Float(0.300000012)));
        assert!(!Value::Int(1).same(&Value::Int(2)));
        assert!(!Value::Bool(true).same(&Value::Int(1)));
        assert!(Value::from("a").same(&Value::from("a")));
    }

    #[test]
    fn times_are_named_for_people() {
        let r = times("x", "", &[1, 10, 60, 120], 60, Place::Live { word: "x" });
        let Kind::Choice(o) = r.kind else { panic!() };
        assert_eq!(o.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["Never", "1 minute", "10 minutes", "1 hour", "2 hours"]);
        assert_eq!(o[2].1, Value::Int(600));
    }

    /// Values of this kind to try: the ends, or every choice.
    fn tries(kind: &Kind, old: &Value) -> Vec<Value> {
        match kind {
            Kind::Switch { on, off } => vec![on.clone(), off.clone()],
            Kind::Choice(o) if o.len() <= 12 => o.iter().map(|(_, v)| v.clone()).collect(),
            Kind::Choice(o) => vec![o[0].1.clone(), o[o.len() - 1].1.clone()],
            Kind::Number { min, max, scale, .. } => {
                let v = |n: f64| if matches!(old, Value::Int(_)) { Value::Int((n * scale) as i64) } else { Value::Float(n * scale) };
                vec![v(*min), v(*max)]
            }
            Kind::Slider { min, max, .. } => {
                let v = |n: f64| if matches!(old, Value::Int(_)) { Value::Int(n as i64) } else { Value::Float(n) };
                vec![v(*min), v(*max)]
            }
            Kind::Text => vec!["it's a \"test\"".into(), "".into()],
            Kind::Font => vec!["Sans Bold 11".into()],
            Kind::Picture { .. } => vec!["/tmp/a picture.png".into()],
            Kind::Folder => vec!["/tmp/a folder".into(), "".into()],
            Kind::Colour => vec!["#1a2b3c".into()],
            Kind::Names => vec![Value::List(vec!["Work".into(), "My home".into()]), Value::List(vec![])],
        }
    }

    /// Every row against the real thing: `NATIVE_DESKTOP=cinnamon` or `xfce`, in a session bus of its own, with that desktop's
    /// packages installed. Each value of each row is written, read back and put back (.github/workflows/tests.yml runs it).
    #[test]
    #[ignore]
    fn live_every_row_is_known_to_the_real_desktop() {
        let desktop = match std::env::var("NATIVE_DESKTOP").as_deref() {
            Ok("cinnamon") => Desktop::Cinnamon,
            Ok("xfce") => Desktop::Xfce,
            other => panic!("NATIVE_DESKTOP is {other:?}"),
        };
        let (mut rows, mut values, mut wrong) = (0, 0, Vec::new());
        for page in PAGES {
            for s in sections(desktop, page) {
                for r in s.rows {
                    let name = format!("{page} > {} > {}", s.title, r.title);
                    let Some(old) = load(std::slice::from_ref(&r.place)).remove(0) else {
                        wrong.push(format!("{name}: not in this version"));
                        continue;
                    };
                    rows += 1;
                    // what the desktop starts with has a name in the list, unless it is the name of something installed
                    if let Kind::Choice(o) = &r.kind {
                        let named = o.iter().any(|(l, v)| v.text() != Some(l.as_str()));
                        if named && old.text().is_some() && !o.iter().any(|(_, v)| v.same(&old)) {
                            wrong.push(format!("{name}: starts with {old:?}, which is not in the list"));
                        }
                    }
                    let tries = tries(&r.kind, &old);
                    for v in tries {
                        values += 1;
                        if let Err(e) = save(&r.place, &v) {
                            wrong.push(format!("{name} = {v:?}: {e}"));
                        }
                    }
                    if let Err(e) = save(&r.place, &old) {
                        wrong.push(format!("{name}, back to {old:?}: {e}"));
                    }
                }
            }
        }
        println!("{desktop:?}: {rows} rows, {values} values written and read back");
        // a wallpaper needs a screen, which this test does not have
        wrong.retain(|w| !w.contains("no screen to change yet"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The shortcuts against the real thing, as above.
    #[test]
    #[ignore]
    fn live_shortcuts_are_known_to_the_real_desktop() {
        let actions = keys::actions(Desktop::Cinnamon);
        let missing: Vec<_> = actions.iter().zip(keys::load(&actions)).filter(|(_, k)| k.is_none()).map(|(a, _)| a.title).collect();
        assert!(missing.is_empty(), "{missing:?}");
        let a = actions.iter().find(|a| a.title == "Show the desktop").unwrap();
        let chord = keys::Chord::from_gtk("<Super><Shift>F9").unwrap();
        keys::save(&actions, a, Some(&chord)).unwrap();
        assert_eq!(keys::load(std::slice::from_ref(a))[0].as_deref().unwrap()[0], "Super + Shift + F9");
        let other = actions.iter().find(|a| a.title == "Minimize").unwrap();
        assert!(keys::save(&actions, other, Some(&chord)).unwrap_err().contains("Show the desktop"));
        keys::save(&actions, a, None).unwrap();
        keys::save_layouts(Desktop::Cinnamon, &[("us".into(), "".into()), ("pk".into(), "snd".into())]).unwrap();
        assert_eq!(keys::layouts(Desktop::Cinnamon).unwrap()[1], ("pk".to_string(), "snd".to_string()));
    }

    /// Every value of every row for Zohara's desktop, read by the desktop itself: `ZOHARA_SESSION` and `ZOHARA_SHELL` are its two
    /// programs, new enough for `--check-settings`.
    #[test]
    #[ignore]
    fn live_zohara_takes_every_value_of_every_row() {
        let program = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
        let (session, shell) = (program("ZOHARA_SESSION"), program("ZOHARA_SHELL"));
        let dir = std::env::temp_dir().join(format!("zohara-rows-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let own = std::process::Command::new(&shell).args(["--config-dir", "/nonexistent", "--print-settings"]).output().unwrap();
        let own = String::from_utf8(own.stdout).unwrap();
        let (mut rows, mut values, mut wrong) = (0, 0, Vec::new());
        for page in PAGES {
            for s in sections(Desktop::Zohara, page) {
                for r in s.rows {
                    let name = format!("{page} > {} > {}", s.title, r.title);
                    let (base, checker) = match &r.place {
                        Place::Toml { .. } => ("", &session),
                        Place::Shell { .. } | Place::Part { .. } => (own.as_str(), &shell),
                        _ => continue,
                    };
                    rows += 1;
                    let Some(old) = zohara::value_in(base, &r.place) else {
                        wrong.push(format!("{name}: not in the file the desktop comes with"));
                        continue;
                    };
                    for v in tries(&r.kind, &old) {
                        values += 1;
                        let text = match zohara::with_value(base, &r.place, &v) {
                            Ok(t) => t,
                            Err(e) => {
                                wrong.push(format!("{name} = {v:?}: {e}"));
                                continue;
                            }
                        };
                        let file = dir.join("settings.toml");
                        std::fs::write(&file, &text).unwrap();
                        let said = std::process::Command::new(checker).arg("--check-settings").arg(&file).output().unwrap();
                        if !said.status.success() {
                            wrong.push(format!("{name} = {v:?}: {}", String::from_utf8_lossy(&said.stderr).trim()));
                        }
                        let back = zohara::value_in(&text, &r.place);
                        if !back.as_ref().is_some_and(|b| b.same(&v)) {
                            wrong.push(format!("{name} = {v:?}: reads as {back:?}"));
                        }
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        println!("Zohara: {rows} rows, {values} values taken by the desktop");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
