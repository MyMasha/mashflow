//! Conversation list / workspace hooks: ports of `use-is-authed.ts`,
//! `use-paginated-conversations.ts`, `use-start-tasks.ts`,
//! `use-local-workspaces.ts`, `use-resolved-workspaces.ts`,
//! `use-search-subdirs.ts`, the delete / stop / rename / tag mutations,
//! `use-local-workspaces-mutations.ts` and `use-is-creating-conversation.ts`.

use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::backend_registry::active_store::{is_no_backend, use_active_backend};
use crate::api::client_options::{get_agent_server_client_options, ClientOverrides};
use crate::api::clients::agent_server::{is_agent_server_version_error, AgentServer};
use crate::api::conversation::service;
use crate::api::conversation::types::{AppConversation, AppConversationPage, AppConversationStartTask, Tags};
use crate::api::error::{ApiError, ApiResult};
use crate::components::toast;
use crate::context::navigation::{use_navigate_fn, use_navigation};
use crate::i18n::t_untracked;
use crate::manifests::automation_interface::is_automations_route;
use crate::query::*;

/// `useIsAuthed()`.
pub fn use_is_authed() -> Query<bool> {
    use_query(
        QueryOptions::new(json!(["user", "authenticated"]), |_| async { Ok(true) })
            .stale_time(5.0 * 60.0 * 1000.0)
            .gc_time(15.0 * 60.0 * 1000.0)
            .retry(Retry::Never)
            .disable_toast(),
    )
}

/// `usePaginatedConversations(limit)`.
pub fn use_paginated_conversations(limit: u32) -> InfiniteQuery<AppConversationPage> {
    let authed = use_is_authed();
    let nav = use_navigation();
    let key = Signal::derive(move || {
        let active = use_active_backend();
        json!(["user", "conversations", "paginated", limit, active.backend.id, active.org_id])
    });
    let enabled = Signal::derive(move || {
        let active = use_active_backend();
        let has_backend = !is_no_backend(&active.backend);
        let has_scope = !active.backend.is_cloud() || active.org_id.is_some();
        authed.data() == Some(true) && has_backend && has_scope
    });
    let interval = Signal::derive(move || (!is_automations_route(&nav.current_path.get())).then_some(30_000.0));
    let backend_id = untrack(|| use_active_backend().backend.id);
    use_infinite_query(
        InfiniteQueryOptions::new(
            key,
            Value::Null,
            move |_key, page: Value| async move {
                service::search_conversations(limit, page.as_str().map(str::to_string)).await
            },
            |last: &AppConversationPage, _| last.next_page_id.clone().map(Value::String),
        )
        .enabled(enabled)
        .refetch_interval(interval)
        .meta(Meta {
            disable_toast: false,
            backend_id: Some(backend_id),
        }),
    )
}

/// `useStartTasks()` — local agent-server never has pending start tasks.
pub fn use_start_tasks() -> Query<Vec<AppConversationStartTask>> {
    use_query(QueryOptions::new(json!(["start-tasks", "search", 10]), |_| async { Ok(Vec::new()) }))
}

// ── workspaces ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalWorkspace {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(rename = "parentPath", default, skip_serializing_if = "Option::is_none")]
    pub parent_path: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalWorkspaceParent {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspacesList {
    pub workspaces: Vec<LocalWorkspace>,
    pub workspace_parents: Vec<LocalWorkspaceParent>,
}

fn server() -> ApiResult<AgentServer> {
    Ok(AgentServer::new(&get_agent_server_client_options(ClientOverrides::default())?))
}

fn parse_workspaces(v: &Value) -> WorkspacesList {
    WorkspacesList {
        workspaces: serde_json::from_value(v["workspaces"].clone()).unwrap_or_default(),
        workspace_parents: serde_json::from_value(v["workspaceParents"].clone()).unwrap_or_default(),
    }
}

pub async fn list_workspaces() -> ApiResult<WorkspacesList> {
    Ok(parse_workspaces(&server()?.list_workspaces().await?))
}

/// `useLocalWorkspaces()`.
pub fn use_local_workspaces(enabled: Signal<bool>) -> Query<WorkspacesList> {
    use_query(
        QueryOptions::new(json!(["local-workspaces"]), |_| list_workspaces())
            .enabled(enabled)
            .retry_fn(|count, e| !is_agent_server_version_error(e) && count < 3)
            .disable_toast()
            .stale_time(60_000.0),
    )
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SubdirEntry {
    pub name: String,
    pub path: String,
}

/// `searchAllSubdirectories(path)`.
pub async fn search_all_subdirectories(path: &str) -> ApiResult<Vec<SubdirEntry>> {
    let server = server()?;
    let mut items = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut page_id: Option<String> = None;
    loop {
        let page = server.search_subdirectories(path, page_id.as_deref(), None, false).await?;
        let page_items: Vec<SubdirEntry> = serde_json::from_value(page["items"].clone()).unwrap_or_default();
        items.extend(page_items);
        page_id = page["next_page_id"].as_str().map(str::to_string);
        match &page_id {
            None => return Ok(items),
            Some(p) if seen.contains(p) => return Err(ApiError::plain("File search returned a repeated page id")),
            Some(p) => seen.push(p.clone()),
        }
    }
}

/// Dev-only implicit `/projects` parent (the original gates it on `import.meta.env.DEV`).
fn include_implicit_parents() -> bool {
    crate::utils::window_global::is_true("__AGENT_CANVAS_DEV__")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedWorkspaces {
    pub workspaces: Vec<LocalWorkspace>,
    pub parents: Vec<LocalWorkspaceParent>,
    pub is_loading: bool,
    pub is_error: bool,
    pub error: Option<ApiError>,
}

/// `useResolvedWorkspaces()` — merged stored workspaces + parent children.
pub fn use_resolved_workspaces() -> Signal<ResolvedWorkspaces> {
    let list = use_local_workspaces(Signal::stored(true));
    let parents = Memo::new(move |_| {
        let unsupported = list.error().as_ref().is_some_and(is_agent_server_version_error);
        let mut stored = list.data().map(|d| d.workspace_parents).unwrap_or_default();
        if include_implicit_parents() && !unsupported && !stored.iter().any(|p| p.path == "/projects") {
            stored.push(LocalWorkspaceParent { id: "implicit:/projects".into(), name: "/projects".into(), path: "/projects".into() });
        }
        (stored, unsupported)
    });
    let children = use_query(
        QueryOptions::new(
            Signal::derive(move || {
                let (p, unsupported) = parents.get();
                let paths: Vec<String> = if unsupported { vec![] } else { p.into_iter().map(|p| p.path).collect() };
                json!(["file", "search_subdirs", "resolved", paths])
            }),
            |key: Value| async move {
                let paths: Vec<String> = serde_json::from_value(key[3].clone()).unwrap_or_default();
                let mut out = Vec::new();
                for path in paths {
                    out.push((path.clone(), search_all_subdirectories(&path).await.unwrap_or_default()));
                }
                Ok::<_, ApiError>(out)
            },
        )
        .retry(Retry::Never)
        .disable_toast(),
    );
    Signal::derive(move || {
        let (parent_list, _) = parents.get();
        let stored = list.data().map(|d| d.workspaces).unwrap_or_default();
        let mut merged: indexmap::IndexMap<String, LocalWorkspace> = indexmap::IndexMap::new();
        for (parent_path, entries) in children.data().unwrap_or_default() {
            for e in entries {
                merged.entry(e.path.clone()).or_insert(LocalWorkspace {
                    id: e.path.clone(),
                    name: e.name,
                    path: e.path,
                    parent_path: Some(parent_path.clone()),
                });
            }
        }
        for w in stored {
            merged.insert(w.path.clone(), w);
        }
        ResolvedWorkspaces {
            workspaces: merged.into_values().collect(),
            parents: parent_list,
            is_loading: list.is_loading() || children.is_loading(),
            is_error: list.is_error() || children.is_error(),
            error: list.error(),
        }
    })
}

fn invalidate_workspaces() {
    invalidate_queries(&json!(["local-workspaces"]));
}

pub fn use_add_workspaces() -> Mutation<Vec<LocalWorkspace>, ()> {
    use_mutation(
        MutationOptions::new(|items: Vec<LocalWorkspace>| async move {
            server()?.add_workspaces(serde_json::to_value(items).unwrap()).await?;
            Ok(())
        })
        .on_success(|_, _| invalidate_workspaces()),
    )
}

pub fn use_remove_workspace() -> Mutation<String, ()> {
    use_mutation(
        MutationOptions::new(|path: String| async move {
            server()?.delete_workspace(&path).await?;
            Ok(())
        })
        .on_success(|_, _| invalidate_workspaces()),
    )
}

pub fn use_add_workspace_parents() -> Mutation<Vec<LocalWorkspaceParent>, ()> {
    use_mutation(
        MutationOptions::new(|items: Vec<LocalWorkspaceParent>| async move {
            server()?.add_workspace_parents(serde_json::to_value(items).unwrap()).await?;
            Ok(())
        })
        .on_success(|_, _| invalidate_workspaces()),
    )
}

pub fn use_remove_workspace_parent() -> Mutation<String, ()> {
    use_mutation(
        MutationOptions::new(|path: String| async move {
            server()?.delete_workspace_parent(&path).await?;
            Ok(())
        })
        .on_success(|_, _| invalidate_workspaces()),
    )
}

// ── conversation mutations ──────────────────────────────────────────────────

/// `clearConversationLocalStorage`.
pub fn clear_conversation_local_storage(conversation_id: &str) {
    crate::utils::storage::local_remove(&format!("conversation-state-{conversation_id}"));
    if let Some(w) = web_sys::window() {
        let init = web_sys::CustomEventInit::new();
        init.set_detail(&serde_wasm_detail(conversation_id));
        if let Ok(ev) = web_sys::CustomEvent::new_with_event_init_dict("conversation-state-updated", &init) {
            let _ = w.dispatch_event(&ev);
        }
    }
}

fn serde_wasm_detail(conversation_id: &str) -> wasm_bindgen::JsValue {
    let o = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&o, &"conversationId".into(), &conversation_id.into());
    o.into()
}

pub fn use_delete_conversation() -> Mutation<String, ()> {
    use_mutation(
        MutationOptions::new(|conversation_id: String| async move { service::delete_conversation(&conversation_id).await })
            .on_success(|_, id| clear_conversation_local_storage(id))
            .on_settled(|_, _, _| {
                invalidate_queries(&json!(["user", "conversations"]));
                invalidate_queries(&json!(["start-tasks"]));
            }),
    )
}

/// `patchConversationInCache`.
pub fn patch_conversation_in_cache(conversation_id: &str, patch: impl Fn(&mut AppConversation) + Clone + 'static) {
    let id = conversation_id.to_string();
    let p1 = patch.clone();
    set_queries_data::<Option<AppConversation>>(&json!(["user", "conversation", conversation_id]), move |old| {
        old.map(|o| {
            o.map(|mut c| {
                p1(&mut c);
                c
            })
        })
    });
    set_queries_data::<Page<AppConversationPage>>(&json!(["user", "conversations"]), move |old| {
        old.map(|mut data| {
            for page in data.pages.iter_mut() {
                for c in page.items.iter_mut() {
                    if c.id == id {
                        patch(c);
                    }
                }
            }
            data
        })
    });
}

/// `pauseConversation` from conversation-mutation-utils.
pub async fn pause_conversation(conversation_id: &str) -> ApiResult<Value> {
    let found = service::batch_get_app_conversations(&[conversation_id.to_string()]).await?;
    let c = found
        .into_iter()
        .next()
        .flatten()
        .ok_or_else(|| ApiError::plain(format!("V1 conversation not found: {conversation_id}")))?;
    if use_active_backend_untracked_is_cloud() {
        let sandbox = c.sandbox_id.ok_or_else(|| {
            ApiError::plain(format!("Cannot stop runtime: cloud conversation {conversation_id} has no sandbox_id."))
        })?;
        crate::api::cloud::conversations::pause_cloud_sandbox(&sandbox).await?;
        return Ok(json!({ "success": true }));
    }
    let options = get_agent_server_client_options(ClientOverrides {
        conversation_url: c.conversation_url,
        session_api_key: c.session_api_key,
        ..Default::default()
    })?;
    crate::api::clients::conversation::ConversationClient::new(&options)
        .interrupt_conversation(conversation_id)
        .await
}

fn use_active_backend_untracked_is_cloud() -> bool {
    crate::api::backend_registry::active_store::get_active_backend().backend.is_cloud()
}

/// `useUnifiedPauseConversation()`.
pub fn use_unified_pause_conversation() -> Mutation<String, Value> {
    let nav = use_navigation();
    let navigate = use_navigate_fn();
    let toast_id = StoredValue::new(None::<String>);
    use_mutation(
        MutationOptions::new(|conversation_id: String| async move { pause_conversation(&conversation_id).await })
            .key(json!(["stop-conversation"]))
            .on_mutate(move |_| {
                let id = toast::show(
                    toast::ToastType::Loading,
                    toast::ToastContent::Text(t_untracked("TOAST$STOPPING_CONVERSATION")),
                    toast::ToastOptions::default(),
                );
                toast_id.set_value(Some(id));
                cancel_queries(&json!(["user", "conversations"]));
            })
            .on_error(move |_, _| {
                if let Some(id) = toast_id.get_value() {
                    toast::dismiss(Some(&id));
                }
                toast::display_error_toast(Some(&t_untracked("TOAST$FAILED_TO_STOP_CONVERSATION")));
            })
            .on_success(move |_, conversation_id| {
                if let Some(id) = toast_id.get_value() {
                    toast::dismiss(Some(&id));
                }
                toast::show(
                    toast::ToastType::Success,
                    toast::ToastContent::Text(t_untracked("TOAST$CONVERSATION_STOPPED")),
                    toast::ToastOptions::default(),
                );
                patch_conversation_in_cache(conversation_id, |c| {
                    c.execution_status = Some("paused".into());
                    c.conversation_url = None;
                });
                if nav.conversation_id.get_untracked().as_deref() == Some(conversation_id.as_str()) {
                    navigate("/conversations", false);
                }
            }),
    )
}

#[derive(Clone)]
pub struct UpdateTitle {
    pub conversation_id: String,
    pub new_title: String,
}

pub fn use_update_conversation() -> Mutation<UpdateTitle, AppConversation> {
    use_mutation(
        MutationOptions::new(|v: UpdateTitle| async move { service::update_conversation_title(&v.conversation_id, &v.new_title).await })
            .on_mutate(|v| {
                cancel_queries(&json!(["user", "conversations"]));
                let title = v.new_title.clone();
                set_query_data::<Option<AppConversation>>(&json!(["user", "conversation", v.conversation_id]), move |old| {
                    old.map(|o| {
                        o.map(|mut c| {
                            c.title = Some(title.clone());
                            c
                        })
                    })
                });
            })
            .on_settled(|_, _, v| {
                invalidate_queries(&json!(["user", "conversations"]));
                invalidate_queries(&json!(["user", "conversation", v.conversation_id]));
            }),
    )
}

#[derive(Clone)]
pub struct UpdateTags {
    pub conversation_id: String,
    pub tags: Tags,
}

pub fn use_update_conversation_tags() -> Mutation<UpdateTags, AppConversation> {
    use_mutation(
        MutationOptions::new(|v: UpdateTags| async move { service::update_conversation_tags(&v.conversation_id, &v.tags).await })
            .on_mutate(|v| {
                let prefix = json!(["user", "conversation", v.conversation_id]);
                cancel_queries(&prefix);
                cancel_queries(&json!(["user", "conversations"]));
                let tags = v.tags.clone();
                set_queries_data::<Option<AppConversation>>(&prefix, move |old| {
                    old.map(|o| {
                        o.map(|mut c| {
                            c.tags = Some(tags.clone());
                            c
                        })
                    })
                });
            })
            .on_settled(|_, _, v| {
                invalidate_queries(&json!(["user", "conversations"]));
                invalidate_queries(&json!(["user", "conversation", v.conversation_id]));
            }),
    )
}

/// `useIsCreatingConversation()`.
pub fn use_is_creating_conversation() -> Signal<bool> {
    Signal::derive(move || use_is_mutating(Some(json!(["create-conversation"]))) > 0)
}
