//! Ports of `auth-handlers.ts`, `feedback-handlers.ts` and `mcp-handlers.ts`.
//! (Analytics endpoints are third-party hosts and never reach this server.)

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Value};

use super::{delay_ms, json, match_path, ok, MockRequest};

pub async fn handle(req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;
    if m == Method::POST && match_path("/api/cloud-proxy", p).is_some() {
        return Some(json(503, json!({ "error": "cloud proxy not available in mock mode" })));
    }
    if m == Method::GET && match_path("/api/user/info", p).is_some() {
        return Some(ok(json!({
            "id": "1",
            "login": "octocat",
            "avatar_url": "https://avatars.githubusercontent.com/u/583231?v=4",
            "company": "GitHub",
            "email": "placeholder@placeholder.placeholder",
            "name": "monalisa octocat",
        })));
    }
    if m == Method::POST && match_path("/api/authenticate", p).is_some() {
        return Some(ok(json!({ "message": "Authenticated" })));
    }
    if m == Method::POST && match_path("/api/logout", p).is_some() {
        return Some(json(200, Value::Null));
    }
    if m == Method::POST && match_path("/api/submit-feedback", p).is_some() {
        delay_ms(1200).await;
        return Some(ok(json!({
            "statusCode": 200,
            "body": { "message": "Success", "link": "fake-url.com", "password": "abc123" },
        })));
    }
    None
}
