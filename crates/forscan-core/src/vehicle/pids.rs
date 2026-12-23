//! Live Telemetry PID definitions (Standard OBD-II Mode 01 + Ford Enhanced UDS Mode 22).
//!
//! Covers EcoBoost gas engines (2.7L Bronco, 3.5L Expedition/F-150), 5.0L/7.3L V8s,
//! and 6.7L PowerStroke Diesel (F-250 / F-450 Super Duty) parameters.

use serde::{Deserialize, Serialize};

use crate::transport::Bus;
use crate::vehicle::VehiclePlatform;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PidFormula {
    /// `((A << 8) | B) / 4.0` (RPM)
    Rpm,
    /// `A` (km/h -> converted to mph: `A * 0.621371`)
    SpeedMph,
    /// `(A - 40.0) * 9.0 / 5.0 + 32.0` (°F)
    TempFOffset40,
    /// `((A << 8 | B) as i16) as f64 * 0.1 * 9.0 / 5.0 + 32.0` (°F signed 0.1°C)
    FordSignedTempF,
    /// `(A as f64 - 101.325) * 0.145038` (Boost PSI from MAP kPa)
    BoostPsiFromMapKpa,
    /// `((A << 8) | B) as f64 * 0.001` (Volts)
    MillivoltsToVolts,
    /// `A as f64 * 100.0 / 255.0` (%)
    Percent255,
    /// `((A << 8) | B) as f64 * 0.01` (%)
    PercentHundredths,
    /// `((A << 8) | B) as f64 * 0.1 - 40.0` (°C -> °F for EGT)
    EgtFahrenheit,
    /// `A as f64 * 0.5 - 64.0` (Ignition timing advance degrees)
    TimingDeg,
}

#[derive(Debug, Clone, Serialize)]
pub struct PidSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub short_name: &'static str,
    pub unit: &'static str,
    pub module_acronym: &'static str,
    pub tx_id: u32,
    pub bus: Bus,
    /// UDS Mode 22 DID (e.g. `0xF40C` for RPM via UDS or Ford enhanced `0x1E1C`).
    pub did: u16,
    pub formula: PidFormula,
    pub min_val: f64,
    pub max_val: f64,
    pub warn_high: Option<f64>,
    pub diesel_only: bool,
}

impl PidSpec {
    pub fn decode(&self, data: &[u8]) -> Option<f64> {
        let a = *data.first()? as f64;
        let b = data.get(1).copied().unwrap_or(0) as f64;
        let u16_val = ((data.first().copied().unwrap_or(0) as u16) << 8)
            | (data.get(1).copied().unwrap_or(0) as u16);

        let val = match self.formula {
            PidFormula::Rpm => u16_val as f64 / 4.0,
            PidFormula::SpeedMph => a * 0.621_371,
            PidFormula::TempFOffset40 => (a - 40.0) * 1.8 + 32.0,
            PidFormula::FordSignedTempF => (u16_val as i16 as f64) * 0.1 * 1.8 + 32.0,
            PidFormula::BoostPsiFromMapKpa => (a - 101.325) * 0.145_038,
            PidFormula::MillivoltsToVolts => u16_val as f64 * 0.001,
            PidFormula::Percent255 => (a * 100.0) / 255.0,
            PidFormula::PercentHundredths => (u16_val as f64) * 0.01,
            PidFormula::EgtFahrenheit => ((u16_val as f64) * 0.1 - 40.0) * 1.8 + 32.0,
            PidFormula::TimingDeg => a * 0.5 - 64.0,
        };
        let _ = b;
        Some(val)
    }

    pub fn applies_to(&self, platform: VehiclePlatform) -> bool {
        if self.diesel_only {
            platform.is_super_duty() || platform == VehiclePlatform::GenericFord
        } else {
            true
        }
    }
}

/// Built-in Ford UDS Mode 22 PID catalog (standardized F4xx OBD-over-UDS + Ford enhanced DIDs).
pub const FORD_PIDS: &[PidSpec] = &[
    PidSpec {
        id: "rpm",
        name: "Engine RPM",
        short_name: "RPM",
        unit: "rpm",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0xF40C,
        formula: PidFormula::Rpm,
        min_val: 0.0,
        max_val: 6500.0,
        warn_high: Some(5800.0),
        diesel_only: false,
    },
    PidSpec {
        id: "boost",
        name: "Turbo Boost Pressure (EcoBoost / PowerStroke)",
        short_name: "Boost",
        unit: "psi",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0xF40B,
        formula: PidFormula::BoostPsiFromMapKpa,
        min_val: -10.0,
        max_val: 32.0,
        warn_high: Some(28.0),
        diesel_only: false,
    },
    PidSpec {
        id: "coolant_temp",
        name: "Engine Coolant Temperature",
        short_name: "Coolant",
        unit: "°F",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0xF405,
        formula: PidFormula::TempFOffset40,
        min_val: 60.0,
        max_val: 250.0,
        warn_high: Some(228.0),
        diesel_only: false,
    },
    PidSpec {
        id: "trans_temp",
        name: "Transmission Fluid Temperature (10R60 / 10R80 / 10R140)",
        short_name: "Trans Temp",
        unit: "°F",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0x1E1C,
        formula: PidFormula::FordSignedTempF,
        min_val: 60.0,
        max_val: 250.0,
        warn_high: Some(225.0),
        diesel_only: false,
    },
    PidSpec {
        id: "speed",
        name: "Vehicle Speed",
        short_name: "Speed",
        unit: "mph",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0xF40D,
        formula: PidFormula::SpeedMph,
        min_val: 0.0,
        max_val: 120.0,
        warn_high: None,
        diesel_only: false,
    },
    PidSpec {
        id: "throttle",
        name: "Accelerator / Throttle Position",
        short_name: "Throttle",
        unit: "%",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0xF411,
        formula: PidFormula::Percent255,
        min_val: 0.0,
        max_val: 100.0,
        warn_high: None,
        diesel_only: false,
    },
    PidSpec {
        id: "batt_v",
        name: "Control Module Battery Voltage",
        short_name: "Battery",
        unit: "V",
        module_acronym: "BdyCM",
        tx_id: 0x726,
        bus: Bus::HsCan1,
        did: 0xF442,
        formula: PidFormula::MillivoltsToVolts,
        min_val: 10.5,
        max_val: 15.2,
        warn_high: Some(15.0),
        diesel_only: false,
    },
    PidSpec {
        id: "iat",
        name: "Intake Air Temperature",
        short_name: "IAT",
        unit: "°F",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0xF40F,
        formula: PidFormula::TempFOffset40,
        min_val: 20.0,
        max_val: 180.0,
        warn_high: Some(150.0),
        diesel_only: false,
    },
    PidSpec {
        id: "timing",
        name: "Ignition Timing Advance",
        short_name: "Timing",
        unit: "°",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0xF40E,
        formula: PidFormula::TimingDeg,
        min_val: -15.0,
        max_val: 45.0,
        warn_high: None,
        diesel_only: false,
    },
    // --- Super Duty 6.7L PowerStroke Diesel PIDs ---
    PidSpec {
        id: "dpf_soot",
        name: "DPF Soot Load Percentage (6.7L PowerStroke)",
        short_name: "DPF Soot",
        unit: "%",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0x042C,
        formula: PidFormula::PercentHundredths,
        min_val: 0.0,
        max_val: 110.0,
        warn_high: Some(90.0),
        diesel_only: true,
    },
    PidSpec {
        id: "egt1",
        name: "Exhaust Gas Temp Sensor 1 (6.7L PowerStroke)",
        short_name: "EGT 1",
        unit: "°F",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0x0434,
        formula: PidFormula::EgtFahrenheit,
        min_val: 200.0,
        max_val: 1400.0,
        warn_high: Some(1250.0),
        diesel_only: true,
    },
    PidSpec {
        id: "def_level",
        name: "DEF Reductant Tank Level (6.7L PowerStroke)",
        short_name: "DEF Level",
        unit: "%",
        module_acronym: "PCM",
        tx_id: 0x7E0,
        bus: Bus::HsCan1,
        did: 0x046E,
        formula: PidFormula::Percent255,
        min_val: 0.0,
        max_val: 100.0,
        warn_high: None,
        diesel_only: true,
    },
];
