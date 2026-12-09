//! NyxOS's sidebar: its fourteen categories (the Settings mockup's), the pages it names
//! its own way, the pages it opens from inside another (a drill-in under that page's
//! tab), and the pages that are its own (the system pages, and Accounts).

use crate::sections::{Build, Section};

/// The categories, in order (Home sits above them).
pub const GROUPS: &[&str] = &[
    "Accounts",
    "Appearance",
    "Displays",
    "Desktop",
    "Input",
    "Network",
    "Sound",
    "Power",
    "Security",
    "Apps & Defaults",
    "AI",
    "Storage & Backup",
    "System",
];

/// What a category holds, under its name in the sidebar.
pub fn group_blurb(group: &str) -> Option<&'static str> {
    Some(match group {
        "" => "This computer and updates",
        "Accounts" => "You, online, VPN",
        "Appearance" => "Theme, windows",
        "Displays" => "Screens, night light",
        "Desktop" => "Bar, Dock, Windows",
        "Input" => "Keyboard, mouse, shortcuts",
        "Network" => "Wi-Fi, VPN, devices",
        "Sound" => "Volume and devices",
        "Power" => "Battery and profiles",
        "Security" => "Sign-in, lock screen",
        "Apps & Defaults" => "Defaults, software, extensions",
        "AI" => "Assistant, Agents, AI Core",
        "Storage & Backup" => "Disk manager, mounts",
        "System" => "Time, boot, updates",
        _ => return None,
    })
}

/// A page's category, from its id, or else from the group it was written for.
pub fn group(id: &str, group: &'static str) -> &'static str {
    match id {
        "you" | "online-accounts" | "vpn" | "accounts" => "Accounts",
        "theme" | "look" => "Appearance",
        "displays" | "nightlight" => "Displays",
        "nyx-bar" | "bar" | "plugins" | "dock" | "switcher" | "control-center" | "notifications" | "workspaces"
        | "workspace-profiles" | "rules" | "capture" => "Desktop",
        "keyboard" | "mouse" | "trackpad" | "keybindings" => "Input",
        "wifi" | "network-vpn" | "bluetooth" | "devices" | "network" | "sharing" => "Network",
        "audio" => "Sound",
        "power" => "Power",
        "sign-in" | "idle" => "Security",
        "apps" | "software" | "extensions" => "Apps & Defaults",
        "disks" | "mounts" => "Storage & Backup",
        "region" | "boot" | "services" | "printers" | "updates" | "about" => "System",
        // Extensions land where their pages belong, not in a catch-all.
        _ if id.starts_with("asus.") => "Power",
        _ if id.starts_with("logitech.") => "Input",
        _ if id.starts_with("agents.") => "AI",
        _ => match group {
            "" => "",
            "Connections" => "Network",
            "Personalization" => "Appearance",
            "Assistant & AI" => "AI",
            "Hardware" => "System",
            other => other,
        },
    }
}

/// Pages opened from inside another page's tab (a row that drills in), not tabs of
/// their own: the tab they belong to.
pub fn parent(id: &str) -> Option<&'static str> {
    Some(match id {
        "plugins" => "nyx-bar",
        "workspace-profiles" => "workspaces",
        "assistant-appearance" | "assistant-voice" | "assistant-permissions" | "assistant-activity"
        | "assistant-performance" | "assistant-models" => "assistant",
        "local-ai-models" => "local-ai",
        _ => return None,
    })
}

/// The pages each category opens with, in order (its tabs); the rest follow in the
/// order they're written.
const FIRST: &[&str] = &[
    "you",
    "online-accounts",
    "vpn",
    "accounts",
    "theme",
    "look",
    "displays",
    "nightlight",
    "nyx-bar",
    "bar",
    "dock",
    "switcher",
    "control-center",
    "notifications",
    "workspaces",
    "rules",
    "capture",
    "keyboard",
    "mouse",
    "trackpad",
    "keybindings",
    "network",
    "wifi",
    "network-vpn",
    "bluetooth",
    "devices",
    "sharing",
    "sign-in",
    "idle",
    "apps",
    "software",
    "extensions",
    "assistant",
    "agents",
    "local-ai",
    "disks",
    "mounts",
    "region",
    "boot",
    "updates",
    "services",
    "printers",
    "about",
];

fn never() -> bool {
    false
}

/// Nyx apps come from the System Manager here (Store and Welcome), so that page goes.
pub fn apply(list: &mut [Section]) {
    for s in list.iter_mut() {
        s.group = group(s.id, s.group);
        // The mockup's tab names, and what each is for under it.
        s.title = match s.id {
            "online-accounts" => "Online",
            "accounts" => "Users",
            "theme" => "Theme",
            "nyx-bar" => "Bar",
            "plugins" => "Plugins",
            "workspace-profiles" => "Profiles",
            "workspaces" => "Windows",
            "rules" => "Startup",
            "capture" => "Capture",
            "keybindings" => "Shortcuts",
            "sign-in" => "Sign-in",
            "idle" => "Lock Screen",
            "apps" => "Defaults",
            "local-ai" => "AI Core",
            "boot" => "Boot & Sign-in",
            _ => s.title,
        };
        s.description = match s.id {
            "home" => "This computer at a glance, and what needs you.",
            "online-accounts" => "Google, Microsoft, Nextcloud, and more.",
            "accounts" => "People on this computer.",
            "theme" => "Theme, wallpaper, and fonts.",
            "look" => "Gaps, borders, glass, and motion.",
            "displays" => "Arrange and size your screens.",
            "nightlight" => "Warmer colors in the evening.",
            "nyx-bar" => "Size, icons, clock, and layout.",
            "plugins" => "Install and arrange modules.",
            "workspace-profiles" => "Named sets like Work and Home, each with its own workspaces.",
            "dock" => "Position, hiding, and previews.",
            "switcher" => "Alt+Tab and Super+Tab.",
            "control-center" => "Quick settings layout.",
            "notifications" => "Pop-ups, Do not disturb, apps.",
            "workspaces" => "Tiling, workspaces, and profiles.",
            "rules" => "Apps at login and window rules.",
            "capture" => "Screenshots and recording.",
            "keyboard" => "Layouts, repeat, and Caps Lock.",
            "mouse" => "Speed, scrolling, and buttons.",
            "trackpad" => "Tapping, scrolling, and gestures.",
            "keybindings" => "Every shortcut, plus your own.",
            "network" => "Status, DNS, firewall, and tools for this computer.",
            "wifi" => "Join networks and manage saved ones.",
            "bluetooth" => "Pair and connect devices.",
            "devices" => "Phones and tablets linked to this computer.",
            "sharing" => "Nearby share and destinations.",
            "audio" => "Volume, devices, and equalizer.",
            "power" => "Power profiles, battery care, brightness, lid, and graphics.",
            "sign-in" => "Password, Face, fingerprint, and security keys — and where they unlock.",
            "idle" => "When the screen locks and sleeps.",
            "apps" => "Which apps open links and files.",
            "software" => "Install and update apps.",
            "extensions" => "Extra device and app pages.",
            "assistant" => "Nyx Assistant — talk, permissions, and how it works.",
            "agents" => "Coding agents: notifications, default agent, quotas.",
            "local-ai" => "Nyx AI Core: memory, coding tools, and models.",
            "disks" => "Partition map, health, format, and free space.",
            "mounts" => "NAS, NFS, SSH, and startup mounts.",
            "region" => "Clock, language, and this computer's name.",
            "boot" => "Boot menu, login, hibernation.",
            "updates" => "System, apps, and firmware.",
            "services" => "Background services.",
            "printers" => "Add and manage printers.",
            "about" => "Versions and reset.",
            _ => s.description,
        };
        let own: Option<fn(&crate::widgets::Page)> = match s.id {
            "online-accounts" => Some(super::accounts::online),
            "accounts" => Some(super::users::build),
            "region" => Some(super::region::region),
            "services" => Some(super::pages::services),
            "software" => Some(super::pages::software),
            "boot" => Some(super::pages::boot),
            "idle" => Some(super::lock::build),
            _ => None,
        };
        if let Some(build) = own {
            s.build = Build::Native(build);
        }
        if s.id == "nyx" {
            s.visible = never;
        }
    }
    list.sort_by_key(|s| {
        let group = GROUPS.iter().position(|g| *g == s.group).map_or(0, |i| i + 1);
        (group, FIRST.iter().position(|id| *id == s.id).unwrap_or(FIRST.len()))
    });
}

/// Pages that open from inside another page instead of having a tab.
pub fn off_sidebar(id: &str) -> bool {
    parent(id).is_some()
}

/// The theme's name for a category's colour (`[sections.settings]`), before it's
/// lower-cased: one per category.
pub fn colour_group(group: &str) -> &str {
    match group {
        "Apps & Defaults" => "Apps",
        "Storage & Backup" => "Storage",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_lands_in_one_of_the_categories() {
        for s in crate::sections::all_with(false) {
            let g = group(s.id, s.group);
            assert!((s.id == "home" && g.is_empty()) || GROUPS.contains(&g), "{} lands in {g:?}", s.id);
        }
    }

    #[test]
    fn a_drill_in_page_belongs_to_a_tab_in_its_own_category() {
        let list = crate::sections::all_with(false);
        for s in &list {
            if let Some(p) = parent(s.id) {
                let tab = list.iter().find(|t| t.id == p).unwrap_or_else(|| panic!("{} has no tab {p}", s.id));
                assert_eq!(group(s.id, s.group), group(tab.id, tab.group), "{}", s.id);
                assert!(parent(p).is_none());
            }
        }
    }

    #[test]
    fn the_layout_keeps_home_first_and_the_categories_in_order() {
        let mut list = crate::sections::all_with(false);
        apply(&mut list);
        assert_eq!(list[0].id, "home");
        let order: Vec<usize> = list.iter().skip(1).map(|s| GROUPS.iter().position(|g| *g == s.group).unwrap()).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn categories_open_with_their_main_pages() {
        let mut list = crate::sections::all_with(false);
        apply(&mut list);
        let first = |group: &str| list.iter().find(|s| s.group == group).map(|s| s.id);
        assert_eq!(first("System"), Some("region"));
        assert_eq!(first("Security"), Some("sign-in"));
        assert_eq!(first("Apps & Defaults"), Some("apps"));
        assert_eq!(first("Desktop"), Some("nyx-bar"));
        assert_eq!(first("AI"), Some("assistant"));
        assert_eq!(first("Network"), Some("network"));
    }
}
