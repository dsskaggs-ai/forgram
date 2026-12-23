//! Dashboard view: Vgate vLinker FS USB connection, Bench Simulator quick-launch,
//! Vehicle Health Overview, Quick Actions, and CAN-FD architecture advisory.

use egui::{Color32, RichText, ScrollArea, Ui};
use forscan_core::vehicle::VehiclePlatform;

use crate::app::{ActiveTab, ForScanApp};
use crate::theme;
use crate::worker::WorkerCommand;

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    ScrollArea::vertical().show(ui, |ui| {
        ui.heading(RichText::new("Vehicle Diagnostic Dashboard").size(22.0).strong().color(Color32::WHITE));
        ui.label(
            RichText::new("Native Linux Ford diagnostic & As-Built programming suite built in Rust for Vgate vLinker FS USB.")
                .color(theme::TEXT_MUTED),
        );
        ui.add_space(12.0);

        // Connection + Bench Simulator two-column cards
        ui.columns(2, |cols| {
            // Left card: Real Vgate vLinker FS USB Adapter
            theme::card_frame().show(&mut cols[0], |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("🔌 Vgate vLinker FS USB Adapter")
                            .size(15.5)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("↻ Refresh Ports").clicked() {
                            app.refresh_ports();
                        }
                    });
                });
                ui.label(
                    RichText::new("Automatic HS-CAN1 (500k), HS-CAN2 (500k), MS-CAN (125k) electronic switching & FEPS 18V.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add_space(8.0);

                // Detected serial ports selector
                if app.detected_ports.is_empty() {
                    theme::banner_frame(theme::BG_CARD_ALT, theme::BORDER_SUBTLE).show(ui, |ui| {
                        ui.label(
                            RichText::new("No USB serial adapter currently plugged in. Plug in your vLinker FS USB and click Refresh Ports, or type a custom device path below.")
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                } else {
                    egui::ComboBox::from_label("Detected USB Port")
                        .width(ui.available_width() - 130.0)
                        .selected_text(
                            app.detected_ports
                                .get(app.selected_port_idx)
                                .map(|p| format!("{} — {}", p.path, p.description))
                                .unwrap_or_else(|| app.manual_port_path.clone()),
                        )
                        .show_ui(ui, |ui| {
                            for (idx, p) in app.detected_ports.iter().enumerate() {
                                let label = if p.is_likely_vlinker {
                                    format!("★ {} — {}", p.path, p.description)
                                } else {
                                    format!("{} — {}", p.path, p.description)
                                };
                                if ui.selectable_value(&mut app.selected_port_idx, idx, label).clicked() {
                                    app.manual_port_path = p.path.clone();
                                }
                            }
                        });
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Device Path:");
                    ui.add(
                        egui::TextEdit::singleline(&mut app.manual_port_path)
                            .desired_width(210.0)
                            .font(egui::TextStyle::Monospace),
                    );
                });

                ui.horizontal(|ui| {
                    ui.label("Baud Rate:");
                    egui::ComboBox::from_id_salt("baud_combo")
                        .selected_text(format!("{} bps", app.selected_baud))
                        .show_ui(ui, |ui| {
                            for &b in &[115_200u32, 500_000, 1_000_000, 38_400] {
                                ui.selectable_value(&mut app.selected_baud, b, format!("{b} bps"));
                            }
                        });
                    ui.checkbox(&mut app.enable_high_speed_boost, "Auto 1 Mbps STBR Boost")
                        .on_hover_text("Negotiates 1,000,000 bps with STN/MIC3322 after connecting at 115,200 bps.");
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if !app.is_connected() {
                        if theme::primary_button(ui, "Connect vLinker FS").clicked() {
                            let port_path = app.manual_port_path.clone();
                            let baud_rate = app.selected_baud;
                            let target_high_baud = if app.enable_high_speed_boost {
                                Some(1_000_000)
                            } else {
                                None
                            };
                            app.send_cmd(WorkerCommand::ConnectSerial {
                                port_path,
                                baud_rate,
                                target_high_baud,
                            });
                        }
                    } else {
                        if ui.button("Disconnect").clicked() {
                            app.send_cmd(WorkerCommand::Disconnect);
                        }
                        if theme::primary_button(ui, "↻ Re-Scan Vehicle").clicked() {
                            app.send_cmd(WorkerCommand::ScanVehicle {
                                platform_hint: None,
                            });
                        }
                    }
                });
            });

            // Right card: Interactive Bench Simulator (Your Fleet Ready Offline!)
            theme::card_frame().show(&mut cols[1], |ui| {
                ui.label(
                    RichText::new("🧪 Virtual Ford Bench Simulator")
                        .size(15.5)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new("Test diagnostics, As-Built tweaks, .abt backups, and live gauges safely at your desk without being plugged into the vehicle.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add_space(8.0);

                egui::ComboBox::from_label("Target Ford Vehicle")
                    .width(ui.available_width() - 140.0)
                    .selected_text(app.selected_sim_platform.display_name())
                    .show_ui(ui, |ui| {
                        for p in VehiclePlatform::ALL_PRESETS {
                            ui.selectable_value(&mut app.selected_sim_platform, p, p.display_name());
                        }
                    });

                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Bus Topology: {}",
                        app.selected_sim_platform.architecture_label()
                    ))
                    .size(11.5)
                    .color(theme::CYAN_ACCENT),
                );
                ui.label(
                    RichText::new(format!(
                        "Demo VIN: {}",
                        app.selected_sim_platform.default_demo_vin()
                    ))
                    .monospace()
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
                );

                ui.add_space(10.0);
                if theme::primary_button(ui, "Launch Bench Simulator").clicked() {
                    let platform = app.selected_sim_platform;
                    app.send_cmd(WorkerCommand::ConnectSimulator { platform });
                }
            });
        });

        ui.add_space(14.0);

        // Vehicle Summary & Health KPIs
        if let Some(v) = app.vehicle.clone() {
            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("{} {}", v.model_year, v.model))
                                .size(20.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new(format!("{}  •  {}  •  VIN: {}", v.engine, v.sync_version, v.vin))
                                .size(13.0)
                                .color(theme::CYAN_ACCENT),
                        );
                        ui.label(
                            RichText::new(v.platform.architecture_label())
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let dtc_n = app.dtcs.len();
                        let (fg, bg) = if dtc_n == 0 {
                            (theme::OK_GREEN, theme::OK_GREEN_BG)
                        } else {
                            (theme::WARN_AMBER, theme::WARN_AMBER_BG)
                        };
                        theme::pill(
                            ui,
                            if dtc_n == 0 {
                                "✓ 0 Fault Codes".to_string()
                            } else {
                                format!("⚠ {dtc_n} Fault Code(s)")
                            },
                            fg,
                            bg,
                        );
                        theme::pill(
                            ui,
                            format!("{} Modules Online", app.modules.len()),
                            theme::FORD_BLUE,
                            theme::FORD_BLUE_DIM,
                        );
                    });
                });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                // Quick Jump Action Row
                ui.horizontal_wrapped(|ui| {
                    if theme::primary_button(ui, "✦ Easy Plain-English Tweaks").clicked() {
                        app.active_tab = ActiveTab::EasyTweaks;
                    }
                    if ui.button("⚠ View / Clear Fault Codes").clicked() {
                        app.active_tab = ActiveTab::FaultCodes;
                    }
                    if ui.button("⌘ Open As-Built Hex Editor").clicked() {
                        app.active_tab = ActiveTab::AsBuiltHex;
                    }
                    if ui.button("∿ Live Telemetry Gauges").clicked() {
                        app.active_tab = ActiveTab::LiveTelemetry;
                    }
                    if ui.button("⚙ Service Routines").clicked() {
                        app.active_tab = ActiveTab::ServiceFunctions;
                    }
                });
            });

            // CAN-FD Hardware Advisory for 2025/2026 Expedition & Late-Model Super Duty / F-150
            if v.platform.has_can_fd_advisory() && !app.adapter_info.as_ref().map(|a| a.supports_can_fd).unwrap_or(false) {
                ui.add_space(10.0);
                theme::banner_frame(theme::WARN_AMBER_BG, theme::WARN_AMBER).show(ui, |ui| {
                    ui.label(
                        RichText::new("ℹ 2025–2026 Ford CAN-FD Hardware Advisory (vLinker FS USB)")
                            .strong()
                            .color(theme::WARN_AMBER),
                    );
                    ui.label(
                        RichText::new(
                            "Your Vgate vLinker FS USB natively handles HS-CAN1 (500k), HS-CAN2 (500k), and MS-CAN (125k) — covering 2022 Bronco and most F-150/Super Duty modules seamlessly. On the 2026 Ford Expedition (FNV3) and certain 2025–2026 ADAS/Infotainment sub-buses, modules that require native CAN-FD framing cannot be reached by classic non-CAN-FD adapters. Forgram detects this gracefully and will alert you per module."
                        )
                        .size(12.0)
                        .color(theme::TEXT_PRIMARY),
                    );
                });
            }
        } else {
            // Helpful first-run onboarding card
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new("Getting Started on Linux (Omarchy / Arch)")
                        .size(15.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(6.0);
                ui.label("1. Plug your Vgate vLinker FS USB into your laptop and into the Ford OBD-II port (Ignition ON, Engine OFF).");
                ui.label("2. Optional speed boost: install the included udev/99-vlinker-fs.rules file so Linux sets FTDI USB latency to 1ms (5–10× faster than Wine FORScan!) and creates /dev/obd-adapter.");
                ui.label("3. Click 'Connect vLinker FS' above — or click 'Launch Bench Simulator' right now to explore your 2022 Bronco, 2026 Expedition, F-150, F-250, or F-450 offline.");
            });
        }
    });
}
