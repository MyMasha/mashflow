//! Port of `src/hooks/query/use-settings.ts`, `SettingsService.getSettings()`
//! and the parts of `src/services/settings.ts` the shell consumes.

use std::sync::OnceLock;

use serde_json::{json, Map, Value};

use crate::api::backend_registry::active_store::{is_no_backend, use_active_backend};
use crate::api::client_options::{get_agent_server_client_options, ClientOverrides};
use crate::api::clients::agent_server::AgentServer;
use crate::api::error::{ApiError, ApiResult};
use crate::query::{use_query, Query, QueryOptions, Retry};

pub const DEFAULT_SETTINGS_JSON: &str =
    include_str!("../../../openhands-types/data/default-settings.json");

/// `DEFAULT_SETTINGS` (cloned for callers that need to mutate it).
pub fn default_settings() -> Value {
    serde_json::from_str(DEFAULT_SETTINGS_JSON).expect("default-settings.json is valid")
}

fn defaults() -> &'static Value {
    static DEFAULTS: OnceLock<Value> = OnceLock::new();
    DEFAULTS.get_or_init(default_settings)
}

fn deep_merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                match base.get_mut(key) {
                    Some(slot) => deep_merge(slot, value),
                    None => {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}

fn lookup<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for part in path {
        current = current.get(*part)?;
    }
    Some(current)
}

fn non_empty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// `syncDerivedSettings(partial)`.
fn sync_derived_settings(partial: Value) -> Value {
    let mut merged = defaults().clone();
    if let (Some(target), Some(source)) = (merged.as_object_mut(), partial.as_object()) {
        for (key, value) in source {
            if key == "agent_settings" || key == "conversation_settings" {
                if let Some(slot) = target.get_mut(key) {
                    deep_merge(slot, value);
                } else {
                    target.insert(key.clone(), value.clone());
                }
            } else {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    if let (Some(target), Some(default)) = (merged.as_object_mut(), defaults().as_object()) {
        let mut tokens = default
            .get("provider_tokens_set")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if let Some(provided) = target.get("provider_tokens_set") {
            if let (Some(base), Some(source)) = (tokens.as_object_mut(), provided.as_object()) {
                for (key, value) in source {
                    base.insert(key.clone(), value.clone());
                }
            }
        }
        target.insert("provider_tokens_set".into(), tokens);
    }

    let agent_settings = merged
        .get("agent_settings")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let conversation_settings = merged
        .get("conversation_settings")
        .cloned()
        .unwrap_or_else(|| json!({}));

    if let Some(agent) = agent_settings.get("agent").and_then(Value::as_str) {
        merged["agent"] = json!(agent);
    }
    if let Some(model) = non_empty_string(lookup(&agent_settings, &["llm", "model"])) {
        merged["llm_model"] = json!(model);
    }
    if let Some(base_url) = lookup(&agent_settings, &["llm", "base_url"]).and_then(Value::as_str) {
        merged["llm_base_url"] = json!(base_url);
    }
    if let Some(enabled) = lookup(&agent_settings, &["condenser", "enabled"]).and_then(Value::as_bool) {
        merged["enable_default_condenser"] = json!(enabled);
    }
    if let Some(max_size) = lookup(&agent_settings, &["condenser", "max_size"]).and_then(Value::as_f64) {
        merged["condenser_max_size"] = json!(max_size);
    }
    let conv = conversation_settings.as_object().cloned().unwrap_or_default();
    if let Some(value) = conv.get("confirmation_mode").and_then(Value::as_bool) {
        merged["confirmation_mode"] = json!(value);
    }
    if let Some(value) = conv.get("security_analyzer") {
        if value.is_string() || value.is_null() {
            merged["security_analyzer"] = value.clone();
        }
    }
    if let Some(value) = conv.get("max_iterations").and_then(Value::as_f64) {
        merged["max_iterations"] = json!(value);
    }
    let has_search_key = merged
        .get("search_api_key")
        .and_then(Value::as_str)
        .is_some_and(|v| !v.is_empty());
    merged["search_api_key_set"] = json!(has_search_key);

    merged
}

/// `transformApiResponse(response)`.
fn transform_api_response(response: &Value) -> Value {
    let mut partial = Map::new();
    partial.insert(
        "agent_settings".into(),
        response.get("agent_settings").cloned().unwrap_or_else(|| json!({})),
    );
    partial.insert(
        "conversation_settings".into(),
        response
            .get("conversation_settings")
            .cloned()
            .unwrap_or_else(|| json!({})),
    );
    let key_is_set = response
        .get("llm_api_key_is_set")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    partial.insert("llm_api_key_set".into(), json!(key_is_set));

    if let Some(prefs) = lookup(response, &["misc_settings", "app_preferences"]).and_then(Value::as_object) {
        for key in [
            "language",
            "user_consents_to_analytics",
            "enable_sound_notifications",
            "git_user_name",
            "git_user_email",
            "title_llm_profile",
            "disabled_skills",
            "enabled_skills",
            "run_router_at_conversation_start",
            "workspace_file_discovery",
        ] {
            if let Some(value) = prefs.get(key) {
                partial.insert(key.into(), value.clone());
            }
        }
    }
    Value::Object(partial)
}

fn parse_mcp_config(value: &Value) -> Value {
    let Some(record) = value.as_object() else {
        return json!({});
    };
    if let Some(servers) = record.get("mcpServers").and_then(Value::as_object) {
        if !servers.contains_key("url") && !servers.contains_key("command") {
            return Value::Object(servers.clone());
        }
    }
    Value::Object(record.clone())
}

/// Normalized settings with the same derived fields the React hook exposes.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings(pub Value);

impl Settings {
    pub fn defaults() -> Self {
        Self(default_settings())
    }

    pub fn language(&self) -> &str {
        self.0.get("language").and_then(Value::as_str).unwrap_or("en")
    }

    /// Explicit `settings.language`; `None` when the server persisted null.
    pub fn language_preference(&self) -> Option<&str> {
        self.0
            .get("language")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
    }

    pub fn llm_api_key_set(&self) -> bool {
        self.0.get("llm_api_key_set").and_then(Value::as_bool).unwrap_or(false)
            || self
                .0
                .get("llm_api_key_is_set")
                .and_then(Value::as_bool)
                .unwrap_or(false)
    }

    pub fn llm_model(&self) -> &str {
        self.0.get("llm_model").and_then(Value::as_str).unwrap_or("")
    }

    pub fn agent(&self) -> &str {
        self.0.get("agent").and_then(Value::as_str).unwrap_or("")
    }

    pub fn agent_settings(&self) -> &Value {
        self.0
            .get("agent_settings")
            .unwrap_or(&Value::Null)
    }

    pub fn conversation_settings(&self) -> &Value {
        self.0
            .get("conversation_settings")
            .unwrap_or(&Value::Null)
    }

    pub fn mcp_config(&self) -> Value {
        let source = lookup(self.agent_settings(), &["mcp_config"])
            .filter(|v| !v.is_null())
            .or_else(|| self.0.get("mcp_config"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        parse_mcp_config(&source)
    }

    pub fn raw(&self) -> &Value {
        &self.0
    }
}

/// `SettingsService.getSettings()` for the local agent server. Cloud settings
/// are not wired yet; cloud backends get the defaults.
pub async fn get_settings() -> ApiResult<Settings> {
    let active = crate::api::backend_registry::active_store::get_active_backend();
    if active.backend.is_cloud() {
        return Ok(Settings(sync_derived_settings(Value::Object(Map::new()))));
    }
    let server = AgentServer::new(&get_agent_server_client_options(ClientOverrides::default())?);
    match server.get_settings(None).await {
        Ok(response) => {
            let partial = transform_api_response(&response);
            Ok(Settings(sync_derived_settings(partial)))
        }
        Err(error) => {
            // Mirrors `SettingsService.getSettings`: a failed fetch falls back
            // to defaults rather than blocking the whole shell.
            web_sys::console::warn_1(
                &format!("Failed to fetch settings from API, using defaults: {error}").into(),
            );
            Ok(Settings(sync_derived_settings(Value::Object(Map::new()))))
        }
    }
}

pub fn get_error_status(error: &ApiError) -> Option<u16> {
    error.status()
}

/// `useSettings(scope)`. Keeps the default-settings fallback for a missing
/// backend or a 404 without losing the query's fetch metadata.
#[derive(Clone, Copy)]
pub struct SettingsQuery {
    query: Query<Settings>,
    no_backend: bool,
}

impl SettingsQuery {
    pub fn data(&self) -> Option<Settings> {
        if self.no_backend {
            return Some(Settings::defaults());
        }
        if self.query.error().as_ref().and_then(get_error_status) == Some(404) {
            return Some(Settings::defaults());
        }
        self.query.data()
    }

    pub fn data_untracked(&self) -> Option<Settings> {
        leptos::prelude::untrack(|| self.data())
    }

    pub fn error(&self) -> Option<ApiError> {
        if self.no_backend {
            return None;
        }
        self.query.error()
    }

    pub fn is_error(&self) -> bool {
        !self.no_backend && self.query.is_error()
    }

    pub fn is_loading(&self) -> bool {
        !self.no_backend && self.query.is_loading()
    }

    pub fn is_fetching(&self) -> bool {
        !self.no_backend && self.query.is_fetching()
    }

    pub fn is_fetched(&self) -> bool {
        self.no_backend || self.query.is_fetched()
    }

    pub fn refetch(&self) {
        self.query.refetch();
    }

    pub fn inner(&self) -> Query<Settings> {
        self.query
    }
}

pub fn use_settings() -> SettingsQuery {
    let active = use_active_backend();
    let no_backend = is_no_backend(&active.backend);
    let query = use_query(
        QueryOptions::new(
            leptos::prelude::Signal::derive(move || {
                let active = use_active_backend();
                let mut key = vec![json!("settings"), json!("personal")];
                key.push(json!(active.backend.id));
                key.push(json!(active.org_id));
                Value::Array(key)
            }),
            |_| async { get_settings().await },
        )
        .enabled(leptos::prelude::Signal::derive(move || {
            !is_no_backend(&use_active_backend().backend)
        }))
        .retry(Retry::Custom(std::rc::Rc::new(|_, error| {
            error.status() != Some(404)
        })))
        .disable_toast()
        .refetch_on_window_focus(false)
        .stale_time(5.0 * 60.0 * 1000.0)
        .gc_time(15.0 * 60.0 * 1000.0),
    );
    SettingsQuery { query, no_backend }
}

