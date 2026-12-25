//! Well-known locations, honouring the XDG overrides.

use crate::cmd;
use anyhow::Result;
use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

pub fn state_home() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state")
}

/// Settings' own folder, where this extension keeps its choices.
pub fn config_file(name: &str) -> PathBuf {
    config_home().join("nyx-settings").join(name)
}

/// A saved choice, from where it's kept now or where earlier versions kept it.
pub fn read_config(name: &str) -> Option<String> {
    ["nyx-settings", "settings", "nixe-settings"]
        .iter()
        .find_map(|dir| std::fs::read_to_string(config_home().join(dir).join(name)).ok())
}

pub fn write_config(name: &str, text: &str) -> Result<()> {
    cmd::atomic_write(&config_file(name), text)
}

pub fn omarchy_theme_dir() -> PathBuf {
    state_home().join("omarchy/current/theme")
}

/// Where Omarchy remembers the power profile for `ac` and `battery`.
pub fn omarchy_profiles_dir() -> PathBuf {
    std::env::var_os("OMARCHY_POWERPROFILES_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| state_home().join("omarchy/powerprofiles"))
}

/// Small things to remember between runs (which fan profile is being edited).
pub fn state_dir() -> PathBuf {
    std::env::var_os("SETTINGS_EXTENSION_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|| state_home().join("nyx-settings/extensions/asus"))
}

/// The Omarchy theme's accent colour (its `accent`, else `blue`).
pub fn theme_accent() -> Option<String> {
    let text = std::fs::read_to_string(omarchy_theme_dir().join("colors.toml")).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    let get = |k: &str| table.get(k).and_then(|v| v.as_str()).map(str::to_string);
    get("accent").or_else(|| get("blue"))
}

/// Whether Settings shows temperatures in Fahrenheit.
pub fn fahrenheit() -> bool {
    std::env::var("SETTINGS_TEMP_UNIT").is_ok_and(|u| u == "F")
}
