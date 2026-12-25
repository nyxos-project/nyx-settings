//! Readings asusd doesn't have, straight from the kernel: temperatures, fan
//! speeds, the battery, and whether the NVIDIA GPU is awake (without waking it).

use std::path::{Path, PathBuf};

pub fn read(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn number(path: impl AsRef<Path>) -> Option<f64> {
    read(path)?.parse().ok()
}

fn entries(dir: &str) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
}

pub fn is_asus_laptop() -> bool {
    read("/sys/class/dmi/id/sys_vendor").is_some_and(|v| v.to_uppercase().contains("ASUS"))
        && Path::new("/sys/devices/platform/asus-nb-wmi").exists()
}

/// `ROG Zephyrus G16` and `GU605CW`.
pub fn model() -> (String, String) {
    let get = |f: &str| read(format!("/sys/class/dmi/id/{f}")).unwrap_or_default();
    let board = get("board_name");
    let product = ["product_family", "product_name"].iter().map(|f| get(f)).find(|p| !p.is_empty()).unwrap_or_default();
    (product.split(&format!(" {board}_")).next().unwrap_or_default().to_string(), board)
}

pub fn plugged_in() -> bool {
    entries("/sys/class/power_supply").any(|p| {
        read(p.join("type")).is_some_and(|t| t == "Mains" || t == "USB")
            && read(p.join("scope")).as_deref() != Some("Device")
            && read(p.join("online")).as_deref() == Some("1")
    })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Battery {
    pub percent: u32,
    /// `Charging`, `Discharging`, `Full`, `Not charging`.
    pub status: String,
    /// How much of its original capacity is left, percent.
    pub health: Option<u32>,
    pub cycles: Option<u32>,
    pub watts: f64,
}

fn battery_dir() -> Option<PathBuf> {
    entries("/sys/class/power_supply").find(|p| {
        read(p.join("type")).as_deref() == Some("Battery")
            && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("BAT"))
    })
}

pub fn battery() -> Option<Battery> {
    battery_at(&battery_dir()?)
}

fn battery_at(dir: &Path) -> Option<Battery> {
    let n = |f: &str| number(dir.join(f));
    let full = n("charge_full").zip(n("charge_full_design")).or_else(|| n("energy_full").zip(n("energy_full_design")));
    let watts = n("power_now").map(|p| p / 1e6).or_else(|| Some(n("current_now")? * n("voltage_now")? / 1e12));
    Some(Battery {
        percent: n("capacity")? as u32,
        status: read(dir.join("status")).unwrap_or_default(),
        health: full.filter(|(_, design)| *design > 0.0).map(|(now, design)| (now / design * 100.0).round().min(100.0) as u32),
        cycles: n("cycle_count").map(|c| c as u32).filter(|c| *c > 0),
        watts: watts.unwrap_or(0.0).abs(),
    })
}

fn hwmon(names: &[&str]) -> Option<PathBuf> {
    entries("/sys/class/hwmon").find(|p| read(p.join("name")).is_some_and(|n| names.contains(&n.as_str())))
}

/// The CPU package temperature, °C.
pub fn cpu_temp() -> Option<f64> {
    Some(number(hwmon(&["coretemp", "k10temp", "zenpower"])?.join("temp1_input"))? / 1000.0)
}

/// Each fan's speed.
pub fn fan_rpm() -> Vec<u64> {
    let Some(dir) = hwmon(&["asus"]) else { return vec![] };
    (1..=4).filter_map(|i| read(dir.join(format!("fan{i}_input")))?.parse().ok()).collect()
}

/// Whether the NVIDIA GPU is awake; `None` when there's none to see.
pub fn nvidia_awake() -> Option<bool> {
    entries("/sys/bus/pci/devices")
        .find(|p| {
            read(p.join("vendor")).as_deref() == Some("0x10de") && read(p.join("class")).is_some_and(|c| c.starts_with("0x03"))
        })
        .map(|p| read(p.join("power/runtime_status")).as_deref() != Some("suspended"))
}

/// A firmware change that only takes effect after a restart.
pub fn restart_pending() -> bool {
    read("/sys/class/firmware-attributes/asus-armoury/attributes/pending_reboot").as_deref() == Some("1")
}

/// The limit "charge to full once" goes back to, while that's under way.
pub fn limit_after_full_charge() -> Option<u32> {
    parse_saved_limit(&read("/etc/asusd/asusd.ron")?)
}

fn parse_saved_limit(config: &str) -> Option<u32> {
    let get = |name: &str| -> Option<u32> {
        config
            .lines()
            .find_map(|l| l.trim().strip_prefix(name)?.trim().strip_prefix(':')?.trim().trim_end_matches(',').parse().ok())
    };
    let base = get("base_charge_control_end_threshold")?;
    (get("charge_control_end_threshold")? == 100 && (20..100).contains(&base)).then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_a_full_charge_is_under_way() {
        let ron = |now, base| {
            format!(
                "(\n    charge_control_end_threshold: {now},\n    base_charge_control_end_threshold: {base},\n    ac_command: \"\",\n)"
            )
        };
        assert_eq!(parse_saved_limit(&ron(100, 80)), Some(80));
        assert_eq!(parse_saved_limit(&ron(100, 0)), None);
        assert_eq!(parse_saved_limit(&ron(100, 100)), None);
        assert_eq!(parse_saved_limit(&ron(80, 80)), None);
        assert_eq!(parse_saved_limit("()"), None);
    }

    #[test]
    fn reads_a_battery() {
        let dir = std::env::temp_dir().join(format!("asus-battery-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (f, v) in [
            ("capacity", "64"),
            ("status", "Discharging"),
            ("charge_full", "5389000"),
            ("charge_full_design", "5650000"),
            ("current_now", "1000000"),
            ("voltage_now", "16000000"),
        ] {
            std::fs::write(dir.join(f), v).unwrap();
        }
        let b = battery_at(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((b.percent, b.health, b.cycles, b.watts.round()), (64, Some(95), None, 16.0));
    }
}
