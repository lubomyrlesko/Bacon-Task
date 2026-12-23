#![windows_subsystem = "windows"]
mod config;
mod hotkeys;
mod native;
mod playback;
mod recorder;
mod sequence;
mod storage;
#[cfg(test)]
mod tests;
mod ui;
use eframe::egui;
fn main() -> eframe::Result {
    let (cfg, error) = storage::settings();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo.png"))
        .expect("embedded PNG");
    let viewport = egui::ViewportBuilder::default()
        .with_title("Bacon Task")
        .with_icon(icon)
        .with_inner_size(if cfg.compact { ui::SMALL } else { cfg.size })
        .with_min_inner_size(if cfg.compact { ui::SMALL } else { ui::MIN })
        .with_resizable(!cfg.compact);
    eframe::run_native(
        "Bacon Task",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, cfg, error)?))),
    )
}
