//! Ford As-Built data model, DID mapping, diffing, checksum engine, and backup management.

pub mod abt;
pub mod backup;
pub mod checksum;

use serde::{Deserialize, Serialize};

use crate::asbuilt::checksum::{compute_checksum, format_asbuilt_groups, verify_line_checksum};

/// A single Ford As-Built line (e.g. `726-01-01 0102 0304 053E`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsBuiltLine {
    /// 11-bit module CAN request ID (e.g. `0x726` for BdyCM, `0x7D0` for APIM, `0x720` for IPC).
    pub module_id: u16,
    /// Block number (1-indexed, e.g. `1` maps to UDS DID `0xDE00` on standard UDS As-Built modules).
    pub block: u16,
    /// Line number within the block (1-indexed; each line holds up to 5 payload bytes + 1 checksum byte).
    pub line: u8,
    /// Data payload bytes *excluding* the trailing checksum byte.
    pub data: Vec<u8>,
    /// Current trailing checksum byte (stored separately so invalid/uncorrected checksums can be highlighted).
    pub checksum: u8,
}

impl AsBuiltLine {
    /// Create a line from full bytes including trailing checksum.
    pub fn from_full_bytes(module_id: u16, block: u16, line: u8, full_bytes: Vec<u8>) -> Self {
        if full_bytes.is_empty() {
            return Self {
                module_id,
                block,
                line,
                data: Vec::new(),
                checksum: 0,
            };
        }
        let checksum = *full_bytes.last().unwrap();
        let data = full_bytes[..full_bytes.len() - 1].to_vec();
        Self {
            module_id,
            block,
            line,
            data,
            checksum,
        }
    }

    /// Create a line from payload bytes and auto-compute its Ford checksum.
    pub fn from_data(module_id: u16, block: u16, line: u8, data: Vec<u8>) -> Self {
        let checksum = compute_checksum(module_id, block, line, &data);
        Self {
            module_id,
            block,
            line,
            data,
            checksum,
        }
    }

    /// Standard Ford address label, e.g. `726-01-01`.
    pub fn address(&self) -> String {
        format!("{:03X}-{:02}-{:02}", self.module_id, self.block, self.line)
    }

    /// Corresponding UDS As-Built DID (`0xDE00 + (block - 1)` for standard Ford UDS modules).
    pub fn uds_did(&self) -> u16 {
        0xDE00u16.saturating_add(self.block.saturating_sub(1))
    }

    pub fn expected_checksum(&self) -> u8 {
        compute_checksum(self.module_id, self.block, self.line, &self.data)
    }

    pub fn checksum_valid(&self) -> bool {
        let full = self.full_bytes();
        verify_line_checksum(self.module_id, self.block, self.line, &full).0
    }

    pub fn recalculate_checksum(&mut self) {
        self.checksum = self.expected_checksum();
    }

    pub fn full_bytes(&self) -> Vec<u8> {
        let mut v = self.data.clone();
        v.push(self.checksum);
        v
    }

    pub fn full_bytes_with_valid_checksum(&self) -> Vec<u8> {
        let mut v = self.data.clone();
        v.push(self.expected_checksum());
        v
    }

    /// Formatted hex groups string (e.g. `0102 0304 053E`).
    pub fn formatted_hex(&self) -> String {
        format_asbuilt_groups(&self.full_bytes())
    }

    /// Apply a hex-character nibble edit at a specific byte index & nibble mask
    /// (used by Plain-English mods like `xxxx-x*xx-xxxx`).
    pub fn apply_masked_nibble(&mut self, byte_index: usize, mask: u8, value: u8) -> bool {
        if let Some(slot) = self.data.get_mut(byte_index) {
            *slot = (*slot & !mask) | (value & mask);
            self.recalculate_checksum();
            true
        } else {
            false
        }
    }
}

/// Complete As-Built dataset for one Ford ECU module.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsBuiltModuleData {
    pub module_acronym: String,
    pub module_id: u16,
    pub lines: Vec<AsBuiltLine>,
}

impl AsBuiltModuleData {
    pub fn get_line(&self, block: u16, line: u8) -> Option<&AsBuiltLine> {
        self.lines.iter().find(|l| l.block == block && l.line == line)
    }

    pub fn get_line_mut(&mut self, block: u16, line: u8) -> Option<&mut AsBuiltLine> {
        self.lines
            .iter_mut()
            .find(|l| l.block == block && l.line == line)
    }

    /// Reconstruct full UDS DID payload for a given block by concatenating all lines in order.
    pub fn block_payload(&self, block: u16) -> Vec<u8> {
        let mut block_lines: Vec<&AsBuiltLine> =
            self.lines.iter().filter(|l| l.block == block).collect();
        block_lines.sort_by_key(|l| l.line);
        let mut payload = Vec::new();
        for l in block_lines {
            payload.extend_from_slice(&l.data);
        }
        payload
    }

    /// Split a raw UDS DID (`0xDE00 + block - 1`) payload into 5-byte Ford As-Built lines.
    pub fn from_uds_blocks(
        module_acronym: impl Into<String>,
        module_id: u16,
        blocks: &[(u16, Vec<u8>)],
    ) -> Self {
        let mut lines = Vec::new();
        for (block_num, raw) in blocks {
            for (idx, chunk) in raw.chunks(5).enumerate() {
                lines.push(AsBuiltLine::from_data(
                    module_id,
                    *block_num,
                    (idx + 1) as u8,
                    chunk.to_vec(),
                ));
            }
        }
        Self {
            module_acronym: module_acronym.into(),
            module_id,
            lines,
        }
    }
}

/// Represents a single changed As-Built line for confirmation dialogs & diff tables.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsBuiltDiff {
    pub module_acronym: String,
    pub module_id: u16,
    pub block: u16,
    pub line: u8,
    pub before_hex: String,
    pub after_hex: String,
    pub did: u16,
}

/// Compare original vs edited `AsBuiltModuleData` and return every modified line.
pub fn diff_asbuilt(original: &AsBuiltModuleData, modified: &AsBuiltModuleData) -> Vec<AsBuiltDiff> {
    let mut diffs = Vec::new();
    for m_line in &modified.lines {
        if let Some(o_line) = original.get_line(m_line.block, m_line.line) {
            if o_line.data != m_line.data {
                diffs.push(AsBuiltDiff {
                    module_acronym: modified.module_acronym.clone(),
                    module_id: modified.module_id,
                    block: m_line.block,
                    line: m_line.line,
                    before_hex: o_line.formatted_hex(),
                    after_hex: format_asbuilt_groups(&m_line.full_bytes_with_valid_checksum()),
                    did: m_line.uds_did(),
                });
            }
        }
    }
    diffs
}
