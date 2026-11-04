//! Port of `src/hooks/query/query-keys.ts`.

use serde_json::{json, Value};

pub fn web_client_config() -> Value {
    json!(["web-client-config"])
}

pub fn main_app_cookie_auth() -> Value {
    json!(["main-app-cookie-auth"])
}

pub fn settings_all() -> Value {
    json!(["settings"])
}

pub fn settings_personal() -> Value {
    json!(["settings", "personal"])
}

pub fn llm_profiles_all() -> Value {
    json!(["llm-profiles"])
}

pub fn meta_profiles_all() -> Value {
    json!(["meta-profiles"])
}

pub fn agent_profiles_all() -> Value {
    json!(["agent-profiles"])
}

pub fn agent_profile_detail(backend_id: &str, org_id: Option<&str>, name: &str) -> Value {
    json!(["agent-profiles", backend_id, org_id, "detail", name])
}

pub fn tool_catalog_all() -> Value {
    json!(["tool-catalog"])
}

pub fn provider_connections_all() -> Value {
    json!(["provider-connections"])
}

pub fn llm_subscription_all() -> Value {
    json!(["llm-subscription"])
}

pub fn llm_subscription_openai_status() -> Value {
    json!(["llm-subscription", "openai", "status"])
}

pub fn llm_subscription_openai_models() -> Value {
    json!(["llm-subscription", "openai", "models"])
}

pub fn local_workspaces_all() -> Value {
    json!(["local-workspaces"])
}

pub fn plugins_marketplace() -> Value {
    json!(["plugins-marketplace"])
}

pub fn plugins_installed() -> Value {
    json!(["plugins-installed"])
}

pub fn plugins_local() -> Value {
    json!(["plugins-local"])
}

pub fn canvas_extensions_all() -> Value {
    json!(["canvas-extensions"])
}

pub fn canvas_extensions_installed(backend_id: &str, org_id: Option<&str>, revision: u64) -> Value {
    json!(["canvas-extensions", "installed", backend_id, org_id, revision])
}
