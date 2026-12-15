//! Static file serving with SPA fallback and runtime config injection —
//! the `handleStatic` half of `scripts/static-server.mjs`.

use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use flate2::write::GzEncoder;
use flate2::Compression;

use axum::body::Body;
use axum::http::{header, HeaderValue, Method, Response, StatusCode};

use crate::config::Config;

const ASSET_LIKE_EXTENSIONS: &[&str] = &[
    "br", "css", "gif", "gz", "html", "htm", "ico", "jpeg", "jpg", "js", "json", "map", "mjs",
    "mp3", "png", "svg", "ttf", "txt", "wav", "webmanifest", "webp", "woff", "woff2", "xml",
    "wasm",
];

pub struct InjectionOptions {
    pub session_api_key: Option<String>,
    pub auth_required: bool,
    pub runtime_services_info: Option<String>,
    pub lock_to_cloud: Option<String>,
    pub base_path: String,
    pub vscode_base_path: Option<String>,
    pub disable_telemetry: bool,
    /// Mock mode mirrors the original Vite dev server (`import.meta.env.DEV`).
    pub dev_mode: bool,
}

impl InjectionOptions {
    fn needs_runtime_injection(&self) -> bool {
        self.session_api_key.is_some()
            || self.auth_required
            || self.runtime_services_info.is_some()
            || self.lock_to_cloud.is_some()
            || self.vscode_base_path.is_some()
            || self.disable_telemetry
            || self.dev_mode
            || self.base_path != "/"
    }
}

/// `JSON.stringify` + the escapes that keep it safe inside an inline `<script>`.
pub fn serialize_for_inline_script(value: &str) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn make_config_injection_script(o: &InjectionOptions) -> String {
    let mut parts = Vec::new();
    if let Some(key) = &o.session_api_key {
        let key_literal = serialize_for_inline_script(key);
        parts.push(format!("window.__AGENT_CANVAS_SESSION_API_KEY__={key_literal};"));
        parts.push(format!(
            "try{{var _k='openhands-agent-server-config',_c=JSON.parse(localStorage.getItem(_k)||'{{}}');\
             if(_c.sessionApiKey!=={key_literal}){{_c.sessionApiKey={key_literal};\
             localStorage.setItem(_k,JSON.stringify(_c));}}}}catch(e){{}}"
        ));
    }
    if o.auth_required {
        parts.push("window.__AGENT_CANVAS_AUTH_REQUIRED__=true;".into());
    }
    if let Some(info) = &o.runtime_services_info {
        parts.push(format!(
            "window.__AGENT_CANVAS_RUNTIME_SERVICES_INFO__={};",
            serialize_for_inline_script(info)
        ));
    }
    if let Some(lock) = &o.lock_to_cloud {
        parts.push(format!(
            "window.__AGENT_CANVAS_LOCK_TO_CLOUD__={};",
            serialize_for_inline_script(lock)
        ));
    }
    if o.base_path != "/" {
        parts.push(format!(
            "window.__AGENT_CANVAS_BASE_PATH__={};",
            serialize_for_inline_script(&o.base_path)
        ));
    }
    if let Some(vscode) = &o.vscode_base_path {
        parts.push(format!(
            "window.__AGENT_CANVAS_VSCODE_BASE_PATH__={};",
            serialize_for_inline_script(vscode)
        ));
    }
    if o.disable_telemetry {
        parts.push("window.__AGENT_CANVAS_DO_NOT_TRACK__=true;".into());
    }
    if o.dev_mode {
        parts.push("window.__AGENT_CANVAS_DEV__=true;".into());
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("<script>(function(){{{}}}());</script>", parts.join(""))
}

pub struct StaticSite {
    pub dir: PathBuf,
    pub injection: InjectionOptions,
    pub reject_prefixes: Vec<String>,
}

pub fn matches_path_prefix(url: &str, prefix: &str) -> bool {
    url == prefix
        || url.starts_with(&format!("{prefix}/"))
        || url.starts_with(&format!("{prefix}?"))
}

fn looks_like_asset_request(url_path: &str) -> bool {
    let last = url_path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() || last.starts_with('.') => {
            ASSET_LIKE_EXTENSIONS.contains(&ext.to_lowercase().as_str())
        }
        _ => false,
    }
}

fn text_response(status: StatusCode, body: &'static str) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(body))
        .unwrap_or_default()
}

/// True when `Accept-Encoding` advertises `coding` with a non-zero q-value.
fn accepts_encoding(header_value: &str, coding: &str) -> bool {
    header_value.split(',').any(|part| {
        let mut bits = part.split(';');
        let name = bits.next().unwrap_or("").trim();
        if !name.eq_ignore_ascii_case(coding) && name != "*" {
            return false;
        }
        !bits.any(|param| {
            let param = param.trim();
            param
                .strip_prefix("q=")
                .and_then(|q| q.parse::<f32>().ok())
                .is_some_and(|q| q <= 0.0)
        })
    })
}

fn gzip(body: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::with_capacity(body.len() / 4 + 64), Compression::best());
    let _ = encoder.write_all(body);
    encoder.finish().unwrap_or_default()
}

fn cache_control_for(mounted_path: &str) -> &'static str {
    if mounted_path.starts_with("/assets/")
        || mounted_path.starts_with("/pkg/")
        || mounted_path.starts_with("/media/")
    {
        "public, max-age=31536000, immutable"
    } else if mounted_path.starts_with("/locales/") {
        "public, max-age=3600"
    } else {
        "no-cache"
    }
}

impl StaticSite {
    pub fn new(config: &Config, session_api_key: Option<String>, auth_required: bool) -> Self {
        Self {
            dir: config.dir.clone(),
            injection: InjectionOptions {
                session_api_key,
                auth_required,
                runtime_services_info: config.runtime_services_info.clone(),
                lock_to_cloud: config.lock_to_cloud.clone(),
                base_path: config.base_path.clone(),
                vscode_base_path: config.vscode_base_path.clone(),
                disable_telemetry: config.disable_telemetry,
                dev_mode: config.mock,
            },
            reject_prefixes: config.reject_prefixes.clone(),
        }
    }

    fn base_path(&self) -> &str {
        &self.injection.base_path
    }

    fn is_mounted_path(&self, url_path: &str) -> bool {
        let base = self.base_path();
        base == "/" || url_path == base || url_path.starts_with(&format!("{base}/"))
    }

    fn reject_unavailable() -> Response<Body> {
        text_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "Service Unavailable (no backend configured for this route)",
        )
    }

    async fn serve_injected_index_html(
        &self,
        method: &Method,
        accept_encoding: &str,
    ) -> Option<Response<Body>> {
        let content = tokio::fs::read_to_string(self.dir.join("index.html")).await.ok()?;
        // The shell references its assets as `%BASE%/…` so one build can be
        // mounted under any --base-path.
        let base = if self.base_path() == "/" { "" } else { self.base_path() };
        let content = content.replace("%BASE%", base);
        let script = make_config_injection_script(&self.injection);
        let injected = if content.contains("</head>") {
            content.replacen("</head>", &format!("{script}\n</head>"), 1)
        } else if content.contains("</body>") {
            content.replacen("</body>", &format!("{script}\n</body>"), 1)
        } else {
            format!("{script}{content}")
        };
        let (body_bytes, encoding) = if injected.len() > 1024 && accepts_encoding(accept_encoding, "gzip") {
            (gzip(injected.as_bytes()), Some("gzip"))
        } else {
            (injected.into_bytes(), None)
        };
        let len = body_bytes.len();
        let cache = if self.injection.session_api_key.is_some() {
            "no-store"
        } else {
            "no-cache"
        };
        let body = if method == Method::HEAD {
            Body::empty()
        } else {
            Body::from(body_bytes)
        };
        let mut builder = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CONTENT_LENGTH, len)
            .header(header::CACHE_CONTROL, cache)
            .header(header::VARY, "Accept-Encoding");
        if let Some(encoding) = encoding {
            builder = builder.header(header::CONTENT_ENCODING, encoding);
        }
        builder.body(body).ok()
    }

    /// Resolves `mounted_path` under the served directory, refusing traversal.
    fn resolve_file(&self, mounted_path: &str) -> Option<PathBuf> {
        let rel = Path::new(mounted_path.trim_start_matches('/'));
        let mut out = self.dir.clone();
        for comp in rel.components() {
            match comp {
                Component::Normal(c) => out.push(c),
                Component::CurDir => {}
                _ => return None,
            }
        }
        if out.is_dir() {
            out.push("index.html");
        }
        if !out.is_file() {
            return None;
        }
        let canonical_root = std::fs::canonicalize(&self.dir).ok()?;
        let canonical_out = std::fs::canonicalize(&out).ok()?;
        canonical_out
            .starts_with(&canonical_root)
            .then_some(canonical_out)
    }

    async fn serve_file(
        &self,
        path: &Path,
        mounted_path: &str,
        method: &Method,
        accept_encoding: &str,
    ) -> Response<Body> {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let content_type = match path.extension().and_then(|e| e.to_str()) {
            Some("js") | Some("mjs") => "application/javascript; charset=utf-8".to_string(),
            Some("wasm") => "application/wasm".to_string(),
            _ if mime.type_() == "text" => format!("{mime}; charset=utf-8"),
            _ => mime.to_string(),
        };
        // Prefer a build-time precompressed sibling; fall back to the original
        // bytes when the client does not negotiate one.
        let mut encoding = None;
        let mut bytes = None;
        for (coding, suffix) in [("br", ".br"), ("gzip", ".gz")] {
            if accepts_encoding(accept_encoding, coding) {
                let sibling = PathBuf::from(format!("{}{suffix}", path.to_string_lossy()));
                if let Ok(precompressed) = tokio::fs::read(&sibling).await {
                    encoding = Some(coding);
                    bytes = Some(precompressed);
                    break;
                }
            }
        }
        let bytes = match bytes {
            Some(b) => b,
            None => match tokio::fs::read(path).await {
                Ok(b) => b,
                Err(_) => return text_response(StatusCode::NOT_FOUND, "Not Found"),
            },
        };
        let cache = cache_control_for(mounted_path);
        let len = bytes.len();
        let ct_header = HeaderValue::from_str(&content_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
        let mut builder = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, ct_header)
            .header(header::CACHE_CONTROL, cache)
            .header(header::CONTENT_LENGTH, len)
            .header(header::VARY, "Accept-Encoding");
        if let Some(encoding) = encoding {
            builder = builder.header(header::CONTENT_ENCODING, encoding);
        }
        builder
            .body(if method == Method::HEAD {
                Body::empty()
            } else {
                Body::from(bytes)
            })
            .unwrap_or_default()
    }

    pub async fn handle(&self, method: &Method, raw_url: &str, accept_encoding: &str) -> Response<Body> {
        let raw_path = raw_url.split('?').next().unwrap_or("/");
        let Ok(url_path) = percent_encoding::percent_decode_str(raw_path).decode_utf8() else {
            return text_response(StatusCode::BAD_REQUEST, "Bad Request");
        };
        let url_path = url_path.to_string();
        let is_get_or_head = method == Method::GET || method == Method::HEAD;
        let base = self.base_path().to_string();

        if !self.is_mounted_path(&url_path) {
            if self.reject_prefixes.iter().any(|p| matches_path_prefix(&url_path, p)) {
                return Self::reject_unavailable();
            }
            if base != "/" && is_get_or_head && !looks_like_asset_request(&url_path) {
                let query = raw_url.split_once('?').map(|(_, q)| q).unwrap_or("");
                let location = if query.is_empty() {
                    format!("{base}{url_path}")
                } else {
                    format!("{base}{url_path}?{query}")
                };
                return Response::builder()
                    .status(StatusCode::PERMANENT_REDIRECT)
                    .header(header::LOCATION, location)
                    .body(Body::empty())
                    .unwrap_or_default();
            }
            return text_response(StatusCode::NOT_FOUND, "Not Found");
        }


        let mounted_path = if base == "/" {
            url_path.clone()
        } else {
            let suffix = &url_path[base.len()..];
            if suffix.is_empty() {
                "/".to_string()
            } else if suffix.starts_with('/') {
                suffix.to_string()
            } else {
                format!("/{suffix}")
            }
        };

        if self.injection.needs_runtime_injection()
            && is_get_or_head
            && (mounted_path == "/" || mounted_path == "/index.html")
        {
            if let Some(resp) = self.serve_injected_index_html(method, accept_encoding).await {
                return resp;
            }
        }

        if is_get_or_head {
            if let Some(file) = self.resolve_file(&mounted_path) {
                if file.file_name().and_then(|n| n.to_str()) == Some("index.html")
                    && (file.parent() == Some(self.dir.as_path())
                        || std::fs::canonicalize(&self.dir).ok().as_deref() == file.parent())
                {
                    if let Some(resp) = self.serve_injected_index_html(method, accept_encoding).await {
                        return resp;
                    }
                }
                return self.serve_file(&file, &mounted_path, method, accept_encoding).await;
            }
        }

        if self.reject_prefixes.iter().any(|p| matches_path_prefix(&mounted_path, p)) {
            return Self::reject_unavailable();
        }
        if is_get_or_head && !looks_like_asset_request(&mounted_path) {
            if let Some(resp) = self.serve_injected_index_html(method, accept_encoding).await {
                return resp;
            }
        }
        text_response(StatusCode::NOT_FOUND, "Not Found")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_detection() {
        assert!(looks_like_asset_request("/assets/app.css"));
        assert!(looks_like_asset_request("/pkg/canvas_app_bg.wasm"));
        assert!(!looks_like_asset_request("/conversations/abc"));
        assert!(!looks_like_asset_request("/settings/llm"));
    }

    #[test]
    fn prefix_matching_is_segment_aware() {
        assert!(matches_path_prefix("/api", "/api"));
        assert!(matches_path_prefix("/api/x", "/api"));
        assert!(matches_path_prefix("/api?x=1", "/api"));
        assert!(!matches_path_prefix("/apix", "/api"));
    }

    #[test]
    fn injection_script_escapes_html() {
        let o = InjectionOptions {
            session_api_key: Some("</script>".into()),
            auth_required: false,
            runtime_services_info: None,
            lock_to_cloud: None,
            base_path: "/".into(),
            vscode_base_path: None,
            disable_telemetry: false,
            dev_mode: false,
        };
        let s = make_config_injection_script(&o);
        assert!(s.contains("\\u003c/script\\u003e"));
        assert!(!s.contains("</script>\""));
    }
}


