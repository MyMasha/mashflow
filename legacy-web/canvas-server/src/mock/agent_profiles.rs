//! Port of `src/mocks/agent-profiles-handlers.ts` (store keyed by name, seeded
//! with `default` (active) and `research`).

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Value};

use super::{json, load_fixture, match_path, ok, MockRequest, MockState};

pub struct AgentProfilesState {
    /// Insertion-ordered (name, profile).
    profiles: Vec<(String, Value)>,
    active_profile_id: Option<String>,
    next_seq: usize,
    tool_catalog: Value,
}

impl AgentProfilesState {
    pub fn new() -> Self {
        let seed = load_fixture("agent-profiles");
        let profiles: Vec<(String, Value)> = seed["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["name"].as_str().unwrap().to_string(), p.clone()))
            .collect();
        let next_seq = profiles.len() + 1;
        Self {
            profiles,
            active_profile_id: seed["active_agent_profile_id"].as_str().map(str::to_string),
            next_seq,
            tool_catalog: load_fixture("tool-catalog"),
        }
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.profiles.iter().find(|(n, _)| n == name).map(|(_, p)| p)
    }

    fn new_profile_id(&mut self) -> String {
        let id = format!("3f1c1b7e-0000-4000-8000-{:012}", self.next_seq);
        self.next_seq += 1;
        id
    }
}

fn to_summary(name: &str, profile: &Value) -> Value {
    json!({
        "id": profile["id"],
        "name": name,
        "agent_kind": profile["agent_kind"],
        "revision": profile["revision"],
        "llm_profile_ref": if profile["agent_kind"] == "openhands" { profile["llm_profile_ref"].clone() } else { Value::Null },
        "mcp_server_refs": profile["mcp_server_refs"],
    })
}

fn not_found(name: &str) -> Response<Body> {
    json(404, json!({ "detail": format!("Agent profile '{name}' not found") }))
}

pub fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;
    let mut s = state.agent_profiles.lock().unwrap();

    if m == Method::GET && match_path("/api/tools/catalog", p).is_some() {
        return Some(ok(s.tool_catalog.clone()));
    }
    if m == Method::GET && match_path("/api/agent-profiles", p).is_some() {
        let summaries: Vec<Value> = s.profiles.iter().map(|(n, pr)| to_summary(n, pr)).collect();
        return Some(ok(json!({
            "profiles": summaries,
            "active_agent_profile_id": s.active_profile_id,
        })));
    }
    if m == Method::GET {
        if let Some(params) = match_path("/api/agent-profiles/:name", p) {
            let name = &params["name"];
            return Some(match s.get(name) {
                Some(profile) => ok(json!({ "name": name, "profile": profile })),
                None => not_found(name),
            });
        }
    }
    if m == Method::POST {
        if let Some(params) = match_path("/api/agent-profiles/:name/rename", p) {
            let name = params["name"].clone();
            let body = req.json().unwrap_or(Value::Null);
            let Some(new_name) = body["new_name"].as_str().filter(|s| !s.is_empty()).map(str::to_string) else {
                return Some(json(422, json!({ "detail": "new_name is required" })));
            };
            let Some(profile) = s.get(&name).cloned() else {
                return Some(not_found(&name));
            };
            if new_name != name && s.get(&new_name).is_some() {
                return Some(json(
                    409,
                    json!({ "detail": format!("Agent profile '{new_name}' already exists") }),
                ));
            }
            s.profiles.retain(|(n, _)| n != &name);
            let mut renamed = profile;
            renamed["name"] = json!(new_name);
            s.profiles.push((new_name.clone(), renamed));
            return Some(ok(json!({ "name": new_name, "message": "Agent profile renamed." })));
        }
        if let Some(params) = match_path("/api/agent-profiles/:id/activate", p) {
            let id = params["id"].clone();
            if !s.profiles.iter().any(|(_, pr)| pr["id"] == json!(id)) {
                return Some(not_found(&id));
            }
            s.active_profile_id = Some(id.clone());
            return Some(ok(json!({
                "id": id,
                "message": "Agent profile activated.",
                "agent_settings_applied": false,
            })));
        }
        if let Some(params) = match_path("/api/agent-profiles/:name", p) {
            let name = params["name"].clone();
            let body = req.json().unwrap_or(json!({}));
            let existing = s.get(&name).cloned();
            let id = existing
                .as_ref()
                .and_then(|e| e["id"].as_str().map(str::to_string))
                .or_else(|| body["id"].as_str().map(str::to_string))
                .unwrap_or_else(|| s.new_profile_id());
            let revision = existing
                .as_ref()
                .and_then(|e| e["revision"].as_i64())
                .unwrap_or(0)
                + 1;
            let mut profile = body;
            if let Some(obj) = profile.as_object_mut() {
                obj.insert("name".into(), json!(name));
                obj.insert("id".into(), json!(id));
                obj.insert("revision".into(), json!(revision));
            }
            if let Some(slot) = s.profiles.iter_mut().find(|(n, _)| n == &name) {
                slot.1 = profile;
            } else {
                s.profiles.push((name.clone(), profile));
            }
            return Some(ok(json!({ "name": name, "message": "Agent profile saved." })));
        }
    }
    if m == Method::DELETE {
        if let Some(params) = match_path("/api/agent-profiles/:name", p) {
            let name = params["name"].clone();
            let id = s.get(&name).and_then(|pr| pr["id"].as_str().map(str::to_string));
            if id.is_some() && s.active_profile_id == id {
                s.active_profile_id = None;
            }
            s.profiles.retain(|(n, _)| n != &name);
            return Some(ok(json!({ "name": name, "message": "Agent profile deleted." })));
        }
    }
    None
}
