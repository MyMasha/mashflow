//! Port of `backend-registry/storage.ts`.

use serde_json::Value;

use super::default_backend::{
    make_default_local_backend, make_locked_cloud_backend, SEEDED_DEFAULT_BACKEND_ID,
};
use super::types::{Backend, BackendSelection};
use crate::utils::storage;

pub const BACKENDS_STORAGE_KEY: &str = "openhands-backends";
pub const ACTIVE_BACKEND_STORAGE_KEY: &str = "openhands-active-backend";

fn parse_backend(value: &Value) -> Option<Backend> {
    let obj = value.as_object()?;
    let id = obj.get("id")?.as_str()?;
    if id.is_empty() {
        return None;
    }
    obj.get("name")?.as_str()?;
    obj.get("host")?.as_str()?;
    obj.get("apiKey")?.as_str()?;
    match obj.get("kind")?.as_str()? {
        "local" | "cloud" => {}
        _ => return None,
    }
    match obj.get("authMode") {
        None => {}
        Some(Value::String(s)) if s == "api-key" || s == "cookie" => {}
        _ => return None,
    }
    match obj.get("connectionRevision") {
        None => {}
        Some(v) if v.as_u64().is_some() => {}
        _ => return None,
    }
    serde_json::from_value(value.clone()).ok()
}

pub fn url_hostname(value: &str) -> Option<String> {
    let url = web_sys::Url::new(value).ok()?;
    Some(url.hostname())
}

fn is_loopback_url(value: &str) -> bool {
    match url_hostname(value) {
        Some(h) => matches!(h.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]"),
        None => false,
    }
}

fn should_sync_launcher_default(backend: &Backend, default: &Backend) -> bool {
    if backend.id != SEEDED_DEFAULT_BACKEND_ID || !backend.is_local() {
        return false;
    }
    backend.host == default.host
        || (is_loopback_url(&backend.host) && is_loopback_url(&default.host))
}

fn sync_launcher_default_local_backend(backends: Vec<Backend>) -> Vec<Backend> {
    let Some(default) = make_default_local_backend() else {
        return backends;
    };
    let mut did_sync = false;
    let synced: Vec<Backend> = backends
        .into_iter()
        .map(|b| {
            if !should_sync_launcher_default(&b, &default) || b.api_key == default.api_key {
                return b;
            }
            did_sync = true;
            Backend {
                api_key: default.api_key.clone(),
                ..b
            }
        })
        .collect();
    if did_sync {
        write_stored_backends(&synced);
    }
    synced
}

pub fn write_stored_backends(backends: &[Backend]) {
    if let Ok(json) = serde_json::to_string(backends) {
        storage::local_set(BACKENDS_STORAGE_KEY, &json);
    }
}

fn seed_default() -> Vec<Backend> {
    match make_default_local_backend() {
        Some(d) => {
            write_stored_backends(std::slice::from_ref(&d));
            vec![d]
        }
        None => vec![],
    }
}

pub fn read_stored_backends() -> Vec<Backend> {
    if let Some(locked) = make_locked_cloud_backend() {
        write_stored_backends(std::slice::from_ref(&locked));
        if read_stored_active_backend().map(|s| s.backend_id) != Some(locked.id.clone()) {
            write_stored_active_backend(Some(&BackendSelection {
                backend_id: locked.id.clone(),
                org_id: None,
            }));
        }
        return vec![locked];
    }

    // First install: seed only when the launcher supplied a usable backend.
    let Some(raw) = storage::local_get(BACKENDS_STORAGE_KEY) else {
        return seed_default();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return vec![];
    };
    let Some(items) = parsed.as_array() else {
        return vec![];
    };
    let valid: Vec<Backend> = items.iter().filter_map(parse_backend).collect();
    if valid.is_empty() {
        return seed_default();
    }
    sync_launcher_default_local_backend(valid)
}

fn parse_selection(raw: Option<String>) -> Option<BackendSelection> {
    let parsed: Value = serde_json::from_str(&raw?).ok()?;
    let backend_id = parsed.get("backendId")?.as_str()?.to_string();
    let org_id = parsed
        .get("orgId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(BackendSelection { backend_id, org_id })
}

/// Tab-scoped (sessionStorage) first, localStorage as the fallback.
pub fn read_stored_active_backend() -> Option<BackendSelection> {
    parse_selection(storage::session_get(ACTIVE_BACKEND_STORAGE_KEY))
        .or_else(|| parse_selection(storage::local_get(ACTIVE_BACKEND_STORAGE_KEY)))
}

pub fn write_stored_active_backend(selection: Option<&BackendSelection>) {
    match selection {
        None => {
            storage::session_remove(ACTIVE_BACKEND_STORAGE_KEY);
            storage::local_remove(ACTIVE_BACKEND_STORAGE_KEY);
        }
        Some(sel) => {
            let serialized = serde_json::json!({
                "backendId": sel.backend_id,
                "orgId": sel.org_id,
            })
            .to_string();
            storage::session_set(ACTIVE_BACKEND_STORAGE_KEY, &serialized);
            storage::local_set(ACTIVE_BACKEND_STORAGE_KEY, &serialized);
        }
    }
}
