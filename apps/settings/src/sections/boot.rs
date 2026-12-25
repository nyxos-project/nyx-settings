//! Boot & Sign-in's rows besides the looks (`platform::pages::boot`): signing in by
//! itself, hibernation, the boot menu, repairs, and the start-up drawn step by step.

use crate::sections::accounts::{pill, run_admin, terminal};
use crate::widgets;
use crate::{cmd, sketch, window};
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Re-read what's set once a terminal is likely done, even if it was cancelled.
fn in_terminal(command: &str) {
    terminal(command);
    gtk::glib::timeout_add_seconds_local_once(30, || window::rebuild_if_built("boot"));
}

/// Whether the computer starts through the boot menu (`Some(true)`) or straight into
/// Omarchy (`Some(false)`), from the firmware's boot order.
fn boot_menu_shown() -> Option<bool> {
    let text = cmd::output(&["efibootmgr"])?;
    let first = text.lines().find_map(|l| l.strip_prefix("BootOrder:"))?.split(',').next()?.trim().to_string();
    let label = text.lines().find_map(|l| l.strip_prefix(&format!("Boot{first}")))?.trim_start_matches('*').trim().to_lowercase();
    if label.starts_with("limine") {
        Some(true)
    } else if label.starts_with("omarchy") {
        Some(false)
    } else {
        None
    }
}

/// Who greetd's login screen is for, and whether they're signed in by themselves when the
/// computer starts.
fn login_user() -> (Option<String>, bool) {
    parse_greetd(&std::fs::read_to_string("/etc/greetd/config.toml").unwrap_or_default())
}

fn parse_greetd(text: &str) -> (Option<String>, bool) {
    let Ok(v) = text.parse::<toml::Table>() else { return (None, false) };
    let get = |section: &str, key: &str| v.get(section)?.get(key)?.as_str().map(str::to_string);
    if let Some(user) = get("initial_session", "user") {
        return (Some(user), true);
    }
    // `…/greeter NAME`
    let shown = get("default_session", "command")
        .and_then(|c| c.split_once("/greeter ").map(|(_, u)| u.trim().to_string()))
        .filter(|u| !u.is_empty());
    (shown, false)
}

/// How long Limine's menu waits, as Settings last set it, or as Omarchy sets it.
fn menu_wait() -> Option<u32> {
    let own = std::fs::read_to_string("/etc/nyx-settings/boot-menu").ok().and_then(|t| t.trim().parse().ok());
    own.or_else(|| {
        let text = std::fs::read_to_string("/usr/share/omarchy/default/limine/limine.conf").ok()?;
        text.lines().find_map(|l| l.strip_prefix("timeout:"))?.trim().parse().ok()
    })
}

/// Whether the disk is encrypted, so the start-up screen asks for its password.
pub(crate) fn encrypted() -> bool {
    cmd::output(&["lsblk", "-rno", "TYPE"]).is_some_and(|t| t.lines().any(|l| l.trim() == "crypt"))
}

/// A theme's folder (`omarchy-theme-dir`).
pub(crate) fn theme_dir(theme: &str) -> Option<std::path::PathBuf> {
    cmd::output(&["omarchy-theme-dir", theme]).map(std::path::PathBuf::from).filter(|p| p.is_dir())
}

pub(crate) fn nice(theme: &str) -> String {
    if theme == "default" {
        return "Omarchy".into();
    }
    theme
        .split(['-', '_'])
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

type Colours = (sketch::Rgb, sketch::Rgb, sketch::Rgb);

/// The whole start-up in order, on a page of its own.
pub(crate) fn steps_row(g: &widgets::Group, boot: Colours, login: Colours) {
    let (r, _) = widgets::nav_row(None, "From power-on to your desktop", "Each step as it will look", "", move || {
        widgets::subpage("From power-on to your desktop", 640, move |p| {
            let content = widgets::vbox(14);
            p.body.append(&content);
            steps(&content, boot, login);
        });
    });
    widgets::keywords("boot steps start-up order preview power on");
    g.add(&r);
}

/// The steps from power-on to the desktop, each drawn as it will look.
fn steps(content: &gtk::Box, boot: Colours, login: Colours) {
    let (user, auto) = login_user();
    let hibernates = crate::platform::hibernation_available();
    let steps = widgets::vbox(10);
    steps.add_css_class("bts-steps");
    let nums: Rc<RefCell<Vec<gtk::Widget>>> = Rc::default();

    // 1. The boot menu.
    let direct = boot_menu_shown() == Some(false) || menu_wait() == Some(0);
    let (desc, tag) = if direct {
        ("Skipped: the computer starts Omarchy straight away.", "Skipped")
    } else {
        ("Pick a snapshot here to go back to how the system was, or start another system.", "Shown")
    };
    let menu_art = widgets::drawing(96, move |cr, p, section, w, h| draw_menu(cr, p, section, w, h, None));
    steps.append(&step(&nums, "1", Some(menu_art.upcast()), "Boot menu", desc, Some(tag), direct));

    // 2. The start-up screen.
    let locked = encrypted();
    let art = widgets::drawing(96, move |cr, _, _, w, h| draw_splash(cr, w, h, boot, locked));
    let desc = if locked {
        "Omarchy's wordmark, while it asks for the disk password."
    } else {
        "Omarchy's wordmark while the computer starts."
    };
    steps.append(&step(&nums, "2", Some(art.upcast()), "Start-up screen", desc, Some("Shown"), false));

    // 3. The login screen.
    let me = crate::backend::accounts::people()
        .into_iter()
        .find(|u| Some(&u.name) == user.as_ref())
        .map(|u| if u.full_name.is_empty() { u.name } else { u.full_name });
    let who = me.or(user).unwrap_or_else(crate::backend::accounts::me);
    let desc = if auto {
        format!("Skipped: {who} signs in automatically. It still shows after you log out.")
    } else if super::sign_in::login_face() {
        "Leave the password empty and press Enter to use your face.".to_string()
    } else {
        format!("{who} types the password.")
    };
    let login_art = widgets::drawing(96, move |cr, _, _, w, h| draw_splash(cr, w, h, login, true));
    let tag = if auto { "Skipped" } else { "Shown" };
    steps.append(&step(&nums, "3", Some(login_art.upcast()), "Login screen", &desc, Some(tag), auto));

    // 4. The desktop.
    let desc = if hibernates {
        "After hibernating, everything opens where you left it."
    } else {
        "Your apps start fresh; set up hibernation to come back to where you left off."
    };
    steps.append(&step(&nums, "", None, "Your desktop", desc, None, false));

    // A line through the step numbers.
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&steps));
    let own: Rc<RefCell<gtk::glib::WeakRef<gtk::DrawingArea>>> = Rc::default();
    let own2 = own.clone();
    let rail = widgets::drawing(0, move |cr, p, _, _, _| {
        let Some(area) = own2.borrow().upgrade() else { return };
        let points: Vec<(f64, f64)> = nums
            .borrow()
            .iter()
            .filter_map(|n| n.compute_bounds(&area))
            .map(|b| (b.x() as f64 + b.width() as f64 / 2.0, b.y() as f64 + b.height() as f64 / 2.0))
            .collect();
        for pair in points.windows(2) {
            sketch::set(cr, p.dim, 0.35);
            cr.set_line_width(1.5);
            cr.move_to(pair[0].0, pair[0].1 + 16.0);
            cr.line_to(pair[1].0, pair[1].1 - 16.0);
            let _ = cr.stroke();
        }
    });
    *own.borrow_mut() = rail.downgrade();
    rail.set_can_target(false);
    overlay.add_overlay(&rail);
    overlay.set_measure_overlay(&rail, false);
    content.append(&overlay);
}

/// One step: its number, a small picture, what happens there, and a tag.
fn step(
    nums: &Rc<RefCell<Vec<gtk::Widget>>>,
    n: &str,
    art: Option<gtk::Widget>,
    title: &str,
    desc: &str,
    tag: Option<&str>,
    skipped: bool,
) -> gtk::Box {
    let card = widgets::hbox(16);
    card.add_css_class("preview-card");
    card.add_css_class("bts-step");
    if skipped {
        card.add_css_class("skipped");
    }
    let num = widgets::hbox(0);
    num.add_css_class("bts-num");
    if !n.is_empty() {
        in_section_colour(&num);
    }
    if n.is_empty() {
        num.add_css_class("done");
        num.append(&gtk::Image::from_icon_name("object-select-symbolic"));
    } else {
        let l = gtk::Label::new(Some(n));
        l.set_halign(gtk::Align::Center);
        l.set_width_chars(2);
        num.append(&l);
    }
    num.set_valign(gtk::Align::Center);
    num.set_halign(gtk::Align::Center);
    num.set_hexpand(false);
    card.append(&num);
    nums.borrow_mut().push(num.upcast());
    if let Some(art) = art {
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.add_css_class("bts-art");
        frame.set_overflow(gtk::Overflow::Hidden);
        frame.set_size_request(170, 96);
        frame.set_valign(gtk::Align::Center);
        frame.set_hexpand(false);
        art.set_hexpand(false);
        art.set_size_request(170, 96);
        frame.append(&art);
        card.append(&frame);
    }
    let text = widgets::vbox(3);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let line = widgets::hbox(8);
    let t = widgets::label(title, "bts-title");
    t.set_hexpand(true);
    line.append(&t);
    if let Some(tag) = tag {
        let p = pill(tag, if skipped { "muted" } else { "bts-pill" });
        if !skipped {
            in_section_colour(&p);
        }
        line.append(&p);
    }
    text.append(&line);
    let d = widgets::label(desc, "bts-desc");
    d.set_wrap(true);
    text.append(&d);
    card.append(&text);
    card
}

/// Gives `w` the colour of the page it's on (the theme colours `.section-<key>`).
fn in_section_colour(w: &impl IsA<gtk::Widget>) {
    w.connect_realize(|w| {
        let mut up = w.parent();
        while let Some(a) = up {
            if let Some(key) = a.css_classes().iter().find_map(|c| c.strip_prefix("colour-").map(str::to_string)) {
                w.add_css_class(&format!("section-{key}"));
                return;
            }
            up = a.parent();
        }
    });
}

/// Limine's menu, small: the menu's title and Omarchy picked.
fn draw_menu(cr: &gtk::cairo::Context, p: &sketch::Pal, section: sketch::Rgb, w: f64, h: f64, colours: Option<Colours>) {
    let (bg, fg, accent) = colours.unwrap_or((sketch::mix(p.bg, (0.0, 0.0, 0.0), 0.4), p.text, section));
    sketch::set(cr, bg, 1.0);
    cr.rectangle(0.0, 0.0, w, h);
    let _ = cr.fill();
    cr.select_font_face("monospace", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
    cr.set_font_size(8.0);
    sketch::set(cr, accent, 1.0);
    cr.move_to(16.0, 18.0);
    let _ = cr.show_text("Limine");
    let x = 16.0;
    let bw = w - 32.0;
    sketch::set(cr, accent, 0.9);
    cr.rectangle(x - 2.0, 26.0, bw, 11.0);
    let _ = cr.fill();
    cr.select_font_face("monospace", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
    sketch::set(cr, bg, 1.0);
    cr.move_to(x + 2.0, 34.5);
    let _ = cr.show_text("Omarchy");
    for (i, len) in [0.62, 0.58, 0.4].iter().enumerate() {
        sketch::set(cr, fg, 0.35);
        cr.rectangle(x + 2.0, 44.0 + i as f64 * 12.0, (bw - 8.0) * len, 4.0);
        let _ = cr.fill();
    }
}

/// The start-up or login screen, small: Omarchy's wordmark (as a bar) with the password
/// field or the progress bar under it.
fn draw_splash(cr: &gtk::cairo::Context, w: f64, h: f64, (bg, fg, accent): Colours, field: bool) {
    sketch::set(cr, bg, 1.0);
    cr.rectangle(0.0, 0.0, w, h);
    let _ = cr.fill();
    cr.select_font_face("monospace", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
    cr.set_font_size(16.0);
    if let Ok(e) = cr.text_extents("OMARCHY") {
        sketch::set(cr, accent, 1.0);
        cr.move_to(w / 2.0 - e.width() / 2.0 - e.x_bearing(), h / 2.0 + 4.0);
        let _ = cr.show_text("OMARCHY");
        cr.new_path();
    }
    let (x, y) = (w / 2.0 - 26.0, h / 2.0 + 16.0);
    sketch::set(cr, fg, 0.9);
    if !field {
        cr.rectangle(x, y + 4.0, 24.0, 2.0);
        let _ = cr.fill();
        sketch::set(cr, fg, 0.25);
        cr.rectangle(x + 24.0, y + 4.0, 28.0, 2.0);
        let _ = cr.fill();
        return;
    }
    cr.set_line_width(1.0);
    cr.rectangle(x, y, 52.0, 10.0);
    let _ = cr.stroke();
    for i in 0..5 {
        cr.arc(x + 7.0 + i as f64 * 5.0, y + 5.0, 1.3, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
}

/// The boot menu, and the snapshots it lists.
pub(crate) fn start_up(g: &widgets::Group, snapshots: usize) {
    if boot_menu_shown() != Some(false) && cmd::output(&["omarchy-boot-backend"]).is_some_and(|b| b == "limine") {
        let now = menu_wait().unwrap_or(1);
        let mut options: Vec<(String, String)> = vec![("0".into(), "Skip it".into())];
        for n in [1, 3, 5, 10, 30] {
            options.push((n.to_string(), if n == 1 { "Wait 1 second".into() } else { format!("Wait {n} seconds") }));
        }
        if !options.iter().any(|(n, _)| *n == now.to_string()) {
            options.push((now.to_string(), format!("Wait {now} seconds")));
        }
        let (r, _) = widgets::choice_row(
            "Boot menu",
            "Where a snapshot can be started. Skipping it starts Omarchy right away, so set a wait before you need one.",
            options,
            &now.to_string(),
            |n| run_admin(&["boot-menu", &n], None, "Boot menu saved", "boot"),
        );
        widgets::keywords("boot directly uki efi limine bootloader menu skip direct boot timeout wait seconds");
        g.add(&r);
    }
    let count = if snapshots > 0 { snapshots.to_string() } else { String::new() };
    let (r, _) =
        widgets::nav_row(None, "Snapshots", "Go back to how the system was, on Updates", &count, || window::navigate("updates"));
    widgets::keywords("recovery snapper rollback undo btrfs restore a snapshot earlier generations backup");
    g.add(&r);
}

/// Signing in by itself, and hibernation.
pub(crate) fn signing_in(g: &widgets::Group) {
    let (user, auto) = login_user();
    let user = user.unwrap_or_else(crate::backend::accounts::me);
    let desc = match auto {
        true if encrypted() => format!("As {user}, once the disk is unlocked"),
        true => format!("As {user}"),
        false => format!("The login screen asks for {user}'s password"),
    };
    let u = user.clone();
    let (r, sw) = widgets::switch_row("Sign in automatically", &desc, auto, move |on| {
        let done =
            if on { "You're signed in automatically from the next start" } else { "The login screen asks for your password" };
        run_admin(&["login-user", &u, if on { "1" } else { "0" }], None, done, "boot");
    });
    sw.set_sensitive(cmd::present("omarchy-system-login") && crate::platform::system_ready());
    if !encrypted() {
        r.set_tooltip_text(Some("The disk isn't encrypted, so anyone who starts the computer gets in."));
    }
    widgets::keywords("autologin automatic login greetd password start");
    g.add(&r);

    if !cmd::present("omarchy-hibernation-setup") {
        let r = widgets::row("Hibernation", "Not available on this system", None);
        widgets::keywords("hibernate swap resume suspend sleep disk");
        g.add(&r);
        return;
    }
    let hibernates = crate::platform::hibernation_available();
    let desc = if hibernates {
        "Saves everything to disk, then switches off"
    } else {
        "Setting it up makes a swap file and changes the boot settings"
    };
    let (r, _) = widgets::switch_row("Hibernation", desc, hibernates, move |on| {
        if on != hibernates {
            in_terminal(if on { "omarchy-hibernation-setup" } else { "omarchy-hibernation-remove" });
        }
    });
    widgets::keywords("hibernate hibernation swap resume suspend sleep disk");
    g.add(&r);
}

/// Omarchy's own login screen and boot menu again, when they're broken.
pub(crate) fn repairs(g: &widgets::Group) {
    let (r, _) = widgets::nav_row(None, "If something goes wrong", "Repairs, and Omarchy's own look", "", || {
        widgets::subpage("If something goes wrong", 560, |p| {
            let g = p.group("If something goes wrong");
            g.note("Each one asks for your password.");
            let b =
                widgets::confirm_button("Restore", "Use the desktop's theme again?", |_| match crate::platform::splash::request(
                    None, None,
                ) {
                    Ok(args) => {
                        let args: Vec<&str> = args.iter().map(String::as_str).collect();
                        run_admin(&args, None, "The boot and login screens follow your theme again", "boot");
                    }
                    Err(e) => window::toast(&e),
                });
            g.add(&widgets::row(
                "Back to default",
                "Both screens follow the desktop's theme, as Omarchy sets them up.",
                Some(b.upcast_ref()),
            ));
            if cmd::present("omarchy-system-login") {
                let (user, auto) = login_user();
                let user = user.unwrap_or_else(crate::backend::accounts::me);
                let (r, _) = widgets::button_row(
                    "Repair login screen",
                    "Writes the login screen's settings again, for the same person.",
                    "Repair",
                    move |_| {
                        run_admin(
                            &["login-user", &user, if auto { "1" } else { "0" }],
                            None,
                            "The login screen is set up again",
                            "boot",
                        )
                    },
                );
                g.add(&r);
            }
            if cmd::present("omarchy-update-boot-splash") {
                let (r, _) = widgets::button_row(
                    "Repair the start-up screen",
                    "Builds the files the computer starts from again. It takes a minute or two, in a terminal.",
                    "Repair…",
                    |_| in_terminal("sudo omarchy-update-boot-splash"),
                );
                g.add(&r);
            }
            if cmd::present("omarchy-refresh-limine") {
                let (r, _) = widgets::button_row(
                    "Repair the boot menu",
                    "Puts Omarchy's own boot menu settings back, in a terminal. The old ones are kept beside them.",
                    "Repair…",
                    |_| in_terminal("omarchy-refresh-limine"),
                );
                g.add(&r);
            }
        });
    });
    widgets::keywords("plymouth splash greetd reset original refresh fix login limine bootloader repair");
    g.add(&r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_greetd_signs_in() {
        let screen = "[default_session]\ncommand = \"/usr/share/omarchy/default/splash/greeter ada\"\nuser = \"greeter\"\n";
        assert_eq!(parse_greetd(screen), (Some("ada".into()), false));
        let auto = format!("{screen}[initial_session]\ncommand = \"x\"\nuser = \"ada\"\n");
        assert_eq!(parse_greetd(&auto), (Some("ada".into()), true));
        assert_eq!(parse_greetd("nonsense ["), (None, false));
    }
}
