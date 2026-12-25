//! ASUS laptop controls for Settings: performance, battery, fan curves, graphics,
//! firmware settings, Aura lighting and the laptop's own keys, through asusd.
//!
//! settings-asus pages | describe PAGE | set PAGE KEY VALUE | theme-changed | trigger KEY | sync-hypr

mod aura;
mod bus;
mod cmd;
mod fans;
mod firmware;
mod keys;
mod lighting;
mod live;
mod machine;
mod paths;
mod profiles;

use anyhow::{Result, bail};
use bus::Asusd;
use serde_json::{Value, json};

fn pages() -> Value {
    if !live::is_asus_laptop() || !cmd::present("asusctl") {
        return json!([]);
    }
    let state = Asusd::read();
    if state.as_ref().is_ok_and(Asusd::is_empty) {
        return json!([]);
    }
    let _ = keys::sync_hypr(true);
    let mut out = vec![json!({
        "id": "asus",
        "title": "ASUS",
        "icon": "input-gaming-symbolic",
        "description": "Performance profiles, fan curves, battery care, GPU mode, firmware settings and the laptop's keys.",
        "keywords": "asus rog zephyrus fan curve profile performance charge limit battery gpu mux dgpu overdrive power limit tgp asusctl screenpad copilot key",
    })];
    if state.is_ok_and(|a| lighting::available(&a)) {
        out.push(json!({
            "id": "aura",
            "title": "Aura Lighting",
            "icon": "keyboard-brightness-symbolic",
            "description": "Keyboard backlight and effects, the Slash lightbar and other ASUS lights.",
            "keywords": "aura rgb keyboard backlight lighting effects slash lightbar led anime matrix rainbow colour",
        }));
    }
    Value::Array(out)
}

fn describe(page: &str) -> Result<Value> {
    let draw = match page {
        "asus" => machine::describe,
        "aura" => lighting::describe,
        p => bail!("no page called {p}"),
    };
    let _ = keys::sync_hypr(true);
    Ok(match Asusd::read() {
        Ok(state) => draw(&state),
        Err(e) => machine::unavailable(&format!("{e:#}")),
    })
}

fn run(args: &[String]) -> Result<Option<Value>> {
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    match arg(0) {
        "pages" => Ok(Some(pages())),
        "describe" => describe(arg(1)).map(Some),
        // The button of the page shown while asusd is away, on either page.
        "set" if arg(2) == "start-asusd" => machine::set(arg(2), arg(3)),
        "set" => match arg(1) {
            "asus" => machine::set(arg(2), arg(3)),
            "aura" => lighting::set(arg(2), arg(3), &Asusd::read()?),
            p => bail!("no page called {p}"),
        },
        "theme-changed" => aura::after_theme_change().map(|_| None),
        "trigger" => keys::trigger(arg(1)).map(|_| None),
        "sync-hypr" => keys::sync_hypr(true).map(|_| None),
        _ => bail!("usage: settings-asus pages | describe PAGE | set PAGE KEY VALUE | theme-changed | trigger KEY | sync-hypr"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(Some(v)) => println!("{v}"),
        Ok(None) => {}
        Err(e) => {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
    }
}

/// Whether this Settings draws a preview pane beside the groups.
pub fn preview_supported() -> bool {
    std::env::var("SETTINGS_KINDS").is_ok_and(|k| k.split(' ').any(|x| x == "preview"))
}

/// A reply asking Settings to show a message.
pub fn toast(text: &str) -> Option<Value> {
    Some(json!({ "toast": text }))
}

/// A reply asking Settings to ask for the page again.
pub fn refresh() -> Option<Value> {
    Some(json!({ "refresh": true }))
}

/// The few things asusd's D-Bus side has no simple call for.
pub fn asusctl(args: &[&str]) -> Result<String> {
    let mut all = vec!["asusctl"];
    all.extend_from_slice(args);
    cmd::run(&all)
}

pub fn bool_arg(v: &str) -> Result<bool> {
    match v {
        "true" | "1" | "on" => Ok(true),
        "false" | "0" | "off" => Ok(false),
        _ => bail!("expected true or false, got \"{v}\""),
    }
}

pub fn num_arg(v: &str) -> Result<i64> {
    match v.parse::<f64>() {
        Ok(n) => Ok(n.round() as i64),
        Err(_) => bail!("expected a number, got \"{v}\""),
    }
}

/// `(id, label)` pairs as JSON options.
pub fn options<A: AsRef<str>, B: AsRef<str>>(pairs: &[(A, B)]) -> Value {
    Value::Array(pairs.iter().map(|(a, b)| json!([a.as_ref(), b.as_ref()])).collect())
}
