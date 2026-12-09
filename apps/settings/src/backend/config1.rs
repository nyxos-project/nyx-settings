//! D-Bus client for the unified `io.github.design_nexus.nyx.Config1` session service.

use anyhow::{Context, Result, anyhow};
use gtk::gio::{self, prelude::*};
use gtk::glib;

pub const BUS: &str = "io.github.design_nexus.nyx.Config1";
pub const PATH: &str = "/io/github/design_nexus/nyx/Config1";
pub const IFACE: &str = "io.github.design_nexus.nyx.Config1";

fn proxy() -> Result<gio::DBusProxy> {
    gio::DBusProxy::for_bus_sync(
        gio::BusType::Session,
        gio::DBusProxyFlags::NONE,
        None,
        BUS,
        PATH,
        IFACE,
        gio::Cancellable::NONE,
    )
    .context("Could not connect to Config1")
}

pub fn available() -> bool {
    let Ok(p) = proxy() else { return false };
    p.name_owner().is_some()
}

fn call_string(method: &str, params: Option<&glib::Variant>) -> Result<String> {
    let p = proxy()?;
    if p.name_owner().is_none() {
        return Err(anyhow!("Config1 service is not running"));
    }
    let reply = p
        .call_sync(method, params, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE)
        .with_context(|| format!("Config1.{method} failed"))?;
    let val: String = reply
        .child_value(0)
        .get()
        .context("Config1 returned an unexpected reply type")?;
    Ok(val)
}

#[allow(dead_code)]
pub fn describe() -> Result<String> {
    call_string("Describe", None)
}

#[allow(dead_code)]
pub fn get_values(ids: &[&str], scope: &str) -> Result<String> {
    let args = (ids, scope).to_variant();
    call_string("GetValues", Some(&args))
}

#[allow(dead_code)]
pub fn set_value(id: &str, scope: &str, value_json: &str) -> Result<String> {
    let args = (id, scope, value_json).to_variant();
    call_string("SetValue", Some(&args))
}

pub fn export() -> Result<String> {
    call_string("Export", None)
}

pub fn apply(document: &str, dry_run: bool) -> Result<String> {
    let args = (document, dry_run).to_variant();
    call_string("Apply", Some(&args))
}

#[allow(dead_code)]
pub fn apply_selected(document: &str, ids: &[&str], dry_run: bool) -> Result<String> {
    let args = (document, ids, dry_run).to_variant();
    call_string("ApplySelected", Some(&args))
}

#[allow(dead_code)]
pub fn history(limit: u32) -> Result<String> {
    let args = (limit,).to_variant();
    call_string("History", Some(&args))
}

#[allow(dead_code)]
pub fn rollback(revision: u64, dry_run: bool) -> Result<String> {
    let args = (revision, dry_run).to_variant();
    call_string("Rollback", Some(&args))
}

#[allow(dead_code)]
pub fn watch_changed(callback: impl Fn() + 'static) -> Option<gio::DBusProxy> {
    let p = proxy().ok()?;
    p.connect_local("g-signal", false, move |values| {
        if let Some(signal) = values.get(2).and_then(|v| v.get::<&str>().ok())
            && signal == "Changed"
        {
            callback();
        }
        None
    });
    Some(p)
}
