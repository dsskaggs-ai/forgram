//! Modules & Bus Network Explorer view.

use egui::{Color32, RichText, ScrollArea, Ui};

use crate::app::{ActiveTab, ForScanApp};
use crate::theme;
use crate::worker::WorkerCommand;
use forscan_core::service::ServiceProcedureId;

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.heading(
            RichText::new("ECU Modules & Vehicle Network")
                .size(21.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.is_connected() && theme::primary_button(ui, "↻ Rescan Modules").clicked() {
                app.send_cmd(WorkerCommand::ScanVehicle {
                    platform_hint: None,
                });
            }
        });
    });

    ui.horizontal(|ui| {
        ui.label("Filter modules:");
        ui.add(
            egui::TextEdit::singleline(&mut app.module_search)
                .hint_text("e.g. BdyCM, PCM, APIM, 726, HS-CAN2...")
                .desired_width(280.0),
        );
        ui.label(
            RichText::new(format!("{} module(s) discovered", app.modules.len()))
                .color(theme::TEXT_MUTED),
        );
    });

    ui.add_space(8.0);

    if app.modules.is_empty() {
        theme::card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("No modules scanned yet. Connect your Vgate vLinker FS or launch the Bench Simulator on the Dashboard.")
                    .color(theme::TEXT_MUTED),
            );
        });
        return;
    }

    let query = app.module_search.trim().to_ascii_lowercase();
    let filtered: Vec<_> = app
        .modules
        .iter()
        .filter(|m| {
            if query.is_empty() {
                return true;
            }
            m.acronym.to_ascii_lowercase().contains(&query)
                || m.name.to_ascii_lowercase().contains(&query)
                || format!("{:03X}", m.tx_id).to_ascii_lowercase().contains(&query)
                || m.bus.short_label().to_ascii_lowercase().contains(&query)
                || m.part_number.to_ascii_lowercase().contains(&query)
        })
        .cloned()
        .collect();

    ScrollArea::vertical().show(ui, |ui| {
        for m in filtered {
            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&m.acronym)
                                    .size(15.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            theme::pill(
                                ui,
                                format!("0x{:03X} / 0x{:03X}", m.tx_id, m.rx_id),
                                theme::CYAN_ACCENT,
                                theme::BG_CARD_ALT,
                            );
                            theme::pill(
                                ui,
                                m.bus.short_label(),
                                theme::FORD_BLUE,
                                theme::FORD_BLUE_DIM,
                            );
                            if m.safety_critical {
                                theme::pill(
                                    ui,
                                    "Safety Critical",
                                    theme::WARN_AMBER,
                                    theme::WARN_AMBER_BG,
                                );
                            }
                            if m.can_fd_limited {
                                theme::pill(
                                    ui,
                                    "FNV3 CAN-FD Advisory",
                                    theme::WARN_AMBER,
                                    theme::WARN_AMBER_BG,
                                );
                            }
                            if m.dtc_count > 0 {
                                theme::pill(
                                    ui,
                                    format!("{} DTC", m.dtc_count),
                                    theme::DANGER_RED,
                                    theme::DANGER_RED_BG,
                                );
                            }
                        });

                        ui.label(RichText::new(&m.name).color(theme::TEXT_MUTED).size(12.5));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("Part: {}", m.part_number))
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.label(RichText::new("•").color(theme::BORDER_SUBTLE));
                            ui.label(
                                RichText::new(format!("Strategy: {}", m.strategy))
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                            );
                            ui.label(RichText::new("•").color(theme::BORDER_SUBTLE));
                            ui.label(
                                RichText::new(format!("Cal: {}", m.calibration))
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        });
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("⌘ As-Built").clicked() {
                            app.asbuilt_selected_module = m.acronym.clone();
                            app.send_cmd(WorkerCommand::ReadAsBuilt { module: m.clone() });
                            app.active_tab = ActiveTab::AsBuiltHex;
                        }
                        if ui.button("💾 Backup .abt").clicked() {
                            if let Some(id) = app.vehicle.clone() {
                                app.send_cmd(WorkerCommand::BackupModule {
                                    identity: id,
                                    module: m.clone(),
                                });
                            }
                        }
                        if ui.button("↻ Soft Reset").clicked() {
                            app.send_cmd(WorkerCommand::RunService {
                                procedure: ServiceProcedureId::ModuleSoftReset,
                                module: m.clone(),
                                write_unlocked: app.write_unlocked,
                            });
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
    });
}
