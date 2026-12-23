//! Pro As-Built Hex Editor with live Ford checksum validation, `.abt` / Motorcraft `.ab` XML
//! import/export, automatic backup restore, and safety-gated write diff confirmation.

use egui::{Color32, RichText, ScrollArea, Ui};
use forscan_core::asbuilt::abt::{parse_abt, parse_motorcraft_ab_xml, write_abt};
use forscan_core::asbuilt::backup::load_backup_abt;
use forscan_core::asbuilt::{diff_asbuilt, AsBuiltModuleData};

use crate::app::ForScanApp;
use crate::theme;
use crate::worker::WorkerCommand;

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.heading(
            RichText::new("As-Built Hex Configuration Editor")
                .size(21.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sel = app.asbuilt_selected_module.clone();
            let pending_changes = match (
                app.asbuilt_originals.get(&sel),
                app.asbuilt_working.get(&sel),
            ) {
                (Some(orig), Some(work)) => diff_asbuilt(orig, work).len(),
                _ => 0,
            };

            ui.add_enabled_ui(pending_changes > 0 && app.find_module(&sel).is_some(), |ui| {
                if theme::danger_button(ui, &format!("Write {pending_changes} Change(s) →"))
                    .clicked()
                {
                    if let (Some(disc), Some(orig), Some(work)) = (
                        app.find_module(&sel).cloned(),
                        app.asbuilt_originals.get(&sel).cloned(),
                        app.asbuilt_working.get(&sel).cloned(),
                    ) {
                        app.stage_write_confirmation(
                            disc,
                            orig,
                            work,
                            format!("Manual As-Built Hex edit on {sel}"),
                        );
                    }
                }
            });

            if ui.button("💾 Export .abt").clicked() {
                if let Some(work) = app.asbuilt_working.get(&sel) {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{sel}.abt"))
                        .add_filter("FORScan As-Built", &["abt", "txt"])
                        .save_file()
                    {
                        match std::fs::write(&path, write_abt(work)) {
                            Ok(_) => app.set_toast(format!("Exported {}", path.display()), false),
                            Err(e) => app.set_toast(format!("Export failed: {e}"), true),
                        }
                    }
                }
            }

            if ui.button("📂 Import .abt / .ab").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Ford As-Built (.abt, .ab, .xml)", &["abt", "ab", "xml", "txt"])
                    .pick_file()
                {
                    match std::fs::read_to_string(&path) {
                        Ok(content) => {
                            let is_xml = content.contains("<DATA ") || content.contains("<BCE_MODULE>");
                            let parsed = if is_xml {
                                let mod_id = app.find_module(&sel).map(|m| m.tx_id as u16);
                                parse_motorcraft_ab_xml(&content, mod_id).map(|lines| {
                                    AsBuiltModuleData {
                                        module_acronym: sel.clone(),
                                        module_id: mod_id.unwrap_or(0x726),
                                        lines,
                                    }
                                })
                            } else {
                                parse_abt(&content, &sel)
                            };
                            match parsed {
                                Ok(loaded) => {
                                    for line in &loaded.lines {
                                        app.asbuilt_edit_buffers
                                            .insert(line.address(), line.formatted_hex());
                                    }
                                    app.asbuilt_working.insert(sel.clone(), loaded);
                                    app.set_toast(
                                        format!("Loaded {} into working editor. Review diffs before writing.", path.display()),
                                        false,
                                    );
                                }
                                Err(e) => app.set_toast(format!("Parse error: {e}"), true),
                            }
                        }
                        Err(e) => app.set_toast(format!("Could not read file: {e}"), true),
                    }
                }
            }
        });
    });

    ui.add_space(6.0);

    // Module selector + Read button + Search bar
    ui.horizontal_wrapped(|ui| {
        ui.label("Module:");
        let current_mod = app.asbuilt_selected_module.clone();
        egui::ComboBox::from_id_salt("asbuilt_mod_select")
            .selected_text(&current_mod)
            .show_ui(ui, |ui| {
                for m in &app.modules {
                    ui.selectable_value(
                        &mut app.asbuilt_selected_module,
                        m.acronym.clone(),
                        format!("{} (0x{:03X} • {})", m.acronym, m.tx_id, m.bus.short_label()),
                    );
                }
            });

        if app.is_connected() && theme::primary_button(ui, "Read Module As-Built").clicked() {
            if let Some(m) = app.find_module(&app.asbuilt_selected_module).cloned() {
                app.send_cmd(WorkerCommand::ReadAsBuilt { module: m });
            }
        }

        if ui.button("↩ Discard Edits").clicked() {
            let sel = app.asbuilt_selected_module.clone();
            if let Some(orig) = app.asbuilt_originals.get(&sel).cloned() {
                for l in &orig.lines {
                    app.asbuilt_edit_buffers.insert(l.address(), l.formatted_hex());
                }
                app.asbuilt_working.insert(sel, orig);
                app.set_toast("Reverted working edits to vehicle baseline.", false);
            }
        }

        ui.label("Filter address:");
        ui.add(
            egui::TextEdit::singleline(&mut app.asbuilt_search)
                .hint_text("e.g. 726-63 or DE00")
                .desired_width(170.0),
        );
    });

    ui.add_space(10.0);

    let sel = app.asbuilt_selected_module.clone();
    let has_data = app.asbuilt_working.contains_key(&sel);

    if !has_data {
        theme::card_frame().show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "No As-Built blocks loaded for '{sel}'. Click 'Read Module As-Built' (or Import .abt / .ab) to inspect and edit."
                ))
                .color(theme::TEXT_MUTED),
            );
        });
    } else {
        // Split pane: Left = Hex Lines Table, Right = Automatic Backup History
        ui.columns(3, |cols| {
            // Left 2/3 isn't possible directly with uniform columns; let's render table in full width above backups
            let _ = cols;
        });

        let search = app.asbuilt_search.trim().to_ascii_lowercase();
        let orig_opt = app.asbuilt_originals.get(&sel).cloned();
        let mut updated_working = app.asbuilt_working.get(&sel).cloned().unwrap();

        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} (0x{:03X}) — {} line(s)",
                        updated_working.module_acronym,
                        updated_working.module_id,
                        updated_working.lines.len()
                    ))
                    .strong()
                    .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new("Edit hex bytes directly; Ford additive checksum (last byte) is verified live and auto-corrected on write.")
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
            });
            ui.add_space(6.0);

            ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                egui::Grid::new("asbuilt_hex_grid")
                    .striped(true)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Address").strong());
                        ui.label(RichText::new("UDS DID").strong());
                        ui.label(RichText::new("Hex Data + Checksum").strong());
                        ui.label(RichText::new("Checksum").strong());
                        ui.label(RichText::new("State").strong());
                        ui.end_row();

                        for line in &mut updated_working.lines {
                            let addr = line.address();
                            let did_str = format!("0x{:04X}", line.uds_did());
                            if !search.is_empty()
                                && !addr.to_ascii_lowercase().contains(&search)
                                && !did_str.to_ascii_lowercase().contains(&search)
                            {
                                continue;
                            }

                            let buf = app
                                .asbuilt_edit_buffers
                                .entry(addr.clone())
                                .or_insert_with(|| line.formatted_hex());

                            ui.label(
                                RichText::new(&addr)
                                    .monospace()
                                    .strong()
                                    .color(theme::CYAN_ACCENT),
                            );
                            ui.label(
                                RichText::new(&did_str)
                                    .monospace()
                                    .color(theme::TEXT_MUTED),
                            );

                            let resp = ui.add(
                                egui::TextEdit::singleline(buf)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(210.0),
                            );

                            if resp.changed() {
                                let clean: String = buf
                                    .chars()
                                    .filter(|c| c.is_ascii_hexdigit())
                                    .collect();
                                if clean.len() >= 4 && clean.len() % 2 == 0 {
                                    let mut parsed_bytes = Vec::with_capacity(clean.len() / 2);
                                    for i in (0..clean.len()).step_by(2) {
                                        if let Ok(b) = u8::from_str_radix(&clean[i..i + 2], 16) {
                                            parsed_bytes.push(b);
                                        }
                                    }
                                    if parsed_bytes.len() == line.data.len() + 1 {
                                        line.data = parsed_bytes[..parsed_bytes.len() - 1].to_vec();
                                        line.checksum = *parsed_bytes.last().unwrap();
                                    }
                                }
                            }

                            if line.checksum_valid() {
                                theme::pill(
                                    ui,
                                    format!("✓ {:02X}", line.checksum),
                                    theme::OK_GREEN,
                                    theme::OK_GREEN_BG,
                                );
                            } else {
                                ui.horizontal(|ui| {
                                    theme::pill(
                                        ui,
                                        format!("Fix → {:02X}", line.expected_checksum()),
                                        theme::WARN_AMBER,
                                        theme::WARN_AMBER_BG,
                                    );
                                    if ui.small_button("Auto-Fix").clicked() {
                                        line.recalculate_checksum();
                                        *buf = line.formatted_hex();
                                    }
                                });
                            }

                            let is_modified = orig_opt
                                .as_ref()
                                .and_then(|o| o.get_line(line.block, line.line))
                                .map(|o| o.data != line.data)
                                .unwrap_or(false);
                            if is_modified {
                                theme::pill(
                                    ui,
                                    "MODIFIED",
                                    theme::WARN_AMBER,
                                    theme::WARN_AMBER_BG,
                                );
                            } else {
                                ui.label(RichText::new("Original").size(11.5).color(theme::TEXT_MUTED));
                            }
                            ui.end_row();
                        }
                    });
            });
        });

        app.asbuilt_working.insert(sel.clone(), updated_working);
    }

    // Automatic Backup History Strip
    ui.add_space(12.0);
    theme::card_frame().show(ui, |ui| {
        ui.label(
            RichText::new(format!(
                "🛡 Automatic Backup Vault ({} snapshot(s) saved in ~/.local/share/forgram/backups)",
                app.backups.len()
            ))
            .strong()
            .color(Color32::WHITE),
        );
        if app.backups.is_empty() {
            ui.label(
                RichText::new("Every ECU write automatically saves a timestamped .abt restore point here before modifying any bytes.")
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
        } else {
            ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                let backups_clone = app.backups.clone();
                for rec in backups_clone {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(rec.timestamp.format("%Y-%m-%d %H:%M:%S").to_string())
                                .monospace()
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                        theme::pill(ui, &rec.module_acronym, theme::CYAN_ACCENT, theme::BG_CARD_ALT);
                        ui.label(RichText::new(&rec.reason).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Load into Editor").clicked() {
                                match load_backup_abt(&rec.abt_path, &rec.module_acronym) {
                                    Ok(loaded) => {
                                        for line in &loaded.lines {
                                            app.asbuilt_edit_buffers
                                                .insert(line.address(), line.formatted_hex());
                                        }
                                        app.asbuilt_selected_module = rec.module_acronym.clone();
                                        app.asbuilt_working.insert(rec.module_acronym.clone(), loaded);
                                        app.set_toast(
                                            format!("Loaded backup {} — review diffs & click Write to restore.", rec.abt_path.display()),
                                            false,
                                        );
                                    }
                                    Err(e) => app.set_toast(format!("Failed to load backup: {e}"), true),
                                }
                            }
                        });
                    });
                }
            });
        }
    });
}
