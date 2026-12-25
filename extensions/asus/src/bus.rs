//! asusd over D-Bus: everything it knows in one read, and each change as one
//! write. `busctl` (part of systemd) does the talking, so a change in asusctl's
//! command line doesn't break anything here.

use crate::cmd;
use anyhow::{Context, Result, anyhow};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const SERVICE: &str = "xyz.ljones.Asusd";
pub const ROOT: &str = "/xyz/ljones";
const TIMEOUT: &str = "--timeout=8";

pub const PLATFORM: &str = "xyz.ljones.Platform";
pub const FANS: &str = "xyz.ljones.FanCurves";
pub const ARMOURY: &str = "xyz.ljones.AsusArmoury";
pub const BACKLIGHT: &str = "xyz.ljones.Backlight";
pub const AURA: &str = "xyz.ljones.Aura";
pub const SLASH: &str = "xyz.ljones.Slash";
pub const ANIME: &str = "xyz.ljones.Anime";
pub const DRIVES: &str = "xyz.ljones.ScsiAura";
pub const XGM: &str = "xyz.ljones.XgmLed";

/// One interface's properties, by name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Props(Map<String, Value>);

impl Props {
    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    pub fn value(&self, name: &str) -> &Value {
        self.0.get(name).unwrap_or(&Value::Null)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.value(name).as_bool().unwrap_or(false)
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        self.value(name).as_i64()
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.value(name).as_str()
    }

    pub fn ints(&self, name: &str) -> Vec<i64> {
        self.value(name).as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default()
    }
}

/// What asusd reports: object path → interface → properties.
#[derive(Debug, Clone, Default)]
pub struct Asusd(BTreeMap<String, BTreeMap<String, Props>>);

impl Asusd {
    pub fn read() -> Result<Asusd> {
        let out = busctl(&["call", SERVICE, "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects"], &[])?;
        Asusd::parse(&out)
    }

    pub fn parse(text: &str) -> Result<Asusd> {
        let reply: Value = serde_json::from_str(text).context("asusd's answer wasn't understood")?;
        let objects = reply["data"][0].as_object().context("asusd's answer had no devices in it")?;
        let mut all = BTreeMap::new();
        for (path, interfaces) in objects {
            let mut mine = BTreeMap::new();
            for (name, props) in interfaces.as_object().into_iter().flatten() {
                if !name.starts_with("xyz.ljones.") {
                    continue;
                }
                let props = props.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v["data"].clone())).collect();
                mine.insert(name.clone(), Props(props));
            }
            if !mine.is_empty() {
                all.insert(path.clone(), mine);
            }
        }
        Ok(Asusd(all))
    }

    /// Whether it controls anything on this computer.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every object with this interface.
    pub fn each<'a>(&'a self, interface: &'a str) -> impl Iterator<Item = (&'a str, &'a Props)> {
        self.0.iter().filter_map(move |(path, i)| Some((path.as_str(), i.get(interface)?)))
    }

    /// The first object with this interface.
    pub fn first(&self, interface: &str) -> Option<&Props> {
        self.0.values().find_map(|i| i.get(interface))
    }

    pub fn has(&self, interface: &str) -> bool {
        self.first(interface).is_some()
    }

    /// Set a property on every object with this interface.
    pub fn set_all(&self, interface: &str, prop: &str, signature: &str, values: &[String]) -> Result<()> {
        for (path, _) in self.each(interface) {
            set(path, interface, prop, signature, values)?;
        }
        Ok(())
    }
}

fn busctl(args: &[&str], values: &[String]) -> Result<String> {
    let mut all = vec!["busctl", "--system", "--json=short", TIMEOUT];
    all.extend_from_slice(args);
    all.extend(values.iter().map(String::as_str));
    cmd::run(&all).map_err(|e| anyhow!("{}", reason(&e.to_string())))
}

/// busctl's message without its preamble.
fn reason(message: &str) -> String {
    let m = message.trim();
    let m = m.strip_prefix("Call failed: ").unwrap_or(m);
    let m = match m.strip_prefix("Failed to set property ") {
        Some(rest) => rest.split_once(": ").map_or(rest, |(_, why)| why),
        None => m,
    };
    if m.contains("not activatable") || m.contains("not provided by any") || m.contains("ServiceUnknown") {
        return "asusd isn't running".into();
    }
    if m.contains("Access denied") || m.contains("not allowed") || m.contains("rejected send message") {
        return "your account isn't allowed to control asusd (it needs to be in the wheel, sudo, adm or users group)".into();
    }
    m.to_string()
}

pub fn set(path: &str, interface: &str, prop: &str, signature: &str, values: &[String]) -> Result<()> {
    busctl(&["set-property", SERVICE, path, interface, prop, signature], values).map(|_| ())
}

/// Call a method; its first returned value.
pub fn call(path: &str, interface: &str, method: &str, signature: &str, values: &[String]) -> Result<Value> {
    let mut args = vec!["call", SERVICE, path, interface, method];
    if !signature.is_empty() {
        args.push(signature);
    }
    let out = busctl(&args, values)?;
    if out.trim().is_empty() {
        return Ok(Value::Null);
    }
    let reply: Value = serde_json::from_str(&out).context("asusd's answer wasn't understood")?;
    Ok(reply["data"][0].clone())
}

pub fn set_platform(prop: &str, signature: &str, value: impl ToString) -> Result<()> {
    set(ROOT, PLATFORM, prop, signature, &[value.to_string()])
}

/// The laptop these tests were recorded on: a 2025 ROG Zephyrus G16.
#[cfg(test)]
pub fn sample() -> Asusd {
    Asusd::parse(include_str!("testdata/gu605cw.json")).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_everything_at_once() {
        let a = sample();
        let p = a.first(PLATFORM).unwrap();
        assert_eq!(p.int("PlatformProfile"), Some(1));
        assert_eq!(p.ints("PlatformProfileChoices"), [2, 0, 1]);
        assert!(p.flag("ChangePlatformProfileOnAc"));
        assert_eq!(p.text("Version"), Some("6.5.0"));
        assert_eq!(a.each(ARMOURY).count(), 11);
        assert!(a.has(SLASH) && a.has(AURA) && a.has(FANS));
        assert!(!a.has(ANIME) && !a.has(DRIVES) && !a.has(XGM));
        assert!(!a.first(BACKLIGHT).unwrap().has("ScreenpadBrightness"));
        assert!(Asusd::parse("nonsense").is_err());
        assert!(Asusd::parse(r#"{"data":[{}]}"#).unwrap().is_empty());
    }

    #[test]
    fn errors_say_why() {
        assert_eq!(
            reason(
                "Failed to set property CurrentValue on interface xyz.ljones.AsusArmoury: charge_mode is read-only and cannot be changed"
            ),
            "charge_mode is read-only and cannot be changed"
        );
        assert_eq!(reason("Call failed: The name is not activatable"), "asusd isn't running");
        assert_eq!(
            reason("Call failed: The name xyz.ljones.Asusd was not provided by any .service files"),
            "asusd isn't running"
        );
    }
}
