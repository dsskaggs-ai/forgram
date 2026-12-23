use serde::{Deserialize, Serialize};
use std::fmt;

/// ISO 14229-1 UDS Negative Response Codes (Service 0x7F).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NegativeResponseCode(pub u8);

impl NegativeResponseCode {
    pub const GENERAL_REJECT: Self = Self(0x10);
    pub const SERVICE_NOT_SUPPORTED: Self = Self(0x11);
    pub const SUBFUNCTION_NOT_SUPPORTED: Self = Self(0x12);
    pub const INCORRECT_MESSAGE_LENGTH: Self = Self(0x13);
    pub const RESPONSE_TOO_LONG: Self = Self(0x14);
    pub const BUSY_REPEAT_REQUEST: Self = Self(0x21);
    pub const CONDITIONS_NOT_CORRECT: Self = Self(0x22);
    pub const REQUEST_SEQUENCE_ERROR: Self = Self(0x24);
    pub const REQUEST_OUT_OF_RANGE: Self = Self(0x31);
    pub const SECURITY_ACCESS_DENIED: Self = Self(0x33);
    pub const INVALID_KEY: Self = Self(0x35);
    pub const EXCEEDED_NUMBER_OF_ATTEMPTS: Self = Self(0x36);
    pub const REQUIRED_TIME_DELAY_NOT_EXPIRED: Self = Self(0x37);
    pub const UPLOAD_DOWNLOAD_NOT_ACCEPTED: Self = Self(0x70);
    pub const TRANSFER_DATA_SUSPENDED: Self = Self(0x71);
    pub const GENERAL_PROGRAMMING_FAILURE: Self = Self(0x72);
    pub const WRONG_BLOCK_SEQUENCE_COUNTER: Self = Self(0x73);
    pub const RESPONSE_PENDING: Self = Self(0x78);
    pub const SUBFUNCTION_NOT_SUPPORTED_IN_ACTIVE_SESSION: Self = Self(0x7E);
    pub const SERVICE_NOT_SUPPORTED_IN_ACTIVE_SESSION: Self = Self(0x7F);

    pub fn is_response_pending(self) -> bool {
        self.0 == 0x78
    }

    pub fn description(self) -> &'static str {
        match self.0 {
            0x10 => "General Reject",
            0x11 => "Service Not Supported",
            0x12 => "Sub-Function Not Supported",
            0x13 => "Incorrect Message Length or Invalid Format",
            0x14 => "Response Too Long",
            0x21 => "Busy — Repeat Request",
            0x22 => "Conditions Not Correct (check ignition ON / engine OFF / Park)",
            0x24 => "Request Sequence Error",
            0x25 => "No Response From Sub-Net Component",
            0x26 => "Failure Prevents Execution of Requested Action",
            0x31 => "Request Out of Range (DID/parameter not supported on this module)",
            0x33 => "Security Access Denied (module requires UDS 0x27 Seed-Key unlock)",
            0x35 => "Invalid Security Key",
            0x36 => "Exceeded Number of Security Attempts",
            0x37 => "Required Time Delay Not Expired (wait 10s before retrying)",
            0x70 => "Upload/Download Not Accepted",
            0x71 => "Transfer Data Suspended",
            0x72 => "General Programming Failure",
            0x73 => "Wrong Block Sequence Counter",
            0x78 => "Request Correctly Received — Response Pending",
            0x7E => "Sub-Function Not Supported in Active Session",
            0x7F => "Service Not Supported in Active Session (switch to Extended Session 0x03)",
            0x81 => "RPM Too High (turn engine OFF, keep ignition ON)",
            0x83 => "Engine Is Running (turn engine OFF, keep ignition ON)",
            0x88 => "Vehicle Speed Too High (vehicle must be stationary)",
            0x92 => "Voltage Too High",
            0x93 => "Voltage Too Low (connect battery charger)",
            _ => "Unknown / Manufacturer-Specific Negative Response",
        }
    }
}

impl fmt::Display for NegativeResponseCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NRC 0x{:02X} ({})", self.0, self.description())
    }
}
