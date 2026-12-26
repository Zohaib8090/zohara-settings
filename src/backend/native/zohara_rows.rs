//! What each page shows in Zohara's own desktop: the keys of its compositor's settings file and of its shell's, and what the
//! compositor has switched on now. `later` marks keys that older builds of the compositor do not know: they refuse the whole
//! file for one, so the row is only there where the compositor says what it thinks of the file.

use super::{choice, clock, number, row, section, slider, switch, times, Kind, Place, Section, Value};

fn toml(table: &'static str, key: &'static str, default: impl Into<Value>) -> Place {
    Place::Toml { table, key, default: default.into(), new: false }
}

fn later(table: &'static str, key: &'static str, default: impl Into<Value>) -> Place {
    Place::Toml { table, key, default: default.into(), new: true }
}

fn shell(path: &'static str, key: &'static str, default: impl Into<Value>) -> Place {
    Place::Shell { path, key, default: Some(default.into()) }
}


pub fn sections(page: &str) -> Vec<Section> {
    match page {
        "Display" => display(),
        "Sound" => vec![section(
            "Sounds of the desktop",
            "",
            vec![
                choice("When a program rings", "", &[("Play a sound", "sound"), ("Flash its title bar", "flash"), ("Nothing", "off")], toml("sounds", "bell", "sound")),
                switch("A sound with each notification", "", shell("sounds", "notifications", true)),
            ],
        )],
        "Notifications" => notifications(),
        "Power & battery" => power(),
        "Personalization" => personalization(),
        "Mouse" => mouse(),
        "Touchpad" => touchpad(),
        "Keyboard" => keyboard(),
        "Accessibility" => accessibility(),
        "Privacy & security" => vec![section(
            "Screenshots",
            "",
            vec![
                switch("Copy each picture", "It is on the clipboard at once", toml("screenshots", "copy", true)),
                switch("Show a card with the picture", "", toml("screenshots", "card", true)),
                row("Folder", "Empty: Screenshots in your pictures folder", Kind::Text, toml("screenshots", "folder", "")),
            ],
        )],
        "Accounts" => lock(),
        _ => Vec::new(),
    }
}

fn display() -> Vec<Section> {
    let time = |h: u32, m: u32| Value::Text(format!("{h:02}:{m:02}"));
    vec![
        section(
            "Night light",
            "Warmer colours in the evening are easier on the eyes",
            vec![
                switch("On now", "", Place::Live { word: "night-light" }),
                choice(
                    "By itself",
                    "",
                    &[("No", "off"), ("Sunset to sunrise", "sunset"), ("At the times below", "custom")],
                    toml("night_light", "schedule", "off"),
                ),
                clock("From", "", time, toml("night_light", "from", "19:00")),
                clock("Until", "", time, toml("night_light", "to", "07:00")),
                number("Warmth", "In kelvin. Lower is warmer, 6500 is the normal screen colour", (2000.0, 6500.0, 100.0), toml("night_light", "temperature", 4000i64)),
            ],
        ),
        section(
            "Size and turning",
            "",
            vec![
                slider("Text size", "All text, 1 is the usual size", (0.8, 2.0, 0.05), ("Smaller", "Larger"), Place::Live { word: "text-scale" }),
                choice(
                    "Turn the screen with the laptop",
                    "",
                    &[("In tablet mode", "tablet"), ("Always", "always"), ("Never", "never")],
                    later("display", "auto_rotate", "tablet"),
                ),
                choice("Tablet mode", "", &[("When the laptop is folded", "auto"), ("On", "on"), ("Off", "off")], later("tablet", "mode", "auto")),
                switch("Touch screen", "", later("touchscreen", "enabled", true)),
            ],
        ),
    ]
}

fn notifications() -> Vec<Section> {
    let card = |title: &str, key| switch(title, "", later("notices", key, true));
    vec![
        section(
            "General",
            "",
            vec![
                number("Pop-up duration", "Seconds before a notification disappears", (1.0, 60.0, 1.0), shell("notifications", "popup_seconds", 5i64)),
                switch("Hide what they say while the screen is locked", "", shell("notifications", "hide_when_locked", true)),
                switch("Quiet while a window is full screen", "", shell("notifications", "quiet_fullscreen", true)),
            ],
        ),
        section(
            "Cards after a change",
            "A short card on the screen in use",
            vec![
                card("Desktop", "desktop"),
                card("Caps Lock", "caps_lock"),
                card("Num Lock", "num_lock"),
                card("Keyboard layout", "layout"),
                card("Microphone", "microphone"),
                card("Keyboard light", "keyboard_light"),
                card("Touchpad", "touchpad"),
                card("Touch screen", "touchscreen"),
                card("Rotation lock", "rotation_lock"),
                card("Music", "media"),
            ],
        ),
    ]
}

fn power() -> Vec<Section> {
    let after = [1, 2, 5, 10, 15, 30, 45, 60, 120, 180];
    vec![
        section(
            "Screen and sleep",
            "",
            vec![
                times("Turn the screen off", "", &after, 60, toml("power", "screen_off_after", 600i64)),
                number("Dim it first", "Seconds before the screen goes off, 0 for never", (0.0, 120.0, 5.0), later("power", "dim_before_off", 15i64)),
                times("Sleep, plugged in", "", &after, 60, toml("power", "suspend_after", 0i64)),
                times("Sleep, on battery", "", &after, 60, toml("power", "suspend_after_on_battery", 900i64)),
            ],
        ),
        section(
            "Lid and buttons",
            "",
            vec![
                choice(
                    "Power button",
                    "",
                    &[("Sleep", "sleep"), ("Power menu", "menu"), ("Lock the screen", "lock"), ("Shut down", "shutdown"), ("Do nothing", "nothing")],
                    later("power", "power_button", "sleep"),
                ),
                choice("Closing the lid", "", &[("Sleep", "sleep"), ("Lock the screen", "lock"), ("Do nothing", "nothing")], later("power", "lid_close", "sleep")),
                choice(
                    "When the battery is almost empty",
                    "",
                    &[("Sleep", "sleep"), ("Hibernate", "hibernate"), ("Shut down", "shutdown"), ("Do nothing", "nothing")],
                    later("power", "critical_battery", "sleep"),
                ),
                number("Almost empty means", "Percent left", (1.0, 20.0, 1.0), later("power", "critical_battery_percent", 3i64)),
            ],
        ),
    ]
}

fn personalization() -> Vec<Section> {
    let corner = |title: &str, key| {
        choice(
            title,
            "",
            &[
                ("Nothing", "none"),
                ("Window overview", "overview"),
                ("Show the desktop", "show-desktop"),
                ("Start menu", "start-menu"),
                ("Quick settings", "quick-settings"),
                ("Lock the screen", "lock"),
            ],
            toml("corners", key, "none"),
        )
    };
    vec![
        section(
            "Background",
            "",
            vec![
                row("Picture", "", Kind::Picture { uri: false }, toml("appearance", "wallpaper", "")),
                choice(
                    "Fit",
                    "",
                    &[("Fill the screen", "fill"), ("Whole picture", "fit"), ("Stretch", "stretch"), ("Centre", "center"), ("Tile", "tile")],
                    later("appearance", "wallpaper_fit", "fill"),
                ),
            ],
        ),
        section(
            "Look",
            "",
            vec![
                choice("Dark or light", "", &[("Dark", "dark"), ("Light", "light")], shell("look", "mode", "dark")),
                switch("Animations", "", toml("appearance", "animations", true)),
                number("Round corners of windows", "0 is square", (0.0, 24.0, 1.0), toml("appearance", "corner_radius", 8i64)),
                switch("Shadows of windows", "", later("appearance", "shadow", true)),
                number("Size of the shadows", "", (4.0, 64.0, 2.0), later("appearance", "shadow_size", 24i64)),
                slider("Strength of the shadows", "", (0.0, 1.0, 0.05), ("Light", "Dark"), later("appearance", "shadow_strength", 0.35)),
                switch("Dim the windows not in use", "", later("appearance", "dim_inactive", false)),
                switch("Dim a window behind its question", "", toml("appearance", "dim_parent", false)),
                number("Pointer size", "", (16.0, 96.0, 8.0), shell("ui.cursor", "size", 24i64)),
            ],
        ),
        section(
            "Bars",
            "",
            vec![
                choice(
                    "Where they are",
                    "",
                    &[("At the bottom", "bottom"), ("At the top", "top"), ("On the left", "left"), ("On the right", "right")],
                    Place::Shell { path: "bar", key: "edge", default: None },
                ),
                choice(
                    "Hide them",
                    "",
                    &[("Never", "always"), ("Always", "auto-hide"), ("When a window touches them", "dodge-windows")],
                    Place::Shell { path: "bar", key: "visibility", default: None },
                ),
                number("Height", "In pixels", (24.0, 96.0, 1.0), Place::Shell { path: "bar", key: "size", default: None }),
                switch("Recommended in the start menu", "", shell("launcher", "recommended", true)),
            ],
        ),
        section(
            "Windows",
            "",
            vec![
                choice("Buttons", "", &[("On the right", "right"), ("On the left", "left")], shell("windows", "buttons", "right")),
                choice(
                    "A window becomes active",
                    "",
                    &[("When it is clicked", "click"), ("When the pointer is over it", "follows-mouse")],
                    toml("windows", "focus", "click"),
                ),
                choice("New windows open", "", &[("Each a little further down", "cascade"), ("In the centre", "center")], toml("windows", "place", "cascade")),
                switch("Open where they were closed", "", toml("windows", "remember", false)),
                switch("Snap layouts", "On the maximize button and with Super + Z", toml("windows", "snap_layouts", true)),
                switch("Offer the other windows after a snap", "", toml("appearance", "snap_assist", true)),
                switch("Shake a window to minimize the others", "", toml("windows", "shake", true)),
                switch("Show the size while a window is resized", "", toml("windows", "show_size", true)),
                choice("Alt + Tab shows", "", &[("Pictures", "thumbnails"), ("A list", "list")], later("windows", "switcher", "thumbnails")),
                switch("Alt + Tab shows the chosen window", "", later("windows", "switcher_peek", true)),
                switch("Menu on the desktop", "With a right click on the wallpaper", later("windows", "desktop_menu", true)),
                number("Resistance between screens", "How far the pointer pushes before it crosses, 0 for none", (0.0, 200.0, 5.0), toml("windows", "edge_resistance", 0i64)),
            ],
        ),
        section(
            "Desktops",
            "",
            vec![
                number("How many", "", (1.0, 16.0, 1.0), toml("desktops", "count", 4i64)),
                switch("Add and remove them as needed", "", toml("desktops", "dynamic", false)),
            ],
        ),
        section(
            "Corners of the screen",
            "What happens when the pointer is pushed into one",
            vec![
                corner("Top left", "top_left"),
                corner("Top right", "top_right"),
                corner("Bottom left", "bottom_left"),
                corner("Bottom right", "bottom_right"),
            ],
        ),
    ]
}

fn mouse() -> Vec<Section> {
    vec![section(
        "Mouse",
        "For every mouse",
        vec![
            slider("Pointer speed", "", (-1.0, 1.0, 0.1), ("Slower", "Faster"), toml("mouse", "speed", 0.0)),
            choice("Acceleration", "", &[("Faster for quick moves", "adaptive"), ("None", "flat")], toml("mouse", "acceleration", "adaptive")),
            switch("Natural scrolling", "The page follows your fingers", toml("mouse", "natural_scroll", false)),
            number("Scroll speed", "", (0.1, 10.0, 0.1), toml("mouse", "scroll_speed", 1.0)),
            switch("Left-handed", "The right button is the main one", toml("mouse", "left_handed", false)),
            number("Hide the pointer after", "Seconds without a movement, 0 for never", (0.0, 600.0, 1.0), toml("mouse", "hide_after", 0i64)),
            switch("Hide the pointer while typing", "", toml("mouse", "hide_while_typing", false)),
        ],
    )]
}

fn touchpad() -> Vec<Section> {
    vec![
        section(
            "Touchpad",
            "",
            vec![
                slider("Pointer speed", "", (-1.0, 1.0, 0.1), ("Slower", "Faster"), toml("touchpad", "speed", 0.0)),
                switch("Tap to click", "", toml("touchpad", "tap", true)),
                switch("Natural scrolling", "The page follows your fingers", toml("touchpad", "natural_scroll", false)),
                number("Scroll speed", "", (0.1, 10.0, 0.1), toml("touchpad", "scroll_speed", 1.0)),
                switch("Off while typing", "", toml("touchpad", "disable_while_typing", true)),
                switch("Off while a mouse is plugged in", "", toml("touchpad", "off_with_mouse", false)),
                choice("Right click", "", &[("Press the bottom right corner", "corner"), ("Press with two fingers", "two_fingers")], toml("touchpad", "secondary_click", "corner")),
                switch("Left-handed", "", toml("touchpad", "left_handed", false)),
            ],
        ),
        section(
            "Swipes",
            "",
            vec![
                switch("Swipes with three and four fingers", "", later("gestures", "enabled", true)),
                switch("The desktops follow your fingers", "", later("gestures", "natural", true)),
            ],
        ),
    ]
}

fn keyboard() -> Vec<Section> {
    vec![section(
        "Typing",
        "",
        vec![
            number("Repeat delay", "Milliseconds before a held key starts repeating", (100.0, 2000.0, 50.0), toml("keyboard", "repeat_delay", 200i64)),
            number("Repeat rate", "Characters per second while repeating, 0 for no repeat", (0.0, 100.0, 1.0), toml("keyboard", "repeat_rate", 25i64)),
            switch("Num Lock on after sign-in", "", toml("keyboard", "num_lock", false)),
            choice(
                "On-screen keyboard",
                "",
                &[("On a touch screen", "auto"), ("Always", "always"), ("Never", "never")],
                later("keyboard", "on_screen", "auto"),
            ),
        ],
    )]
}

fn accessibility() -> Vec<Section> {
    let live = |title: &str, note: &str, word| switch(title, note, Place::Live { word });
    vec![
        section(
            "Vision",
            "",
            vec![
                slider("Text size", "All text, 1 is the usual size", (0.8, 2.0, 0.05), ("Smaller", "Larger"), Place::Live { word: "text-scale" }),
                live("Animations", "", "animations"),
                choice(
                    "Colour filter",
                    "",
                    &[
                        ("None", "off"),
                        ("Inverted", "invert"),
                        ("Grey", "grey"),
                        ("Red and green (protanopia)", "protanopia"),
                        ("Red and green (deuteranopia)", "deuteranopia"),
                        ("Blue and yellow (tritanopia)", "tritanopia"),
                    ],
                    Place::Live { word: "colour-filter" },
                ),
                live("Ring the pointer with Ctrl", "Press and let go Ctrl alone", "locate-pointer"),
                live("Shake the pointer to find it", "It grows for a moment", "shake-pointer"),
            ],
        ),
        section(
            "Keys",
            "",
            vec![
                live("Sticky keys", "Press Shift, Ctrl, Alt or Super one after the other", "sticky-keys"),
                live("Slow keys", "A key counts only when it is held", "slow-keys"),
                live("Bounce keys", "The same key again too soon is left out", "bounce-keys"),
                live("Mouse keys", "The number pad moves the pointer", "mouse-keys"),
            ],
        ),
    ]
}

fn lock() -> Vec<Section> {
    vec![section(
        "Lock screen",
        "",
        vec![
            switch("Lock after the screen went off by itself", "", later("power", "lock_when_idle", true)),
            number("Lock that long after it", "Seconds", (0.0, 3600.0, 10.0), later("power", "lock_delay", 30i64)),
            choice(
                "Notifications on it",
                "",
                &[("How many came", "count"), ("From which programs", "programs"), ("Nothing", "off")],
                later("lock", "notifications", "count"),
            ),
            choice(
                "Music on it",
                "",
                &[("Buttons", "controls"), ("Buttons and the title", "full"), ("Nothing", "off")],
                later("lock", "media", "controls"),
            ),
            switch("Power button on it", "", later("lock", "power", true)),
            switch("Show the password while an eye button is held", "", later("lock", "reveal", false)),
            row("Your own line on it", "", Kind::Text, later("lock", "message", "")),
        ],
    )]
}
