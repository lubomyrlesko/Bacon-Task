#![cfg_attr(windows, windows_subsystem = "windows")]
mod config;
mod hotkeys;
#[cfg(windows)]
mod native;
#[cfg(target_os = "linux")]
#[path = "native/linux/mod.rs"]
mod native;
mod playback;
mod recorder;
mod sequence;
mod storage;
#[cfg(test)]
mod tests;
mod ui;
mod ocr;
mod vision;
use eframe::egui;
fn main() -> eframe::Result {
    #[cfg(target_os = "linux")]
    if !native::supported_session() {
        return Ok(());
    }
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
