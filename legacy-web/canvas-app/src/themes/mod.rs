//! Color theme runtime — port of `src/themes/color-theme/runtime.ts`.

use std::sync::OnceLock;

use leptos::prelude::*;
use openhands_types::color_themes::{color_theme_css, color_themes, STORAGE_KEY, THEME_STYLE_TAG_ID};
use wasm_bindgen::JsCast;

use crate::utils::storage;

pub use openhands_types::color_themes::ColorTheme;

fn active_signal() -> &'static ArcRwSignal<Option<String>> {
    static ACTIVE: OnceLock<ArcRwSignal<Option<String>>> = OnceLock::new();
    ACTIVE.get_or_init(|| ArcRwSignal::new(None))
}

/// Persisted theme key, falling back to the default.
pub fn read_persisted_color_theme() -> String {
    let themes = color_themes();
    match storage::local_get(STORAGE_KEY) {
        Some(stored) if themes.get(&stored).is_some() => stored,
        _ => themes.default_key.clone(),
    }
}

pub fn persist_color_theme(key: &str) {
    storage::local_set(STORAGE_KEY, key);
}

/// Applied theme only (`getActiveColorTheme`), reactive.
pub fn active_color_theme() -> String {
    active_signal()
        .get()
        .unwrap_or_else(|| color_themes().default_key.clone())
}

pub fn theme(key: &str) -> &'static ColorTheme {
    let themes = color_themes();
    themes.get(key).unwrap_or_else(|| themes.default_theme())
}

/// Injects (or re-appends) the override `<style>` tag.
pub fn apply_color_theme(key: &str) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let def = theme(key);
    let css = color_theme_css(def);
    let style = match document.get_element_by_id(THEME_STYLE_TAG_ID) {
        Some(el) => el,
        None => {
            let el = document.create_element("style").unwrap();
            el.set_id(THEME_STYLE_TAG_ID);
            el
        }
    };
    style.set_text_content(Some(&css));
    if let Some(head) = document.head() {
        let _ = head.append_child(&style);
    }
    if let Some(root) = document
        .document_element()
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = root.style().set_property("color-scheme", &def.appearance);
    }
    active_signal().set(Some(def.key.clone()));
}

/// Apply and persist a user-selected theme.
pub fn set_color_theme(key: &str) {
    apply_color_theme(key);
    persist_color_theme(key);
}

pub fn available_color_themes() -> Vec<(String, String)> {
    color_themes()
        .themes
        .iter()
        .map(|t| (t.key.clone(), t.label.clone()))
        .collect()
}
