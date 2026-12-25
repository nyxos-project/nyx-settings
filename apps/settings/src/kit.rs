//! The Settings mockup's components (docs/ux-mockups), built from the shared widgets
//! and styled by style/kit.css: cards to choose one of a few, action tiles, device and
//! sign-in cards, and what goes on a preview's stage.
// The whole kit is here for the pages moving to it; not every piece has a page yet.
#![allow(dead_code)]

use crate::widgets::{hbox, label, vbox};
use gtk::prelude::*;
use std::rc::Rc;

/// One choice among a few: its icon, name and a line about it.
pub struct Choice<'a> {
    pub id: &'a str,
    pub icon: &'a str,
    pub name: &'a str,
    pub about: &'a str,
}

/// Cards in a grid of `columns`, exactly one chosen (the accent rim); `on_change` gets
/// the id picked. Returns the grid and the cards by id, to change the choice later.
pub fn choice_cards(
    columns: u32,
    choices: &[Choice],
    current: &str,
    on_change: impl Fn(&str) + 'static,
) -> (gtk::Grid, Vec<(String, gtk::ToggleButton)>) {
    let grid = gtk::Grid::new();
    grid.add_css_class("choice-grid");
    grid.set_column_homogeneous(true);
    grid.set_row_homogeneous(true);
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    let on_change = Rc::new(on_change);
    let mut cards: Vec<(String, gtk::ToggleButton)> = Vec::new();
    for (i, c) in choices.iter().enumerate() {
        let b = gtk::ToggleButton::new();
        b.add_css_class("choice-card");
        let col = vbox(2);
        if !c.icon.is_empty() {
            let icon = gtk::Image::from_icon_name(c.icon);
            icon.add_css_class("choice-icon");
            icon.set_halign(gtk::Align::Start);
            col.append(&icon);
        }
        col.append(&label(c.name, "choice-name"));
        if !c.about.is_empty() {
            let a = label(c.about, "choice-about");
            a.set_ellipsize(gtk::pango::EllipsizeMode::End);
            a.set_max_width_chars(1);
            col.append(&a);
        }
        b.set_child(Some(&col));
        b.set_tooltip_text(Some(&if c.about.is_empty() { c.name.to_string() } else { format!("{}: {}", c.name, c.about) }));
        if let Some((_, first)) = cards.first() {
            b.set_group(Some(first));
        }
        b.set_active(c.id == current);
        let (id, cb) = (c.id.to_string(), on_change.clone());
        b.connect_toggled(move |b| {
            if b.is_active() {
                cb(&id);
            }
        });
        let columns = columns.max(1) as usize;
        grid.attach(&b, (i % columns) as i32, (i / columns) as i32, 1, 1);
        cards.push((c.id.to_string(), b));
    }
    (grid, cards)
}

/// An action as a tile: an icon over its name, red when `danger`. A dangerous one asks
/// for a second click ("Click again"), as [`widgets::confirm_button`] does.
pub fn action_tile(icon: &str, name: &str, danger: bool, act: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("action-tile");
    if danger {
        b.add_css_class("danger");
    }
    let col = vbox(0);
    let i = gtk::Image::from_icon_name(icon);
    i.set_halign(gtk::Align::Start);
    col.append(&i);
    let l = label(name, "action-name");
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    col.append(&l);
    b.set_child(Some(&col));
    let name = name.to_string();
    b.connect_clicked(move |b| {
        if !danger || b.has_css_class("armed") {
            b.remove_css_class("armed");
            l.set_text(&name);
            act();
            return;
        }
        b.add_css_class("armed");
        l.set_text("Click again");
        let (weak, l, name) = (b.downgrade(), l.clone(), name.clone());
        gtk::glib::timeout_add_seconds_local_once(4, move || {
            if let Some(b) = weak.upgrade() {
                b.remove_css_class("armed");
                l.set_text(&name);
            }
        });
    });
    b
}

/// Tiles side by side, as many as fit up to `columns` a line.
pub fn tile_row(columns: u32, tiles: &[gtk::Widget]) -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_column_homogeneous(true);
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    let columns = columns.max(1) as usize;
    for (i, t) in tiles.iter().enumerate() {
        grid.attach(t, (i % columns) as i32, (i / columns) as i32, 1, 1);
    }
    grid
}

/// A glyph on an Umbra tile in the accent: an icon, or a few letters ("BT").
pub fn glyph(icon_or_text: &str) -> gtk::Box {
    let g = hbox(0);
    g.add_css_class("umbra-glyph");
    g.set_valign(gtk::Align::Center);
    g.set_halign(gtk::Align::Center);
    let inner: gtk::Widget = if icon_or_text.ends_with("-symbolic") {
        gtk::Image::from_icon_name(icon_or_text).upcast()
    } else {
        label(icon_or_text, "glyph-text").upcast()
    };
    inner.set_hexpand(true);
    inner.set_halign(gtk::Align::Center);
    inner.set_valign(gtk::Align::Center);
    g.append(&inner);
    g
}

/// A device or account as a card: its glyph, name, what it is, a mark ("In use") and
/// whatever goes at the end (a button).
pub fn device_card(glyph_of: &str, name: &str, detail: &str, mark: &str, end: Option<&gtk::Widget>) -> gtk::Box {
    let card = hbox(12);
    card.add_css_class("device-card");
    let g = glyph(glyph_of);
    g.add_css_class("device-glyph");
    card.append(&g);
    let text = vbox(1);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&label(name, "device-name"));
    if !detail.is_empty() {
        let d = label(detail, "device-detail");
        d.set_ellipsize(gtk::pango::EllipsizeMode::End);
        d.set_max_width_chars(1);
        text.append(&d);
    }
    card.append(&text);
    if !mark.is_empty() {
        let m = label(mark, "device-mark");
        m.set_valign(gtk::Align::Center);
        card.append(&m);
    }
    if let Some(e) = end {
        e.set_valign(gtk::Align::Center);
        card.append(e);
    }
    card
}

/// A list of cards, 8 px apart.
pub fn card_list() -> gtk::Box {
    let l = vbox(8);
    l.add_css_class("device-list");
    l
}

/// A way to sign in as a card: its icon and name, how it stands, and its buttons;
/// `ready` gives it the accent rim, otherwise its icon dims.
pub fn auth_card(icon: &str, name: &str, detail: &str, ready: bool, actions: &[&gtk::Widget]) -> gtk::Box {
    let card = vbox(6);
    card.add_css_class("auth-card");
    card.add_css_class(if ready { "ready" } else { "missing" });
    let top = hbox(10);
    let i = hbox(0);
    i.add_css_class("auth-icon");
    i.set_hexpand(false);
    i.set_size_request(28, 28);
    let img = gtk::Image::from_icon_name(icon);
    img.set_hexpand(true);
    img.set_halign(gtk::Align::Center);
    i.append(&img);
    top.append(&i);
    let n = label(name, "auth-name");
    n.set_hexpand(true);
    n.set_valign(gtk::Align::Center);
    top.append(&n);
    card.append(&top);
    let d = label(detail, "auth-detail");
    d.set_wrap(true);
    card.append(&d);
    if !actions.is_empty() {
        let row = hbox(6);
        row.set_margin_top(4);
        for a in actions {
            row.append(*a);
        }
        card.append(&row);
    }
    card
}

/// A line under a group's title, saying more about it.
pub fn group_note(text: &str) -> gtk::Label {
    let l = label(text, "group-note");
    l.set_wrap(true);
    l
}

/// Flat buttons to the pages that hold related settings.
pub fn cross_links(links: &[(&str, &'static str)]) -> gtk::Box {
    let row = hbox(8);
    row.add_css_class("cross-links");
    for (name, page) in links {
        let b = crate::widgets::text_button(name);
        b.add_css_class("flat");
        let page = *page;
        b.connect_clicked(move |_| crate::window::navigate(page));
        row.append(&b);
    }
    row
}

/// A small pill: a value, a key ("Super+Enter"), or a state (`on` in the accent).
pub fn chip(text: &str, on: bool) -> gtk::Label {
    let c = label(text, "chip");
    c.set_valign(gtk::Align::Center);
    if on {
        c.add_css_class("on");
    }
    c
}

// ---------- On the preview's stage ----------

/// The one sentence a teaching preview says: what the page's settings do.
pub fn consequence(text: &str) -> gtk::Label {
    let l = label(text, "stage-consequence");
    l.set_wrap(true);
    l
}

/// A quieter line on the stage.
pub fn stage_line(text: &str) -> gtk::Label {
    let l = label(text, "stage-line");
    l.set_wrap(true);
    l
}

/// A translucent card of rows on the stage: each a name, a line, and what's at its end.
pub fn rich_card() -> gtk::Box {
    let c = vbox(0);
    c.add_css_class("rich-card");
    c.set_overflow(gtk::Overflow::Hidden);
    c
}

/// A row for [`rich_card`]. Returns the row and the label of its value (empty when
/// `end` is given instead).
pub fn rich_row(name: &str, detail: &str, value: &str, end: Option<&gtk::Widget>) -> (gtk::Box, gtk::Label) {
    let r = hbox(12);
    r.add_css_class("rich-row");
    let text = vbox(1);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let n = label(name, "rich-name");
    n.set_ellipsize(gtk::pango::EllipsizeMode::End);
    n.set_max_width_chars(1);
    text.append(&n);
    if !detail.is_empty() {
        let d = label(detail, "rich-detail");
        d.set_ellipsize(gtk::pango::EllipsizeMode::End);
        d.set_max_width_chars(1);
        text.append(&d);
    }
    r.append(&text);
    let v = label(value, "rich-detail");
    v.set_valign(gtk::Align::Center);
    v.set_visible(!value.is_empty());
    r.append(&v);
    if let Some(e) = end {
        e.set_valign(gtk::Align::Center);
        r.append(e);
    }
    (r, v)
}

/// Figures side by side on the stage: a big value over what it is. Returns the row and
/// the value labels, to update.
pub fn rich_metrics(metrics: &[(&str, &str)]) -> (gtk::Box, Vec<gtk::Label>) {
    let row = hbox(8);
    row.set_homogeneous(true);
    let mut values = Vec::new();
    for (value, what) in metrics {
        let m = vbox(2);
        m.add_css_class("rich-metric");
        let v = label(value, "metric-value");
        v.set_xalign(0.5);
        v.set_ellipsize(gtk::pango::EllipsizeMode::End);
        m.append(&v);
        let l = label(what, "metric-label");
        l.set_xalign(0.5);
        m.append(&l);
        row.append(&m);
        values.push(v);
    }
    (row, values)
}

/// The stage's centrepiece: a picture (or nothing), a big line and a small one under it.
pub fn rich_hero(picture: Option<&gtk::Widget>, big: &str, sub: &str) -> (gtk::Box, gtk::Label, gtk::Label) {
    let h = vbox(10);
    h.add_css_class("rich-hero");
    if let Some(p) = picture {
        p.set_halign(gtk::Align::Center);
        h.append(p);
    }
    let b = label(big, "hero-big");
    b.set_xalign(0.5);
    b.set_wrap(true);
    b.set_justify(gtk::Justification::Center);
    h.append(&b);
    let s = label(sub, "hero-sub");
    s.set_xalign(0.5);
    s.set_wrap(true);
    s.set_justify(gtk::Justification::Center);
    s.set_visible(!sub.is_empty());
    h.append(&s);
    (h, b, s)
}

/// Steps on a way somewhere: a dot in the section's colour, a name and where it goes.
pub fn route_steps(steps: &[(&str, &str)]) -> gtk::Box {
    let col = vbox(4);
    for (name, detail) in steps {
        let s = hbox(10);
        s.add_css_class("route-step");
        let colour = crate::widgets::current_colour();
        if !colour.is_empty() {
            s.add_css_class(&format!("section-{colour}"));
        }
        let dot = hbox(0);
        dot.add_css_class("route-dot");
        dot.set_valign(gtk::Align::Center);
        s.append(&dot);
        let n = label(name, "route-name");
        n.set_hexpand(true);
        s.append(&n);
        s.append(&label(detail, "route-detail"));
        col.append(&s);
    }
    col
}

/// A thin bar of how full something is (0 to 1); `set_value` changes it.
pub fn bar(fraction: f64) -> gtk::LevelBar {
    let b = gtk::LevelBar::for_interval(0.0, 1.0);
    b.add_css_class("kit-bar");
    for name in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
        b.remove_offset_value(Some(name));
    }
    b.set_value(fraction.clamp(0.0, 1.0));
    b.set_hexpand(true);
    b.set_valign(gtk::Align::Center);
    b
}

/// A card on the stage with a title and a note at the right (a chart's, say). Returns
/// the card and the note.
pub fn chart_card(title: &str, meta: &str) -> (gtk::Box, gtk::Label) {
    let c = vbox(8);
    c.add_css_class("chart-card");
    let head = hbox(8);
    let t = label(title, "chart-title");
    t.set_hexpand(true);
    head.append(&t);
    let m = label(meta, "chart-meta");
    m.set_xalign(1.0);
    head.append(&m);
    c.append(&head);
    (c, m)
}

/// The square in the accent that stands for this computer (or the system) in a hero.
pub fn logo_square(size: i32) -> gtk::Box {
    let l = hbox(0);
    l.add_css_class("hero-logo");
    l.set_size_request(size, size);
    l.set_valign(gtk::Align::Center);
    l
}
