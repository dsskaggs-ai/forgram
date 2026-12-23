# Forgram

**Ford diagnostics and As-Built programming for Linux, written in Rust.**

I built Forgram because I wanted to work on my own Fords from my Linux laptop. I kept the scope small and added shortcuts for the changes I wanted to make on those vehicles.

I have a lot of respect for the people behind **FORScan**. They've spent decades building a tool that has helped millions of people. Forgram is an independent project with a much narrower scope. I have no intention of replacing FORScan or undermining their work.

> **Built around one adapter — the Vgate vLinker FS USB.** Other OBD-II adapters may need code changes. Selecting a different serial port only changes how Forgram finds the device. The [driver](crates/forscan-core/src/transport/vlinker.rs) also expects specific initialization, baud rate and CAN bus switching commands. The vLinker FS USB cannot reach CAN-FD-only modules.

[Download for Linux](#download-for-linux-x86-64) · [See a shortcut in action](#preview-a-shortcut-in-the-simulator)

![Forgram v0.1.0 dashboard connected to the 2022 F-150 Bench Simulator in read-only mode, with 28 modules online and one simulated fault code.](docs/screenshots/f150-dashboard.png)

## Shortcuts for specific Fords

**Easy Tweaks** puts 28 presets from the [two bundled packs](crates/forscan-core/data) behind plain-English names. For example, Global Windows groups changes to the body controller, both front door modules and the SYNC module. You can preview the before-and-after values together without looking up four sets of hex addresses.

| Vehicle profile | Examples to preview |
| --- | --- |
| 2022+ F-150 | Disable the double honk, fold mirrors on lock, enable Global Windows |
| 2022+ Bronco | Change the rear speaker EQ, adjust tire circumference, preview Sport mode on the G.O.A.T. dial |
| 2022+ F-250 and F-450 Super Duty | Show diesel particulate filter load as a percentage in the instrument cluster |
| 2026 Expedition | Adjust the power outlet timeout or SYNC splash screen on compatible modules |

These are software profiles. Availability depends on trim, equipment, firmware and reachable modules. A preset cannot add missing hardware. Verify each change against your vehicle's original configuration.

### Preview a shortcut in the simulator

**1. Launch the simulated F-150.** On the dashboard above, select **2022+ Ford F-150 (P702)** and click **Launch Bench Simulator**. All three screenshots use Forgram v0.1.0 with simulated data. You can follow along without a vehicle or USB adapter.

**2. Choose the window shortcut.** Open **Easy Tweaks → Convenience & Windows**. Under **Global Window Open & Close**, select **Global Open & Close Enabled**. The blue selection shows your proposed setting. The green label still shows the current factory setting.

![Easy Tweaks with Global Open and Close selected, the current value still disabled, and mirror options below.](docs/screenshots/f150-easy-tweaks.png)

**3. Review the four changes.** Click **Review & Write** to open the preview. Compare **Before (Vehicle)** and **After (New)** for the SYNC, body and two door modules. Leave **Read-Only Safe Mode** on and click **Cancel** to exit without writing.

![Read-only confirmation dialog showing the before and after bytes for APIM, BdyCM, DDM and PDM, with the write button disabled.](docs/screenshots/f150-global-windows-preview.png)

### Try the simulator from the command line

From a source checkout, run these read-only previews with the [build prerequisites](#installation-linux) installed.

```bash
cargo run --bin forgram-cli -- --json --sim f150 mods preview f150_global_windows 1
cargo run --bin forgram-cli -- --json --sim bronco mods preview bronco_goat_sport 1
```

## Before connecting to a vehicle

> **Use at your own risk.** Incorrect writes can disable features or require dealer recovery. Keep a verified backup, maintain stable battery voltage and review every changed byte before writing. A successful simulator preview does not establish compatibility with a real vehicle.

Forgram is independent of Ford Motor Company, FORScan and Vgate. None of them sponsors or endorses this project.

## What else it does

- Scan modules, read diagnostic trouble codes and record live sensor data to CSV.
- Inspect As-Built configuration in a hex editor, import and export FORScan-compatible `.abt` files and save module backups.
- Run service routines or inspect adapter responses in the console.
- Use the native Wayland/X11 desktop app, JSON CLI, local HTTP API or MCP server.

## Installation (Linux)

### Download for Linux x86-64

Download [the prebuilt archive](https://github.com/dsskaggs-ai/forgram/releases/download/v0.1.0/forgram-v0.1.0-linux-x86_64.tar.gz) and [its checksum](https://github.com/dsskaggs-ai/forgram/releases/download/v0.1.0/forgram-v0.1.0-linux-x86_64.tar.gz.sha256) into the same directory. Run these commands there. No Rust toolchain or root access is needed.

```bash
sha256sum -c forgram-v0.1.0-linux-x86_64.tar.gz.sha256 &&
tar -xzf forgram-v0.1.0-linux-x86_64.tar.gz &&
cd forgram-v0.1.0-linux-x86_64 &&
./install.sh
```

Launch **Forgram** from your application menu or run `~/.local/bin/forgram`. Try `~/.local/bin/forgram-cli --sim bronco scan` without a vehicle. The binaries target x86-64 Linux with glibc 2.35 or newer and libudev. The GUI needs Wayland or X11 and OpenGL. For USB access, see the optional rule below.

### 1. System Prerequisites for Building from Source
Install Rust (`rustup`) and standard Linux desktop/serial dev libraries:

- **Arch Linux / Omarchy:**
  ```bash
  sudo pacman -S --needed base-devel pkgconf libudev0-shim libxkbcommon wayland mesa
  ```
- **Ubuntu / Debian:**
  ```bash
  sudo apt install build-essential pkg-config libudev-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev libegl1-mesa-dev libgtk-3-dev
  ```
- **Fedora:**
  ```bash
  sudo dnf install gcc pkg-config systemd-devel libxkbcommon-devel wayland-devel mesa-libGL-devel mesa-libEGL-devel gtk3-devel
  ```

### 2. Build & Install
```bash
git clone https://github.com/dsskaggs-ai/forgram.git
cd forgram
./install.sh
```
This builds optimized release binaries, installs `forgram` and `forgram-cli` into `~/.local/bin`, and adds **Forgram** (with icon) to your Linux desktop app launcher.

### 3. Optional: Install Linux `udev` Rule (1ms FTDI Latency Boost + No `sudo`)
**Review the rule first.** It grants all local users read/write access to devices matching two common FTDI IDs, which can include unrelated serial devices. Installing [udev/99-vlinker-fs.rules](udev/99-vlinker-fs.rules) drops latency to **`1ms`** and creates a stable `/dev/obd-adapter` symlink:
```bash
sudo cp udev/99-vlinker-fs.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
sudo usermod -aG uucp "$USER"   # Arch / Omarchy (use 'dialout' on Ubuntu/Debian)
```
*(Log out and back in once after changing group membership.)*

---

## Importing Custom Livnitup / Bronco6G Spreadsheets

Export any tab from Livnitup's or Bronco6G's Google Sheet (`File → Download → Comma Separated Values (.csv)`) and import it directly:
- **GUI:** Open **Easy Tweaks** → click **📥 Import Livnitup CSV / JSON**.
- **CLI:**
  ```bash
  forgram-cli import-sheet ./livnitup-common.csv --name livnitup-extra --platform f150
  ```
Imported packs are saved as JSON in `~/.local/share/forgram/mods/` and immediately available across GUI, CLI, REST API, and MCP.

---

## AI Agent Usage (MCP, HTTP REST API, and CLI)

### Option A: Native MCP Server (stdio)
Add Forgram to your MCP client configuration:
```json
{
  "mcpServers": {
    "forgram": {
      "command": "forgram-cli",
      "args": ["mcp"]
    }
  }
}
```
- **Default (`["mcp"]`):** Read-only safe mode. The AI can scan modules, read DTCs, stream PIDs, search Livnitup/Bronco6G mods, and run `preview_mod` to show exact Before/After hex diffs.
- **Write-enabled (`["--allow-writes", "mcp"]`):** Allows confirmed writes (`confirm_write: true`) while still enforcing automatic `.abt` backups, battery voltage checks, and read-back verification.

### Option B: Localhost HTTP / JSON REST API
```bash
forgram-cli serve-api --bind 127.0.0.1:7826
```
```bash
# Discover all endpoints & JSON schemas
curl -s http://127.0.0.1:7826/api/v1/tools

# Connect Bench Simulator (or {"port":"/dev/obd-adapter"} for real hardware)
curl -s -X POST http://127.0.0.1:7826/api/v1/connect -d '{"simulator":"bronco"}'
curl -s -X POST http://127.0.0.1:7826/api/v1/scan
curl -s "http://127.0.0.1:7826/api/v1/mods?platform=bronco&q=goat"
curl -s -X POST http://127.0.0.1:7826/api/v1/mods/preview -d '{"mod_id":"bronco_goat_sport","option_index":1}'
curl -s "http://127.0.0.1:7826/api/v1/pids?ids=rpm,boost,coolant_temp,trans_temp"
```

### Option C: JSON-First CLI
```bash
# Discover USB OBD-II adapters
forgram-cli --json ports

# Offline bench testing with any supported Ford platform (bronco | expedition | f150 | f250 | f450)
forgram-cli --json --sim bronco scan
forgram-cli --json --sim bronco dtc list
forgram-cli --json mods list --platform bronco --search goat
forgram-cli --json --sim bronco mods preview bronco_goat_sport 1
forgram-cli --json --sim f150 mods preview f150_global_windows 1
forgram-cli --json --sim f450 pids read --pids rpm,boost,dpf_soot,egt1

# Real vehicle via Vgate vLinker FS USB
forgram-cli --json --port /dev/obd-adapter scan
forgram-cli --json --port /dev/obd-adapter asbuilt backup BdyCM
```

---

## Architecture

```text
forgram/
├── Cargo.toml                  # Rust workspace manifest
├── install.sh                  # Linux release build & launcher installer
├── forgram.desktop             # Freedesktop .desktop launcher entry
├── assets/forgram.svg          # Vector application icon
├── udev/99-vlinker-fs.rules    # Linux FTDI 1ms latency & /dev/obd-adapter udev rule
└── crates/
    ├── forscan-core/           # Pure Rust OBD-II / STN / UDS / ISO-TP / As-Built engine + embedded JSON mod packs
    ├── forscan-gui/            # Native Linux Wayland/X11 GUI (eframe + egui + egui_plot)
    └── forgram-cli/            # AI-ready JSON CLI + localhost HTTP REST API + native MCP stdio server
```

## License

[MIT + NO CLAUDE (MITNC-1.0)](LICENSE) gives independent developers MIT-style permission to use, modify, share and sell Forgram. It excludes Anthropic and the other parties defined in Section 2. Keep the notices and the exclusion when redistributing copies or derivative works. See the [license authors’ explanation](https://github.com/the-shop/mitnc).

See [CONTRIBUTING.md](CONTRIBUTING.md) for development instructions and [SECURITY.md](SECURITY.md) for reporting safety or security issues.
