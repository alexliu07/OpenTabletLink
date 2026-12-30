//! Persistent per-application shortcut profiles and built-in editable templates.
//!
//! Stored in `%APPDATA%\OpenTabletLink\app_profiles.json`.
//! When the foreground window listener detects an active PC app, `ProfileManager::match_app`
//! resolves the matching shortcut profile so the server can push its `ShortcutSpec` list to the
//! connected tablet via `ObserveServerInfo`.

use anyhow::{Context, Result};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

pub const STYLUS_BUTTON_SLOTS: [&str; 7] = [
    "primary_button",
    "secondary_button",
    "tail_eraser",
    "double_tap",
    "pinch",
    "slide_up",
    "slide_down",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StylusButtonAction {
    /// Legacy variants kept only for graceful deserialization of older config files
    BarrelButton,
    EraserHold,
    /// Reference one of the universal/general shortcuts (Esc/Shift/Copy/Paste/Cut/Save/Undo/Redo/Pen/Eraser)
    GeneralShortcut {
        shortcut_id: String,
    },
    /// Reference a shortcut configured inside the current AppShortcutProfile
    AppShortcut {
        shortcut_id: String,
    },
    /// Keyboard shortcut (supports modifier-only, combos, tap or hold)
    Shortcut {
        modifiers: u32,
        hid_key_codes: Vec<u32>,
        hold_mode: bool,
    },
    /// Mouse button (1=Left, 2=Right, 4=Middle)
    MouseButton {
        button: u32,
    },
    /// Ignore this stylus button
    Disabled,
}

pub fn default_global_stylus_buttons() -> HashMap<String, StylusButtonAction> {
    let mut map = HashMap::new();
    for slot in STYLUS_BUTTON_SLOTS {
        map.insert(slot.into(), StylusButtonAction::Disabled);
    }
    map
}

pub fn general_shortcut_specs() -> Vec<ShortcutKeySpec> {
    vec![
        key("esc", "Esc", 0, &[hid::ESC], false),
        key("shift", "Shift", MOD_SHIFT, &[], true),
        key("copy", "Copy", MOD_CTRL, &[hid::C], false),
        key("paste", "Paste", MOD_CTRL, &[hid::V], false),
        key("cut", "Cut", MOD_CTRL, &[hid::X], false),
        key("save", "Save", MOD_CTRL, &[hid::S], false),
        key("undo", "Undo", MOD_CTRL, &[hid::Z], false),
        key("redo", "Redo", MOD_CTRL | MOD_SHIFT, &[hid::Z], false),
    ]
}

fn resolve_general_shortcut(shortcut_id: &str) -> StylusButtonAction {
    general_shortcut_specs()
        .into_iter()
        .find(|s| s.id == shortcut_id)
        .map(|s| StylusButtonAction::Shortcut {
            modifiers: s.modifiers,
            hid_key_codes: s.hid_key_codes,
            hold_mode: s.hold_mode,
        })
        .unwrap_or(StylusButtonAction::Disabled)
}

fn sanitize_stylus_action(action: StylusButtonAction, allow_app_shortcut: bool) -> StylusButtonAction {
    match action {
        StylusButtonAction::BarrelButton => StylusButtonAction::MouseButton { button: 2 },
        StylusButtonAction::EraserHold => StylusButtonAction::Disabled,
        StylusButtonAction::GeneralShortcut { shortcut_id } => {
            if !shortcut_id.trim().is_empty() {
                StylusButtonAction::GeneralShortcut {
                    shortcut_id: shortcut_id.trim().to_string(),
                }
            } else {
                StylusButtonAction::Disabled
            }
        }
        StylusButtonAction::AppShortcut { shortcut_id } => {
            if allow_app_shortcut && !shortcut_id.trim().is_empty() {
                StylusButtonAction::AppShortcut {
                    shortcut_id: shortcut_id.trim().to_string(),
                }
            } else {
                StylusButtonAction::Disabled
            }
        }
        StylusButtonAction::Shortcut {
            modifiers,
            mut hid_key_codes,
            hold_mode,
        } => {
            hid_key_codes.truncate(6);
            StylusButtonAction::Shortcut {
                modifiers,
                hid_key_codes,
                hold_mode,
            }
        }
        StylusButtonAction::MouseButton { button } => {
            let clean = match button {
                1 | 2 | 4 => button,
                _ => 2,
            };
            StylusButtonAction::MouseButton { button: clean }
        }
        StylusButtonAction::Disabled => StylusButtonAction::Disabled,
    }
}

fn sanitize_stylus_map(
    raw: HashMap<String, StylusButtonAction>,
    fill_defaults: bool,
) -> HashMap<String, StylusButtonAction> {
    let mut out = if fill_defaults {
        default_global_stylus_buttons()
    } else {
        HashMap::new()
    };
    let allow_app_shortcut = !fill_defaults;
    for (k, v) in raw {
        if STYLUS_BUTTON_SLOTS.contains(&k.as_str()) {
            out.insert(k, sanitize_stylus_action(v, allow_app_shortcut));
        }
    }
    out
}

// HID Modifier bitmask (matches proto KeyboardEvent & ShortcutSpec)
pub const MOD_CTRL: u32 = 1 << 0;
pub const MOD_SHIFT: u32 = 1 << 1;
pub const MOD_ALT: u32 = 1 << 2;
#[allow(dead_code)]
pub const MOD_WIN: u32 = 1 << 3;

// Standard USB HID Usage IDs (Page 0x07)
mod hid {
    pub const A: u32 = 0x04;
    pub const B: u32 = 0x05;
    pub const C: u32 = 0x06;
    pub const E: u32 = 0x08;
    pub const F: u32 = 0x09;
    pub const G: u32 = 0x0A;
    pub const H: u32 = 0x0B;
    pub const I: u32 = 0x0C;
    pub const K: u32 = 0x0E;
    pub const L: u32 = 0x0F;
    pub const O: u32 = 0x12;
    pub const P: u32 = 0x13;
    pub const Q: u32 = 0x14;
    pub const R: u32 = 0x15;
    pub const S: u32 = 0x16;
    pub const T: u32 = 0x17;
    pub const V: u32 = 0x19;
    pub const W: u32 = 0x1A;
    pub const X: u32 = 0x1B;
    pub const Z: u32 = 0x1D;
    pub const ESC: u32 = 0x29;
    pub const TAB: u32 = 0x2B;
    pub const SPACE: u32 = 0x2C;
    pub const BRACKET_LEFT: u32 = 0x2F;
    pub const BRACKET_RIGHT: u32 = 0x30;
    pub const F8: u32 = 0x41;
    pub const DELETE: u32 = 0x4C;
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
    /// Per-app stylus button overrides; omitted slot keys inherit `global_stylus_buttons`.
    #[serde(default)]
    pub stylus_buttons: HashMap<String, StylusButtonAction>,
}

fn default_hw_enabled() -> bool {
    true
}

fn default_hw_auto_commit_ms() -> u32 {
    750
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HandwritingConfig {
    #[serde(default = "default_hw_enabled")]
    pub enabled: bool,
    #[serde(default = "default_hw_auto_commit_ms")]
    pub auto_commit_ms: u32,
    #[serde(default)]
    pub recognizer_name: String,
}

impl Default for HandwritingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_commit_ms: 750,
            recognizer_name: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedProfiles {
    version: u32,
    profiles: Vec<AppShortcutProfile>,
    #[serde(default = "default_global_stylus_buttons")]
    global_stylus_buttons: HashMap<String, StylusButtonAction>,
    #[serde(default)]
    handwriting: HandwritingConfig,
}

pub struct ProfileManager {
    store_path: PathBuf,
    profiles: RwLock<Vec<AppShortcutProfile>>,
    global_stylus_buttons: RwLock<HashMap<String, StylusButtonAction>>,
    handwriting: RwLock<HandwritingConfig>,
}

impl ProfileManager {
    pub fn load_or_init() -> Self {
        let dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("OpenTabletLink");
        let _ = fs::create_dir_all(&dir);
        let store_path = dir.join("app_profiles.json");

        let (profiles, global_buttons, handwriting) = if store_path.exists() {
            match fs::read_to_string(&store_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<PersistedProfiles>(&raw).ok())
            {
                Some(p) => {
                    tracing::info!(count = p.profiles.len(), "profiles: loaded app shortcut profiles");
                    (
                        p.profiles,
                        sanitize_stylus_map(p.global_stylus_buttons, true),
                        sanitize_handwriting_config(p.handwriting),
                    )
                }
                None => {
                    let defaults = default_template_profiles();
                    let btns = default_global_stylus_buttons();
                    let hw = HandwritingConfig::default();
                    let _ = save_to_disk(&store_path, &defaults, &btns, &hw);
                    (defaults, btns, hw)
                }
            }
        } else {
            let defaults = default_template_profiles();
            let btns = default_global_stylus_buttons();
            let hw = HandwritingConfig::default();
            let _ = save_to_disk(&store_path, &defaults, &btns, &hw);
            (defaults, btns, hw)
        };

        Self {
            store_path,
            profiles: RwLock::new(profiles),
            global_stylus_buttons: RwLock::new(global_buttons),
            handwriting: RwLock::new(handwriting),
        }
    }

    pub fn list(&self) -> Vec<AppShortcutProfile> {
        self.profiles.read().clone()
    }

    pub fn global_stylus_buttons(&self) -> HashMap<String, StylusButtonAction> {
        self.global_stylus_buttons.read().clone()
    }

    pub fn handwriting_config(&self) -> HandwritingConfig {
        self.handwriting.read().clone()
    }

    pub fn set_handwriting_config(
        &self,
        config: HandwritingConfig,
    ) -> Result<HandwritingConfig> {
        let clean = sanitize_handwriting_config(config);
        let profiles = self.profiles.read().clone();
        let globals = self.global_stylus_buttons.read().clone();
        *self.handwriting.write() = clean.clone();
        save_to_disk(&self.store_path, &profiles, &globals, &clean)?;
        Ok(clean)
    }

    pub fn set_global_stylus_buttons(
        &self,
        buttons: HashMap<String, StylusButtonAction>,
    ) -> Result<HashMap<String, StylusButtonAction>> {
        let sanitized = sanitize_stylus_map(buttons, true);
        let profiles = self.profiles.read().clone();
        let hw = self.handwriting.read().clone();
        *self.global_stylus_buttons.write() = sanitized.clone();
        save_to_disk(&self.store_path, &profiles, &sanitized, &hw)?;
        Ok(sanitized)
    }

    pub fn resolve_stylus_buttons(
        &self,
        process_name: Option<&str>,
        window_title: Option<&str>,
    ) -> [StylusButtonAction; 7] {
        let globals = self.global_stylus_buttons.read();
        let matched = process_name
            .and_then(|p| self.match_app(p, window_title.unwrap_or("")));

        let resolve_slot = |slot: &str| -> StylusButtonAction {
            let raw = matched
                .as_ref()
                .and_then(|prof| prof.stylus_buttons.get(slot))
                .or_else(|| globals.get(slot));
            match raw {
                Some(StylusButtonAction::GeneralShortcut { shortcut_id }) => {
                    resolve_general_shortcut(shortcut_id)
                }
                Some(StylusButtonAction::AppShortcut { shortcut_id }) => matched
                    .as_ref()
                    .and_then(|prof| prof.shortcuts.iter().find(|s| s.id == *shortcut_id))
                    .map(|s| StylusButtonAction::Shortcut {
                        modifiers: s.modifiers,
                        hid_key_codes: s.hid_key_codes.clone(),
                        hold_mode: s.hold_mode,
                    })
                    .unwrap_or(StylusButtonAction::Disabled),
                Some(other) => other.clone(),
                None => StylusButtonAction::Disabled,
            }
        };

        [
            resolve_slot(STYLUS_BUTTON_SLOTS[0]),
            resolve_slot(STYLUS_BUTTON_SLOTS[1]),
            resolve_slot(STYLUS_BUTTON_SLOTS[2]),
            resolve_slot(STYLUS_BUTTON_SLOTS[3]),
            resolve_slot(STYLUS_BUTTON_SLOTS[4]),
            resolve_slot(STYLUS_BUTTON_SLOTS[5]),
            resolve_slot(STYLUS_BUTTON_SLOTS[6]),
        ]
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
        profile.stylus_buttons = sanitize_stylus_map(profile.stylus_buttons, false);

        let mut list = self.profiles.write();
        if let Some(existing) = list.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            list.push(profile);
        }
        let globals = self.global_stylus_buttons.read().clone();
        let hw = self.handwriting.read().clone();
        save_to_disk(&self.store_path, &list, &globals, &hw)?;
        Ok(list.clone())
    }

    pub fn delete(&self, id: &str) -> Result<Vec<AppShortcutProfile>> {
        let mut list = self.profiles.write();
        list.retain(|p| p.id != id);
        let globals = self.global_stylus_buttons.read().clone();
        let hw = self.handwriting.read().clone();
        save_to_disk(&self.store_path, &list, &globals, &hw)?;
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
        let globals = self.global_stylus_buttons.read().clone();
        let hw = self.handwriting.read().clone();
        save_to_disk(&self.store_path, &list, &globals, &hw)?;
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

fn sanitize_handwriting_config(mut cfg: HandwritingConfig) -> HandwritingConfig {
    cfg.auto_commit_ms = cfg.auto_commit_ms.clamp(350, 2000);
    cfg.recognizer_name = cfg.recognizer_name.trim().to_string();
    cfg
}

fn save_to_disk(
    path: &PathBuf,
    profiles: &[AppShortcutProfile],
    global_stylus_buttons: &HashMap<String, StylusButtonAction>,
    handwriting: &HandwritingConfig,
) -> Result<()> {
    let payload = PersistedProfiles {
        version: 2,
        profiles: profiles.to_vec(),
        global_stylus_buttons: global_stylus_buttons.clone(),
        handwriting: handwriting.clone(),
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

/// Pre-seeded editable application templates containing only app-specific shortcuts
/// (universal keys like Esc/Shift/Copy/Paste/Cut/Save/Undo/Redo are omitted).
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
                key("ps_pen", "Pen", 0, &[hid::P], false),
                key("ps_eraser", "Eraser", 0, &[hid::E], false),
                key("ps_brush", "Brush", 0, &[hid::B], false),
                key("ps_eyedrop", "Eyedrop", MOD_ALT, &[], true),
                key("ps_pan", "Pan", 0, &[hid::SPACE], true),
                key("ps_size_up", "Size +", 0, &[hid::BRACKET_RIGHT], false),
                key("ps_size_down", "Size -", 0, &[hid::BRACKET_LEFT], false),
                key("ps_lasso", "Lasso", 0, &[hid::L], false),
            ],
            stylus_buttons: HashMap::new(),
        },
        AppShortcutProfile {
            id: "tpl_csp".into(),
            name: "Clip Studio Paint".into(),
            process_names: vec!["clipstudiopaint.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("csp_pen", "Pen", 0, &[hid::P], false),
                key("csp_eraser", "Eraser", 0, &[hid::E], false),
                key("csp_brush", "Brush", 0, &[hid::B], false),
                key("csp_eyedrop", "Eyedrop", MOD_ALT, &[], true),
                key("csp_size_up", "Size +", 0, &[hid::BRACKET_RIGHT], false),
                key("csp_size_down", "Size -", 0, &[hid::BRACKET_LEFT], false),
                key("csp_pan", "Pan", 0, &[hid::SPACE], true),
            ],
            stylus_buttons: HashMap::new(),
        },
        AppShortcutProfile {
            id: "tpl_krita".into(),
            name: "Krita".into(),
            process_names: vec!["krita.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("kr_pen", "Pen", 0, &[hid::P], false),
                key("kr_eraser", "Eraser", 0, &[hid::E], false),
                key("kr_brush", "Brush", 0, &[hid::B], false),
                key("kr_fill", "Fill", 0, &[hid::F], false),
                key("kr_eyedrop", "Eyedrop", MOD_CTRL, &[], true),
                key("kr_size_up", "Size +", 0, &[hid::BRACKET_RIGHT], false),
                key("kr_size_down", "Size -", 0, &[hid::BRACKET_LEFT], false),
                key("kr_pan", "Pan", 0, &[hid::SPACE], true),
            ],
            stylus_buttons: HashMap::new(),
        },
        AppShortcutProfile {
            id: "tpl_hsjpro".into(),
            name: "画世界Pro".into(),
            process_names: vec!["hsjpro.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("hsj_brush", "Brush", 0, &[hid::B], false),
                key("hsj_eraser", "Eraser", 0, &[hid::E], false),
                key("hsj_smudge", "Smudge", 0, &[hid::S], false),
                key("hsj_eyedrop", "Eyedrop", 0, &[hid::I], false),
                key("hsj_willow", "Willow", 0, &[hid::Q], false),
                key("hsj_fill", "Fill", 0, &[hid::G], false),
                key("hsj_lasso", "Lasso", 0, &[hid::L], false),
                key("hsj_pan", "Pan", 0, &[hid::SPACE], true),
                key("hsj_size_up", "Size +", 0, &[hid::BRACKET_RIGHT], false),
                key("hsj_size_down", "Size -", 0, &[hid::BRACKET_LEFT], false),
            ],
            stylus_buttons: HashMap::new(),
        },
        AppShortcutProfile {
            id: "tpl_obsidian_excalidraw".into(),
            name: "Obsidian Excalidraw".into(),
            process_names: vec!["obsidian.exe".into()],
            title_contains: None,
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("ob_pen", "Pen", 0, &[hid::P], false),
                key("ob_eraser", "Eraser", 0, &[hid::E], false),
                key("ob_select", "Select", 0, &[hid::V], false),
                key("ob_hand", "Hand", 0, &[hid::H], false),
                key("ob_arrow", "Arrow", 0, &[hid::A], false),
                key("ob_line", "Line", 0, &[hid::L], false),
                key("ob_rect", "Rect", 0, &[hid::R], false),
                key("ob_ellipse", "Ellipse", 0, &[hid::O], false),
                key("ob_text", "Text", 0, &[hid::T], false),
                key("ob_laser", "Laser", 0, &[hid::K], false),
                key("ob_delete", "Delete", 0, &[hid::DELETE], false),
            ],
            stylus_buttons: HashMap::new(),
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
                key("osu_skip", "Skip", 0, &[hid::SPACE], false),
                key("osu_chat", "Chat", 0, &[hid::F8], false),
            ],
            stylus_buttons: HashMap::new(),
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
            enabled: true,
            is_template: true,
            shortcuts: vec![
                key("br_prev", "Prev Tab", MOD_CTRL | MOD_SHIFT, &[hid::TAB], false),
                key("br_next", "Next Tab", MOD_CTRL, &[hid::TAB], false),
                key("br_close", "Close Tab", MOD_CTRL, &[hid::W], false),
                key("br_reload", "Reload", MOD_CTRL, &[hid::R], false),
            ],
            stylus_buttons: HashMap::new(),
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
        let hsj = match_profile_in_slice(&list, "HSJPRO.exe", "画世界Pro");
        assert_eq!(hsj.map(|p| p.id.as_str()), Some("tpl_hsjpro"));
    }

    #[test]
    fn skips_disabled_profile() {
        let mut list = default_template_profiles();
        if let Some(b) = list.iter_mut().find(|p| p.id == "tpl_browser") {
            b.enabled = false;
        }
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
            stylus_buttons: HashMap::new(),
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

    #[test]
    fn app_shortcut_stylus_binding_resolves_to_profile_key() {
        let mut prof = default_template_profiles()
            .into_iter()
            .find(|p| p.id == "tpl_obsidian_excalidraw")
            .unwrap();
        prof.stylus_buttons.insert(
            "double_tap".into(),
            StylusButtonAction::AppShortcut {
                shortcut_id: "ob_hand".into(),
            },
        );
        let target = prof.shortcuts.iter().find(|s| s.id == "ob_hand").unwrap();
        assert_eq!(target.hid_key_codes, vec![hid::H]);
        let sanitized = sanitize_stylus_action(
            StylusButtonAction::AppShortcut {
                shortcut_id: "ob_hand".into(),
            },
            true,
        );
        assert_eq!(
            sanitized,
            StylusButtonAction::AppShortcut {
                shortcut_id: "ob_hand".into(),
            }
        );
    }

    #[test]
    fn default_global_buttons_are_all_disabled_and_general_shortcut_resolves() {
        let globals = default_global_stylus_buttons();
        assert_eq!(globals.len(), STYLUS_BUTTON_SLOTS.len());
        assert!(globals.values().all(|v| *v == StylusButtonAction::Disabled));

        let resolved = resolve_general_shortcut("undo");
        assert_eq!(
            resolved,
            StylusButtonAction::Shortcut {
                modifiers: MOD_CTRL,
                hid_key_codes: vec![hid::Z],
                hold_mode: false,
            }
        );
    }
}
