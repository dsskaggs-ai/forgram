//! Ford vehicle platform models, VIN decoder, module registry, Plain-English mods, and PIDs.

pub mod mods;
pub mod modules;
pub mod pids;

use serde::{Deserialize, Serialize};
use std::fmt;

/// Supported modern Ford vehicle platforms targeted by Forgram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VehiclePlatform {
    Bronco2022Plus,
    Expedition2026,
    F150_2022Plus,
    F250_2022Plus,
    F450_2022Plus,
    GenericFord,
}

impl VehiclePlatform {
    pub const ALL_PRESETS: [VehiclePlatform; 5] = [
        VehiclePlatform::Bronco2022Plus,
        VehiclePlatform::Expedition2026,
        VehiclePlatform::F150_2022Plus,
        VehiclePlatform::F250_2022Plus,
        VehiclePlatform::F450_2022Plus,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            VehiclePlatform::Bronco2022Plus => "2022+ Ford Bronco (U725)",
            VehiclePlatform::Expedition2026 => "2026 Ford Expedition (U553 Refresh / FNV3)",
            VehiclePlatform::F150_2022Plus => "2022+ Ford F-150 (P702)",
            VehiclePlatform::F250_2022Plus => "2022+ Ford F-250 Super Duty (P708)",
            VehiclePlatform::F450_2022Plus => "2022+ Ford F-450 Super Duty (P708)",
            VehiclePlatform::GenericFord => "Generic Modern Ford (FNV2/FNV3)",
        }
    }

    pub fn architecture_label(self) -> &'static str {
        match self {
            VehiclePlatform::Bronco2022Plus => "FNV2 (HS-CAN1 + HS-CAN2 + MS-CAN via GWM)",
            VehiclePlatform::Expedition2026 => "FNV3 / Hybrid CAN-FD + HS-CAN Gateway",
            VehiclePlatform::F150_2022Plus => "FNV2 (HS-CAN1 + HS-CAN2 + MS-CAN via GWM)",
            VehiclePlatform::F250_2022Plus | VehiclePlatform::F450_2022Plus => {
                "FNV2/FNV3 Heavy-Duty (HS-CAN1 + HS-CAN2 + MS-CAN; 2023+ GWM)"
            }
            VehiclePlatform::GenericFord => "Ford CAN / UDS",
        }
    }

    /// True if some modules on this platform may sit behind CAN-FD-only sub-buses on newer model years.
    pub fn has_can_fd_advisory(self) -> bool {
        matches!(
            self,
            VehiclePlatform::Expedition2026
                | VehiclePlatform::F250_2022Plus
                | VehiclePlatform::F450_2022Plus
                | VehiclePlatform::F150_2022Plus
        )
    }

    pub fn is_super_duty(self) -> bool {
        matches!(
            self,
            VehiclePlatform::F250_2022Plus | VehiclePlatform::F450_2022Plus
        )
    }

    pub fn default_demo_vin(self) -> &'static str {
        match self {
            VehiclePlatform::Bronco2022Plus => "1FMEE5DP0NLA00001",
            VehiclePlatform::Expedition2026 => "1FMJU2A80TEA00001",
            VehiclePlatform::F150_2022Plus => "1FTFW1E84NFA00001",
            VehiclePlatform::F250_2022Plus => "1FT7W2BT6PEC00001",
            VehiclePlatform::F450_2022Plus => "1FT8W4DT2PEC00001",
            VehiclePlatform::GenericFord => "1FTFW1E80NFA00001",
        }
    }
}

impl fmt::Display for VehiclePlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Decoded vehicle identity derived from VIN + PCM/GWM queries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleIdentity {
    pub vin: String,
    pub model_year: u16,
    pub make: String,
    pub model: String,
    pub engine: String,
    pub sync_version: String,
    pub platform: VehiclePlatform,
    pub odometer_miles: Option<f32>,
}

/// Decode a 17-character Ford VIN into model year, platform, and engine hints.
pub fn decode_ford_vin(vin: &str) -> VehicleIdentity {
    let clean = vin.trim().to_ascii_uppercase();
    let chars: Vec<char> = clean.chars().collect();

    let model_year = chars
        .get(9)
        .and_then(|&c| decode_vin_year(c))
        .unwrap_or(2022);

    let vds = if chars.len() >= 8 {
        clean[3..8].to_string()
    } else {
        String::new()
    };

    let (platform, model, engine, sync_version) = if vds.starts_with("EE") || vds.starts_with("E5") {
        let eng = match chars.get(7) {
            Some('P') => "2.7L EcoBoost V6 Twin-Turbo",
            Some('H') => "2.3L EcoBoost I4",
            Some('R') => "3.0L EcoBoost V6 (Raptor)",
            _ => "EcoBoost Gasoline",
        };
        (
            VehiclePlatform::Bronco2022Plus,
            "Ford Bronco",
            eng,
            "SYNC 4",
        )
    } else if vds.starts_with("JU") || vds.starts_with("JK") {
        let sync = if model_year >= 2025 {
            "Ford Digital Experience (Android Automotive)"
        } else {
            "SYNC 4 / 4A"
        };
        let eng = match chars.get(7) {
            Some('8') | Some('T') => "3.5L EcoBoost V6",
            _ => "3.5L EcoBoost V6 High-Output",
        };
        (
            VehiclePlatform::Expedition2026,
            "Ford Expedition",
            eng,
            sync,
        )
    } else if vds.starts_with("8W4") || vds.contains("W4D") {
        (
            VehiclePlatform::F450_2022Plus,
            "Ford F-450 Super Duty",
            "6.7L PowerStroke V8 Turbo Diesel",
            "SYNC 4",
        )
    } else if vds.starts_with("7W2") || vds.contains("W2B") || vds.contains("W2A") {
        let eng = match chars.get(7) {
            Some('T') | Some('M') => "6.7L PowerStroke V8 Turbo Diesel",
            Some('N') => "7.3L Godzilla V8 Gas",
            _ => "6.8L / 7.3L V8 or 6.7L PowerStroke",
        };
        (
            VehiclePlatform::F250_2022Plus,
            "Ford F-250 Super Duty",
            eng,
            "SYNC 4",
        )
    } else if vds.starts_with("FW1") || vds.starts_with("EX1") || vds.starts_with("MF1") {
        let eng = match chars.get(7) {
            Some('8') => "3.5L EcoBoost V6",
            Some('D') => "3.5L PowerBoost Full Hybrid",
            Some('5') => "5.0L Coyote V8",
            Some('P') => "2.7L EcoBoost V6",
            _ => "F-150 Powertrain",
        };
        (
            VehiclePlatform::F150_2022Plus,
            "Ford F-150",
            eng,
            "SYNC 4",
        )
    } else {
        (
            VehiclePlatform::GenericFord,
            "Ford Vehicle",
            "Unknown Engine",
            "SYNC 4",
        )
    };

    VehicleIdentity {
        vin: clean,
        model_year,
        make: "Ford".into(),
        model: model.into(),
        engine: engine.into(),
        sync_version: sync_version.into(),
        platform,
        odometer_miles: None,
    }
}

fn decode_vin_year(c: char) -> Option<u16> {
    match c {
        'L' => Some(2020),
        'M' => Some(2021),
        'N' => Some(2022),
        'P' => Some(2023),
        'R' => Some(2024),
        'S' => Some(2025),
        'T' => Some(2026),
        'V' => Some(2027),
        'W' => Some(2028),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_sample_2022_bronco_vin() {
        let id = decode_ford_vin("1FMEE5DP0NLA00001");
        assert_eq!(id.model_year, 2022);
        assert_eq!(id.platform, VehiclePlatform::Bronco2022Plus);
        assert!(id.engine.contains("2.7L"));
    }

    #[test]
    fn decodes_2026_expedition_and_super_duty_vins() {
        let exp = decode_ford_vin("1FMJU2A80TEA00001");
        assert_eq!(exp.model_year, 2026);
        assert_eq!(exp.platform, VehiclePlatform::Expedition2026);

        let f450 = decode_ford_vin("1FT8W4DT2PEC00001");
        assert_eq!(f450.model_year, 2023);
        assert_eq!(f450.platform, VehiclePlatform::F450_2022Plus);
    }
}
