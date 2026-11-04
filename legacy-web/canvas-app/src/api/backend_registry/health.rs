//! Port of `health-storage.ts` + `health-store.ts`: per-backend probe
//! failure counters persisted in localStorage.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use leptos::prelude::*;
use serde::{Deserialize, Serialize};

use crate::utils::storage;
use crate::utils::user_facing_error::get_user_facing_connection_error_message;

pub const BACKEND_HEALTH_STORAGE_KEY: &str = "openhands-backend-health";
pub const MAX_CONSECUTIVE_FAILURES: u32 = 5;
const MAX_ERROR_MESSAGE_LENGTH: usize = 500;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendHealthEntry {
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
    pub last_failure_at: Option<f64>,
    pub disabled: bool,
}

pub type BackendHealthMap = BTreeMap<String, BackendHealthEntry>;

fn read_stored_health() -> BackendHealthMap {
    let Some(parsed) = storage::local_get_json(BACKEND_HEALTH_STORAGE_KEY) else {
        return BackendHealthMap::new();
    };
    let Some(obj) = parsed.as_object() else {
        return BackendHealthMap::new();
    };
    obj.iter()
        .filter(|(id, _)| !id.is_empty())
        .filter_map(|(id, v)| {
            let entry: BackendHealthEntry = serde_json::from_value(v.clone()).ok()?;
            (entry.consecutive_failures <= MAX_CONSECUTIVE_FAILURES).then(|| (id.clone(), entry))
        })
        .collect()
}

fn write_stored_health(map: &BackendHealthMap) {
    if map.is_empty() {
        storage::local_remove(BACKEND_HEALTH_STORAGE_KEY);
    } else if let Ok(json) = serde_json::to_string(map) {
        storage::local_set(BACKEND_HEALTH_STORAGE_KEY, &json);
    }
}

pub fn truncate_error_message(error: &str) -> String {
    let message = get_user_facing_connection_error_message(Some(error))
        .unwrap_or_else(|| "Unknown error".to_string());
    if message.chars().count() > MAX_ERROR_MESSAGE_LENGTH {
        let truncated: String = message.chars().take(MAX_ERROR_MESSAGE_LENGTH).collect();
        format!("{truncated}…")
    } else {
        message
    }
}

fn health_signal() -> &'static ArcRwSignal<BackendHealthMap> {
    static HEALTH: OnceLock<ArcRwSignal<BackendHealthMap>> = OnceLock::new();
    HEALTH.get_or_init(|| ArcRwSignal::new(read_stored_health()))
}

fn commit(next: BackendHealthMap) {
    write_stored_health(&next);
    health_signal().set(next);
}

/// Reactive snapshot.
pub fn health_snapshot() -> BackendHealthMap {
    health_signal().get()
}

pub fn get_backend_health_entry(id: &str) -> Option<BackendHealthEntry> {
    health_signal().with_untracked(|m| m.get(id).cloned())
}

pub fn record_backend_failure(id: &str, error: &str) {
    let mut map = health_signal().get_untracked();
    let prev = map.get(id).cloned();
    let consecutive = (prev.as_ref().map_or(0, |p| p.consecutive_failures) + 1)
        .min(MAX_CONSECUTIVE_FAILURES);
    let disabled = prev.as_ref().is_some_and(|p| p.disabled) || consecutive >= MAX_CONSECUTIVE_FAILURES;
    map.insert(
        id.to_string(),
        BackendHealthEntry {
            consecutive_failures: consecutive,
            last_error: Some(truncate_error_message(error)),
            last_failure_at: Some(js_sys::Date::now()),
            disabled,
        },
    );
    commit(map);
}

fn remove(id: &str) {
    let mut map = health_signal().get_untracked();
    if map.remove(id).is_some() {
        commit(map);
    }
}

pub fn record_backend_success(id: &str) {
    remove(id);
}

pub fn reset_backend_health(id: &str) {
    remove(id);
}

pub fn drop_backend_health(id: &str) {
    remove(id);
}
