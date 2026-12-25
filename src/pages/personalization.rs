use gtk4::prelude::*;
use gtk4::gio;
use libadwaita as adw;
use crate::backend::kconfig;
use crate::backend::desktop_style;
use crate::backend::cube;
use crate::backend::desktops;
use crate::backend::effects;
use crate::backend::live_wallpaper;
use crate::backend::looks;
use adw::prelude::*;
use std::process::Command;

use crate::theme;

pub fn build() -> gtk4::Widget {
    let current = std::rc::Rc::new(std::cell::RefCell::new(theme::load()));
    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .build();

    let root_box = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
    root_box.set_margin_start(28);
    root_box.set_margin_end(28);
    root_box.set_margin_top(20);
    root_box.set_margin_bottom(32);

    // ── Page Title ────────────────────────────────────────────────────────────
    let title_lbl = gtk4::Label::builder()
        .label("Personalization")
        .halign(gtk4::Align::Start)
        .css_classes(vec!["win11-page-title".to_string()])
        .build();
    root_box.append(&title_lbl);

    // ── Hero Preview Banner (Mockup Preview on Left + 6 Themes on Right) ──────
    let hero_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 20);
    hero_box.set_margin_bottom(8);

    // Left: Big Desktop Window Preview Mockup
    let preview_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    preview_box.set_size_request(240, 140);
    preview_box.set_css_classes(&["win11-theme-preview-large"]);
    hero_box.append(&preview_box);

    // Right: 6-Theme Selection Grid
    let themes_container = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    let select_lbl = gtk4::Label::builder()
        .label("Select a theme to apply")
        .halign(gtk4::Align::Start)
        .css_classes(vec!["win11-card-title".to_string()])
        .build();
    themes_container.append(&select_lbl);

    let themes_grid = gtk4::Grid::builder()
        .column_spacing(8)
        .row_spacing(8)
        .column_homogeneous(true)
        .build();

    let theme_presets = [
        ("Zohara Dark Bloom", "#1a162b", "#7c3aed"),
        ("Windows 11 Light", "#e0e7ff", "#0078d4"),
        ("Deep Nebula", "#0a0e17", "#0ea5e9"),
        ("Nordic Night", "#2e3440", "#88c0d0"),
        ("Sunset Amber", "#26130d", "#f97316"),
        ("Emerald Forest", "#062016", "#10b981"),
    ];

    for (i, (name, bg, accent)) in theme_presets.iter().enumerate() {
        let btn = gtk4::Button::builder()
            .css_classes(vec!["win11-theme-thumb".to_string()])
            .tooltip_text(*name)
            .build();
        let thumb = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        thumb.set_size_request(76, 48);

        // Flat preview swatch: solid background with a thin accent-colored
        // bottom stripe, instead of a gradient blend — the thumbnail should
        // preview what the flat theme actually looks like.
        let custom_css = format!(
            "box {{ background: {bg}; border-radius: 8px; border: 2px solid transparent; \
             border-bottom: 4px solid {accent}; }}",
            bg = bg,
            accent = accent,
        );
        let provider = gtk4::CssProvider::new();
        provider.load_from_string(&custom_css);
        thumb.style_context().add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);

        btn.set_child(Some(&thumb));

        let bg_owned = bg.to_string();
        let accent_owned = accent.to_string();
        let current_clone = current.clone();
        btn.connect_clicked(move |_| {
            let mut cfg = current_clone.borrow_mut();
            cfg.background = bg_owned.clone();
            cfg.accent = accent_owned.clone();
            theme::set_and_apply(&cfg);
        });

        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        themes_grid.attach(&btn, col, row, 1, 1);
    }
    themes_container.append(&themes_grid);
    hero_box.append(&themes_container);
    root_box.append(&hero_box);

    // ── Grouped Rows (100% In-App Standalone) ─────────────────────────────────
    // Four headed sections instead of one long list, so a setting is found by what it changes.
    let section_box = || {
        let b = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        b.set_css_classes(&["win11-card-group"]);
        b
    };
    let look_box = section_box();
    let windows_box = section_box();
    let taskbar_box = section_box();
    let system_box = section_box();

    // 1. Background (with In-App Wallpapers)
    let bg_exp = adw::ExpanderRow::new();
    bg_exp.set_title("Background");
    bg_exp.set_subtitle("Background image, live video wallpaper, color, slideshow");
    bg_exp.add_prefix(&gtk4::Image::from_icon_name("preferences-desktop-wallpaper-symbolic"));
    bg_exp.set_css_classes(&["win11-expander-row"]);

    let choose_file_row = adw::ActionRow::new();
    choose_file_row.set_title("Choose a photo");
    let browse_btn = gtk4::Button::builder()
        .label("Browse photos")
        .css_classes(vec!["win11-secondary-btn".to_string()])
        .build();
    let choose_file_clone = choose_file_row.clone();
    browse_btn.connect_clicked(move |btn| {
        let parent = btn.root().and_downcast::<gtk4::Window>();
        let file_dialog = gtk4::FileDialog::new();
        file_dialog.set_title("Select Wallpaper Image");
        let choose_clone = choose_file_clone.clone();
        file_dialog.open(parent.as_ref(), None::<&gio::Cancellable>, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    let path_str = path.to_string_lossy().to_string();
                    let _ = Command::new("plasma-apply-wallpaperimage").arg(&path_str).spawn();
                    choose_clone.set_subtitle(&format!("Applied: {}", path.file_name().unwrap_or_default().to_string_lossy()));
                }
            }
        });
    });
    choose_file_row.add_suffix(&browse_btn);
    bg_exp.add_row(&choose_file_row);
    for r in live_wallpaper_rows() {
        bg_exp.add_row(&r);
    }
    look_box.append(&bg_exp);

    // 2. Colors (with In-App Accent Colors)
    let colors_exp = adw::ExpanderRow::new();
    colors_exp.set_title("Colors");
    colors_exp.set_subtitle("Accent color, transparency effects, color theme");
    colors_exp.add_prefix(&gtk4::Image::from_icon_name("preferences-desktop-color-symbolic"));
    colors_exp.set_css_classes(&["win11-expander-row"]);

    let mode_row = adw::ComboRow::new();
    mode_row.set_title("Choose your mode");
    let mode_list = gtk4::StringList::new(&["Match the system (Recommended)", "Dark", "Light", "Custom"]);
    mode_row.set_model(Some(&mode_list));
    mode_row.set_selected(match current.borrow().mode.as_str() {
        "dark" => 1,
        "light" => 2,
        "custom" => 3,
        _ => 0,
    });
    {
        let current_clone = current.clone();
        mode_row.connect_selected_notify(move |row| {
            let mut cfg = current_clone.borrow_mut();
            cfg.mode = match row.selected() {
                1 => "dark",
                2 => "light",
                3 => "custom",
                _ => "system",
            }
            .to_string();
            theme::set_and_apply(&cfg);
        });
    }
    colors_exp.add_row(&mode_row);

    // Off by default: a translucent window without real compositor
    // blur-behind just looks washed out, not premium. See theme.rs for the
    // KWin blur-behind integration this would need to do properly.
    let trans_row = adw::SwitchRow::new();
    trans_row.set_title("Transparency effects");
    trans_row.set_subtitle("Windows and surfaces appear translucent");
    trans_row.set_active(current.borrow().transparency);
    {
        let current_clone = current.clone();
        trans_row.connect_active_notify(move |row| {
            let mut cfg = current_clone.borrow_mut();
            cfg.transparency = row.is_active();
            theme::set_and_apply(&cfg);
        });
    }
    colors_exp.add_row(&trans_row);

    // Round title-bar buttons (the Zohara window decoration, see backend/window_style.rs)
    let round_row = adw::SwitchRow::new();
    round_row.set_title("Round window buttons");
    if crate::backend::window_style::installed() {
        round_row.set_subtitle("Minimize, maximize and close drawn as round buttons, like Zohara's own apps. Applies to every window");
        round_row.set_active(crate::backend::window_style::is_round());
        round_row.connect_active_notify(move |row| {
            let on = row.is_active();
            std::thread::spawn(move || crate::backend::window_style::set_round(on));
        });
    } else {
        round_row.set_subtitle("Not installed yet. Update Zohara in Zohara Update");
        round_row.set_sensitive(false);
    }
    colors_exp.add_row(&round_row);

    look_box.append(&colors_exp);

    // 3. Themes
    let themes_row = build_action_row("Themes", "Install, create, and manage desktop themes", "applications-graphics-symbolic");
    themes_row.connect_activated(super::themes::open);
    look_box.append(&super::in_list(&themes_row));

    // 4. Dynamic Lighting
    let lighting_row = build_action_row("Dynamic Lighting", "Connected RGB devices, effects, app settings", "weather-clear-symbolic");
    lighting_row.connect_activated(super::lighting::open);
    system_box.append(&super::in_list(&lighting_row));

    // 5. Lock Screen
    let lock_row = build_action_row("Lock screen", "Lock screen images, apps, timeout status", "system-lock-screen-symbolic");
    lock_row.connect_activated(super::lockscreen::open);
    system_box.append(&super::in_list(&lock_row));

    // 6. Text Input
    let text_row = build_action_row("Text input", "Touch keyboard, voice typing, emoji and more", "input-keyboard-symbolic");
    text_row.connect_activated(super::text_input::open);
    system_box.append(&super::in_list(&text_row));

    // 7. Start
    let start_row = build_action_row("Start", "Recent apps and items, folders, start menu layout", "view-app-grid-symbolic");
    start_row.connect_activated(super::start_menu::open);
    taskbar_box.append(&super::in_list(&start_row));

    // 8. Taskbar (with In-App Alignment Toggle)
    let taskbar_exp = adw::ExpanderRow::new();
    taskbar_exp.set_title("Taskbar");
    taskbar_exp.set_subtitle("Taskbar behaviors, system pins, alignment");
    taskbar_exp.add_prefix(&gtk4::Image::from_icon_name("view-paged-symbolic"));
    taskbar_exp.set_css_classes(&["win11-expander-row"]);

    let (cur_align, cur_pos) = taskbar_state();
    let pos_row = adw::ComboRow::new();
    pos_row.set_title("Taskbar position");
    pos_row.set_subtitle("Which edge of the screen the taskbar sits on");
    pos_row.set_model(Some(&gtk4::StringList::new(&POSITIONS.map(|p| p.0))));
    pos_row.set_selected(cur_pos);

    let align_row = adw::ComboRow::new();
    align_row.set_title("Taskbar alignment");
    align_row.set_subtitle("Where the icons sit on the taskbar");
    let labels_for = |pos: u32| if pos >= 2 { ALIGN_LABELS_VERTICAL } else { ALIGN_LABELS_HORIZONTAL };
    align_row.set_model(Some(&gtk4::StringList::new(&labels_for(cur_pos))));
    align_row.set_selected(cur_align);

    let status = adw::ActionRow::new();
    status.set_title("Changes apply right away");
    status.set_activatable(false);
    {
        let ready = std::rc::Rc::new(std::cell::Cell::new(false));
        let apply = {
            let (pos_row, align_row, status, ready) = (pos_row.clone(), align_row.clone(), status.clone(), ready.clone());
            std::rc::Rc::new(move |move_bar: bool| {
                if !ready.get() {
                    return;
                }
                let align = align_row.selected().min(2);
                let location = POSITIONS[(pos_row.selected() as usize).min(POSITIONS.len() - 1)].1;
                let status = status.clone();
                status.set_title("Applying…");
                crate::backend::worker::in_background(
                    move || run_taskbar_script(align, move_bar.then_some(location)),
                    move |ok| {
                        status.set_title(if ok { "Saved" } else { "Taskbar not changed" });
                        status.set_subtitle(if ok { "" } else { "Plasma didn't accept the change. The taskbar can only be changed from inside a Zohara desktop session." });
                    },
                );
            })
        };
        {
            let (align_row, apply) = (align_row.clone(), apply.clone());
            pos_row.connect_selected_notify(move |r| {
                // A side bar lines icons up top to bottom, so the names change with it.
                let keep = align_row.selected();
                align_row.set_model(Some(&gtk4::StringList::new(&labels_for(r.selected()))));
                align_row.set_selected(keep);
                apply(true);
            });
        }
        let apply2 = apply.clone();
        align_row.connect_selected_notify(move |_| apply2(false));
        ready.set(true);
    }
    taskbar_exp.add_row(&pos_row);
    taskbar_exp.add_row(&align_row);
    taskbar_exp.add_row(&status);
    for r in bar_style_rows() {
        taskbar_exp.add_row(&r);
    }

    taskbar_box.append(&taskbar_exp);

    // 8a. At the top of this section: whole presets, then which Start menu
    let (presets_exp, style_row) = preset_rows();
    taskbar_box.prepend(&super::in_list(&style_row));
    taskbar_box.prepend(&presets_exp);

    // 8b. Window buttons (close / minimize / maximize on the left like a Mac, or on the right)
    let buttons_row = adw::ComboRow::new();
    buttons_row.set_title("Window buttons");
    buttons_row.set_subtitle("Which side of a window the close, minimize and maximize buttons are on");
    buttons_row.add_prefix(&gtk4::Image::from_icon_name("window-close-symbolic"));
    buttons_row.set_model(Some(&gtk4::StringList::new(&["Right (like Windows)", "Left (like a Mac)"])));
    buttons_row.set_selected(match desktop_style::button_side() {
        desktop_style::ButtonSide::Right => 0,
        desktop_style::ButtonSide::Left => 1,
    });
    {
        let ready = std::rc::Rc::new(std::cell::Cell::new(false));
        let r2 = ready.clone();
        buttons_row.connect_selected_notify(move |r| {
            if !r2.get() {
                return;
            }
            let side = if r.selected() == 1 { desktop_style::ButtonSide::Left } else { desktop_style::ButtonSide::Right };
            crate::backend::worker::in_background(move || desktop_style::set_button_side(side), |_| {});
        });
        ready.set(true);
    }
    windows_box.append(&super::in_list(&buttons_row));

    // 8b2. Desktops: how many, and the dynamic mode where every new app gets its own
    let desk_exp = adw::ExpanderRow::new();
    desk_exp.set_title("Desktops");
    desk_exp.set_subtitle("More desktops, or a new desktop for every app you open");
    desk_exp.add_prefix(&gtk4::Image::from_icon_name("view-grid-symbolic"));
    desk_exp.set_css_classes(&["win11-expander-row"]);
    for r in desktop_rows() {
        desk_exp.add_row(&r);
    }
    windows_box.append(&desk_exp);

    // 8c. Desktop effects (jelly windows, minimize style, open/close style, dimming, mouse finders)
    let fx_exp = adw::ExpanderRow::new();
    fx_exp.set_title("Desktop effects");
    fx_exp.set_subtitle("Jelly windows, minimize and open animations, blur, dimming");
    fx_exp.add_prefix(&gtk4::Image::from_icon_name("preferences-desktop-effects-symbolic"));
    fx_exp.set_css_classes(&["win11-expander-row"]);
    for r in effect_rows() {
        fx_exp.add_row(&r);
    }
    windows_box.append(&fx_exp);

    // 9. Fonts
    let fonts_exp = adw::ExpanderRow::new();
    fonts_exp.set_title("Fonts");
    fonts_exp.set_subtitle("System font, font size, fixed-width font");
    fonts_exp.add_prefix(&gtk4::Image::from_icon_name("preferences-desktop-font-symbolic"));
    fonts_exp.set_css_classes(&["win11-expander-row"]);
    for r in font_rows() {
        fonts_exp.add_row(&r);
    }
    look_box.append(&fonts_exp);

    // the cube has its own expander, with its options in sub-sections, instead of sitting among the effects
    windows_box.append(&cube_expander());

    for (title, b) in [
        ("Look", &look_box),
        ("Windows and desktops", &windows_box),
        ("Taskbar and Start", &taskbar_box),
        ("Lock screen, text input and lighting", &system_box),
    ] {
        root_box.append(&gtk4::Label::builder()
            .label(title)
            .halign(gtk4::Align::Start)
            .margin_top(8)
            .css_classes(vec!["win11-card-title".to_string()])
            .build());
        root_box.append(b);
    }
    scroll.set_child(Some(&root_box));
    scroll.upcast()
}

/// The "Presets" expander and the "Start menu style" row. Both change the same things, so each refreshes the other.
fn preset_rows() -> (adw::ExpanderRow, adw::ComboRow) {
    use crate::backend::start_menu_style::{self as menu, MenuStyle, State};
    use std::{cell::Cell, rc::Rc};

    let presets = adw::ExpanderRow::new();
    presets.set_title("Presets");
    presets.set_subtitle("Taskbar, Start menu, window buttons and effects set up in one step");
    presets.add_prefix(&gtk4::Image::from_icon_name("preferences-desktop-theme-symbolic"));
    presets.set_css_classes(&["win11-expander-row"]);

    let style = adw::ComboRow::new();
    style.set_title("Start menu style");
    style.set_subtitle("Looking…");
    style.add_prefix(&gtk4::Image::from_icon_name("view-app-grid-symbolic"));
    style.set_model(Some(&gtk4::StringList::new(&["Classic menu", "Zohara menu"])));
    style.set_sensitive(false);

    let status = adw::ActionRow::new();
    status.set_title("Pick one to try it");
    status.set_subtitle("Your colors, icons and wallpaper stay as they are. You can still change every part on its own.");
    status.set_activatable(false);

    let undo_row = adw::ActionRow::new();
    undo_row.set_title("Go back to your own setup");
    undo_row.set_subtitle("Puts back the taskbar, menu, buttons and effects you had before the preset");
    let undo = gtk4::Button::with_label("Undo");
    undo.set_valign(gtk4::Align::Center);
    undo_row.add_suffix(&undo);

    // Reads what is really there and shows it. `ready` stops that from counting as a choice.
    let ready = Rc::new(Cell::new(false));
    let buttons: Rc<std::cell::RefCell<Vec<gtk4::Button>>> = Default::default();
    let refresh: Rc<dyn Fn()> = {
        let (style, undo, ready, buttons) = (style.clone(), undo.clone(), ready.clone(), buttons.clone());
        Rc::new(move || {
            let (style, undo, ready, buttons) = (style.clone(), undo.clone(), ready.clone(), buttons.clone());
            crate::backend::worker::in_background(
                || (menu::state(), looks::saved().is_some()),
                move |(state, can_undo)| {
                    ready.set(false);
                    style.set_selected(u32::from(state == State::Zohara));
                    style.set_sensitive(state != State::Unavailable);
                    style.set_subtitle(match state {
                        State::Unavailable => "The Zohara menu isn't installed on this computer, so the classic menu is used",
                        _ => "What opens from the Start button and the Windows key",
                    });
                    undo.set_sensitive(can_undo);
                    buttons.borrow().iter().for_each(|b| b.set_sensitive(true));
                    ready.set(true);
                },
            );
        })
    };
    // One change at a time: everything that changes the desktop waits while another is being applied.
    let busy: Rc<dyn Fn()> = {
        let (style, undo, ready, buttons, status) = (style.clone(), undo.clone(), ready.clone(), buttons.clone(), status.clone());
        Rc::new(move || {
            ready.set(false);
            style.set_sensitive(false);
            undo.set_sensitive(false);
            buttons.borrow().iter().for_each(|b| b.set_sensitive(false));
            status.set_title("Applying…");
            status.set_subtitle("");
        })
    };

    for (i, preset) in looks::PRESETS.iter().enumerate() {
        let row = adw::ActionRow::new();
        row.set_title(preset.name);
        row.set_subtitle(preset.about);
        let btn = gtk4::Button::with_label("Use");
        btn.set_valign(gtk4::Align::Center);
        let (status, refresh, busy) = (status.clone(), refresh.clone(), busy.clone());
        btn.connect_clicked(move |_| {
            busy();
            let (status, refresh) = (status.clone(), refresh.clone());
            crate::backend::worker::in_background(move || looks::use_preset(&(looks::PRESETS[i].look)()), move |done| {
                status.set_title(if done.ok { "Done" } else { "Some parts were not accepted" });
                status.set_subtitle(if done.menu_missing {
                    "The Zohara menu isn't installed, so the classic menu is used."
                } else {
                    "Open Personalization again to see every switch below in its new place."
                });
                refresh();
            });
        });
        row.add_suffix(&btn);
        buttons.borrow_mut().push(btn);
        presets.add_row(&row);
    }
    {
        let (status, refresh, busy) = (status.clone(), refresh.clone(), busy.clone());
        undo.connect_clicked(move |_| {
            busy();
            let (status, refresh) = (status.clone(), refresh.clone());
            crate::backend::worker::in_background(looks::undo, move |ok| {
                status.set_title(if ok { "Your setup is back" } else { "Some parts could not be put back" });
                status.set_subtitle(if ok { "" } else { "Press Undo again to retry." });
                refresh();
            });
        });
    }
    {
        let (status, refresh, busy, ready) = (status.clone(), refresh.clone(), busy.clone(), ready.clone());
        style.connect_selected_notify(move |r| {
            if !ready.get() {
                return;
            }
            let wanted = if r.selected() == 1 { MenuStyle::Zohara } else { MenuStyle::Classic };
            busy();
            let (status, refresh) = (status.clone(), refresh.clone());
            crate::backend::worker::in_background(move || menu::set(wanted), move |result| {
                match &result {
                    Ok(()) => status.set_title("Start menu changed"),
                    Err(why) => {
                        status.set_title("Start menu not changed");
                        status.set_subtitle(why);
                    }
                }
                refresh();
            });
        });
    }
    presets.add_row(&undo_row);
    presets.add_row(&status);
    refresh();
    (presets, style)
}

/// Where the taskbar sits on the screen: label and the name Plasma's scripting uses.
pub const POSITIONS: [(&str, &str); 4] = [("Bottom", "bottom"), ("Top", "top"), ("Left side", "left"), ("Right side", "right")];

/// How the icons are lined up on the bar: 0 start (left, or top on a side bar), 1 centre, 2 end (right, or bottom).
pub const ALIGN_LABELS_HORIZONTAL: [&str; 3] = ["Left", "Center", "Right"];
pub const ALIGN_LABELS_VERTICAL: [&str; 3] = ["Top", "Center", "Bottom"];

/// Plasma script that lines up the taskbar icons and, when `location` is given, moves the bar. Plasma has no "align
/// the icons" switch: the start button and task manager are pushed by flexible spacers (none for the start, one before
/// them for the end, one on each side for the centre). Only the panel that holds the task manager is touched.
fn taskbar_script(align: u32, location: Option<&str>) -> String {
    let loc = location.map(|l| format!("\"{l}\"")).unwrap_or_else(|| "null".to_string());
    format!(
        r#"var ALIGN = {align}; var LOC = {loc};
panels().forEach(function (p) {{
  var ws = p.widgets(), first = -1, last = -1;
  for (var i = 0; i < ws.length; i++) {{
    var t = ws[i].type;
    if ({first_launcher} ||
        t == "org.kde.plasma.icontasks" || t == "org.kde.plasma.taskmanager") {{ if (first < 0) first = i; last = i; }}
  }}
  if (first < 0) return;
  if (LOC) p.location = LOC;
  p.widgets().forEach(function (w) {{ if (w.type == "org.kde.plasma.panelspacer") w.remove(); }});
  if (ALIGN == 0) return;
  ws = p.widgets(); first = -1; last = -1;
  for (var j = 0; j < ws.length; j++) {{
    var u = ws[j].type;
    if ({second_launcher} ||
        u == "org.kde.plasma.icontasks" || u == "org.kde.plasma.taskmanager") {{ if (first < 0) first = j; last = j; }}
  }}
  var a = p.addWidget("org.kde.plasma.panelspacer"); a.index = first;
  if (ALIGN == 1) {{ var b = p.addWidget("org.kde.plasma.panelspacer"); b.index = last + 2; }}
}});"#,
        first_launcher = crate::backend::start_menu_style::is_launcher_js("t"),
        second_launcher = crate::backend::start_menu_style::is_launcher_js("u"),
    )
}

pub(crate) fn run_taskbar_script(align: u32, location: Option<&str>) -> bool {
    Command::new("dbus-send")
        .args(["--session", "--type=method_call", "--dest=org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript"])
        .arg(format!("string:{}", taskbar_script(align, location)))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// What the saved panel layout says: (alignment 0/1/2, position index into `POSITIONS`).
/// Spacers: none is the start, one the end, two the centre. The position is the panel's `location=` number.
pub fn parse_taskbar_state(appletsrc: &str) -> (u32, u32) {
    let spacers = appletsrc.lines().filter(|l| l.trim() == "plugin=org.kde.plasma.panelspacer").count();
    let align = match spacers {
        0 => 0,
        1 => 2,
        _ => 1,
    };
    let (mut in_top, mut location, mut found) = (false, None::<u32>, None::<u32>);
    for l in appletsrc.lines().map(str::trim).chain(std::iter::once("[end]")) {
        if l.starts_with('[') {
            in_top = l.matches('[').count() == 2 && l.starts_with("[Containments]");
            location = None;
            continue;
        }
        if !in_top {
            continue;
        }
        if let Some(v) = l.strip_prefix("location=") {
            location = v.parse().ok();
        } else if l == "plugin=org.kde.panel" && found.is_none() {
            // `location=` comes before `plugin=` in the file, so it is already known here.
            found = location;
        }
    }
    let pos = match found {
        Some(3) => 1,
        Some(5) => 2,
        Some(6) => 3,
        _ => 0,
    };
    (align, pos)
}

fn taskbar_state() -> (u32, u32) {
    let home = std::env::var("HOME").unwrap_or_default();
    std::fs::read_to_string(format!("{home}/.config/plasma-org.kde.plasma.desktop-appletsrc"))
        .map(|t| parse_taskbar_state(&t))
        .unwrap_or((1, 0)) // the Zohara default look: centred, at the bottom
}

fn build_action_row(title: &str, subtitle: &str, icon_name: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.add_prefix(&gtk4::Image::from_icon_name(icon_name));
    row.add_suffix(&gtk4::Image::from_icon_name("go-next-symbolic"));
    row.set_css_classes(&["win11-expander-row"]);
    row.set_activatable(true);
    row
}

/// Opens `content` as a small modal window over whatever window `row`
/// currently lives in. Used by the six rows below, which used to be pure
/// navigation chevrons with `set_activatable(true)` and no handler at all
/// — clicking them did nothing.
fn open_settings_window(row: &adw::ActionRow, title: &str, content: &gtk4::Box) {
    open_settings_window_sized(row, title, content, 560, 600);
}

/// Same, with a size. Rows put straight into `content` would ignore clicks (they need a list around them), so any
/// that are there get one first.
pub(super) fn open_settings_window_sized(row: &adw::ActionRow, title: &str, content: &gtk4::Box, width: i32, height: i32) {
    let Some(parent) = row.root().and_downcast::<gtk4::Window>() else {
        return;
    };
    super::adopt_orphan_rows(content.upcast_ref());
    let win = gtk4::Window::builder()
        .title(title)
        .transient_for(&parent)
        .modal(true)
        .default_width(width)
        .default_height(height)
        .build();
    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .build();
    scroll.set_child(Some(content));
    win.set_child(Some(&scroll));
    win.present();
}

pub(super) fn dialog_content_box() -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    b.set_margin_top(16);
    b.set_margin_bottom(16);
    b.set_margin_start(16);
    b.set_margin_end(16);
    b
}

/// Every font family installed (`fc-list`), each once, sorted, with `current` first when it is not in the list.
fn all_font_families(current: &str) -> Vec<String> {
    let out = Command::new("fc-list").args([":", "family"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    parse_families(&out, current)
}

pub(crate) fn parse_families(fc_list: &str, current: &str) -> Vec<String> {
    let mut v: Vec<String> = fc_list
        .lines()
        // "Noto Sans,Noto Sans Bold" lists the family and its style names: the first is the family.
        .filter_map(|l| l.split(',').next())
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty() && !f.starts_with('.'))
        .collect();
    v.sort_by_key(|f| f.to_lowercase());
    v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    if !current.is_empty() && !v.iter().any(|f| f.eq_ignore_ascii_case(current)) {
        v.insert(0, current.to_string());
    }
    v
}

/// "Noto Sans,10,-1,5,400,..." (KDE's font string) -> ("Noto Sans", 10).
fn parse_qt_font(v: &str) -> Option<(String, u32)> {
    let mut it = v.split(',');
    let family = it.next()?.trim().to_string();
    let size = it.next()?.trim().parse::<f32>().ok()?.round() as u32;
    (!family.is_empty() && size > 0).then_some((family, size))
}

fn qt_font_value(family: &str, size: u32, fixed: bool) -> String {
    // The ninth field marks a fixed-width font for Qt.
    if fixed {
        format!("{family},{size},-1,5,400,0,0,0,1,0,0,0,0,0,0,1")
    } else {
        format!("{family},{size},-1,5,400,0,0,0,0,0,0,0,0,0,0,1")
    }
}

fn gtk_config_dir() -> std::path::PathBuf {
    std::env::var("XDG_CONFIG_HOME").map(std::path::PathBuf::from).unwrap_or_else(|_| {
        std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string())).join(".config")
    })
}

/// Sets `key=value` in the `[Settings]` part of the GTK 3 and 4 settings files.
fn set_gtk_ini(key: &str, value: &str) {
    let base = gtk_config_dir();
    for dir in ["gtk-4.0", "gtk-3.0"] {
        let path = base.join(dir).join("settings.ini");
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(&base));
        let existing = std::fs::read_to_string(&path).unwrap_or_else(|_| "[Settings]".to_string());
        let mut lines: Vec<String> = existing.lines().filter(|l| !l.trim_start().starts_with(&format!("{key}="))).map(str::to_string).collect();
        if !lines.iter().any(|l| l.trim() == "[Settings]") {
            lines.insert(0, "[Settings]".to_string());
        }
        lines.push(format!("{key}={value}"));
        let _ = std::fs::write(&path, lines.join("\n") + "\n");
    }
}

/// Writes the system font where every kind of app looks: GTK 3 and 4 settings files, the GNOME setting that GTK apps
/// read on Wayland, and Plasma's `kdeglobals`. Returns false when the Plasma config tool is missing.
fn apply_font(family: &str, size: u32) -> bool {
    set_gtk_ini("gtk-font-name", &format!("{family} {size}"));
    let _ = Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "font-name", &format!("{family} {size}")]).status();
    if !kconfig::available() {
        return false;
    }
    let v = qt_font_value(family, size, false);
    for key in ["font", "menuFont", "toolBarFont"] {
        kconfig::write("kdeglobals", &["General"], key, &v);
    }
    notify_fonts_changed();
    true
}

/// The fixed-width font (terminals, code).
fn apply_fixed_font(family: &str, size: u32) -> bool {
    let _ = Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "monospace-font-name", &format!("{family} {size}")]).status();
    if !kconfig::available() {
        return false;
    }
    kconfig::write("kdeglobals", &["General"], "fixed", &qt_font_value(family, size, true));
    notify_fonts_changed();
    true
}

/// Tell running Qt apps the fonts changed (KDE's own settings-changed signal, "FontChanged").
fn notify_fonts_changed() {
    let _ = Command::new("dbus-send")
        .args(["--session", "--type=signal", "/KGlobalSettings", "org.kde.KGlobalSettings.notifyChange", "int32:2", "int32:0"])
        .status();
}

const FONT_SIZES: [u32; 11] = [8, 9, 10, 11, 12, 13, 14, 16, 18, 20, 24];

fn size_list(cur: u32) -> Vec<u32> {
    let mut sizes: Vec<u32> = FONT_SIZES.to_vec();
    if !sizes.contains(&cur) {
        sizes.push(cur);
        sizes.sort_unstable();
    }
    sizes
}

/// A searchable family dropdown: typing in it narrows the list.
fn family_row(title: &str, subtitle: &str, families: &[String], current: &str) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.set_model(Some(&gtk4::StringList::new(&families.iter().map(String::as_str).collect::<Vec<_>>())));
    row.set_expression(Some(gtk4::PropertyExpression::new(gtk4::StringObject::static_type(), None::<gtk4::Expression>, "string")));
    row.set_enable_search(true);
    row.set_selected(families.iter().position(|f| f.eq_ignore_ascii_case(current)).unwrap_or(0) as u32);
    row
}

fn size_row(title: &str, sizes: &[u32], cur: u32) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    row.set_model(Some(&gtk4::StringList::new(&sizes.iter().map(|s| s.to_string()).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>())));
    row.set_selected(sizes.iter().position(|s| *s == cur).unwrap_or(0) as u32);
    row
}

/// The font rows: system font, its size, fixed-width font and size, and a line saying what happened.
/// Changes apply at once; this window's own app changes first so the result is visible immediately.
fn font_rows() -> Vec<gtk4::Widget> {
    let (cur_family, cur_size) = kconfig::read("kdeglobals", &["General"], "font").and_then(|v| parse_qt_font(&v)).unwrap_or_else(|| ("Noto Sans".to_string(), 10));
    let (cur_fixed, cur_fixed_size) = kconfig::read("kdeglobals", &["General"], "fixed").and_then(|v| parse_qt_font(&v)).unwrap_or_else(|| ("Monospace".to_string(), 10));
    let mut families = all_font_families(&cur_family);
    for extra in [&cur_fixed] {
        if !families.iter().any(|f| f.eq_ignore_ascii_case(extra)) {
            families.insert(0, extra.clone());
        }
    }
    let sizes = size_list(cur_size);
    let fixed_sizes = size_list(cur_fixed_size);

    let fam = family_row("System font", "The font of menus, buttons and windows. Type to search.", &families, &cur_family);
    let sz = size_row("Font size", &sizes, cur_size);
    let fixed = family_row("Fixed-width font", "Used in terminals and code. Type to search.", &families, &cur_fixed);
    let fixed_sz = size_row("Fixed-width font size", &fixed_sizes, cur_fixed_size);

    let status = adw::ActionRow::new();
    status.set_title("Changes apply right away");
    status.set_subtitle("Open apps pick them up when they are reopened.");
    status.set_activatable(false);

    let ready = std::rc::Rc::new(std::cell::Cell::new(false));
    let apply_system = {
        let (fam, sz, status, ready) = (fam.clone(), sz.clone(), status.clone(), ready.clone());
        let (families, sizes) = (families.clone(), sizes.clone());
        move || {
            if !ready.get() {
                return;
            }
            let family = families.get(fam.selected() as usize).cloned().unwrap_or_else(|| "Noto Sans".to_string());
            let size = sizes.get(sz.selected() as usize).copied().unwrap_or(10);
            if let Some(settings) = gtk4::Settings::default() {
                settings.set_gtk_font_name(Some(&format!("{family} {size}")));
            }
            status.set_title("Applying…");
            let status = status.clone();
            let label = format!("{family} {size}");
            crate::backend::worker::in_background(move || apply_font(&family, size), move |ok| {
                status.set_title(&if ok { format!("Applied: {label}") } else { "Applied for GTK apps only".to_string() });
                status.set_subtitle(if ok { "Open apps pick it up when they are reopened." } else { "Plasma's settings tool is missing, so KDE apps keep their font." });
            });
        }
    };
    let apply_fixed = {
        let (fixed, fixed_sz, status, ready) = (fixed.clone(), fixed_sz.clone(), status.clone(), ready.clone());
        let (families, sizes) = (families.clone(), fixed_sizes.clone());
        move || {
            if !ready.get() {
                return;
            }
            let family = families.get(fixed.selected() as usize).cloned().unwrap_or_else(|| "Monospace".to_string());
            let size = sizes.get(fixed_sz.selected() as usize).copied().unwrap_or(10);
            status.set_title("Applying…");
            let status = status.clone();
            let label = format!("{family} {size}");
            crate::backend::worker::in_background(move || apply_fixed_font(&family, size), move |ok| {
                status.set_title(&if ok { format!("Applied fixed-width font: {label}") } else { "Applied for GTK apps only".to_string() });
                status.set_subtitle(if ok { "Terminals pick it up when they are reopened." } else { "Plasma's settings tool is missing, so KDE apps keep their font." });
            });
        }
    };
    {
        let a = apply_system.clone();
        fam.connect_selected_notify(move |_| a());
        let a = apply_system.clone();
        sz.connect_selected_notify(move |_| a());
        let a = apply_fixed.clone();
        fixed.connect_selected_notify(move |_| a());
        let a = apply_fixed.clone();
        fixed_sz.connect_selected_notify(move |_| a());
    }
    ready.set(true);
    vec![fam.upcast(), sz.upcast(), fixed.upcast(), fixed_sz.upcast(), status.upcast()]
}

/// The Fonts window (also opened from Accessibility > Text size).
pub(crate) fn open_fonts_window(row: &adw::ActionRow) {
    let content = dialog_content_box();
    let group = adw::PreferencesGroup::new();
    for r in font_rows() {
        group.add(&r);
    }
    content.append(&group);
    open_settings_window_sized(row, "Fonts", &content, 560, 560);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_font_strings_roundtrip() {
        assert_eq!(parse_qt_font("Noto Sans,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"), Some(("Noto Sans".into(), 10)));
        assert_eq!(parse_qt_font("Inter,11.5,-1,5,50,0"), Some(("Inter".into(), 12)));
        assert_eq!(parse_qt_font(""), None);
        assert_eq!(parse_qt_font("Inter,big"), None);
        assert!(qt_font_value("Inter", 12, false).starts_with("Inter,12,"));
        assert_eq!(qt_font_value("Mono", 10, true).split(',').nth(8), Some("1"));
    }

    #[test]
    fn taskbar_script_adds_spacers_by_alignment() {
        assert!(taskbar_script(1, None).contains("var ALIGN = 1; var LOC = null;"));
        assert!(taskbar_script(2, Some("top")).contains("var LOC = \"top\";"));
        assert!(taskbar_script(0, None).contains("panelspacer"));
    }

    #[test]
    fn taskbar_state_is_read_from_the_panel_layout() {
        let centred = "[Containments][2]\nlocation=4\nplugin=org.kde.panel\n\n[Containments][2][Applets][3]\nplugin=org.kde.plasma.panelspacer\n\n[Containments][2][Applets][4]\nplugin=org.kde.plasma.panelspacer\n";
        assert_eq!(parse_taskbar_state(centred), (1, 0));
        let top_right = "[Containments][1]\nlocation=0\nplugin=org.kde.desktopcontainment\n\n[Containments][2]\nlocation=3\nplugin=org.kde.panel\n\n[Containments][2][Applets][3]\nplugin=org.kde.plasma.panelspacer\n";
        assert_eq!(parse_taskbar_state(top_right), (2, 1));
        assert_eq!(parse_taskbar_state("[Containments][2]\nlocation=5\nplugin=org.kde.panel\n"), (0, 2));
    }

    #[test]
    fn families_are_listed_once_and_sorted() {
        let v = parse_families("Noto Sans,Noto Sans Bold\nInter\nnoto sans\n.hidden\nDejaVu Sans\n", "Segoe UI");
        assert_eq!(v, ["Segoe UI", "DejaVu Sans", "Inter", "Noto Sans"]);
        assert_eq!(parse_families("Inter\n", "inter"), ["Inter"]);
    }
}

/// Taskbar look: when it hides, floating, see-through, thickness. Each change is sent to the running shell at once.
fn bar_style_rows() -> Vec<gtk4::Widget> {
    use std::{cell::{Cell, RefCell}, rc::Rc};
    let start = desktop_style::bar();
    let state = Rc::new(RefCell::new(start));
    let ready = Rc::new(Cell::new(false));
    let push = {
        let (state, ready) = (state.clone(), ready.clone());
        Rc::new(move || {
            if !ready.get() {
                return;
            }
            let bar = *state.borrow();
            crate::backend::worker::in_background(move || desktop_style::apply_bar(bar), |_| {});
        })
    };

    let hide = adw::ComboRow::new();
    hide.set_title("Hide the taskbar");
    hide.set_subtitle("Slides away and comes back when the pointer reaches the screen edge");
    hide.set_model(Some(&gtk4::StringList::new(&desktop_style::HIDING.map(|h| h.0))));
    hide.set_selected(desktop_style::HIDING.iter().position(|h| h.1 == start.hiding).unwrap_or(0) as u32);
    {
        let (state, push) = (state.clone(), push.clone());
        hide.connect_selected_notify(move |r| {
            state.borrow_mut().hiding = desktop_style::HIDING[(r.selected() as usize).min(2)].1;
            push();
        });
    }

    let floating = adw::SwitchRow::new();
    floating.set_title("Floating taskbar");
    floating.set_subtitle("A gap around the taskbar, like a dock");
    floating.set_active(start.floating);
    {
        let (state, push) = (state.clone(), push.clone());
        floating.connect_active_notify(move |r| {
            state.borrow_mut().floating = r.is_active();
            push();
        });
    }

    let look = adw::ComboRow::new();
    look.set_title("Taskbar background");
    look.set_subtitle("Solid, see-through, or decided by Plasma");
    look.set_model(Some(&gtk4::StringList::new(&desktop_style::OPACITY.map(|o| o.0))));
    look.set_selected(desktop_style::OPACITY.iter().position(|o| o.1 == start.opacity).unwrap_or(0) as u32);
    {
        let (state, push) = (state.clone(), push.clone());
        look.connect_selected_notify(move |r| {
            state.borrow_mut().opacity = desktop_style::OPACITY[(r.selected() as usize).min(2)].1;
            push();
        });
    }

    let size = adw::SpinRow::with_range(desktop_style::MIN_THICKNESS as f64, desktop_style::MAX_THICKNESS as f64, 2.0);
    size.set_title("Taskbar size");
    size.set_subtitle("Height in pixels (width on a side bar)");
    size.set_value(start.thickness as f64);
    {
        // A spin row fires on every step: wait until the typing stops before touching the shell.
        let (state, push) = (state.clone(), push.clone());
        let pending: Rc<RefCell<Option<gtk4::glib::SourceId>>> = Rc::new(RefCell::new(None));
        size.connect_value_notify(move |r| {
            state.borrow_mut().thickness = r.value() as u32;
            if let Some(id) = pending.borrow_mut().take() {
                id.remove();
            }
            let (push, pending2) = (push.clone(), pending.clone());
            let id = gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                pending2.borrow_mut().take();
                push();
            });
            *pending.borrow_mut() = Some(id);
        });
    }

    ready.set(true);
    vec![hide.upcast(), floating.upcast(), look.upcast(), size.upcast()]
}

/// One row per effect or choice. The running state is read from KWin when the page is built (off the UI thread), and a
/// change is sent at once. A row that cannot reach KWin says so instead of pretending.
fn effect_rows() -> Vec<gtk4::Widget> {
    use std::{cell::Cell, rc::Rc};
    let mut rows: Vec<gtk4::Widget> = Vec::new();
    let note = adw::ActionRow::new();
    note.set_title("Changes apply right away");
    note.set_activatable(false);

    let mut switches: Vec<(&'static str, adw::SwitchRow)> = Vec::new();
    for t in &effects::TOGGLES {
        let row = adw::SwitchRow::new();
        row.set_title(t.title);
        row.set_subtitle(t.subtitle);
        if !effects::available(t) {
            // not installed: say where to get it instead of a switch that does nothing
            row.set_sensitive(false);
            row.set_subtitle("Not installed on this computer.");
            switches.push((t.id, row.clone()));
            rows.push(row.upcast());
            continue;
        }
        let (id, row2, note2) = (t.id, row.clone(), note.clone());
        let ready = Rc::new(Cell::new(false));
        let r = ready.clone();
        row.connect_active_notify(move |sw| {
            if !r.get() {
                return;
            }
            let (on, note3) = (sw.is_active(), note2.clone());
            crate::backend::worker::in_background(move || effects::set(id, on), move |ok| {
                note3.set_title(if ok { "Saved" } else { "KWin did not accept the change" });
            });
        });
        // the real state comes from KWin
        let ready2 = ready.clone();
        crate::backend::worker::in_background(move || effects::is_on(id), move |on| {
            row2.set_active(on);
            ready2.set(true);
        });
        switches.push((t.id, row.clone()));
        rows.push(row.upcast());
    }

    // jelly strength follows the jelly switch
    let strength = adw::ComboRow::new();
    strength.set_title("Jelly strength");
    strength.set_subtitle("How much windows wobble");
    strength.set_model(Some(&gtk4::StringList::new(&effects::JELLY.map(|j| j.0))));
    strength.set_selected(effects::jelly_index());
    if let Some((_, jelly)) = switches.iter().find(|(id, _)| *id == "wobblywindows") {
        jelly.bind_property("active", &strength, "sensitive").sync_create().build();
    }
    strength.connect_selected_notify(|r| {
        let i = r.selected();
        crate::backend::worker::in_background(move || effects::set_jelly(i), |_| {});
    });
    rows.insert(1, strength.upcast());

    for (n, g) in effects::GROUPS.iter().enumerate() {
        let row = adw::ComboRow::new();
        row.set_title(g.title);
        row.set_subtitle(g.subtitle);
        row.set_model(Some(&gtk4::StringList::new(&g.options.iter().map(|o| o.0).collect::<Vec<_>>())));
        let ready = Rc::new(Cell::new(false));
        let (r, row2, ready2) = (ready.clone(), row.clone(), ready.clone());
        row.connect_selected_notify(move |c| {
            if !r.get() {
                return;
            }
            let id = effects::GROUPS[n].options[(c.selected() as usize).min(effects::GROUPS[n].options.len() - 1)].1;
            crate::backend::worker::in_background(move || effects::choose(&effects::GROUPS[n], id), |_| {});
        });
        crate::backend::worker::in_background(move || effects::chosen_index(&effects::GROUPS[n], effects::is_on), move |i| {
            row2.set_selected(i);
            ready2.set(true);
        });
        rows.push(row.upcast());
    }
    rows.push(note.upcast());
    rows
}

/// Zohara Cube: one expander with the on/off switch and its options in four sub-sections (turning, overview and gestures,
/// desktop bar and tray, side panel). The options are only usable while the cube is on; every change is saved to kwinrc at
/// once and the running effect is told to read it again.
fn cube_expander() -> adw::ExpanderRow {
    use std::{cell::{Cell, RefCell}, rc::Rc};
    let installed = cube::installed();
    let state = Rc::new(RefCell::new(cube::Cube::default()));
    let ready = Rc::new(Cell::new(false));

    let on = adw::SwitchRow::new();
    on.set_title("Desktop cube");
    on.set_subtitle(if installed {
        "Desktops turn as a 3D cube and follow 3 and 4 finger swipes. 4 fingers up (or Meta+C) shows the whole cube."
    } else {
        "Not installed on this computer."
    });
    on.set_sensitive(installed);

    let turn = adw::SpinRow::with_range(cube::DURATION.0 as f64, cube::DURATION.1 as f64, 50.0);
    turn.set_title("Turning time");
    turn.set_subtitle("How long the cube takes to settle after you let go, in milliseconds");
    let gap = adw::SwitchRow::new();
    gap.set_title("Gap between the first and last desktop");
    gap.set_subtitle("On: the desktops sit on half a circle. Off: a closed cube you can turn all the way round");
    let pull = adw::SpinRow::with_range(cube::PULLBACK.0, cube::PULLBACK.1, 0.1);
    pull.set_digits(1);
    pull.set_title("Pull back while turning");
    pull.set_subtitle("How far the cube moves away from you while it turns");
    let tilt = adw::SpinRow::with_range(cube::TILT.0, cube::TILT.1, 1.0);
    tilt.set_title("Tilt while turning");
    tilt.set_subtitle("Degrees; 0 keeps the cube level");
    let par = adw::SpinRow::with_range(cube::PARALLAX.0, cube::PARALLAX.1, 0.01);
    par.set_digits(2);
    par.set_title("Window float on face");
    par.set_subtitle("How strongly the desktops float in front of their face on the cube");
    let gesture = adw::SwitchRow::new();
    gesture.set_title("4 fingers up opens the cube");
    gesture.set_subtitle("Off: leave that swipe to KWin's own Overview (windows and desktops). Meta+C always opens the cube");
    let scroll_mode = adw::ComboRow::new();
    scroll_mode.set_title("Scroll in the overview");
    scroll_mode.set_subtitle("Which scrolling turns the cube: the mouse wheel and two-finger touchpad scrolling");
    scroll_mode.set_model(Some(&gtk4::StringList::new(&cube::SCROLL_MODES)));
    let scroll_rev = adw::SwitchRow::new();
    scroll_rev.set_title("Reverse the scroll direction");
    scroll_rev.set_subtitle("Scroll the other way round to turn the cube");
    let tray_anim = adw::SwitchRow::new();
    tray_anim.set_title("Slide the desktop bar and window tray");
    tray_anim.set_subtitle("In the cube overview the desktop bar glides down and the window tray glides up. Off: they appear at once");
    let tray_time = adw::SpinRow::with_range(cube::TRAY_TIME.0 as f64, cube::TRAY_TIME.1 as f64, 50.0);
    tray_time.set_title("Slide time");
    tray_time.set_subtitle("How long that glide takes, in milliseconds");
    let panel_on = adw::SwitchRow::new();
    panel_on.set_title("Side panel with every open window");
    panel_on.set_subtitle("In the cube overview, a list down the left side shows every window of every desktop. Tap one to go to it, drag it onto a desktop to move it");
    let panel_preview = adw::SwitchRow::new();
    panel_preview.set_title("Show a preview of each window");
    panel_preview.set_subtitle("A small picture of the window. Off: only its icon and name, so more fit on the screen");
    let panel_width = adw::SpinRow::with_range(cube::PANEL_WIDTH.0 as f64, cube::PANEL_WIDTH.1 as f64, 10.0);
    panel_width.set_title("Panel width");
    panel_width.set_subtitle("In pixels");
    let panel_opacity = adw::SpinRow::with_range(cube::PANEL_OPACITY.0, cube::PANEL_OPACITY.1, 0.05);
    panel_opacity.set_digits(2);
    panel_opacity.set_title("Panel see-through");
    panel_opacity.set_subtitle("1 is solid; lower lets the cube show through");
    let panel_style = adw::ComboRow::new();
    panel_style.set_title("Panel colors");
    panel_style.set_model(Some(&gtk4::StringList::new(&cube::PANEL_STYLES)));
    let panel_anim = adw::SwitchRow::new();
    panel_anim.set_title("Slide the panel in");
    panel_anim.set_subtitle("It glides in from the left, taking the slide time set in the tray section. Off: it appears at once");
    let panel_hover = adw::SwitchRow::new();
    panel_hover.set_title("Light up the window under the pointer");
    panel_hover.set_subtitle("It grows a little and gets brighter");
    let note = adw::ActionRow::new();
    note.set_title("Changes apply right away");
    note.set_subtitle("After a Zohara update, log out and in once to get the newest cube.");
    note.set_activatable(false);

    let options: Vec<gtk4::Widget> = vec![
        turn.clone().upcast(), gap.clone().upcast(), pull.clone().upcast(), tilt.clone().upcast(), par.clone().upcast(), gesture.clone().upcast(),
        scroll_mode.clone().upcast(), scroll_rev.clone().upcast(), tray_anim.clone().upcast(), tray_time.clone().upcast(),
        panel_on.clone().upcast(), panel_preview.clone().upcast(), panel_width.clone().upcast(), panel_opacity.clone().upcast(),
        panel_style.clone().upcast(), panel_anim.clone().upcast(), panel_hover.clone().upcast(),
    ];
    for o in &options {
        o.set_sensitive(false);
    }

    // Saves the options after typing stops (a spin row fires at every step).
    let pending: Rc<RefCell<Option<gtk4::glib::SourceId>>> = Rc::new(RefCell::new(None));
    let save = {
        let (state, ready, pending) = (state.clone(), ready.clone(), pending.clone());
        Rc::new(move || {
            if !ready.get() {
                return;
            }
            if let Some(id) = pending.borrow_mut().take() {
                id.remove();
            }
            let (state, pending2) = (state.clone(), pending.clone());
            let id = gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                pending2.borrow_mut().take();
                let c = *state.borrow();
                crate::backend::worker::in_background(move || cube::write(c), |_| {});
            });
            *pending.borrow_mut() = Some(id);
        })
    };

    {
        let (state, save) = (state.clone(), save.clone());
        turn.connect_value_notify(move |r| { state.borrow_mut().duration = r.value() as u32; save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        gap.connect_active_notify(move |r| { state.borrow_mut().open_cube = r.is_active(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        pull.connect_value_notify(move |r| { state.borrow_mut().pullback = r.value(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        tilt.connect_value_notify(move |r| { state.borrow_mut().tilt = r.value(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        scroll_mode.connect_selected_notify(move |r| { state.borrow_mut().scroll_mode = r.selected().min(2); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        scroll_rev.connect_active_notify(move |r| { state.borrow_mut().scroll_reverse = r.is_active(); save(); });
    }
    {
        let (state, save, tray_time) = (state.clone(), save.clone(), tray_time.clone());
        tray_anim.connect_active_notify(move |r| {
            state.borrow_mut().tray_animation = r.is_active();
            tray_time.set_sensitive(r.is_active());
            save();
        });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        tray_time.connect_value_notify(move |r| { state.borrow_mut().tray_time = r.value() as u32; save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        par.connect_value_notify(move |r| { state.borrow_mut().parallax = r.value(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        panel_preview.connect_active_notify(move |r| { state.borrow_mut().panel_preview = r.is_active(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        panel_width.connect_value_notify(move |r| { state.borrow_mut().panel_width = r.value() as u32; save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        panel_opacity.connect_value_notify(move |r| { state.borrow_mut().panel_opacity = r.value(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        panel_style.connect_selected_notify(move |r| { state.borrow_mut().panel_style = r.selected().min(2); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        panel_anim.connect_active_notify(move |r| { state.borrow_mut().panel_animation = r.is_active(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        panel_hover.connect_active_notify(move |r| { state.borrow_mut().panel_hover = r.is_active(); save(); });
    }
    {
        // the panel's own options follow its switch
        let (state, save, others) = (state.clone(), save.clone(), vec![panel_preview.clone().upcast::<gtk4::Widget>(), panel_width.clone().upcast(), panel_opacity.clone().upcast(), panel_style.clone().upcast(), panel_anim.clone().upcast(), panel_hover.clone().upcast()]);
        panel_on.connect_active_notify(move |r| {
            state.borrow_mut().side_panel = r.is_active();
            for o in &others {
                o.set_sensitive(r.is_active());
            }
            save();
        });
    }
    {
        let (state, ready, on) = (state.clone(), ready.clone(), on.clone());
        gesture.connect_active_notify(move |r| {
            if !ready.get() {
                return;
            }
            state.borrow_mut().overview_gesture = r.is_active();
            let (c, cube_on) = (*state.borrow(), on.is_active());
            crate::backend::worker::in_background(move || cube::set_overview_gesture(c, cube_on), |_| {});
        });
    }
    {
        let (state, ready, options, note, tray_anim, tray_time) = (state.clone(), ready.clone(), options.clone(), note.clone(), tray_anim.clone(), tray_time.clone());
        let (panel_on, panel_rest) = (panel_on.clone(), vec![panel_preview.clone().upcast::<gtk4::Widget>(), panel_width.clone().upcast(), panel_opacity.clone().upcast(), panel_style.clone().upcast(), panel_anim.clone().upcast(), panel_hover.clone().upcast()]);
        on.connect_active_notify(move |r| {
            for o in &options {
                o.set_sensitive(r.is_active());
            }
            tray_time.set_sensitive(r.is_active() && tray_anim.is_active());
            for o in &panel_rest {
                o.set_sensitive(r.is_active() && panel_on.is_active());
            }
            if !ready.get() {
                return;
            }
            let (want, gesture) = (r.is_active(), state.borrow().overview_gesture);
            let note = note.clone();
            crate::backend::worker::in_background(move || cube::set_on(want, gesture), move |ok| {
                note.set_title(if ok { "Saved" } else { "KWin did not accept the change" });
            });
        });
    }

    // the real state comes from the system; nothing is sent while it is being filled in
    if installed {
        let (state, ready) = (state.clone(), ready.clone());
        let (on, turn, gap, pull, tilt, gesture) = (on.clone(), turn.clone(), gap.clone(), pull.clone(), tilt.clone(), gesture.clone());
        let (tray_anim, tray_time, scroll_mode, scroll_rev) = (tray_anim.clone(), tray_time.clone(), scroll_mode.clone(), scroll_rev.clone());
        let (panel_on, panel_preview, panel_width, panel_opacity, panel_style, panel_anim, panel_hover) =
            (panel_on.clone(), panel_preview.clone(), panel_width.clone(), panel_opacity.clone(), panel_style.clone(), panel_anim.clone(), panel_hover.clone());
        let par = par.clone();
        crate::backend::worker::in_background(
            || (cube::read(), cube::is_on()),
            move |(c, is_on)| {
                *state.borrow_mut() = c;
                turn.set_value(c.duration as f64);
                gap.set_active(c.open_cube);
                pull.set_value(c.pullback);
                tilt.set_value(c.tilt);
                par.set_value(c.parallax);
                gesture.set_active(c.overview_gesture);
                scroll_mode.set_selected(c.scroll_mode);
                scroll_rev.set_active(c.scroll_reverse);
                tray_time.set_value(c.tray_time as f64);
                tray_anim.set_active(c.tray_animation);
                panel_on.set_active(c.side_panel);
                panel_preview.set_active(c.panel_preview);
                panel_width.set_value(c.panel_width as f64);
                panel_opacity.set_value(c.panel_opacity);
                panel_style.set_selected(c.panel_style);
                panel_anim.set_active(c.panel_animation);
                panel_hover.set_active(c.panel_hover);
                on.set_active(is_on);
                tray_time.set_sensitive(is_on && c.tray_animation);
                for o in [&panel_preview.clone().upcast::<gtk4::Widget>(), &panel_width.clone().upcast(), &panel_opacity.clone().upcast(), &panel_style.clone().upcast(), &panel_anim.clone().upcast(), &panel_hover.clone().upcast()] {
                    o.set_sensitive(is_on && c.side_panel);
                }
                ready.set(true);
            },
        );
    }

    let section = |title: &str, subtitle: &str, icon: &str, rows: Vec<gtk4::Widget>| {
        let e = adw::ExpanderRow::new();
        e.set_title(title);
        e.set_subtitle(subtitle);
        e.add_prefix(&gtk4::Image::from_icon_name(icon));
        for r in &rows {
            e.add_row(r);
        }
        e
    };
    let exp = adw::ExpanderRow::new();
    exp.set_title("Desktop cube");
    exp.set_subtitle("Desktops as a 3D cube: turning, the overview, and a side panel with every open window");
    exp.add_prefix(&gtk4::Image::from_icon_name("view-grid-symbolic"));
    exp.set_css_classes(&["win11-expander-row"]);
    exp.add_row(&on);
    exp.add_row(&section("Turning and shape", "How the cube moves and looks while it turns", "object-rotate-right-symbolic",
        vec![turn.upcast(), gap.upcast(), pull.upcast(), tilt.upcast(), par.upcast()]));
    exp.add_row(&section("Overview and gestures", "Opening the overview and scrolling in it", "input-touchpad-symbolic",
        vec![gesture.upcast(), scroll_mode.upcast(), scroll_rev.upcast()]));
    exp.add_row(&section("Desktop bar and window tray", "The bars at the top and bottom of the overview", "view-paged-symbolic",
        vec![tray_anim.upcast(), tray_time.upcast()]));
    exp.add_row(&section("Side panel: every open window", "A list of all windows of all desktops, down the left side", "view-list-symbolic",
        vec![panel_on.upcast(), panel_preview.upcast(), panel_width.upcast(), panel_opacity.upcast(), panel_style.upcast(), panel_anim.upcast(), panel_hover.upcast()]));
    exp.add_row(&note);
    exp
}

/// Live wallpaper: pick a video; it loops as the desktop background. The options show while a video is playing.
fn live_wallpaper_rows() -> Vec<gtk4::Widget> {
    use std::{cell::{Cell, RefCell}, rc::Rc};
    let installed = live_wallpaper::installed();
    let state = Rc::new(RefCell::new(live_wallpaper::Live::default()));
    let ready = Rc::new(Cell::new(false));

    let row = adw::ActionRow::new();
    row.set_title("Live wallpaper");
    row.set_subtitle(if installed {
        "A video that plays on a loop. It uses some battery, so a short looping clip works best."
    } else {
        "Not installed on this computer."
    });
    let choose = gtk4::Button::builder().label("Choose a video").valign(gtk4::Align::Center).css_classes(vec!["win11-secondary-btn".to_string()]).build();
    choose.set_sensitive(installed);
    row.add_suffix(&choose);

    let fill = adw::ComboRow::new();
    fill.set_title("How the video fits");
    fill.set_model(Some(&gtk4::StringList::new(&live_wallpaper::FILL.map(|f| f.0))));
    let sound = adw::SwitchRow::new();
    sound.set_title("Play the sound");
    sound.set_subtitle("Off by default: the wallpaper stays quiet");
    let speed = adw::SpinRow::with_range(live_wallpaper::SPEED.0, live_wallpaper::SPEED.1, 0.25);
    speed.set_digits(2);
    speed.set_title("Speed");
    speed.set_subtitle("1 is normal speed");
    let stop = adw::ActionRow::new();
    stop.set_title("Go back to a picture");
    stop.set_subtitle("Stops the video and shows your picture wallpaper again");
    let stop_btn = gtk4::Button::builder().label("Stop").valign(gtk4::Align::Center).css_classes(vec!["win11-secondary-btn".to_string()]).build();
    stop.add_suffix(&stop_btn);

    let options: Vec<gtk4::Widget> = vec![fill.clone().upcast(), sound.clone().upcast(), speed.clone().upcast(), stop.clone().upcast()];
    for o in &options {
        o.set_visible(false);
    }

    // Changes are sent after typing stops (a spin row fires at every step) and only while a video is chosen.
    let pending: Rc<RefCell<Option<gtk4::glib::SourceId>>> = Rc::new(RefCell::new(None));
    let send = {
        let (state, ready, pending) = (state.clone(), ready.clone(), pending.clone());
        Rc::new(move || {
            if !ready.get() || state.borrow().path.is_empty() {
                return;
            }
            if let Some(id) = pending.borrow_mut().take() {
                id.remove();
            }
            let (state, pending2) = (state.clone(), pending.clone());
            let id = gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                pending2.borrow_mut().take();
                let l = state.borrow().clone();
                crate::backend::worker::in_background(move || live_wallpaper::apply(&l), |_| {});
            });
            *pending.borrow_mut() = Some(id);
        })
    };
    {
        let (state, send) = (state.clone(), send.clone());
        fill.connect_selected_notify(move |r| {
            state.borrow_mut().fill = live_wallpaper::FILL[(r.selected() as usize).min(2)].1;
            send();
        });
    }
    {
        let (state, send) = (state.clone(), send.clone());
        sound.connect_active_notify(move |r| { state.borrow_mut().muted = !r.is_active(); send(); });
    }
    {
        let (state, send) = (state.clone(), send.clone());
        speed.connect_value_notify(move |r| { state.borrow_mut().speed = r.value(); send(); });
    }

    // the video that plays now, if any, comes from the running desktop; nothing is sent while it is filled in
    let show = {
        let (state, ready, row, options) = (state.clone(), ready.clone(), row.clone(), options.clone());
        let (fill, sound, speed) = (fill.clone(), sound.clone(), speed.clone());
        Rc::new(move |now: Option<live_wallpaper::Live>| {
            ready.set(false);
            match now {
                Some(l) => {
                    fill.set_selected(live_wallpaper::FILL.iter().position(|f| f.1 == l.fill).unwrap_or(0) as u32);
                    sound.set_active(!l.muted);
                    speed.set_value(l.speed);
                    let name = std::path::Path::new(&l.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    row.set_subtitle(&format!("Playing: {name}"));
                    *state.borrow_mut() = l;
                    for o in &options {
                        o.set_visible(true);
                    }
                }
                None => {
                    *state.borrow_mut() = live_wallpaper::Live::default();
                    for o in &options {
                        o.set_visible(false);
                    }
                }
            }
            ready.set(true);
        })
    };
    if installed {
        let show = show.clone();
        crate::backend::worker::in_background(live_wallpaper::current, move |now| show(now));
    }

    {
        let (state, show, row) = (state.clone(), show.clone(), row.clone());
        choose.connect_clicked(move |btn| {
            let dialog = gtk4::FileDialog::new();
            dialog.set_title("Choose a video for your wallpaper");
            let filter = gtk4::FileFilter::new();
            filter.set_name(Some("Videos"));
            for e in live_wallpaper::EXTENSIONS {
                filter.add_suffix(e);
            }
            let filters = gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));
            let (state, show, row) = (state.clone(), show.clone(), row.clone());
            dialog.open(btn.root().and_downcast::<gtk4::Window>().as_ref(), None::<&gio::Cancellable>, move |res| {
                let Some(path) = res.ok().and_then(|f| f.path()) else { return };
                let path = path.to_string_lossy().to_string();
                if !live_wallpaper::is_video(&path) {
                    row.set_subtitle("That file is not a video the player can show.");
                    return;
                }
                let mut l = state.borrow().clone();
                l.path = path;
                row.set_subtitle("Starting…");
                let show = show.clone();
                crate::backend::worker::in_background(move || { live_wallpaper::apply(&l); live_wallpaper::current() }, move |now| show(now));
            });
        });
    }
    {
        let (show, row) = (show.clone(), row.clone());
        stop_btn.connect_clicked(move |_| {
            row.set_subtitle("Stopping…");
            let (show, row) = (show.clone(), row.clone());
            crate::backend::worker::in_background(live_wallpaper::stop, move |_| {
                show(None);
                row.set_subtitle("A video that plays on a loop. It uses some battery, so a short looping clip works best.");
            });
        });
    }

    let mut rows: Vec<gtk4::Widget> = vec![row.upcast()];
    rows.extend(options);
    rows
}

/// Desktops: the number of them, and Dynamic desktops (a new app opens on a desktop of its own and the desktop goes away
/// with the app). Changes apply at once; options of the dynamic mode are saved after typing stops.
fn desktop_rows() -> Vec<gtk4::Widget> {
    use std::{cell::{Cell, RefCell}, rc::Rc};
    let installed = desktops::installed();
    let state = Rc::new(RefCell::new(desktops::Dynamic::default()));
    let ready = Rc::new(Cell::new(false));
    let pending: Rc<RefCell<Option<gtk4::glib::SourceId>>> = Rc::new(RefCell::new(None));
    let debounce = |pending: &Rc<RefCell<Option<gtk4::glib::SourceId>>>, f: Box<dyn Fn() + 'static>| {
        if let Some(id) = pending.borrow_mut().take() {
            id.remove();
        }
        let pending2 = pending.clone();
        let id = gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            pending2.borrow_mut().take();
            f();
        });
        *pending.borrow_mut() = Some(id);
    };

    // ── How many desktops ──
    let count = adw::SpinRow::with_range(desktops::MIN as f64, desktops::MAX as f64, 1.0);
    count.set_title("Number of desktops");
    count.set_subtitle("Each desktop is its own workspace. Removing one moves its windows to another; nothing is closed");
    count.set_value(3.0);
    let count_ready = Rc::new(Cell::new(false));
    {
        let (count, count_ready) = (count.clone(), count_ready.clone());
        crate::backend::worker::in_background(desktops::count, move |n| {
            count.set_value(n.max(1) as f64);
            count_ready.set(true);
        });
    }
    {
        let count_ready = count_ready.clone();
        let pending_count: Rc<RefCell<Option<gtk4::glib::SourceId>>> = Rc::new(RefCell::new(None));
        count.connect_value_notify(move |r| {
            if !count_ready.get() {
                return;
            }
            let want = r.value() as u32;
            debounce(&pending_count, Box::new(move || {
                crate::backend::worker::in_background(move || desktops::set_count(want), |_| {});
            }));
        });
    }

    // ── Dynamic desktops ──
    let on = adw::SwitchRow::new();
    on.set_title("Dynamic desktops");
    on.set_subtitle(if installed {
        "Send windows to new desktops, by hand or automatically. A desktop made this way goes away when its last window closes"
    } else {
        "Not installed on this computer."
    });
    on.set_sensitive(installed);
    let mode = adw::ComboRow::new();
    mode.set_title("New apps");
    mode.set_subtitle("Manual: apps open where you are, you send one to a new desktop yourself (right-click its title bar > Move to a new desktop, or Meta+Shift+N)");
    mode.set_model(Some(&gtk4::StringList::new(&["Manual: I send apps to new desktops myself", "Automatic: each new app gets its own desktop"])));
    let group = adw::SwitchRow::new();
    group.set_title("Keep windows of the same app together");
    group.set_subtitle("Automatic mode: a second window of an app opens on the desktop that app already has");
    let switch = adw::SwitchRow::new();
    switch.set_title("Go to the new desktop");
    switch.set_subtitle("Off: the app moves to its new desktop but you stay where you are");
    let close = adw::SwitchRow::new();
    close.set_title("Remove the desktop when the app closes");
    close.set_subtitle("Only desktops made this way are removed, never ones you made yourself");
    let max = adw::SpinRow::with_range(2.0, desktops::MAX as f64, 1.0);
    max.set_title("Most desktops");
    max.set_subtitle("Past this number new apps open on the desktop you are on");
    let ignore = adw::EntryRow::new();
    ignore.set_title("Apps that stay on the current desktop (names, comma separated)");
    let note = adw::ActionRow::new();
    note.set_title("Apps that are already open stay where they are");
    note.set_subtitle("Dialogs, password prompts and the panel never get a desktop. Windows that come back when you log in are left alone.");
    note.set_activatable(false);

    let options: Vec<gtk4::Widget> = vec![mode.clone().upcast(), group.clone().upcast(), switch.clone().upcast(), close.clone().upcast(), max.clone().upcast(), ignore.clone().upcast(), note.clone().upcast()];
    for o in &options {
        o.set_visible(false);
    }

    let save: Rc<dyn Fn()> = {
        let (state, ready, pending) = (state.clone(), ready.clone(), pending.clone());
        Rc::new(move || {
            if !ready.get() {
                return;
            }
            let state = state.clone();
            debounce(&pending, Box::new(move || {
                let d = state.borrow().clone();
                crate::backend::worker::in_background(move || desktops::write(&d), |_| {});
            }));
        })
    };
    {
        let (state, save) = (state.clone(), save.clone());
        mode.connect_selected_notify(move |r| { state.borrow_mut().automatic = r.selected() == 1; save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        group.connect_active_notify(move |r| { state.borrow_mut().group_by_app = r.is_active(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        switch.connect_active_notify(move |r| { state.borrow_mut().switch_to_new = r.is_active(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        close.connect_active_notify(move |r| { state.borrow_mut().close_empty = r.is_active(); save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        max.connect_value_notify(move |r| { state.borrow_mut().max_desktops = r.value() as u32; save(); });
    }
    {
        let (state, save) = (state.clone(), save.clone());
        ignore.connect_changed(move |r| { state.borrow_mut().ignore = r.text().to_string(); save(); });
    }
    {
        let (state, ready, options) = (state.clone(), ready.clone(), options.clone());
        on.connect_active_notify(move |r| {
            for o in &options {
                o.set_visible(r.is_active());
            }
            if !ready.get() {
                return;
            }
            state.borrow_mut().enabled = r.is_active();
            let d = state.borrow().clone();
            crate::backend::worker::in_background(move || desktops::write(&d), |_| {});
        });
    }

    if installed {
        let (state, ready) = (state.clone(), ready.clone());
        let (on, mode, group, switch, close, max, ignore) = (on.clone(), mode.clone(), group.clone(), switch.clone(), close.clone(), max.clone(), ignore.clone());
        crate::backend::worker::in_background(desktops::read, move |d| {
            mode.set_selected(if d.automatic { 1 } else { 0 });
            group.set_active(d.group_by_app);
            switch.set_active(d.switch_to_new);
            close.set_active(d.close_empty);
            max.set_value(d.max_desktops as f64);
            ignore.set_text(&d.ignore);
            on.set_active(d.enabled);
            *state.borrow_mut() = d;
            ready.set(true);
        });
    }

    let mut rows: Vec<gtk4::Widget> = vec![count.upcast(), on.upcast()];
    rows.extend(options);
    rows
}
