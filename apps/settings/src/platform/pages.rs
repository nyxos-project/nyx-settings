//! The system pages: services and groups, software, and the boot and sign-in screens.
//! Changes to the system are collected on the page and applied together, with one
//! password.

use super::pending::Pending;
use super::system::{self, Change, GROUPS, SERVICES, SystemSettings};
use super::views;
use crate::sections::services::Unit;
use crate::sketch::{self, R, Rgb};
use crate::widgets::{self, Page};
use crate::{cmd, window};
use gtk::cairo::{self, Context, ImageSurface};
use gtk::prelude::*;
use gtk::{gio, glib, pango};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

fn options(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

// ---------- Parts the system pages share ----------

/// A page's changes waiting for Apply, each kept under the words the bar shows for
/// it. `item` is what a change is about, so a second change to it replaces the first.
pub(super) struct Staged {
    pending: Rc<Pending>,
    keys: RefCell<HashMap<String, String>>,
}

impl Staged {
    pub(super) fn new(section: &'static str) -> Rc<Staged> {
        Rc::new(Staged { pending: Pending::new(section), keys: RefCell::default() })
    }

    pub(super) fn set(&self, item: &str, change: Option<(String, Change)>) {
        let old = self.keys.borrow_mut().remove(item);
        if let Some(old) = old {
            self.pending.set(&old, None);
        }
        if let Some((words, change)) = change {
            self.pending.set(&words, Some(change));
            self.keys.borrow_mut().insert(item.to_string(), words);
        }
    }

    pub(super) fn waiting(&self, item: &str) -> bool {
        self.keys.borrow().contains_key(item)
    }

    /// The bar, at the foot of the page's controls.
    pub(super) fn place(&self, page: &Page) {
        self.pending.place(page);
    }
}

pub(super) fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

/// A preview heading that's rebuilt with what it shows: the box, its title and line.
pub(super) fn preview_head(title: &str, line: &str, end: &[&gtk::Widget]) -> (gtk::Box, gtk::Label, gtk::Label) {
    let head = widgets::hbox(10);
    head.add_css_class("preview-head");
    let text = widgets::vbox(2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let t = widgets::label(title, "preview-title");
    t.set_wrap(true);
    text.append(&t);
    let l = widgets::label(line, "preview-line");
    l.set_wrap(true);
    l.set_visible(!line.is_empty());
    text.append(&l);
    head.append(&text);
    for w in end {
        w.set_valign(gtk::Align::Center);
        head.append(*w);
    }
    (head, t, l)
}

/// A small heading inside a preview, with something at its right.
pub(super) fn sub_head(title: &str, end: Option<&gtk::Widget>) -> gtk::Box {
    let h = widgets::hbox(8);
    h.add_css_class("nx2-sub-head");
    let l = widgets::label(title, "nx2-sub");
    l.set_hexpand(true);
    h.append(&l);
    if let Some(e) = end {
        e.set_valign(gtk::Align::Center);
        h.append(e);
    }
    h
}

/// A card of rows, for previews.
pub(super) fn card() -> gtk::Box {
    let c = widgets::vbox(0);
    c.add_css_class("settings-card");
    c.add_css_class("nx2-card");
    c.set_overflow(gtk::Overflow::Hidden);
    c
}

/// A row for a preview: like [`widgets::row`], but not offered to search, since a
/// preview's rows are drawn again whenever what it shows changes.
pub(super) fn plain_row(icon: Option<&str>, title: &str, desc: &str, end: Option<&gtk::Widget>) -> gtk::Box {
    let r = widgets::hbox(14);
    r.add_css_class("settings-option");
    r.add_css_class("card-row");
    if let Some(i) = icon {
        r.append(&widgets::tile(i));
        r.add_css_class("with-tile");
    }
    let text = widgets::vbox(2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let t = widgets::label(title, "settings-option-title");
    t.set_wrap(true);
    text.append(&t);
    if !desc.is_empty() {
        let d = widgets::label(desc, "settings-option-description");
        d.set_wrap(true);
        d.set_wrap_mode(pango::WrapMode::WordChar);
        text.append(&d);
    }
    r.append(&text);
    if let Some(e) = end {
        e.set_valign(gtk::Align::Center);
        r.append(e);
    }
    r
}

/// Small facts in columns: a dim name over its value.
pub(super) fn facts(pairs: &[(&str, String)], columns: usize) -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.add_css_class("preview-card");
    grid.add_css_class("nx2-facts");
    grid.set_column_homogeneous(true);
    grid.set_row_spacing(12);
    grid.set_column_spacing(16);
    for (i, (k, v)) in pairs.iter().enumerate() {
        let cell = widgets::vbox(2);
        cell.append(&widgets::label(k, "nx2-fact-key"));
        let value = widgets::label(v, "nx2-fact-value");
        value.set_wrap(true);
        cell.append(&value);
        grid.attach(&cell, (i % columns) as i32, (i / columns) as i32, 1, 1);
    }
    grid
}

/// A rounded word: "Changed", "Joins", "Running".
pub(super) fn pill(text: &str, kind: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("nx2-pill");
    if !kind.is_empty() {
        l.add_css_class(kind);
    }
    l.set_valign(gtk::Align::Center);
    l
}

/// A button that reads as a link.
pub(super) fn link(label: &str) -> gtk::Button {
    let b = widgets::text_button(label);
    b.add_css_class("nx2-link");
    b.set_valign(gtk::Align::Center);
    b
}

/// A coloured dot for a state: `ok`, `off` or `wait`.
pub(super) fn dot(kind: &str) -> gtk::Box {
    let d = widgets::hbox(0);
    d.add_css_class("nx2-dot");
    d.add_css_class(kind);
    d.set_valign(gtk::Align::Center);
    d
}

fn set_dot(d: &gtk::Box, kind: &str) {
    for k in ["ok", "off", "wait"] {
        d.remove_css_class(k);
    }
    d.add_css_class(kind);
}

/// A warning in a line: an icon and the words.
pub(super) fn warning(text: &str) -> gtk::Box {
    let b = widgets::hbox(6);
    b.add_css_class("nx2-warn");
    b.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    let l = widgets::label(text, "");
    l.set_wrap(true);
    b.append(&l);
    b
}

/// A row's description label, to change its words after it's made.
pub(crate) fn description_of(row: &gtk::Widget) -> Option<gtk::Label> {
    let mut c = row.first_child();
    while let Some(w) = c {
        if let Some(l) = w.downcast_ref::<gtk::Label>()
            && l.has_css_class("settings-option-description")
        {
            return Some(l.clone());
        }
        if let Some(l) = description_of(&w) {
            return Some(l);
        }
        c = w.next_sibling();
    }
    None
}

/// Text drawn in a picture: `align` 0 puts its start at `x`, 0.5 its middle, 1 its end.
#[allow(clippy::too_many_arguments)]
pub(super) fn text(cr: &Context, s: &str, x: f64, y: f64, size: f64, bold: bool, c: Rgb, alpha: f64, align: f64) -> f64 {
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        if bold { cairo::FontWeight::Bold } else { cairo::FontWeight::Normal },
    );
    cr.set_font_size(size);
    let Ok(e) = cr.text_extents(s) else { return 0.0 };
    sketch::set(cr, c, alpha);
    cr.move_to(x - e.x_advance() * align, y);
    let _ = cr.show_text(s);
    // Text leaves a current point, which the next arc would draw a line from.
    cr.new_path();
    e.x_advance()
}

/// The people with an account on this computer, signed-in one first:
/// (login, full name).
pub(super) fn people(s: &SystemSettings) -> Vec<(String, String)> {
    let me = std::env::var("USER").unwrap_or_default();
    let mut logins: Vec<String> = vec![me.clone()];
    for l in s.full_names.keys() {
        if !logins.contains(l) {
            logins.push(l.clone());
        }
    }
    logins.retain(|l| !l.is_empty());
    logins
        .into_iter()
        .map(|l| {
            let name = s
                .full_names
                .get(&l)
                .cloned()
                .filter(|n| !n.is_empty())
                .or_else(|| {
                    (l == me)
                        .then(|| glib::real_name().to_string_lossy().into_owned())
                        .filter(|n| !n.is_empty() && n != "Unknown")
                })
                .unwrap_or_else(|| l.clone());
            (l, name)
        })
        .collect()
}

pub(super) fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).flat_map(char::to_uppercase).collect()
}

/// A person's circle: their initials on a colour picked from their name.
pub(super) fn draw_avatar(cr: &Context, name: &str, cx: f64, cy: f64, r: f64) {
    const COLOURS: [Rgb; 6] =
        [(0.91, 0.42, 0.38), (0.36, 0.55, 0.93), (0.62, 0.45, 0.9), (0.3, 0.7, 0.5), (0.93, 0.62, 0.25), (0.84, 0.4, 0.68)];
    let seed = name.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    cr.arc(cx, cy, r, 0.0, TAU);
    sketch::set(cr, COLOURS[seed as usize % COLOURS.len()], 1.0);
    let _ = cr.fill();
    let s = initials(name);
    cr.select_font_face("sans-serif", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(r * 0.78);
    if let Ok(e) = cr.text_extents(&s) {
        sketch::set(cr, (1.0, 1.0, 1.0), 0.95);
        cr.move_to(cx - e.width() / 2.0 - e.x_bearing(), cy - e.height() / 2.0 - e.y_bearing());
        let _ = cr.show_text(&s);
    }
}

pub(super) fn avatar(name: &str, size: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(size);
    a.set_content_height(size);
    a.set_valign(gtk::Align::Center);
    let name = name.to_string();
    a.set_draw_func(move |_, cr, w, h| {
        let r = w.min(h) as f64 / 2.0;
        draw_avatar(cr, &name, w as f64 / 2.0, h as f64 / 2.0, r);
    });
    a
}

/// Space above a group without a title, which would otherwise sit right under the last.
pub(super) fn gap(g: &widgets::Group) {
    g.wrapper.add_css_class("nx2-gap");
}

/// A column for a preview's content.
pub(super) fn preview_column(pv: &widgets::Preview) -> gtk::Box {
    let column = widgets::vbox(14);
    column.set_hexpand(true);
    pv.add(&column);
    column
}

/// Put something in the foot line of a preview, at its right.
pub(super) fn foot_end(foot: &gtk::Label, w: &impl IsA<gtk::Widget>) {
    if let Some(line) = foot.parent().and_downcast::<gtk::Box>() {
        w.set_hexpand(false);
        line.append(w);
    }
}

/// The children of a box, in order.
fn children(b: &gtk::Box) -> Vec<gtk::Widget> {
    std::iter::successors(b.first_child(), |w| w.next_sibling()).collect()
}

// ---------- Services ----------

/// What the Services page says about a service.
struct Info {
    short: &'static str,
    icon: &'static str,
    line: &'static str,
    /// What turning it on brings: (icon, what, a line about it).
    adds: &'static [(&'static str, &'static str, &'static str)],
    /// The group that lets people use it.
    group: Option<&'static str>,
}

fn info(name: &str) -> Info {
    let (short, icon, line, adds, group): (_, _, _, &'static [(&str, &str, &str)], _) = match name {
        "bluetooth" => (
            "Bluetooth",
            "bluetooth-symbolic",
            "Connects headphones, keyboards, mice and phones without wires.",
            &[("bluetooth-symbolic", "The Bluetooth service", "BlueZ, so devices can pair with this computer")],
            None,
        ),
        "printing" => (
            "Printing",
            "printer-symbolic",
            "Prints to printers on your network or plugged in.",
            &[(
                "printer-symbolic",
                "The printing service",
                "CUPS, started when something prints; printers are on the Printers page",
            )],
            None,
        ),
        "ssh" => (
            "Remote login",
            "utilities-terminal-symbolic",
            "Sign in to this computer from another one, in a terminal.",
            &[
                ("utilities-terminal-symbolic", "The SSH server", "sshd, started with the computer"),
                ("security-high-symbolic", "A port in the firewall", "Port 22, so other computers can reach it"),
            ],
            None,
        ),
        "flatpak" => (
            "Flatpak apps",
            "system-software-install-symbolic",
            "Installs apps from Flathub, each in its own sandbox.",
            &[(
                "system-software-install-symbolic",
                "Flatpak",
                "Flathub's apps in Nyx Store, updated with Applications. Off removes the package; the apps stay",
            )],
            None,
        ),
        "docker" => (
            "Docker",
            "package-x-generic-symbolic",
            "Runs containers for development and self-hosted apps.",
            &[
                ("network-server-symbolic", "The Docker service", "dockerd and containerd, started when something uses them"),
                ("system-users-symbolic", "A docker group", "People in it run containers without a password"),
                (
                    "network-wired-symbolic",
                    "A network for containers",
                    "docker0, so containers reach each other and the internet",
                ),
            ],
            Some("docker"),
        ),
        "tailscale" => (
            "Tailscale",
            "network-vpn-symbolic",
            "Joins this computer to your private Tailscale network.",
            &[("network-vpn-symbolic", "The Tailscale service", "tailscaled; tailscale up signs this computer in")],
            None,
        ),
        "fwupd" => (
            "Firmware updates",
            "media-flash-symbolic",
            "Finds firmware updates for devices that support them.",
            &[("media-flash-symbolic", "The firmware service", "fwupd, with updates from LVFS on the Updates page")],
            None,
        ),
        "avahi" => (
            "Network discovery",
            "network-workgroup-symbolic",
            "Finds printers, shares and other computers on your network.",
            &[("network-workgroup-symbolic", "The discovery service", "Avahi, which finds things on your network by name")],
            None,
        ),
        "podman" => (
            "Podman",
            "package-x-generic-symbolic",
            "Runs containers, each person their own, without a group.",
            &[(
                "package-x-generic-symbolic",
                "Podman",
                "Containers that need no password and no administrator. Off removes the package; the containers stay",
            )],
            None,
        ),
        "incus" => (
            "Incus",
            "network-server-symbolic",
            "Runs system containers and virtual machines.",
            &[
                ("network-server-symbolic", "The Incus service", "incusd, started when something uses it"),
                ("system-users-symbolic", "An incus-admin group", "People in it manage containers and virtual machines"),
            ],
            Some("incus-admin"),
        ),
        "libvirtd" => (
            "Virtual machines",
            "computer-symbolic",
            "Runs whole other operating systems in windows.",
            &[
                ("network-server-symbolic", "The libvirt service", "libvirtd, started when something uses it"),
                ("system-users-symbolic", "A libvirt group", "People in it manage the system's virtual machines"),
            ],
            Some("libvirt"),
        ),
        "ollama" => (
            "Ollama",
            "applications-science-symbolic",
            "Runs AI models on this computer, without the internet.",
            &[(
                "applications-science-symbolic",
                "The Ollama service",
                "Serves models to apps on this computer, at localhost:11434",
            )],
            None,
        ),
        _ => ("", "emblem-system-symbolic", "", &[], None),
    };
    Info { short, icon, line, adds, group }
}

/// Groups whose members can do anything an administrator can.
fn as_admin(group: &str) -> bool {
    matches!(group, "docker" | "incus-admin")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    Default,
    On,
    Off,
}

impl Want {
    /// A service that's `on`, whose default is `default`.
    fn of(on: bool, default: bool) -> Want {
        match on {
            _ if on == default => Want::Default,
            true => Want::On,
            false => Want::Off,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Want::Default => "default",
            Want::On => "on",
            Want::Off => "off",
        }
    }

    fn from_id(id: &str) -> Want {
        match id {
            "on" => Want::On,
            "off" => Want::Off,
            _ => Want::Default,
        }
    }

    fn enabled(self, default: bool) -> bool {
        match self {
            Want::On => true,
            Want::Off => false,
            Want::Default => default,
        }
    }
}

struct Svc {
    name: &'static str,
    what: &'static str,
    info: Info,
    /// As it's set now.
    now: Want,
    on: bool,
    /// Whether Omarchy turns it on.
    default: bool,
    /// As it will be after Apply.
    want: Cell<Want>,
    line: gtk::Label,
    dot: gtk::Box,
}

impl Svc {
    /// Whether Apply would turn it on or off.
    fn changes(&self) -> bool {
        self.want.get().enabled(self.default) != self.on
    }

    /// The tile's line: on or off, whether that's Omarchy's default, or what Apply does.
    fn show_state(&self) {
        let want = self.want.get();
        let on = want.enabled(self.default);
        let main = if on { "On" } else { "Off" };
        let (tail, kind) = if self.changes() {
            (" after Apply", "wait")
        } else {
            (if self.now == Want::Default { " · default" } else { "" }, if on { "ok" } else { "off" })
        };
        self.line.set_markup(&format!("{main}<span alpha=\"60%\">{tail}</span>"));
        set_dot(&self.dot, kind);
    }
}

type MemberKey = (String, String);

/// The Services page while it's open.
struct Services {
    staged: Rc<Staged>,
    list: Vec<Svc>,
    people: Vec<(String, String)>,
    /// Who's in each group now, and who will be after Apply: (group, login) → member.
    members_now: BTreeMap<MemberKey, bool>,
    members: RefCell<BTreeMap<MemberKey, bool>>,
    /// Every switch showing a membership, with its "Joins" pill, to keep them alike.
    switches: RefCell<Vec<(MemberKey, glib::WeakRef<gtk::Switch>, glib::WeakRef<gtk::Label>)>>,
    detail: gtk::Box,
    foot: gtk::Label,
    picked: Cell<usize>,
}

/// systemctl's services.
fn units(user: bool) -> Vec<Unit> {
    crate::sections::services::list(user)
}

pub fn services(page: &Page) {
    // Every unit on this computer, a level down.
    if views::current("services", page).is_some() {
        return crate::sections::services::build(page);
    }
    let s = system::settings();
    let mine = units(true);
    let running_here = units(false);
    let people = people(&s);
    let mut members_now = BTreeMap::new();
    for (group, _) in GROUPS {
        let m = s.groups.get(*group);
        for (login, _) in &people {
            members_now.insert((group.to_string(), login.clone()), m.is_some_and(|m| m.contains(login)));
        }
    }

    let pv = page.split();
    let detail = preview_column(&pv);
    let foot = pv.foot("dialog-information-symbolic", "");

    let list = SERVICES
        .iter()
        .map(|m| {
            let (name, what, default) = (m.name, m.what, m.default);
            let info = info(name);
            let on = s.services.get(name).copied().unwrap_or(false);
            let now = Want::of(on, default);
            let line = widgets::label("", "nx2-svc-line");
            line.set_ellipsize(pango::EllipsizeMode::End);
            Svc { name, what, info, now, on, default, want: Cell::new(now), line, dot: dot("off") }
        })
        .collect();
    let c = Rc::new(Services {
        staged: Staged::new("services"),
        list,
        people,
        members: RefCell::new(members_now.clone()),
        members_now,
        switches: RefCell::default(),
        detail,
        foot,
        picked: Cell::new(0),
    });

    // The mockup's filter: which to show, and a search.
    let g = page.group("Filter");
    let shown: Rc<RefCell<(String, String)>> = Rc::new(RefCell::new(("all".into(), String::new())));
    let grid = gtk::FlowBox::new();
    let refilter = {
        let grid = grid.clone();
        move || grid.invalidate_filter()
    };
    let seg = {
        let (shown, refilter) = (shown.clone(), refilter.clone());
        widgets::segmented(
            &[
                ("all".to_string(), "All".to_string()),
                ("on".to_string(), "On".to_string()),
                ("off".to_string(), "Off".to_string()),
            ],
            "all",
            move |v| {
                shown.borrow_mut().0 = v;
                refilter();
            },
        )
    };
    g.add(&widgets::row("Show", "", Some(seg.upcast_ref())));
    let find = gtk::SearchEntry::new();
    find.set_placeholder_text(Some("Find a service"));
    {
        let (shown, refilter) = (shown.clone(), refilter.clone());
        find.connect_search_changed(move |e| {
            shown.borrow_mut().1 = e.text().to_lowercase();
            refilter();
        });
    }
    g.add(&widgets::row("Search", "", Some(find.upcast_ref())));
    widgets::keywords("filter search services on off");

    // The switchboard: a tile for each service, three to a line, which opens it in the
    // preview. Default is what Omarchy sets.
    let g = page.group("Services");
    grid.add_css_class("nx2-svc-grid");
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_homogeneous(true);
    grid.set_min_children_per_line(3);
    grid.set_max_children_per_line(3);
    grid.set_row_spacing(8);
    grid.set_column_spacing(8);
    let mut first: Option<gtk::ToggleButton> = None;
    for (i, svc) in c.list.iter().enumerate() {
        let b = gtk::ToggleButton::new();
        b.add_css_class("nx2-svc-tile");
        b.set_tooltip_text(Some(svc.what));
        let row = widgets::hbox(10);
        row.append(&widgets::tile(svc.info.icon));
        let text = widgets::vbox(1);
        text.set_valign(gtk::Align::Center);
        text.set_hexpand(true);
        let name = widgets::label(if svc.info.short.is_empty() { svc.what } else { svc.info.short }, "nx2-svc-name");
        name.set_ellipsize(pango::EllipsizeMode::End);
        text.append(&name);
        let state = widgets::hbox(6);
        state.append(&svc.dot);
        state.append(&svc.line);
        text.append(&state);
        row.append(&text);
        b.set_child(Some(&row));
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => first = Some(b.clone()),
        }
        let w = Rc::downgrade(&c);
        b.connect_toggled(move |b| {
            if b.is_active()
                && let Some(c) = w.upgrade()
            {
                show_service(&c, i);
            }
        });
        svc.show_state();
        grid.insert(&b, -1);
    }
    {
        let (c, shown) = (c.clone(), shown.clone());
        grid.set_filter_func(move |child| {
            let i = child.index() as usize;
            let Some(svc) = c.list.get(i) else { return true };
            let (which, q) = &*shown.borrow();
            let state = match which.as_str() {
                "on" => svc.on,
                "off" => !svc.on,
                _ => true,
            };
            let name = if svc.info.short.is_empty() { svc.what } else { svc.info.short };
            state && (q.is_empty() || name.to_lowercase().contains(q.as_str()) || svc.name.contains(q.as_str()))
        });
    }
    let holder = widgets::stacked_row("", "", grid.upcast_ref());
    holder.add_css_class("bare");
    let words: Vec<String> = SERVICES.iter().map(|m| format!("{} {}", m.name, m.what)).collect();
    widgets::keywords(&format!("system services default on off {}", words.join(" ")));
    g.add(&holder);
    if let Some(f) = &first {
        f.set_active(true);
    }

    // Your own services, the whole computer's, and the groups, each a level down.
    let g = page.group("");
    gap(&g);
    let running = |l: &[Unit]| l.iter().filter(|u| u.active == "active").count();
    let (r, v) = widgets::nav_row(
        Some("avatar-default-symbolic"),
        "Your services",
        "Run as you, from when you sign in",
        &format!("{} running", running(&mine)),
        your_services,
    );
    v.set_ellipsize(pango::EllipsizeMode::None);
    widgets::keywords("service daemon systemd unit start stop restart enable disable user");
    g.add(&r);
    let (r, _) = widgets::nav_row(
        Some("view-list-symbolic"),
        "Everything running on this computer",
        "Every service: what it does, its log, and starting or stopping it",
        &running(&running_here).to_string(),
        || {
            crate::sections::services::show_system();
            views::open("services", Some("all"))
        },
    );
    widgets::keywords(
        "running on this computer system units service daemon systemd start stop restart enable disable failed log journal boot",
    );
    g.add(&r);
    let w = Rc::downgrade(&c);
    let (r, _) = widgets::nav_row(
        Some("system-users-symbolic"),
        "Groups",
        "Who may use containers, virtual machines and devices",
        "",
        move || {
            if let Some(c) = w.upgrade() {
                groups_subpage(&c);
            }
        },
    );
    let names: Vec<&str> = GROUPS.iter().map(|(g, _)| *g).collect();
    widgets::keywords(&format!("groups members {}", names.join(" ")));
    g.add(&r);
    c.staged.place(page);
}

/// Your services, on a page of their own.
fn your_services() {
    widgets::subpage("Your services", 640, crate::sections::services::your_services);
}

/// Every group, and who's in it.
fn groups_subpage(c: &Rc<Services>) {
    let c = c.clone();
    widgets::subpage("Groups", 560, move |p| {
        p.banner(
            "Being in a group lets an account use containers, virtual machines or devices directly. People see a change the next time they sign in.",
            false,
        );
        for (group, what) in GROUPS {
            let g = p.group(group);
            g.note(what);
            for (login, name) in &c.people {
                let (sw, joins) = member_switch(&c, group, login, name);
                let end = widgets::hbox(8);
                end.append(&joins);
                end.append(&sw);
                let r = widgets::row(name, if name == login { "" } else { login }, Some(end.upcast_ref()));
                r.prepend(&avatar(name, 28));
                r.add_css_class("with-tile");
                g.add(&r);
            }
        }
    });
}

/// A switch for whether `login` is in `group`, kept alike with every other one for it.
fn member_switch(c: &Rc<Services>, group: &str, login: &str, name: &str) -> (gtk::Switch, gtk::Label) {
    let key = (group.to_string(), login.to_string());
    let on = c.members.borrow().get(&key).copied().unwrap_or(false);
    let was = c.members_now.get(&key).copied().unwrap_or(false);
    let sw = gtk::Switch::new();
    sw.set_active(on);
    let joins = pill(if on { "Joins" } else { "Leaves" }, "accent");
    joins.set_visible(on != was);
    {
        let mut list = c.switches.borrow_mut();
        list.retain(|(_, s, _)| s.upgrade().is_some());
        list.push((key.clone(), sw.downgrade(), joins.downgrade()));
    }
    let (w, name) = (Rc::downgrade(c), name.to_string());
    sw.connect_active_notify(move |s| {
        let Some(c) = w.upgrade() else { return };
        let on = s.is_active();
        if c.members.borrow().get(&key).copied() == Some(on) {
            return;
        }
        c.members.borrow_mut().insert(key.clone(), on);
        let (group, user) = &key;
        let words = format!("{name} {} {group}", if on { "joins" } else { "leaves" });
        c.staged.set(
            &format!("group-{group}-{user}"),
            (on != was).then(|| (words, Change::GroupMember { group: group.clone(), user: user.clone(), member: on })),
        );
        let alike: Vec<_> =
            c.switches.borrow().iter().filter(|(k, _, _)| *k == key).map(|(_, s, p)| (s.upgrade(), p.upgrade())).collect();
        for (s2, p2) in alike {
            if let Some(p2) = p2 {
                p2.set_text(if on { "Joins" } else { "Leaves" });
                p2.set_visible(on != was);
            }
            if let Some(s2) = s2 {
                s2.set_active(on);
            }
        }
    });
    (sw, joins)
}

/// Now, or after Apply: a caption, a dot and a word, and a line under them.
fn state_block(caption: &str, word: &str, kind: &str, line: &str) -> gtk::Box {
    let b = widgets::vbox(3);
    b.set_hexpand(true);
    b.append(&widgets::label(&caption.to_uppercase(), "nx2-caps"));
    let w = widgets::hbox(8);
    w.append(&dot(kind));
    w.append(&widgets::label(word, "nx2-big"));
    b.append(&w);
    let l = widgets::label(line, "nx2-dim");
    l.set_wrap(true);
    b.append(&l);
    b
}

/// The preview of service `i`: Default, On or Off, what it is now and after Apply,
/// what it adds, and who may use it.
fn show_service(c: &Rc<Services>, i: usize) {
    c.picked.set(i);
    let svc = &c.list[i];
    clear(&c.detail);
    let w = Rc::downgrade(c);
    let seg =
        widgets::segmented(&options(&[("default", "Default"), ("on", "On"), ("off", "Off")]), svc.want.get().id(), move |v| {
            if let Some(c) = w.upgrade() {
                choose_service(&c, i, Want::from_id(&v));
            }
        });
    let (head, _, _) = preview_head(svc.what, svc.info.line, &[seg.upcast_ref()]);
    c.detail.append(&head);

    let flip = widgets::hbox(14);
    flip.add_css_class("preview-card");
    flip.add_css_class("nx2-svc-flip");
    let (w1, k1) = if svc.on { ("On", "ok") } else { ("Off", "off") };
    flip.append(&state_block(
        "Now",
        w1,
        k1,
        if svc.now == Want::Default { "Omarchy's default" } else { "Changed from the default" },
    ));
    let arrow = widgets::hbox(0);
    arrow.add_css_class("nx2-svc-arrow");
    arrow.set_valign(gtk::Align::Center);
    arrow.append(&gtk::Image::from_icon_name("go-next-symbolic"));
    flip.append(&arrow);
    let after = if !svc.changes() {
        let b = state_block("After you apply", w1, k1, "Nothing waiting");
        b.add_css_class("nx2-faded");
        b
    } else if svc.on {
        state_block("After you apply", "Off", "off", "Doesn't start")
    } else {
        state_block("After you apply", "On", "ok", "There whenever the computer is on")
    };
    flip.append(&after);
    c.detail.append(&flip);

    if !svc.info.adds.is_empty() {
        c.detail.append(&sub_head("Turning it on adds", None));
        let list = card();
        for (icon, t, d) in svc.info.adds {
            list.append(&plain_row(Some(icon), t, d, None));
        }
        c.detail.append(&list);
    }
    if let Some(group) = svc.info.group {
        let warn = as_admin(group).then(|| warning(&format!("Being in {group} is as good as being an administrator")));
        c.detail.append(&sub_head("Who can use it", warn.as_ref().map(|w| w.upcast_ref())));
        let list = card();
        for (login, name) in &c.people {
            let (sw, joins) = member_switch(c, group, login, name);
            let r = widgets::hbox(10);
            r.add_css_class("settings-option");
            r.add_css_class("card-row");
            r.add_css_class("nx2-person");
            r.append(&avatar(name, 26));
            r.append(&widgets::label(name, "settings-option-title"));
            r.append(&joins);
            let gap = widgets::hbox(0);
            gap.set_hexpand(true);
            r.append(&gap);
            sw.set_valign(gtk::Align::Center);
            r.append(&sw);
            list.append(&r);
        }
        c.detail.append(&list);
    }
    c.foot.set_text(match svc.name {
        "docker" => "Podman runs the same containers without a group, if you'd rather.",
        "ssh" => "Away from home, Tailscale is a safer way in.",
        _ => "Changes wait in the bar below the services and are applied together. A service that isn't installed is installed first.",
    });
}

fn choose_service(c: &Rc<Services>, i: usize, want: Want) {
    let svc = &c.list[i];
    if svc.want.get() == want {
        return;
    }
    svc.want.set(want);
    svc.show_state();
    let words = match want {
        Want::On => format!("{} on", svc.what),
        Want::Off => format!("{} off", svc.what),
        Want::Default => format!("{} back to default", svc.what),
    };
    c.staged.set(
        &format!("service-{}", svc.name),
        svc.changes().then(|| (words, Change::Service { name: svc.name.to_string(), enabled: want.enabled(svc.default) })),
    );
    // Drawn again once the segmented control that asked has finished.
    let w = Rc::downgrade(c);
    glib::idle_add_local_once(move || {
        if let Some(c) = w.upgrade()
            && c.picked.get() == i
        {
            show_service(&c, i);
        }
    });
}

// ---------- Software ----------

use crate::backend::software::{self as sw_backend, App, From, Installed};

fn find_app(apps: &[gio::AppInfo], item: &App) -> Option<gio::AppInfo> {
    [&item.id, &item.name].iter().find_map(|n| {
        let want = format!("{}.desktop", n.to_lowercase());
        apps.iter().find(|a| a.id().is_some_and(|id| id.to_lowercase() == want)).cloned()
    })
}

/// An installed app in a list, with the app as the desktop knows it, to open it and show
/// its icon.
struct Item {
    app: App,
    info: Option<gio::AppInfo>,
}

impl Item {
    fn line(&self) -> String {
        match self.app.version.as_deref().filter(|v| !v.is_empty()) {
            Some(v) => format!("{v} · {}", self.app.from.words()),
            None => self.app.from.words().to_string(),
        }
    }
}

fn app_icon(item: &Item, size: i32) -> gtk::Widget {
    if let Some(icon) = item.info.as_ref().and_then(|a| a.icon()) {
        let img = gtk::Image::from_gicon(&icon);
        img.set_pixel_size(size);
        img.set_valign(gtk::Align::Center);
        img.add_css_class("nx2-sft-icon");
        return img.upcast();
    }
    let t = widgets::tile(match item.app.from {
        From::Repository | From::Aur => "package-x-generic-symbolic",
        From::Mise | From::Uv | From::Terminal => "utilities-terminal-symbolic",
        From::Web => "web-browser-symbolic",
        From::Nyx => "application-x-addon-symbolic",
        _ => "application-x-executable-symbolic",
    });
    if size > 40 {
        t.add_css_class("nx2-big-tile");
    }
    t.upcast()
}

/// Nyx Store, or an offer of it.
fn open_store() {
    if crate::capability::program("nyx-store") || cmd::present("nyx-store") {
        cmd::spawn(&["nyx-store"]);
        return;
    }
    window::toast_action("Nyx Store isn't installed.", "Install", || super::in_terminal("nyx install store"));
}

/// The Software page while it's open: the two lists and the picked app's card.
struct Software {
    lists: [Vec<Item>; 2],
    rows: RefCell<Vec<(usize, usize, gtk::Box)>>,
    detail: gtk::Box,
    terminal: gtk::Label,
    which: Cell<usize>,
}

/// Apps & Defaults › Software: an overview (updates, the two kinds of software, the
/// Store, Omarchy's installers, what was updated lately); the installed apps and the web
/// and terminal apps are a level down.
pub fn software(page: &Page) {
    match views::current("software", page) {
        Some("launchers") => crate::sections::software::build(page),
        Some(which) => installed_apps(page, usize::from(which == "all")),
        None => software_overview(page),
    }
}

/// "Yesterday", "3 days ago".
fn ago(secs: i64) -> String {
    let now = glib::DateTime::now_local().map(|d| d.to_unix()).unwrap_or(secs);
    match (now - secs).max(0) / 86_400 {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        n if n < 14 => format!("{n} days ago"),
        n => format!("{} weeks ago", n / 7),
    }
}

fn software_overview(page: &Page) {
    // The preview: what's waiting in the Store, then where apps come from.
    let pv = page.split();
    pv.head("Store", "", &[]);
    let column = preview_column(&pv);
    column.set_vexpand(true);
    column.set_valign(gtk::Align::Center);
    let big = crate::kit::consequence("Checking for updates…");
    column.append(&big);
    let waiting_card = crate::kit::rich_card();
    column.append(&waiting_card);
    let (store_row, _) = crate::kit::rich_row("Store", "Browse apps for you or everyone", "Open", None);
    widgets::opens(&store_row, open_store);
    let store_card = crate::kit::rich_card();
    store_card.append(&store_row);
    column.append(&store_card);
    pv.foot(
        "dialog-information-symbolic",
        "Packages are for everyone on this computer. Flatpaks and developer tools can be yours alone.",
    );

    let g = page.group("");
    let update = widgets::text_button("Update");
    update.connect_clicked(|_| super::updates::update_kind(None));
    let up_row = widgets::row("Updates", "Checking…", Some(update.upcast_ref()));
    widgets::keywords("update upgrade new versions waiting");
    g.add(&up_row);
    // The description is the second label in the row's text.
    let up_desc = up_row.first_child().and_then(|t| t.last_child()).and_downcast::<gtk::Label>();
    {
        let update = update.clone();
        let waiting_card = waiting_card.clone();
        super::updates::waiting(move |list, checked| {
            let n = list.len();
            let now = glib::DateTime::now_local().map(|d| d.to_unix()).unwrap_or(checked);
            let when = if checked <= 0 || now - checked < 3600 { "just now".to_string() } else { ago(checked).to_lowercase() };
            big.set_text(&match n {
                0 => format!("Up to date · checked {when}."),
                1 => format!("1 update waiting · checked {when}."),
                n => format!("{n} updates waiting · checked {when}."),
            });
            if let Some(d) = &up_desc {
                d.set_text(&if n == 0 { "Up to date".to_string() } else { format!("{n} waiting") });
            }
            if n > 0 {
                update.add_css_class("suggested-action");
            }
            // The first few, and how many more there are.
            let shown = if n > 6 { 5 } else { n };
            for (name, kind) in list.iter().take(shown) {
                let kind = match *kind {
                    "system" => "System",
                    "apps" => "App",
                    "tools" => "Developer tool",
                    "firmware" => "Firmware",
                    "extension" => "Extension",
                    other => other,
                };
                waiting_card.append(&crate::kit::rich_row(name, kind, "Update", None).0);
            }
            if n > shown {
                waiting_card.append(&crate::kit::rich_row(&format!("And {} more", n - shown), "On the Updates page", "", None).0);
            }
            waiting_card.set_visible(n > 0);
        });
    }
    let browse_button = |view: &'static str| {
        let b = widgets::text_button("Browse");
        b.connect_clicked(move |_| views::open("software", Some(view)));
        b
    };
    let yours = widgets::row("For you", "Your account", Some(browse_button("mine").upcast_ref()));
    widgets::keywords("installed my apps flatpak web apps mise uv remove uninstall yours");
    g.add(&yours);
    let everyones = widgets::row("For everyone", "System-wide", Some(browse_button("all").upcast_ref()));
    widgets::keywords("everyone system wide packages pacman aur move flatpak my account");
    g.add(&everyones);
    let open = widgets::text_button("Open");
    open.connect_clicked(|_| open_store());
    g.add(&widgets::row("Open Store", "", Some(open.upcast_ref())));
    widgets::keywords("nyx store install apps catalog flathub aur");
    let manage = widgets::text_button("Manage");
    manage.connect_clicked(|_| views::open("software", Some("mine")));
    g.add(&widgets::row("Installed apps", "", Some(manage.upcast_ref())));
    widgets::keywords("installed apps remove uninstall manage");
    let shown: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
    let list = shown.clone();
    let (r, licences) = widgets::nav_row(None, "Proprietary software", "Packages with a licence of their own", "", move || {
        let list = list.borrow().clone();
        widgets::subpage("Proprietary software", 560, move |p| {
            let g = p.group("");
            g.note("Installed packages whose licence is proprietary, or the maker's own. Read it on the package's page in the Store.");
            for (name, licence) in &list {
                let (r, _) = widgets::info_row(name, licence);
                g.add(&r);
            }
            widgets::forget_rows(&p.body);
        });
    });
    widgets::keywords("unfree license licence nonfree proprietary custom");
    // Opens once they've been read.
    r.set_sensitive(false);
    let licences_row = r.clone();
    g.add(&r);
    cmd::background(
        || (sw_backend::installed(), sw_backend::proprietary()),
        move |(installed, own)| {
            let say = |row: &gtk::Box, what: &str, n: usize| {
                if let Some(d) = description_of(row.upcast_ref()) {
                    d.set_text(&format!("{what} · {n}"));
                }
            };
            say(&yours, "Your account", installed.yours.len());
            say(&everyones, "System-wide", installed.everyones.len());
            licences.set_text(&own.len().to_string());
            *shown.borrow_mut() = own;
            licences_row.set_sensitive(true);
        },
    );
    let flatpak = cmd::present("flatpak");
    let (r, _) =
        widgets::nav_row(None, "Flatpak", "Optional", if flatpak { "On" } else { "Off" }, || window::navigate("services"));
    widgets::keywords("flatpak flathub sandbox");
    g.add(&r);

    // Web and terminal apps, Omarchy's installers, packages, and the update channel.
    let g = page.group("Omarchy");
    let (r, _) = widgets::nav_row(
        Some("web-browser-symbolic"),
        "Web and terminal apps",
        "Websites and terminal programs in the app launcher",
        "",
        || views::open("software", Some("launchers")),
    );
    widgets::keywords("webapp web app tui terminal launcher add website icon shortcut remove");
    g.add(&r);
    crate::sections::software::more(&g);

    // The latest of each kind of update (automatic ones look alike).
    let mut recent = super::updates::recent(8);
    let mut seen = std::collections::HashSet::new();
    recent.retain(|(what, _)| seen.insert(what.clone()));
    if !recent.is_empty() {
        let g = page.group("Recently updated");
        for (what, when) in recent.into_iter().take(3) {
            g.add(&widgets::row(&what, &ago(when), None));
        }
    }
}

fn installed_apps(page: &Page, start: usize) {
    let apps = gio::AppInfo::all();
    let Installed { yours, everyones } = sw_backend::installed();
    let items = |list: Vec<App>| -> Vec<Item> { list.into_iter().map(|app| Item { info: find_app(&apps, &app), app }).collect() };
    let (mine, everyone) = (items(yours), items(everyones));

    // The preview: the picked app's card, where apps come from, and where to go next.
    let pv = page.split();
    let column = preview_column(&pv);
    let detail = widgets::vbox(14);
    column.append(&detail);
    column.append(&sub_head("Where apps come from", None));
    let sources = widgets::hbox(10);
    sources.set_homogeneous(true);
    sources.add_css_class("nx2-sft-sources");
    let source = |icon: &str, title: &str, line: &gtk::Widget, end: Option<&gtk::Widget>| {
        let c = widgets::vbox(6);
        c.add_css_class("preview-card");
        c.add_css_class("nx2-sft-source");
        let t = widgets::tile(icon);
        t.set_halign(gtk::Align::Start);
        c.append(&t);
        c.append(&widgets::label(title, "nx2-sft-source-title"));
        c.append(line);
        if let Some(e) = end {
            let gap = widgets::vbox(0);
            gap.set_vexpand(true);
            c.append(&gap);
            e.set_halign(gtk::Align::Start);
            c.append(e);
        }
        c
    };
    let words = |t: &str| {
        let l = widgets::label(t, "nx2-dim");
        l.set_wrap(true);
        l
    };
    let store = link("Open Store");
    store.connect_clicked(|_| open_store());
    sources.append(&source(
        "system-software-install-symbolic",
        "Nyx Store",
        words("Arch, the AUR and Flathub").upcast_ref(),
        Some(store.upcast_ref()),
    ));
    let installers = link("See them");
    installers.connect_clicked(|_| views::open("software", None));
    sources.append(&source(
        "starred-symbolic",
        "Omarchy's installers",
        words("Editors, games, AI tools and services, set up for you").upcast_ref(),
        Some(installers.upcast_ref()),
    ));
    let terminal = widgets::label("yay -S", "nx2-mono");
    terminal.set_wrap(true);
    terminal.set_wrap_mode(pango::WrapMode::WordChar);
    let lines = widgets::vbox(4);
    lines.append(&terminal);
    lines.append(&words("Same place, same updates"));
    sources.append(&source("utilities-terminal-symbolic", "In a terminal", lines.upcast_ref(), None));
    column.append(&sources);
    let links = card();
    let (r, _) =
        widgets::nav_row(Some("view-app-grid-symbolic"), "Default apps", "Which app opens each kind of file", "Defaults", || {
            window::navigate("apps")
        });
    links.append(&r);
    let (r, _) = widgets::nav_row(
        Some("software-update-available-symbolic"),
        "Updates",
        "What's new for the system, your apps and tools, and firmware",
        "Updates",
        || window::navigate("updates"),
    );
    widgets::keywords("update upgrade new versions");
    links.append(&r);
    column.append(&links);
    let foot = pv.foot("dialog-information-symbolic", "Other accounts on this computer have their own Flatpaks and tools.");
    foot_end(&foot, &super::updates::undo_button("software"));

    let sw = Rc::new(Software { lists: [mine, everyone], rows: RefCell::default(), detail, terminal, which: Cell::new(0) });

    // The controls: yours or everyone's, a search, the list, and where to get more.
    let g = page.plain_group("");
    let lists: [gtk::Box; 2] = [card(), card()];
    let ls = lists.clone();
    let w = Rc::downgrade(&sw);
    let seg = widgets::segmented(
        &[
            ("mine".to_string(), format!("For you · {}", sw.lists[0].len())),
            ("all".to_string(), format!("For everyone · {}", sw.lists[1].len())),
        ],
        if start == 1 { "all" } else { "mine" },
        move |v| {
            let which = usize::from(v == "all");
            ls[0].set_visible(which == 0);
            ls[1].set_visible(which == 1);
            if let Some(sw) = w.upgrade() {
                sw.which.set(which);
                show_item(&sw, which, (!sw.lists[which].is_empty()).then_some(0));
            }
        },
    );
    seg.add_css_class("nx2-wide-seg");
    let mut b = seg.first_child();
    while let Some(c) = b {
        c.set_hexpand(true);
        b = c.next_sibling();
    }
    g.add(&seg);
    let find = gtk::SearchEntry::new();
    find.set_placeholder_text(Some("Find an installed app"));
    find.add_css_class("nx2-find");
    g.add(&find);
    for (which, list) in lists.iter().enumerate() {
        if sw.lists[which].is_empty() {
            let empty = widgets::label(
                if which == 0 {
                    "Nothing yet. Flatpaks, web apps and developer tools you add are here."
                } else {
                    "Nothing beyond what Omarchy includes."
                },
                "nx2-empty",
            );
            empty.set_wrap(true);
            list.append(&empty);
        }
        for (i, item) in sw.lists[which].iter().enumerate() {
            let r = widgets::row(&item.app.name, &item.line(), None);
            r.prepend(&app_icon(item, 32));
            r.add_css_class("with-tile");
            r.add_css_class("nav-row");
            r.add_css_class("nx2-pick-row");
            let w = Rc::downgrade(&sw);
            widgets::opens(&r, move || {
                if let Some(sw) = w.upgrade() {
                    show_item(&sw, which, Some(i));
                }
            });
            list.append(&r);
            sw.rows.borrow_mut().push((which, i, r));
        }
        widgets::keywords(if which == 0 {
            "installed my apps flatpak web remove uninstall"
        } else {
            "everyone system wide packages pacman aur flatpak move"
        });
        list.set_visible(which == start);
        g.add(list);
    }
    {
        let sw = sw.clone();
        find.connect_search_changed(move |e| {
            let q = e.text().to_lowercase();
            for (which, i, r) in sw.rows.borrow().iter() {
                r.set_visible(q.is_empty() || sw.lists[*which][*i].app.name.to_lowercase().contains(&q));
            }
        });
    }
    let g = page.group("");
    gap(&g);
    let open = widgets::text_button("Open Store");
    open.connect_clicked(|_| open_store());
    g.add(&widgets::icon_row(
        "system-software-install-symbolic",
        "Get more apps",
        "Nyx Store has Arch, the AUR and Flathub",
        Some(open.upcast_ref()),
    ));
    widgets::keywords("nyx store install apps catalog flathub aur");

    sw.which.set(start);
    show_item(&sw, start, (!sw.lists[start].is_empty()).then_some(0));
}

/// The picked app's card, or what the list is for when it's empty.
fn show_item(sw: &Rc<Software>, which: usize, i: Option<usize>) {
    clear(&sw.detail);
    for (w, n, r) in sw.rows.borrow().iter() {
        if Some((*w, *n)) == i.map(|i| (which, i)) {
            r.add_css_class("nx2-picked");
        } else {
            r.remove_css_class("nx2-picked");
        }
    }
    let hero = widgets::hbox(16);
    hero.add_css_class("preview-card");
    hero.add_css_class("nx2-sft-hero");
    let text = widgets::vbox(4);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let buttons = widgets::vbox(8);
    buttons.set_valign(gtk::Align::Center);
    let Some(item) = i.and_then(|i| sw.lists[which].get(i)) else {
        let t = widgets::tile("system-software-install-symbolic");
        t.add_css_class("nx2-big-tile");
        hero.append(&t);
        let (title, line) = if which == 0 {
            (
                "Your apps live here",
                "Flatpaks, web apps, developer tools and Nyx apps. Installing and removing your own needs no password, and other accounts have their own.",
            )
        } else {
            (
                "Nothing installed for everyone",
                "Beyond what Omarchy includes. Packages from Arch and the AUR are installed for everyone.",
            )
        };
        text.append(&widgets::label(title, "nx2-sft-name"));
        let l = widgets::label(line, "nx2-dim");
        l.set_wrap(true);
        text.append(&l);
        hero.append(&text);
        let store = widgets::text_button("Open Store");
        store.add_css_class("suggested-action");
        store.connect_clicked(|_| open_store());
        buttons.append(&store);
        hero.append(&buttons);
        sw.detail.append(&hero);
        sw.terminal.set_text("yay -S <app>");
        return;
    };

    let app = &item.app;
    hero.append(&app_icon(item, 64));
    let name = widgets::label(&app.name, "nx2-sft-name");
    name.set_wrap(true);
    text.append(&name);
    let about = item.info.as_ref().and_then(|a| a.description()).map(|d| d.to_string()).unwrap_or_else(|| item.line());
    let l = widgets::label(&about, "nx2-dim");
    l.set_wrap(true);
    text.append(&l);
    let chips = widgets::hbox(6);
    chips.add_css_class("nx2-chips");
    let yours = which == 0;
    chips.append(&pill(if yours { "Yours" } else { "For everyone" }, if yours { "accent" } else { "" }));
    chips.append(&pill(app.from.words(), ""));
    if let Some(v) = app.version.as_deref().filter(|v| !v.is_empty()) {
        chips.append(&pill(v, ""));
    }
    text.append(&chips);
    hero.append(&text);

    if let Some(info) = item.info.clone() {
        let open = widgets::text_button("Open");
        open.add_css_class("suggested-action");
        open.connect_clicked(move |_| {
            if let Err(e) = info.launch(&[], None::<&gio::AppLaunchContext>) {
                window::toast(&format!("It couldn't be opened: {e}"));
            }
        });
        buttons.append(&open);
    }
    // A Flatpak can be yours or everyone's.
    if let Some(command) = sw_backend::move_command(app) {
        let (label, ask) = if yours {
            ("Move to everyone", format!("Move {}? It asks for a password.", app.name))
        } else {
            ("Move to my account", format!("Move {}? Others lose it.", app.name))
        };
        let mv = widgets::confirm_button(label, &ask, move |_| super::in_terminal(&command));
        mv.set_tooltip_text(Some("Its settings and files stay. A terminal shows the progress."));
        buttons.append(&mv);
    }
    let target = app.clone();
    let action = widgets::confirm_button("Remove", &format!("Remove {}?", app.name), move |b| {
        if let Some(command) = sw_backend::terminal_removal(&target) {
            return super::in_terminal(&command);
        }
        b.set_sensitive(false);
        let (what, name) = (target.clone(), target.name.clone());
        cmd::background(
            move || sw_backend::remove(&what).map_err(|e| format!("{e:#}")),
            move |r| {
                window::toast(&match r {
                    Ok(()) => format!("Removed {name}"),
                    Err(e) => format!("{name} couldn't be removed: {e}"),
                });
                window::rebuild("software");
            },
        );
    });
    action.add_css_class("nx2-quiet-danger");
    buttons.append(&action);
    hero.append(&buttons);
    sw.detail.append(&hero);

    let mut pairs: Vec<(&str, String)> = vec![
        ("Installed for", if yours { "You only" } else { "Everyone on this computer" }.into()),
        ("Comes from", app.from.words().into()),
        ("Updates", app.from.updates().into()),
    ];
    if let Some(v) = app.version.clone().filter(|v| !v.is_empty()) {
        pairs.push(("Version", v));
    }
    if let Some(l) = sw_backend::licence(app) {
        pairs.push(("License", l));
    }
    pairs.push(("Removing it", if yours { "Needs no password" } else { "In a terminal, with your password" }.into()));
    sw.detail.append(&facts(&pairs, 3));
    sw.terminal.set_text(&app.from.command(&app.id));
}

// ---------- Boot & Sign-in ----------

use super::snapshots::{self, Snapshot};
use super::splash;
use crate::sections::boot as start;

/// A theme as the boot and sign-in screens draw it.
#[derive(Clone)]
struct Look {
    id: String,
    name: String,
    bg: Rgb,
    text: Rgb,
    accent: Rgb,
    second: Rgb,
    accent_hex: String,
}

fn look_of(id: &str, name: &str, colours: &splash::Colours) -> Look {
    let c = |i: usize| crate::fangraph::rgb(&format!("#{}", colours[i]));
    Look {
        id: id.into(),
        name: name.into(),
        bg: c(0),
        text: c(1),
        accent: c(2),
        second: c(3),
        accent_hex: format!("#{}", colours[2]),
    }
}

/// The screens before anyone signs in, as the page shows them.
struct Boot {
    looks: Vec<Look>,
    /// The desktop theme's look, for "Same as the system theme".
    system: Look,
    boot: RefCell<String>,
    login: RefCell<String>,
    pictures: RefCell<HashMap<String, ImageSurface>>,
    /// Whether the boot screen asks for the disk's password.
    encrypted: bool,
    snapshots: RefCell<Vec<Snapshot>>,
}

impl Boot {
    fn look(&self, id: &str) -> &Look {
        self.looks.iter().find(|l| l.id == id).unwrap_or(&self.system)
    }

    /// Omarchy's wordmark `px` across in `colour`, drawn once.
    fn wordmark(&self, colour: &str, px: i32) -> Option<ImageSurface> {
        let key = format!("{colour}/{px}");
        if let Some(s) = self.pictures.borrow().get(&key) {
            return Some(s.clone());
        }
        let surface = svg_surface(&wordmark_svg(&std::fs::read_to_string(WORDMARK).ok()?, colour), px)?;
        self.pictures.borrow_mut().insert(key, surface.clone());
        Some(surface)
    }
}

const WORDMARK: &str = "/usr/share/omarchy/logo.svg";

/// The wordmark shaded from `accent` in five bands, as Omarchy's screens draw it
/// (default/splash/ui/Logo.qml).
fn wordmark_svg(svg: &str, accent: &str) -> String {
    let (h, s, l) = hsl(crate::fangraph::rgb(accent));
    let mid = l.clamp(0.45, 0.72);
    let bands = [
        (0.0, 5.0, s, (mid + (1.0 - mid) * 0.62).min(0.92)),
        (5.0, 7.0, s, (mid + (1.0 - mid) * 0.30).min(0.84)),
        (7.0, 11.0, s, mid),
        (11.0, 14.0, s * 0.65, (mid * 0.66).max(0.28)),
        (14.0, 19.0, s * 0.50, (mid * 0.38).max(0.18)),
    ];
    let stops: String = bands
        .iter()
        .flat_map(|(a, b, s, l)| [(a, s, l), (b, s, l)])
        .map(|(at, s, l)| {
            format!(
                "<stop offset=\"{:.4}\" stop-color=\"hsl({:.0},{:.0}%,{:.0}%)\"/>",
                at / 19.0,
                h * 360.0,
                s * 100.0,
                l * 100.0
            )
        })
        .collect();
    let shade = format!(
        "<linearGradient id=\"shade\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"285\">{stops}</linearGradient>"
    );
    svg.replacen("fill=\"#000\"", "fill=\"url(#shade)\"", 1).replacen("<g ", &format!("<defs>{shade}</defs><g "), 1)
}

/// A colour's hue, saturation and lightness, each 0 to 1.
fn hsl((r, g, b): Rgb) -> (f64, f64, f64) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, d / (1.0 - (2.0 * l - 1.0).abs()), l)
}

/// An SVG drawn into a Cairo surface `px` across.
fn svg_surface(svg: &str, px: i32) -> Option<ImageSurface> {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(svg.as_bytes().to_vec()));
    let pb = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(&stream, px, px, true, gio::Cancellable::NONE).ok()?;
    let (w, h) = (pb.width(), pb.height());
    let mut surface = ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    let stride = surface.stride() as usize;
    let (n, rowstride, alpha) = (pb.n_channels() as usize, pb.rowstride() as usize, pb.has_alpha());
    let src = pb.read_pixel_bytes();
    {
        let mut d = surface.data().ok()?;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = y * rowstride + x * n;
                if i + n > src.len() {
                    continue;
                }
                let a = if alpha { src[i + 3] as u32 } else { 255 };
                let o = y * stride + x * 4;
                d[o] = (src[i + 2] as u32 * a / 255) as u8;
                d[o + 1] = (src[i + 1] as u32 * a / 255) as u8;
                d[o + 2] = (src[i] as u32 * a / 255) as u8;
                d[o + 3] = a as u8;
            }
        }
    }
    Some(surface)
}

/// Paint `s` `size` across with its middle at (`cx`, `cy`).
fn paint_centred(cr: &Context, s: &ImageSurface, cx: f64, cy: f64, size: f64) {
    let scale = size / s.width().max(s.height()).max(1) as f64;
    cr.save().ok();
    cr.translate(cx - s.width() as f64 * scale / 2.0, cy - s.height() as f64 * scale / 2.0);
    cr.scale(scale, scale);
    let _ = cr.set_source_surface(s, 0.0, 0.0);
    let _ = cr.paint();
    cr.restore().ok();
}

/// The largest 16:10 screen that fits in `w`×`h`, in the middle.
fn screen_rect(w: f64, h: f64) -> R {
    let sw = w.min(h * 1.6);
    let sh = sw / 1.6;
    R::new((w - sw) / 2.0, (h - sh) / 2.0, sw, sh)
}

/// Omarchy's boot and sign-in screens, which look alike: the wordmark, and the password
/// field under it (`field`) or the bar that fills as the computer starts.
fn draw_splash(cr: &Context, b: &Boot, l: &Look, r: R, field: bool) {
    sketch::rounded(cr, r.x, r.y, r.w, r.h, 10.0);
    sketch::set(cr, l.bg, 1.0);
    let _ = cr.fill_preserve();
    sketch::set(cr, l.text, 0.12);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    // The screens draw at 1920 across; so does this, smaller.
    let u = r.w / 1920.0;
    let w = 810.0 * u;
    let h = w * 19.0 / 81.0;
    if let Some(s) = b.wordmark(&l.accent_hex, (w * 2.0) as i32) {
        paint_centred(cr, &s, r.cx(), r.cy(), w);
    }
    let (fw, fh) = (286.0 * u, 48.0 * u);
    let (x, y) = (r.cx() - fw / 2.0, r.cy() + h / 2.0 + 40.0 * u);
    if !field {
        let bar = 6.0 * u.max(0.35);
        sketch::set(cr, l.text, 0.2);
        cr.rectangle(x, y + fh / 2.0 - bar / 2.0, fw, bar);
        let _ = cr.fill();
        sketch::set(cr, l.text, 1.0);
        cr.rectangle(x, y + fh / 2.0 - bar / 2.0, fw * 0.45, bar);
        let _ = cr.fill();
        return;
    }
    sketch::set(cr, l.text, 1.0);
    cr.set_line_width((2.0 * u).max(1.0));
    cr.rectangle(x, y, fw, fh);
    let _ = cr.stroke();
    for i in 0..8 {
        cr.arc(x + (27.0 + i as f64 * 12.0) * u, y + fh / 2.0, (4.0 * u).max(1.2), 0.0, TAU);
        let _ = cr.fill();
    }
    // The lock to its left.
    let (lw, lh) = (26.0 * u, 20.0 * u);
    let (lx, ly) = (x - 15.0 * u - lw, y + fh / 2.0 - 2.0 * u);
    cr.rectangle(lx, ly, lw, lh);
    let _ = cr.fill();
    cr.set_line_width((4.0 * u).max(1.0));
    cr.arc(lx + lw / 2.0, ly, 8.0 * u, PI, TAU);
    let _ = cr.stroke();
}

/// Limine's menu: Omarchy, and the snapshots under it.
fn draw_boot_menu(cr: &Context, b: &Boot, p: &sketch::Pal, r: R) {
    let bg = (0.102, 0.106, 0.149);
    let fg = (0.753, 0.792, 0.961);
    sketch::rounded(cr, r.x, r.y, r.w, r.h, 10.0);
    sketch::set(cr, bg, 1.0);
    let _ = cr.fill_preserve();
    sketch::set(cr, fg, 0.12);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    let u = r.h / 100.0;
    let (x0, x1) = (r.x + r.w * 0.12, r.x + r.w * 0.88);
    text(cr, "Omarchy Bootloader", r.cx(), r.y + u * 12.0, u * 4.2, true, (0.62, 0.81, 0.416), 1.0, 0.5);
    let snapshots = b.snapshots.borrow();
    let rh = u * 8.0;
    let mut rows = vec![(0.0, "Omarchy".to_string(), String::new())];
    if !snapshots.is_empty() {
        rows.push((0.0, "Snapshots".to_string(), String::new()));
    }
    rows.extend(snapshots.iter().take(5).map(|s| (u * 5.0, s.title(), super::updates::short_date(s.created))));
    for (i, (indent, name, date)) in rows.iter().enumerate() {
        let y = r.y + u * 20.0 + i as f64 * rh;
        if i == 0 {
            sketch::rounded(cr, x0 - u * 2.0, y, x1 - x0 + u * 4.0, rh - u, 4.0);
            sketch::set(cr, p.accent, 0.28);
            let _ = cr.fill();
        }
        cr.select_font_face("monospace", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(u * 3.6);
        sketch::set(cr, fg, if i == 0 { 1.0 } else { 0.75 });
        cr.move_to(x0 + indent, y + rh * 0.62);
        let _ = cr.show_text(name);
        if let Ok(e) = cr.text_extents(date) {
            sketch::set(cr, fg, 0.5);
            cr.move_to(x1 - e.x_advance(), y + rh * 0.62);
            let _ = cr.show_text(date);
        }
    }
    let more = snapshots.len().saturating_sub(5);
    if more > 0 {
        let y = r.y + u * 20.0 + rows.len() as f64 * rh + rh * 0.62;
        text(cr, &format!("{more} more"), x0 + u * 5.0, y, u * 3.6, false, fg, 0.45, 0.0);
    }
    text(cr, "↑ ↓ to choose · Enter to start", r.cx(), r.y + r.h - u * 8.0, u * 3.4, false, fg, 0.5, 0.5);
}

/// A boot screen choice: the theme's background with its two colours.
fn draw_swatch(cr: &Context, l: &Look, w: f64, h: f64) {
    let r = R::new(0.5, 0.5, w - 1.0, h - 1.0);
    sketch::rounded(cr, r.x, r.y, r.w, r.h, 6.0);
    let g = cairo::LinearGradient::new(0.0, 0.0, w, h);
    let a = sketch::mix(l.bg, l.accent, 0.22);
    g.add_color_stop_rgb(0.0, l.bg.0, l.bg.1, l.bg.2);
    g.add_color_stop_rgb(1.0, a.0, a.1, a.2);
    let _ = cr.set_source(&g);
    let _ = cr.fill_preserve();
    sketch::set(cr, l.text, 0.12);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    for (i, c) in [l.accent, l.second].iter().enumerate() {
        cr.arc(w - 26.0 + i as f64 * 11.0, h - 11.0, 4.0, 0.0, TAU);
        sketch::set(cr, *c, 1.0);
        let _ = cr.fill();
    }
}

/// What the preview shows: the boot menu, the boot screen or the sign-in screen.
const VIEWS: [(&str, &str, &str, &str); 3] = [
    (
        "menu",
        "Boot menu",
        "Omarchy, and the snapshots the computer can start.",
        "If an update goes wrong, start a snapshot from before it. Your files stay.",
    ),
    ("boot", "Boot screen", "What shows while the computer starts.", "The wordmark takes the theme's accent colour."),
    ("signin", "Sign-in", "What shows before you sign in.", "Your desktop's own theme takes over once you've signed in."),
];

pub fn boot(page: &Page) {
    let s = system::settings();
    let staged = Staged::new("boot");
    let looks: Vec<Look> = splash::choices().iter().map(|c| look_of(&c.id, &c.name, &c.colours)).collect();
    let now_boot = s.boot_theme.clone().unwrap_or_default();
    let now_login = s.login_theme.clone().unwrap_or_default();
    let b = Rc::new(Boot {
        looks,
        system: look_of("", "System", &splash::system()),
        boot: RefCell::new(now_boot.clone()),
        login: RefCell::new(now_login.clone()),
        pictures: RefCell::default(),
        encrypted: start::encrypted(),
        snapshots: RefCell::new(snapshots::known()),
    });

    // The preview: one of the three screens, as it'll look after Apply.
    let pv = page.split();
    let view = Rc::new(Cell::new(2usize));
    let column = preview_column(&pv);
    column.parent().inspect(|s| s.set_vexpand(true));
    let (head, title, line) = preview_head("Sign-in screen", VIEWS[2].2, &[]);
    column.append(&head);
    let stage = {
        let (b, view) = (b.clone(), view.clone());
        widgets::drawing(330, move |cr, p, _, w, h| {
            let r = screen_rect(w, h);
            match view.get() {
                0 => draw_boot_menu(cr, &b, p, r),
                1 => draw_splash(cr, &b, b.look(&b.boot.borrow()), r, b.encrypted),
                _ => draw_splash(cr, &b, b.look(&b.login.borrow()), r, true),
            }
        })
    };
    stage.set_vexpand(true);
    stage.add_css_class("nx2-bt-stage");
    column.append(&stage);
    {
        let (b, stage) = (b.clone(), stage.clone());
        snapshots::load(move |list| {
            if let Ok(list) = list {
                *b.snapshots.borrow_mut() = list;
                stage.queue_draw();
            }
        });
    }
    let foot = pv.foot("view-reveal-symbolic", VIEWS[2].3);
    let seg = {
        let (view, stage, title, line, foot) = (view.clone(), stage.clone(), title.clone(), line.clone(), foot.clone());
        widgets::segmented(
            &VIEWS.iter().map(|(id, name, _, _)| (id.to_string(), name.to_string())).collect::<Vec<_>>(),
            "signin",
            move |v| {
                let i = VIEWS.iter().position(|(id, ..)| *id == v).unwrap_or(2);
                view.set(i);
                title.set_text(if i == 2 { "Sign-in screen" } else { VIEWS[i].1 });
                line.set_text(VIEWS[i].2);
                foot.set_text(VIEWS[i].3);
                stage.queue_draw();
            },
        )
    };
    seg.set_valign(gtk::Align::Center);
    head.append(&seg);
    let show = {
        let seg = seg.clone();
        move |i: usize| {
            if let Some(t) = children(&seg).get(i).and_then(|w| w.downcast_ref::<gtk::ToggleButton>()) {
                t.set_active(true);
            }
        }
    };

    // The boot screen: a swatch for each theme.
    let changed_boot = pill("Changed", "accent");
    changed_boot.set_visible(false);
    // The looks first; the boot screen's swatches open from its Choose.
    let g = page.group("Look");
    let grid = gtk::Grid::new();
    grid.add_css_class("nx2-bt-swatches");
    grid.set_column_homogeneous(true);
    grid.set_row_spacing(8);
    grid.set_column_spacing(8);
    // The system's, the one chosen now, then the rest; the first eight show.
    let mut choices = vec![("".to_string(), "System".to_string(), b.system.clone())];
    let mut rest: Vec<&Look> = b.looks.iter().collect();
    rest.sort_by_key(|l| l.id != now_boot);
    choices.extend(rest.into_iter().map(|l| (l.id.clone(), l.name.clone(), l.clone())));
    const SHOWN: usize = 8;
    let hidden: Rc<RefCell<Vec<gtk::ToggleButton>>> = Rc::default();
    let total = choices.len();
    let mut first: Option<gtk::ToggleButton> = None;
    for (i, (id, name, look)) in choices.into_iter().enumerate() {
        let t = gtk::ToggleButton::new();
        t.add_css_class("nx2-bt-swatch");
        t.set_tooltip_text(Some(if id.is_empty() { "Same as the desktop's theme" } else { &name }));
        let col = widgets::vbox(4);
        let sw = gtk::DrawingArea::new();
        sw.set_content_height(38);
        sw.set_hexpand(true);
        sw.set_draw_func(move |_, cr, w, h| draw_swatch(cr, &look, w as f64, h as f64));
        col.append(&sw);
        let l = widgets::label(&name, "nx2-bt-swatch-name");
        l.set_ellipsize(pango::EllipsizeMode::End);
        col.append(&l);
        t.set_child(Some(&col));
        match &first {
            Some(f) => t.set_group(Some(f)),
            None => first = Some(t.clone()),
        }
        t.set_active(id == now_boot);
        let (b, staged, stage, pill, now, show) =
            (b.clone(), staged.clone(), stage.clone(), changed_boot.clone(), now_boot.clone(), show.clone());
        t.connect_toggled(move |t| {
            if !t.is_active() {
                return;
            }
            *b.boot.borrow_mut() = id.clone();
            let change = (id != now).then(|| {
                let name = if id.is_empty() { "same as the system".to_string() } else { name.clone() };
                (format!("Boot screen: {name}"), Change::BootTheme((!id.is_empty()).then(|| id.clone())))
            });
            staged.set("boot", change);
            pill.set_visible(staged.waiting("boot"));
            show(1);
            stage.queue_draw();
        });
        if i >= SHOWN {
            t.set_visible(false);
            hidden.borrow_mut().push(t.clone());
        }
        grid.attach(&t, (i % 4) as i32, (i / 4) as i32, 1, 1);
    }
    let picker = widgets::vbox(6);
    picker.append(&grid);
    if total > SHOWN {
        let more = link(&format!("All {total} themes"));
        more.set_halign(gtk::Align::Start);
        more.connect_clicked(move |b| {
            let open = !hidden.borrow().first().is_some_and(|t| t.is_visible());
            for t in hidden.borrow().iter() {
                t.set_visible(open);
            }
            b.set_label(&if open { "Fewer themes".to_string() } else { format!("All {total} themes") });
        });
        picker.append(&more);
    }
    picker.add_css_class("nx2-bt-pick");
    picker.set_size_request(420, -1);
    let choose = widgets::text_button("Choose");
    let popover = gtk::Popover::new();
    popover.set_child(Some(&picker));
    popover.set_parent(&choose);
    {
        let pop = popover.clone();
        choose.connect_clicked(move |_| pop.popup());
    }
    choose.connect_destroy(move |_| popover.unparent());
    let end = widgets::hbox(8);
    end.append(&changed_boot);
    end.append(&choose);
    let current = if now_boot.is_empty() {
        "Same as the system".to_string()
    } else {
        b.looks.iter().find(|l| l.id == now_boot).map_or(now_boot.clone(), |l| l.name.clone())
    };
    g.add(&widgets::row("Boot theme", &current, Some(end.upcast_ref())));
    widgets::keywords("boot screen plymouth splash theme look colors start-up");

    // The sign-in screen's look.
    let login_look = look_colours(b.look(&now_login));
    let changed_login = pill("Changed", "accent");
    changed_login.set_visible(false);
    let mut themes = vec![("".to_string(), "Same as the system".to_string())];
    themes.extend(b.looks.iter().map(|l| (l.id.clone(), l.name.clone())));
    let dd = widgets::dropdown(&themes, &now_login);
    {
        let (b, staged, stage, pill, show) = (b.clone(), staged.clone(), stage.clone(), changed_login.clone(), show.clone());
        dd.connect_selected_notify(move |d| {
            let Some((id, name)) = themes.get(d.selected() as usize).cloned() else { return };
            *b.login.borrow_mut() = id.clone();
            let change = (id != now_login).then(|| {
                let name = if id.is_empty() { "same as the system".to_string() } else { name };
                (format!("Sign-in screen: {name}"), Change::LoginTheme((!id.is_empty()).then(|| id.clone())))
            });
            staged.set("login", change);
            pill.set_visible(staged.waiting("login"));
            show(2);
            stage.queue_draw();
        });
    }
    let end = widgets::hbox(8);
    end.append(&changed_login);
    end.append(&dd);
    let r = widgets::row("Login theme", "", Some(end.upcast_ref()));
    r.set_tooltip_text(Some("The sign-in screen follows the desktop's theme unless set"));
    g.add(&r);
    widgets::keywords("sign-in login screen greeter greetd login theme look colors");

    let own = page.group("Signing in");
    start::signing_in(&own);
    let g = page.group("Start-up");
    start::start_up(&g, snapshots::known().len());
    start::steps_row(&g, look_colours(b.look(&now_boot)), login_look);
    start::repairs(&g);
    staged.place(page);
}

/// A look's background, text and accent.
fn look_colours(l: &Look) -> (Rgb, Rgb, Rgb) {
    (l.bg, l.text, l.accent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_services_choice_keeps_its_default() {
        assert_eq!(Want::of(true, true), Want::Default);
        assert_eq!(Want::of(true, false), Want::On);
        assert_eq!(Want::of(false, true), Want::Off);
        assert!(Want::Default.enabled(true) && !Want::Off.enabled(true));
    }

    #[test]
    fn a_themes_colours_reach_the_picture() {
        let l = look_of("x", "X", &["1e1e2e", "cdd6f4", "89b4fa", "f38ba8"].map(str::to_string));
        assert!(l.bg.0 < 0.2 && l.bg.2 < 0.2, "{:?}", l.bg);
        assert_eq!(l.accent_hex, "#89b4fa");
    }

    #[test]
    fn the_wordmark_takes_the_accent() {
        let svg = wordmark_svg("<svg><g fill=\"#000\"><path/></g></svg>", "a8cd76");
        assert!(svg.contains("<g fill=\"url(#shade)\">"));
        assert_eq!(svg.matches("<stop ").count(), 10);
        let (h, s, l) = hsl((1.0, 0.0, 0.0));
        assert_eq!((h, s, l), (0.0, 1.0, 0.5));
    }
}
