//! Port of `AgentServerConversationService` (`agent-server-conversation-service.api.ts`).
//! Cloud branches delegate to `api::cloud::conversations`.

use serde_json::{json, Value};

use super::adapter::*;
use super::metadata_store::{
    get_stored_conversation_metadata, remove_stored_conversation_metadata, set_stored_conversation_metadata,
    ConversationMetadata,
};
use super::types::*;
use crate::api::backend_registry::active_store::get_active_backend;
use crate::api::client_options::{get_agent_server_client_options, ClientOverrides};
use crate::api::clients::conversation::ConversationClient;
use crate::api::cloud;
use crate::api::error::{ApiError, ApiResult};

fn local_client() -> ApiResult<ConversationClient> {
    Ok(ConversationClient::new(&get_agent_server_client_options(ClientOverrides::default())?))
}

fn is_cloud() -> bool {
    get_active_backend().backend.is_cloud()
}

pub async fn search_conversations(limit: u32, page_id: Option<String>) -> ApiResult<AppConversationPage> {
    if is_cloud() {
        return cloud::conversations::search_cloud_conversations(limit, page_id).await;
    }
    let data = local_client()?
        .search_conversations(&[
            ("limit", Some(limit.to_string())),
            ("page_id", page_id),
            ("sort_order", Some("UPDATED_AT_DESC".into())),
        ])
        .await?;
    let (items, next) = require_conversation_search_page(&data)?;
    Ok(to_conversation_page(&items, next))
}

pub async fn batch_get_app_conversations(ids: &[String]) -> ApiResult<Vec<Option<AppConversation>>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    if is_cloud() {
        return cloud::conversations::batch_get_cloud_conversations(ids).await;
    }
    let data = local_client()?.get_conversations(ids).await?;
    Ok(require_direct_conversation_batch(&data)?
        .into_iter()
        .map(|i| i.map(|i| to_app_conversation(&i)))
        .collect())
}

fn require_app_conversation(c: Option<AppConversation>, id: &str) -> ApiResult<AppConversation> {
    c.ok_or_else(|| ApiError::plain(format!("Conversation {id} was not found")))
}

pub async fn get_local_planning_conversation_ids(parent_id: &str) -> Vec<String> {
    if is_cloud() {
        return vec![];
    }
    let mut ids: Vec<String> = Vec::new();
    match batch_get_app_conversations(&[parent_id.to_string()]).await {
        Ok(parents) => {
            let child_ids = parents
                .into_iter()
                .next()
                .flatten()
                .map(|p| p.sub_conversation_ids)
                .unwrap_or_default();
            if !child_ids.is_empty() {
                if let Ok(children) = batch_get_app_conversations(&child_ids).await {
                    for child in children.into_iter().flatten() {
                        let is_planner = child
                            .tags
                            .as_ref()
                            .and_then(|t| t.get(LOCAL_PLANNER_PARENT_TAG_KEY))
                            .is_some_and(|p| p == parent_id);
                        if is_planner && !ids.contains(&child.id) {
                            ids.push(child.id);
                        }
                    }
                }
            }
        }
        Err(e) => {
            web_sys::console::warn_1(&format!("Failed to read sub-conversations of {parent_id}: {e}").into());
        }
    }
    if let Some(stored) = get_stored_conversation_metadata(parent_id).and_then(|m| m.local_planning_conversation_id) {
        if !ids.contains(&stored) {
            ids.push(stored);
        }
    }
    ids
}

pub async fn delete_conversation(conversation_id: &str) -> ApiResult<()> {
    if is_cloud() {
        cloud::conversations::delete_cloud_conversation(conversation_id).await?;
        remove_stored_conversation_metadata(conversation_id);
        return Ok(());
    }
    let planning = get_local_planning_conversation_ids(conversation_id).await;
    let client = local_client()?;
    let deletions = planning.iter().map(|pid| {
        let client = &client;
        async move {
            if let Err(e) = client.delete_conversation(pid).await {
                web_sys::console::warn_1(&format!("Failed to delete planning conversation {pid}: {e}").into());
            }
            remove_stored_conversation_metadata(pid);
        }
    });
    futures::future::join_all(deletions).await;
    client.delete_conversation(conversation_id).await?;
    remove_stored_conversation_metadata(conversation_id);
    Ok(())
}

pub async fn update_conversation_title(conversation_id: &str, title: &str) -> ApiResult<AppConversation> {
    if is_cloud() {
        return cloud::conversations::update_cloud_conversation_title(conversation_id, title).await;
    }
    local_client()?
        .update_conversation(conversation_id, json!({ "title": title }))
        .await?;
    let found = batch_get_app_conversations(&[conversation_id.to_string()]).await?;
    require_app_conversation(found.into_iter().next().flatten(), conversation_id)
}

pub async fn update_conversation_tags(conversation_id: &str, tags: &Tags) -> ApiResult<AppConversation> {
    local_client()?
        .update_conversation(conversation_id, json!({ "tags": tags }))
        .await?;
    let found = batch_get_app_conversations(&[conversation_id.to_string()]).await?;
    require_app_conversation(found.into_iter().next().flatten(), conversation_id)
}

pub async fn pause_conversation(conversation_id: &str) -> ApiResult<Value> {
    local_client()?.pause_conversation(conversation_id).await
}

/// `AgentServerConversationService.downloadConversation`.
pub async fn download_conversation(conversation_id: &str) -> ApiResult<send_wrapper::SendWrapper<web_sys::Blob>> {
    if is_cloud() {
        let backend = get_active_backend().backend;
        let client = cloud::client::create_cloud_client(Some(&backend))?;
        let _ = client;
        return Err(ApiError::plain("Cloud conversation download is not available"));
    }
    let server = crate::api::clients::agent_server::AgentServer::new(&get_agent_server_client_options(ClientOverrides::default())?);
    server.download_trajectory(conversation_id).await
}

/// `ConversationService.getVSCodeUrl(conversationId)` (list-card path).
pub async fn get_vscode_url_for(conversation_id: &str) -> ApiResult<Option<String>> {
    let options = get_agent_server_client_options(ClientOverrides {
        conversation_id: Some(conversation_id.to_string()),
        ..Default::default()
    })?;
    let server = crate::api::clients::agent_server::AgentServer::new(&options);
    let origin = web_sys::window().and_then(|w| w.location().origin().ok());
    server
        .get_vscode_url(origin.as_deref(), Some(&crate::api::agent_server_config::get_agent_server_working_dir()))
        .await
}

/// Local-backend conversation creation used by the home launcher. The full
/// React service also forwards plugins/tools/agent profiles; this port sends
/// the persisted settings (with encrypted secrets when available) so the
/// normal launch path keeps working end-to-end.
pub async fn create_local_conversation(
    query: Option<String>,
    working_dir: Option<String>,
) -> ApiResult<String> {
    if is_cloud() {
        return Err(ApiError::plain(
            "Cloud conversation creation is not available yet",
        ));
    }
    let options = get_agent_server_client_options(ClientOverrides::default())?;
    let server = crate::api::clients::agent_server::AgentServer::new(&options);
    let encrypted = server.get_settings(Some("encrypted")).await.ok();
    let (mut agent_settings, conversation_settings, secrets_encrypted) = match encrypted {
        Some(value) => (
            value["agent_settings"].clone(),
            value["conversation_settings"].clone(),
            true,
        ),
        None => {
            let value = server.get_settings(None).await?;
            (
                value["agent_settings"].clone(),
                value["conversation_settings"].clone(),
                false,
            )
        }
    };
    if !agent_settings["llm"].is_object() {
        agent_settings["llm"] = json!({});
    }
    if agent_settings["llm"]["stream"].as_bool().is_none() {
        agent_settings["llm"]["stream"] = json!(true);
    }

    let conv = conversation_settings.as_object().cloned().unwrap_or_default();
    let confirmation_mode = conv
        .get("confirmation_mode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let security_analyzer = conv
        .get("security_analyzer")
        .and_then(Value::as_str)
        .unwrap_or("llm");
    let confirmation_policy = if !confirmation_mode {
        json!({ "kind": "NeverConfirm" })
    } else if security_analyzer == "llm" {
        json!({ "kind": "ConfirmRisky", "threshold": "HIGH", "confirm_unknown": true })
    } else {
        json!({ "kind": "AlwaysConfirm" })
    };
    let max_iterations = conv
        .get("max_iterations")
        .and_then(Value::as_i64)
        .unwrap_or(500);
    let selected_workspace = working_dir
        .clone()
        .filter(|path| !path.trim().is_empty())
        .unwrap_or_else(crate::api::agent_server_config::get_agent_server_working_dir);

    let mut payload = json!({
        "agent_settings": agent_settings,
        "workspace": { "kind": "LocalWorkspace", "working_dir": selected_workspace },
        "confirmation_policy": confirmation_policy,
        "max_iterations": max_iterations,
        "stuck_detection": true,
        "autotitle": true,
        "worktree": false,
        "tags": { "clientsource": "agentcanvas" },
    });
    if secrets_encrypted {
        payload["secrets_encrypted"] = json!(true);
    }
    if let Some(query) = query.filter(|q| !q.trim().is_empty()) {
        payload["initial_message"] = json!({
            "role": "user",
            "content": [{ "type": "text", "text": query }],
            "run": true,
        });
    }

    let data = local_client()?.create_conversation(payload).await?;
    let conversation_id = data["id"]
        .as_str()
        .or_else(|| data["conversation_id"].as_str())
        .ok_or_else(|| ApiError::plain("Conversation creation returned no id"))?
        .to_string();

    if working_dir.is_some() {
        set_stored_conversation_metadata(
            &conversation_id,
            &ConversationMetadata {
                selected_workspace: working_dir,
                workspace_mode: Some("local_repo".into()),
                ..Default::default()
            },
        );
    }
    Ok(conversation_id)
}
