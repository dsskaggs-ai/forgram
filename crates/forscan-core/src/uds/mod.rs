//! ISO 14229-1 Unified Diagnostic Services (UDS) client over any `Transport`.

pub mod dtc;
pub mod nrc;

use crate::error::{Error, Result};
use crate::transport::{Bus, Transport};
use crate::uds::dtc::Dtc;
use crate::uds::nrc::NegativeResponseCode;

/// Standard UDS Diagnostic Session types (Service 0x10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DiagnosticSession {
    Default = 0x01,
    Programming = 0x02,
    Extended = 0x03,
}

/// Standard UDS ECU Reset types (Service 0x11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResetType {
    HardReset = 0x01,
    KeyOffOnReset = 0x02,
    SoftReset = 0x03,
}

/// Standard Ford / ISO 14229 Identification DIDs.
pub mod dids {
    pub const ACTIVE_DIAGNOSTIC_SESSION: u16 = 0xF186;
    pub const VEHICLE_MANUFACTURER_SPARE_PART_NUMBER: u16 = 0xF113; // Ford Part Number (e.g. MU5T-14B476-LAH)
    pub const CORE_ASSEMBLY_PART_NUMBER: u16 = 0xF111;
    pub const HARDWARE_PART_NUMBER: u16 = 0xF110;
    pub const STRATEGY_SW_NUMBER: u16 = 0xF188; // Ford Strategy (e.g. MU5T-14C184-AAH)
    pub const CALIBRATION_SW_NUMBER: u16 = 0xF124; // Ford Calibration
    pub const ECU_SERIAL_NUMBER: u16 = 0xF18C;
    pub const VIN: u16 = 0xF190;
    pub const ODOMETER_KM: u16 = 0xDD01;
}

/// High-level UDS diagnostic session helper bound to a `Transport`.
pub struct UdsClient<'a, T: Transport + ?Sized> {
    transport: &'a mut T,
}

impl<'a, T: Transport + ?Sized> UdsClient<'a, T> {
    pub fn new(transport: &'a mut T) -> Self {
        Self { transport }
    }

    /// Low-level UDS request/response exchange with automatic NRC 0x7F decoding.
    pub fn request(&mut self, bus: Bus, tx_id: u32, payload: &[u8]) -> Result<Vec<u8>> {
        if payload.is_empty() {
            return Err(Error::InvalidResponse("Empty UDS request".into()));
        }
        let sid = payload[0];
        let resp = self.transport.uds_exchange(bus, tx_id, payload)?;

        if resp.is_empty() {
            return Err(Error::InvalidResponse("Empty UDS response".into()));
        }

        // Negative response: 0x7F <requested_sid> <nrc>
        if resp[0] == 0x7F {
            if resp.len() >= 3 {
                return Err(Error::UdsNegativeResponse {
                    module_id: tx_id,
                    service: resp[1],
                    nrc: NegativeResponseCode(resp[2]),
                });
            }
            return Err(Error::InvalidResponse(format!(
                "Truncated negative response: {:02X?}",
                resp
            )));
        }

        // Positive response SID must be request SID + 0x40
        let expected_sid = sid.wrapping_add(0x40);
        if resp[0] != expected_sid {
            return Err(Error::InvalidResponse(format!(
                "Expected positive SID 0x{:02X}, got 0x{:02X} (raw: {:02X?})",
                expected_sid, resp[0], resp
            )));
        }

        Ok(resp)
    }

    /// Service 0x10: Switch diagnostic session (Default / Programming / Extended).
    pub fn set_session(&mut self, bus: Bus, tx_id: u32, session: DiagnosticSession) -> Result<()> {
        self.request(bus, tx_id, &[0x10, session as u8])?;
        Ok(())
    }

    /// Service 0x3E: Tester Present (keeps Extended Diagnostic Session alive).
    pub fn tester_present(&mut self, bus: Bus, tx_id: u32) -> Result<()> {
        let _ = self.request(bus, tx_id, &[0x3E, 0x00])?;
        Ok(())
    }

    /// Service 0x11: ECU Reset (Hard, KeyOffOn, or Soft).
    pub fn ecu_reset(&mut self, bus: Bus, tx_id: u32, reset_type: ResetType) -> Result<()> {
        self.request(bus, tx_id, &[0x11, reset_type as u8])?;
        Ok(())
    }

    /// Service 0x22: Read Data By Identifier (returns raw DID payload bytes without the 3-byte header).
    pub fn read_did(&mut self, bus: Bus, tx_id: u32, did: u16) -> Result<Vec<u8>> {
        let hi = (did >> 8) as u8;
        let lo = (did & 0xFF) as u8;
        let resp = self.request(bus, tx_id, &[0x22, hi, lo])?;
        if resp.len() < 3 || resp[1] != hi || resp[2] != lo {
            return Err(Error::InvalidResponse(format!(
                "Unexpected ReadDID response for 0x{did:04X}: {:02X?}",
                resp
            )));
        }
        Ok(resp[3..].to_vec())
    }

    /// Service 0x22 helper returning trimmed printable ASCII string (useful for VIN, Part Number, Strategy).
    pub fn read_did_ascii(&mut self, bus: Bus, tx_id: u32, did: u16) -> Result<String> {
        let bytes = self.read_did(bus, tx_id, did)?;
        let s: String = bytes
            .into_iter()
            .take_while(|&b| b != 0x00)
            .filter(|b| b.is_ascii_graphic() || *b == b' ')
            .map(|b| b as char)
            .collect();
        Ok(s.trim().to_string())
    }

    /// Service 0x2E: Write Data By Identifier.
    /// Callers MUST enforce safety guards & backups before invoking this!
    pub fn write_did(&mut self, bus: Bus, tx_id: u32, did: u16, data: &[u8]) -> Result<()> {
        let hi = (did >> 8) as u8;
        let lo = (did & 0xFF) as u8;
        let mut req = Vec::with_capacity(3 + data.len());
        req.push(0x2E);
        req.push(hi);
        req.push(lo);
        req.extend_from_slice(data);
        let resp = self.request(bus, tx_id, &req)?;
        if resp.len() < 3 || resp[1] != hi || resp[2] != lo {
            return Err(Error::InvalidResponse(format!(
                "Unexpected WriteDID ack for 0x{did:04X}: {:02X?}",
                resp
            )));
        }
        Ok(())
    }

    /// Service 0x19 sub-function 0x02: Read DTCs by Status Mask (default 0x8F = confirmed/pending/active/MIL).
    pub fn read_dtcs(
        &mut self,
        bus: Bus,
        tx_id: u32,
        module_acronym: &str,
        status_mask: u8,
    ) -> Result<Vec<Dtc>> {
        let resp = self.request(bus, tx_id, &[0x19, 0x02, status_mask])?;
        if resp.len() < 3 {
            return Ok(Vec::new());
        }
        // Format: [0x59, 0x02, availability_mask, (hi, mid, ftb, status) * N]
        let mut out = Vec::new();
        for chunk in resp[3..].chunks_exact(4) {
            let record = [chunk[0], chunk[1], chunk[2], chunk[3]];
            // Skip all-zero padding records
            if record[0] == 0 && record[1] == 0 && record[2] == 0 {
                continue;
            }
            out.push(Dtc::from_uds_record(module_acronym, tx_id, record));
        }
        Ok(out)
    }

    /// Service 0x14: Clear Diagnostic Information (all DTCs in module: group 0xFFFFFF).
    pub fn clear_dtcs(&mut self, bus: Bus, tx_id: u32) -> Result<()> {
        self.request(bus, tx_id, &[0x14, 0xFF, 0xFF, 0xFF])?;
        Ok(())
    }

    /// Service 0x31: Routine Control (Start=0x01, Stop=0x02, RequestResults=0x03).
    pub fn routine_control(
        &mut self,
        bus: Bus,
        tx_id: u32,
        subfunction: u8,
        routine_id: u16,
        option_record: &[u8],
    ) -> Result<Vec<u8>> {
        let hi = (routine_id >> 8) as u8;
        let lo = (routine_id & 0xFF) as u8;
        let mut req = Vec::with_capacity(4 + option_record.len());
        req.push(0x31);
        req.push(subfunction);
        req.push(hi);
        req.push(lo);
        req.extend_from_slice(option_record);
        let resp = self.request(bus, tx_id, &req)?;
        if resp.len() < 4 {
            return Err(Error::InvalidResponse(format!(
                "Truncated RoutineControl response: {:02X?}",
                resp
            )));
        }
        Ok(resp[4..].to_vec())
    }
}
