//! Reverse proxy for HTTP and WebSocket traffic — port of `scripts/proxy-utils.mjs`.

use std::time::Duration;

use axum::body::Body;
use axum::extract::ws::{Message as AxumMessage, WebSocket};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, Response, StatusCode};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

const DEFAULT_PROXY_TIMEOUT: Duration = Duration::from_secs(120);
const SERVER_INFO_PATH: &str = "/server_info";

/// Longest-prefix router (`createRouter`).
pub struct Router {
    routes: Vec<(String, String)>,
}

impl Router {
    pub fn new(routes: &std::collections::BTreeMap<String, String>) -> Self {
        let mut routes: Vec<(String, String)> =
            routes.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        routes.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        Self { routes }
    }

    pub fn route(&self, url: &str) -> Option<&str> {
        self.routes
            .iter()
            .find(|(prefix, _)| crate::static_files::matches_path_prefix(url, prefix))
            .map(|(_, backend)| backend.as_str())
    }
}

pub fn is_server_info_request(url: &str) -> bool {
    url.split('?').next() == Some(SERVER_INFO_PATH)
}

fn bad_gateway(message: &str) -> Response<Body> {
    Response::builder()
        .status(StatusCode::BAD_GATEWAY)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(format!("Bad Gateway: {message}")))
        .unwrap_or_default()
}


const HOP_BY_HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "host",
];

pub struct Proxy {
    client: reqwest::Client,
}

impl Proxy {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(DEFAULT_PROXY_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client");
        Self { client }
    }

    fn target_url(target: &str, url: &str) -> Result<reqwest::Url, String> {
        let base = reqwest::Url::parse(target).map_err(|_| "Invalid backend URL".to_string())?;
        if base.scheme() != "http" && base.scheme() != "https" {
            return Err("Invalid backend URL".into());
        }
        let mut joined = base.clone();
        let (path, query) = url.split_once('?').map_or((url, None), |(p, q)| (p, Some(q)));
        let base_path = base.path().trim_end_matches('/');
        joined.set_path(&format!("{base_path}{path}"));
        joined.set_query(query);
        Ok(joined)
    }

    /// `proxy.web(req, res, { target, changeOrigin: true, xfwd: true })`.
    pub async fn proxy_http(
        &self,
        method: Method,
        url: &str,
        headers: &HeaderMap,
        body: Body,
        target: &str,
        client_addr: Option<std::net::SocketAddr>,
        original_host: Option<&str>,
    ) -> Response<Body> {
        let upstream = match Self::target_url(target, url) {
            Ok(u) => u,
            Err(e) => return bad_gateway(&e),
        };
        let mut req = self.client.request(method.clone(), upstream.clone());
        for (name, value) in headers.iter() {
            let n = name.as_str();
            if HOP_BY_HOP.contains(&n)
                || matches!(
                    n,
                    "x-forwarded-for"
                        | "x-forwarded-proto"
                        | "x-forwarded-host"
                        | "x-forwarded-port"
                )
            {
                continue;
            }
            req = req.header(name, value);
        }
        if let Some(addr) = client_addr {
            req = req.header("x-forwarded-for", addr.ip().to_string());
            req = req.header("x-forwarded-port", addr.port().to_string());
        }
        req = req.header("x-forwarded-proto", "http");
        if let Some(host) = original_host {
            req = req.header("x-forwarded-host", host);
        }
        let stream = http_body_util::BodyDataStream::new(body);
        req = req.body(reqwest::Body::wrap_stream(stream));

        match req.send().await {
            Ok(resp) => {
                let mut builder = Response::builder().status(resp.status().as_u16());
                for (name, value) in resp.headers().iter() {
                    if HOP_BY_HOP.contains(&name.as_str()) {
                        continue;
                    }
                    builder = builder.header(name, value);
                }
                builder
                    .body(Body::from_stream(resp.bytes_stream()))
                    .unwrap_or_else(|_| bad_gateway("invalid upstream response"))
            }
            Err(err) => {
                tracing::error!("Proxy error for {url} -> {target}: {err}");
                bad_gateway(&err.to_string())
            }
        }
    }

    /// GET /server_info with `runtime_services` appended (`proxyServerInfoRequest`).
    pub async fn proxy_server_info(
        &self,
        method: Method,
        url: &str,
        headers: &HeaderMap,
        target: &str,
        runtime_services_info: &str,
    ) -> Response<Body> {
        let resp = self
            .proxy_http(method.clone(), url, headers, Body::empty(), target, None, None)
            .await;
        let status = resp.status();
        if !status.is_success() || method == Method::HEAD {
            return resp;
        }
        let (mut parts, body) = resp.into_parts();
        let bytes = match axum::body::to_bytes(body, 1_048_576).await {
            Ok(b) => b,
            Err(e) => return bad_gateway(&e.to_string()),
        };
        let merged = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|mut info| {
                let runtime: serde_json::Value = serde_json::from_str(runtime_services_info).ok()?;
                info.as_object_mut()?.insert("runtime_services".into(), runtime);
                Some(info)
            });
        match merged {
            Some(info) => {
                parts.headers.remove(header::CONTENT_LENGTH);
                parts.headers.remove(header::TRANSFER_ENCODING);
                parts.headers.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json; charset=utf-8"),
                );
                parts
                    .headers
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                Response::from_parts(parts, Body::from(info.to_string()))
            }
            None => {
                tracing::warn!("Could not append runtime_services to {SERVER_INFO_PATH}");
                Response::from_parts(parts, Body::from(bytes))
            }
        }
    }
}

/// Bridges a client WebSocket to the upstream target (`proxy.ws`).
pub async fn bridge_websocket(client: WebSocket, target: String, url: String, headers: HeaderMap) {
    let Ok(base) = url::Url::parse(&target) else {
        return;
    };
    let scheme = if base.scheme() == "https" { "wss" } else { "ws" };
    let base_path = base.path().trim_end_matches('/');
    let host = base.host_str().unwrap_or("127.0.0.1");
    let port = base.port().map(|p| format!(":{p}")).unwrap_or_default();
    let upstream_url = format!("{scheme}://{host}{port}{base_path}{url}");

    let Ok(mut request) = upstream_url.as_str().into_client_request() else {
        return;
    };
    for (name, value) in headers.iter() {
        let n = name.as_str();
        // Let tungstenite generate the handshake headers itself.
        if n.starts_with("sec-websocket-") || HOP_BY_HOP.contains(&n) {
            continue;
        }
        if let Ok(hn) = HeaderName::from_bytes(n.as_bytes()) {
            request.headers_mut().insert(hn, value.clone());
        }
    }
    if let Some(protocols) = headers.get("sec-websocket-protocol") {
        request
            .headers_mut()
            .insert("sec-websocket-protocol", protocols.clone());
    }

    let upstream = match tokio_tungstenite::connect_async(request).await {
        Ok((ws, _)) => ws,
        Err(err) => {
            tracing::error!("WebSocket proxy error for {url} -> {target}: {err}");
            return;
        }
    };

    let (mut up_tx, mut up_rx) = upstream.split();
    let (mut cl_tx, mut cl_rx) = client.split();

    let to_upstream = async {
        while let Some(Ok(msg)) = cl_rx.next().await {
            let out = match msg {
                AxumMessage::Text(t) => tungstenite::Message::Text(t.as_str().into()),
                AxumMessage::Binary(b) => tungstenite::Message::Binary(b),
                AxumMessage::Ping(p) => tungstenite::Message::Ping(p),
                AxumMessage::Pong(p) => tungstenite::Message::Pong(p),
                AxumMessage::Close(_) => break,
            };
            if up_tx.send(out).await.is_err() {
                break;
            }
        }
        let _ = up_tx.close().await;
    };
    let to_client = async {
        while let Some(Ok(msg)) = up_rx.next().await {
            let out = match msg {
                tungstenite::Message::Text(t) => AxumMessage::Text(t.as_str().into()),
                tungstenite::Message::Binary(b) => AxumMessage::Binary(b),
                tungstenite::Message::Ping(p) => AxumMessage::Ping(p),
                tungstenite::Message::Pong(p) => AxumMessage::Pong(p),
                tungstenite::Message::Close(_) => break,
                tungstenite::Message::Frame(_) => continue,
            };
            if cl_tx.send(out).await.is_err() {
                break;
            }
        }
        let _ = cl_tx.close().await;
    };
    tokio::select! {
        _ = to_upstream => {},
        _ = to_client => {},
    }
}
