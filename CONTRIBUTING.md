# Contributing to Forgram

Contributions are very welcome — especially new Ford vehicle profiles, community As-Built spreadsheet definitions, DTC descriptions, service routines, and CAN-FD / SocketCAN transport support!

## High-Impact Areas to Contribute

1. **Mod Definitions (`crates/forscan-core/data/*.json`)**
   - Add verified community tweaks for Ford platforms (Bronco, F-150, F-250/F-350/F-450 Super Duty, Expedition, Ranger, Maverick, Mustang, Explorer).
   - Every entry uses standard Livnitup / Bronco6G pattern notation (e.g. `address: "760-04-03"`, `pattern: "xxxx xxxx x*--"`, `value: "B"`).
   - Run `cargo test --workspace` — the unit test suite automatically validates that every single JSON entry parses into valid byte/bitmask mutations!
2. **CAN-FD / SocketCAN Transport (`crates/forscan-core/src/transport/`)**
   - Implement the `Transport` trait for Linux `SocketCAN` (`can0` with CAN-FD 64-byte frames) or STN2255 USB adapters to unlock CAN-FD-only modules on 2025–2026+ Ford FNV3 vehicles (such as the 2026 Expedition).
3. **Ford DTC & PID Catalogs**
   - Expand `crates/forscan-core/src/uds/dtc.rs` and `crates/forscan-core/src/vehicle/pids.rs` with additional Ford-specific Mode 22 DIDs and troubleshooting hints.
4. **Safety & Protocol Accuracy**
   - All ECU write paths MUST preserve the core safety invariants:
     - Blocked by default in Read-Only Safe Mode
     - Mandatory pre-write `.abt` backup before transmitting `0x2E`
     - Battery voltage check (`>= 12.1V`)
     - Immediate `0x22` read-back verification

## Local Development Workflow

```bash
# Run all unit & simulator integration tests
cargo test --workspace

# Check formatting
cargo fmt --all -- --check

# Launch GUI in Bench Simulator mode without a physical vehicle
cargo run --bin forgram

# Test CLI / API / MCP against the built-in Ford simulator
cargo run --bin forgram-cli -- --json --sim bronco scan
```

## Privacy Reminder
Never commit real vehicle VINs, personal `.abt` / `.ab` backups, or diagnostic logs to pull requests. The repository `.gitignore` blocks `.abt`, `.ab`, and `.csv` files by default.
