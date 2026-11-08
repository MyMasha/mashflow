//! MashFlow — native desktop app (egui, no webview).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(deprecated, dead_code)]

mod app;
mod browser;
mod code_review;
mod flowy;
mod i18n;
mod engine;
mod folder_picker;
mod github;
mod llm;
mod mcp;
mod model;
mod providers;
mod skills;
mod speech;
mod store;
mod theme;
mod tools;
mod updater;

use app::DesktopApp;
use eframe::egui;

fn install_crash_reporter() {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = store::data_dir().join("crash_reports");
        if std::fs::create_dir_all(&dir).is_ok() {
            let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".into());
            let raw_msg = info.to_string();
            let safe_msg = openhands_types::redact_secrets(&raw_msg, &[]);
            let report = format!(
                "timestamp: {ts}\nversion: {}\nlocation: {location}\nmessage: {safe_msg}\n",
                env!("CARGO_PKG_VERSION")
            );
            let _ = std::fs::write(dir.join(format!("crash-{ts}.log")), report);
        }
        prev_hook(info);
    }));
}

fn main() -> eframe::Result<()> {
    install_crash_reporter();
    let icon = image::load_from_memory(include_bytes!("../../../assets/public/favicon-32x32.png"))
        .ok()
        .map(|image| {
            let rgba = image.to_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MashFlow")
        .with_inner_size([1600.0, 1000.0])
        .with_min_inner_size([980.0, 680.0])
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "MashFlow",
        options,
        Box::new(|cc| Ok(Box::new(DesktopApp::new(cc)))),
    )
}

