//! The rows of `backend::native` on the pages, for the desktops that are not Plasma. The values come from the desktop itself,
//! off the UI thread; a row whose setting this computer does not have is left out, and one whose change was not taken goes back
//! to what the desktop really has and says why.

use super::preview::Focus;
use crate::backend::desktop_env::{self, Desktop};
use crate::backend::native::{self, Kind, Place, Row, Section, Value};
use crate::backend::settings_apps;
use crate::backend::worker::in_background;
use adw::prelude::*;
use gtk4::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

/// The scroller, its column and the title every page has.
fn shell(title: &str) -> (gtk4::ScrolledWindow, gtk4::Box) {
    let scroll = gtk4::ScrolledWindow::builder().hscrollbar_policy(gtk4::PolicyType::Never).vscrollbar_policy(gtk4::PolicyType::Automatic).build();
    let root = gtk4::Box::new(gtk4::Orientation::Vertical, 24);
    root.set_margin_start(28);
    root.set_margin_end(28);
    root.set_margin_top(20);
    root.set_margin_bottom(32);
    root.append(&gtk4::Label::builder().label(title).halign(gtk4::Align::Start).css_classes(vec!["win11-page-title".to_string()]).build());
    scroll.set_child(Some(&root));
    (scroll, root)
}

/// A whole page of the desktop in use, or `None` in Plasma (and in a desktop that is not one of ours), whose page is its own.
pub fn page(label: &'static str) -> Option<gtk4::Widget> {
    let desktop = desktop_env::other_than_plasma()?;
    let (scroll, root) = shell(label);
    root.append(&sections(desktop, label));
    Some(scroll.upcast())
}

/// The sections of `label` on this desktop, in a box that fills in a moment.
pub fn sections(desktop: Desktop, label: &'static str) -> gtk4::Box {
    let holder = gtk4::Box::new(gtk4::Orientation::Vertical, 24);
    let fill = holder.clone();
    in_background(
        move || {
            let sections: Vec<(Section, bool)> = native::sections(desktop, label)
                .into_iter()
                .map(|s| {
                    let there = s.needs.as_ref().map_or(true, |n| native::program_exists(n.program));
                    (s, there)
                })
                .collect();
            let places: Vec<Place> = sections.iter().filter(|(_, there)| *there).flat_map(|(s, _)| s.rows.iter().map(|r| r.place.clone())).collect();
            (native::load(&places), sections)
        },
        move |(values, sections)| {
            let mut values = values.into_iter();
            for (section, there) in sections {
                let group = adw::PreferencesGroup::new();
                group.set_title(&glib::markup_escape_text(&section.title));
                if !section.note.is_empty() {
                    group.set_description(Some(&section.note));
                }
                if !there {
                    if let Some(needs) = &section.needs {
                        group.set_description(None);
                        group.add(&text_row(needs.without, ""));
                        fill.append(&group);
                    }
                    continue;
                }
                let mut any = false;
                for row in section.rows {
                    if let Some(Some(value)) = values.next() {
                        group.add(&build_row(row, value));
                        any = true;
                    }
                }
                if any {
                    fill.append(&group);
                }
            }
            if fill.first_child().is_none() {
                fill.append(&nothing(desktop, label));
            }
        },
    );
    holder
}

fn nothing(desktop: Desktop, label: &str) -> adw::StatusPage {
    let s = adw::StatusPage::builder().icon_name("dialog-information-symbolic").build();
    if label == "Touchpad" {
        s.set_title("No touchpad found");
    } else {
        s.set_title(&format!("{} has nothing to set here", desktop.title()));
    }
    s.set_css_classes(&["compact"]);
    s
}

pub fn text_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.set_subtitle_lines(0);
    row.set_activatable(false);
    row
}

// ── One row ────────────────────────────────────────────────────────────────

/// Saves the newest value, one after the other: a slider moves faster than a desktop answers.
struct Saver {
    place: Place,
    busy: Cell<bool>,
    next: RefCell<Option<Value>>,
    /// What the desktop has, to go back to.
    good: RefCell<Value>,
    /// Shows a value without saving it again.
    show: RefCell<Option<Box<dyn Fn(&Value)>>>,
    /// The text under the title.
    say: Box<dyn Fn(Option<&str>)>,
    quiet: Cell<bool>,
}

impl Saver {
    fn new(place: Place, value: Value, say: impl Fn(Option<&str>) + 'static) -> Rc<Self> {
        Rc::new(Saver {
            place,
            busy: Cell::new(false),
            next: RefCell::new(None),
            good: RefCell::new(value),
            show: RefCell::new(None),
            say: Box::new(say),
            quiet: Cell::new(false),
        })
    }

    fn save(self: &Rc<Self>, value: Value) {
        if self.quiet.get() {
            return;
        }
        *self.next.borrow_mut() = Some(value);
        if !self.busy.get() {
            self.step();
        }
    }

    fn step(self: &Rc<Self>) {
        let Some(value) = self.next.borrow_mut().take() else { return };
        if value.same(&self.good.borrow()) {
            return;
        }
        self.busy.set(true);
        let (place, sent, me) = (self.place.clone(), value.clone(), self.clone());
        in_background(
            move || native::save(&place, &sent),
            move |result| {
                me.busy.set(false);
                match result {
                    Ok(()) => {
                        *me.good.borrow_mut() = value;
                        (me.say)(None);
                    }
                    Err(e) => {
                        log::warn!("{:?} = {value:?}: {e}", me.place);
                        (me.say)(Some(&format!("Couldn't change it. {e}")));
                        if me.next.borrow().is_none() {
                            me.quiet.set(true);
                            if let Some(show) = me.show.borrow().as_ref() {
                                show(&me.good.borrow());
                            }
                            me.quiet.set(false);
                        }
                    }
                }
                me.step();
            },
        );
    }
}

/// Runs `f` once the control has rested for a moment.
fn rested(f: impl Fn() + 'static) -> impl Fn() + 'static {
    let waiting: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let f = Rc::new(f);
    move || {
        if let Some(id) = waiting.borrow_mut().take() {
            id.remove();
        }
        let (waiting2, f) = (waiting.clone(), f.clone());
        *waiting.borrow_mut() = Some(glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
            waiting2.borrow_mut().take();
            f();
        }));
    }
}

fn say_in(row: &impl IsA<adw::ActionRow>, note: &str) -> impl Fn(Option<&str>) + 'static {
    let (row, note) = (row.as_ref().downgrade(), note.to_string());
    move |text| {
        if let Some(r) = row.upgrade() {
            r.set_subtitle(text.unwrap_or(&note));
        }
    }
}

fn dress(row: &impl IsA<adw::ActionRow>, r: &Row) {
    let row = row.as_ref();
    row.set_use_markup(false);
    row.set_title(&r.title);
    row.set_subtitle(&r.note);
    row.set_subtitle_lines(0);
}

fn build_row(r: Row, value: Value) -> gtk4::Widget {
    match r.kind.clone() {
        Kind::Switch { on, off } => switch_row(r, value, on, off).upcast(),
        Kind::Choice(options) => choice_row(r, value, options).upcast(),
        Kind::Number { min, max, step, scale, whole } => number_row(r, value, (min, max, step, scale), whole).upcast(),
        Kind::Slider { min, max, step, ends } => slider_row(r, value, (min, max, step), ends).upcast(),
        Kind::Text => entry_row(r, value).upcast(),
        Kind::Font => font_row(r, value).upcast(),
        Kind::Picture { uri } => picture_row(r, value, uri).upcast(),
        Kind::Folder => folder_row(r, value).upcast(),
        Kind::Colour => colour_row(r, value).upcast(),
        Kind::Names => names_row(r, value).upcast(),
    }
}

fn switch_row(r: Row, value: Value, on: Value, off: Value) -> adw::SwitchRow {
    let row = adw::SwitchRow::new();
    dress(&row, &r);
    row.set_active(value.same(&on));
    let saver = Saver::new(r.place, value, say_in(&row, &r.note));
    let (weak, on2) = (row.downgrade(), on.clone());
    *saver.show.borrow_mut() = Some(Box::new(move |v| {
        if let Some(r) = weak.upgrade() {
            r.set_active(v.same(&on2));
        }
    }));
    row.connect_active_notify(move |r| saver.save(if r.is_active() { on.clone() } else { off.clone() }));
    row
}

fn choice_row(r: Row, value: Value, mut options: Vec<(String, Value)>) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    dress(&row, &r);
    if !options.iter().any(|(_, v)| v.same(&value)) {
        // chosen somewhere else: shown as it is, and it can be chosen again
        options.push((plain(&value), value.clone()));
    }
    let labels: Vec<&str> = options.iter().map(|(l, _)| l.as_str()).collect();
    row.set_model(Some(&gtk4::StringList::new(&labels)));
    if options.len() > 12 {
        row.set_expression(Some(gtk4::PropertyExpression::new(gtk4::StringObject::static_type(), None::<gtk4::Expression>, "string")));
        row.set_enable_search(true);
    }
    let at = move |options: &[(String, Value)], v: &Value| options.iter().position(|(_, o)| o.same(v)).unwrap_or(0) as u32;
    row.set_selected(at(&options, &value));
    let saver = Saver::new(r.place, value, say_in(&row, &r.note));
    let (weak, options) = (row.downgrade(), Rc::new(options));
    {
        let options = options.clone();
        *saver.show.borrow_mut() = Some(Box::new(move |v| {
            if let Some(r) = weak.upgrade() {
                r.set_selected(at(&options, v));
            }
        }));
    }
    row.connect_selected_notify(move |r| {
        if let Some((_, v)) = options.get(r.selected() as usize) {
            saver.save(v.clone());
        }
    });
    row
}

/// A value that is not in the list, for people.
fn plain(v: &Value) -> String {
    match v {
        Value::Text(t) if t.is_empty() => "Not set".into(),
        Value::Text(t) => t.clone(),
        Value::Bool(b) => if *b { "On" } else { "Off" }.into(),
        v => v.number().map(|n| format!("{}", (n * 100.0).round() / 100.0)).unwrap_or_else(|| "Other".into()),
    }
}

/// The number as the desktop keeps it: a whole number where it keeps one.
fn stored(shown: f64, scale: f64, like: &Value) -> Value {
    match like {
        Value::Int(_) => Value::Int((shown * scale).round() as i64),
        _ => Value::Float((shown * scale * 1000.0).round() / 1000.0),
    }
}

fn number_row(r: Row, value: Value, (min, max, step, scale): (f64, f64, f64, f64), whole: bool) -> adw::SpinRow {
    let now = value.number().unwrap_or(min) / scale;
    // a value from elsewhere that is outside the usual range is kept, not cut off
    let row = adw::SpinRow::with_range(min.min(now), max.max(now), step);
    dress(&row, &r);
    row.set_digits(if whole { 0 } else if step < 0.1 { 2 } else { 1 });
    row.set_value(now);
    let like = value.clone();
    let saver = Saver::new(r.place, value, say_in(&row, &r.note));
    let weak = row.downgrade();
    *saver.show.borrow_mut() = Some(Box::new(move |v| {
        if let (Some(r), Some(n)) = (weak.upgrade(), v.number()) {
            r.set_value(n / scale);
        }
    }));
    let weak = row.downgrade();
    let send = {
        let saver = saver.clone();
        rested(move || {
            if let Some(r) = weak.upgrade() {
                saver.save(stored(r.value(), scale, &like));
            }
        })
    };
    row.connect_value_notify(move |_| {
        if !saver.quiet.get() {
            send();
        }
    });
    row
}

fn slider_row(r: Row, value: Value, (min, max, step): (f64, f64, f64), ends: (&'static str, &'static str)) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    dress(&row, &r);
    row.set_activatable(false);
    let scale = gtk4::Scale::with_range(gtk4::Orientation::Horizontal, min, max, step);
    scale.set_value(value.number().unwrap_or(min));
    scale.set_hexpand(true);
    scale.set_width_request(200);
    scale.set_valign(gtk4::Align::Center);
    scale.add_mark(min, gtk4::PositionType::Bottom, Some(ends.0));
    scale.add_mark(max, gtk4::PositionType::Bottom, Some(ends.1));
    scale.update_property(&[gtk4::accessible::Property::Label(&r.title)]);
    row.add_suffix(&scale);
    let saver = Saver::new(r.place, value, say_in(&row, &r.note));
    let weak = scale.downgrade();
    *saver.show.borrow_mut() = Some(Box::new(move |v| {
        if let (Some(s), Some(n)) = (weak.upgrade(), v.number()) {
            s.set_value(n);
        }
    }));
    let weak = scale.downgrade();
    let send = {
        let saver = saver.clone();
        rested(move || {
            if let Some(s) = weak.upgrade() {
                saver.save(stored((s.value() / step).round() * step, 1.0, &Value::Float(0.0)));
            }
        })
    };
    scale.connect_value_changed(move |_| {
        if !saver.quiet.get() {
            send();
        }
    });
    row
}

fn entry_row(r: Row, value: Value) -> adw::EntryRow {
    let row = adw::EntryRow::new();
    row.set_use_markup(false);
    let title = if r.note.is_empty() { r.title.clone() } else { format!("{} ({})", r.title, r.note) };
    row.set_title(&title);
    row.set_text(value.text().unwrap_or(""));
    row.set_show_apply_button(true);
    let weak = row.downgrade();
    let saver = Saver::new(r.place, value, move |text| {
        if let Some(r) = weak.upgrade() {
            r.set_title(text.unwrap_or(&title));
        }
    });
    let weak = row.downgrade();
    *saver.show.borrow_mut() = Some(Box::new(move |v| {
        if let Some(r) = weak.upgrade() {
            r.set_text(v.text().unwrap_or(""));
        }
    }));
    row.connect_apply(move |r| saver.save(Value::Text(r.text().to_string())));
    row
}

fn font_row(r: Row, value: Value) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    dress(&row, &r);
    row.set_activatable(false);
    let pick = gtk4::FontDialogButton::new(Some(gtk4::FontDialog::new()));
    pick.set_valign(gtk4::Align::Center);
    pick.set_font_desc(&gtk4::pango::FontDescription::from_string(value.text().unwrap_or("Sans 10")));
    row.add_suffix(&pick);
    let saver = Saver::new(r.place, value, say_in(&row, &r.note));
    let weak = pick.downgrade();
    *saver.show.borrow_mut() = Some(Box::new(move |v| {
        if let (Some(p), Some(t)) = (weak.upgrade(), v.text()) {
            p.set_font_desc(&gtk4::pango::FontDescription::from_string(t));
        }
    }));
    pick.connect_font_desc_notify(move |p| {
        if let Some(d) = p.font_desc() {
            saver.save(Value::Text(d.to_str().to_string()));
        }
    });
    row
}

/// `#rrggbb` of a colour, and back. A colour written with its see-through part (`#rrggbbaa`) is shown too.
fn hex(c: &gtk4::gdk::RGBA) -> String {
    let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", part(c.red()), part(c.green()), part(c.blue()))
}

fn colour_row(r: Row, value: Value) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    dress(&row, &r);
    row.set_activatable(false);
    let read = |v: &Value| v.text().and_then(|t| gtk4::gdk::RGBA::parse(t).ok()).unwrap_or(gtk4::gdk::RGBA::BLACK);
    let pick = gtk4::ColorDialogButton::new(Some(gtk4::ColorDialog::builder().title(&r.title).with_alpha(false).build()));
    pick.set_valign(gtk4::Align::Center);
    pick.set_rgba(&read(&value));
    pick.update_property(&[gtk4::accessible::Property::Label(&r.title)]);
    row.add_suffix(&pick);
    let saver = Saver::new(r.place, value, say_in(&row, &r.note));
    let weak = pick.downgrade();
    *saver.show.borrow_mut() = Some(Box::new(move |v| {
        if let Some(p) = weak.upgrade() {
            p.set_rgba(&read(v));
        }
    }));
    pick.connect_rgba_notify(move |p| saver.save(Value::Text(hex(&p.rgba()))));
    row
}

/// "Work, My home" and the names in it.
fn names_of(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect()
}

fn names_row(r: Row, value: Value) -> adw::EntryRow {
    let row = adw::EntryRow::new();
    row.set_use_markup(false);
    let title = if r.note.is_empty() { r.title.clone() } else { format!("{} ({})", r.title, r.note) };
    row.set_title(&title);
    let shown = |v: &Value| if let Value::List(l) = v { l.join(", ") } else { String::new() };
    row.set_text(&shown(&value));
    row.set_show_apply_button(true);
    let weak = row.downgrade();
    let saver = Saver::new(r.place, value, move |text| {
        if let Some(r) = weak.upgrade() {
            r.set_title(text.unwrap_or(&title));
        }
    });
    let weak = row.downgrade();
    *saver.show.borrow_mut() = Some(Box::new(move |v| {
        if let Some(r) = weak.upgrade() {
            r.set_text(&shown(v));
        }
    }));
    row.connect_apply(move |r| saver.save(Value::List(names_of(&r.text()))));
    row
}

/// The name of the picture in a path or a `file://` address.
fn picture_name(value: &Value) -> String {
    let text = value.text().unwrap_or("");
    let path = if text.contains("://") { gtk4::gio::File::for_uri(text).path().unwrap_or_default() } else { text.into() };
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "The one it comes with".into())
}

fn picture_row(r: Row, value: Value, uri: bool) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    dress(&row, &r);
    row.set_subtitle(&picture_name(&value));
    let choose = gtk4::Button::with_label("Choose…");
    choose.set_valign(gtk4::Align::Center);
    row.add_suffix(&choose);
    row.set_activatable_widget(Some(&choose));
    // Zohara's own desktop plays a video as its wallpaper; the others take pictures only
    let videos = matches!(r.place, Place::Toml { key: "wallpaper", .. });
    let weak = row.downgrade();
    let saver = Saver::new(r.place, value, move |text| {
        if let (Some(r), Some(t)) = (weak.upgrade(), text) {
            r.set_subtitle(t);
        }
    });
    let weak = row.downgrade();
    choose.connect_clicked(move |b| {
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some(if videos { "Pictures and videos" } else { "Pictures" }));
        filter.add_mime_type("image/*");
        if videos {
            for kind in ["video/mp4", "video/webm", "video/x-matroska", "video/quicktime"] {
                filter.add_mime_type(kind);
            }
        }
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        let dialog = gtk4::FileDialog::builder().title("Choose a picture").filters(&filters).build();
        let window = b.root().and_downcast::<gtk4::Window>();
        let (saver, weak) = (saver.clone(), weak.clone());
        dialog.open(window.as_ref(), gtk4::gio::Cancellable::NONE, move |res| {
            let Some(file) = res.ok() else { return };
            let text = if uri { Some(file.uri().to_string()) } else { file.path().map(|p| p.to_string_lossy().to_string()) };
            let Some(value) = text.map(Value::Text) else { return };
            if let Some(r) = weak.upgrade() {
                r.set_subtitle(&picture_name(&value));
            }
            saver.save(value);
        });
    });
    row
}

/// A folder chosen with the file dialog; "Off" empties the setting again.
fn folder_row(r: Row, value: Value) -> adw::ActionRow {
    let shown = |v: &Value| v.text().filter(|t| !t.is_empty()).map_or_else(|| "Off".to_string(), str::to_string);
    let row = adw::ActionRow::new();
    dress(&row, &r);
    let note = r.note.clone();
    let say = move |row: &adw::ActionRow, folder: &str| {
        let parts = [note.as_str(), folder];
        row.set_subtitle(&parts.iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(" · "));
    };
    say(&row, &shown(&value));
    let off = gtk4::Button::with_label("Off");
    off.set_valign(gtk4::Align::Center);
    row.add_suffix(&off);
    let choose = gtk4::Button::with_label("Choose…");
    choose.set_valign(gtk4::Align::Center);
    row.add_suffix(&choose);
    row.set_activatable_widget(Some(&choose));
    let weak = row.downgrade();
    let (on_save, on_off, on_choose) = (say.clone(), say.clone(), say);
    let saver = Saver::new(r.place, value, move |text| {
        if let (Some(r), Some(t)) = (weak.upgrade(), text) {
            on_save(&r, t);
        }
    });
    let (weak, save) = (row.downgrade(), saver.clone());
    off.connect_clicked(move |_| {
        if let Some(r) = weak.upgrade() {
            on_off(&r, "Off");
        }
        save.save(Value::Text(String::new()));
    });
    let weak = row.downgrade();
    choose.connect_clicked(move |b| {
        let dialog = gtk4::FileDialog::builder().title("Choose a folder of pictures").build();
        let window = b.root().and_downcast::<gtk4::Window>();
        let (saver, weak, say) = (saver.clone(), weak.clone(), on_choose.clone());
        dialog.select_folder(window.as_ref(), gtk4::gio::Cancellable::NONE, move |res| {
            let Some(folder) = res.ok().and_then(|f| f.path()).map(|p| p.to_string_lossy().to_string()) else { return };
            if let Some(r) = weak.upgrade() {
                say(&r, &folder);
            }
            saver.save(Value::Text(folder));
        });
    });
    row
}

// ── Personalization ────────────────────────────────────────────────────────

/// Personalization of the desktop in use: its look, windows, panel and corners, and what stays the same everywhere.
pub fn personalization(desktop: Desktop, own: &[gtk4::Widget]) -> gtk4::Widget {
    let (scroll, root) = shell("Personalization");
    let here = adw::PreferencesGroup::new();
    let words = if desktop == Desktop::Zohara && updated_underneath() {
        "The desktop was updated and the old one still runs. Sign out and back in, or new choices do nothing"
    } else {
        "Everything on this page changes that desktop"
    };
    let row = text_row(&format!("You are using {}", desktop.title()), words);
    row.add_prefix(&gtk4::Image::from_icon_name("video-display-symbolic"));
    here.add(&row);
    for w in own {
        here.add(w);
    }
    root.append(&here);
    if desktop == Desktop::Zohara {
        return areas(desktop, scroll, &root);
    }
    root.append(&sections(desktop, "Personalization"));
    root.append(&sizes_group());
    if let Some(g) = own_settings_group(desktop) {
        root.append(&g);
    }
    scroll.upcast()
}

/// The stack of Personalization's pages: the list of areas and one page for each. "Find a setting" turns to the page its
/// row is on (`search.rs`).
pub const AREAS: &str = "area-stack";

/// An area of Personalization: its title (that of its section), its icon, what is in it, and what its drawing shows.
const AREA_LIST: [(&str, &str, &str, Option<Focus>); 11] = [
    ("Background", "preferences-desktop-wallpaper-symbolic", "Picture or video, colour and slideshow", Some(Focus::Desktop)),
    ("Look", "applications-graphics-symbolic", "Dark or light, accent colour, animations, shadows, pointer", Some(Focus::Window)),
    ("Bars", "view-continuous-symbolic", "Where the bars are and how large", Some(Focus::Bar)),
    (PARTS_TITLE, "view-grid-symbolic", "What stands on each bar", Some(Focus::Bar)),
    ("Taskbar and clock", "preferences-system-time-symbolic", "Buttons, names and icons, clock, tray", Some(Focus::Bar)),
    ("Start menu", "view-app-grid-symbolic", "Size, programs, search and quicklinks", Some(Focus::Menu)),
    ("Window frames", "window-symbolic", "Title bar, buttons and border", Some(Focus::Window)),
    ("Windows", "view-dual-symbolic", "Focus, snapping, switching between windows", Some(Focus::Window)),
    ("Desktops", "view-paged-symbolic", "How many, the cube and the overview", Some(Focus::Desktop)),
    ("Corners of the screen", "view-restore-symbolic", "What a corner does", Some(Focus::Desktop)),
    ("Icons and fonts", "font-x-generic-symbolic", "Icon set and fonts", None),
];

/// Zohara's Personalization: a button for each area, each with a page of its own. `top` is what stands above the buttons.
fn areas(desktop: Desktop, scroll: gtk4::ScrolledWindow, top: &gtk4::Box) -> gtk4::Widget {
    let stack = gtk4::Stack::new();
    stack.add_css_class(AREAS);
    stack.set_vhomogeneous(false);
    stack.set_transition_type(gtk4::StackTransitionType::SlideLeftRight);
    // the list stays where the page's column was
    let list = adw::PreferencesGroup::new();
    top.append(&list);
    stack.add_named(&scroll, Some("areas"));

    let holder = sections(desktop, "Personalization");
    let parts = native::zohara::shell_text().map(|text| bar_parts(&text));
    for (title, icon, note, focus) in AREA_LIST {
        let (page, column) = shell(title);
        let back = gtk4::Button::with_label("‹  Personalization");
        back.add_css_class("flat");
        back.set_halign(gtk4::Align::Start);
        let weak = stack.downgrade();
        back.connect_clicked(move |_| {
            if let Some(stack) = weak.upgrade() {
                stack.set_visible_child_name("areas");
            }
        });
        column.prepend(&back);
        if let Some(focus) = focus {
            column.append(&super::preview::widget(focus));
        }
        if title == PARTS_TITLE {
            match &parts {
                Some(parts) => column.append(parts),
                None => column.append(&sizes_group()),
            }
        }
        if title == "Background" && desktop == Desktop::Zohara {
            if let Some(pictures) = super::wallpaper_gallery::gallery(|folder| {
                let place = Place::Toml { table: "appearance", key: "wallpaper", default: "".into(), new: false };
                let value = Value::Text(folder.to_string_lossy().to_string());
                in_background(move || native::save(&place, &value), |_| {});
            }) {
                column.append(&pictures);
            }
        }
        stack.add_named(&page, Some(title));

        let row = adw::ActionRow::new();
        row.set_title(title);
        row.set_subtitle(note);
        row.add_prefix(&gtk4::Image::from_icon_name(icon));
        row.add_suffix(&gtk4::Image::from_icon_name("go-next-symbolic"));
        row.set_activatable(true);
        let weak = stack.downgrade();
        row.connect_activated(move |_| {
            if let Some(stack) = weak.upgrade() {
                stack.set_visible_child_name(title);
            }
        });
        list.add(&row);
    }
    // the sections fill in a moment later: each goes to its page as it comes
    let weak = stack.downgrade();
    glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
        let Some(stack) = weak.upgrade() else { return glib::ControlFlow::Break };
        if holder.first_child().is_none() {
            return glib::ControlFlow::Continue;
        }
        while let Some(child) = holder.first_child() {
            holder.remove(&child);
            let title = child.downcast_ref::<adw::PreferencesGroup>().map(|g| g.title().to_string()).unwrap_or_default();
            // a section with no page of its own stays under the list
            let target = AREA_LIST.iter().find(|a| glib::markup_escape_text(a.0) == title.as_str());
            let column = target
                .and_then(|a| stack.child_by_name(a.0))
                .and_then(|page| page.downcast::<gtk4::ScrolledWindow>().ok())
                .and_then(|page| page.child())
                .and_then(|view| view.first_child().or(Some(view)))
                .and_then(|w| w.downcast::<gtk4::Box>().ok());
            match (column, stack.child_by_name("areas")) {
                (Some(column), _) => column.append(&child),
                (None, Some(_)) => {
                    if let Some(list_parent) = stack.child_by_name("areas").and_then(|p| p.downcast::<gtk4::ScrolledWindow>().ok()).and_then(|p| p.child()).and_then(|v| v.first_child()).and_then(|w| w.downcast::<gtk4::Box>().ok()) {
                        list_parent.append(&child);
                    }
                }
                _ => {}
            }
        }
        glib::ControlFlow::Break
    });
    stack.upcast()
}

const PARTS_TITLE: &str = "Parts of the bars";

/// What a bar can have on it, as people call it. Only the parts that do something today.
const PARTS: [(&str, &str); 24] = [
    ("launcher-button", "Start button"),
    ("task-view", "Window overview"),
    ("workspaces", "Desktops"),
    ("tasks", "Windows"),
    ("spacer", "Empty room"),
    ("separator", "Line"),
    ("tray", "Tray"),
    ("quick-settings", "Quick settings"),
    ("volume", "Volume"),
    ("network", "Network"),
    ("battery", "Battery"),
    ("notifications", "Notifications"),
    ("drives", "Drives"),
    ("keyboard-layout", "Keyboard layout"),
    ("clock", "Clock"),
    ("calendar", "Date"),
    ("search", "Search button"),
    ("window-title", "Title of the window"),
    ("media", "What is playing"),
    ("system-monitor", "Processor and memory"),
    ("show-desktop", "Show the desktop"),
    ("screen-share", "Sign of a shared screen"),
    ("recording", "Sign of a recording"),
    ("island", "Island"),
];

fn part_name(kind: &str) -> &str {
    PARTS.iter().find(|(k, _)| *k == kind).map_or(kind, |(_, n)| n)
}

/// The parts of each bar in their order, with buttons to move, remove and add them.
fn bar_parts(text: &str) -> gtk4::Box {
    let holder = gtk4::Box::new(gtk4::Orientation::Vertical, 24);
    fill_parts(&holder, text, None);
    holder
}

fn fill_parts(holder: &gtk4::Box, text: &str, trouble: Option<&str>) {
    use native::toml_file::{bars, change_parts, PartChange};
    while let Some(w) = holder.first_child() {
        holder.remove(&w);
    }
    let all = bars(text);
    let many = all.len() > 1;
    for (at, (id, parts)) in all.into_iter().enumerate() {
        let group = adw::PreferencesGroup::new();
        group.set_title(&if many { glib::markup_escape_text(&format!("{PARTS_TITLE}: {id}")).to_string() } else { PARTS_TITLE.to_string() });
        let note = "From the start of the bar to its end. The sign of a shared screen or a recording is always put on a bar";
        group.set_description(Some(&glib::markup_escape_text(trouble.unwrap_or(note))));
        let parts = Rc::new(parts);
        let act: Rc<dyn Fn(PartChange)> = {
            let (holder, parts) = (holder.downgrade(), parts.clone());
            Rc::new(move |what| {
                let (holder, parts) = (holder.clone(), parts.clone());
                let before = parts.to_vec();
                in_background(
                    move || {
                        let done = native::zohara::change_shell(|t| change_parts(t, at, &before, &what));
                        (done, native::zohara::shell_text())
                    },
                    move |(done, now)| {
                        if let (Some(holder), Some(now)) = (holder.upgrade(), now) {
                            let why = done.err().map(|e| format!("Couldn't change it. {e}"));
                            fill_parts(&holder, &now, why.as_deref());
                        }
                    },
                );
            })
        };
        for (i, kind) in parts.iter().enumerate() {
            let name = part_name(kind).to_string();
            let row = text_row(&name, "");
            let mut button = |icon: &str, tip: String, able: bool, what: PartChange| {
                let b = gtk4::Button::from_icon_name(icon);
                b.set_valign(gtk4::Align::Center);
                b.add_css_class("flat");
                b.set_tooltip_text(Some(&tip));
                b.update_property(&[gtk4::accessible::Property::Label(&tip)]);
                b.set_sensitive(able);
                let act = act.clone();
                b.connect_clicked(move |_| act(what.clone()));
                row.add_suffix(&b);
            };
            button("go-up-symbolic", format!("Move {name} towards the start"), i > 0, PartChange::Swap(i, i.saturating_sub(1)));
            button("go-down-symbolic", format!("Move {name} towards the end"), i + 1 < parts.len(), PartChange::Swap(i, i + 1));
            button("list-remove-symbolic", format!("Take {name} off the bar"), true, PartChange::Remove(i));
            group.add(&row);
        }
        let add = adw::ComboRow::new();
        add.set_use_markup(false);
        add.set_title("Add a part");
        add.set_subtitle("At the end of the bar");
        // room and lines may come many times, the rest once
        let left: Vec<(&'static str, &'static str)> =
            PARTS.iter().filter(|(k, _)| matches!(*k, "spacer" | "separator") || !parts.iter().any(|p| p == k)).copied().collect();
        let names: Vec<&str> = std::iter::once("Choose…").chain(left.iter().map(|(_, n)| *n)).collect();
        add.set_model(Some(&gtk4::StringList::new(&names)));
        add.connect_selected_notify(move |r| {
            if let Some((kind, _)) = (r.selected() as usize).checked_sub(1).and_then(|i| left.get(i)) {
                act(PartChange::Add(kind));
            }
        });
        group.add(&add);
        holder.append(&group);
    }
}

/// Zohara's bars and look are in a file that its own window makes the first time.
fn sizes_group() -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    g.set_title("Bars");
    let row = text_row("Desktop sizes", "The bars, dark or light and the pointer size show here once a size was chosen in this window");
    let open = gtk4::Button::with_label("Open");
    open.set_valign(gtk4::Align::Center);
    let weak = row.downgrade();
    open.connect_clicked(move |_| run(&["zohara-shell", "--settings"], weak.clone()));
    row.add_suffix(&open);
    g.add(&row);
    g
}

fn run(command: &[&str], row: glib::WeakRef<adw::ActionRow>) {
    let result = std::process::Command::new(command[0]).args(&command[1..]).spawn();
    match result {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => {
            if let Some(r) = row.upgrade() {
                r.set_subtitle(&format!("It could not be opened ({e})"));
            }
        }
    }
}

/// Cinnamon and Xfce: whether this app stands in for their settings programs, and the parts only theirs have.
fn own_settings_group(desktop: Desktop) -> Option<adw::PreferencesGroup> {
    if !matches!(desktop, Desktop::Cinnamon | Desktop::Xfce) {
        return None;
    }
    let g = adw::PreferencesGroup::new();
    g.set_title(&format!("{} itself", desktop.title()));
    if settings_apps::installed() {
        let on = adw::SwitchRow::new();
        on.set_title(&format!("Use this app for {}'s settings", desktop.title()));
        let note = "Its own settings program is hidden and opens this app. Nothing is removed. The menu follows at the next sign-in";
        on.set_subtitle(note);
        on.set_subtitle_lines(0);
        on.set_active(!settings_apps::keeps_own());
        on.connect_active_notify(move |r| match settings_apps::keep_own(!r.is_active()) {
            Ok(()) => r.set_subtitle(note),
            Err(e) => r.set_subtitle(&format!("Couldn't change it. {e}")),
        });
        g.add(&on);
    }
    for (title, note, command) in settings_apps::only_theirs(desktop) {
        if !Path::new(command[0]).exists() {
            continue;
        }
        let row = text_row(title, note);
        let open = gtk4::Button::with_label("Open");
        open.set_valign(gtk4::Align::Center);
        let weak = row.downgrade();
        open.connect_clicked(move |_| run(command, weak.clone()));
        row.add_suffix(&open);
        g.add(&row);
    }
    Some(g)
}

// ── Shortcuts ──────────────────────────────────────────────────────────────

/// The keyboard shortcuts of the desktop in use, with a button to choose other keys for each.
pub fn open_shortcuts(parent: &gtk4::Widget, desktop: Desktop) {
    use native::keys;
    let win = adw::Window::builder().default_width(640).default_height(680).title("Keyboard shortcuts").modal(true).build();
    if let Some(p) = parent.root().and_downcast::<gtk4::Window>() {
        win.set_transient_for(Some(&p));
    }
    let list = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
    list.set_margin_top(24);
    list.set_margin_bottom(24);
    list.set_margin_start(24);
    list.set_margin_end(24);
    let scroll = gtk4::ScrolledWindow::builder().hscrollbar_policy(gtk4::PolicyType::Never).vexpand(true).child(&list).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroll));
    win.set_content(Some(&view));
    win.present();

    let actions = Rc::new(keys::actions(desktop));
    let asked = keys::actions(desktop);
    let win2 = win.clone();
    in_background(
        move || keys::load(&asked),
        move |now| {
            let mut groups: Vec<(&str, adw::PreferencesGroup)> = Vec::new();
            for (action, keys_now) in actions.iter().zip(now) {
                // not in this version of the desktop
                let Some(keys_now) = keys_now else { continue };
                if groups.last().map_or(true, |(name, _)| *name != action.group) {
                    let g = adw::PreferencesGroup::new();
                    g.set_title(action.group);
                    list.append(&g);
                    groups.push((action.group, g));
                }
                let shown = |k: &[String]| if k.is_empty() { "No keys".to_string() } else { k.join("   or   ") };
                let row = text_row(action.title, &shown(&keys_now));
                let reset = gtk4::Button::from_icon_name("edit-undo-symbolic");
                reset.set_tooltip_text(Some("Back to the usual keys"));
                let change = gtk4::Button::with_label("Change");
                for b in [&reset, &change] {
                    b.set_valign(gtk4::Align::Center);
                    row.add_suffix(b);
                }
                reset.add_css_class("flat");
                let store: Rc<dyn Fn(Option<keys::Chord>)> = {
                    let (row, action, actions) = (row.clone(), action.clone(), actions.clone());
                    Rc::new(move |chord| {
                        let (all, one, row) = (actions.to_vec(), action.clone(), row.clone());
                        in_background(
                            move || {
                                let done = keys::save(&all, &one, chord.as_ref());
                                (done, keys::load(std::slice::from_ref(&one)).pop().flatten())
                            },
                            move |(done, now)| {
                                let now = now.unwrap_or_default();
                                row.set_subtitle(&match done {
                                    Ok(()) => shown(&now),
                                    Err(e) => format!("{}. Couldn't change it: {e}", shown(&now)),
                                });
                            },
                        );
                    })
                };
                {
                    let store = store.clone();
                    reset.connect_clicked(move |_| store(None));
                }
                let (win, title) = (win2.clone(), action.title);
                change.connect_clicked(move |_| {
                    let store = store.clone();
                    ask_keys(&win, title, move |c| store(Some(c)));
                });
                if let Some((_, g)) = groups.last() {
                    g.add(&row);
                }
            }
            if groups.is_empty() {
                list.append(&adw::StatusPage::builder().icon_name("dialog-information-symbolic").title("The shortcuts could not be read").build());
            }
        },
    );
}

/// The keys pressed, as the desktops name them: the key itself (`l`, not `L`) with what was held.
fn chord_of(key: gtk4::gdk::Key, state: gtk4::gdk::ModifierType) -> Option<native::keys::Chord> {
    use gtk4::gdk::ModifierType as M;
    let name = key.to_lower().name()?.to_string();
    if ["Shift_", "Control_", "Alt_", "Super_", "Meta_", "Hyper_", "ISO_Level", "Caps_Lock", "Num_Lock"].iter().any(|m| name.starts_with(m)) {
        return None;
    }
    Some(native::keys::Chord {
        ctrl: state.contains(M::CONTROL_MASK),
        alt: state.contains(M::ALT_MASK),
        shift: state.contains(M::SHIFT_MASK),
        logo: state.contains(M::SUPER_MASK) || state.contains(M::META_MASK),
        key: if name == "ISO_Left_Tab" { "Tab".into() } else { name },
    })
}

fn ask_keys(parent: &adw::Window, title: &str, done: impl Fn(native::keys::Chord) + 'static) {
    let win = adw::Window::builder().modal(true).transient_for(parent).default_width(420).resizable(false).title("Set shortcut").build();
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    body.set_margin_top(28);
    body.set_margin_bottom(28);
    body.set_margin_start(24);
    body.set_margin_end(24);
    let ask = gtk4::Label::builder().label(format!("Press the new shortcut for “{title}”")).wrap(true).build();
    ask.add_css_class("heading");
    body.append(&ask);
    let esc = gtk4::Label::new(Some("Esc to cancel"));
    esc.add_css_class("dim-label");
    body.append(&esc);
    win.set_content(Some(&body));
    // or the desktop would act on a shortcut that is in use now, and it would not get here
    win.connect_map(|w| {
        if let Some(top) = w.surface().and_downcast::<gtk4::gdk::Toplevel>() {
            top.inhibit_system_shortcuts(None::<&gtk4::gdk::Event>);
        }
    });
    let keys = gtk4::EventControllerKey::new();
    {
        let win = win.clone();
        keys.connect_key_pressed(move |_, key, _, state| {
            if let Some(chord) = chord_of(key, state) {
                if chord.key != "Escape" || chord.ctrl || chord.alt || chord.logo || chord.shift {
                    done(chord);
                }
                win.close();
            }
            glib::Propagation::Stop
        });
    }
    win.add_controller(keys);
    win.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_the_type_the_desktop_has() {
        assert_eq!(stored(10.0, 60.0, &Value::Int(0)), Value::Int(600));
        assert_eq!(stored(0.30000000000000004, 1.0, &Value::Float(0.0)), Value::Float(0.3));
        assert_eq!(plain(&Value::Float(1.25)), "1.25");
        assert_eq!(plain(&Value::from("")), "Not set");
    }

    #[test]
    fn colours_and_names_are_written_as_the_desktop_reads_them() {
        assert_eq!(hex(&gtk4::gdk::RGBA::parse("#1A2b3c").unwrap()), "#1a2b3c");
        assert_eq!(hex(&gtk4::gdk::RGBA::parse("#ff000080").unwrap()), "#ff0000");
        assert_eq!(names_of(" Work, My home,, "), ["Work", "My home"]);
        assert!(names_of("  ").is_empty());
    }

    #[test]
    fn a_picture_is_called_by_its_name() {
        assert_eq!(picture_name(&"/home/me/Pictures/sea.jpg".into()), "sea.jpg");
        assert_eq!(picture_name(&"file:///home/me/My%20Pictures/the%20sea.jpg".into()), "the sea.jpg");
        assert_eq!(picture_name(&"".into()), "The one it comes with");
    }

    #[test]
    fn keys_are_named_without_what_is_held() {
        use gtk4::gdk::{Key, ModifierType as M};
        assert_eq!(chord_of(Key::L, M::SUPER_MASK | M::SHIFT_MASK).unwrap().to_plus(), "Super+Shift+l");
        assert_eq!(chord_of(Key::ISO_Left_Tab, M::ALT_MASK | M::SHIFT_MASK).unwrap().to_gtk(), "<Alt><Shift>Tab");
        assert_eq!(chord_of(Key::Super_L, M::empty()), None);
    }
}

/// Whether a program of the Zohara desktop that is running was replaced by an update since it started.
fn updated_underneath() -> bool {
    std::fs::read_dir("/proc").is_ok_and(|all| {
        all.flatten().any(|p| std::fs::read_link(p.path().join("exe")).is_ok_and(|exe| replaced(&exe.to_string_lossy())))
    })
}

/// What `/proc/<pid>/exe` says of a program of ours whose file is gone.
fn replaced(exe: &str) -> bool {
    ["/usr/bin/zohara-shell (deleted)", "/usr/bin/zohara-session (deleted)"].contains(&exe)
}

#[cfg(test)]
mod stale_tests {
    #[test]
    fn only_a_replaced_desktop_program_counts() {
        assert!(super::replaced("/usr/bin/zohara-shell (deleted)"));
        assert!(!super::replaced("/usr/bin/zohara-shell"));
        assert!(!super::replaced("/usr/bin/other (deleted)"));
    }
}
