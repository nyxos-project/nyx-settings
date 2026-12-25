//! The Aura Lighting page: the keyboard, when the lights are on, the Slash lightbar,
//! AniMe Matrix, XG Mobile and drive lights.

use crate::aura::{self, Choice};
use crate::bus::{ANIME, AURA, Asusd, DRIVES, Props, SLASH, XGM};
use crate::{asusctl, bool_arg, num_arg, options, preview_supported, refresh};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub fn available(a: &Asusd) -> bool {
    [AURA, SLASH, ANIME, DRIVES, XGM].iter().any(|i| a.has(i))
}

pub fn describe(a: &Asusd) -> Value {
    let pane = preview_supported();
    let mut groups = Vec::new();
    let mut colours = Vec::new();
    if let Some(p) = a.first(AURA) {
        let (group, picked) = keyboard(p, pane);
        groups.push(group);
        colours = picked;
        groups.extend(when_lit(a));
    }
    if let Some(p) = a.first(SLASH) {
        groups.push(slash(p));
    }
    if let Some(p) = a.first(ANIME) {
        groups.push(anime(p));
    }
    if let Some(p) = a.first(XGM) {
        groups.push(json!({ "title": "XG Mobile", "rows": [
            { "kind": "switch", "key": "xgm", "title": "Light", "icon": "display-brightness-symbolic",
              "desc": "On a connected XG Mobile dock", "value": p.flag("XgmLedEnabled") }
        ]}));
    }
    if let Some(p) = a.first(DRIVES) {
        groups.push(drives(p));
    }
    if !pane {
        return json!({ "groups": groups });
    }
    json!({ "groups": groups, "poll": 5, "preview": preview(a, colours) })
}

/// The keyboard lit as it is now, its colours, and the lightbar.
fn preview(a: &Asusd, colours: Vec<Value>) -> Value {
    let mut blocks = Vec::new();
    let mut line = String::new();
    if let Some(p) = a.first(AURA) {
        let c = aura::resolved(&aura::current(p));
        let e = aura::by_key(&c.mode);
        line = match (p.int("Brightness"), e.colours) {
            (Some(0), _) => "Off".into(),
            (_, 0) => e.label.into(),
            _ if c.follow_theme => format!("{} in the theme's colour", e.label),
            _ => format!("{} · {}", e.label, c.colour1),
        };
        blocks.push(json!({ "kind": "picture", "picture": "keyboard", "accent": c.colour1 }));
    }
    if !colours.is_empty() {
        blocks.push(json!({ "kind": "rows", "title": "Colour", "rows": colours }));
    }
    if let Some(p) = a.first(SLASH) {
        let sub = if p.flag("Enabled") {
            let mut parts = vec![slash_animation(p), format!("{}%", slash_percent(p))];
            if p.flag("ShowBatteryWarning") {
                parts.push("flashes when the battery is low".into());
            }
            parts.join(" · ")
        } else {
            "Off".into()
        };
        blocks.push(json!({ "kind": "list", "items": [{ "icon": "display-brightness-symbolic", "label": "Slash lightbar", "sub": sub }] }));
    }
    json!({ "title": "Keyboard", "line": line, "blocks": blocks,
            "foot": "The keyboard's own keys change it too; Settings follows.", "foot_icon": "emblem-ok-symbolic" })
}

// ----- Keyboard -----

const LEVELS: [(&str, &str); 4] = [("off", "Off"), ("low", "Low"), ("med", "Medium"), ("high", "High")];

fn level(p: &Props) -> &'static str {
    p.int("Brightness").and_then(|b| LEVELS.get(b as usize)).map_or("", |l| l.0)
}

fn level_arg(value: &str) -> Result<String> {
    let n = LEVELS.iter().position(|(id, _)| *id == value).with_context(|| format!("no brightness called {value}"))?;
    Ok(n.to_string())
}

/// The keyboard's controls, and (with a preview pane) its colour pickers to draw there.
fn keyboard(p: &Props, pane: bool) -> (Value, Vec<Value>) {
    let mut rows = Vec::new();
    let mut colours = Vec::new();
    if p.has("Brightness") {
        rows.push(json!({
            "kind": "segmented", "key": "brightness", "title": "Brightness", "desc": "Keys too", "icon": "keyboard-brightness-symbolic",
            "options": options(&LEVELS), "value": level(p), "keywords": "keyboard backlight brightness",
        }));
    }
    let effects = aura::effects(p);
    if !effects.is_empty() {
        let c = aura::current(p);
        let e = aura::by_key(&c.mode);
        let opts: Vec<(&str, &str)> = effects.iter().map(|e| (e.key, e.label)).collect();
        rows.push(json!({
            "kind": "segmented", "key": "effect", "title": "Effect", "icon": "starred-symbolic", "options": options(&opts),
            "value": c.mode, "refresh": true, "keywords": "aura rgb lighting animation rainbow breathe static pulse effect",
        }));
        if e.colours >= 1 {
            rows.push(json!({
                "kind": "switch", "key": "follow-theme", "title": "Follow the theme", "icon": "applications-graphics-symbolic",
                "desc": "Takes the theme's keyboard colour", "value": c.follow_theme, "refresh": true,
            }));
            let mut first = json!({
                "kind": "colour", "key": "colour1", "title": if pane { "" } else { "Colour" }, "value": aura::resolved(&c).colour1,
                "refresh": true, "keywords": "colour color rgb hex",
            });
            if let Some(t) = aura::theme_colour() {
                first["theme"] = json!({ "label": "Theme", "colour": t });
            }
            if pane { colours.push(first) } else { rows.push(first) }
        }
        if e.colours >= 2 {
            let second = json!({
                "kind": "colour", "key": "colour2", "title": "Second colour",
                "desc": "The effect moves between the two", "value": c.colour2,
            });
            if pane { colours.push(second) } else { rows.push(second) }
        }
        // Breathe takes a speed, but the keyboard ignores it.
        if e.speed && e.key != "breathe" {
            rows.push(json!({
                "kind": "segmented", "key": "speed", "title": "Speed", "icon": "media-seek-forward-symbolic",
                "options": options(&[("low", "Slow"), ("med", "Medium"), ("high", "Fast")]), "value": c.speed,
            }));
        }
        if e.direction {
            rows.push(json!({
                "kind": "segmented", "key": "direction", "title": "Direction", "icon": "object-flip-horizontal-symbolic",
                "options": options(&[("left", "←"), ("right", "→"), ("up", "↑"), ("down", "↓")]), "value": c.direction,
            }));
        }
    }
    (json!({ "title": "Keyboard", "note": "The backlight timeout is under Power &amp; Battery.", "rows": rows }), colours)
}

const ZONES: [&str; 7] = ["Logo", "Keyboard", "Lightbar", "Lid", "Rear glow", "Keyboard and lightbar", "Handheld"];

/// `[[[zone, boot, awake, sleep, shutdown], …]]`
fn zones(p: &Props) -> Vec<(i64, [bool; 4])> {
    p.value("LedPower")[0]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|z| {
            let on = |i: usize| z[i].as_bool().unwrap_or(false);
            Some((z[0].as_i64()?, [on(1), on(2), on(3), on(4)]))
        })
        .collect()
}

fn when_lit(a: &Asusd) -> Option<Value> {
    let rows: Vec<Value> = a
        .each(AURA)
        .flat_map(|(_, p)| zones(p))
        .filter_map(|(zone, on)| {
            Some(json!({
                "kind": "chips", "key": format!("power:{zone}"), "title": ZONES.get(zone as usize)?,
                "labels": ["Boot", "Awake", "Sleep", "Shutdown"], "value": on,
                "keywords": "boot awake sleep shutdown power state startup",
            }))
        })
        .collect();
    (!rows.is_empty()).then(|| {
        json!({ "title": "When the lights are on",
                "note": "Leave <b>Sleep</b> off so the keyboard is dark while the laptop sleeps.", "rows": rows })
    })
}

/// `(a(ubbbb))` with one zone changed, as busctl takes it.
fn zone_arguments(all: &[(i64, [bool; 4])], zone: i64, on: [bool; 4]) -> Vec<String> {
    let mut a = vec![all.len().to_string()];
    for (z, was) in all {
        a.push(z.to_string());
        a.extend((if *z == zone { on } else { *was }).iter().map(bool::to_string));
    }
    a
}

// ----- Slash -----

const ANIMATIONS: [(i64, &str); 16] = [
    (0x06, "Static"),
    (0x10, "Bounce"),
    (0x12, "Slash"),
    (0x13, "Loading"),
    (0x1d, "Bit Stream"),
    (0x1a, "Transmission"),
    (0x19, "Flow"),
    (0x25, "Flux"),
    (0x24, "Phantom"),
    (0x26, "Spectrum"),
    (0x32, "Hazard"),
    (0x33, "Interfacing"),
    (0x34, "Ramp"),
    (0x42, "Game Over"),
    (0x43, "Start"),
    (0x44, "Buzzer"),
];

/// When it plays, besides while you're using the laptop.
const SHOW: [(&str, &str); 5] = [
    ("Boot", "ShowOnBoot"),
    ("Shutdown", "ShowOnShutdown"),
    ("Sleep", "ShowOnSleep"),
    ("On battery", "ShowOnBattery"),
    ("Lid closed", "ShowOnLidClosed"),
];

fn slash_animation(p: &Props) -> String {
    let id = p.int("Mode").unwrap_or(-1);
    ANIMATIONS.iter().find(|(i, _)| *i == id).map_or(format!("Animation {id}"), |(_, n)| n.to_string())
}

fn slash_percent(p: &Props) -> i64 {
    (p.int("Brightness").unwrap_or(0) as f64 / 2.55).round() as i64
}

fn slash(p: &Props) -> Value {
    let mut animations: Vec<(String, String)> = ANIMATIONS.iter().map(|(i, n)| (i.to_string(), n.to_string())).collect();
    let mode = p.int("Mode").unwrap_or(-1);
    if !ANIMATIONS.iter().any(|(i, _)| *i == mode) {
        animations.push((mode.to_string(), slash_animation(p)));
    }
    let show: Vec<&(&str, &str)> = SHOW.iter().filter(|(_, prop)| p.has(prop)).collect();
    json!({ "title": "Slash lightbar", "rows": [{
        "kind": "switch", "key": "slash", "title": "Slash lightbar", "icon": "display-brightness-symbolic",
        "desc": "The white lights on the lid", "value": p.flag("Enabled"), "refresh": true,
        "keywords": "slash led lid strip lightbar",
        "rows": [
            { "kind": "choice", "key": "slash-mode", "title": "Animation", "options": options(&animations), "value": mode.to_string(), "refresh": true },
            { "kind": "slider", "key": "slash-brightness", "title": "Brightness", "value": slash_percent(p),
              "min": 1, "max": 100, "unit": "%", "on_release": true },
            { "kind": "slider", "key": "slash-interval", "title": "Pause between animations", "desc": "0 repeats straight away",
              "value": p.int("Interval").unwrap_or(0), "min": 0, "max": 5, "on_release": true, "keywords": "interval delay repeat pause gap" },
            { "kind": "chips", "key": "slash-when", "title": "Show the animation", "desc": "Besides while you're using the laptop",
              "labels": show.iter().map(|s| s.0).collect::<Vec<_>>(), "value": show.iter().map(|s| p.flag(s.1)).collect::<Vec<_>>(),
              "keywords": "boot shutdown sleep battery lid closed show animation" },
            { "kind": "switch", "key": "slash-warning", "title": "Low battery warning",
              "desc": "Flashes when the battery is low", "value": p.flag("ShowBatteryWarning"), "refresh": true },
        ],
    }]})
}

// ----- AniMe Matrix -----

const ANIME_SWITCHES: [(&str, &str, &str, &str); 5] = [
    ("anime-display", "Display", "The lights on the lid", "EnableDisplay"),
    ("anime-builtins", "Built-in animations", "Plays the firmware's own", "BuiltinsEnabled"),
    ("anime-unplugged", "Off when unplugged", "", "OffWhenUnplugged"),
    ("anime-suspended", "Off when asleep", "", "OffWhenSuspended"),
    ("anime-lid", "Off when the lid is closed", "", "OffWhenLidClosed"),
];

fn anime(p: &Props) -> Value {
    let mut rows: Vec<Value> = ANIME_SWITCHES
        .iter()
        .filter(|(.., prop)| p.has(prop))
        .map(|(key, title, desc, prop)| {
            json!({ "kind": "switch", "key": key, "title": title, "desc": desc, "value": p.flag(prop), "keywords": "anime matrix lid" })
        })
        .collect();
    let brightness = json!({ "kind": "segmented", "key": "anime-brightness", "title": "Brightness", "options": options(&LEVELS), "value": level(p) });
    rows.insert(rows.len().min(1), brightness);
    rows.push(json!({ "kind": "button", "key": "anime-clear", "title": "Clear the display", "label": "Clear" }));
    json!({ "title": "AniMe Matrix", "rows": rows })
}

// ----- Lights on external ASUS drives -----

const DRIVE_EFFECTS: [&str; 15] = [
    "Off",
    "Static",
    "Breathe",
    "Flashing",
    "RainbowCycle",
    "RainbowWave",
    "RainbowCycleBreathe",
    "ChaseFade",
    "RainbowCycleChaseFade",
    "Chase",
    "RainbowCycleChase",
    "RainbowCycleWave",
    "RainbowPulseChase",
    "RandomFlicker",
    "DoubleFade",
];

/// `RainbowCycle` → `Rainbow Cycle`.
fn spaced(name: &str) -> String {
    name.chars().enumerate().fold(String::new(), |mut s, (i, c)| {
        if i > 0 && c.is_uppercase() {
            s.push(' ');
        }
        s.push(c);
        s
    })
}

/// asusd has the effect as `[mode, speed, direction, [r, g, b] × 4]`.
fn drives(p: &Props) -> Value {
    let now = p.value("LedModeData");
    let effects: Vec<(&str, String)> = DRIVE_EFFECTS.iter().map(|e| (*e, spaced(e))).collect();
    let effect = now[0].as_i64().or(p.int("LedMode")).and_then(|i| DRIVE_EFFECTS.get(i as usize)).copied().unwrap_or("");
    let colour = now[3].as_array().map(|c| c.iter().filter_map(Value::as_u64).map(|c| format!("{c:02x}")).collect::<String>());
    let direction = if now[2].as_i64() == Some(1) { "reverse" } else { "forward" };
    json!({ "title": "Drive lights", "note": "Lights on external ASUS drives.", "rows": [
        { "kind": "switch", "key": "scsi-enable", "title": "Lights", "value": p.flag("Enabled") },
        { "kind": "choice", "key": "scsi-mode", "title": "Effect", "options": options(&effects), "value": effect },
        { "kind": "choice", "key": "scsi-speed", "title": "Speed", "value": now[1].as_str().unwrap_or("med").to_lowercase(),
          "options": options(&[("slowest", "Slowest"), ("slow", "Slow"), ("med", "Medium"), ("fast", "Fast"), ("fastest", "Fastest")]) },
        { "kind": "choice", "key": "scsi-direction", "title": "Direction", "value": direction,
          "options": options(&[("forward", "Forward"), ("reverse", "Reverse")]) },
        { "kind": "colour", "key": "scsi-colour", "title": "Colour", "compact": true,
          "value": format!("#{}", colour.filter(|c| c.len() == 6).unwrap_or("7aa2f7".into())) },
    ]})
}

// ----- Set -----

/// Show a keyboard change, and keep it.
fn change(a: &Asusd, edit: impl FnOnce(&mut Choice)) -> Result<()> {
    let mut c = aura::current(a.first(AURA).context("no Aura keyboard")?);
    edit(&mut c);
    aura::apply(a, &c)?;
    aura::save(&c)
}

fn flags(value: &str) -> Vec<bool> {
    value.split(',').map(|b| b.trim() == "true").collect()
}

pub fn set(key: &str, value: &str, a: &Asusd) -> Result<Option<Value>> {
    let v = value.to_string();
    let switch = |interface: &str, prop: &str| a.set_all(interface, prop, "b", &[bool_arg(value)?.to_string()]);
    match key {
        "brightness" => a.set_all(AURA, "Brightness", "u", &[level_arg(value)?]).map(|_| None),
        "effect" => change(a, |c| c.mode = v).map(|_| refresh()),
        "speed" => change(a, |c| c.speed = v).map(|_| None),
        "direction" => change(a, |c| c.direction = v).map(|_| None),
        "colour2" => {
            let hex = aura::colour_arg(value)?;
            change(a, |c| c.colour2 = hex).map(|_| None)
        }
        "colour1" => {
            let hex = aura::colour_arg(value)?;
            // Picking the theme's swatch follows the theme; any other colour stops following.
            let follow = aura::theme_colour().as_deref() == Some(hex.as_str());
            change(a, |c| {
                c.colour1 = hex;
                c.follow_theme = follow;
            })
            .map(|_| refresh())
        }
        "follow-theme" => {
            let on = bool_arg(value)?;
            change(a, |c| {
                c.follow_theme = on;
                if on && let Some(t) = aura::theme_colour() {
                    c.colour1 = t;
                }
            })
            .map(|_| refresh())
        }
        "slash" => switch(SLASH, "Enabled").map(|_| refresh()),
        "slash-warning" => switch(SLASH, "ShowBatteryWarning").map(|_| refresh()),
        "slash-mode" => a.set_all(SLASH, "Mode", "y", &[num_arg(value)?.to_string()]).map(|_| refresh()),
        "slash-interval" => a.set_all(SLASH, "Interval", "y", &[num_arg(value)?.clamp(0, 5).to_string()]).map(|_| None),
        "slash-brightness" => {
            let raw = (num_arg(value)?.clamp(1, 100) as f64 * 2.55).round() as i64;
            a.set_all(SLASH, "Brightness", "y", &[raw.to_string()]).map(|_| None)
        }
        "slash-when" => {
            let p = a.first(SLASH).context("no Slash lightbar")?;
            // Send only the ones that changed.
            for ((_, prop), on) in SHOW.iter().filter(|(_, prop)| p.has(prop)).zip(flags(value)) {
                if p.flag(prop) != on {
                    a.set_all(SLASH, prop, "b", &[on.to_string()])?;
                }
            }
            Ok(None)
        }
        "xgm" => switch(XGM, "XgmLedEnabled").map(|_| None),
        "anime-brightness" => a.set_all(ANIME, "Brightness", "u", &[level_arg(value)?]).map(|_| None),
        "anime-clear" => asusctl(&["anime", "--clear"]).map(|_| None),
        "scsi-enable" => switch(DRIVES, "Enabled").map(|_| None),
        "scsi-mode" => asusctl(&["scsi", "--mode", value]).map(|_| None),
        "scsi-speed" => asusctl(&["scsi", "--speed", value]).map(|_| None),
        "scsi-direction" => asusctl(&["scsi", "--direction", value]).map(|_| None),
        "scsi-colour" => asusctl(&["scsi", "--colours", aura::colour_arg(value)?.trim_start_matches('#')]).map(|_| None),
        k => {
            if let Some((.., prop)) = ANIME_SWITCHES.iter().find(|s| s.0 == k) {
                return switch(ANIME, prop).map(|_| None);
            }
            let zone: i64 = k.strip_prefix("power:").with_context(|| format!("unknown setting {k}"))?.parse()?;
            let on: [bool; 4] = flags(value).try_into().map_err(|_| anyhow::anyhow!("expected four states"))?;
            for (path, p) in a.each(AURA) {
                let all = zones(p);
                if all.iter().any(|(z, _)| *z == zone) {
                    crate::bus::set(path, AURA, "LedPower", "(a(ubbbb))", &zone_arguments(&all, zone, on))?;
                    return Ok(None);
                }
            }
            bail!("this laptop has no such light")
        }
    }
}

/// Turn the Slash lightbar on or off, as a key does; whether it's now on.
pub fn toggle_slash() -> Result<bool> {
    let a = Asusd::read()?;
    let on = !a.first(SLASH).context("no Slash lightbar")?.flag("Enabled");
    a.set_all(SLASH, "Enabled", "b", &[on.to_string()])?;
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::sample;

    fn rows(v: &Value) -> Vec<Value> {
        v["rows"].as_array().unwrap().clone()
    }

    #[test]
    fn the_lightbar_shows_its_animation() {
        let a = sample();
        let p = a.first(SLASH).unwrap();
        assert_eq!((slash_animation(p).as_str(), slash_percent(p)), ("Bounce", 52));
        let inner = rows(&rows(&slash(p))[0]);
        assert_eq!(inner[0]["value"], "16");
        assert_eq!(inner[3]["labels"].as_array().unwrap().len(), 5);
        assert_eq!(inner[3]["value"], json!([true, true, false, false, true]));
    }

    #[test]
    fn lights_by_power_state() {
        let a = sample();
        let z = zones(a.first(AURA).unwrap());
        assert_eq!(z, [(1, [true, true, false, true])]);
        assert_eq!(when_lit(&a).unwrap()["rows"][0]["title"], "Keyboard");
        let two = [(0, [true; 4]), (1, [false; 4])];
        let sent = zone_arguments(&two, 1, [true, false, false, true]).join(" ");
        assert_eq!(sent, "2 0 true true true true 1 true false false true");
    }

    #[test]
    fn matrix_and_drive_lights_show_their_state() {
        let a = Asusd::parse(
            r#"{"data":[{"/a":{"xyz.ljones.Anime":{"Brightness":{"data":3},"EnableDisplay":{"data":true},"BuiltinsEnabled":{"data":false}},
               "xyz.ljones.ScsiAura":{"Enabled":{"data":true},"LedModeData":{"data":[4,"Fastest",1,[255,0,16],[0,0,0],[0,0,0],[0,0,0]]}}}}]}"#,
        )
        .unwrap();
        let r = rows(&anime(a.first(ANIME).unwrap()));
        assert_eq!(
            (r[0]["value"].clone(), r[1]["value"].clone(), r[2]["value"].clone()),
            (json!(true), json!("high"), json!(false))
        );
        let r = rows(&drives(a.first(DRIVES).unwrap()));
        let values: Vec<String> = r.iter().map(|r| r["value"].to_string().replace('"', "")).collect();
        assert_eq!(values, ["true", "RainbowCycle", "fastest", "reverse", "#ff0010"]);
        assert_eq!(spaced("RainbowCycleChase"), "Rainbow Cycle Chase");
    }
}
