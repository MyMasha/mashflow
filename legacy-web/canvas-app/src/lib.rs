//! OpenHands Agent Canvas — Rust/WASM port of the React frontend.

#![recursion_limit = "512"]
#![allow(clippy::too_many_arguments)]

pub mod api;
pub mod components;
pub mod constants;
pub mod hooks;
pub mod manifests;
pub mod routes;
pub mod stores;
pub mod context;
pub mod i18n;
pub mod icons;
pub mod query;
pub mod services;
pub mod themes;
pub mod utils;

use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let _ = any_spawner::Executor::init_wasm_bindgen();
    themes::apply_color_theme(&themes::read_persisted_color_theme());
    i18n::init_sync();
    if let Some(splash) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("app-boot"))
    {
        splash.remove();
    }
    leptos::mount::mount_to_body(routes::app::App);
    leptos::task::spawn_local(i18n::load_detected_language());
}

