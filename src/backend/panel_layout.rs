//! The order of everything on the taskbar (the panel with the app icons), read and put back through Plasma's
//! scripting. Used to undo a preset exactly, including spacers a person arranged by hand.

use serde::{Deserialize, Serialize};

pub const SPACER: &str = "org.kde.plasma.panelspacer";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub location: String,
    /// (widget id, widget type), in taskbar order.
    pub widgets: Vec<(u32, String)>,
}

impl Layout {
    /// How the icons are lined up: 0 start, 1 centre, 2 end. Spacers decide it (none, two, one).
    pub fn align(&self) -> u32 {
        match self.widgets.iter().filter(|w| w.1 == SPACER).count() {
            0 => 0,
            1 => 2,
            _ => 1,
        }
    }
}

pub const READ_SCRIPT: &str = r#"var out = ""; panels().forEach(function (p) {
  if (out != "") return;
  var ws = p.widgets().slice().sort(function (a, b) { return a.index - b.index; });
  if (!ws.some(function (w) { return w.type == "org.kde.plasma.icontasks" || w.type == "org.kde.plasma.taskmanager"; })) return;
  out = p.location + ";" + ws.map(function (w) { return w.id + "=" + w.type; }).join(",");
}); print(out);"#;

/// `bottom;67=org.kde.plasma.panelspacer,70=org.kde.plasma.kickoff` -> Layout.
pub fn parse(text: &str) -> Option<Layout> {
    let (location, list) = text.trim().split_once(';')?;
    let widgets: Vec<(u32, String)> = list.split(',').filter_map(|w| w.split_once('=')).filter_map(|(id, t)| Some((id.parse().ok()?, t.to_string()))).collect();
    (!location.is_empty() && !widgets.is_empty()).then(|| Layout { location: location.to_string(), widgets })
}

/// Puts the taskbar back in the saved order. Spacers are made anew; the Start menu button may have been swapped
/// since, so any Start menu button stands for the saved one; widgets that are gone are skipped.
pub fn restore_script(layout: &Layout) -> String {
    let location: String = layout.location.chars().filter(char::is_ascii_alphabetic).collect();
    let list = layout
        .widgets
        .iter()
        .map(|(id, t)| {
            let t: String = t.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).collect();
            format!("[{id},\"{t}\"]")
        })
        .collect::<Vec<_>>()
        .join(",");
    let launcher = super::start_menu_style::is_launcher_js("t");
    format!(
        r#"var saved = [{list}];
function isLauncher(t) {{ return {launcher}; }}
panels().forEach(function (p) {{
  var ws = p.widgets();
  if (!ws.some(function (w) {{ return w.type == "org.kde.plasma.icontasks" || w.type == "org.kde.plasma.taskmanager"; }})) return;
  p.location = "{location}";
  p.widgets().forEach(function (w) {{ if (w.type == "{SPACER}") w.remove(); }});
  var at = 0;
  saved.forEach(function (s) {{
    var found = null;
    if (s[1] == "{SPACER}") found = p.addWidget("{SPACER}");
    else p.widgets().forEach(function (w) {{ if (!found && (w.id == s[0] || (isLauncher(s[1]) && isLauncher(w.type)))) found = w; }});
    if (found) {{ found.index = at; at++; }}
  }});
}});"#
    )
}

pub fn read() -> Option<Layout> {
    let out = crate::pages::start_menu::plasma_script(READ_SCRIPT)?;
    parse(&crate::pages::start_menu::reply_text(&out))
}

pub fn restore(layout: &Layout) -> bool {
    crate::pages::start_menu::plasma_script(&restore_script(layout)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn centred() -> Layout {
        parse("bottom;67=org.kde.plasma.panelspacer,70=org.kde.plasma.kickoff,66=org.kde.plasma.icontasks,68=org.kde.plasma.panelspacer,48=org.kde.plasma.systemtray\n").unwrap()
    }

    #[test]
    fn the_layout_is_read_in_order() {
        let l = centred();
        assert_eq!(l.location, "bottom");
        assert_eq!(l.widgets.len(), 5);
        assert_eq!(l.widgets[1], (70, "org.kde.plasma.kickoff".to_string()));
        assert_eq!(l.align(), 1);
        assert!(parse("").is_none());
        assert!(parse("bottom;").is_none());
    }

    #[test]
    fn spacers_decide_the_alignment() {
        assert_eq!(parse("top;1=org.kde.plasma.icontasks").unwrap().align(), 0);
        assert_eq!(parse("top;1=org.kde.plasma.panelspacer,2=org.kde.plasma.icontasks").unwrap().align(), 2);
    }

    #[test]
    fn restoring_names_every_widget_and_cannot_be_used_to_run_other_script() {
        let s = restore_script(&centred());
        assert!(s.contains("[70,\"org.kde.plasma.kickoff\"]"));
        assert!(s.contains("p.location = \"bottom\""));
        let bad = Layout { location: "top\";x()//".to_string(), widgets: vec![(1, "a\"];y()//".to_string())] };
        let s = restore_script(&bad);
        assert!(!s.contains("x()") && !s.contains("y()"));
    }
}
