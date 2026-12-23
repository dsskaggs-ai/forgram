//! Ford-inspired dark slate & cobalt automotive UI palette and reusable widget helpers.

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui};

pub const BG_DEEP: Color32 = Color32::from_rgb(13, 18, 26);
pub const BG_PANEL: Color32 = Color32::from_rgb(19, 26, 37);
pub const BG_CARD: Color32 = Color32::from_rgb(25, 34, 48);
pub const BG_CARD_ALT: Color32 = Color32::from_rgb(31, 42, 60);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(46, 61, 84);

pub const FORD_BLUE: Color32 = Color32::from_rgb(46, 134, 255);
pub const FORD_BLUE_DIM: Color32 = Color32::from_rgb(26, 64, 122);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(236, 242, 250);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 165, 190);

pub const OK_GREEN: Color32 = Color32::from_rgb(34, 197, 94);
pub const OK_GREEN_BG: Color32 = Color32::from_rgb(18, 54, 34);
pub const WARN_AMBER: Color32 = Color32::from_rgb(245, 158, 11);
pub const WARN_AMBER_BG: Color32 = Color32::from_rgb(66, 46, 15);
pub const DANGER_RED: Color32 = Color32::from_rgb(239, 68, 68);
pub const DANGER_RED_BG: Color32 = Color32::from_rgb(72, 23, 27);
pub const CYAN_ACCENT: Color32 = Color32::from_rgb(56, 189, 248);

pub fn apply_automotive_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = BG_DEEP;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = Color32::from_rgb(10, 14, 20);
    visuals.faint_bg_color = BG_CARD;
    visuals.code_bg_color = Color32::from_rgb(15, 22, 32);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);

    visuals.widgets.inactive.bg_fill = BG_CARD_ALT;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(41, 56, 80);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, Color32::WHITE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, FORD_BLUE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = FORD_BLUE_DIM;
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, FORD_BLUE);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = FORD_BLUE_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, FORD_BLUE);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.indent = 16.0;
    ctx.set_style(style);
}

/// Elevated dark card container with crisp border.
pub fn card_frame() -> Frame {
    Frame::NONE
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

/// Highlighted warning / advisory banner container.
pub fn banner_frame(bg: Color32, border: Color32) -> Frame {
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 9))
}

/// Render a rounded status pill badge.
pub fn pill(ui: &mut Ui, text: impl Into<String>, fg: Color32, bg: Color32) {
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.65)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text.into()).color(fg).size(11.5).strong());
        });
}

/// Primary Cobalt action button.
pub fn primary_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(FORD_BLUE)
            .corner_radius(CornerRadius::same(6)),
    )
}

/// Danger / Armed write button.
pub fn danger_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(DANGER_RED)
            .corner_radius(CornerRadius::same(6)),
    )
}
