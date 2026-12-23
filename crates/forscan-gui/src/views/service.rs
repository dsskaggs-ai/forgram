//! Ford Service Procedures & Calibration Routines view.

use egui::{Color32, RichText, ScrollArea, Ui};
use forscan_core::service::SERVICE_PROCEDURES;

use crate::app::ForScanApp;
use crate::theme;
use crate::worker::WorkerCommand;

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    let platform = app.current_platform();

    ui.heading(
        RichText::new("Service Procedures & Calibration Routines")
            .size(21.0)
            .strong()
            .color(Color32::WHITE),
    );
    ui.label(
        RichText::new("Run Ford UDS service routines: Module Resets, On-Demand Self-Tests, BMS Battery Reset, Post-Tire-Size PCM/AWD Relearn, TPMS Training, EPB Service Mode, and 6.7L PowerStroke DPF Static Regen.")
            .color(theme::TEXT_MUTED),
    );

    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.label("Target module (for generic Reset / Self-Test):");
        egui::ComboBox::from_id_salt("service_target_combo")
            .selected_text(&app.service_target_module)
            .show_ui(ui, |ui| {
                for m in &app.modules {
                    ui.selectable_value(
                        &mut app.service_target_module,
                        m.acronym.clone(),
                        format!("{} — {}", m.acronym, m.name),
                    );
                }
            });
    });

    if let Some(res) = &app.service_last_result {
        ui.add_space(8.0);
        theme::banner_frame(theme::OK_GREEN_BG, theme::OK_GREEN).show(ui, |ui| {
            ui.label(
                RichText::new(format!("✓ Last Service Result: {res}"))
                    .color(theme::OK_GREEN)
                    .strong(),
            );
        });
    }

    ui.add_space(10.0);

    ScrollArea::vertical().show(ui, |ui| {
        for proc_spec in SERVICE_PROCEDURES {
            if proc_spec.diesel_only && !platform.is_super_duty() {
                continue;
            }

            let resolved_acronym: String = if proc_spec.target_module == "Selected Module" {
                app.service_target_module.clone()
            } else {
                proc_spec.target_module.to_string()
            };
            let target_module = app.find_module(&resolved_acronym).cloned();

            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(proc_spec.title)
                                    .size(15.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            theme::pill(
                                ui,
                                &resolved_acronym,
                                theme::CYAN_ACCENT,
                                theme::BG_CARD_ALT,
                            );
                            if proc_spec.requires_write_unlock {
                                theme::pill(
                                    ui,
                                    "Requires Programming Unlock",
                                    theme::WARN_AMBER,
                                    theme::WARN_AMBER_BG,
                                );
                            }
                        });
                        ui.label(RichText::new(proc_spec.description).color(theme::TEXT_PRIMARY));
                        ui.label(
                            RichText::new(format!("Prerequisites: {}", proc_spec.prerequisites))
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_run = target_module.is_some()
                            && (!proc_spec.requires_write_unlock || app.write_unlocked);
                        ui.add_enabled_ui(can_run, |ui| {
                            if theme::primary_button(ui, "▶ Run Procedure").clicked() {
                                if let Some(m) = target_module.clone() {
                                    app.send_cmd(WorkerCommand::RunService {
                                        procedure: proc_spec.id,
                                        module: m,
                                        write_unlocked: app.write_unlocked,
                                    });
                                }
                            }
                        });
                    });
                });
            });
            ui.add_space(6.0);
        }
    });
}
