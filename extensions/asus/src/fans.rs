//! Fan curves, for each profile and fan.

use crate::bus::{self, FANS, ROOT};
use crate::profiles::Profile;
use crate::{bool_arg, cmd, options, paths, refresh, toast};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

/// The hottest a curve's point can be set to, °C.
const HOTTEST: u32 = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// `CPU`, `GPU` or `MID`.
    pub fan: String,
    pub pwm: Vec<u32>,
    pub temp: Vec<u32>,
    pub enabled: bool,
}

impl Curve {
    fn id(&self) -> String {
        self.fan.to_lowercase()
    }

    fn label(&self) -> &str {
        if self.fan == "MID" { "Middle" } else { &self.fan }
    }
}

/// asusd's answer: `[["CPU", [pwm; 8], [temp; 8], enabled], …]`.
fn parse(answer: &Value) -> Vec<Curve> {
    let nums = |v: &Value| -> Vec<u32> {
        v.as_array().map(|a| a.iter().filter_map(|n| n.as_u64().map(|n| n as u32)).collect()).unwrap_or_default()
    };
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let temp = tidy(nums(&c[2]));
            let curve = Curve { fan: c[0].as_str()?.to_string(), pwm: nums(&c[1]), temp, enabled: c[3].as_bool()? };
            (!curve.pwm.is_empty() && curve.pwm.len() == curve.temp.len()).then_some(curve)
        })
        .collect()
}

/// Temperatures that fit the graph and rise from point to point. Some firmware ends a
/// curve with unused points at 255 °C.
fn tidy(mut temp: Vec<u32>) -> Vec<u32> {
    let mut top = HOTTEST;
    for t in temp.iter_mut().rev() {
        *t = (*t).min(top);
        top = t.saturating_sub(1);
    }
    for i in 1..temp.len() {
        temp[i] = temp[i].max(temp[i - 1] + 1);
    }
    temp
}

pub fn curves(profile: Profile) -> Vec<Curve> {
    bus::call(ROOT, FANS, "FanCurveData", "u", &[profile.id().to_string()]).map(|a| parse(&a)).unwrap_or_default()
}

fn percent(pwm: u32) -> u32 {
    (pwm * 100 + 127) / 255
}

fn pwm(percent: u32) -> u32 {
    (percent.min(100) * 255 + 50) / 100
}

// ----- The profile being edited -----

fn chosen_file() -> std::path::PathBuf {
    paths::state_dir().join("fan-profile")
}

/// The one picked last, else the active one.
pub fn editing(profiles: &[Profile], active: Profile) -> Profile {
    std::fs::read_to_string(chosen_file())
        .ok()
        .and_then(|s| Profile::from_key(s.trim()))
        .filter(|p| profiles.contains(p))
        .unwrap_or(active)
}

// ----- Describe -----

/// The controls, and (with a preview pane) the graph to draw there.
pub fn group(profiles: &[Profile], profile: Profile, curves: &[Curve], pane: bool) -> (Value, Option<Value>) {
    let mut rows = vec![json!({
        "kind": "choice", "key": "fan-profile", "title": "Profile to edit", "icon": "power-profile-balanced-symbolic",
        "desc": "Each profile has its own curves", "options": options(&Profile::options(profiles)), "value": profile.key(),
        "refresh": true,
    })];
    if curves.is_empty() {
        rows.push(json!({ "kind": "info", "title": "No fan curves for this profile" }));
        return (json!({ "title": "Fan curves", "rows": rows }), None);
    }
    let custom = curves.iter().any(|c| c.enabled);
    let series: Vec<Value> = curves
        .iter()
        .map(|c| {
            let points: Vec<Value> = c.temp.iter().zip(&c.pwm).map(|(t, p)| json!([t, percent(*p)])).collect();
            json!({ "id": c.id(), "label": format!("{} fan", c.label()), "points": points })
        })
        .collect();
    let mut graph = json!({
        "kind": "curve", "key": "fan", "series": series, "presets": true,
        "keywords": "fan curve speed temperature cooling cpu gpu graph quiet",
        "hint": "Drag a point up or down for fan speed, left or right for temperature. Speeds can't drop as it gets hotter.",
    });
    // One fan can follow its curve while the other is left to the firmware.
    let which = (curves.len() > 1).then(|| {
        json!({
            "kind": "chips", "key": "fan-each", "title": "Fans that follow it", "icon": "object-select-symbolic",
            "desc": "The firmware runs the others", "labels": curves.iter().map(Curve::label).collect::<Vec<_>>(),
            "value": curves.iter().map(|c| c.enabled).collect::<Vec<_>>(), "refresh": true,
        })
    });
    let reset = json!({
        "kind": "button", "key": "fan-reset", "title": "Reset to the firmware's curves", "icon": "edit-undo-symbolic",
        "desc": format!("For {}", profile.label()), "label": "Reset",
    });
    let mut switch = json!({
        "kind": "switch", "key": "fan-custom", "title": "Use custom fan curves", "icon": "emblem-system-symbolic",
        "desc": "Off uses the firmware's curves", "value": custom, "refresh": true,
    });
    if !pane {
        let mut inner = vec![graph];
        inner.extend(which);
        inner.push(reset);
        switch["rows"] = json!(inner);
        rows.push(switch);
        return (json!({ "title": "Fan curves", "rows": rows }), None);
    }
    rows.push(switch);
    if custom {
        rows.extend(which);
    }
    rows.push(reset);
    graph["disabled"] = json!(!custom);
    let title = format!("Fan curve · {}", profile.label());
    (json!({ "title": "Fan curves", "rows": rows }), Some(json!({ "kind": "rows", "title": title, "rows": [graph] })))
}

// ----- Set -----

/// `temp:percent,…` from the page. Points whose speed didn't change keep their exact
/// value, so they aren't nudged by rounding.
fn from_page(old: &Curve, value: &str) -> Result<Curve> {
    let mut new = Curve { pwm: vec![], temp: vec![], ..old.clone() };
    for (i, part) in value.split(',').filter(|p| !p.is_empty()).enumerate() {
        let (t, p) = part.split_once(':').context("points are temp:percent")?;
        let (t, p): (u32, u32) = (t.trim().parse()?, p.trim().parse()?);
        new.temp.push(t);
        new.pwm.push(old.pwm.get(i).copied().filter(|o| percent(*o) == p).unwrap_or(pwm(p)));
    }
    if new.temp.len() != old.temp.len() {
        bail!("the {} fan's curve has {} points, not {}", old.label(), old.temp.len(), new.temp.len());
    }
    if new.temp.windows(2).any(|w| w[0] >= w[1]) || new.temp.iter().any(|t| *t > HOTTEST) {
        bail!("temperatures must rise from left to right, up to {HOTTEST} °C");
    }
    if new.pwm.windows(2).any(|w| w[0] > w[1]) {
        bail!("fan speed can't drop as the temperature rises");
    }
    Ok(new)
}

/// `u(s(yyyyyyyy)(yyyyyyyy)b)`, as busctl takes it.
fn arguments(profile: Profile, c: &Curve) -> Result<Vec<String>> {
    if c.pwm.len() != 8 || c.temp.len() != 8 {
        bail!("a fan curve needs eight points");
    }
    let mut a = vec![profile.id().to_string(), c.fan.clone()];
    a.extend(c.pwm.iter().chain(&c.temp).map(u32::to_string));
    a.push(c.enabled.to_string());
    Ok(a)
}

pub fn set(key: &str, value: &str, profiles: &[Profile], active: Profile) -> Result<Option<Value>> {
    let profile = editing(profiles, active);
    let id = profile.id().to_string();
    match key {
        "fan-profile" => {
            Profile::from_key(value).with_context(|| format!("no profile called {value}"))?;
            cmd::atomic_write(&chosen_file(), value)?;
            Ok(refresh())
        }
        "fan-custom" => {
            bus::call(ROOT, FANS, "SetFanCurvesEnabled", "ub", &[id, bool_arg(value)?.to_string()])?;
            Ok(refresh())
        }
        "fan-each" => {
            let want: Vec<bool> = value.split(',').map(|b| b.trim() == "true").collect();
            for (c, on) in curves(profile).iter().zip(want).filter(|(c, on)| c.enabled != *on) {
                bus::call(ROOT, FANS, "SetProfileFanCurveEnabled", "usb", &[id.clone(), c.fan.clone(), on.to_string()])?;
            }
            Ok(refresh())
        }
        "fan-reset" => {
            bus::call(ROOT, FANS, "SetCurvesToDefaults", "u", &[id])?;
            Ok(toast(&format!("{} uses the firmware's curves again", profile.label())).map(|mut t| {
                t["refresh"] = json!(true);
                t
            }))
        }
        k => {
            let fan = k.strip_prefix("fan/").with_context(|| format!("unknown setting {k}"))?;
            let all = curves(profile);
            let old = all.iter().find(|c| c.id() == fan).with_context(|| format!("there's no {fan} fan"))?;
            let new = from_page(old, value)?;
            bus::call(ROOT, FANS, "SetFanCurve", "u(s(yyyyyyyy)(yyyyyyyy)b)", &arguments(profile, &new)?)?;
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> Vec<Curve> {
        // As the firmware of a GU605CW has it.
        parse(&json!([
            ["CPU", [2, 15, 25, 43, 61, 89, 89, 89], [58, 62, 66, 70, 75, 80, 255, 255], false],
            ["GPU", [2, 7, 20, 30, 48, 71, 71, 71], [49, 53, 57, 61, 65, 69, 255, 255], true],
        ]))
    }

    #[test]
    fn unused_points_end_inside_the_graph() {
        let c = quiet();
        assert_eq!(c[0].temp, [58, 62, 66, 70, 75, 80, 99, 100]);
        assert_eq!(tidy(vec![0, 0, 0, 40]), [0, 1, 2, 40]);
        assert_eq!(tidy(vec![45, 65, 75, 82, 88, 92, 96, 100]), [45, 65, 75, 82, 88, 92, 96, 100]);
    }

    #[test]
    fn such_a_curve_can_be_changed() {
        let c = &quiet()[0];
        let page: Vec<String> = c.temp.iter().zip(&c.pwm).map(|(t, p)| format!("{t}:{}", percent(*p))).collect();
        let same = from_page(c, &page.join(",")).unwrap();
        assert_eq!(&same, c, "untouched points stay exact");
        let args = arguments(Profile::Quiet, &same).unwrap();
        assert_eq!(args.join(" "), "2 CPU 2 15 25 43 61 89 89 89 58 62 66 70 75 80 99 100 false");
        let moved = from_page(c, "58:1,62:6,66:10,70:17,75:24,80:35,99:35,100:90").unwrap();
        assert_eq!(moved.pwm, [2, 15, 25, 43, 61, 89, 89, 230]);
    }

    #[test]
    fn bad_curves_are_refused() {
        let c = &quiet()[0];
        for bad in
            ["58:1", "58-1", "58:1,57:6,66:10,70:17,75:24,80:35,99:35,100:35", "58:9,62:6,66:10,70:17,75:24,80:35,99:35,100:35"]
        {
            assert!(from_page(c, bad).is_err(), "{bad}");
        }
        assert!(from_page(c, "58:1,62:6,66:10,70:17,75:24,80:35,99:35,101:35").is_err());
    }

    #[test]
    fn the_group_fits_what_the_page_can_draw() {
        let all = [Profile::Quiet, Profile::Balanced];
        let (g, graph) = group(&all, Profile::Quiet, &quiet(), true);
        let keys: Vec<&str> = g["rows"].as_array().unwrap().iter().filter_map(|r| r["key"].as_str()).collect();
        assert_eq!(keys, ["fan-profile", "fan-custom", "fan-each", "fan-reset"]);
        assert_eq!(graph.unwrap()["rows"][0]["series"][1]["points"][7], json!([100, 28]));
        let (g, graph) = group(&all, Profile::Quiet, &quiet(), false);
        assert!(graph.is_none());
        assert_eq!(g["rows"][1]["rows"][0]["kind"], "curve");
    }
}
