//! Cinnamon's window manager (Muffin) and the screens: `org.cinnamon.Muffin.DisplayConfig`.

use super::screens::Screen;
use std::collections::HashMap;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedValue, Value};

const NAME: &str = "org.cinnamon.Muffin.DisplayConfig";
const PATH: &str = "/org/cinnamon/Muffin/DisplayConfig";
/// It stays, once Cinnamon's own question is answered with yes.
const LASTING: u32 = 2;
/// `layout-mode`: the places are counted in points (1) or in pixels (2).
const PIXELS: u32 = 2;

type Props = HashMap<String, OwnedValue>;
type Id = (String, String, String, String);
type Mode = (String, i32, i32, f64, f64, Vec<f64>, Props);
type Monitor = (Id, Vec<Mode>, Props);
type Logical = (i32, i32, f64, u32, bool, Vec<Id>, Props);
type State = (u32, Vec<Monitor>, Vec<Logical>, Props);
type NewLogical = (i32, i32, f64, u32, bool, Vec<(String, String, HashMap<String, Value<'static>>)>);

pub struct Loaded {
    serial: u32,
    /// Places are counted in points.
    pub scaled: bool,
    pub screens: Vec<Screen>,
    /// The names of each screen's modes, in the order of `Screen::modes`.
    modes: Vec<Vec<String>>,
    /// Two screens with one picture: they share a place and must be changed together.
    mirrored: bool,
}

fn connect() -> Result<Connection, String> {
    Connection::session().map_err(|e| format!("Cinnamon could not be reached ({e})."))
}

fn state(bus: &Connection) -> Result<State, String> {
    let answer = bus.call_method(Some(NAME), PATH, Some(NAME), "GetCurrentState", &()).map_err(plain)?;
    answer.body().deserialize().map_err(|e| format!("Cinnamon's answer could not be read ({e})."))
}

/// The sentence in a D-Bus error, without its name.
fn plain(e: zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(text), _) => text,
        e => e.to_string(),
    }
}

fn is(props: &Props, name: &str) -> bool {
    props.get(name).and_then(|v| bool::try_from(v).ok()).unwrap_or(false)
}

/// A virtual screen has no refresh rate, and Muffin says "not a number". 0 is what the page leaves out.
fn rate(hz: f64) -> f64 {
    if hz.is_finite() { hz } else { 0.0 }
}

fn read((serial, monitors, logical, props): State) -> Loaded {
    let mut loaded = Loaded {
        serial,
        scaled: props.get("layout-mode").and_then(|v| u32::try_from(v).ok()) != Some(PIXELS),
        screens: Vec::new(),
        modes: Vec::new(),
        mirrored: logical.iter().any(|l| l.5.len() > 1),
    };
    for (id, mut modes, props) in monitors {
        modes.retain(|m| !is(&m.6, "is-interlaced"));
        modes.sort_by(|a, b| (b.1 as i64 * b.2 as i64).cmp(&(a.1 as i64 * a.2 as i64)).then(b.3.total_cmp(&a.3)));
        let current = modes.iter().position(|m| is(&m.6, "is-current")).or_else(|| modes.iter().position(|m| is(&m.6, "is-preferred"))).unwrap_or(0);
        let on = logical.iter().find(|l| l.5.contains(&id));
        loaded.screens.push(Screen {
            model: props.get("display-name").and_then(|v| <&str>::try_from(v).ok()).map(str::to_string),
            enabled: on.is_some(),
            primary: on.is_some_and(|l| l.4),
            current,
            scales: modes.get(current).map(|m| m.5.clone()).unwrap_or_default(),
            scale: on.map(|l| l.2).or(modes.get(current).map(|m| m.4)).unwrap_or(1.0),
            // 4 to 7 are the same turns, mirrored
            rotation: on.map(|l| l.3 % 4).unwrap_or(0),
            place: on.map(|l| (l.0 as i64, l.1 as i64)).unwrap_or((0, 0)),
            modes: modes.iter().map(|m| (m.1 as i64, m.2 as i64, rate(m.3))).collect(),
            name: id.0,
        });
        loaded.modes.push(modes.into_iter().map(|m| m.0).collect());
    }
    loaded
}

pub fn load() -> Result<Loaded, String> {
    state(&connect()?).map(read)
}

/// The screens as Muffin takes them, with the names of its modes.
fn logical(screens: &[Screen], modes: &[Vec<String>]) -> Vec<NewLogical> {
    screens
        .iter()
        .zip(modes)
        .filter(|(s, _)| s.enabled)
        .filter_map(|(s, names)| {
            let mode = names.get(s.current)?.clone();
            Some((s.place.0 as i32, s.place.1 as i32, s.scale, s.rotation, s.primary, vec![(s.name.clone(), mode, HashMap::new())]))
        })
        .collect()
}

/// Asks Cinnamon for `change` of the screens as they are now.
pub fn apply(change: impl Fn(&[Screen], bool) -> Result<Vec<Screen>, String>) -> Result<(), String> {
    let bus = connect()?;
    let now = read(state(&bus)?);
    if now.mirrored {
        return Err("The screens show the same picture now. Switch that off with the display key (Super+P) first.".into());
    }
    let new = change(&now.screens, now.scaled)?;
    let body = (now.serial, LASTING, logical(&new, &now.modes), HashMap::<String, Value<'static>>::new());
    bus.call_method(Some(NAME), PATH, Some(NAME), "ApplyMonitorsConfig", &body).map(|_| ()).map_err(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flag(name: &str) -> Props {
        HashMap::from([(name.to_string(), OwnedValue::from(true))])
    }

    fn answer() -> State {
        let id = |n: &str| (n.to_string(), "ACR".to_string(), "X".to_string(), "1".to_string());
        let mode = |n: &str, w, h, hz, p| (n.to_string(), w, h, hz, 1.0, vec![1.0, 1.25, 2.0], p);
        (
            7,
            vec![
                (id("eDP-1"), vec![mode("a", 1280, 720, 60.0, Props::new()), mode("b", 1920, 1080, 144.0, flag("is-current")), mode("c", 1920, 1080, 60.0, flag("is-interlaced"))], Props::new()),
                (id("HDMI-1"), vec![mode("d", 1366, 768, 60.0, flag("is-preferred"))], Props::new()),
            ],
            vec![(0, 0, 1.25, 0, true, vec![id("eDP-1")], Props::new())],
            HashMap::from([("layout-mode".to_string(), OwnedValue::from(PIXELS))]),
        )
    }

    #[test]
    fn muffins_answer_becomes_screens() {
        let l = read(answer());
        assert!(!l.scaled && !l.mirrored);
        let s = &l.screens[0];
        assert_eq!((s.name.as_str(), s.enabled, s.primary, s.scale), ("eDP-1", true, true, 1.25));
        assert_eq!(s.modes, [(1920, 1080, 144.0), (1280, 720, 60.0)], "the largest first, without interlaced ones");
        assert_eq!((s.current, l.modes[0].clone()), (0, vec!["b".to_string(), "a".to_string()]));
        assert!(!l.screens[1].enabled);
    }

    #[test]
    fn only_screens_that_are_on_are_asked_for_with_the_name_of_their_mode() {
        let mut l = read(answer());
        l.screens[0].current = 1;
        let new = logical(&l.screens, &l.modes);
        assert_eq!(new.len(), 1);
        assert_eq!((new[0].2, new[0].5[0].0.as_str(), new[0].5[0].1.as_str()), (1.25, "eDP-1", "a"));
    }

    #[test]
    fn a_screen_without_a_rate_has_none() {
        assert_eq!((rate(f64::NAN), rate(f64::INFINITY), rate(59.95)), (0.0, 0.0, 59.95));
    }
}
