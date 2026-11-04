//! Port of `src/mocks/conversation-handlers.ts` (plus the cloud-proxy envelope).

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Value};

use super::{
    delay_ms, empty, iso_offset_ms, json, load_fixture, match_path, now_iso, now_ms, ok,
    realistic_delay, text, MockRequest, MockState,
};

const PAGINATION_LOCAL_CONVERSATION_ID: &str = "pagination-local";
const PAGINATION_CLOUD_CONVERSATION_ID: &str = "pagination-cloud";
const PAGINATION_EVENT_COUNT: usize = 100;
const PAGINATION_PAGE_DELAY_MS: u64 = 500;
/// Date.UTC(2026, 4, 13, 0, 0, 0)
const PAGINATION_BASE_TIME_MS: i64 = 1_778_630_400_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

pub struct ConversationsState {
    /// Insertion-ordered conversations (Map semantics).
    conversations: Vec<Value>,
    local_pagination: Vec<Value>,
    cloud_pagination: Vec<Value>,
    table_demo_id: String,
    table_demo_events: Vec<Value>,
    canvas_demo_id: String,
    canvas_demo_events: Vec<Value>,
    canvas_demo_file_path: String,
    canvas_demo_markdown: String,
    cloud_pagination_conversation: Value,
}

fn pagination_events(prefix: &str) -> Vec<Value> {
    (1..=PAGINATION_EVENT_COUNT)
        .map(|index| {
            json!({
                "id": format!("{}-{index}", prefix.to_lowercase().replace(' ', "-")),
                "timestamp": iso_offset_ms(PAGINATION_BASE_TIME_MS, index as i64 * 60_000),
                "source": "agent",
                "llm_message": {
                    "role": "assistant",
                    "content": [{ "type": "text", "text": format!("{prefix} {index}") }],
                },
                "activated_skills": [],
                "extended_content": [],
            })
        })
        .collect()
}

impl ConversationsState {
    pub fn new() -> Self {
        let now = now_ms();
        let at = |offset: i64| iso_offset_ms(now, -offset);
        let table = load_fixture("table-demo");
        let canvas = load_fixture("canvas-demo");
        let table_id = table["id"].as_str().unwrap().to_string();
        let canvas_id = canvas["id"].as_str().unwrap().to_string();
        let conversations = vec![
            json!({
                "id": "1", "title": "My New Project",
                "created_at": at(0), "updated_at": at(0),
                "execution_status": "waiting_for_confirmation",
                "tags": { "project": "vault", "work": "" },
            }),
            json!({
                "id": "2", "title": "Repo Testing",
                "created_at": at(2 * DAY_MS), "updated_at": at(2 * DAY_MS),
                "execution_status": "idle",
                "selected_repository": "octocat/hello-world", "git_provider": "github",
            }),
            json!({
                "id": "3", "title": "Another Project",
                "created_at": at(5 * DAY_MS), "updated_at": at(5 * DAY_MS),
                "execution_status": "idle",
                "selected_repository": "octocat/earth", "selected_branch": "main",
            }),
            json!({
                "id": "4", "title": "Archived Project",
                "created_at": at(10 * DAY_MS), "updated_at": at(10 * DAY_MS),
                "execution_status": "idle", "sandbox_status": "MISSING",
            }),
            json!({
                "id": "5", "title": "Errored Project",
                "created_at": at(7 * DAY_MS), "updated_at": at(7 * DAY_MS),
                "execution_status": "idle", "sandbox_status": "ERROR",
            }),
            json!({
                "id": PAGINATION_LOCAL_CONVERSATION_ID, "title": "Local pagination fixture",
                "created_at": at(6 * DAY_MS), "updated_at": at(6 * DAY_MS),
                "execution_status": "idle", "workspace": { "working_dir": "/workspace/project" },
            }),
            json!({
                "id": table_id, "title": "Wide table demo",
                "created_at": at(DAY_MS), "updated_at": at(DAY_MS),
                "execution_status": "idle", "workspace": { "working_dir": "/workspace/project" },
            }),
            json!({
                "id": canvas_id, "title": "Generated canvas demo",
                "created_at": at(12 * 60 * 60 * 1000), "updated_at": at(12 * 60 * 60 * 1000),
                "execution_status": "idle", "workspace": { "working_dir": "/workspace/project" },
            }),
        ];
        let cloud_created = at(6 * DAY_MS);
        Self {
            conversations,
            local_pagination: pagination_events("Local pagination message"),
            cloud_pagination: pagination_events("Cloud pagination message"),
            table_demo_id: table_id,
            table_demo_events: table["events"].as_array().cloned().unwrap_or_default(),
            canvas_demo_id: canvas_id,
            canvas_demo_events: canvas["events"].as_array().cloned().unwrap_or_default(),
            canvas_demo_file_path: canvas["file_path"].as_str().unwrap_or("").to_string(),
            canvas_demo_markdown: canvas["markdown"].as_str().unwrap_or("").to_string(),
            cloud_pagination_conversation: json!({
                "id": PAGINATION_CLOUD_CONVERSATION_ID,
                "created_by_user_id": null,
                "selected_repository": null,
                "selected_branch": null,
                "git_provider": null,
                "title": "Cloud pagination fixture",
                "trigger": null,
                "pr_number": [],
                "llm_model": "openhands/claude-haiku-4-5-20251001",
                "metrics": null,
                "created_at": cloud_created,
                "updated_at": cloud_created,
                "execution_status": "idle",
                "conversation_url": null,
                "session_api_key": null,
                "sandbox_id": null,
                "workspace": { "working_dir": "/workspace/project" },
                "public": false,
                "sub_conversation_ids": [],
            }),
        }
    }

    fn get(&self, id: &str) -> Option<&Value> {
        self.conversations.iter().find(|c| c["id"] == json!(id))
    }

    fn static_events(&self, id: &str) -> Option<&Vec<Value>> {
        if id == self.table_demo_id {
            Some(&self.table_demo_events)
        } else if id == self.canvas_demo_id {
            Some(&self.canvas_demo_events)
        } else {
            None
        }
    }

    fn pagination(&self, id: &str) -> Option<&Vec<Value>> {
        match id {
            PAGINATION_LOCAL_CONVERSATION_ID => Some(&self.local_pagination),
            PAGINATION_CLOUD_CONVERSATION_ID => Some(&self.cloud_pagination),
            _ => None,
        }
    }
}

fn or_null(v: &Value, key: &str) -> Value {
    v.get(key).cloned().unwrap_or(Value::Null)
}

fn conversation_response(c: &Value) -> Value {
    json!({
        "id": c["id"],
        "title": or_null(c, "title"),
        "created_at": c["created_at"],
        "updated_at": c["updated_at"],
        "execution_status": c.get("execution_status").cloned().unwrap_or(json!("idle")),
        "sandbox_status": or_null(c, "sandbox_status"),
        "metrics": or_null(c, "metrics"),
        "agent": or_null(c, "agent"),
        "workspace": or_null(c, "workspace"),
        "tags": or_null(c, "tags"),
    })
}

/// `searchPaginationEvents` over (url-style) query pairs.
fn search_events(events: &[Value], query: &[(String, String)]) -> Value {
    let get = |k: &str| query.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
    let limit: usize = get("limit").and_then(|v| v.parse().ok()).unwrap_or(100);
    let ts_lt = get("timestamp__lt");
    let desc = get("sort_order") == Some("TIMESTAMP_DESC");
    let mut filtered: Vec<Value> = events
        .iter()
        .filter(|e| match ts_lt {
            Some(lt) if !lt.is_empty() => e["timestamp"].as_str().unwrap_or("") < lt,
            _ => true,
        })
        .cloned()
        .collect();
    filtered.sort_by(|a, b| {
        let (a, b) = (a["timestamp"].as_str().unwrap_or(""), b["timestamp"].as_str().unwrap_or(""));
        if desc { b.cmp(a) } else { a.cmp(b) }
    });
    let next = if filtered.len() > limit { json!("next-page") } else { Value::Null };
    filtered.truncate(limit);
    json!({ "items": filtered, "next_page_id": next })
}

fn query_pairs(url: &url::Url) -> Vec<(String, String)> {
    url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect()
}

pub async fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;

    if m == Method::GET {
        if match_path("/api/conversations/search", p).is_some() {
            let limit: usize = req.param("limit").and_then(|v| v.parse().ok()).unwrap_or(20);
            let s = state.conversations.lock().unwrap();
            let mut items: Vec<Value> = s.conversations.clone();
            items.sort_by(|a, b| b["updated_at"].as_str().cmp(&a["updated_at"].as_str()));
            items.truncate(limit);
            let items: Vec<Value> = items.iter().map(conversation_response).collect();
            return Some(ok(json!({ "items": items, "next_page_id": null })));
        }
        if match_path("/api/conversations", p).is_some() {
            let mut ids = req.params_all("ids[]");
            if ids.is_empty() {
                ids = req.params_all("ids");
            }
            let s = state.conversations.lock().unwrap();
            let list: Vec<Value> = if ids.is_empty() {
                s.conversations.iter().map(conversation_response).collect()
            } else {
                ids.iter()
                    .map(|id| s.get(id).map(conversation_response).unwrap_or(Value::Null))
                    .collect()
            };
            return Some(ok(json!(list)));
        }
        if let Some(params) = match_path("/api/conversations/:conversationId", p) {
            let s = state.conversations.lock().unwrap();
            return Some(match s.get(&params["conversationId"]) {
                Some(c) => ok(conversation_response(c)),
                None => json(404, Value::Null),
            });
        }
    }
    if m == Method::POST && match_path("/api/conversations", p).is_some() {
        realistic_delay().await;
        let id = format!("{}", rand::random::<u32>() % 100_000);
        let conversation = json!({
            "id": id,
            "title": "New Conversation",
            "created_at": now_iso(),
            "updated_at": now_iso(),
            "execution_status": "idle",
        });
        let mut s = state.conversations.lock().unwrap();
        s.conversations.retain(|c| c["id"] != json!(id));
        s.conversations.push(conversation.clone());
        return Some(json(201, conversation_response(&conversation)));
    }
    if m == Method::PATCH {
        if let Some(params) = match_path("/api/conversations/:conversationId", p) {
            let mut s = state.conversations.lock().unwrap();
            let id = params["conversationId"].clone();
            if let Some(c) = s.conversations.iter_mut().find(|c| c["id"] == json!(id)) {
                let body = req.json().unwrap_or(Value::Null);
                let title = body["title"].as_str().filter(|t| !t.is_empty()).map(str::to_string);
                let tags = body.get("tags").filter(|t| t.is_object()).cloned();
                if title.is_some() || tags.is_some() {
                    if let Some(t) = title {
                        c["title"] = json!(t);
                    }
                    if let Some(t) = tags {
                        c["tags"] = t;
                    }
                    c["updated_at"] = json!(now_iso());
                    return Some(json(200, Value::Null));
                }
            }
            return Some(json(404, Value::Null));
        }
    }
    if m == Method::DELETE {
        if let Some(params) = match_path("/api/conversations/:conversationId", p) {
            let mut s = state.conversations.lock().unwrap();
            let before = s.conversations.len();
            s.conversations.retain(|c| c["id"] != json!(params["conversationId"]));
            return Some(json(if s.conversations.len() != before { 200 } else { 404 }, Value::Null));
        }
    }
    if m == Method::GET {
        if match_path("/api/conversations/:conversationId/events/count", p).is_some() {
            return Some(ok(json!(0)));
        }
        if let Some(params) = match_path("/api/conversations/:conversationId/events/search", p) {
            let id = params["conversationId"].clone();
            let (pagination, statics) = {
                let s = state.conversations.lock().unwrap();
                (s.pagination(&id).cloned(), s.static_events(&id).cloned())
            };
            if let Some(events) = pagination {
                if req.has_param("timestamp__lt") {
                    delay_ms(PAGINATION_PAGE_DELAY_MS).await;
                }
                return Some(ok(search_events(&events, &req.query)));
            }
            if let Some(events) = statics {
                return Some(ok(search_events(&events, &req.query)));
            }
            return Some(ok(json!({ "items": [], "next_page_id": null })));
        }
    }
    if m == Method::POST && match_path("/api/conversations/:conversationId/events", p).is_some() {
        return Some(ok(json!({ "ok": true })));
    }
    if m == Method::GET {
        if let Some(params) = match_path("/api/conversations/:conversationId/workspace/*", p) {
            let s = state.conversations.lock().unwrap();
            if params["conversationId"] == s.canvas_demo_id
                && p.ends_with(&format!("/{}", s.canvas_demo_file_path))
            {
                return Some(text(200, "text/markdown; charset=utf-8", s.canvas_demo_markdown.clone()));
            }
            // passthrough(): fall through to the unhandled (502) path.
            return None;
        }
    }
    if m == Method::POST {
        for action in ["pause", "interrupt", "run"] {
            if match_path(&format!("/api/conversations/:conversationId/{action}"), p).is_some() {
                return Some(ok(json!({ "success": true })));
            }
        }
    }
    if m == Method::POST && match_path("/api/cloud-proxy", p).is_some() {
        let envelope = req.json().unwrap_or(Value::Null);
        let upstream_path = envelope["path"].as_str().unwrap_or("/");
        let upstream = url::Url::parse("https://mock-cloud.test")
            .unwrap()
            .join(upstream_path)
            .unwrap_or_else(|_| url::Url::parse("https://mock-cloud.test/").unwrap());
        let path = upstream.path();
        let query = query_pairs(&upstream);
        if path == format!("/api/v1/conversation/{PAGINATION_CLOUD_CONVERSATION_ID}/events/search")
            && query.iter().any(|(k, _)| k == "timestamp__lt")
        {
            delay_ms(PAGINATION_PAGE_DELAY_MS).await;
        }
        let s = state.conversations.lock().unwrap();
        if path == "/api/v1/app-conversations" {
            let ids: Vec<&String> = query.iter().filter(|(k, _)| k == "ids").map(|(_, v)| v).collect();
            if !ids.is_empty() {
                let list: Vec<Value> = ids
                    .iter()
                    .map(|id| {
                        if id.as_str() == PAGINATION_CLOUD_CONVERSATION_ID {
                            s.cloud_pagination_conversation.clone()
                        } else {
                            Value::Null
                        }
                    })
                    .collect();
                return Some(ok(json!(list)));
            }
        }
        if path == "/api/v1/app-conversations/search" {
            return Some(ok(json!({ "items": [s.cloud_pagination_conversation], "next_page_id": null })));
        }
        if path == format!("/api/v1/conversation/{PAGINATION_CLOUD_CONVERSATION_ID}/events/search") {
            let page = search_events(&s.cloud_pagination, &query);
            return Some(ok(page));
        }
        return Some(match path {
            "/api/v1/settings" => ok(json!({
                "llm_model": "openhands/claude-haiku-4-5-20251001",
                "llm_base_url": "",
                "llm_api_key": null,
                "llm_api_key_set": false,
                "search_api_key_set": false,
                "agent": "CodeActAgent",
                "language": "en",
                "user_consents_to_analytics": false,
                "provider_tokens_set": { "github": "" },
            })),
            "/api/keys/current" => ok(json!({
                "id": "mock-key", "name": "Mock key", "org_id": "org-1",
                "user_id": "user-1", "auth_type": "api_key",
            })),
            "/api/organizations" => ok(json!({
                "items": [{ "id": "org-1", "name": "Mock Org", "is_personal": true }],
                "current_org_id": "org-1",
            })),
            "/api/organizations/org-1/me" => ok(json!({ "org_id": "org-1", "user_id": "org-1" })),
            "/api/authenticate" => ok(json!({ "ok": true })),
            _ => ok(json!({})),
        });
    }
    if m == Method::POST && match_path("/api/conversations/:conversationId/ask_agent", p).is_some() {
        return Some(ok(json!({ "response": "Mock agent response" })));
    }
    if m == Method::GET && match_path("/api/vscode/url", p).is_some() {
        return Some(ok(json!({ "url": null })));
    }
    if m == Method::POST && match_path("/api/skills", p).is_some() {
        return Some(ok(json!({ "skills": [] })));
    }
    if m == Method::POST
        && match_path("/api/v1/conversations/:conversationId/pending-messages", p).is_some()
    {
        return Some(ok(json!({ "id": "mock-pending-id", "position": 0 })));
    }
    let _ = empty;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_base_time_matches_date_utc() {
        let dt = chrono::DateTime::from_timestamp_millis(PAGINATION_BASE_TIME_MS).unwrap();
        assert_eq!(dt.to_rfc3339(), "2026-05-13T00:00:00+00:00");
    }

    #[test]
    fn search_paginates_desc() {
        let events = pagination_events("Local pagination message");
        let page = search_events(&events, &[("limit".into(), "10".into()), ("sort_order".into(), "TIMESTAMP_DESC".into())]);
        assert_eq!(page["items"].as_array().unwrap().len(), 10);
        assert_eq!(page["items"][0]["id"], "local-pagination-message-100");
        assert_eq!(page["next_page_id"], "next-page");
    }
}
