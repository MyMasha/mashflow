//! Port of `src/api/conversation-metadata-store.ts`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::types::PluginSpec;
use crate::utils::storage;

const STORAGE_KEY: &str = "openhands-agent-server-conversation-metadata";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationMetadata {
    #[serde(default)]
    pub selected_repository: Option<String>,
    #[serde(default)]
    pub selected_branch: Option<String>,
    #[serde(default)]
    pub git_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamped_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<Vec<PluginSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_planning_conversation_id: Option<String>,
}

fn read_all() -> Map<String, Value> {
    storage::local_get_json(STORAGE_KEY)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn write_all(next: Map<String, Value>) {
    if next.is_empty() {
        storage::local_remove(STORAGE_KEY);
    } else {
        storage::local_set_json(STORAGE_KEY, &Value::Object(next));
    }
}

pub fn get_stored_conversation_metadata(conversation_id: &str) -> Option<ConversationMetadata> {
    read_all()
        .get(conversation_id)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

pub fn set_stored_conversation_metadata(conversation_id: &str, metadata: &ConversationMetadata) {
    let mut all = read_all();
    if let Ok(v) = serde_json::to_value(metadata) {
        all.insert(conversation_id.to_string(), v);
    }
    write_all(all);
}

/// Merge a JSON patch into the stored metadata, keeping existing fields.
pub fn merge_stored_conversation_metadata(conversation_id: &str, patch: Value) {
    let mut all = read_all();
    let mut base = serde_json::json!({
        "selected_repository": null,
        "selected_branch": null,
        "git_provider": null,
    });
    if let Some(existing) = all.get(conversation_id).and_then(Value::as_object) {
        for (k, v) in existing {
            base[k] = v.clone();
        }
    }
    if let Some(p) = patch.as_object() {
        for (k, v) in p {
            base[k] = v.clone();
        }
    }
    all.insert(conversation_id.to_string(), base);
    write_all(all);
}

pub fn remove_stored_conversation_metadata(conversation_id: &str) {
    let mut all = read_all();
    if all.remove(conversation_id).is_some() {
        write_all(all);
    }
}
