//! Flash Metadata Editor Setup: a branded install wizard around the embedded MSI.
//! Installs per user (no admin rights), upgrades older versions in place.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
#[path = "../../src/data.rs"]
#[allow(dead_code)]
mod data;
#[path = "../../src/model.rs"]
#[allow(dead_code)]
mod model;
#[path = "../../src/mp4.rs"]
#[allow(dead_code)]
mod mp4;
#[path = "../../src/winutil.rs"]
#[allow(dead_code)]
mod winutil;
#[path = "../../src/search.rs"]
#[allow(dead_code)]
mod search;
#[path = "../../src/settings.rs"]
#[allow(dead_code)]
mod settings;
#[path = "../../src/theme.rs"]
#[allow(dead_code)]
mod theme;
#[path = "../../src/widgets.rs"]
#[allow(dead_code)]
mod widgets;

mod msi;
mod wizard;

use eframe::egui;

pub const APP_NAME: &str = "Flash Metadata Editor";

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Flash Metadata Editor Setup")
        .with_inner_size([720.0, 500.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon-256.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native("Flash Metadata Editor Setup", options, Box::new(|cc| Ok(Box::new(wizard::Wizard::new(cc)))))
}
