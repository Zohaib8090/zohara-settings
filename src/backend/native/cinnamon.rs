//! Cinnamon's settings, through the `gsettings` program: the same place its own settings app writes to, so Cinnamon follows at
//! once. The values are GVariant text (`true`, `uint32 5`, `'a'`, `['a', 'b']`).

use super::{Place, Value};
use std::collections::HashMap;
use std::process::Command;

pub const SHELL: &str = "org.cinnamon";

// ── GVariant text ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum G {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    List(Vec<G>),
    Tuple(Vec<G>),
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn eat(&mut self, c: char) -> bool {
        self.space();
        match self.rest.strip_prefix(c) {
            Some(r) => {
                self.rest = r;
                true
            }
            None => false,
        }
    }

    fn items(&mut self, close: char) -> Option<Vec<G>> {
        let mut out = Vec::new();
        loop {
            if self.eat(close) {
                return Some(out);
            }
            out.push(self.value()?);
            if !self.eat(',') {
                return self.eat(close).then_some(out);
            }
        }
    }

    fn string(&mut self, quote: char) -> Option<String> {
        let mut out = String::new();
        let mut chars = self.rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                c if c == quote => {
                    self.rest = &self.rest[i + c.len_utf8()..];
                    return Some(out);
                }
                '\\' => match chars.next()?.1 {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'u' => {
                        let code: String = chars.by_ref().take(4).map(|(_, c)| c).collect();
                        out.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?);
                    }
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }

    fn value(&mut self) -> Option<G> {
        self.space();
        // a type in front: `@as []`, `uint32 5`
        if let Some(r) = self.rest.strip_prefix('@') {
            self.rest = r.split_once(' ')?.1;
            return self.value();
        }
        for (open, close, list) in [('[', ']', true), ('(', ')', false)] {
            if self.eat(open) {
                let items = self.items(close)?;
                return Some(if list { G::List(items) } else { G::Tuple(items) });
            }
        }
        for quote in ['\'', '"'] {
            if self.eat(quote) {
                return self.string(quote).map(G::Text);
            }
        }
        let end = self.rest.find(|c: char| c.is_whitespace() || ",])".contains(c)).unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        match word {
            "" => None,
            "true" => Some(G::Bool(true)),
            "false" => Some(G::Bool(false)),
            "byte" | "int16" | "uint16" | "int32" | "uint32" | "handle" | "int64" | "uint64" | "double" | "objectpath" | "signature" => self.value(),
            w => w.parse().map(G::Int).or_else(|_| w.parse().map(G::Float)).ok(),
        }
    }
}

pub fn parse(text: &str) -> Option<G> {
    let mut p = Parser { rest: text };
    let v = p.value()?;
    p.rest.trim().is_empty().then_some(v)
}

/// A string as GVariant text.
pub fn quote(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        match c {
            '\'' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

pub fn to_value(g: G) -> Option<Value> {
    Some(match g {
        G::Bool(b) => Value::Bool(b),
        G::Int(i) => Value::Int(i),
        G::Float(f) => Value::Float(f),
        G::Text(t) => Value::Text(t),
        G::List(l) => Value::List(l.into_iter().map(|g| if let G::Text(t) = g { Some(t) } else { None }).collect::<Option<_>>()?),
        G::Tuple(_) => return None,
    })
}

pub fn to_text(v: &Value) -> String {
    match v {
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        // a double must keep its point only where the key is one; GSettings reads "5" for either
        Value::Float(f) => f.to_string(),
        Value::Text(t) => quote(t),
        Value::List(l) => format!("[{}]", l.iter().map(|s| quote(s)).collect::<Vec<_>>().join(", ")),
    }
}

// ── Panels and corners ─────────────────────────────────────────────────────

/// What the panels have, when all have the same (`1:40`, `2:40`); the first panel's otherwise.
pub fn panels_value(list: &[String]) -> Option<Value> {
    let last = list.first()?.rsplit(':').next()?;
    Some(match last {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        t => t.parse().map(Value::Int).unwrap_or_else(|_| Value::Text(t.to_string())),
    })
}

/// Every panel gets `value`; its number and its monitor stay.
pub fn with_panels(list: &[String], value: &Value) -> Vec<String> {
    let new = match value {
        Value::Text(t) => t.clone(),
        v => to_text(v),
    };
    list.iter().map(|p| p.rsplit_once(':').map(|(head, _)| format!("{head}:{new}")).unwrap_or_else(|| p.clone())).collect()
}

/// `expo:true:0` for the first corner: the action when its corner is switched on.
pub fn corner_value(list: &[String], corner: usize) -> Option<Value> {
    let mut parts = list.get(corner)?.rsplitn(3, ':');
    let (_delay, hover, action) = (parts.next()?, parts.next()?, parts.next()?);
    Some(Value::Text(if hover == "true" { action.to_string() } else { "none".into() }))
}

pub fn with_corner(list: &[String], corner: usize, action: &str) -> Vec<String> {
    let mut out = list.to_vec();
    if let Some(entry) = out.get_mut(corner) {
        let mut parts: Vec<&str> = entry.rsplitn(3, ':').collect();
        if parts.len() == 3 {
            parts.reverse();
            *entry = if action == "none" { format!("{}:false:{}", parts[0], parts[2]) } else { format!("{action}:true:{}", parts[2]) };
        }
    }
    out
}

const CORNERS: &str = "hotcorner-layout";

// ── Reading and changing ───────────────────────────────────────────────────

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gsettings").args(args).env("LC_ALL", "C.UTF-8").output().map_err(|e| format!("gsettings could not be started ({e})"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// `SCHEMA KEY VALUE` lines of one schema (its children are listed too and left out).
pub fn parse_schema(text: &str, schema: &str) -> HashMap<String, G> {
    text.lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, ' ');
            (parts.next()? == schema).then_some(())?;
            Some((parts.next()?.to_string(), parse(parts.next()?)?))
        })
        .collect()
}

#[derive(Default)]
pub struct Reader {
    schemas: HashMap<&'static str, HashMap<String, G>>,
}

impl Reader {
    fn key(&mut self, schema: &'static str, key: &str) -> Option<Value> {
        let keys = self.schemas.entry(schema).or_insert_with(|| {
            gsettings(&["list-recursively", schema]).map(|t| parse_schema(&t, schema)).unwrap_or_default()
        });
        to_value(keys.get(key)?.clone())
    }

    pub fn read(&mut self, place: &Place) -> Option<Value> {
        match place {
            Place::Gs { schema, key } => self.key(schema, key),
            Place::GsPanels { key } => match self.key(SHELL, key)? {
                Value::List(l) => panels_value(&l),
                _ => None,
            },
            Place::GsCorner { corner } => match self.key(SHELL, CORNERS)? {
                Value::List(l) => corner_value(&l, *corner),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The value of one key now.
pub fn get(schema: &str, key: &str) -> Option<G> {
    parse(&gsettings(&["get", schema, key]).ok()?)
}

fn get_list(key: &str) -> Result<Vec<String>, String> {
    match get(SHELL, key).and_then(to_value) {
        Some(Value::List(l)) => Ok(l),
        _ => Err("Cinnamon did not say what it has now, so nothing was changed.".into()),
    }
}

fn explain(e: &str) -> String {
    if e.contains("outside of the valid range") {
        "Cinnamon does not take this value.".into()
    } else if e.contains("not writable") {
        "This setting is locked by the administrator.".into()
    } else if e.is_empty() {
        "Cinnamon did not take the change.".into()
    } else {
        e.lines().next().unwrap_or(e).to_string()
    }
}

/// Writes GVariant text and reads it back.
pub fn set(schema: &str, key: &str, text: &str) -> Result<(), String> {
    gsettings(&["set", schema, key, text]).map_err(|e| explain(&e))?;
    let (now, wanted) = (get(schema, key), parse(text));
    let same = match (now.clone().and_then(to_value), wanted.clone().and_then(to_value)) {
        (Some(a), Some(b)) => a.same(&b),
        _ => now == wanted,
    };
    if same { Ok(()) } else { Err("The change did not stay.".into()) }
}

/// Back to what Cinnamon comes with.
pub fn reset(schema: &str, key: &str) -> Result<(), String> {
    gsettings(&["reset", schema, key]).map(|_| ()).map_err(|e| explain(&e))
}

pub fn save(place: &Place, value: &Value) -> Result<(), String> {
    match place {
        Place::Gs { schema, key } => set(schema, key, &to_text(value)),
        Place::GsPanels { key } => set(SHELL, key, &to_text(&Value::List(with_panels(&get_list(key)?, value)))),
        Place::GsCorner { corner } => {
            let list = with_corner(&get_list(CORNERS)?, *corner, value.text().unwrap_or("none"));
            set(SHELL, CORNERS, &to_text(&Value::List(list)))
        }
        _ => Err("This is not a setting of Cinnamon.".into()),
    }
}

// ── Keyboard layouts ───────────────────────────────────────────────────────

const SOURCES: (&str, &str) = ("org.cinnamon.desktop.input-sources", "sources");

/// `[('xkb', 'us'), ('xkb', 'pk+phonetic')]` as layouts and variants. Input methods (`ibus`) are kept apart: they stay in the list.
pub fn parse_sources(g: &G) -> Option<(Vec<(String, String)>, Vec<(String, String)>)> {
    let G::List(items) = g else { return None };
    let (mut layouts, mut others) = (Vec::new(), Vec::new());
    for item in items {
        let G::Tuple(pair) = item else { return None };
        let [G::Text(kind), G::Text(id)] = pair.as_slice() else { return None };
        if kind == "xkb" {
            let (code, variant) = id.split_once('+').unwrap_or((id, ""));
            layouts.push((code.to_string(), variant.to_string()));
        } else {
            others.push((kind.clone(), id.clone()));
        }
    }
    Some((layouts, others))
}

pub fn sources_text(layouts: &[(String, String)], others: &[(String, String)]) -> String {
    let xkb = layouts.iter().map(|(c, v)| ("xkb".to_string(), if v.is_empty() { c.clone() } else { format!("{c}+{v}") }));
    let all: Vec<String> = xkb.chain(others.iter().cloned()).map(|(k, id)| format!("({}, {})", quote(&k), quote(&id))).collect();
    if all.is_empty() { "@a(ss) []".into() } else { format!("[{}]", all.join(", ")) }
}

pub fn layouts() -> Option<Vec<(String, String)>> {
    parse_sources(&get(SOURCES.0, SOURCES.1)?).map(|(l, _)| l)
}

pub fn save_layouts(layouts: &[(String, String)]) -> Result<(), String> {
    let others = get(SOURCES.0, SOURCES.1).and_then(|g| parse_sources(&g)).map(|(_, o)| o).unwrap_or_default();
    set(SOURCES.0, SOURCES.1, &sources_text(layouts, &others))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn values_are_read_as_gsettings_prints_them() {
        assert_eq!(parse("true"), Some(G::Bool(true)));
        assert_eq!(parse("uint32 900"), Some(G::Int(900)));
        assert_eq!(parse("-5"), Some(G::Int(-5)));
        assert_eq!(parse("1.0"), Some(G::Float(1.0)));
        assert_eq!(parse("'it\\'s \"x\"'"), Some(G::Text("it's \"x\"".into())));
        assert_eq!(parse("\"it's\""), Some(G::Text("it's".into())));
        assert_eq!(parse("@as []"), Some(G::List(vec![])));
        assert_eq!(parse("['a', 'b']"), Some(G::List(vec![G::Text("a".into()), G::Text("b".into())])));
        assert_eq!(parse("(91.0, 181.0)"), Some(G::Tuple(vec![G::Float(91.0), G::Float(181.0)])));
        for bad in ["", "'open", "[1, 2", "true false", "nonsense"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn what_is_written_reads_back() {
        for v in [Value::Bool(false), Value::Int(-3), Value::Float(1.25), Value::from("a'b\\c\nd"), Value::List(list(&["<Super>l", "x'y"])), Value::List(vec![])] {
            assert_eq!(parse(&to_text(&v)).and_then(to_value), Some(v));
        }
    }

    #[test]
    fn only_the_keys_of_the_schema_itself_are_taken() {
        let text = "org.cinnamon panels-height ['1:40']\norg.cinnamon.theme name 'Mint-Y'\norg.cinnamon desktop-effects true\n";
        let keys = parse_schema(text, "org.cinnamon");
        assert_eq!(keys.len(), 2);
        assert_eq!(keys["desktop-effects"], G::Bool(true));
    }

    #[test]
    fn all_panels_change_and_keep_their_number_and_monitor() {
        let edges = list(&["1:0:bottom", "2:1:top"]);
        assert_eq!(panels_value(&edges), Some(Value::from("bottom")));
        assert_eq!(with_panels(&edges, &Value::from("left")), list(&["1:0:left", "2:1:left"]));
        assert_eq!(panels_value(&list(&["1:40"])), Some(Value::Int(40)));
        assert_eq!(with_panels(&list(&["1:40", "2:30"]), &Value::Int(48)), list(&["1:48", "2:48"]));
        assert_eq!(panels_value(&list(&["1:false"])), Some(Value::Bool(false)));
        assert_eq!(panels_value(&list(&["1:intel"])), Some(Value::from("intel")));
        assert_eq!(panels_value(&[]), None);
    }

    #[test]
    fn a_corner_changes_alone_and_keeps_its_delay() {
        let now = list(&["expo:false:0", "scale:true:50", "scale:false:0", "desktop:false:0"]);
        assert_eq!(corner_value(&now, 0), Some(Value::from("none")));
        assert_eq!(corner_value(&now, 1), Some(Value::from("scale")));
        assert_eq!(corner_value(&now, 9), None);
        assert_eq!(with_corner(&now, 0, "desktop")[0], "desktop:true:0");
        let off = with_corner(&now, 1, "none");
        assert_eq!(off[1], "scale:false:50");
        assert_eq!(off[0], now[0]);
        // a command may hold colons itself
        assert_eq!(corner_value(&list(&["sh -c a:b:true:0"]), 0), Some(Value::from("sh -c a:b")));
    }

    #[test]
    fn layouts_and_input_methods_share_the_list() {
        let g = parse("[('xkb', 'us'), ('ibus', 'mozc'), ('xkb', 'pk+snd')]").unwrap();
        let (layouts, others) = parse_sources(&g).unwrap();
        assert_eq!(layouts, [("us".to_string(), String::new()), ("pk".to_string(), "snd".to_string())]);
        assert_eq!(sources_text(&layouts, &others), "[('xkb', 'us'), ('xkb', 'pk+snd'), ('ibus', 'mozc')]");
        assert_eq!(sources_text(&[], &[]), "@a(ss) []");
        assert_eq!(parse_sources(&parse("@a(ss) []").unwrap()), Some((vec![], vec![])));
    }

    #[test]
    fn refusals_are_said_plainly() {
        assert!(explain("The provided value is outside of the valid range").contains("does not take"));
        assert!(explain("The key is not writable").contains("administrator"));
        assert!(!explain("").is_empty());
    }
}
