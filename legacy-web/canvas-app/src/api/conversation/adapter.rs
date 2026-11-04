//! Conversation parts of `src/api/agent-server-adapter.ts` and the response
//! normalisers of `agent-server-conversation-service.api.ts`.

use serde_json::{Map, Value};

use super::metadata_store::get_stored_conversation_metadata;
use super::types::*;
use crate::api::agent_server_config::get_agent_server_working_dir;
use crate::api::client_options::{get_agent_server_client_options, ClientOverrides};
use crate::api::error::ApiError;

pub const DEFAULT_CONVERSATION_TIMESTAMP: &str = "1970-01-01T00:00:00.000Z";
pub const INVALID_CONVERSATION_RESPONSE_MESSAGE: &str = "Unable to load conversations because the selected agent server returned data this UI does not understand. Check the backend URL/session key and update the agent server if needed.";

pub const ACP_SERVER_TAG_KEY: &str = "acpserver";
pub const CLIENT_SOURCE_TAG_KEY: &str = "clientsource";
pub const AGENT_CANVAS_SOURCE: &str = "agentcanvas";
pub const AUTOMATION_TRIGGER_TAG_KEY: &str = "automationtrigger";
pub const AUTOMATION_ID_TAG_KEY: &str = "automationid";
pub const AUTOMATION_NAME_TAG_KEY: &str = "automationname";
pub const AUTOMATION_RUN_ID_TAG_KEY: &str = "automationrunid";
pub const LOCAL_PLANNER_PARENT_TAG_KEY: &str = "plannerparent";
pub const ACP_MANAGED_SENTINEL: &str = "acp-managed";

pub const AUTOMATION_TAG_KEYS: &[&str] = &[
    AUTOMATION_TRIGGER_TAG_KEY,
    AUTOMATION_ID_TAG_KEY,
    AUTOMATION_NAME_TAG_KEY,
    AUTOMATION_RUN_ID_TAG_KEY,
];

pub const RESERVED_CONVERSATION_TAG_KEYS: &[&str] = &[
    ACP_SERVER_TAG_KEY,
    CLIENT_SOURCE_TAG_KEY,
    AUTOMATION_TRIGGER_TAG_KEY,
    AUTOMATION_ID_TAG_KEY,
    AUTOMATION_NAME_TAG_KEY,
    AUTOMATION_RUN_ID_TAG_KEY,
    "title",
    "git_provider",
    "repo_name",
    "repo",
    "repository",
    "selected_branch",
    "branch",
    "archiveworkspacepath",
    "workspace",
    "working_dir",
    LOCAL_PLANNER_PARENT_TAG_KEY,
];

pub const PRIORITY_CONVERSATION_TAG_KEYS: &[&str] = &["origin"];

fn default_llm_model() -> String {
    let v: Value = serde_json::from_str(include_str!("../../../../openhands-types/data/default-settings.json")).unwrap();
    v["llm_model"].as_str().unwrap_or("").to_string()
}

/// `realAcpModel`.
fn real_acp_model(value: Option<&str>) -> Option<String> {
    let t = value?.trim();
    (!t.is_empty() && t != ACP_MANAGED_SENTINEL).then(|| t.to_string())
}

/// `resolveEffectiveAcpModel`.
pub fn resolve_effective_acp_model(
    runtime_name: Option<&str>,
    runtime_id: Option<&str>,
    configured: Option<&str>,
    sdk_llm: Option<&str>,
    provider_default: Option<&str>,
) -> Option<String> {
    [runtime_name, runtime_id, configured, sdk_llm]
        .into_iter()
        .find_map(real_acp_model)
        .or_else(|| provider_default.map(str::to_string))
}

pub fn get_default_conversation_title(conversation_id: &str) -> String {
    let short: String = conversation_id.chars().take(5).collect();
    format!("Conversation {short}")
}

// ── DirectConversationInfo ──────────────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectConversationInfo {
    pub id: String,
    pub title: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub execution_status: Option<String>,
    pub sandbox_status: Option<String>,
    pub runtime_status: Option<String>,
    pub runtime_can_resume: bool,
    pub metrics: Option<MetricsSnapshot>,
    pub stats: Option<Value>,
    pub agent_kind: Option<String>,
    pub agent_acp_server: Option<String>,
    pub agent_acp_model: Option<String>,
    pub agent_llm_model: Option<String>,
    pub workspace_working_dir: Option<Option<String>>,
    pub tags: Option<Tags>,
    pub launched_agent_profile: Option<LaunchedAgentProfile>,
    pub sub_conversation_ids: Option<Vec<String>>,
    pub current_model_id: Option<String>,
    pub current_model_name: Option<String>,
}

fn string_or_none(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::to_string)
}

fn number_or_none(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
}

fn read_timestamp(item: &Map<String, Value>, snake: &str, camel: &str) -> String {
    let v = item.get(snake).filter(|v| !v.is_null()).or_else(|| item.get(camel));
    match v.and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => s.to_string(),
        _ => DEFAULT_CONVERSATION_TIMESTAMP.into(),
    }
}

fn normalize_token_usage(v: Option<&Value>) -> Option<TokenUsage> {
    let o = v?.as_object()?;
    let n = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    Some(TokenUsage {
        prompt_tokens: n("prompt_tokens"),
        completion_tokens: n("completion_tokens"),
        cache_read_tokens: n("cache_read_tokens"),
        cache_write_tokens: n("cache_write_tokens"),
        context_window: n("context_window"),
        per_turn_token: n("per_turn_token"),
    })
}

fn normalize_metrics(v: Option<&Value>) -> Option<MetricsSnapshot> {
    let o = v?.as_object()?;
    Some(MetricsSnapshot {
        accumulated_cost: number_or_none(o.get("accumulated_cost")),
        max_budget_per_task: number_or_none(o.get("max_budget_per_task")),
        accumulated_token_usage: normalize_token_usage(o.get("accumulated_token_usage")),
    })
}

fn normalize_tags(v: Option<&Value>) -> Option<Tags> {
    let o = v?.as_object()?;
    Some(
        o.iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
            .collect(),
    )
}

fn invalid() -> ApiError {
    ApiError::plain(INVALID_CONVERSATION_RESPONSE_MESSAGE)
}

pub fn require_direct_conversation_info(item: &Value) -> Result<DirectConversationInfo, ApiError> {
    let o = item.as_object().ok_or_else(invalid)?;
    let id = o
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid)?;
    let runtime = o.get("runtime_info").and_then(Value::as_object);
    let runtime_status = runtime
        .and_then(|r| r.get("runtime_status"))
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "available" | "starting" | "missing" | "ownership_lost" | "error"))
        .map(str::to_string);
    let agent = o.get("agent").and_then(Value::as_object);
    let launched = o.get("launched_agent_profile").and_then(Value::as_object).and_then(|l| {
        Some(LaunchedAgentProfile {
            agent_profile_id: l.get("agent_profile_id")?.as_str()?.to_string(),
            revision: l.get("revision")?.as_f64()?,
        })
    });
    Ok(DirectConversationInfo {
        id: id.to_string(),
        title: string_or_none(o.get("title")),
        created_at: read_timestamp(o, "created_at", "createdAt"),
        updated_at: read_timestamp(o, "updated_at", "updatedAt"),
        execution_status: string_or_none(o.get("execution_status")),
        sandbox_status: string_or_none(o.get("sandbox_status")),
        runtime_can_resume: runtime_status.is_some()
            && runtime.and_then(|r| r.get("can_resume")).and_then(Value::as_bool) == Some(true),
        runtime_status,
        metrics: normalize_metrics(o.get("metrics")),
        stats: o.get("stats").filter(|v| v.is_object()).cloned(),
        agent_kind: agent.and_then(|a| string_or_none(a.get("kind"))),
        agent_acp_server: agent.and_then(|a| string_or_none(a.get("acp_server"))),
        agent_acp_model: agent.and_then(|a| string_or_none(a.get("acp_model"))),
        agent_llm_model: agent
            .and_then(|a| a.get("llm"))
            .and_then(Value::as_object)
            .and_then(|l| string_or_none(l.get("model"))),
        workspace_working_dir: o
            .get("workspace")
            .and_then(Value::as_object)
            .map(|w| string_or_none(w.get("working_dir"))),
        tags: normalize_tags(o.get("tags")),
        launched_agent_profile: launched,
        sub_conversation_ids: o.get("sub_conversation_ids").and_then(Value::as_array).map(|a| {
            a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()
        }),
        current_model_id: string_or_none(o.get("current_model_id")),
        current_model_name: string_or_none(o.get("current_model_name")),
    })
}

pub fn require_direct_conversation_items(items: &Value) -> Result<Vec<DirectConversationInfo>, ApiError> {
    items
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(require_direct_conversation_info)
        .collect()
}

pub fn require_direct_conversation_batch(items: &Value) -> Result<Vec<Option<DirectConversationInfo>>, ApiError> {
    items
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|i| if i.is_null() { Ok(None) } else { require_direct_conversation_info(i).map(Some) })
        .collect()
}

pub fn require_conversation_search_page(page: &Value) -> Result<(Vec<DirectConversationInfo>, Option<String>), ApiError> {
    if page.is_array() {
        return Ok((require_direct_conversation_items(page)?, None));
    }
    let o = page.as_object().ok_or_else(invalid)?;
    let items = require_direct_conversation_items(o.get("items").unwrap_or(&Value::Null))?;
    let next = o.get("next_page_id").and_then(Value::as_str).map(str::to_string);
    Ok((items, next))
}

/// `combineUsageMetrics`.
pub fn combine_usage_metrics(stats: Option<&Value>) -> MetricsSnapshot {
    let Some(map) = stats.and_then(|s| s.get("usage_to_metrics")).and_then(Value::as_object) else {
        return MetricsSnapshot {
            accumulated_cost: Some(0.0),
            max_budget_per_task: None,
            accumulated_token_usage: None,
        };
    };
    let mut total = 0.0;
    let mut max_budget: Option<f64> = None;
    let mut combined: Option<TokenUsage> = None;
    for metrics in map.values() {
        total += metrics.get("accumulated_cost").and_then(Value::as_f64).unwrap_or(0.0);
        if max_budget.is_none() {
            if let Some(b) = metrics.get("max_budget_per_task").and_then(Value::as_f64) {
                max_budget = Some(b);
            }
        }
        if let Some(usage) = normalize_token_usage(metrics.get("accumulated_token_usage")) {
            combined = Some(match combined {
                None => usage,
                Some(c) => TokenUsage {
                    prompt_tokens: c.prompt_tokens + usage.prompt_tokens,
                    completion_tokens: c.completion_tokens + usage.completion_tokens,
                    cache_read_tokens: c.cache_read_tokens + usage.cache_read_tokens,
                    cache_write_tokens: c.cache_write_tokens + usage.cache_write_tokens,
                    context_window: c.context_window.max(usage.context_window),
                    per_turn_token: c.per_turn_token.max(usage.per_turn_token),
                },
            });
        }
    }
    MetricsSnapshot {
        accumulated_cost: Some(total),
        max_budget_per_task: max_budget,
        accumulated_token_usage: combined,
    }
}

pub fn to_conversation_url(conversation_id: &str) -> String {
    let host = get_agent_server_client_options(ClientOverrides::default())
        .map(|o| o.host)
        .unwrap_or_default();
    format!("{host}/api/conversations/{conversation_id}")
}

/// `toAppConversation`.
pub fn to_app_conversation(info: &DirectConversationInfo) -> AppConversation {
    let metadata = get_stored_conversation_metadata(&info.id);
    let is_acp = info.agent_kind.as_deref() == Some("ACPAgent");
    let acp_server = if is_acp {
        info.tags
            .as_ref()
            .and_then(|t| t.get(ACP_SERVER_TAG_KEY).cloned())
            .or_else(|| info.agent_acp_server.clone())
    } else {
        None
    };
    let llm_model = if is_acp {
        resolve_effective_acp_model(
            info.current_model_name.as_deref(),
            info.current_model_id.as_deref(),
            info.agent_acp_model.as_deref(),
            info.agent_llm_model.as_deref(),
            None,
        )
    } else {
        Some(info.agent_llm_model.clone().unwrap_or_else(default_llm_model))
    };
    let options = get_agent_server_client_options(ClientOverrides::default()).ok();
    AppConversation {
        id: info.id.clone(),
        created_by_user_id: None,
        selected_repository: metadata.as_ref().and_then(|m| m.selected_repository.clone()),
        selected_branch: metadata.as_ref().and_then(|m| m.selected_branch.clone()),
        git_provider: metadata.as_ref().and_then(|m| m.git_provider.clone()),
        selected_workspace: metadata.as_ref().and_then(|m| m.selected_workspace.clone()),
        active_profile: metadata.as_ref().and_then(|m| m.active_profile.clone()),
        title: Some(match info.title.as_deref() {
            Some(t) if !t.trim().is_empty() => t.to_string(),
            _ => get_default_conversation_title(&info.id),
        }),
        trigger: None,
        pr_number: vec![],
        agent_kind: Some(if is_acp { "acp" } else { "openhands" }.to_string()),
        acp_server,
        tags: info.tags.clone(),
        launched_agent_profile: info.launched_agent_profile.clone(),
        llm_model,
        metrics: Some(match &info.metrics {
            Some(m) => MetricsSnapshot {
                accumulated_cost: m.accumulated_cost,
                max_budget_per_task: m.max_budget_per_task,
                accumulated_token_usage: m.accumulated_token_usage.clone(),
            },
            None => combine_usage_metrics(info.stats.as_ref()),
        }),
        created_at: info.created_at.clone(),
        updated_at: info.updated_at.clone(),
        execution_status: Some(info.execution_status.clone().unwrap_or_else(|| "idle".into())),
        sandbox_status: if info.runtime_status.as_deref() == Some("missing") && !info.runtime_can_resume {
            Some("MISSING".into())
        } else {
            info.sandbox_status.clone()
        },
        conversation_url: Some(to_conversation_url(&info.id)),
        session_api_key: options.and_then(|o| o.api_key),
        sandbox_id: None,
        workspace: Some(ConversationWorkspace {
            working_dir: Some(
                info.workspace_working_dir
                    .clone()
                    .flatten()
                    .unwrap_or_else(get_agent_server_working_dir),
            ),
        }),
        public: Some(false),
        sub_conversation_ids: info.sub_conversation_ids.clone().unwrap_or_default(),
    }
}

pub fn to_conversation_page(items: &[DirectConversationInfo], next_page_id: Option<String>) -> AppConversationPage {
    AppConversationPage {
        items: items
            .iter()
            .filter(|i| {
                !i.tags
                    .as_ref()
                    .and_then(|t| t.get(LOCAL_PLANNER_PARENT_TAG_KEY))
                    .is_some_and(|v| !v.is_empty())
            })
            .map(to_app_conversation)
            .collect(),
        next_page_id,
    }
}

/// `getDisplayConversationTags`.
pub fn get_display_conversation_tags(tags: Option<&Tags>) -> Vec<(String, String)> {
    let Some(tags) = tags else { return vec![] };
    let rank = |key: &str| {
        PRIORITY_CONVERSATION_TAG_KEYS
            .iter()
            .position(|k| *k == key.trim().to_lowercase())
            .unwrap_or(usize::MAX)
    };
    let mut entries: Vec<(String, String)> = tags
        .iter()
        .filter(|(k, v)| {
            !RESERVED_CONVERSATION_TAG_KEYS.contains(&k.trim().to_lowercase().as_str())
                && (v.is_empty() || !v.trim().is_empty())
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    entries.sort_by(|(a, _), (b, _)| rank(a).cmp(&rank(b)).then_with(|| crate::utils::locale_compare(a, b)));
    entries
}
