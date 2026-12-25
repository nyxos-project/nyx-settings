//! What's installed beyond what Omarchy includes: yours (Flatpaks, web and terminal
//! apps, developer tools, Nyx apps) and everyone's (packages and system Flatpaks). No GTK.

use super::upgrades::{self, Changed, Entry};
use crate::cmd;
use anyhow::{Result, bail};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Repository,
    Aur,
    Flatpak,
    SystemFlatpak,
    Mise,
    Uv,
    Nyx,
    Web,
    Terminal,
}

impl From {
    pub fn words(self) -> &'static str {
        match self {
            From::Repository => "Arch and Omarchy",
            From::Aur => "The AUR",
            From::Flatpak | From::SystemFlatpak => "Flatpak",
            From::Mise => "mise",
            From::Uv => "uv",
            From::Nyx => "Nyx",
            From::Web => "Web app",
            From::Terminal => "Terminal app",
        }
    }

    pub fn updates(self) -> &'static str {
        match self {
            From::Repository | From::Aur => "With the system",
            From::Flatpak | From::SystemFlatpak => "With Applications",
            From::Mise | From::Uv => "With Developer Tools",
            From::Nyx => "With the Nyx apps",
            From::Web => "By itself: it's a website",
            From::Terminal => "With the program it opens",
        }
    }

    /// How it's installed in a terminal.
    pub fn command(self, id: &str) -> String {
        match self {
            From::Repository => format!("sudo pacman -S {id}"),
            From::Aur => format!("yay -S {id}"),
            From::Flatpak => format!("flatpak install --user {id}"),
            From::SystemFlatpak => format!("flatpak install {id}"),
            From::Mise => format!("mise use -g {id}"),
            From::Uv => format!("uv tool install {id}"),
            From::Nyx => format!("nyx install {}", id.trim_start_matches("nyx-")),
            From::Web => "omarchy-webapp-install".into(),
            From::Terminal => "omarchy-tui-install".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    /// A package's or tool's name, a Flatpak's id, or a launcher's file name.
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub from: From,
    /// Where a Flatpak came from (`flathub`).
    pub origin: String,
}

#[derive(Debug, Default)]
pub struct Installed {
    pub yours: Vec<App>,
    pub everyones: Vec<App>,
}

/// Every package Omarchy's own lists name: what comes with it.
fn included() -> HashSet<String> {
    let dir = std::env::var_os("OMARCHY_PATH").map_or_else(|| "/usr/share/omarchy".into(), std::path::PathBuf::from);
    std::fs::read_dir(dir.join("install"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".packages"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .flat_map(|t| t.lines().map(|l| l.split('#').next().unwrap_or("").trim().to_string()).collect::<Vec<_>>())
        .filter(|l| !l.is_empty())
        .collect()
}

/// `NAME VERSION` lines, without the packages Omarchy includes.
fn parse_packages(text: &str, foreign: &HashSet<&str>, included: &HashSet<String>) -> Vec<App> {
    text.lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(n, _)| !included.contains(*n))
        .map(|(n, v)| App {
            id: n.into(),
            name: n.into(),
            version: Some(v.into()),
            from: if foreign.contains(n) { From::Aur } else { From::Repository },
            origin: String::new(),
        })
        .collect()
}

/// `ID\tNAME\tVERSION\tINSTALLATION\tORIGIN`, by line.
fn parse_flatpaks(text: &str) -> Vec<App> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').map(str::trim).collect();
            let [id, name, version, place, origin] = f[..] else { return None };
            Some(App {
                id: id.into(),
                name: if name.is_empty() { id } else { name }.into(),
                version: (!version.is_empty()).then(|| version.into()),
                from: if place == "user" { From::Flatpak } else { From::SystemFlatpak },
                origin: origin.into(),
            })
        })
        .collect()
}

/// Read it all. Blocking, about as long as pacman and mise take to answer.
pub fn installed() -> Installed {
    let mut out = Installed::default();
    let foreign = cmd::output(&["pacman", "-Qqm"]).unwrap_or_default();
    let foreign: HashSet<&str> = foreign.lines().collect();
    let packages = cmd::output(&["pacman", "-Qe"]).unwrap_or_default();
    out.everyones = parse_packages(&packages, &foreign, &included());
    if cmd::present("flatpak") {
        let columns = "--columns=application,name,version,installation,origin";
        for app in parse_flatpaks(&cmd::output(&["flatpak", "list", "--app", columns]).unwrap_or_default()) {
            if app.from == From::Flatpak { &mut out.yours } else { &mut out.everyones }.push(app);
        }
    }
    for l in crate::sections::software::launchers() {
        out.yours.push(App {
            id: l.id.clone(),
            name: l.name.clone(),
            version: None,
            from: if l.is_web() { From::Web } else { From::Terminal },
            origin: String::new(),
        });
    }
    for (id, name, version, uv) in upgrades::tools() {
        out.yours.push(App { id, name, version, from: if uv { From::Uv } else { From::Mise }, origin: String::new() });
    }
    // The Nyx apps built into your home folder; packaged ones are in the list above.
    for (_, name, program, _) in crate::sections::nyx::apps().filter(|a| crate::sections::nyx::installed(a.2)) {
        out.yours.push(App {
            id: program.to_string(),
            name: format!("Nyx {name}"),
            version: None,
            from: From::Nyx,
            origin: String::new(),
        });
    }
    for list in [&mut out.yours, &mut out.everyones] {
        list.sort_by_key(|a| a.name.to_lowercase());
    }
    out
}

/// What removes a package, a system Flatpak or a Nyx app, in a terminal that asks for
/// what it needs.
pub fn terminal_removal(app: &App) -> Option<String> {
    let id = cmd::shell_quote(&app.id);
    match app.from {
        From::Repository | From::Aur => Some(format!("sudo pacman -Rns -- {id}")),
        From::SystemFlatpak => Some(format!("flatpak uninstall --system {id}")),
        From::Nyx => Some(format!("nyx uninstall {}", cmd::shell_quote(app.id.trim_start_matches("nyx-")))),
        _ => None,
    }
}

/// Remove one of your own apps, and note it so it can be undone. Blocking.
pub fn remove(app: &App) -> Result<()> {
    let version = app.version.clone().or(Some(String::new()));
    let (args, provider): (Vec<&str>, &str) = match app.from {
        From::Flatpak => (vec!["flatpak", "uninstall", "--user", "--noninteractive", "-y", &app.id], "flatpak"),
        From::Mise => (vec!["mise", "unuse", "--global", "--yes", &app.id], "mise"),
        From::Uv => (vec!["uv", "tool", "uninstall", &app.id], "uv"),
        From::Web => (vec!["omarchy-webapp-remove", &app.id], ""),
        From::Terminal => (vec!["omarchy-tui-remove", &app.id], ""),
        _ => bail!("it's removed in a terminal"),
    };
    cmd::run(&args)?;
    if !provider.is_empty() {
        upgrades::record(Entry {
            time: upgrades::now(),
            request: format!("Removed {}", app.name),
            changes: vec![Changed {
                name: app.name.clone(),
                id: app.id.clone(),
                provider: provider.into(),
                from: version,
                to: None,
                commit: String::new(),
            }],
            ..Default::default()
        });
    }
    Ok(())
}

/// What moves a Flatpak between you and everyone. Only Flathub's: the other place has to
/// know where to get it.
pub fn move_command(app: &App) -> Option<String> {
    let (from, to) = match app.from {
        From::Flatpak => ("--user", "--system"),
        From::SystemFlatpak => ("--system", "--user"),
        _ => return None,
    };
    let id = cmd::shell_quote(&app.id);
    (app.origin == "flathub").then(|| {
        format!(
            "flatpak remote-add {to} --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo && \
             flatpak install {to} -y flathub {id} && flatpak uninstall {from} -y {id}"
        )
    })
}

/// A package's licence, as pacman has it.
pub fn licence(app: &App) -> Option<String> {
    if !matches!(app.from, From::Repository | From::Aur) {
        return None;
    }
    licences(&cmd::output(&["env", "LC_ALL=C", "pacman", "-Qi", "--", &app.id])?).pop().map(|(_, l)| l)
}

/// `pacman -Qi` as (name, licences).
fn licences(text: &str) -> Vec<(String, String)> {
    let field = |l: &str, key: &str| l.strip_prefix(key).and_then(|r| r.split_once(':')).map(|(_, v)| v.trim().to_string());
    let mut out = Vec::new();
    let mut name = String::new();
    for l in text.lines() {
        if let Some(n) = field(l, "Name ") {
            name = n;
        } else if let Some(v) = field(l, "Licenses ") {
            out.push((std::mem::take(&mut name), v));
        }
    }
    out
}

/// Whether a licence is proprietary or the maker's own: nothing in it is a known open
/// licence, or one in all but name.
fn own_licence(text: &str) -> bool {
    const OPEN: &[&str] =
        &["domain", "bsd", "mit", "ofl", "gpl", "unicode", "whence", "hpnd", "x11", "xorg", "vim", "none", "apache"];
    let own = |w: &str| {
        let w = w.to_lowercase();
        (w.starts_with("custom") || w.starts_with("licenseref") || w.contains("propriet") || w == "unfree" || w == "commercial")
            && !OPEN.iter().any(|o| w.contains(o))
    };
    let mut words =
        text.split_whitespace().map(|w| w.trim_matches(['(', ')'])).filter(|w| !matches!(*w, "AND" | "OR" | "WITH")).peekable();
    words.peek().is_some() && words.all(own)
}

/// Installed packages with a proprietary or custom licence, by name.
pub fn proprietary() -> Vec<(String, String)> {
    licences(&cmd::output(&["env", "LC_ALL=C", "pacman", "-Qi"]).unwrap_or_default())
        .into_iter()
        .filter(|(_, l)| own_licence(l))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_omarchy_includes_are_left_out() {
        let included = ["gum".to_string()].into();
        let list = parse_packages("gum 0.17-1\nzed 1.2-1\nirlume 0.19-1\n", &["irlume"].into(), &included);
        assert_eq!(
            list.iter().map(|a| (a.id.as_str(), a.from)).collect::<Vec<_>>(),
            [("zed", From::Repository), ("irlume", From::Aur)]
        );
    }

    #[test]
    fn licences_of_their_own() {
        for own in ["custom", "LicenseRef-NVIDIA-Driver-License-Agreement", "custom:vivaldi", "proprietary"] {
            assert!(own_licence(own), "{own}");
        }
        for open in [
            "GPL-3.0-or-later",
            "custom:BSD-like",
            "LicenseRef-Public-Domain",
            "LGPL-3.0-only  OR  LicenseRef-Qt-Commercial",
            "",
            "custom  MIT",
        ] {
            assert!(!own_licence(open), "{open}");
        }
        let text = "Name            : zlib\nLicenses        : Zlib\n\nName            : steam\nLicenses        : custom\n";
        assert_eq!(licences(text)[1], ("steam".to_string(), "custom".to_string()));
    }

    #[test]
    fn only_flathubs_apps_move() {
        let mut a = parse_flatpaks("org.gnome.Maps\tMaps\t48\tsystem\tflathub\n").remove(0);
        assert!(
            move_command(&a).unwrap().ends_with(&format!("flatpak uninstall --system -y {}", cmd::shell_quote("org.gnome.Maps")))
        );
        a.origin = "fedora".into();
        assert_eq!(move_command(&a), None);
    }
}
