//! Persistent per-application shortcut profiles and built-in editable templates.
//!
//! Stored in `%APPDATA%\OpenTabletLink\app_profiles.json`.
//! When the foreground window listener detects an active PC app, `ProfileManager::match_app`
//! resolves the matching shortcut profile so the server can push its `ShortcutSpec` list to the
//! connected tablet via `ObserveServerInfo`.

use anyhow::{Context, Result};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

// HID Modifier bitmask (matches proto KeyboardEvent & ShortcutSpec)
pub const MOD_CTRL: u32 = 1 << 0;
pub const MOD_SHIFT: u32 = 1 << 1;
pub const MOD_ALT: u32 = 1 << 2;
#[allow(dead_code)]
pub const MOD_WIN: u32 = 1 << 3;

// Standard USB HID Usage IDs (Page 0x07)
mod hid {
    pub const B: u32 = 0x05;
    pub const C: u32 = 0x06;
    pub const E: u32 = 0x08;
    pub const F: u32 = 0x09;
    pub const L: u32 = 0x0F;
    pub const P: u32 = 0x13;
    pub const R: u32 = 0x15;
    pub const S: u32 = 0x16;
    pub const V: u32 = 0x19;
    pub const W: u32 = 0x1A;
    pub const X: u32 = 0x1B;
    pub const Y: u32 = 0x1C;
    pub const Z: u32 = 0x1D;
    pub const ESC: u32 = 0x29;
    pub const TAB: u32 = 0x2B;
    pub const SPACE: u32 = 0x2C;
    pub const BRACKET_LEFT: u32 = 0x2F;
    pub const BRACKET_RIGHT: u32 = 0x30;
    pub const F8: u32 = 0x41;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShortcutKeySpec {
    pub id: String,
    pub label: String,
    pub modifiers: u32,
    pub hid_key_codes: Vec<u32>,
    pub hold_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppShortcutProfile {
    pub id: String,
    pub name: String,
    /// Lowercase executable names, e.g. ["photoshop.exe"]
    pub process_names: Vec<String>,
    /// Optional case-insensitive substring matched against the window title
    #[serde(default)]
    pub title_contains: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub is_template: bool,
    pub shortcuts: Vec<ShortcutKeySpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedProfiles {
    version: u32,
    profiles: Vec<AppShortcutProfile>,
}

pub struct ProfileManager {
    store_path: PathBuf,
    profiles: RwLock<Vec<AppShortcutProfile>>,
}

impl ProfileManager {
    pub fn load_or_init() -> Self {
        let dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("OpenTabletLink");
        let _ = fs::create_dir_all(&dir);
        let store_path = dir.join("app_profiles.json");

        let profiles = if store_path.exists() {
            match fs::read_to_string(&store_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<PersistedProfiles>(&raw).ok())
            {
                Some(p) => {
                    tracing::info!(count = p.profiles.len(), "profiles: loaded app shortcut profiles");
                    p.profiles
                }
                None => {
                    let defaults = default_template_profiles();
                    let _ = save_to_disk(&store_path, &defaults);
                    defaults
                }
            }
        } else {
            let defaults = default_template_profiles();
            let _ = save_to_disk(&store_path, &defaults);
            defaults
        };

        Self {
            store_path,
            profiles: RwLock::new(profiles),
        }
    }

    pub fn list(&self) -> Vec<AppShortcutProfile> {
        self.profiles.read().clone()
    }

    pub fn upsert(&self, mut profile: AppShortcutProfile) -> Result<Vec<AppShortcutProfile>> {
        if profile.id.trim().is_empty() {
            profile.id = format!("app_{}", Uuid::new_v4().simple());
        }
        profile.name = profile.name.trim().to_string();
        if profile.name.is_empty() {
            profile.name = "Untitled App".to_string();
        }
        profile.process_names = profile
            .process_names
            .into_iter()
            .map(|p| p.trim().to_ascii_lowercase())
            .filter(|p| !p.is_empty())
            .collect();
        profile.title_contains = profile
            .title_contains
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        for sc in &mut profile.shortcuts {
            if sc.id.trim().is_empty() {
                sc.id = format!("k_{}", &Uuid::new_v4().simple().to_string()[..8]);
            }
            sc.label = sc.label.trim().to_string();
            if sc.label.is_empty() {
                sc.label = "Key".to_string();
            }
            sc.hid_key_codes.truncate(6); // Enforce HID 6KRO
        }

        let mut list = self.profiles.write();
        if let Some(existing) = list.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            list.push(profile);
        }
        save_to_disk(&self.store_path, &list)?;
        Ok(list.clone())
    }

    pub fn delete(&self, id: &str) -> Result<Vec<AppShortcutProfile>> {
        let mut list = self.profiles.write();
        list.retain(|p| p.id != id);
        save_to_disk(&self.store_path, &list)?;
        Ok(list.clone())
    }

    /// Restore all built-in templates to defaults while preserving user-created custom profiles.
    pub fn reset_templates(&self) -> Result<Vec<AppShortcutProfile>> {
        let mut list = self.profiles.write();
        let custom: Vec<AppShortcutProfile> = list
            .iter()
            .filter(|p| !p.is_template)
            .cloned()
            .collect();
        let mut rebuilt = default_template_profiles();
        rebuilt.extend(custom);
        *list = rebuilt;
        save_to_disk(&self.store_path, &list)?;
        Ok(list.clone())
    }

    /// Find the best matching enabled profile for `(process_name, window_title)`.
    /// Profiles with a `title_contains` filter take precedence over generic process-only matches.
    pub fn match_app(&self, process_name: &str, window_title: &str) -> Option<AppShortcutProfile> {
        let list = self.profiles.read();
        match_profile_in_slice(&list, process_name, window_title).cloned()
    }
}

fn match_profile_in_slice<'a>(
    profiles: &'a [AppShortcutProfile],
    process_name: &str,
    window_title: &str,
) -> Option<&'a AppShortcutProfile> {
    let proc_lc = process_name.trim().to_ascii_lowercase();
    if proc_lc.is_empty() {
        return None;
    }
    let title_lc = window_title.to_ascii_lowercase();

    let mut fallback: Option<&AppShortcutProfile> = None;
    for p in profiles {
        if !p.enabled {
            continue;
        }
        let proc_matched = p.process_names.iter().any(|n| n.eq_ignore_ascii_case(&proc_lc));
        if !proc_matched {
            continue;
        }
        match p.title_contains.as_deref() {
            Some(filter) if !filter.is_empty() => {
                if title_lc.contains(&filter.to_ascii_lowercase()) {
                    return Some(p);
                }
            }
            _ => {
                if fallback.is_none() {
                    fallback = Some(p);
                }
            }
        }
    }
    fallback
}

fn save_to_disk(path: &PathBuf, profiles: &[AppShortcutProfile]) -> Result<()> {
    let payload = PersistedProfiles {
        version: 1,
        profiles: profiles.to_vec(),
    };
    let json = serde_json::to_string_pretty(&payload)?;
    fs::write(path, json).with_context(|| format!("write app profiles to {}", path.display()))?;
    Ok(())
}

fn key(id: &str, label: &str, modifiers: u32, keys: &[u32], hold_mode: bool) -> ShortcutKeySpec {
    ShortcutKeySpec {
        id: id.into(),
        label: label.into(),
        modifiers,
        hid_key_codes: keys.to_vec(),
        hold_mode,
    }
}

/// Pre-seeded editable application templates ready for customization.
pub fn default_template_profiles() -> Vec<AppShortcutProfile> {
    vec![
        AppShortcutProfile {
            id: "tpl_photoshop".into(),
            name: "Adobe Photoshop".into(),
            process_names: vec!["photoshop.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("ps_undo", "Undo", MOD_CTRL, &[hid::Z], false),
                key("ps_redo", "Redo", MOD_CTRL | MOD_SHIFT, &[hid::Z], false),
                key("ps_brush", "Brush", 0, &[hid::B], false),
                key("ps_eraser", "Eraser", 0, &[hid::E], false),
                key("ps_eyedrop", "Eyedrop", MOD_ALT, &[], true),
                key("ps_pan", "Pan", 0, &[hid::SPACE], true),
                key("ps_size_up", "Size +", 0, &[hid::BRACKET_RIGHT], false),
                key("ps_size_down", "Size -", 0, &[hid::BRACKET_LEFT], false),
                key("ps_lasso", "Lasso", 0, &[hid::L], false),
                key("ps_save", "Save", MOD_CTRL, &[hid::S], false),
            ],
        },
        AppShortcutProfile {
            id: "tpl_csp".into(),
            name: "Clip Studio Paint".into(),
            process_names: vec!["clipstudiopaint.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("csp_undo", "Undo", MOD_CTRL, &[hid::Z], false),
                key("csp_redo", "Redo", MOD_CTRL, &[hid::Y], false),
                key("csp_pen", "Pen", 0, &[hid::P], false),
                key("csp_eraser", "Eraser", 0, &[hid::E], false),
                key("csp_brush", "Brush", 0, &[hid::B], false),
                key("csp_eyedrop", "Eyedrop", MOD_ALT, &[], true),
                key("csp_size_up", "Size +", 0, &[hid::BRACKET_RIGHT], false),
                key("csp_size_down", "Size -", 0, &[hid::BRACKET_LEFT], false),
                key("csp_pan", "Pan", 0, &[hid::SPACE], true),
                key("csp_save", "Save", MOD_CTRL, &[hid::S], false),
            ],
        },
        AppShortcutProfile {
            id: "tpl_krita".into(),
            name: "Krita".into(),
            process_names: vec!["krita.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("kr_undo", "Undo", MOD_CTRL, &[hid::Z], false),
                key("kr_redo", "Redo", MOD_CTRL | MOD_SHIFT, &[hid::Z], false),
                key("kr_brush", "Brush", 0, &[hid::B], false),
                key("kr_eraser", "Eraser", 0, &[hid::E], false),
                key("kr_fill", "Fill", 0, &[hid::F], false),
                key("kr_eyedrop", "Eyedrop", MOD_CTRL, &[], true),
                key("kr_size_up", "Size +", 0, &[hid::BRACKET_RIGHT], false),
                key("kr_size_down", "Size -", 0, &[hid::BRACKET_LEFT], false),
                key("kr_pan", "Pan", 0, &[hid::SPACE], true),
                key("kr_save", "Save", MOD_CTRL, &[hid::S], false),
            ],
        },
        AppShortcutProfile {
            id: "tpl_onenote".into(),
            name: "OneNote / Whiteboard".into(),
            process_names: vec![
                "onenote.exe".into(),
                "onenoteim.exe".into(),
                "microsoftwhiteboard.exe".into(),
            ],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("on_esc", "Esc", 0, &[hid::ESC], false),
                key("on_shift", "Shift", MOD_SHIFT, &[], true),
                key("on_copy", "Copy", MOD_CTRL, &[hid::C], false),
                key("on_paste", "Paste", MOD_CTRL, &[hid::V], false),
                key("on_cut", "Cut", MOD_CTRL, &[hid::X], false),
                key("on_save", "Save", MOD_CTRL, &[hid::S], false),
                key("on_undo", "Undo", MOD_CTRL, &[hid::Z], false),
                key("on_redo", "Redo", MOD_CTRL, &[hid::Y], false),
            ],
        },
        AppShortcutProfile {
            id: "tpl_osu".into(),
            name: "osu!".into(),
            process_names: vec!["osu!.exe".into(), "osu.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("osu_z", "osu! Z", 0, &[hid::Z], true),
                key("osu_x", "osu! X", 0, &[hid::X], true),
                key("osu_retry", "Retry", 0, &[hid::R], false),
                key("osu_esc", "Esc", 0, &[hid::ESC], false),
                key("osu_skip", "Skip", 0, &[hid::SPACE], false),
                key("osu_chat", "Chat", 0, &[hid::F8], false),
            ],
        },
        AppShortcutProfile {
            id: "tpl_browser".into(),
            name: "Browser (Edge / Chrome / Firefox)".into(),
            process_names: vec![
                "msedge.exe".into(),
                "chrome.exe".into(),
                "firefox.exe".into(),
            ],
            title_contains: None,
            enabled: false,
            is_template: true,
            shortcuts: vec![
                key("br_prev", "Prev Tab", MOD_CTRL | MOD_SHIFT, &[hid::TAB], false),
                key("br_next", "Next Tab", MOD_CTRL, &[hid::TAB], false),
                key("br_close", "Close Tab", MOD_CTRL, &[hid::W], false),
                key("br_reload", "Reload", MOD_CTRL, &[hid::R], false),
                key("br_copy", "Copy", MOD_CTRL, &[hid::C], false),
                key("br_paste", "Paste", MOD_CTRL, &[hid::V], false),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_process_case_insensitively() {
        let list = default_template_profiles();
        let m = match_profile_in_slice(&list, "Photoshop.EXE", "Untitled-1 @ 100%");
        assert_eq!(m.map(|p| p.id.as_str()), Some("tpl_photoshop"));
    }

    #[test]
    fn skips_disabled_profile() {
        let list = default_template_profiles();
        assert!(match_profile_in_slice(&list, "chrome.exe", "GitHub").is_none());
    }

    #[test]
    fn title_filter_takes_precedence() {
        let mut list = default_template_profiles();
        list.push(AppShortcutProfile {
            id: "custom_excalidraw".into(),
            name: "Excalidraw Web".into(),
            process_names: vec!["chrome.exe".into()],
            title_contains: Some("Excalidraw".into()),
            enabled: true,
            is_template: false,
            shortcuts: vec![key("ex_undo", "Undo", MOD_CTRL, &[hid::Z], false)],
        });
        // Enable generic browser template too
        if let Some(b) = list.iter_mut().find(|p| p.id == "tpl_browser") {
            b.enabled = true;
        }
        let m1 = match_profile_in_slice(&list, "chrome.exe", "Drawing - Excalidraw - Google Chrome");
        assert_eq!(m1.map(|p| p.id.as_str()), Some("custom_excalidraw"));

        let m2 = match_profile_in_slice(&list, "chrome.exe", "GitHub - Google Chrome");
        assert_eq!(m2.map(|p| p.id.as_str()), Some("tpl_browser"));
    }
}
