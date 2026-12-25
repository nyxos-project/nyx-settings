//! Home's rows about the system itself, and About's Omarchy group.

use super::snapshots;
use super::widgets::layers_icon;
use crate::sections::home::Hero;
use crate::widgets::{self, Page};
use crate::{cmd, window};
use gtk::prelude::*;
use std::rc::Rc;

/// "Firefox", "Firefox and Zed", "Firefox, Zed and 3 more".
pub(super) fn names(list: &[&str]) -> String {
    match list {
        [] => String::new(),
        [a] => a.to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

/// `Omarchy 4.6.3-1`.
pub fn version() -> String {
    match cmd::output(&["omarchy-version"]) {
        Some(v) if !v.is_empty() => format!("Omarchy {v}"),
        _ => "Omarchy".into(),
    }
}

/// "What needs you" on Home: rows that come in as their checks answer, kept in one
/// order (updates, firmware, accounts, the disk) and counted beside the title.
struct Needs {
    group: widgets::Group,
    count: gtk::Label,
}

impl Needs {
    fn add(&self, rank: u8, row: &gtk::Box) {
        row.set_widget_name(&format!("nx-need-{rank}"));
        let rank_of = |w: &gtk::Widget| w.widget_name().strip_prefix("nx-need-").and_then(|n| n.parse::<u8>().ok());
        let mut after: Option<gtk::Widget> = None;
        let mut c = self.group.list.first_child();
        while let Some(child) = c {
            if rank_of(&child).is_some_and(|r| r <= rank) {
                after = Some(child.clone());
            }
            c = child.next_sibling();
        }
        self.group.list.insert_child_after(row, after.as_ref());
        self.group.list.set_visible(true);
        widgets::mark_first_rows(self.group.list.upcast_ref());
        let mut n = 0;
        let mut c = self.group.list.first_child();
        while let Some(child) = c {
            n += usize::from(rank_of(&child).is_some());
            c = child.next_sibling();
        }
        self.count.set_text(&n.to_string());
        self.group.wrapper.set_visible(n > 0);
        crate::sections::home::badge(None, Some(n));
    }
}

/// Home's own rows: the updates, what needs you (firmware, an account to sign in to
/// again, a nearly full disk) above them, and the system with its snapshots.
pub fn home_updates(page: &Page, hero: Rc<Hero>) {
    // What needs you: filled in as the checks answer, hidden while there's nothing.
    let group = page.group("Needs you");
    group.wrapper.add_css_class("nx-needs");
    group.wrapper.set_visible(false);
    let count = widgets::label("", "nx-count");
    if let Some(head) = group.wrapper.first_child().and_downcast::<gtk::Box>()
        && let Some(title) = head.first_child()
    {
        let line = widgets::hbox(8);
        head.insert_child_after(&line, Some(&title));
        head.remove(&title);
        line.append(&title);
        count.set_valign(gtk::Align::Center);
        line.append(&count);
    }
    // What needs you leads the column, wherever Home asks for it.
    let top = group.wrapper.clone();
    gtk::glib::idle_add_local_once(move || {
        if let Some(parent) = top.parent().and_downcast::<gtk::Box>() {
            parent.reorder_child_after(&top, None::<&gtk::Widget>);
        }
    });
    let needs = Rc::new(Needs { group, count });

    crate::sections::home::updates_group(page, hero);

    let g = page.group("System");
    let (r, value) =
        widgets::nav_row(Some(layers_icon()), &version(), "Snapshots are made before each update, to go back to.", "", || {
            window::navigate("updates")
        });
    // Short, and never cut ("Up to…"): the description beside it wraps instead.
    value.set_ellipsize(gtk::pango::EllipsizeMode::None);
    widgets::keywords("update upgrade snapshot restore rollback version omarchy");
    g.add(&r);
    snapshots::load(move |list| {
        if let Ok(list) = list {
            value.set_text(&match list.len() {
                1 => "1 snapshot".to_string(),
                n => format!("{n} snapshots"),
            });
        }
    });

    // Firmware is only ever updated when you choose.
    let n = needs.clone();
    cmd::background(
        || crate::backend::pkgupdates::check(false),
        move |s| {
            if s.firmware.is_empty() {
                return;
            }
            widgets::begin_section("home");
            let devices: Vec<&str> = s.firmware.iter().map(|p| p.name.as_str()).collect();
            let (r, _) = widgets::nav_row(
                Some("system-run-symbolic"),
                if devices.len() == 1 { "A firmware update is ready" } else { "Firmware updates are ready" },
                &format!("For {}. Firmware is only updated when you choose; it can't be undone.", names(&devices)),
                "",
                || window::navigate("updates"),
            );
            widgets::keywords("firmware fwupd update");
            n.add(1, &r);
        },
    );

    // Online accounts that stopped syncing until you sign in again.
    let n = needs.clone();
    cmd::background(
        || nyx_accounts_native::client::Client::connect().and_then(|c| c.list()).unwrap_or_default(),
        move |accounts| {
            widgets::begin_section("home");
            for a in accounts.iter().filter(|a| a.status == "needs_sign_in") {
                let name = if a.label.trim().is_empty() { a.identity.as_str() } else { a.label.as_str() };
                let b = widgets::text_button("Sign in");
                b.set_valign(gtk::Align::Center);
                b.connect_clicked(|_| window::navigate("online-accounts"));
                let desc = a
                    .error
                    .clone()
                    .filter(|e| !e.trim().is_empty())
                    .unwrap_or_else(|| "Its mail, calendar and files wait until you do.".to_string());
                let r = widgets::icon_row(
                    "mail-unread-symbolic",
                    &format!("{name} needs you to sign in"),
                    &desc,
                    Some(b.upcast_ref()),
                );
                widgets::keywords("account sign in again expired online accounts");
                n.add(2, &r);
            }
        },
    );

    // The system's disk, once it's nearly full.
    let n = needs;
    cmd::background(
        || crate::backend::sysinfo::disks().into_iter().find(|d| d.mount == "/"),
        move |disk| {
            let Some(d) = disk else { return };
            let used = d.used as f64 / d.size as f64;
            if used < 0.85 {
                return;
            }
            widgets::begin_section("home");
            let free = crate::backend::sysinfo::bytes_text(d.size.saturating_sub(d.used));
            let desc = match snapshots::known().len() {
                0 => format!("{free} free."),
                1 => format!("{free} free · 1 snapshot is kept."),
                n => format!("{free} free · {n} snapshots are kept."),
            };
            let b = widgets::text_button("Clean up");
            b.set_valign(gtk::Align::Center);
            b.connect_clicked(|_| window::navigate("disks"));
            let r = widgets::icon_row(
                "drive-harddisk-symbolic",
                &format!("The disk is {}% full", (used * 100.0).round() as u32),
                &desc,
                Some(b.upcast_ref()),
            );
            widgets::keywords("disk full space storage clean up");
            n.add(3, &r);
        },
    );
}

/// About's Omarchy group: its version and channel, updates and snapshots.
pub fn about(page: &Page) {
    let g = page.group("Omarchy");
    let (r, _) = widgets::info_row("Version", &cmd::output(&["omarchy-version"]).unwrap_or_default());
    g.add(&r);
    if let Some(ch) = cmd::output(&["omarchy-version-channel"]) {
        let (r, _) = widgets::info_row("Channel", &ch);
        g.add(&r);
    }
    let cached = crate::backend::pkgupdates::cached();
    let waiting = (cached.checked > 0).then(crate::backend::upgrades::known_waiting);
    let (r, _) = widgets::button_row(
        "Updates",
        &match waiting {
            Some(0) => "Omarchy and every package are up to date.".to_string(),
            Some(n) => format!("{n} waiting: Omarchy, packages, apps, tools and firmware."),
            None => "Omarchy, packages, the AUR, apps, tools and firmware.".to_string(),
        },
        "Updates",
        |_| window::navigate("updates"),
    );
    widgets::keywords("update upgrade pacman packages available list aur firmware");
    g.add(&r);
    let (r, value) = widgets::nav_row(None, "Snapshots", "Earlier systems to go back to.", "", || window::navigate("updates"));
    widgets::keywords("snapshot restore rollback earlier");
    g.add(&r);
    snapshots::load(move |list| {
        if let Ok(list) = list {
            value.set_text(&list.len().to_string());
        }
    });
    let (r, _) = widgets::button_row(
        "Snapshot",
        "Save the system as it is now, so you can roll back after a bad update.",
        "Create snapshot",
        |_| snapshots::create(),
    );
    widgets::keywords("backup restore snapper rollback");
    g.add(&r);
}
