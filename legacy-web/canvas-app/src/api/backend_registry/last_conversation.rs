//! Port of `last-conversation-store.ts`.

use serde_json::{Map, Value};

use crate::utils::storage;

pub const LAST_CONVERSATION_STORAGE_KEY: &str = "openhands-last-conversation-by-backend";

fn selection_key(backend_id: &str, org_id: Option<&str>) -> String {
    match org_id {
        Some(org) if !org.is_empty() => format!("{backend_id}::{org}"),
        _ => backend_id.to_string(),
    }
}

fn read_map() -> Map<String, Value> {
    storage::local_get_json(LAST_CONVERSATION_STORAGE_KEY)
        .and_then(|v| v.as_object().cloned())
        .map(|m| {
            m.into_iter()
                .filter(|(_, v)| v.as_str().is_some_and(|s| !s.is_empty()))
                .collect()
        })
        .unwrap_or_default()
}

fn write_map(map: Map<String, Value>) {
    storage::local_set_json(LAST_CONVERSATION_STORAGE_KEY, &Value::Object(map));
}

pub fn get_last_conversation_id(backend_id: &str, org_id: Option<&str>) -> Option<String> {
    read_map()
        .get(&selection_key(backend_id, org_id))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn set_last_conversation_id(backend_id: &str, org_id: Option<&str>, conversation_id: &str) {
    if conversation_id.is_empty() {
        return;
    }
    let mut map = read_map();
    map.insert(selection_key(backend_id, org_id), Value::String(conversation_id.into()));
    write_map(map);
}

pub fn clear_last_conversation_id(backend_id: &str, org_id: Option<&str>) {
    let mut map = read_map();
    if map.remove(&selection_key(backend_id, org_id)).is_some() {
        write_map(map);
    }
}
