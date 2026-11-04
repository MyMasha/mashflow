//! Minimal i18n for the native shell using the same locale JSON as the web app.

use std::collections::HashMap;

const EN: &str = include_str!("../../../assets/locales/en/openhands.json");
const FR: &str = include_str!("../../../assets/locales/fr/openhands.json");

pub struct I18n {
    lang: String,
    primary: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

fn resolve_lang(preference: &str) -> &'static str {
    match preference.trim().to_ascii_lowercase().as_str() {
        "fr" | "fr-fr" => "fr",
        "en" | "en-us" | "en-gb" => "en",
        _ => {
            let locale = sys_locale::get_locale().unwrap_or_else(|| "en".into());
            if locale.to_lowercase().starts_with("fr") {
                "fr"
            } else {
                "en"
            }
        }
    }
}

impl I18n {
    pub fn with_preference(preference: &str) -> Self {
        let pref = if preference.trim().is_empty() {
            "auto"
        } else {
            preference.trim()
        };
        let lang = resolve_lang(pref);
        let en: HashMap<String, String> = serde_json::from_str(EN).unwrap_or_default();
        let primary = if lang == "fr" {
            serde_json::from_str(FR).unwrap_or_default()
        } else {
            en.clone()
        };
        Self {
            lang: lang.into(),
            primary,
            fallback: en,
        }
    }

    pub fn set_preference(&mut self, preference: &str) {
        *self = Self::with_preference(preference);
    }

    pub fn lang(&self) -> &str {
        &self.lang
    }

    pub fn t(&self, key: &str) -> String {
        self.primary
            .get(key)
            .or_else(|| self.fallback.get(key))
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }

    pub fn args(&self, key: &str, vars: &[(&str, String)]) -> String {
        let mut text = self.t(key);
        for (name, value) in vars {
            text = text.replace(&format!("{{{{{name}}}}}"), value);
        }
        text = text.replace("<title>", "").replace("</title>", "");
        text
    }
}
