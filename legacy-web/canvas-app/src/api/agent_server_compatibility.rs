//! Port of `src/api/agent-server-compatibility.ts`.

use std::cell::RefCell;

use serde_json::Value;

use super::agent_server_config::is_auth_required;
use super::backend_registry::active_store::{get_active_backend, get_effective_local_backend, is_no_backend};
use super::client_options::{get_agent_server_client_options, ClientOverrides};
use super::error::{ApiError, ApiResult};
use super::http::RequestOptions;

const AGENT_SERVER_INFO_TIMEOUT_MS: u32 = 5000;
const UNKNOWN_AGENT_SERVER_VERSION: &str = "unknown";
pub const INVALID_BACKEND_API_KEY_ERROR: &str = "Invalid API key";

pub const UNAVAILABLE: &str = "AgentServerUnavailableError";
pub const UNSUPPORTED_VERSION: &str = "AgentServerUnsupportedVersionError";
pub const UNKNOWN_VERSION: &str = "AgentServerUnknownVersionError";

const DEFAULTS_JSON: &str = include_str!("../../../openhands-types/data/defaults.json");

pub fn minimum_compatible_agent_server_version() -> String {
    let v: Value = serde_json::from_str(DEFAULTS_JSON).unwrap();
    v["compatibility"]["minimumAgentServer"].as_str().unwrap().to_string()
}

pub fn defaults_json() -> Value {
    serde_json::from_str(DEFAULTS_JSON).unwrap()
}

thread_local! {
    static CACHE: RefCell<Option<(Value, String)>> = const { RefCell::new(None) };
}

pub fn clear_cached_agent_server_info() {
    CACHE.with(|c| *c.borrow_mut() = None);
}

pub fn get_cached_agent_server_info(host: Option<&str>) -> Option<Value> {
    CACHE.with(|c| {
        let c = c.borrow();
        let (info, cached_host) = c.as_ref()?;
        if let Some(h) = host {
            if h != cached_host {
                return None;
            }
        }
        Some(info.clone())
    })
}

/// `new AgentServerUnavailableError(details, { noBackendConfigured })`.
pub fn unavailable_error(details: Option<String>, no_backend_configured: bool) -> ApiError {
    let message = if no_backend_configured {
        "No agent server backend is configured yet. Add a backend to get started."
    } else {
        "Could not connect to the configured agent server. Make sure it is running and reachable, then reload the page."
    };
    ApiError::Error {
        name: UNAVAILABLE.into(),
        message: message.into(),
        causes: details.into_iter().collect(),
    }
}

pub fn is_no_backend_configured_error(error: &ApiError) -> bool {
    error.name() == UNAVAILABLE && error.message().starts_with("No agent server backend is configured yet")
}

fn unsupported_version_error(actual: &str) -> ApiError {
    let min = minimum_compatible_agent_server_version();
    ApiError::named(
        UNSUPPORTED_VERSION,
        format!("Agent Canvas requires agent-server {min} or newer; this backend is running {actual}. Please upgrade the agent-server backend."),
    )
}

fn unknown_version_error(actual: Option<&str>) -> ApiError {
    let min = minimum_compatible_agent_server_version();
    let reported = actual.map(|a| format!(" It reported \"{a}\".")).unwrap_or_default();
    ApiError::named(
        UNKNOWN_VERSION,
        format!(
            "Could not determine this backend's agent-server version.{reported} Agent Canvas requires agent-server {min} or newer, but this backend did not return a valid version from /server_info. Restart or rebuild the agent-server backend, then try again."
        ),
    )
}

pub fn is_agent_server_unavailable_error(error: &ApiError) -> bool {
    matches!(error.name(), UNAVAILABLE | UNSUPPORTED_VERSION | UNKNOWN_VERSION)
}

pub fn is_agent_server_unsupported_version_error(error: &ApiError) -> bool {
    error.name() == UNSUPPORTED_VERSION
}

pub fn is_agent_server_unknown_version_error(error: &ApiError) -> bool {
    error.name() == UNKNOWN_VERSION
}

pub fn is_sdk_http_status_error(error: &ApiError, status: u16) -> bool {
    error.is_http_error() && error.status() == Some(status)
}

pub fn is_agent_server_auth_error(error: &ApiError) -> bool {
    is_auth_required() && is_sdk_http_status_error(error, 401)
}

fn normalize_version(v: &Value) -> Option<String> {
    let t = v.as_str()?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn raw_sdk_version(info: &Value) -> Option<String> {
    normalize_version(&info["sdk_version"])
}

fn raw_version(info: &Value) -> Option<String> {
    normalize_version(&info["version"]).or_else(|| raw_sdk_version(info))
}

fn comparable_version(info: &Value) -> Option<String> {
    let v = raw_version(info)?;
    (v.to_lowercase() != UNKNOWN_AGENT_SERVER_VERSION).then_some(v)
}

#[derive(Debug, PartialEq)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Option<String>,
}

fn parse_version(version: &str) -> Option<ParsedVersion> {
    let trimmed = version.trim();
    let trimmed = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let without_build = trimmed.split('+').next().unwrap_or("");
    let mut it = without_build.splitn(2, '-');
    let core = it.next().unwrap_or("");
    let prerelease = it.next().map(|p| p.split('-').next().unwrap_or("").to_string());
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut nums = [0u64; 3];
    for (i, p) in parts.iter().enumerate() {
        let n = crate::utils::tw_merge::js_number(p)?;
        if !(n.fract() == 0.0 && n >= 0.0 && n.is_finite()) {
            return None;
        }
        nums[i] = n as u64;
    }
    Some(ParsedVersion {
        major: nums[0],
        minor: nums[1],
        patch: nums[2],
        prerelease,
    })
}

pub fn get_display_agent_server_version(info: &Value) -> Option<String> {
    let v = comparable_version(info)?;
    parse_version(&v).map(|_| v)
}

pub fn get_display_agent_server_sdk_version(info: &Value) -> Option<String> {
    let v = raw_sdk_version(info).or_else(|| comparable_version(info))?;
    (v.to_lowercase() != UNKNOWN_AGENT_SERVER_VERSION).then_some(v)
}

pub fn get_cached_agent_server_sdk_version(host: Option<&str>) -> Option<String> {
    let info = get_cached_agent_server_info(None)?;
    if let Some(h) = host {
        if get_effective_local_backend().map(|b| b.host) != Some(h.to_string()) {
            return None;
        }
    }
    get_display_agent_server_sdk_version(&info)
}

pub fn get_cached_agent_server_version(host: Option<&str>) -> Option<String> {
    let info = get_cached_agent_server_info(None)?;
    if let Some(h) = host {
        if get_effective_local_backend().map(|b| b.host) != Some(h.to_string()) {
            return None;
        }
    }
    get_display_agent_server_version(&info)
}

/// `compareAgentServerVersions` → Some(-1|0|1).
pub fn compare_agent_server_versions(actual: &str, required: &str) -> Option<i32> {
    let a = parse_version(actual)?;
    let r = parse_version(required)?;
    for (x, y) in [(a.major, r.major), (a.minor, r.minor), (a.patch, r.patch)] {
        if x > y {
            return Some(1);
        }
        if x < y {
            return Some(-1);
        }
    }
    match (&a.prerelease, &r.prerelease) {
        (Some(_), None) => Some(-1),
        (None, Some(_)) => Some(1),
        (Some(x), Some(y)) => Some(match x.cmp(y) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }),
        (None, None) => Some(0),
    }
}

pub fn assert_agent_server_version_is_supported(info: &Value) -> ApiResult<()> {
    let Some(actual) = comparable_version(info) else {
        clear_cached_agent_server_info();
        return Err(unknown_version_error(raw_version(info).as_deref()));
    };
    match compare_agent_server_versions(&actual, &minimum_compatible_agent_server_version()) {
        None => {
            clear_cached_agent_server_info();
            Err(unknown_version_error(Some(&actual)))
        }
        Some(c) if c < 0 => {
            clear_cached_agent_server_info();
            Err(unsupported_version_error(&actual))
        }
        _ => Ok(()),
    }
}

/// Two-step probe used by the health poller and the backend form.
pub async fn validate_local_backend(host: &str, api_key: &str, timeout_ms: u32) -> ApiResult<Option<String>> {
    let options = get_agent_server_client_options(ClientOverrides {
        host: Some(host.to_string()),
        session_api_key: Some(api_key.to_string()).filter(|k| !k.is_empty()),
        timeout_ms: Some(timeout_ms),
        ..Default::default()
    })?;
    let client = options.http();
    let result: ApiResult<Option<String>> = async {
        client.get("/api/settings", RequestOptions::default()).await?;
        let info = client.get("/server_info", RequestOptions::default()).await?.data;
        assert_agent_server_version_is_supported(&info)?;
        Ok(get_display_agent_server_version(&info))
    }
    .await;
    result.map_err(|e| {
        if is_sdk_http_status_error(&e, 401) {
            ApiError::plain(INVALID_BACKEND_API_KEY_ERROR)
        } else {
            e
        }
    })
}

pub async fn load_agent_server_info() -> ApiResult<Option<Value>> {
    let Some(local) = get_effective_local_backend() else {
        clear_cached_agent_server_info();
        if is_no_backend(&get_active_backend().backend) {
            return Err(unavailable_error(Some("No backend configured".into()), true));
        }
        return Ok(None);
    };
    let options = get_agent_server_client_options(ClientOverrides {
        host: Some(local.host.clone()),
        session_api_key: Some(local.api_key.clone()).filter(|k| !k.is_empty()),
        timeout_ms: Some(AGENT_SERVER_INFO_TIMEOUT_MS),
        ..Default::default()
    })?;
    let client = options.http();
    let info = match client.get("/server_info", RequestOptions::default()).await {
        Ok(r) => r.data,
        Err(e) => {
            clear_cached_agent_server_info();
            if is_sdk_http_status_error(&e, 401) {
                return Err(e);
            }
            return Err(unavailable_error(Some(e.message().to_string()), false));
        }
    };
    assert_agent_server_version_is_supported(&info)?;
    if is_auth_required() {
        if let Err(e) = client.get("/api/settings", RequestOptions::default()).await {
            if is_sdk_http_status_error(&e, 401) {
                return Err(e);
            }
            web_sys::console::warn_1(&format!("[agent-server] getSettings() probe failed (non-401): {e}").into());
        }
    }
    CACHE.with(|c| *c.borrow_mut() = Some((info.clone(), options.host.clone())));
    Ok(Some(info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert_eq!(compare_agent_server_versions("1.53.0", "1.51.0"), Some(1));
        assert_eq!(compare_agent_server_versions("v1.51.0", "1.51.0"), Some(0));
        assert_eq!(compare_agent_server_versions("1.51.0-rc1", "1.51.0"), Some(-1));
        assert_eq!(compare_agent_server_versions("1.50.9", "1.51.0"), Some(-1));
        assert_eq!(compare_agent_server_versions("dev", "1.51.0"), None);
    }
}
