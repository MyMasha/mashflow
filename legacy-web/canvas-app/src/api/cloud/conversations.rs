//! Port of `src/api/cloud/conversation-service.api.ts`.

use serde_json::{json, Value};

use super::client::{append_params, call_cloud_proxy, CloudRequest};
use crate::api::backend_registry::active_store::{get_active_backend, get_registered_backends};
use crate::api::backend_registry::types::Backend;
use crate::api::client_source::agent_canvas_client_headers;
use crate::api::conversation::metadata_store::get_stored_conversation_metadata;
use crate::api::conversation::types::{AppConversation, AppConversationPage, AppConversationStartTask};
use crate::api::error::{ApiError, ApiResult};

/// Fill repo/branch/provider/workspace from local metadata when the server
/// hasn't hydrated them yet; server values win.
fn overlay_stored_repo_selection(mut c: AppConversation) -> AppConversation {
    if c.id.is_empty() {
        return c;
    }
    if let Some(stored) = get_stored_conversation_metadata(&c.id) {
        c.selected_repository = c.selected_repository.or(stored.selected_repository);
        c.selected_branch = c.selected_branch.or(stored.selected_branch);
        c.git_provider = c.git_provider.or(stored.git_provider);
        c.selected_workspace = c.selected_workspace.or(stored.selected_workspace);
    }
    c
}

fn active_cloud_backend() -> ApiResult<Backend> {
    let active = get_active_backend().backend;
    if !active.is_cloud() {
        return Err(ApiError::plain("Cloud conversations call requires a cloud backend."));
    }
    Ok(active)
}

pub fn pick_cloud_backend_for_launch() -> Option<Backend> {
    let active = get_active_backend().backend;
    if active.is_cloud() {
        return Some(active);
    }
    get_registered_backends()
        .into_iter()
        .find(|b| b.is_cloud() && !b.api_key.is_empty())
}

fn get(path: String) -> CloudRequest {
    CloudRequest { method: "GET", path, ..Default::default() }
}

fn parse_conversation(v: Value) -> Option<AppConversation> {
    if v.is_null() {
        return None;
    }
    serde_json::from_value(v).ok()
}

pub async fn search_cloud_conversations(limit: u32, page_id: Option<String>) -> ApiResult<AppConversationPage> {
    let backend = active_cloud_backend()?;
    let mut q = vec![("limit".to_string(), limit.to_string())];
    if let Some(p) = page_id {
        q.push(("page_id".into(), p));
    }
    q.push(("sort_order".into(), "UPDATED_AT_DESC".into()));
    let data = call_cloud_proxy(&backend, get(append_params("/api/v1/app-conversations/search", &q))).await?;
    Ok(AppConversationPage {
        items: data["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| parse_conversation(i.clone()))
            .map(overlay_stored_repo_selection)
            .collect(),
        next_page_id: data["next_page_id"].as_str().map(str::to_string),
    })
}

pub async fn batch_get_cloud_conversations(ids: &[String]) -> ApiResult<Vec<Option<AppConversation>>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let backend = active_cloud_backend()?;
    let q: Vec<(String, String)> = ids.iter().map(|i| ("ids".to_string(), i.clone())).collect();
    let data = call_cloud_proxy(&backend, get(append_params("/api/v1/app-conversations", &q))).await?;
    Ok(data
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| parse_conversation(i.clone()).map(overlay_stored_repo_selection))
        .collect())
}

pub async fn create_cloud_app_conversation(request: Value, backend_override: Option<Backend>) -> ApiResult<AppConversationStartTask> {
    let backend = match backend_override {
        Some(b) => b,
        None => active_cloud_backend()?,
    };
    let data = call_cloud_proxy(
        &backend,
        CloudRequest {
            method: "POST",
            path: "/api/v1/app-conversations".into(),
            body: Some(request),
            headers: agent_canvas_client_headers(),
            ..Default::default()
        },
    )
    .await?;
    serde_json::from_value(data).map_err(|e| ApiError::plain(e.to_string()))
}

pub async fn delete_cloud_conversation(conversation_id: &str) -> ApiResult<()> {
    let backend = active_cloud_backend()?;
    call_cloud_proxy(
        &backend,
        CloudRequest {
            method: "DELETE",
            path: format!("/api/v1/app-conversations/{conversation_id}"),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

async fn patch_conversation(conversation_id: &str, body: Value) -> ApiResult<AppConversation> {
    let backend = active_cloud_backend()?;
    let data = call_cloud_proxy(
        &backend,
        CloudRequest {
            method: "PATCH",
            path: format!("/api/v1/app-conversations/{conversation_id}"),
            body: Some(body),
            ..Default::default()
        },
    )
    .await?;
    serde_json::from_value(data).map_err(|e| ApiError::plain(e.to_string()))
}

pub async fn update_cloud_conversation_public_flag(conversation_id: &str, is_public: bool) -> ApiResult<AppConversation> {
    patch_conversation(conversation_id, json!({ "public": is_public })).await
}

pub async fn update_cloud_conversation_title(conversation_id: &str, title: &str) -> ApiResult<AppConversation> {
    patch_conversation(conversation_id, json!({ "title": title })).await
}

async fn post_sandbox(path: String) -> ApiResult<()> {
    let backend = active_cloud_backend()?;
    call_cloud_proxy(&backend, CloudRequest { method: "POST", path, ..Default::default() }).await?;
    Ok(())
}

pub async fn pause_cloud_sandbox(sandbox_id: &str) -> ApiResult<()> {
    post_sandbox(format!("/api/v1/sandboxes/{sandbox_id}/pause")).await
}

pub async fn resume_cloud_sandbox(sandbox_id: &str) -> ApiResult<()> {
    post_sandbox(format!("/api/v1/sandboxes/{sandbox_id}/resume")).await
}

pub async fn read_cloud_conversation_file(conversation_id: &str, file_path: &str) -> ApiResult<String> {
    let backend = active_cloud_backend()?;
    let path = append_params(
        &format!("/api/v1/app-conversations/{conversation_id}/file"),
        &[("file_path".to_string(), file_path.to_string())],
    );
    let data = call_cloud_proxy(&backend, get(path)).await?;
    Ok(match data {
        Value::String(s) => s,
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

pub async fn list_cloud_conversation_files(conversation_id: &str, path: &str) -> ApiResult<Vec<String>> {
    let backend = active_cloud_backend()?;
    let p = append_params(
        &format!("/api/v1/app-conversations/{conversation_id}/files"),
        &[("path".to_string(), path.to_string())],
    );
    let data = call_cloud_proxy(&backend, get(p)).await?;
    Ok(data
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default())
}

pub async fn get_cloud_app_conversation_start_task(task_id: &str, backend_override: Option<Backend>) -> ApiResult<Option<AppConversationStartTask>> {
    let backend = match backend_override {
        Some(b) => b,
        None => active_cloud_backend()?,
    };
    let path = append_params("/api/v1/app-conversations/start-tasks", &[("ids".to_string(), task_id.to_string())]);
    let data = call_cloud_proxy(&backend, get(path)).await?;
    Ok(data
        .get(0)
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value(v.clone()).ok()))
}
