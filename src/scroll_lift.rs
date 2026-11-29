//! While a page is being scrolled its scrollbar comes forward (wider, on a faint track), and it settles back a moment after
//! the scrolling stops. The look is in `data/win11.css` (`zo-scrolling`).

use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// How long the scrollbar stays forward after the last movement.
const REST: Duration = Duration::from_millis(700);
const CLASS: &str = "zo-scrolling";

/// Applies the effect to every scrolling area in `widget`.
pub fn attach(widget: &gtk4::Widget) {
    if let Some(sw) = widget.downcast_ref::<gtk4::ScrolledWindow>() {
        watch(sw);
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        attach(&c);
        child = c.next_sibling();
    }
}

fn watch(sw: &gtk4::ScrolledWindow) {
    let bar = sw.vscrollbar().downgrade();
    let settle: Rc<RefCell<Option<gtk4::glib::SourceId>>> = Rc::default();
    sw.vadjustment().connect_value_changed(move |_| {
        let Some(b) = bar.upgrade() else { return };
        b.add_css_class(CLASS);
        if let Some(id) = settle.borrow_mut().take() {
            id.remove();
        }
        let (bar, done) = (bar.clone(), settle.clone());
        let id = gtk4::glib::timeout_add_local_once(REST, move || {
            // forgotten first: a finished timer must never be removed again
            done.borrow_mut().take();
            if let Some(b) = bar.upgrade() {
                b.remove_css_class(CLASS);
            }
        });
        *settle.borrow_mut() = Some(id);
    });
}
