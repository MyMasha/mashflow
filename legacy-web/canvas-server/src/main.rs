//! `agent-canvas` — serves the Rust/WASM Agent Canvas build, reverse-proxies
//! the Agent Server, and optionally mocks it (`--mock`).

mod config;
mod mock;
mod proxy;
mod static_files;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, FromRequest, Request, State};
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{header, HeaderValue, Response, StatusCode};
use axum::Router;

use crate::config::{apply_session_key_policy, parse_args, Config, Parsed, HELP};
use crate::static_files::{matches_path_prefix, StaticSite};

struct AppState {
    config: Config,
    router: proxy::Router,
    proxy: proxy::Proxy,
    site: StaticSite,
    mock: Option<mock::MockState>,
}

/// Paths the mock Agent Server answers (everything else is static).
fn is_api_path(path: &str) -> bool {
    ["/api", "/server_info", "/sockets", "/alive", "/health"]
        .iter()
        .any(|p| matches_path_prefix(path, p))
}

async fn handle(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request,
) -> Response<Body> {
    let url = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let accept_encoding = req
        .headers()
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let is_upgrade = req
        .headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

    if let Some(target) = state.router.route(&url).map(str::to_string) {
        if is_upgrade {
            let headers = req.headers().clone();
            return match WebSocketUpgrade::from_request(req, &()).await {
                Ok(ws) => {
                    let protocols: Vec<String> = headers
                        .get("sec-websocket-protocol")
                        .and_then(|v| v.to_str().ok())
                        .map(|v| v.split(',').map(|s| s.trim().to_string()).collect())
                        .unwrap_or_default();
                    ws.protocols(protocols)
                        .on_upgrade(move |socket| proxy::bridge_websocket(socket, target, url, headers))
                }
                Err(_) => Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .body(Body::empty())
                    .unwrap_or_default(),
            };

        }
        let no_referrer = state
            .config
            .no_referrer_prefixes
            .iter()
            .any(|p| matches_path_prefix(&url, p));
        let headers = req.headers().clone();
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let mut resp = if let (Some(info), true) = (
            state.config.runtime_services_info.as_deref(),
            proxy::is_server_info_request(&url)
                && (method == axum::http::Method::GET || method == axum::http::Method::HEAD),
        ) {
            state
                .proxy
                .proxy_server_info(method, &url, &headers, &target, info)
                .await
        } else {
            state
                .proxy
                .proxy_http(method, &url, &headers, req.into_body(), &target, Some(addr), host.as_deref())
                .await
        };
        if no_referrer {
            resp.headers_mut()
                .insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
        }
        return resp;
    }

    if let Some(mock) = &state.mock {
        if is_api_path(&path) {
            if is_upgrade {
                // MSW never mocked the event socket; the connection fails just
                // like the original mock-mode dev server.
                return mock::unhandled();
            }
            let query: Vec<(String, String)> = url::form_urlencoded::parse(
                req.uri().query().unwrap_or("").as_bytes(),
            )
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, 64 * 1024 * 1024)
                .await
                .unwrap_or_default();
            let mreq = mock::MockRequest {
                method: &parts.method,
                path: &path,
                query,
                headers: &parts.headers,
                body: &body,
            };
            return match mock.handle(&mreq).await {
                Some(resp) => resp,
                None => mock::unhandled(),
            };
        }
    }

    state.site.handle(&method, &url, &accept_encoding).await
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let argv: Vec<String> = std::env::args().skip(1).collect();
    let config = match parse_args(&argv) {
        Ok(Parsed::Run(c)) => c,
        Ok(Parsed::Help) => {
            println!("{HELP}");
            return;
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };

    let policy = apply_session_key_policy(&config);
    let site = StaticSite::new(&config, policy.session_api_key, policy.auth_required);
    let state = Arc::new(AppState {
        router: proxy::Router::new(&config.routes),
        proxy: proxy::Proxy::new(),
        mock: config.mock.then(mock::MockState::new),
        site,
        config: config.clone(),
    });

    let app = Router::new().fallback(handle).with_state(state);
    let addr = format!("{}:{}", config.host, config.port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Failed to bind {addr}: {e}");
            std::process::exit(1);
        }
    };

    let display_path = if config.base_path == "/" {
        "/".to_string()
    } else {
        format!("{}/", config.base_path)
    };
    println!();
    println!("Static-server + proxy listening on http://{addr}{display_path}");
    println!("  Static dir: {}", config.dir.display());
    println!("  Base path: {}", config.base_path);
    let mut routes: Vec<_> = config.routes.iter().collect();
    routes.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    for (prefix, backend) in routes {
        println!("  {prefix} -> {backend}");
    }
    for prefix in &config.reject_prefixes {
        println!("  {prefix} -> 503 (rejected)");
    }
    if let Some(lock) = &config.lock_to_cloud {
        println!("  Backend setup locked to Cloud: {lock}");
    }
    if config.mock {
        println!("  /api, /server_info -> built-in mock Agent Server");
    }
    println!("  * (default) -> static files + SPA fallback");
    println!();

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("server error");
}

