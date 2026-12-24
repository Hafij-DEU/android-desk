#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod config;
mod counter;
mod embedded;
mod icons;
mod lumina;
mod model;
mod scrcpy;
mod tools;
mod ui;
mod whatsnew;
mod worker;

use anyhow::Result;
use clap::Parser;
use config::load_config;
use ui::AndroidDeskApp;
use worker::BackendHandle;

#[derive(Debug, Parser)]
#[command(
    name = "android-desk",
    version,
    about = "Open-source DeX-style Android desktop workspace built in Rust (scrcpy 3.x + ADB)"
)]
struct Cli {
    /// Check detected ADB and scrcpy binaries and print connected devices, then exit.
    #[arg(long)]
    check: bool,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();
    let cfg = load_config();

    if cli.check {
        let detected = tools::detect_tools(cfg.adb_override.as_deref(), cfg.scrcpy_override.as_deref());
        println!(
            "ADB: {} ({})",
            detected
                .adb_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "not found".to_string()),
            detected.adb_version.as_deref().unwrap_or("n/a")
        );
        println!(
            "scrcpy: {} ({}, virtual-displays={})",
            detected
                .scrcpy_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "not found".to_string()),
            detected.scrcpy_version.as_deref().unwrap_or("n/a"),
            detected.scrcpy_supports_vd
        );
        if let Some(srv) = &detected.scrcpy_server_path {
            println!("scrcpy-server: {}", srv.display());
        }
        if let Some(adb_path) = &detected.adb_path {
            match adb::list_devices(adb_path) {
                Ok(devs) if devs.is_empty() => println!("Devices: none attached"),
                Ok(devs) => {
                    println!("Devices ({}):", devs.len());
                    for d in devs {
                        println!(
                            "  - {} [{}] {} ({})",
                            d.serial,
                            d.transport.label(),
                            d.model,
                            d.state.label()
                        );
                    }
                }
                Err(e) => println!("Devices: error ({e})"),
            }
        }
        return Ok(());
    }

    counter::start(
        "android-desk",
        env!("CARGO_PKG_VERSION").to_string(),
        config::config_path().with_file_name("device-count.json"),
        || load_config().count_device,
    );
    let backend = BackendHandle::spawn(cfg);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Android Desk")
        .with_app_id("android-desk")
        .with_decorations(false)
        .with_inner_size([1200.0, 780.0])
        .with_min_inner_size([880.0, 580.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Android Desk",
        native_options,
        Box::new(move |cc| Ok(Box::new(AndroidDeskApp::new(cc, backend)))),
    )
    .map_err(|e| anyhow::anyhow!("eframe failed: {e}"))?;

    Ok(())
}

fn load_window_icon() -> Option<egui::IconData> {
    const ICON_PNG: &[u8] = include_bytes!("../assets/android-desk-256.png");
    let img = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    Some(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}
