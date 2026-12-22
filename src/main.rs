//! Flash Metadata Editor - batch editor for the titles, tracks, tags and cover
//! art of MKV, WebM, MP4, M4V and MOV files. MP4 / MOV are edited directly;
//! Matroska files with mkvpropedit (MKVToolNix, included with the installer).
//! Its own title bar, light / dark / auto themes and settings in the registry.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(test))]
mod app;
mod backup;
mod data;
mod instance;
mod json;
mod model;
mod mp4;
mod names;
mod plan;
mod probe;
mod runner;
mod search;
mod settings;
mod state;
mod theme;
mod tools;
mod update;
mod titlebar;
mod widgets;
mod winutil;

use std::path::PathBuf;

use eframe::egui;

pub const APP_NAME: &str = "Flash Metadata Editor";

#[cfg(test)]
fn main() {}

#[cfg(not(test))]
fn main() -> eframe::Result {
    // Files or folders passed on the command line (Explorer's right-click menu,
    // or dropped onto the .exe) are added at start.
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    // If the app is already open, give it these files and stop here.
    let Some(inbox) = instance::claim(&args) else {
        return Ok(());
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id("flash-metadata-editor")
        .with_inner_size([1080.0, 720.0])
        .with_min_inner_size([860.0, 580.0])
        .with_decorations(false) // we draw our own title bar and window buttons
        .with_resizable(true)
        .with_drag_and_drop(true);
    // where the window was last time
    let mut centered = true;
    let saved: Vec<f32> = settings::Settings::load().window.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    if saved.len() == 5 && saved[2] >= 600.0 && saved[3] >= 400.0 {
        let on_screen = match winutil::virtual_screen() {
            Some((x, y, w, h)) => saved[0] > x - 200.0 && saved[1] > y - 50.0 && saved[0] < x + w - 200.0 && saved[1] < y + h - 100.0,
            None => true,
        };
        viewport = viewport.with_inner_size([saved[2], saved[3]]);
        if on_screen {
            viewport = viewport.with_position([saved[0], saved[1]]);
            centered = false;
        }
        if saved[4] > 0.5 {
            viewport = viewport.with_maximized(true);
        }
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png")) {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions { viewport, centered, ..Default::default() };
    eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, args, Some(inbox))))))
}
