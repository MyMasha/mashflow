//! Port of `src/mocks/settings-handlers.ts`.

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Map, Value};

use super::{json, load_fixture, match_path, now_iso, ok, realistic_delay, MockRequest, MockState};

const MOCK_MODELS: &[&str] = &[
    "anthropic/claude-3.5",
    "anthropic/claude-sonnet-4-20250514",
    "anthropic/claude-sonnet-4-5-20250929",
    "anthropic/claude-haiku-4-5-20251001",
    "anthropic/claude-opus-4-5-20251101",
    "anthropic/claude-opus-4-8",
    "openai/gpt-3.5-turbo",
    "openai/gpt-5.5",
    "openai/gpt-4o",
    "openai/gpt-4o-mini",
    "openhands/claude-sonnet-4-20250514",
    "openhands/claude-sonnet-4-5-20250929",
    "openhands/claude-haiku-4-5-20251001",
    "openhands/claude-opus-4-5-20251101",
    "openai/gpt-5.6-sol",
    "openai/gpt-6-astra",
    "openhands/deepseek-v4-flash",
    "openhands/glm-5.2",
    "sambanova/Meta-Llama-3.1-8B-Instruct",
];

const MOCK_OPENAI_SUBSCRIPTION_MODELS: &[&str] = &["gpt-5.2", "gpt-5.3-codex"];

const MOCK_VERIFIED_MODELS: &[&str] = &[
    "anthropic/claude-opus-4-5-20251101",
    "anthropic/claude-opus-4-8",
    "anthropic/claude-sonnet-4-5-20250929",
    "openai/gpt-5.5",
    "openhands/claude-opus-4-5-20251101",
    "openhands/claude-sonnet-4-5-20250929",
    "openai/gpt-5.6-sol",
    "openai/gpt-6-astra",
    "openhands/deepseek-v4-flash",
    "openhands/glm-5.2",
];

const MOCK_FREE_MODELS: &[&str] = &["openhands/glm-5.2"];
const MOCK_DEFAULT_MODEL: &str = "openhands/glm-5.2";

const MOCK_VERIFIED_PROVIDERS: &[&str] = &[
    "openhands",
    "anthropic",
    "openai",
    "mistral",
    "gemini",
    "deepseek",
    "moonshot",
    "minimax",
];

/// Matches the pinned `@openhands/typescript-client`.
const MOCK_AGENT_SERVER_VERSION: &str = "1.53.0";

const OPENAI_SUBSCRIPTION_VENDOR: &str = "openai";

struct MockLlmProfile {
    name: String,
    config: Value,
    api_key_set: bool,
}

pub struct SettingsState {
    default_settings: Value,
    agent_schema: Value,
    conversation_schema: Value,
    settings: Option<Value>,
    profiles: Vec<MockLlmProfile>,
    active_profile: Option<String>,
    openai_subscription_connected: bool,
}

impl SettingsState {
    pub fn new() -> Self {
        let default_settings = load_fixture("default-user-settings");
        Self {
            settings: Some(default_settings.clone()),
            default_settings,
            agent_schema: load_fixture("agent-settings-schema"),
            conversation_schema: load_fixture("conversation-settings-schema"),
            profiles: Vec::new(),
            active_profile: None,
            openai_subscription_connected: false,
        }
    }

    fn current(&self) -> Value {
        self.settings
            .clone()
            .unwrap_or_else(|| self.default_settings.clone())
    }

    fn apply_profile(&mut self, index: usize) {
        let mut current = self.current();
        let config = self.profiles[index].config.clone();
        let api_key_set = self.profiles[index].api_key_set;
        let obj = current.as_object_mut().unwrap();
        let mut agent = obj
            .get("agent_settings")
            .cloned()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        agent["llm"] = config;
        obj.insert("agent_settings".into(), agent);
        obj.insert("llm_api_key_set".into(), json!(api_key_set));
        self.settings = Some(current);
    }
}

/// Simple recursive merge — objects merge, scalars overwrite.
fn deep_merge(base: &Value, patch: &Value) -> Value {
    let mut result = base.as_object().cloned().unwrap_or_default();
    if let Some(patch) = patch.as_object() {
        for (key, value) in patch {
            let merged = match (value, result.get(key)) {
                (Value::Object(_), Some(existing @ Value::Object(_))) => deep_merge(existing, value),
                _ => value.clone(),
            };
            result.insert(key.clone(), merged);
        }
    }
    Value::Object(result)
}

fn profile_to_list_item(p: &MockLlmProfile) -> Value {
    json!({
        "name": p.name,
        "model": p.config.get("model").filter(|v| v.is_string()).cloned().unwrap_or(Value::Null),
        "base_url": p.config.get("base_url").filter(|v| v.is_string()).cloned().unwrap_or(Value::Null),
        "api_key_set": p.api_key_set,
    })
}

fn build_profile_detail(p: &MockLlmProfile, expose: Option<&str>) -> Value {
    let mut config = p.config.clone();
    if p.api_key_set && config.get("api_key").is_some() {
        match expose {
            Some("encrypted") => config["api_key"] = json!(format!("gAAAAA_mock_encrypted_{}", p.name)),
            Some("plaintext") => {}
            _ => config["api_key"] = Value::Null,
        }
    }
    json!({ "name": p.name, "config": config, "api_key_set": p.api_key_set })
}

fn model_parts(model: &str) -> (&str, String) {
    let mut parts = model.split('/');
    let provider = parts.next().unwrap_or("");
    (provider, parts.collect::<Vec<_>>().join("/"))
}

fn model_providers() -> Vec<&'static str> {
    let mut seen = Vec::new();
    for m in MOCK_MODELS {
        let provider = m.split('/').next().unwrap_or("");
        if !provider.is_empty() && !seen.contains(&provider) {
            seen.push(provider);
        }
    }
    seen
}

fn verified_models_by_provider() -> Value {
    let mut acc = Map::new();
    for m in MOCK_MODELS {
        if !MOCK_VERIFIED_MODELS.contains(m) {
            continue;
        }
        let (provider, rest) = model_parts(m);
        if provider.is_empty() || rest.is_empty() {
            continue;
        }
        acc.entry(provider.to_string())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(json!(rest));
    }
    Value::Object(acc)
}

fn profile_name(params: &std::collections::HashMap<String, String>) -> String {
    params.get("name").cloned().unwrap_or_default()
}

const DEFAULT_APP_PREFERENCES: &str = r#"{
  "language": null,
  "user_consents_to_analytics": null,
  "enable_sound_notifications": null,
  "git_user_name": null,
  "git_user_email": null,
  "title_llm_profile": null,
  "disabled_skills": []
}"#;

pub async fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;

    if m == Method::GET {
        if match_path("/server_info", p).is_some() {
            return Some(ok(json!({
                "uptime": 0,
                "idle_time": 0,
                "version": MOCK_AGENT_SERVER_VERSION,
                "usable_tools": ["terminal", "file_editor", "task_tracker", "browser_tool_set"],
                "agents": ["CodeActAgent"],
                "default_agent": "CodeActAgent",
                "models": MOCK_MODELS,
                "security_analyzers": ["llm", "none"],
            })));
        }
        if match_path("/api/llm/models", p).is_some() {
            return Some(ok(json!({ "models": MOCK_MODELS })));
        }
        if match_path("/api/llm/models/verified", p).is_some() {
            return Some(ok(json!({ "models": verified_models_by_provider() })));
        }
        if match_path("/api/llm/providers", p).is_some() {
            return Some(ok(json!({ "providers": model_providers() })));
        }
        if match_path("/api/llm/subscription/openai/models", p).is_some() {
            return Some(ok(json!({
                "vendor": OPENAI_SUBSCRIPTION_VENDOR,
                "models": MOCK_OPENAI_SUBSCRIPTION_MODELS,
            })));
        }
        if match_path("/api/llm/subscription/openai/status", p).is_some() {
            let connected = state.settings.lock().unwrap().openai_subscription_connected;
            return Some(ok(json!({
                "connected": connected,
                "account_email": if connected { json!("mock-chatgpt@example.com") } else { Value::Null },
                "expires_at": null,
            })));
        }
    }
    if m == Method::POST {
        if match_path("/api/llm/subscription/openai/device/start", p).is_some() {
            return Some(ok(json!({
                "device_code": "mock-device-code",
                "user_code": "MOCK-CODE",
                "verification_uri": "https://auth.openai.com/activate",
                "verification_uri_complete": "https://auth.openai.com/activate?user_code=MOCK-CODE",
                "interval": 1,
                "expires_in": 900,
            })));
        }
        if match_path("/api/llm/subscription/openai/device/poll", p).is_some() {
            state.settings.lock().unwrap().openai_subscription_connected = true;
            return Some(ok(json!({
                "connected": true,
                "account_email": "mock-chatgpt@example.com",
                "expires_at": null,
            })));
        }
        if match_path("/api/llm/subscription/openai/logout", p).is_some() {
            state.settings.lock().unwrap().openai_subscription_connected = false;
            return Some(ok(json!({ "connected": false })));
        }
    }
    if m == Method::GET {
        if match_path("/api/options/models", p).is_some() {
            return Some(ok(json!({
                "models": MOCK_MODELS,
                "verified_models": ["claude-opus-4-5-20251101", "claude-sonnet-4-5-20250929"],
                "verified_providers": MOCK_VERIFIED_PROVIDERS,
                "default_model": "openai/gpt-5.6-sol",
            })));
        }
        if match_path("/api/v1/config/providers/search", p).is_some() {
            let query = req.param("query").map(str::to_lowercase).filter(|q| !q.is_empty());
            let verified_eq = req.param("verified__eq");
            let mut providers: Vec<Value> = model_providers()
                .into_iter()
                .map(|name| json!({ "name": name, "verified": MOCK_VERIFIED_PROVIDERS.contains(&name) }))
                .collect();
            if let Some(q) = query {
                providers.retain(|p| p["name"].as_str().unwrap().to_lowercase().contains(&q));
            }
            if let Some(v) = verified_eq {
                let want = v == "true";
                providers.retain(|p| p["verified"] == json!(want));
            }
            return Some(ok(json!({ "items": providers, "next_page_id": null })));
        }
        if match_path("/api/v1/config/models/search", p).is_some() {
            let query = req.param("query").map(str::to_lowercase).filter(|q| !q.is_empty());
            let verified_eq = req.param("verified__eq");
            let provider_eq = req.param("provider__eq").filter(|s| !s.is_empty());
            let mut models: Vec<Value> = MOCK_MODELS
                .iter()
                .map(|m| {
                    let (provider, name) = model_parts(m);
                    json!({
                        "provider": if provider.is_empty() { Value::Null } else { json!(provider) },
                        "name": name,
                        "verified": MOCK_VERIFIED_MODELS.contains(m),
                        "free": MOCK_FREE_MODELS.contains(m),
                        "default": *m == MOCK_DEFAULT_MODEL,
                    })
                })
                .collect();
            if let Some(pe) = provider_eq {
                models.retain(|m| m["provider"] == json!(pe));
            }
            if let Some(q) = query {
                models.retain(|m| m["name"].as_str().unwrap().to_lowercase().contains(&q));
            }
            if let Some(v) = verified_eq {
                let want = v == "true";
                models.retain(|m| m["verified"] == json!(want));
            }
            return Some(ok(json!({ "items": models, "next_page_id": null })));
        }
        if match_path("/api/options/security-analyzers", p).is_some() {
            return Some(ok(json!(["llm", "none"])));
        }
        if match_path("/api/profiles", p).is_some() {
            let s = state.settings.lock().unwrap();
            let profiles: Vec<Value> = s.profiles.iter().map(profile_to_list_item).collect();
            return Some(ok(json!({ "profiles": profiles, "active_profile": s.active_profile })));
        }
        if let Some(params) = match_path("/api/profiles/:name", p) {
            let name = profile_name(&params);
            let s = state.settings.lock().unwrap();
            return Some(match s.profiles.iter().find(|pr| pr.name == name) {
                Some(profile) => ok(build_profile_detail(profile, req.header("x-expose-secrets"))),
                None => json(404, json!({ "detail": format!("Profile '{name}' not found") })),
            });
        }
    }
    if m == Method::POST {
        if let Some(params) = match_path("/api/profiles/:name", p) {
            let name = profile_name(&params);
            let Some(body) = req.json().filter(|b| !b.is_null()) else {
                return Some(json(400, json!({ "detail": "Empty body" })));
            };
            let llm = body.get("llm").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            let model_ok = llm["model"].as_str().is_some_and(|m| !m.trim().is_empty());
            if !model_ok {
                return Some(json(400, json!({ "detail": "Profile requires llm.model" })));
            }
            let api_key_set = llm["api_key"].as_str().is_some_and(|k| !k.trim().is_empty());
            let mut s = state.settings.lock().unwrap();
            let profile = MockLlmProfile { name: name.clone(), config: llm, api_key_set };
            let idx = match s.profiles.iter().position(|pr| pr.name == name) {
                Some(i) => {
                    s.profiles[i] = profile;
                    i
                }
                None => {
                    s.profiles.push(profile);
                    s.profiles.len() - 1
                }
            };
            if s.active_profile.as_deref() == Some(name.as_str()) {
                s.apply_profile(idx);
            }
            return Some(json(201, json!({ "name": name, "message": format!("Profile '{name}' saved") })));
        }
    }
    if m == Method::DELETE {
        if let Some(params) = match_path("/api/profiles/:name", p) {
            let name = profile_name(&params);
            let mut s = state.settings.lock().unwrap();
            s.profiles.retain(|pr| pr.name != name);
            if s.active_profile.as_deref() == Some(name.as_str()) {
                s.active_profile = None;
            }
            return Some(ok(json!({ "name": name, "message": format!("Profile '{name}' deleted") })));
        }
    }
    if m == Method::POST {
        if let Some(params) = match_path("/api/profiles/:name/rename", p) {
            let name = profile_name(&params);
            let body = req.json().unwrap_or(Value::Null);
            let new_name = body["new_name"].as_str().unwrap_or("").trim().to_string();
            let mut s = state.settings.lock().unwrap();
            let Some(idx) = s.profiles.iter().position(|pr| pr.name == name) else {
                return Some(json(404, json!({ "detail": format!("Profile '{name}' not found") })));
            };
            if new_name.is_empty() {
                return Some(json(400, json!({ "detail": "new_name is required" })));
            }
            if new_name != name && s.profiles.iter().any(|pr| pr.name == new_name) {
                return Some(json(409, json!({ "detail": format!("Profile '{new_name}' already exists") })));
            }
            let mut profile = s.profiles.remove(idx);
            profile.name = new_name.clone();
            s.profiles.push(profile);
            if s.active_profile.as_deref() == Some(name.as_str()) {
                s.active_profile = Some(new_name.clone());
                let last = s.profiles.len() - 1;
                s.apply_profile(last);
            }
            return Some(ok(json!({
                "name": new_name,
                "message": format!("Profile '{name}' renamed to '{new_name}'"),
            })));
        }
        if let Some(params) = match_path("/api/profiles/:name/activate", p) {
            let name = profile_name(&params);
            let mut s = state.settings.lock().unwrap();
            let Some(idx) = s.profiles.iter().position(|pr| pr.name == name) else {
                return Some(json(404, json!({ "detail": format!("Profile '{name}' not found") })));
            };
            s.active_profile = Some(name.clone());
            s.apply_profile(idx);
            return Some(ok(json!({
                "name": name,
                "message": format!("Profile '{name}' activated and applied to current settings"),
                "llm_applied": true,
            })));
        }
    }
    if m == Method::GET {
        if match_path("/api/v1/web-client/config", p).is_some() {
            return Some(ok(json!({
                "feature_flags": { "hide_llm_settings": false, "hide_users_page": false },
                "providers_configured": [],
                "maintenance_start_time": null,
                "recaptcha_site_key": null,
                "faulty_models": [],
                "error_message": null,
                "updated_at": now_iso(),
            })));
        }
        if match_path("/api/settings/conversation-schema", p).is_some()
            || match_path("/api/v1/settings/conversation-schema", p).is_some()
        {
            realistic_delay().await;
            return Some(ok(state.settings.lock().unwrap().conversation_schema.clone()));
        }
        if match_path("/api/v1/settings", p).is_some() {
            realistic_delay().await;
            let s = state.settings.lock().unwrap();
            return Some(match &s.settings {
                Some(settings) => ok(settings.clone()),
                None => json(404, Value::Null),
            });
        }
        if match_path("/api/settings", p).is_some() {
            realistic_delay().await;
            let s = state.settings.lock().unwrap();
            let defaults: Value = serde_json::from_str(DEFAULT_APP_PREFERENCES).unwrap();
            let Some(settings) = &s.settings else {
                return Some(ok(json!({
                    "agent_settings": {},
                    "conversation_settings": {},
                    "llm_api_key_is_set": false,
                    "misc_settings": { "app_preferences": defaults },
                })));
            };
            let expose = req.header("x-expose-secrets");
            let mut agent = settings
                .get("agent_settings")
                .cloned()
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| json!({}));
            let api_key = agent["llm"]["api_key"].clone();
            let has_key = match &api_key {
                Value::String(s) => !s.is_empty(),
                Value::Null => false,
                Value::Bool(b) => *b,
                _ => true,
            };
            if has_key {
                match expose {
                    Some("encrypted") => {
                        let raw = api_key.as_str().map(str::to_string).unwrap_or_else(|| api_key.to_string());
                        let short: String = raw.chars().take(8).collect();
                        agent["llm"]["api_key"] = json!(format!("gAAAAA_mock_encrypted_{short}"));
                    }
                    Some("plaintext") => {}
                    _ => agent["llm"]["api_key"] = json!("**********"),
                }
            }
            let llm_api_key_set = settings["llm_api_key_set"].as_bool().unwrap_or(false) || has_key;
            let mut app_preferences = defaults;
            if let Some(stored) = settings["misc_settings"]["app_preferences"].as_object() {
                for (k, v) in stored {
                    app_preferences[k] = v.clone();
                }
            }
            return Some(ok(json!({
                "agent_settings": agent,
                "conversation_settings": settings.get("conversation_settings").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| json!({})),
                "llm_api_key_is_set": llm_api_key_set,
                "misc_settings": { "app_preferences": app_preferences },
            })));
        }
    }
    if m == Method::PATCH && match_path("/api/settings", p).is_some() {
        realistic_delay().await;
        let Some(body) = req.json().filter(|b| !b.is_null()) else {
            return Some(json(400, json!({ "error": "Empty body" })));
        };
        let has = |k: &str| body.get(k).is_some_and(|v| !v.is_null());
        if !has("agent_settings_diff") && !has("conversation_settings_diff") && !has("misc_settings_diff") {
            return Some(json(400, json!({
                "error": "At least one of agent_settings_diff, conversation_settings_diff, or misc_settings_diff must be provided",
            })));
        }
        let mut s = state.settings.lock().unwrap();
        let current = s.current();
        let mut next = current.clone();
        if has("agent_settings_diff") {
            let base = current.get("agent_settings").cloned().unwrap_or_else(|| json!({}));
            let merged = deep_merge(&base, &body["agent_settings_diff"]);
            if merged["llm"]["api_key"].as_str().is_some_and(|k| !k.trim().is_empty()) {
                next["llm_api_key_set"] = json!(true);
            }
            next["agent_settings"] = merged;
        }
        if has("conversation_settings_diff") {
            let mut conv = current
                .get("conversation_settings")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if let Some(diff) = body["conversation_settings_diff"].as_object() {
                for (k, v) in diff {
                    conv.insert(k.clone(), v.clone());
                }
            }
            next["conversation_settings"] = Value::Object(conv);
        }
        if has("misc_settings_diff") {
            let existing = current.get("misc_settings").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            let mut next_misc = existing.clone();
            if let Some(prefs) = body["misc_settings_diff"]["app_preferences"].as_object() {
                let mut merged = existing["app_preferences"].as_object().cloned().unwrap_or_default();
                for (k, v) in prefs {
                    merged.insert(k.clone(), v.clone());
                }
                next_misc["app_preferences"] = Value::Object(merged);
            }
            next["misc_settings"] = next_misc;
        }
        s.settings = Some(next.clone());
        return Some(ok(json!({
            "agent_settings": next.get("agent_settings").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| json!({})),
            "conversation_settings": next.get("conversation_settings").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| json!({})),
            "llm_api_key_is_set": next["llm_api_key_set"].as_bool().unwrap_or(false),
            "misc_settings": next.get("misc_settings").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| json!({ "app_preferences": {} })),
        })));
    }
    if m == Method::POST && match_path("/api/mcp/test", p).is_some() {
        realistic_delay().await;
        return Some(ok(json!({ "ok": true, "tools": ["mock_tool"] })));
    }
    if m == Method::GET
        && (match_path("/api/settings/agent-schema", p).is_some()
            || match_path("/api/v1/settings/agent-schema", p).is_some())
    {
        realistic_delay().await;
        return Some(ok(state.settings.lock().unwrap().agent_schema.clone()));
    }
    if m == Method::POST && match_path("/api/v1/settings", p).is_some() {
        realistic_delay().await;
        let Some(body) = req.json().filter(|b| !b.is_null()) else {
            return Some(json(400, Value::Null));
        };
        let mut s = state.settings.lock().unwrap();
        let current = s.current();
        let obj = body.as_object().cloned().unwrap_or_default();
        let blocked: Vec<&str> = ["agent_settings", "conversation_settings"]
            .into_iter()
            .filter(|k| obj.contains_key(*k))
            .collect();
        if !blocked.is_empty() {
            return Some(json(422, json!({ "error": "Use *_diff nested settings payloads", "keys": blocked })));
        }
        let mut next = current.clone();
        if let Some(patch) = obj.get("agent_settings_diff").filter(|v| !v.is_null()) {
            let base = current.get("agent_settings").cloned().unwrap_or_else(|| json!({}));
            next["agent_settings"] = deep_merge(&base, patch);
        }
        if let Some(diff) = obj.get("conversation_settings_diff").and_then(Value::as_object) {
            let mut conv = current
                .get("conversation_settings")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (k, v) in diff {
                conv.insert(k.clone(), v.clone());
            }
            next["conversation_settings"] = Value::Object(conv);
        }
        for (key, value) in obj {
            if !matches!(
                key.as_str(),
                "agent_settings_diff" | "conversation_settings_diff" | "agent_settings_schema" | "conversation_settings_schema"
            ) {
                next[key] = value;
            }
        }
        s.settings = Some(next);
        return Some(ok(Value::Null));
    }
    None
}
