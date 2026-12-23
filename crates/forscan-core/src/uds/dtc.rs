use serde::{Deserialize, Serialize};
use std::fmt;

/// Severity / status classification derived from ISO 14229-1 DTC status mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DtcStatus(pub u8);

impl DtcStatus {
    pub fn test_failed(self) -> bool {
        self.0 & 0x01 != 0
    }
    pub fn test_failed_this_cycle(self) -> bool {
        self.0 & 0x02 != 0
    }
    pub fn pending(self) -> bool {
        self.0 & 0x04 != 0
    }
    pub fn confirmed(self) -> bool {
        self.0 & 0x08 != 0
    }
    pub fn test_not_completed_since_clear(self) -> bool {
        self.0 & 0x10 != 0
    }
    pub fn test_failed_since_clear(self) -> bool {
        self.0 & 0x20 != 0
    }
    pub fn warning_indicator_requested(self) -> bool {
        self.0 & 0x80 != 0
    }

    pub fn summary_label(self) -> &'static str {
        if self.warning_indicator_requested() {
            "MIL / Check Engine"
        } else if self.test_failed() && self.confirmed() {
            "Active & Confirmed"
        } else if self.confirmed() {
            "Confirmed (Stored)"
        } else if self.pending() {
            "Pending"
        } else if self.test_failed_since_clear() {
            "Intermittent / History"
        } else {
            "Stored"
        }
    }
}

/// Decoded Diagnostic Trouble Code (UDS 3-byte DTC + status byte).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dtc {
    /// Module acronym (e.g. "PCM", "BdyCM", "ABS", "APIM").
    pub module: String,
    /// Module CAN request ID (e.g. 0x7E0, 0x726).
    pub module_id: u32,
    /// Standard SAE J2012 code (e.g. "P0420", "U0140", "B10F1").
    pub code: String,
    /// Optional Failure Type Byte (ISO 15031 / ISO 14229 FTB, e.g. 0x00, 0x13, 0x87).
    pub failure_type_byte: u8,
    /// Raw status byte.
    pub status: DtcStatus,
    /// Human-readable description of the DTC.
    pub description: String,
    /// Human-readable Failure Type Byte meaning.
    pub failure_type_desc: String,
    /// Optional recommended next step / Ford-specific tip.
    pub hint: Option<String>,
}

impl Dtc {
    /// Decode a 4-byte UDS DTC record `[high, mid, ftb, status]` into a `Dtc`.
    pub fn from_uds_record(module: impl Into<String>, module_id: u32, raw: [u8; 4]) -> Self {
        let code = decode_sae_j2012(raw[0], raw[1]);
        let ftb = raw[2];
        let status = DtcStatus(raw[3]);
        let (description, hint) = lookup_ford_dtc(&code);
        let failure_type_desc = decode_ftb(ftb).to_string();

        Self {
            module: module.into(),
            module_id,
            code,
            failure_type_byte: ftb,
            status,
            description: description.to_string(),
            failure_type_desc,
            hint: hint.map(str::to_string),
        }
    }

    /// Full Ford-style formatted code with Failure Type Byte, e.g. `U0140:00`.
    pub fn full_code(&self) -> String {
        format!("{}:{:02X}", self.code, self.failure_type_byte)
    }
}

impl fmt::Display for Dtc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {} ({}) - {}",
            self.module,
            self.full_code(),
            self.status.summary_label(),
            self.description
        )
    }
}

/// Decode first two bytes of a UDS/OBD-II DTC into SAE J2012 format (`P0123`, `U0100`, etc.).
pub fn decode_sae_j2012(high: u8, low: u8) -> String {
    let prefix = match (high >> 6) & 0x03 {
        0 => 'P', // Powertrain
        1 => 'C', // Chassis
        2 => 'B', // Body
        _ => 'U', // Network / Communication
    };
    let d1 = (high >> 4) & 0x03;
    let d2 = high & 0x0F;
    let d3 = (low >> 4) & 0x0F;
    let d4 = low & 0x0F;
    format!("{prefix}{d1}{d2:X}{d3:X}{d4:X}")
}

/// Decode ISO 14229 Failure Type Byte (FTB) into a readable explanation.
pub fn decode_ftb(ftb: u8) -> &'static str {
    match ftb {
        0x00 => "No Sub Type Information",
        0x01 => "General Electrical Failure",
        0x07 => "Mechanical Failures",
        0x08 => "Bus Signal / Message Failures",
        0x09 => "Component Failures",
        0x11 => "Circuit Short To Ground",
        0x12 => "Circuit Short To Battery",
        0x13 => "Circuit Open",
        0x14 => "Circuit Short To Ground or Open",
        0x15 => "Circuit Short To Battery or Open",
        0x16 => "Circuit Voltage Below Threshold",
        0x17 => "Circuit Voltage Above Threshold",
        0x1C => "Circuit Voltage Out of Range",
        0x21 => "Signal Amplitude < Minimum",
        0x22 => "Signal Amplitude > Maximum",
        0x29 => "Signal Invalid",
        0x2F => "Signal Erratic",
        0x49 => "Internal Electronic Failure",
        0x4B => "Over Temperature",
        0x51 => "Not Programmed",
        0x54 => "Missing Calibration",
        0x55 => "Not Configured",
        0x56 => "Invalid / Incompatible Configuration",
        0x62 => "Signal Compare Failure",
        0x64 => "Signal Plausibility Failure",
        0x68 => "Event Information",
        0x81 => "Invalid Serial Data Received",
        0x82 => "Alive / Sequence Counter Incorrect / Not Updated",
        0x86 => "Signal Invalid",
        0x87 => "Missing Message",
        0x92 => "Performance or Incorrect Operation",
        0x96 => "Component Internal Failure",
        _ => "Manufacturer / Specific Sub-Type",
    }
}

/// Built-in Ford & OBD-II DTC dictionary covering common Bronco, Expedition, F-150, F-250 & F-450 codes.
pub fn lookup_ford_dtc(code: &str) -> (&'static str, Option<&'static str>) {
    match code {
        // Common Ford Configuration & As-Built DTCs
        "U2100" => (
            "Initial Configuration Not Complete",
            Some("Module As-Built configuration is incomplete. Run PMI or restore a valid .abt backup."),
        ),
        "U2101" => (
            "Control Module Configuration Incompatible",
            Some("Very common after an As-Built edit! Check checksum/value compatibility or run PCM/AWD/TCM Module Relearn."),
        ),
        "P160A" => (
            "Control Module Vehicle Options Reconfiguration Error",
            Some("Common after changing tire size or axle ratio in BdyCM. Run 'PCM / AWD Module Relearn' in Service Functions."),
        ),
        "U0422" => (
            "Invalid Data Received From Body Control Module",
            Some("Often paired with P160A after tire size or lighting changes in BdyCM. Clear after PCM/TCM relearn."),
        ),
        "U0401" => (
            "Invalid Data Received From ECM/PCM A",
            Some("Check PCM DTCs first; frequently a secondary symptom code."),
        ),
        "U0100" => (
            "Lost Communication With ECM/PCM A",
            Some("Check HS-CAN1 bus health, GWM fuses, and battery voltage."),
        ),
        "U0121" => (
            "Lost Communication With Anti-Lock Brake System (ABS) Control Module",
            Some("May set momentarily during module resets or low-voltage events."),
        ),
        "U0140" => (
            "Lost Communication With Body Control Module",
            Some("Common transient code after battery disconnect or BdyCM reset. Clear and re-scan."),
        ),
        "U0155" => (
            "Lost Communication With Instrument Panel Cluster (IPC) Control Module",
            Some("Transient if IPC was reset during programming."),
        ),
        "U0253" => (
            "Lost Communication With Accessory Protocol Interface Module (APIM)",
            Some("Normal right after SYNC 4 APIM reboot or OTA update."),
        ),
        "U3000" => (
            "Control Module Internal Malfunction",
            Some("Check voltage and run On-Demand Self-Test (ODST) on the reporting module."),
        ),
        "U3003" => (
            "Battery Voltage (Below or Above Threshold)",
            Some("Charge battery and reset BMS if battery was recently replaced."),
        ),

        // Powertrain (EcoBoost 2.7L / 3.5L, Coyote 5.0L, PowerStroke 6.7L)
        "P0171" => ("System Too Lean (Bank 1)", Some("Check intake vacuum leaks, MAF/MAP sensor, and fuel pressure.")),
        "P0174" => ("System Too Lean (Bank 2)", Some("Check intake vacuum leaks and PCV hose.")),
        "P0299" => (
            "Turbocharger/Supercharger A Underboost Condition",
            Some("Check charge pipes, wastegate actuator, and intercooler couplers (EcoBoost / PowerStroke)."),
        ),
        "P0300" => ("Random/Multiple Cylinder Misfire Detected", Some("Inspect spark plugs, ignition coils, and fuel quality.")),
        "P0301" => ("Cylinder 1 Misfire Detected", None),
        "P0302" => ("Cylinder 2 Misfire Detected", None),
        "P0303" => ("Cylinder 3 Misfire Detected", None),
        "P0304" => ("Cylinder 4 Misfire Detected", None),
        "P0305" => ("Cylinder 5 Misfire Detected", None),
        "P0306" => ("Cylinder 6 Misfire Detected", None),
        "P0420" => ("Catalyst System Efficiency Below Threshold (Bank 1)", None),
        "P0430" => ("Catalyst System Efficiency Below Threshold (Bank 2)", None),
        "P0456" => ("Evaporative Emission System Leak Detected (Very Small Leak)", Some("Check capless fuel filler flap seal.")),
        "P0562" => ("System Voltage Low", Some("Check battery state of health and alternator charging output.")),
        "P068A" => ("ECM/PCM Power Relay De-Energized Performance - Too Early", Some("Frequently caused by weak 12V battery or loose terminal.")),

        // 6.7L PowerStroke Diesel (F-250 / F-450 Super Duty)
        "P2002" => (
            "Diesel Particulate Filter Efficiency Below Threshold (Bank 1)",
            Some("Inspect DPF differential pressure sensor and soot load % in Live Data."),
        ),
        "P207F" => (
            "Reductant Quality Performance (DEF)",
            Some("Test DEF fluid concentration / contamination and NOx sensor readings."),
        ),
        "P20BA" => (
            "Reductant Heater A Control Circuit Performance",
            Some("Common on Super Duty diesel in cold climates; check DEF tank heater module."),
        ),
        "P20EE" => (
            "SCR NOx Catalyst Efficiency Below Threshold (Bank 1)",
            Some("Check upstream/downstream NOx sensors and DEF injector dosing."),
        ),
        "P2463" => (
            "Diesel Particulate Filter Restriction - Soot Accumulation",
            Some("Check DPF soot load % and run DPF Static Regeneration in Service Functions if safe."),
        ),

        // Body / ADAS / Chassis (Bronco, F-150, Expedition, Super Duty)
        "B10F1" => ("Key In Switch Circuit Short/Open", None),
        "B115E" => ("Camera Module - Bus Signal / Message Failure", Some("Check IPMA/IPMB coaxial connectors (common on 360 camera F-150/Bronco).")),
        "B124D" => ("Tire Pressure Sensor General Signal Failure", Some("Check TPMS sensor battery or run TPMS Learn.")),
        "B1310" => ("Run/Start Control Circuit", None),
        "B1446" => ("Front Park Aid Sensor", Some("Check bumper harness for mud/moisture intrusion.")),
        "B1A69" => ("Humidity Sensor Circuit", None),
        "C0034" => ("Right Front Wheel Speed Sensor", Some("Inspect ABS tone ring and hub wiring harness.")),
        "C0037" => ("Left Rear Wheel Speed Sensor", None),
        "C0051" => ("Steering Wheel Position Sensor", Some("Verify steering angle calibration in PSCM/ABS.")),
        "C1A99" => ("Pressure Sensor / Brake Booster", None),
        "C1B00" => ("Steering Angle Sensor", Some("May appear after lift/alignment; inspect PSCM angle offset.")),
        _ => {
            if code.starts_with('U') {
                ("Network / CAN Bus Communication Fault", Some("Check if transient after module reset or low battery voltage."))
            } else if code.starts_with('B') {
                ("Ford Body / Comfort System Fault", None)
            } else if code.starts_with('C') {
                ("Ford Chassis / Brake / Steering System Fault", None)
            } else {
                ("Powertrain Diagnostic Trouble Code", None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_sae_j2012_codes_correctly() {
        assert_eq!(decode_sae_j2012(0x04, 0x20), "P0420");
        assert_eq!(decode_sae_j2012(0x16, 0x0A), "P160A");
        assert_eq!(decode_sae_j2012(0xC1, 0x40), "U0140");
        assert_eq!(decode_sae_j2012(0xE1, 0x01), "U2101");
        assert_eq!(decode_sae_j2012(0x90, 0xF1), "B10F1");
        assert_eq!(decode_sae_j2012(0x40, 0x34), "C0034");
    }
}
