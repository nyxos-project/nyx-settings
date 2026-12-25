//! Accounts' tabs: You (you, how you sign in, the ways to your accounts) and
//! Online (the accounts your apps use); VPN and Users are tabs of their own.

use super::users::avatar;
use crate::backend::{accounts as acc, passwd};
use crate::sections::{native_accounts, sign_in, vpn_accounts};
use crate::widgets::{self, Page};
use crate::window;
use gtk::prelude::*;

/// Accounts › Online: the accounts your apps use and storage-only ones, with
/// the account picked on the right. VPN accounts have their own tab.
pub fn online(page: &Page) {
    if vpn_accounts::adding() {
        vpn_accounts::add_page(page);
        return;
    }
    let pv = page.split();
    native_accounts::build_with_preview(page, &pv);
}

/// Accounts › You: you, how you sign in, and the ways to your accounts; on the
/// right, you and what's connected.
pub fn you_page(page: &Page) {
    let me = acc::me();
    let user = acc::people().into_iter().find(|u| u.name == me);
    let full = user.as_ref().map(|u| u.full_name.clone()).unwrap_or_default();
    let admin = user.as_ref().is_some_and(|u| acc::is_admin(u, &passwd::groups()));
    let name = if full.is_empty() { me.clone() } else { full.clone() };

    let pv = page.split();
    pv.head("You", "", &[]);
    let (hero, _, _) = crate::kit::rich_hero(Some(avatar(&full, &me, 84).upcast_ref()), &name, "Signed in on this computer");
    pv.add(&hero);
    let (metrics, values) = crate::kit::rich_metrics(&[
        ("…", "Online"),
        (&vpn_accounts::count().to_string(), "VPN"),
        (if admin { "Admin" } else { "Standard" }, "Role"),
    ]);
    pv.add(&metrics);
    let card = crate::kit::rich_card();
    pv.add(&card);
    let online = values[0].clone();
    crate::cmd::background(
        || nyx_accounts_native::client::Client::connect().and_then(|c| c.list()).unwrap_or_default(),
        move |accounts| {
            online.set_text(&accounts.len().to_string());
            if accounts.is_empty() {
                card.append(&crate::kit::rich_row("No online accounts yet", "Add one on the Online tab", "", None).0);
            }
            for a in accounts.iter().take(5) {
                let label = if a.label.trim().is_empty() { a.identity.as_str() } else { a.label.as_str() };
                let state = match a.status.as_str() {
                    "needs_sign_in" => "Sign in again",
                    _ => "Connected",
                };
                let who = if label == a.identity { "" } else { a.identity.as_str() };
                card.append(&crate::kit::rich_row(label, who, state, None).0);
            }
        },
    );

    let g = page.group("");
    let edit = widgets::text_button("Edit");
    edit.set_tooltip_text(Some("Your name and password, in Users"));
    edit.connect_clicked(|_| window::navigate("accounts"));
    let role = if admin { "Administrator" } else { "Standard account" };
    let r = widgets::row(&name, &format!("{me} · {role}"), Some(edit.upcast_ref()));
    r.prepend(&avatar(&full, &me, 44));
    r.add_css_class("nxu-you");
    widgets::keywords("you profile name picture me");
    g.add(&r);
    let g = page.group("");
    let (r, value) = widgets::nav_row(None, "Sign-in", "Face, fingerprint, keys", "", || window::navigate("sign-in"));
    widgets::keywords("biometrics face fingerprint security key");
    g.add(&r);
    sign_in::summary(move |text| {
        let short = text.split(". ").next().unwrap_or(&text).trim_end_matches('.').to_string();
        value.set_text(&short);
        value.set_tooltip_text(Some(&text));
    });
    let change = widgets::text_button("Change");
    change.connect_clicked(|_| window::navigate("accounts"));
    g.add(&widgets::row("Password", "", Some(change.upcast_ref())));
    widgets::keywords("password change");

    let g = page.group("Quick links");
    for (title, desc, to) in [
        ("Mail & calendar accounts", "Online accounts", "online-accounts"),
        ("Cloud files", "Storage accounts", "online-accounts"),
        ("VPN accounts", "On the VPN tab", "vpn"),
        ("Other people", "On the Users tab", "accounts"),
    ] {
        let (r, _) = widgets::nav_row(None, title, desc, "", move || window::navigate(to));
        g.add(&r);
    }
    widgets::keywords("mail calendar cloud files vpn people users");
}
