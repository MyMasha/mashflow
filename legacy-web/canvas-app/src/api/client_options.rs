//! Port of `src/api/agent-server-client-options.ts`.

use super::agent_server_config::get_agent_server_working_dir;
use super::backend_registry::active_store::get_effective_local_backend;
use super::error::ApiError;
use super::http::HttpClient;
use crate::utils::websocket_url::build_http_base_url;

#[derive(Clone, Debug, Default)]
pub struct ClientOverrides {
    pub conversation_id: Option<String>,
    pub host: Option<String>,
    pub api_key: Option<String>,
    pub session_api_key: Option<String>,
    pub working_dir: Option<String>,
    pub conversation_url: Option<String>,
    pub timeout_ms: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClientOptions {
    pub conversation_id: Option<String>,
    pub host: String,
    pub api_key: Option<String>,
    pub working_dir: String,
    pub timeout_ms: Option<u32>,
}

pub const NO_BACKEND_AVAILABLE_ERROR: &str = "NoBackendAvailableError";

pub fn no_backend_available_error() -> ApiError {
    ApiError::named(NO_BACKEND_AVAILABLE_ERROR, "No backend is configured.")
}

pub fn is_no_backend_available_error(error: &ApiError) -> bool {
    error.name() == NO_BACKEND_AVAILABLE_ERROR
}

fn normalize_host(host: &str) -> String {
    host.trim_end_matches('/').to_string()
}

/// `/api/conversations/{id}` id from a conversation URL.
fn conversation_id_from_url(url: &str) -> Option<String> {
    let idx = url.find("/api/conversations/")? + "/api/conversations/".len();
    let rest = &url[idx..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let id = &rest[..end];
    (!id.is_empty()).then(|| id.to_string())
}

pub fn get_agent_server_client_options(overrides: ClientOverrides) -> Result<ClientOptions, ApiError> {
    let backend = get_effective_local_backend();
    if backend.is_none() && overrides.host.is_none() && overrides.conversation_url.is_none() {
        return Err(no_backend_available_error());
    }
    let api_key = overrides
        .session_api_key
        .clone()
        .or(overrides.api_key.clone())
        .or_else(|| backend.as_ref().map(|b| b.api_key.clone()))
        .filter(|k| !k.is_empty());
    let conversation_id = overrides
        .conversation_id
        .clone()
        .or_else(|| overrides.conversation_url.as_deref().and_then(conversation_id_from_url));
    let host = if let Some(h) = &overrides.host {
        normalize_host(h)
    } else if let Some(cu) = &overrides.conversation_url {
        normalize_host(&build_http_base_url(Some(cu)))
    } else {
        normalize_host(backend.as_ref().map(|b| b.host.as_str()).unwrap_or(""))
    };
    Ok(ClientOptions {
        conversation_id,
        host,
        api_key,
        working_dir: overrides.working_dir.unwrap_or_else(get_agent_server_working_dir),
        timeout_ms: overrides.timeout_ms,
    })
}

impl ClientOptions {
    pub fn http(&self) -> HttpClient {
        HttpClient::new(&self.host, self.api_key.clone(), self.timeout_ms)
    }
}

/// Client for the active local backend (the common case).
pub fn local_client() -> Result<HttpClient, ApiError> {
    Ok(get_agent_server_client_options(ClientOverrides::default())?.http())
}
