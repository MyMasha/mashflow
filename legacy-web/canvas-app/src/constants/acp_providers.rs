//! Port of `src/constants/acp-providers.ts` (registry data exported from the
//! pinned typescript-client into `acp-providers.json`).

use std::sync::OnceLock;

use serde::Deserialize;

pub const ACP_PROVIDER_FALLBACK_ICON: &str = "cli-generic";
pub const ACP_CUSTOM_PRESET_KEY: &str = "custom";
pub const ACP_VERTEX_SAFE_MODEL: &str = "gemini-2.5-pro";

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct AcpModelOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct AcpProviderConfig {
    pub key: String,
    pub display_name: String,
    #[serde(default)]
    pub default_command: Vec<String>,
    #[serde(default)]
    pub available_models: Option<Vec<AcpModelOption>>,
    #[serde(default)]
    pub default_model: Option<String>,
    pub description_key: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub local_only: Option<bool>,
}

pub fn acp_providers() -> &'static [AcpProviderConfig] {
    static P: OnceLock<Vec<AcpProviderConfig>> = OnceLock::new();
    P.get_or_init(|| {
        serde_json::from_str(include_str!("../../../openhands-types/data/acp-providers.json")).expect("acp-providers.json")
    })
}

pub fn get_acp_providers_for_backend(cloud: bool) -> Vec<AcpProviderConfig> {
    acp_providers()
        .iter()
        .filter(|p| !cloud || p.local_only != Some(true))
        .cloned()
        .collect()
}

pub fn get_acp_provider(key: Option<&str>) -> Option<&'static AcpProviderConfig> {
    let key = key?;
    acp_providers().iter().find(|p| p.key == key)
}

pub fn get_acp_provider_display_name(key: Option<&str>) -> Option<String> {
    get_acp_provider(key).map(|p| p.display_name.clone())
}

pub fn resolve_acp_provider_icon(key: Option<&str>) -> String {
    get_acp_provider(key)
        .and_then(|p| p.icon.clone())
        .unwrap_or_else(|| ACP_PROVIDER_FALLBACK_ICON.into())
}

pub fn label_for_acp_model(server_key: Option<&str>, model_id: Option<&str>) -> Option<String> {
    let model_id = model_id.filter(|m| !m.is_empty())?;
    let label = get_acp_provider(server_key)
        .and_then(|p| p.available_models.as_ref())
        .and_then(|models| models.iter().find(|m| m.id == model_id))
        .map(|m| m.label.clone());
    Some(label.unwrap_or_else(|| model_id.to_string()))
}

pub fn get_acp_preferred_default_model(key: Option<&str>) -> Option<String> {
    if key == Some("gemini-cli") {
        return Some(ACP_VERTEX_SAFE_MODEL.into());
    }
    get_acp_provider(key).and_then(|p| p.default_model.clone())
}
