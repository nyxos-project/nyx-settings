//! The system services Settings turns on and off, and the groups it adds people to. Std
//! only: the root helper includes this file too, and takes nothing but a name from it.

#![allow(dead_code)]

/// How a service is turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Its units are enabled and started, or disabled and stopped.
    Units,
    /// It's on while its package is installed (`program` is there).
    Package(&'static str),
    /// Started by whatever asks for it, so off is masked.
    Mask,
}

#[derive(Debug)]
pub struct Managed {
    pub name: &'static str,
    pub what: &'static str,
    pub how: How,
    /// The units to enable (Omarchy starts CUPS and Docker from their sockets).
    pub units: &'static [&'static str],
    /// Units that run too, to stop along with them.
    pub also: &'static [&'static str],
    pub package: &'static str,
    /// What Omarchy does out of the box.
    pub default: bool,
    /// A port other computers reach it on.
    pub port: Option<&'static str>,
}

const fn units(
    name: &'static str,
    what: &'static str,
    units: &'static [&'static str],
    also: &'static [&'static str],
    package: &'static str,
    default: bool,
) -> Managed {
    Managed { name, what, how: How::Units, units, also, package, default, port: None }
}

pub const SERVICES: &[Managed] = &[
    units("bluetooth", "Bluetooth", &["bluetooth.service"], &[], "bluez", true),
    units("printing", "Printing (CUPS)", &["cups.socket", "cups.path"], &["cups.service"], "cups", true),
    Managed {
        name: "ssh",
        what: "Remote login (OpenSSH)",
        how: How::Units,
        units: &["sshd.service"],
        also: &[],
        package: "openssh",
        default: false,
        port: Some("22/tcp"),
    },
    Managed {
        name: "flatpak",
        what: "Flatpak apps",
        how: How::Package("/usr/bin/flatpak"),
        units: &[],
        also: &[],
        package: "flatpak",
        default: false,
        port: None,
    },
    units("docker", "Docker containers", &["docker.socket"], &["docker.service"], "docker", true),
    units("tailscale", "Tailscale", &["tailscaled.service"], &[], "tailscale", false),
    Managed {
        name: "fwupd",
        what: "Firmware updates (fwupd)",
        how: How::Mask,
        units: &["fwupd.service"],
        also: &[],
        package: "fwupd",
        default: true,
        port: None,
    },
    units("avahi", "Local network discovery (Avahi)", &["avahi-daemon.service"], &["avahi-daemon.socket"], "avahi", true),
    Managed {
        name: "podman",
        what: "Podman containers",
        how: How::Package("/usr/bin/podman"),
        units: &[],
        also: &[],
        package: "podman",
        default: false,
        port: None,
    },
    units("incus", "Incus containers and virtual machines", &["incus.socket"], &["incus.service"], "incus", false),
    units("libvirtd", "Virtual machines (libvirt)", &["libvirtd.socket"], &["libvirtd.service"], "libvirt", false),
    units("ollama", "Ollama, local AI models", &["ollama.service"], &[], "ollama", false),
];

pub fn service(name: &str) -> Option<&'static Managed> {
    SERVICES.iter().find(|s| s.name == name)
}

/// Groups that give people the use of something, with what being in one allows.
pub const GROUPS: &[(&str, &str)] = &[
    ("docker", "Run Docker containers"),
    ("libvirt", "Manage system virtual machines"),
    ("incus-admin", "Manage Incus containers and virtual machines"),
    ("kvm", "Use hardware virtualization directly"),
    ("uucp", "Use serial ports"),
];

impl Managed {
    /// Whether it's on, from `systemctl list-unit-files` states (`unit state`, by line).
    pub fn on(&self, files: &str) -> bool {
        let state = |unit: &str| {
            files.lines().find_map(|l| {
                let mut f = l.split_whitespace();
                (f.next() == Some(unit)).then(|| f.next().unwrap_or("").to_string())
            })
        };
        match self.how {
            How::Package(program) => std::path::Path::new(program).exists(),
            How::Mask => self.units.iter().any(|u| state(u).is_some_and(|s| !s.starts_with("masked"))),
            How::Units => self.units.iter().chain(self.also).any(|u| state(u).is_some_and(|s| s.starts_with("enabled"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_started_from_its_socket_is_on() {
        let files = "cups.service disabled disabled\ncups.socket enabled disabled\nsshd.service disabled disabled\n\
                     fwupd.service static -\n";
        assert!(service("printing").unwrap().on(files));
        assert!(!service("ssh").unwrap().on(files));
        assert!(service("fwupd").unwrap().on(files));
        assert!(!service("fwupd").unwrap().on("fwupd.service masked disabled\n"));
        // Not installed at all.
        assert!(!service("incus").unwrap().on(files));
    }
}
