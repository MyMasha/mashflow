//! Port of `src/mocks/file-service-handlers.ts`.

use axum::body::Body;
use axum::http::{Method, Response};
use serde_json::json;

use super::{json, match_path, ok, realistic_delay, MockRequest};

const FILE_VARIANTS_1: [&str; 3] = ["file1.txt", "file2.txt", "file3.txt"];
const FILE_VARIANTS_2: [&str; 3] = [
    "reboot_skynet.exe",
    "target_list.txt",
    "terminator_blueprint.txt",
];

fn subdirectories(path: &str) -> serde_json::Value {
    match path {
        "/projects" => json!([
            { "name": "demo-app", "path": "/projects/demo-app" },
            { "name": "sample-tools", "path": "/projects/sample-tools" },
            { "name": "notes-service", "path": "/projects/notes-service" },
        ]),
        "/projects/demo-app" => json!([
            { "name": "web-client", "path": "/projects/demo-app/web-client" },
            { "name": "api-service", "path": "/projects/demo-app/api-service" },
        ]),
        _ => json!([]),
    }
}

pub async fn handle(req: &MockRequest<'_>) -> Option<Response<Body>> {
    let m = req.method;
    let p = req.path;

    // http.all — any method.
    if match_path("/api/bash/execute_bash_command", p).is_some() {
        return Some(ok(json!({ "command": "", "exit_code": 0, "output": "" })));
    }
    if m == Method::GET && match_path("/api/file/home", p).is_some() {
        return Some(ok(json!({
            "home": "/home/openhands",
            "favorites": [{ "label": "Downloads", "path": "/home/openhands/Downloads" }],
            "locations": [],
        })));
    }
    if m == Method::GET && match_path("/api/file/search_subdirs", p).is_some() {
        let path = req.param("path").unwrap_or("").to_string();
        let items = subdirectories(&path);
        return Some(ok(json!({
            "path": path,
            "items": items,
            "subdirs": items,
            "next_page_id": null,
        })));
    }
    if m == Method::GET {
        if let Some(params) = match_path("/api/file/:path", p) {
            return Some(ok(json!({ "path": format!("/{}", params["path"]), "subdirs": [] })));
        }
        if let Some(params) = match_path("/api/conversations/:conversationId/list-files", p) {
            realistic_delay().await;
            let cid = &params["conversationId"];
            return Some(if cid == "test-conversation-id-2" {
                ok(json!(FILE_VARIANTS_2))
            } else {
                ok(json!(FILE_VARIANTS_1))
            });
        }
        if match_path("/api/conversations/:conversationId/select-file", p).is_some() {
            realistic_delay().await;
            return Some(match req.param("file") {
                Some(file) if !file.is_empty() => {
                    ok(json!({ "code": format!("Content of {file}") }))
                }
                _ => json(404, serde_json::Value::Null),
            });
        }
    }
    None
}
