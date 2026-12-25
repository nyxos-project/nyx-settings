//! Theming: the shared Nyx theme engine, given this app's stylesheet.

pub use nyx_theme::*;

use crate::prefs;

/// Install the stylesheet and the current theme, and follow changes live.
pub fn install() {
    if let Some(display) = gtk::gdk::Display::default() {
        install_icons(&display);
    }
    nyx_theme::use_design_2();
    nyx_theme::install(Style {
        window_class: "settings-window",
        base_skip: &[
            ".settings-option",
            ".settings-dialog.narrow .settings-dialog-main .settings-page",
            ".settings-dialog-main .settings-page",
            ".settings-dialog-main .settings-page.narrow",
        ],
        // style.css, the mockup's shared controls (kit.css), then each section's own
        // parts (style/).
        css: concat!(
            include_str!("style.css"),
            include_str!("style/kit.css"),
            include_str!("style/glyphs.css"),
            include_str!("style/connections.css"),
            include_str!("style/hardware.css"),
            include_str!("style/personalization.css"),
            include_str!("style/desktop.css"),
            include_str!("style/input.css"),
            include_str!("style/accounts.css"),
            include_str!("style/assistant.css"),
            include_str!("style/ai.css"),
            include_str!("style/system.css"),
            include_str!("style/pages.css"),
            include_str!("style/pages2.css"),
            include_str!("style/type.css")
        ),
        no_glow_css: "\n.theme-card.selected, .toast { box-shadow: 0 0 0 1px alpha(@theme_accent, 0.6); }\n\
             window.settings-window scale > trough > slider, window.settings-window .fader-scale > trough > slider \
             { box-shadow: 0 0 0 1px alpha(@theme_accent, 0.72); }\n",
        extra_colors: Some(swatch_colors),
        prefs: || {
            let p = prefs::get();
            ThemePrefs { mode: p.mode, theme: p.theme, glow: p.glow, reduce_motion: p.reduce_motion }
        },
        set_theme: Some(|mode, theme| {
            prefs::update(|p| {
                p.mode = mode;
                p.theme = theme;
            })
        }),
    });
}

/// The theme's swatches as `@cc_blue`, `@cc_green`…, the colours the Control Center's
/// tiles use, so its picture matches. Every name is defined (the accent stands in for
/// one a theme lacks).
fn swatch_colors(p: &Palette) -> String {
    let swatches = nyx_theme::swatches();
    let mut css: String = ["blue", "violet", "pink", "red", "coral", "amber", "green", "teal"]
        .iter()
        .map(|name| {
            let c = swatches.iter().find(|(n, _)| n == name).map(|(_, c)| c.clone()).unwrap_or_else(|| p.accent.clone());
            format!("@define-color cc_{name} {c};\n")
        })
        .collect();
    css.push_str(&depth_colors(&p.bg));
    css
}

/// The surfaces the mockup sets a shade below the page: the sidebar, and the stage a
/// preview sits on. A dark theme goes darker; a light one only a touch, so it stays light.
fn depth_colors(bg: &str) -> String {
    let light = is_light(bg);
    let (sidebar, stage, stage_low) = if light { (0.035, 0.03, 0.06) } else { (0.25, 0.35, 0.3) };
    // Amber words on a light page are too faint to read, so there they're a dark amber.
    let warning = if light { 0.45 } else { 0.0 };
    format!(
        "@define-color settings_sidebar mix(@theme_bg, black, {sidebar});\n\
         @define-color settings_stage mix(@theme_bg, black, {stage});\n\
         @define-color settings_stage_low mix(@theme_bg, black, {stage_low});\n\
         @define-color warning_text mix(@theme_warning, black, {warning});\n"
    )
}

/// Whether a `#rrggbb` colour is light (its luminance past the middle).
fn is_light(hex: &str) -> bool {
    let h = hex.trim_start_matches('#');
    let c = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).map_or(0.0, |v| f64::from(v) / 255.0);
    h.len() >= 6 && 0.2126 * c(0) + 0.7152 * c(2) + 0.0722 * c(4) > 0.5
}

/// Icons the icon themes don't have, shipped inside the program.
const ICONS: &[(&str, &str)] = &[
    ("settings-shortcuts-symbolic", include_str!("../data/icons/settings-shortcuts-symbolic.svg")),
    ("settings-sparkle-symbolic", include_str!("../data/icons/settings-sparkle-symbolic.svg")),
    // The mockup's power profiles and graphics modes.
    ("settings-quiet-symbolic", include_str!("../data/icons/settings-quiet-symbolic.svg")),
    ("settings-balanced-symbolic", include_str!("../data/icons/settings-balanced-symbolic.svg")),
    ("settings-fast-symbolic", include_str!("../data/icons/settings-fast-symbolic.svg")),
    ("settings-gpu-hybrid-symbolic", include_str!("../data/icons/settings-gpu-hybrid-symbolic.svg")),
    ("settings-gpu-integrated-symbolic", include_str!("../data/icons/settings-gpu-integrated-symbolic.svg")),
    ("settings-gpu-discrete-symbolic", include_str!("../data/icons/settings-gpu-discrete-symbolic.svg")),
    // The mockup's button glyphs (widgets::glyph_for).
    ("settings-glyph-back-symbolic", include_str!("../data/icons/settings-glyph-back-symbolic.svg")),
    ("settings-glyph-bluetooth-symbolic", include_str!("../data/icons/settings-glyph-bluetooth-symbolic.svg")),
    ("settings-glyph-browse-symbolic", include_str!("../data/icons/settings-glyph-browse-symbolic.svg")),
    ("settings-glyph-change-symbolic", include_str!("../data/icons/settings-glyph-change-symbolic.svg")),
    ("settings-glyph-check-symbolic", include_str!("../data/icons/settings-glyph-check-symbolic.svg")),
    ("settings-glyph-choose-symbolic", include_str!("../data/icons/settings-glyph-choose-symbolic.svg")),
    ("settings-glyph-connect-symbolic", include_str!("../data/icons/settings-glyph-connect-symbolic.svg")),
    ("settings-glyph-delete-symbolic", include_str!("../data/icons/settings-glyph-delete-symbolic.svg")),
    ("settings-glyph-disconnect-symbolic", include_str!("../data/icons/settings-glyph-disconnect-symbolic.svg")),
    ("settings-glyph-download-symbolic", include_str!("../data/icons/settings-glyph-download-symbolic.svg")),
    ("settings-glyph-edit-symbolic", include_str!("../data/icons/settings-glyph-edit-symbolic.svg")),
    ("settings-glyph-eject-symbolic", include_str!("../data/icons/settings-glyph-eject-symbolic.svg")),
    ("settings-glyph-external-symbolic", include_str!("../data/icons/settings-glyph-external-symbolic.svg")),
    ("settings-glyph-folder-symbolic", include_str!("../data/icons/settings-glyph-folder-symbolic.svg")),
    ("settings-glyph-install-symbolic", include_str!("../data/icons/settings-glyph-install-symbolic.svg")),
    ("settings-glyph-join-symbolic", include_str!("../data/icons/settings-glyph-join-symbolic.svg")),
    ("settings-glyph-link-symbolic", include_str!("../data/icons/settings-glyph-link-symbolic.svg")),
    ("settings-glyph-lock-symbolic", include_str!("../data/icons/settings-glyph-lock-symbolic.svg")),
    ("settings-glyph-manage-symbolic", include_str!("../data/icons/settings-glyph-manage-symbolic.svg")),
    ("settings-glyph-open-symbolic", include_str!("../data/icons/settings-glyph-open-symbolic.svg")),
    ("settings-glyph-pair-symbolic", include_str!("../data/icons/settings-glyph-pair-symbolic.svg")),
    ("settings-glyph-plus-symbolic", include_str!("../data/icons/settings-glyph-plus-symbolic.svg")),
    ("settings-glyph-power-symbolic", include_str!("../data/icons/settings-glyph-power-symbolic.svg")),
    ("settings-glyph-refresh-symbolic", include_str!("../data/icons/settings-glyph-refresh-symbolic.svg")),
    ("settings-glyph-remove-symbolic", include_str!("../data/icons/settings-glyph-remove-symbolic.svg")),
    ("settings-glyph-reply-symbolic", include_str!("../data/icons/settings-glyph-reply-symbolic.svg")),
    ("settings-glyph-reset-symbolic", include_str!("../data/icons/settings-glyph-reset-symbolic.svg")),
    ("settings-glyph-restart-symbolic", include_str!("../data/icons/settings-glyph-restart-symbolic.svg")),
    ("settings-glyph-save-symbolic", include_str!("../data/icons/settings-glyph-save-symbolic.svg")),
    ("settings-glyph-settings-symbolic", include_str!("../data/icons/settings-glyph-settings-symbolic.svg")),
    ("settings-glyph-setup-symbolic", include_str!("../data/icons/settings-glyph-setup-symbolic.svg")),
    ("settings-glyph-share-symbolic", include_str!("../data/icons/settings-glyph-share-symbolic.svg")),
    ("settings-glyph-sleep-symbolic", include_str!("../data/icons/settings-glyph-sleep-symbolic.svg")),
    ("settings-glyph-trash-symbolic", include_str!("../data/icons/settings-glyph-trash-symbolic.svg")),
    ("settings-glyph-camera-symbolic", include_str!("../data/icons/settings-glyph-camera-symbolic.svg")),
    ("settings-glyph-charge-symbolic", include_str!("../data/icons/settings-glyph-charge-symbolic.svg")),
    ("settings-glyph-clock-symbolic", include_str!("../data/icons/settings-glyph-clock-symbolic.svg")),
    ("settings-glyph-copy-symbolic", include_str!("../data/icons/settings-glyph-copy-symbolic.svg")),
    ("settings-glyph-go-symbolic", include_str!("../data/icons/settings-glyph-go-symbolic.svg")),
    ("settings-glyph-info-symbolic", include_str!("../data/icons/settings-glyph-info-symbolic.svg")),
    ("settings-glyph-key-symbolic", include_str!("../data/icons/settings-glyph-key-symbolic.svg")),
    ("settings-glyph-keyboard-symbolic", include_str!("../data/icons/settings-glyph-keyboard-symbolic.svg")),
    ("settings-glyph-logout-symbolic", include_str!("../data/icons/settings-glyph-logout-symbolic.svg")),
    ("settings-glyph-play-symbolic", include_str!("../data/icons/settings-glyph-play-symbolic.svg")),
    ("settings-glyph-search-symbolic", include_str!("../data/icons/settings-glyph-search-symbolic.svg")),
    ("settings-glyph-show-symbolic", include_str!("../data/icons/settings-glyph-show-symbolic.svg")),
    ("settings-glyph-stop-symbolic", include_str!("../data/icons/settings-glyph-stop-symbolic.svg")),
    // Adwaita has none; the Laptop extension uses it.
    ("computer-laptop-symbolic", include_str!("../data/icons/computer-laptop-symbolic.svg")),
];

/// Write the built-in icons where GTK's icon lookup finds them.
fn install_icons(display: &gtk::gdk::Display) {
    let dir = crate::paths::cache_dir().join("icons");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (name, svg) in ICONS {
        let path = dir.join(format!("{name}.svg"));
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*svg) {
            let _ = std::fs::write(&path, svg);
        }
    }
    gtk::IconTheme::for_display(display).add_search_path(&dir);
}

#[cfg(test)]
mod tests {
    #[test]
    fn tells_light_backgrounds_from_dark() {
        assert!(super::is_light("#f4f1ea"));
        assert!(!super::is_light("#0d0e12"));
        assert!(!super::is_light("not a colour"));
    }
}
