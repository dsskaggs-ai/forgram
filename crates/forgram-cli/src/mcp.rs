//! Native Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio.
//!
//! Allows any MCP-compatible AI agent (Antigravity, Claude Desktop, OpenCode, etc.)
//! to directly inspect Ford modules, read/clear DTCs, search & preview Livnitup/Bronco6G
//! mods, read live telemetry, and execute safety-gated ECU writes.

use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

use crate::session::{parse_platform_arg, SessionEngine};

pub fn run_mcp_stdio(allow_writes: bool) -> io::Result<()> {
    let mut engine = SessionEngine::new(allow_writes);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                writeln!(out, "{err_resp}")?;
                out.flush()?;
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // JSON-RPC notifications have no `id` and expect no reply
        let Some(req_id) = id else {
            continue;
        };

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "forgram-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }),
            "ping" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {}
            }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "tools": tool_definitions()
                }
            }),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let call_result = dispatch_tool(&mut engine, name, &args);
                match call_result {
                    Ok(val) => json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {
                            "content": [{
                                "type": "text",
                                "text": serde_json::to_string_pretty(&val).unwrap_or_default()
                            }],
                            "isError": false
                        }
                    }),
                    Err(err_msg) => json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {
                            "content": [{
                                "type": "text",
                                "text": json!({ "error": err_msg }).to_string()
                            }],
                            "isError": true
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };

        writeln!(out, "{response}")?;
        out.flush()?;
    }

    Ok(())
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_ports",
            "description": "Discover connected Linux USB OBD-II serial ports (prioritizing Vgate vLinker FS / FTDI /dev/obd-adapter).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "connect_adapter",
            "description": "Connect to a real Vgate vLinker FS USB adapter via serial port.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "string", "description": "Serial device path (default: /dev/obd-adapter)" },
                    "baud_rate": { "type": "integer", "description": "Initial baud rate (default: 115200)" },
                    "high_speed_boost": { "type": "boolean", "description": "Optional STBR 1 Mbps boost" }
                }
            }
        },
        {
            "name": "connect_simulator",
            "description": "Connect to the built-in virtual Ford Bench Simulator for offline testing (bronco, expedition, f150, f250, f450).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "platform": { "type": "string", "enum": ["bronco", "expedition", "f150", "f250", "f450"] }
                },
                "required": ["platform"]
            }
        },
        {
            "name": "get_status",
            "description": "Get current adapter connection state, battery voltage, write-lock status, and vehicle identity.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "scan_vehicle",
            "description": "Scan the connected Ford vehicle across HS-CAN1, HS-CAN2, and MS-CAN to discover VIN and all online ECU modules.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "read_dtcs",
            "description": "Read Diagnostic Trouble Codes (DTCs) with Ford-specific explanations and tips.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "module": { "type": "string", "description": "Optional module acronym filter (e.g. PCM, BdyCM, ABS)" }
                }
            }
        },
        {
            "name": "clear_dtcs",
            "description": "Clear DTCs on one module or all modules (requires --allow-writes and confirm_write=true).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "module": { "type": "string", "description": "Optional module acronym; omit to clear all" },
                    "confirm_write": { "type": "boolean" }
                },
                "required": ["confirm_write"]
            }
        },
        {
            "name": "search_mods",
            "description": "Search built-in Livnitup F-150, Bronco6G, Super Duty, Expedition, and custom imported spreadsheet mods.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "platform": { "type": "string", "description": "bronco, expedition, f150, f250, f450, or generic" },
                    "query": { "type": "string", "description": "Keyword search (e.g. 'bambi', 'goat', 'double honk', 'mirrors', 'tpms')" },
                    "source": { "type": "string", "description": "Optional source filter (e.g. 'livnitup', 'bronco6g')" }
                }
            }
        },
        {
            "name": "preview_mod",
            "description": "Dry-run a Livnitup/Bronco6G mod against live ECU As-Built data to inspect exact Before/After hex diffs without writing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mod_id": { "type": "string" },
                    "option_index": { "type": "integer", "description": "0-based option index from search_mods" }
                },
                "required": ["mod_id", "option_index"]
            }
        },
        {
            "name": "apply_mod",
            "description": "Apply a Livnitup/Bronco6G mod to the vehicle with mandatory automatic .abt backup, voltage check, and read-back verification.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mod_id": { "type": "string" },
                    "option_index": { "type": "integer" },
                    "confirm_write": { "type": "boolean" }
                },
                "required": ["mod_id", "option_index", "confirm_write"]
            }
        },
        {
            "name": "read_asbuilt",
            "description": "Read raw As-Built hex blocks and DIDs from a specific Ford ECU module (e.g. BdyCM, IPC, APIM, ABS, DDM, PDM).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "module": { "type": "string" }
                },
                "required": ["module"]
            }
        },
        {
            "name": "backup_module",
            "description": "Read and save a timestamped .abt backup snapshot of a module to ~/.local/share/forgram/backups.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "module": { "type": "string" },
                    "reason": { "type": "string" }
                },
                "required": ["module"]
            }
        },
        {
            "name": "list_backups",
            "description": "List saved timestamped .abt restore points.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "vin": { "type": "string" }
                }
            }
        },
        {
            "name": "read_live_pids",
            "description": "Read live UDS Mode 22 telemetry PIDs (rpm, boost, coolant_temp, trans_temp, speed, throttle, batt_v, iat, timing, dpf_soot, egt1, def_level).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pids": { "type": "array", "items": { "type": "string" } }
                }
            }
        },
        {
            "name": "run_service_routine",
            "description": "Execute a Ford service procedure (soft_reset, hard_reset, self_test, bms_reset, tire_relearn, tpms_learn, epb_maintenance, dpf_regen).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "procedure": { "type": "string" },
                    "module": { "type": "string" },
                    "confirm_write": { "type": "boolean" }
                },
                "required": ["procedure", "module"]
            }
        },
        {
            "name": "send_raw_command",
            "description": "Send a raw AT/ST command directly to the vLinker FS adapter (e.g. ATI, STIX, ATRV, STP 33, STP 53).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": { "type": "string" }
                },
                "required": ["command"]
            }
        }
    ])
}

fn dispatch_tool(
    engine: &mut SessionEngine,
    name: &str,
    args: &Value,
) -> std::result::Result<Value, String> {
    match name {
        "list_ports" => Ok(json!(engine.list_ports())),
        "connect_adapter" => {
            let port = args
                .get("port")
                .and_then(Value::as_str)
                .unwrap_or("/dev/obd-adapter")
                .to_string();
            let baud = args
                .get("baud_rate")
                .and_then(Value::as_u64)
                .unwrap_or(115_200) as u32;
            let boost = if args
                .get("high_speed_boost")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                Some(1_000_000)
            } else {
                None
            };
            let info = engine
                .connect_serial(port, baud, boost)
                .map_err(|e| e.to_string())?;
            Ok(json!(info))
        }
        "connect_simulator" => {
            let plat_str = args
                .get("platform")
                .and_then(Value::as_str)
                .ok_or("Missing 'platform'")?;
            let plat = parse_platform_arg(plat_str).map_err(|e| e.to_string())?;
            Ok(json!(engine.connect_simulator(plat)))
        }
        "get_status" => Ok(json!(engine.status())),
        "scan_vehicle" => {
            let report = engine.scan(None).map_err(|e| e.to_string())?;
            Ok(json!(report))
        }
        "read_dtcs" => {
            let module = args.get("module").and_then(Value::as_str);
            let dtcs = engine.read_dtcs(module).map_err(|e| e.to_string())?;
            Ok(json!(dtcs))
        }
        "clear_dtcs" => {
            let module = args.get("module").and_then(Value::as_str);
            let confirm = args
                .get("confirm_write")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let count = engine
                .clear_dtcs(module, confirm)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "cleared_modules": count }))
        }
        "search_mods" => {
            let plat = args
                .get("platform")
                .and_then(Value::as_str)
                .map(parse_platform_arg)
                .transpose()
                .map_err(|e| e.to_string())?;
            let q = args.get("query").and_then(Value::as_str);
            let src = args.get("source").and_then(Value::as_str);
            Ok(json!(engine.search_mods(plat, q, src)))
        }
        "preview_mod" => {
            let mod_id = args
                .get("mod_id")
                .and_then(Value::as_str)
                .ok_or("Missing 'mod_id'")?;
            let opt_idx = args
                .get("option_index")
                .and_then(Value::as_u64)
                .ok_or("Missing 'option_index'")? as usize;
            let res = engine
                .preview_mod(mod_id, opt_idx)
                .map_err(|e| e.to_string())?;
            Ok(json!(res))
        }
        "apply_mod" => {
            let mod_id = args
                .get("mod_id")
                .and_then(Value::as_str)
                .ok_or("Missing 'mod_id'")?;
            let opt_idx = args
                .get("option_index")
                .and_then(Value::as_u64)
                .ok_or("Missing 'option_index'")? as usize;
            let confirm = args
                .get("confirm_write")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let res = engine
                .apply_mod(mod_id, opt_idx, confirm)
                .map_err(|e| e.to_string())?;
            Ok(json!(res))
        }
        "read_asbuilt" => {
            let module = args
                .get("module")
                .and_then(Value::as_str)
                .ok_or("Missing 'module'")?;
            let data = engine.read_asbuilt(module).map_err(|e| e.to_string())?;
            Ok(json!(data))
        }
        "backup_module" => {
            let module = args
                .get("module")
                .and_then(Value::as_str)
                .ok_or("Missing 'module'")?;
            let reason = args
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("MCP AI agent backup");
            let rec = engine
                .backup_module(module, reason)
                .map_err(|e| e.to_string())?;
            Ok(json!(rec))
        }
        "list_backups" => {
            let vin = args.get("vin").and_then(Value::as_str);
            Ok(json!(engine.list_backups(vin)))
        }
        "read_live_pids" => {
            let pids: Vec<String> = args
                .get("pids")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let vals = engine.read_live_pids(&pids).map_err(|e| e.to_string())?;
            Ok(json!(vals))
        }
        "run_service_routine" => {
            let proc_name = args
                .get("procedure")
                .and_then(Value::as_str)
                .ok_or("Missing 'procedure'")?;
            let module = args
                .get("module")
                .and_then(Value::as_str)
                .ok_or("Missing 'module'")?;
            let confirm = args
                .get("confirm_write")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let msg = engine
                .run_service(proc_name, module, confirm)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "result": msg }))
        }
        "send_raw_command" => {
            let cmd = args
                .get("command")
                .and_then(Value::as_str)
                .ok_or("Missing 'command'")?;
            let resp = engine.send_raw(cmd).map_err(|e| e.to_string())?;
            Ok(json!({ "command": cmd, "response": resp }))
        }
        other => Err(format!("Unknown tool '{other}'")),
    }
}
