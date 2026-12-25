//! The ASUS page: performance, battery care, fans, graphics, firmware, ScreenPad,
//! the laptop's keys, and the advanced power settings.

use crate::bus::{self, Asusd, BACKLIGHT, FANS, PLATFORM, Props, ROOT};
use crate::firmware::{self, Gpu};
use crate::profiles::{self, Profile};
use crate::{bool_arg, fans, keys, live, num_arg, preview_supported, refresh, toast};
use anyhow::{Context, Result};
use serde_json::{Value, json};

pub fn describe(state: &Asusd) -> Value {
    let pane = preview_supported();
    let (product, board) = live::model();
    let plugged = live::plugged_in();
    let platform = state.first(PLATFORM);
    let attributes = firmware::attributes(state);
    let gpu = firmware::gpu(state);

    let mut groups = Vec::new();
    let all = platform.map(profiles::available).unwrap_or_default();
    let active = platform.map_or(Profile::Balanced, profiles::active);
    if let Some(p) = platform.filter(|_| !all.is_empty()) {
        groups.push(profiles::group(p));
    }
    groups.extend(platform.and_then(|p| battery(p, firmware::charger(&attributes))));

    let mut graph = None;
    let mut custom_fans = false;
    if state.has(FANS) && !all.is_empty() {
        let editing = fans::editing(&all, active);
        let curves = fans::curves(editing);
        let (group, g) = fans::group(&all, editing, &curves, pane);
        groups.push(group);
        graph = g;
        let in_use = if editing == active { curves } else { fans::curves(active) };
        custom_fans = in_use.iter().any(|c| c.enabled);
    }
    groups.extend(firmware::graphics(gpu.as_ref(), platform));
    groups.extend(firmware::group(&attributes));
    groups.extend(state.first(BACKLIGHT).and_then(screenpad));
    groups.push(keys::group());

    let tuning = platform.filter(|p| p.has("EnablePptGroup")).map(|p| p.flag("EnablePptGroup"));
    // Without fan curves asusd asks for none.
    let may_tune = custom_fans || !state.has(FANS);
    let advanced: Vec<Value> =
        [firmware::limits(&attributes, tuning, active.label(), plugged, may_tune), platform.and_then(profiles::energy)]
            .into_iter()
            .flatten()
            .collect();
    if !advanced.is_empty() {
        groups.push(json!({ "title": "Advanced", "rows": advanced }));
    }

    let banners: Vec<Value> = firmware::waiting(gpu.as_ref()).into_iter().collect();
    if !pane {
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        return json!({ "subtitle": format!("<b>{}</b> · {}", esc(&product), esc(&board)), "banners": banners, "groups": groups });
    }
    json!({ "banners": banners, "groups": groups, "poll": 3, "preview": preview(&product, &board, platform, gpu.as_ref(), graph) })
}

/// The page while asusd can't be reached.
pub fn unavailable(why: &str) -> Value {
    json!({
        "banners": [{ "text": format!("These settings can't be read: {}.", why.trim_end_matches('.')), "warning": true }],
        "groups": [
            { "title": "ASUS service", "rows": [{
                "kind": "button", "key": "start-asusd", "title": "Start asusd", "icon": "view-refresh-symbolic",
                "desc": "The service that controls the laptop", "label": "Start",
            }]},
            keys::group(),
        ],
    })
}

/// The laptop and what it's doing now, with the fan curve being edited.
fn preview(product: &str, board: &str, platform: Option<&Props>, gpu: Option<&Gpu>, graph: Option<Value>) -> Value {
    let mut items = Vec::new();
    if let Some(p) = platform.filter(|p| p.has("PlatformProfile")) {
        items.push(json!({ "label": "Profile", "value": profiles::active(p).label(), "sub": "Fn F5 cycles" }));
    }
    if let Some(b) = live::battery() {
        let limit = platform.and_then(|p| p.int("ChargeControlEndThreshold")).unwrap_or(100);
        let watts = if b.watts >= 1.0 { format!(" · {} W", b.watts.round()) } else { String::new() };
        let sub = match b.status.as_str() {
            "Charging" if limit < 100 => format!("Charging to {limit}%{watts}"),
            "Charging" => format!("Charging{watts}"),
            "Discharging" => format!("On battery{watts}"),
            _ => "Plugged in".to_string(),
        };
        let tone = if b.percent <= 15 && b.status == "Discharging" { "bad" } else { "good" };
        items.push(json!({ "label": "Battery", "value": format!("{}%", b.percent), "sub": sub, "tone": tone }));
    }
    if let Some(c) = live::cpu_temp() {
        let fans: Vec<String> = live::fan_rpm().into_iter().map(thousands).collect();
        let sub = if fans.is_empty() { String::new() } else { format!("Fans {} rpm", fans.join(" · ")) };
        items.push(
            json!({ "label": "CPU", "value": firmware::temperature(c), "sub": sub, "tone": if c >= 90.0 { "warn" } else { "" } }),
        );
    }
    if let Some(g) = gpu {
        let sub = match (g.now == g.next, g.now, live::nvidia_awake()) {
            (false, ..) => format!("{} after a restart", g.next.label()),
            (_, firmware::GpuMode::Integrated, _) => "NVIDIA turned off".into(),
            (_, _, Some(true)) => "NVIDIA awake".into(),
            (_, _, Some(false)) => "NVIDIA asleep".into(),
            _ => String::new(),
        };
        items.push(json!({ "label": "GPU", "value": g.now.label(), "sub": sub }));
    }
    let mut line = vec![board.to_string()];
    line.extend(platform.and_then(|p| p.text("Version")).map(|v| format!("asusd {v}")));
    line.retain(|l| !l.is_empty());
    let mut blocks = vec![json!({
        "kind": "device", "picture": "laptop", "title": if product.is_empty() { "ASUS laptop" } else { product },
        "line": line.join(" · "), "items": items,
    })];
    blocks.extend(graph);
    json!({ "blocks": blocks, "foot": "Profiles change with Fn F5 too; Settings follows.", "foot_icon": "emblem-ok-symbolic" })
}

fn thousands(n: u64) -> String {
    if n < 1000 { n.to_string() } else { format!("{},{:03}", n / 1000, n % 1000) }
}

// ----- Battery -----

fn battery(p: &Props, charger: Option<&str>) -> Option<Value> {
    let limit = p.int("ChargeControlEndThreshold")?;
    let after = live::limit_after_full_charge().filter(|_| limit == 100);
    let once = match after {
        Some(back) => format!("Under way. The limit goes back to {back}% when you unplug"),
        None if limit == 100 => "For when there's a limit".to_string(),
        None => format!("The limit goes back to {limit}% when you unplug"),
    };
    let mut rows = vec![
        json!({ "kind": "slider", "key": "charge-limit", "title": "Charge limit", "icon": "battery-level-80-symbolic",
                "desc": "80% keeps the battery healthy if it's usually plugged in", "value": limit, "min": 20, "max": 100, "step": 5,
                "unit": "%", "marks": [60, 80, 100], "on_release": true, "refresh": true, "keywords": "battery charge limit 80 health" }),
        json!({ "kind": "button", "key": "charge-once", "title": "Charge to full once", "icon": "battery-full-charging-symbolic",
                "desc": once, "label": "Charge to 100%", "disabled": limit == 100, "refresh": true }),
    ];
    if let Some(b) = live::battery()
        && let Some(health) = b.health
    {
        let cycles = b.cycles.map(|c| format!(" · {c} cycles")).unwrap_or_default();
        rows.push(json!({ "kind": "info", "key": "health", "title": "Battery health", "icon": "battery-good-symbolic",
                          "value": format!("{health}%{cycles}"), "tooltip": "How much of its original capacity is left" }));
    }
    if let Some(from) = charger {
        rows.push(
            json!({ "kind": "info", "key": "charger", "title": "Charging from", "icon": "ac-adapter-symbolic", "value": from }),
        );
    }
    Some(json!({ "title": "Battery care", "rows": rows }))
}

// ----- ScreenPad -----

fn screenpad(p: &Props) -> Option<Value> {
    let brightness = p.int("ScreenpadBrightness")?.clamp(0, 100);
    let gamma = p.text("ScreenpadGamma").and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0).clamp(0.5, 2.0);
    let icon = "display-brightness-symbolic";
    let mut rows = Vec::new();
    if p.has("ScreenpadPower") {
        rows.push(json!({ "kind": "switch", "key": "screenpad-power", "title": "ScreenPad", "icon": icon, "value": p.flag("ScreenpadPower") }));
    }
    rows.extend([
        json!({ "kind": "slider", "key": "screenpad-brightness", "title": "Brightness", "icon": icon, "value": brightness, "min": 0, "max": 100, "unit": "%" }),
        json!({ "kind": "switch", "key": "screenpad-sync", "title": "Match the main display's brightness", "icon": icon,
                "value": p.flag("ScreenpadSyncWithPrimary") }),
        json!({ "kind": "slider", "key": "screenpad-gamma", "title": "Gamma", "desc": "1.0 is linear", "icon": icon, "value": gamma,
                "min": 0.5, "max": 2.0, "step": 0.1, "digits": 1 }),
    ]);
    Some(json!({ "title": "ScreenPad", "rows": rows }))
}

// ----- Set -----

pub fn set(key: &str, value: &str) -> Result<Option<Value>> {
    if key.starts_with("key:") || key.starts_with("key-cmd:") {
        return keys::set(key, value);
    }
    if key == "start-asusd" {
        crate::cmd::run(&["systemctl", "start", "asusd.service"])?;
        return Ok(Some(json!({ "toast": "asusd is running", "refresh": true, "reload": true })));
    }
    let state = Asusd::read()?;
    let platform = || state.first(PLATFORM).context("asusd has no profiles for this laptop");
    let pad = |prop: &str, signature: &str, value: String| bus::set(ROOT, BACKLIGHT, prop, signature, &[value]).map(|_| None);
    match key {
        k if k == "profile" || k.starts_with("profile-") || k.starts_with("energy-") => {
            profiles::set(k, value, platform()?, live::plugged_in())
        }
        k if k.starts_with("fan-") || k.starts_with("fan/") => {
            let p = platform()?;
            fans::set(k, value, &profiles::available(p), profiles::active(p))
        }
        "charge-limit" => {
            bus::set_platform("ChargeControlEndThreshold", "y", num_arg(value)?.clamp(20, 100))?;
            tell_omarchy();
            Ok(refresh())
        }
        "charge-once" => {
            bus::call(ROOT, PLATFORM, "OneShotFullCharge", "", &[])?;
            tell_omarchy();
            Ok(toast("Charging to 100% once").map(|mut t| {
                t["refresh"] = json!(true);
                t
            }))
        }
        "screenpad-power" => pad("ScreenpadPower", "b", bool_arg(value)?.to_string()),
        "screenpad-brightness" => pad("ScreenpadBrightness", "i", num_arg(value)?.clamp(0, 100).to_string()),
        "screenpad-sync" => pad("ScreenpadSyncWithPrimary", "b", bool_arg(value)?.to_string()),
        "screenpad-gamma" => {
            let gamma: f64 = value.parse().context("gamma is a number")?;
            pad("ScreenpadGamma", "s", format!("{:.1}", gamma.clamp(0.5, 2.0)))
        }
        k => firmware::set(k, value, &state),
    }
}

/// Omarchy's bar shows the charge limit; have it look again.
fn tell_omarchy() {
    if crate::cmd::present("omarchy-shell") {
        let _ = crate::cmd::output(&["omarchy-shell", "-q", "battery", "refreshChargeLimit"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::sample;

    #[test]
    fn small_things() {
        assert_eq!((thousands(980), thousands(2600), thousands(10_050)), ("980".into(), "2,600".into(), "10,050".into()));
    }

    #[test]
    fn a_full_charge_needs_a_limit_to_ignore() {
        let a = sample();
        let g = battery(a.first(PLATFORM).unwrap(), Some("USB-C")).unwrap();
        assert_eq!(g["rows"][1]["disabled"], true);
        assert_eq!(g["rows"].as_array().unwrap().last().unwrap()["value"], "USB-C");
    }

    #[test]
    fn the_screenpad_only_where_there_is_one() {
        assert!(screenpad(sample().first(BACKLIGHT).unwrap()).is_none());
        let a = Asusd::parse(
            r#"{"data":[{"/x":{"xyz.ljones.Backlight":{"ScreenpadBrightness":{"data":40},"ScreenpadGamma":{"data":"1.4"},"ScreenpadPower":{"data":true}}}}]}"#,
        )
        .unwrap();
        let g = screenpad(a.first(BACKLIGHT).unwrap()).unwrap();
        assert_eq!((g["rows"][0]["value"].clone(), g["rows"][3]["value"].clone()), (json!(true), json!(1.4)));
    }
}
