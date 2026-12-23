//! Parser and writer for FORScan `.abt` files (classic `726-01-01` and modern `726G1G1` encoded)
//! as well as Ford Motorcraft `.ab` XML As-Built downloads.

use crate::asbuilt::checksum::{compute_checksum, format_asbuilt_groups};
use crate::asbuilt::{AsBuiltLine, AsBuiltModuleData};
use crate::error::{Error, Result};

/// Parse a FORScan `.abt` text file into an `AsBuiltModuleData`.
pub fn parse_abt(content: &str, module_acronym: impl Into<String>) -> Result<AsBuiltModuleData> {
    let mut lines = Vec::new();
    let mut detected_module_id: Option<u16> = None;

    for (line_num, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }

        // Format 1: Classic FORScan `.abt` -> `726-01-01 0102 0304 05XX`
        if trimmed.len() >= 9 && trimmed.as_bytes()[3] == b'-' {
            let mut parts = trimmed.split_whitespace();
            let addr = parts.next().ok_or_else(|| {
                Error::AsBuiltParse(format!("Line {}: missing address", line_num + 1))
            })?;
            let addr_parts: Vec<&str> = addr.split('-').collect();
            if addr_parts.len() != 3 {
                return Err(Error::AsBuiltParse(format!(
                    "Line {}: invalid address '{}'",
                    line_num + 1,
                    addr
                )));
            }
            let module_id = u16::from_str_radix(addr_parts[0], 16).map_err(|_| {
                Error::AsBuiltParse(format!("Line {}: invalid module ID '{}'", line_num + 1, addr_parts[0]))
            })?;
            let block = addr_parts[1].parse::<u16>().map_err(|_| {
                Error::AsBuiltParse(format!("Line {}: invalid block '{}'", line_num + 1, addr_parts[1]))
            })?;
            let line = addr_parts[2].parse::<u8>().map_err(|_| {
                Error::AsBuiltParse(format!("Line {}: invalid line '{}'", line_num + 1, addr_parts[2]))
            })?;

            let hex_concat: String = parts.collect();
            let bytes = parse_hex_bytes(&hex_concat, line_num + 1)?;
            detected_module_id.get_or_insert(module_id);
            lines.push(AsBuiltLine::from_full_bytes(module_id, block, line, bytes));
            continue;
        }

        // Format 2: Modern FORScan v2.3.23+ compact `.abt` -> `726G1G10102030405XX`
        // Module ID (3 hex chars) + encoded block (2 chars, G=0..P=9) + encoded line (2 chars) + hex bytes
        if trimmed.len() >= 11 && trimmed.chars().take(3).all(|c| c.is_ascii_hexdigit()) {
            let module_id = u16::from_str_radix(&trimmed[0..3], 16).map_err(|_| {
                Error::AsBuiltParse(format!("Line {}: invalid compact module ID", line_num + 1))
            })?;
            let block_str = decode_forscan_alpha_digits(&trimmed[3..5]);
            let line_str = decode_forscan_alpha_digits(&trimmed[5..7]);
            let block = u16::from_str_radix(&block_str, 16)
                .or_else(|_| block_str.parse::<u16>())
                .map_err(|_| {
                    Error::AsBuiltParse(format!("Line {}: invalid compact block '{}'", line_num + 1, &trimmed[3..5]))
                })?;
            let line = u8::from_str_radix(&line_str, 16)
                .or_else(|_| line_str.parse::<u8>())
                .map_err(|_| {
                    Error::AsBuiltParse(format!("Line {}: invalid compact line '{}'", line_num + 1, &trimmed[5..7]))
                })?;
            let bytes = parse_hex_bytes(&trimmed[7..], line_num + 1)?;
            detected_module_id.get_or_insert(module_id);
            lines.push(AsBuiltLine::from_full_bytes(module_id, block, line, bytes));
        }
    }

    if lines.is_empty() {
        return Err(Error::AsBuiltParse(
            "No valid As-Built lines found in file".into(),
        ));
    }

    Ok(AsBuiltModuleData {
        module_acronym: module_acronym.into(),
        module_id: detected_module_id.unwrap_or(0x726),
        lines,
    })
}

/// Export an `AsBuiltModuleData` to standard human-readable FORScan `.abt` format.
pub fn write_abt(data: &AsBuiltModuleData) -> String {
    let mut out = String::new();
    let mut current_block: Option<u16> = None;

    for line in &data.lines {
        if current_block != Some(line.block) {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!(";Block {}\n", line.block));
            current_block = Some(line.block);
        }
        let full = line.full_bytes_with_valid_checksum();
        out.push_str(&format!(
            "{:03X}-{:02}-{:02} {}\n",
            line.module_id,
            line.block,
            line.line,
            format_asbuilt_groups(&full)
        ));
    }
    out
}

/// Parse a Ford Motorcraft `.ab` XML file, extracting all `<BCE_MODULE>` `<DATA LABEL="726-01-01">` entries
/// optionally filtered to a specific module ID (`Some(0x726)`), or all modules if `None`.
pub fn parse_motorcraft_ab_xml(xml: &str, filter_module_id: Option<u16>) -> Result<Vec<AsBuiltLine>> {
    let mut results = Vec::new();

    for segment in xml.split("<DATA ") {
        let Some(label_start) = segment.find("LABEL=\"") else {
            continue;
        };
        let rest = &segment[label_start + 7..];
        let Some(label_end) = rest.find('"') else {
            continue;
        };
        let label = &rest[..label_end];
        let addr_parts: Vec<&str> = label.split('-').collect();
        if addr_parts.len() != 3 {
            continue;
        }
        let Ok(module_id) = u16::from_str_radix(addr_parts[0], 16) else {
            continue;
        };
        if let Some(wanted) = filter_module_id {
            if module_id != wanted {
                continue;
            }
        }
        let Ok(block) = addr_parts[1].parse::<u16>() else {
            continue;
        };
        let Ok(line) = addr_parts[2].parse::<u8>() else {
            continue;
        };

        // Collect all <CODE>XXXX</CODE> values inside this <DATA> block
        let end_data = segment.find("</DATA>").unwrap_or(segment.len());
        let block_xml = &segment[..end_data];
        let mut hex_data = String::new();
        for code_seg in block_xml.split("<CODE>").skip(1) {
            if let Some(code_end) = code_seg.find("</CODE>") {
                hex_data.push_str(code_seg[..code_end].trim());
            }
        }

        if let Ok(mut bytes) = parse_hex_bytes(&hex_data, 0) {
            if !bytes.is_empty() {
                // Ensure checksum is present & valid
                let payload_len = bytes.len().saturating_sub(1);
                let expected = compute_checksum(module_id, block, line, &bytes[..payload_len]);
                bytes[payload_len] = expected;
                results.push(AsBuiltLine::from_full_bytes(module_id, block, line, bytes));
            }
        }
    }

    if results.is_empty() {
        return Err(Error::AsBuiltParse(
            "No matching <DATA LABEL=...> entries found in Motorcraft .ab XML".into(),
        ));
    }

    Ok(results)
}

fn decode_forscan_alpha_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'G'..='P' => ((c as u8 - b'G') + b'0') as char,
            other => other,
        })
        .collect()
}

fn parse_hex_bytes(hex: &str, line_num: usize) -> Result<Vec<u8>> {
    let clean: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() % 2 != 0 || clean.is_empty() {
        return Err(Error::AsBuiltParse(format!(
            "Line {line_num}: invalid hex payload '{hex}'"
        )));
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        let b = u8::from_str_radix(&clean[i..i + 2], 16).map_err(|_| {
            Error::AsBuiltParse(format!("Line {line_num}: invalid hex byte in '{hex}'"))
        })?;
        out.push(b);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_classic_abt() {
        let sample = ";Block 1\n726-01-01 0102 0304 053E\n726-01-02 0000 0000 0030\n";
        let parsed = parse_abt(sample, "BdyCM").unwrap();
        assert_eq!(parsed.module_id, 0x726);
        assert_eq!(parsed.lines.len(), 2);
        assert!(parsed.lines[0].checksum_valid());
        let exported = write_abt(&parsed);
        assert!(exported.contains("726-01-01 0102 0304 053E"));
    }

    #[test]
    fn parses_compact_forscan_abt() {
        let sample = "720G1G1430100006D\n";
        let parsed = parse_abt(sample, "IPC").unwrap();
        assert_eq!(parsed.lines.len(), 1);
        assert_eq!(parsed.lines[0].address(), "720-01-01");
        assert!(parsed.lines[0].checksum_valid());
    }
}
