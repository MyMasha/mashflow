//! Port of `agent-server-conversation-service.types.ts`.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type Tags = IndexMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TokenUsage {
    #[serde(default)]
    pub prompt_tokens: f64,
    #[serde(default)]
    pub completion_tokens: f64,
    #[serde(default)]
    pub cache_read_tokens: f64,
    #[serde(default)]
    pub cache_write_tokens: f64,
    #[serde(default)]
    pub context_window: f64,
    #[serde(default)]
    pub per_turn_token: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub accumulated_cost: Option<f64>,
    pub max_budget_per_task: Option<f64>,
    pub accumulated_token_usage: Option<TokenUsage>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConversationWorkspace {
    pub working_dir: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaunchedAgentProfile {
    pub agent_profile_id: String,
    pub revision: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginSpec {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppConversation {
    pub id: String,
    pub created_by_user_id: Option<String>,
    pub selected_repository: Option<String>,
    pub selected_branch: Option<String>,
    pub git_provider: Option<String>,
    pub title: Option<String>,
    pub trigger: Option<String>,
    #[serde(default)]
    pub pr_number: Vec<f64>,
    #[serde(default)]
    pub agent_kind: Option<String>,
    #[serde(default)]
    pub launched_agent_profile: Option<LaunchedAgentProfile>,
    #[serde(default)]
    pub acp_server: Option<String>,
    #[serde(default)]
    pub tags: Option<Tags>,
    pub llm_model: Option<String>,
    pub metrics: Option<MetricsSnapshot>,
    pub created_at: String,
    pub updated_at: String,
    pub execution_status: Option<String>,
    #[serde(default)]
    pub sandbox_status: Option<String>,
    pub conversation_url: Option<String>,
    pub session_api_key: Option<String>,
    pub sandbox_id: Option<String>,
    #[serde(default)]
    pub workspace: Option<ConversationWorkspace>,
    #[serde(default)]
    pub selected_workspace: Option<String>,
    #[serde(default)]
    pub active_profile: Option<String>,
    #[serde(default)]
    pub public: Option<bool>,
    #[serde(default)]
    pub sub_conversation_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppConversationPage {
    pub items: Vec<AppConversation>,
    pub next_page_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppConversationStartTask {
    pub id: String,
    pub created_by_user_id: Option<String>,
    pub status: String,
    pub detail: Option<String>,
    pub app_conversation_id: Option<String>,
    pub agent_server_url: Option<String>,
    #[serde(default)]
    pub request: Value,
    pub created_at: String,
    pub updated_at: String,
}

/// `isExecutionActive` / status helpers expect these execution statuses.
pub mod execution_status {
    pub const IDLE: &str = "idle";
    pub const RUNNING: &str = "running";
    pub const PAUSED: &str = "paused";
    pub const WAITING_FOR_CONFIRMATION: &str = "waiting_for_confirmation";
    pub const FINISHED: &str = "finished";
    pub const ERROR: &str = "error";
    pub const STUCK: &str = "stuck";
}
