//! Performance profiles: the current one, the ones for each power source (kept the
//! same in Omarchy, which switches profiles too), and how the CPU saves energy in each.

use crate::bus::{self, Props};
use crate::{bool_arg, cmd, options, paths, refresh};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Profile {
    LowPower,
    Quiet,
    Balanced,
    Performance,
    Custom,
}

impl Profile {
    /// asusd's number for it.
    pub fn id(self) -> u32 {
        match self {
            Profile::Balanced => 0,
            Profile::Performance => 1,
            Profile::Quiet => 2,
            Profile::LowPower => 3,
            Profile::Custom => 4,
        }
    }

    pub fn from_id(id: i64) -> Option<Profile> {
        use Profile::*;
        [LowPower, Quiet, Balanced, Performance, Custom].into_iter().find(|p| p.id() as i64 == id)
    }

    pub fn key(self) -> &'static str {
        match self {
            Profile::LowPower => "LowPower",
            Profile::Quiet => "Quiet",
            Profile::Balanced => "Balanced",
            Profile::Performance => "Performance",
            Profile::Custom => "Custom",
        }
    }

    pub fn from_key(key: &str) -> Option<Profile> {
        (0..5).filter_map(Profile::from_id).find(|p| p.key() == key)
    }

    pub fn label(self) -> &'static str {
        if self == Profile::LowPower { "Low power" } else { self.key() }
    }

    /// What Omarchy (power-profiles-daemon) calls it.
    fn omarchy(self) -> &'static str {
        match self {
            Profile::LowPower | Profile::Quiet => "power-saver",
            Profile::Balanced | Profile::Custom => "balanced",
            Profile::Performance => "performance",
        }
    }

    pub fn options(all: &[Profile]) -> Vec<(&'static str, &'static str)> {
        all.iter().map(|p| (p.key(), p.label())).collect()
    }
}

/// The profiles this laptop has, quietest first.
pub fn available(p: &Props) -> Vec<Profile> {
    let mut all: Vec<Profile> = p.ints("PlatformProfileChoices").into_iter().filter_map(Profile::from_id).collect();
    all.sort();
    all.dedup();
    all
}

pub fn active(p: &Props) -> Profile {
    p.int("PlatformProfile").and_then(Profile::from_id).unwrap_or(Profile::Balanced)
}

// ----- Each power source -----

#[derive(Debug, Clone, Copy, PartialEq)]
enum Source {
    Ac,
    Battery,
}

impl Source {
    fn profile_prop(self) -> &'static str {
        if self == Source::Ac { "PlatformProfileOnAc" } else { "PlatformProfileOnBattery" }
    }

    fn switch_prop(self) -> &'static str {
        if self == Source::Ac { "ChangePlatformProfileOnAc" } else { "ChangePlatformProfileOnBattery" }
    }

    fn omarchy_name(self) -> &'static str {
        if self == Source::Ac { "ac" } else { "battery" }
    }

    /// The profile asusd switches to, unless it leaves it alone.
    fn chosen(self, p: &Props) -> Option<Profile> {
        p.flag(self.switch_prop()).then(|| p.int(self.profile_prop()).and_then(Profile::from_id)).flatten()
    }

    /// The profile Omarchy switches to.
    fn omarchy(self) -> String {
        let saved = std::fs::read_to_string(paths::omarchy_profiles_dir().join(self.omarchy_name())).unwrap_or_default();
        match saved.trim() {
            "" => if self == Source::Ac { "performance" } else { "balanced" }.to_string(),
            s => s.to_string(),
        }
    }

    /// Have Omarchy switch to the same one.
    fn tell_omarchy(self, profile: Profile) -> Result<()> {
        cmd::atomic_write(&paths::omarchy_profiles_dir().join(self.omarchy_name()), &format!("{}\n", profile.omarchy()))
    }
}

fn omarchy_label(name: &str) -> &str {
    match name {
        "power-saver" => "Power saver",
        "balanced" => "Balanced",
        "performance" => "Performance",
        other => other,
    }
}

/// Where Omarchy would switch to something else at the same moment.
fn disagreements(p: &Props, omarchy: impl Fn(Source) -> String) -> Vec<(Source, Profile, String)> {
    [Source::Ac, Source::Battery]
        .into_iter()
        .filter_map(|s| {
            let ours = s.chosen(p)?;
            let theirs = omarchy(s);
            (ours.omarchy() != theirs).then_some((s, ours, theirs))
        })
        .collect()
}

// ----- Describe -----

pub fn group(p: &Props) -> Value {
    let all = available(p);
    let opts = Profile::options(&all);
    let mut for_source = vec![("omarchy", "Leave to Omarchy")];
    for_source.extend(&opts);
    let value = |s: Source| s.chosen(p).map_or("omarchy", Profile::key);
    let mut rows = vec![
        json!({ "kind": "segmented", "key": "profile", "title": "Right now", "icon": "power-profile-performance-symbolic",
                "options": options(&opts), "value": active(p).key(), "refresh": true,
                "keywords": "quiet balanced performance profile mode" }),
        json!({ "kind": "choice", "key": "profile-ac", "title": "When plugged in", "icon": "ac-adapter-symbolic",
                "options": options(&for_source), "value": value(Source::Ac), "refresh": true }),
        json!({ "kind": "choice", "key": "profile-battery", "title": "On battery", "icon": "battery-good-symbolic",
                "options": options(&for_source), "value": value(Source::Battery), "refresh": true }),
    ];
    let clash = disagreements(p, Source::omarchy);
    if !clash.is_empty() {
        let each: Vec<String> = clash
            .iter()
            .map(|(s, ours, theirs)| {
                let when = if *s == Source::Ac { "Plugged in" } else { "On battery" };
                format!("{when}: {} here, {} in Omarchy", ours.label(), omarchy_label(theirs))
            })
            .collect();
        rows.push(json!({ "kind": "button", "key": "profile-match", "title": "Omarchy switches to another profile",
                          "icon": "dialog-warning-symbolic", "desc": each.join(". "), "label": "Use these" }));
    }
    json!({ "title": "Performance", "rows": rows })
}

/// asusd's names for how hard the CPU works to save energy.
const ENERGY: [(&str, &str); 5] =
    [("1", "Performance"), ("2", "Lean to performance"), ("0", "Default"), ("3", "Lean to saving"), ("4", "Save energy")];

const ENERGY_PROPS: [(&str, &str, &str); 3] = [
    ("energy-quiet", "Quiet", "ProfileQuietEpp"),
    ("energy-balanced", "Balanced", "ProfileBalancedEpp"),
    ("energy-performance", "Performance", "ProfilePerformanceEpp"),
];

/// The CPU's energy preference in each profile.
pub fn energy(p: &Props) -> Option<Value> {
    if !p.has("PlatformProfileLinkedEpp") {
        return None;
    }
    let rows: Vec<Value> = ENERGY_PROPS
        .iter()
        .filter_map(|(key, title, prop)| {
            let value = p.int(prop)?.to_string();
            Some(json!({ "kind": "choice", "key": key, "title": title, "options": options(&ENERGY), "value": value }))
        })
        .collect();
    Some(json!({
        "kind": "disclosure", "key": "energy", "icon": "battery-good-symbolic", "title": "CPU energy use",
        "desc": "How readily the CPU gives up speed to save power in each profile",
        "keywords": "epp energy performance preference cpu power saving",
        "rows": [{
            "kind": "switch", "key": "energy-linked", "title": "Change it with the profile",
            "desc": "Off leaves the CPU's preference alone", "value": p.flag("PlatformProfileLinkedEpp"), "rows": rows,
        }],
    }))
}

// ----- Set -----

fn profile_arg(value: &str, p: &Props) -> Result<Profile> {
    let profile = Profile::from_key(value).with_context(|| format!("no profile called {value}"))?;
    if !available(p).contains(&profile) {
        bail!("this laptop has no {} profile", profile.label());
    }
    Ok(profile)
}

/// asusd switches to a power source's profile as soon as it's set, even while the other
/// source is in use; put back what was running.
fn set_source(source: Source, profile: Profile, p: &Props, plugged: bool) -> Result<()> {
    bus::set_platform(source.profile_prop(), "u", profile.id())?;
    if !p.flag(source.switch_prop()) {
        bus::set_platform(source.switch_prop(), "b", true)?;
    }
    if (source == Source::Ac) != plugged && active(p) != profile {
        bus::set_platform("PlatformProfile", "u", active(p).id())?;
    }
    source.tell_omarchy(profile)
}

/// asusd uses an energy preference as soon as it's set, whichever profile it's for.
/// Setting the profile in use again brings back its own.
fn reapply(p: &Props) -> Result<()> {
    bus::set_platform("PlatformProfile", "u", active(p).id())
}

pub fn set(key: &str, value: &str, p: &Props, plugged: bool) -> Result<Option<Value>> {
    match key {
        "profile" => bus::set_platform("PlatformProfile", "u", profile_arg(value, p)?.id())?,
        "profile-ac" | "profile-battery" => {
            let source = if key == "profile-ac" { Source::Ac } else { Source::Battery };
            if value == "omarchy" {
                bus::set_platform(source.switch_prop(), "b", false)?;
            } else {
                set_source(source, profile_arg(value, p)?, p, plugged)?;
            }
        }
        "profile-match" => {
            for (source, ours, _) in disagreements(p, Source::omarchy) {
                source.tell_omarchy(ours)?;
            }
        }
        "energy-linked" => {
            let on = bool_arg(value)?;
            bus::set_platform("PlatformProfileLinkedEpp", "b", on)?;
            if on {
                reapply(p)?;
            }
            return Ok(None);
        }
        k => {
            let (_, _, prop) = ENERGY_PROPS.iter().find(|(key, ..)| *key == k).with_context(|| format!("unknown setting {k}"))?;
            if !ENERGY.iter().any(|(id, _)| *id == value) {
                bail!("unknown energy preference {value}");
            }
            bus::set_platform(prop, "u", value)?;
            reapply(p)?;
            return Ok(None);
        }
    }
    Ok(refresh())
}

/// The next profile, as the profile key picks it.
pub fn next() -> Result<Profile> {
    bus::call(bus::ROOT, bus::PLATFORM, "NextPlatformProfile", "", &[])?;
    let now = bus::Asusd::read()?;
    Ok(active(now.first(bus::PLATFORM).context("asusd has no profiles")?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::{PLATFORM, sample};

    #[test]
    fn quietest_first() {
        let a = sample();
        let p = a.first(PLATFORM).unwrap();
        assert_eq!(available(p), [Profile::Quiet, Profile::Balanced, Profile::Performance]);
        assert_eq!(active(p), Profile::Performance);
        for i in 0..5 {
            let p = Profile::from_id(i).unwrap();
            assert_eq!((p.id() as i64, Profile::from_key(p.key())), (i, Some(p)));
        }
        assert!(profile_arg("LowPower", p).is_err() && profile_arg("Quiet", p).is_ok());
    }

    #[test]
    fn notices_when_omarchy_would_pick_another() {
        let a = sample();
        let p = a.first(PLATFORM).unwrap();
        let omarchy = |s: Source| if s == Source::Ac { "performance" } else { "balanced" }.to_string();
        assert_eq!(disagreements(p, omarchy), [(Source::Battery, Profile::Quiet, "balanced".to_string())]);
        let same = |s: Source| if s == Source::Ac { "performance" } else { "power-saver" }.to_string();
        assert!(disagreements(p, same).is_empty());
    }

    #[test]
    fn energy_rows_show_what_asusd_has() {
        let a = sample();
        let e = energy(a.first(PLATFORM).unwrap()).unwrap();
        let rows = e["rows"][0]["rows"].as_array().unwrap();
        assert_eq!(rows.iter().map(|r| r["value"].as_str().unwrap()).collect::<Vec<_>>(), ["4", "3", "1"]);
        assert!(energy(&Props::default()).is_none());
    }
}
