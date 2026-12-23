use thiserror::Error;

use crate::uds::nrc::NegativeResponseCode;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Serial port error: {0}")]
    Serial(#[from] serialport::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Adapter not connected")]
    NotConnected,

    #[error("Adapter timeout waiting for response to '{command}'")]
    Timeout { command: String },

    #[error("Adapter returned error '{response}' for command '{command}'")]
    AdapterError { command: String, response: String },

    #[error("Bus communication error: {0}")]
    BusError(String),

    #[error("No response from module 0x{module_id:03X} on {bus}")]
    NoResponse { module_id: u32, bus: String },

    #[error("UDS negative response from 0x{module_id:03X} for service 0x{service:02X}: {nrc}")]
    UdsNegativeResponse {
        module_id: u32,
        service: u8,
        nrc: NegativeResponseCode,
    },

    #[error("Invalid UDS response: {0}")]
    InvalidResponse(String),

    #[error("ISO-TP reassembly error: {0}")]
    IsoTp(String),

    #[error("Write blocked by safety guard: {0}")]
    WriteProtected(String),

    #[error("Low battery voltage ({voltage:.2}V < {min_voltage:.2}V minimum) — connect a battery charger before programming")]
    LowBatteryVoltage { voltage: f32, min_voltage: f32 },

    #[error("As-Built parse error: {0}")]
    AsBuiltParse(String),

    #[error("As-Built checksum mismatch on {address}: expected 0x{expected:02X}, got 0x{actual:02X}")]
    ChecksumMismatch {
        address: String,
        expected: u8,
        actual: u8,
    },

    #[error("CAN-FD required for module {module} (0x{module_id:03X}): {reason}")]
    CanFdRequired {
        module: String,
        module_id: u32,
        reason: String,
    },

    #[error("Verification failed after write to {module} DID 0x{did:04X}: wrote {expected}, read back {actual}")]
    WriteVerificationFailed {
        module: String,
        did: u16,
        expected: String,
        actual: String,
    },
}
