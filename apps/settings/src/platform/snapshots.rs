//! The system's snapshots (snapper's, which Omarchy makes before each update): what's
//! there, making and deleting one, and going back to one. They cover the system, not
//! your home folder.

use super::system::{busy, set_busy};
use crate::backend::accounts as acc;
use crate::{cmd, window};
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub number: u32,
    /// Seconds since the epoch.
    pub created: i64,
    /// Omarchy's version when it was made, or what the person called it.
    pub description: String,
}

impl Snapshot {
    /// "Omarchy 4.6.3-1", or its own words.
    pub fn title(&self) -> String {
        match self.description.trim() {
            "" => format!("Snapshot {}", self.number),
            d if d.starts_with(|c: char| c.is_ascii_digit()) => format!("Omarchy {d}"),
            d => d.to_string(),
        }
    }
}

thread_local! {
    /// The last list read, so a page can draw before it's asked again.
    static LAST: RefCell<Option<Vec<Snapshot>>> = const { RefCell::new(None) };
}

/// The list as last read, newest first.
pub fn known() -> Vec<Snapshot> {
    LAST.with(|l| l.borrow().clone()).unwrap_or_default()
}

/// Read the list, then `then` with it (or why it couldn't be read).
pub fn load(then: impl FnOnce(Result<Vec<Snapshot>, String>) + 'static) {
    cmd::background(
        || acc::snapshots_json().map_err(|e| e.to_string()).and_then(|t| parse(&t).ok_or("the list couldn't be read".into())),
        move |r| {
            if let Ok(list) = &r {
                LAST.with(|l| *l.borrow_mut() = Some(list.clone()));
            }
            then(r);
        },
    );
}

/// `snapper --jsonout list`, newest first. Number 0 is the running system.
fn parse(text: &str) -> Option<Vec<Snapshot>> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut list: Vec<Snapshot> = v
        .as_object()?
        .values()
        .next()?
        .as_array()?
        .iter()
        .filter_map(|s| {
            let number = u32::try_from(s["number"].as_u64()?).ok().filter(|n| *n > 0)?;
            let created = seconds(s["date"].as_str().unwrap_or_default()).unwrap_or(0);
            Some(Snapshot { number, created, description: s["description"].as_str().unwrap_or_default().to_string() })
        })
        .collect();
    list.sort_by_key(|s| std::cmp::Reverse(s.number));
    Some(list)
}

/// `2026-12-23 09:15:02`, local time.
fn seconds(date: &str) -> Option<i64> {
    let n: Vec<i32> = date.split(['-', ' ', ':']).filter_map(|p| p.parse().ok()).collect();
    let [y, mo, d, h, mi, s] = n[..] else { return None };
    gtk::glib::DateTime::from_local(y, mo, d, h, mi, s as f64).ok().map(|d| d.to_unix())
}

/// Whether a snapshot can be started once from here; Limine's are picked in its menu.
pub fn starts_from_here() -> bool {
    cmd::output(&["omarchy-boot-backend"]).is_some_and(|b| b == "systemd-boot")
}

/// Go back to a snapshot. It opens a terminal, which explains, asks, and restarts.
pub fn go_back(number: u32) {
    super::in_terminal(&if starts_from_here() {
        format!("omarchy-snapshot restore {number}")
    } else {
        "omarchy-snapshot restore".to_string()
    });
}

/// Make one now, in a terminal (it asks for your password).
pub fn create() {
    super::in_terminal("omarchy-snapshot create");
}

pub fn delete(numbers: Vec<u32>, then: impl FnOnce(bool) + 'static) {
    if busy() {
        return window::toast("Another system change is still running.");
    }
    set_busy(true);
    cmd::background(
        move || {
            for n in &numbers {
                acc::helper(&["snapshot-delete", &n.to_string()], None).map_err(|e| e.to_string())?;
            }
            Ok::<usize, String>(numbers.len())
        },
        move |r| {
            set_busy(false);
            window::toast(&match &r {
                Ok(1) => "Snapshot deleted".to_string(),
                Ok(n) => format!("{n} snapshots deleted"),
                Err(e) => e.clone(),
            });
            then(r.is_ok());
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snappers_list_reads_newest_first_without_the_running_system() {
        let text = r#"{"root": [
            {"subvolume": "/", "number": 0, "date": "", "description": "current"},
            {"subvolume": "/", "number": 41, "date": "2026-12-20 10:00:00", "description": "4.6.2-1"},
            {"subvolume": "/", "number": 42, "date": "2026-12-23 09:15:02", "description": "Before the driver"}]}"#;
        let list = parse(text).unwrap();
        assert_eq!(list.iter().map(|s| s.number).collect::<Vec<_>>(), [42, 41]);
        assert_eq!(list[0].title(), "Before the driver");
        assert_eq!(list[1].title(), "Omarchy 4.6.2-1");
        assert!(list[0].created > list[1].created);
        assert!(parse("No permissions.").is_none());
    }
}
