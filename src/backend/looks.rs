//! Presets: the taskbar, Start menu, window buttons and effects set together, made only of the single options
//! Settings already has. Colours, icons and wallpaper are left to the person. The setup from before is saved, so
//! one Undo puts it back, including the exact order of the things on the taskbar.

use super::desktop_style::{self as ds, Bar, ButtonSide, Hiding, Opacity};
use super::effects;
use super::panel_layout::{self, Layout};
use super::start_menu_style::{self as menu, MenuStyle};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub menu: MenuStyle,
    /// Where the icons sit on the taskbar: 0 start, 1 centre, 2 end.
    pub align: u32,
    /// The screen edge the taskbar is on, as Plasma names it.
    pub location: String,
    pub side: ButtonSide,
    pub bar: Bar,
    /// Every toggle in `effects::TOGGLES`, in that order.
    pub toggles: Vec<bool>,
    /// The id chosen in each of `effects::GROUPS` ("" is no animation).
    pub choices: Vec<String>,
    pub jelly: u32,
}

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub look: fn() -> Look,
}

fn toggles(on: &[&str]) -> Vec<bool> {
    effects::TOGGLES.iter().map(|t| on.contains(&t.id)).collect()
}

fn choices(a: &str, b: &str) -> Vec<String> {
    vec![a.to_string(), b.to_string()]
}

pub const PRESETS: [Preset; 5] = [
    Preset {
        name: "Zohara default",
        about: "Centred floating see-through taskbar, classic menu, buttons on the right, simple effects",
        look: || Look {
            menu: MenuStyle::Classic,
            align: 1,
            location: "bottom".to_string(),
            side: ButtonSide::Right,
            bar: Bar::default(),
            toggles: toggles(&["blur", "highlightwindow", "zoom", "shakecursor"]),
            choices: choices("squash", "scale"),
            jelly: 1,
        },
    },
    Preset {
        name: "Mac style",
        about: "Zohara menu, a centred taskbar that hides until you reach the edge, buttons on the left, jelly windows, magic lamp",
        look: || Look {
            menu: MenuStyle::Zohara,
            align: 1,
            location: "bottom".to_string(),
            side: ButtonSide::Left,
            bar: Bar { hiding: Hiding::Auto, floating: true, opacity: Opacity::Clear, thickness: 52 },
            toggles: toggles(&["wobblywindows", "blur", "highlightwindow", "zoom", "shakecursor"]),
            choices: choices("magiclamp", "scale"),
            jelly: 0,
        },
    },
    Preset {
        name: "Windows 11 style",
        about: "Zohara menu, a centred see-through taskbar that stays, buttons on the right",
        look: || Look {
            menu: MenuStyle::Zohara,
            align: 1,
            location: "bottom".to_string(),
            side: ButtonSide::Right,
            bar: Bar { hiding: Hiding::Always, floating: false, opacity: Opacity::Clear, thickness: 48 },
            toggles: toggles(&["blur", "translucency", "highlightwindow", "zoom"]),
            choices: choices("squash", "scale"),
            jelly: 1,
        },
    },
    Preset {
        name: "Classic",
        about: "Classic menu, a solid taskbar with the icons on the left, buttons on the right",
        look: || Look {
            menu: MenuStyle::Classic,
            align: 0,
            location: "bottom".to_string(),
            side: ButtonSide::Right,
            bar: Bar { hiding: Hiding::Always, floating: false, opacity: Opacity::Solid, thickness: 44 },
            toggles: toggles(&["blur", "highlightwindow", "zoom"]),
            choices: choices("squash", "scale"),
            jelly: 1,
        },
    },
    Preset {
        name: "Plain and fast",
        about: "Classic menu, no animations or blur, a solid taskbar. Best for slow computers",
        look: || Look {
            menu: MenuStyle::Classic,
            align: 0,
            location: "bottom".to_string(),
            side: ButtonSide::Right,
            bar: Bar { hiding: Hiding::Always, floating: false, opacity: Opacity::Solid, thickness: 44 },
            toggles: toggles(&[]),
            choices: choices("", ""),
            jelly: 1,
        },
    },
];

/// What the desktop looks like now, so it can be put back.
pub fn capture() -> Look {
    let layout = panel_layout::read();
    Look {
        menu: if menu::state() == menu::State::Zohara { MenuStyle::Zohara } else { MenuStyle::Classic },
        align: layout.as_ref().map(Layout::align).unwrap_or(1),
        location: layout.map(|l| l.location).unwrap_or_else(|| "bottom".to_string()),
        side: ds::button_side(),
        bar: ds::bar(),
        toggles: effects::TOGGLES.iter().map(|t| effects::available(t) && effects::is_on(t.id)).collect(),
        choices: effects::GROUPS
            .iter()
            .map(|g| g.options[effects::chosen_index(g, effects::is_on) as usize].1.to_string())
            .collect(),
        jelly: effects::jelly_index(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Applied {
    /// KWin and Plasma accepted every part.
    pub ok: bool,
    /// The look asks for the Zohara menu, which is not installed: the classic menu was kept.
    pub menu_missing: bool,
}

/// Switches the Start menu, only when it is not already the wanted one.
fn apply_menu(wanted: MenuStyle) -> Applied {
    let now = menu::state();
    if now == menu::State::Unavailable {
        return Applied { ok: true, menu_missing: wanted == MenuStyle::Zohara };
    }
    let same = (now == menu::State::Zohara) == (wanted == MenuStyle::Zohara);
    Applied { ok: same || menu::set(wanted).is_ok(), menu_missing: false }
}

/// Moves and lines up the taskbar, only where it differs: lining up rearranges the spacers.
fn apply_place(look: &Look) -> bool {
    let now = panel_layout::read();
    let moved = now.as_ref().map(|l| l.location != look.location).unwrap_or(true);
    let lined_up = now.map(|l| l.align() == look.align).unwrap_or(false);
    (!moved && lined_up) || crate::pages::personalization::run_taskbar_script(look.align, moved.then_some(look.location.as_str()))
}

/// Everything except the menu and the taskbar's place.
fn apply_style(look: &Look) -> bool {
    let mut ok = ds::set_button_side(look.side);
    ok &= ds::apply_bar(look.bar);
    for (t, on) in effects::TOGGLES.iter().zip(&look.toggles).filter(|(t, _)| effects::available(t)) {
        ok &= effects::set(t.id, *on);
    }
    for (g, id) in effects::GROUPS.iter().zip(&look.choices) {
        ok &= effects::choose(g, id);
    }
    ok &= effects::set_jelly(look.jelly);
    ok
}

/// Applies every part. The menu goes first, because lining up the taskbar moves its button.
pub fn apply(look: &Look) -> Applied {
    let mut done = apply_menu(look.menu);
    done.ok &= apply_place(look);
    done.ok &= apply_style(look);
    done
}

// ── Undo ───────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// The person's own setup.
    pub before: Look,
    pub layout: Option<Layout>,
    /// What the last preset left behind.
    pub after: Look,
}

/// What Undo should go back to. While a person only tries one preset after another, their own setup from before the
/// first one is kept; once they change something themselves, the setup as it is now is the one to keep.
pub fn keep_before(stored: Option<Saved>, now: Look, layout: Option<Layout>) -> (Look, Option<Layout>) {
    match stored {
        Some(s) if s.after == now => (s.before, s.layout),
        _ => (now, layout),
    }
}

fn undo_file() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"))
        .join("zohara/preset-undo.json")
}

pub fn saved() -> Option<Saved> {
    serde_json::from_str(&std::fs::read_to_string(undo_file()).ok()?).ok()
}

fn save(state: &Saved) -> bool {
    let file = undo_file();
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
    serde_json::to_string_pretty(state).ok().and_then(|text| std::fs::write(file, text).ok()).is_some()
}

/// Applies a preset after saving what is there now. Nothing is changed if that cannot be saved.
pub fn use_preset(look: &Look) -> Applied {
    let (before, layout) = keep_before(saved(), capture(), panel_layout::read());
    let mut state = Saved { before, layout, after: look.clone() };
    if !save(&state) {
        return Applied::default();
    }
    let done = apply(look);
    // read back once the desktop has settled: this is what "unchanged since the preset" is compared with
    std::thread::sleep(std::time::Duration::from_millis(1500));
    state.after = capture();
    save(&state);
    done
}

/// Puts the saved setup back. The saved copy is kept if anything was refused, so it can be tried again.
pub fn undo() -> bool {
    let Some(state) = saved() else { return false };
    let mut ok = apply_menu(state.before.menu).ok;
    ok &= apply_style(&state.before);
    ok &= match &state.layout {
        Some(layout) => panel_layout::restore(layout),
        None => apply_place(&state.before),
    };
    if ok {
        let _ = std::fs::remove_file(undo_file());
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_fills_every_part() {
        for p in &PRESETS {
            let l = (p.look)();
            assert_eq!(l.toggles.len(), effects::TOGGLES.len(), "{}", p.name);
            assert_eq!(l.choices.len(), effects::GROUPS.len(), "{}", p.name);
            for (g, c) in effects::GROUPS.iter().zip(&l.choices) {
                assert!(g.options.iter().any(|o| o.1 == c), "{}: {c}", p.name);
            }
            assert!((l.jelly as usize) < effects::JELLY.len());
            assert!((ds::MIN_THICKNESS..=ds::MAX_THICKNESS).contains(&l.bar.thickness), "{}", p.name);
            assert!(l.align <= 2, "{}", p.name);
            assert!(crate::pages::personalization::POSITIONS.iter().any(|pos| pos.1 == l.location), "{}", p.name);
        }
    }

    #[test]
    fn windows_11_style_uses_the_zohara_menu_in_the_centre_and_classic_does_not() {
        let w = (PRESETS[2].look)();
        assert_eq!((PRESETS[2].name, w.menu, w.align), ("Windows 11 style", MenuStyle::Zohara, 1));
        let c = (PRESETS[3].look)();
        assert_eq!((PRESETS[3].name, c.menu, c.align), ("Classic", MenuStyle::Classic, 0));
        assert_eq!((PRESETS[0].look)().menu, MenuStyle::Classic, "the shipped default stays Plasma's menu");
    }

    #[test]
    fn undo_keeps_your_own_setup_while_you_only_try_presets() {
        let (mine, a, b) = ((PRESETS[3].look)(), (PRESETS[1].look)(), (PRESETS[2].look)());
        // first preset: what is there now is saved
        assert_eq!(keep_before(None, mine.clone(), None).0, mine);
        // a second preset on top of the first: still your own setup
        let stored = Saved { before: mine.clone(), layout: None, after: a.clone() };
        assert_eq!(keep_before(Some(stored.clone()), a.clone(), None).0, mine);
        // you changed something yourself after the preset: that is the one to keep now
        assert_eq!(keep_before(Some(stored), b.clone(), None).0, b);
    }

    #[test]
    fn the_saved_setup_survives_a_round_trip_through_the_file_format() {
        let stored = Saved { before: (PRESETS[1].look)(), layout: crate::backend::panel_layout::parse("top;3=org.kde.plasma.icontasks"), after: (PRESETS[4].look)() };
        let text = serde_json::to_string(&stored).unwrap();
        assert_eq!(serde_json::from_str::<Saved>(&text).unwrap(), stored);
    }

    #[test]
    fn the_default_look_matches_the_zohara_taskbar_default() {
        assert_eq!((PRESETS[0].look)().bar, Bar::default());
    }

    #[test]
    fn mac_style_has_buttons_left_and_jelly_on() {
        let l = (PRESETS[1].look)();
        assert_eq!(l.side, ButtonSide::Left);
        let i = effects::TOGGLES.iter().position(|t| t.id == "wobblywindows").unwrap();
        assert!(l.toggles[i]);
    }

    /// Applies each preset to the real desktop for a moment, checks it took, then puts the original back.
    #[test]
    #[ignore]
    fn live_every_look_applies_to_the_real_desktop_and_the_original_comes_back() {
        let original = capture();
        println!("original: {original:?}");
        for p in &PRESETS {
            let want = (p.look)();
            assert!(apply(&want).ok, "{} was not fully accepted", p.name);
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let got = capture();
            assert_eq!(got.side, want.side, "{} buttons", p.name);
            assert_eq!(got.toggles, want.toggles, "{} effects", p.name);
            assert_eq!(got.choices, want.choices, "{} styles", p.name);
            assert_eq!((got.bar.hiding, got.bar.floating, got.bar.opacity), (want.bar.hiding, want.bar.floating, want.bar.opacity), "{} bar", p.name);
            println!("{}: applied and read back", p.name);
        }
        assert!(apply(&original).ok);
        std::thread::sleep(std::time::Duration::from_millis(2000));
        let back = capture();
        assert_eq!(back.side, original.side);
        assert_eq!(back.toggles, original.toggles);
        assert_eq!(back.choices, original.choices);
        assert_eq!(back.bar, original.bar);
        println!("original restored");
    }
}
