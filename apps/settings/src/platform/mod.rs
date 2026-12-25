//! What Settings does through Omarchy: its scripts, its shell and its root helper, and the
//! pages built on them (Accounts, Updates, Software, Services, Boot & Sign-in, Time &
//! Language, Lock Screen), with the sidebar they sit in.

pub mod accounts;
pub mod home;
pub mod layout;
pub mod lock;
pub mod pages;
pub mod pending;
pub mod region;
pub mod snapshots;
pub mod splash;
pub mod system;
pub mod updates;
pub mod users;
pub mod views;
pub mod widgets;

use crate::backend::accounts as acc;
use crate::sections::accounts::run_admin;
use anyhow::Result;

pub use layout::{colour_group, group_blurb, off_sidebar};
pub use system::busy;

/// The tab a page opens under, for a page that has none of its own (a drill-in).
pub fn parent_tab(id: &str) -> Option<&'static str> {
    layout::parent(id)
}

/// Whether system changes can be made from `section`, and a notice to show when they
/// can't yet (the root helper isn't set up).
pub fn system_notice(section: &'static str, what: &str) -> (bool, Option<gtk::Box>) {
    crate::sections::accounts::helper_notice(section, what)
}

/// What logind does for a lid or button event (`key` is one of `[Login]`'s).
pub fn set_power(key: &str, action: &str, section: &'static str) {
    run_admin(&["logind", key, action], None, "Saved", section);
}

/// How long suspend-then-hibernate sleeps before hibernating, in seconds.
pub fn set_hibernate_delay(secs: &str, section: &'static str) {
    run_admin(&["sleep-delay", secs], None, "Saved", section);
}

pub fn suspend_available() -> bool {
    crate::cmd::run(&["omarchy-toggle-enabled", "suspend-off"]).is_err()
}

pub fn hibernation_available() -> bool {
    crate::cmd::run(&["omarchy-hibernation-available"]).is_ok()
}

/// Whether the printing service (CUPS) is on: Omarchy starts it from its socket when
/// something prints.
pub fn printing_on() -> bool {
    ["cups.socket", "cups.service"]
        .iter()
        .any(|unit| crate::cmd::output(&["systemctl", "is-active", unit]).is_some_and(|s| s == "active"))
}

/// Turn the printing service (CUPS) on or off.
pub fn set_printing(on: bool, section: &'static str) {
    run_admin(
        &["managed-service", "printing", if on { "1" } else { "0" }],
        None,
        if on { "Printing is on" } else { "Printing is off" },
        section,
    );
}

/// Add a driverless printer (`queue` is its CUPS name).
pub fn printer_add(queue: &str, uri: &str, section: &'static str) {
    run_admin(&["printer-add", queue, uri], None, "Printer added", section);
}

pub fn printer_remove(queue: &str, section: &'static str) {
    run_admin(&["printer-remove", queue], None, "Printer removed", section);
}

pub fn printer_set_uri(queue: &str, uri: &str, section: &'static str) {
    run_admin(&["printer-set-uri", queue, uri], None, "Printer updated", section);
}

/// `package` isn't installed: offer it. Whether to go ahead anyway.
pub fn provide_tool(package: &'static str) -> bool {
    crate::window::toast_action(&format!("This needs {package}, which isn't installed."), "Install", move || {
        in_terminal(&format!("sudo pacman -S --needed -- {package}"))
    });
    false
}

/// Whether system changes can be made now.
pub fn system_ready() -> bool {
    acc::helper_installed()
}

// Mounts: blocking, for a background thread.

pub fn mount_add_drive(id: &str, uuid: &str, dir: &str, fs: &str, options: &str) -> Result<String> {
    acc::helper(&["mount-add-drive", id, uuid, dir, fs, options], None)
}

/// `login` is a share's user, password and domain on three lines (empty for a guest).
pub fn mount_add_network(id: &str, fstype: &str, source: &str, dir: &str, options: &str, login: &str) -> Result<String> {
    acc::helper(&["mount-add-net", id, fstype, source, dir, options], Some(login))
}

pub fn mount_remove(id: &str) -> Result<String> {
    acc::helper(&["mount-remove", id], None)
}

/// Try a share before adding it.
pub fn mount_test(fstype: &str, source: &str, options: &str, login: &str) -> Result<String> {
    acc::helper(&["mount-test", fstype, source, options], Some(login))
}

/// The power profiles power-profiles-daemon offers, power saver first, from
/// `powerprofilesctl list`.
pub fn power_profiles() -> Vec<String> {
    parse_profiles(&crate::cmd::output(&["powerprofilesctl", "list"]).unwrap_or_default())
}

fn parse_profiles(list: &str) -> Vec<String> {
    let mut out: Vec<String> = list
        .lines()
        .filter_map(|l| {
            let name = l.trim().trim_start_matches('*').trim().strip_suffix(':')?;
            (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| name.to_string())
        })
        .collect();
    out.reverse();
    out
}

/// Where the profile for each power source (`ac`, `battery`) is kept.
pub fn power_profile_state_dir() -> std::path::PathBuf {
    std::env::var_os("OMARCHY_POWERPROFILES_STATE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::paths::state_home().join("omarchy/powerprofiles"))
}

/// Save the profile for a power source, and switch to it when that source is in use.
pub fn set_power_profile(source: &str, profile: &str, in_use: bool) -> Result<()> {
    if in_use {
        return crate::cmd::run(&["omarchy-powerprofiles-set", source, profile]).map(|_| ());
    }
    crate::cmd::atomic_write(&power_profile_state_dir().join(source), format!("{profile}\n"))
}

pub fn battery_present() -> bool {
    crate::cmd::output(&["omarchy-battery-present"]).is_some() || std::path::Path::new("/sys/class/power_supply/BAT0").exists()
}

/// The battery as `key\tvalue` lines: state, time, percentage, rate, size (and threshold).
pub fn battery_shell() -> String {
    crate::cmd::output(&["omarchy-battery-status", "--shell"]).unwrap_or_default()
}

/// The screen's brightness in percent, when it can be set.
pub fn brightness() -> Option<f64> {
    crate::cmd::output(&["omarchy-brightness-display", "--no-osd"]).and_then(|s| s.trim().parse::<f64>().ok())
}

pub fn set_brightness(percent: i64) {
    crate::cmd::spawn(&["omarchy-brightness-display", "--no-osd", &format!("{percent}%")]);
}

/// The command that locks the screen now.
pub fn lock_command() -> &'static [&'static str] {
    &["omarchy-system-lock"]
}

/// The session's end: `logout`, `reboot` or `shutdown`.
pub fn session_command(what: &str) -> &'static [&'static str] {
    match what {
        "logout" => &["omarchy-system", "logout"],
        "reboot" => &["omarchy-system", "reboot"],
        _ => &["omarchy-system", "shutdown"],
    }
}

/// Run `command` (a shell line) in Omarchy's floating terminal.
pub fn in_terminal(command: &str) {
    crate::cmd::spawn(&["omarchy-launch-floating-terminal-with-presentation", command]);
}

#[cfg(test)]
mod power_tests {
    #[test]
    fn profiles_from_powerprofilesctl() {
        let list = "  performance:\n    CpuDriver:\tintel_pstate\n\n* balanced:\n    CpuDriver:\tintel_pstate\n\n  power-saver:\n    PlatformDriver:\tplaceholder\n";
        assert_eq!(super::parse_profiles(list), vec!["power-saver", "balanced", "performance"]);
        assert!(super::parse_profiles("").is_empty());
    }
}

#[cfg(test)]
mod command_tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    /// Words in the code that look like Omarchy's commands and aren't.
    const OTHER: &[&str] = &[
        "omarchy-action",             // the app name its notifications carry
        "omarchy-default",            // omarchy-default-*
        "omarchy-emacs",              // a package
        "omarchy-floating-workspace", // a window tag
        "omarchy-install-dictation",  // …-voxtype, …-hex, …-superwhisper
        "omarchy-popups",             // --use-omarchy-popups
        "omarchy-remove-dictation",
        "omarchy-settings", // a package
        "omarchy-settings-backup", // a file format
    ];

    fn commands(dir: &Path, found: &mut BTreeSet<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                commands(&path, found);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                for (at, _) in text.match_indices("omarchy-") {
                    let word: String =
                        text[at..].chars().take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-').collect();
                    found.insert(word.trim_end_matches('-').to_string());
                }
            }
        }
    }

    #[test]
    fn every_omarchy_command_used_exists() {
        if !Path::new("/usr/bin/omarchy-version").exists() {
            return;
        }
        let mut found = BTreeSet::new();
        commands(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert!(found.len() > 50);
        let missing: Vec<&String> = found
            .iter()
            .filter(|c| c.as_str() != "omarchy" && !OTHER.contains(&c.as_str()) && !Path::new("/usr/bin").join(c).exists())
            .collect();
        assert!(missing.is_empty(), "Omarchy has no {missing:?}");
    }
}
