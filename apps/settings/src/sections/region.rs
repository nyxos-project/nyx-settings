//! Names and facts Time & Language shows besides what the page itself works out
//! (`platform::region`): zones and languages as people call them, when the clocks change,
//! and adding a language.

use crate::sections::accounts::run_admin;
use crate::widgets;
use gtk::glib;
use gtk::prelude::*;
use std::collections::HashMap;

/// A locale's language and country, from its definition in `/usr/share/i18n/locales`:
/// `de_DE.utf8` is "German · Germany". The code itself when there's no definition.
pub(crate) fn locale_name(l: &str) -> String {
    let (base, modifier) = match l.split_once('.') {
        Some((b, rest)) => (b.to_string(), rest.split_once('@').map(|(_, m)| format!("@{m}")).unwrap_or_default()),
        None => (l.to_string(), String::new()),
    };
    let text = std::fs::read_to_string(format!("/usr/share/i18n/locales/{base}{modifier}"))
        .or_else(|_| std::fs::read_to_string(format!("/usr/share/i18n/locales/{base}")))
        .unwrap_or_default();
    let field = |key: &str| {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(key).filter(|r| r.starts_with([' ', '\t'])))
            .map(|v| v.trim().trim_matches('"').to_string())
            .filter(|v| !v.is_empty())
    };
    match (field("language"), field("territory")) {
        (Some(lang), Some(land)) => {
            format!("{lang} · {land}{}", if modifier.is_empty() { String::new() } else { format!(" ({})", &modifier[1..]) })
        }
        (Some(lang), None) => lang,
        _ => l.to_string(),
    }
}

/// A zone's city and region: `America/Argentina/Buenos_Aires` is "Buenos Aires · Argentina".
pub(crate) fn zone_name(zone: &str) -> String {
    let parts: Vec<String> = zone.split('/').map(|p| p.replace('_', " ")).collect();
    match parts.as_slice() {
        [] => zone.to_string(),
        [one] => one.clone(),
        [.., region, city] => format!("{city} · {region}"),
    }
}

/// Every legacy zone name and the zone it stands for.
pub(crate) fn zone_links() -> HashMap<String, String> {
    std::fs::read_to_string("/usr/share/zoneinfo/tzdata.zi")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix("L "))
        .filter_map(|l| l.split_once(' ').map(|(target, alias)| (alias.to_string(), target.to_string())))
        .collect()
}

/// A time zone by its name, if the system knows it.
fn time_zone(zone: &str) -> Option<glib::TimeZone> {
    let tz = glib::TimeZone::new(Some(zone));
    (tz.identifier() == zone).then_some(tz)
}

/// The time now in `zone`.
fn now_in(zone: &str) -> Option<glib::DateTime> {
    glib::DateTime::now(&time_zone(zone)?).ok()
}

/// When the clocks last changed or next change in `zone`, within a few weeks: "clocks went
/// back an hour on 1 November".
pub(crate) fn clock_change(zone: &str) -> Option<String> {
    let now = now_in(zone)?;
    let offset = |d: &glib::DateTime| d.utc_offset().as_seconds();
    let at = |days: i32| now.add_days(days).ok();
    let phrase = |before: i64, after: i64, day: &glib::DateTime, past: bool| {
        let diff = after - before;
        let amount = if diff.abs() == 3600 { "an hour".to_string() } else { format!("{} minutes", diff.abs() / 60) };
        let way = match (diff > 0, past) {
            (true, true) => "went forward",
            (true, false) => "go forward",
            (false, true) => "went back",
            (false, false) => "go back",
        };
        format!("clocks {way} {amount} on {}", day.format("%-d %B").map(|s| s.to_string()).unwrap_or_default())
    };
    for d in 1..=21 {
        let (a, b) = (at(-d)?, at(-d + 1)?);
        if offset(&a) != offset(&b) {
            return Some(phrase(offset(&a), offset(&b), &b, true));
        }
    }
    for d in 0..30 {
        let (a, b) = (at(d)?, at(d + 1)?);
        if offset(&a) != offset(&b) {
            return Some(phrase(offset(&a), offset(&b), &b, false));
        }
    }
    None
}

/// A keyboard layout's name (`us` is "English (US)"), from XKB's list.
pub(crate) fn layout_name(code: &str) -> String {
    let text = std::fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst").unwrap_or_default();
    let names: Vec<String> = code
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(|c| {
            text.lines()
                .skip_while(|l| l.trim() != "! layout")
                .skip(1)
                .take_while(|l| !l.starts_with('!'))
                .find_map(|l| {
                    l.trim().split_once(char::is_whitespace).filter(|(k, _)| *k == c).map(|(_, n)| n.trim().to_string())
                })
                .unwrap_or_else(|| c.to_string())
        })
        .collect();
    names.join(", ")
}

/// The languages this computer can build: (`de_DE.UTF-8 UTF-8`, its name), from `SUPPORTED`.
fn supported() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_to_string("/usr/share/i18n/SUPPORTED")
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| l.ends_with(" UTF-8"))
        .map(|l| (l.to_string(), l.split_whitespace().next().unwrap_or(l).to_string()))
        .map(|(entry, code)| {
            let name = locale_name(&code);
            (entry, if name == code { code } else { format!("{name} ({code})") })
        })
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

pub(crate) fn add_language() {
    widgets::subpage("Add a language", 560, |page| {
        let g = page.group("Add a language");
        g.note("It's built for this computer, then you can choose it under Language.");
        let options = supported();
        if !options.is_empty() {
            let dd = widgets::dropdown(&options, "");
            dd.set_enable_search(true);
            let add = gtk::Button::with_label("Add");
            add.add_css_class("suggested-action");
            let opts = options.clone();
            let d2 = dd.clone();
            add.connect_clicked(move |_| {
                if let Some((entry, _)) = opts.get(d2.selected() as usize) {
                    run_admin(&["enable-locale", entry], None, "Language added", "region");
                }
            });
            let controls = widgets::hbox(8);
            controls.append(&dd);
            controls.append(&add);
            g.add(&widgets::row("Language", "Type to search the list.", Some(controls.upcast_ref())));
        }
        let (r, _) = widgets::entry_row(
            "Or type it",
            "As it appears in /usr/share/i18n/SUPPORTED, like de_DE.UTF-8 UTF-8. Press Enter.",
            "",
            "de_DE.UTF-8 UTF-8",
            |t| {
                let t = t.trim().to_string();
                if !t.is_empty() {
                    run_admin(&["enable-locale", &t], None, "Language added", "region");
                }
            },
        );
        g.add(&r);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_read_as_places() {
        assert_eq!(zone_name("America/Argentina/Buenos_Aires"), "Buenos Aires · Argentina");
        assert_eq!(zone_name("UTC"), "UTC");
    }
}
