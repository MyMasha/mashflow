//! Port of `src/mocks/workspaces-handlers.ts`.

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Value};

use super::{empty, match_path, ok, MockRequest, MockState};

#[derive(Default)]
pub struct WorkspacesState {
    workspaces: Vec<Value>,
    parents: Vec<Value>,
}

impl WorkspacesState {
    fn snapshot(&self) -> Value {
        json!({ "workspaces": self.workspaces, "workspaceParents": self.parents })
    }
}

fn upsert(list: &mut Vec<Value>, incoming: &[Value]) {
    for item in incoming {
        let path = item["path"].clone();
        if let Some(slot) = list.iter_mut().find(|w| w["path"] == path) {
            *slot = item.clone();
        } else {
            list.push(item.clone());
        }
    }
}

pub fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;
    let mut s = state.workspaces.lock().unwrap();

    if match_path("/api/workspaces", p).is_some() {
        if m == Method::GET {
            return Some(ok(s.snapshot()));
        }
        if m == Method::POST {
            let body = req.json().unwrap_or(Value::Null);
            let incoming = body["workspaces"].as_array().cloned().unwrap_or_default();
            upsert(&mut s.workspaces, &incoming);
            return Some(ok(s.snapshot()));
        }
        if m == Method::DELETE {
            let path = req.param("path").map(str::to_string);
            let before = s.workspaces.len();
            s.workspaces.retain(|w| w["path"].as_str() != path.as_deref());
            return Some(ok(json!({ "deleted": s.workspaces.len() != before })));
        }
    }
    if match_path("/api/workspaces/parents", p).is_some() {
        if m == Method::POST {
            let body = req.json().unwrap_or(Value::Null);
            let incoming = body["parents"].as_array().cloned().unwrap_or_default();
            upsert(&mut s.parents, &incoming);
            return Some(ok(s.snapshot()));
        }
        if m == Method::DELETE {
            let path = req.param("path").map(str::to_string);
            let before = s.parents.len();
            s.parents.retain(|w| w["path"].as_str() != path.as_deref());
            return Some(ok(json!({ "deleted": s.parents.len() != before })));
        }
    }
    if match_path("/api/auth/workspace-session", p).is_some() {
        if m == Method::POST {
            return Some(ok(json!({ "ok": true })));
        }
        if m == Method::DELETE {
            return Some(empty(204));
        }
    }
    None
}
