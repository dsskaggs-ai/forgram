//! Diagnostic Trouble Code (DTC) Scanner & Clear view.

use egui::{Color32, RichText, ScrollArea, Ui};

use crate::app::ForScanApp;
use crate::theme;
use crate::worker::WorkerCommand;

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.heading(
            RichText::new("Fault Codes (DTC Diagnostics)")
                .size(21.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.is_connected() {
                if !app.dtcs.is_empty() && theme::danger_button(ui, "🗑 Clear All DTCs").clicked() {
                    let mods = app.modules.clone();
                    app.send_cmd(WorkerCommand::ClearDtcs { modules: mods });
                }
                if theme::primary_button(ui, "🔍 Scan All Modules").clicked() {
                    let mods = app.modules.clone();
                    app.send_cmd(WorkerCommand::ScanAllDtcs { modules: mods });
                }
                if !app.dtcs.is_empty() && ui.button("📄 Export Report").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("forgram-dtc-report.txt")
                        .save_file()
                    {
                        let mut report = String::new();
                        if let Some(v) = &app.vehicle {
                            report.push_str(&format!(
                                "Forgram DTC Report\nVehicle: {} {} ({})\nVIN: {}\n\n",
                                v.model_year, v.model, v.engine, v.vin
                            ));
                        }
                        for d in &app.dtcs {
                            report.push_str(&format!(
                                "[{}] {} — {} ({})\n  Sub-Type: {}\n",
                                d.module,
                                d.full_code(),
                                d.description,
                                d.status.summary_label(),
                                d.failure_type_desc
                            ));
                            if let Some(h) = &d.hint {
                                report.push_str(&format!("  Ford Tip: {h}\n"));
                            }
                            report.push('\n');
                        }
                        match std::fs::write(&path, report) {
                            Ok(_) => app.set_toast(format!("Exported DTC report to {}", path.display()), false),
                            Err(e) => app.set_toast(format!("Failed to save report: {e}"), true),
                        }
                    }
                }
            }
        });
    });

    ui.horizontal(|ui| {
        ui.label("Search:");
        ui.add(
            egui::TextEdit::singleline(&mut app.dtc_search)
                .hint_text("P160A, U0140, BdyCM, DPF, camera...")
                .desired_width(260.0),
        );

        ui.label("Module:");
        egui::ComboBox::from_id_salt("dtc_mod_filter")
            .selected_text(&app.dtc_filter_module)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.dtc_filter_module, "ALL".into(), "All Modules");
                for m in &app.modules {
                    ui.selectable_value(
                        &mut app.dtc_filter_module,
                        m.acronym.clone(),
                        format!("{} ({})", m.acronym, m.dtc_count),
                    );
                }
            });
    });

    ui.add_space(10.0);

    if !app.is_connected() {
        theme::card_frame().show(ui, |ui| {
            ui.label(RichText::new("Connect an adapter or Bench Simulator on the Dashboard to scan for DTCs.").color(theme::TEXT_MUTED));
        });
        return;
    }

    if app.dtcs.is_empty() {
        theme::banner_frame(theme::OK_GREEN_BG, theme::OK_GREEN).show(ui, |ui| {
            ui.label(
                RichText::new("✓ Zero Diagnostic Trouble Codes found across all scanned modules!")
                    .size(14.5)
                    .strong()
                    .color(theme::OK_GREEN),
            );
            ui.label(
                RichText::new("Your vehicle's ECU network is currently reporting clean health.")
                    .color(theme::TEXT_PRIMARY),
            );
        });
        return;
    }

    let q = app.dtc_search.trim().to_ascii_lowercase();
    let filter_mod = app.dtc_filter_module.clone();
    let visible: Vec<_> = app
        .dtcs
        .iter()
        .filter(|d| {
            if filter_mod != "ALL" && !d.module.eq_ignore_ascii_case(&filter_mod) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            d.code.to_ascii_lowercase().contains(&q)
                || d.module.to_ascii_lowercase().contains(&q)
                || d.description.to_ascii_lowercase().contains(&q)
                || d.hint
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains(&q)
        })
        .cloned()
        .collect();

    ScrollArea::vertical().show(ui, |ui| {
        for dtc in visible {
            let (sev_fg, sev_bg) = if dtc.status.warning_indicator_requested()
                || (dtc.status.test_failed() && dtc.status.confirmed())
            {
                (theme::DANGER_RED, theme::DANGER_RED_BG)
            } else if dtc.status.confirmed() || dtc.status.pending() {
                (theme::WARN_AMBER, theme::WARN_AMBER_BG)
            } else {
                (theme::CYAN_ACCENT, theme::FORD_BLUE_DIM)
            };

            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(dtc.full_code())
                            .monospace()
                            .size(16.0)
                            .strong()
                            .color(sev_fg),
                    );
                    theme::pill(ui, &dtc.module, Color32::WHITE, theme::BG_CARD_ALT);
                    theme::pill(ui, dtc.status.summary_label(), sev_fg, sev_bg);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(format!("Clear {} DTCs", dtc.module)).clicked() {
                            if let Some(m) = app.find_module(&dtc.module).cloned() {
                                app.send_cmd(WorkerCommand::ClearDtcs { modules: vec![m] });
                            }
                        }
                    });
                });

                ui.add_space(4.0);
                ui.label(
                    RichText::new(&dtc.description)
                        .size(14.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new(format!(
                        "Failure Sub-Type (0x{:02X}): {}  •  Status Mask: 0x{:02X}",
                        dtc.failure_type_byte, dtc.failure_type_desc, dtc.status.0
                    ))
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
                );
                if let Some(hint) = &dtc.hint {
                    ui.add_space(4.0);
                    theme::banner_frame(theme::BG_CARD_ALT, theme::FORD_BLUE_DIM).show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("💡 Ford Tip: {hint}"))
                                .size(12.0)
                                .color(theme::CYAN_ACCENT),
                        );
                    });
                }
            });
            ui.add_space(6.0);
        }
    });
}
