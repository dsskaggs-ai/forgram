//! Dedicated background worker thread for all serial, UDS, and live telemetry I/O.
//!
//! Ensures the native Linux GUI never stutters or freezes while scanning modules,
//! talking to the Vgate vLinker FS USB adapter, or streaming live PIDs.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use forscan_core::asbuilt::backup::BackupRecord;
use forscan_core::asbuilt::AsBuiltModuleData;
use forscan_core::service::{
    read_module_asbuilt, run_service_procedure, safe_write_asbuilt, scan_vehicle,
    ServiceProcedureId, VehicleScanReport, WriteOutcome,
};
use forscan_core::transport::simulator::SimulatorTransport;
use forscan_core::transport::vlinker::{VlinkerConfig, VlinkerTransport};
use forscan_core::transport::{AdapterInfo, Bus, Transport};
use forscan_core::uds::dtc::Dtc;
use forscan_core::uds::UdsClient;
use forscan_core::vehicle::modules::{find_module_spec, DiscoveredModule};
use forscan_core::vehicle::pids::FORD_PIDS;
use forscan_core::vehicle::{VehicleIdentity, VehiclePlatform};

#[derive(Debug, Clone)]
pub enum WorkerCommand {
    ConnectSerial {
        port_path: String,
        baud_rate: u32,
        target_high_baud: Option<u32>,
    },
    ConnectSimulator {
        platform: VehiclePlatform,
    },
    Disconnect,
    ScanVehicle {
        platform_hint: Option<VehiclePlatform>,
    },
    ScanAllDtcs {
        modules: Vec<DiscoveredModule>,
    },
    ClearDtcs {
        modules: Vec<DiscoveredModule>,
    },
    ReadAsBuilt {
        module: DiscoveredModule,
    },
    WriteAsBuilt {
        identity: VehicleIdentity,
        module: DiscoveredModule,
        original: AsBuiltModuleData,
        modified: AsBuiltModuleData,
        write_unlocked: bool,
        reason: String,
    },
    BackupModule {
        identity: VehicleIdentity,
        module: DiscoveredModule,
    },
    RunService {
        procedure: ServiceProcedureId,
        module: DiscoveredModule,
        write_unlocked: bool,
    },
    SetLiveStreaming {
        enabled: bool,
        pid_ids: Vec<String>,
    },
    RawCommand {
        cmd: String,
    },
    PollVoltage,
}

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    Connected {
        info: AdapterInfo,
        voltage: f32,
        active_bus: Bus,
    },
    Disconnected,
    Progress {
        fraction: f32,
        message: String,
    },
    VoltageUpdated(f32),
    VehicleScanned(VehicleScanReport),
    DtcsScanned(Vec<Dtc>),
    DtcsCleared {
        cleared_modules: usize,
    },
    AsBuiltLoaded {
        module_acronym: String,
        data: AsBuiltModuleData,
    },
    AsBuiltWritten {
        module_acronym: String,
        outcome: WriteOutcome,
        updated_data: AsBuiltModuleData,
    },
    BackupSaved(BackupRecord),
    ServiceCompleted {
        message: String,
    },
    LiveSample {
        timestamp_secs: f64,
        values: Vec<(String, f64)>,
    },
    ConsoleLog {
        is_tx: bool,
        text: String,
    },
    Error(String),
}

pub struct WorkerHandle {
    pub tx: Sender<WorkerCommand>,
    pub rx: Receiver<WorkerEvent>,
}

pub fn spawn_worker(ctx: egui::Context) -> WorkerHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
    let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();

    thread::spawn(move || {
        let mut transport: Option<Box<dyn Transport>> = None;
        let mut live_streaming = false;
        let mut live_pids: Vec<String> = Vec::new();
        let stream_epoch = Instant::now();
        let mut last_poll = Instant::now();

        let emit = |evt: WorkerEvent| {
            let _ = evt_tx.send(evt);
            ctx.request_repaint();
        };

        loop {
            let recv_timeout = if live_streaming && transport.is_some() {
                Duration::from_millis(60)
            } else {
                Duration::from_millis(150)
            };

            match cmd_rx.recv_timeout(recv_timeout) {
                Ok(cmd) => match cmd {
                    WorkerCommand::ConnectSerial {
                        port_path,
                        baud_rate,
                        target_high_baud,
                    } => {
                        live_streaming = false;
                        emit(WorkerEvent::Progress {
                            fraction: 0.25,
                            message: format!("Opening {port_path} @ {baud_rate} bps..."),
                        });
                        emit(WorkerEvent::ConsoleLog {
                            is_tx: true,
                            text: format!("CONNECT {port_path} ({baud_rate} bps)"),
                        });
                        let cfg = VlinkerConfig {
                            port_path: port_path.clone(),
                            baud_rate,
                            timeout_ms: 2_500,
                            target_high_baud,
                        };
                        match VlinkerTransport::connect(cfg) {
                            Ok(mut t) => {
                                let info = t.info().clone();
                                let voltage = t.read_battery_voltage().unwrap_or(12.6);
                                let bus = t.active_bus();
                                emit(WorkerEvent::ConsoleLog {
                                    is_tx: false,
                                    text: format!(
                                        "Connected: {} | FW: {} | STN: {} | {:.2}V",
                                        info.name,
                                        info.firmware,
                                        info.stn_version.as_deref().unwrap_or("N/A"),
                                        voltage
                                    ),
                                });
                                transport = Some(Box::new(t));
                                emit(WorkerEvent::Connected {
                                    info,
                                    voltage,
                                    active_bus: bus,
                                });
                            }
                            Err(e) => {
                                emit(WorkerEvent::ConsoleLog {
                                    is_tx: false,
                                    text: format!("ERR: {e}"),
                                });
                                emit(WorkerEvent::Error(e.to_string()));
                            }
                        }
                    }

                    WorkerCommand::ConnectSimulator { platform } => {
                        live_streaming = false;
                        let mut sim = SimulatorTransport::new(platform);
                        let info = sim.info().clone();
                        let voltage = sim.read_battery_voltage().unwrap_or(12.68);
                        let bus = sim.active_bus();
                        emit(WorkerEvent::ConsoleLog {
                            is_tx: false,
                            text: format!("Bench Simulator active: {}", platform.display_name()),
                        });
                        transport = Some(Box::new(sim));
                        emit(WorkerEvent::Connected {
                            info,
                            voltage,
                            active_bus: bus,
                        });
                    }

                    WorkerCommand::Disconnect => {
                        live_streaming = false;
                        transport = None;
                        emit(WorkerEvent::ConsoleLog {
                            is_tx: false,
                            text: "Adapter disconnected.".into(),
                        });
                        emit(WorkerEvent::Disconnected);
                    }

                    WorkerCommand::ScanVehicle { platform_hint } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Connect an adapter or Bench Simulator first.".into()));
                            continue;
                        };
                        let res = scan_vehicle(t, platform_hint, |frac, msg| {
                            emit(WorkerEvent::Progress {
                                fraction: frac,
                                message: msg.to_string(),
                            });
                        });
                        match res {
                            Ok(report) => {
                                emit(WorkerEvent::ConsoleLog {
                                    is_tx: false,
                                    text: format!(
                                        "Vehicle scanned: {} {} (VIN {}) — {} modules discovered",
                                        report.identity.model_year,
                                        report.identity.model,
                                        report.identity.vin,
                                        report.modules.len()
                                    ),
                                });
                                emit(WorkerEvent::VehicleScanned(report));
                            }
                            Err(e) => emit(WorkerEvent::Error(e.to_string())),
                        }
                    }

                    WorkerCommand::ScanAllDtcs { modules } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Adapter not connected.".into()));
                            continue;
                        };
                        let mut all_dtcs = Vec::new();
                        let total = modules.len().max(1);
                        for (i, m) in modules.iter().enumerate() {
                            emit(WorkerEvent::Progress {
                                fraction: (i + 1) as f32 / total as f32,
                                message: format!("Reading DTCs from {} (0x{:03X})...", m.acronym, m.tx_id),
                            });
                            let mut uds = UdsClient::new(t);
                            if let Ok(mut list) = uds.read_dtcs(m.bus, m.tx_id, &m.acronym, 0x8F) {
                                all_dtcs.append(&mut list);
                            }
                        }
                        emit(WorkerEvent::ConsoleLog {
                            is_tx: false,
                            text: format!("DTC scan finished: {} total code(s) found.", all_dtcs.len()),
                        });
                        emit(WorkerEvent::DtcsScanned(all_dtcs));
                    }

                    WorkerCommand::ClearDtcs { modules } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Adapter not connected.".into()));
                            continue;
                        };
                        let mut cleared = 0usize;
                        let total = modules.len().max(1);
                        for (i, m) in modules.iter().enumerate() {
                            emit(WorkerEvent::Progress {
                                fraction: (i + 1) as f32 / total as f32,
                                message: format!("Clearing DTCs in {}...", m.acronym),
                            });
                            let mut uds = UdsClient::new(t);
                            if uds.clear_dtcs(m.bus, m.tx_id).is_ok() {
                                cleared += 1;
                            }
                        }
                        emit(WorkerEvent::ConsoleLog {
                            is_tx: true,
                            text: format!("UDS 0x14 ClearDTC sent to {cleared} module(s)."),
                        });
                        emit(WorkerEvent::DtcsCleared {
                            cleared_modules: cleared,
                        });
                    }

                    WorkerCommand::ReadAsBuilt { module } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Adapter not connected.".into()));
                            continue;
                        };
                        let max_blocks = find_module_spec(&module.acronym)
                            .map(|s| s.asbuilt_block_count.max(64))
                            .unwrap_or(64);
                        emit(WorkerEvent::Progress {
                            fraction: 0.35,
                            message: format!("Reading As-Built DIDs from {} (0x{:03X})...", module.acronym, module.tx_id),
                        });
                        match read_module_asbuilt(t, &module, max_blocks) {
                            Ok(data) => {
                                emit(WorkerEvent::ConsoleLog {
                                    is_tx: false,
                                    text: format!(
                                        "Loaded {} As-Built line(s) from {}",
                                        data.lines.len(),
                                        module.acronym
                                    ),
                                });
                                emit(WorkerEvent::AsBuiltLoaded {
                                    module_acronym: module.acronym,
                                    data,
                                });
                            }
                            Err(e) => emit(WorkerEvent::Error(e.to_string())),
                        }
                    }

                    WorkerCommand::WriteAsBuilt {
                        identity,
                        module,
                        original,
                        modified,
                        write_unlocked,
                        reason,
                    } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Adapter not connected.".into()));
                            continue;
                        };
                        emit(WorkerEvent::Progress {
                            fraction: 0.30,
                            message: format!("Saving mandatory backup & writing {}...", module.acronym),
                        });
                        match safe_write_asbuilt(
                            t,
                            &identity,
                            &module,
                            &original,
                            &modified,
                            write_unlocked,
                            &reason,
                        ) {
                            Ok(outcome) => {
                                emit(WorkerEvent::ConsoleLog {
                                    is_tx: true,
                                    text: format!(
                                        "WRITE OK {} ({} block(s) verified) | Backup: {}",
                                        module.acronym,
                                        outcome.blocks_written.len(),
                                        outcome.backup.abt_path.display()
                                    ),
                                });
                                emit(WorkerEvent::AsBuiltWritten {
                                    module_acronym: module.acronym,
                                    outcome,
                                    updated_data: modified,
                                });
                            }
                            Err(e) => emit(WorkerEvent::Error(e.to_string())),
                        }
                    }

                    WorkerCommand::BackupModule { identity, module } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Adapter not connected.".into()));
                            continue;
                        };
                        let max_blocks = find_module_spec(&module.acronym)
                            .map(|s| s.asbuilt_block_count.max(64))
                            .unwrap_or(64);
                        emit(WorkerEvent::Progress {
                            fraction: 0.4,
                            message: format!("Backing up {} As-Built...", module.acronym),
                        });
                        match read_module_asbuilt(t, &module, max_blocks).and_then(|data| {
                            forscan_core::asbuilt::backup::save_module_backup(
                                &identity.vin,
                                &format!("{} {}", identity.model_year, identity.model),
                                &data,
                                "Manual user backup",
                            )
                        }) {
                            Ok(rec) => {
                                emit(WorkerEvent::ConsoleLog {
                                    is_tx: false,
                                    text: format!("Saved backup: {}", rec.abt_path.display()),
                                });
                                emit(WorkerEvent::BackupSaved(rec));
                            }
                            Err(e) => emit(WorkerEvent::Error(e.to_string())),
                        }
                    }

                    WorkerCommand::RunService {
                        procedure,
                        module,
                        write_unlocked,
                    } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Adapter not connected.".into()));
                            continue;
                        };
                        emit(WorkerEvent::Progress {
                            fraction: 0.5,
                            message: format!("Running service routine on {}...", module.acronym),
                        });
                        match run_service_procedure(t, procedure, &module, write_unlocked) {
                            Ok(msg) => {
                                emit(WorkerEvent::ConsoleLog {
                                    is_tx: false,
                                    text: format!("SERVICE OK: {msg}"),
                                });
                                emit(WorkerEvent::ServiceCompleted { message: msg });
                            }
                            Err(e) => emit(WorkerEvent::Error(e.to_string())),
                        }
                    }

                    WorkerCommand::SetLiveStreaming { enabled, pid_ids } => {
                        live_streaming = enabled;
                        live_pids = pid_ids;
                    }

                    WorkerCommand::RawCommand { cmd } => {
                        let Some(t) = transport.as_deref_mut() else {
                            emit(WorkerEvent::Error("Adapter not connected.".into()));
                            continue;
                        };
                        emit(WorkerEvent::ConsoleLog {
                            is_tx: true,
                            text: cmd.clone(),
                        });
                        match t.send_raw_command(&cmd) {
                            Ok(resp) => emit(WorkerEvent::ConsoleLog {
                                is_tx: false,
                                text: resp,
                            }),
                            Err(e) => emit(WorkerEvent::ConsoleLog {
                                is_tx: false,
                                text: format!("ERR: {e}"),
                            }),
                        }
                    }

                    WorkerCommand::PollVoltage => {
                        if let Some(t) = transport.as_deref_mut() {
                            if let Ok(v) = t.read_battery_voltage() {
                                emit(WorkerEvent::VoltageUpdated(v));
                            }
                        }
                    }
                },
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // Periodic live PID sampling while streaming is enabled
                    if live_streaming && last_poll.elapsed() >= Duration::from_millis(120) {
                        if let Some(t) = transport.as_deref_mut() {
                            let mut samples = Vec::new();
                            let mut uds = UdsClient::new(t);
                            for pid_id in &live_pids {
                                if let Some(spec) = FORD_PIDS.iter().find(|p| p.id == pid_id) {
                                    if let Ok(bytes) = uds.read_did(spec.bus, spec.tx_id, spec.did) {
                                        if let Some(val) = spec.decode(&bytes) {
                                            samples.push((pid_id.clone(), val));
                                        }
                                    }
                                }
                            }
                            if !samples.is_empty() {
                                emit(WorkerEvent::LiveSample {
                                    timestamp_secs: stream_epoch.elapsed().as_secs_f64(),
                                    values: samples,
                                });
                            }
                            last_poll = Instant::now();
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    WorkerHandle {
        tx: cmd_tx,
        rx: evt_rx,
    }
}
