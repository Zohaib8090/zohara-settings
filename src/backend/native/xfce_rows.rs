//! What each page shows in Xfce: the properties its own programs read, with what those do while a property is not set.

use super::xfce::{device_key, pointers, Pointer};
use super::{choice, installed, names, number, row, section, slider, switch, times, Kind, Place, Section, Value};

fn xf(channel: &'static str, prop: impl Into<String>, ty: &'static str, default: impl Into<Value>) -> Place {
    Place::Xf { channel, prop: prop.into(), ty, default: default.into() }
}

fn on(channel: &'static str, prop: impl Into<String>, default: bool) -> Place {
    xf(channel, prop, "bool", default)
}

/// Windows and workspaces.
fn wm(prop: &str, ty: &'static str, default: impl Into<Value>) -> Place {
    xf("xfwm4", format!("/general/{prop}"), ty, default)
}

/// The power manager.
fn pm(prop: &str, ty: &'static str, default: impl Into<Value>) -> Place {
    xf("xfce4-power-manager", format!("/xfce4-power-manager/{prop}"), ty, default)
}

pub fn sections(page: &str) -> Vec<Section> {
    match page {
        "Display" => vec![section(
            "Size of everything",
            "",
            vec![
                choice(
                    "Windows and icons",
                    "Programs that are open now change after they are opened again",
                    &[("Usual", 1i64), ("Twice as large", 2)],
                    xf("xsettings", "/Gdk/WindowScalingFactor", "int", 1i64),
                ),
                text_size(),
            ],
        )],
        "Sound" => vec![section(
            "Sounds of the desktop",
            "",
            vec![
                switch("Sounds of programs and alerts", "", on("xsettings", "/Net/EnableEventSounds", false)),
                switch("Sounds for clicks and keys", "", on("xsettings", "/Net/EnableInputFeedbackSounds", false)),
            ],
        )],
        "Notifications" => vec![notifications()],
        "Power & battery" => power(),
        "Personalization" => personalization(),
        "Mouse" => mouse(&pointers()),
        "Touchpad" => touchpad(&pointers()),
        "Keyboard" => vec![section(
            "Typing",
            "",
            vec![
                switch("Key repeat", "Repeat a character while its key is held down", on("keyboards", "/Default/KeyRepeat", true)),
                number("Repeat delay", "Milliseconds before a held key starts repeating", (100.0, 2000.0, 50.0), xf("keyboards", "/Default/KeyRepeat/Delay", "int", 500i64)),
                number("Repeat rate", "Characters per second while repeating", (1.0, 100.0, 1.0), xf("keyboards", "/Default/KeyRepeat/Rate", "int", 20i64)),
                switch("Num Lock as you left it", "", on("keyboards", "/Default/RestoreNumlock", true)),
            ],
        )],
        "Accessibility" => accessibility(),
        "Accounts" => lock(),
        _ => Vec::new(),
    }
}

fn text_size() -> super::Row {
    // -1: what the screen says it has, which is 96 on nearly all of them
    choice(
        "Text size",
        "",
        &[("As the screen says", -1i64), ("Smaller", 84), ("Usual", 96), ("Large", 108), ("Larger", 120), ("Very large", 144), ("Twice as large", 192)],
        xf("xsettings", "/Xft/DPI", "int", -1i64),
    )
}

fn notifications() -> Section {
    let own = |prop: &str, ty, default: Value| xf("xfce4-notifyd", format!("/{prop}"), ty, default);
    section(
        "General",
        "",
        vec![
            switch("Do not disturb", "Stop notification pop-ups until you turn this off", own("do-not-disturb", "bool", false.into())),
            switch("Pop-ups go away by themselves", "", own("expire-timeout-enabled", "bool", true.into())),
            number("Pop-up duration", "Seconds before a notification disappears", (1.0, 60.0, 1.0), own("expire-timeout", "int", 10i64.into())),
            choice(
                "Where they appear",
                "",
                &[
                    ("Top left", "top-left"),
                    ("Top, in the middle", "top-center"),
                    ("Top right", "top-right"),
                    ("Bottom left", "bottom-left"),
                    ("Bottom, in the middle", "bottom-center"),
                    ("Bottom right", "bottom-right"),
                ],
                own("notify-location", "string", "top-left".into()),
            ),
            switch("Slide out", "", own("do-slideout", "bool", false.into())),
            switch("Silent", "No sounds with notifications", own("mute-sounds", "bool", false.into())),
            switch("Keep them in the history", "", own("notification-log", "bool", false.into())),
        ],
    )
    .needs("/usr/lib/xfce4/notifyd/xfce4-notifyd", "Xfce's notifications are not installed. They are in the package xfce4-notifyd.")
}

fn power() -> Vec<Section> {
    let after = [1, 2, 5, 10, 15, 30, 45, 60, 120, 180];
    let lid = |title: &str, prop| {
        choice(
            title,
            "",
            &[("Sleep", 1i64), ("Hibernate", 2), ("Lock the screen", 3), ("Turn the screen off", 0), ("Shut down", 7), ("Do nothing", 4)],
            pm(prop, "uint", 3i64),
        )
    };
    let missing = "Xfce's power manager is not installed. It is in the package xfce4-power-manager.";
    vec![
        section(
            "Screen and sleep",
            "",
            vec![
                switch("Turn the screen off by itself", "After the times below", pm("dpms-enabled", "bool", true)),
                times("Turn the screen off, plugged in", "", &after, 1, pm("dpms-on-ac-off", "uint", 15i64)),
                times("Turn the screen off, on battery", "", &after, 1, pm("dpms-on-battery-off", "uint", 10i64)),
                times("Sleep, plugged in", "", &after, 1, pm("inactivity-on-ac", "uint", 0i64)),
                times("Sleep, on battery", "", &after, 1, pm("inactivity-on-battery", "uint", 0i64)),
                switch("Lock when it goes to sleep", "", pm("lock-screen-suspend-hibernate", "bool", true)),
                switch("Presentation", "The screen stays on and nothing goes to sleep", pm("presentation-mode", "bool", false)),
            ],
        )
        .needs("xfce4-power-manager", missing),
        section(
            "Lid and buttons",
            "",
            vec![
                choice(
                    "Power button",
                    "",
                    &[("Ask what to do", 3i64), ("Sleep", 1), ("Hibernate", 2), ("Shut down", 4), ("Do nothing", 0)],
                    pm("power-button-action", "uint", 0i64),
                ),
                lid("Closing the lid, plugged in", "lid-action-on-ac"),
                lid("Closing the lid, on battery", "lid-action-on-battery"),
                choice(
                    "When the battery is almost empty",
                    "",
                    &[("Ask what to do", 3i64), ("Sleep", 1), ("Hibernate", 2), ("Shut down", 4), ("Do nothing", 0)],
                    pm("critical-power-action", "uint", 0i64),
                ),
                number("Almost empty means", "Percent left", (1.0, 70.0, 1.0), pm("critical-power-level", "uint", 10i64)),
            ],
        )
        .needs("xfce4-power-manager", missing),
    ]
}

fn personalization() -> Vec<Section> {
    vec![
        section(
            "Background",
            "The same on every screen and workspace",
            vec![
                row("Picture", "", Kind::Picture { uri: false }, Place::XfPictures { what: "last-image", ty: "string", default: "".into() }),
                choice(
                    "Fit",
                    "",
                    &[("Fill the screen", 5i64), ("Whole picture", 4), ("Stretch", 3), ("Centre", 1), ("Tile", 2), ("No picture", 0)],
                    Place::XfPictures { what: "image-style", ty: "int", default: 5i64.into() },
                ),
            ],
        ),
        section(
            "Look",
            "",
            vec![
                names("Program theme", "", installed::gtk(), "Adwaita", xf("xsettings", "/Net/ThemeName", "string", "Adwaita")),
                names("Window theme", "", installed::xfwm(), "Default", wm("theme", "string", "Default")),
                names("Icons", "", installed::icons(), "Adwaita", xf("xsettings", "/Net/IconThemeName", "string", "Adwaita")),
                names("Pointer", "", installed::pointers(), "Adwaita", xf("xsettings", "/Gtk/CursorThemeName", "string", "Adwaita")),
                number("Pointer size", "", (16.0, 96.0, 8.0), xf("xsettings", "/Gtk/CursorThemeSize", "int", 24i64)),
                row("Font", "", Kind::Font, xf("xsettings", "/Gtk/FontName", "string", "Sans 10")),
                row("Font for code", "", Kind::Font, xf("xsettings", "/Gtk/MonospaceFontName", "string", "Monospace 10")),
                row("Font of window titles", "", Kind::Font, wm("title_font", "string", "Sans Bold 9")),
                choice(
                    "Smooth edges of letters",
                    "",
                    &[("As the system says", -1i64), ("On", 1), ("Off", 0)],
                    xf("xsettings", "/Xft/Antialias", "int", -1i64),
                ),
            ],
        ),
        section(
            "Windows",
            "",
            vec![
                choice(
                    "Buttons",
                    "",
                    &[
                        ("On the right, with the window menu", "O|SHMC"),
                        ("On the right", "|HMC"),
                        ("On the left", "CHM|"),
                        ("Only close", "|C"),
                    ],
                    wm("button_layout", "string", "O|SHMC"),
                ),
                choice(
                    "A window becomes active",
                    "",
                    &[("When it is clicked", true), ("When the pointer is over it", false)],
                    wm("click_to_focus", "bool", true),
                ),
                switch("Come to the front when active", "", wm("raise_on_focus", "bool", false)),
                choice(
                    "Double click on the title bar",
                    "",
                    &[("Maximize", "maximize"), ("Minimize", "hide"), ("Roll it up", "shade"), ("Fill the free space", "fill"), ("Nothing", "none")],
                    wm("double_click_action", "string", "maximize"),
                ),
                switch("Snap to half the screen", "Drag a window to an edge of the screen", wm("tile_on_move", "bool", true)),
                switch("Stick to the edges of the screen", "", wm("snap_to_border", "bool", true)),
                switch("Stick to other windows", "", wm("snap_to_windows", "bool", false)),
                choice("New windows open", "", &[("In the centre", "center"), ("At the pointer", "mouse")], wm("placement_mode", "string", "center")),
            ],
        ),
        section(
            "Effects",
            "",
            vec![
                switch("Shadows and see-through windows", "Off is easier for an old computer", wm("use_compositing", "bool", true)),
                switch("Shadows of windows", "", wm("show_frame_shadow", "bool", true)),
                switch("Shadows of menus", "", wm("show_popup_shadow", "bool", false)),
                number("Windows not in use", "How solid, in percent", (10.0, 100.0, 5.0), wm("inactive_opacity", "int", 100i64)),
                number("Windows while they are moved", "How solid, in percent", (10.0, 100.0, 5.0), wm("move_opacity", "int", 100i64)),
            ],
        ),
        section(
            "Workspaces",
            "",
            vec![
                number("How many", "", (1.0, 16.0, 1.0), wm("workspace_count", "int", 4i64)),
                switch("Go to the next one with the pointer at the edge", "", wm("wrap_workspaces", "bool", false)),
                switch("Go to the next one with a window at the edge", "", wm("wrap_windows", "bool", true)),
                switch("Alt + Tab shows the windows of all of them", "", wm("cycle_workspaces", "bool", false)),
            ],
        ),
    ]
}

/// Xfce keeps the settings of each mouse by itself.
pub fn mouse(devices: &[Pointer]) -> Vec<Section> {
    let mut out: Vec<Section> = devices
        .iter()
        .filter(|d| !d.touchpad)
        .map(|d| {
            let of = |p: &str, ty, default: Value| xf("pointers", format!("/{}/{p}", device_key(&d.name)), ty, default);
            section(
                &d.name,
                "",
                vec![
                    slider("Pointer speed", "", (0.0, 10.0, 0.5), ("Slower", "Faster"), of("Acceleration", "double", 5.0.into())),
                    switch("Natural scrolling", "The page follows your fingers", of("ReverseScrolling", "bool", false.into())),
                    choice("Main button", "", &[("Left", true), ("Right", false)], of("RightHanded", "bool", true.into())),
                ],
            )
        })
        .collect();
    out.push(section(
        "General",
        "",
        vec![number("Double-click interval", "Maximum time between clicks, in milliseconds", (100.0, 1000.0, 50.0), xf("xsettings", "/Net/DoubleClickTime", "int", 400i64))],
    ));
    out
}

pub fn touchpad(devices: &[Pointer]) -> Vec<Section> {
    let mut out: Vec<Section> = devices
        .iter()
        .filter(|d| d.touchpad)
        .map(|d| {
            let of = |p: &str, ty, default: Value| xf("pointers", format!("/{}/{p}", device_key(&d.name)), ty, default);
            let int = |title: &str, note: &str, p: &str, default: i64| {
                row(title, note, Kind::Switch { on: 1i64.into(), off: 0i64.into() }, of(&format!("Properties/{p}"), "int", default.into()))
            };
            section(
                &d.name,
                "",
                vec![
                    int("Touchpad", "", "Device_Enabled", 1),
                    slider("Pointer speed", "", (0.0, 10.0, 0.5), ("Slower", "Faster"), of("Acceleration", "double", 5.0.into())),
                    int("Tap to click", "", "libinput_Tapping_Enabled", 0),
                    switch("Natural scrolling", "The page follows your fingers", of("ReverseScrolling", "bool", false.into())),
                    choice("Main button", "", &[("Left", true), ("Right", false)], of("RightHanded", "bool", true.into())),
                ],
            )
        })
        .collect();
    if !out.is_empty() {
        out.push(section("General", "", vec![switch("Off while typing", "", on("pointers", "/DisableTouchpadWhileTyping", false))]));
    }
    out
}

fn accessibility() -> Vec<Section> {
    let own = |prop: &str| on("accessibility", format!("/{prop}"), false);
    vec![
        section("Vision", "", vec![text_size(), switch("Show the pointer with Ctrl", "", own("FindCursor"))]),
        section(
            "Keys",
            "",
            vec![
                switch("Sticky keys", "Press Shift, Ctrl, Alt or Super one after the other", own("StickyKeys")),
                switch("Slow keys", "A key counts only when it is held", own("SlowKeys")),
                switch("Bounce keys", "The same key again too soon is left out", own("BounceKeys")),
                switch("Mouse keys", "The number pad moves the pointer", own("MouseKeys")),
            ],
        ),
    ]
}

fn lock() -> Vec<Section> {
    let own = |prop: &str, ty, default: Value| xf("xfce4-screensaver", format!("/{prop}"), ty, default);
    vec![
        section(
            "Lock screen",
            "",
            vec![
                switch("Screen saver", "", own("saver/enabled", "bool", true.into())),
                number("It starts after", "Minutes", (1.0, 240.0, 1.0), own("saver/idle-activation/delay", "int", 5i64.into())),
                switch("Lock with the screen saver", "The password is asked for when you come back", own("lock/saver-activation/enabled", "bool", true.into())),
                number("Lock that long after it", "Minutes", (0.0, 120.0, 1.0), own("lock/saver-activation/delay", "int", 0i64.into())),
                switch("Lock when it goes to sleep", "", own("lock/sleep-activation", "bool", true.into())),
            ],
        )
        .needs("xfce4-screensaver", "Xfce's screen saver is not installed, so the screen does not lock by itself. It is in the package xfce4-screensaver."),
        section(
            "Signing out",
            "",
            vec![
                switch("Ask before signing out", "", on("xfce4-session", "/general/PromptOnLogout", true)),
                switch("Open the same programs next time", "", on("xfce4-session", "/general/SaveOnExit", true)),
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_device_has_its_own_section_under_xfces_name_for_it() {
        let d = [Pointer { name: "Logitech M185: 2.4".into(), touchpad: false }, Pointer { name: "ELAN Touchpad".into(), touchpad: true }];
        let m = mouse(&d);
        assert_eq!((m.len(), m[0].title.as_str()), (2, "Logitech M185: 2.4"));
        assert!(matches!(&m[0].rows[0].place, Place::Xf { prop, .. } if prop == "/Logitech_M185_24/Acceleration"));
        let t = touchpad(&d);
        assert!(matches!(&t[0].rows[2].place, Place::Xf { prop, .. } if prop == "/ELAN_Touchpad/Properties/libinput_Tapping_Enabled"));
        assert_eq!((mouse(&[]).len(), touchpad(&[]).len()), (1, 0), "no touchpad, no page of switches");
    }
}
