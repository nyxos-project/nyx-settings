//! Settings kept by the laptop's firmware: GPU mode, boot sound, panel options,
//! and the CPU and GPU power limits.

use crate::bus::{self, ARMOURY, Asusd, Props};
use crate::{bool_arg, live, num_arg, options, paths, refresh, toast};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// One of a few fixed values.
    Choice(Vec<i64>),
    /// A number in a range, with the firmware's default.
    Range { min: i64, max: i64, step: i64, default: Option<i64> },
    /// Shown but not changeable.
    Fixed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    path: String,
    name: String,
    current: i64,
    kind: Kind,
}

pub fn attributes(a: &Asusd) -> Vec<Attribute> {
    a.each(ARMOURY).filter_map(|(path, p)| attribute(path, p)).collect()
}

fn attribute(path: &str, p: &Props) -> Option<Attribute> {
    let name = path.rsplit('/').next()?.to_string();
    let current = p.int("CurrentValue")?;
    // -1 stands for "there isn't one".
    let known = |prop: &str| p.int(prop).filter(|v| *v >= 0);
    let choices = p.ints("PossibleValues");
    let kind = if READ_ONLY.contains(&name.as_str()) {
        Kind::Fixed
    } else if !choices.is_empty() {
        Kind::Choice(choices)
    } else if let (Some(min), Some(max)) = (known("MinValue"), known("MaxValue"))
        && min < max
    {
        Kind::Range { min, max, step: known("ScalarIncrement").unwrap_or(1).max(1), default: known("DefaultValue") }
    } else {
        Kind::Fixed
    };
    Some(Attribute { path: path.to_string(), name, current, kind })
}

const READ_ONLY: [&str; 3] = ["charge_mode", "nv_base_tgp", "egpu_connected"];
/// Shown in their own places instead of the firmware group.
const ELSEWHERE: [&str; 3] = ["charge_mode", "gpu_mux_mode", "dgpu_disable"];

fn is_limit(name: &str) -> bool {
    name.starts_with("ppt_") || name.starts_with("nv_")
}

/// Title, description, unit and icon.
fn about(name: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    const CPU: &str = "power-profile-performance-symbolic";
    const GPU: &str = "video-display-symbolic";
    const PANEL: &str = "display-brightness-symbolic";
    const KEYBOARD: &str = "keyboard-brightness-symbolic";
    match name {
        "boot_sound" => ("Boot sound", "The ASUS sound at power-on", "", "audio-volume-high-symbolic"),
        "panel_overdrive" | "panel_od" => ("Panel overdrive", "Faster pixel response", "", PANEL),
        "panel_hd_mode" => ("Panel resolution", "", "", PANEL),
        "mini_led_mode" => ("Mini LED zones", "Local dimming for deeper blacks", "", PANEL),
        "screen_auto_brightness" => ("Automatic screen brightness", "Follows the light around you", "", PANEL),
        "mcu_powersave" => {
            ("Controller power saving", "Turns the controller's chip off during sleep", "", "battery-good-symbolic")
        }
        "egpu_connected" => ("External GPU connected", "", "", GPU),
        "egpu_enable" => ("External GPU", "Uses the GPU in a connected XG Mobile", "", GPU),
        "kbd_leds_awake" => ("Keyboard light while awake", "", "", KEYBOARD),
        "kbd_leds_sleep" => ("Keyboard light while asleep", "", "", KEYBOARD),
        "kbd_leds_boot" => ("Keyboard light at boot", "", "", KEYBOARD),
        "kbd_leds_shutdown" => ("Keyboard light at shutdown", "", "", KEYBOARD),
        "apu_mem" => ("Memory for graphics", "", " GB", GPU),
        "cores_performance" => ("Performance cores in use", "", "", CPU),
        "cores_efficiency" => ("Efficiency cores in use", "", "", CPU),
        "nv_base_tgp" => ("GPU base power", "The NVIDIA GPU's guaranteed power", " W", GPU),
        "nv_dynamic_boost" => ("GPU dynamic boost", "Extra power the GPU may borrow from the CPU", " W", GPU),
        "nv_temp_target" => ("GPU temperature target", "The GPU slows down to stay under this", " °C", GPU),
        "nv_tgp" => ("GPU power limit", "Total power the NVIDIA GPU may use", " W", GPU),
        "ppt_pl1_spl" => ("CPU sustained power", "For long workloads (PL1)", " W", CPU),
        "ppt_pl2_sppt" => ("CPU boost power", "For short bursts (PL2)", " W", CPU),
        "ppt_pl3_fppt" | "ppt_fppt" => ("CPU fast boost power", "For the shortest bursts (PL3)", " W", CPU),
        "ppt_apu_sppt" => ("Processor sustained power", "For the CPU and its graphics together", " W", CPU),
        "ppt_platform_sppt" => ("Laptop sustained power", "For the whole laptop", " W", CPU),
        _ => ("", "", "", "emblem-system-symbolic"),
    }
}

fn needs_restart(name: &str) -> bool {
    matches!(name, "egpu_enable" | "apu_mem" | "cores_performance" | "cores_efficiency" | "panel_hd_mode")
}

fn row(a: &Attribute) -> Value {
    let (title, desc, unit, icon) = about(&a.name);
    let title = if title.is_empty() {
        let mut s = a.name.replace('_', " ");
        if let Some(c) = s.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        s
    } else {
        title.to_string()
    };
    let is_temp = unit == " °C";
    let mut row = match &a.kind {
        Kind::Fixed => json!({ "kind": "info", "value": match a.name.as_str() {
            "egpu_connected" => if a.current == 1 { "Yes" } else { "No" }.to_string(),
            _ if is_temp => temperature(a.current as f64),
            _ => format!("{}{}", a.current, unit.replace(' ', "\u{a0}")),
        }, "tooltip": desc }),
        Kind::Choice(c) if c.len() == 2 && c.contains(&0) && c.contains(&1) => {
            json!({ "kind": "switch", "value": a.current == 1 })
        }
        Kind::Choice(c) => {
            let label = |v: &i64| match (a.name.as_str(), v) {
                ("mini_led_mode", 0) => "Off".to_string(),
                ("mini_led_mode", 1) => "On".to_string(),
                ("mini_led_mode", 2) => "Strong".to_string(),
                _ => format!("Mode {v}"),
            };
            let opts: Vec<(String, String)> = c.iter().map(|v| (v.to_string(), label(v))).collect();
            json!({ "kind": "choice", "options": options(&opts), "value": a.current.to_string() })
        }
        Kind::Range { min, max, step, default } => {
            let mut r = json!({ "kind": "slider", "value": a.current, "min": min, "max": max, "step": step, "on_release": true });
            if is_temp {
                r["temperature"] = json!(true)
            } else {
                r["unit"] = json!(unit)
            }
            if let Some(d) = default {
                r["reset"] = json!(d);
            }
            r
        }
    };
    row["key"] = json!(format!("attr:{}", a.name));
    row["title"] = json!(title);
    row["desc"] = json!(desc);
    row["icon"] = json!(icon);
    if needs_restart(&a.name) {
        row["tag"] = json!("Restart needed");
    }
    row
}

pub fn temperature(celsius: f64) -> String {
    if paths::fahrenheit() {
        format!("{}\u{a0}°F", (celsius * 1.8 + 32.0).round())
    } else {
        format!("{}\u{a0}°C", celsius.round())
    }
}

/// Boot sound, panel options and whatever else this model has.
pub fn group(all: &[Attribute]) -> Option<Value> {
    let rows: Vec<Value> = all.iter().filter(|a| !is_limit(&a.name) && !ELSEWHERE.contains(&a.name.as_str())).map(row).collect();
    (!rows.is_empty()).then(|| json!({ "title": "Firmware", "rows": rows }))
}

/// What the laptop is charging from.
pub fn charger(all: &[Attribute]) -> Option<&'static str> {
    match all.iter().find(|a| a.name == "charge_mode")?.current {
        1 => Some("Power adapter"),
        2 => Some("USB-C"),
        _ => None,
    }
}

// ----- GPU mode -----

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GpuMode {
    Integrated,
    Hybrid,
    Dedicated,
}

impl GpuMode {
    fn key(self) -> &'static str {
        match self {
            GpuMode::Integrated => "integrated",
            GpuMode::Hybrid => "hybrid",
            GpuMode::Dedicated => "dedicated",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GpuMode::Integrated => "Integrated",
            GpuMode::Hybrid => "Hybrid",
            GpuMode::Dedicated => "Dedicated",
        }
    }
}

/// Which GPUs are in use, and what that becomes at the next restart. Two firmware
/// settings decide it: whether the dedicated GPU is off, and which GPU drives the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Gpu {
    pub now: GpuMode,
    pub next: GpuMode,
    modes: Vec<GpuMode>,
}

fn gpu_mode(off: Option<i64>, mux: Option<i64>) -> GpuMode {
    match (off, mux) {
        (_, Some(0)) => GpuMode::Dedicated,
        (Some(1), _) => GpuMode::Integrated,
        _ => GpuMode::Hybrid,
    }
}

pub fn gpu(a: &Asusd) -> Option<Gpu> {
    let find = |name: &str| a.each(ARMOURY).find(|(path, _)| path.rsplit('/').next() == Some(name)).map(|(_, p)| p);
    let (off, mux) = (find("dgpu_disable"), find("gpu_mux_mode"));
    if off.is_none() && mux.is_none() {
        return None;
    }
    let now = |p: Option<&Props>| p.and_then(|p| p.int("CurrentValue"));
    let next = |p: Option<&Props>| p.and_then(|p| p.int("QueuedGpuValue").filter(|v| *v >= 0).or(p.int("CurrentValue")));
    let mut modes = vec![GpuMode::Hybrid];
    if off.is_some() {
        modes.insert(0, GpuMode::Integrated);
    }
    if mux.is_some() {
        modes.push(GpuMode::Dedicated);
    }
    Some(Gpu { now: gpu_mode(now(off), now(mux)), next: gpu_mode(next(off), next(mux)), modes })
}

pub fn graphics(g: Option<&Gpu>, platform: Option<&Props>) -> Option<Value> {
    let mut rows = Vec::new();
    if let Some(g) = g {
        let opts: Vec<(&str, &str)> = g.modes.iter().map(|m| (m.key(), m.label())).collect();
        rows.push(json!({
            "kind": "segmented", "key": "gpu-mode", "title": "GPU mode", "icon": "video-display-symbolic",
            "desc": match g.next {
                GpuMode::Integrated => "NVIDIA is turned off. Longest battery life",
                GpuMode::Hybrid => "NVIDIA wakes for apps that need it",
                GpuMode::Dedicated => "NVIDIA drives the screen. Fastest, uses more power",
            },
            "options": options(&opts), "value": g.next.key(), "tag": "Restart needed", "refresh": true,
            "keywords": "gpu mux dgpu nvidia hybrid integrated dedicated optimus ultimate turn off graphics",
        }));
    }
    if let Some(p) = platform.filter(|p| p.has("DisableNvidiaPowerdOnBattery")) {
        rows.push(json!({
            "kind": "switch", "key": "nvidia-powerd", "title": "Pause Dynamic Boost on battery", "icon": "battery-good-symbolic",
            "desc": "Lets the NVIDIA GPU sleep. It returns when plugged in", "value": p.flag("DisableNvidiaPowerdOnBattery"),
            "keywords": "nvidia powerd dynamic boost battery",
        }));
    }
    (!rows.is_empty()).then(|| json!({ "title": "Graphics", "rows": rows }))
}

/// A note while a change waits for a restart.
pub fn waiting(g: Option<&Gpu>) -> Option<Value> {
    let text = match g {
        Some(g) if g.now != g.next => {
            format!(
                "GPU mode changes from {} to {} when you restart. Pick {} to cancel.",
                g.now.label(),
                g.next.label(),
                g.now.label()
            )
        }
        _ if live::restart_pending() => "A firmware change takes effect when you restart.".to_string(),
        _ => return None,
    };
    Some(json!({ "text": text, "warning": false }))
}

// ----- Power limits -----

/// The CPU's and GPU's limits. asusd only takes them while they're turned on for the
/// profile in use, and only turns them on where that profile has custom fan curves.
pub fn limits(all: &[Attribute], on: Option<bool>, profile: &str, plugged: bool, custom_fans: bool) -> Option<Value> {
    let mut rows: Vec<Value> = all.iter().filter(|a| is_limit(&a.name)).map(row).collect();
    if rows.is_empty() && on.is_none() {
        return None;
    }
    if let Some(on) = on {
        for r in rows.iter_mut().filter(|r| r["kind"] != "info") {
            r["disabled"] = json!(!on);
        }
        let when = if plugged { "plugged in" } else { "on battery" };
        let desc = if !on && !custom_fans {
            format!("Turn on custom fan curves for {profile} first")
        } else {
            format!("For {profile} while {when}. Off uses the firmware's limits")
        };
        rows.insert(
            0,
            json!({ "kind": "switch", "key": "tuning", "title": "Set my own limits", "icon": "emblem-system-symbolic",
                    "desc": desc, "value": on, "disabled": !on && !custom_fans, "refresh": true, "keywords": "profile tuning ppt" }),
        );
        if on && all.iter().any(resettable) {
            rows.push(
                json!({ "kind": "button", "key": "limits-reset", "title": "Reset every limit", "icon": "edit-undo-symbolic",
                              "desc": "To the firmware's defaults", "label": "Reset" }),
            );
        }
    }
    Some(json!({
        "kind": "disclosure", "key": "limits", "icon": "applications-engineering-symbolic", "title": "Power limits",
        "desc": "Higher limits make the laptop hotter and louder and drain the battery faster",
        "keywords": "power limit tgp ppt pl1 pl2 boost watts gpu cpu tuning advanced", "rows": rows,
    }))
}

fn resettable(a: &Attribute) -> bool {
    is_limit(&a.name) && matches!(a.kind, Kind::Range { default: Some(_), .. })
}

// ----- Set -----

fn write(a: &Attribute, value: i64) -> Result<()> {
    bus::set(&a.path, ARMOURY, "CurrentValue", "i", &[value.to_string()])
}

pub fn set(key: &str, value: &str, state: &Asusd) -> Result<Option<Value>> {
    let all = attributes(state);
    match key {
        "gpu-mode" => {
            let g = gpu(state).context("this laptop has no GPU mode to change")?;
            let mode =
                g.modes.iter().copied().find(|m| m.key() == value).with_context(|| format!("no GPU mode called {value}"))?;
            for a in &all {
                match a.name.as_str() {
                    "dgpu_disable" => write(a, (mode == GpuMode::Integrated) as i64)?,
                    "gpu_mux_mode" => write(a, (mode != GpuMode::Dedicated) as i64)?,
                    _ => {}
                }
            }
            let text =
                if mode == g.now { "GPU mode stays as it is".into() } else { format!("{} from the next restart", mode.label()) };
            Ok(Some(json!({ "toast": text, "refresh": true })))
        }
        "nvidia-powerd" => bus::set_platform("DisableNvidiaPowerdOnBattery", "b", bool_arg(value)?).map(|_| None),
        "tuning" => bus::set_platform("EnablePptGroup", "b", bool_arg(value)?).map(|_| refresh()),
        "limits-reset" => {
            for a in all.iter().filter(|a| resettable(a)) {
                bus::call(&a.path, ARMOURY, "RestoreDefault", "", &[])?;
            }
            Ok(Some(json!({ "toast": "Limits are back to the firmware's defaults", "refresh": true })))
        }
        k => {
            let name = k.strip_prefix("attr:").with_context(|| format!("unknown setting {k}"))?;
            let a = all.iter().find(|a| a.name == name).with_context(|| format!("this laptop has no {name}"))?;
            let n = bool_arg(value).map(i64::from).or_else(|_| num_arg(value))?;
            let fits = match &a.kind {
                Kind::Choice(c) => c.contains(&n),
                Kind::Range { min, max, .. } => (*min..=*max).contains(&n),
                Kind::Fixed => false,
            };
            if !fits {
                bail!("{name} can't be {n}");
            }
            write(a, n)?;
            Ok(if needs_restart(name) { toast("Restart to apply this change") } else { None })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::sample;

    fn find(name: &str) -> Attribute {
        attributes(&sample()).into_iter().find(|a| a.name == name).unwrap()
    }

    #[test]
    fn kinds_of_setting() {
        assert_eq!(find("boot_sound").kind, Kind::Choice(vec![0, 1]));
        assert_eq!(find("nv_tgp").kind, Kind::Range { min: 80, max: 110, step: 1, default: Some(90) });
        assert_eq!(find("nv_base_tgp").kind, Kind::Fixed);
        assert_eq!(find("charge_mode").kind, Kind::Fixed, "asusd refuses to change it");
    }

    #[test]
    fn rows_for_each() {
        let r = row(&find("panel_overdrive"));
        assert_eq!((r["kind"].as_str(), r["value"].as_bool()), (Some("switch"), Some(true)));
        let r = row(&find("nv_temp_target"));
        assert_eq!((r["temperature"].as_bool(), r["reset"].as_i64()), (Some(true), Some(87)));
        let r = row(&Attribute { path: String::new(), name: "x_y".into(), current: 3, kind: Kind::Fixed });
        assert_eq!((r["title"].as_str(), r["value"].as_str()), (Some("X y"), Some("3")));
    }

    #[test]
    fn every_setting_is_somewhere() {
        let all = attributes(&sample());
        let g = group(&all).unwrap();
        let l = limits(&all, Some(false), "Performance", true, true).unwrap();
        let text = format!("{g}{l}");
        for a in all.iter().filter(|a| !ELSEWHERE.contains(&a.name.as_str())) {
            assert!(text.contains(&format!("\"attr:{}\"", a.name)), "{} is missing", a.name);
        }
        assert!(gpu(&sample()).is_some() && charger(&all) == Some("Power adapter"));
    }

    #[test]
    fn limits_wait_for_what_asusd_needs() {
        let all = attributes(&sample());
        let state = |on, fans| {
            let l = limits(&all, Some(on), "Quiet", false, fans).unwrap();
            let slider = l["rows"].as_array().unwrap().iter().find(|r| r["kind"] == "slider").unwrap()["disabled"].clone();
            (l["rows"][0]["disabled"].clone(), slider)
        };
        assert_eq!(state(false, false), (json!(true), json!(true)));
        assert_eq!(state(false, true), (json!(false), json!(true)));
        assert_eq!(state(true, true), (json!(false), json!(false)));
        assert_eq!(state(true, false), (json!(false), json!(false)), "it can always be turned off");
    }

    #[test]
    fn gpu_modes() {
        let g = gpu(&sample()).unwrap();
        assert_eq!((g.now, g.next, g.modes.len()), (GpuMode::Hybrid, GpuMode::Hybrid, 3));
        assert_eq!(gpu_mode(Some(1), Some(1)), GpuMode::Integrated);
        assert_eq!(gpu_mode(Some(0), Some(0)), GpuMode::Dedicated);
        assert_eq!(gpu_mode(Some(1), None), GpuMode::Integrated);
        let queued = Asusd::parse(
            &include_str!("testdata/gu605cw.json")
                .replace("\"QueuedGpuValue\": {\n      \"data\": -1", "\"QueuedGpuValue\": {\n      \"data\": 0"),
        )
        .unwrap();
        let g = gpu(&queued).unwrap();
        assert_eq!((g.now, g.next), (GpuMode::Hybrid, GpuMode::Dedicated));
        assert!(waiting(Some(&g)).unwrap()["text"].as_str().unwrap().contains("Hybrid to Dedicated"));
    }
}
