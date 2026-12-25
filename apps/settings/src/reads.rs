//! What each page asks the system while it's first built. It's asked on worker threads
//! before the page is built ([`fetched`]), so opening a page never holds the window up.

use crate::cmd;

const UNIT_FILES: &[&str] = &["systemctl", "list-unit-files", "--plain", "--no-legend", "--no-pager"];
const CONNECTIONS: &[&str] = &["nmcli", "-t", "-f", "NAME,UUID,TYPE", "connection", "show"];
const ACTIVE: &[&str] = &["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show", "--active"];
const NORD: &[&str] = &["nordvpn", "status"];
const VERSION: &[&str] = &["omarchy-version"];

/// The read-only commands behind a page that take long enough to notice.
fn of(page: &str) -> Vec<Vec<&'static str>> {
    let list: &[&[&'static str]] = match page {
        "home" => &[VERSION, &["omarchy-version-channel"], &["powerprofilesctl", "list"], &["powerprofilesctl", "get"]],
        "you" => &[CONNECTIONS],
        "vpn" => &[CONNECTIONS, &["id", "-nG"]],
        "network-vpn" => &[CONNECTIONS, ACTIVE, NORD, &["tailscale", "status", "--json"]],
        "network" => &[
            CONNECTIONS,
            ACTIVE,
            NORD,
            &["nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device", "status"],
            &["tailscale", "status", "--json"],
            &["omarchy-dns"],
            &["systemctl", "is-active", "ufw.service"],
        ],
        "wifi" => &[&["nmcli", "radio", "wifi"]],
        "accounts" => &[&["systemctl", "is-active", "sshd.service"]],
        "printers" => &[&["systemctl", "is-active", "cups.socket"]],
        "audio" => &[&["systemctl", "--user", "is-active", "settings-eq.service"]],
        "dock" => &[&["systemctl", "--user", "is-enabled", "nyx-dock.service"]],
        "capture" => &[&["omarchy-reminder", "show", "--json"]],
        "power" => &[&["powerprofilesctl", "list"], &["powerprofilesctl", "get"], &["omarchy-battery-status", "--shell"]],
        "boot" => &[UNIT_FILES, &["efibootmgr"]],
        "region" => &[
            UNIT_FILES,
            &["locale", "-a"],
            &["timedatectl", "list-timezones"],
            &["timedatectl", "show", "-p", "Timezone", "--value"],
            &["timedatectl", "show", "-p", "NTP", "--value"],
            &["timedatectl", "show", "-p", "NTPSynchronized", "--value"],
            &["systemctl", "is-active", "avahi-daemon"],
        ],
        "services" => {
            let mut own = crate::sections::services::reads();
            own.push(UNIT_FILES.to_vec());
            return own;
        }
        "software" => &[&["omarchy-channel-current"], &["pacman", "-Qqe"]],
        "updates" => &[VERSION],
        "about" => &[VERSION, &["hostnamectl", "hostname"], &["lspci", "-mm"], &["hyprctl", "version", "-j"]],
        _ => &[],
    };
    list.iter().map(|c| c.to_vec()).collect()
}

/// Whether what `page` asks has been answered; asks whatever hasn't been yet.
pub fn fetched(page: &str) -> bool {
    cmd::fetched(&of(page))
}
