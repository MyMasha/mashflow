//! Port of `src/api/agent-server-config.ts`.

use crate::utils::window_global;

pub const DEFAULT_WORKING_DIR: &str = "workspace/project";

const LOCK_TO_CLOUD_WINDOW_KEY: &str = "__AGENT_CANVAS_LOCK_TO_CLOUD__";
const LEGACY_CLOUD_DOMAIN: &str = "all-hands.dev";
const CURRENT_CLOUD_DOMAIN: &str = "openhands.dev";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockedCloudAuthMode {
    ApiKey,
    Cookie,
}

fn trim_to_none(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn has_http_scheme(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn normalize_base_url(value: Option<&str>) -> Option<String> {
    let value = value?;
    let trimmed = value.trim();
    let trimmed = trimmed.strip_suffix('/').unwrap_or(trimmed);
    if trimmed.is_empty() {
        return None;
    }
    if has_http_scheme(trimmed) {
        return Some(trimmed.to_string());
    }
    let protocol = web_sys::window()
        .and_then(|w| w.location().protocol().ok())
        .unwrap_or_else(|| "http:".into());
    Some(format!("{protocol}//{trimmed}"))
}

fn normalize_cloud_host(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if has_http_scheme(trimmed) {
        return Some(trimmed.to_string());
    }
    Some(format!("https://{trimmed}"))
}

fn canonicalize_cloud_hostname(hostname: &str) -> String {
    let lower = hostname.to_lowercase();
    let legacy_app = format!("app.{LEGACY_CLOUD_DOMAIN}");
    let alias = format!("app.{CURRENT_CLOUD_DOMAIN}");
    if lower == legacy_app || lower == alias {
        return CURRENT_CLOUD_DOMAIN.into();
    }
    if lower == LEGACY_CLOUD_DOMAIN {
        return CURRENT_CLOUD_DOMAIN.into();
    }
    let suffix = format!(".{LEGACY_CLOUD_DOMAIN}");
    if lower.ends_with(&suffix) {
        return format!("{}{CURRENT_CLOUD_DOMAIN}", &lower[..lower.len() - LEGACY_CLOUD_DOMAIN.len()]);
    }
    lower
}

fn cloud_host_comparison_key(value: Option<&str>) -> Option<String> {
    let normalized = normalize_cloud_host(value)?;
    match web_sys::Url::new(&normalized) {
        Ok(url) => {
            let port = url.port();
            let port = if port.is_empty() { String::new() } else { format!(":{port}") };
            Some(format!(
                "{}//{}{}",
                url.protocol(),
                canonicalize_cloud_hostname(&url.hostname()),
                port
            ))
        }
        Err(_) => Some(normalized.to_lowercase()),
    }
}

pub fn get_cookie_auth_cloud_host() -> Option<String> {
    let locked = get_locked_cloud_host()?;
    let origin = web_sys::window()?.location().origin().ok()?;
    is_same_cloud_host(Some(&origin), Some(&locked)).then_some(origin)
}

/// `window.__AGENT_CANVAS_SESSION_API_KEY__` injected by the server.
pub fn get_baked_session_api_key() -> Option<String> {
    trim_to_none(window_global::string("__AGENT_CANVAS_SESSION_API_KEY__"))
}

pub struct AgentServerFormDefaults {
    pub base_url: String,
    pub session_api_key: String,
}

pub fn get_agent_server_form_defaults() -> AgentServerFormDefaults {
    AgentServerFormDefaults {
        base_url: get_agent_server_base_url().unwrap_or_default(),
        session_api_key: get_agent_server_session_api_key().unwrap_or_default(),
    }
}

pub fn get_locked_cloud_host() -> Option<String> {
    normalize_cloud_host(window_global::string(LOCK_TO_CLOUD_WINDOW_KEY).as_deref())
}

pub fn is_same_cloud_host(host: Option<&str>, locked: Option<&str>) -> bool {
    match (cloud_host_comparison_key(host), cloud_host_comparison_key(locked)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

pub fn get_locked_cloud_auth_mode() -> LockedCloudAuthMode {
    if get_cookie_auth_cloud_host().is_some() {
        LockedCloudAuthMode::Cookie
    } else {
        LockedCloudAuthMode::ApiKey
    }
}

pub fn get_agent_server_base_url() -> Option<String> {
    web_sys::window().and_then(|w| w.location().origin().ok())
}

pub fn get_agent_server_session_api_key() -> Option<String> {
    get_baked_session_api_key()
}

pub fn get_agent_server_working_dir() -> String {
    DEFAULT_WORKING_DIR.to_string()
}

fn build_working_dir(base: &str, conversation_id: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), conversation_id.replace('-', ""))
}

pub fn build_conversation_working_dir(conversation_id: &str) -> String {
    build_working_dir(&get_agent_server_working_dir(), conversation_id)
}

pub fn build_relative_conversation_working_dir(conversation_id: &str) -> String {
    build_working_dir(DEFAULT_WORKING_DIR, conversation_id)
}

pub fn is_served_origin_host(backend_host: Option<&str>) -> bool {
    let served = normalize_base_url(get_agent_server_base_url().as_deref());
    let candidate = normalize_base_url(backend_host);
    matches!((served, candidate), (Some(a), Some(b)) if a == b)
}

pub fn build_conversation_working_dir_for_backend(conversation_id: &str, backend_host: Option<&str>) -> String {
    if is_served_origin_host(backend_host) {
        build_conversation_working_dir(conversation_id)
    } else {
        build_relative_conversation_working_dir(conversation_id)
    }
}

pub fn get_workspace_root_for_backend(backend_host: Option<&str>) -> String {
    if is_served_origin_host(backend_host) {
        get_agent_server_working_dir()
    } else {
        DEFAULT_WORKING_DIR.to_string()
    }
}

pub fn get_agent_server_headers() -> Vec<(String, String)> {
    get_agent_server_session_api_key()
        .map(|k| vec![("X-Session-API-Key".to_string(), k)])
        .unwrap_or_default()
}

pub fn is_auth_required() -> bool {
    window_global::is_true("__AGENT_CANVAS_AUTH_REQUIRED__")
}

pub fn is_auth_required_and_missing() -> bool {
    is_auth_required() && get_agent_server_session_api_key().is_none()
}
