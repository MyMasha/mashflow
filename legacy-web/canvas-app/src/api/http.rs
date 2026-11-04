//! Fetch-based HTTP client — port of `@openhands/typescript-client`'s
//! `HttpClient` (and the subset of axios behaviour the axios-based services
//! rely on).

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use super::error::{ApiError, ApiResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ResponseType {
    #[default]
    Auto,
    Json,
    Text,
    /// Binary body; `HttpResponse.blob` is filled and `data` is `null`.
    Blob,
}

#[derive(Clone, Debug, Default)]
pub enum Body {
    #[default]
    None,
    Json(Value),
    /// Raw `FormData` (multipart uploads).
    FormData(send_wrapper::SendWrapper<web_sys::FormData>),
    /// Raw bytes with their content type.
    Bytes(Vec<u8>, String),
}

#[derive(Clone, Debug, Default)]
pub struct RequestOptions {
    pub params: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub timeout_ms: Option<u32>,
    pub response_type: ResponseType,
    /// Status codes accepted instead of `response.ok`.
    pub acceptable_status_codes: Option<Vec<u16>>,
    pub include_credentials: bool,
    pub abort: Option<send_wrapper::SendWrapper<web_sys::AbortSignal>>,
}

impl RequestOptions {
    pub fn param(mut self, key: &str, value: impl ToString) -> Self {
        self.params.push((key.to_string(), value.to_string()));
        self
    }
    pub fn header(mut self, key: &str, value: impl ToString) -> Self {
        self.headers.push((key.to_string(), value.to_string()));
        self
    }
    pub fn timeout(mut self, ms: u32) -> Self {
        self.timeout_ms = Some(ms);
        self
    }
    pub fn text(mut self) -> Self {
        self.response_type = ResponseType::Text;
        self
    }
    pub fn blob(mut self) -> Self {
        self.response_type = ResponseType::Blob;
        self
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub blob: Option<send_wrapper::SendWrapper<web_sys::Blob>>,
    pub data: Value,
    pub status: u16,
    pub status_text: String,
    pub headers: BTreeMap<String, String>,
}

impl HttpResponse {
    pub fn json<T: DeserializeOwned>(&self) -> ApiResult<T> {
        serde_json::from_value(self.data.clone())
            .map_err(|e| ApiError::plain(format!("Invalid response payload: {e}")))
    }
    pub fn text(&self) -> String {
        match &self.data {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HttpClient {
    pub base_url: String,
    pub api_key: Option<String>,
    pub timeout_ms: u32,
}

/// `new URL(relative, base + "/")` with appended query params.
pub fn build_url(base_url: &str, path: &str, params: &[(String, String)]) -> ApiResult<String> {
    let relative = path.strip_prefix('/').unwrap_or(path);
    let url = web_sys::Url::new_with_base(relative, &format!("{base_url}/"))
        .map_err(|_| ApiError::plain(format!("Invalid URL: {base_url}/{relative}")))?;
    let sp = url.search_params();
    for (k, v) in params {
        sp.append(k, v);
    }
    Ok(url.href())
}

fn js_error_message(err: &JsValue) -> (String, String) {
    let name = js_sys::Reflect::get(err, &"name".into())
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default();
    let message = js_sys::Reflect::get(err, &"message".into())
        .ok()
        .and_then(|v| v.as_string())
        .or_else(|| err.as_string())
        .unwrap_or_default();
    (name, message)
}

impl HttpClient {
    pub fn new(base_url: &str, api_key: Option<String>, timeout_ms: Option<u32>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: api_key.filter(|k| !k.is_empty()),
            timeout_ms: timeout_ms.unwrap_or(60_000),
        }
    }

    pub fn build_url(&self, path: &str, params: &[(String, String)]) -> ApiResult<String> {
        build_url(&self.base_url, path, params)
    }

    pub async fn request(&self, method: Method, path: &str, body: Body, opts: RequestOptions) -> ApiResult<HttpResponse> {
        let url = self.build_url(path, &opts.params)?;
        let headers = web_sys::Headers::new().unwrap();
        let is_form = matches!(body, Body::FormData(_));
        if !is_form {
            let _ = headers.set("Content-Type", "application/json");
        }
        for (k, v) in &opts.headers {
            let _ = headers.set(k, v);
        }
        if let Body::Bytes(_, ct) = &body {
            let _ = headers.set("Content-Type", ct);
        }
        if let Some(key) = &self.api_key {
            let _ = headers.set("X-Session-API-Key", key);
        }
        let init = web_sys::RequestInit::new();
        init.set_method(method.as_str());
        init.set_headers(&headers);
        if opts.include_credentials {
            init.set_credentials(web_sys::RequestCredentials::Include);
        }
        if method != Method::Get {
            match &body {
                Body::None => {}
                Body::Json(v) => {
                    // `if (options.data && …)` — JS falsy bodies are skipped.
                    let falsy = matches!(v, Value::Null | Value::Bool(false))
                        || v.as_str() == Some("")
                        || v.as_f64() == Some(0.0);
                    if !falsy {
                        init.set_body(&JsValue::from_str(&v.to_string()));
                    }
                }
                Body::FormData(fd) => init.set_body(fd.as_ref()),
                Body::Bytes(bytes, _) => {
                    let arr = js_sys::Uint8Array::from(bytes.as_slice());
                    init.set_body(&arr.into());
                }
            }
        }

        let timeout_ms = opts.timeout_ms.unwrap_or(self.timeout_ms);
        let controller = web_sys::AbortController::new().unwrap();
        init.set_signal(Some(&controller.signal()));
        let window = web_sys::window().unwrap();
        let timeout_controller = controller.clone();
        let timeout_cb = wasm_bindgen::closure::Closure::once_into_js(move || {
            let reason = js_sys::Error::new("signal timed out");
            reason.set_name("TimeoutError");
            timeout_controller.abort_with_reason(&reason);
        });
        let timer = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(timeout_cb.unchecked_ref(), timeout_ms as i32)
            .unwrap_or(0);
        // A caller-owned signal aborts the request too.
        let caller_abort = opts.abort.clone();
        let _caller_listener = caller_abort.as_ref().map(|sig| {
            let c = controller.clone();
            let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || c.abort());
            let _ = sig.add_event_listener_with_callback("abort", cb.as_ref().unchecked_ref());
            cb
        });

        let result = JsFuture::from(window.fetch_with_str_and_init(&url, &init)).await;
        window.clear_timeout_with_handle(timer);

        let response: web_sys::Response = match result {
            Ok(r) => r.unchecked_into(),
            Err(err) => {
                let (name, message) = js_error_message(&err);
                if name == "AbortError" || name == "TimeoutError" {
                    if caller_abort.as_ref().is_some_and(|s| s.aborted()) {
                        return Err(ApiError::named("AbortError", message));
                    }
                    return Err(ApiError::Error {
                        name: "Error".into(),
                        message: format!("Request timeout after {timeout_ms}ms"),
                        causes: vec![message],
                    });
                }
                return Err(ApiError::Error {
                    name: "Error".into(),
                    message: format!("Request failed: {message}"),
                    causes: vec![message],
                });
            }
        };

        let status = response.status();
        let status_text = response.status_text();
        let acceptable = match &opts.acceptable_status_codes {
            Some(codes) => codes.contains(&status),
            None => response.ok(),
        };
        let content_type = response.headers().get("content-type").ok().flatten().unwrap_or_default();
        if acceptable && opts.response_type == ResponseType::Blob {
            let blob = match response.blob() {
                Ok(p) => JsFuture::from(p).await.ok().map(|b| b.unchecked_into::<web_sys::Blob>()),
                Err(_) => None,
            };
            return Ok(HttpResponse {
                blob: blob.map(send_wrapper::SendWrapper::new),
                data: Value::Null,
                status,
                status_text,
                headers: BTreeMap::new(),
            });
        }
        let text = match response.text() {
            Ok(p) => JsFuture::from(p).await.ok().and_then(|v| v.as_string()).unwrap_or_default(),
            Err(_) => String::new(),
        };
        if !acceptable {
            let error_content = if content_type.contains("application/json") {
                serde_json::from_str(&text).unwrap_or(Value::Null)
            } else {
                Value::String(text)
            };
            return Err(ApiError::Http {
                status,
                status_text: status_text.clone(),
                message: format!(
                    "HTTP request failed ({status} {status_text}): {}",
                    serde_json::to_string(&error_content).unwrap_or_default()
                ),
                response: error_content,
            });
        }
        let data = match opts.response_type {
            ResponseType::Text | ResponseType::Blob => Value::String(text),
            ResponseType::Json => serde_json::from_str(&text)
                .map_err(|e| ApiError::named("SyntaxError", e.to_string()))?,
            ResponseType::Auto => {
                if content_type.contains("application/json") {
                    serde_json::from_str(&text).map_err(|e| ApiError::named("SyntaxError", e.to_string()))?
                } else {
                    Value::String(text)
                }
            }
        };
        let mut headers_out = BTreeMap::new();
        if let Ok(Some(iter)) = js_sys::try_iter(&response.headers()) {
            for entry in iter.flatten() {
                let pair: js_sys::Array = entry.unchecked_into();
                if let (Some(k), Some(v)) = (pair.get(0).as_string(), pair.get(1).as_string()) {
                    headers_out.insert(k, v);
                }
            }
        }
        Ok(HttpResponse {
            blob: None,
            data,
            status,
            status_text,
            headers: headers_out,
        })
    }

    pub async fn get(&self, path: &str, opts: RequestOptions) -> ApiResult<HttpResponse> {
        self.request(Method::Get, path, Body::None, opts).await
    }
    pub async fn post(&self, path: &str, data: Option<Value>, opts: RequestOptions) -> ApiResult<HttpResponse> {
        self.request(Method::Post, path, data.map(Body::Json).unwrap_or_default(), opts).await
    }
    pub async fn put(&self, path: &str, data: Option<Value>, opts: RequestOptions) -> ApiResult<HttpResponse> {
        self.request(Method::Put, path, data.map(Body::Json).unwrap_or_default(), opts).await
    }
    pub async fn patch(&self, path: &str, data: Option<Value>, opts: RequestOptions) -> ApiResult<HttpResponse> {
        self.request(Method::Patch, path, data.map(Body::Json).unwrap_or_default(), opts).await
    }
    pub async fn delete(&self, path: &str, opts: RequestOptions) -> ApiResult<HttpResponse> {
        self.request(Method::Delete, path, Body::None, opts).await
    }

    pub async fn get_json<T: DeserializeOwned>(&self, path: &str, opts: RequestOptions) -> ApiResult<T> {
        self.get(path, opts).await?.json()
    }
}
