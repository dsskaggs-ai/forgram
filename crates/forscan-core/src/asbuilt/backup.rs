//! Mandatory automatic As-Built backup manager.
//!
//! Before ANY ECU write (`0x2E`), Forgram saves a timestamped `.abt` + `.json`
//! snapshot under `~/.local/share/forgram/backups/<VIN>/` so every single change
//! is 100% reversible with one click.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::asbuilt::abt::{parse_abt, write_abt};
use crate::asbuilt::AsBuiltModuleData;
use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRecord {
    pub vin: String,
    pub vehicle_label: String,
    pub module_acronym: String,
    pub module_id: u16,
    pub timestamp: DateTime<Utc>,
    pub reason: String,
    pub abt_path: PathBuf,
}

/// Root backup directory (`~/.local/share/forgram/backups`).
pub fn backup_root_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("forgram")
        .join("backups")
}

/// Save a timestamped `.abt` + `.json` metadata backup for a module.
pub fn save_module_backup(
    vin: &str,
    vehicle_label: &str,
    data: &AsBuiltModuleData,
    reason: &str,
) -> Result<BackupRecord> {
    let safe_vin: String = vin
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let vin_dir = backup_root_dir().join(if safe_vin.is_empty() {
        "UNKNOWN_VIN"
    } else {
        &safe_vin
    });
    fs::create_dir_all(&vin_dir)?;

    let now = Utc::now();
    let stamp = now.format("%Y%m%d_%H%M%S");
    let safe_mod: String = data
        .module_acronym
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let base_name = format!("{safe_mod}_{:03X}_{stamp}", data.module_id);

    let abt_path = vin_dir.join(format!("{base_name}.abt"));
    let meta_path = vin_dir.join(format!("{base_name}.json"));

    let abt_text = write_abt(data);
    fs::write(&abt_path, abt_text)?;

    let record = BackupRecord {
        vin: vin.to_string(),
        vehicle_label: vehicle_label.to_string(),
        module_acronym: data.module_acronym.clone(),
        module_id: data.module_id,
        timestamp: now,
        reason: reason.to_string(),
        abt_path: abt_path.clone(),
    };

    fs::write(&meta_path, serde_json::to_string_pretty(&record)?)?;
    Ok(record)
}

/// List all saved backups for a VIN (newest first), or across all VINs if `vin` is `None`.
pub fn list_backups(vin: Option<&str>) -> Vec<BackupRecord> {
    let root = backup_root_dir();
    let mut records = Vec::new();

    let dirs_to_scan: Vec<PathBuf> = match vin {
        Some(v) => {
            let safe: String = v.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            vec![root.join(safe)]
        }
        None => fs::read_dir(&root)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| p.is_dir())
            .collect(),
    };

    for dir in dirs_to_scan {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("json") {
                    if let Ok(text) = fs::read_to_string(&path) {
                        if let Ok(rec) = serde_json::from_str::<BackupRecord>(&text) {
                            records.push(rec);
                        }
                    }
                }
            }
        }
    }

    records.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    records
}

/// Load a previously saved `.abt` backup file.
pub fn load_backup_abt(path: &Path, module_acronym: &str) -> Result<AsBuiltModuleData> {
    let text = fs::read_to_string(path)?;
    parse_abt(&text, module_acronym)
}
