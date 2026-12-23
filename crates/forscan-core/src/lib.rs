//! `forscan-core`: Native Rust Ford OBD-II / UDS / ISO-TP / STN vLinker FS engine.
//!
//! Designed specifically for modern Ford vehicles (2022+ Bronco, 2022+ F-150,
//! 2022+ F-250/F-450 Super Duty, and 2025/2026 Expedition) using the
//! Vgate vLinker FS USB (STN / MIC3322) adapter with automatic HS-CAN / MS-CAN / HS-CAN2
//! switching, plus a full bench simulator for offline testing and safety training.

pub mod asbuilt;
pub mod error;
pub mod service;
pub mod transport;
pub mod uds;
pub mod vehicle;

pub use error::{Error, Result};
