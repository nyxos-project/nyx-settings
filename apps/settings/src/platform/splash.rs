//! The boot and sign-in screens' colours. Omarchy draws both from four colours of the
//! desktop's theme; either can have a theme of its own, which the root helper keeps when
//! the desktop's changes.

use crate::cmd;
use crate::sections::boot::{nice, theme_dir};
use std::collections::HashMap;

/// Background, text, accent and error, as six lower-case hex digits each.
pub type Colours = [String; 4];

/// What Omarchy draws with no theme at all (SplashColors.qml's own).
const PLAIN: [&str; 4] = ["1a1b26", "c0caf5", "a8cd76", "f7768e"];

/// A theme a screen can have: an Omarchy theme (`omarchy:NAME`) or a Nyx one.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub colours: Colours,
}

/// The screens' own themes, by id; `None` follows the desktop's.
#[derive(Debug, Default, PartialEq)]
pub struct Chosen {
    pub boot: Option<String>,
    pub login: Option<String>,
}

pub fn chosen() -> Chosen {
    parse_chosen(&std::fs::read_to_string("/etc/nyx-settings/splash.conf").unwrap_or_default())
}

fn parse_chosen(text: &str) -> Chosen {
    let get = |k: &str| {
        let line = text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('='))?;
        line.rsplit_once(':').map(|(id, _)| id.to_string())
    };
    Chosen { boot: get("boot"), login: get("login") }
}

/// `#89B4FA` or `#89b4faff` as `89b4fa`.
fn hex(v: &str) -> Option<String> {
    let v = v.trim().trim_matches('"').trim_start_matches('#').to_ascii_lowercase();
    (matches!(v.len(), 6 | 8) && v.bytes().all(|b| b.is_ascii_hexdigit())).then(|| v[..6].to_string())
}

/// The four colours from a theme's own, the way omarchy-theme-set-splash picks them.
fn from_palette(palette: &HashMap<String, String>) -> Colours {
    let pick =
        |keys: [&str; 2], plain: &str| keys.iter().find_map(|k| hex(palette.get(*k)?)).unwrap_or_else(|| plain.to_string());
    [
        pick(["splash_background", "background"], PLAIN[0]),
        pick(["splash_foreground", "foreground"], PLAIN[1]),
        pick(["splash_accent", "accent"], PLAIN[2]),
        pick(["splash_error", "red"], PLAIN[3]),
    ]
}

/// The desktop theme's.
pub fn system() -> Colours {
    let text = cmd::output(&["omarchy-theme-color", "--all"]).unwrap_or_default();
    from_palette(&text.lines().filter_map(|l| l.split_once('\t')).map(|(k, v)| (k.into(), v.into())).collect())
}

/// Every theme a screen can have, Omarchy's first.
pub fn choices() -> Vec<Choice> {
    let plain = Choice { id: "omarchy:default".into(), name: "Omarchy".into(), colours: PLAIN.map(str::to_string) };
    let mut list = vec![plain];
    for name in cmd::output(&["omarchy-theme-list"]).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()) {
        let slug = name.to_lowercase().replace(' ', "-");
        let Some(text) = theme_dir(&slug).and_then(|d| std::fs::read_to_string(d.join("colors.toml")).ok()) else { continue };
        let mut palette: HashMap<String, String> =
            text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
        if let (false, Some(red)) = (palette.contains_key("red"), palette.get("color1").cloned()) {
            palette.insert("red".into(), red);
        }
        list.push(Choice { id: format!("omarchy:{slug}"), name: nice(&slug), colours: from_palette(&palette) });
    }
    for t in nyx_theme::all() {
        // One of each name: Omarchy's own wins.
        if list.iter().any(|c| c.name.eq_ignore_ascii_case(&t.name)) {
            continue;
        }
        let p = &t.palette;
        if let (Some(a), Some(b), Some(c), Some(d)) = (hex(&p.bg), hex(&p.text), hex(&p.accent), hex(&p.danger)) {
            list.push(Choice { id: t.id.clone(), name: t.name.clone(), colours: [a, b, c, d] });
        }
    }
    list
}

/// The helper request that sets both screens.
pub fn request(boot: Option<&str>, login: Option<&str>) -> Result<Vec<String>, String> {
    let list = choices();
    let word = |id: Option<&str>| match id {
        None => Ok("-".to_string()),
        Some(id) => list
            .iter()
            .find(|c| c.id == id)
            .map(|c| format!("{}:{}", c.id, c.colours.join(",")))
            .ok_or_else(|| format!("The theme {id} isn't on this computer any more.")),
    };
    Ok(vec!["splash".into(), word(boot)?, word(login)?, system().join(",")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_themes_read_back_by_id() {
        let c = parse_chosen("boot=custom:mine:1a1b26,c0caf5,a8cd76,f7768e\nlogin=-\n");
        assert_eq!(c, Chosen { boot: Some("custom:mine".into()), login: None });
        assert_eq!(parse_chosen(""), Chosen::default());
    }

    #[test]
    fn colours_come_from_a_themes_own_or_omarchys() {
        let palette = [("background", "#1E1E2E"), ("accent", "\"#89b4faff\""), ("splash_accent", "nope")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        assert_eq!(from_palette(&palette), ["1e1e2e", "c0caf5", "89b4fa", "f7768e"]);
    }
}
