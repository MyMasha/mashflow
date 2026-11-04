//! Port of `src/mocks/secrets-handlers.ts`.

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Value};

use super::{json, match_path, ok, text, MockRequest, MockState};

pub struct SecretsState {
    /// Insertion-ordered (name, value, description).
    secrets: Vec<(String, String, Option<String>)>,
}

impl SecretsState {
    pub fn new() -> Self {
        Self {
            secrets: vec![
                ("OpenAI_API_Key".into(), "test-123".into(), Some("OpenAI API Key".into())),
                (
                    "Google_Maps_API_Key".into(),
                    "test-123".into(),
                    Some("Google Maps API Key".into()),
                ),
            ],
        }
    }
}

pub fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;
    let mut s = state.secrets.lock().unwrap();

    if m == Method::GET && match_path("/api/settings/secrets", p).is_some() {
        let list: Vec<Value> = s
            .secrets
            .iter()
            .map(|(name, _, description)| json!({ "name": name, "description": description }))
            .collect();
        return Some(ok(json!({ "secrets": list })));
    }
    if m == Method::GET {
        if let Some(params) = match_path("/api/settings/secrets/:name", p) {
            let name = &params["name"];
            return Some(match s.secrets.iter().find(|(n, _, _)| n == name) {
                Some((_, value, _)) => text(200, "text/plain", value.clone()),
                None => json(404, json!({ "detail": "Secret not found" })),
            });
        }
    }
    if m == Method::PUT && match_path("/api/settings/secrets", p).is_some() {
        let body = req.json().unwrap_or(Value::Null);
        let name = body["name"].as_str().unwrap_or("");
        let value = body["value"].as_str().unwrap_or("");
        if name.is_empty() || value.is_empty() {
            return Some(json(400, json!({ "detail": "name and value are required" })));
        }
        let description = body["description"].as_str().map(str::to_string);
        if let Some(slot) = s.secrets.iter_mut().find(|(n, _, _)| n == name) {
            slot.1 = value.into();
            slot.2 = description.clone();
        } else {
            s.secrets.push((name.into(), value.into(), description.clone()));
        }
        return Some(ok(json!({ "name": name, "description": description })));
    }
    if m == Method::DELETE {
        if let Some(params) = match_path("/api/settings/secrets/:name", p) {
            let name = &params["name"];
            let before = s.secrets.len();
            s.secrets.retain(|(n, _, _)| n != name);
            return Some(if s.secrets.len() == before {
                json(404, json!({ "detail": "Secret not found" }))
            } else {
                ok(json!({ "deleted": true }))
            });
        }
    }
    None
}
