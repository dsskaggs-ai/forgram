//! Ford As-Built additive checksum calculation, verification, and formatting.
//!
//! For any Ford As-Built line such as `726-01-01 0102 0304 05XX`:
//! The final byte `XX` is `(sum of address bytes + data bytes) % 256`:
//!   `0x07 + 0x26 + 0x01 + 0x01 + 0x01 + 0x02 + 0x03 + 0x04 + 0x05` mod 256.

/// Compute the Ford As-Built trailing checksum byte for a given module ID, block, line,
/// and payload bytes (excluding the checksum byte itself).
pub fn compute_checksum(module_id: u16, block: u16, line: u8, data_without_checksum: &[u8]) -> u8 {
    let mut sum: u32 = 0;
    sum += ((module_id >> 8) & 0xFF) as u32;
    sum += (module_id & 0xFF) as u32;
    sum += (block & 0xFF) as u32;
    sum += line as u32;
    for &b in data_without_checksum {
        sum += b as u32;
    }
    (sum & 0xFF) as u8
}

/// Validate a line's bytes (where the last byte is the checksum).
/// Returns `(is_valid, expected_checksum, actual_checksum)`.
pub fn verify_line_checksum(module_id: u16, block: u16, line: u8, full_bytes: &[u8]) -> (bool, u8, u8) {
    if full_bytes.is_empty() {
        return (false, 0, 0);
    }
    let payload = &full_bytes[..full_bytes.len() - 1];
    let actual = *full_bytes.last().unwrap();
    let expected = compute_checksum(module_id, block, line, payload);
    (expected == actual, expected, actual)
}

/// Update (or append) the trailing checksum byte in-place.
pub fn fix_line_checksum(module_id: u16, block: u16, line: u8, full_bytes: &mut [u8]) -> u8 {
    if full_bytes.is_empty() {
        return 0;
    }
    let last_idx = full_bytes.len() - 1;
    let csum = compute_checksum(module_id, block, line, &full_bytes[..last_idx]);
    full_bytes[last_idx] = csum;
    csum
}

/// Format raw bytes into Ford As-Built 4-hex-digit groups, e.g. `0102 0304 053B`.
pub fn format_asbuilt_groups(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02X}");
    }
    let mut out = String::new();
    for (idx, chunk) in hex.as_bytes().chunks(4).enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_real_ford_asbuilt_checksums() {
        // Real Ford IPC line: 720-01-01 4301 0000 6D
        // 0x07 + 0x20 + 0x01 + 0x01 + 0x43 + 0x01 + 0x00 + 0x00 = 0x6D
        let csum = compute_checksum(0x720, 1, 1, &[0x43, 0x01, 0x00, 0x00]);
        assert_eq!(csum, 0x6D);

        // Real Ford BCM line: 726-01-01 0000 0000 002F
        // 0x07 + 0x26 + 0x01 + 0x01 + 0 = 0x2F
        let bcm_csum = compute_checksum(0x726, 1, 1, &[0x00, 0x00, 0x00, 0x00, 0x00]);
        assert_eq!(bcm_csum, 0x2F);
    }

    #[test]
    fn formats_groups_cleanly() {
        assert_eq!(
            format_asbuilt_groups(&[0x43, 0x01, 0x00, 0x00, 0x6D]),
            "4301 0000 6D"
        );
    }
}
