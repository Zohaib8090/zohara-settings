//! What each page shows in Cinnamon: its own settings, by the names Cinnamon's schemas give them.

use super::{choice, clock, installed, names, number, row, section, slider, switch, switch_not, times, Kind, Place, Row, Section, Value};

const INTERFACE: &str = "org.cinnamon.desktop.interface";
const BACKGROUND: &str = "org.cinnamon.desktop.background";
const MOUSE: &str = "org.cinnamon.desktop.peripherals.mouse";
const TOUCHPAD: &str = "org.cinnamon.desktop.peripherals.touchpad";
const KEYBOARD: &str = "org.cinnamon.desktop.peripherals.keyboard";
const A11Y_KEYS: &str = "org.cinnamon.desktop.a11y.keyboard";
const A11Y_APPS: &str = "org.cinnamon.desktop.a11y.applications";
const A11Y_MOUSE: &str = "org.cinnamon.desktop.a11y.mouse";
const LOCK: &str = "org.cinnamon.desktop.screensaver";
const NOTES: &str = "org.cinnamon.desktop.notifications";
const PRIVACY: &str = "org.cinnamon.desktop.privacy";
const SOUND: &str = "org.cinnamon.desktop.sound";
const WINDOWS: &str = "org.cinnamon.desktop.wm.preferences";
const POWER: &str = "org.cinnamon.settings-daemon.plugins.power";
const NIGHT: &str = "org.cinnamon.settings-daemon.plugins.color";
const MUFFIN: &str = "org.cinnamon.muffin";
const CINNAMON: &str = "org.cinnamon";

fn gs(schema: &'static str, key: &'static str) -> Place {
    Place::Gs { schema, key }
}

pub fn sections(page: &str) -> Vec<Section> {
    match page {
        "Display" => display(),
        "Sound" => sound(),
        "Notifications" => notifications(),
        "Power & battery" => power(),
        "Personalization" => personalization(),
        "Mouse" => mouse(),
        "Touchpad" => touchpad(),
        "Keyboard" => keyboard(),
        "Accessibility" => accessibility(),
        "Time & language" => clock_rows(),
        "Privacy & security" => privacy(),
        "Network & internet" => network(),
        "Accounts" => lock(),
        _ => Vec::new(),
    }
}

fn text_size() -> Row {
    slider("Text size", "All text, 1 is the usual size", (0.75, 2.0, 0.05), ("Smaller", "Larger"), gs(INTERFACE, "text-scaling-factor"))
}

fn display() -> Vec<Section> {
    let hour = |h: u32, m: u32| Value::Float(h as f64 + m as f64 / 60.0);
    vec![
        section(
            "Night light",
            "Warmer colours in the evening are easier on the eyes",
            vec![
                switch("Night light", "", gs(NIGHT, "night-light-enabled")),
                choice(
                    "When",
                    "",
                    &[("Sunset to sunrise", "auto"), ("At the times below", "manual"), ("Always", "always")],
                    gs(NIGHT, "night-light-schedule-mode"),
                ),
                clock("From", "", hour, gs(NIGHT, "night-light-schedule-from")),
                clock("Until", "", hour, gs(NIGHT, "night-light-schedule-to")),
                number("Warmth", "In kelvin. Lower is warmer, 6500 is the normal screen colour", (1700.0, 6500.0, 100.0), gs(NIGHT, "night-light-temperature")),
            ],
        ),
        section("Size of text", "", vec![text_size()]),
    ]
}

fn sound() -> Vec<Section> {
    vec![section(
        "Sounds of the desktop",
        "",
        vec![
            switch("Sounds of programs and alerts", "", gs(SOUND, "event-sounds")),
            switch("A sound when the volume changes", "", gs(SOUND, "volume-sound-enabled")),
            switch("Volume above 100%", "Louder than the speakers are made for: the sound can crackle", gs(SOUND, "allow-amplified-volume")),
        ],
    )]
}

fn notifications() -> Vec<Section> {
    vec![section(
        "General",
        "",
        vec![
            switch("Show notifications", "", gs(NOTES, "display-notifications")),
            number("Pop-up duration", "Seconds before a notification disappears", (1.0, 60.0, 1.0), gs(NOTES, "notification-duration")),
            choice("Where they appear", "", &[("At the top", false), ("At the bottom", true)], gs(NOTES, "bottom-notifications")),
            choice(
                "On which screen",
                "",
                &[("The main screen", "primary-screen"), ("The screen in use", "active-screen"), ("Always the same screen", "fixed-screen")],
                gs(NOTES, "notification-screen-display"),
            ),
            switch("Over full screen windows", "", gs(NOTES, "fullscreen-notifications")),
            switch("Clear old ones by themselves", "", gs(NOTES, "remove-old")),
        ],
    )]
}

fn power() -> Vec<Section> {
    let act = |title: &str, key| {
        choice(
            title,
            "",
            &[("Sleep", "suspend"), ("Hibernate", "hibernate"), ("Lock the screen", "blank"), ("Shut down", "shutdown"), ("Do nothing", "nothing")],
            gs(POWER, key),
        )
    };
    let after = [5, 10, 15, 30, 45, 60, 120, 180];
    vec![
        section(
            "Screen and sleep",
            "",
            vec![
                times("Turn the screen off, plugged in", "", &after, 60, gs(POWER, "sleep-display-ac")),
                times("Turn the screen off, on battery", "", &after, 60, gs(POWER, "sleep-display-battery")),
                times("Sleep, plugged in", "", &after, 60, gs(POWER, "sleep-inactive-ac-timeout")),
                times("Sleep, on battery", "", &after, 60, gs(POWER, "sleep-inactive-battery-timeout")),
                switch("Dim the screen first, on battery", "", gs(POWER, "idle-dim-battery")),
                switch("Lock when it goes to sleep", "", gs(POWER, "lock-on-suspend")),
            ],
        ),
        section(
            "Lid and buttons",
            "",
            vec![
                choice(
                    "Power button",
                    "",
                    &[
                        ("Ask what to do", "interactive"),
                        ("Sleep", "suspend"),
                        ("Hibernate", "hibernate"),
                        ("Lock the screen", "blank"),
                        ("Shut down", "shutdown"),
                        ("Do nothing", "nothing"),
                    ],
                    gs(POWER, "button-power"),
                ),
                act("Closing the lid, plugged in", "lid-close-ac-action"),
                act("Closing the lid, on battery", "lid-close-battery-action"),
                choice(
                    "When the battery is almost empty",
                    "",
                    &[("Sleep", "suspend"), ("Hibernate", "hibernate"), ("Shut down", "shutdown"), ("Do nothing", "nothing")],
                    gs(POWER, "critical-battery-action"),
                ),
            ],
        ),
    ]
}

fn personalization() -> Vec<Section> {
    let corner = |title: &str, corner| {
        choice(
            title,
            "",
            &[("Workspace overview", "expo"), ("Window overview", "scale"), ("Show the desktop", "desktop")],
            Place::GsCorner { corner },
        )
    };
    vec![
        section(
            "Background",
            "",
            vec![
                row("Picture", "", Kind::Picture { uri: true }, gs(BACKGROUND, "picture-uri")),
                choice(
                    "Fit",
                    "",
                    &[
                        ("Fill the screen", "zoom"),
                        ("Whole picture", "scaled"),
                        ("Stretch", "stretched"),
                        ("Centre", "centered"),
                        ("Tile", "wallpaper"),
                        ("One picture over all screens", "spanned"),
                        ("No picture", "none"),
                    ],
                    gs(BACKGROUND, "picture-options"),
                ),
            ],
        ),
        section(
            "Look",
            "",
            vec![
                choice(
                    "Dark or light",
                    "For programs that ask the desktop",
                    &[("Programs decide", "default"), ("Dark", "prefer-dark"), ("Light", "prefer-light")],
                    gs("org.x.apps.portal", "color-scheme"),
                ),
                names("Panel and menu theme", "", installed::cinnamon(), "cinnamon", gs("org.cinnamon.theme", "name")),
                names("Program theme", "", installed::gtk(), "Adwaita", gs(INTERFACE, "gtk-theme")),
                names("Icons", "", installed::icons(), "Adwaita", gs(INTERFACE, "icon-theme")),
                names("Pointer", "", installed::pointers(), "Adwaita", gs(INTERFACE, "cursor-theme")),
                number("Pointer size", "", (16.0, 96.0, 8.0), gs(INTERFACE, "cursor-size")),
                row("Font", "", Kind::Font, gs(INTERFACE, "font-name")),
                row("Font of window titles", "", Kind::Font, gs(WINDOWS, "titlebar-font")),
            ],
        ),
        section(
            "Panel",
            "",
            vec![
                number("Height", "In pixels, for every panel", (20.0, 60.0, 1.0), Place::GsPanels { key: "panels-height" }),
                choice(
                    "Hide the panel",
                    "",
                    &[("Never", "false"), ("Always", "true"), ("When a window touches it", "intel")],
                    Place::GsPanels { key: "panels-autohide" },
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
                        ("On the right", ":minimize,maximize,close"),
                        ("On the right, with the window menu", "menu:minimize,maximize,close"),
                        ("On the left", "close,minimize,maximize:"),
                        ("Only close", ":close"),
                    ],
                    gs(WINDOWS, "button-layout"),
                ),
                choice(
                    "A window becomes active",
                    "",
                    &[("When it is clicked", "click"), ("When the pointer is over it", "sloppy")],
                    gs(WINDOWS, "focus-mode"),
                ),
                choice(
                    "Double click on the title bar",
                    "",
                    &[
                        ("Maximize", "toggle-maximize"),
                        ("Minimize", "minimize"),
                        ("Roll it up", "toggle-shade"),
                        ("Full height", "toggle-maximize-vertically"),
                        ("Keep it on top", "toggle-above"),
                        ("Nothing", "none"),
                    ],
                    gs(WINDOWS, "action-double-click-titlebar"),
                ),
                switch("Snap windows to the edges", "Drag a window to an edge or a corner of the screen", gs(MUFFIN, "edge-tiling")),
                choice(
                    "New windows open",
                    "",
                    &[("Where there is room", "automatic"), ("In the centre", "center"), ("At the pointer", "pointer"), ("Where you put them", "manual")],
                    gs(MUFFIN, "placement-mode"),
                ),
                choice(
                    "Alt + Tab shows",
                    "",
                    &[
                        ("Icons", "icons"),
                        ("Pictures", "thumbnails"),
                        ("Icons and pictures", "icons+thumbnails"),
                        ("Icons and the window", "icons+preview"),
                        ("The window", "preview"),
                        ("Coverflow", "coverflow"),
                        ("Timeline", "timeline"),
                    ],
                    gs(CINNAMON, "alttab-switcher-style"),
                ),
                switch("Window effects", "", gs(CINNAMON, "desktop-effects")),
                choice("Speed of the effects", "", &[("Slower", 0i64), ("Usual", 1), ("Faster", 2)], gs(CINNAMON, "window-effect-speed")),
            ],
        ),
        section(
            "Workspaces",
            "",
            vec![
                number("How many", "", (1.0, 16.0, 1.0), gs(WINDOWS, "num-workspaces")),
                switch("Go round from the last to the first", "", gs(MUFFIN, "workspace-cycle")),
                switch("Only on the main screen", "", gs(MUFFIN, "workspaces-only-on-primary")),
                switch("Show the name after a change", "", gs(CINNAMON, "workspace-osd-visible")),
            ],
        ),
        section(
            "Corners of the screen",
            "What a click on the corner does",
            vec![corner("Top left", 0), corner("Top right", 1), corner("Bottom left", 2), corner("Bottom right", 3)],
        ),
    ]
}

fn pointer_rows(schema: &'static str) -> Vec<Row> {
    vec![
        slider("Pointer speed", "", (-1.0, 1.0, 0.1), ("Slower", "Faster"), gs(schema, "speed")),
        switch("Natural scrolling", "The page follows your fingers", gs(schema, "natural-scroll")),
    ]
}

fn mouse() -> Vec<Section> {
    let mut rows = pointer_rows(MOUSE);
    rows.extend([
        choice(
            "Acceleration",
            "",
            &[("The device's own", "default"), ("Faster for quick moves", "adaptive"), ("None", "flat")],
            gs(MOUSE, "accel-profile"),
        ),
        switch("Left-handed", "The right button is the main one", gs(MOUSE, "left-handed")),
        switch("Middle click with both buttons", "", gs(MOUSE, "middle-click-emulation")),
        number("Double-click interval", "Maximum time between clicks, in milliseconds", (100.0, 1000.0, 50.0), gs(MOUSE, "double-click")),
        switch("Show the pointer with Ctrl", "", gs(MOUSE, "locate-pointer")),
    ]);
    vec![section("Mouse", "For every mouse", rows)]
}

fn touchpad() -> Vec<Section> {
    let mut rows = vec![choice(
        "Touchpad",
        "",
        &[("On", "enabled"), ("Off", "disabled"), ("Off while a mouse is plugged in", "disabled-on-external-mouse")],
        gs(TOUCHPAD, "send-events"),
    )];
    rows.extend(pointer_rows(TOUCHPAD));
    rows.extend([
        switch("Tap to click", "", gs(TOUCHPAD, "tap-to-click")),
        switch("Off while typing", "", gs(TOUCHPAD, "disable-while-typing")),
        switch("Scroll with two fingers", "", gs(TOUCHPAD, "two-finger-scrolling-enabled")),
        switch("Scroll at the edge", "", gs(TOUCHPAD, "edge-scrolling-enabled")),
        choice(
            "Right click",
            "",
            &[("The device's own way", "default"), ("Press the bottom right corner", "areas"), ("Press with two fingers", "fingers"), ("None", "none")],
            gs(TOUCHPAD, "click-method"),
        ),
    ]);
    vec![section("Touchpad", "", rows)]
}

fn keyboard() -> Vec<Section> {
    vec![section(
        "Typing",
        "",
        vec![
            switch("Key repeat", "Repeat a character while its key is held down", gs(KEYBOARD, "repeat")),
            number("Repeat delay", "Milliseconds before a held key starts repeating", (100.0, 2000.0, 50.0), gs(KEYBOARD, "delay")),
            number("Time between repeats", "In milliseconds. Less is faster", (10.0, 500.0, 5.0), gs(KEYBOARD, "repeat-interval")),
            switch("Num Lock as you left it", "", gs(KEYBOARD, "remember-numlock-state")),
        ],
    )]
}

fn accessibility() -> Vec<Section> {
    vec![
        section(
            "Vision",
            "",
            vec![
                text_size(),
                switch("High contrast", "", gs(INTERFACE, "high-contrast")),
                switch_not("Reduce animations", "", gs(INTERFACE, "enable-animations")),
                switch("Magnifier", "", gs(A11Y_APPS, "screen-magnifier-enabled")),
                number("Magnifier size", "How many times larger", (1.0, 10.0, 0.5), gs("org.cinnamon.desktop.a11y.magnifier", "mag-factor")),
                switch("Screen reader", "Reads the screen aloud. Needs the program Orca", gs(A11Y_APPS, "screen-reader-enabled")),
            ],
        ),
        section(
            "Keys",
            "",
            vec![
                switch("Sticky keys", "Press Shift, Ctrl, Alt or Super one after the other", gs(A11Y_KEYS, "stickykeys-enable")),
                switch("Slow keys", "A key counts only when it is held", gs(A11Y_KEYS, "slowkeys-enable")),
                switch("Bounce keys", "The same key again too soon is left out", gs(A11Y_KEYS, "bouncekeys-enable")),
                switch("Mouse keys", "The number pad moves the pointer", gs(A11Y_KEYS, "mousekeys-enable")),
                switch("Sound for the lock keys", "A tone when Caps Lock or Num Lock changes", gs(A11Y_KEYS, "togglekeys-enable")),
                switch("On-screen keyboard", "", gs(A11Y_APPS, "screen-keyboard-enabled")),
            ],
        ),
        section(
            "Pointer",
            "",
            vec![
                switch("Click by keeping still", "", gs(A11Y_MOUSE, "dwell-click-enabled")),
                switch("Right click by holding the main button", "", gs(A11Y_MOUSE, "secondary-click-enabled")),
            ],
        ),
    ]
}

fn clock_rows() -> Vec<Section> {
    vec![section(
        "Clock of the desktop",
        "",
        vec![
            switch("24-hour clock", "", gs(INTERFACE, "clock-use-24h")),
            switch("Show the date", "", gs(INTERFACE, "clock-show-date")),
            switch("Show seconds", "", gs(INTERFACE, "clock-show-seconds")),
            choice(
                "The week starts on",
                "",
                &[("As the region says", 7i64), ("Monday", 1), ("Saturday", 6), ("Sunday", 0)],
                gs(INTERFACE, "first-day-of-week"),
            ),
        ],
    )]
}

fn privacy() -> Vec<Section> {
    vec![section(
        "Desktop",
        "",
        vec![
            switch("Remember recent files", "", gs(PRIVACY, "remember-recent-files")),
            number("Forget them after", "Days", (1.0, 365.0, 1.0), gs(PRIVACY, "recent-files-max-age")),
            switch("Empty the bin by itself", "", gs(PRIVACY, "remove-old-trash-files")),
            switch("Remove old temporary files by itself", "", gs(PRIVACY, "remove-old-temp-files")),
            number("Old means", "Days, for the two rows above", (1.0, 365.0, 1.0), gs(PRIVACY, "old-files-age")),
        ],
    )]
}

fn network() -> Vec<Section> {
    vec![section(
        "Proxy",
        "",
        vec![
            choice("Proxy", "", &[("None", "none"), ("At the address below", "manual"), ("Automatic", "auto")], gs("org.gnome.system.proxy", "mode")),
            row("Address of the automatic settings", "", Kind::Text, gs("org.gnome.system.proxy", "autoconfig-url")),
            row("HTTP address", "", Kind::Text, gs("org.gnome.system.proxy.http", "host")),
            number("HTTP port", "", (0.0, 65535.0, 1.0), gs("org.gnome.system.proxy.http", "port")),
            row("HTTPS address", "", Kind::Text, gs("org.gnome.system.proxy.https", "host")),
            number("HTTPS port", "", (0.0, 65535.0, 1.0), gs("org.gnome.system.proxy.https", "port")),
        ],
    )]
}

fn lock() -> Vec<Section> {
    vec![section(
        "Lock screen",
        "",
        vec![
            switch("Lock with the screen saver", "The password is asked for when you come back", gs(LOCK, "lock-enabled")),
            times("The screen saver starts after", "", &[1, 2, 5, 10, 15, 30, 60], 60, gs("org.cinnamon.desktop.session", "idle-delay")),
            choice(
                "Lock that long after it",
                "",
                &[("At once", 0i64), ("15 seconds", 15), ("30 seconds", 30), ("1 minute", 60), ("2 minutes", 120), ("5 minutes", 300), ("10 minutes", 600)],
                gs(LOCK, "lock-delay"),
            ),
            switch("Show how many notifications came", "", gs(LOCK, "show-notifications")),
            switch("Buttons for music", "", gs(LOCK, "allow-media-control")),
            row("Your own line on it", "", Kind::Text, gs(LOCK, "default-message")),
        ],
    )]
}
