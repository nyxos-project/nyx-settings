//! System › Updates: what has updates, by kind (the system, applications, developer
//! tools, firmware) and one by one, each kind's update setting, the history, and the
//! snapshots to go back to. `backend::upgrades` does the looking and updating.

use super::snapshots::{self, Snapshot};
use super::system::{busy, set_busy};
use super::{home, in_terminal, pages};
use crate::backend::upgrades::{self, Entry, Status, Target};
use crate::sketch;
use crate::widgets::{self, Page};
use crate::{cmd, window};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The kinds, in order: its id, its title, and what it covers.
const KINDS: [(&str, &str, &str); 4] = [
    ("system", "System", "Omarchy, its packages and the ones from the AUR. They update together, after a snapshot."),
    ("apps", "Applications", "Your Flatpaks, each updated on its own, and the Nyx apps."),
    ("tools", "Developer Tools", "The tools mise and uv installed for you, coding agents among them."),
    ("firmware", "Firmware", "From fwupd and LVFS, for devices that support it. Firmware can't be undone."),
];

/// `4 min`, `42 s`.
fn took(secs: u64) -> String {
    if secs < 60 { format!("{secs} s") } else { format!("{} min", (secs + 30) / 60) }
}

/// What came of an update, in one line.
fn describe(e: &Entry) -> String {
    match (e.changes.is_empty(), e.error.is_empty()) {
        (true, true) => "Everything is up to date".into(),
        (true, false) => e.error.clone(),
        (false, false) => format!("Partly updated. {}", e.error),
        (false, true) => {
            let names: Vec<&str> = e.changes.iter().map(|c| c.name.as_str()).collect();
            format!("Updated {}", home::names(&names))
        }
    }
}

/// Look at everything again, then update what's waiting: all of it, or one kind.
pub fn update_kind(kind: Option<&'static str>) {
    if busy() {
        return window::toast("Another system change is still running.");
    }
    window::toast("Looking for updates…");
    cmd::background(
        || upgrades::check(false),
        move |s| {
            let list = s.targets.into_iter().filter(|t| kind.is_none_or(|k| t.kind == k)).collect();
            update(list, kind.and_then(|k| KINDS.iter().find(|x| x.0 == k)).map_or("Everything", |k| k.1));
        },
    );
}

/// Update these. The ones that need no password update here; the system, the Nyx apps and
/// firmware go on in a terminal, after what the system's part changes has been shown.
fn update(list: Vec<Target>, request: &str) {
    if busy() {
        return window::toast("Another system change is still running.");
    }
    let waiting: Vec<Target> = list.into_iter().filter(|t| t.available.is_some() || t.from == "nyx").collect();
    let request = request.to_string();
    let system: Vec<&Target> = waiting.iter().filter(|t| t.kind == "system").collect();
    // Building the Nyx apps again takes a while: only when they were asked for.
    if waiting.iter().all(|t| t.from == "nyx") && request == "Everything" || waiting.is_empty() {
        return window::toast("Everything is up to date");
    }
    if system.is_empty() {
        return run(waiting, &request);
    }
    let text = describe_system(&system, waiting.len() - system.len());
    let _ = crate::dialog::ask_window("Update the system?", &text, Vec::new(), "Update", None, move |_, _| {
        run(waiting.clone(), &request);
        None
    });
}

/// What the system's part of an update changes, for the dialog.
fn describe_system(system: &[&Target], others: usize) -> String {
    let packages: Vec<&&Target> = system.iter().filter(|t| t.from != "omarchy").collect();
    let mut lines = vec![format!("{} package{} change:", packages.len(), if packages.len() == 1 { "" } else { "s" })];
    for t in packages.iter().take(12) {
        let (from, to) = (t.installed.as_deref().unwrap_or(""), t.available.as_deref().unwrap_or(""));
        lines.push(format!("  {}: {from} → {to}", t.name));
    }
    if packages.len() > 12 {
        lines.push(format!("  and {} more", packages.len() - 12));
    }
    lines.push("A snapshot is made first, and a terminal shows the progress.".into());
    if system.iter().any(|t| t.restart) {
        lines.push("Restart the computer afterwards: the kernel or the graphics driver changes.".into());
    }
    if others > 0 {
        lines.push(format!("Your own apps and tools update too ({others})."));
    }
    lines.join("\n")
}

fn run(list: Vec<Target>, request: &str) {
    let terminal = upgrades::terminal_command(&list);
    let here: Vec<Target> = list.into_iter().filter(|t| upgrades::unattended(t) || t.from == "settings").collect();
    if let Some(command) = &terminal {
        in_terminal(command);
    }
    if here.is_empty() {
        return;
    }
    set_busy(true);
    window::toast("Updating…");
    let request = request.to_string();
    cmd::background(
        move || {
            let own = here.iter().any(|t| t.from == "settings").then(crate::backend::updates::update_settings);
            let mut e = upgrades::update(&here, &request);
            match own {
                Some(Err(why)) => e.error = format!("{} Settings: {why:#}", e.error).trim().to_string(),
                Some(Ok(())) => e.changes.push(upgrades::Changed { name: "Settings".into(), ..Default::default() }),
                None => {}
            }
            e
        },
        |e| {
            set_busy(false);
            window::toast(&describe(&e));
            window::rebuild("updates");
            window::rebuild_if_built("software");
        },
    );
}

/// How a target is updated, in a few words.
fn how(t: &Target) -> &'static str {
    match t.from {
        "omarchy" | "pacman" => "From Arch and Omarchy",
        "aur" => "Built from the AUR",
        "flatpak" => "Your Flatpak",
        "flatpak-system" => "A Flatpak for everyone",
        "nyx" => "Built again from the latest source",
        "mise" => "Your mise tools",
        "uv" => "Your uv tools",
        "fwupd" => "Firmware",
        _ => "",
    }
}

/// The update settings a kind can have.
fn policies(kind: &str) -> Vec<(String, String)> {
    let mut v = vec![
        ("off".to_string(), "Don't check".to_string()),
        ("check".to_string(), "Only check".to_string()),
        ("notify".to_string(), "Notify me".to_string()),
    ];
    // The system and firmware are never installed unattended.
    if matches!(kind, "apps" | "tools") {
        v.push(("auto".to_string(), "Automatically".to_string()));
    }
    v
}

/// Change the update settings, saying so only when it doesn't work.
fn set(change: impl FnOnce(&mut upgrades::Config) + Send + 'static) {
    cmd::background(
        move || upgrades::set_config(change).map_err(|e| format!("{e:#}")),
        |r| {
            if let Err(e) = r {
                window::toast(&format!("Couldn't save: {e}"));
            }
        },
    );
}

/// The last check, once it's back.
type Checked = Rc<RefCell<Option<Rc<Status>>>>;

/// Put back the last install, removal or update of your own apps and tools.
pub(super) fn undo_button(section: &'static str) -> gtk::Button {
    let last = upgrades::undoable();
    let undo = widgets::confirm_button("Undo your last app change", "Undo your last app change?", move |b| {
        b.set_sensitive(false);
        cmd::background(
            || upgrades::undo().map_err(|e| format!("{e:#}")),
            move |r| {
                window::toast(&match r {
                    Ok(names) => format!("{names}: back as before the last change."),
                    Err(e) => format!("It couldn't be put back: {e}"),
                });
                window::rebuild(section);
            },
        );
    });
    undo.set_sensitive(last.is_some());
    undo.set_tooltip_text(Some(&match last {
        Some(e) => format!("{}, {}", e.request, short_date(e.time)),
        None => "No Flatpak or developer tool was changed from Settings yet".into(),
    }));
    undo.add_css_class("nx2-link");
    undo.set_valign(gtk::Align::Start);
    undo
}

/// What a kind has, in a line: what's waiting, or that it's up to date.
fn kind_summary(s: &Status, kind: &str, policy: &str) -> (String, bool) {
    if policy == "off" {
        return ("Not checked (its update setting is Don't check).".into(), false);
    }
    let list: Vec<&Target> = s.targets.iter().filter(|t| t.kind == kind).collect();
    let news: Vec<&&Target> = list.iter().filter(|t| t.available.is_some()).collect();
    let restart = if news.iter().any(|t| t.restart) { " · restart needed" } else { "" };
    let text = match news.as_slice() {
        [one] => format!("{} {}{restart}", one.name, one.available.as_deref().unwrap_or("")),
        [] if kind == "firmware" && !s.fwupd => "Firmware updates need fwupd, under Services.".into(),
        [] if kind == "firmware" && list.is_empty() => "No device here gets firmware through fwupd.".into(),
        // The mirrors couldn't be asked: not "up to date".
        [] if kind == "system" && !s.notes.is_empty() => "Couldn't be checked right now.".into(),
        [] if kind != "system" && list.iter().all(|t| !t.checkable) => "Nothing here yet.".into(),
        [] => "Up to date.".into(),
        many => format!("{} with updates{restart}", many.len()),
    };
    (text, !news.is_empty())
}

/// One kind on a page of its own: everything in it, each with its own Update.
fn kind_page(kind: &'static str, title: &'static str, what: &'static str, checked: Checked) {
    widgets::subpage(title, 600, move |p| {
        let g = p.group(title);
        g.note(what);
        let Some(s) = checked.borrow().clone() else {
            g.note("Still checking for updates. Open this again in a moment.");
            return;
        };
        let (summary, has) = kind_summary(&s, kind, upgrades::config().policy(kind));
        let list: Vec<Target> = s.targets.iter().filter(|t| t.kind == kind).cloned().collect();
        let button = update_button(list.clone(), title);
        button.set_visible(has && !busy());
        g.add(&widgets::row(&format!("All {}", title.to_lowercase()), &summary, Some(button.upcast_ref())));
        for t in &list {
            g.add(&target_row(t));
        }
        widgets::forget_rows(&p.body);
    });
}

/// Update these; firmware asks once more, since it can't be undone.
fn update_button(list: Vec<Target>, request: &str) -> gtk::Button {
    let request = request.to_string();
    if list.iter().any(|t| t.kind == "firmware") {
        return widgets::confirm_button("Update", "Can't be undone. Update?", move |_| {
            window::toast("Keep the computer on and plugged in.");
            update(list.clone(), &request);
        });
    }
    let b = widgets::text_button("Update");
    b.connect_clicked(move |_| update(list.clone(), &request));
    b
}

/// A system on the timeline: its dot on the line, and its card.
#[derive(Clone, Copy, PartialEq)]
enum Dot {
    /// After the waiting update.
    Next,
    Running,
    Earlier,
    /// "N earlier snapshots".
    More,
}

fn timeline_node(kind: Dot, up: Rc<Cell<bool>>, down: bool, body: &impl IsA<gtk::Widget>) -> (gtk::Box, gtk::DrawingArea) {
    let row = widgets::hbox(10);
    row.add_css_class("nx2-upd-node");
    let rail = gtk::DrawingArea::new();
    rail.set_content_width(22);
    rail.set_draw_func(move |_, cr, w, h| {
        let p = sketch::pal();
        let (x, y) = (w as f64 / 2.0, if kind == Dot::More { 12.0 } else { 24.0 });
        sketch::set(cr, p.dim, 0.35);
        cr.set_line_width(2.0);
        cr.move_to(x, if up.get() { 0.0 } else { y });
        cr.line_to(x, if down { h as f64 } else { y });
        let _ = cr.stroke();
        let green = (0.33, 0.78, 0.45);
        match kind {
            Dot::Next => {
                cr.set_dash(&[3.0, 2.5], 0.0);
                sketch::set(cr, p.accent, 1.0);
                cr.arc(x, y, 9.0, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();
                cr.set_dash(&[], 0.0);
                sketch::set(cr, p.bg, 1.0);
                cr.arc(x, y, 5.5, 0.0, std::f64::consts::TAU);
                let _ = cr.fill_preserve();
                sketch::set(cr, p.accent, 1.0);
                let _ = cr.stroke();
            }
            Dot::Running => {
                sketch::set(cr, green, 0.3);
                cr.arc(x, y, 9.0, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                sketch::set(cr, green, 1.0);
                cr.arc(x, y, 6.0, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            }
            Dot::Earlier | Dot::More => {
                let r = if kind == Dot::More { 3.0 } else { 5.5 };
                sketch::set(cr, p.bg, 1.0);
                cr.arc(x, y, r, 0.0, std::f64::consts::TAU);
                let _ = cr.fill_preserve();
                sketch::set(cr, p.dim, 0.9);
                cr.set_line_width(1.8);
                let _ = cr.stroke();
            }
        }
    });
    row.append(&rail);
    body.set_hexpand(true);
    row.append(body);
    (row, rail)
}

/// A system's card: its version, when, what's special about it, and a button.
fn system_card(title: &str, when: &str, pills: &[gtk::Label], button: Option<&gtk::Widget>, lines: &[&str]) -> gtk::Box {
    let c = widgets::vbox(4);
    c.add_css_class("preview-card");
    c.add_css_class("nx2-upd-gen");
    let top = widgets::hbox(8);
    top.append(&widgets::label(title, "nx2-upd-gen-title"));
    let w = widgets::label(when, "nx2-dim");
    w.set_valign(gtk::Align::Center);
    top.append(&w);
    for p in pills {
        top.append(p);
    }
    let gap = widgets::hbox(0);
    gap.set_hexpand(true);
    top.append(&gap);
    if let Some(b) = button {
        b.set_valign(gtk::Align::Center);
        top.append(b);
    }
    c.append(&top);
    for l in lines {
        let l = widgets::label(l, "nx2-dim");
        l.set_wrap(true);
        c.append(&l);
    }
    c
}

/// "Go back to this" for a snapshot, and deleting it.
fn snapshot_buttons(s: &Snapshot) -> gtk::Box {
    let line = widgets::hbox(6);
    let n = s.number;
    let back = widgets::confirm_button("Go back to this", &format!("Go back to snapshot {n}?"), move |_| snapshots::go_back(n));
    back.set_tooltip_text(Some(if snapshots::starts_from_here() {
        "A terminal asks for your password, then restarts into it. Your files stay."
    } else {
        "A terminal opens the list of snapshots to restore. You can also start one from the boot menu. Your files stay."
    }));
    let delete = widgets::icon_button("user-trash-symbolic", "Delete this snapshot");
    delete.add_css_class("flat");
    delete.connect_clicked(move |b| {
        b.set_sensitive(false);
        let b = b.clone();
        snapshots::delete(vec![n], move |ok| {
            b.set_sensitive(true);
            if ok {
                window::rebuild("updates");
            }
        });
    });
    for b in [&back, &delete] {
        b.set_sensitive(!busy());
        line.append(b);
    }
    line
}

/// The snapshots under the running system, newest first.
fn fill_timeline(rows: &gtk::Box, list: Result<Vec<Snapshot>, String>) {
    pages::clear(rows);
    const SHOWN: usize = 6;
    let list = match list {
        Ok(l) if !l.is_empty() => l,
        other => {
            let text = match other {
                Ok(_) => "No snapshots yet. One is made before each system update.".to_string(),
                Err(e) => format!("The snapshots can't be listed: {e}."),
            };
            let l = widgets::label(&text, "nx2-dim");
            l.set_wrap(true);
            l.add_css_class("nx2-upd-more");
            rows.append(&timeline_node(Dot::More, Rc::new(Cell::new(true)), false, &l).0);
            return;
        }
    };
    let more = list.len().saturating_sub(SHOWN);
    for (i, s) in list.iter().take(SHOWN).enumerate() {
        let buttons = snapshot_buttons(s);
        let card = system_card(&s.title(), &short_date(s.created), &[], Some(buttons.upcast_ref()), &[]);
        card.set_tooltip_text(Some(&format!("Snapshot {}", s.number)));
        let last = i + 1 == list.len().min(SHOWN) && more == 0;
        rows.append(&timeline_node(Dot::Earlier, Rc::new(Cell::new(true)), !last, &card).0);
    }
    if more > 0 {
        let b = pages::link(&format!("{more} earlier snapshot{}", if more == 1 { "" } else { "s" }));
        b.set_halign(gtk::Align::Start);
        let all = list.clone();
        b.connect_clicked(move |_| {
            let all = all.clone();
            widgets::subpage("Snapshots", 620, move |p| {
                let g = p.group("");
                for s in &all {
                    g.add(&widgets::row(
                        &s.title(),
                        &format!("{} · snapshot {}", date(s.created), s.number),
                        Some(snapshot_buttons(s).upcast_ref()),
                    ));
                }
                widgets::forget_rows(&p.body);
            });
        });
        rows.append(&timeline_node(Dot::More, Rc::new(Cell::new(true)), false, &b).0);
    }
}

/// System › Updates: what's waiting and the four kinds beside the system's snapshots.
pub fn page(page: &Page) {
    let checked: Checked = Rc::default();
    let config = upgrades::config();
    if let (_, Some(notice)) = super::system_notice("updates", "Listing and deleting snapshots") {
        page.body.append(&notice);
    }

    // The picture: the running system, what an update makes of it, and the snapshots.
    let pv = page.split();
    let column = pages::preview_column(&pv);
    let create = widgets::text_button("Create snapshot");
    create.set_tooltip_text(Some("Save the system as it is now, in a terminal that asks for your password"));
    create.connect_clicked(|_| snapshots::create());
    let (head, _, _) = pages::preview_head(
        "Snapshots",
        "Each system update makes one first. Going back undoes the update; your files stay.",
        &[create.upcast_ref()],
    );
    column.append(&head);
    let timeline = widgets::vbox(0);
    timeline.add_css_class("nx2-upd-timeline");
    let next = widgets::vbox(0);
    timeline.append(&next);
    let has_next = Rc::new(Cell::new(false));
    let version = home::version();
    let card = system_card(&version, "", &[pages::pill("Running", "ok")], None, &[]);
    card.add_css_class("nx2-upd-running");
    let (node, first_rail) = timeline_node(Dot::Running, has_next.clone(), true, &card);
    timeline.append(&node);
    let rows = widgets::vbox(0);
    timeline.append(&rows);
    column.append(&timeline);
    let known = snapshots::known();
    if !known.is_empty() {
        fill_timeline(&rows, Ok(known));
    }
    snapshots::load(move |list| fill_timeline(&rows, list));
    let foot = pv.foot("dialog-information-symbolic", "Your own apps and tools have their own history.");
    pages::foot_end(&foot, &undo_button("updates"));

    // Each kind with its button (filled in once checked), automatic updates, and the
    // history. Each kind's row opens everything in it.
    let g = page.group("");
    let mut kinds: Vec<(&'static str, &'static str, gtk::Label, gtk::Button)> = Vec::new();
    for (kind, title, what) in KINDS {
        let short = match kind {
            "apps" => "Apps",
            "tools" => "Developer tools",
            _ => title,
        };
        let b = widgets::text_button("Check");
        b.set_sensitive(false);
        let r = widgets::row(short, "Checking…", Some(b.upcast_ref()));
        r.set_tooltip_text(Some(what));
        r.add_css_class("nav-row");
        let c = checked.clone();
        widgets::opens(&r, move || kind_page(kind, title, what, c.clone()));
        widgets::keywords("update upgrade check install firmware apps tools system packages pacman aur flatpak mise uv");
        let summary = pages::description_of(r.upcast_ref()).unwrap_or_else(|| gtk::Label::new(None));
        g.add(&r);
        kinds.push((kind, title, summary, b));
    }
    let auto = config.check && config.policy("apps") == "auto" && config.policy("tools") == "auto";
    let (r, _) = widgets::switch_row("Automatic updates", "", auto, |on| {
        set(move |c| {
            for kind in ["apps", "tools"] {
                c.policies.insert(kind.into(), if on { "auto" } else { "notify" }.into());
            }
            // Nothing installs itself without the daily check.
            c.check |= on;
        });
    });
    r.set_tooltip_text(Some(
        "Flatpaks and developer tools install by themselves, once a day. The system and firmware always ask first.",
    ));
    widgets::keywords("automatic updates install auto");
    g.add(&r);
    let (r, _) = widgets::nav_row(None, "History", "What was updated, and when", "", || {
        widgets::subpage("Update history", 620, history);
    });
    widgets::keywords("update history log rollback undo previous snapshot revert recovery");
    g.add(&r);

    // Everything at once, when it was checked, and the settings.
    let kinds_group = g;
    let g = page.group("More");
    let everything = widgets::text_button("Update");
    everything.set_sensitive(!busy());
    everything.connect_clicked(|_| update_kind(None));
    let r = widgets::row("Update everything", "Checking for updates…", Some(everything.upcast_ref()));
    let title = pages::description_of(r.upcast_ref()).unwrap_or_else(|| gtk::Label::new(None));
    widgets::keywords("update upgrade everything omarchy-update");
    g.add(&r);
    let mark = gtk::Image::from_icon_name("dialog-warning-symbolic");
    let check = widgets::text_button("Check now");
    check.set_sensitive(false);
    check.connect_clicked(|b| {
        b.set_sensitive(false);
        FORCE.with(|f| f.set(true));
        window::rebuild("updates");
    });
    let end = widgets::hbox(10);
    mark.set_visible(false);
    end.append(&mark);
    end.append(&check);
    let r = widgets::row("Last checked", "Checking for updates…", Some(end.upcast_ref()));
    let checked_text = pages::description_of(r.upcast_ref()).unwrap_or_else(|| gtk::Label::new(None));
    g.add(&r);
    let notes = widgets::label("", "group-note");
    notes.set_wrap(true);
    notes.set_visible(false);
    g.top(&notes);
    let said = [
        if config.check { "Daily check" } else { "No daily check" }.to_string(),
        if config.notify { "notify" } else { "no notifications" }.to_string(),
        if config.install_at.is_empty() { "at any time".into() } else { format!("at {}", config.install_at) },
    ];
    let (r, _) = widgets::nav_row(None, "Update settings", &said.join(" · "), "", || {
        widgets::subpage("Update settings", 600, settings);
    });
    widgets::keywords("automatic updates check notify metered firmware schedule time night policy");
    g.add(&r);
    let (r, _) = widgets::nav_row(None, "Update channel and maintenance", "On Software", "", || window::navigate("software"));
    widgets::keywords("channel stable edge maintenance keyring");
    g.add(&r);

    let force = FORCE.with(|f| f.replace(false));
    cmd::background(
        move || upgrades::check(force),
        move |s| {
            check.set_sensitive(!busy());
            let when = if s.checked > 0 { format!("Checked {}", short_date(s.checked)) } else { "Not checked yet".into() };
            checked_text.set_text(&if s.offline {
                format!("{when}. There's no network connection, so this is that check's.")
            } else {
                when
            });
            // Only a check that fell short needs a mark.
            mark.set_visible(s.offline || !s.notes.is_empty());
            let mut waiting = 0;
            for &(kind, title, ref summary, ref button) in &kinds {
                let policy = config.policy(kind);
                let (text, has) = kind_summary(&s, kind, policy);
                // A few words on the row; all of it on hover.
                summary.set_text(text.split(". ").next().unwrap_or(&text).trim_end_matches('.'));
                summary.set_tooltip_text(Some(&text));
                button.set_sensitive(!busy());
                if has {
                    summary.add_css_class("nx2-upd-has");
                    button.set_label(if kind == "firmware" { "Install" } else { "Update" });
                    if kind == "system" {
                        button.add_css_class("suggested-action");
                    }
                    let list: Vec<Target> =
                        s.targets.iter().filter(|t| t.kind == kind && t.available.is_some()).cloned().collect();
                    button.connect_clicked(move |_| update(list.clone(), title));
                    waiting += s.waiting(kind);
                } else {
                    button.connect_clicked(|b| {
                        b.set_sensitive(false);
                        FORCE.with(|f| f.set(true));
                        window::rebuild("updates");
                    });
                }
            }
            let extensions = crate::backend::updates::cached().extensions.len();
            if extensions > 0 {
                waiting += extensions;
                kinds_group.add(
                    &widgets::nav_row(None, "Extensions", &format!("{extensions} waiting"), "", || window::navigate("about")).0,
                );
            }
            let restart = s.targets.iter().any(|t| t.available.is_some() && t.restart);
            let after = if waiting > 0 && restart { " · a restart after" } else { "" };
            title.set_text(&match waiting {
                0 => "Everything is up to date".to_string(),
                1 => format!("1 update is ready{after}"),
                n => format!("{n} updates are ready{after}"),
            });
            if !s.notes.is_empty() {
                notes.set_text(&s.notes.join("\n"));
                notes.set_visible(true);
            }
            // The system after the update.
            let packages = s.waiting("system");
            if packages > 0 {
                let omarchy = s.targets.iter().find(|t| t.from == "omarchy").and_then(|t| t.available.clone());
                let what = match &omarchy {
                    Some(_) => format!("Omarchy and {} package{}", packages - 1, if packages == 2 { "" } else { "s" }),
                    None => format!("{packages} package{}", if packages == 1 { "" } else { "s" }),
                };
                let mut after = format!("{version} is kept as a snapshot");
                if restart {
                    after.push_str(", and a restart finishes it");
                }
                after.push('.');
                let card =
                    system_card("After this update", "", &[pages::pill("Snapshot first", "accent")], None, &[&what, &after]);
                card.add_css_class("nx2-upd-next");
                next.append(&timeline_node(Dot::Next, Rc::new(Cell::new(false)), true, &card).0);
                has_next.set(true);
                first_rail.queue_draw();
            }
            *checked.borrow_mut() = Some(Rc::new(s));
        },
    );
}

thread_local! {
    /// Check now was pressed: ask the mirrors again when the page is drawn.
    static FORCE: Cell<bool> = const { Cell::new(false) };
}

/// One thing that can be updated: its versions, how it's updated, and its own button.
fn target_row(t: &Target) -> gtk::Box {
    let state = match (&t.installed, &t.available) {
        (Some(a), Some(b)) => format!("{a} → {b}"),
        (None, Some(b)) => format!("→ {b}"),
        (Some(a), None) => format!("{a}, up to date"),
        (None, None) => "Checked when it updates".into(),
    };
    let desc = match how(t) {
        "" => state,
        h => format!("{state} · {h}"),
    };
    let own = t.kind != "system" && (t.available.is_some() || !t.checkable) && !busy();
    let control = own.then(|| update_button(vec![t.clone()], &t.name));
    let r = widgets::row(&t.name, &desc, control.as_ref().map(|b| b.upcast_ref()));
    if t.kind == "system" && t.restart {
        widgets::tag_row(&r, "Restart");
    } else if t.kind == "system" {
        widgets::tag_row(&r, "With the system update");
    }
    r
}

pub(super) fn short_date(secs: i64) -> String {
    gtk::glib::DateTime::from_unix_local(secs).map(|d| crate::units::clock(&d, "%-d %b, {}")).unwrap_or_default()
}

fn date(secs: i64) -> String {
    gtk::glib::DateTime::from_unix_local(secs).map(|d| crate::units::clock(&d, "%-d %b %Y, {}")).unwrap_or_default()
}

/// One update in the history, as a row; its packages on hover.
fn history_row(e: &Entry) -> gtk::Box {
    let n = e.changes.len();
    let what = match (n, e.error.is_empty()) {
        (0, false) => format!("Failed: {}", e.error),
        (0, true) => "Already up to date".to_string(),
        (1, _) => match (&e.changes[0].from, &e.changes[0].to) {
            (Some(a), Some(b)) => format!("{} {a} → {b}", e.changes[0].name),
            _ => e.changes[0].name.clone(),
        },
        (n, true) => format!("{n} changed"),
        (n, false) => format!("{n} changed, then it failed: {}", e.error),
    };
    let duration = if e.seconds > 0 { format!(" · {}", took(e.seconds)) } else { String::new() };
    let r = widgets::row(&e.request, &format!("{}{duration} · {what}", date(e.time)), None);
    if n > 1 {
        let mut lines: Vec<String> = e
            .changes
            .iter()
            .take(30)
            .map(|c| format!("{} {} → {}", c.name, c.from.as_deref().unwrap_or(""), c.to.as_deref().unwrap_or("")))
            .collect();
        if n > 30 {
            lines.push(format!("and {} more", n - 30));
        }
        r.set_tooltip_text(Some(&lines.join("\n")));
    }
    if !e.error.is_empty() {
        widgets::tag_row(&r, "Failed");
    }
    r
}

/// What's waiting to update, for Software's overview: each target's name and kind, and
/// when it was checked.
pub fn waiting(done: impl FnOnce(Vec<(String, &'static str)>, i64) + 'static) {
    cmd::background(
        || upgrades::check(false),
        move |s| {
            let mut list: Vec<(String, &'static str)> =
                s.targets.iter().filter(|t| t.available.is_some()).map(|t| (t.name.clone(), t.kind)).collect();
            list.extend(crate::backend::updates::cached().extensions.iter().map(|e| (e.to_string(), "extension")));
            done(list, s.checked);
        },
    );
}

/// The last `n` updates that changed something: what changed, and when.
pub fn recent(n: usize) -> Vec<(String, i64)> {
    upgrades::history(n * 3)
        .into_iter()
        .filter(|e| !e.changes.is_empty())
        .take(n)
        .map(|e| {
            let names: Vec<&str> = e.changes.iter().map(|c| c.name.as_str()).collect();
            (home::names(&names), e.time)
        })
        .collect()
}

/// The last few updates, the system's and your apps', and all of them in a dialog.
fn history(page: &Page) {
    let list = upgrades::history(6);
    let g = page.group("Update History");
    if list.is_empty() {
        g.note("Nothing has been updated yet.");
        return;
    }
    for e in &list {
        g.add(&history_row(e));
    }
    let (r, _) = widgets::button_row("All updates", "The last 100, newest first.", "View All", |_| {
        let (dialog, card) = widgets::dialog("Update History", 620);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_min_content_height(420);
        scroll.set_propagate_natural_height(true);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.add_css_class("settings-card");
        for e in upgrades::history(100) {
            list.append(&history_row(&e));
        }
        widgets::forget_rows(&list);
        scroll.set_child(Some(&list));
        card.append(&scroll);
        dialog.present();
    });
    g.add(&r);
    widgets::forget_rows(&page.body);
}

/// The daily check and what it does.
fn settings(page: &Page) {
    let config = upgrades::config();
    // What each kind does when there's an update.
    let g = page.group("When there's an update");
    for (kind, title, what) in KINDS {
        let (r, _) = widgets::choice_row(title, what, policies(kind), config.policy(kind), move |id| {
            set(move |c| {
                c.policies.insert(kind.into(), id);
            })
        });
        g.add(&r);
    }
    let g = page.group("Update Settings");
    type Field = fn(&mut upgrades::Config) -> &mut bool;
    let rows: [(&str, &str, bool, Field); 4] = [
        (
            "Check daily",
            "Look for updates once a day, in the background. Without it, nothing is announced or installed by itself.",
            config.check,
            |c| &mut c.check,
        ),
        ("Notify", "Notifications for updates, automatic installs and failures, once per update.", config.notify, |c| {
            &mut c.notify
        }),
        (
            "Check on metered connections",
            "Otherwise the daily check and automatic installs wait for a connection that isn't metered.",
            config.check_on_metered,
            |c| &mut c.check_on_metered,
        ),
        ("Include firmware", "Checks ask fwupd too. Firmware is only ever updated when you choose to.", config.firmware, |c| {
            &mut c.firmware
        }),
    ];
    for (title, desc, now, field) in rows {
        let (r, _) = widgets::switch_row(title, desc, now, move |on| set(move |c| *field(c) = on));
        g.add(&r);
    }
    let mut times = vec![(String::new(), "Any time".to_string())];
    times.extend((0..24).map(|h| (format!("{h:02}:00"), format!("At {h:02}:00"))));
    let (r, _) = widgets::choice_row(
        "Time of the daily check",
        "What's set to install automatically installs then too. Running apps keep going and use the new version when reopened.",
        times,
        &config.install_at,
        |t| set(move |c| c.install_at = t),
    );
    g.add(&r);
    widgets::forget_rows(&page.body);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::upgrades::Changed;

    fn target(kind: &'static str, from: &'static str, available: Option<&str>) -> Target {
        Target {
            id: "zed".into(),
            name: "Zed".into(),
            kind,
            from,
            installed: Some("1".into()),
            available: available.map(str::to_string),
            checkable: true,
            restart: false,
        }
    }

    #[test]
    fn outcomes_read_as_one_line() {
        let changed = Changed { name: "Zed".into(), ..Default::default() };
        let mut e = Entry { changes: vec![changed], ..Default::default() };
        assert_eq!(describe(&e), "Updated Zed");
        e.error = "ruff: no network".into();
        assert_eq!(describe(&e), "Partly updated. ruff: no network");
        assert_eq!(describe(&Entry::default()), "Everything is up to date");
    }

    #[test]
    fn a_kinds_line_says_whats_waiting() {
        let s =
            Status { targets: vec![target("apps", "flatpak", Some("2")), target("tools", "mise", None)], ..Default::default() };
        assert_eq!(kind_summary(&s, "apps", "notify"), ("Zed 2".to_string(), true));
        assert_eq!(kind_summary(&s, "tools", "notify"), ("Up to date.".to_string(), false));
        assert!(!kind_summary(&s, "apps", "off").1);
        // Mirrors that didn't answer aren't "up to date".
        let s = Status { notes: vec!["Package mirrors couldn't be reached".into()], ..s };
        assert_eq!(kind_summary(&s, "system", "notify").0, "Couldn't be checked right now.");
    }

    #[test]
    fn the_system_update_lists_versions_first() {
        let t = target("system", "pacman", Some("2"));
        let text = describe_system(&[&t], 3);
        assert!(text.starts_with("1 package change:\n  Zed: 1 → 2\n"));
        assert!(text.ends_with("(3)."));
    }
}
