//! Live Telemetry Gauges & Real-Time Multi-Channel Oscilloscope (`egui_plot`).

use egui::{Color32, RichText, ScrollArea, Ui};
use egui_plot::{Legend, Line, Plot, PlotPoints};
use forscan_core::vehicle::pids::FORD_PIDS;

use crate::app::ForScanApp;
use crate::theme;
use crate::worker::WorkerCommand;

const CHART_COLORS: &[Color32] = &[
    Color32::from_rgb(56, 189, 248),  // Sky Cyan
    Color32::from_rgb(34, 197, 94),   // Emerald
    Color32::from_rgb(245, 158, 11),  // Amber
    Color32::from_rgb(244, 114, 182), // Pink
    Color32::from_rgb(167, 139, 250), // Violet
    Color32::from_rgb(251, 146, 60),  // Orange
];

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    let platform = app.current_platform();

    ui.horizontal(|ui| {
        ui.heading(
            RichText::new("Live Telemetry & Real-Time Oscilloscope")
                .size(21.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.is_connected() {
                if app.live_streaming {
                    if theme::danger_button(ui, "⏹ Stop Streaming").clicked() {
                        app.live_streaming = false;
                        app.send_cmd(WorkerCommand::SetLiveStreaming {
                            enabled: false,
                            pid_ids: Vec::new(),
                        });
                    }
                } else if theme::primary_button(ui, "▶ Start Live Stream").clicked() {
                    app.live_streaming = true;
                    let pids: Vec<String> = app.selected_pids.iter().cloned().collect();
                    app.send_cmd(WorkerCommand::SetLiveStreaming {
                        enabled: true,
                        pid_ids: pids,
                    });
                }
            }

            if app.csv_recording {
                if ui.button("💾 Save CSV Log").clicked() {
                    app.csv_recording = false;
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("forgram-telemetry.csv")
                        .save_file()
                    {
                        let content = app.csv_buffer.join("\n");
                        match std::fs::write(&path, content) {
                            Ok(_) => app.set_toast(format!("Saved telemetry log to {}", path.display()), false),
                            Err(e) => app.set_toast(format!("Save failed: {e}"), true),
                        }
                    }
                }
            } else if ui.button("⏺ Record CSV").clicked() {
                app.csv_buffer.clear();
                app.csv_recording = true;
                app.set_toast("CSV telemetry recording started.", false);
            }

            if ui.button("Clear Chart").clicked() {
                app.pid_history.clear();
            }
        });
    });

    ui.add_space(6.0);

    // PID Channel Selector Pills
    let mut selection_changed = false;
    theme::card_frame().show(ui, |ui| {
        ui.label(
            RichText::new("Select Live UDS Mode 22 Channels:")
                .size(12.0)
                .color(theme::TEXT_MUTED)
                .strong(),
        );
        ui.horizontal_wrapped(|ui| {
            for spec in FORD_PIDS.iter().filter(|p| p.applies_to(platform)) {
                let mut active = app.selected_pids.contains(spec.id);
                if ui
                    .checkbox(&mut active, format!("{} ({})", spec.short_name, spec.unit))
                    .on_hover_text(format!(
                        "{} — {} DID 0x{:04X}",
                        spec.name, spec.module_acronym, spec.did
                    ))
                    .changed()
                {
                    if active {
                        app.selected_pids.insert(spec.id.to_string());
                    } else {
                        app.selected_pids.remove(spec.id);
                    }
                    selection_changed = true;
                }
            }
        });
    });

    if selection_changed && app.live_streaming {
        let pids: Vec<String> = app.selected_pids.iter().cloned().collect();
        app.send_cmd(WorkerCommand::SetLiveStreaming {
            enabled: true,
            pid_ids: pids,
        });
    }

    ui.add_space(10.0);

    // Digital Gauge Cards Row
    let active_specs: Vec<_> = FORD_PIDS
        .iter()
        .filter(|p| app.selected_pids.contains(p.id))
        .collect();

    ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            for (idx, spec) in active_specs.iter().enumerate() {
                let color = CHART_COLORS[idx % CHART_COLORS.len()];
                let val = app.pid_latest.get(spec.id).copied();
                let is_warn = val
                    .zip(spec.warn_high)
                    .map(|(v, hi)| v >= hi)
                    .unwrap_or(false);

                theme::card_frame()
                    .stroke(egui::Stroke::new(
                        1.2_f32,
                        if is_warn { theme::DANGER_RED } else { color.linear_multiply(0.7) },
                    ))
                    .show(ui, |ui| {
                        ui.set_min_width(142.0);
                        ui.label(
                            RichText::new(spec.short_name)
                                .size(12.0)
                                .color(theme::TEXT_MUTED)
                                .strong(),
                        );
                        let reading = match val {
                            Some(v) => format!("{v:.1}"),
                            None => "--".into(),
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(reading)
                                    .size(24.0)
                                    .monospace()
                                    .strong()
                                    .color(if is_warn { theme::DANGER_RED } else { color }),
                            );
                            ui.label(RichText::new(spec.unit).size(12.0).color(theme::TEXT_MUTED));
                        });
                        if let Some(v) = val {
                            let frac = ((v - spec.min_val) / (spec.max_val - spec.min_val))
                                .clamp(0.0, 1.0) as f32;
                            ui.add(egui::ProgressBar::new(frac).desired_width(136.0).fill(color));
                        }
                    });
            }
        });
    });

    ui.add_space(10.0);

    // Multi-channel Real-Time Oscilloscope Plot
    theme::card_frame().show(ui, |ui| {
        let plot = Plot::new("telemetry_scope")
            .height(ui.available_height().max(320.0))
            .legend(Legend::default())
            .x_axis_label("Time (seconds)")
            .allow_zoom(true)
            .allow_drag(true);

        plot.show(ui, |plot_ui| {
            for (idx, spec) in active_specs.iter().enumerate() {
                if let Some(hist) = app.pid_history.get(spec.id) {
                    let color = CHART_COLORS[idx % CHART_COLORS.len()];
                    let pts: PlotPoints = hist.iter().copied().collect();
                    plot_ui.line(
                        Line::new(pts)
                            .name(format!("{} ({})", spec.short_name, spec.unit))
                            .color(color)
                            .width(2.0_f32),
                    );
                }
            }
        });
    });
}
