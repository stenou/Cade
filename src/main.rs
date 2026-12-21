#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod input;
mod launcher;
mod library;
mod mame;
mod platform;
mod setup;
mod state;

use anyhow::Result;
use eframe::egui;
use std::path::PathBuf;

fn main() -> Result<()> {
    let config_path = std::env::args()
        .skip_while(|a| a != "--config")
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(config::default_path);

    let (config, created) = config::load_or_create(&config_path)?;
    if created {
        eprintln!("Wrote default config to {}", config_path.display());
    }

    let data_dir = config::data_dir();
    std::fs::create_dir_all(&data_dir)?;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Cade")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0])
            .with_fullscreen(config.fullscreen),
        ..Default::default()
    };

    eframe::run_native(
        "Cade",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::CadeApp::new(
                cc,
                config,
                config_path,
                data_dir,
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
