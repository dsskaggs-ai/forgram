//! Central application state, navigation shell, top telemetry bar, and safety confirmation modal.

use std::collections::{HashMap, HashSet, VecDeque};

use egui::{Color32, RichText, ScrollArea, Ui};
use forscan_core::asbuilt::backup::{list_backups, BackupRecord};
use forscan_core::asbuilt::{diff_asbuilt, AsBuiltDiff, AsBuiltModuleData};
use forscan_core::transport::{discover_serial_ports, AdapterInfo, Bus, DetectedPort};
use forscan_core::uds::dtc::Dtc;
use forscan_core::vehicle::mods::{load_mod_catalog, ModCategory, ModDefinition};
use forscan_core::vehicle::modules::DiscoveredModule;
use forscan_core::vehicle::{VehicleIdentity, VehiclePlatform};

use crate::theme;
use crate::views;
use crate::worker::{spawn_worker, WorkerCommand, WorkerEvent, WorkerHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Dashboard,
    Modules,
    FaultCodes,
    EasyTweaks,
    AsBuiltHex,
    LiveTelemetry,
    ServiceFunctions,
    Console,
}

impl ActiveTab {
    pub const ALL: [ActiveTab; 8] = [
        ActiveTab::Dashboard,
        ActiveTab::Modules,
        ActiveTab::FaultCodes,
        ActiveTab::EasyTweaks,
        ActiveTab::AsBuiltHex,
        ActiveTab::LiveTelemetry,
        ActiveTab::ServiceFunctions,
        ActiveTab::Console,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ActiveTab::Dashboard => "Dashboard",
            ActiveTab::Modules => "Modules & Bus",
            ActiveTab::FaultCodes => "Fault Codes (DTC)",
            ActiveTab::EasyTweaks => "Easy Tweaks",
            ActiveTab::AsBuiltHex => "As-Built Hex",
            ActiveTab::LiveTelemetry => "Live Telemetry",
            ActiveTab::ServiceFunctions => "Service Routines",
            ActiveTab::Console => "STN / UDS Console",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            ActiveTab::Dashboard => "◈",
            ActiveTab::Modules => "⊞",
            ActiveTab::FaultCodes => "⚠",
            ActiveTab::EasyTweaks => "✦",
            ActiveTab::AsBuiltHex => "⌘",
            ActiveTab::LiveTelemetry => "∿",
            ActiveTab::ServiceFunctions => "⚙",
            ActiveTab::Console => ">_",
        }
    }
}

/// One module's staged write payload inside a single or multi-module confirmation batch.
#[derive(Debug, Clone)]
pub struct StagedModuleWrite {
    pub module: DiscoveredModule,
    pub original: AsBuiltModuleData,
    pub modified: AsBuiltModuleData,
}

/// Pending safety-gated ECU write awaiting explicit user approval in the confirmation modal.
#[derive(Debug, Clone)]
pub struct PendingWriteConfirmation {
    pub items: Vec<StagedModuleWrite>,
    pub diffs: Vec<AsBuiltDiff>,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct ConsoleEntry {
    pub timestamp: String,
    pub is_tx: bool,
    pub text: String,
}

pub struct ForScanApp {
    pub worker: WorkerHandle,
    pub active_tab: ActiveTab,

    // Connection & Hardware State
    pub detected_ports: Vec<DetectedPort>,
    pub selected_port_idx: usize,
    pub manual_port_path: String,
    pub selected_baud: u32,
    pub enable_high_speed_boost: bool,
    pub selected_sim_platform: VehiclePlatform,

    pub adapter_info: Option<AdapterInfo>,
    pub active_bus: Bus,
    pub battery_voltage: Option<f32>,
    pub write_unlocked: bool,

    // Vehicle & Diagnostic State
    pub vehicle: Option<VehicleIdentity>,
    pub modules: Vec<DiscoveredModule>,
    pub can_fd_warnings: Vec<String>,
    pub dtcs: Vec<Dtc>,
    pub dtc_filter_module: String,
    pub dtc_search: String,

    // Modules View State
    pub module_search: String,

    // As-Built & Easy Tweaks State
    /// Loaded baseline As-Built per module acronym (directly from vehicle).
    pub asbuilt_originals: HashMap<String, AsBuiltModuleData>,
    /// Editable working copy per module acronym.
    pub asbuilt_working: HashMap<String, AsBuiltModuleData>,
    pub asbuilt_selected_module: String,
    pub asbuilt_search: String,
    pub asbuilt_edit_buffers: HashMap<String, String>,

    pub mods_catalog: Vec<ModDefinition>,
    pub mods_search: String,
    pub mods_source_filter: String,
    pub mods_category: Option<ModCategory>,
    pub mods_selected_option: HashMap<String, usize>,
    pub pending_write: Option<PendingWriteConfirmation>,
    pub backups: Vec<BackupRecord>,

    // Live Telemetry State
    pub live_streaming: bool,
    pub selected_pids: HashSet<String>,
    pub pid_history: HashMap<String, VecDeque<[f64; 2]>>,
    pub pid_latest: HashMap<String, f64>,
    pub csv_recording: bool,
    pub csv_buffer: Vec<String>,

    // Service Functions State
    pub service_target_module: String,
    pub service_last_result: Option<String>,

    // Console State
    pub console_input: String,
    pub console_logs: VecDeque<ConsoleEntry>,

    // Busy / Status / Banner State
    pub busy_fraction: Option<f32>,
    pub busy_message: String,
    pub toast_message: Option<(String, bool)>, // (message, is_error)
}

impl ForScanApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let worker = spawn_worker(cc.egui_ctx.clone());
        let ports = discover_serial_ports();
        let initial_path = ports
            .first()
            .map(|p| p.path.clone())
            .unwrap_or_else(|| "/dev/obd-adapter".into());

        let mut selected_pids = HashSet::new();
        for id in ["rpm", "boost", "coolant_temp", "trans_temp", "batt_v"] {
            selected_pids.insert(id.to_string());
        }

        let backups = list_backups(None);

        Self {
            worker,
            active_tab: ActiveTab::Dashboard,
            detected_ports: ports,
            selected_port_idx: 0,
            manual_port_path: initial_path,
            selected_baud: 115_200,
            enable_high_speed_boost: false,
            selected_sim_platform: VehiclePlatform::Bronco2022Plus,
            adapter_info: None,
            active_bus: Bus::HsCan1,
            battery_voltage: None,
            write_unlocked: false,
            vehicle: None,
            modules: Vec::new(),
            can_fd_warnings: Vec::new(),
            dtcs: Vec::new(),
            dtc_filter_module: "ALL".into(),
            dtc_search: String::new(),
            module_search: String::new(),
            asbuilt_originals: HashMap::new(),
            asbuilt_working: HashMap::new(),
            asbuilt_selected_module: "BdyCM".into(),
            asbuilt_search: String::new(),
            asbuilt_edit_buffers: HashMap::new(),
            mods_catalog: load_mod_catalog(),
            mods_search: String::new(),
            mods_source_filter: "ALL".into(),
            mods_category: None,
            mods_selected_option: HashMap::new(),
            pending_write: None,
            backups,
            live_streaming: false,
            selected_pids,
            pid_history: HashMap::new(),
            pid_latest: HashMap::new(),
            csv_recording: false,
            csv_buffer: Vec::new(),
            service_target_module: "BdyCM".into(),
            service_last_result: None,
            console_input: String::new(),
            console_logs: VecDeque::with_capacity(400),
            busy_fraction: None,
            busy_message: String::new(),
            toast_message: None,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.adapter_info.is_some()
    }

    pub fn current_platform(&self) -> VehiclePlatform {
        self.vehicle
            .as_ref()
            .map(|v| v.platform)
            .unwrap_or(self.selected_sim_platform)
    }

    pub fn refresh_ports(&mut self) {
        self.detected_ports = discover_serial_ports();
        if let Some(first) = self.detected_ports.first() {
            self.selected_port_idx = 0;
            self.manual_port_path = first.path.clone();
        }
    }

    pub fn send_cmd(&mut self, cmd: WorkerCommand) {
        let _ = self.worker.tx.send(cmd);
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast_message = Some((msg.into(), is_error));
    }

    pub fn find_module(&self, acronym: &str) -> Option<&DiscoveredModule> {
        self.modules
            .iter()
            .find(|m| m.acronym.eq_ignore_ascii_case(acronym))
    }

    pub fn stage_write_confirmation(
        &mut self,
        module: DiscoveredModule,
        original: AsBuiltModuleData,
        modified: AsBuiltModuleData,
        reason: String,
    ) {
        let diffs = diff_asbuilt(&original, &modified);
        if diffs.is_empty() {
            self.set_toast("No changes detected compared to the vehicle's current As-Built data.", false);
            return;
        }
        self.pending_write = Some(PendingWriteConfirmation {
            items: vec![StagedModuleWrite {
                module,
                original,
                modified,
            }],
            diffs,
            reason,
        });
    }

    pub fn stage_multi_module_write(
        &mut self,
        items: Vec<StagedModuleWrite>,
        diffs: Vec<AsBuiltDiff>,
        reason: String,
    ) {
        if diffs.is_empty() || items.is_empty() {
            self.set_toast("No changes detected compared to the vehicle's current As-Built data.", false);
            return;
        }
        self.pending_write = Some(PendingWriteConfirmation {
            items,
            diffs,
            reason,
        });
    }

    pub fn reload_mods_catalog(&mut self) {
        self.mods_catalog = load_mod_catalog();
    }

    fn drain_worker_events(&mut self) {
        while let Ok(evt) = self.worker.rx.try_recv() {
            match evt {
                WorkerEvent::Connected {
                    info,
                    voltage,
                    active_bus,
                } => {
                    let is_sim = info.is_simulator;
                    self.adapter_info = Some(info);
                    self.battery_voltage = Some(voltage);
                    self.active_bus = active_bus;
                    self.busy_fraction = None;
                    self.set_toast("Adapter connected — scanning vehicle network...", false);

                    let hint = if is_sim {
                        Some(self.selected_sim_platform)
                    } else {
                        None
                    };
                    self.send_cmd(WorkerCommand::ScanVehicle {
                        platform_hint: hint,
                    });
                }
                WorkerEvent::Disconnected => {
                    self.adapter_info = None;
                    self.vehicle = None;
                    self.modules.clear();
                    self.dtcs.clear();
                    self.can_fd_warnings.clear();
                    self.asbuilt_originals.clear();
                    self.asbuilt_working.clear();
                    self.asbuilt_edit_buffers.clear();
                    self.live_streaming = false;
                    self.busy_fraction = None;
                    self.set_toast("Disconnected from adapter.", false);
                }
                WorkerEvent::Progress { fraction, message } => {
                    self.busy_fraction = Some(fraction);
                    self.busy_message = message;
                }
                WorkerEvent::VoltageUpdated(v) => {
                    self.battery_voltage = Some(v);
                }
                WorkerEvent::VehicleScanned(report) => {
                    self.busy_fraction = None;
                    self.battery_voltage = Some(report.battery_voltage);
                    let vin = report.identity.vin.clone();
                    let mod_count = report.modules.len();
                    let mods_clone = report.modules.clone();
                    self.vehicle = Some(report.identity);
                    self.modules = report.modules;
                    self.can_fd_warnings = report.can_fd_warnings;
                    self.backups = list_backups(Some(&vin));
                    self.set_toast(
                        format!("Vehicle identified — {mod_count} ECU modules online."),
                        false,
                    );
                    // Automatically scan DTCs & preload popular Livnitup/Bronco6G As-Built modules!
                    self.send_cmd(WorkerCommand::ScanAllDtcs {
                        modules: mods_clone.clone(),
                    });
                    for acronym in ["BdyCM", "IPC", "APIM", "SCCM", "ABS", "DDM", "PDM", "ACM", "IPMA"] {
                        if let Some(m) = mods_clone.iter().find(|m| m.acronym == acronym).cloned() {
                            self.send_cmd(WorkerCommand::ReadAsBuilt { module: m });
                        }
                    }
                }
                WorkerEvent::DtcsScanned(dtcs) => {
                    self.busy_fraction = None;
                    // Update per-module counts
                    for m in &mut self.modules {
                        m.dtc_count = dtcs.iter().filter(|d| d.module == m.acronym).count();
                    }
                    self.dtcs = dtcs;
                }
                WorkerEvent::DtcsCleared { cleared_modules } => {
                    self.busy_fraction = None;
                    self.set_toast(
                        format!("Cleared DTCs across {cleared_modules} module(s). Re-scanning..."),
                        false,
                    );
                    let mods = self.modules.clone();
                    self.send_cmd(WorkerCommand::ScanAllDtcs { modules: mods });
                }
                WorkerEvent::AsBuiltLoaded {
                    module_acronym,
                    data,
                } => {
                    self.busy_fraction = None;
                    self.asbuilt_originals
                        .insert(module_acronym.clone(), data.clone());
                    self.asbuilt_working
                        .insert(module_acronym.clone(), data.clone());
                    for line in &data.lines {
                        self.asbuilt_edit_buffers
                            .insert(line.address(), line.formatted_hex());
                    }
                }
                WorkerEvent::AsBuiltWritten {
                    module_acronym,
                    outcome,
                    updated_data,
                } => {
                    self.busy_fraction = None;
                    self.asbuilt_originals
                        .insert(module_acronym.clone(), updated_data.clone());
                    self.asbuilt_working
                        .insert(module_acronym.clone(), updated_data.clone());
                    for line in &updated_data.lines {
                        self.asbuilt_edit_buffers
                            .insert(line.address(), line.formatted_hex());
                    }
                    if let Some(v) = &self.vehicle {
                        self.backups = list_backups(Some(&v.vin));
                    }
                    self.set_toast(
                        format!(
                            "Verified write to {module_acronym}! {} block(s) updated. Auto-backup saved to {}",
                            outcome.blocks_written.len(),
                            outcome.backup.abt_path.display()
                        ),
                        false,
                    );
                }
                WorkerEvent::BackupSaved(rec) => {
                    self.busy_fraction = None;
                    self.set_toast(
                        format!("Backup saved: {}", rec.abt_path.display()),
                        false,
                    );
                    if let Some(v) = &self.vehicle {
                        self.backups = list_backups(Some(&v.vin));
                    }
                }
                WorkerEvent::ServiceCompleted { message } => {
                    self.busy_fraction = None;
                    self.service_last_result = Some(message.clone());
                    self.set_toast(message, false);
                }
                WorkerEvent::LiveSample {
                    timestamp_secs,
                    values,
                } => {
                    let mut csv_row = vec![format!("{timestamp_secs:.2}")];
                    for (id, val) in values {
                        self.pid_latest.insert(id.clone(), val);
                        let buf = self
                            .pid_history
                            .entry(id.clone())
                            .or_insert_with(|| VecDeque::with_capacity(300));
                        buf.push_back([timestamp_secs, val]);
                        while buf.len() > 260 {
                            buf.pop_front();
                        }
                        csv_row.push(format!("{id}={val:.2}"));
                    }
                    if self.csv_recording {
                        self.csv_buffer.push(csv_row.join(","));
                    }
                }
                WorkerEvent::ConsoleLog { is_tx, text } => {
                    let ts = chrono::Local::now().format("%H:%M:%S%.3f").to_string();
                    self.console_logs.push_back(ConsoleEntry {
                        timestamp: ts,
                        is_tx,
                        text,
                    });
                    while self.console_logs.len() > 400 {
                        self.console_logs.pop_front();
                    }
                }
                WorkerEvent::Error(err) => {
                    self.busy_fraction = None;
                    self.set_toast(err, true);
                }
            }
        }
    }

    fn render_top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Forgram")
                    .size(18.0)
                    .strong()
                    .color(Color32::WHITE),
            );
            ui.label(
                RichText::new("Native Linux • Rust")
                    .size(11.5)
                    .color(theme::CYAN_ACCENT),
            );
            ui.separator();

            // Connection pill
            if let Some(info) = &self.adapter_info {
                let (fg, bg) = if info.is_simulator {
                    (theme::CYAN_ACCENT, theme::FORD_BLUE_DIM)
                } else {
                    (theme::OK_GREEN, theme::OK_GREEN_BG)
                };
                theme::pill(
                    ui,
                    format!("● {} ({} bps)", info.name, info.baud_rate),
                    fg,
                    bg,
                );
                theme::pill(
                    ui,
                    self.active_bus.short_label(),
                    theme::TEXT_PRIMARY,
                    theme::BG_CARD_ALT,
                );
            } else {
                theme::pill(ui, "○ Disconnected", theme::TEXT_MUTED, theme::BG_CARD_ALT);
            }

            // Battery voltage pill (click to refresh live ATRV reading)
            if let Some(v) = self.battery_voltage {
                let (fg, bg) = if v >= 12.4 {
                    (theme::OK_GREEN, theme::OK_GREEN_BG)
                } else if v >= 12.1 {
                    (theme::WARN_AMBER, theme::WARN_AMBER_BG)
                } else {
                    (theme::DANGER_RED, theme::DANGER_RED_BG)
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(format!("⚡ {v:.2}V")).color(fg).size(11.5).strong())
                            .fill(bg)
                            .stroke(egui::Stroke::new(1.0_f32, fg.linear_multiply(0.65)))
                            .corner_radius(egui::CornerRadius::same(12)),
                    )
                    .on_hover_text("Click to re-read live OBD-II pin 16 battery voltage (ATRV)")
                    .clicked()
                {
                    self.send_cmd(WorkerCommand::PollVoltage);
                }
            }

            // Right-aligned Safety Write Lock toggle
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (btn_text, fill) = if self.write_unlocked {
                    ("🔓 PROGRAMMING ARMED", theme::DANGER_RED)
                } else {
                    ("🔒 READ-ONLY SAFE MODE", theme::BG_CARD_ALT)
                };
                let resp = ui.add(
                    egui::Button::new(RichText::new(btn_text).color(Color32::WHITE).size(12.0).strong())
                        .fill(fill)
                        .corner_radius(egui::CornerRadius::same(14)),
                );
                if resp.clicked() {
                    self.write_unlocked = !self.write_unlocked;
                    if self.write_unlocked {
                        self.set_toast(
                            "Programming Mode unlocked. All ECU writes still require diff review & automatic backup.",
                            false,
                        );
                    } else {
                        self.set_toast("Read-Only Safe Mode enabled — ECU writes blocked.", false);
                    }
                }
                resp.on_hover_text(
                    "Protects your vehicle from accidental ECU writes. Unlock when you are ready to program As-Built changes or run write service routines.",
                );
            });
        });
    }

    fn render_sidebar(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        for tab in ActiveTab::ALL {
            let selected = self.active_tab == tab;
            let fill = if selected {
                theme::FORD_BLUE_DIM
            } else {
                Color32::TRANSPARENT
            };
            let stroke = if selected {
                egui::Stroke::new(1.0_f32, theme::FORD_BLUE)
            } else {
                egui::Stroke::NONE
            };

            let mut label = format!("{}  {}", tab.icon(), tab.label());
            if tab == ActiveTab::FaultCodes && !self.dtcs.is_empty() {
                label = format!("{label}  ({})", self.dtcs.len());
            } else if tab == ActiveTab::Modules && !self.modules.is_empty() {
                label = format!("{label}  ({})", self.modules.len());
            }

            let text_color = if selected {
                Color32::WHITE
            } else if tab == ActiveTab::FaultCodes && !self.dtcs.is_empty() {
                theme::WARN_AMBER
            } else {
                theme::TEXT_MUTED
            };

            let btn = egui::Button::new(RichText::new(label).color(text_color).size(13.5))
                .fill(fill)
                .stroke(stroke)
                .min_size(egui::vec2(ui.available_width(), 36.0))
                .corner_radius(egui::CornerRadius::same(8));

            if ui.add(btn).clicked() {
                self.active_tab = tab;
            }
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(8.0);
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new("Vehicle Context")
                        .size(11.0)
                        .color(theme::TEXT_MUTED)
                        .strong(),
                );
                if let Some(v) = &self.vehicle {
                    ui.label(
                        RichText::new(format!("{} {}", v.model_year, v.model))
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.label(RichText::new(&v.engine).size(11.5).color(theme::TEXT_MUTED));
                    ui.label(
                        RichText::new(&v.vin)
                            .monospace()
                            .size(11.0)
                            .color(theme::CYAN_ACCENT),
                    );
                } else {
                    ui.label(
                        RichText::new("No vehicle scanned")
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new("Connect vLinker FS or launch Bench Simulator")
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );
                }
            });
        });
    }

    fn render_write_confirmation_modal(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_write.clone() else {
            return;
        };

        let mut close_modal = false;
        let mut execute_write = false;

        egui::Window::new("⚠ Confirm ECU Reprogramming (UDS 0x2E)")
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(700.0)
            .show(ctx, |ui| {
                let target_summary = pending
                    .items
                    .iter()
                    .map(|it| format!("{} (0x{:03X} on {})", it.module.acronym, it.module.tx_id, it.module.bus.short_label()))
                    .collect::<Vec<_>>()
                    .join("  +  ");
                ui.label(
                    RichText::new(format!("Target Module(s): {target_summary}"))
                        .strong()
                        .size(14.5)
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new(format!("Reason: {}", pending.reason))
                        .color(theme::TEXT_MUTED),
                );

                ui.add_space(6.0);

                // Safety checklist banner
                let voltage = self.battery_voltage.unwrap_or(12.6);
                let low_v = voltage < forscan_core::service::MIN_PROGRAMMING_VOLTAGE;
                theme::banner_frame(
                    if low_v {
                        theme::DANGER_RED_BG
                    } else {
                        theme::OK_GREEN_BG
                    },
                    if low_v {
                        theme::DANGER_RED
                    } else {
                        theme::OK_GREEN
                    },
                )
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "✓ Mandatory Pre-Write Backup: Will auto-save .abt backup(s) for {} module(s) before transmitting\n{} Battery Voltage: {:.2}V (minimum 12.10V required)\n✓ Post-Write Verification: Automatic UDS 0x22 read-back verification enabled",
                            pending.items.len(),
                            if low_v { "✗" } else { "✓" },
                            voltage
                        ))
                        .size(12.0)
                        .color(Color32::WHITE),
                    );
                });

                if !self.write_unlocked {
                    ui.add_space(6.0);
                    theme::banner_frame(theme::WARN_AMBER_BG, theme::WARN_AMBER).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("🔒 Read-Only Safe Mode is active. Unlock Programming Mode to write:")
                                    .color(theme::WARN_AMBER)
                                    .strong(),
                            );
                            if ui.button("Unlock Now").clicked() {
                                self.write_unlocked = true;
                            }
                        });
                    });
                }

                ui.add_space(8.0);
                ui.label(RichText::new("Exact Byte Diff Preview (Auto-Checksummed):").strong());
                ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    egui::Grid::new("write_diff_grid")
                        .striped(true)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Module").strong());
                            ui.label(RichText::new("Address").strong());
                            ui.label(RichText::new("UDS DID").strong());
                            ui.label(RichText::new("Before (Vehicle)").strong());
                            ui.label(RichText::new("After (New)").strong());
                            ui.end_row();

                            for d in &pending.diffs {
                                ui.label(RichText::new(&d.module_acronym).strong().color(theme::CYAN_ACCENT));
                                ui.label(
                                    RichText::new(format!(
                                        "{:03X}-{:02}-{:02}",
                                        d.module_id, d.block, d.line
                                    ))
                                    .monospace()
                                    .strong(),
                                );
                                ui.label(RichText::new(format!("0x{:04X}", d.did)).monospace());
                                ui.label(
                                    RichText::new(&d.before_hex)
                                        .monospace()
                                        .color(theme::TEXT_MUTED),
                                );
                                ui.label(
                                    RichText::new(&d.after_hex)
                                        .monospace()
                                        .color(theme::OK_GREEN)
                                        .strong(),
                                );
                                ui.end_row();
                            }
                        });
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        close_modal = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled_ui(self.write_unlocked && !low_v, |ui| {
                            if theme::danger_button(ui, "Backup & Write to ECU").clicked() {
                                execute_write = true;
                                close_modal = true;
                            }
                        });
                    });
                });
            });

        if execute_write {
            if let Some(identity) = self.vehicle.clone() {
                for item in pending.items {
                    self.send_cmd(WorkerCommand::WriteAsBuilt {
                        identity: identity.clone(),
                        module: item.module,
                        original: item.original,
                        modified: item.modified,
                        write_unlocked: self.write_unlocked,
                        reason: pending.reason.clone(),
                    });
                }
            }
        }
        if close_modal {
            self.pending_write = None;
        }
    }
}



impl eframe::App for ForScanApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_worker_events();

        // Top Bar
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_PANEL)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui);
            });

        // Bottom Status / Progress / Toast Bar
        egui::TopBottomPanel::bottom("bottom_bar")
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_PANEL)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(frac) = self.busy_fraction {
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .desired_width(180.0)
                                .animate(true),
                        );
                        ui.label(
                            RichText::new(&self.busy_message)
                                .size(12.0)
                                .color(theme::CYAN_ACCENT),
                        );
                    } else if let Some((msg, is_err)) = &self.toast_message {
                        let color = if *is_err {
                            theme::DANGER_RED
                        } else {
                            theme::OK_GREEN
                        };
                        ui.label(RichText::new(msg).size(12.0).color(color));
                    } else {
                        ui.label(
                            RichText::new("Ready — Vgate vLinker FS USB (HS/MS/HS2-CAN Auto-Switch) • 2022+ Bronco / Expedition / F-150 / F-250 / F-450")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                });
            });

        // Left Navigation Sidebar
        egui::SidePanel::left("nav_sidebar")
            .resizable(false)
            .exact_width(210.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_PANEL)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(10, 10)),
            )
            .show(ctx, |ui| {
                self.render_sidebar(ui);
            });

        // Main Workspace Content
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_DEEP)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| match self.active_tab {
                ActiveTab::Dashboard => views::dashboard::show(self, ui),
                ActiveTab::Modules => views::modules::show(self, ui),
                ActiveTab::FaultCodes => views::dtc::show(self, ui),
                ActiveTab::EasyTweaks => views::mods::show(self, ui),
                ActiveTab::AsBuiltHex => views::asbuilt::show(self, ui),
                ActiveTab::LiveTelemetry => views::live_data::show(self, ui),
                ActiveTab::ServiceFunctions => views::service::show(self, ui),
                ActiveTab::Console => views::console::show(self, ui),
            });

        // Safety Write Confirmation Modal
        self.render_write_confirmation_modal(ctx);
    }
}
