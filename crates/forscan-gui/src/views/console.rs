//! Raw STN / ELM327 / UDS Diagnostic Console for power users and bus troubleshooting.

use egui::{Color32, RichText, ScrollArea, Ui};

use crate::app::ForScanApp;
use crate::theme;
use crate::worker::WorkerCommand;

const QUICK_COMMANDS: &[(&str, &str)] = &[
    ("ATI", "ELM ID"),
    ("STI", "STN Chip ID"),
    ("STIX", "vLinker FW"),
    ("ATRV", "Battery Voltage"),
    ("STP 33", "Switch HS-CAN1 (500k)"),
    ("STP 53", "Switch MS-CAN (125k)"),
    ("STPBR 500000", "Set HS-CAN2 (500k)"),
    ("ATDP", "Active Protocol"),
];

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.heading(
            RichText::new("STN / ELM327 / UDS Raw Console")
                .size(21.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Clear Log").clicked() {
                app.console_logs.clear();
            }
        });
    });

    ui.label(
        RichText::new("Send direct AT / ST commands to your Vgate vLinker FS USB (MIC3322/STN) or inspect live session traffic.")
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(8.0);

    // Quick preset buttons
    ui.horizontal_wrapped(|ui| {
        for &(cmd, label) in QUICK_COMMANDS {
            if ui
                .button(format!("{cmd}"))
                .on_hover_text(label)
                .clicked()
            {
                app.send_cmd(WorkerCommand::RawCommand {
                    cmd: cmd.to_string(),
                });
            }
        }
    });

    ui.add_space(8.0);

    // Command input bar
    ui.horizontal(|ui| {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut app.console_input)
                .hint_text("Type AT / ST / hex UDS command (e.g. ATRV, STIX, 22F190)...")
                .font(egui::TextStyle::Monospace)
                .desired_width(ui.available_width() - 100.0),
        );
        let send_enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (theme::primary_button(ui, "Send").clicked() || send_enter)
            && !app.console_input.trim().is_empty()
        {
            let cmd = app.console_input.trim().to_string();
            app.console_input.clear();
            app.send_cmd(WorkerCommand::RawCommand { cmd });
        }
    });

    ui.add_space(8.0);

    // Terminal output log
    theme::card_frame()
        .fill(Color32::from_rgb(10, 14, 20))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .stick_to_bottom(true)
                .max_height(ui.available_height().max(380.0))
                .show(ui, |ui| {
                    if app.console_logs.is_empty() {
                        ui.label(
                            RichText::new("Console log is empty. Connect an adapter or Bench Simulator to view protocol activity.")
                                .monospace()
                                .color(theme::TEXT_MUTED),
                        );
                    } else {
                        for entry in &app.console_logs {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(&entry.timestamp)
                                        .monospace()
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED),
                                );
                                let (prefix, color) = if entry.is_tx {
                                    ("TX »", theme::FORD_BLUE)
                                } else {
                                    ("RX «", theme::OK_GREEN)
                                };
                                ui.label(RichText::new(prefix).monospace().strong().color(color));
                                ui.label(
                                    RichText::new(&entry.text)
                                        .monospace()
                                        .color(theme::TEXT_PRIMARY),
                                );
                            });
                        }
                    }
                });
        });
}
