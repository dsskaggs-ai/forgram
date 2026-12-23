# Safety & Security Policy

## Automotive Reprogramming Safety

Forgram communicates directly with live automotive Electronic Control Units (ECUs) over ISO 14229-1 (UDS) and ISO 15765-2 (ISO-TP). Writing malformed or incompatible configuration data to vehicle modules can cause diagnostic trouble codes, disabled features, or an inoperable vehicle.

Forgram enforces multiple defense-in-depth safeguards by design:
1. **Read-Only Safe Mode by default** across the GUI, CLI, HTTP REST API, and MCP server.
2. **Mandatory pre-write backup:** Every write (`0x2E`) automatically saves a timestamped `.abt` + `.json` restore point under `~/.local/share/forgram/backups/<VIN>/` before transmitting bytes.
3. **Battery voltage check:** Refuses ECU programming if OBD-II Pin 16 battery voltage is below `12.1V`.
4. **Automatic Ford checksum computation & byte-level diff review** before confirming writes.
5. **Post-write read-back verification (`0x22`)** confirming the ECU stored the exact payload written.

## AI Agent & API Security Model

- The HTTP REST API (`forgram-cli serve-api`) binds strictly to loopback (`127.0.0.1:7826`) by default. **Do not expose the API to untrusted networks.**
- Both the HTTP API and MCP server (`forgram-cli mcp`) start with writes **disabled** unless explicitly launched with `--allow-writes`, and every write endpoint/tool additionally requires `"confirm_write": true`.
- Always review the exact byte diffs from `preview_mod` before authorizing an AI agent to apply changes to a physical vehicle.

## Reporting Security or Safety Bugs

If you discover a protocol bug, checksum calculation error, safety-guard bypass, or security vulnerability, please open a GitHub Security Advisory (or issue if non-sensitive) with exact reproduction steps, module CAN ID, and raw UDS/STN logs (with your VIN redacted).
