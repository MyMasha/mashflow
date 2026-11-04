//! i18n — port of `src/i18n` (i18next + http backend + browser language
//! detector). Locale files are the original `/locales/<lng>/openhands.json`.


use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::utils::base_path::build_agent_canvas_path;
use crate::utils::storage;

pub const OPENHANDS_I18N_NAMESPACE: &str = "openhands";
pub const FALLBACK_LNG: &str = "en";

/// English is embedded so the first render never waits on a locale fetch.
const EN_BUNDLE: &str = include_str!("../../../../assets/locales/en/openhands.json");

pub struct AvailableLanguage {
    pub label: &'static str,
    pub value: &'static str,
}

pub const AVAILABLE_LANGUAGES: &[AvailableLanguage] = &[
    AvailableLanguage { label: "English", value: "en" },
    AvailableLanguage { label: "日本語", value: "ja" },
    AvailableLanguage { label: "简体中文", value: "zh-CN" },
    AvailableLanguage { label: "繁體中文", value: "zh-TW" },
    AvailableLanguage { label: "한국어", value: "ko-KR" },
    AvailableLanguage { label: "Norsk", value: "no" },
    AvailableLanguage { label: "Arabic", value: "ar" },
    AvailableLanguage { label: "Deutsch", value: "de" },
    AvailableLanguage { label: "Français", value: "fr" },
    AvailableLanguage { label: "Italiano", value: "it" },
    AvailableLanguage { label: "Português", value: "pt" },
    AvailableLanguage { label: "Español", value: "es" },
    AvailableLanguage { label: "Català", value: "ca" },
    AvailableLanguage { label: "Türkçe", value: "tr" },
    AvailableLanguage { label: "Українська", value: "uk" },
];

type Resources = HashMap<String, Arc<HashMap<String, String>>>;

struct I18nState {
    resources: RwLock<Resources>,
    language: ArcRwSignal<String>,
    /// Bumped whenever a resource bundle finishes loading.
    version: ArcRwSignal<u64>,
}

fn state() -> &'static I18nState {
    static STATE: OnceLock<I18nState> = OnceLock::new();
    STATE.get_or_init(|| I18nState {
        resources: RwLock::new(HashMap::new()),
        language: ArcRwSignal::new(FALLBACK_LNG.to_string()),
        version: ArcRwSignal::new(0),
    })
}

fn is_supported(code: &str) -> bool {
    AVAILABLE_LANGUAGES.iter().any(|l| l.value == code)
}

/// i18next `formatLanguageCode`: `en-us` → `en-US`, `zh-hant-tw` → `zh-Hant-TW`.
fn format_language_code(code: &str) -> String {
    if !code.contains('-') {
        return code.to_lowercase();
    }
    let parts: Vec<&str> = code.split('-').collect();
    let mut out: Vec<String> = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            out.push(p.to_lowercase());
        } else if p.len() == 4 {
            let mut c = p.to_lowercase();
            if let Some(first) = c.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            out.push(c);
        } else {
            out.push(p.to_uppercase());
        }
    }
    out.join("-")
}

/// i18next `getBestMatchFromCodes` with `supportedLngs` and
/// `nonExplicitSupportedLngs: false`.
pub fn best_match(codes: &[String]) -> String {
    for code in codes {
        let cleaned = format_language_code(code);
        if is_supported(&cleaned) {
            return cleaned;
        }
    }
    for code in codes {
        let cleaned = format_language_code(code);
        let lng_only = cleaned.split('-').next().unwrap_or("").to_string();
        if is_supported(&lng_only) {
            return lng_only;
        }
        if let Some(found) = AVAILABLE_LANGUAGES.iter().find(|l| {
            l.value == lng_only
                || (l.value.contains('-') && l.value.split('-').next() == Some(lng_only.as_str()))
        }) {
            return found.value.to_string();
        }
    }
    FALLBACK_LNG.to_string()
}

/// i18next-browser-languagedetector default order:
/// querystring → cookie → localStorage → sessionStorage → navigator → htmlTag.
fn detect_language() -> String {
    let mut candidates: Vec<String> = Vec::new();
    let window = web_sys::window().unwrap();
    if let Ok(search) = window.location().search() {
        if let Ok(params) = web_sys::UrlSearchParams::new_with_str(&search) {
            if let Some(lng) = params.get("lng") {
                candidates.push(lng);
            }
        }
    }
    if let Some(doc) = window.document().and_then(|d| d.dyn_into::<web_sys::HtmlDocument>().ok()) {
        if let Ok(cookie) = doc.cookie() {
            for part in cookie.split(';') {
                if let Some(v) = part.trim().strip_prefix("i18next=") {
                    candidates.push(v.to_string());
                }
            }
        }
    }
    if let Some(v) = storage::local_get("i18nextLng") {
        candidates.push(v);
    }
    if let Some(v) = storage::session_get("i18nextLng") {
        candidates.push(v);
    }
    let nav = window.navigator();
    for lang in nav.languages().iter() {
        if let Some(s) = lang.as_string() {
            candidates.push(s);
        }
    }
    if let Some(l) = nav.language() {
        candidates.push(l);
    }
    if let Some(html) = window.document().and_then(|d| d.document_element()) {
        if let Some(l) = html.get_attribute("lang") {
            candidates.push(l);
        }
    }
    best_match(&candidates)
}

async fn fetch_bundle(lng: &str) -> Option<HashMap<String, String>> {
    let path = build_agent_canvas_path(&format!("/locales/{lng}/{OPENHANDS_I18N_NAMESPACE}.json"));
    let resp = gloo_fetch_text(&path).await?;
    serde_json::from_str(&resp).ok()
}

async fn gloo_fetch_text(url: &str) -> Option<String> {
    let window = web_sys::window()?;
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(url))
        .await
        .ok()?
        .dyn_into::<web_sys::Response>()
        .ok()?;
    if !resp.ok() {
        return None;
    }
    let text = wasm_bindgen_futures::JsFuture::from(resp.text().ok()?).await.ok()?;
    text.as_string()
}

async fn ensure_loaded(lng: &str) {
    if state().resources.read().unwrap().contains_key(lng) {
        return;
    }
    let bundle = fetch_bundle(lng).await.unwrap_or_default();
    state()
        .resources
        .write()
        .unwrap()
        .insert(lng.to_string(), Arc::new(bundle));
    state().version.update(|v| *v += 1);
}

/// Seeds the embedded English bundle, detects the language and applies it
/// synchronously so the app can mount before any locale request completes.
/// Non-English bundles load in the background and re-render via `version`.
pub fn init_sync() {
    if !state().resources.read().unwrap().contains_key(FALLBACK_LNG) {
        let bundle: HashMap<String, String> =
            serde_json::from_str(EN_BUNDLE).unwrap_or_default();
        state()
            .resources
            .write()
            .unwrap()
            .insert(FALLBACK_LNG.to_string(), Arc::new(bundle));
    }
    let lng = detect_language();
    storage::local_set("i18nextLng", &lng);
    state().language.set(lng.clone());
    set_document_lang(&lng);
}

/// Loads the detected (non-English) bundle after the first paint.
pub async fn load_detected_language() {
    let lng = language_untracked();
    ensure_loaded(&lng).await;
}

/// Full (blocking) init kept for callers that want every bundle ready.
pub async fn init() {
    init_sync();
    ensure_loaded(&language_untracked()).await;
}

fn set_document_lang(lng: &str) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let _ = el.set_attribute("lang", lng);
    }
}

/// `i18n.changeLanguage(lng)`.
pub fn change_language(lng: &str) {
    let resolved = best_match(&[lng.to_string()]);
    storage::local_set("i18nextLng", &resolved);
    let lang = state().language.clone();
    leptos::task::spawn_local(async move {
        ensure_loaded(&resolved).await;
        set_document_lang(&resolved);
        lang.set(resolved);
    });
}

/// Reactive current language (`i18n.language`).
pub fn language() -> String {
    state().language.get()
}

pub fn language_untracked() -> String {
    state().language.get_untracked()
}

fn lookup(lng: &str, key: &str) -> Option<String> {
    let resources = state().resources.read().unwrap();
    resources.get(lng).and_then(|b| b.get(key).cloned())
}

fn plural_category(lng: &str, count: f64) -> String {
    let locales = js_sys::Array::of1(&lng.into());
    let rules = js_sys::Intl::PluralRules::new(&locales, &js_sys::Object::new());
    rules
        .select(count)
        .as_string()
        .unwrap_or_else(|| "other".into())
}

/// Interpolation values for [`t_with`].
pub type Vars<'a> = &'a [(&'a str, String)];

fn interpolate(template: &str, vars: Vars<'_>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let raw = after[..end].trim();
        let name = raw.trim_start_matches('-').trim();
        let name = name.split(',').next().unwrap_or(name).trim();
        match vars.iter().find(|(k, _)| *k == name) {
            Some((_, v)) => out.push_str(v),
            // i18next leaves unknown placeholders empty-handed: it logs and
            // keeps the raw `{{x}}` text.
            None => {
                out.push_str("{{");
                out.push_str(&after[..end]);
                out.push_str("}}");
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

fn resolve(lng: &str, key: &str, vars: Vars<'_>) -> String {
    let count = vars
        .iter()
        .find(|(k, _)| *k == "count")
        .and_then(|(_, v)| v.parse::<f64>().ok());
    for code in [lng, FALLBACK_LNG] {
        if let Some(count) = count {
            let category = plural_category(code, count);
            if let Some(v) = lookup(code, &format!("{key}_{category}")) {
                return interpolate(&v, vars);
            }
        }
        if let Some(v) = lookup(code, key) {
            return interpolate(&v, vars);
        }
    }
    key.to_string()
}

/// `t(key)` — reactive on language and loaded bundles.
pub fn t(key: &str) -> String {
    let lng = state().language.get();
    state().version.track();
    resolve(&lng, key, &[])
}

/// `t(key, { name: value, … })`.
pub fn t_with(key: &str, vars: Vars<'_>) -> String {
    let lng = state().language.get();
    state().version.track();
    resolve(&lng, key, vars)
}

/// Non-reactive translation for event handlers and toasts.
pub fn t_untracked(key: &str) -> String {
    resolve(&state().language.get_untracked(), key, &[])
}

pub fn t_with_untracked(key: &str, vars: Vars<'_>) -> String {
    resolve(&state().language.get_untracked(), key, vars)
}

/// `i18n.exists(key)`.
pub fn exists(key: &str) -> bool {
    let lng = state().language.get_untracked();
    lookup(&lng, key).is_some() || lookup(FALLBACK_LNG, key).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_matching() {
        assert_eq!(best_match(&["en-US".into()]), "en");
        assert_eq!(best_match(&["fr-FR".into(), "en".into()]), "en");
        assert_eq!(best_match(&["fr-FR".into(), "fr".into(), "en".into()]), "fr");
        assert_eq!(best_match(&["ko".into()]), "ko-KR");
        assert_eq!(best_match(&["zh-cn".into()]), "zh-CN");
        assert_eq!(best_match(&["xx".into()]), "en");
    }

    #[test]
    fn interpolation() {
        assert_eq!(
            interpolate("Hi {{name}} ({{ count }}) {{-error}}", &[("name", "A".into()), ("count", "2".into()), ("error", "e".into())]),
            "Hi A (2) e"
        );
    }
}

/// A parsed `<Trans>` translation: text runs and `<tag>…</tag>` elements.
#[derive(Clone, Debug, PartialEq)]
pub enum TransPart {
    Text(String),
    Tag { name: String, children: Vec<TransPart> },
}

fn parse_trans(input: &str) -> Vec<TransPart> {
    fn parse(input: &str, pos: &mut usize, closing: Option<&str>) -> Vec<TransPart> {
        let mut out = Vec::new();
        let mut text = String::new();
        while *pos < input.len() {
            let rest = &input[*pos..];
            if rest.starts_with("</") {
                if let Some(end) = rest.find('>') {
                    let name = &rest[2..end];
                    if Some(name) == closing {
                        *pos += end + 1;
                        if !text.is_empty() {
                            out.push(TransPart::Text(std::mem::take(&mut text)));
                        }
                        return out;
                    }
                }
            } else if rest.starts_with('<') {
                if let Some(end) = rest.find('>') {
                    let name = &rest[1..end];
                    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        if let Some(self_closing) = name.strip_suffix('/') {
                            let _ = self_closing;
                        }
                        *pos += end + 1;
                        if !text.is_empty() {
                            out.push(TransPart::Text(std::mem::take(&mut text)));
                        }
                        let children = parse(input, pos, Some(name));
                        out.push(TransPart::Tag { name: name.to_string(), children });
                        continue;
                    }
                }
            }
            let ch = rest.chars().next().unwrap();
            text.push(ch);
            *pos += ch.len_utf8();
        }
        if !text.is_empty() {
            out.push(TransPart::Text(text));
        }
        out
    }
    let mut pos = 0;
    parse(input, &mut pos, None)
}

/// `<Trans i18nKey=… values=…>` → parts (reactive on language).
pub fn trans(key: &str, vars: Vars<'_>) -> Vec<TransPart> {
    parse_trans(&t_with(key, vars))
}

/// Flattens parts to plain text (for attributes / tests).
pub fn trans_text(parts: &[TransPart]) -> String {
    parts
        .iter()
        .map(|p| match p {
            TransPart::Text(t) => t.clone(),
            TransPart::Tag { children, .. } => trans_text(children),
        })
        .collect()
}

