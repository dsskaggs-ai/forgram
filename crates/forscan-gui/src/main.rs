mod app;
mod theme;
mod views;
mod worker;

use eframe::egui;

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Forgram — Native Linux Ford Diagnostics & Reprogramming")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([1020.0, 680.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Forgram",
        native_options,
        Box::new(|cc| {
            theme::apply_automotive_dark_theme(&cc.egui_ctx);
            Ok(Box::new(app::ForScanApp::new(cc)))
        }),
    )
}
