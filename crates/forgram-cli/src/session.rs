//! Shared stateful diagnostic session used by the CLI, HTTP REST API, and MCP stdio server.
//!
//! Enforces identical safety rails across every AI agent interface:
//! - Read-only by default unless `allow_writes` is enabled AND the caller passes `confirm_write: true`.
//! - Mandatory timestamped `.abt` pre-write backup before any `0x2E` write.
//! - Battery voltage guard (>= 12.1V) and immediate `0x22` read-back verification.

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

use forscan_core::asbuilt::abt::parse_abt;
use forscan_core::asbuilt::backup::{list_backups, save_module_backup, BackupRecord};
use forscan_core::asbuilt::{AsBuiltDiff, AsBuiltModuleData};
use forscan_core::error::{Error, Result};
use forscan_core::service::{
    read_module_asbuilt, run_service_procedure, safe_write_asbuilt, scan_vehicle,
    ServiceProcedureId, VehicleScanReport, WriteOutcome, SERVICE_PROCEDURES,
};
use forscan_core::transport::simulator::SimulatorTransport;
use forscan_core::transport::vlinker::{VlinkerConfig, VlinkerTransport};
use forscan_core::transport::{discover_serial_ports, AdapterInfo, DetectedPort, Transport};
use forscan_core::uds::dtc::Dtc;
use forscan_core::uds::UdsClient;
use forscan_core::vehicle::mods::{import_mod_spreadsheet, load_mod_catalog, ModDefinition};
use forscan_core::vehicle::modules::{find_module_spec, DiscoveredModule};
use forscan_core::vehicle::pids::FORD_PIDS;
use forscan_core::vehicle::{VehicleIdentity, VehiclePlatform};

pub struct SessionEngine {
    transport: Option<Box<dyn Transport>>,
    pub allow_writes: bool,
    pub vehicle: Option<VehicleIdentity>,
    pub modules: Vec<DiscoveredModule>,
    pub can_fd_warnings: Vec<String>,
    pub mods_catalog: Vec<ModDefinition>,
}

#[derive(Debug, Serialize)]
pub struct SessionStatus {
    pub connected: bool,
    pub allow_writes: bool,
    pub adapter: Option<AdapterInfo>,
    pub battery_voltage: Option<f32>,
    pub vehicle: Option<VehicleIdentity>,
    pub module_count: usize,
    pub loaded_mod_definitions: usize,
}

#[derive(Debug, Serialize)]
pub struct ModPreviewResult {
    pub mod_id: String,
    pub mod_title: String,
    pub option_index: usize,
    pub option_label: String,
    pub target_modules: Vec<String>,
    pub diffs: Vec<AsBuiltDiff>,
    pub safe_mode_locked: bool,
}

#[derive(Debug, Serialize)]
pub struct ModApplyResult {
    pub mod_id: String,
    pub mod_title: String,
    pub option_label: String,
    pub outcomes: Vec<WriteOutcome>,
}

#[derive(Debug, Serialize)]
pub struct PidReading {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub value: f64,
    pub module: String,
    pub did: String,
}

impl SessionEngine {
    pub fn new(allow_writes: bool) -> Self {
        Self {
            transport: None,
            allow_writes,
            vehicle: None,
            modules: Vec::new(),
            can_fd_warnings: Vec::new(),
            mods_catalog: load_mod_catalog(),
        }
    }

    pub fn reload_mods(&mut self) {
        self.mods_catalog = load_mod_catalog();
    }

    pub fn list_ports(&self) -> Vec<DetectedPort> {
        discover_serial_ports()
    }

    pub fn status(&mut self) -> SessionStatus {
        let adapter = self.transport.as_ref().map(|t| t.info().clone());
        let battery_voltage = self
            .transport
            .as_deref_mut()
            .and_then(|t| t.read_battery_voltage().ok());
        SessionStatus {
            connected: self.transport.is_some(),
            allow_writes: self.allow_writes,
            adapter,
            battery_voltage,
            vehicle: self.vehicle.clone(),
            module_count: self.modules.len(),
            loaded_mod_definitions: self.mods_catalog.len(),
        }
    }

    pub fn connect_serial(
        &mut self,
        port_path: String,
        baud_rate: u32,
        target_high_baud: Option<u32>,
    ) -> Result<AdapterInfo> {
        let cfg = VlinkerConfig {
            port_path,
            baud_rate,
            timeout_ms: 2_500,
            target_high_baud,
        };
        let t = VlinkerTransport::connect(cfg)?;
        let info = t.info().clone();
        self.transport = Some(Box::new(t));
        self.vehicle = None;
        self.modules.clear();
        Ok(info)
    }

    pub fn connect_simulator(&mut self, platform: VehiclePlatform) -> AdapterInfo {
        let sim = SimulatorTransport::new(platform);
        let info = sim.info().clone();
        self.transport = Some(Box::new(sim));
        self.vehicle = None;
        self.modules.clear();
        info
    }

    pub fn disconnect(&mut self) {
        self.transport = None;
        self.vehicle = None;
        self.modules.clear();
        self.can_fd_warnings.clear();
    }

    pub fn scan(&mut self, platform_hint: Option<VehiclePlatform>) -> Result<VehicleScanReport> {
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        let report = scan_vehicle(t, platform_hint, |_, _| {})?;
        self.vehicle = Some(report.identity.clone());
        self.modules = report.modules.clone();
        self.can_fd_warnings = report.can_fd_warnings.clone();
        Ok(report)
    }

    pub fn ensure_scanned(&mut self) -> Result<()> {
        if self.modules.is_empty() {
            let _ = self.scan(None)?;
        }
        Ok(())
    }

    pub fn find_module(&self, acronym: &str) -> Result<DiscoveredModule> {
        self.modules
            .iter()
            .find(|m| m.acronym.eq_ignore_ascii_case(acronym))
            .cloned()
            .ok_or_else(|| {
                Error::InvalidResponse(format!(
                    "Module '{acronym}' not found in scanned vehicle network ({} modules online).",
                    self.modules.len()
                ))
            })
    }

    pub fn read_dtcs(&mut self, module_filter: Option<&str>) -> Result<Vec<Dtc>> {
        self.ensure_scanned()?;
        let targets: Vec<DiscoveredModule> = match module_filter {
            Some(m) => vec![self.find_module(m)?],
            None => self.modules.clone(),
        };
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        let mut all = Vec::new();
        for m in targets {
            let mut uds = UdsClient::new(t);
            if let Ok(mut list) = uds.read_dtcs(m.bus, m.tx_id, &m.acronym, 0x8F) {
                all.append(&mut list);
            }
        }
        Ok(all)
    }

    pub fn clear_dtcs(&mut self, module_filter: Option<&str>, confirm_write: bool) -> Result<usize> {
        if !self.allow_writes || !confirm_write {
            return Err(Error::WriteProtected(
                "Clearing DTCs requires both server/CLI write permission (--allow-writes) and confirm_write=true.".into(),
            ));
        }
        self.ensure_scanned()?;
        let targets: Vec<DiscoveredModule> = match module_filter {
            Some(m) => vec![self.find_module(m)?],
            None => self.modules.clone(),
        };
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        let mut cleared = 0;
        for m in targets {
            let mut uds = UdsClient::new(t);
            if uds.clear_dtcs(m.bus, m.tx_id).is_ok() {
                cleared += 1;
            }
        }
        Ok(cleared)
    }

    pub fn search_mods(
        &self,
        platform: Option<VehiclePlatform>,
        query: Option<&str>,
        source: Option<&str>,
    ) -> Vec<ModDefinition> {
        let plat = platform.unwrap_or_else(|| {
            self.vehicle
                .as_ref()
                .map(|v| v.platform)
                .unwrap_or(VehiclePlatform::GenericFord)
        });
        let q = query.unwrap_or("").trim().to_ascii_lowercase();
        let src = source.unwrap_or("").trim().to_ascii_lowercase();

        self.mods_catalog
            .iter()
            .filter(|m| m.applies_to(plat))
            .filter(|m| src.is_empty() || m.source.to_ascii_lowercase().contains(&src))
            .filter(|m| {
                q.is_empty()
                    || m.id.to_ascii_lowercase().contains(&q)
                    || m.title.to_ascii_lowercase().contains(&q)
                    || m.summary.to_ascii_lowercase().contains(&q)
                    || m.note.to_ascii_lowercase().contains(&q)
                    || m.all_modules()
                        .iter()
                        .any(|mo| mo.to_ascii_lowercase().contains(&q))
            })
            .cloned()
            .collect()
    }

    pub fn read_asbuilt(&mut self, module_acronym: &str) -> Result<AsBuiltModuleData> {
        self.ensure_scanned()?;
        let module = self.find_module(module_acronym)?;
        let max_blocks = find_module_spec(&module.acronym)
            .map(|s| s.asbuilt_block_count.max(64))
            .unwrap_or(64);
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        read_module_asbuilt(t, &module, max_blocks)
    }

    pub fn backup_module(&mut self, module_acronym: &str, reason: &str) -> Result<BackupRecord> {
        let data = self.read_asbuilt(module_acronym)?;
        let identity = self.vehicle.clone().ok_or(Error::NotConnected)?;
        save_module_backup(
            &identity.vin,
            &format!("{} {}", identity.model_year, identity.model),
            &data,
            reason,
        )
    }

    pub fn list_backups(&self, vin: Option<&str>) -> Vec<BackupRecord> {
        let filter_vin = vin.or_else(|| self.vehicle.as_ref().map(|v| v.vin.as_str()));
        list_backups(filter_vin)
    }

    pub fn write_asbuilt_from_abt(
        &mut self,
        module_acronym: &str,
        abt_text: &str,
        confirm_write: bool,
        reason: &str,
    ) -> Result<WriteOutcome> {
        let orig = self.read_asbuilt(module_acronym)?;
        let modified = parse_abt(abt_text, module_acronym)?;
        let module = self.find_module(module_acronym)?;
        let identity = self.vehicle.clone().ok_or(Error::NotConnected)?;
        let unlocked = self.allow_writes && confirm_write;
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        safe_write_asbuilt(t, &identity, &module, &orig, &modified, unlocked, reason)
    }

    pub fn preview_mod(&mut self, mod_id: &str, option_index: usize) -> Result<ModPreviewResult> {
        self.ensure_scanned()?;
        let def = self
            .mods_catalog
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(mod_id))
            .cloned()
            .ok_or_else(|| Error::InvalidResponse(format!("Unknown mod_id '{mod_id}'")))?;
        let opt = def
            .options
            .get(option_index)
            .ok_or_else(|| Error::InvalidResponse(format!("Option index {option_index} out of range")))?;

        let target_modules = opt.target_modules();
        let mut originals: HashMap<String, AsBuiltModuleData> = HashMap::new();
        for acronym in &target_modules {
            let data = self.read_asbuilt(acronym)?;
            originals.insert(acronym.clone(), data);
        }

        let (_staged, diffs) = def.stage_option_changes(option_index, &originals)?;
        Ok(ModPreviewResult {
            mod_id: def.id,
            mod_title: def.title,
            option_index,
            option_label: opt.label.clone(),
            target_modules,
            diffs,
            safe_mode_locked: !self.allow_writes,
        })
    }

    pub fn apply_mod(
        &mut self,
        mod_id: &str,
        option_index: usize,
        confirm_write: bool,
    ) -> Result<ModApplyResult> {
        if !self.allow_writes || !confirm_write {
            return Err(Error::WriteProtected(
                "Applying a mod requires both write permission (--allow-writes) and confirm_write=true. Run preview_mod first to inspect exact hex diffs.".into(),
            ));
        }

        self.ensure_scanned()?;
        let def = self
            .mods_catalog
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(mod_id))
            .cloned()
            .ok_or_else(|| Error::InvalidResponse(format!("Unknown mod_id '{mod_id}'")))?;
        let opt = def
            .options
            .get(option_index)
            .ok_or_else(|| Error::InvalidResponse(format!("Option index {option_index} out of range")))?;

        let target_modules = opt.target_modules();
        let mut originals: HashMap<String, AsBuiltModuleData> = HashMap::new();
        for acronym in &target_modules {
            let data = self.read_asbuilt(acronym)?;
            originals.insert(acronym.clone(), data);
        }

        let (staged_map, diffs) = def.stage_option_changes(option_index, &originals)?;
        if diffs.is_empty() {
            return Err(Error::WriteProtected(
                "Target vehicle already matches this mod option (0 bytes changed).".into(),
            ));
        }

        let identity = self.vehicle.clone().ok_or(Error::NotConnected)?;
        let reason = format!("AI/CLI Mod '{}' -> {}", def.title, opt.label);
        let mut outcomes = Vec::new();

        for (acronym, modified) in staged_map {
            let orig = originals.get(&acronym).unwrap();
            let disc = self.find_module(&acronym)?;
            let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
            let out = safe_write_asbuilt(t, &identity, &disc, orig, &modified, true, &reason)?;
            outcomes.push(out);
        }

        Ok(ModApplyResult {
            mod_id: def.id,
            mod_title: def.title,
            option_label: opt.label.clone(),
            outcomes,
        })
    }

    pub fn read_live_pids(&mut self, requested_ids: &[String]) -> Result<Vec<PidReading>> {
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        let mut uds = UdsClient::new(t);
        let mut out = Vec::new();

        let specs: Vec<_> = if requested_ids.is_empty() {
            FORD_PIDS
                .iter()
                .filter(|p| ["rpm", "boost", "coolant_temp", "trans_temp", "batt_v"].contains(&p.id))
                .collect()
        } else {
            FORD_PIDS
                .iter()
                .filter(|p| requested_ids.iter().any(|r| r.eq_ignore_ascii_case(p.id)))
                .collect()
        };

        for spec in specs {
            if let Ok(bytes) = uds.read_did(spec.bus, spec.tx_id, spec.did) {
                if let Some(val) = spec.decode(&bytes) {
                    out.push(PidReading {
                        id: spec.id.to_string(),
                        name: spec.name.to_string(),
                        unit: spec.unit.to_string(),
                        value: (val * 100.0).round() / 100.0,
                        module: spec.module_acronym.to_string(),
                        did: format!("0x{:04X}", spec.did),
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn run_service(
        &mut self,
        procedure_name: &str,
        module_acronym: &str,
        confirm_write: bool,
    ) -> Result<String> {
        self.ensure_scanned()?;
        let proc_id = parse_service_id(procedure_name)?;
        let module = self.find_module(module_acronym)?;
        let unlocked = self.allow_writes && confirm_write;
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        run_service_procedure(t, proc_id, &module, unlocked)
    }

    pub fn send_raw(&mut self, cmd: &str) -> Result<String> {
        let t = self.transport.as_deref_mut().ok_or(Error::NotConnected)?;
        t.send_raw_command(cmd)
    }

    pub fn import_sheet(
        &mut self,
        path: &Path,
        pack_name: &str,
        platform: VehiclePlatform,
    ) -> Result<(String, usize)> {
        let (dest, count) = import_mod_spreadsheet(path, pack_name, platform)?;
        self.reload_mods();
        Ok((dest.display().to_string(), count))
    }

    pub fn list_service_procedures(&self) -> Vec<serde_json::Value> {
        SERVICE_PROCEDURES
            .iter()
            .map(|s| {
                serde_json::json!({
                    "id": format!("{:?}", s.id),
                    "title": s.title,
                    "target_module": s.target_module,
                    "description": s.description,
                    "prerequisites": s.prerequisites,
                    "requires_write_unlock": s.requires_write_unlock,
                    "diesel_only": s.diesel_only,
                })
            })
            .collect()
    }
}

pub fn parse_platform_arg(s: &str) -> Result<VehiclePlatform> {
    match s.trim().to_ascii_lowercase().as_str() {
        "bronco" | "bronco2022" | "bronco2022plus" => Ok(VehiclePlatform::Bronco2022Plus),
        "expedition" | "expedition2026" => Ok(VehiclePlatform::Expedition2026),
        "f150" | "f-150" | "f150_2022plus" => Ok(VehiclePlatform::F150_2022Plus),
        "f250" | "f-250" | "f250_2022plus" => Ok(VehiclePlatform::F250_2022Plus),
        "f450" | "f-450" | "f450_2022plus" => Ok(VehiclePlatform::F450_2022Plus),
        "generic" | "ford" | "all" => Ok(VehiclePlatform::GenericFord),
        other => Err(Error::InvalidResponse(format!(
            "Unknown platform '{other}'. Valid values: bronco, expedition, f150, f250, f450, generic"
        ))),
    }
}

pub fn parse_service_id(name: &str) -> Result<ServiceProcedureId> {
    match name.trim().to_ascii_lowercase().replace(['-', '_'], "").as_str() {
        "softreset" | "modulesoftreset" => Ok(ServiceProcedureId::ModuleSoftReset),
        "hardreset" | "modulehardreset" => Ok(ServiceProcedureId::ModuleHardReset),
        "selftest" | "odst" | "ondemandselftest" => Ok(ServiceProcedureId::OnDemandSelfTest),
        "bms" | "bmsreset" | "bmsbatteryreset" => Ok(ServiceProcedureId::BmsBatteryReset),
        "relearn" | "tirerelearn" | "pcmawdtiresizerelearn" => {
            Ok(ServiceProcedureId::PcmAwdTireSizeRelearn)
        }
        "tpms" | "tpmslearn" | "tpmslearnmode" => Ok(ServiceProcedureId::TpmsLearnMode),
        "epb" | "epbmaintenance" | "epbmaintenancemode" => {
            Ok(ServiceProcedureId::EpbMaintenanceMode)
        }
        "dpf" | "dpfregen" | "dpfstaticregen" => Ok(ServiceProcedureId::DpfStaticRegen),
        other => Err(Error::InvalidResponse(format!(
            "Unknown service procedure '{other}'. Valid: soft_reset, hard_reset, self_test, bms_reset, tire_relearn, tpms_learn, epb_maintenance, dpf_regen"
        ))),
    }
}
