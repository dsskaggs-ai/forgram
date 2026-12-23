mod api;
mod mcp;
mod session;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use serde::Serialize;

use forscan_core::vehicle::pids::FORD_PIDS;
use session::{parse_platform_arg, SessionEngine};

#[derive(Parser)]
#[command(
    name = "forgram-cli",
    version,
    about = "Forgram toolkit for Linux Ford diagnostics and As-Built programming with Vgate vLinker FS USB. Independent project built with respect for FORScan and its team."
)]
struct Cli {
    /// Emit machine-readable JSON output for AI agents and scripts
    #[arg(long, global = true)]
    json: bool,

    /// Serial port for Vgate vLinker FS USB (e.g. /dev/obd-adapter or /dev/ttyUSB0)
    #[arg(long, global = true, default_value = "/dev/obd-adapter")]
    port: String,

    /// Initial serial baud rate
    #[arg(long, global = true, default_value_t = 115_200)]
    baud: u32,

    /// Use the built-in Bench Simulator instead of physical USB hardware (bronco, expedition, f150, f250, f450)
    #[arg(long, global = true)]
    sim: Option<String>,

    /// Unlock ECU write operations (Safe Read-Only Mode is active unless this flag is set)
    #[arg(long, global = true)]
    allow_writes: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Discover connected Linux USB serial / Vgate vLinker FS ports
    Ports,

    /// Scan vehicle VIN and all online ECU modules across HS-CAN1 / HS-CAN2 / MS-CAN
    Scan,

    /// Read or clear Diagnostic Trouble Codes (DTCs)
    Dtc {
        #[command(subcommand)]
        action: DtcAction,
    },

    /// Search, preview (dry-run), and apply Livnitup F-150 & Bronco6G Plain-English mods
    Mods {
        #[command(subcommand)]
        action: ModsAction,
    },

    /// Read, backup, export, or write raw Ford As-Built hex blocks
    Asbuilt {
        #[command(subcommand)]
        action: AsBuiltAction,
    },

    /// List or read live UDS Mode 22 telemetry PIDs
    Pids {
        #[command(subcommand)]
        action: PidsAction,
    },

    /// List or execute Ford service procedures (Reset, Self-Test, BMS, Tire Relearn, TPMS, EPB, DPF Regen)
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },

    /// Send a raw AT/ST command directly to the adapter
    Raw {
        command: String,
    },

    /// Import a Livnitup / Bronco6G CSV or custom JSON mod pack into ~/.local/share/forgram/mods/
    ImportSheet {
        path: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "generic")]
        platform: String,
    },

    /// Run a native Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio for AI agents
    Mcp,

    /// Run a localhost HTTP/JSON REST API server for AI agents and scripts
    ServeApi {
        #[arg(long, default_value = "127.0.0.1:7826")]
        bind: String,
    },
}

#[derive(Subcommand)]
enum DtcAction {
    List {
        #[arg(long)]
        module: Option<String>,
    },
    Clear {
        #[arg(long)]
        module: Option<String>,
        #[arg(long)]
        confirm_write: bool,
    },
}

#[derive(Subcommand)]
enum ModsAction {
    List {
        #[arg(long)]
        platform: Option<String>,
        #[arg(long)]
        search: Option<String>,
        #[arg(long)]
        source: Option<String>,
    },
    Preview {
        mod_id: String,
        option_index: usize,
    },
    Apply {
        mod_id: String,
        option_index: usize,
        #[arg(long)]
        confirm_write: bool,
    },
}

#[derive(Subcommand)]
enum AsBuiltAction {
    Read {
        module: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Backup {
        module: String,
        #[arg(long, default_value = "CLI backup")]
        reason: String,
    },
    Backups {
        #[arg(long)]
        vin: Option<String>,
    },
    Write {
        module: String,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        confirm_write: bool,
        #[arg(long, default_value = "CLI .abt write")]
        reason: String,
    },
}

#[derive(Subcommand)]
enum PidsAction {
    List,
    Read {
        /// Comma-separated PID IDs (e.g. rpm,boost,coolant_temp,trans_temp,dpf_soot)
        #[arg(long)]
        pids: Option<String>,
    },
}

#[derive(Subcommand)]
enum ServiceAction {
    List,
    Run {
        procedure: String,
        module: String,
        #[arg(long)]
        confirm_write: bool,
    },
}

fn connect_from_cli(cli: &Cli, engine: &mut SessionEngine) -> Result<(), String> {
    if let Some(sim_name) = &cli.sim {
        let plat = parse_platform_arg(sim_name).map_err(|e| e.to_string())?;
        engine.connect_simulator(plat);
        Ok(())
    } else {
        engine
            .connect_serial(cli.port.clone(), cli.baud, None)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

fn print_output<T: Serialize>(json_mode: bool, val: &T, human: &str) {
    if json_mode {
        println!("{}", serde_json::to_string_pretty(val).unwrap_or_default());
    } else {
        println!("{human}");
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let cli = Cli::parse();

    if let Err(err) = run(cli) {
        eprintln!("{{\"error\": {:?}}}", err);
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match &cli.command {
        Commands::Mcp => {
            mcp::run_mcp_stdio(cli.allow_writes).map_err(|e| e.to_string())?;
            return Ok(());
        }
        Commands::ServeApi { bind } => {
            api::run_http_api(bind, cli.allow_writes).map_err(|e| e.to_string())?;
            return Ok(());
        }
        _ => {}
    }

    let mut engine = SessionEngine::new(cli.allow_writes);

    match &cli.command {
        Commands::Ports => {
            let ports = engine.list_ports();
            let human = if ports.is_empty() {
                "No USB OBD-II serial ports detected.".into()
            } else {
                ports
                    .iter()
                    .map(|p| {
                        format!(
                            "{} {} — {}",
                            if p.is_likely_vlinker { "★" } else { " " },
                            p.path,
                            p.description
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            print_output(cli.json, &ports, &human);
        }

        Commands::Scan => {
            connect_from_cli(&cli, &mut engine)?;
            let report = engine.scan(None).map_err(|e| e.to_string())?;
            let human = format!(
                "{} {} ({}) | VIN: {} | {:.2}V | {} modules online",
                report.identity.model_year,
                report.identity.model,
                report.identity.engine,
                report.identity.vin,
                report.battery_voltage,
                report.modules.len()
            );
            print_output(cli.json, &report, &human);
        }

        Commands::Dtc { action } => {
            connect_from_cli(&cli, &mut engine)?;
            match action {
                DtcAction::List { module } => {
                    let dtcs = engine
                        .read_dtcs(module.as_deref())
                        .map_err(|e| e.to_string())?;
                    let human = if dtcs.is_empty() {
                        "0 DTCs found.".into()
                    } else {
                        dtcs.iter()
                            .map(|d| d.to_string())
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    print_output(cli.json, &dtcs, &human);
                }
                DtcAction::Clear {
                    module,
                    confirm_write,
                } => {
                    let cleared = engine
                        .clear_dtcs(module.as_deref(), *confirm_write)
                        .map_err(|e| e.to_string())?;
                    print_output(
                        cli.json,
                        &serde_json::json!({ "cleared_modules": cleared }),
                        &format!("Cleared DTCs across {cleared} module(s)."),
                    );
                }
            }
        }

        Commands::Mods { action } => match action {
            ModsAction::List {
                platform,
                search,
                source,
            } => {
                let plat = platform
                    .as_deref()
                    .map(parse_platform_arg)
                    .transpose()
                    .map_err(|e| e.to_string())?;
                let list = engine.search_mods(plat, search.as_deref(), source.as_deref());
                let human = list
                    .iter()
                    .map(|m| {
                        let opts = m
                            .options
                            .iter()
                            .enumerate()
                            .map(|(i, o)| format!("  [{i}] {}", o.label))
                            .collect::<Vec<_>>()
                            .join("\n");
                        format!("{} — {} [{}]\n{}", m.id, m.title, m.source, opts)
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
                print_output(cli.json, &list, &human);
            }
            ModsAction::Preview {
                mod_id,
                option_index,
            } => {
                connect_from_cli(&cli, &mut engine)?;
                let preview = engine
                    .preview_mod(mod_id, *option_index)
                    .map_err(|e| e.to_string())?;
                let human = format!(
                    "Preview {} -> {} ({} byte diff line(s))",
                    preview.mod_title,
                    preview.option_label,
                    preview.diffs.len()
                );
                print_output(cli.json, &preview, &human);
            }
            ModsAction::Apply {
                mod_id,
                option_index,
                confirm_write,
            } => {
                connect_from_cli(&cli, &mut engine)?;
                let res = engine
                    .apply_mod(mod_id, *option_index, *confirm_write)
                    .map_err(|e| e.to_string())?;
                let human = format!(
                    "Applied '{}' -> '{}' across {} module(s) with verified read-back and auto-backup.",
                    res.mod_title,
                    res.option_label,
                    res.outcomes.len()
                );
                print_output(cli.json, &res, &human);
            }
        },

        Commands::Asbuilt { action } => match action {
            AsBuiltAction::Read { module, out } => {
                connect_from_cli(&cli, &mut engine)?;
                let data = engine.read_asbuilt(module).map_err(|e| e.to_string())?;
                if let Some(path) = out {
                    let abt = forscan_core::asbuilt::abt::write_abt(&data);
                    std::fs::write(path, abt).map_err(|e| e.to_string())?;
                }
                let abt = forscan_core::asbuilt::abt::write_abt(&data);
                print_output(cli.json, &data, &abt);
            }
            AsBuiltAction::Backup { module, reason } => {
                connect_from_cli(&cli, &mut engine)?;
                let rec = engine
                    .backup_module(module, reason)
                    .map_err(|e| e.to_string())?;
                print_output(
                    cli.json,
                    &rec,
                    &format!("Backup saved: {}", rec.abt_path.display()),
                );
            }
            AsBuiltAction::Backups { vin } => {
                let list = engine.list_backups(vin.as_deref());
                let human = list
                    .iter()
                    .map(|r| {
                        format!(
                            "{} | {} | {} | {}",
                            r.timestamp.format("%Y-%m-%d %H:%M:%S"),
                            r.vin,
                            r.module_acronym,
                            r.abt_path.display()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                print_output(cli.json, &list, &human);
            }
            AsBuiltAction::Write {
                module,
                file,
                confirm_write,
                reason,
            } => {
                connect_from_cli(&cli, &mut engine)?;
                let abt_text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
                let outcome = engine
                    .write_asbuilt_from_abt(module, &abt_text, *confirm_write, reason)
                    .map_err(|e| e.to_string())?;
                print_output(
                    cli.json,
                    &outcome,
                    &format!(
                        "Wrote {} block(s) to {module} (verified). Backup: {}",
                        outcome.blocks_written.len(),
                        outcome.backup.abt_path.display()
                    ),
                );
            }
        },

        Commands::Pids { action } => match action {
            PidsAction::List => {
                let human = FORD_PIDS
                    .iter()
                    .map(|p| format!("{:<14} {:<8} {}", p.id, p.unit, p.name))
                    .collect::<Vec<_>>()
                    .join("\n");
                print_output(cli.json, &FORD_PIDS, &human);
            }
            PidsAction::Read { pids } => {
                connect_from_cli(&cli, &mut engine)?;
                let ids: Vec<String> = pids
                    .as_deref()
                    .map(|s| s.split(',').map(|x| x.trim().to_string()).collect())
                    .unwrap_or_default();
                let vals = engine.read_live_pids(&ids).map_err(|e| e.to_string())?;
                let human = vals
                    .iter()
                    .map(|r| format!("{:<14} {:>8.2} {}", r.id, r.value, r.unit))
                    .collect::<Vec<_>>()
                    .join("\n");
                print_output(cli.json, &vals, &human);
            }
        },

        Commands::Service { action } => match action {
            ServiceAction::List => {
                let procs = engine.list_service_procedures();
                print_output(
                    cli.json,
                    &procs,
                    "Procedures: soft_reset, hard_reset, self_test, bms_reset, tire_relearn, tpms_learn, epb_maintenance, dpf_regen",
                );
            }
            ServiceAction::Run {
                procedure,
                module,
                confirm_write,
            } => {
                connect_from_cli(&cli, &mut engine)?;
                let msg = engine
                    .run_service(procedure, module, *confirm_write)
                    .map_err(|e| e.to_string())?;
                print_output(cli.json, &serde_json::json!({ "result": msg }), &msg);
            }
        },

        Commands::Raw { command } => {
            connect_from_cli(&cli, &mut engine)?;
            let resp = engine.send_raw(command).map_err(|e| e.to_string())?;
            print_output(
                cli.json,
                &serde_json::json!({ "command": command, "response": resp }),
                &resp,
            );
        }

        Commands::ImportSheet {
            path,
            name,
            platform,
        } => {
            let plat = parse_platform_arg(platform).map_err(|e| e.to_string())?;
            let (dest, count) = engine
                .import_sheet(path, name, plat)
                .map_err(|e| e.to_string())?;
            print_output(
                cli.json,
                &serde_json::json!({ "saved_to": dest, "imported_mods": count }),
                &format!("Imported {count} mod definition(s) to {dest}"),
            );
        }

        Commands::Mcp | Commands::ServeApi { .. } => unreachable!(),
    }

    Ok(())
}
