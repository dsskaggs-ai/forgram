//! Native Linux serial driver for the Vgate vLinker FS USB (FTDI + MIC3322 / STN command set).
//!
//! Features:
//! - Automatic baud rate detection (115,200 bps default; also probes 500,000 / 1,000,000 / 38,400 bps)
//! - Hardware electronic switching between HS-CAN1 (pins 6/14 @ 500 kbps), MS-CAN (pins 3/11 @ 125 kbps),
//!   and HS-CAN2 (pins 3/11 @ 500 kbps for 2021+ F-150 / 2022+ Bronco / 2023+ Super Duty)
//! - ISO-TP multi-frame transmit & reassembly using STN hardware flow control (`ATCAF1`, `ATFCSH`, `ATFCSD`, `ATFCSM`)
//! - Automatic UDS NRC `0x78` (Response Pending) handling
//! - Battery voltage sensing (`ATRV`) and adapter capability detection (`ATI`, `STI`)

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use serialport::SerialPort;

use crate::error::{Error, Result};
use crate::transport::{AdapterInfo, Bus, Transport};

/// Configuration options when opening a Vgate vLinker FS USB adapter.
#[derive(Debug, Clone)]
pub struct VlinkerConfig {
    pub port_path: String,
    pub baud_rate: u32,
    pub timeout_ms: u64,
    /// Optional automatic baud boost via `STBR` (e.g. `Some(1_000_000)` for 1 Mbps).
    /// Leave `None` to stay at the configured `baud_rate` (115200 default, rock-solid).
    pub target_high_baud: Option<u32>,
}

impl Default for VlinkerConfig {
    fn default() -> Self {
        Self {
            port_path: "/dev/obd-adapter".into(),
            baud_rate: 115_200,
            timeout_ms: 2_500,
            target_high_baud: None,
        }
    }
}

pub struct VlinkerTransport {
    port: Box<dyn SerialPort>,
    info: AdapterInfo,
    active_bus: Bus,
    current_tx_id: Option<u32>,
    timeout: Duration,
}

impl VlinkerTransport {
    /// Open and initialize a Vgate vLinker FS USB (or STN/ELM327-compatible) serial adapter.
    pub fn connect(config: VlinkerConfig) -> Result<Self> {
        let timeout = Duration::from_millis(config.timeout_ms);

        // Try configured baud first, then common fallback bauds if needed
        let candidate_bauds = [config.baud_rate, 115_200, 1_000_000, 500_000, 38_400];
        let mut last_err: Option<Error> = None;

        for (idx, &baud) in candidate_bauds.iter().enumerate() {
            if idx > 0 && baud == config.baud_rate {
                continue;
            }
            match Self::try_open_at_baud(&config.port_path, baud, timeout, config.target_high_baud)
            {
                Ok(transport) => return Ok(transport),
                Err(e) => {
                    log::debug!("Probe {} @ {} bps failed: {}", config.port_path, baud, e);
                    last_err = Some(e);
                }
            }
        }

        Err(last_err.unwrap_or(Error::NotConnected))
    }

    fn try_open_at_baud(
        port_path: &str,
        baud: u32,
        timeout: Duration,
        target_high_baud: Option<u32>,
    ) -> Result<Self> {
        let port = serialport::new(port_path, baud)
            .timeout(Duration::from_millis(200))
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .flow_control(serialport::FlowControl::None)
            .open()?;

        let mut transport = Self {
            port,
            info: AdapterInfo {
                name: "Vgate vLinker FS USB".into(),
                port: port_path.to_string(),
                baud_rate: baud,
                firmware: String::new(),
                stn_version: None,
                supports_auto_bus_switch: false,
                supports_feps_18v: false,
                supports_can_fd: false,
                is_simulator: false,
            },
            active_bus: Bus::HsCan1,
            current_tx_id: None,
            timeout,
        };

        // Wake up and reset interpreter cleanly
        let _ = transport.port.write_all(b"\r");
        let _ = transport.port.flush();
        std::thread::sleep(Duration::from_millis(60));
        transport.drain_input();

        let reset_resp = transport.exec_at("ATZ", Duration::from_millis(1500))?;
        if !reset_resp.contains("ELM") && !reset_resp.contains("STN") && !reset_resp.contains("vLinker") {
            return Err(Error::AdapterError {
                command: "ATZ".into(),
                response: reset_resp,
            });
        }

        // Standard silent, deterministic framing setup
        transport.exec_at_ok("ATE0")?; // Echo off
        transport.exec_at_ok("ATL0")?; // Linefeeds off
        transport.exec_at_ok("ATS0")?; // Spaces off (faster serial throughput!)
        transport.exec_at_ok("ATH0")?; // Headers off (we set explicit ATCRA per ECU)
        transport.exec_at_ok("ATCAF1")?; // Hardware ISO-TP auto formatting
        transport.exec_at_ok("ATAL")?; // Allow long messages (>7 bytes)
        transport.exec_at_ok("ATST 64")?; // Timeout 100 * 4ms = 400ms per frame

        // Query ELM & STN / MIC3322 identification
        let ati = transport.exec_at("ATI", timeout).unwrap_or_default();
        let sti = transport.exec_at("STI", timeout).ok().filter(|s| !s.contains('?'));
        let stix = transport.exec_at("STIX", timeout).ok().filter(|s| !s.contains('?'));

        let combined = format!(
            "{} {} {}",
            ati,
            sti.as_deref().unwrap_or(""),
            stix.as_deref().unwrap_or("")
        );
        let lower = combined.to_ascii_lowercase();

        let is_vlinker_fs = lower.contains("vlinker") || lower.contains("mic3322");
        let is_stn2xxx = lower.contains("stn2120") || lower.contains("stn2255") || lower.contains("obdlink");
        let is_can_fd = lower.contains("stn2255") || lower.contains("fd");

        transport.info.firmware = ati.trim().to_string();
        transport.info.stn_version = stix.or(sti).map(|s| s.trim().to_string());
        transport.info.supports_auto_bus_switch = is_vlinker_fs || is_stn2xxx;
        transport.info.supports_feps_18v = is_vlinker_fs || lower.contains("stn2120") || lower.contains("obdlink ex");
        transport.info.supports_can_fd = is_can_fd;
        if is_vlinker_fs {
            transport.info.name = "Vgate vLinker FS USB".into();
        } else if is_stn2xxx {
            transport.info.name = "STN2xxx OBD-II Adapter".into();
        } else {
            transport.info.name = "ELM327 Compatible Adapter".into();
        }

        // Optional STN high-speed baud boost (e.g. 115200 -> 1,000,000 bps)
        if let Some(high_baud) = target_high_baud {
            if high_baud != baud && transport.info.stn_version.is_some() {
                if let Ok(()) = transport.negotiate_stn_baud(high_baud) {
                    transport.info.baud_rate = high_baud;
                }
            }
        }

        // Default to Ford HS-CAN1 (500 kbps, 11-bit ISO-TP on pins 6/14)
        transport.select_bus(Bus::HsCan1)?;

        Ok(transport)
    }

    fn negotiate_stn_baud(&mut self, new_baud: u32) -> Result<()> {
        let cmd = format!("STBR {new_baud}");
        self.write_line(&cmd)?;
        let resp = self.read_until_prompt(Duration::from_millis(500))?;
        if !resp.contains("OK") {
            return Err(Error::AdapterError {
                command: cmd,
                response: resp,
            });
        }
        // Switch host serial port baud rate and verify with carriage return
        self.port.set_baud_rate(new_baud)?;
        std::thread::sleep(Duration::from_millis(25));
        let confirm = self.exec_at("ATI", Duration::from_millis(500))?;
        if confirm.is_empty() {
            return Err(Error::AdapterError {
                command: "STBR confirm".into(),
                response: confirm,
            });
        }
        Ok(())
    }

    fn drain_input(&mut self) {
        let mut buf = [0u8; 256];
        loop {
            match self.port.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }

    fn write_line(&mut self, line: &str) -> Result<()> {
        self.drain_input();
        let bytes = format!("{line}\r");
        self.port.write_all(bytes.as_bytes())?;
        self.port.flush()?;
        Ok(())
    }

    fn read_until_prompt(&mut self, timeout: Duration) -> Result<String> {
        let start = Instant::now();
        let mut raw = Vec::with_capacity(256);
        let mut byte_buf = [0u8; 128];

        while start.elapsed() < timeout {
            match self.port.read(&mut byte_buf) {
                Ok(n) if n > 0 => {
                    raw.extend_from_slice(&byte_buf[..n]);
                    if raw.contains(&b'>') {
                        break;
                    }
                }
                Ok(_) => {}
                Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(Error::Io(e)),
            }
        }

        if !raw.contains(&b'>') {
            return Err(Error::Timeout {
                command: String::from_utf8_lossy(&raw).trim().to_string(),
            });
        }

        // Strip trailing '>' prompt and normalize CR/LF
        let text = String::from_utf8_lossy(&raw);
        let cleaned = text
            .trim_end_matches('>')
            .replace('\r', "\n")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");

        Ok(cleaned)
    }

    fn exec_at(&mut self, cmd: &str, timeout: Duration) -> Result<String> {
        self.write_line(cmd)?;
        self.read_until_prompt(timeout)
    }

    fn exec_at_ok(&mut self, cmd: &str) -> Result<()> {
        let resp = self.exec_at(cmd, self.timeout)?;
        if resp.contains("OK") || resp.is_empty() {
            Ok(())
        } else {
            Err(Error::AdapterError {
                command: cmd.to_string(),
                response: resp,
            })
        }
    }

    /// Configure target physical CAN header + hardware flow control + receive filter.
    fn configure_target(&mut self, tx_id: u32) -> Result<()> {
        if self.current_tx_id == Some(tx_id) {
            return Ok(());
        }
        let rx_id = tx_id + 8;

        self.exec_at_ok(&format!("ATSH {tx_id:03X}"))?;
        self.exec_at_ok(&format!("ATCRA {rx_id:03X}"))?;
        // Set ISO-TP Flow Control header & data (`30 00 00`: Continue To Send, BS=0, STmin=0)
        self.exec_at_ok(&format!("ATFCSH {tx_id:03X}"))?;
        self.exec_at_ok("ATFCSD 300000")?;
        self.exec_at_ok("ATFCSM 1")?;

        self.current_tx_id = Some(tx_id);
        Ok(())
    }
}

impl Transport for VlinkerTransport {
    fn info(&self) -> &AdapterInfo {
        &self.info
    }

    fn select_bus(&mut self, bus: Bus) -> Result<()> {
        if bus == Bus::CanFd && !self.info.supports_can_fd {
            return Err(Error::CanFdRequired {
                module: "CAN-FD Bus".into(),
                module_id: 0,
                reason: "Vgate vLinker FS USB supports HS-CAN1 (500k), HS-CAN2 (500k), and MS-CAN (125k), but does not have a native CAN-FD transceiver. Use a CAN-FD capable adapter (e.g. STN2255 / SocketCAN FD) for CAN-FD-exclusive modules on 2025–2026 FNV3 vehicles.".into(),
            });
        }

        // Switching bus invalidates cached CAN header/filter state
        self.current_tx_id = None;

        if self.info.supports_auto_bus_switch {
            match bus {
                Bus::HsCan1 => {
                    self.exec_at_ok("STP 33")?; // ISO 15765-4 11-bit 500 kbps on pins 6/14
                }
                Bus::MsCan => {
                    self.exec_at_ok("STP 53")?; // Ford MS-CAN 11-bit 125 kbps on pins 3/11
                }
                Bus::HsCan2 => {
                    // Ford FNV2 HS-CAN2 runs at 500 kbps on the MS-CAN transceiver pins (3 & 11)
                    self.exec_at_ok("STP 53")?;
                    self.exec_at_ok("STPBR 500000")?;
                }
                Bus::CanFd => {
                    // Future STN2255 CAN-FD preset placeholder
                    self.exec_at_ok("STP 33")?;
                }
            }
        } else {
            // Generic ELM327 fallback (HS-CAN only via ATSP6)
            match bus {
                Bus::HsCan1 => self.exec_at_ok("ATSP6")?,
                _ => {
                    return Err(Error::BusError(format!(
                        "Connected adapter ({}) does not support automatic switching to {}",
                        self.info.name,
                        bus.detail_label()
                    )));
                }
            }
        }

        self.active_bus = bus;
        Ok(())
    }

    fn active_bus(&self) -> Bus {
        self.active_bus
    }

    fn read_battery_voltage(&mut self) -> Result<f32> {
        let resp = self.exec_at("ATRV", self.timeout)?;
        let num = resp
            .trim()
            .trim_end_matches(['V', 'v'])
            .trim();
        num.parse::<f32>().map_err(|_| {
            Error::InvalidResponse(format!("Could not parse voltage from ATRV: '{resp}'"))
        })
    }

    fn send_raw_command(&mut self, cmd: &str) -> Result<String> {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            return Ok(String::new());
        }
        // Raw user command may alter headers/filters; clear cache defensively
        self.current_tx_id = None;
        self.exec_at(trimmed, self.timeout)
    }

    fn uds_exchange(&mut self, bus: Bus, tx_id: u32, payload: &[u8]) -> Result<Vec<u8>> {
        if self.active_bus != bus {
            self.select_bus(bus)?;
        }
        self.configure_target(tx_id)?;

        // Format payload as compact uppercase hex string (STN handles ISO-TP segmentation automatically)
        let mut hex_cmd = String::with_capacity(payload.len() * 2);
        for &b in payload {
            use std::fmt::Write;
            let _ = write!(&mut hex_cmd, "{b:02X}");
        }

        let mut resp_text = self.exec_at(&hex_cmd, self.timeout)?;

        // Handle UDS NRC 0x78 (Response Pending): some ECUs (like PCM/BCM during routines or writes)
        // emit `7F <sid> 78` before sending the final response.
        for _ in 0..8 {
            let parsed = parse_stn_isotp_response(&resp_text, bus, tx_id)?;
            if parsed.len() >= 3 && parsed[0] == 0x7F && parsed[2] == 0x78 {
                // Wait for the follow-up frame(s)
                resp_text = self.read_until_prompt(Duration::from_millis(4_000))?;
                continue;
            }
            return Ok(parsed);
        }

        Err(Error::Timeout {
            command: format!("0x{tx_id:03X}: {hex_cmd} (Response Pending timeout)"),
        })
    }
}

/// Parse STN / ELM327 (`ATCAF1`, `ATH0`, `ATS0`) single-frame or multi-frame ISO-TP output.
///
/// Examples of STN output:
/// - Single frame:
///   `62F19031464D4545354450304E4C413030303031`
/// - Multi-frame (`ATCAF1`):
///   ```text
///   014
///   0:62F19031464D
///   1:4545354450304E
///   2:4C413030303031
///   ```
pub fn parse_stn_isotp_response(raw: &str, bus: Bus, tx_id: u32) -> Result<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("NO DATA")
        || trimmed.contains("UNABLE TO CONNECT")
        || trimmed.contains("STOPPED")
    {
        return Err(Error::NoResponse {
            module_id: tx_id,
            bus: bus.short_label().to_string(),
        });
    }
    if trimmed.contains("CAN ERROR") || trimmed.contains("BUS ERROR") || trimmed.contains("ERROR") {
        return Err(Error::BusError(format!(
            "CAN error from 0x{tx_id:03X} on {}: {trimmed}",
            bus.short_label()
        )));
    }

    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("SEARCHING"))
        .collect();

    if lines.is_empty() {
        return Err(Error::NoResponse {
            module_id: tx_id,
            bus: bus.short_label().to_string(),
        });
    }

    // Check if multi-frame numbered format (`0:...`, `1:...`)
    let has_indexed_lines = lines.iter().any(|l| l.contains(':'));
    if has_indexed_lines {
        let mut expected_len: Option<usize> = None;
        let mut bytes = Vec::new();

        for line in lines {
            if let Some((_, hex_part)) = line.split_once(':') {
                let mut chunk = decode_hex_str(hex_part)?;
                bytes.append(&mut chunk);
            } else if line.len() <= 4 && line.chars().all(|c| c.is_ascii_hexdigit()) {
                // ISO-TP total length header line (e.g. "014" = 20 bytes)
                if let Ok(len) = usize::from_str_radix(line, 16) {
                    expected_len = Some(len);
                }
            }
        }

        if let Some(len) = expected_len {
            if bytes.len() > len {
                bytes.truncate(len);
            }
        }
        return Ok(bytes);
    }

    // Single-frame or unindexed response: pick last non-7F-78 hex line (or first valid hex line)
    let mut best: Option<Vec<u8>> = None;
    for line in lines {
        if let Ok(parsed) = decode_hex_str(line) {
            if parsed.len() >= 3 && parsed[0] == 0x7F && parsed[2] == 0x78 {
                if best.is_none() {
                    best = Some(parsed);
                }
                continue;
            }
            best = Some(parsed);
        }
    }

    best.ok_or_else(|| Error::IsoTp(format!("Could not parse STN output: '{trimmed}'")))
}

pub fn decode_hex_str(s: &str) -> Result<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return Err(Error::IsoTp(format!("Invalid hex length: '{s}'")));
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        let b = u8::from_str_radix(&clean[i..i + 2], 16)
            .map_err(|_| Error::IsoTp(format!("Invalid hex byte in '{s}'")))?;
        out.push(b);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_frame_isotp() {
        let parsed = parse_stn_isotp_response("62F1884D553554", Bus::HsCan1, 0x726).unwrap();
        assert_eq!(parsed, vec![0x62, 0xF1, 0x88, 0x4D, 0x55, 0x35, 0x54]);
    }

    #[test]
    fn parses_multiframe_isotp_with_length_header() {
        // Synthetic sample VIN: 1FMEE5DP0NLA00001
        let raw = "014\n0:62F19031464D45\n1:45354450304E4C\n2:41303030303100";
        let parsed = parse_stn_isotp_response(raw, Bus::HsCan1, 0x7E0).unwrap();
        assert_eq!(parsed.len(), 20);
        assert_eq!(&parsed[0..3], &[0x62, 0xF1, 0x90]);
        assert_eq!(&parsed[3..], b"1FMEE5DP0NLA00001");
    }

    #[test]
    fn skips_pending_7f_78_when_final_frame_follows() {
        let raw = "7F2E78\n6EDE00";
        let parsed = parse_stn_isotp_response(raw, Bus::HsCan1, 0x726).unwrap();
        assert_eq!(parsed, vec![0x6E, 0xDE, 0x00]);
    }
}
