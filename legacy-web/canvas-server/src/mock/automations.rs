//! Port of `src/mocks/automation-handlers.ts`.

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Map, Value};

use super::{
    delay_ms, empty, json, load_fixture, match_path, now_iso, now_ms, ok, shift_timestamps,
    MockRequest, MockState,
};

pub struct AutomationsState {
    automations: Vec<Value>,
    runs: Map<String, Value>,
    capabilities: Value,
}

impl AutomationsState {
    pub fn new() -> Self {
        // The fixtures were captured at `dumped_at`; shift them so the relative
        // ages ("3 days ago", …) match what the TS mock computes at load time.
        let mut automations = load_fixture("automations");
        let mut runs = load_fixture("automation-runs");
        for fixture in [&mut automations, &mut runs] {
            let dumped = fixture["dumped_at"].as_str().unwrap_or_default().to_string();
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&dumped) {
                let delta = now_ms() - dt.timestamp_millis();
                shift_timestamps(fixture, delta);
            }
        }
        Self {
            automations: automations["automations"].as_array().cloned().unwrap_or_default(),
            runs: runs["runs"].as_object().cloned().unwrap_or_default(),
            capabilities: load_fixture("automation-capabilities"),
        }
    }

    fn registered_event_types(&self) -> Vec<String> {
        self.capabilities["eventTypes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .filter(|t| *t != "pull_request_review_comment.created")
            .map(str::to_string)
            .collect()
    }

    fn validate_trigger(&self, trigger: &Value) -> Vec<Value> {
        if trigger.is_null() {
            return vec![];
        }
        let cron = &self.capabilities["triggers"]["cron"];
        if trigger["type"] == "cron" && !cron.is_null() {
            if let Some(schedule) = trigger["schedule"].as_str().filter(|s| !s.is_empty()) {
                let min = cron["minIntervalSeconds"].as_f64().unwrap_or(0.0);
                if let Some(interval) = cron_interval_seconds(schedule) {
                    if (interval as f64) < min {
                        return vec![json!({
                            "field": "trigger.schedule",
                            "code": "interval_too_short",
                            "message": format!("Minimum interval for this deployment is {} minutes.", fmt_num(min / 60.0)),
                        })];
                    }
                }
            }
        }
        if trigger["type"] == "event" {
            if let Some(on) = trigger["on"].as_str().filter(|s| !s.is_empty()) {
                if on != "*" && !self.registered_event_types().iter().any(|t| t == on) {
                    let source = match trigger["source"].as_str() {
                        Some("github") => "GitHub".to_string(),
                        Some(other) => other.to_string(),
                        None => "undefined".to_string(),
                    };
                    return vec![json!({
                        "field": "trigger.on",
                        "code": "event_type_not_delivered",
                        "message": format!("No {source} webhook delivering {on} is registered for this organization."),
                    })];
                }
            }
        }
        vec![]
    }
}

/// JS number formatting for the few values the messages interpolate.
fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Reads "* * * * *" and "*/N * * * *" only, like the TS mock.
fn cron_interval_seconds(schedule: &str) -> Option<u64> {
    let parts: Vec<&str> = schedule.trim().split(' ').collect();
    if parts.len() != 5 || parts[1..] != ["*", "*", "*", "*"] {
        return None;
    }
    match parts[0] {
        "*" => Some(60),
        p => p
            .strip_prefix("*/")
            .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            .and_then(|n| n.parse::<u64>().ok())
            .map(|n| n * 60),
    }
}

fn not_found() -> Response<Body> {
    json(404, json!({ "detail": "Automation not found" }))
}

fn usize_param(req: &MockRequest<'_>, key: &str, default: usize) -> usize {
    req.param(key).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn new_automation(body: &Value, prompt: Value) -> Value {
    let now = now_iso();
    let mut a = json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "name": body["name"],
        "prompt": prompt,
        "model": body.get("model").cloned().filter(|v| !v.is_null()).unwrap_or(Value::Null),
        "trigger": body["trigger"],
        "enabled": true,
        "created_at": now,
        "updated_at": now,
        "last_triggered_at": null,
    });
    if body["timeout"].is_number() {
        a["timeout"] = body["timeout"].clone();
    }
    if body["trigger"]["timezone"].is_string() {
        a["timezone"] = body["trigger"]["timezone"].clone();
    }
    a
}

pub async fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;

    if m == Method::GET && match_path("/api/automation/health", p).is_some() {
        delay_ms(100).await;
        return Some(ok(json!({ "status": "ok" })));
    }
    if m == Method::GET && match_path("/api/automation/v1", p).is_some() {
        delay_ms(300).await;
        let limit = usize_param(req, "limit", 50);
        let offset = usize_param(req, "offset", 0);
        let s = state.automations.lock().unwrap();
        let page: Vec<Value> = s.automations.iter().skip(offset).take(limit).cloned().collect();
        return Some(ok(json!({ "automations": page, "total": s.automations.len() })));
    }
    if m == Method::GET && match_path("/api/automation/v1/capabilities", p).is_some() {
        delay_ms(200).await;
        return Some(ok(state.automations.lock().unwrap().capabilities.clone()));
    }
    if m == Method::POST && match_path("/api/automation/v1/validate", p).is_some() {
        delay_ms(200).await;
        let body = req.json().unwrap_or(Value::Null);
        let errors = state
            .automations
            .lock()
            .unwrap()
            .validate_trigger(&body["draft"]["trigger"]);
        return Some(ok(json!({ "valid": errors.is_empty(), "errors": errors })));
    }
    if m == Method::POST && match_path("/api/automation/v1/uploads", p).is_some() {
        delay_ms(200).await;
        let name = req.param("name").filter(|n| !n.is_empty()).unwrap_or("automation");
        let encoded = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC)
            .to_string()
            .replace("%2D", "-")
            .replace("%5F", "_")
            .replace("%2E", ".")
            .replace("%21", "!")
            .replace("%7E", "~")
            .replace("%2A", "*")
            .replace("%27", "'")
            .replace("%28", "(")
            .replace("%29", ")");
        return Some(ok(json!({
            "tarball_path": format!("oh-internal://uploads/{encoded}-{}.tar.gz", uuid::Uuid::new_v4()),
        })));
    }
    if m == Method::POST && match_path("/api/automation/v1", p).is_some() {
        delay_ms(200).await;
        let body = req.json().unwrap_or(Value::Null);
        let automation = new_automation(&body, Value::Null);
        state.automations.lock().unwrap().automations.push(automation.clone());
        return Some(json(201, automation));
    }
    if m == Method::POST {
        if let Some(params) = match_path("/api/automation/v1/preset/:kind", p) {
            delay_ms(200).await;
            let body = req.json().unwrap_or(Value::Null);
            let mut automation = new_automation(&body, body["prompt"].clone());
            if let Some(repo) = body["repos"].get(0) {
                automation["repository"] = repo["url"].clone();
                if !repo["ref"].is_null() {
                    automation["branch"] = repo["ref"].clone();
                }
            }
            if let Some(plugins) = body["plugins"].as_array() {
                automation["plugins"] = json!(plugins.iter().map(|p| p["source"].clone()).collect::<Vec<_>>());
            }
            let kind = params["kind"].as_str();
            if kind != "prompt" && kind != "plugin" {
                return Some(json(404, json!({ "detail": "Unknown preset kind" })));
            }
            state.automations.lock().unwrap().automations.push(automation.clone());
            return Some(json(201, automation));
        }
    }
    if m == Method::GET {
        if let Some(params) = match_path("/api/automation/v1/:id/runs", p) {
            delay_ms(200).await;
            let s = state.automations.lock().unwrap();
            let id = &params["id"];
            if !s.automations.iter().any(|a| a["id"] == json!(id)) {
                return Some(not_found());
            }
            let limit = usize_param(req, "limit", 50);
            let offset = usize_param(req, "offset", 0);
            let all = s.runs.get(id).and_then(Value::as_array).cloned().unwrap_or_default();
            let mut counts = Map::new();
            for run in &all {
                let status = run["status"].as_str().unwrap_or("").to_string();
                let n = counts.get(&status).and_then(Value::as_i64).unwrap_or(0) + 1;
                counts.insert(status, json!(n));
            }
            let page: Vec<Value> = all.iter().skip(offset).take(limit).cloned().collect();
            return Some(ok(json!({ "runs": page, "total": all.len(), "status_counts": counts })));
        }
        if let Some(params) = match_path("/api/automation/v1/:id", p) {
            delay_ms(200).await;
            let s = state.automations.lock().unwrap();
            return Some(match s.automations.iter().find(|a| a["id"] == json!(params["id"])) {
                Some(a) => ok(a.clone()),
                None => not_found(),
            });
        }
    }
    if m == Method::PATCH {
        if let Some(params) = match_path("/api/automation/v1/:id", p) {
            delay_ms(200).await;
            let body = req.json().unwrap_or(json!({}));
            let mut s = state.automations.lock().unwrap();
            let Some(a) = s.automations.iter_mut().find(|a| a["id"] == json!(params["id"])) else {
                return Some(not_found());
            };
            if let (Some(obj), Some(patch)) = (a.as_object_mut(), body.as_object()) {
                for (k, v) in patch {
                    obj.insert(k.clone(), v.clone());
                }
                obj.insert("updated_at".into(), json!(now_iso()));
            }
            return Some(ok(a.clone()));
        }
    }
    if m == Method::POST {
        if let Some(params) = match_path("/api/automation/v1/:id/dispatch", p) {
            delay_ms(200).await;
            let s = state.automations.lock().unwrap();
            if !s.automations.iter().any(|a| a["id"] == json!(params["id"])) {
                return Some(not_found());
            }
            return Some(json(201, json!({
                "id": uuid::Uuid::new_v4().to_string(),
                "status": "PENDING",
                "conversation_id": null,
                "bash_command_id": null,
                "error_detail": null,
                "phase_code": null,
                "phase_label": null,
                "phase_updated_at": null,
                "started_at": now_iso(),
                "completed_at": null,
            })));
        }
    }
    if m == Method::DELETE {
        if let Some(params) = match_path("/api/automation/v1/:id", p) {
            delay_ms(200).await;
            let mut s = state.automations.lock().unwrap();
            let before = s.automations.len();
            s.automations.retain(|a| a["id"] != json!(params["id"]));
            if s.automations.len() == before {
                return Some(not_found());
            }
            return Some(empty(204));
        }
    }
    if m == Method::POST && match_path("/api/mcp/test", p).is_some() {
        return Some(ok(json!({ "ok": true, "tools": [] })));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cron_intervals() {
        assert_eq!(cron_interval_seconds("* * * * *"), Some(60));
        assert_eq!(cron_interval_seconds("*/5 * * * *"), Some(300));
        assert_eq!(cron_interval_seconds("0 9 * * 1"), None);
    }
}
