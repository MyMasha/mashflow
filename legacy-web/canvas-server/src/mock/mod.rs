//! In-process mock Agent Server — Rust port of the MSW handlers in `src/mocks`.
//!
//! Handlers are tried in the same order as `src/mocks/handlers.ts`; the first
//! one whose method and path pattern match (and which does not decline, like
//! MSW handlers returning `undefined`) produces the response. Unmatched API
//! requests behave like the original dev setup, where MSW bypassed them to a
//! Vite proxy with no backend behind it: they answer 502.

mod agent_profiles;
mod automations;
mod canvas_extensions;
mod conversations;
mod files;
mod git;
mod misc;
mod secrets;
mod settings;
mod workspaces;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Response, StatusCode};
use serde_json::Value;

pub struct MockRequest<'a> {
    pub method: &'a Method,
    pub path: &'a str,
    pub query: Vec<(String, String)>,
    pub headers: &'a HeaderMap,
    pub body: &'a [u8],
}

impl MockRequest<'_> {
    pub fn param(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn params_all(&self, key: &str) -> Vec<String> {
        self.query
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .collect()
    }

    pub fn has_param(&self, key: &str) -> bool {
        self.query.iter().any(|(k, _)| k == key)
    }

    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(self.body).ok()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

/// Matches an MSW-style pattern (`/api/conversations/:id`, trailing `/*`).
pub fn match_path(pattern: &str, path: &str) -> Option<HashMap<String, String>> {
    let pat: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let mut params = HashMap::new();
    for (i, p) in pat.iter().enumerate() {
        if *p == "*" {
            if i < segs.len() {
                params.insert("*".to_string(), segs[i..].join("/"));
                return Some(params);
            }
            return None;
        }
        let seg = segs.get(i)?;
        if let Some(name) = p.strip_prefix(':') {
            if seg.is_empty() {
                return None;
            }
            let decoded = percent_encoding::percent_decode_str(seg)
                .decode_utf8_lossy()
                .to_string();
            params.insert(name.to_string(), decoded);
        } else if p != seg {
            return None;
        }
    }
    (pat.len() == segs.len()).then_some(params)
}

pub fn json(status: u16, value: Value) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(value.to_string()))
        .unwrap()
}

pub fn ok(value: Value) -> Response<Body> {
    json(200, value)
}

pub fn text(status: u16, content_type: &str, body: impl Into<Body>) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .body(body.into())
        .unwrap()
}

pub fn empty(status: u16) -> Response<Body> {
    Response::builder()
        .status(status)
        .body(Body::empty())
        .unwrap()
}

/// MSW `delay()` with no argument: a realistic 100–400 ms server think time.
pub async fn realistic_delay() {
    let ms = rand::random::<u64>() % 300 + 100;
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

pub async fn delay_ms(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn iso_offset_ms(base_ms: i64, offset_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(base_ms + offset_ms)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Shifts every RFC 3339 timestamp string in `value` by `delta_ms`.
pub fn shift_timestamps(value: &mut Value, delta_ms: i64) {
    match value {
        Value::String(s) => {
            if s.len() >= 20 && s.as_bytes()[4] == b'-' && s.as_bytes()[10] == b'T' {
                if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                    *s = iso_offset_ms(dt.timestamp_millis(), delta_ms);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| shift_timestamps(v, delta_ms)),
        Value::Object(map) => map.values_mut().for_each(|v| shift_timestamps(v, delta_ms)),
        _ => {}
    }
}

pub struct MockState {
    pub settings: Mutex<settings::SettingsState>,
    pub conversations: Mutex<conversations::ConversationsState>,
    pub secrets: Mutex<secrets::SecretsState>,
    pub workspaces: Mutex<workspaces::WorkspacesState>,
    pub agent_profiles: Mutex<agent_profiles::AgentProfilesState>,
    pub automations: Mutex<automations::AutomationsState>,
    pub canvas_extensions: Mutex<canvas_extensions::CanvasExtensionsState>,
    pub git: git::GitState,
}

impl MockState {
    pub fn new() -> Self {
        Self {
            settings: Mutex::new(settings::SettingsState::new()),
            conversations: Mutex::new(conversations::ConversationsState::new()),
            secrets: Mutex::new(secrets::SecretsState::new()),
            workspaces: Mutex::new(workspaces::WorkspacesState::default()),
            agent_profiles: Mutex::new(agent_profiles::AgentProfilesState::new()),
            automations: Mutex::new(automations::AutomationsState::new()),
            canvas_extensions: Mutex::new(canvas_extensions::CanvasExtensionsState::default()),
            git: git::GitState::new(),
        }
    }

    /// Returns `None` when no mock handler claims the request.
    pub async fn handle(&self, req: &MockRequest<'_>) -> Option<Response<Body>> {
        // Same order as `handlers` in src/mocks/handlers.ts.
        if let Some(r) = files::handle(req).await {
            return Some(r);
        }
        if let Some(r) = secrets::handle(self, req) {
            return Some(r);
        }
        if let Some(r) = agent_profiles::handle(self, req) {
            return Some(r);
        }
        if let Some(r) = git::handle(self, req).await {
            return Some(r);
        }
        if let Some(r) = settings::handle(self, req).await {
            return Some(r);
        }
        if let Some(r) = conversations::handle(self, req).await {
            return Some(r);
        }
        if let Some(r) = misc::handle(req).await {
            return Some(r);
        }
        if let Some(r) = automations::handle(self, req).await {
            return Some(r);
        }
        if let Some(r) = workspaces::handle(self, req) {
            return Some(r);
        }
        canvas_extensions::handle(self, req)
    }
}

/// Response for API requests no mock claims (the dev proxy's 502).
pub fn unhandled() -> Response<Body> {
    Response::builder()
        .status(StatusCode::BAD_GATEWAY)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("Bad Gateway: mock mode has no handler for this route"))
        .unwrap()
}

pub fn load_fixture(name: &str) -> Value {
    let raw = match name {
        "default-user-settings" => include_str!("../../mock-data/default-user-settings.json"),
        "agent-settings-schema" => include_str!("../../mock-data/agent-settings-schema.json"),
        "conversation-settings-schema" => {
            include_str!("../../mock-data/conversation-settings-schema.json")
        }
        "automations" => include_str!("../../mock-data/automations.json"),
        "automation-runs" => include_str!("../../mock-data/automation-runs.json"),
        "automation-capabilities" => include_str!("../../mock-data/automation-capabilities.json"),
        "table-demo" => include_str!("../../mock-data/table-demo.json"),
        "canvas-demo" => include_str!("../../mock-data/canvas-demo.json"),
        "agent-profiles" => include_str!("../../mock-data/agent-profiles.json"),
        "tool-catalog" => include_str!("../../mock-data/tool-catalog.json"),
        "canvas-extension-manifest" => {
            include_str!("../../mock-data/canvas-extension-demo/canvas-extension.json")
        }
        other => panic!("unknown fixture {other}"),
    };
    serde_json::from_str(raw).expect("valid fixture JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_patterns() {
        assert!(match_path("/api/conversations", "/api/conversations").is_some());
        assert!(match_path("/api/conversations", "/api/conversations/1").is_none());
        let p = match_path("/api/conversations/:id/events", "/api/conversations/a%20b/events").unwrap();
        assert_eq!(p["id"], "a b");
        let w = match_path("/api/conversations/:id/workspace/*", "/api/conversations/1/workspace/x/y.md").unwrap();
        assert_eq!(w["*"], "x/y.md");
    }

    #[test]
    fn timestamps_shift() {
        let mut v = serde_json::json!({"a": "2026-01-01T00:00:00.000Z", "b": ["x"]});
        shift_timestamps(&mut v, 60_000);
        assert_eq!(v["a"], "2026-01-01T00:01:00.000Z");
    }
}
