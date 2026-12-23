//! Friendly Plain-English Ford As-Built Tweaks view.
//!
//! Powered by Livnitup's 2021-2026 F-150 / Super Duty & Bronco6G 2021-2026 Bronco
//! spreadsheet definitions, plus one-click CSV/JSON spreadsheet import!

use egui::{Color32, RichText, ScrollArea, Ui};
use forscan_core::vehicle::mods::{import_mod_spreadsheet, ModCategory};

use crate::app::{ForScanApp, StagedModuleWrite};
use crate::theme;
use crate::worker::WorkerCommand;

pub fn show(app: &mut ForScanApp, ui: &mut Ui) {
    let platform = app.current_platform();

    ui.horizontal(|ui| {
        ui.heading(
            RichText::new("Easy Plain-English Ford Tweaks")
                .size(21.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("📥 Import Livnitup CSV / JSON").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("FORScan Spreadsheet / Mod Pack", &["csv", "tsv", "json"])
                    .pick_file()
                {
                    let pack_name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("imported_sheet")
                        .to_string();
                    match import_mod_spreadsheet(&path, &pack_name, platform) {
                        Ok((dest, count)) => {
                            app.reload_mods_catalog();
                            app.set_toast(
                                format!(
                                    "Imported {count} mod definition(s) from '{}' into {}",
                                    pack_name,
                                    dest.display()
                                ),
                                false,
                            );
                        }
                        Err(e) => app.set_toast(format!("Import failed: {e}"), true),
                    }
                }
            }
            theme::pill(
                ui,
                platform.display_name(),
                theme::CYAN_ACCENT,
                theme::FORD_BLUE_DIM,
            );
        });
    });

    ui.label(
        RichText::new(format!(
            "Includes Livnitup 2021-2026 F-150/Super Duty & Bronco6G definitions ({} total mods loaded). Multi-module tweaks auto-backup every touched ECU before writing.",
            app.mods_catalog.len()
        ))
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(8.0);

    // Search + Source filter + Category pills
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.mods_search)
                .hint_text("Search (Bambi, G.O.A.T., Sport, Baja, Autofold, Global Windows, TPMS, DPF)...")
                .desired_width(360.0),
        );

        egui::ComboBox::from_id_salt("mods_source_filter")
            .selected_text(match app.mods_source_filter.as_str() {
                "ALL" => "All Sheets",
                "livnitup" => "Livnitup F-150 / SD",
                "bronco6g" => "Bronco6G Sheet",
                "imported" => "Imported Custom",
                other => other,
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.mods_source_filter, "ALL".into(), "All Sheets");
                ui.selectable_value(
                    &mut app.mods_source_filter,
                    "livnitup".into(),
                    "Livnitup F-150 / SD",
                );
                ui.selectable_value(
                    &mut app.mods_source_filter,
                    "bronco6g".into(),
                    "Bronco6G Sheet",
                );
                ui.selectable_value(
                    &mut app.mods_source_filter,
                    "imported".into(),
                    "Imported Custom",
                );
            });
    });

    ui.horizontal_wrapped(|ui| {
        let all_sel = app.mods_category.is_none();
        if ui.selectable_label(all_sel, "All Categories").clicked() {
            app.mods_category = None;
        }
        for cat in ModCategory::ALL {
            let sel = app.mods_category == Some(cat);
            if ui.selectable_label(sel, cat.label()).clicked() {
                app.mods_category = Some(cat);
            }
        }
    });

    ui.add_space(10.0);

    let q = app.mods_search.trim().to_ascii_lowercase();
    let src_filter = app.mods_source_filter.clone();
    let mods: Vec<_> = app
        .mods_catalog
        .iter()
        .filter(|m| m.applies_to(platform))
        .filter(|m| app.mods_category.is_none() || app.mods_category == Some(m.category))
        .filter(|m| {
            src_filter == "ALL" || m.source.to_ascii_lowercase().contains(&src_filter)
        })
        .filter(|m| {
            if q.is_empty() {
                return true;
            }
            m.title.to_ascii_lowercase().contains(&q)
                || m.summary.to_ascii_lowercase().contains(&q)
                || m.note.to_ascii_lowercase().contains(&q)
                || m.source.to_ascii_lowercase().contains(&q)
                || m.all_modules()
                    .iter()
                    .any(|mo| mo.to_ascii_lowercase().contains(&q))
        })
        .cloned()
        .collect();

    ScrollArea::vertical().show(ui, |ui| {
        for m in mods {
            let current_opt = m.detect_current_option(&app.asbuilt_originals);
            let selected_idx = *app
                .mods_selected_option
                .entry(m.id.clone())
                .or_insert_with(|| current_opt.unwrap_or(0));
            let target_mods = m.all_modules();

            theme::card_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&m.title)
                            .size(15.5)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    for mod_name in &target_mods {
                        theme::pill(ui, mod_name, theme::CYAN_ACCENT, theme::BG_CARD_ALT);
                    }
                    theme::pill(ui, &m.source, theme::FORD_BLUE, theme::FORD_BLUE_DIM);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(cur) = current_opt {
                            theme::pill(
                                ui,
                                format!("Current: {}", m.options[cur].label),
                                theme::OK_GREEN,
                                theme::OK_GREEN_BG,
                            );
                        } else if app.is_connected() {
                            let missing: Vec<String> = target_mods
                                .iter()
                                .filter(|mo| !app.asbuilt_originals.contains_key(*mo))
                                .cloned()
                                .collect();
                            if !missing.is_empty()
                                && ui
                                    .button(format!("Read {}", missing.join("+")))
                                    .clicked()
                            {
                                for mo in missing {
                                    if let Some(disc) = app.find_module(&mo).cloned() {
                                        app.send_cmd(WorkerCommand::ReadAsBuilt { module: disc });
                                    }
                                }
                            }
                        }
                    });
                });

                ui.add_space(4.0);
                ui.label(RichText::new(&m.summary).color(theme::TEXT_PRIMARY).size(13.0));
                ui.label(RichText::new(&m.note).color(theme::TEXT_MUTED).size(11.5));
                ui.add_space(8.0);

                let mut chosen = selected_idx.min(m.options.len().saturating_sub(1));
                ui.horizontal_wrapped(|ui| {
                    for (idx, opt) in m.options.iter().enumerate() {
                        let is_sel = chosen == idx;
                        let btn = egui::Button::new(
                            RichText::new(&opt.label)
                                .color(if is_sel { Color32::WHITE } else { theme::TEXT_MUTED })
                                .strong(),
                        )
                        .fill(if is_sel {
                            theme::FORD_BLUE_DIM
                        } else {
                            theme::BG_CARD_ALT
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if is_sel {
                                theme::FORD_BLUE
                            } else {
                                theme::BORDER_SUBTLE
                            },
                        ));
                        if ui.add(btn).on_hover_text(&opt.description).clicked() {
                            chosen = idx;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let opt_targets = m
                            .options
                            .get(chosen)
                            .map(|o| o.target_modules())
                            .unwrap_or_default();
                        let ready = !opt_targets.is_empty()
                            && opt_targets.iter().all(|mo| {
                                app.find_module(mo).is_some()
                                    && app.asbuilt_originals.contains_key(mo)
                            });

                        ui.add_enabled_ui(ready, |ui| {
                            if theme::primary_button(ui, "Review & Write →").clicked() {
                                match m.stage_option_changes(chosen, &app.asbuilt_originals) {
                                    Ok((staged_map, diffs)) => {
                                        let mut items = Vec::new();
                                        for (acronym, modified) in staged_map {
                                            if let (Some(disc), Some(orig)) = (
                                                app.find_module(&acronym).cloned(),
                                                app.asbuilt_originals.get(&acronym).cloned(),
                                            ) {
                                                items.push(StagedModuleWrite {
                                                    module: disc,
                                                    original: orig,
                                                    modified,
                                                });
                                            }
                                        }
                                        app.stage_multi_module_write(
                                            items,
                                            diffs,
                                            format!("{}: {}", m.title, m.options[chosen].label),
                                        );
                                    }
                                    Err(e) => app.set_toast(e.to_string(), true),
                                }
                            }
                        });
                    });
                });

                app.mods_selected_option.insert(m.id.clone(), chosen);
            });
            ui.add_space(8.0);
        }
    });
}
