//! The laptop's own keys: what M1–M4, Copilot and the Aura, fan and screenshot keys do,
//! the Hyprland bindings behind them, and running them.

use crate::{aura, cmd, lighting, options, paths, profiles, refresh};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Key {
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    /// What it does until it's changed.
    action: &'static str,
}

const fn key(id: &'static str, title: &'static str, desc: &'static str, action: &'static str) -> Key {
    Key { id, title, desc, action }
}

const MACRO_KEYS: [Key; 5] = [
    key("m1", "M1", "Above F1 (default: Volume down)", "volume-down"),
    key("m2", "M2", "Above F2 (default: Volume up)", "volume-up"),
    key("m3", "M3", "Above F3 (default: Mute microphone)", "mic-mute"),
    key("m4", "M4 (ROG)", "Above F4 (default: ASUS Settings)", "settings"),
    key("copilot", "Copilot", "Next to Right Alt (default: your coding agent)", "agent"),
];

const FN_KEYS: [Key; 3] = [
    key("aura", "Aura key", "Default: Next Aura effect", "aura-next"),
    key("profile", "Fan key", "Default: Next performance profile", "profile-next"),
    key("screenshot", "Screenshot key", "Default: Take screenshot", "screenshot"),
];

/// `(id, label, command)`; the ones without a command run inside this program.
const ACTIONS: [(&str, &str, &str); 24] = [
    ("agent", "Coding agent", "omarchy-agent"),
    ("assistant", "Nyx Assistant", "nyx-assistant ptt-start"),
    ("volume-down", "Volume down", "omarchy-audio-output-volume lower"),
    ("volume-up", "Volume up", "omarchy-audio-output-volume raise"),
    ("mute", "Mute audio", "omarchy-audio-output-volume mute-toggle"),
    ("mic-mute", "Mute microphone", "omarchy-audio-input-mute"),
    ("play-pause", "Play or pause", "omarchy-shell media playPause"),
    ("track-next", "Next track", "omarchy-shell media next"),
    ("track-previous", "Previous track", "omarchy-shell media previous"),
    ("profile-next", "Next performance profile", ""),
    ("aura-next", "Next Aura effect", ""),
    ("slash-toggle", "Slash lightbar on or off", ""),
    ("kbd-next", "Next keyboard brightness", "omarchy-brightness-keyboard cycle"),
    ("screenshot", "Take screenshot", SCREENSHOT),
    ("record", "Record the screen", "omarchy-capture-screenrecording"),
    ("nightlight", "Night light on or off", "omarchy-toggle-nightlight"),
    ("touchpad", "Touchpad on or off", "omarchy-toggle-touchpad"),
    ("menu", "Omarchy menu", "omarchy-menu"),
    ("lock", "Lock the screen", "omarchy-system-lock"),
    ("files", "Open Files", "if command -v nyx-files >/dev/null; then nyx-files; else xdg-open \"$HOME\"; fi"),
    ("terminal", "Open terminal", "xdg-terminal-exec"),
    ("settings", "Open ASUS Settings", "nyx-settings --section asus"),
    ("none", "Nothing", ""),
    ("custom", "Custom command", ""),
];

/// Nyx Capture where it's installed, else Omarchy's.
const SCREENSHOT: &str = "if command -v nyx-capture >/dev/null; then nyx-capture --capture; else omarchy-capture-screenshot; fi";

fn find(id: &str) -> Result<&'static Key> {
    static MACRO: [Key; 5] = MACRO_KEYS;
    static FN: [Key; 3] = FN_KEYS;
    match MACRO.iter().chain(&FN).find(|k| k.id == id) {
        Some(k) => Ok(k),
        None => bail!("unknown programmable key {id}"),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyBinding {
    pub action: String,
    pub command: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeysConfig {
    pub keys: BTreeMap<String, KeyBinding>,
}

const FILE: &str = "asus-keys.toml";

pub fn hypr_extension_file() -> PathBuf {
    paths::config_home().join("hypr").join("extensions").join("asus.lua")
}

/// What a Hyprland config line binds the Copilot key to (`o.bind(KEYS, NAME, COMMAND)`).
fn copilot_command(config: &str) -> Option<String> {
    config.lines().map(str::trim).filter(|l| !l.starts_with("--") && l.contains("code:201\"")).find_map(|l| {
        let args: Vec<&str> = l.strip_prefix("o.bind(").or_else(|| l.strip_prefix("o.rebind("))?.split('"').collect();
        // "keys", "name", "command" are every other piece.
        let command = args.get(5)?.trim();
        (args.len() == 7 && args[4].trim() == "," && !command.is_empty() && !command.contains('\\')).then(|| command.to_string())
    })
}

/// The first time, the Copilot key keeps doing what your own Hyprland files have it do.
fn keep_copilot() {
    if paths::read_config(FILE).is_some() {
        return;
    }
    let Ok(files) = std::fs::read_dir(paths::config_home().join("hypr")) else { return };
    let command = files
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "lua"))
        .find_map(|f| copilot_command(&std::fs::read_to_string(f.path()).ok()?));
    if let Some(command) = command {
        let mut cfg = KeysConfig::default();
        cfg.keys.insert("copilot".into(), KeyBinding { action: "custom".into(), command });
        let _ = save(&cfg);
    }
}

/// Write `~/.config/hypr/extensions/asus.lua` if missing or out of date.
pub fn sync_hypr(reload: bool) -> Result<()> {
    keep_copilot();
    let exe = std::env::current_exe()?;
    let exe_str = exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
    let content = format!(
        "-- Generated by the ASUS Settings extension (settings-asus).\n\
         hl.unbind(\"XF86AudioLowerVolume\")\n\
         hl.bind(\"XF86AudioLowerVolume\", hl.dsp.exec_cmd(\"{exe_str} trigger m1\"), {{ locked = true, repeating = true, description = \"ROG M1\" }})\n\
         hl.unbind(\"XF86AudioRaiseVolume\")\n\
         hl.bind(\"XF86AudioRaiseVolume\", hl.dsp.exec_cmd(\"{exe_str} trigger m2\"), {{ locked = true, repeating = true, description = \"ROG M2\" }})\n\
         hl.unbind(\"XF86AudioMicMute\")\n\
         hl.bind(\"XF86AudioMicMute\", hl.dsp.exec_cmd(\"{exe_str} trigger m3\"), {{ locked = true, description = \"ROG M3\" }})\n\
         hl.unbind(\"XF86Launch1\")\n\
         hl.bind(\"XF86Launch1\", hl.dsp.exec_cmd(\"{exe_str} trigger m4\"), {{ description = \"ROG M4\" }})\n\
         hl.bind(\"XF86Launch3\", hl.dsp.exec_cmd(\"{exe_str} trigger aura\"), {{ locked = true, description = \"Aura effect\" }})\n\
         hl.bind(\"XF86Launch4\", hl.dsp.exec_cmd(\"{exe_str} trigger profile\"), {{ locked = true, description = \"Performance profile\" }})\n\
         hl.unbind(\"SUPER + SHIFT + S\")\n\
         hl.bind(\"SUPER + SHIFT + S\", hl.dsp.exec_cmd(\"{exe_str} trigger screenshot\"), {{ description = \"Screenshot\" }})\n\
         hl.unbind(\"SUPER + SHIFT + F23\")\n\
         hl.unbind(\"SUPER + SHIFT + code:201\")\n\
         hl.bind(\"SUPER + SHIFT + code:201\", hl.dsp.exec_cmd(\"{exe_str} trigger copilot\"), {{ repeating = true, description = \"Copilot key\" }})\n"
    );
    let path = hypr_extension_file();
    if std::fs::read_to_string(&path).ok().as_deref() == Some(content.as_str()) {
        return Ok(());
    }
    cmd::atomic_write(&path, &content)?;
    if reload {
        let _ = Command::new("hyprctl").arg("reload").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    Ok(())
}

pub fn load() -> KeysConfig {
    paths::read_config(FILE).and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

pub fn save(cfg: &KeysConfig) -> Result<()> {
    paths::write_config(FILE, &toml::to_string_pretty(cfg)?)
}

fn rows(cfg: &KeysConfig, keys: &[Key]) -> Vec<Value> {
    let mut opts = vec![("default", "Default")];
    opts.extend(ACTIONS.iter().map(|(id, label, _)| (*id, *label)));
    let opts = options(&opts);
    let mut rows = Vec::new();
    for k in keys {
        let b = cfg.keys.get(k.id).cloned().unwrap_or_default();
        let action = if b.action.is_empty() { "default" } else { b.action.as_str() };
        rows.push(json!({
            "kind": "choice", "key": format!("key:{}", k.id), "title": k.title, "desc": k.desc,
            "icon": "input-keyboard-symbolic", "options": opts, "value": action, "refresh": true,
            "keywords": format!("m1 m2 m3 m4 rog key programmable hotkey macro {}", k.id),
        }));
        if action == "custom" {
            rows.push(json!({
                "kind": "entry", "key": format!("key-cmd:{}", k.id), "title": format!("{} command", k.title),
                "placeholder": "e.g. nyx-files", "value": b.command,
            }));
        }
    }
    rows
}

pub fn group() -> Value {
    let cfg = load();
    let mut all = rows(&cfg, &MACRO_KEYS);
    all.push(json!({
        "kind": "disclosure", "key": "fn-keys", "title": "Fn keys", "icon": "input-keyboard-symbolic",
        "desc": "The Aura, fan and screenshot keys", "rows": rows(&cfg, &FN_KEYS),
    }));
    json!({ "title": "Programmable keys", "note": "Takes effect immediately when pressed.", "rows": all })
}

pub fn set(key: &str, value: &str) -> Result<Option<Value>> {
    let mut cfg = load();
    if let Some(id) = key.strip_prefix("key:") {
        if value != "default" && !ACTIONS.iter().any(|(a, ..)| *a == value) {
            bail!("unknown action {value}");
        }
        cfg.keys.entry(find(id)?.id.to_string()).or_default().action = value.to_string();
        save(&cfg)?;
        return Ok(refresh());
    }
    let Some(id) = key.strip_prefix("key-cmd:") else { bail!("unknown key setting {key}") };
    let entry = cfg.keys.entry(find(id)?.id.to_string()).or_default();
    entry.action = "custom".to_string();
    entry.command = value.to_string();
    save(&cfg)?;
    Ok(None)
}

// ----- Pressing one -----

/// What a key does: something in this program, or a shell command.
#[derive(Debug, PartialEq)]
enum Run {
    NextProfile,
    NextEffect,
    ToggleSlash,
    Shell(String),
    Nothing,
}

fn resolve(k: &Key, b: &KeyBinding) -> Run {
    let known = |a: &str| ACTIONS.iter().find(|(id, ..)| *id == a);
    let Some((id, _, command)) = known(&b.action).or_else(|| known(k.action)) else { return Run::Nothing };
    match *id {
        "profile-next" => Run::NextProfile,
        "aura-next" => Run::NextEffect,
        "slash-toggle" => Run::ToggleSlash,
        "custom" if !b.command.trim().is_empty() => Run::Shell(b.command.trim().to_string()),
        _ if command.is_empty() => Run::Nothing,
        _ => Run::Shell(command.to_string()),
    }
}

fn spawn(program: &str, args: &[&str]) -> Result<()> {
    Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

fn osd(icon: &str, text: &str) {
    let _ = spawn("omarchy-osd", &["-i", icon, "-m", text]);
}

/// Do what's set for a key, saying on screen what changed.
pub fn trigger(id: &str) -> Result<()> {
    let k = find(id)?;
    let done = match resolve(k, &load().keys.remove(id).unwrap_or_default()) {
        Run::Nothing => Ok(()),
        Run::Shell(command) => spawn("sh", &["-c", &command]),
        Run::NextEffect => aura::next().map(|name| osd("keyboard", &format!("Aura: {name}"))),
        Run::ToggleSlash => lighting::toggle_slash().map(|on| osd("keyboard", if on { "Slash on" } else { "Slash off" })),
        Run::NextProfile => profiles::next().map(|p| {
            let icon = match p {
                profiles::Profile::Quiet | profiles::Profile::LowPower => "\u{F032A}",
                profiles::Profile::Performance => "\u{F04C5}",
                _ => "\u{F05D1}",
            };
            osd(icon, p.label());
        }),
    };
    // Nobody sees a key's error output.
    if let Err(e) = &done {
        osd("\u{F0026}", &format!("{e:#}"));
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn does(id: &str, action: &str, command: &str) -> Run {
        resolve(find(id).unwrap(), &KeyBinding { action: action.into(), command: command.into() })
    }

    #[test]
    fn defaults_and_custom_commands() {
        assert_eq!(does("m1", "default", ""), Run::Shell("omarchy-audio-output-volume lower".into()));
        assert_eq!(does("m4", "", ""), Run::Shell("nyx-settings --section asus".into()));
        assert_eq!(does("copilot", "default", ""), Run::Shell("omarchy-agent".into()));
        assert_eq!(does("m4", "custom", " nyx-files "), Run::Shell("nyx-files".into()));
        assert_eq!(does("m4", "custom", "   "), Run::Nothing);
        assert_eq!(does("m4", "none", ""), Run::Nothing);
        assert_eq!(does("profile", "", ""), Run::NextProfile);
        assert_eq!(does("aura", "", ""), Run::NextEffect);
        assert_eq!(does("m3", "slash-toggle", ""), Run::ToggleSlash);
        assert!(matches!(does("screenshot", "", ""), Run::Shell(c) if c == SCREENSHOT));
        assert!(find("m9").is_err());
    }

    #[test]
    fn every_action_does_something() {
        for (id, label, command) in ACTIONS {
            let inside = matches!(id, "profile-next" | "aura-next" | "slash-toggle" | "none" | "custom");
            assert!(!label.is_empty() && command.is_empty() == inside, "{id}");
        }
        for k in MACRO_KEYS.iter().chain(&FN_KEYS) {
            assert!(ACTIONS.iter().any(|(id, ..)| *id == k.action), "{}", k.id);
        }
    }

    #[test]
    fn the_copilot_key_keeps_its_command() {
        let config = "hl.unbind(\"SUPER + SHIFT + code:201\")\n\
                      -- o.bind(\"SUPER + SHIFT + code:201\", \"Old\", \"old\")\n\
                      o.bind(\"SUPER + SHIFT + code:201\", \"Copilot key\", \"xdg-terminal-exec -e codex\")\n";
        assert_eq!(copilot_command(config).as_deref(), Some("xdg-terminal-exec -e codex"));
        assert_eq!(copilot_command("o.bind(\"SUPER + SHIFT + code:201\", \"X\", { launch = \"a\" })"), None);
        assert_eq!(copilot_command(""), None);
    }

    #[test]
    fn roundtrips_toml() {
        let mut cfg = KeysConfig::default();
        cfg.keys.insert("m4".into(), KeyBinding { action: "profile-next".into(), command: String::new() });
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert_eq!(toml::from_str::<KeysConfig>(&text).unwrap(), cfg);
    }
}
