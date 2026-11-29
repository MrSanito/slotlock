use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_VERSION: u32 = 1;
pub const MAX_COOLDOWN_MINUTES: u32 = 60;
pub const DEFAULT_SLOT_RELEASE_GRACE_MS: u64 = 2000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    pub version: u32,
    pub session: SessionConfig,
    pub always_allowed: Vec<String>,
    pub free_apps: Vec<String>,
    pub profiles: Vec<Profile>,
    pub enforcement: EnforcementConfig,
    pub hotkeys: HotkeysConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionConfig {
    pub cooldown_minutes: u32,
    pub active_profile: String,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_true")]
    pub prompt_picker_on_start: bool,
    #[serde(default = "default_flow_minutes")]
    pub flow_minutes: u32,
    #[serde(default = "default_break_minutes")]
    pub break_minutes: u32,
}

fn default_true() -> bool {
    true
}

fn default_flow_minutes() -> u32 {
    25
}

fn default_break_minutes() -> u32 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub slots: Vec<Slot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Slot {
    pub name: String,
    pub apps: Vec<String>,
    pub max_windows: u32,
    #[serde(default)]
    pub max_tabs: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnforcementConfig {
    pub grace_ms: u64,
    pub hard_kill: bool,
    pub toast: bool,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HotkeysConfig {
    pub toggle_session: String,
    pub next_profile: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            session: SessionConfig {
                cooldown_minutes: 0,
                active_profile: "focus".to_string(),
                autostart: false,
                prompt_picker_on_start: true,
                flow_minutes: 25,
                break_minutes: 5,
            },
            always_allowed: vec![
                "explorer.exe".to_string(),
                "taskmgr.exe".to_string(),
                "SystemSettings.exe".to_string(),
                "slotlock.exe".to_string(),
                "slotlock-ui.exe".to_string(),
                "Docker Desktop.exe".to_string(),
            ],
            free_apps: vec!["Spotify.exe".to_string(), "CalculatorApp.exe".to_string()],
            profiles: vec![
                Profile {
                    id: "focus".to_string(),
                    name: "Focus".to_string(),
                    slots: vec![
                        Slot {
                            name: "Editor".to_string(),
                            apps: vec!["Code.exe".to_string(), "Antigravity IDE.exe".to_string()],
                            max_windows: 1,
                            max_tabs: None,
                        },
                        Slot {
                            name: "Terminal or Browser".to_string(),
                            apps: vec!["WindowsTerminal.exe".to_string(), "brave.exe".to_string()],
                            max_windows: 1,
                            max_tabs: Some(3),
                        },
                    ],
                },
                Profile {
                    id: "research".to_string(),
                    name: "Research".to_string(),
                    slots: vec![
                        Slot {
                            name: "Editor".to_string(),
                            apps: vec!["Code.exe".to_string(), "Antigravity IDE.exe".to_string()],
                            max_windows: 1,
                            max_tabs: None,
                        },
                        Slot {
                            name: "Browser".to_string(),
                            apps: vec!["brave.exe".to_string()],
                            max_windows: 1,
                            max_tabs: Some(3),
                        },
                    ],
                },
                Profile {
                    id: "coding".to_string(),
                    name: "Coding".to_string(),
                    slots: vec![
                        Slot {
                            name: "Editor".to_string(),
                            apps: vec!["Code.exe".to_string(), "Antigravity IDE.exe".to_string()],
                            max_windows: 1,
                            max_tabs: None,
                        },
                        Slot {
                            name: "Terminal".to_string(),
                            apps: vec!["WindowsTerminal.exe".to_string()],
                            max_windows: 1,
                            max_tabs: None,
                        },
                    ],
                },
            ],
            enforcement: EnforcementConfig {
                grace_ms: 3000,
                hard_kill: true,
                toast: true,
                dry_run: false,
            },
            hotkeys: HotkeysConfig {
                toggle_session: "Ctrl+Alt+F".to_string(),
                next_profile: "Ctrl+Alt+P".to_string(),
            },
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != CONFIG_VERSION {
            return Err(format!(
                "unsupported config version {} (expected {})",
                self.version, CONFIG_VERSION
            ));
        }
        if self.session.cooldown_minutes > MAX_COOLDOWN_MINUTES {
            return Err(format!(
                "cooldown_minutes {} exceeds maximum {}",
                self.session.cooldown_minutes, MAX_COOLDOWN_MINUTES
            ));
        }
        if self.enforcement.grace_ms > 60_000 {
            return Err(format!(
                "grace_ms {} exceeds maximum 60000 ms",
                self.enforcement.grace_ms
            ));
        }
        if self.profiles.is_empty() {
            return Err("at least one profile must be configured".to_string());
        }

        validate_exe_list("always_allowed", &self.always_allowed)?;
        validate_exe_list("free_apps", &self.free_apps)?;

        let mut profile_ids = HashSet::new();
        let mut active_found = false;

        for profile in &self.profiles {
            let pid = profile.id.trim().to_ascii_lowercase();
            if pid.is_empty() {
                return Err("profile id cannot be empty".to_string());
            }
            if profile.name.trim().is_empty() {
                return Err(format!("profile '{}' name cannot be empty", profile.id));
            }
            if !profile_ids.insert(pid) {
                return Err(format!("duplicate profile id '{}'", profile.id));
            }
            if profile.id == self.session.active_profile {
                active_found = true;
            }

            let mut seen_apps = HashSet::new();
            for slot in &profile.slots {
                if slot.name.trim().is_empty() {
                    return Err(format!("slot name cannot be empty in profile '{}'", profile.id));
                }
                if slot.max_windows < 1 {
                    return Err(format!(
                        "slot '{}' in profile '{}' must have max_windows >= 1",
                        slot.name, profile.id
                    ));
                }
                if slot.apps.is_empty() {
                    return Err(format!(
                        "slot '{}' in profile '{}' must list at least one app",
                        slot.name, profile.id
                    ));
                }
                for app in &slot.apps {
                    let norm = normalize_exe_name(app);
                    if norm.is_empty() {
                        return Err(format!(
                            "empty app name in slot '{}' of profile '{}'",
                            slot.name, profile.id
                        ));
                    }
                    if !seen_apps.insert(norm.clone()) {
                        return Err(format!(
                            "app '{}' appears in multiple slots of profile '{}'",
                            app, profile.id
                        ));
                    }
                }
            }
        }

        if !active_found {
            return Err(format!(
                "active_profile '{}' does not match any configured profile",
                self.session.active_profile
            ));
        }

        Ok(())
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.id == self.session.active_profile)
            .or_else(|| self.profiles.first())
    }
}

fn validate_exe_list(field: &str, list: &[String]) -> Result<(), String> {
    for entry in list {
        if normalize_exe_name(entry).is_empty() {
            return Err(format!("{} contains an empty executable name", field));
        }
    }
    Ok(())
}

/// Normalizes an executable path or filename to a lowercase executable basename.
pub fn normalize_exe_name(name_or_path: &str) -> String {
    let trimmed = name_or_path.trim();
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    base.to_ascii_lowercase()
}

pub fn data_dir() -> Result<PathBuf, String> {
    if let Some(base) = BaseDirs::new() {
        return Ok(base.config_dir().join("SlotLock"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Ok(PathBuf::from(appdata).join("SlotLock"));
    }
    Err("unable to locate %APPDATA% directory".to_string())
}

pub fn config_path(dir: &Path) -> PathBuf {
    dir.join("config.json")
}

pub fn load_existing(dir: &Path) -> Result<(Config, bool), String> {
    let path = config_path(dir);
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
    let clean = raw.trim_start_matches('\u{feff}');
    let had_bom = clean.len() != raw.len();
    let cfg: Config = serde_json::from_str(clean)
        .map_err(|e| format!("failed to parse {}: {}", path.display(), e))?;
    cfg.validate()?;
    Ok((cfg, had_bom))
}

pub fn load_or_init(dir: &Path) -> Result<(Config, bool), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("failed to create data directory {}: {}", dir.display(), e))?;
    let path = config_path(dir);
    if !path.exists() {
        let cfg = Config::default();
        save_atomic(dir, &cfg)?;
        return Ok((cfg, true));
    }
    match load_existing(dir) {
        Ok((cfg, had_bom)) => {
            if had_bom {
                let _ = save_atomic(dir, &cfg);
            }
            Ok((cfg, false))
        }
        Err(_) => {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let backup = dir.join(format!("config.json.broken-{}.bak", ts));
            let _ = fs::copy(&path, backup);
            let cfg = Config::default();
            save_atomic(dir, &cfg)?;
            Ok((cfg, true))
        }
    }
}

pub fn save_atomic(dir: &Path, cfg: &Config) -> Result<(), String> {
    cfg.validate()?;
    fs::create_dir_all(dir)
        .map_err(|e| format!("failed to create {}: {}", dir.display(), e))?;
    let path = config_path(dir);
    let tmp = dir.join("config.json.tmp");
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("failed to serialize config: {}", e))?;
    fs::write(&tmp, format!("{}\n", json))
        .map_err(|e| format!("failed to write {}: {}", tmp.display(), e))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path)
        .map_err(|e| format!("failed to replace {}: {}", path.display(), e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("slotlock_cfg_test_{}_{}", label, nanos))
    }

    #[test]
    fn parses_prd_sample_config() {
        let sample = r#"{
          "version": 1,
          "session": { "cooldown_minutes": 10, "active_profile": "focus" },
          "always_allowed": ["explorer.exe", "taskmgr.exe", "SystemSettings.exe", "slotlock.exe", "slotlock-ui.exe"],
          "free_apps": ["Spotify.exe", "CalculatorApp.exe"],
          "profiles": [
            {
              "id": "focus",
              "name": "Focus",
              "slots": [
                { "name": "Editor", "apps": ["Code.exe", "antigravity.exe"], "max_windows": 1 },
                { "name": "Terminal or Browser", "apps": ["WindowsTerminal.exe", "brave.exe"], "max_windows": 1, "max_tabs": 3 }
              ]
            }
          ],
          "enforcement": { "grace_ms": 3000, "hard_kill": false, "toast": true, "dry_run": false },
          "hotkeys": { "toggle_session": "Ctrl+Alt+F", "next_profile": "Ctrl+Alt+P" }
        }"#;
        let cfg: Config = serde_json::from_str(sample).expect("sample should parse");
        cfg.validate().expect("sample should validate");
        assert_eq!(cfg.profiles[0].slots[1].max_tabs, Some(3));
        assert!(!cfg.session.autostart);
    }

    #[test]
    fn rejects_duplicate_app_across_slots() {
        let mut cfg = Config::default();
        cfg.profiles[0].slots[1].apps.push("code.exe".to_string());
        let err = cfg.validate().unwrap_err();
        assert!(err.contains("multiple slots"));
    }

    #[test]
    fn rejects_invalid_cooldown_and_zero_windows() {
        let mut cfg = Config::default();
        cfg.session.cooldown_minutes = 61;
        assert!(cfg.validate().is_err());

        let mut cfg2 = Config::default();
        cfg2.profiles[0].slots[0].max_windows = 0;
        assert!(cfg2.validate().is_err());
    }

    #[test]
    fn rejects_missing_active_profile() {
        let mut cfg = Config::default();
        cfg.session.active_profile = "nonexistent".to_string();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn load_or_init_roundtrips_cleanly() {
        let dir = unique_temp_dir("roundtrip");
        let (cfg, created) = load_or_init(&dir).expect("should init default");
        assert!(created);
        assert_eq!(cfg, Config::default());

        let (cfg2, created2) = load_or_init(&dir).expect("should reload");
        assert!(!created2);
        assert_eq!(cfg, cfg2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalizes_paths_and_case() {
        assert_eq!(
            normalize_exe_name(r"C:\Users\vishal\AppData\Local\Programs\Antigravity IDE\Antigravity IDE.exe"),
            "antigravity ide.exe"
        );
        assert_eq!(normalize_exe_name("Explorer.EXE"), "explorer.exe");
    }

    #[test]
    fn strips_utf8_bom_when_loading_config() {
        let dir = unique_temp_dir("bom");
        fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.session.flow_minutes = 40;
        let json = serde_json::to_string_pretty(&cfg).unwrap();
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(json.as_bytes());
        fs::write(config_path(&dir), bytes).unwrap();

        let (loaded, recovered) = load_or_init(&dir).expect("BOM config should load");
        assert!(!recovered);
        assert_eq!(loaded.session.flow_minutes, 40);

        let rewritten = fs::read(config_path(&dir)).unwrap();
        assert!(!rewritten.starts_with(&[0xEF, 0xBB, 0xBF]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovers_corrupted_config_instead_of_failing() {
        let dir = unique_temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(config_path(&dir), "{ not valid json").unwrap();

        let (loaded, recovered) = load_or_init(&dir).expect("corrupt config should recover");
        assert!(recovered);
        assert_eq!(loaded, Config::default());
        assert!(fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains(".broken-")));
        let _ = fs::remove_dir_all(&dir);
    }
}
