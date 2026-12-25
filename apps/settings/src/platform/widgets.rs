//! Small parts the system pages share: the mark on a system setting, rows' title lines,
//! and boxes that shrink.

use crate::widgets;
use gtk::prelude::*;
use std::cell::Cell;

/// The icon for system settings and snapshots: stacked layers (Adwaita has none, so it's written where GTK's icon lookup finds it).
pub fn layers_icon() -> &'static str {
    const NAME: &str = "nyx-layers-symbolic";
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M8 1l7 3.5L8 8 1 4.5zM1.6 7.1L8 10.3l6.4-3.2.6 1.3L8 11.9 1 8.4zM1.6 10.6L8 13.8l6.4-3.2.6 1.3L8 15.4 1 11.9z"/></svg>"##;
    thread_local! {
        static DONE: Cell<bool> = const { Cell::new(false) };
    }
    if !DONE.with(|d| d.replace(true))
        && let Some(display) = gtk::gdk::Display::default()
    {
        let dir = crate::paths::cache_dir().join("system-icons");
        let path = dir.join(format!("{NAME}.svg"));
        if std::fs::create_dir_all(&dir).is_ok() {
            if std::fs::read_to_string(&path).ok().as_deref() != Some(SVG) {
                let _ = std::fs::write(&path, SVG);
            }
            gtk::IconTheme::for_display(&display).add_search_path(&dir);
        }
    }
    NAME
}

/// Mark a row as a system setting, applied together: a small icon after its title
/// that says so when pointed at (the "System" tag, where every row on a page is one).
pub fn mark_system(row: &gtk::Box) {
    if let Some(line) = title_line(row) {
        let i = gtk::Image::from_icon_name(layers_icon());
        i.add_css_class("nx-sys");
        i.set_valign(gtk::Align::Center);
        i.set_tooltip_text(Some("A system setting: it needs your password"));
        line.append(&i);
    }
}

/// `w` as wide as it likes when there's room, but with no minimum width: a preview's
/// parts mustn't hold the window wider than the page's narrow layout needs, or the page
/// never gets narrow enough to put the preview above the controls.
pub(crate) fn shrinkable(w: &impl IsA<gtk::Widget>) -> Shrink {
    w.add_css_class("shrinks");
    let s: Shrink = gtk::glib::Object::new();
    s.set_overflow(gtk::Overflow::Hidden);
    w.set_parent(&s);
    s
}

/// `w` asking for no more than `max` pixels of width, though never less than it needs
/// (a drop-down whose longest choice would crowd its row's title).
pub(crate) fn capped(w: &impl IsA<gtk::Widget>, max: i32) -> Shrink {
    use gtk::subclass::prelude::ObjectSubclassIsExt;
    let s: Shrink = gtk::glib::Object::new();
    s.imp().cap.set(max);
    w.set_parent(&s);
    s
}

mod shrink {
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct Shrink {
        /// The most natural width it asks for, when set: then it keeps its child's minimum.
        pub cap: std::cell::Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Shrink {
        const NAME: &'static str = "NyxSettingsShrink";
        type Type = super::Shrink;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Shrink {
        fn dispose(&self) {
            while let Some(c) = self.obj().first_child() {
                c.unparent();
            }
        }
    }

    impl WidgetImpl for Shrink {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let Some(child) = self.obj().first_child() else { return (0, 0, -1, -1) };
            if orientation == gtk::Orientation::Horizontal {
                let (min, natural, _, _) = child.measure(orientation, for_size);
                let cap = self.cap.get();
                if cap > 0 {
                    return (min, natural.min(cap).max(min), -1, -1);
                }
                return (0, natural, -1, -1);
            }
            // Never ask the child about a width under its own minimum.
            let least = child.measure(gtk::Orientation::Horizontal, -1).0;
            let width = if for_size < 0 { -1 } else { for_size.max(least) };
            let (min, natural, _, _) = child.measure(orientation, width);
            (min, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(child) = self.obj().first_child() {
                let width = width.max(child.measure(gtk::Orientation::Horizontal, -1).0);
                let height = height.max(child.measure(gtk::Orientation::Vertical, width).0);
                child.allocate(width, height, baseline, None);
            }
        }
    }
}

gtk::glib::wrapper! {
    /// See [`shrinkable`].
    pub struct Shrink(ObjectSubclass<shrink::Shrink>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// The first widget under `w` with the CSS class `class`.
pub(crate) fn descendant(w: &impl IsA<gtk::Widget>, class: &str) -> Option<gtk::Widget> {
    let mut c = w.as_ref().first_child();
    while let Some(child) = c {
        if child.has_css_class(class) {
            return Some(child);
        }
        if let Some(found) = descendant(&child, class) {
            return Some(found);
        }
        c = child.next_sibling();
    }
    None
}

/// A row's title in a line of its own, so marks can sit beside it (a dot before it, the
/// system mark after it).
pub(crate) fn title_line(row: &gtk::Box) -> Option<gtk::Box> {
    let title = descendant(row, "settings-option-title")?;
    // A title squeezed by its row's control breaks between words, never inside one.
    if let Some(l) = title.downcast_ref::<gtk::Label>() {
        l.set_wrap_mode(gtk::pango::WrapMode::Word);
    }
    let parent = title.parent().and_downcast::<gtk::Box>()?;
    if parent.has_css_class("nx-title-line") {
        return Some(parent);
    }
    let line = widgets::hbox(6);
    line.add_css_class("nx-title-line");
    parent.insert_child_after(&line, Some(&title));
    parent.remove(&title);
    title.set_hexpand(false);
    line.append(&title);
    Some(line)
}
