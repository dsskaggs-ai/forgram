//! Hardware transport abstraction supporting:
//! - Vgate vLinker FS USB (STN / MIC3322 / ELM327 v2.3 with automatic HS/MS/HS2-CAN switching)
//! - Bench Simulator (real-time virtual Ford vehicle ECUs for safe testing & offline workflow)
//! - Clean extension point for future Linux SocketCAN / CAN-FD (`can0`) adapters.

pub mod simulator;
pub mod vlinker;

use serde::{Deserialize, Serialize};
use std::fmt;

use crate::error::Result;

/// Vehicle diagnostic CAN bus selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Bus {
    /// High-Speed CAN 1 — 500 kbps on OBD-II pins 6 & 14 (`STP 33`).
    HsCan1,
    /// Medium-Speed CAN — 125 kbps on OBD-II pins 3 & 11 (`STP 53`).
    MsCan,
    /// High-Speed CAN 2 — 500 kbps on OBD-II pins 3 & 11 (`STP 53` + `STPBR 500000`).
    /// Used heavily on Ford FNV2 platforms (2021+ F-150, 2022+ Bronco, 2023+ Super Duty).
    HsCan2,
    /// CAN-FD — 500 kbps arbitration / 2 Mbps data phase (2025/2026+ FNV3 modules, e.g. 2026 Expedition).
    /// Requires a CAN-FD capable adapter (SocketCAN / STN2255 / J2534 FD); classic vLinker FS cannot speak native CAN-FD.
    CanFd,
}

impl Bus {
    pub fn short_label(self) -> &'static str {
        match self {
            Bus::HsCan1 => "HS-CAN1",
            Bus::MsCan => "MS-CAN",
            Bus::HsCan2 => "HS-CAN2",
            Bus::CanFd => "CAN-FD",
        }
    }

    pub fn detail_label(self) -> &'static str {
        match self {
            Bus::HsCan1 => "HS-CAN1 (500 kbps, Pins 6/14)",
            Bus::MsCan => "MS-CAN (125 kbps, Pins 3/11)",
            Bus::HsCan2 => "HS-CAN2 (500 kbps, Pins 3/11)",
            Bus::CanFd => "CAN-FD (500k/2M, FNV3 Gateway)",
        }
    }
}

impl fmt::Display for Bus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.short_label())
    }
}

/// Capabilities and identity reported by the connected adapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub name: String,
    pub port: String,
    pub baud_rate: u32,
    pub firmware: String,
    pub stn_version: Option<String>,
    pub supports_auto_bus_switch: bool,
    pub supports_feps_18v: bool,
    pub supports_can_fd: bool,
    pub is_simulator: bool,
}

/// Discovered Linux serial device candidate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedPort {
    pub path: String,
    pub description: String,
    pub is_likely_vlinker: bool,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
}

/// Enumerate available Linux serial ports and prioritize Vgate vLinker FS / FTDI adapters.
pub fn discover_serial_ports() -> Vec<DetectedPort> {
    let mut results = Vec::new();

    // Prioritize our udev symlink if present!
    if std::path::Path::new("/dev/obd-adapter").exists() {
        results.push(DetectedPort {
            path: "/dev/obd-adapter".into(),
            description: "vLinker FS / OBD Adapter (udev symlink)".into(),
            is_likely_vlinker: true,
            vid: Some(0x0403),
            pid: None,
        });
    }

    if let Ok(ports) = serialport::available_ports() {
        for p in ports {
            let (desc, likely, vid, pid) = match &p.port_type {
                serialport::SerialPortType::UsbPort(usb) => {
                    let is_ftdi = usb.vid == 0x0403;
                    let product = usb.product.as_deref().unwrap_or("USB Serial");
                    let mfr = usb.manufacturer.as_deref().unwrap_or("Unknown");
                    let is_vlinker = is_ftdi
                        || product.to_ascii_lowercase().contains("vlinker")
                        || product.to_ascii_lowercase().contains("ft232")
                        || product.to_ascii_lowercase().contains("obd");
                    (
                        format!("{mfr} {product} ({:04X}:{:04X})", usb.vid, usb.pid),
                        is_vlinker,
                        Some(usb.vid),
                        Some(usb.pid),
                    )
                }
                serialport::SerialPortType::PciPort => ("PCI Serial Port".into(), false, None, None),
                serialport::SerialPortType::BluetoothPort => ("Bluetooth Serial".into(), false, None, None),
                serialport::SerialPortType::Unknown => ("Serial Device".into(), false, None, None),
            };

            // Filter out noisy ttyS* motherboard serial stubs unless USB/ACM
            if p.port_name.starts_with("/dev/ttyS") {
                continue;
            }

            results.push(DetectedPort {
                path: p.port_name,
                description: desc,
                is_likely_vlinker: likely,
                vid,
                pid,
            });
        }
    }

    // Sort likely vLinker / FTDI adapters to the top
    results.sort_by_key(|p| !p.is_likely_vlinker);
    results
}

/// Core transport trait implemented by `VlinkerTransport` and `SimulatorTransport`.
pub trait Transport: Send {
    fn info(&self) -> &AdapterInfo;

    /// Switch the active CAN bus transceiver & baud rate.
    fn select_bus(&mut self, bus: Bus) -> Result<()>;

    /// Current active bus.
    fn active_bus(&self) -> Bus;

    /// Read vehicle battery voltage from OBD pin 16 (e.g. `12.6V` or `14.1V`).
    fn read_battery_voltage(&mut self) -> Result<f32>;

    /// Send a raw AT / ST command and return the raw response text (for Console & diagnostics).
    fn send_raw_command(&mut self, cmd: &str) -> Result<String>;

    /// Execute a single UDS request on `bus` targeting 11-bit physical CAN ID `tx_id`
    /// (response expected on `tx_id + 8`) and return the reassembled ISO-TP response payload.
    fn uds_exchange(&mut self, bus: Bus, tx_id: u32, payload: &[u8]) -> Result<Vec<u8>>;
}
