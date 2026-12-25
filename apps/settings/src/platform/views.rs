//! A page's own views a level down: its section shows one instead of the page itself,
//! with Back at the top, and it survives the page being drawn again.

use crate::widgets::Page;
use crate::window;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static VIEWS: RefCell<HashMap<&'static str, &'static str>> = RefCell::default();
}

/// Show `view` in `section`, or (`None`) the page itself.
pub fn open(section: &'static str, view: Option<&'static str>) {
    VIEWS.with(|v| match view {
        Some(view) => v.borrow_mut().insert(section, view),
        None => v.borrow_mut().remove(section),
    });
    window::rebuild(section);
}

/// The view `section` shows, with Back put at the top of `page`.
pub fn current(section: &'static str, page: &Page) -> Option<&'static str> {
    let view = VIEWS.with(|v| v.borrow().get(section).copied())?;
    // Above the view's columns, so it lines up with them itself.
    let back = page.back_to(move || open(section, None));
    back.set_margin_start(14);
    back.set_margin_top(12);
    back.set_margin_bottom(0);
    Some(view)
}
