//! config.ini (key=value lines). Unknown keys are kept, so an older Lasso doesn't lose a newer one's settings.

use std::collections::BTreeMap;

pub const DEFAULTS: &[(&str, &str)] = &[
    // what Enter (and the ✓ button) does: copy | save | link | copysave
    ("enter_does", "copy"),
    // the picture always goes to the clipboard when done
    ("always_copy", "1"),
    // quit Lasso after a copy or a save (quitafter.rs); the next start with a command starts a fresh one
    ("quit_after", "0"),
    ("save_dir", ""),
    ("name_pattern", "Lasso {yyyy}-{MM}-{dd} {HH}.{mm}.{ss}"),
    ("format", "png"),
    // what the colour picker copies: hex (#14a38b) | rgb | hsl
    ("colour_format", "hex"),
    ("delay", "0"),
    // the Settings / Library window's size: 0 = Auto (bigger on big screens), else a percent (uiscale.rs)
    ("ui_scale", "0"),
    ("pointer", "0"),
    // dark | light | system
    ("theme", "system"),
    // teal (Lasso, default) | blue | purple | coral (Aimdot) | pink | amber
    ("accent", "teal"),
    // global hotkeys: off until the user turns them on (no KDE dialog out of nowhere - 13 Nov 2026)
    ("hotkeys", "0"),
    ("hk.region", "Ctrl+Shift+Print"),
    ("hk.full", "Ctrl+Print"),
    ("hk.window", "Alt+Print"),
    ("hk.repeat", "Shift+Print"),
    ("hk.restore", ""),
    ("hk.delete", "Ctrl+Alt+Print"),
    // full screenshot: mouse (monitor under the mouse) | all (all monitors in one picture)
    ("full_mode", "mouse"),
    ("esc_hint_seen", "0"),
    ("keep_count", "500"),
    ("keep_days", "90"),
    // share links (need the server - off until it's deployed)
    // share links: on since the server part is live and no account is needed (21 Nov 2026)
    ("share_on", "1"),
    ("link_expiry", "30"),
    // share links: OCR privacy check before the upload, copy link only or picture + link (KDE), view-once links
    ("share_check", "1"),
    ("share_copy", "link"),
    ("share_once", "0"),
    // shrink pictures over 10 MB (Discord's free limit) on copy / save / link
    ("fits_discord", "1"),
    ("remember_tool", "0"),
    // the zoomed pixel box next to the mouse while picking (20 Nov 2026: looked bad, so off by default)
    ("magnifier", "0"),
    // the buttons under the box, in order (Settings > Capture; keys.rs BAR_ACTIONS has every possible one). Pin not
    // in by default (Ctrl+T and the corner thumbnail still pin) - 21 Nov 2026
    ("bar", "save,copy,link,done"),
    // the once-a-day count (src/ping.rs; only published builds send it)
    ("usage_ping", "1"),
    // what goes into the library: all (every capture) | used (copied / saved / pinned / shared; default) | none
    ("library_keep", "used"),
    ("last_tool", "arrow"),
    ("hidden_tools", ""),
    // the bar's tool order (tool ids, comma separated; empty = the default order)
    ("tool_order", ""),
    // the colour panel's own colours: "ff2d95,7c5cff"
    ("my_colours", ""),
    // library edits: replace the saved file (keep the original in the library) or save a new copy
    ("edits_as_copy", "0"),
    ("thumb_after_full", "1"),
    ("background_pad", "48"),
    // "Start with your PC" (off until the user turns it on)
    ("autostart", "0"),
    ("first_run_done", "0"),
    ("sounds", "0"),
    ("library_group", "day"),
    // "Also show in Echo": every saved picture also goes into Echo's Screenshots folder (echo_link.rs; 22 Nov 2026)
    ("echo_shots", "0"),
    // game screenshots in the Library (26 Nov 2026): Steam's + added folders, shown only (gamepics.rs)
    ("steam_shots", "0"),
    ("game_dirs", ""),
    ("backup_captures", "0"),
    ("backup_games", "0"),
    ("backup_ec", "0"),
];

#[derive(Clone, Debug, Default)]
pub struct Config {
    pub v: BTreeMap<String, String>,
}

/// any line of a settings file in there
fn has_settings(s: &str) -> bool {
    s.lines().any(|l| l.trim().split_once('=').is_some_and(|(k, _)| DEFAULTS.iter().any(|d| d.0 == k.trim())))
}

impl Config {
    pub fn path() -> std::path::PathBuf {
        crate::paths::config_dir().join("config.ini")
    }

    pub fn load() -> Config {
        let mut c = Config::default();
        for (k, v) in DEFAULTS {
            c.v.insert(k.to_string(), v.to_string());
        }
        // an empty file or one full of zeros (the power went while it was written) is no settings file either
        if let Some(s) = std::fs::read_to_string(Self::path()).ok().filter(|s| has_settings(s)) {
            c.merge_text(&s);
        } else {
            // no settings but captures from before (the uninstaller takes the settings and leaves the library): the limits
            // they were kept with are gone too, and the usual ones would delete the old captures at the first start
            let (count, days) = crate::library::limits_for(crate::library::reach());
            c.set("keep_count", count.to_string());
            c.set("keep_days", days.to_string());
        }
        c
    }

    pub fn merge_text(&mut self, s: &str) {
        for l in s.lines() {
            let l = l.trim();
            if l.starts_with('#') || l.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = l.split_once('=') {
                self.v.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }

    pub fn text(&self) -> String {
        let mut s = String::from("# Sonela Lasso settings (Settings window writes this file)\n");
        for (k, v) in &self.v {
            s += &format!("{k}={v}\n");
        }
        s
    }

    pub fn save(&self) {
        let p = Self::path();
        let tmp = p.with_extension("ini.tmp");
        // on the disk before it takes the old one's place
        let written = std::fs::File::create(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, self.text().as_bytes()).and_then(|_| f.sync_all()));
        if written.is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }

    pub fn get(&self, k: &str) -> &str {
        self.v.get(k).map(|s| s.as_str()).unwrap_or("")
    }
    pub fn on(&self, k: &str) -> bool {
        matches!(self.get(k), "1" | "true" | "yes" | "on")
    }
    pub fn num(&self, k: &str) -> i64 {
        self.get(k).parse().unwrap_or(0)
    }
    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        self.v.insert(k.to_string(), v.into());
    }

    pub fn save_dir(&self) -> std::path::PathBuf {
        let d = self.get("save_dir");
        if d.is_empty() {
            crate::paths::pictures_dir()
        } else {
            std::path::PathBuf::from(d)
        }
    }

    pub fn keymap(&self) -> crate::keys::Keymap {
        crate::keys::Keymap::with_overrides(self.v.iter().filter_map(|(k, v)| k.strip_prefix("key.").map(|id| (id, v.as_str()))))
    }

    /// The theme id in use ("" = Lasso teal; old theme=dark + accent=blue settings mapped, see theme.rs)
    pub fn theme_id(&self) -> String {
        crate::theme::current(self.get("theme"), self.get("accent"))
    }

    /// Every colour of the theme in use
    pub fn palette(&self) -> crate::theme::Palette {
        crate::theme::palette(&self.theme_id(), self.get("ui_accent"), self.get("ui_bg"), || !crate::platform_theme_dark())
    }

    /// The bar's tool order: the user's list first, any tool missing from it after (in the default order)
    pub fn tool_order(&self) -> Vec<crate::shapes::Tool> {
        let mut v: Vec<crate::shapes::Tool> = vec![];
        for id in self.get("tool_order").split(',') {
            if let Some(t) = crate::shapes::Tool::from_id(id.trim()) {
                if !v.contains(&t) {
                    v.push(t);
                }
            }
        }
        for t in crate::shapes::Tool::ALL {
            if !v.contains(&t) {
                v.push(t);
            }
        }
        v
    }

    /// Dark panels? (a light theme's background = light bars on the frozen screen too)
    pub fn dark(&self) -> bool {
        !self.palette().light
    }
}

pub fn color(h: u32) -> slint::Color {
    slint::Color::from_rgb_u8((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_empty_or_zeroed_file_is_no_settings_file() {
        assert!(super::has_settings("# Lasso\nkeep_count = 9000\n"));
        assert!(super::has_settings("\u{feff}\nkeep_days=0"));
        for bad in ["", "\n\n", "\0\0\0\0", "# only a comment\n"] {
            assert!(!super::has_settings(bad), "{bad:?}");
        }
    }
}
