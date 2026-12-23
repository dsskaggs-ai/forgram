//! High-level Ford diagnostic workflows, service routines, and safety-gated ECU programming.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::asbuilt::backup::{save_module_backup, BackupRecord};
use crate::asbuilt::{diff_asbuilt, AsBuiltDiff, AsBuiltModuleData};
use crate::error::{Error, Result};
use crate::transport::{Bus, Transport};
use crate::uds::{dids, DiagnosticSession, ResetType, UdsClient};
use crate::vehicle::modules::{
    platform_expected_modules, DiscoveredModule, ModuleSpec, FORD_MODULES,
};
use crate::vehicle::{decode_ford_vin, VehicleIdentity, VehiclePlatform};

/// Minimum safe battery voltage (V) required before programming an ECU.
pub const MIN_PROGRAMMING_VOLTAGE: f32 = 12.1;

/// Full vehicle discovery result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleScanReport {
    pub identity: VehicleIdentity,
    pub battery_voltage: f32,
    pub modules: Vec<DiscoveredModule>,
    pub can_fd_warnings: Vec<String>,
}

/// Service routine definition exposed in the Service Functions view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServiceProcedureId {
    ModuleSoftReset,
    ModuleHardReset,
    OnDemandSelfTest,
    BmsBatteryReset,
    PcmAwdTireSizeRelearn,
    TpmsLearnMode,
    EpbMaintenanceMode,
    DpfStaticRegen,
}

#[derive(Debug, Clone)]
pub struct ServiceProcedureSpec {
    pub id: ServiceProcedureId,
    pub title: &'static str,
    pub target_module: &'static str,
    pub description: &'static str,
    pub prerequisites: &'static str,
    pub requires_write_unlock: bool,
    pub diesel_only: bool,
}

pub const SERVICE_PROCEDURES: &[ServiceProcedureSpec] = &[
    ServiceProcedureSpec {
        id: ServiceProcedureId::ModuleSoftReset,
        title: "Module Soft Reset (Reboot ECU)",
        target_module: "Selected Module",
        description: "Reboots the selected ECU cleanly via UDS 0x11 03 (commonly used on APIM/IPC/BdyCM after As-Built changes).",
        prerequisites: "Ignition ON, Engine OFF, Park.",
        requires_write_unlock: false,
        diesel_only: false,
    },
    ServiceProcedureSpec {
        id: ServiceProcedureId::ModuleHardReset,
        title: "Module Hard Reset (Power-Cycle Simulation)",
        target_module: "Selected Module",
        description: "Executes UDS 0x11 01 Hard Reset to clear routing tables (especially useful on GWM after configuration updates).",
        prerequisites: "Ignition ON, Engine OFF, Park.",
        requires_write_unlock: true,
        diesel_only: false,
    },
    ServiceProcedureSpec {
        id: ServiceProcedureId::OnDemandSelfTest,
        title: "On-Demand Self-Test (KOEO / ODST)",
        target_module: "Selected Module",
        description: "Triggers the module's built-in Ford UDS diagnostic self-test routine and reads any newly flagged faults.",
        prerequisites: "Ignition ON, Engine OFF, Parking Brake set.",
        requires_write_unlock: false,
        diesel_only: false,
    },
    ServiceProcedureSpec {
        id: ServiceProcedureId::BmsBatteryReset,
        title: "BMS — Battery Monitoring System Reset",
        target_module: "BdyCM",
        description: "Resets battery age counter in BdyCM after installing a new 12V AGM battery so smart charging operates properly.",
        prerequisites: "New battery installed, Ignition ON, Engine OFF.",
        requires_write_unlock: true,
        diesel_only: false,
    },
    ServiceProcedureSpec {
        id: ServiceProcedureId::PcmAwdTireSizeRelearn,
        title: "PCM / AWD Module Relearn (Post-Tire-Size Edit)",
        target_module: "PCM",
        description: "Re-synchronizes vehicle configuration data from BdyCM into PCM & AWD to clear P160A / U0422 after changing tire circumference.",
        prerequisites: "Ignition ON, Engine OFF, Park. Run after editing BdyCM tire size.",
        requires_write_unlock: true,
        diesel_only: false,
    },
    ServiceProcedureSpec {
        id: ServiceProcedureId::TpmsLearnMode,
        title: "TPMS Tire Pressure Sensor Training Mode",
        target_module: "BdyCM",
        description: "Places BdyCM/RTM into TPMS sensor learn mode (horn chirps once; train LF → RF → RR → LR).",
        prerequisites: "Ignition ON, Engine OFF, Park.",
        requires_write_unlock: true,
        diesel_only: false,
    },
    ServiceProcedureSpec {
        id: ServiceProcedureId::EpbMaintenanceMode,
        title: "Electronic Parking Brake (EPB) Maintenance Mode",
        target_module: "ABS",
        description: "Retracts rear electronic parking brake actuators for rear brake pad service on Bronco / F-150 / Expedition.",
        prerequisites: "Vehicle safely chocked on level ground, Ignition ON, Engine OFF.",
        requires_write_unlock: true,
        diesel_only: false,
    },
    ServiceProcedureSpec {
        id: ServiceProcedureId::DpfStaticRegen,
        title: "DPF Static Regeneration (6.7L PowerStroke)",
        target_module: "PCM",
        description: "Starts a stationary Diesel Particulate Filter burn-off cycle on F-250 / F-450 6.7L PowerStroke trucks.",
        prerequisites: "OUTDOORS ONLY! Exhaust gets >1,100°F. Park, Parking Brake ON, Coolant >140°F, Fuel >25%.",
        requires_write_unlock: true,
        diesel_only: true,
    },
];

/// Scan a connected vehicle across HS-CAN1, HS-CAN2, and MS-CAN, identify VIN & modules.
pub fn scan_vehicle<T: Transport + ?Sized>(
    transport: &mut T,
    platform_hint: Option<VehiclePlatform>,
    mut on_progress: impl FnMut(f32, &str),
) -> Result<VehicleScanReport> {
    on_progress(0.05, "Reading battery voltage...");
    let battery_voltage = transport.read_battery_voltage().unwrap_or(12.6);

    on_progress(0.10, "Querying VIN from PCM / GWM / BdyCM...");
    let mut uds = UdsClient::new(transport);
    let vin = uds
        .read_did_ascii(Bus::HsCan1, 0x7E0, dids::VIN)
        .or_else(|_| uds.read_did_ascii(Bus::HsCan1, 0x716, dids::VIN))
        .or_else(|_| uds.read_did_ascii(Bus::HsCan1, 0x726, dids::VIN))
        .unwrap_or_else(|_| "UNKNOWNVIN0000000".into());

    let mut identity = decode_ford_vin(&vin);
    if let Some(hint) = platform_hint {
        if identity.platform == VehiclePlatform::GenericFord {
            identity.platform = hint;
        }
    }

    let specs: Vec<&ModuleSpec> = if identity.platform == VehiclePlatform::GenericFord {
        FORD_MODULES.iter().collect()
    } else {
        platform_expected_modules(identity.platform)
    };

    let supports_can_fd = transport.info().supports_can_fd;
    let mut modules = Vec::new();
    let mut can_fd_warnings = Vec::new();
    let total = specs.len().max(1);

    for (idx, spec) in specs.iter().enumerate() {
        let frac = 0.15 + 0.85 * ((idx + 1) as f32 / total as f32);
        on_progress(frac, &format!("Probing {} (0x{:03X})...", spec.acronym, spec.tx_id));

        if let Some(found) = probe_module(transport, spec, identity.platform, supports_can_fd) {
            modules.push(found);
        } else if spec.may_use_can_fd_fnv3
            && identity.platform.has_can_fd_advisory()
            && !supports_can_fd
        {
            can_fd_warnings.push(format!(
                "{} (0x{:03X}) did not respond on classic CAN — on {} this module may sit on a CAN-FD sub-bus requiring a CAN-FD adapter.",
                spec.acronym,
                spec.tx_id,
                identity.platform.display_name()
            ));
        }
    }

    on_progress(1.0, &format!("Scan complete: {} modules online.", modules.len()));

    Ok(VehicleScanReport {
        identity,
        battery_voltage,
        modules,
        can_fd_warnings,
    })
}

fn probe_module<T: Transport + ?Sized>(
    transport: &mut T,
    spec: &ModuleSpec,
    platform: VehiclePlatform,
    supports_can_fd: bool,
) -> Option<DiscoveredModule> {
    let buses_to_try: Vec<Bus> = match spec.fallback_bus {
        Some(fb) => vec![spec.default_bus, fb],
        None => vec![spec.default_bus],
    };

    for bus in buses_to_try {
        if bus == Bus::CanFd && !supports_can_fd {
            continue;
        }
        let mut uds = UdsClient::new(transport);
        // Probe part number (0xF113) or strategy (0xF188)
        let part_res = uds.read_did_ascii(bus, spec.tx_id, dids::VEHICLE_MANUFACTURER_SPARE_PART_NUMBER);
        let strat_res = uds.read_did_ascii(bus, spec.tx_id, dids::STRATEGY_SW_NUMBER);

        if part_res.is_ok() || strat_res.is_ok() {
            let part_number = part_res.unwrap_or_else(|_| "N/A".into());
            let strategy = strat_res.unwrap_or_else(|_| "N/A".into());
            let calibration = uds
                .read_did_ascii(bus, spec.tx_id, dids::CALIBRATION_SW_NUMBER)
                .unwrap_or_else(|_| part_number.clone());
            let vin = uds.read_did_ascii(bus, spec.tx_id, dids::VIN).ok();
            let dtc_count = uds
                .read_dtcs(bus, spec.tx_id, spec.acronym, 0x8F)
                .map(|v| v.len())
                .unwrap_or(0);

            return Some(DiscoveredModule {
                acronym: spec.acronym.to_string(),
                name: spec.name.to_string(),
                tx_id: spec.tx_id,
                rx_id: spec.rx_id,
                bus,
                part_number,
                strategy,
                calibration,
                vin,
                dtc_count,
                supports_asbuilt: spec.asbuilt_block_count > 0,
                safety_critical: spec.safety_critical,
                can_fd_limited: spec.may_use_can_fd_fnv3
                    && platform == VehiclePlatform::Expedition2026
                    && !supports_can_fd,
            });
        }
    }

    None
}

/// Read all available As-Built DIDs (`0xDE00..`) from a module.
pub fn read_module_asbuilt<T: Transport + ?Sized>(
    transport: &mut T,
    module: &DiscoveredModule,
    max_blocks: u16,
) -> Result<AsBuiltModuleData> {
    let mut uds = UdsClient::new(transport);
    let mut blocks = Vec::new();

    for block in 1..=max_blocks {
        let did = 0xDE00u16 + (block - 1);
        match uds.read_did(module.bus, module.tx_id, did) {
            Ok(bytes) if !bytes.is_empty() => {
                blocks.push((block, bytes));
            }
            Ok(_) => {}
            Err(Error::UdsNegativeResponse { .. }) => {
                // Skip unsupported block gaps cleanly (Ford BdyCM has non-contiguous blocks!)
                continue;
            }
            Err(e) => {
                if blocks.is_empty() {
                    return Err(e);
                }
                break;
            }
        }
    }

    Ok(AsBuiltModuleData::from_uds_blocks(
        &module.acronym,
        module.tx_id as u16,
        &blocks,
    ))
}

/// Result summary of a safety-gated ECU As-Built write operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteOutcome {
    pub backup: BackupRecord,
    pub diffs_written: Vec<AsBuiltDiff>,
    pub blocks_written: Vec<u16>,
    pub verified: bool,
}

/// Safety-gated ECU As-Built write procedure:
/// 1. Checks `write_unlocked` flag (blocks writes in Read-Only Safe Mode).
/// 2. Checks battery voltage >= 12.1V (protects against bricking mid-write!).
/// 3. Computes diff between `original` and `modified` — refuses no-op writes.
/// 4. Automatically saves a full `.abt` + `.json` backup BEFORE sending any bytes.
/// 5. Enters UDS Extended Diagnostic Session (`0x10 03`), writes each changed block (`0x2E`),
///    and performs immediate read-back verification (`0x22`).
pub fn safe_write_asbuilt<T: Transport + ?Sized>(
    transport: &mut T,
    identity: &VehicleIdentity,
    module: &DiscoveredModule,
    original: &AsBuiltModuleData,
    modified: &AsBuiltModuleData,
    write_unlocked: bool,
    reason: &str,
) -> Result<WriteOutcome> {
    if !write_unlocked {
        return Err(Error::WriteProtected(
            "Programming Mode is locked (Safe Read-Only Mode active). Unlock Programming Mode in the top bar before writing to an ECU.".into(),
        ));
    }

    let voltage = transport.read_battery_voltage().unwrap_or(12.6);
    if voltage < MIN_PROGRAMMING_VOLTAGE {
        return Err(Error::LowBatteryVoltage {
            voltage,
            min_voltage: MIN_PROGRAMMING_VOLTAGE,
        });
    }

    let diffs = diff_asbuilt(original, modified);
    if diffs.is_empty() {
        return Err(Error::WriteProtected("No modified bytes to write.".into()));
    }

    // Mandatory pre-write backup!
    let backup = save_module_backup(
        &identity.vin,
        &format!("{} {}", identity.model_year, identity.model),
        original,
        reason,
    )?;

    let changed_blocks: BTreeSet<u16> = diffs.iter().map(|d| d.block).collect();
    let mut uds = UdsClient::new(transport);

    // Enter Extended Diagnostic Session (0x10 03)
    let _ = uds.set_session(module.bus, module.tx_id, DiagnosticSession::Extended);

    let mut written_blocks = Vec::new();
    for &block in &changed_blocks {
        let did = 0xDE00u16 + (block - 1);
        let payload = modified.block_payload(block);

        uds.write_did(module.bus, module.tx_id, did, &payload)?;

        // Immediate read-back verification!
        let readback = uds.read_did(module.bus, module.tx_id, did)?;
        if readback != payload {
            return Err(Error::WriteVerificationFailed {
                module: module.acronym.clone(),
                did,
                expected: format!("{payload:02X?}"),
                actual: format!("{readback:02X?}"),
            });
        }
        written_blocks.push(block);
    }

    // Return to default session cleanly
    let _ = uds.set_session(module.bus, module.tx_id, DiagnosticSession::Default);

    Ok(WriteOutcome {
        backup,
        diffs_written: diffs,
        blocks_written: written_blocks,
        verified: true,
    })
}

/// Execute a Ford Service Routine (Reset, Self-Test, BMS Reset, Relearn, TPMS, EPB, DPF Regen).
pub fn run_service_procedure<T: Transport + ?Sized>(
    transport: &mut T,
    procedure: ServiceProcedureId,
    target: &DiscoveredModule,
    write_unlocked: bool,
) -> Result<String> {
    let spec = SERVICE_PROCEDURES
        .iter()
        .find(|s| s.id == procedure)
        .ok_or_else(|| Error::InvalidResponse("Unknown service procedure".into()))?;

    if spec.requires_write_unlock && !write_unlocked {
        return Err(Error::WriteProtected(format!(
            "'{}' requires Programming Mode to be unlocked.",
            spec.title
        )));
    }

    let mut uds = UdsClient::new(transport);
    let _ = uds.set_session(target.bus, target.tx_id, DiagnosticSession::Extended);

    let msg = match procedure {
        ServiceProcedureId::ModuleSoftReset => {
            uds.ecu_reset(target.bus, target.tx_id, ResetType::SoftReset)?;
            format!("{} (0x{:03X}) completed Soft Reset cleanly.", target.acronym, target.tx_id)
        }
        ServiceProcedureId::ModuleHardReset => {
            uds.ecu_reset(target.bus, target.tx_id, ResetType::HardReset)?;
            format!("{} (0x{:03X}) completed Hard Reset cleanly.", target.acronym, target.tx_id)
        }
        ServiceProcedureId::OnDemandSelfTest => {
            let _ = uds.routine_control(target.bus, target.tx_id, 0x01, 0x0202, &[])?;
            let dtcs = uds.read_dtcs(target.bus, target.tx_id, &target.acronym, 0x8F)?;
            if dtcs.is_empty() {
                format!("{} On-Demand Self-Test PASSED — 0 DTCs detected.", target.acronym)
            } else {
                format!(
                    "{} On-Demand Self-Test finished with {} DTC(s): {}",
                    target.acronym,
                    dtcs.len(),
                    dtcs.iter().map(|d| d.full_code()).collect::<Vec<_>>().join(", ")
                )
            }
        }
        ServiceProcedureId::BmsBatteryReset => {
            uds.routine_control(target.bus, target.tx_id, 0x01, 0x030B, &[])?;
            "BdyCM Battery Monitoring System (BMS) age counter reset to 0 days.".into()
        }
        ServiceProcedureId::PcmAwdTireSizeRelearn => {
            uds.routine_control(target.bus, target.tx_id, 0x01, 0x0304, &[])?;
            format!(
                "{} vehicle configuration relearn completed. Clear DTCs to verify P160A/U0422 resolved.",
                target.acronym
            )
        }
        ServiceProcedureId::TpmsLearnMode => {
            uds.routine_control(target.bus, target.tx_id, 0x01, 0x0305, &[])?;
            "TPMS Sensor Training Mode active! Follow cluster prompts: LF → RF → RR → LR.".into()
        }
        ServiceProcedureId::EpbMaintenanceMode => {
            uds.routine_control(target.bus, target.tx_id, 0x01, 0x0309, &[0x01])?;
            "ABS Electronic Parking Brake retracted into Maintenance Mode.".into()
        }
        ServiceProcedureId::DpfStaticRegen => {
            uds.routine_control(target.bus, target.tx_id, 0x01, 0x0311, &[])?;
            "6.7L PowerStroke DPF Static Regeneration started. Monitor EGT 1 and DPF Soot % in Live Data.".into()
        }
    };

    let _ = uds.set_session(target.bus, target.tx_id, DiagnosticSession::Default);
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::simulator::SimulatorTransport;

    #[test]
    fn simulator_end_to_end_scan_dtc_and_safety_gated_write() {
        let mut sim = SimulatorTransport::new(VehiclePlatform::Bronco2022Plus);
        let report = scan_vehicle(&mut sim, None, |_, _| {}).unwrap();
        assert_eq!(report.identity.model_year, 2022);
        assert_eq!(report.identity.platform, VehiclePlatform::Bronco2022Plus);
        assert!(report.modules.len() >= 20);

        let bdy = report.modules.iter().find(|m| m.acronym == "BdyCM").unwrap();
        let orig = read_module_asbuilt(&mut sim, bdy, 64).unwrap();
        assert!(!orig.lines.is_empty());

        // Toggle Double Honk (726-63-02 byte 1 low nibble -> 0)
        let mut modified = orig.clone();
        let line = modified.get_line_mut(63, 2).expect("BdyCM 726-63-02 present");
        line.apply_masked_nibble(1, 0x0F, 0x00);

        // Must be rejected in Read-Only Safe Mode!
        let blocked = safe_write_asbuilt(
            &mut sim,
            &report.identity,
            bdy,
            &orig,
            &modified,
            false,
            "Unit test blocked",
        );
        assert!(matches!(blocked, Err(Error::WriteProtected(_))));

        // Must succeed when unlocked, save backup, and pass read-back verification!
        let outcome = safe_write_asbuilt(
            &mut sim,
            &report.identity,
            bdy,
            &orig,
            &modified,
            true,
            "Unit test disable double honk",
        )
        .unwrap();
        assert!(outcome.verified);
        assert_eq!(outcome.blocks_written, vec![63]);
        assert!(outcome.backup.abt_path.exists());
        // Clean up unit test backup artifacts
        let _ = std::fs::remove_file(&outcome.backup.abt_path);
        let _ = std::fs::remove_file(outcome.backup.abt_path.with_extension("json"));
    }

    #[test]
    fn simulator_scans_expedition_2026_and_f450_super_duty() {
        let mut exp_sim = SimulatorTransport::new(VehiclePlatform::Expedition2026);
        let exp = scan_vehicle(&mut exp_sim, None, |_, _| {}).unwrap();
        assert_eq!(exp.identity.model_year, 2026);
        assert_eq!(exp.identity.platform, VehiclePlatform::Expedition2026);

        let mut f450_sim = SimulatorTransport::new(VehiclePlatform::F450_2022Plus);
        let f450 = scan_vehicle(&mut f450_sim, None, |_, _| {}).unwrap();
        assert_eq!(f450.identity.platform, VehiclePlatform::F450_2022Plus);
        assert!(f450.modules.iter().any(|m| m.acronym == "TBM"));
        assert!(f450.modules.iter().any(|m| m.acronym == "NOx"));
    }
}
