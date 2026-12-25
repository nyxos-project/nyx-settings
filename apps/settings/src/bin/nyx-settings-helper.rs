//! Runs as root through pkexec for Settings pages that change the system. It does a
//! fixed set of changes and nothing else: every argument is checked here, because the
//! caller is a normal user's program.
//!
//!   nyx-settings-helper add-user NAME SHELL ADMIN(0|1) FULLNAME     password on stdin
//!   nyx-settings-helper delete-user NAME KEEP_HOME(0|1)
//!   nyx-settings-helper lock-user NAME | unlock-user NAME
//!   nyx-settings-helper set-password NAME                  password on stdin
//!   nyx-settings-helper set-shell NAME SHELL
//!   nyx-settings-helper add-group NAME | delete-group NAME | rename-group OLD NEW
//!   nyx-settings-helper rename-user OLD NEW MOVE_HOME(0|1) | set-fullname NAME TEXT
//!   nyx-settings-helper add-member USER GROUP | remove-member USER GROUP
//!   nyx-settings-helper firewall enable|disable|rules | allow PORT PROTO | delete N
//!   nyx-settings-helper firewall-from SUBNET PORT 0|1      let a network reach a port, or stop
//!   nyx-settings-helper set-timezone ZONE | set-ntp 0|1 | set-time 'YYYY-MM-DD HH:MM:SS'
//!   nyx-settings-helper enable-locale 'LOCALE CHARSET' | set-locale LOCALE | set-hostname NAME
//!   nyx-settings-helper logind KEY VALUE | sleep-delay SECONDS
//!   nyx-settings-helper service start|stop|restart|enable|disable|enable-now|disable-now UNIT
//!   nyx-settings-helper printer-remove NAME | printer-add NAME URI | printer-set-uri NAME URI
//!   nyx-settings-helper mount-add-net ID TYPE SOURCE DIR OPTIONS    SMB user, password, domain on stdin
//!   nyx-settings-helper mount-test TYPE SOURCE OPTIONS              same stdin; mounts once, then not
//!   nyx-settings-helper mount-add-drive ID UUID DIR TYPE OPTIONS
//!   nyx-settings-helper mount-remove ID | mount-now DIR | unmount DIR | mkdir-mount DIR
//!   nyx-settings-helper password-free on|off   no password for disks, mounts and cleanup
//!   nyx-settings-helper clean-pkg-cache | remove-orphans | vacuum-journal SIZE
//!   nyx-settings-helper set-keyboard LAYOUT[,LAYOUT]   the console's, the sign-in screen's and the default
//!   nyx-settings-helper managed-service NAME 0|1       one of backend/managed.rs's, installed when it isn't
//!   nyx-settings-helper snapshot-delete NUMBER
//!   nyx-settings-helper splash BOOT LOGIN SYSTEM       THEME:BG,FG,ACCENT,ERROR, or - for SYSTEM's (no THEME:)
//!   nyx-settings-helper splash-keep                    run by nyx-settings-splash.service
//!   nyx-settings-helper boot-menu SECONDS              how long Limine's menu waits (0 skips it)
//!   nyx-settings-helper login-user NAME AUTOLOGIN(0|1)
//!   nyx-settings-helper batch                          a JSON list of the requests above on stdin
//!   nyx-settings-helper --version              needs no root; Settings compares it
//!
//! Installed again as `nyx-settings-snapshots`, it lists the system's snapshots whatever
//! it's given. That changes nothing, so its polkit action asks for no password.

#[path = "../backend/helper_version.rs"]
mod helper_version;
#[path = "../backend/managed.rs"]
mod managed;
#[path = "../backend/mounts.rs"]
#[allow(dead_code)]
mod mounts;
#[path = "../backend/passwd.rs"]
mod passwd;

use passwd::{Group, User};
use std::io::Write;
use std::process::{Command, Stdio};

type Result<T> = std::result::Result<T, String>;

const ADMIN_GROUP: &str = "wheel";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let lister = std::env::current_exe().is_ok_and(|p| p.file_name().is_some_and(|n| n == "nyx-settings-snapshots"));
    let result = if lister {
        exec("/usr/bin/snapper", &["--jsonout", "-c", "root", "list", "--disable-used-space"], None)
    } else {
        run(&refs)
    };
    match result {
        Ok(out) => print!("{out}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// Who asked: pkexec records the real user.
fn invoker() -> Option<u32> {
    std::env::var("PKEXEC_UID").ok()?.parse().ok()
}

fn user(name: &str) -> Result<User> {
    if !passwd::valid_name(name) {
        return Err(format!("“{name}” isn't a valid user name"));
    }
    passwd::users().into_iter().find(|u| u.name == name).ok_or_else(|| format!("There is no user “{name}”"))
}

/// A user this helper may change: a person, not a system account.
fn human(name: &str) -> Result<User> {
    let u = user(name)?;
    if !u.is_human() {
        return Err(format!("“{name}” is a system account"));
    }
    Ok(u)
}

fn group(name: &str) -> Result<Group> {
    if !passwd::valid_name(name) {
        return Err(format!("“{name}” isn't a valid group name"));
    }
    passwd::groups().into_iter().find(|g| g.name == name).ok_or_else(|| format!("There is no group “{name}”"))
}

fn shell(path: &str) -> Result<&str> {
    if passwd::shells().iter().any(|s| s == path) {
        Ok(path)
    } else {
        Err(format!("{path} isn't a login shell listed in /etc/shells"))
    }
}

fn flag(s: &str) -> Result<bool> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("expected 0 or 1".into()),
    }
}

fn exec(program: &str, args: &[&str], stdin: Option<&str>) -> Result<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start {program}: {e}"))?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes());
    }
    // Reads stdout and stderr together, so a chatty child can't fill one pipe and stall.
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }
    let err = String::from_utf8_lossy(&output.stderr);
    let err = err.trim();
    Err(if err.is_empty() { format!("{program} failed") } else { err.to_string() })
}

/// The password, read from stdin: one line, never an argument.
fn password() -> Result<String> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    let pw = line.trim_end_matches(['\n', '\r']).to_string();
    if pw.is_empty() { Err("The password is empty".into()) } else { Ok(pw) }
}

fn set_password(name: &str, pw: &str) -> Result<String> {
    exec("/usr/bin/chpasswd", &[], Some(&format!("{name}:{pw}\n")))
}

fn run(args: &[&str]) -> Result<String> {
    match args {
        ["--version"] => Ok(format!("{}\n", helper_version::HELPER_VERSION)),
        ["add-user", name, sh, admin, full] => {
            if !passwd::valid_name(name) {
                return Err(format!("“{name}” isn't a valid user name. Use lower-case letters, digits, - and _."));
            }
            if passwd::users().iter().any(|u| u.name == *name) || passwd::groups().iter().any(|g| g.name == *name) {
                return Err(format!("“{name}” is already taken"));
            }
            if !valid_fullname(full) {
                return Err("A full name can't contain : or , or control characters".into());
            }
            let sh = shell(sh)?;
            let pw = password()?;
            let mut a = vec!["-m", "-s", sh, "-c", full];
            if flag(admin)? {
                a.extend(["-G", ADMIN_GROUP]);
            }
            a.push(name);
            exec("/usr/bin/useradd", &a, None)?;
            if let Err(e) = set_password(name, &pw) {
                let _ = exec("/usr/bin/userdel", &["-r", name], None);
                return Err(e);
            }
            Ok(String::new())
        }
        ["delete-user", name, keep_home] => {
            let u = human(name)?;
            if Some(u.uid) == invoker() {
                return Err("You can't delete the account you're signed in with".into());
            }
            if flag(keep_home)? { exec("/usr/bin/userdel", &[name], None) } else { exec("/usr/bin/userdel", &["-r", name], None) }
        }
        ["lock-user", name] => {
            let u = human(name)?;
            if Some(u.uid) == invoker() {
                return Err("You can't lock the account you're signed in with".into());
            }
            exec("/usr/bin/usermod", &["-L", name], None)
        }
        ["unlock-user", name] => {
            human(name)?;
            exec("/usr/bin/usermod", &["-U", name], None)
        }
        ["set-password", name] => {
            human(name)?;
            set_password(name, &password()?)
        }
        ["set-shell", name, sh] => {
            human(name)?;
            exec("/usr/bin/usermod", &["-s", shell(sh)?, name], None)
        }
        ["rename-user", old, new, move_home] => {
            let u = human(old)?;
            if Some(u.uid) == invoker() {
                return Err("You can't rename the account you're signed in with".into());
            }
            if !passwd::valid_name(new) {
                return Err(format!("“{new}” isn't a valid user name. Use lower-case letters, digits, - and _."));
            }
            if passwd::users().iter().any(|x| x.name == *new) || passwd::groups().iter().any(|g| g.name == *new) {
                return Err(format!("“{new}” is already taken"));
            }
            let move_home = flag(move_home)? && u.home == format!("/home/{old}");
            let home = format!("/home/{new}");
            let mut a = vec!["-l", new];
            if move_home {
                a.extend(["-d", &home, "-m"]);
            }
            a.push(old);
            exec("/usr/bin/usermod", &a, None)?;
            // The private group that shares the old name follows it.
            if passwd::groups().iter().any(|g| g.name == *old && g.gid == u.gid) {
                exec("/usr/bin/groupmod", &["-n", new, old], None)?;
            }
            Ok(String::new())
        }
        ["set-fullname", name, text] => {
            human(name)?;
            if !valid_fullname(text) {
                return Err("A full name can't contain : or , or control characters".into());
            }
            exec("/usr/bin/usermod", &["-c", text, name], None)
        }
        ["rename-group", old, new] => {
            let g = group(old)?;
            if g.is_system() || passwd::users().iter().any(|u| u.gid == g.gid) {
                return Err(format!("“{old}” can't be renamed here"));
            }
            if !passwd::valid_name(new) {
                return Err(format!("“{new}” isn't a valid group name. Use lower-case letters, digits, - and _."));
            }
            if passwd::groups().iter().any(|x| x.name == *new) || passwd::users().iter().any(|u| u.name == *new) {
                return Err(format!("“{new}” is already taken"));
            }
            exec("/usr/bin/groupmod", &["-n", new, old], None)
        }
        ["add-group", name] => {
            if !passwd::valid_name(name) {
                return Err(format!("“{name}” isn't a valid group name. Use lower-case letters, digits, - and _."));
            }
            if passwd::groups().iter().any(|g| g.name == *name) {
                return Err(format!("There is already a group “{name}”"));
            }
            exec("/usr/bin/groupadd", &[name], None)
        }
        ["delete-group", name] => {
            let g = group(name)?;
            if g.is_system() {
                return Err(format!("“{name}” is a system group"));
            }
            if passwd::users().iter().any(|u| u.gid == g.gid) {
                return Err(format!("“{name}” is a user's main group"));
            }
            exec("/usr/bin/groupdel", &[name], None)
        }
        ["add-member", who, grp] => {
            human(who)?;
            group(grp)?;
            exec("/usr/bin/gpasswd", &["-a", who, grp], None)
        }
        ["remove-member", who, grp] => {
            let u = human(who)?;
            group(grp)?;
            if *grp == ADMIN_GROUP && Some(u.uid) == invoker() {
                return Err("You can't remove your own administrator rights".into());
            }
            exec("/usr/bin/gpasswd", &["-d", who, grp], None)
        }
        ["firewall", "enable"] => exec("/usr/bin/ufw", &["--force", "enable"], None),
        ["firewall", "disable"] => exec("/usr/bin/ufw", &["disable"], None),
        ["firewall", "rules"] => exec("/usr/bin/ufw", &["status", "numbered"], None),
        ["firewall", "allow", port, proto] => {
            if !valid_port(port) {
                return Err(format!("“{port}” isn't a port number (1–65535, or a range like 8000:8010)"));
            }
            let rule = match *proto {
                "tcp" | "udp" => format!("{port}/{proto}"),
                "any" => port.to_string(),
                _ => return Err("protocol must be tcp, udp or any".into()),
            };
            exec("/usr/bin/ufw", &["allow", &rule], None)
        }
        ["firewall", "delete", n] if !n.is_empty() && n.len() < 5 && n.chars().all(|c| c.is_ascii_digit()) => {
            exec("/usr/bin/ufw", &["--force", "delete", n], None)
        }
        ["firewall-from", subnet, port, on @ ("0" | "1")] => {
            if !valid_subnet(subnet) {
                return Err(format!("“{subnet}” isn't a network, like 192.168.1.0/24"));
            }
            if !valid_port(port) {
                return Err(format!("“{port}” isn't a port number"));
            }
            let rule = ["allow", "from", subnet, "to", "any", "port", port];
            if *on == "1" { exec("/usr/bin/ufw", &rule, None) } else { exec("/usr/bin/ufw", &[&["delete"], &rule[..]].concat(), None) }
        }
        ["set-timezone", zone] => {
            if !valid_zone(zone) {
                return Err(format!("“{zone}” isn't a time zone"));
            }
            exec("/usr/bin/timedatectl", &["set-timezone", zone], None)
        }
        ["set-ntp", on] => exec("/usr/bin/timedatectl", &["set-ntp", if flag(on)? { "true" } else { "false" }], None),
        ["set-time", when] => {
            if !valid_time(when) {
                return Err("Use the form 2026-01-31 14:05:00".into());
            }
            // Setting the clock by hand only works with network time off.
            exec("/usr/bin/timedatectl", &["set-ntp", "false"], None)?;
            exec("/usr/bin/timedatectl", &["set-time", when], None)
        }
        ["enable-locale", entry] => enable_locale(entry),
        ["set-locale", locale] => {
            if !valid_locale(locale) {
                return Err(format!("“{locale}” isn't a locale name"));
            }
            exec("/usr/bin/localectl", &["set-locale", &format!("LANG={locale}")], None)
        }
        ["set-hostname", name] => {
            if !valid_hostname(name) {
                return Err("A host name is letters, digits and -, up to 63 characters, not starting or ending with -".into());
            }
            exec("/usr/bin/hostnamectl", &["set-hostname", name], None)
        }
        ["logind", key, value] => set_logind(key, value),
        ["sleep-delay", secs] => {
            if secs.is_empty() || secs.len() > 6 || !secs.chars().all(|c| c.is_ascii_digit()) {
                return Err("expected a number of seconds".into());
            }
            std::fs::create_dir_all("/etc/systemd/sleep.conf.d").map_err(|e| e.to_string())?;
            std::fs::write("/etc/systemd/sleep.conf.d/50-settings.conf", format!("[Sleep]\nHibernateDelaySec={secs}\n"))
                .map_err(|e| e.to_string())?;
            Ok(String::new())
        }
        ["service", action, unit] => {
            if !valid_unit(unit) {
                return Err(format!("“{unit}” isn't a unit name"));
            }
            let a: &[&str] = match *action {
                "start" => &["start"],
                "stop" => &["stop"],
                "restart" => &["restart"],
                "enable" => &["enable"],
                "disable" => &["disable"],
                "enable-now" => &["enable", "--now"],
                "disable-now" => &["disable", "--now"],
                _ => return Err("unknown service action".into()),
            };
            let mut full = a.to_vec();
            full.push(unit);
            exec("/usr/bin/systemctl", &full, None)
        }
        ["printer-remove", name] => {
            if !valid_printer(name) {
                return Err("not a printer name".into());
            }
            exec("/usr/bin/lpadmin", &["-x", name], None)
        }
        ["printer-set-uri", name, uri] => {
            if !valid_printer(name) {
                return Err("not a printer name".into());
            }
            if !valid_printer_uri(uri) {
                return Err("The address should look like ipp://host/ipp/print or socket://host".into());
            }
            exec("/usr/bin/lpadmin", &["-p", name, "-v", uri], None)
        }
        ["printer-add", name, uri] => {
            if !valid_printer(name) {
                return Err("Use letters, digits, - and _ for the printer name".into());
            }
            if !valid_printer_uri(uri) {
                return Err("The address should look like ipp://host/ipp/print or socket://host".into());
            }
            exec("/usr/bin/lpadmin", &["-p", name, "-E", "-v", uri, "-m", "everywhere"], None)
        }
        ["mount-add-net", id, fstype, source, dir, options] => mount_add_net(id, fstype, source, dir, options),
        ["mount-add-drive", id, uuid, dir, fstype, options] => mount_add_drive(id, uuid, dir, fstype, options),
        ["password-free", "on"] => password_free(true),
        ["password-free", "off"] => password_free(false),
        ["mount-test", fstype, source, options] => mount_test(fstype, source, options),
        ["mount-remove", id] => mount_remove(id),
        ["mount-now", dir] => {
            fstab_dir(dir)?;
            exec("/usr/bin/mount", &[dir], None)
        }
        ["unmount", dir] => {
            fstab_dir(dir)?;
            exec("/usr/bin/umount", &[dir], None)
        }
        ["mkdir-mount", dir] => {
            if !mounts::valid_dir(dir, &invoker_home()?) {
                return Err(format!("A mount folder has to be inside /mnt, /media or your home folder, not “{dir}”"));
            }
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            Ok(String::new())
        }
        ["set-keyboard", layout] => set_keyboard(layout),
        ["managed-service", name, on] => managed_service(name, flag(on)?),
        ["snapshot-delete", n] => {
            if n.len() > 6 || n.parse::<u32>().map_or(true, |n| n == 0) {
                return Err("not a snapshot number".into());
            }
            exec("/usr/bin/snapper", &["-c", "root", "delete", n], None)?;
            // The boot menu lists snapshots too.
            if std::path::Path::new("/usr/bin/limine-snapper-sync").exists() {
                exec("/usr/bin/limine-snapper-sync", &[], None)?;
            }
            Ok(String::new())
        }
        ["splash", boot, login, system] => splash::set(boot, login, system),
        ["splash-keep"] => splash::keep(),
        ["boot-menu", secs] => boot_menu(secs),
        ["login-user", name, auto] => {
            human(name)?;
            let mut a = vec![*name];
            if flag(auto)? {
                a.push("--autologin");
            }
            exec("/usr/bin/omarchy-system-login", &a, None)
        }
        ["batch"] => batch(),
        ["clean-pkg-cache"] => {
            if std::path::Path::new("/usr/bin/paccache").exists() {
                exec("/usr/bin/paccache", &["-rk1"], None)?;
                exec("/usr/bin/paccache", &["-ruk0"], None)
            } else {
                exec("/usr/bin/pacman", &["-Sc", "--noconfirm"], None)
            }
        }
        ["remove-orphans"] => {
            let list = Command::new("/usr/bin/pacman").args(["-Qdtq"]).output().map_err(|e| e.to_string())?;
            let names: Vec<String> =
                String::from_utf8_lossy(&list.stdout).lines().map(str::to_string).filter(|n| passwd_safe_pkg(n)).collect();
            if names.is_empty() {
                return Ok(String::new());
            }
            let mut a = vec!["-Rns", "--noconfirm", "--"];
            a.extend(names.iter().map(String::as_str));
            exec("/usr/bin/pacman", &a, None)
        }
        ["vacuum-journal", size] => {
            if !size.ends_with('M') || size.len() > 6 || !size[..size.len() - 1].chars().all(|c| c.is_ascii_digit()) {
                return Err("expected a size like 200M".into());
            }
            exec("/usr/bin/journalctl", &[&format!("--vacuum-size={size}")], None)
        }
        _ => Err("unknown or malformed request".into()),
    }
}

/// Requests [`batch`] takes: the ones with no secret on stdin, that Settings collects on
/// a page and applies together.
const BATCHED: &[&str] = &[
    "set-hostname",
    "set-timezone",
    "enable-locale",
    "set-locale",
    "set-keyboard",
    "managed-service",
    "splash",
    "add-member",
    "remove-member",
    "set-fullname",
];

/// Several requests with one password. It stops at the first that fails and says how
/// many were done, so Settings can tell what changed and what didn't.
fn batch() -> Result<String> {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(std::io::stdin(), 64 * 1024), &mut text).map_err(|e| e.to_string())?;
    let list = parse_batch(&text)?;
    for (done, request) in list.iter().enumerate() {
        let refs: Vec<&str> = request.iter().map(String::as_str).collect();
        run(&refs).map_err(|e| format!("batch-done {done}\n{e}"))?;
    }
    Ok(String::new())
}

/// The batch, refused whole when any of it isn't a request that may be in one.
fn parse_batch(text: &str) -> Result<Vec<Vec<String>>> {
    let list: Vec<Vec<String>> = serde_json::from_str(text).map_err(|_| "the batch isn't a list of requests".to_string())?;
    match list.iter().find(|r| !r.first().is_some_and(|c| BATCHED.contains(&c.as_str()))) {
        Some(r) => Err(format!("“{}” can't be in a batch", r.first().map(String::as_str).unwrap_or(""))),
        None => Ok(list),
    }
}

/// XKB layout names, comma-separated.
fn valid_layouts(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.split(',').all(|p| (1..=16).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// The keyboard layout of the console and the sign-in screen, keeping the model and the
/// options (`/etc/vconsole.conf`, through localectl).
fn set_keyboard(layouts: &str) -> Result<String> {
    if !valid_layouts(layouts) {
        return Err(format!("“{layouts}” isn't a keyboard layout"));
    }
    let text = std::fs::read_to_string("/etc/vconsole.conf").unwrap_or_default();
    let get = |key: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim_matches('"').to_string())
            .unwrap_or_default()
    };
    // A variant belongs to the layout it was chosen with, so it goes.
    exec("/usr/bin/localectl", &["set-x11-keymap", layouts, &get("XKBMODEL"), "", &get("XKBOPTIONS")], None)
}

/// Turn one of [`managed::SERVICES`] on (installing its package first) or off.
fn managed_service(name: &str, on: bool) -> Result<String> {
    let s = managed::service(name).ok_or_else(|| format!("“{name}” isn't a service Settings turns on and off"))?;
    let installed = Command::new("/usr/bin/pacman").args(["-T", s.package]).output().is_ok_and(|o| o.status.success());
    if on && !installed {
        exec("/usr/bin/pacman", &["-S", "--needed", "--noconfirm", "--", s.package], None)
            .map_err(|e| format!("{} couldn't be installed. Update the system first, then try again. {e}", s.package))?;
    }
    let ctl = |verbs: &[&str], units: &[&str]| exec("/usr/bin/systemctl", &[verbs, units].concat(), None);
    match (s.how, on) {
        (managed::How::Units, true) => ctl(&["enable", "--now"], s.units)?,
        (managed::How::Units, false) if installed => {
            let there: Vec<&str> = s.units.iter().chain(s.also).copied().collect();
            ctl(&["disable", "--now"], &there)?
        }
        (managed::How::Mask, true) => ctl(&["unmask"], s.units)?,
        (managed::How::Mask, false) => ctl(&["mask", "--now"], s.units)?,
        // Its own files only: what it installed stays, for when it's back.
        (managed::How::Package(_), false) if installed => {
            exec("/usr/bin/pacman", &["-R", "--noconfirm", "--", s.package], None)?
        }
        _ => String::new(),
    };
    if let Some(port) = s.port
        && std::path::Path::new("/usr/bin/ufw").exists()
    {
        let (open, close) = (["allow", port], ["delete", "allow", port]);
        exec("/usr/bin/ufw", if on { &open[..] } else { &close[..] }, None)?;
    }
    Ok(String::new())
}

const LIMINE_CONF: &str = "/boot/limine.conf";

/// How long Limine's menu waits before it starts Omarchy.
fn boot_menu(secs: &str) -> Result<String> {
    let n: u32 = secs.parse().ok().filter(|n| *n <= 60).ok_or("expected up to 60 seconds")?;
    let old = std::fs::read_to_string(LIMINE_CONF).map_err(|_| "Limine's settings weren't found".to_string())?;
    replace_file(LIMINE_CONF, &with_timeout(&old, n))?;
    // Only root reads /boot, so the page reads it from here.
    let _ = std::fs::create_dir_all("/etc/nyx-settings");
    let _ = std::fs::write("/etc/nyx-settings/boot-menu", format!("{n}\n"));
    Ok(String::new())
}

/// limine.conf with `timeout:` set, before the first entry when it wasn't there.
fn with_timeout(old: &str, secs: u32) -> String {
    let line = format!("timeout: {secs}");
    let is = |l: &str| l.trim_start().to_ascii_lowercase().starts_with("timeout:");
    if old.lines().any(is) {
        return old.lines().map(|l| if is(l) { line.as_str() } else { l }).collect::<Vec<_>>().join("\n") + "\n";
    }
    format!("{line}\n{old}")
}

/// Write `path` through a file beside it, so nothing reads half of it.
fn replace_file(path: &str, text: &str) -> Result<()> {
    let tmp = format!("{path}.nyx-new");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{path} couldn't be written: {e}")
    })
}

/// The boot and sign-in screens' own colours. Omarchy writes both from the desktop theme
/// each time it changes, so a small system unit puts the chosen ones back.
mod splash {
    use super::{Result, exec, replace_file};

    const DIR: &str = "/etc/nyx-settings";
    pub const CONF: &str = "/etc/nyx-settings/splash.conf";
    const LOGIN: &str = "/var/lib/omarchy/login/colors";
    /// What this last wrote to [`LOGIN`], to tell its own writes from Omarchy's.
    const WROTE: &str = "/etc/nyx-settings/splash.wrote";
    const WRITER: &str = "/usr/bin/omarchy-theme-set-splash-colors";
    const PATH_UNIT: &str = "/etc/systemd/system/nyx-settings-splash.path";
    const SERVICE: &str = "/etc/systemd/system/nyx-settings-splash.service";

    /// `1a1b26,c0caf5,a8cd76,f7768e`: background, text, accent, error.
    pub fn colours(s: &str) -> Option<[String; 4]> {
        let v: Vec<String> = s.split(',').map(str::to_string).collect();
        let hex = |c: &String| c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if v.iter().all(hex) { v.try_into().ok() } else { None }
    }

    /// A screen's own theme, `tokyo-night:1a1b26,c0caf5,a8cd76,f7768e`: its colours.
    pub fn choice(s: &str) -> Option<[String; 4]> {
        let (id, c) = s.rsplit_once(':')?;
        let named = (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b));
        if named { colours(c) } else { None }
    }

    /// The colours file as Omarchy writes it.
    pub fn file(c: &[String; 4]) -> String {
        format!("background=#{}\nforeground=#{}\naccent=#{}\nerror=#{}\n", c[0], c[1], c[2], c[3])
    }

    /// The colours in such a file.
    pub fn read(text: &str) -> Option<[String; 4]> {
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix("=#")).unwrap_or("");
        colours(&[get("background"), get("foreground"), get("accent"), get("error")].join(","))
    }

    /// Write both screens: Omarchy's own writer does the boot screen's (and the sign-in
    /// screen's with it), then the sign-in screen gets its own.
    fn write(boot: &[String; 4], login: &[String; 4]) -> Result<()> {
        exec(WRITER, &[&boot[0], &boot[1], &boot[2], &boot[3]], None)?;
        if boot != login {
            replace_file(LOGIN, &file(login))?;
        }
        replace_file(WROTE, &file(login))
    }

    pub fn set(boot: &str, login: &str, system: &str) -> Result<String> {
        let one = |s: &str| match s {
            "-" => Ok(None),
            s => choice(s).map(Some).ok_or_else(|| "expected a theme and its four colours".to_string()),
        };
        let (b, l) = (one(boot)?, one(login)?);
        let system = colours(system).ok_or("expected the theme's four colours")?;
        if b.is_none() && l.is_none() {
            let _ = exec("/usr/bin/systemctl", &["disable", "--now", "nyx-settings-splash.path"], None);
            for f in [CONF, WROTE, PATH_UNIT, SERVICE] {
                let _ = std::fs::remove_file(f);
            }
            exec("/usr/bin/systemctl", &["daemon-reload"], None)?;
            exec(WRITER, &[&system[0], &system[1], &system[2], &system[3]], None)?;
            return Ok(String::new());
        }
        std::fs::create_dir_all(DIR).map_err(|e| e.to_string())?;
        replace_file(CONF, &format!("boot={boot}\nlogin={login}\n"))?;
        write(b.as_ref().unwrap_or(&system), l.as_ref().unwrap_or(&system))?;
        let units = [
            (
                PATH_UNIT,
                format!(
                    "# Written by Settings, with a boot or sign-in theme of its own.\n[Unit]\n\
                     Description=Keep the boot and sign-in themes chosen in Settings\n\n[Path]\n\
                     PathChanged={LOGIN}\n\n[Install]\nWantedBy=multi-user.target\n"
                ),
            ),
            (
                SERVICE,
                "# Written by Settings, with a boot or sign-in theme of its own.\n[Unit]\n\
                 Description=Put back the boot and sign-in themes chosen in Settings\n\n[Service]\nType=oneshot\n\
                 ExecStart=/usr/local/lib/nyx-settings/nyx-settings-helper splash-keep\n"
                    .to_string(),
            ),
        ];
        for (path, text) in units {
            std::fs::write(path, text).map_err(|e| e.to_string())?;
        }
        exec("/usr/bin/systemctl", &["daemon-reload"], None)?;
        exec("/usr/bin/systemctl", &["enable", "--now", "nyx-settings-splash.path"], None)
    }

    /// Omarchy wrote a new theme's colours: keep the chosen ones, and take the new ones
    /// for a screen that follows the theme.
    pub fn keep() -> Result<String> {
        let conf = std::fs::read_to_string(CONF).unwrap_or_default();
        let get = |k: &str| conf.lines().find_map(|l| l.strip_prefix(k)).and_then(choice);
        let (boot, login) = (get("boot="), get("login="));
        let now = std::fs::read_to_string(LOGIN).unwrap_or_default();
        let ours = std::fs::read_to_string(WROTE).unwrap_or_default();
        let (Some(theme), false) = (read(&now), boot.is_none() && login.is_none()) else { return Ok(String::new()) };
        if read(&ours).as_ref() == Some(&theme) {
            return Ok(String::new());
        }
        write(boot.as_ref().unwrap_or(&theme), login.as_ref().unwrap_or(&theme))?;
        Ok(String::new())
    }
}

// ----- Checks for the system changes -----

fn valid_fullname(s: &str) -> bool {
    s.len() <= 100 && s.chars().all(|c| !c.is_control() && c != ':' && c != ',')
}

fn valid_port(s: &str) -> bool {
    let one = |p: &str| p.parse::<u32>().is_ok_and(|n| (1..=65535).contains(&n)) && p.chars().all(|c| c.is_ascii_digit());
    match s.split_once(':') {
        Some((a, b)) => one(a) && one(b) && a.parse::<u32>().ok() < b.parse::<u32>().ok(),
        None => one(s),
    }
}

/// An existing zone file, with only the characters zone names use.
/// A private IPv4 network in CIDR form.
fn valid_subnet(s: &str) -> bool {
    s.split_once('/').is_some_and(|(ip, bits)| {
        ip.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_private())
            && bits.parse::<u8>().is_ok_and(|b| (8..=32).contains(&b))
    })
}

fn valid_zone(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 64
        && !s.starts_with('/')
        && !s.split('/').any(|p| p.is_empty() || p == "." || p == "..")
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c))
        && std::path::Path::new("/usr/share/zoneinfo").join(s).is_file()
}

fn valid_time(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 19
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 | 16 => *c == b':',
            _ => c.is_ascii_digit(),
        })
}

fn valid_locale(s: &str) -> bool {
    !s.is_empty() && s.len() < 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.@-".contains(c))
}

fn valid_hostname(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn valid_unit(s: &str) -> bool {
    let Some((name, kind)) = s.rsplit_once('.') else { return false };
    !name.is_empty()
        && name.len() < 100
        && ["service", "socket", "timer"].contains(&kind)
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || ":_.@\\-".contains(c))
}

fn valid_printer(s: &str) -> bool {
    !s.is_empty() && s.len() <= 127 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn valid_printer_uri(s: &str) -> bool {
    ["ipp://", "ipps://", "socket://", "lpd://", "http://", "https://", "dnssd://"].iter().any(|p| s.starts_with(p))
        && s.len() < 300
        && s.chars().all(|c| c.is_ascii_graphic() && !"\"'`$;|&<>\\".contains(c))
}

/// Settings that logind accepts in `logind.conf.d`, and the values they may take.
const LOGIND_KEYS: &[&str] = &[
    "HandleLidSwitch",
    "HandleLidSwitchExternalPower",
    "HandleLidSwitchDocked",
    "HandlePowerKey",
    "HandleSuspendKey",
    "HandleHibernateKey",
];
const LOGIND_ACTIONS: &[&str] =
    &["ignore", "poweroff", "reboot", "halt", "suspend", "hibernate", "hybrid-sleep", "suspend-then-hibernate", "lock"];
const LOGIND_FILE: &str = "/etc/systemd/logind.conf.d/50-settings.conf";

fn set_logind(key: &str, value: &str) -> Result<String> {
    if !LOGIND_KEYS.contains(&key) || !LOGIND_ACTIONS.contains(&value) {
        return Err("not a setting this can change".into());
    }
    let old = std::fs::read_to_string(LOGIND_FILE).unwrap_or_default();
    let text = merge_logind(&old, key, value);
    std::fs::create_dir_all("/etc/systemd/logind.conf.d").map_err(|e| e.to_string())?;
    std::fs::write(LOGIND_FILE, text).map_err(|e| e.to_string())?;
    // Ask logind to reread its configuration without ending any session.
    exec("/usr/bin/systemctl", &["kill", "-s", "HUP", "systemd-logind"], None)
}

/// The drop-in with `key` set to `value`, keeping the other keys.
fn merge_logind(old: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> =
        old.lines().filter(|l| !l.starts_with('[') && !l.trim().is_empty()).map(str::to_string).collect();
    let prefix = format!("{key}=");
    lines.retain(|l| !l.starts_with(&prefix));
    lines.push(format!("{key}={value}"));
    lines.sort();
    format!("[Login]\n{}\n", lines.join("\n"))
}

/// Uncomment one line of `/etc/locale.gen` that glibc supports, then build it.
fn enable_locale(entry: &str) -> Result<String> {
    let supported = std::fs::read_to_string("/usr/share/i18n/SUPPORTED").unwrap_or_default();
    if !supported.lines().any(|l| l.trim() == entry) {
        return Err(format!("“{entry}” isn't a supported locale"));
    }
    let gen_text = std::fs::read_to_string("/etc/locale.gen").map_err(|e| e.to_string())?;
    let (text, found) = uncomment_locale(&gen_text, entry);
    let text = if found {
        text
    } else {
        format!("{}{entry}\n", if gen_text.ends_with('\n') { gen_text } else { format!("{gen_text}\n") })
    };
    std::fs::write("/etc/locale.gen", text).map_err(|e| e.to_string())?;
    exec("/usr/bin/locale-gen", &[], None)
}

fn uncomment_locale(text: &str, entry: &str) -> (String, bool) {
    let mut found = false;
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.trim_start_matches('#').trim() == entry {
                found = true;
                entry.to_string()
            } else {
                l.to_string()
            }
        })
        .collect();
    (format!("{}\n", lines.join("\n")), found)
}

// ---------- Mounts ----------

/// The signed-in user's home folder, where their mounts may also go.
fn invoker_home() -> Result<std::path::PathBuf> {
    let uid = invoker().ok_or("run through pkexec")?;
    passwd::users()
        .into_iter()
        .find(|u| u.uid == uid)
        .map(|u| std::path::PathBuf::from(u.home))
        .ok_or_else(|| "unknown user".into())
}

/// A package name pacman printed.
fn passwd_safe_pkg(n: &str) -> bool {
    !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c)) && !n.starts_with('-')
}

/// Only folders that have a line in fstab, other than the system's own.
fn fstab_dir(dir: &str) -> Result<()> {
    match mounts::fstab().into_iter().find(|m| m.dir == dir) {
        Some(m) if !m.system => Ok(()),
        Some(_) => Err(format!("{dir} is one of the system's own mounts")),
        None => Err(format!("{dir} isn't in /etc/fstab")),
    }
}

/// SMB user, password and domain from stdin (three lines; none for a guest).
fn smb_login() -> Result<Option<String>> {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).map_err(|e| e.to_string())?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut lines = text.lines();
    let user = lines.next().unwrap_or_default();
    let pass = lines.next().unwrap_or_default();
    let domain = lines.next().unwrap_or_default();
    mounts::credentials_text(user, pass, domain).map(Some)
}

fn options_list(options: &str) -> Vec<String> {
    if options == "-" { Vec::new() } else { options.split(',').map(str::to_string).collect() }
}

fn write_private(path: &str, text: &str) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if let Some(dir) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let mut f =
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path).map_err(|e| e.to_string())?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

/// fstab replaced in one step, with a copy of the first version kept.
fn write_fstab(text: &str) -> Result<()> {
    if !std::path::Path::new("/etc/fstab.nyx-bak").exists() {
        let _ = std::fs::copy("/etc/fstab", "/etc/fstab.nyx-bak");
    }
    let tmp = "/etc/.fstab.nyx-new";
    std::fs::write(tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, "/etc/fstab").map_err(|e| e.to_string())?;
    let _ = exec("/usr/bin/systemctl", &["daemon-reload"], None);
    Ok(())
}

fn mount_add_net(id: &str, fstype: &str, source: &str, dir: &str, options: &str) -> Result<String> {
    let home = invoker_home()?;
    let creds = if fstype == "cifs" { smb_login()? } else { None };
    let opts = options_list(options);
    let line = mounts::network_line(id, fstype, source, dir, &opts, creds.is_some(), &home)?;
    let text = std::fs::read_to_string("/etc/fstab").map_err(|e| e.to_string())?;
    if mounts::parse_fstab(&text).iter().any(|m| m.id == id || m.dir == dir) {
        return Err(format!("Something already mounts at {dir}, or a mount is called {id}"));
    }
    if let Some(c) = &creds {
        write_private(&format!("{}/{id}", mounts::CREDENTIALS), c)?;
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut new = text.trim_end().to_string();
    new.push('\n');
    new.push_str(&line);
    new.push('\n');
    write_fstab(&new)?;
    // Mounted on first use from now on: start the automount, or mount now.
    if opts.iter().any(|o| o == "x-systemd.automount") {
        let _ = exec("/usr/bin/systemctl", &["restart", "remote-fs.target"], None);
        Ok(String::new())
    } else {
        exec("/usr/bin/mount", &[dir], None).map(|_| String::new())
    }
}

fn mount_add_drive(id: &str, uuid: &str, dir: &str, fstype: &str, options: &str) -> Result<String> {
    let home = invoker_home()?;
    let opts = options_list(options);
    let line = mounts::drive_line(id, uuid, dir, fstype, &opts, &home)?;
    let text = std::fs::read_to_string("/etc/fstab").map_err(|e| e.to_string())?;
    let entries = mounts::parse_fstab(&text);
    if entries.iter().any(|m| m.id == id || m.dir == dir) {
        return Err(format!("Something already mounts at {dir}, or a mount is called {id}"));
    }
    if entries.iter().any(|m| m.source == format!("UUID={uuid}")) {
        return Err("That partition already mounts at startup".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut new = text.trim_end().to_string();
    new.push('\n');
    new.push_str(&line);
    new.push('\n');
    write_fstab(&new)?;
    if opts.iter().any(|o| o == "x-systemd.automount") {
        // Its automount unit exists after the daemon-reload; start it now.
        let unit = exec("/usr/bin/systemd-escape", &["-p", "--suffix=automount", dir], None)?;
        let _ = exec("/usr/bin/systemctl", &["start", unit.trim()], None);
        Ok(String::new())
    } else {
        exec("/usr/bin/mount", &[dir], None).map(|_| String::new())
    }
}

/// Turn the password-free rule for disks, mounts and cleanup on or off, for
/// the user who asked.
fn password_free(on: bool) -> Result<String> {
    if !on {
        match std::fs::remove_file(mounts::RULE_FILE) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        return Ok(String::new());
    }
    let uid = invoker().ok_or("run through pkexec")?;
    let user = passwd::users().into_iter().find(|u| u.uid == uid).ok_or("unknown user")?;
    if !passwd::valid_name(&user.name) {
        return Err("unusual user name".into());
    }
    let helper = std::env::current_exe().map_err(|e| e.to_string())?;
    let rule = mounts::password_free_rule(&user.name, &helper.to_string_lossy());
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(mounts::RULE_FILE, rule).map_err(|e| e.to_string())?;
    std::fs::set_permissions(mounts::RULE_FILE, std::fs::Permissions::from_mode(0o644)).map_err(|e| e.to_string())?;
    Ok(String::new())
}

fn mount_remove(id: &str) -> Result<String> {
    if !mounts::valid_id(id) {
        return Err("bad id".into());
    }
    let text = std::fs::read_to_string("/etc/fstab").map_err(|e| e.to_string())?;
    let Some(m) = mounts::parse_fstab(&text).into_iter().find(|m| m.id == id) else {
        return Err("There's no such mount".into());
    };
    let _ = exec("/usr/bin/umount", &["-l", &m.dir], None);
    write_fstab(&mounts::without(&text, id))?;
    let _ = std::fs::remove_file(format!("{}/{id}", mounts::CREDENTIALS));
    // Its folder goes too if it's empty.
    let _ = std::fs::remove_dir(&m.dir);
    Ok(String::new())
}

fn mount_test(fstype: &str, source: &str, options: &str) -> Result<String> {
    let creds = if fstype == "cifs" { smb_login()? } else { None };
    let dir = format!("/run/nyx-settings-test-{}", std::process::id());
    let mut opts: Vec<String> =
        options_list(options).into_iter().filter(|o| !o.starts_with("x-systemd") && o != "nofail" && o != "_netdev").collect();
    // Checked as a line would be, with a stand-in folder.
    mounts::network_line("test", fstype, source, "/mnt/test", &opts, false, std::path::Path::new("/nonexistent"))?;
    let cred_file = format!("/run/nyx-settings-test-{}.cred", std::process::id());
    match &creds {
        Some(c) => {
            write_private(&cred_file, c)?;
            opts.push(format!("credentials={cred_file}"));
        }
        None if fstype == "cifs" => opts.push("guest".into()),
        None => {}
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut a = vec!["20", "/usr/bin/mount", "-t", fstype, source, dir.as_str()];
    let joined = opts.join(",");
    if !joined.is_empty() {
        a.extend(["-o", joined.as_str()]);
    }
    let r = exec("/usr/bin/timeout", &a, None);
    if r.is_ok() {
        let _ = exec("/usr/bin/umount", &[&dir], None);
    }
    let _ = std::fs::remove_dir(&dir);
    let _ = std::fs::remove_file(&cred_file);
    r.map(|_| String::new())
        .map_err(|e| if e.contains("timeout failed") || e.is_empty() { "It didn't answer within 20 seconds".into() } else { e })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_malformed_requests() {
        for args in [
            &[][..],
            &["rm", "-rf"],
            &["add-user", "x"],
            &["add-user", "sam", "/bin/bash", "0", "a:b"],
            &["delete-user", "root", "0"],
            &["firewall", "allow", "22; ls", "tcp"],
            &["firewall", "delete", "x"],
            &["firewall-from", "0.0.0.0/0", "12100", "1"],
            &["firewall-from", "192.168.1.0/24; ls", "12100", "1"],
            &["firewall-from", "192.168.1.0/24", "x", "1"],
            &["rename-user", "root", "x", "0"],
            &["rename-group", "wheel", "x"],
            &["set-fullname", "root", "a"],
            &["printer-set-uri", "a b", "ipp://x"],
            &["service", "start", "a b.service"],
            &["logind", "HandleLidSwitch", "rm"],
            &["set-timezone", "../etc/passwd"],
            &["lock-user", "a b"],
            &["add-group", "Bad"],
            &["set-shell", "root", "/bin/sh"],
            &["set-keyboard", "us; ls"],
            &["set-keyboard", ""],
            &["managed-service", "greetd", "0"],
            &["managed-service", "ssh", "yes"],
            &["snapshot-delete", "0"],
            &["snapshot-delete", "1-5"],
            &["splash", "red", "-", "1a1b26,c0caf5,a8cd76,f7768e"],
            &["splash", "-", "-", "nope"],
            &["boot-menu", "61"],
            &["boot-menu", "-1"],
            &["login-user", "root", "1"],
        ] {
            assert!(run(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn a_batch_holds_only_requests_that_may_be_in_one() {
        assert_eq!(parse_batch(r#"[["set-hostname","hades"],["set-timezone","UTC"]]"#).unwrap().len(), 2);
        for bad in [r#"[["delete-user","sam","0"]]"#, r#"[["batch"]]"#, r#"[["set-hostname","a"],["add-user"]]"#, "[[]]", "no"] {
            assert!(parse_batch(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_boot_menus_wait_is_changed_in_place() {
        assert_eq!(with_timeout("# x\ntimeout: 3\n/Omarchy\n", 0), "# x\ntimeout: 0\n/Omarchy\n");
        assert_eq!(with_timeout("/Omarchy\n", 5), "timeout: 5\n/Omarchy\n");
    }

    #[test]
    fn splash_colours_round_trip() {
        let c = splash::colours("1a1b26,c0caf5,a8cd76,f7768e").unwrap();
        assert_eq!(splash::read(&splash::file(&c)), Some(c));
        assert!(splash::choice("tokyo-night:1a1b26,c0caf5,a8cd76,f7768e").is_some());
        for bad in ["1a1b26,c0caf5,a8cd76,f7768e", ":1a1b26,c0caf5,a8cd76,f7768e", "a\nb:1a1b26,c0caf5,a8cd76,f7768e"] {
            assert!(splash::choice(bad).is_none(), "{bad}");
        }
        for bad in ["1a1b26,c0caf5,a8cd76", "1A1b26,c0caf5,a8cd76,f7768e", "", "-", "1a1b26,c0caf5,a8cd76,f7768g"] {
            assert!(splash::colours(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn full_names() {
        assert!(valid_fullname("Ken Smith") && valid_fullname("") && valid_fullname("Zoë O'Neil"));
        assert!(!valid_fullname("a:b") && !valid_fullname("a,b") && !valid_fullname("a\nb"));
    }

    #[test]
    fn ports() {
        for ok in ["22", "65535", "8000:8010"] {
            assert!(valid_port(ok), "{ok}");
        }
        for bad in ["", "0", "65536", "22; ls", "a", "9000:8000", "1:", "-1"] {
            assert!(!valid_port(bad), "{bad}");
        }
    }

    #[test]
    fn names_and_times() {
        assert!(valid_hostname("hades-2") && !valid_hostname("-a") && !valid_hostname("a b") && !valid_hostname(""));
        assert!(valid_time("2026-01-31 14:05:00") && !valid_time("2026-01-31T14:05:00") && !valid_time("now"));
        assert!(
            valid_unit("cups.service")
                && valid_unit("getty@tty1.service")
                && !valid_unit("a b.service")
                && !valid_unit("x.mount")
                && !valid_unit("--now.service")
        );
        assert!(valid_printer("HP_LaserJet-1") && !valid_printer("a b") && !valid_printer(""));
        assert!(
            valid_printer_uri("ipp://printer.local/ipp/print")
                && !valid_printer_uri("file:///etc/passwd")
                && !valid_printer_uri("ipp://a;b")
        );
        assert!(valid_locale("en_US.UTF-8") && !valid_locale("en US") && !valid_locale(""));
        assert!(!valid_zone("../etc/passwd") && !valid_zone("/etc/passwd") && !valid_zone("") && !valid_zone("Not/AZone"));
    }

    #[test]
    fn logind_merge() {
        let a = merge_logind("", "HandleLidSwitch", "ignore");
        assert_eq!(a, "[Login]\nHandleLidSwitch=ignore\n");
        let b = merge_logind(&a, "HandlePowerKey", "suspend");
        let c = merge_logind(&b, "HandleLidSwitch", "hibernate");
        assert_eq!(c, "[Login]\nHandleLidSwitch=hibernate\nHandlePowerKey=suspend\n");
    }

    #[test]
    fn locale_gen() {
        let (t, found) = uncomment_locale("#en_US.UTF-8 UTF-8\n#de_DE.UTF-8 UTF-8\n", "de_DE.UTF-8 UTF-8");
        assert!(found);
        assert_eq!(t, "#en_US.UTF-8 UTF-8\nde_DE.UTF-8 UTF-8\n");
        assert!(!uncomment_locale("# x\n", "fr_FR.UTF-8 UTF-8").1);
    }

    #[test]
    fn flags() {
        assert!(flag("1").unwrap());
        assert!(!flag("0").unwrap());
        assert!(flag("yes").is_err());
    }
}
