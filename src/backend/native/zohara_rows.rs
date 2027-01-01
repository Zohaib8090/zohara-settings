//! What each page shows in Zohara's own desktop: the keys of its compositor's settings file and of its shell's, and what the
//! compositor has switched on now. `later` marks keys that older builds of the compositor do not know: they refuse the whole
//! file for one, so the row is only there where the compositor says what it thinks of the file.

use super::{choice, clock, installed, names, number, row, section, sizes, slider, switch, times, Kind, Place, Row, Section, Value};

fn toml(table: &'static str, key: &'static str, default: impl Into<Value>) -> Place {
    Place::Toml { table, key, default: default.into(), new: false }
}

fn later(table: &'static str, key: &'static str, default: impl Into<Value>) -> Place {
    Place::Toml { table, key, default: default.into(), new: true }
}

fn shell(path: &'static str, key: &'static str, default: impl Into<Value>) -> Place {
    Place::Shell { path, key, default: Some(default.into()) }
}

fn part(part: &'static str, key: &'static str, default: impl Into<Value>) -> Place {
    Place::Part { part, key, default: default.into() }
}

fn colour(title: &str, note: &str, place: Place) -> Row {
    row(title, note, Kind::Colour, place)
}

/// Sizes that the desktop chooses by itself until one is set.
const ICONS: [i64; 9] = [16, 18, 20, 22, 24, 28, 32, 40, 48];
/// Where GTK programs, and the desktop's own shell among them, look for their icons and fonts.
pub const PROGRAMS: &str = "org.gnome.desktop.interface";
/// How windows come and go.
const WAYS: [(&str, &str); 6] =
    [("From below", "rise"), ("From above", "drop"), ("From the left", "from-left"), ("From the right", "from-right"), ("Fade", "fade"), ("At once", "none")];
const WAYS_DOWN: [(&str, &str); 7] = [
    ("To the taskbar button", "to-button"),
    ("Downwards", "rise"),
    ("Upwards", "drop"),
    ("To the left", "from-left"),
    ("To the right", "from-right"),
    ("Fade", "fade"),
    ("At once", "none"),
];
/// The clock's words, in the form the desktop reads.
const CLOCKS: [(&str, &str); 7] = [
    ("As the desktop", ""),
    ("14:05", "%H:%M"),
    ("14:05:09", "%H:%M:%S"),
    ("2:05 PM", "%-I:%M %p"),
    ("Mon 14:05", "%a %H:%M"),
    ("Mon 2:05 PM", "%a %-I:%M %p"),
    ("28 Dec 14:05", "%-d %b %H:%M"),
];
const CLOCK_LINES: [(&str, &str); 6] = [
    ("None", ""),
    ("28/12/2026", "%d/%m/%Y"),
    ("12/28/2026", "%m/%d/%Y"),
    ("2026-12-28", "%Y-%m-%d"),
    ("Mon 28 Dec", "%a %-d %b"),
    ("Monday", "%A"),
];
const LETTERS: [i64; 10] = [9, 10, 11, 12, 13, 14, 16, 18, 20, 24];
const ROUND: [i64; 9] = [0, 4, 8, 12, 16, 20, 24, 32, 48];

/// The pointers there are, after the one the system chooses.
fn pointers() -> Vec<(String, Value)> {
    let found = installed::pointers().into_iter().map(|n| (n.clone(), Value::Text(n)));
    std::iter::once(("As the system".to_string(), "".into())).chain(found).collect()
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
        "Privacy & security" => captures(),
        "Accounts" => lock(),
        _ => Vec::new(),
    }
}

fn captures() -> Vec<Section> {
    vec![
        section(
            "Screenshots",
            "",
            vec![
                switch("Copy each picture", "It is on the clipboard at once", toml("screenshots", "copy", true)),
                switch("Show a card with the picture", "", toml("screenshots", "card", true)),
                row("Folder", "Empty: Screenshots in your pictures folder", Kind::Text, toml("screenshots", "folder", "")),
                choice("A picked colour is copied as", "", &[("#RRGGBB", "hex"), ("rgb(r, g, b)", "rgb")], later("colour_pick", "form", "hex")),
            ],
        ),
        section(
            "Screen recording",
            "Super + Shift + R starts one, and stops it",
            vec![
                choice("Pictures a second", "", &[("30", 30i64), ("60", 60i64)], later("recording", "fps", 30i64)),
                switch("Record the computer's sound", "", later("recording", "computer_sound", true)),
                switch("Record the microphone", "The sign on the taskbar shows it", later("recording", "microphone", false)),
                switch("Record the pointer", "", later("recording", "pointer", true)),
                switch("Ring each click", "", later("recording", "clicks", false)),
                number("Count down first", "Seconds, 0 to start at once", (0.0, 10.0, 1.0), later("recording", "countdown", 3i64)),
                choice("Encoding", "Automatic uses the graphics card where it can", &[("Automatic", "auto"), ("Processor only", "software")], later("recording", "encoder", "auto")),
                switch("Show a card with the recording", "", later("recording", "card", true)),
                row("Folder", "Empty: Screen recordings in your videos folder", Kind::Text, later("recording", "folder", "")),
                number("Stop when less is free", "In MB", (100.0, 100000.0, 100.0), later("recording", "min_free_mb", 500i64)),
                switch("Instant replay", "Keeps the last moments ready; Super + Alt + G saves them", later("recording", "replay", false)),
                number("Seconds it keeps", "", (10.0, 120.0, 5.0), later("recording", "replay_seconds", 30i64)),
            ],
        ),
    ]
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
                choice("Tablet mode", "", &[("When folded", "auto"), ("On", "on"), ("Off", "off")], later("tablet", "mode", "auto")),
                switch("Touch screen", "", later("touchscreen", "enabled", true)),
                switch("Show where fingers touch", "", later("touchscreen", "show_touches", false)),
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
                choice(
                    "Corner of the pop-ups",
                    "By itself: the right corner beside the taskbar",
                    &[("By itself", "auto"), ("Top left", "top-left"), ("Top right", "top-right"), ("Bottom left", "bottom-left"), ("Bottom right", "bottom-right")],
                    shell("notifications", "corner", "auto"),
                ),
                number("Pop-ups at once", "The others wait in the list", (1.0, 8.0, 1.0), shell("notifications", "most", 4i64)),
                switch("Hide what they say while the screen is locked", "", shell("notifications", "hide_when_locked", true)),
                switch("Quiet while a window is full screen", "", shell("notifications", "quiet_fullscreen", true)),
                switch("Quiet while the screen is shared", "", shell("notifications", "quiet_sharing", true)),
                quiet("Quiet hours from", "quiet_from"),
                quiet("Quiet hours until", "quiet_to"),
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
                card("Charger", "charger"),
            ],
        ),
        section(
            "Volume and light card",
            "The card that comes with a volume or brightness key",
            vec![
                choice("Place", "", &[("Bottom", "bottom"), ("Top", "top"), ("Middle", "center")], shell("osd", "place", "bottom")),
                number("Milliseconds it stays", "", (500.0, 10000.0, 250.0), shell("osd", "shown_ms", 1500i64)),
            ],
        ),
        section(
            "Size of the pop-ups",
            "",
            vec![
                number("Width", "", (240.0, 640.0, 10.0), shell("ui.notifications", "width", 360i64)),
                number("Icon size in notifications", "", (12.0, 96.0, 2.0), shell("ui.notifications", "icon", 40i64)),
                number("Text", "", (6.0, 48.0, 1.0), shell("ui.notifications", "text", 13i64)),
                number("Room between them", "", (0.0, 48.0, 1.0), shell("ui.notifications", "spacing", 8i64)),
                number("Room inside", "", (0.0, 32.0, 1.0), shell("ui.notifications", "padding", 12i64)),
                sizes("Round corners", "", "As the look", &ROUND, shell("ui.notifications", "radius", "")),
            ],
        ),
    ]
}

/// The quiet hours: the shell takes both times or none, so the first one chosen brings the other.
fn quiet(title: &str, key: &'static str) -> Row {
    let mut r = clock(title, "Notifications wait in the list", |h, m| Value::Text(format!("{h:02}:{m:02}")), shell("notifications", key, ""));
    if let Kind::Choice(options) = &mut r.kind {
        options.insert(0, ("Off".into(), "".into()));
    }
    r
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
                slider("How dark it is dimmed", "", (0.1, 0.9, 0.05), ("Light", "Dark"), later("power", "dim_strength", 0.5)),
                times("Sleep, plugged in", "", &after, 60, toml("power", "suspend_after", 0i64)),
                times("Sleep, on battery", "", &after, 60, toml("power", "suspend_after_on_battery", 900i64)),
            ],
        ),
        section(
            "On battery",
            "",
            vec![
                number("Battery saver starts at", "Percent left, 0 for never", (0.0, 50.0, 5.0), later("power", "battery_saver_percent", 20i64)),
                number("Screen light while saving", "Percent of what it was", (30.0, 100.0, 5.0), later("power", "battery_saver_brightness", 70i64)),
                number("Darker without the charger", "Percent less light, 0 for the same", (0.0, 60.0, 5.0), later("power", "dim_on_battery", 0i64)),
                choice(
                    "Sleep",
                    "",
                    &[("Sleep only", "sleep"), ("Then hibernate", "sleep-then-hibernate")],
                    later("power", "sleep_mode", "sleep"),
                ),
                choice(
                    "Keyboard light off after",
                    "Without a key pressed",
                    &[("Never", 0i64), ("5 seconds", 5), ("10 seconds", 10), ("30 seconds", 30), ("1 minute", 60), ("5 minutes", 300)],
                    later("power", "keyboard_light_off_after", 0i64),
                ),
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
                        ("Sleep", "sleep"),
                        ("Hibernate", "hibernate"),
                        ("Power menu", "menu"),
                        ("Lock the screen", "lock"),
                        ("Shut down", "shutdown"),
                        ("Do nothing", "nothing"),
                    ],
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
                row("Picture or video", "", Kind::Picture { uri: false }, toml("appearance", "wallpaper", "")),
                choice(
                    "Fit",
                    "",
                    &[("Fill the screen", "fill"), ("Whole picture", "fit"), ("Stretch", "stretch"), ("Centre", "center"), ("Tile", "tile")],
                    later("appearance", "wallpaper_fit", "fill"),
                ),
                colour("Colour round it", "Where the picture does not reach", later("appearance", "wallpaper_colour", "#000000")),
                row("Slideshow", "Its pictures take turns", Kind::Folder, later("appearance", "slideshow", "")),
                choice(
                    "Change the picture every",
                    "",
                    &[("Minute", 60i64), ("5 minutes", 300), ("15 minutes", 900), ("30 minutes", 1800), ("Hour", 3600), ("Day", 86400)],
                    later("appearance", "slideshow_every", 1800i64),
                ),
                switch("Pictures in no order", "", later("appearance", "slideshow_shuffle", false)),
                switch("Video rests under a window", "While it is maximised or full screen", later("appearance", "video_pause_covered", true)),
                switch("Video rests whenever on battery", "", later("appearance", "video_pause_on_battery", false)),
                choice("Battery: half the frames at", "30 a second from here down", &[("Never", 0i64), ("50%", 50), ("40%", 40), ("30%", 30), ("25%", 25)], later("appearance", "video_battery_half", 30i64)),
                choice("Battery: still picture at", "The video stops, with a message", &[("Never", 0i64), ("30%", 30), ("20%", 20), ("15%", 15), ("10%", 10)], later("appearance", "video_battery_rest", 20i64)),
                choice("Video frames a second", "At most. Fewer is lighter", &[("15", 15i64), ("24", 24), ("30", 30), ("60", 60)], later("appearance", "video_fps", 60i64)),
                slider("Speed of the video", "1 is its own speed", (0.25, 2.0, 0.25), ("Slow", "Fast"), later("appearance", "video_speed", 1.0)),
            ],
        ),
        section(
            "Look",
            "",
            vec![
                choice("Dark or light", "", &[("Dark", "dark"), ("Light", "light")], shell("look", "mode", "dark")),
                colour("Accent colour", "Marks, badges and what is chosen", shell("look", "accent", "#4c8dff")),
                slider("Bars and menus", "How much shows through", (0.2, 1.0, 0.05), ("Clear", "Solid"), shell("look.glass", "opacity", 0.85)),
                switch("Clear menus and notifications", "Off: they are nearly solid", shell("look.glass", "blur", false)),
                number("Round corners of bars and menus", "", (0.0, 32.0, 1.0), shell("look.glass", "radius", 8i64)),
                switch("Animations", "", toml("appearance", "animations", true)),
                slider("Speed of animations", "1 is the usual speed", (0.25, 4.0, 0.25), ("Slow", "Fast"), later("appearance", "animation_speed", 1.0)),
                choice("Windows open", "Menus come the same way", &WAYS, later("appearance", "open_animation", "rise")),
                choice("Windows close", "", &WAYS, later("appearance", "close_animation", "rise")),
                choice("Windows are minimized", "", &WAYS_DOWN, later("appearance", "minimise_animation", "to-button")),
                number("Round corners of windows", "0 is square", (0.0, 24.0, 1.0), toml("appearance", "corner_radius", 8i64)),
                switch("Shadows of windows", "", later("appearance", "shadow", true)),
                number("Size of the shadows", "", (4.0, 64.0, 2.0), later("appearance", "shadow_size", 24i64)),
                slider("Strength of the shadows", "", (0.0, 1.0, 0.05), ("Light", "Dark"), later("appearance", "shadow_strength", 0.35)),
                colour("Colour of the shadows", "", later("appearance", "shadow_colour", "#000000")),
                switch("Dim the windows not in use", "", later("appearance", "dim_inactive", false)),
                switch("Dim a window behind its question", "", toml("appearance", "dim_parent", false)),
                slider("How dark dimmed windows are", "", (0.1, 0.9, 0.05), ("Light", "Dark"), later("appearance", "dim_strength", 0.4)),
                number("Pointer size", "", (12.0, 128.0, 4.0), shell("ui.cursor", "size", 24i64)),
                row("Pointer", "Programs that are open show it after they are started again", Kind::Choice(pointers()), later("mouse", "pointer_theme", "")),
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
                    &[("Never", "always"), ("Always", "auto-hide"), ("Behind a window", "dodge-windows")],
                    Place::Shell { path: "bar", key: "visibility", default: None },
                ),
                number("Thickness", "", (24.0, 128.0, 1.0), Place::Shell { path: "bar", key: "size", default: None }),
                choice("Length", "", &[("The whole edge", "fill"), ("As its parts need", "fit")], Place::Shell { path: "bar", key: "length", default: None }),
                choice(
                    "A short bar sits",
                    "",
                    &[("At the start", "start"), ("In the middle", "center"), ("At the end", "end")],
                    Place::Shell { path: "bar", key: "align", default: None },
                ),
                switch("Floating", "Away from the edge, with round corners", Place::Shell { path: "bar", key: "floating", default: None }),
                number("Distance from the edge", "Of a floating bar", (0.0, 128.0, 1.0), Place::Shell { path: "bar", key: "margin", default: None }),
                choice("On which screens", "", &[("The main one", "primary"), ("Every screen", "all")], Place::Shell { path: "bar", key: "screen", default: None }),
                sizes("Icon size on the taskbar", "", "Automatic", &ICONS, shell("bar.sizes", "icon", "")),
                sizes("Text", "", "Automatic", &LETTERS, shell("bar.sizes", "text", "")),
                number("Room between the parts", "", (0.0, 48.0, 1.0), shell("bar.sizes", "spacing", 8i64)),
                number("Room inside the edges", "", (0.0, 32.0, 1.0), shell("bar.sizes", "padding", 0i64)),
                sizes("Round corners when floating", "", "As the look", &ROUND, shell("bar.sizes", "radius", "")),
            ],
        ),
        section(
            "Icons and fonts",
            "For the desktop itself and for programs that follow GNOME's settings",
            vec![
                names("Icon theme", "", installed::icons(), "Adwaita", Place::Gs { schema: PROGRAMS, key: "icon-theme" }),
                row("Font", "", Kind::Font, Place::Gs { schema: PROGRAMS, key: "font-name" }),
                row("Font of documents", "", Kind::Font, Place::Gs { schema: PROGRAMS, key: "document-font-name" }),
                row("Font of code and terminals", "", Kind::Font, Place::Gs { schema: PROGRAMS, key: "monospace-font-name" }),
            ],
        ),
        section(
            "Taskbar and clock",
            "",
            vec![
                switch("One button for each program", "Off: one for each window", part("tasks", "group", true)),
                switch("Pictures of the windows", "While the pointer rests on a button", part("tasks", "thumbnails", true)),
                switch("Only the windows of this desktop", "", later("windows", "taskbar_this_desktop", false)),
                choice(
                    "Mark under a button",
                    "Shows that the program is open",
                    &[("Short bar", "pill"), ("Dot", "dot"), ("Line", "line"), ("Nothing", "none")],
                    shell("taskbar", "indicator", "pill"),
                ),
                choice(
                    "Words on the buttons",
                    "",
                    &[("Title of the window", "title"), ("Name of the program", "program"), ("None, only the icon", "none")],
                    shell("taskbar", "labels", "title"),
                ),
                switch("Icons on the buttons", "Off: the words only", shell("taskbar", "icons", true)),
                switch("Start button and apps in the middle", "As in Windows 11", shell("taskbar", "centred", false)),
                switch("Desktop view button", "Shows every desktop and its windows", shell("taskbar", "task_view", true)),
                switch("Desktop numbers", "The 1, 2, 3 buttons", shell("taskbar", "desktop_numbers", true)),
                choice("Click on the window in use", "", &[("Minimize it", "minimise"), ("Nothing", "keep")], shell("taskbar", "active_click", "minimise")),
                choice(
                    "Middle click on a button",
                    "",
                    &[("Another window", "new-window"), ("Close the window", "close"), ("Nothing", "nothing")],
                    shell("taskbar", "middle_click", "new-window"),
                ),
                choice(
                    "Wheel over the taskbar",
                    "",
                    &[("Next window", "windows"), ("Volume", "volume"), ("Nothing", "nothing")],
                    shell("taskbar", "wheel", "windows"),
                ),
                number("Hiding taskbar: wait before it comes", "Milliseconds at the edge", (0.0, 3000.0, 50.0), shell("taskbar", "show_after_ms", 0i64)),
                number("Hiding taskbar: wait before it goes", "Milliseconds", (0.0, 3000.0, 50.0), shell("taskbar", "hide_after_ms", 250i64)),
                switch("24-hour clock", "", part("clock", "use_24h", true)),
                choice("Clock", "On a bar at the top or bottom", &CLOCKS, shell("clock", "format", "")),
                choice("Second line of the clock", "", &CLOCK_LINES, shell("clock", "second_line", "")),
                switch("Count of notifications", "On the bell", part("notifications", "show_count", true)),
                sizes("Tray icons before the arrow", "", "Automatic", &[0, 1, 2, 3, 4, 5, 6, 8, 10, 12], part("tray", "max_visible", "")),
                row(
                    "Tray icons never shown",
                    "The name in the icon's tip, with commas between them",
                    Kind::Names,
                    part("tray", "hidden", Value::List(Vec::new())),
                ),
                sizes("Space between tray icons", "", "Automatic", &[0, 2, 4, 6, 8, 12, 16, 24], part("tray", "spacing", "")),
                switch("Open the tray arrow on hover", "While the pointer rests on it", part("tray", "hover", false)),
            ],
        ),
        section(
            "Start menu",
            "",
            vec![
                choice(
                    "Where it opens",
                    "In the middle is the Windows 11 way",
                    &[("In the corner", "grid"), ("In the middle", "centred"), ("Over the whole screen", "full")],
                    shell("launcher", "style", "grid"),
                ),
                number("Width", "", (320.0, 1600.0, 20.0), shell("launcher", "width", 520i64)),
                number("Height", "", (320.0, 1400.0, 20.0), shell("ui.menu", "height", 520i64)),
                number("Programs in a line", "", (2.0, 10.0, 1.0), shell("ui.menu", "columns", 4i64)),
                number("Icon size in the Start menu", "", (12.0, 96.0, 2.0), shell("ui.menu", "icon", 32i64)),
                sizes("Text", "", "Automatic", &LETTERS, shell("ui.menu", "text", "")),
                number("Spacing", "", (0.0, 48.0, 1.0), shell("ui.menu", "spacing", 10i64)),
                sizes("Round corners", "", "As the look", &ROUND, shell("ui.menu", "radius", "")),
                switch("Recommended", "", shell("launcher", "recommended", true)),
                switch("Programs used often come first", "Off: nothing is counted", shell("launcher", "rank_by_use", true)),
                switch("Emoji in search", "Typing a name such as rocket offers the emoji; press it to copy", shell("launcher", "emoji", true)),
                switch("End programs from search", "Type kill and a name; Enter asks that program to close", shell("launcher", "end_programs", true)),
                choice(
                    "Search the web",
                    "Offered when nothing on this computer matches; nothing is sent until you press it",
                    &[("DuckDuckGo", "duckduckgo"), ("Google", "google"), ("Bing", "bing"), ("Brave", "brave"), ("Startpage", "startpage"), ("Off", "off")],
                    shell("launcher", "web_search", "duckduckgo"),
                ),
                row(
                    "Quicklinks",
                    "word=address, commas between; {q} = the words after it",
                    Kind::Names,
                    shell("launcher", "links", Value::List(Vec::new())),
                ),
            ],
        ),
        section(
            "Window frames",
            "For windows that the desktop frames. Programs that draw their own title bar keep it",
            vec![
                number("Title bar", "Height", (16.0, 64.0, 1.0), shell("ui.titlebar", "height", 32i64)),
                number("Text", "", (6.0, 48.0, 1.0), shell("ui.titlebar", "text", 13i64)),
                number("Size of the buttons", "", (8.0, 48.0, 1.0), shell("ui.buttons", "size", 20i64)),
                number("Room between the buttons", "", (0.0, 32.0, 1.0), shell("ui.buttons", "spacing", 8i64)),
                number("Border", "0 for none", (0.0, 16.0, 1.0), shell("ui.border", "width", 1i64)),
                number("Gap round snapped windows", "", (0.0, 64.0, 1.0), shell("ui.window", "gap", 0i64)),
                sizes("Width of new windows", "", "The program's own", &[640, 800, 900, 1024, 1280, 1600], shell("ui.window", "width", "")),
                sizes("Height of new windows", "", "The program's own", &[480, 600, 700, 800, 900, 1080], shell("ui.window", "height", "")),
                number("Menu: width", "Of the menu on the title bar", (140.0, 480.0, 10.0), shell("ui.window_menu", "width", 200i64)),
                number("Menu: height of an entry", "", (20.0, 64.0, 2.0), shell("ui.window_menu", "row", 32i64)),
                number("Menu: text", "", (6.0, 48.0, 1.0), shell("ui.window_menu", "text", 13i64)),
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
                    &[("When it is clicked", "click"), ("Under the pointer", "follows-mouse")],
                    toml("windows", "focus", "click"),
                ),
                number("Rest before that", "Milliseconds under the pointer", (0.0, 2000.0, 50.0), toml("windows", "focus_delay", 150i64)),
                sizes("Come to the front after", "Milliseconds under the pointer", "Never", &[0, 150, 300, 500, 1000, 2000], toml("windows", "raise_delay", "")),
                choice("New windows open", "", &[("Step by step", "cascade"), ("In the centre", "center")], toml("windows", "place", "cascade")),
                switch("Open where they were closed", "", toml("windows", "remember", false)),
                switch("Snap layouts", "On the maximize button and with Super + Z", toml("windows", "snap_layouts", true)),
                switch("Offer the other windows after a snap", "", toml("appearance", "snap_assist", true)),
                choice(
                    "Drag a window to an edge",
                    "",
                    &[("Half or whole screen", "all"), ("Only at the sides", "sides"), ("Nothing", "off")],
                    later("windows", "drag_snap", "all"),
                ),
                switch("Shake a window to minimize the others", "", toml("windows", "shake", true)),
                switch("Show the size while a window is resized", "", toml("windows", "show_size", true)),
                switch("Show the place while a window is moved", "", toml("windows", "show_size_moving", false)),
                switch("Drag a window to the next desktop", "Hold it against the side of the screen", later("windows", "drag_to_desktop", false)),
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
                choice("Changing desktops", "The cube turns them like the sides of a box", &[("Slide", "slide"), ("Desktop cube", "cube")], later("desktops", "switch_style", "slide")),
                switch("Cube view: list of open windows", "Down the left side", later("desktops", "cube_side_panel", true)),
                choice("Desktops in the overview", "Where they stand while every window is shown", &[("Down the side", "side"), ("Along the top", "top")], later("desktops", "overview_strip", "side")),
                row("Names", "With commas between them", Kind::Names, toml("desktops", "names", Value::List(Vec::new()))),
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

/// What the device does by itself until it is told otherwise.
fn own(title: &str, note: &str, options: &[(&str, Value)], place: Place) -> Row {
    let all: Vec<(&str, Value)> = std::iter::once(("As the device has it", Value::from(""))).chain(options.iter().cloned()).collect();
    choice(title, note, &all, place)
}

fn own_switch(title: &str, note: &str, place: Place) -> Row {
    own(title, note, &[("On", true.into()), ("Off", false.into())], place)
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
            sizes("Double-click time", "Milliseconds", "Automatic", &[200, 300, 400, 500, 700, 1000, 1500], later("mouse", "double_click_ms", "")),
            own_switch("Both buttons together are the middle one", "", later("mouse", "middle_emulation", "")),
        ],
    ),
    section(
        "Pointing stick",
        "The small stick between the keys of some laptops",
        vec![
            slider("Speed", "", (-1.0, 1.0, 0.1), ("Slower", "Faster"), later("trackpoint", "speed", 0.0)),
            choice("Stick acceleration", "", &[("As the mouse", ""), ("Faster for quick moves", "adaptive"), ("None", "flat")], later("trackpoint", "acceleration", "")),
            own_switch("Stick: natural scrolling", "", later("trackpoint", "natural_scroll", "")),
            own_switch("Stick: both buttons are the middle one", "", later("trackpoint", "middle_emulation", "")),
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
                choice("Right click", "", &[("Bottom right corner", "corner"), ("Two fingers", "two_fingers")], toml("touchpad", "secondary_click", "corner")),
                switch("Left-handed", "", toml("touchpad", "left_handed", false)),
                choice("Acceleration", "", &[("As the device has it", ""), ("Faster for quick moves", "adaptive"), ("None", "flat")], toml("touchpad", "acceleration", "")),
                own("Scroll with", "", &[("Two fingers", "two-finger".into()), ("The edge", "edge".into()), ("Nothing", "none".into())], later("touchpad", "scroll_method", "")),
                own(
                    "Taps with 2 and 3 fingers",
                    "",
                    &[("Right, middle", "left-right-middle".into()), ("Middle, right", "left-middle-right".into())],
                    later("touchpad", "tap_buttons", ""),
                ),
                own_switch("Tap and slide to drag", "", later("touchpad", "tap_drag", "")),
                own(
                    "Keep dragging",
                    "When the finger is lifted",
                    &[("No", "off".into()), ("For a moment", "timeout".into()), ("Until a tap", "sticky".into())],
                    later("touchpad", "drag_lock", ""),
                ),
                switch("Drag with three fingers", "The swipes below then need four", later("touchpad", "three_finger_drag", false)),
                own_switch("Off while the pointing stick is used", "", later("touchpad", "disable_while_trackpointing", "")),
            ],
        ),
        section(
            "Swipes",
            "",
            vec![
                switch("Swipes with three and four fingers", "", later("gestures", "enabled", true)),
                switch("The desktops follow your fingers", "", later("gestures", "natural", true)),
                swipe("Three fingers sideways", "swipe_3_left_right", "desktops", true),
                swipe("Three fingers up", "swipe_3_up", "overview", false),
                swipe("Three fingers down", "swipe_3_down", "show-desktop", false),
                swipe("Four fingers sideways", "swipe_4_left_right", "", true),
                swipe("Four fingers up", "swipe_4_up", "", false),
                swipe("Four fingers down", "swipe_4_down", "", false),
            ],
        ),
        section(
            "Swipes from the edge of a touch screen",
            "",
            vec![
                swipe("From the left", "edge_left", "overview", false),
                swipe("From the right", "edge_right", "notifications", false),
                swipe("From the top", "edge_top", "none", false),
                swipe("From the bottom", "edge_bottom", "start-menu", false),
            ],
        ),
    ]
}

/// What a swipe does. Four fingers do what three do until they are told otherwise.
fn swipe(title: &str, key: &'static str, usual: &'static str, sideways: bool) -> Row {
    let mut options = vec![
        ("Nothing", "none"),
        ("Window overview", "overview"),
        ("Show the desktop", "show-desktop"),
        ("Start menu", "start-menu"),
        ("Notifications", "notifications"),
        ("Quick settings", "quick-settings"),
        ("Clipboard history", "clipboard"),
        ("Switch windows", "next-window"),
        ("Lock the screen", "lock"),
        ("Play or pause", "media-play-pause"),
    ];
    if sideways {
        options.insert(1, ("Change the desktop", "desktops"));
    }
    if usual.is_empty() {
        options.insert(0, ("As with three", ""));
    }
    choice(title, "", &options, later("gestures", key, usual))
}

fn keyboard() -> Vec<Section> {
    vec![section(
        "Typing",
        "",
        vec![
            number("Repeat delay", "Milliseconds before a held key starts repeating", (100.0, 2000.0, 50.0), toml("keyboard", "repeat_delay", 200i64)),
            number("Repeat rate", "Characters per second while repeating, 0 for no repeat", (0.0, 100.0, 1.0), toml("keyboard", "repeat_rate", 25i64)),
            switch("Num Lock on after sign-in", "", toml("keyboard", "num_lock", false)),
            switch("Each window keeps its own layout", "", later("keyboard", "per_window", false)),
            row("Terminal program", "Empty: foot. Super + Enter opens it", Kind::Text, toml("programs", "terminal", "")),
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
                    "Protanopia and deuteranopia: red and green. Tritanopia: blue and yellow",
                    &[
                        ("None", "off"),
                        ("Inverted", "invert"),
                        ("Grey", "grey"),
                        ("Protanopia", "protanopia"),
                        ("Deuteranopia", "deuteranopia"),
                        ("Tritanopia", "tritanopia"),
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
                number("Slow keys: hold for", "Milliseconds", (100.0, 2000.0, 50.0), later("accessibility", "slow_delay_ms", 300i64)),
                number("Bounce keys: wait for", "Milliseconds", (100.0, 2000.0, 50.0), later("accessibility", "bounce_delay_ms", 500i64)),
                number("Mouse keys: first step", "Pixels for each press", (1.0, 50.0, 1.0), later("accessibility", "mouse_speed", 6.0)),
                switch("The magnifier glides", "Off: it jumps", later("accessibility", "magnifier_smooth", true)),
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
