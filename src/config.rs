use crate::model::{PersistedConfig, WindowPreset};
use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

pub fn builtin_presets() -> Vec<WindowPreset> {
    vec![
        WindowPreset {
            id: "phone".to_string(),
            name: "Phone Portrait".to_string(),
            width: 540,
            height: 960,
            dpi: 220,
            builtin: true,
        },
        WindowPreset {
            id: "compact".to_string(),
            name: "Compact Window".to_string(),
            width: 900,
            height: 700,
            dpi: 200,
            builtin: true,
        },
        WindowPreset {
            id: "desktop_hd".to_string(),
            name: "Desktop HD".to_string(),
            width: 1280,
            height: 720,
            dpi: 180,
            builtin: true,
        },
        WindowPreset {
            id: "tablet".to_string(),
            name: "Tablet Landscape".to_string(),
            width: 1600,
            height: 1000,
            dpi: 200,
            builtin: true,
        },
        WindowPreset {
            id: "desktop_fhd".to_string(),
            name: "Desktop FHD".to_string(),
            width: 1920,
            height: 1080,
            dpi: 200,
            builtin: true,
        },
    ]
}

pub fn all_presets(cfg: &PersistedConfig) -> Vec<WindowPreset> {
    let mut presets = builtin_presets();
    presets.extend(cfg.custom_presets.iter().cloned());
    presets
}

pub fn active_preset(cfg: &PersistedConfig) -> WindowPreset {
    let presets = all_presets(cfg);
    presets
        .iter()
        .find(|p| p.id == cfg.default_preset_id)
        .cloned()
        .unwrap_or_else(|| presets[1].clone())
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("android-desk")
        .join("config.json")
}

pub fn load_config() -> PersistedConfig {
    let path = config_path();
    let Ok(bytes) = fs::read(&path) else {
        return PersistedConfig::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_config(cfg: &PersistedConfig) -> Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(cfg)?;
    fs::write(&tmp, data).with_context(|| format!("failed to write {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("failed to replace {}", path.display()))?;
    Ok(())
}
