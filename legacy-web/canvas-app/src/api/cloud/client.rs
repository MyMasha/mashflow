//! Port of `@openhands/typescript-client` `CloudClient` plus `src/api/cloud/client.ts`
//! and `proxy.ts` (`callCloudProxy`).

use serde_json::{json, Value};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::api::agent_server_config::{get_agent_server_base_url, get_agent_server_headers};
use crate::api::backend_registry::active_store::get_active_backend;
use crate::api::backend_registry::types::Backend;
use crate::api::client_options::no_backend_available_error;
use crate::api::error::{ApiError, ApiResult};

const SETTINGS_PROFILES_PATH: &str = "/api/v1/settings/profiles";
pub const DEFAULT_PAGE_LIMIT: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AuthMode {
    #[default]
    Bearer,
    SessionApiKey,
    None,
}

#[derive(Clone, Debug, Default)]
pub struct CloudRequest {
    pub method: &'static str,
    pub path: String,
    pub params: Vec<(String, String)>,
    pub body: Option<Value>,
    pub headers: Vec<(String, String)>,
    pub timeout_seconds: Option<u32>,
    pub host_override: Option<String>,
    pub auth_mode: AuthMode,
    pub session_api_key: Option<String>,
    /// `"text"` forces a text response; default `auto`.
    pub response_text: bool,
}

#[derive(Clone, Debug)]
pub struct CloudProxyTarget {
    pub host: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct CloudClient {
    pub host: String,
    pub api_key: String,
    pub org_id: Option<String>,
    pub timeout_ms: u32,
    pub proxy: Option<CloudProxyTarget>,
}

/// `appendParams(path, params)`.
pub fn append_params(path: &str, params: &[(String, String)]) -> String {
    if params.is_empty() {
        return path.to_string();
    }
    let (base, existing) = path.split_once('?').unwrap_or((path, ""));
    let search = web_sys::UrlSearchParams::new_with_str(existing).unwrap();
    for (k, v) in params {
        search.append(k, v);
    }
    let q: String = search.to_string().into();
    if q.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{q}")
    }
}

/// `fetchAndParse`.
async fn fetch_and_parse(
    host: &str,
    method: &str,
    path: &str,
    params: &[(String, String)],
    body: Option<&Value>,
    headers: &[(String, String)],
    timeout_ms: u32,
    response_text: bool,
) -> ApiResult<Value> {
    let url = format!("{}{}", host.trim_end_matches('/'), append_params(path, params));
    let h = web_sys::Headers::new().unwrap();
    let _ = h.set("Content-Type", "application/json");
    for (k, v) in headers {
        let _ = h.set(k, v);
    }
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    init.set_headers(&h);
    if let Some(b) = body {
        if method != "GET" {
            init.set_body(&JsValue::from_str(&b.to_string()));
        }
    }
    let controller = web_sys::AbortController::new().unwrap();
    init.set_signal(Some(&controller.signal()));
    let c2 = controller.clone();
    let timer = crate::utils::timers::set_timeout(timeout_ms as i32, move || {
        let reason = js_sys::Error::new("signal timed out");
        reason.set_name("TimeoutError");
        c2.abort_with_reason(&reason);
    });
    let window = web_sys::window().unwrap();
    let result = JsFuture::from(window.fetch_with_str_and_init(&url, &init)).await;
    crate::utils::timers::clear_timeout(timer);
    let response: web_sys::Response = match result {
        Ok(r) => r.unchecked_into(),
        Err(err) => {
            let name = js_sys::Reflect::get(&err, &"name".into()).ok().and_then(|v| v.as_string()).unwrap_or_default();
            let message = js_sys::Reflect::get(&err, &"message".into()).ok().and_then(|v| v.as_string()).unwrap_or_default();
            if name == "TimeoutError" || name == "AbortError" {
                return Err(ApiError::Error {
                    name: "Error".into(),
                    message: format!("Request timeout after {timeout_ms}ms"),
                    causes: vec![message],
                });
            }
            return Err(ApiError::named(if name.is_empty() { "TypeError".to_string() } else { name }, message));
        }
    };
    let status = response.status();
    let content_type = response.headers().get("content-type").ok().flatten().unwrap_or_default();
    let text = match response.text() {
        Ok(p) => JsFuture::from(p).await.ok().and_then(|v| v.as_string()).unwrap_or_default(),
        Err(_) => String::new(),
    };
    if !response.ok() {
        let content = if content_type.contains("application/json") {
            serde_json::from_str(&text).unwrap_or(Value::Null)
        } else {
            Value::String(text)
        };
        let status_text = response.status_text();
        return Err(ApiError::Http {
            status,
            status_text: status_text.clone(),
            message: format!("HTTP request failed ({status} {status_text}): {}", content),
            response: content,
        });
    }
    if status == 204 {
        return Ok(Value::Null);
    }
    if !response_text && content_type.contains("application/json") {
        return serde_json::from_str(&text).map_err(|e| ApiError::named("SyntaxError", e.to_string()));
    }
    Ok(Value::String(text))
}

impl CloudClient {
    fn auth_headers(&self, mode: AuthMode, session_api_key: Option<&str>) -> Vec<(String, String)> {
        match mode {
            AuthMode::None => vec![],
            AuthMode::SessionApiKey => session_api_key
                .map(|k| vec![("X-Session-API-Key".to_string(), k.to_string())])
                .unwrap_or_default(),
            AuthMode::Bearer => {
                if self.api_key.is_empty() {
                    vec![]
                } else {
                    vec![("Authorization".to_string(), format!("Bearer {}", self.api_key))]
                }
            }
        }
    }

    pub async fn request(&self, req: CloudRequest) -> ApiResult<Value> {
        let mut upstream = self.auth_headers(req.auth_mode, req.session_api_key.as_deref());
        if let Some(org) = &self.org_id {
            upstream.push(("X-Org-Id".into(), org.clone()));
        }
        upstream.extend(req.headers.iter().cloned());
        match &req.host_override {
            None => {
                fetch_and_parse(
                    &self.host,
                    req.method,
                    &req.path,
                    &req.params,
                    req.body.as_ref(),
                    &upstream,
                    req.timeout_seconds.map(|s| s * 1000).unwrap_or(self.timeout_ms),
                    req.response_text,
                )
                .await
            }
            Some(host_override) => {
                let proxy = self
                    .proxy
                    .as_ref()
                    .ok_or_else(|| ApiError::plain("CloudClient proxy options are required for hostOverride requests"))?;
                let headers_obj: serde_json::Map<String, Value> =
                    upstream.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
                let mut body = json!({
                    "host": host_override,
                    "method": req.method,
                    "path": append_params(&req.path, &req.params),
                    "headers": headers_obj,
                    "body": req.body.clone().unwrap_or(Value::Null),
                });
                if let Some(t) = req.timeout_seconds {
                    body["timeout_seconds"] = json!(t);
                }
                fetch_and_parse(
                    &proxy.host,
                    "POST",
                    &proxy.path,
                    &[],
                    Some(&body),
                    &proxy.headers,
                    self.timeout_ms,
                    req.response_text,
                )
                .await
            }
        }
    }

    pub async fn get(&self, path: &str) -> ApiResult<Value> {
        self.request(CloudRequest { method: "GET", path: path.into(), ..Default::default() }).await
    }
    pub async fn post(&self, path: &str, body: Value) -> ApiResult<Value> {
        self.request(CloudRequest { method: "POST", path: path.into(), body: Some(body), ..Default::default() }).await
    }
    pub async fn patch(&self, path: &str, body: Value) -> ApiResult<Value> {
        self.request(CloudRequest { method: "PATCH", path: path.into(), body: Some(body), ..Default::default() }).await
    }
    pub async fn put(&self, path: &str, body: Value) -> ApiResult<Value> {
        self.request(CloudRequest { method: "PUT", path: path.into(), body: Some(body), ..Default::default() }).await
    }
    pub async fn delete(&self, path: &str) -> ApiResult<Value> {
        self.request(CloudRequest { method: "DELETE", path: path.into(), ..Default::default() }).await
    }

    pub fn profile_base_path(&self) -> String {
        match &self.org_id {
            Some(org) => format!("/api/organizations/{}/profiles", js_sys::encode_uri_component(org)),
            None => SETTINGS_PROFILES_PATH.into(),
        }
    }

    pub async fn search_conversations(&self, limit: u32, page_id: Option<&str>) -> ApiResult<Value> {
        let mut q = vec![("limit".to_string(), limit.to_string())];
        if let Some(p) = page_id {
            q.push(("page_id".into(), p.into()));
        }
        q.push(("sort_order".into(), "UPDATED_AT_DESC".into()));
        self.get(&append_params("/api/v1/app-conversations/search", &q)).await
    }

    pub async fn get_conversations(&self, ids: &[String]) -> ApiResult<Value> {
        if ids.is_empty() {
            return Ok(json!([]));
        }
        let q: Vec<(String, String)> = ids.iter().map(|i| ("ids".to_string(), i.clone())).collect();
        self.get(&append_params("/api/v1/app-conversations", &q)).await
    }

    pub async fn get_organizations(&self) -> ApiResult<(Vec<Value>, Option<String>)> {
        let data = self.get("/api/organizations").await?;
        Ok((
            data["items"].as_array().cloned().unwrap_or_default(),
            data["current_org_id"].as_str().map(str::to_string),
        ))
    }
}

/// `activeOrgForBackend`.
pub fn active_org_for_backend(backend: &Backend) -> Option<String> {
    let active = get_active_backend();
    if active.backend.id == backend.id {
        active.org_id
    } else {
        None
    }
}

fn require_cloud_backend(backend: Option<&Backend>) -> ApiResult<Backend> {
    if let Some(b) = backend {
        return Ok(b.clone());
    }
    let active = get_active_backend().backend;
    if !active.is_cloud() {
        return Err(ApiError::plain("Cloud calls require a cloud backend."));
    }
    Ok(active)
}

/// `createCloudClient(backend)`.
pub fn create_cloud_client(backend: Option<&Backend>) -> ApiResult<CloudClient> {
    let target = require_cloud_backend(backend)?;
    let proxy_base = get_agent_server_base_url();
    let proxy_headers = if proxy_base.is_some() { get_agent_server_headers() } else { vec![] };
    let proxy_host = proxy_base.unwrap_or_else(|| target.host.clone());
    Ok(CloudClient {
        host: target.host.trim_end_matches('/').to_string(),
        api_key: target.api_key.clone(),
        org_id: active_org_for_backend(&target),
        timeout_ms: 30_000,
        proxy: Some(CloudProxyTarget {
            host: proxy_host.trim_end_matches('/').to_string(),
            path: "/api/cloud-proxy".into(),
            headers: proxy_headers,
        }),
    })
}

pub fn create_cloud_client_for_runtime(backend: Option<&Backend>) -> ApiResult<CloudClient> {
    let client = create_cloud_client(backend)?;
    if client.proxy.is_none() {
        return Err(no_backend_available_error());
    }
    Ok(client)
}

/// `callCloudProxy(req)`.
pub async fn call_cloud_proxy(backend: &Backend, mut req: CloudRequest) -> ApiResult<Value> {
    let client = if req.host_override.is_some() {
        create_cloud_client_for_runtime(Some(backend))?
    } else {
        create_cloud_client(Some(backend))?
    };
    let org = active_org_for_backend(backend);
    if let Some(o) = &org {
        req.headers.push(("X-Org-Id".into(), o.clone()));
    }
    let result = client.request(req).await;
    if let Err(e) = &result {
        super::organization_suspension::record_organization_suspension(&backend.id, org.as_deref(), e);
    }
    result
}
