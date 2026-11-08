//! Color themes — port of `src/themes/color-theme` (definitions exported from
//! the TS sources to `data/color-themes.json`) and the pure CSS/bootstrap
//! generators from `runtime.ts`, shared by the app and the build tool.

use serde_json::Value;
use std::sync::OnceLock;

pub const STORAGE_KEY: &str = "openhands-color-theme";
pub const THEME_STYLE_TAG_ID: &str = "oh-color-theme-override";

const DATA: &str = include_str!("../data/color-themes.json");

pub struct ColorTheme {
    pub key: String,
    pub label: String,
    /// `"dark"` or `"light"`.
    pub appearance: String,
    pub scale: Vec<(String, String)>,
    pub heroui: Vec<(String, String)>,
    pub tokens: Vec<(String, String)>,
}

pub struct ColorThemes {
    pub default_key: String,
    pub themes: Vec<ColorTheme>,
}

fn pairs(v: &Value) -> Vec<(String, String)> {
    v.as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn color_themes() -> &'static ColorThemes {
    static THEMES: OnceLock<ColorThemes> = OnceLock::new();
    THEMES.get_or_init(|| {
        let raw: Value = serde_json::from_str(DATA).expect("color-themes.json");
        let themes = raw["themes"]
            .as_object()
            .map(|obj| {
                obj.iter()
                    .map(|(key, def)| ColorTheme {
                        key: key.clone(),
                        label: def["label"].as_str().unwrap_or_default().to_string(),
                        appearance: def["appearance"].as_str().unwrap_or("dark").to_string(),
                        scale: pairs(&def["scale"]),
                        heroui: pairs(&def["heroui"]),
                        tokens: pairs(&def["tokens"]),
                    })
                    .collect()
            })
            .unwrap_or_default();
        ColorThemes {
            default_key: raw["default"]
                .as_str()
                .unwrap_or("openhands-neutral")
                .to_string(),
            themes,
        }
    })
}

impl ColorThemes {
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&ColorTheme> {
        self.themes.iter().find(|t| t.key == key)
    }

    /// Returns the default theme.
    ///
    /// # Panics
    /// Panics only if embedded `color-themes.json` is missing its default theme entry.
    #[must_use]
    pub fn default_theme(&self) -> &ColorTheme {
        self.get(&self.default_key).expect("default theme")
    }
}

fn decls(list: &[(String, String)]) -> String {
    list.iter()
        .map(|(p, v)| format!("  {p}: {v};"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `getColorThemeCss(key)`.
#[must_use]
pub fn color_theme_css(theme: &ColorTheme) -> String {
    let scale = decls(&theme.scale);
    let heroui = decls(&theme.heroui);
    let tokens = decls(&theme.tokens);
    let appearance = &theme.appearance;
    [
        format!(
            "[data-agent-server-ui][data-agent-server-ui] {{\n  color-scheme: {appearance};\n{scale}\n{heroui}\n{tokens}\n}}"
        ),
        format!("[data-agent-server-ui] [data-theme][data-theme] {{\n  color-scheme: {appearance};\n{heroui}\n}}"),
    ]
    .join("\n")
}

/// `COLOR_THEME_BOOTSTRAP_SCRIPT` — runs in `<head>` before the WASM app.
#[must_use]
pub fn bootstrap_script() -> String {
    let all = color_themes();
    let mut map = serde_json::Map::new();
    for theme in &all.themes {
        map.insert(
            theme.key.clone(),
            serde_json::json!({ "css": color_theme_css(theme), "appearance": theme.appearance }),
        );
    }
    let themes_json = Value::Object(map).to_string().replace('<', "\\u003c");
    let default_key = serde_json::to_string(&all.default_key).unwrap_or_default();
    let storage_key = serde_json::to_string(STORAGE_KEY).unwrap_or_default();
    let tag_id = serde_json::to_string(THEME_STYLE_TAG_ID).unwrap_or_default();
    format!(
        "(() => {{\n  const themes = {themes_json};\n  let key = {default_key};\n  try {{ const stored = localStorage.getItem({storage_key}); if (Object.hasOwn(themes, stored)) key = stored; }} catch {{}}\n  const style = document.createElement('style');\n  style.id = {tag_id};\n  style.textContent = themes[key].css;\n  document.head.appendChild(style);\n  document.documentElement.style.colorScheme = themes[key].appearance;\n}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_neutral_dark() {
        let t = color_themes().default_theme();
        assert_eq!(t.key, "openhands-neutral");
        assert_eq!(t.appearance, "dark");
        assert!(color_theme_css(t).starts_with("[data-agent-server-ui][data-agent-server-ui] {\n  color-scheme: dark;\n  --cool-grey-50: #F7F7F7;"));
    }
}

#[cfg(test)]
mod parity {
    /// The original prerendered shell inlines the same bootstrap script.
    #[test]
    fn bootstrap_matches_original_build_when_available() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../build/index.html");
        let Ok(html) = std::fs::read_to_string(path) else { return };
        let start = html.find("(() => {\n  const themes = ").expect("script start");
        let end = html[start..].find("})();").expect("script end") + start + "})();".len();
        assert_eq!(&html[start..end], super::bootstrap_script());
    }
}
