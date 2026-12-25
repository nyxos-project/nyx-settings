//! Disks, last group: how full each filesystem is, what's taking space in your
//! home folder, and cleanups that each say what they'd free.

use crate::backend::accounts;
use crate::backend::cleanup;
use crate::backend::sysinfo::bytes_text;
use crate::backend::udisks;
use crate::widgets::{self, Page};
use crate::{cmd, paths, window};
use gtk::prelude::*;

/// One cleanup: a row whose size is worked out in the background. `desc` is "short line|what
/// it does", the second shown on hover.
pub(crate) fn cleanup_row(
    g: &widgets::Group,
    title: &str,
    desc: &str,
    measure: impl FnOnce() -> u64 + Send + 'static,
    clean: impl Fn(gtk::Button) + 'static,
) {
    let b = widgets::text_button("Clean");
    b.set_sensitive(false);
    let size = widgets::label("Measuring…", "dim");
    let control = widgets::hbox(12);
    control.append(&size);
    control.append(&b);
    // The mockup keeps each row to a few words; what it does is on hover.
    let (short, about) = match desc.split_once('|') {
        Some((s, a)) => (s, a),
        None => ("", desc),
    };
    let r = widgets::row(title, short, Some(control.upcast_ref()));
    if !about.is_empty() {
        r.set_tooltip_text(Some(about));
    }
    g.add(&r);
    let (b2, size2) = (b.clone(), size.clone());
    cmd::background(measure, move |bytes| {
        if bytes < (1 << 20) {
            size2.set_text("Nothing to free");
        } else {
            size2.set_text(&format!("Frees {}", bytes_text(bytes)));
            b2.set_sensitive(true);
        }
    });
    b.connect_clicked(move |b| {
        b.set_sensitive(false);
        clean(b.clone());
    });
}

/// Run a root helper cleanup, then say how it went.
fn helper(args: &'static [&'static str], done: &'static str, button: gtk::Button) {
    if !accounts::helper_installed() {
        window::toast("Settings' system helper isn't installed. Reinstall Settings to add it.");
        button.set_sensitive(true);
        return;
    }
    cmd::background(
        move || accounts::helper(args, None),
        move |r| match r {
            Ok(_) => {
                window::toast(done);
                window::rebuild_if_built("disks");
            }
            Err(e) => {
                window::toast(&format!("{e:#}"));
                button.set_sensitive(true);
            }
        },
    );
}

pub fn build(page: &Page) {
    let g = page.group("Space");
    // Each filesystem that's mounted, once.
    let mut seen = Vec::new();
    for d in udisks::load().unwrap_or_default() {
        for p in &d.parts {
            let c = p.content();
            let Some(m) = c.mounts.first() else { continue };
            if seen.contains(&c.path) {
                continue;
            }
            seen.push(c.path.clone());
            let Some((used, size)) = udisks::used(m) else { continue };
            if size == 0 {
                continue;
            }
            // The mockup's line: where it's mounted, a bar, and what's free.
            let r = widgets::row(
                &glib_escape(m),
                &udisks::fs_name(&c.fs),
                Some(&meter(used as f64 / size as f64, &format!("{} free", bytes_text(size.saturating_sub(used))))),
            );
            r.set_tooltip_text(Some(&format!("{} · {} used of {}", p.title(), bytes_text(used), bytes_text(size))));
            g.add(&r);
        }
    }

    // The three biggest here, the rest a level down, and the home folder in Files.
    let g = page.group("Biggest folders in your home");
    let list = widgets::vbox(0);
    list.append(&widgets::row("Measuring…", "", None));
    g.add(&list);
    let open = widgets::text_button("Open");
    open.connect_clicked(|_| cmd::spawn(&["xdg-open", &paths::home().to_string_lossy()]));
    g.add(&widgets::row("Open in Files", "", Some(open.upcast_ref())));
    let home = paths::home();
    let l2 = list.clone();
    cmd::background(
        move || cleanup::largest(&home, 10),
        move |found| {
            while let Some(c) = l2.first_child() {
                l2.remove(&c);
            }
            let top = found.first().map(|f| f.1).unwrap_or(1).max(1);
            let row = |path: &str, size: u64| {
                let name =
                    std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(path.to_string());
                let r = widgets::row(&glib_escape(&name), "", Some(&meter(size as f64 / top as f64, &bytes_text(size))));
                r.set_tooltip_text(Some(path));
                r
            };
            for (path, size) in found.iter().take(3) {
                l2.append(&row(path, *size));
            }
            if found.len() > 3 {
                let all = found.clone();
                let (r, _) = widgets::nav_row(None, "More folders", "", &(found.len() - 3).to_string(), move || {
                    let all = all.clone();
                    widgets::subpage("Biggest folders in your home", 600, move |p| {
                        let g = p.group("");
                        for (path, size) in &all {
                            let open = widgets::text_button("Open");
                            let p2 = path.clone();
                            open.connect_clicked(move |_| cmd::spawn(&["xdg-open", &p2]));
                            let end = widgets::hbox(12);
                            end.append(&meter(*size as f64 / top as f64, &bytes_text(*size)));
                            end.append(&open);
                            g.add(&widgets::row(&glib_escape(path), "", Some(end.upcast_ref())));
                        }
                    });
                });
                l2.append(&r);
            }
        },
    );
    widgets::keywords("disk usage space largest biggest folders du");

    let g = page.group("Clean up");
    omarchy_rows(&g);
    let trash = paths::home().join(".local/share/Trash");
    let t2 = trash.clone();
    cleanup_row(
        &g,
        "Trash",
        "|Files you deleted in Files.",
        move || cleanup::folder_size(&t2),
        move |b| {
            let t = trash.clone();
            cmd::background(
                move || {
                    for sub in ["files", "info", "expunged"] {
                        let dir = t.join(sub);
                        let _ = std::fs::remove_dir_all(&dir);
                        let _ = std::fs::create_dir_all(&dir);
                    }
                },
                move |_| {
                    window::toast("Trash emptied.");
                    b.set_sensitive(false);
                },
            );
        },
    );
    let thumbs = paths::home().join(".cache/thumbnails");
    let th2 = thumbs.clone();
    cleanup_row(
        &g,
        "Thumbnail cache",
        "|Small pictures of your files; they're made again as needed.",
        move || cleanup::folder_size(&th2),
        move |b| {
            let t = thumbs.clone();
            cmd::background(
                move || std::fs::remove_dir_all(&t),
                move |_| {
                    window::toast("Thumbnails cleared.");
                    b.set_sensitive(false);
                },
            );
        },
    );
    old_snapshots(&g);
    let (r, _) = widgets::nav_row(None, "Snapshots", "On System → Updates", "", || window::navigate("updates"));
    g.add(&r);
    widgets::keywords("clean cleanup free space cache pacman orphans journal logs trash thumbnails snapshots");
}

/// Snapshots from before the last two weeks, but never the newest.
fn old_snapshots(g: &widgets::Group) {
    use crate::platform::snapshots;
    const DAYS: i64 = 14;
    let (r, b) = widgets::button_row("Old system snapshots", "Looking…", "Clean", |_| {});
    r.set_tooltip_text(Some(
        "Deletes the snapshots older than two weeks. The newest one always stays, for going back after a bad update.",
    ));
    b.set_sensitive(false);
    g.add(&r);
    widgets::keywords("snapper snapshots generations old space free restore points");
    snapshots::load(move |list| {
        let say = |text: &str| {
            if let Some(d) = crate::platform::pages::description_of(r.upcast_ref()) {
                d.set_text(text);
            }
        };
        let list = match list {
            Ok(l) => l,
            Err(e) => return say(&format!("They can't be listed: {e}")),
        };
        let cutoff = gtk::glib::real_time() / 1_000_000 - DAYS * 86_400;
        let old: Vec<u32> = list.iter().skip(1).filter(|s| s.created < cutoff).map(|s| s.number).collect();
        say(&format!("{} kept · {} older than two weeks", list.len() - old.len(), old.len()));
        b.set_sensitive(!old.is_empty() && !crate::platform::busy());
        b.connect_clicked(move |b| {
            b.set_sensitive(false);
            snapshots::delete(old.clone(), |_| window::rebuild_if_built("disks"));
        });
    });
}

/// A bar of how full, with the amount after it, as the mockup's space rows.
fn meter(fraction: f64, text: &str) -> gtk::Widget {
    let b = widgets::hbox(12);
    let bar = gtk::LevelBar::for_interval(0.0, 1.0);
    bar.set_value(fraction.clamp(0.0, 1.0));
    bar.set_size_request(150, -1);
    bar.set_valign(gtk::Align::Center);
    bar.add_css_class("part-usage");
    b.append(&bar);
    let l = widgets::label(text, "dim");
    l.set_width_chars(10);
    l.set_xalign(1.0);
    b.append(&l);
    b.upcast()
}

fn glib_escape(s: &str) -> String {
    gtk::glib::markup_escape_text(s).to_string()
}

/// Omarchy's system cleanup: pacman's cache, orphaned packages and old logs, through the
/// root helper.
pub(crate) fn omarchy_rows(g: &widgets::Group) {
    if let (_, Some(notice)) = super::accounts::helper_notice("disks", "cleaning the package cache and logs") {
        g.top(&notice);
    }
    cleanup_row(
        g,
        "Package cache",
        "|Downloaded copies of packages: keeps the newest of each, for going back after a bad update.",
        cleanup::package_cache,
        |b| helper(&["clean-pkg-cache"], "Package cache cleaned.", b),
    );
    cleanup_row(
        g,
        "Packages nothing needs",
        "|Installed to support other packages that are gone now.",
        || cleanup::orphans().1,
        |b| {
            let names = cleanup::orphans().0;
            if names.is_empty() {
                window::toast("There are none now.");
                return;
            }
            let shown = names.iter().take(12).cloned().collect::<Vec<_>>().join(", ");
            let more = if names.len() > 12 { format!(" and {} more", names.len() - 12) } else { String::new() };
            let b2 = b.clone();
            window::toast_action(&format!("Remove {shown}{more}?"), "Remove", move || {
                helper(&["remove-orphans"], "Removed.", b2.clone())
            });
            b.set_sensitive(true);
        },
    );
    cleanup_row(
        g,
        "Old system logs",
        "Journal|Keeps the newest 200 MB of the system journal.",
        || cleanup::journal_extra(200 << 20),
        |b| helper(&["vacuum-journal", "200M"], "Old logs removed.", b),
    );
}
