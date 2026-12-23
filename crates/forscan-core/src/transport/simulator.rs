//! Realistic Virtual Ford Vehicle Bench Simulator.
//!
//! Speaks authentic UDS (0x10, 0x11, 0x14, 0x19, 0x22, 0x2E, 0x31, 0x3E) over `Transport`
//! so every single UI screen, diagnostic scan, DTC clear, Plain-English mod write, `.abt`
//! backup/restore, and live PID oscilloscope works identically offline at your desk
//! before plugging into your Bronco, Expedition, F-150, F-250, or F-450!

use std::collections::HashMap;
use std::time::Instant;

use crate::error::{Error, Result};
use crate::transport::{AdapterInfo, Bus, Transport};
use crate::uds::dids;
use crate::vehicle::modules::platform_expected_modules;
use crate::vehicle::VehiclePlatform;

#[derive(Debug, Clone)]
struct SimEcu {
    bus: Bus,
    part_number: String,
    strategy: String,
    calibration: String,
    vin: String,
    dtcs: Vec<[u8; 4]>,
    asbuilt_dids: HashMap<u16, Vec<u8>>,
}

pub struct SimulatorTransport {
    info: AdapterInfo,
    platform: VehiclePlatform,
    active_bus: Bus,
    ecus: HashMap<u32, SimEcu>,
    started_at: Instant,
    battery_voltage: f32,
}

impl SimulatorTransport {
    /// Spawn a simulated vehicle for any of the target Ford platforms.
    pub fn new(platform: VehiclePlatform) -> Self {
        let vin = platform.default_demo_vin().to_string();
        let mut ecus = HashMap::new();

        for spec in platform_expected_modules(platform) {
            let (part, strat, cal) = realistic_part_numbers(platform, spec.acronym);
            let mut asbuilt_dids = HashMap::new();

            // Populate realistic As-Built DIDs for interactive testing of all Livnitup F-150 & Bronco6G mods
            match spec.acronym {
                "BdyCM" => {
                    // Block 1 (726-01-01 & 726-01-02 Panic Alarm = 2 factory)
                    asbuilt_dids.insert(0xDE00, vec![0x01, 0x02, 0x03, 0x04, 0x05, 0x00, 0x02, 0x00, 0x00, 0x00]);
                    // Block 10 (726-10-01): TPMS threshold (0x27 = 39 PSI Bronco, 0x23 = 35 F150, 0x41/0x50 Super Duty)
                    let (f_psi, r_psi) = if platform.is_super_duty() {
                        (0x41, 0x50)
                    } else if platform == VehiclePlatform::Bronco2022Plus {
                        (0x27, 0x27)
                    } else {
                        (0x23, 0x23)
                    };
                    asbuilt_dids.insert(0xDE09, vec![0x01, f_psi, r_psi, 0x00, 0x00]);
                    // Block 11 (726-11-02) Global Windows
                    asbuilt_dids.insert(0xDE0A, vec![0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
                    // Block 15 (726-15-01) Tire Circumference (0A24 = 33" Bronco Badlands)
                    asbuilt_dids.insert(0xDE0E, vec![0x01, 0x01, 0x0A, 0x24, 0x00]);
                    // Block 31 (726-31-01) Keypad / Lighting config
                    asbuilt_dids.insert(0xDE1E, vec![0x01, 0x00, 0x00, 0x00, 0x00]);
                    // Block 39 (726-39-02) Bambi mode (factory = 0x01)
                    asbuilt_dids.insert(0xDE26, vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]);
                    // Block 41 (726-41-02) Dark Car mode (factory = 0x00)
                    asbuilt_dids.insert(0xDE28, vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
                    // Block 42 (726-42-01) Secure Idle + DRL Brightness (10 = factory dim)
                    asbuilt_dids.insert(0xDE29, vec![0x00, 0x00, 0x10, 0x00, 0x00]);
                    // Block 48 (726-48-02) Auto Start/Stop (factory = 0x01)
                    asbuilt_dids.insert(0xDE2F, vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
                    // Block 57 (726-57-01) 12V Power Point Timeout (0x11 = ~75 min)
                    asbuilt_dids.insert(0xDE38, vec![0x11, 0x00, 0x00, 0x00, 0x00]);
                    // Block 63 (726-63-02) Double Honk (factory = 0x01 in byte 1 low nibble -> xxx1)
                    asbuilt_dids.insert(0xDE3E, vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00]);
                }
                "ABS" => {
                    // Block 4 (760-04-01..03): Bronco G.O.A.T. modes on line 3 (bytes 10..15)
                    // Factory Badlands: 0000 0001 89 (no Baja=0, Rock=1, no Mud=8, no Sport=9)
                    asbuilt_dids.insert(
                        0xDE03,
                        vec![
                            0x01, 0x00, 0x00, 0x00, 0x00,
                            0x00, 0x00, 0x00, 0x00, 0x00,
                            0x00, 0x00, 0x00, 0x01, 0x89,
                        ],
                    );
                }
                "IPC" => {
                    // Block 1 (720-01-01 Seatbelt=6 & 720-01-02 Door Ajar=2)
                    asbuilt_dids.insert(0xDE00, vec![0x43, 0x01, 0x00, 0x60, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00]);
                    // Block 7 (720-07-01 Digital Temps=0 & 720-07-02 DPF Screen=0)
                    asbuilt_dids.insert(0xDE06, vec![0x84, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
                }
                "APIM" => {
                    // Block 1, Block 2 (7D0-02-01 Nav=55 + Splash), Block 9 (7D0-09-01 Global Win / Glare-Free)
                    asbuilt_dids.insert(0xDE00, vec![0x2A, 0x2A, 0x04, 0x06, 0x00]);
                    let splash = if platform == VehiclePlatform::Bronco2022Plus { 0x0C } else { 0x01 };
                    asbuilt_dids.insert(0xDE01, vec![0x55, 0x53, splash, 0x06, 0x00]);
                    asbuilt_dids.insert(0xDE08, vec![0x00, 0x00, 0x00, 0x00, 0x00]);
                }
                "DDM" | "PDM" => {
                    // Block 3 (740/741-03-01 Autofold & Reverse Tilt)
                    asbuilt_dids.insert(0xDE02, vec![0x00, 0x00, 0x00]);
                    // Block 6 (740/741-06-01 & 06-02 Global Windows)
                    asbuilt_dids.insert(0xDE05, vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
                }
                "IPMA" => {
                    // Block 1 (706-01-01 Glare-Free Matrix)
                    asbuilt_dids.insert(0xDE00, vec![0x00, 0x00, 0x00, 0x00, 0x00]);
                }
                "ACM" => {
                    // Block 1 (727-01-01 ESE=2 & 727-01-02 Bronco EQ=1)
                    asbuilt_dids.insert(0xDE00, vec![0x00, 0x00, 0x02, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
                }
                "SCCM" => {
                    // Block 1 (724-01-01 Turn signal flash count = 3 flashes -> 0x60)
                    asbuilt_dids.insert(0xDE00, vec![0x00, 0x20, 0x60, 0x00, 0x00]);
                }
                _ => {
                    asbuilt_dids.insert(0xDE00, vec![0x01, 0x00, 0x12, 0x34, 0x56]);
                    asbuilt_dids.insert(0xDE01, vec![0x00, 0x00, 0x00, 0x00, 0x01]);
                }
            }

            // Seed a couple realistic sample DTCs so the DTC scanner demonstrates real diagnostics immediately
            let mut dtcs = Vec::new();
            match (platform, spec.acronym) {
                (VehiclePlatform::Bronco2022Plus, "BdyCM") => {
                    // U3003:16 Battery Voltage Below Threshold (Intermittent/History)
                    dtcs.push([0xF0, 0x03, 0x16, 0x28]);
                }
                (VehiclePlatform::Bronco2022Plus, "IPMB") => {
                    // B115E:08 Camera Module Bus Signal (Pending)
                    dtcs.push([0x91, 0x5E, 0x08, 0x04]);
                }
                (VehiclePlatform::F250_2022Plus | VehiclePlatform::F450_2022Plus, "PCM") => {
                    // P2463:00 DPF Restriction - Soot Accumulation
                    dtcs.push([0x24, 0x63, 0x00, 0x0C]);
                }
                (VehiclePlatform::F150_2022Plus, "PCM") => {
                    // P160A:00 Reconfiguration Error (after tire size tweak)
                    dtcs.push([0x16, 0x0A, 0x00, 0x08]);
                }
                (VehiclePlatform::Expedition2026, "APIM") => {
                    // U0253:87 Lost Comm after OTA
                    dtcs.push([0xC2, 0x53, 0x87, 0x20]);
                }
                _ => {}
            }

            ecus.insert(
                spec.tx_id,
                SimEcu {
                    bus: spec.default_bus,
                    part_number: part,
                    strategy: strat,
                    calibration: cal,
                    vin: vin.clone(),
                    dtcs,
                    asbuilt_dids,
                },
            );
        }

        Self {
            info: AdapterInfo {
                name: format!("Bench Simulator — {}", platform.display_name()),
                port: "SIM://vlinker-fs-virtual".into(),
                baud_rate: 1_000_000,
                firmware: "vLinker FS v2.3.04 MIC3322 (Simulated)".into(),
                stn_version: Some("STN2120 v5.6.5 (Simulated)".into()),
                supports_auto_bus_switch: true,
                supports_feps_18v: true,
                supports_can_fd: false, // Mirror real vLinker FS capabilities honestly!
                is_simulator: true,
            },
            platform,
            active_bus: Bus::HsCan1,
            ecus,
            started_at: Instant::now(),
            battery_voltage: 12.68,
        }
    }

    fn simulate_live_pid(&self, did: u16) -> Option<Vec<u8>> {
        let t = self.started_at.elapsed().as_secs_f64();
        let wave = (t * 0.85).sin();
        let slow = (t * 0.25).sin();

        match did {
            // RPM (idle ~750 to mild rev ~2400)
            0xF40C => {
                let rpm = 1250.0 + 750.0 * wave + 250.0 * (t * 2.1).cos();
                let raw = (rpm.clamp(650.0, 5500.0) * 4.0) as u16;
                Some(vec![(raw >> 8) as u8, (raw & 0xFF) as u8])
            }
            // MAP kPa -> Boost PSI
            0xF40B => {
                let boost_psi = (6.0 + 9.5 * wave.max(-0.5)).clamp(-4.0, 21.0);
                let map_kpa = (boost_psi / 0.145_038 + 101.325).clamp(25.0, 255.0) as u8;
                Some(vec![map_kpa])
            }
            // Coolant Temp (~196°F = 91°C -> +40 = 131)
            0xF405 => {
                let temp_c = 91.0 + 3.5 * slow;
                Some(vec![(temp_c + 40.0) as u8])
            }
            // Ford Trans Temp (0.1°C signed -> ~188°F = 86.7°C -> 867)
            0x1E1C => {
                let temp_c = 86.5 + 4.0 * slow;
                let raw = (temp_c * 10.0) as i16 as u16;
                Some(vec![(raw >> 8) as u8, (raw & 0xFF) as u8])
            }
            // Speed (km/h)
            0xF40D => {
                let mph = (38.0 + 22.0 * slow).max(0.0);
                let kmh = (mph / 0.621_371).clamp(0.0, 250.0) as u8;
                Some(vec![kmh])
            }
            // Throttle %
            0xF411 => {
                let pct = (24.0 + 22.0 * wave.max(-0.4)).clamp(8.0, 95.0);
                Some(vec![(pct * 2.55) as u8])
            }
            // Battery Voltage mV
            0xF442 => {
                let mv = ((14.15 + 0.08 * wave) * 1000.0) as u16;
                Some(vec![(mv >> 8) as u8, (mv & 0xFF) as u8])
            }
            // Intake Air Temp (~84°F = 29°C)
            0xF40F => {
                let temp_c = 29.0 + 3.0 * slow;
                Some(vec![(temp_c + 40.0) as u8])
            }
            // Ignition Timing
            0xF40E => {
                let deg = 14.0 + 6.0 * wave;
                Some(vec![((deg + 64.0) * 2.0) as u8])
            }
            // 6.7L PowerStroke DPF Soot %
            0x042C => {
                let pct = if self.platform.is_super_duty() {
                    68.0 + 4.0 * slow
                } else {
                    0.0
                };
                let raw = (pct * 100.0) as u16;
                Some(vec![(raw >> 8) as u8, (raw & 0xFF) as u8])
            }
            // 6.7L PowerStroke EGT1
            0x0434 => {
                let egt_c = 340.0 + 75.0 * wave;
                let raw = ((egt_c + 40.0) * 10.0) as u16;
                Some(vec![(raw >> 8) as u8, (raw & 0xFF) as u8])
            }
            // 6.7L PowerStroke DEF Level %
            0x046E => Some(vec![198]), // ~78%
            _ => None,
        }
    }
}

impl Transport for SimulatorTransport {
    fn info(&self) -> &AdapterInfo {
        &self.info
    }

    fn select_bus(&mut self, bus: Bus) -> Result<()> {
        if bus == Bus::CanFd {
            return Err(Error::CanFdRequired {
                module: "CAN-FD Bus".into(),
                module_id: 0,
                reason: "Simulated vLinker FS USB mirrors classic HS/MS/HS2-CAN hardware.".into(),
            });
        }
        self.active_bus = bus;
        Ok(())
    }

    fn active_bus(&self) -> Bus {
        self.active_bus
    }

    fn read_battery_voltage(&mut self) -> Result<f32> {
        let jitter = (self.started_at.elapsed().as_secs_f32() * 0.7).sin() * 0.04;
        Ok(self.battery_voltage + jitter)
    }

    fn send_raw_command(&mut self, cmd: &str) -> Result<String> {
        let up = cmd.trim().to_ascii_uppercase();
        let resp = match up.as_str() {
            "ATZ" => "ELM327 v2.3 (vLinker FS Simulator)".into(),
            "ATI" => "ELM327 v2.3".into(),
            "STI" => "STN2120 v5.6.5".into(),
            "STIX" => "vLinker FS v2.3.04 MIC3322".into(),
            "ATRV" => format!("{:.2}V", self.read_battery_voltage()?),
            "STP 33" => {
                self.active_bus = Bus::HsCan1;
                "OK (HS-CAN1 500 kbps, Pins 6/14)".into()
            }
            "STP 53" => {
                self.active_bus = Bus::MsCan;
                "OK (MS-CAN 125 kbps, Pins 3/11)".into()
            }
            "STPBR 500000" => {
                self.active_bus = Bus::HsCan2;
                "OK (HS-CAN2 500 kbps, Pins 3/11)".into()
            }
            _ if up.starts_with("AT") || up.starts_with("ST") => "OK".into(),
            _ => format!("SIM ECHO: {up}"),
        };
        Ok(resp)
    }

    fn uds_exchange(&mut self, bus: Bus, tx_id: u32, payload: &[u8]) -> Result<Vec<u8>> {
        self.select_bus(bus)?;
        let Some(ecu) = self.ecus.get(&tx_id) else {
            return Err(Error::NoResponse {
                module_id: tx_id,
                bus: bus.short_label().to_string(),
            });
        };
        if ecu.bus != bus {
            return Err(Error::NoResponse {
                module_id: tx_id,
                bus: bus.short_label().to_string(),
            });
        }

        let sid = *payload.first().unwrap_or(&0);
        match sid {
            // DiagnosticSessionControl
            0x10 => {
                let sub = *payload.get(1).unwrap_or(&0x01);
                Ok(vec![0x50, sub, 0x00, 0x32, 0x01, 0xF4])
            }
            // ECUReset
            0x11 => {
                let sub = *payload.get(1).unwrap_or(&0x01);
                Ok(vec![0x51, sub])
            }
            // TesterPresent
            0x3E => Ok(vec![0x7E, 0x00]),
            // ClearDiagnosticInformation
            0x14 => {
                if let Some(e) = self.ecus.get_mut(&tx_id) {
                    e.dtcs.clear();
                }
                Ok(vec![0x54])
            }
            // ReadDTCInformation
            0x19 => {
                let mut out = vec![0x59, 0x02, 0xFF];
                for rec in &ecu.dtcs {
                    out.extend_from_slice(rec);
                }
                Ok(out)
            }
            // ReadDataByIdentifier
            0x22 if payload.len() >= 3 => {
                let did = ((payload[1] as u16) << 8) | (payload[2] as u16);
                let data: Option<Vec<u8>> = match did {
                    dids::VEHICLE_MANUFACTURER_SPARE_PART_NUMBER => {
                        Some(ecu.part_number.as_bytes().to_vec())
                    }
                    dids::STRATEGY_SW_NUMBER => Some(ecu.strategy.as_bytes().to_vec()),
                    dids::CALIBRATION_SW_NUMBER => Some(ecu.calibration.as_bytes().to_vec()),
                    dids::VIN => Some(ecu.vin.as_bytes().to_vec()),
                    d if (0xDE00..=0xDEFF).contains(&d) => ecu.asbuilt_dids.get(&d).cloned(),
                    other => self.simulate_live_pid(other),
                };

                match data {
                    Some(bytes) => {
                        let mut resp = Vec::with_capacity(3 + bytes.len());
                        resp.push(0x62);
                        resp.push(payload[1]);
                        resp.push(payload[2]);
                        resp.extend_from_slice(&bytes);
                        Ok(resp)
                    }
                    None => Ok(vec![0x7F, 0x22, 0x31]), // NRC RequestOutOfRange
                }
            }
            // WriteDataByIdentifier
            0x2E if payload.len() >= 4 => {
                let did = ((payload[1] as u16) << 8) | (payload[2] as u16);
                let new_data = payload[3..].to_vec();
                if let Some(e) = self.ecus.get_mut(&tx_id) {
                    e.asbuilt_dids.insert(did, new_data);
                }
                Ok(vec![0x6E, payload[1], payload[2]])
            }
            // RoutineControl
            0x31 if payload.len() >= 4 => {
                Ok(vec![0x71, payload[1], payload[2], payload[3], 0x00])
            }
            _ => Ok(vec![0x7F, sid, 0x11]), // ServiceNotSupported
        }
    }
}

/// Provide authentic part numbers (matching the user's actual 2022 Bronco log for Bronco!).
fn realistic_part_numbers(platform: VehiclePlatform, acronym: &str) -> (String, String, String) {
    if platform == VehiclePlatform::Bronco2022Plus {
        let (p, s, c) = match acronym {
            "PCM" => ("MB3A-12A650-AYB", "NB3A-14C204-AHH", "MB3A-12A650-AYB"),
            "BdyCM" => ("MU5T-14B476-LAH", "MU5T-14C184-AAH", "MU5T-14B476-LAH"),
            "GWM" => ("MU5T-14G650-GAG", "MB3T-14H021-UFE", "MU5T-14G650-GAG"),
            "ABS" => ("MB3C-2C219-XA", "MB3C-2D053-XC", "MB3C-2C219-XC"),
            "PSCM" => ("NB3C-3F964-DD", "NB3C-14D003-AB", "NB3C-14D004-DD"),
            "IPC" => ("M2DT-10849-AG", "M2DT-14C026-AG", "M2DT-14C088-AF"),
            "APIM" => ("PU5T-14G670-PMG", "PU5T-14G676-JC", "MU5T-14G677-ABA"),
            "IPMA" => ("M2DT-19H406-CH", "M2DT-14F397-AH", "M2DT-14F398-AH"),
            "IPMB" => ("M2DT-19H423-AJ", "M2DT-14F017-AJ", "M2DT-14F018-AD"),
            "AWD" => ("MB3A-7P238-FA", "MB3A-14G576-AM", "MB3A-7P238-AM"),
            "CHCM" => ("NB3V-14E090-AB", "NB3V-14E093-AB", "NB3V-14E090-AB"),
            "ATCM" => ("M2DT-14G066-FA", "M2DT-14D024-AA", "M2DT-14G066-FA"),
            "BCM_C" => ("MB3T-14D068-NBM", "MB3T-14G630-AEH", "MB3T-14G631-EAL"),
            "ACM" => ("M2DT-18K810-FEF", "JX7T-14C302-BZ", "ML3T-14C303-FEK"),
            "DSP" => ("M1PT-18B849-AL", "ML8T-14C589-AD", "ML8T-18B849-AD"),
            "HVAC" => ("N2DT-18C612-DD", "N2DT-18D619-AE", "N2DT-18C612-DD"),
            "DDM" => ("MU5T-14B531-CN", "MU5T-14C064-CN", "MU5T-14B531-CN"),
            "PDM" => ("MU5T-14B533-CN", "MU5T-14C108-CN", "MU5T-14B533-CN"),
            "RCM" => ("MB3T-14B321-CB", "ML3T-14C028-BA", "MB3T-14B321-CB"),
            "SCCM" => ("M2DT-3F944-CC", "M2DT-14C579-AC", "M2DT-3F944-CC"),
            "TCU" => ("MU5T-14H074-FLB", "SU5T-14H085-UG", "MU5T-14H074-FLB"),
            "C-CM" => ("M2DT-9G768-AC", "M2DT-14D049-AB", "M2DT-9G768-AC"),
            "SIMA" => ("M2DT-13F700-CC", "M2DT-13E796-AC", "M2DT-13F700-CC"),
            "SODL" => ("M2DT-14C689-AB", "M2DT-14D368-AB", "M2DT-14C689-AB"),
            "SODR" => ("M2DT-14C689-BB", "M2DT-14D368-BB", "M2DT-14C689-BB"),
            "OCS" => ("N2DB-14B422-AA", "NL1B-14D224-AA", "N2DB-14D225-AA"),
            "RTM" => ("ML3T-15K619-JB", "ML3T-14G090-CB", "ML3T-15K619-JB"),
            "PAM" => ("LU5T-15K866-CH", "LU5T-14C090-CH", "LU5T-15K866-CH"),
            "WACM" => ("M1PT-19J235-BA", "LL1T-14G583-BA", "LL1T-14G584-BA"),
            _ => ("M2DT-14000-AA", "M2DT-14C000-AA", "M2DT-14000-AA"),
        };
        return (p.into(), s.into(), c.into());
    }

    let prefix = match platform {
        VehiclePlatform::Expedition2026 => "TL1T",
        VehiclePlatform::F150_2022Plus => "NL3T",
        VehiclePlatform::F250_2022Plus | VehiclePlatform::F450_2022Plus => "PC3T",
        _ => "MU5T",
    };
    (
        format!("{prefix}-14{acronym}-AA"),
        format!("{prefix}-14C{acronym}-AB"),
        format!("{prefix}-14{acronym}-AC"),
    )
}
