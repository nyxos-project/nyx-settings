//! The system settings pages collect and apply together: what they are now, read from the
//! running system, and the changes, which the root helper makes one after another with a
//! single password.

use crate::backend::{accounts as acc, passwd};
use crate::{cmd, window};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

pub use crate::backend::managed::{GROUPS, SERVICES};

/// One requested change.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Hostname(String),
    TimeZone(String),
    Locale(String),
    /// XKB layouts, the first one first (`us,de`).
    KeyboardLayout(String),
    /// A theme's id, or `None` to follow the desktop's.
    BootTheme(Option<String>),
    LoginTheme(Option<String>),
    /// One of [`SERVICES`].
    Service {
        name: String,
        enabled: bool,
    },
    GroupMember {
        group: String,
        user: String,
        member: bool,
    },
    PersonAdmin {
        name: String,
        admin: bool,
    },
    FullName {
        user: String,
        full_name: String,
    },
}

/// What the system is set to now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemSettings {
    pub hostname: String,
    pub time_zone: String,
    pub locale: String,
    pub keyboard_layout: String,
    /// The boot and sign-in screens' own themes, where they have one.
    pub boot_theme: Option<String>,
    pub login_theme: Option<String>,
    /// [`SERVICES`] and whether each is on.
    pub services: BTreeMap<String, bool>,
    /// [`GROUPS`] and who's in each.
    pub groups: BTreeMap<String, BTreeSet<String>>,
    /// Administrators.
    pub admins: BTreeSet<String>,
    pub full_names: BTreeMap<String, String>,
}

/// `KEY=value` from a shell-style file, without its quotes.
fn field(text: &str, key: &str) -> String {
    text.lines()
        .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim().trim_matches('"').to_string())
        .unwrap_or_default()
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The zone `/etc/localtime` points at.
fn time_zone() -> String {
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|l| l.to_string_lossy().split_once("zoneinfo/").map(|(_, z)| z.to_string()))
        .unwrap_or_else(|| "UTC".into())
}

pub fn settings() -> SystemSettings {
    let files = cmd::output(&["systemctl", "list-unit-files", "--plain", "--no-legend", "--no-pager"]).unwrap_or_default();
    let (users, groups) = (passwd::users(), passwd::groups());
    let screens = super::splash::chosen();
    SystemSettings {
        hostname: read("/proc/sys/kernel/hostname").trim().to_string(),
        time_zone: time_zone(),
        locale: field(&read("/etc/locale.conf"), "LANG"),
        keyboard_layout: field(&read("/etc/vconsole.conf"), "XKBLAYOUT"),
        boot_theme: screens.boot,
        login_theme: screens.login,
        services: SERVICES.iter().map(|s| (s.name.to_string(), s.on(&files))).collect(),
        groups: GROUPS
            .iter()
            .filter_map(|(name, _)| {
                let g = groups.iter().find(|g| g.name == *name)?;
                Some((name.to_string(), g.members.iter().cloned().collect()))
            })
            .collect(),
        admins: users.iter().filter(|u| u.is_human() && acc::is_admin(u, &groups)).map(|u| u.name.clone()).collect(),
        full_names: users.iter().filter(|u| u.is_human()).map(|u| (u.name.clone(), u.full_name.clone())).collect(),
    }
}

fn request(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

/// The locale's line in `/etc/locale.gen`: `en_GB.UTF-8 UTF-8`.
fn locale_entry(locale: &str) -> String {
    let charset = locale.split_once('.').map_or("ISO-8859-1", |(_, c)| c.split('@').next().unwrap_or(c));
    format!("{locale} {charset}")
}

/// The helper requests that make `changes`, in order. The boot and sign-in screens are
/// one request, with `now` for the one that isn't changing.
fn requests(changes: &[Change], now: &SystemSettings) -> Result<Vec<Vec<String>>, String> {
    let mut out = Vec::new();
    let (mut boot, mut login, mut screens) = (now.boot_theme.clone(), now.login_theme.clone(), false);
    for c in changes {
        match c {
            Change::Hostname(v) => out.push(request(&["set-hostname", v])),
            Change::TimeZone(v) => out.push(request(&["set-timezone", v])),
            Change::Locale(v) => {
                // Built first, when this computer doesn't have it yet.
                if !super::region::installed(v) {
                    out.push(request(&["enable-locale", &locale_entry(v)]));
                }
                out.push(request(&["set-locale", v]));
            }
            Change::KeyboardLayout(v) => out.push(request(&["set-keyboard", v])),
            Change::BootTheme(v) => (boot, screens) = (v.clone(), true),
            Change::LoginTheme(v) => (login, screens) = (v.clone(), true),
            Change::Service { name, enabled } => {
                out.push(request(&["managed-service", name, if *enabled { "1" } else { "0" }]));
            }
            Change::GroupMember { group, user, member } => {
                out.push(request(&[if *member { "add-member" } else { "remove-member" }, user, group]));
            }
            Change::PersonAdmin { name, admin } => {
                out.push(request(&[if *admin { "add-member" } else { "remove-member" }, name, "wheel"]));
            }
            Change::FullName { user, full_name } => out.push(request(&["set-fullname", user, full_name])),
        }
    }
    if screens {
        out.push(super::splash::request(boot.as_deref(), login.as_deref())?);
    }
    // Joining a service's group needs the group, which its package makes.
    out.sort_by_key(|r| matches!(r[0].as_str(), "add-member" | "remove-member"));
    Ok(out)
}

/// What puts `changes` back as they were in `before`.
pub fn reversed(changes: &[Change], before: &SystemSettings) -> Vec<Change> {
    changes
        .iter()
        .map(|c| match c {
            Change::Hostname(_) => Change::Hostname(before.hostname.clone()),
            Change::TimeZone(_) => Change::TimeZone(before.time_zone.clone()),
            Change::Locale(_) => Change::Locale(before.locale.clone()),
            Change::KeyboardLayout(_) => Change::KeyboardLayout(before.keyboard_layout.clone()),
            Change::BootTheme(_) => Change::BootTheme(before.boot_theme.clone()),
            Change::LoginTheme(_) => Change::LoginTheme(before.login_theme.clone()),
            Change::Service { name, .. } => {
                Change::Service { name: name.clone(), enabled: before.services.get(name).copied().unwrap_or(false) }
            }
            Change::GroupMember { group, user, .. } => Change::GroupMember {
                group: group.clone(),
                user: user.clone(),
                member: before.groups.get(group).is_some_and(|m| m.contains(user)),
            },
            Change::PersonAdmin { name, .. } => Change::PersonAdmin { name: name.clone(), admin: before.admins.contains(name) },
            Change::FullName { user, .. } => {
                Change::FullName { user: user.clone(), full_name: before.full_names.get(user).cloned().unwrap_or_default() }
            }
        })
        // An empty value was never set, so there's nothing to go back to.
        .filter(|c| !matches!(c, Change::Locale(v) | Change::KeyboardLayout(v) | Change::Hostname(v) if v.is_empty()))
        .collect()
}

thread_local! {
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Whether a system change or an update is running.
pub fn busy() -> bool {
    BUSY.with(Cell::get)
}

pub fn set_busy(on: bool) {
    BUSY.with(|b| b.set(on));
}

/// Why it failed, and whether some of it was done first (`batch-done N`, then the reason).
fn failure(text: &str, total: usize) -> String {
    let Some((first, why)) = text.split_once('\n') else { return text.to_string() };
    let Some(done) = first.trim().strip_prefix("batch-done ").and_then(|n| n.parse::<usize>().ok()) else {
        return text.to_string();
    };
    let why = why.trim().trim_end_matches('.');
    match done {
        0 => format!("Nothing changed. {why}"),
        n => format!("{n} of {total} steps were done, then it stopped. {why}"),
    }
}

/// Make the changes, saying nothing: the caller shows how it went.
pub fn apply_quiet(changes: Vec<Change>, then: impl FnOnce(Result<(), String>) + 'static) {
    if changes.is_empty() {
        return;
    }
    if busy() {
        return then(Err("Another system change is still running.".into()));
    }
    if acc::helper_state() != acc::HelperState::Ready {
        return then(Err("Settings' system helper needs setting up first: see the note at the top of this page.".into()));
    }
    set_busy(true);
    cmd::background(
        move || {
            let list = requests(&changes, &settings())?;
            let json = serde_json::to_string(&list).map_err(|e| e.to_string())?;
            acc::helper(&["batch"], Some(&json)).map(|_| ()).map_err(|e| failure(&e.to_string(), list.len()))
        },
        move |r| {
            set_busy(false);
            cmd::forget_ahead();
            then(r);
        },
    );
}

/// Make the changes, with a toast saying how it went.
pub fn apply(changes: Vec<Change>, done: &'static str, then: impl FnOnce(bool) + 'static) {
    apply_quiet(changes, move |r| {
        match &r {
            Ok(()) => window::toast(done),
            Err(e) => window::toast(e),
        }
        then(r.is_ok());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> SystemSettings {
        SystemSettings {
            hostname: "hades".into(),
            time_zone: "Europe/Lisbon".into(),
            services: [("docker".to_string(), true)].into(),
            admins: ["ken".to_string()].into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_service_is_installed_before_anyone_joins_its_group() {
        let list = requests(
            &[
                Change::GroupMember { group: "incus-admin".into(), user: "sam".into(), member: true },
                Change::Service { name: "incus".into(), enabled: true },
            ],
            &now(),
        )
        .unwrap();
        assert_eq!(list[0], ["managed-service", "incus", "1"]);
        assert_eq!(list[1], ["add-member", "sam", "incus-admin"]);
    }

    #[test]
    fn undo_goes_back_to_what_was_there() {
        let changes = [
            Change::Hostname("styx".into()),
            Change::Service { name: "docker".into(), enabled: false },
            Change::PersonAdmin { name: "sam".into(), admin: true },
            // Never set, so nothing to go back to.
            Change::KeyboardLayout("de".into()),
        ];
        assert_eq!(
            reversed(&changes, &now()),
            [
                Change::Hostname("hades".into()),
                Change::Service { name: "docker".into(), enabled: true },
                Change::PersonAdmin { name: "sam".into(), admin: false },
            ]
        );
    }

    #[test]
    fn a_failure_says_how_far_it_got() {
        assert_eq!(failure("batch-done 0\nno network.", 2), "Nothing changed. no network");
        assert_eq!(failure("batch-done 1\nno network", 3), "1 of 3 steps were done, then it stopped. no network");
        assert_eq!(failure("Canceled", 2), "Canceled");
    }

    #[test]
    fn locales_name_their_charset() {
        assert_eq!(locale_entry("en_GB.UTF-8"), "en_GB.UTF-8 UTF-8");
    }
}
