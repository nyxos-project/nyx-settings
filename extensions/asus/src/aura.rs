//! The keyboard's lighting: its effects, colours and brightness, and the choice that's
//! kept across Omarchy theme changes.

use crate::bus::{self, AURA, Asusd, Props};
use crate::paths;
use anyhow::{Context, Result, bail};
use serde_json::Value;

/// What an effect needs: colours (0–2), a speed, a direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    id: i64,
    pub key: &'static str,
    pub label: &'static str,
    pub colours: u8,
    pub speed: bool,
    pub direction: bool,
}

const fn effect(id: i64, key: &'static str, label: &'static str, colours: u8, speed: bool, direction: bool) -> Effect {
    Effect { id, key, label, colours, speed, direction }
}

const EFFECTS: [Effect; 12] = [
    effect(0, "static", "Static", 1, false, false),
    effect(1, "breathe", "Breathe", 2, true, false),
    effect(2, "rainbow-cycle", "Rainbow Cycle", 0, true, false),
    effect(3, "rainbow-wave", "Rainbow Wave", 0, true, true),
    effect(4, "stars", "Stars", 2, true, false),
    effect(5, "rain", "Rain", 0, true, false),
    effect(6, "highlight", "Highlight", 1, true, false),
    effect(7, "laser", "Laser", 1, true, false),
    effect(8, "ripple", "Ripple", 1, true, false),
    effect(10, "pulse", "Pulse", 1, false, false),
    effect(11, "comet", "Comet", 1, false, false),
    effect(12, "flash", "Flash", 1, false, false),
];

pub fn by_key(key: &str) -> Effect {
    EFFECTS.into_iter().find(|e| e.key == key).unwrap_or(EFFECTS[0])
}

/// Effects worth offering. Rainbow wave travels across lighting zones; keyboards that
/// report none (lit as one piece) list it but show a single colour or nothing.
pub fn effects(p: &Props) -> Vec<Effect> {
    let one_piece = p.ints("SupportedBasicZones").is_empty();
    p.ints("SupportedBasicModes")
        .into_iter()
        .filter_map(|id| EFFECTS.into_iter().find(|e| e.id == id))
        .filter(|e| !(e.direction && one_piece))
        .collect()
}

/// What the user picked. Omarchy resets ASUS keyboards to a static theme colour on every
/// theme change; this is put back afterwards, in the new theme's colour when following it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Choice {
    pub mode: String,
    pub colour1: String,
    pub colour2: String,
    pub speed: String,
    pub direction: String,
    pub follow_theme: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            mode: "static".into(),
            colour1: "#7aa2f7".into(),
            colour2: "#000000".into(),
            speed: "med".into(),
            direction: "right".into(),
            follow_theme: true,
        }
    }
}

const FILE: &str = "aura.toml";

pub fn load() -> Option<Choice> {
    toml::from_str(&paths::read_config(FILE)?).ok()
}

pub fn save(c: &Choice) -> Result<()> {
    paths::write_config(FILE, &toml::to_string_pretty(c)?)
}

/// `[mode, zone, [r, g, b], [r, g, b], "Med", "Right"]`
fn showing(p: &Props) -> Option<Choice> {
    let v = p.value("LedModeData");
    let colour = |v: &Value| -> Option<String> {
        let c: Vec<u64> = v.as_array()?.iter().filter_map(Value::as_u64).collect();
        (c.len() == 3).then(|| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]))
    };
    Some(Choice {
        mode: EFFECTS.iter().find(|e| Some(e.id) == v[0].as_i64())?.key.into(),
        colour1: colour(&v[2])?,
        colour2: colour(&v[3])?,
        speed: v[4].as_str()?.to_lowercase(),
        direction: v[5].as_str()?.to_lowercase(),
        ..Choice::default()
    })
}

/// The saved choice, else what the keyboard is doing now.
pub fn current(p: &Props) -> Choice {
    let mut c = load().or_else(|| showing(p)).unwrap_or_default();
    let all = effects(p);
    if !all.iter().any(|e| e.key == c.mode)
        && let Some(first) = all.first()
    {
        c.mode = first.key.into();
    }
    c
}

/// The keyboard colour the Omarchy theme asks for (its `keyboard.rgb`, else its accent).
pub fn theme_colour() -> Option<String> {
    let from_file = std::fs::read_to_string(paths::omarchy_theme_dir().join("keyboard.rgb")).ok();
    let valid = |c: String| colour_arg(&c).or_else(|_| colour_arg(&format!("#{}", c.trim()))).ok();
    from_file.and_then(valid).or_else(|| paths::theme_accent().and_then(valid))
}

pub fn colour_arg(v: &str) -> Result<String> {
    let t = v.trim().to_lowercase();
    if t.len() == 7 && t.starts_with('#') && t[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(t)
    } else {
        bail!("expected a colour like #7aa2f7, got \"{v}\"")
    }
}

/// The colours to show for a choice.
pub fn resolved(c: &Choice) -> Choice {
    let mut c = c.clone();
    if c.follow_theme
        && let Some(t) = theme_colour()
    {
        c.colour1 = t;
    }
    c
}

/// `(uu(yyy)(yyy)ss)`, as busctl takes it.
fn arguments(c: &Choice) -> Result<Vec<String>> {
    let e = by_key(&c.mode);
    let mut a = vec![e.id.to_string(), "0".into()];
    for (n, colour) in [(1, &c.colour1), (2, &c.colour2)] {
        let hex = if e.colours >= n { colour_arg(colour)? } else { "#000000".into() };
        for i in [1, 3, 5] {
            a.push(u8::from_str_radix(&hex[i..i + 2], 16)?.to_string());
        }
    }
    let name = |v: &str, all: [&str; 4], used: bool, default: &str| {
        all.into_iter().find(|n| used && n.to_lowercase() == v).unwrap_or(default).to_string()
    };
    a.push(name(&c.speed, ["Low", "Med", "High", ""], e.speed, "Med"));
    a.push(name(&c.direction, ["Left", "Right", "Up", "Down"], e.direction, "Right"));
    Ok(a)
}

/// Show a choice on every keyboard that has its effect.
pub fn apply(a: &Asusd, c: &Choice) -> Result<()> {
    let args = arguments(&resolved(c))?;
    for (path, p) in a.each(AURA) {
        if effects(p).iter().any(|e| e.key == c.mode) {
            bus::set(path, AURA, "LedModeData", "(uu(yyy)(yyy)ss)", &args)?;
        }
    }
    Ok(())
}

/// Put the choice back after Omarchy's theme change.
pub fn after_theme_change() -> Result<()> {
    let state = Asusd::read()?;
    let Some(p) = state.first(AURA).filter(|p| !effects(p).is_empty()) else { return Ok(()) };
    let mut c = load().unwrap_or_default();
    if !effects(p).iter().any(|e| e.key == c.mode) {
        c.mode = "static".into();
    }
    apply(&state, &c)?;
    // asusd lights a keyboard that was off when its effect is set.
    if p.int("Brightness") == Some(0) {
        state.set_all(AURA, "Brightness", "u", &["0".into()])?;
    }
    Ok(())
}

/// The next effect, as the Aura key picks it; its name.
pub fn next() -> Result<&'static str> {
    let state = Asusd::read()?;
    let p = state.first(AURA).context("no Aura keyboard")?;
    let all = effects(p);
    let mut c = current(p);
    let at = all.iter().position(|e| e.key == c.mode).map_or(0, |i| (i + 1) % all.len());
    let next = all.get(at).context("the keyboard has no effects")?;
    c.mode = next.key.into();
    apply(&state, &c)?;
    save(&c)?;
    Ok(next.label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::sample;

    #[test]
    fn effects_a_keyboard_can_show() {
        let a = sample();
        let p = a.first(AURA).unwrap();
        let keys: Vec<&str> = effects(p).iter().map(|e| e.key).collect();
        assert_eq!(keys, ["static", "breathe", "rainbow-cycle", "pulse"]);
        let zoned = Asusd::parse(
            r#"{"data":[{"/x":{"xyz.ljones.Aura":{"SupportedBasicModes":{"data":[3,4]},"SupportedBasicZones":{"data":[1,2]}}}}]}"#,
        )
        .unwrap();
        let keys: Vec<&str> = effects(zoned.first(AURA).unwrap()).iter().map(|e| e.key).collect();
        assert_eq!(keys, ["rainbow-wave", "stars"]);
    }

    #[test]
    fn reads_what_it_shows() {
        let c = showing(sample().first(AURA).unwrap()).unwrap();
        assert_eq!((c.mode.as_str(), c.colour1.as_str(), c.speed.as_str()), ("static", "#89b4fa", "med"));
    }

    #[test]
    fn what_is_sent() {
        let c = Choice { colour1: "#FF8000".into(), colour2: "#0000ff".into(), speed: "high".into(), ..Choice::default() };
        let sent = |mode: &str| arguments(&Choice { mode: mode.into(), direction: "up".into(), ..c.clone() }).unwrap().join(" ");
        assert_eq!(sent("static"), "0 0 255 128 0 0 0 0 Med Right");
        assert_eq!(sent("breathe"), "1 0 255 128 0 0 0 255 High Right");
        assert_eq!(sent("rainbow-wave"), "3 0 0 0 0 0 0 0 High Up");
        assert_eq!(sent("pulse"), "10 0 255 128 0 0 0 0 Med Right");
        assert!(arguments(&Choice { colour1: "red".into(), ..Choice::default() }).is_err());
    }

    #[test]
    fn saved_choices_keep_working() {
        let c: Choice = toml::from_str("mode = \"breathe\"").unwrap();
        assert!(c.mode == "breathe" && c.follow_theme);
        assert_eq!(toml::from_str::<Choice>(&toml::to_string_pretty(&c).unwrap()).unwrap(), c);
        let own = Choice { follow_theme: false, colour1: "#123456".into(), ..Choice::default() };
        assert_eq!(resolved(&own).colour1, "#123456");
        assert!(colour_arg("#7AA2F7").unwrap() == "#7aa2f7" && colour_arg("7aa2f7").is_err());
    }
}
