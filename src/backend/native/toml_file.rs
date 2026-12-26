//! Changes one key of a settings file that a person may have written: the comments, the order and everything else stay as they
//! were.

use super::Value;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike};

/// The value of `key` in `[table]` (dots go deeper: `ui.cursor`). In a list of tables (`[[bar]]`) the first one's.
pub fn read(text: &str, table: &str, key: &str) -> Option<Value> {
    read_at(text, &table.split('.').collect::<Vec<_>>(), key)
}

/// As `read`, for names that may have dots in them (`[screens."HDMI-A-1"]`).
pub fn read_at(text: &str, table: &[&str], key: &str) -> Option<Value> {
    let doc: DocumentMut = text.parse().ok()?;
    let mut at: &dyn TableLike = doc.as_table();
    for name in table {
        at = match at.get(name)? {
            Item::ArrayOfTables(list) => list.get(0)?,
            item => item.as_table_like()?,
        };
    }
    to_value(at.get(key)?)
}

/// How many `[[name]]` tables there are.
pub fn how_many(text: &str, name: &str) -> usize {
    text.parse::<DocumentMut>().ok().and_then(|d| Some(d.get(name)?.as_array_of_tables()?.len())).unwrap_or(0)
}

fn to_value(item: &Item) -> Option<Value> {
    let v = item.as_value()?;
    Some(if let Some(b) = v.as_bool() {
        Value::Bool(b)
    } else if let Some(i) = v.as_integer() {
        Value::Int(i)
    } else if let Some(f) = v.as_float() {
        Value::Float(f)
    } else if let Some(s) = v.as_str() {
        Value::Text(s.to_string())
    } else {
        // numbers in a list (a screen's position) are given as text
        let list = v.as_array()?;
        Value::List(list.iter().filter_map(|v| v.as_str().map(str::to_string).or_else(|| v.as_integer().map(|i| i.to_string()))).collect())
    })
}

fn to_item(value: &Value) -> toml_edit::Value {
    match value {
        Value::Bool(b) => (*b).into(),
        Value::Int(i) => (*i).into(),
        // sliders count in steps: 0.30000000000000004 is not what a person would write
        Value::Float(f) => ((f * 1000.0).round() / 1000.0).into(),
        Value::Text(t) => t.as_str().into(),
        Value::List(l) => toml_edit::Value::Array(l.iter().map(String::as_str).collect::<Array>()),
    }
}

/// One change: the table, the key in it, and its value (`None` takes the key out).
pub struct Change<'a> {
    pub table: &'a [&'a str],
    pub key: &'a str,
    pub value: Option<toml_edit::Value>,
}

impl<'a> Change<'a> {
    pub fn new(table: &'a [&'a str], key: &'a str, value: Option<&Value>) -> Self {
        Change { table, key, value: value.map(to_item) }
    }

    /// A list of whole numbers.
    pub fn numbers(table: &'a [&'a str], key: &'a str, numbers: &[i64]) -> Self {
        Change { table, key, value: Some(toml_edit::Value::Array(numbers.iter().copied().collect::<Array>())) }
    }
}

/// The text with the changes in it. In a list of tables every one is changed.
pub fn edit(text: &str, changes: &[Change]) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| format!("It has a mistake in it: {}", e.message()))?;
    for c in changes {
        change(doc.as_table_mut(), c.table, c)?;
    }
    Ok(doc.to_string())
}

fn change(at: &mut dyn TableLike, path: &[&str], c: &Change) -> Result<(), String> {
    let Some((name, deeper)) = path.split_first() else {
        put(at, c.key, c.value.clone());
        return Ok(());
    };
    if at.get(name).is_none() {
        if c.value.is_none() {
            return Ok(());
        }
        let mut new = Table::new();
        // `[screens."DP-1"]` needs no empty `[screens]` above it
        new.set_implicit(!deeper.is_empty());
        at.insert(name, Item::Table(new));
    }
    match at.get_mut(name) {
        Some(Item::ArrayOfTables(list)) => list.iter_mut().try_for_each(|t| change(t, deeper, c)),
        Some(item) => match item.as_table_like_mut() {
            Some(t) => change(t, deeper, c),
            None => Err(format!("\"{name}\" in it is not a group of settings.")),
        },
        None => Err(format!("\"{name}\" could not be added to it.")),
    }
}

fn put(table: &mut dyn TableLike, key: &str, value: Option<toml_edit::Value>) {
    let Some(mut value) = value else {
        table.remove(key);
        return;
    };
    // what stood round the old value (a comment behind it) stays
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(key, Item::Value(value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# my own notes\n[power]\nscreen_off_after = 300 # five minutes\nlid_close = \"lock\"\n\n[screens.\"HDMI-A-1\"]\nposition = [1920, 0]\n\n[later]\nunknown = { a = 1 }\n";

    fn set(text: &str, table: &str, key: &str, value: Option<Value>) -> String {
        edit(text, &[Change::new(&table.split('.').collect::<Vec<_>>(), key, value.as_ref())]).unwrap()
    }

    #[test]
    fn only_the_changed_value_differs() {
        let new = set(FILE, "power", "screen_off_after", Some(600i64.into()));
        assert_eq!(new, FILE.replace("= 300 #", "= 600 #"));
        assert_eq!(read(&new, "power", "screen_off_after"), Some(Value::Int(600)));
        assert_eq!(read(&new, "power", "lid_close"), Some("lock".into()));
    }

    #[test]
    fn a_new_key_and_a_new_table_are_added() {
        let new = set(FILE, "power", "power_button", Some("menu".into()));
        assert!(new.contains("lid_close = \"lock\"\npower_button = \"menu\"\n"), "{new}");
        let new = set(FILE, "mouse", "speed", Some(0.30000000000000004.into()));
        assert!(new.starts_with(FILE) && new.contains("[mouse]\nspeed = 0.3\n"), "{new}");
        assert_eq!(set("", "windows", "shake", Some(false.into())), "[windows]\nshake = false\n");
    }

    #[test]
    fn a_key_is_taken_out_and_nothing_is_made_for_that() {
        assert_eq!(set(FILE, "power", "lid_close", None), FILE.replace("lid_close = \"lock\"\n", ""));
        assert_eq!(set(FILE, "mouse", "speed", None), FILE);
    }

    #[test]
    fn a_screen_is_found_by_its_quoted_name() {
        assert_eq!(read_at(FILE, &["screens", "HDMI-A-1"], "position"), Some(Value::List(vec!["1920".into(), "0".into()])));
        let new = edit(FILE, &[Change::new(&["screens", "HDMI-A-1"], "scale", Some(&1.25.into())), Change::new(&["screens", "eDP-1"], "rotate", Some(&90i64.into()))]).unwrap();
        assert!(new.contains("position = [1920, 0]\nscale = 1.25\n") && new.contains("[screens.eDP-1]\nrotate = 90\n"), "{new}");
        let new = edit("", &[Change::numbers(&["screens", "DP-1"], "position", &[0, -1080])]).unwrap();
        assert_eq!(new, "[screens.DP-1]\nposition = [0, -1080]\n");
    }

    #[test]
    fn every_bar_of_a_list_is_changed() {
        let bars = "[[bar]]\nedge = \"bottom\"\nsize = 40 # mine\n\n[[bar]]\nedge = \"top\"\nsize = 30\n";
        assert_eq!(read(bars, "bar", "size"), Some(Value::Int(40)));
        assert_eq!((how_many(bars, "bar"), how_many(FILE, "bar")), (2, 0));
        assert_eq!(set(bars, "bar", "size", Some(48i64.into())), bars.replace("40", "48").replace("30", "48"));
    }

    #[test]
    fn a_file_with_a_mistake_is_left_alone() {
        assert!(edit("[power\n", &[]).unwrap_err().contains("mistake"));
        assert_eq!(read("[power\n", "power", "x"), None);
        assert!(edit("power = 3\n", &[Change::new(&["power"], "x", Some(&true.into()))]).is_err());
    }
}
