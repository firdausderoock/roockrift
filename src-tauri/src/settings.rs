//! Validate and atomically persist preferences and profiles in the app config directory.
//! Input paths, recent files and document contents are never stored.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rift_core::matching::{Profile, PROFILE_VERSION};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::fsutil::write_atomic;
use crate::jobs::CmdError;

pub const SETTINGS_VERSION: u32 = 1;
const FILE: &str = "preferences.json";
const MAX_PROFILES: usize = 200;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub const COMMAND_IDS: &[&str] = &[
    "search",
    "export",
    "settings",
    "nextChange",
    "previousChange",
    "about",
    "palette",
];
/// Copy, paste, quit and other standard keys no command may take. Mirrors RESERVED in src/lib/commands.ts.
const RESERVED: &[&str] = &[
    "Mod+C",
    "Mod+V",
    "Mod+X",
    "Mod+A",
    "Mod+Z",
    "Mod+Shift+Z",
    "Mod+Q",
    "Mod+W",
    "Mod+H",
    "Mod+Alt+H",
    "Mod+M",
    "Mod+Ctrl+F",
    "Escape",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusColors {
    pub added: String,
    pub removed: String,
    pub modified: String,
    pub unresolved: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Appearance {
    pub theme: String,
    #[serde(default)]
    pub high_contrast: bool,
    pub accent: String,
    pub density: String,
    pub font: String,
    pub font_size_px: u32,
    pub inspector: String,
    pub split_percent: u32,
    #[serde(default = "default_status_colors")]
    pub status_colors: StatusColors,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub version: u32,
    pub appearance: Appearance,
    pub shortcuts: BTreeMap<String, String>,
}

fn default_status_colors() -> StatusColors {
    StatusColors {
        added: "#137239".into(),
        removed: "#B91C1C".into(),
        modified: "#A34A07".into(),
        unresolved: "#7C3AED".into(),
    }
}

impl Default for Settings {
    fn default() -> Self {
        let shortcuts = [
            ("nextChange", "F8"),
            ("previousChange", "Shift+F8"),
            ("search", "Mod+F"),
            ("export", "Mod+Shift+E"),
            ("settings", "Mod+,"),
            ("about", "Mod+Shift+A"),
            ("palette", "Mod+K"),
        ];
        Settings {
            version: SETTINGS_VERSION,
            appearance: Appearance {
                theme: "system".into(),
                high_contrast: false,
                accent: "#0F766E".into(),
                density: "compact".into(),
                font: "system-ui".into(),
                font_size_px: 13,
                inspector: "right".into(),
                split_percent: 50,
                status_colors: default_status_colors(),
            },
            shortcuts: shortcuts
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }
}

fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn one_of(field: &str, v: &str, allowed: &[&str], errs: &mut Vec<String>) {
    if !allowed.contains(&v) {
        errs.push(format!("{field} must be one of {}", allowed.join(", ")));
    }
}

/// Canonical shortcut text, or None when invalid. Mirrors src/lib/commands.ts.
pub fn normalize_shortcut(s: &str) -> Option<String> {
    let mut parts: Vec<&str> = s
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if s.ends_with("++") || s == "+" {
        parts.push("+");
    }
    let key = parts.pop()?;
    let order = ["Mod", "Ctrl", "Alt", "Shift"];
    let mut mods = Vec::new();
    for p in parts {
        let m = order.iter().find(|m| {
            m.eq_ignore_ascii_case(p)
                || (**m == "Mod"
                    && ["cmd", "command", "meta"]
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(p)))
        })?;
        if mods.contains(m) {
            return None;
        }
        mods.push(*m);
    }
    let fkey = key.len() >= 2
        && key.starts_with('F')
        && key[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n));
    let named = [
        "Enter",
        "Escape",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
    ]
    .contains(&key);
    let single = key.chars().count() == 1
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ",./;[]-=`'".contains(c));
    if !(fkey || named || single) || (mods.is_empty() && !fkey && key != "Escape") {
        return None;
    }
    let mut out: Vec<String> = order
        .iter()
        .filter(|m| mods.contains(m))
        .map(|m| m.to_string())
        .collect();
    out.push(if single {
        key.to_ascii_uppercase()
    } else {
        key.to_string()
    });
    Some(out.join("+"))
}

impl Settings {
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut e = Vec::new();
        if self.version != SETTINGS_VERSION {
            e.push(format!(
                "Unsupported settings version {} (expected {SETTINGS_VERSION})",
                self.version
            ));
            return Err(e);
        }
        let a = &self.appearance;
        one_of("theme", &a.theme, &["system", "light", "dark"], &mut e);
        one_of("density", &a.density, &["compact", "comfortable"], &mut e);
        one_of("font", &a.font, &["system-ui", "serif", "mono"], &mut e);
        one_of("inspector", &a.inspector, &["right", "bottom"], &mut e);
        if !(11..=20).contains(&a.font_size_px) {
            e.push("fontSizePx must be 11–20".into());
        }
        if !(20..=80).contains(&a.split_percent) {
            e.push("splitPercent must be 20–80".into());
        }
        let c = &a.status_colors;
        for (name, v) in [
            ("accent", &a.accent),
            ("added", &c.added),
            ("removed", &c.removed),
            ("modified", &c.modified),
            ("unresolved", &c.unresolved),
        ] {
            if !is_hex(v) {
                e.push(format!("{name} must be a #RRGGBB color"));
            }
        }
        let mut seen = BTreeMap::new();
        for (id, sc) in &self.shortcuts {
            if !COMMAND_IDS.contains(&id.as_str()) {
                e.push(format!("Unknown command \"{id}\""));
                continue;
            }
            match normalize_shortcut(sc) {
                None => e.push(format!("{id}: \"{sc}\" is not a valid shortcut")),
                Some(n) if RESERVED.contains(&n.as_str()) => {
                    e.push(format!("{n} is reserved for a standard macOS action"))
                }
                Some(n) => {
                    if let Some(prev) = seen.insert(n.clone(), id.clone()) {
                        e.push(format!("{n} is assigned to both {prev} and {id}"));
                    }
                }
            }
        }
        if e.is_empty() {
            Ok(())
        } else {
            Err(e)
        }
    }
}

pub fn validate_profile(p: &Profile) -> Result<(), String> {
    if p.version != PROFILE_VERSION {
        return Err(format!(
            "Unsupported profile version {} (expected {PROFILE_VERSION}).",
            p.version
        ));
    }
    let name = p.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("Profile name must be 1–100 characters.".into());
    }
    if p.key.is_empty() {
        return Err(format!("Profile \"{name}\" has no key columns."));
    }
    let rows = |l: &rift_core::SheetLocator| [Some(l.header_row), l.after_header_row];
    if p.sheets
        .iter()
        .flat_map(rows)
        .flatten()
        .any(|r| !(1..=1_000_000).contains(&r))
    {
        return Err("Header rows must be between 1 and 1,000,000.".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    version: u32,
    settings: serde_json::Value,
    #[serde(default)]
    profiles: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub warnings: Vec<String>,
}

/// Load from `path`. Corrupt or unsupported files fall back to safe defaults with a warning;
/// the bad file is kept beside it as `.corrupt` for inspection.
pub fn load_from(path: &Path) -> Preferences {
    let mut warnings = Vec::new();
    let mut prefs = Preferences {
        settings: Settings::default(),
        profiles: vec![],
        warnings: vec![],
    };
    let text = match std::fs::metadata(path) {
        Err(_) => return prefs,
        Ok(m) if m.len() > MAX_FILE_BYTES => Err("Preferences file is too large.".to_string()),
        Ok(_) => std::fs::read_to_string(path)
            .map_err(|e| format!("Could not read preferences ({}).", e.kind())),
    };
    let parsed = text.and_then(|t| {
        serde_json::from_str::<Stored>(&t).map_err(|_| "Preferences file is corrupted.".to_string())
    });
    match parsed {
        Ok(stored) if stored.version != SETTINGS_VERSION => warnings.push(format!(
            "Preferences version {} is not supported; defaults restored.",
            stored.version
        )),
        Ok(stored) => {
            match serde_json::from_value::<Settings>(stored.settings) {
                Ok(s) => match s.validate() {
                    Ok(()) => prefs.settings = s,
                    Err(errs) => warnings.push(format!(
                        "Invalid settings reset to defaults: {}.",
                        errs.join("; ")
                    )),
                },
                Err(_) => {
                    warnings.push("Settings were unreadable and were reset to defaults.".into())
                }
            }
            for v in stored.profiles.into_iter().take(MAX_PROFILES) {
                match serde_json::from_value::<Profile>(v)
                    .map_err(|e| e.to_string())
                    .and_then(|p| validate_profile(&p).map(|_| p))
                {
                    Ok(p) => prefs.profiles.push(p),
                    Err(m) => warnings.push(format!("Skipped a saved profile: {m}")),
                }
            }
        }
        Err(m) => {
            warnings.push(format!("{m} Defaults restored."));
            let _ = std::fs::rename(path, path.with_extension("json.corrupt"));
        }
    }
    prefs.warnings = warnings;
    prefs
}

pub fn save_to(path: &Path, settings: &Settings, profiles: &[Profile]) -> Result<(), CmdError> {
    settings
        .validate()
        .map_err(|e| CmdError::new("settings", e.join("; ")))?;
    if profiles.len() > MAX_PROFILES {
        return Err(CmdError::new(
            "settings",
            format!("At most {MAX_PROFILES} profiles can be saved."),
        ));
    }
    for p in profiles {
        validate_profile(p).map_err(|m| CmdError::new("profile", m))?;
    }
    let stored = serde_json::json!({ "version": SETTINGS_VERSION, "settings": settings, "profiles": profiles });
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| {
            CmdError::new(
                "io",
                format!("Could not create the settings folder ({}).", e.kind()),
            )
        })?;
    }
    let body = serde_json::to_string_pretty(&stored).unwrap_or_default();
    write_atomic(path, body.as_bytes())
        .map_err(|e| CmdError::new("io", format!("Could not save settings ({}).", e.kind())))
}

fn prefs_path(app: &AppHandle) -> Result<PathBuf, CmdError> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|_| CmdError::new("io", "No settings folder is available."))?
        .join(FILE))
}

pub fn load_settings(app: &AppHandle) -> Settings {
    prefs_path(app)
        .map(|p| load_from(&p).settings)
        .unwrap_or_default()
}

#[tauri::command]
pub async fn load_preferences(app: AppHandle) -> Result<Preferences, CmdError> {
    Ok(load_from(&prefs_path(&app)?))
}

#[tauri::command]
pub async fn save_preferences(
    app: AppHandle,
    settings: Settings,
    profiles: Vec<Profile>,
) -> Result<(), CmdError> {
    save_to(&prefs_path(&app)?, &settings, &profiles)?;
    crate::platform::refresh_menu(&app, &settings);
    Ok(())
}

#[tauri::command]
pub async fn import_profile(app: AppHandle) -> Result<Option<Profile>, CmdError> {
    let Some(fp) = app
        .dialog()
        .file()
        .set_title("Import RIFT profile")
        .add_filter("RIFT profile", &["json"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|_| CmdError::new("request", "Unsupported file location."))?;
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 1024 * 1024 {
        return Err(CmdError::new(
            "profile",
            "Profile files must be under 1 MiB.",
        ));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| CmdError::new("io", format!("Could not read the profile ({}).", e.kind())))?;
    parse_profile(&text).map(Some)
}

pub fn parse_profile(text: &str) -> Result<Profile, CmdError> {
    let v: serde_json::Value = serde_json::from_str(text)
        .map_err(|_| CmdError::new("profile", "This is not a valid JSON profile."))?;
    match v.get("version").and_then(|x| x.as_u64()) {
        Some(n) if n == PROFILE_VERSION as u64 => {}
        Some(n) => return Err(CmdError::new("profile", format!("Unsupported profile version {n}. This version of RIFT reads version {PROFILE_VERSION}."))),
        None => return Err(CmdError::new("profile", "The profile has no version field.")),
    }
    let p: Profile = serde_json::from_value(v)
        .map_err(|e| CmdError::new("profile", format!("Invalid profile: {e}")))?;
    validate_profile(&p).map_err(|m| CmdError::new("profile", m))?;
    Ok(p)
}

#[tauri::command]
pub async fn export_profile(app: AppHandle, profile: Profile) -> Result<Option<String>, CmdError> {
    validate_profile(&profile).map_err(|m| CmdError::new("profile", m))?;
    let safe: String = profile
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let Some(fp) = app
        .dialog()
        .file()
        .set_title("Export RIFT profile")
        .set_file_name(format!("{}.json", safe.trim()))
        .add_filter("RIFT profile", &["json"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|_| CmdError::new("request", "Unsupported file location."))?;
    write_atomic(&path, profile.to_json().as_bytes())
        .map_err(|e| CmdError::new("io", format!("Could not save the profile ({}).", e.kind())))?;
    Ok(path.file_name().map(|n| n.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rift-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join(FILE)
    }

    #[test]
    fn defaults_match_the_ui_and_the_brief_example_loads() {
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/");
        let read = |f: &str| std::fs::read_to_string(format!("{fixtures}{f}")).unwrap();
        // Same file is checked against DEFAULT_SETTINGS in tests/ui/preferences.test.ts.
        let ui: Settings = serde_json::from_str(&read("settings-defaults.json")).unwrap();
        assert_eq!(ui, Settings::default());
        let brief: Settings = serde_json::from_str(&read("example/settings.json")).unwrap();
        brief.validate().unwrap();
    }

    #[test]
    fn defaults_are_valid_and_round_trip_across_restart() {
        let p = tmp("rt");
        let mut s = Settings::default();
        s.validate().unwrap();
        s.appearance.theme = "dark".into();
        s.appearance.split_percent = 35;
        s.shortcuts.insert("nextChange".into(), "Mod+J".into());
        let prof = rift_core::example::profile();
        save_to(&p, &s, std::slice::from_ref(&prof)).unwrap();
        let back = load_from(&p);
        assert!(back.warnings.is_empty(), "{:?}", back.warnings);
        assert_eq!(back.settings, s);
        assert_eq!(back.profiles, vec![prof]);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            !text.contains("/Users/") && !text.contains("before.csv"),
            "no paths or documents stored"
        );
    }

    #[test]
    fn rejects_bad_values_and_conflicts() {
        let mut s = Settings::default();
        s.appearance.accent = "red; background:url(x)".into();
        s.appearance.font_size_px = 99;
        s.shortcuts.insert("search".into(), "F8".into());
        let errs = s.validate().unwrap_err().join("\n");
        assert!(errs.contains("accent"));
        assert!(errs.contains("fontSizePx"));
        assert!(errs.contains("assigned to both"));
        let mut s = Settings::default();
        s.shortcuts.insert("search".into(), "F".into());
        assert!(s.validate().unwrap_err()[0].contains("not a valid shortcut"));
        for taken in ["Cmd+C", "Mod+Q", "Escape"] {
            let mut s = Settings::default();
            s.shortcuts.insert("search".into(), taken.into());
            assert!(s.validate().unwrap_err()[0].contains("reserved"), "{taken}");
        }
    }

    #[test]
    fn corrupted_and_unsupported_files_fall_back_to_defaults() {
        let p = tmp("bad");
        std::fs::write(&p, "{not json").unwrap();
        let r = load_from(&p);
        assert_eq!(r.settings, Settings::default());
        assert!(r.warnings[0].contains("corrupted"));
        assert!(p.with_extension("json.corrupt").exists());
        std::fs::write(&p, r#"{"version":9,"settings":{},"profiles":[]}"#).unwrap();
        let r = load_from(&p);
        assert!(r.warnings[0].contains("version 9"));
        std::fs::write(&p, r#"{"version":1,"settings":{"version":1,"appearance":{},"shortcuts":{}},"profiles":[{"version":2}]}"#).unwrap();
        let r = load_from(&p);
        assert_eq!(r.settings, Settings::default());
        assert_eq!(r.warnings.len(), 2);
    }

    #[test]
    fn profile_import_validation() {
        assert!(parse_profile(rift_core::example::PROFILE_JSON).is_ok());
        let e = parse_profile(
            &rift_core::example::PROFILE_JSON.replace("\"version\": 1", "\"version\": 7"),
        )
        .unwrap_err();
        assert!(
            e.message.contains("Unsupported profile version 7"),
            "{}",
            e.message
        );
        assert!(
            parse_profile(r#"{"version":1,"name":"x","key":[],"columnMap":{},"ignore":[]}"#)
                .is_err()
        );
        assert!(
            parse_profile(r#"{"version":1,"name":"x","key":["A"],"script":"rm -rf"}"#).is_err(),
            "unknown fields rejected"
        );
        let located = |row: u32| {
            parse_profile(&format!(
                r#"{{"version":1,"name":"x","key":["A"],"sheets":[{{"sheet":"Data","headerRow":{row}}}]}}"#
            ))
        };
        assert_eq!(located(6).unwrap().sheets[0].header_row, 6);
        assert!(located(0).is_err());
    }

    #[test]
    fn shortcut_normalization_matches_ui() {
        assert_eq!(
            normalize_shortcut("cmd+shift+e").as_deref(),
            Some("Mod+Shift+E")
        );
        assert_eq!(normalize_shortcut("Mod+,").as_deref(), Some("Mod+,"));
        assert_eq!(normalize_shortcut("Shift+F8").as_deref(), Some("Shift+F8"));
        assert_eq!(normalize_shortcut("A"), None);
        assert_eq!(normalize_shortcut("Mod+Mod+A"), None);
    }
}
