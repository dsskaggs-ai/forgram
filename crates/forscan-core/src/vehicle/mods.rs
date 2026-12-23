//! Data-driven Ford Plain-English As-Built Modifications catalog.
//!
//! Embeds curated packs derived from **Livnitup's 2021-2026 F-150 / Super Duty** and
//! **Bronco6G 2021-2026 Bronco** community spreadsheets, supports user-supplied JSON packs
//! under `~/.local/share/forgram/mods/*.json`, and includes a native CSV/TSV spreadsheet
//! importer + Livnitup pattern parser (`726-63-02`, `xxx* xxxx xx--`, value `0`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::asbuilt::{diff_asbuilt, AsBuiltDiff, AsBuiltModuleData};
use crate::error::{Error, Result};
use crate::vehicle::modules::find_module_spec;
use crate::vehicle::VehiclePlatform;

const EMBEDDED_LIVNITUP_F150_JSON: &str =
    include_str!("../../data/livnitup_f150_2021_2026.json");
const EMBEDDED_BRONCO6G_JSON: &str =
    include_str!("../../data/bronco6g_2021_2026.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModCategory {
    Lighting,
    ChimesAndAlerts,
    Convenience,
    DisplayAndCluster,
    TowingAndTires,
    SecurityAndFleet,
    CustomImported,
}

impl ModCategory {
    pub const ALL: [ModCategory; 7] = [
        ModCategory::Lighting,
        ModCategory::ChimesAndAlerts,
        ModCategory::Convenience,
        ModCategory::DisplayAndCluster,
        ModCategory::TowingAndTires,
        ModCategory::SecurityAndFleet,
        ModCategory::CustomImported,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ModCategory::Lighting => "Lighting & Exterior",
            ModCategory::ChimesAndAlerts => "Chimes & Alerts",
            ModCategory::Convenience => "Convenience & Windows",
            ModCategory::DisplayAndCluster => "Cluster & SYNC Display",
            ModCategory::TowingAndTires => "Tires, G.O.A.T. & Towing",
            ModCategory::SecurityAndFleet => "Security & Silent Mode",
            ModCategory::CustomImported => "Imported Sheets",
        }
    }
}

/// Human-friendly Livnitup/Bronco6G edit specification (`726-63-02`, `xxx* xxxx xx--`, `0`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternEdit {
    pub module: String,
    pub address: String,
    pub pattern: String,
    pub value: String,
}

/// Resolved low-level byte/mask mutation derived from a `PatternEdit`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsBuiltMutation {
    pub module_acronym: String,
    pub module_id: u16,
    pub block: u16,
    pub line: u8,
    pub byte_index: usize,
    pub mask: u8,
    pub value: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModOption {
    pub label: String,
    pub description: String,
    pub edits: Vec<PatternEdit>,
}

impl ModOption {
    /// Resolve all Livnitup pattern edits in this option into byte-level `AsBuiltMutation`s.
    pub fn resolve_mutations(&self) -> Result<Vec<AsBuiltMutation>> {
        let mut out = Vec::new();
        for edit in &self.edits {
            let mut resolved = parse_livnitup_edit(edit)?;
            out.append(&mut resolved);
        }
        Ok(out)
    }

    /// Unique module acronyms touched by this option (e.g. `["BdyCM", "DDM", "PDM", "APIM"]`).
    pub fn target_modules(&self) -> Vec<String> {
        let mut seen = Vec::new();
        for e in &self.edits {
            if !seen.iter().any(|m: &String| m.eq_ignore_ascii_case(&e.module)) {
                seen.push(e.module.clone());
            }
        }
        seen
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModDefinition {
    pub id: String,
    pub source: String,
    pub title: String,
    pub category: ModCategory,
    pub summary: String,
    pub note: String,
    pub platforms: Vec<VehiclePlatform>,
    pub options: Vec<ModOption>,
}

impl ModDefinition {
    pub fn applies_to(&self, platform: VehiclePlatform) -> bool {
        platform == VehiclePlatform::GenericFord
            || self.platforms.is_empty()
            || self.platforms.contains(&platform)
            || self.platforms.contains(&VehiclePlatform::GenericFord)
    }

    /// Primary module acronym displayed as the card badge.
    pub fn primary_module(&self) -> String {
        self.options
            .iter()
            .flat_map(|o| o.edits.iter())
            .next()
            .map(|e| e.module.clone())
            .unwrap_or_else(|| "BdyCM".into())
    }

    /// All distinct modules modified by any option of this mod.
    pub fn all_modules(&self) -> Vec<String> {
        let mut out = Vec::new();
        for opt in &self.options {
            for m in opt.target_modules() {
                if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&m)) {
                    out.push(m);
                }
            }
        }
        out
    }

    /// Detect which option (if any) currently matches the loaded vehicle As-Built snapshots.
    pub fn detect_current_option(
        &self,
        asbuilt_by_module: &std::collections::HashMap<String, AsBuiltModuleData>,
    ) -> Option<usize> {
        for (idx, opt) in self.options.iter().enumerate() {
            let Ok(mutations) = opt.resolve_mutations() else {
                continue;
            };
            if mutations.is_empty() {
                continue;
            }
            let mut matched_any = false;
            let mut all_match = true;
            for m in &mutations {
                let Some(data) = asbuilt_by_module.get(&m.module_acronym) else {
                    all_match = false;
                    break;
                };
                let Some(line) = data.get_line(m.block, m.line) else {
                    all_match = false;
                    break;
                };
                let Some(&byte) = line.data.get(m.byte_index) else {
                    all_match = false;
                    break;
                };
                matched_any = true;
                if (byte & m.mask) != (m.value & m.mask) {
                    all_match = false;
                    break;
                }
            }
            if matched_any && all_match {
                return Some(idx);
            }
        }
        None
    }

    /// Apply `option_index` to a map of loaded module As-Built data, returning
    /// `(modified_modules_by_acronym, all_diffs)`.
    pub fn stage_option_changes(
        &self,
        option_index: usize,
        originals: &std::collections::HashMap<String, AsBuiltModuleData>,
    ) -> Result<(BTreeMap<String, AsBuiltModuleData>, Vec<AsBuiltDiff>)> {
        let opt = self
            .options
            .get(option_index)
            .ok_or_else(|| Error::AsBuiltParse(format!("Invalid option index {option_index}")))?;
        let mutations = opt.resolve_mutations()?;

        let mut modified_map: BTreeMap<String, AsBuiltModuleData> = BTreeMap::new();
        for m in &mutations {
            let entry = if let Some(existing) = modified_map.get_mut(&m.module_acronym) {
                existing
            } else {
                let orig = originals.get(&m.module_acronym).ok_or_else(|| {
                    Error::AsBuiltParse(format!(
                        "As-Built data for module '{}' is not loaded yet — read {} first.",
                        m.module_acronym, m.module_acronym
                    ))
                })?;
                modified_map.insert(m.module_acronym.clone(), orig.clone());
                modified_map.get_mut(&m.module_acronym).unwrap()
            };

            let line = entry.get_line_mut(m.block, m.line).ok_or_else(|| {
                Error::AsBuiltParse(format!(
                    "Address {:03X}-{:02}-{:02} not present in {} As-Built on this vehicle.",
                    m.module_id, m.block, m.line, m.module_acronym
                ))
            })?;

            if !line.apply_masked_nibble(m.byte_index, m.mask, m.value) {
                return Err(Error::AsBuiltParse(format!(
                    "Byte index {} out of range on {:03X}-{:02}-{:02}",
                    m.byte_index, m.module_id, m.block, m.line
                )));
            }
        }

        let mut all_diffs = Vec::new();
        for (acronym, mod_data) in &modified_map {
            if let Some(orig) = originals.get(acronym) {
                all_diffs.extend(diff_asbuilt(orig, mod_data));
            }
        }

        Ok((modified_map, all_diffs))
    }
}

/// Directory storing user-imported custom mod packs (`~/.local/share/forgram/mods`).
pub fn custom_mods_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("forgram")
        .join("mods")
}

/// Load the complete catalog: embedded Livnitup F-150 + Bronco6G packs + any custom user packs.
pub fn load_mod_catalog() -> Vec<ModDefinition> {
    let mut catalog: Vec<ModDefinition> = Vec::new();

    if let Ok(mut f150) = serde_json::from_str::<Vec<ModDefinition>>(EMBEDDED_LIVNITUP_F150_JSON) {
        catalog.append(&mut f150);
    }
    if let Ok(mut bronco) = serde_json::from_str::<Vec<ModDefinition>>(EMBEDDED_BRONCO6G_JSON) {
        catalog.append(&mut bronco);
    }

    // Load any custom user-imported JSON packs
    let dir = custom_mods_dir();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Ok(text) = fs::read_to_string(&path) {
                    if let Ok(mut custom) = serde_json::from_str::<Vec<ModDefinition>>(&text) {
                        catalog.append(&mut custom);
                    }
                }
            }
        }
    }

    catalog
}

/// Parse a Livnitup / Bronco6G edit string such as:
///   address = `"760-04-03"`, pattern = `"xxxx xxxx x*--"`, value = `"B"`
/// into exact byte-level bitmask mutations.
pub fn parse_livnitup_edit(edit: &PatternEdit) -> Result<Vec<AsBuiltMutation>> {
    let parts: Vec<&str> = edit.address.trim().split('-').collect();
    if parts.len() != 3 {
        return Err(Error::AsBuiltParse(format!(
            "Invalid Ford address '{}', expected MMM-BB-LL",
            edit.address
        )));
    }
    let module_id = u16::from_str_radix(parts[0], 16)
        .map_err(|_| Error::AsBuiltParse(format!("Invalid module hex '{}'", parts[0])))?;
    let block = parts[1]
        .parse::<u16>()
        .map_err(|_| Error::AsBuiltParse(format!("Invalid block '{}'", parts[1])))?;
    let line = parts[2]
        .parse::<u8>()
        .map_err(|_| Error::AsBuiltParse(format!("Invalid line '{}'", parts[2])))?;

    let pattern_chars: Vec<char> = edit
        .pattern
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let value_chars: Vec<char> = edit
        .value
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();

    let star_count = pattern_chars.iter().filter(|&&c| c == '*').count();
    if star_count == 0 {
        return Err(Error::AsBuiltParse(format!(
            "Pattern '{}' has no '*' target nibbles",
            edit.pattern
        )));
    }
    if value_chars.len() != star_count {
        return Err(Error::AsBuiltParse(format!(
            "Pattern '{}' expects {} hex char(s), got '{}'",
            edit.pattern, star_count, edit.value
        )));
    }

    // Group nibble edits by byte index so `**` merges cleanly into mask `0xFF`
    let mut byte_edits: BTreeMap<usize, (u8, u8)> = BTreeMap::new();
    let mut val_idx = 0usize;

    for (nibble_pos, &ch) in pattern_chars.iter().enumerate() {
        if ch == '-' {
            break; // trailing checksum nibbles ignored (recalculated automatically)
        }
        if ch == '*' {
            let nibble_val = value_chars[val_idx]
                .to_digit(16)
                .ok_or_else(|| Error::AsBuiltParse("Invalid hex value char".into()))?
                as u8;
            val_idx += 1;

            let byte_index = nibble_pos / 2;
            let is_high_nibble = nibble_pos % 2 == 0;
            let (mask, shifted) = if is_high_nibble {
                (0xF0, nibble_val << 4)
            } else {
                (0x0F, nibble_val & 0x0F)
            };

            let entry = byte_edits.entry(byte_index).or_insert((0, 0));
            entry.0 |= mask;
            entry.1 = (entry.1 & !mask) | shifted;
        }
    }

    let module_acronym = if edit.module.trim().is_empty() {
        find_module_spec(&edit.module)
            .map(|s| s.acronym.to_string())
            .unwrap_or_else(|| format!("0x{module_id:03X}"))
    } else {
        edit.module.trim().to_string()
    };

    Ok(byte_edits
        .into_iter()
        .map(|(byte_index, (mask, value))| AsBuiltMutation {
            module_acronym: module_acronym.clone(),
            module_id,
            block,
            line,
            byte_index,
            mask,
            value,
        })
        .collect())
}

/// Import a user-exported Livnitup / Bronco6G CSV or custom JSON mod pack into
/// `~/.local/share/forgram/mods/<pack_name>.json`.
///
/// Accepts either:
/// - A JSON array of `ModDefinition` objects, OR
/// - A CSV/TSV exported from Google Sheets (auto-detects columns like
///   `Feature/Description`, `Module`, `Address (726-xx-xx)`, `Pattern/Value`, `Notes`).
pub fn import_mod_spreadsheet(
    source_path: &Path,
    pack_name: &str,
    default_platform: VehiclePlatform,
) -> Result<(PathBuf, usize)> {
    let raw = fs::read_to_string(source_path)?;
    let trimmed = raw.trim();

    let defs: Vec<ModDefinition> = if trimmed.starts_with('[') {
        serde_json::from_str(trimmed)?
    } else {
        parse_livnitup_csv(trimmed, pack_name, default_platform)?
    };

    if defs.is_empty() {
        return Err(Error::AsBuiltParse(
            "No valid FORScan modification rows found in spreadsheet.".into(),
        ));
    }

    let dir = custom_mods_dir();
    fs::create_dir_all(&dir)?;
    let safe_name: String = pack_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let dest = dir.join(format!("{safe_name}.json"));
    fs::write(&dest, serde_json::to_string_pretty(&defs)?)?;
    Ok((dest, defs.len()))
}

fn parse_livnitup_csv(
    csv_text: &str,
    pack_name: &str,
    default_platform: VehiclePlatform,
) -> Result<Vec<ModDefinition>> {
    let delimiter = if csv_text.lines().next().unwrap_or("").contains('\t') {
        '\t'
    } else {
        ','
    };

    let mut defs = Vec::new();
    for (row_idx, line) in csv_text.lines().enumerate() {
        let cols = split_csv_row(line, delimiter);
        if cols.len() < 3 {
            continue;
        }
        // Locate a cell that looks like a Ford address (`726-63-02`, `7D0-02-01`, `760-04-03`)
        let addr_col = cols.iter().position(|c| is_ford_address(c.trim()));
        let Some(a_idx) = addr_col else {
            continue;
        };

        let address = cols[a_idx].trim().to_ascii_uppercase();
        let mod_id_str = &address[0..3];
        let module = if a_idx > 0 && !cols[a_idx - 1].trim().is_empty() && cols[a_idx - 1].trim().len() <= 8 {
            cols[a_idx - 1].trim().to_string()
        } else {
            guess_module_from_hex_id(mod_id_str)
        };

        let title = cols
            .first()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !is_ford_address(s))
            .unwrap_or_else(|| format!("{module} {address}"));

        // Next column after address typically contains the Livnitup pattern (e.g. `xxx0 xxxx xx--` or `xxx* xxxx xx--`)
        let raw_val_cell = cols.get(a_idx + 1).map(|s| s.trim()).unwrap_or("");
        let notes = cols.get(a_idx + 2).map(|s| s.trim()).unwrap_or("").to_string();

        let Some((pattern, val)) = extract_pattern_and_value(raw_val_cell) else {
            continue;
        };

        let edit = PatternEdit {
            module: module.clone(),
            address: address.clone(),
            pattern,
            value: val.clone(),
        };
        if parse_livnitup_edit(&edit).is_err() {
            continue;
        }

        defs.push(ModDefinition {
            id: format!("custom_{}_{}", safe_slug(pack_name), row_idx + 1),
            source: format!("Imported Sheet: {pack_name}"),
            title,
            category: ModCategory::CustomImported,
            summary: if notes.is_empty() {
                format!("Apply {address} -> {raw_val_cell} on {module}")
            } else {
                notes.clone()
            },
            note: format!("Imported row {} ({module} {address}: {raw_val_cell})", row_idx + 1),
            platforms: vec![default_platform],
            options: vec![ModOption {
                label: format!("Apply Sheet Value ({val})"),
                description: format!("{address}: {raw_val_cell}"),
                edits: vec![edit],
            }],
        });
    }

    Ok(defs)
}

fn is_ford_address(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    p.len() == 3
        && p[0].len() == 3
        && p[0].chars().all(|c| c.is_ascii_hexdigit())
        && p[1].chars().all(|c| c.is_ascii_digit())
        && p[2].chars().all(|c| c.is_ascii_digit())
}

fn guess_module_from_hex_id(hex: &str) -> String {
    match hex {
        "726" => "BdyCM",
        "720" => "IPC",
        "7D0" => "APIM",
        "724" => "SCCM",
        "740" => "DDM",
        "741" => "PDM",
        "760" => "ABS",
        "706" => "IPMA",
        "7B1" => "IPMB",
        "727" => "ACM",
        "783" => "DSP",
        "733" => "HVAC",
        "730" => "PSCM",
        "716" => "GWM",
        "7E0" => "PCM",
        _ => "BdyCM",
    }
    .to_string()
}

/// Convert Livnitup cell values like `xxx0 xxxx xx--` into `(pattern: "xxx* xxxx xx--", value: "0")`.
fn extract_pattern_and_value(cell: &str) -> Option<(String, String)> {
    let mut pattern = String::new();
    let mut value = String::new();

    for ch in cell.chars() {
        match ch {
            ' ' => pattern.push(' '),
            'x' | 'X' => pattern.push('x'),
            '-' => pattern.push('-'),
            c if c.is_ascii_hexdigit() => {
                pattern.push('*');
                value.push(c.to_ascii_uppercase());
            }
            _ => {}
        }
    }

    if value.is_empty() {
        None
    } else {
        Some((pattern, value))
    }
}

fn split_csv_row(line: &str, delim: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in line.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c == delim && !in_quotes => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            other => cur.push(other),
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn safe_slug(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_all_embedded_livnitup_and_bronco6g_mods() {
        let catalog = load_mod_catalog();
        assert!(catalog.len() >= 25, "Expected >=25 embedded mods, got {}", catalog.len());
        // Verify every single embedded mod option parses cleanly!
        for m in &catalog {
            for opt in &m.options {
                let muts = opt
                    .resolve_mutations()
                    .unwrap_or_else(|e| panic!("Bad edit in {}: {}", m.id, e));
                assert!(!muts.is_empty(), "Empty mutations in {}", m.id);
            }
        }
    }

    #[test]
    fn parses_bronco_goat_sport_and_double_honk_patterns() {
        let sport = parse_livnitup_edit(&PatternEdit {
            module: "ABS".into(),
            address: "760-04-03".into(),
            pattern: "xxxx xxxx x*--".into(),
            value: "B".into(),
        })
        .unwrap();
        assert_eq!(sport.len(), 1);
        assert_eq!(sport[0].module_id, 0x760);
        assert_eq!(sport[0].block, 4);
        assert_eq!(sport[0].line, 3);
        assert_eq!(sport[0].byte_index, 4);
        assert_eq!(sport[0].mask, 0x0F);
        assert_eq!(sport[0].value, 0x0B);

        let tpms = parse_livnitup_edit(&PatternEdit {
            module: "BdyCM".into(),
            address: "726-10-01".into(),
            pattern: "xx** **xx xx--".into(),
            value: "4150".into(),
        })
        .unwrap();
        assert_eq!(tpms.len(), 2);
        assert_eq!(tpms[0].byte_index, 1);
        assert_eq!(tpms[0].mask, 0xFF);
        assert_eq!(tpms[0].value, 0x41);
        assert_eq!(tpms[1].byte_index, 2);
        assert_eq!(tpms[1].mask, 0xFF);
        assert_eq!(tpms[1].value, 0x50);
    }

    #[test]
    fn parses_livnitup_csv_rows() {
        let csv = "Feature,Module,Address,Value,Notes\nDouble Honk Disable,BdyCM,726-63-02,xxx0 xxxx xx--,Silent exit\n";
        let defs = parse_livnitup_csv(csv, "test", VehiclePlatform::F150_2022Plus).unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].options[0].edits[0].value, "0");
    }
}
