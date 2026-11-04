//! Port of `src/mocks/canvas-extensions-handlers.ts`: only the checked-in demo
//! fixture can be installed. (The TS mock persisted the install in
//! sessionStorage; here it lives for the server's lifetime.)

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::{json, Value};

use super::{json, load_fixture, match_path, now_iso, ok, MockRequest, MockState};

pub const CANVAS_EXTENSION_DEMO_SOURCE: &str = "src/fixtures/canvas-extensions/demo-page";
const DEMO_BUNDLE: &str = include_str!("../../mock-data/canvas-extension-demo/extension.js");

#[derive(Default)]
pub struct CanvasExtensionsState {
    installed: Option<Value>,
}

fn not_installed(name: &str) -> Response<Body> {
    json(404, json!({ "detail": format!("Canvas extension '{name}' is not installed.") }))
}

pub fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;
    let mut s = state.canvas_extensions.lock().unwrap();
    let installed_named = |s: &CanvasExtensionsState, name: &str| {
        s.installed
            .as_ref()
            .filter(|e| e["name"].as_str() == Some(name))
            .cloned()
    };

    if m == Method::GET && match_path("/api/canvas-extensions/installed", p).is_some() {
        let list: Vec<Value> = s.installed.iter().cloned().collect();
        return Some(ok(json!({ "canvas_extensions": list })));
    }
    if m == Method::POST && match_path("/api/canvas-extensions/install", p).is_some() {
        let body = req.json().unwrap_or(Value::Null);
        let source = body["source"].as_str().unwrap_or("");
        if source.is_empty() || !source.replace('\\', "/").ends_with(CANVAS_EXTENSION_DEMO_SOURCE) {
            return Some(json(400, json!({
                "detail": format!("Mock mode only installs '{CANVAS_EXTENSION_DEMO_SOURCE}'."),
            })));
        }
        let manifest = load_fixture("canvas-extension-manifest");
        if s.installed.is_some() && body["force"] != json!(true) {
            return Some(json(409, json!({
                "detail": format!("Canvas extension '{}' is already installed.", manifest["name"].as_str().unwrap_or("")),
            })));
        }
        let reference = body["ref"].as_str().filter(|r| !r.is_empty()).unwrap_or("mock-working-tree");
        let repo_path = body["repo_path"].as_str().filter(|r| !r.is_empty());
        let ext = json!({
            "name": manifest["name"],
            "version": manifest["version"],
            "description": manifest["description"],
            "enabled": false,
            "source": source,
            "resolved_ref": reference,
            "repo_path": repo_path,
            "installed_at": now_iso(),
            "install_path": format!("/mock/canvas-extensions/{}", manifest["name"].as_str().unwrap_or("")),
            "manifest": manifest,
        });
        s.installed = Some(ext.clone());
        return Some(ok(ext));
    }
    if m == Method::GET {
        if let Some(params) = match_path("/api/canvas-extensions/installed/:name/bundle", p) {
            let name = &params["name"];
            if installed_named(&s, name).is_none() {
                return Some(not_installed(name));
            }
            return Some(
                Response::builder()
                    .status(200)
                    .header("content-type", "application/javascript; charset=utf-8")
                    .header("cache-control", "no-cache")
                    .body(Body::from(DEMO_BUNDLE))
                    .unwrap(),
            );
        }
        if let Some(params) = match_path("/api/canvas-extensions/installed/:name", p) {
            let name = &params["name"];
            return Some(match installed_named(&s, name) {
                Some(ext) => ok(ext),
                None => not_installed(name),
            });
        }
    }
    if m == Method::PATCH {
        if let Some(params) = match_path("/api/canvas-extensions/installed/:name", p) {
            let name = params["name"].clone();
            if installed_named(&s, &name).is_none() {
                return Some(not_installed(&name));
            }
            let body = req.json().unwrap_or(Value::Null);
            let Some(enabled) = body["enabled"].as_bool() else {
                return Some(json(422, json!({ "detail": "'enabled' must be a boolean." })));
            };
            if let Some(ext) = s.installed.as_mut() {
                ext["enabled"] = json!(enabled);
            }
            return Some(ok(json!({ "name": name, "enabled": enabled })));
        }
    }
    if m == Method::DELETE {
        if let Some(params) = match_path("/api/canvas-extensions/installed/:name", p) {
            let name = &params["name"];
            if installed_named(&s, name).is_none() {
                return Some(not_installed(name));
            }
            s.installed = None;
            return Some(ok(json!({ "message": "Canvas extension uninstalled." })));
        }
    }
    None
}
