//! The wheel scrolls the page. GTK gives it to the slider or number that happens to be under the pointer instead, so a scroll
//! through a long page changed settings on its way.

use std::{cell::Cell, rc::Rc};

use gtk4::prelude::*;

/// Takes the wheel away from every slider and number in the window, also from those that a page adds later: the one under the
/// pointer is looked for as the wheel turns, before it gets the turn.
pub fn scrolls_the_page(window: &impl IsA<gtk4::Widget>) {
    // a scroll does not say where it is, so the last place of the pointer is kept
    let at = Rc::new(Cell::new((-1.0, -1.0)));
    let pointer = gtk4::EventControllerMotion::new();
    pointer.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let (came, moved) = (at.clone(), at.clone());
    pointer.connect_enter(move |_, x, y| came.set((x, y)));
    pointer.connect_motion(move |_, x, y| moved.set((x, y)));
    window.add_controller(pointer);

    let wheel = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
    wheel.set_propagation_phase(gtk4::PropagationPhase::Capture);
    wheel.connect_scroll(move |wheel, _, _| {
        let (x, y) = at.get();
        let under = wheel.widget().and_then(|window| window.pick(x, y, gtk4::PickFlags::DEFAULT));
        for w in std::iter::successors(under, |w| w.parent()) {
            if w.is::<gtk4::Range>() || w.is::<gtk4::SpinButton>() {
                give_up_the_wheel(&w);
            }
        }
        gtk4::glib::Propagation::Proceed
    });
    window.add_controller(wheel);
}

fn give_up_the_wheel(w: &gtk4::Widget) {
    let all = w.observe_controllers();
    for c in (0..all.n_items()).filter_map(|i| all.item(i)).filter_map(|c| c.downcast::<gtk4::EventControllerScroll>().ok()) {
        c.set_propagation_phase(gtk4::PropagationPhase::None);
    }
}
