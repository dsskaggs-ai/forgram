//! Lightweight localhost HTTP/JSON REST API for AI agents, scripts, and external UIs.
//!
//! Bound strictly to `127.0.0.1` by default (never exposed to the LAN unless explicitly configured).

use std::collections::HashMap;

use serde_json::{json, Value};
use tiny_http::{Header, Method, Response, Server, StatusCode};

use crate::mcp::tool_definitions;
use crate::session::{parse_platform_arg, SessionEngine};

pub fn run_http_api(bind_addr: &str, allow_writes: bool) -> std::io::Result<()> {
    let server = Server::http(bind_addr)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    let mut engine = SessionEngine::new(allow_writes);

    eprintln!(
        "Forgram HTTP/JSON API listening on http://{bind_addr} (allow_writes={allow_writes})"
    );
    eprintln!("Endpoints: GET /api/v1/health | /api/v1/tools | /api/v1/status | /api/v1/ports | POST /api/v1/connect | POST /api/v1/scan | GET /api/v1/mods");

    for mut request in server.incoming_requests() {
        let method = request.method().clone();
        let full_url = request.url().to_string();
        let (path, query_str) = full_url.split_once('?').unwrap_or((&full_url, ""));
        let query = parse_query_params(query_str);

        let mut body_str = String::new();
        let _ = request.as_reader().read_to_string(&mut body_str);
        let body: Value = if body_str.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&body_str).unwrap_or_else(|_| json!({}))
        };

        let (status, payload) = handle_route(&mut engine, method, path, &query, &body);
        let json_bytes = serde_json::to_vec_pretty(&payload).unwrap_or_else(|_| b"{}".to_vec());

        let header = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();
        let resp = Response::from_data(json_bytes)
            .with_status_code(StatusCode(status))
            .with_header(header);
        let _ = request.respond(resp);
    }

    Ok(())
}

fn handle_route(
    engine: &mut SessionEngine,
    method: Method,
    path: &str,
    query: &HashMap<String, String>,
    body: &Value,
) -> (u16, Value) {
    match (method, path) {
        (Method::Get, "/api/v1/health") => (
            200,
            json!({ "ok": true, "service": "forgram-api", "version": env!("CARGO_PKG_VERSION") }),
        ),
        (Method::Get, "/api/v1/tools") => (
            200,
            json!({
                "service": "forgram-api",
                "mcp_compatible_tools": tool_definitions(),
                "http_endpoints": [
                    "GET /api/v1/health",
                    "GET /api/v1/status",
                    "GET /api/v1/ports",
                    "POST /api/v1/connect",
                    "POST /api/v1/disconnect",
                    "POST /api/v1/scan",
                    "GET /api/v1/dtcs?module=BdyCM",
                    "POST /api/v1/dtcs/clear",
                    "GET /api/v1/mods?platform=bronco&q=goat&source=bronco6g",
                    "POST /api/v1/mods/preview",
                    "POST /api/v1/mods/apply",
                    "GET /api/v1/asbuilt/<MODULE>",
                    "POST /api/v1/asbuilt/<MODULE>/backup",
                    "GET /api/v1/backups",
                    "GET /api/v1/pids?ids=rpm,boost,coolant_temp",
                    "GET /api/v1/service",
                    "POST /api/v1/service/run",
                    "POST /api/v1/raw"
                ]
            }),
        ),
        (Method::Get, "/api/v1/status") => (200, json!(engine.status())),
        (Method::Get, "/api/v1/ports") => (200, json!(engine.list_ports())),
        (Method::Post, "/api/v1/connect") => {
            if let Some(sim_name) = body.get("simulator").and_then(Value::as_str) {
                match parse_platform_arg(sim_name) {
                    Ok(plat) => (200, json!(engine.connect_simulator(plat))),
                    Err(e) => (400, json!({ "error": e.to_string() })),
                }
            } else {
                let port = body
                    .get("port")
                    .and_then(Value::as_str)
                    .unwrap_or("/dev/obd-adapter")
                    .to_string();
                let baud = body
                    .get("baud_rate")
                    .and_then(Value::as_u64)
                    .unwrap_or(115_200) as u32;
                let boost = if body
                    .get("high_speed_boost")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    Some(1_000_000)
                } else {
                    None
                };
                match engine.connect_serial(port, baud, boost) {
                    Ok(info) => (200, json!(info)),
                    Err(e) => (500, json!({ "error": e.to_string() })),
                }
            }
        }
        (Method::Post, "/api/v1/disconnect") => {
            engine.disconnect();
            (200, json!({ "disconnected": true }))
        }
        (Method::Post, "/api/v1/scan") => match engine.scan(None) {
            Ok(report) => (200, json!(report)),
            Err(e) => (400, json!({ "error": e.to_string() })),
        },
        (Method::Get, "/api/v1/dtcs") => {
            let module = query.get("module").map(String::as_str);
            match engine.read_dtcs(module) {
                Ok(dtcs) => (200, json!(dtcs)),
                Err(e) => (400, json!({ "error": e.to_string() })),
            }
        }
        (Method::Post, "/api/v1/dtcs/clear") => {
            let module = body.get("module").and_then(Value::as_str);
            let confirm = body
                .get("confirm_write")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            match engine.clear_dtcs(module, confirm) {
                Ok(n) => (200, json!({ "cleared_modules": n })),
                Err(e) => (403, json!({ "error": e.to_string() })),
            }
        }
        (Method::Get, "/api/v1/mods") => {
            let plat = match query.get("platform").map(|s| parse_platform_arg(s)) {
                Some(Ok(p)) => Some(p),
                Some(Err(e)) => return (400, json!({ "error": e.to_string() })),
                None => None,
            };
            let q = query.get("q").map(String::as_str);
            let src = query.get("source").map(String::as_str);
            (200, json!(engine.search_mods(plat, q, src)))
        }
        (Method::Post, "/api/v1/mods/preview") => {
            let Some(mod_id) = body.get("mod_id").and_then(Value::as_str) else {
                return (400, json!({ "error": "Missing 'mod_id'" }));
            };
            let Some(opt_idx) = body.get("option_index").and_then(Value::as_u64) else {
                return (400, json!({ "error": "Missing 'option_index'" }));
            };
            match engine.preview_mod(mod_id, opt_idx as usize) {
                Ok(res) => (200, json!(res)),
                Err(e) => (400, json!({ "error": e.to_string() })),
            }
        }
        (Method::Post, "/api/v1/mods/apply") => {
            let Some(mod_id) = body.get("mod_id").and_then(Value::as_str) else {
                return (400, json!({ "error": "Missing 'mod_id'" }));
            };
            let Some(opt_idx) = body.get("option_index").and_then(Value::as_u64) else {
                return (400, json!({ "error": "Missing 'option_index'" }));
            };
            let confirm = body
                .get("confirm_write")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            match engine.apply_mod(mod_id, opt_idx as usize, confirm) {
                Ok(res) => (200, json!(res)),
                Err(e) => (403, json!({ "error": e.to_string() })),
            }
        }
        (Method::Get, "/api/v1/backups") => {
            let vin = query.get("vin").map(String::as_str);
            (200, json!(engine.list_backups(vin)))
        }
        (Method::Get, "/api/v1/pids") => {
            let ids: Vec<String> = query
                .get("ids")
                .map(|s| {
                    s.split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            match engine.read_live_pids(&ids) {
                Ok(vals) => (200, json!(vals)),
                Err(e) => (400, json!({ "error": e.to_string() })),
            }
        }
        (Method::Get, "/api/v1/service") => (200, json!(engine.list_service_procedures())),
        (Method::Post, "/api/v1/service/run") => {
            let Some(proc_name) = body.get("procedure").and_then(Value::as_str) else {
                return (400, json!({ "error": "Missing 'procedure'" }));
            };
            let Some(module) = body.get("module").and_then(Value::as_str) else {
                return (400, json!({ "error": "Missing 'module'" }));
            };
            let confirm = body
                .get("confirm_write")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            match engine.run_service(proc_name, module, confirm) {
                Ok(msg) => (200, json!({ "result": msg })),
                Err(e) => (403, json!({ "error": e.to_string() })),
            }
        }
        (Method::Post, "/api/v1/raw") => {
            let Some(cmd) = body.get("command").and_then(Value::as_str) else {
                return (400, json!({ "error": "Missing 'command'" }));
            };
            match engine.send_raw(cmd) {
                Ok(resp) => (200, json!({ "command": cmd, "response": resp })),
                Err(e) => (400, json!({ "error": e.to_string() })),
            }
        }
        (Method::Get, p) if p.starts_with("/api/v1/asbuilt/") => {
            let module = p.trim_start_matches("/api/v1/asbuilt/").trim_matches('/');
            match engine.read_asbuilt(module) {
                Ok(data) => (200, json!(data)),
                Err(e) => (400, json!({ "error": e.to_string() })),
            }
        }
        (Method::Post, p) if p.starts_with("/api/v1/asbuilt/") && p.ends_with("/backup") => {
            let module = p
                .trim_start_matches("/api/v1/asbuilt/")
                .trim_end_matches("/backup")
                .trim_matches('/');
            let reason = body
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("HTTP API backup");
            match engine.backup_module(module, reason) {
                Ok(rec) => (200, json!(rec)),
                Err(e) => (400, json!({ "error": e.to_string() })),
            }
        }
        _ => (404, json!({ "error": format!("Route not found: {path}") })),
    }
}

fn parse_query_params(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(k.to_string(), v.replace("%20", " ").replace('+', " "));
        }
    }
    map
}
