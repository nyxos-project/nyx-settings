//! AI › Agents: the coding agents' own settings (`~/.config/nyx-agents/config.toml`,
//! shared with Nyx Agents' session manager): notifications, the agent and folder new
//! sessions start with, which quotas the AI Hub checks, and the agents found here. The
//! preview is the session manager, read from the AI Hub's feed.

use crate::widgets::{self, Page};
use crate::{cmd, window};
use gtk::prelude::*;
use serde_json::Value;
use std::path::PathBuf;

/// Agents whose provider reports a quota, and how it's asked, as Nyx Agents lists them.
const QUOTAS: &[(&str, &str, &str)] = &[
    ("claude", "Claude Code", "Asks Anthropic with Claude Code's sign-in"),
    ("codex", "Codex", "OpenAI via codex app-server · no model calls"),
    ("grok", "Grok Build", "Read only · sign-in never renewed here"),
    ("cursor", "Cursor", "Asks Cursor with its own sign-in"),
    ("antigravity", "Antigravity", "Runs agy -p /usage"),
];

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback))
}

fn config_path() -> PathBuf {
    env_dir("XDG_CONFIG_HOME", ".config").join("nyx-agents").join("config.toml")
}

/// The AI Hub's feed, rewritten by the session manager on every change.
fn hub_path() -> PathBuf {
    std::env::var_os("NYX_AGENTS_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| env_dir("XDG_RUNTIME_DIR", ".cache").join("nyx-agents"))
        .join("hub.json")
}

fn config() -> toml::Table {
    std::fs::read_to_string(config_path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

fn get_bool(t: &toml::Table, section: &str, key: &str, default: bool) -> bool {
    t.get(section).and_then(|s| s.get(key)).and_then(|v| v.as_bool()).unwrap_or(default)
}

fn get_str(t: &toml::Table, section: &str, key: &str) -> Option<String> {
    t.get(section).and_then(|s| s.get(key)).and_then(|v| v.as_str()).map(String::from)
}

/// Change one key, keeping the rest of the file as it was.
fn set(section: &str, key: &str, value: toml::Value) {
    let mut t = config();
    let s = t.entry(section.to_string()).or_insert_with(|| toml::Value::Table(Default::default()));
    if let Some(s) = s.as_table_mut() {
        s.insert(key.to_string(), value);
    }
    let path = config_path();
    let saved = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| std::fs::write(&path, toml::to_string(&t).unwrap_or_default()));
    if let Err(e) = saved {
        window::toast(&format!("Couldn't save: {e}"));
    }
}

fn quotas(t: &toml::Table) -> Vec<String> {
    t.get("usage")
        .and_then(|u| u.get("quotas"))
        .and_then(|q| q.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn set_quota(agent: &str, on: bool) {
    let mut list = quotas(&config());
    list.retain(|a| a != agent);
    if on {
        list.push(agent.to_string());
    }
    set("usage", "quotas", toml::Value::Array(list.into_iter().map(toml::Value::String).collect()));
}

/// The folder new sessions start in: the one chosen, else ~/Projects, else home.
fn default_folder(t: &toml::Table) -> String {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let path = get_str(t, "sessions", "default_folder")
        .filter(|p| std::path::Path::new(p).is_dir())
        .map(PathBuf::from)
        .or_else(|| Some(home.join("Projects")).filter(|p| p.is_dir()))
        .unwrap_or(home);
    nyx_core::paths::pretty(&path)
}

/// The coding agents Omarchy knows, by the id Nyx Agents has for each: the ones here, or all.
fn agent_list(all: bool) -> Vec<(String, String)> {
    super::apps::AGENTS
        .iter()
        .filter(|(command, _)| *command != "local" && (all || cmd::present(command)))
        .map(|(command, name)| (harness(command).to_string(), name.to_string()))
        .collect()
}

/// Nyx Agents' id for an agent's command.
fn harness(command: &str) -> &str {
    match command {
        "agy" => "antigravity",
        "cursor-agent" => "cursor",
        c => c,
    }
}

pub fn build(page: &Page) {
    let cfg = config();
    let manager = cmd::present("nyx-agents");
    let installed = agent_list(false);
    preview(page, manager, installed.len());

    let g = page.group("Notifications");
    g.note("Agents that end unexpectedly are included; the session on screen is not notified about.");
    let (r, _) = widgets::switch_row(
        "Notify when an agent needs you",
        "Approvals, finished turns, errors",
        get_bool(&cfg, "notifications", "enabled", true),
        |on| set("notifications", "enabled", toml::Value::Boolean(on)),
    );
    widgets::keywords("agents notifications approval finished error");
    g.add(&r);

    let g = page.group("New sessions");
    g.note("Change the folder in Agents (Ctrl+,).");
    let mut options = vec![(String::new(), "Last used".to_string())];
    options.extend(installed.iter().cloned());
    let current = get_str(&cfg, "sessions", "default_harness").unwrap_or_default();
    if !current.is_empty() && !options.iter().any(|(id, _)| *id == current) {
        options.push((current.clone(), current.clone()));
    }
    let (r, _) = widgets::choice_row(
        "New session agent",
        "Listed first when you start a session in Agents",
        options,
        &current,
        |id| {
            if id.is_empty() || id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                set("sessions", "default_harness", toml::Value::String(id));
            }
        },
    );
    widgets::keywords("agents default harness claude codex new session");
    g.add(&r);
    let folder = gtk::Label::new(Some("In Agents"));
    folder.add_css_class("dim");
    g.add(&widgets::row("Folder", &default_folder(&cfg), Some(folder.upcast_ref())));
    widgets::keywords("agents folder projects new session");

    let g = page.group("Quotas in the AI Hub");
    g.note("Checked every few minutes while on. Sign-ins stay in the session manager and go only to that provider.");
    let on = quotas(&cfg);
    for (id, name, how) in QUOTAS {
        let (r, _) = widgets::switch_row(name, how, on.iter().any(|a| a == id), move |on| set_quota(id, on));
        widgets::keywords("agents quota usage limits ai hub");
        g.add(&r);
    }

    let g = page.group("Agents on this computer");
    g.note("Install more on Software → Install apps.");
    let all = agent_list(true);
    for (command, name) in &all {
        let here = installed.iter().any(|(c, _)| c == command);
        let state = gtk::Label::new(Some(if here { "Installed" } else { "Not installed" }));
        state.add_css_class("dim");
        g.add(&widgets::row(name, command, Some(state.upcast_ref())));
        widgets::keywords("agents installed harness");
    }

    let g = page.group("Terminal");
    let b = gtk::Button::with_label("Change");
    b.connect_clicked(|_| window::navigate("theme"));
    g.add(&widgets::row("Font", "System monospace · change under Appearance", Some(b.upcast_ref())));
    widgets::keywords("agents terminal font monospace");
    page.plain_group("").add(&crate::kit::group_note("Quotas and live sessions also show on the bar. Changes here stay in sync with AI Hub."));
}

/// The session manager: running or not, what its sessions are doing, and who's blocked.
fn preview(page: &Page, manager: bool, installed: usize) {
    let pv = page.split();
    let hub: Option<Value> = std::fs::read(hub_path()).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let open: Vec<gtk::Widget> = if manager {
        let b = gtk::Button::with_label("Open in AI Hub");
        b.add_css_class("flat");
        b.connect_clicked(|_| cmd::spawn(&["nyx-agents"]));
        vec![b.upcast()]
    } else {
        Vec::new()
    };
    let ends: Vec<&gtk::Widget> = open.iter().collect();
    pv.head("Session manager", "", &ends);
    let (state, sub) = match (&hub, manager) {
        (Some(_), _) => ("Running", "Starts when Agents opens"),
        (None, true) => ("Not running", "Starts when Agents opens"),
        (None, false) => ("Not installed", "Comes with Nyx Agents"),
    };
    pv.add(&crate::kit::rich_hero(None, state, sub).0);
    let count = |k: &str| hub.as_ref().and_then(|h| h[k].as_u64()).unwrap_or(0).to_string();
    let (metrics, _) =
        crate::kit::rich_metrics(&[(&count("working"), "Working"), (&count("blocked"), "Blocked"), (&installed.to_string(), "Installed")]);
    pv.add(&metrics);
    let card = crate::kit::rich_card();
    let sessions = hub.as_ref().and_then(|h| h["sessions"].as_array().cloned()).unwrap_or_default();
    for s in sessions.iter().take(4) {
        let title = [s["harness"].as_str(), s["project"].as_str()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let doing = s["activity"].as_str().unwrap_or("");
        let detail = match s["blocked_on"].as_str() {
            Some(on) if doing == "blocked" => format!("Blocked · {on}"),
            _ => doing[..doing.len().min(1)].to_uppercase() + doing.get(1..).unwrap_or(""),
        };
        card.append(&crate::kit::rich_row(&title, &detail, "", None).0);
    }
    let on: Vec<&str> = QUOTAS
        .iter()
        .filter(|(id, ..)| quotas(&config()).iter().any(|a| a == id))
        .map(|(_, name, _)| name.split_whitespace().next().unwrap_or(name))
        .collect();
    let quota = if on.is_empty() { "None checked".to_string() } else { format!("{} on", on.join(" · ")) };
    card.append(&crate::kit::rich_row("Quotas in AI Hub", &quota, "", None).0);
    pv.add(&card);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_go_by_nyx_agents_ids() {
        assert_eq!(harness("agy"), "antigravity");
        assert_eq!(harness("cursor-agent"), "cursor");
        assert_eq!(harness("claude"), "claude");
        assert!(agent_list(true).len() > 20);
    }
}
