//! LLM providers and their persisted configuration (`.MashFlow/config.json`).
//! Every supported provider speaks the OpenAI chat-completions dialect.

use std::collections::BTreeMap;
use std::fs;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::store;

pub struct ProviderInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub env_key: &'static str,
}

pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo {
        id: "gemini",
        label: "Gemini (Google)",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        default_model: "gemini-2.5-flash",
        env_key: "GEMINI_API_KEY",
    },
    ProviderInfo {
        id: "claude",
        label: "Claude (Anthropic)",
        base_url: "https://api.anthropic.com/v1",
        default_model: "claude-sonnet-4-5",
        env_key: "ANTHROPIC_API_KEY",
    },
    ProviderInfo {
        id: "chatgpt",
        label: "ChatGPT (OpenAI)",
        base_url: "https://api.openai.com/v1",
        default_model: "gpt-4.1",
        env_key: "OPENAI_API_KEY",
    },
    ProviderInfo {
        id: "deepseek",
        label: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        default_model: "deepseek-chat",
        env_key: "DEEPSEEK_API_KEY",
    },
    ProviderInfo {
        id: "qwen",
        label: "Qwen (Alibaba)",
        base_url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        default_model: "qwen4-max",
        env_key: "DASHSCOPE_API_KEY",
    },
    ProviderInfo {
        id: "kimi",
        label: "Kimi (Moonshot AI)",
        base_url: "https://api.moonshot.ai/v1",
        default_model: "kimi-k2-0711-preview",
        env_key: "MOONSHOT_API_KEY",
    },
    ProviderInfo {
        id: "mimo",
        label: "MiMo (Xiaomi)",
        base_url: "https://api.xiaomimimo.com/v1",
        default_model: "mimo-7b-rl",
        env_key: "MIMO_API_KEY",
    },
    ProviderInfo {
        id: "openrouter",
        label: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        default_model: "deepseek/deepseek-chat",
        env_key: "OPENROUTER_API_KEY",
    },
    ProviderInfo {
        id: "opencode",
        label: "OpenCode",
        base_url: "https://opencode.ai/zen/v1",
        default_model: "qwen3-coder",
        env_key: "OPENCODE_API_KEY",
    },
    ProviderInfo {
        id: "ollama",
        label: "Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        default_model: "qwen2.5-coder:14b",
        env_key: "OLLAMA_API_KEY",
    },
    ProviderInfo {
        id: "local",
        label: "Local",
        base_url: "http://127.0.0.1:8420/v1",
        default_model: "mashstar",
        env_key: "LOCAL_API_KEY",
    },
];

/// Returns `true` for built-in local providers (`ollama`, `local`) that run on the user's
/// machine or LAN without requiring a cloud API key.
pub fn is_local_provider(id: &str) -> bool {
    matches!(id, "ollama" | "local")
}

/// Returns `true` if `base_url` targets loopback or a private LAN host
/// (`localhost`, `127.0.0.0/8`, `0.0.0.0`, `::1`, `*.local`, `192.168.0.0/16`, `10.0.0.0/8`, `172.16.0.0/12`).
pub fn is_local_base_url(base_url: &str) -> bool {
    let lower = base_url.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let without_scheme = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
        .unwrap_or(&lower);
    let authority = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return false;
    }
    if host == "localhost"
        || (host.ends_with(".local")
            && host.len() > ".local".len()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'))
    {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_unspecified(),
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
            }
        };
    }
    false
}

/// Normalizes a user-entered custom base URL:
/// - trims whitespace and trailing slashes
/// - prepends `http://` when no scheme is present (e.g. `127.0.0.1:8420/v1`)
/// - strips accidental trailing endpoint paths (`/chat/completions`, `/completions`, `/models`, `/messages`, `/health`)
pub fn normalize_custom_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let mut clean = with_scheme.trim_end_matches('/').to_string();
    loop {
        let lower = clean.to_ascii_lowercase();
        let strip_len = if lower.ends_with("/chat/completions") {
            Some("/chat/completions".len())
        } else if lower.ends_with("/completions") {
            Some("/completions".len())
        } else if lower.ends_with("/models") {
            Some("/models".len())
        } else if lower.ends_with("/messages") {
            Some("/messages".len())
        } else if lower.ends_with("/health") {
            Some("/health".len())
        } else {
            None
        };
        if let Some(len) = strip_len {
            let new_len = clean.len().saturating_sub(len);
            clean.truncate(new_len);
            clean = clean.trim_end_matches('/').to_string();
        } else {
            break;
        }
    }
    clean
}

/// Derives the `/health` probe URL for a local base URL (e.g. `http://127.0.0.1:8420/v1` -> `http://127.0.0.1:8420/health`).
pub fn local_health_url(base_url: &str) -> String {
    let clean = normalize_custom_base_url(base_url);
    let effective = if clean.is_empty() {
        "http://127.0.0.1:8420".to_string()
    } else {
        clean
    };
    let root = effective
        .strip_suffix("/v1")
        .or_else(|| effective.strip_suffix("/api/v1"))
        .unwrap_or(&effective)
        .trim_end_matches('/');
    format!("{root}/health")
}

/// Detects a local server base URL from environment variables (`LOCAL_BASE_URL`,
/// or `OPENAI_BASE_URL` / `ANTHROPIC_BASE_URL` when pointing to a local/LAN host).
pub fn try_detect_local_env_base_url() -> Option<(String, String)> {
    if let Ok(val) = std::env::var("LOCAL_BASE_URL") {
        let norm = normalize_custom_base_url(&val);
        if !norm.is_empty() {
            return Some((norm, "variable LOCAL_BASE_URL".to_string()));
        }
    }
    for var in ["OPENAI_BASE_URL", "ANTHROPIC_BASE_URL"] {
        if let Ok(val) = std::env::var(var) {
            let norm = normalize_custom_base_url(&val);
            if !norm.is_empty() && is_local_base_url(&norm) {
                return Some((norm, format!("variable {var}")));
            }
        }
    }
    None
}

pub fn provider(id: &str) -> &'static ProviderInfo {
    PROVIDERS
        .iter()
        .find(|p| p.id == id)
        .unwrap_or_else(|| {
            PROVIDERS
                .iter()
                .find(|p| p.id == "deepseek")
                .unwrap_or(&PROVIDERS[0])
        })
}

/// Official web OAuth sign-in / account connection endpoint for each provider.
/// Returns `(auth_url, label_fr)`.
pub fn provider_auth_url(id: &str) -> (&'static str, &'static str) {
    match id {
        "gemini" => (
            "https://accounts.google.com/o/oauth2/v2/auth",
            "Se connecter avec Google (OAuth)",
        ),
        "claude" => (
            "https://claude.ai/oauth/authorize",
            "Se connecter avec Claude (OAuth)",
        ),
        "chatgpt" => (
            "https://auth.openai.com/oauth/authorize",
            "Se connecter avec ChatGPT (OAuth)",
        ),
        "openrouter" => (
            "https://openrouter.ai/auth",
            "Se connecter avec OpenRouter (OAuth)",
        ),
        "deepseek" => (
            "https://platform.deepseek.com/api_keys",
            "Obtenir une clé API DeepSeek",
        ),
        "qwen" => (
            "https://modelstudio.console.alibabacloud.com/?tab=playground#/api-key",
            "Obtenir une clé API Qwen (DashScope)",
        ),
        "kimi" => (
            "https://platform.moonshot.ai/console/api-keys",
            "Obtenir une clé API Kimi (Moonshot)",
        ),
        "mimo" => (
            "https://platform.xiaomimimo.com/#/console/api-keys",
            "Obtenir une clé API Xiaomi MiMo",
        ),
        "opencode" => ("https://opencode.ai/auth", "Se connecter à OpenCode"),
        "ollama" => ("https://ollama.com/download", "Installer Ollama Local"),
        "local" => ("http://127.0.0.1:8420/health", "Vérifier /health Local"),
        _ => ("https://openrouter.ai/auth", "Connexion Compte Web"),
    }
}

/// Official direct API Key console URL for each provider.
/// Returns `(console_url, label_fr)`.
pub fn provider_api_key_url(id: &str) -> (&'static str, &'static str) {
    match id {
        "gemini" => (
            "https://aistudio.google.com/app/apikey",
            "Clé API Google AI Studio",
        ),
        "claude" => (
            "https://console.anthropic.com/settings/keys",
            "Console Clés API Anthropic",
        ),
        "chatgpt" => (
            "https://platform.openai.com/api-keys",
            "Console Clés API OpenAI",
        ),
        "openrouter" => (
            "https://openrouter.ai/settings/keys",
            "Console Clés API OpenRouter",
        ),
        "deepseek" => (
            "https://platform.deepseek.com/api_keys",
            "Console Clés API DeepSeek",
        ),
        "qwen" => (
            "https://modelstudio.console.alibabacloud.com/?tab=playground#/api-key",
            "Console Clés API Qwen (DashScope)",
        ),
        "kimi" => (
            "https://platform.moonshot.ai/console/api-keys",
            "Console Clés API Kimi",
        ),
        "mimo" => (
            "https://platform.xiaomimimo.com/#/console/api-keys",
            "Console Clés API MiMo",
        ),
        "opencode" => ("https://opencode.ai/auth", "Clé API OpenCode"),
        "ollama" => ("https://ollama.com/download", "Installer Ollama Local"),
        "local" => ("http://127.0.0.1:8420/v1/models", "Endpoint /v1/models"),
        _ => ("https://openrouter.ai/settings/keys", "Obtenir une clé API"),
    }
}

/// Returns `true` if `provider_id` supports interactive browser OAuth 2.0 + PKCE sign-in.
pub fn supports_browser_oauth(id: &str) -> bool {
    matches!(id, "gemini" | "claude" | "chatgpt" | "openrouter")
}

/// Opens a URL in the user's default system browser without `cmd.exe` mangling `&` in query strings
/// and without `rundll32.exe url.dll,FileProtocolHandler`'s 260-char (`MAX_PATH`) truncation bug on Windows.
/// Only `http://` and `https://` URLs are accepted.
pub fn open_browser_url(url: &str) {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty()
        || !(lower.starts_with("http://") || lower.starts_with("https://"))
        || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let op: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file: Vec<u16> = std::ffi::OsStr::new(trimmed)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let _ = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            )
        };
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(trimmed).spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(trimmed).spawn();
    }
}

static LAST_CLAUDE_PKCE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
static OAUTH_CANCEL_FLAG: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn cancel_pending_oauth() {
    OAUTH_CANCEL_FLAG.store(true, std::sync::atomic::Ordering::SeqCst);
}

fn generate_pkce_pair() -> (String, String) {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn url_decode(raw: &str) -> String {
    let mut bytes = Vec::with_capacity(raw.len());
    let src = raw.as_bytes();
    let mut i = 0;
    while i < src.len() {
        if src[i] == b'%' && i + 2 < src.len() {
            if let Ok(hex_str) = std::str::from_utf8(&src[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if src[i] == b'+' {
            bytes.push(b' ');
            i += 1;
            continue;
        }
        bytes.push(src[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).to_string()
}

fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        let k = parts.next()?.trim();
        let v = parts.next().unwrap_or("").trim();
        if k == key && !v.is_empty() {
            return Some(url_decode(v));
        }
    }
    None
}

/// Binds both IPv4 (`127.0.0.1`) and IPv6 (`[::1]`) loopback listeners on the same port
/// so `http://localhost:<port>` redirects succeed whether the OS resolves `localhost` to IPv6 or IPv4.
fn bind_oauth_loopback(preferred_port: u16) -> Result<(Vec<std::net::TcpListener>, u16), String> {
    let v4 = if preferred_port > 0 {
        std::net::TcpListener::bind(("127.0.0.1", preferred_port))
            .or_else(|_| std::net::TcpListener::bind("127.0.0.1:0"))
    } else {
        std::net::TcpListener::bind("127.0.0.1:0")
    }
    .map_err(|e| format!("Impossible d'ouvrir le port OAuth local : {e}"))?;

    let port = v4.local_addr().map_err(|e| e.to_string())?.port();
    let _ = v4.set_nonblocking(true);
    let mut listeners = vec![v4];
    if let Ok(v6) = std::net::TcpListener::bind(("::1", port)) {
        let _ = v6.set_nonblocking(true);
        listeners.push(v6);
    }
    Ok((listeners, port))
}

/// Waits on local loopback `TcpListener`(s) for the browser OAuth redirect (`GET /...?code=...`).
fn wait_for_oauth_callback(
    listeners: &[std::net::TcpListener],
    timeout: std::time::Duration,
    provider_label: &str,
    expected_state: Option<&str>,
) -> Result<String, String> {
    use std::io::{Read, Write};
    for l in listeners {
        let _ = l.set_nonblocking(true);
    }
    let started = std::time::Instant::now();
    loop {
        if OAUTH_CANCEL_FLAG.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Connexion OAuth annulée.".to_string());
        }
        if started.elapsed() > timeout {
            return Err(format!(
                "Délai d'attente dépassé pour la connexion {provider_label}."
            ));
        }
        let mut accepted = None;
        for listener in listeners {
            if let Ok((stream, addr)) = listener.accept() {
                accepted = Some((stream, addr));
                break;
            }
        }
        match accepted {
            Some((mut stream, _addr)) => {
                let _ = stream.set_nonblocking(false);
                let _ =
                    stream.set_read_timeout(Some(std::time::Duration::from_millis(2500)));
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("");
                let path_and_query = first_line.split_whitespace().nth(1).unwrap_or("");
                if path_and_query.starts_with("/favicon.ico") {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let escaped_provider = html_escape(provider_label);
                let query = path_and_query.split_once('?').map(|(_, q)| q).unwrap_or("");
                if let Some(err) = extract_query_param(query, "error") {
                    let desc = extract_query_param(query, "error_description")
                        .unwrap_or_else(|| err.clone());
                    let escaped_desc = html_escape(&desc);
                    let html = format!(
                        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>MashFlow OAuth</title></head>\
                        <body style=\"background:#141413;color:#F5F4EF;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;\">\
                        <div style=\"background:#1C1C1A;border:1px solid #3A2525;border-radius:14px;padding:32px 40px;text-align:center;max-width:460px;\">\
                        <h2 style=\"color:#E56B6F;margin:0 0 10px 0;\">Échec de la connexion {escaped_provider}</h2>\
                        <p style=\"color:#A6A49E;font-size:14px;margin:0;\">{escaped_desc}</p>\
                        </div></body></html>"
                    );
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    return Err(format!("OAuth refusé : {desc}"));
                }
                if let Some(code) = extract_query_param(query, "code") {
                    if let Some(expected) = expected_state {
                        let actual_state = extract_query_param(query, "state");
                        if actual_state.as_deref() != Some(expected) {
                            let _ = stream.write_all(
                                b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'\r\nContent-Length: 20\r\nConnection: close\r\n\r\nInvalid OAuth state.",
                            );
                            let _ = stream.flush();
                            continue;
                        }
                    }
                    let html = format!(
                        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>MashFlow — Connecté</title></head>\
                        <body style=\"background:#141413;color:#F5F4EF;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;\">\
                        <div style=\"background:#1C1C1A;border:1px solid #2E2E2B;border-radius:14px;padding:34px 44px;text-align:center;max-width:460px;box-shadow:0 16px 48px rgba(0,0,0,0.45);\">\
                        <div style=\"width:44px;height:44px;border-radius:50%;background:rgba(217,169,91,0.16);color:#D9A95B;display:inline-flex;align-items:center;justify-content:center;font-size:22px;margin-bottom:14px;\">✓</div>\
                        <h2 style=\"color:#F5F4EF;margin:0 0 8px 0;font-size:19px;\">Compte {escaped_provider} connecté à MashFlow</h2>\
                        <p style=\"color:#9E9C96;font-size:13.5px;margin:0;\">Vous pouvez fermer cet onglet et revenir dans l'application MashFlow.</p>\
                        </div></body></html>"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    return Ok(code);
                }
            }
            None => {
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
        }
    }
}

fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

fn generate_oauth_state() -> String {
    // 256-bit random hex state (>= 128 bits entropy) for CSRF protection.
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Official Google Antigravity OAuth 2.0 Client ID (secret is loaded strictly from environment).
const GEMINI_OAUTH_CLIENT_ID: &str =
    "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com";
const GEMINI_LEGACY_CLI_CLIENT_ID: &str =
    "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com";
pub const ANTIGRAVITY_USER_AGENT: &str =
    "antigravity/hub/2.19.1 (aidev_client; os_type=windows; arch=amd64)";
const OPENAI_CODEX_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const CLAUDE_OAUTH_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const CLAUDE_OAUTH_REDIRECT_URI: &str = "https://console.anthropic.com/oauth/code/callback";

fn gemini_oauth_client_id() -> String {
    std::env::var("MASHFLOW_GEMINI_CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| GEMINI_OAUTH_CLIENT_ID.to_string())
}

fn gemini_oauth_client_secret() -> String {
    for key in [
        "MASHFLOW_GEMINI_OAUTH_CLIENT_SECRET",
        "GEMINI_OAUTH_CLIENT_SECRET",
        "MASHFLOW_GEMINI_CLIENT_SECRET",
    ] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim().to_string();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    String::new()
}

fn gemini_legacy_cli_client_secret() -> String {
    for key in [
        "MASHFLOW_GEMINI_LEGACY_CLI_CLIENT_SECRET",
        "GEMINI_LEGACY_CLI_CLIENT_SECRET",
    ] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim().to_string();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    String::new()
}

/// Checks whether a pasted string in the API Key box is an Anthropic OAuth authorization code (`code#state` or callback URL).
pub fn looks_like_claude_oauth_code(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || t.starts_with("sk-ant-") {
        return false;
    }
    if t.contains("console.anthropic.com/oauth/code/callback") && t.contains("code=") {
        return true;
    }
    if let Some((code_part, state_part)) = t.split_once('#') {
        return code_part.len() >= 16
            && state_part.len() >= 8
            && !code_part.contains(' ')
            && !state_part.contains(' ');
    }
    false
}

/// Exchanges a Claude OAuth `code#state` (or callback URL) for an Anthropic API key or OAuth access token.
pub fn exchange_claude_oauth_code(raw_input: &str) -> Result<(String, String), String> {
    let trimmed = raw_input.trim();
    let (code, state_from_input) = if trimmed.contains("code=") {
        let query = trimmed.split_once('?').map(|(_, q)| q).unwrap_or(trimmed);
        let c = extract_query_param(query, "code")
            .ok_or_else(|| "Code OAuth Claude introuvable dans l'URL".to_string())?;
        let s = extract_query_param(query, "state");
        (c, s)
    } else if let Some((c, s)) = trimmed.split_once('#') {
        (c.trim().to_string(), Some(s.trim().to_string()))
    } else {
        (trimmed.to_string(), None)
    };

    let saved_pkce = LAST_CLAUDE_PKCE.lock().ok().and_then(|g| g.clone());
    let (verifier, saved_state) = saved_pkce.ok_or_else(|| {
        "Aucune session OAuth Claude active (state manquant). Relancez la connexion OAuth."
            .to_string()
    })?;
    let provided_state = state_from_input.as_deref().unwrap_or("").trim();
    if provided_state.len() < 32 || provided_state != saved_state {
        return Err("État OAuth Claude invalide (CSRF state mismatch).".to_string());
    }
    if let Ok(mut guard) = LAST_CLAUDE_PKCE.lock() {
        *guard = None;
    }
    let state = saved_state;

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let payload = serde_json::json!({
        "grant_type": "authorization_code",
        "client_id": CLAUDE_OAUTH_CLIENT_ID,
        "code": code,
        "redirect_uri": CLAUDE_OAUTH_REDIRECT_URI,
        "code_verifier": verifier,
        "state": state,
    });

    let mut token_json: Option<Value> = None;
    let mut last_err = "Échec de l'échange du code OAuth Claude".to_string();
    for token_url in [
        "https://console.anthropic.com/v1/oauth/token",
        "https://platform.claude.com/v1/oauth/token",
    ] {
        match client
            .post(token_url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(&payload)
            .send()
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<Value>() {
                    token_json = Some(v);
                    break;
                }
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().unwrap_or_default();
                last_err = format!("HTTP {status}: {}", body.chars().take(180).collect::<String>());
            }
            Err(e) => last_err = e.to_string(),
        }
    }

    let token_val = token_json.ok_or(last_err)?;
    let access_token = token_val
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| "Aucun access_token dans la réponse OAuth Claude".to_string())?
        .to_string();

    // Save to ~/.claude/.credentials.json for compatibility with Claude Code
    if let Some(home) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
    {
        let dir = home.join(".claude");
        let _ = fs::create_dir_all(&dir);
        let creds_path = dir.join(".credentials.json");
        let creds_doc = serde_json::json!({
            "claudeAiOauth": {
                "accessToken": access_token,
                "refreshToken": token_val.get("refresh_token").and_then(Value::as_str).unwrap_or(""),
                "expiresAt": chrono::Utc::now().timestamp_millis()
                    + token_val.get("expires_in").and_then(Value::as_i64).unwrap_or(28800) * 1000,
            }
        });
        if let Ok(s) = serde_json::to_string_pretty(&creds_doc) {
            let _ = fs::write(&creds_path, s);
            restrict_permissions(&creds_path);
        }
    }

    // Try minting a dedicated Anthropic API key via `/api/oauth/claude_cli/create_api_key` if the account allows it
    if let Ok(resp) = client
        .post("https://api.anthropic.com/api/oauth/claude_cli/create_api_key")
        .bearer_auth(&access_token)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .send()
    {
        if resp.status().is_success() {
            if let Ok(v) = resp.json::<Value>() {
                if let Some(raw_key) = v
                    .get("raw_key")
                    .or_else(|| v.get("api_key"))
                    .and_then(Value::as_str)
                {
                    let k = raw_key.trim();
                    if !k.is_empty() {
                        return Ok((k.to_string(), "Compte Claude (Clé OAuth générée)".to_string()));
                    }
                }
            }
        }
    }

    Ok((access_token, "Compte Claude.ai (OAuth 2.0)".to_string()))
}

/// Launches a real OAuth 2.0 + PKCE browser sign-in flow (like Antigravity / Gemini CLI / Codex / Claude Code)
/// and returns `(token, source_label)`. Blocking function intended to be called from a worker thread.
pub fn start_browser_oauth_flow(provider_id: &str) -> Result<(String, String), String> {
    OAUTH_CANCEL_FLAG.store(false, std::sync::atomic::Ordering::SeqCst);
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    match provider_id {
        "gemini" => {
            let (listeners, port) = bind_oauth_loopback(0)?;
            let redirect_uri = format!("http://localhost:{port}/oauth2callback");
            let (verifier, challenge) = generate_pkce_pair();
            let state = generate_oauth_state();
            // Request the exact scopes registered on the Google Antigravity OAuth client.
            let scope = "https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs";
            let client_id = gemini_oauth_client_id();
            let client_secret = gemini_oauth_client_secret();
            let auth_url = format!(
                "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
                url_encode(&client_id),
                url_encode(&redirect_uri),
                url_encode(scope),
                url_encode(&challenge),
                url_encode(&state),
            );
            open_browser_url(&auth_url);
            let code = wait_for_oauth_callback(
                &listeners,
                std::time::Duration::from_secs(180),
                "Google Gemini",
                Some(&state),
            )?;
            let form_body = format!(
                "client_id={}&client_secret={}&code={}&code_verifier={}&grant_type=authorization_code&redirect_uri={}",
                url_encode(&client_id),
                url_encode(&client_secret),
                url_encode(&code),
                url_encode(&verifier),
                url_encode(&redirect_uri),
            );
            let resp = client
                .post("https://oauth2.googleapis.com/token")
                .header("Content-Type", "application/x-www-form-urlencoded")
                .header("Accept", "application/json")
                .body(form_body)
                .send()
                .map_err(|e| format!("Erreur réseau OAuth Google : {e}"))?;
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            if !status.is_success() {
                return Err(format!(
                    "Échec de l'échange OAuth Google ({status}) : {}",
                    text.chars().take(200).collect::<String>()
                ));
            }
            let val: Value = serde_json::from_str(&text)
                .map_err(|e| format!("Réponse JSON Google invalide : {e}"))?;
            let access_token = val
                .get("access_token")
                .and_then(Value::as_str)
                .ok_or_else(|| "Aucun access_token retourné par Google OAuth".to_string())?
                .to_string();

            let user_email = fetch_google_user_email(&client, &access_token);
            let project_id = discover_or_onboard_gemini_project(&client, &access_token);

            // Persist to ~/.gemini/oauth_creds.json (with Antigravity client tag)
            if let Some(home) = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(std::path::PathBuf::from)
            {
                let dir = home.join(".gemini");
                let _ = fs::create_dir_all(&dir);
                let creds_path = dir.join("oauth_creds.json");
                let mut stored = val.clone();
                stored["oauth_client"] = serde_json::json!("antigravity");
                if let Some(expires_in) = val.get("expires_in").and_then(Value::as_i64) {
                    stored["expiry_date"] = serde_json::json!(
                        chrono::Utc::now().timestamp_millis() + expires_in * 1000
                    );
                }
                if !project_id.is_empty() {
                    stored["project_id"] = serde_json::json!(project_id);
                }
                if let Some(ref email) = user_email {
                    stored["email"] = serde_json::json!(email);
                }
                if let Ok(pretty) = serde_json::to_string_pretty(&stored) {
                    if store::atomic_write_str(&creds_path, &pretty).is_ok() {
                        restrict_permissions(&creds_path);
                    }
                }
            }
            let label = match user_email {
                Some(email) if !email.is_empty() => format!("Compte Google ({email})"),
                _ => "Compte Google (OAuth 2.0)".to_string(),
            };
            Ok((access_token, label))
        }
        "chatgpt" => {
            let (listeners, port) = bind_oauth_loopback(1455)?;
            let redirect_uri = format!("http://localhost:{port}/auth/callback");
            let (verifier, challenge) = generate_pkce_pair();
            let state = generate_oauth_state();
            let scope = "openid profile email offline_access";
            let auth_url = format!(
                "https://auth.openai.com/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&id_token_add_organizations=true&codex_cli_simplified_flow=true&originator=codex_cli_rs&state={}",
                url_encode(OPENAI_CODEX_CLIENT_ID),
                url_encode(&redirect_uri),
                url_encode(scope),
                url_encode(&challenge),
                url_encode(&state),
            );
            open_browser_url(&auth_url);
            let code = wait_for_oauth_callback(
                &listeners,
                std::time::Duration::from_secs(180),
                "OpenAI ChatGPT",
                Some(&state),
            )?;
            let form_body = format!(
                "grant_type=authorization_code&client_id={}&code={}&redirect_uri={}&code_verifier={}",
                url_encode(OPENAI_CODEX_CLIENT_ID),
                url_encode(&code),
                url_encode(&redirect_uri),
                url_encode(&verifier),
            );
            let resp = client
                .post("https://auth.openai.com/oauth/token")
                .header("Content-Type", "application/x-www-form-urlencoded")
                .header("Accept", "application/json")
                .body(form_body)
                .send()
                .map_err(|e| format!("Erreur réseau OAuth OpenAI : {e}"))?;
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            if !status.is_success() {
                return Err(format!(
                    "Échec de l'échange OAuth OpenAI ({status}) : {}",
                    text.chars().take(200).collect::<String>()
                ));
            }
            let val: Value = serde_json::from_str(&text)
                .map_err(|e| format!("Réponse JSON OpenAI invalide : {e}"))?;
            let access_token = val
                .get("access_token")
                .and_then(Value::as_str)
                .ok_or_else(|| "Aucun access_token retourné par OpenAI OAuth".to_string())?
                .to_string();

            // Persist to ~/.codex/auth.json
            if let Some(home) = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(std::path::PathBuf::from)
            {
                let dir = home.join(".codex");
                let _ = fs::create_dir_all(&dir);
                let auth_path = dir.join("auth.json");
                let doc = serde_json::json!({
                    "tokens": val,
                    "last_refresh": chrono::Utc::now().to_rfc3339(),
                });
                if let Ok(pretty) = serde_json::to_string_pretty(&doc) {
                    if store::atomic_write_str(&auth_path, &pretty).is_ok() {
                        restrict_permissions(&auth_path);
                    }
                }
            }
            Ok((access_token, "Compte ChatGPT / OpenAI (OAuth 2.0)".to_string()))
        }
        "openrouter" => {
            let (listeners, port) = bind_oauth_loopback(0)?;
            let state = generate_oauth_state();
            let callback_url = format!("http://127.0.0.1:{port}/callback?state={}", url_encode(&state));
            let (verifier, challenge) = generate_pkce_pair();
            let auth_url = format!(
                "https://openrouter.ai/auth?callback_url={}&code_challenge={}&code_challenge_method=S256&state={}",
                url_encode(&callback_url),
                url_encode(&challenge),
                url_encode(&state),
            );
            open_browser_url(&auth_url);
            let code = wait_for_oauth_callback(
                &listeners,
                std::time::Duration::from_secs(180),
                "OpenRouter",
                Some(&state),
            )?;
            let resp = client
                .post("https://openrouter.ai/api/v1/auth/keys")
                .header("Content-Type", "application/json")
                .json(&serde_json::json!({
                    "code": code,
                    "code_verifier": verifier,
                    "code_challenge_method": "S256",
                }))
                .send()
                .map_err(|e| format!("Erreur réseau OAuth OpenRouter : {e}"))?;
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            if !status.is_success() {
                return Err(format!(
                    "Échec de l'échange OAuth OpenRouter ({status}) : {}",
                    text.chars().take(200).collect::<String>()
                ));
            }
            let val: Value = serde_json::from_str(&text)
                .map_err(|e| format!("Réponse JSON OpenRouter invalide : {e}"))?;
            let key = val
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| "Aucune clé retournée par OpenRouter OAuth".to_string())?
                .to_string();
            Ok((key, "Compte OpenRouter (OAuth 2.0)".to_string()))
        }
        "claude" => {
            let initial_clip = arboard::Clipboard::new()
                .ok()
                .and_then(|mut cb| cb.get_text().ok())
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let (verifier, challenge) = generate_pkce_pair();
            let state = generate_oauth_state();
            if let Ok(mut guard) = LAST_CLAUDE_PKCE.lock() {
                *guard = Some((verifier.clone(), state.clone()));
            }
            let scope = "org:create_api_key user:profile user:inference";
            let auth_url = format!(
                "https://claude.ai/oauth/authorize?code=true&client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
                url_encode(CLAUDE_OAUTH_CLIENT_ID),
                url_encode(CLAUDE_OAUTH_REDIRECT_URI),
                url_encode(scope),
                url_encode(&challenge),
                url_encode(&state),
            );
            open_browser_url(&auth_url);

            // Watch clipboard for `<code_part>#<state>` when the user clicks "Copy Code" on the Claude OAuth callback page
            let started = std::time::Instant::now();
            while started.elapsed() < std::time::Duration::from_secs(150) {
                if OAUTH_CANCEL_FLAG.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("Connexion OAuth Claude annulée.".to_string());
                }
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    if let Ok(clip_text) = cb.get_text() {
                        let t = clip_text.trim();
                        if t != initial_clip
                            && t.len() >= 20
                            && t.len() <= 512
                            && looks_like_claude_oauth_code(t)
                        {
                            let _ = cb.set_text(String::new());
                            return exchange_claude_oauth_code(t);
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(650));
            }
            Err("Autorisez l'accès dans le navigateur puis cliquez sur « Copy Code » (ou collez le code dans le champ Clé API).".to_string())
        }
        other => {
            let (url, label) = provider_auth_url(other);
            open_browser_url(url);
            Err(format!("Page de connexion ouverte ({label})."))
        }
    }
}

fn fetch_google_user_email(client: &reqwest::blocking::Client, access_token: &str) -> Option<String> {
    let resp = client
        .get("https://www.googleapis.com/oauth2/v1/userinfo?alt=json")
        .bearer_auth(access_token.trim())
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    val.get("email")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn is_invalid_gemini_project_id(proj: &str) -> bool {
    let t = proj.trim();
    t.is_empty() || t.eq_ignore_ascii_case("rising-fact-p41fc")
}

fn extract_cloud_project_id(val: &Value) -> Option<String> {
    if let Some(s) = val
        .get("cloudaicompanionProject")
        .and_then(Value::as_str)
        .or_else(|| val.pointer("/cloudaicompanionProject/id").and_then(Value::as_str))
        .or_else(|| {
            val.pointer("/response/cloudaicompanionProject/id")
                .and_then(Value::as_str)
        })
        .or_else(|| {
            val.pointer("/response/cloudaicompanionProject")
                .and_then(Value::as_str)
        })
    {
        let t = s.trim().trim_start_matches("projects/");
        if !is_invalid_gemini_project_id(t) {
            return Some(t.to_string());
        }
    }
    None
}

/// Discovers or provisions the user's Cloud Code Assist / Antigravity project (`cloudaicompanionProject`)
/// for personal Google OAuth accounts using `v1internal:loadCodeAssist` and `v1internal:onboardUser`.
pub fn discover_or_onboard_gemini_project(
    client: &reqwest::blocking::Client,
    access_token: &str,
) -> String {
    if let Ok(env_proj) = std::env::var("GOOGLE_CLOUD_PROJECT") {
        let t = env_proj.trim();
        if !is_invalid_gemini_project_id(t) {
            return t.to_string();
        }
    }

    let endpoints = [
        "https://daily-cloudcode-pa.googleapis.com/v1internal",
        "https://cloudcode-pa.googleapis.com/v1internal",
    ];
    let user_agents = [
        (ANTIGRAVITY_USER_AGENT, "ANTIGRAVITY"),
        (
            "antigravity/cli/2.17.0 (aidev_client; os_type=windows; arch=amd64)",
            "ANTIGRAVITY",
        ),
    ];

    for base in endpoints {
        for (ua, ide_type) in user_agents {
            let metadata = serde_json::json!({
                "ideType": ide_type,
                "platform": "PLATFORM_UNSPECIFIED",
                "pluginType": "GEMINI",
            });
            let load_body = serde_json::json!({
                "metadata": metadata,
            });
            let mut tier_id = "free-tier".to_string();
            if let Ok(resp) = client
                .post(format!("{base}:loadCodeAssist"))
                .bearer_auth(access_token.trim())
                .header("Content-Type", "application/json")
                .header("User-Agent", ua)
                .json(&load_body)
                .send()
            {
                if let Ok(val) = resp.json::<Value>() {
                    if let Some(proj) = extract_cloud_project_id(&val) {
                        return proj;
                    }
                    if let Some(cur_tier) = val
                        .pointer("/currentTier/id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                    {
                        tier_id = cur_tier.trim().to_string();
                    } else if let Some(tiers) = val.get("allowedTiers").and_then(Value::as_array) {
                        if let Some(default_tier) = tiers
                            .iter()
                            .find(|t| t.get("isDefault").and_then(Value::as_bool) == Some(true))
                            .or_else(|| tiers.first())
                            .and_then(|t| t.get("id"))
                            .and_then(Value::as_str)
                        {
                            if !default_tier.trim().is_empty() {
                                tier_id = default_tier.trim().to_string();
                            }
                        }
                    }
                }
            }

            let onboard_body = serde_json::json!({
                "tierId": tier_id,
                "metadata": {
                    "ideType": ide_type,
                    "platform": "PLATFORM_UNSPECIFIED",
                    "pluginType": "GEMINI",
                }
            });
            if let Ok(resp) = client
                .post(format!("{base}:onboardUser"))
                .bearer_auth(access_token.trim())
                .header("Content-Type", "application/json")
                .header("User-Agent", ua)
                .json(&onboard_body)
                .send()
            {
                if let Ok(val) = resp.json::<Value>() {
                    if let Some(proj) = extract_cloud_project_id(&val) {
                        return proj;
                    }
                    if let Some(op_name) = val.get("name").and_then(Value::as_str) {
                        let op_clean = op_name.trim().trim_start_matches('/');
                        if !op_clean.is_empty() {
                            for _ in 0..4 {
                                std::thread::sleep(std::time::Duration::from_millis(350));
                                if let Ok(op_resp) = client
                                    .get(format!("{base}/{op_clean}"))
                                    .bearer_auth(access_token.trim())
                                    .header("User-Agent", ua)
                                    .send()
                                {
                                    if let Ok(op_val) = op_resp.json::<Value>() {
                                        if let Some(proj) = extract_cloud_project_id(&op_val) {
                                            return proj;
                                        }
                                        if op_val.get("done").and_then(Value::as_bool) == Some(true)
                                        {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    "bamboo-precept-lgxtn".to_string()
}

/// Ensures the Google OAuth access token (`ya29....`) is fresh (auto-refreshing via `~/.gemini/oauth_creds.json`
/// if expired or within 5 minutes of expiry) and returns `(fresh_access_token, project_id)`.
pub fn ensure_fresh_gemini_oauth_session(current_token: &str) -> (String, String) {
    let mut active_tok = current_token.trim().to_string();
    let mut project_id = String::new();

    if let Some(home) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
    {
        let creds_path = home.join(".gemini").join("oauth_creds.json");
        if let Ok(text) = fs::read_to_string(&creds_path) {
            if let Ok(mut v) = serde_json::from_str::<Value>(&text) {
                if let Some(p) = v
                    .get("project_id")
                    .or_else(|| v.get("cloudaicompanionProject"))
                    .and_then(Value::as_str)
                {
                    let trimmed_p = p.trim();
                    if !is_invalid_gemini_project_id(trimmed_p) {
                        project_id = trimmed_p.to_string();
                    }
                }
                let now_ms = chrono::Utc::now().timestamp_millis();
                let exp_ms = v.get("expiry_date").and_then(Value::as_i64).unwrap_or(0);
                let needs_refresh = exp_ms == 0 || now_ms + 300_000 >= exp_ms;
                if needs_refresh {
                    if let Some(refreshed) = try_refresh_gemini_oauth_token(&creds_path, &v) {
                        active_tok = refreshed.clone();
                        v["access_token"] = serde_json::json!(refreshed);
                    } else if exp_ms == 0 || now_ms < exp_ms {
                        if let Some(stored_tok) = v.get("access_token").and_then(Value::as_str) {
                            let st = stored_tok.trim();
                            if !st.is_empty() {
                                active_tok = st.to_string();
                            }
                        }
                    }
                } else if let Some(stored_tok) = v.get("access_token").and_then(Value::as_str) {
                    let st = stored_tok.trim();
                    if !st.is_empty() {
                        active_tok = st.to_string();
                    }
                }
                if is_invalid_gemini_project_id(&project_id) && !active_tok.is_empty() {
                    if let Ok(client) = reqwest::blocking::Client::builder()
                        .connect_timeout(std::time::Duration::from_secs(10))
                        .timeout(std::time::Duration::from_secs(12))
                        .build()
                    {
                        project_id = discover_or_onboard_gemini_project(&client, &active_tok);
                        if !project_id.is_empty() {
                            v["project_id"] = serde_json::json!(project_id);
                            if let Ok(pretty) = serde_json::to_string_pretty(&v) {
                                if store::atomic_write_str(&creds_path, &pretty).is_ok() {
                                    restrict_permissions(&creds_path);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !active_tok.is_empty() && active_tok != current_token.trim() {
        let mut cfg = LlmConfig::load();
        if cfg.entry_mut("gemini").api_key.trim() != active_tok {
            cfg.entry_mut("gemini").api_key = active_tok.clone();
            cfg.save();
        }
    }

    if is_invalid_gemini_project_id(&project_id) && !active_tok.is_empty() {
        if let Ok(client) = reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(12))
            .build()
        {
            project_id = discover_or_onboard_gemini_project(&client, &active_tok);
        }
    }
    if is_invalid_gemini_project_id(&project_id) {
        project_id = "bamboo-precept-lgxtn".to_string();
    }
    (active_tok, project_id)
}

/// Unconditionally refreshes the stored Google OAuth token in `~/.gemini/oauth_creds.json`
/// using its `refresh_token`, re-discovers the Antigravity project ID, and syncs back to `LlmConfig`.
pub fn force_refresh_gemini_oauth_token() -> Option<(String, String)> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)?;
    let creds_path = home.join(".gemini").join("oauth_creds.json");
    let text = fs::read_to_string(&creds_path).ok()?;
    let mut v: Value = serde_json::from_str(&text).ok()?;
    let refreshed = try_refresh_gemini_oauth_token(&creds_path, &v)?;
    let mut project_id = v
        .get("project_id")
        .or_else(|| v.get("cloudaicompanionProject"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if let Ok(client) = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(12))
        .build()
    {
        let discovered = discover_or_onboard_gemini_project(&client, &refreshed);
        if !discovered.is_empty() {
            project_id = discovered;
            v["access_token"] = serde_json::json!(refreshed);
            v["project_id"] = serde_json::json!(project_id);
            if let Ok(pretty) = serde_json::to_string_pretty(&v) {
                if store::atomic_write_str(&creds_path, &pretty).is_ok() {
                    restrict_permissions(&creds_path);
                }
            }
        }
    }
    if is_invalid_gemini_project_id(&project_id) {
        project_id = "bamboo-precept-lgxtn".to_string();
    }
    let mut cfg = LlmConfig::load();
    cfg.entry_mut("gemini").api_key = refreshed.clone();
    cfg.save();
    Some((refreshed, project_id))
}

/// Refreshes a stored Google OAuth token in `~/.gemini/oauth_creds.json` using its `refresh_token`.
/// Tries the Antigravity OAuth client first, then falls back to the legacy Gemini CLI client if the
/// stored refresh token was minted by an older installation.
fn try_refresh_gemini_oauth_token(creds_path: &std::path::Path, v: &Value) -> Option<String> {
    let refresh_token = v.get("refresh_token").and_then(Value::as_str)?.trim();
    if refresh_token.is_empty() {
        return None;
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;
    let primary_id = gemini_oauth_client_id();
    let primary_secret = gemini_oauth_client_secret();
    let legacy_secret = gemini_legacy_cli_client_secret();
    let candidates = [
        (primary_id.as_str(), primary_secret.as_str()),
        (GEMINI_LEGACY_CLI_CLIENT_ID, legacy_secret.as_str()),
    ];
    for (cid, csec) in candidates {
        let body = format!(
            "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
            url_encode(cid),
            url_encode(csec),
            url_encode(refresh_token),
        );
        let Ok(resp) = client
            .post("https://oauth2.googleapis.com/token")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(fresh) = resp.json::<Value>() else {
            continue;
        };
        let Some(new_tok) = fresh
            .get("access_token")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let mut updated = v.clone();
        updated["access_token"] = serde_json::json!(new_tok);
        if let Some(exp) = fresh.get("expires_in").and_then(Value::as_i64) {
            updated["expiry_date"] =
                serde_json::json!(chrono::Utc::now().timestamp_millis() + exp * 1000);
        }
        if let Ok(pretty) = serde_json::to_string_pretty(&updated) {
            if store::atomic_write_str(creds_path, &pretty).is_ok() {
                restrict_permissions(creds_path);
            }
        }
        return Some(new_tok);
    }
    None
}

/// Detects an API key or CLI session token from environment variables or local CLI configs
/// (`~/.claude/`, `~/.codex/`, `~/.gemini/`). Returns `(key, source_description)`.
pub fn try_detect_cli_or_env_token(id: &str) -> Option<(String, String)> {
    let info = PROVIDERS.iter().find(|p| p.id == id)?;
    if let Ok(val) = std::env::var(info.env_key) {
        let trimmed = val.trim().to_string();
        if !trimmed.is_empty() {
            return Some((trimmed, format!("variable {}", info.env_key)));
        }
    }
    if id == "kimi" {
        if let Ok(val) = std::env::var("KIMI_API_KEY") {
            let t = val.trim().to_string();
            if !t.is_empty() {
                return Some((t, "variable KIMI_API_KEY".to_string()));
            }
        }
    }
    if id == "mimo" {
        if let Ok(val) = std::env::var("XIAOMI_API_KEY") {
            let t = val.trim().to_string();
            if !t.is_empty() {
                return Some((t, "variable XIAOMI_API_KEY".to_string()));
            }
        }
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)?;
    match id {
        "claude" => {
            if let Ok(val) = std::env::var("CLAUDE_API_KEY") {
                let t = val.trim().to_string();
                if !t.is_empty() {
                    return Some((t, "variable CLAUDE_API_KEY".to_string()));
                }
            }
            for rel in [
                ".claude/.credentials.json",
                ".claude/credentials.json",
                ".claude/config.json",
                ".anthropic/config.json",
            ] {
                let p = home.join(rel);
                if let Ok(text) = fs::read_to_string(&p) {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        for ptr in [
                            "/apiKey",
                            "/api_key",
                            "/primaryApiKey",
                            "/claudeAiOauth/accessToken",
                            "/oauthToken",
                        ] {
                            if let Some(tok) = v.pointer(ptr).and_then(Value::as_str) {
                                let t = tok.trim();
                                if !t.is_empty() {
                                    return Some((t.to_string(), format!("Claude Code ({rel})")));
                                }
                            }
                        }
                    }
                }
            }
        }
        "gemini" => {
            if let Ok(val) = std::env::var("GOOGLE_API_KEY") {
                let t = val.trim().to_string();
                if !t.is_empty() {
                    return Some((t, "variable GOOGLE_API_KEY".to_string()));
                }
            }
            for rel in [
                ".gemini/oauth_creds.json",
                ".gemini/settings.json",
                ".config/gemini/config.json",
            ] {
                let p = home.join(rel);
                if let Ok(text) = fs::read_to_string(&p) {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        if rel.ends_with("oauth_creds.json") {
                            let now_ms = chrono::Utc::now().timestamp_millis();
                            let expiry = v.get("expiry_date").and_then(Value::as_i64).unwrap_or(0);
                            if expiry == 0 || now_ms + 300_000 >= expiry {
                                if let Some(refreshed) = try_refresh_gemini_oauth_token(&p, &v) {
                                    return Some((
                                        refreshed,
                                        "Compte Google OAuth (.gemini/oauth_creds.json)".to_string(),
                                    ));
                                }
                                if expiry > 0 && now_ms >= expiry {
                                    continue;
                                }
                            }
                        }
                        for ptr in ["/apiKey", "/api_key", "/geminiApiKey", "/access_token"] {
                            if let Some(tok) = v.pointer(ptr).and_then(Value::as_str) {
                                let t = tok.trim();
                                if !t.is_empty() {
                                    return Some((t.to_string(), format!("Gemini CLI ({rel})")));
                                }
                            }
                        }
                    }
                }
            }
        }
        "chatgpt" => {
            for rel in [".codex/auth.json", ".config/openai/auth.json"] {
                let p = home.join(rel);
                if let Ok(text) = fs::read_to_string(&p) {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        for ptr in [
                            "/OPENAI_API_KEY",
                            "/api_key",
                            "/apiKey",
                            "/tokens/access_token",
                            "/access_token",
                        ] {
                            if let Some(tok) = v.pointer(ptr).and_then(Value::as_str) {
                                let t = tok.trim();
                                if !t.is_empty() {
                                    return Some((t.to_string(), format!("Codex CLI ({rel})")));
                                }
                            }
                        }
                    }
                }
            }
        }
        "qwen" => {
            for var in ["QWEN_API_KEY", "ALIBABA_API_KEY"] {
                if let Ok(val) = std::env::var(var) {
                    let t = val.trim().to_string();
                    if !t.is_empty() {
                        return Some((t, format!("variable {var}")));
                    }
                }
            }
        }
        "local" => {
            if let Ok(val) = std::env::var("STRATA_API_KEY") {
                let t = val.trim().to_string();
                if !t.is_empty() {
                    return Some((t, "variable STRATA_API_KEY".to_string()));
                }
            }
            if let Ok(base) = std::env::var("OPENAI_BASE_URL") {
                if is_local_base_url(&base) {
                    if let Ok(val) = std::env::var("OPENAI_API_KEY") {
                        let t = val.trim().to_string();
                        if !t.is_empty() {
                            return Some((t, "variable OPENAI_API_KEY (local)".to_string()));
                        }
                    }
                }
            }
            if let Ok(base) = std::env::var("ANTHROPIC_BASE_URL") {
                if is_local_base_url(&base) {
                    if let Ok(val) = std::env::var("ANTHROPIC_AUTH_TOKEN") {
                        let t = val.trim().to_string();
                        if !t.is_empty() {
                            return Some((t, "variable ANTHROPIC_AUTH_TOKEN (local)".to_string()));
                        }
                    }
                }
            }
        }
        _ => {}
    }
    None
}

pub fn popular_models(id: &str) -> &'static [&'static str] {
    match id {
        "openrouter" => &[
            "deepseek/deepseek-v4.1",
            "deepseek/deepseek-chat",
            "deepseek/deepseek-r1",
            "qwen/qwen4-max",
            "qwen/qwen4-35b-a3b",
            "qwen/qwen3-coder",
            "LiquidAI/LFM3-1.7B",
            "liquid/lfm-3-1.7b:free",
            "anthropic/claude-opus-4-6",
            "anthropic/claude-sonnet-4-6",
            "google/gemini-3.1-pro-preview",
            "google/gemini-3-flash-preview",
            "google/gemini-2.5-pro",
            "google/gemini-2.5-flash",
            "openai/gpt-5",
            "openai/gpt-4.1",
        ],
        "claude" => &[
            "claude-sonnet-4-6",
            "claude-opus-4-6",
            "claude-sonnet-4-5",
            "claude-opus-4-5",
            "claude-3-7-sonnet-latest",
            "claude-3-5-haiku-latest",
        ],
        "deepseek" => &[
            "deepseek-chat",
            "deepseek-reasoner",
            "deepseek-v4.1",
            "deepseek-flash",
        ],
        "qwen" => &[
            "qwen4-max",
            "qwen4-35b-a3b",
            "qwen3-coder-plus",
            "qwen3.5-plus",
            "qwen-max",
            "qwen-plus",
            "qwen-long",
        ],
        "kimi" => &[
            "kimi-k2-0711-preview",
            "kimi-latest",
            "moonshot-v1-auto",
            "moonshot-v1-128k",
        ],
        "mimo" => &[
            "mimo-7b-rl",
            "mimo-7b-sft",
            "mimo-vl-7b-rl",
        ],
        "gemini" => &[
            "gemini-3.1-pro-preview",
            "gemini-3-pro-preview",
            "gemini-3-flash-preview",
            "gemini-3.1-flash-lite-preview",
            "gemini-2.5-pro",
            "gemini-2.5-flash",
            "gemini-2.5-flash-lite",
            "gemini-2.0-flash",
        ],
        "chatgpt" => &[
            "gpt-5",
            "gpt-4.1",
            "gpt-4.1-mini",
            "o3",
            "o4-mini",
        ],
        "opencode" => &[
            "qwen3-coder",
            "deepseek-v4.1",
            "claude-sonnet-5-5",
            "claude-opus-5-5",
        ],
        "ollama" => &[
            "qwen4:35b-a3b",
            "LiquidAI/LFM3-1.7B",
            "qwen2.5-coder:14b",
            "qwen2.5-coder:7b",
            "deepseek-r1:14b",
            "llama3.3:latest",
            "codellama:latest",
        ],
        "local" => &[
            "mashstar",
            "strata",
            "qwen4-35b-a3b",
            "local-model",
            "qwen2.5-coder:14b",
            "llama3.3:latest",
        ],
        _ => &["deepseek-v4.1"],
    }
}

/// Dynamically discovered token limits for a model served by a specific provider or local runtime
/// (e.g. Strata, Ollama, LM Studio, llama.cpp, vLLM, DashScope/Qwen, OpenRouter, Gemini).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelLimits {
    pub context_window: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderEntry {
    pub api_key: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cached_models: Vec<String>,
    /// Live-discovered context window sizes per model ID (tokens), fetched from the active
    /// provider/software (`/v1/models`, `/props`, `/slots`, `/api/ps`, `/api/show`, `/api/v0/models`, etc.).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_context_limits: BTreeMap<String, u64>,
    /// Live-discovered max output/completion token caps per model ID (when advertised).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_output_limits: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    pub active: String,
    pub providers: BTreeMap<String, ProviderEntry>,
}

impl Default for LlmConfig {
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        for info in PROVIDERS {
            providers.insert(
                info.id.to_string(),
                ProviderEntry {
                    api_key: String::new(),
                    model: info.default_model.to_string(),
                    base_url: String::new(),
                    cached_models: Vec::new(),
                    model_context_limits: BTreeMap::new(),
                    model_output_limits: BTreeMap::new(),
                },
            );
        }
        Self {
            active: "deepseek".into(),
            providers,
        }
    }
}

fn config_path() -> std::path::PathBuf {
    store::data_dir().join("config.json")
}

impl LlmConfig {
    /// Loads `config.json`; on first run imports the LLM settings that the
    /// previous harness stored inside the most recent conversations, or creates
    /// a complete default config for new users.
    pub fn load() -> Self {
        let _ = ensure_secret_key();
        if let Ok(text) = fs::read_to_string(config_path()) {
            if let Ok(mut config) = serde_json::from_str::<Self>(&text) {
                let mut had_plaintext = false;
                let mut decrypt_failed = false;
                for entry in config.providers.values_mut() {
                    if !entry.api_key.is_empty() {
                        if !entry.api_key.starts_with(FERNET_PREFIX) {
                            had_plaintext = true;
                        }
                        if let Some(plain) = reveal_secret(&entry.api_key) {
                            entry.api_key = plain;
                        } else {
                            entry.api_key.clear();
                            decrypt_failed = true;
                        }
                    }
                }
                let added = config.ensure_defaults();
                if (had_plaintext || added) && !decrypt_failed {
                    config.save();
                }
                config.hydrate_runtime_model_limits();
                return config;
            }
        }
        let mut config = import_from_conversations().unwrap_or_default();
        config.ensure_defaults();
        config.save();
        config.hydrate_runtime_model_limits();
        config
    }

    /// Hydrates the process-wide runtime model limits registry from persisted `config.json` entries.
    pub fn hydrate_runtime_model_limits(&self) {
        for (prov_id, entry) in &self.providers {
            for (model_id, &ctx) in &entry.model_context_limits {
                let max_out = entry.model_output_limits.get(model_id).copied();
                record_model_limits(
                    prov_id,
                    model_id,
                    ModelLimits {
                        context_window: ctx,
                        max_output_tokens: max_out,
                    },
                );
            }
        }
    }

    /// Ensures every known provider has an entry with at least a default model.
    pub fn ensure_defaults(&mut self) -> bool {
        let mut changed = false;
        if !PROVIDERS.iter().any(|p| p.id == self.active) {
            self.active = "deepseek".into();
            changed = true;
        }
        for info in PROVIDERS {
            let entry = self.providers.entry(info.id.to_string()).or_insert_with(|| {
                changed = true;
                ProviderEntry {
                    api_key: String::new(),
                    model: info.default_model.to_string(),
                    base_url: String::new(),
                    cached_models: Vec::new(),
                    model_context_limits: BTreeMap::new(),
                    model_output_limits: BTreeMap::new(),
                }
            });
            let prev_len = entry.cached_models.len();
            entry
                .cached_models
                .retain(|m| !m.to_ascii_lowercase().contains("argon"));
            if !entry.cached_models.is_empty() && !is_local_provider(info.id) {
                for &flagship in popular_models(info.id).iter().rev() {
                    if !entry
                        .cached_models
                        .iter()
                        .any(|m| m.eq_ignore_ascii_case(flagship))
                    {
                        entry.cached_models.insert(0, flagship.to_string());
                    }
                }
            }
            if entry.cached_models.len() != prev_len {
                changed = true;
            }
            if entry.model.trim().is_empty()
                || entry.model.to_ascii_lowercase().contains("argon")
            {
                entry.model = info.default_model.to_string();
                changed = true;
            }
        }
        changed
    }

    pub fn save(&self) {
        let path = config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut encrypted = self.clone();
        for entry in encrypted.providers.values_mut() {
            let trimmed = entry.api_key.trim();
            if !trimmed.is_empty() {
                entry.api_key = encrypt_secret(trimmed);
            }
        }
        if let Ok(text) = serde_json::to_string_pretty(&encrypted) {
            if store::atomic_write_str(&path, &text).is_ok() {
                restrict_permissions(&path);
            }
        }
    }

    pub fn info(&self) -> &'static ProviderInfo {
        provider(&self.active)
    }

    pub fn entry_mut(&mut self, id: &str) -> &mut ProviderEntry {
        let default_model = provider(id).default_model.to_string();
        self.providers
            .entry(id.to_string())
            .or_insert_with(|| ProviderEntry {
                api_key: String::new(),
                model: default_model,
                base_url: String::new(),
                cached_models: Vec::new(),
                model_context_limits: BTreeMap::new(),
                model_output_limits: BTreeMap::new(),
            })
    }

    /// Persists dynamically discovered context/output limits for `provider_id` into config and
    /// hydrates the live runtime registry so both engine and UI see them immediately.
    pub fn apply_model_limits(&mut self, provider_id: &str, limits: &BTreeMap<String, ModelLimits>) {
        if limits.is_empty() {
            return;
        }
        let pid = provider_id.trim().to_ascii_lowercase();
        let entry = self.entry_mut(&pid);
        for (model_id, lim) in limits {
            let m = model_id.trim();
            if m.is_empty() || lim.context_window < 512 || lim.context_window > 20_000_000 {
                continue;
            }
            entry.model_context_limits.insert(m.to_string(), lim.context_window);
            if let Some(out) = lim.max_output_tokens {
                if out >= 256 && out <= lim.context_window {
                    entry.model_output_limits.insert(m.to_string(), out);
                }
            }
            record_model_limits(&pid, m, *lim);
        }
    }

    /// Resolves the best-known context window for `(provider_id, model)`:
    /// 1. Live runtime-discovered limits (Strata `/v1/models` & `/props`, Ollama `/api/ps` & `/api/show`,
    ///    LM Studio `/api/v0/models`, llama.cpp `/props`/`/slots`, vLLM `max_model_len`, Qwen/DashScope,
    ///    OpenRouter, Gemini `/v1beta/models`, or HTTP 400 auto-discovery)
    /// 2. Persisted `ProviderEntry.model_context_limits` in `config.json`
    /// 3. Public catalog / built-in model rules & provider fallback
    pub fn context_limit_for(&self, provider_id: &str, model: &str) -> u64 {
        let (eff_prov, eff_model) = split_provider_model_hint(model, provider_id);
        if let Some(lim) = lookup_discovered_limits(&eff_model, &eff_prov) {
            return lim.context_window;
        }
        if let Some(entry) = self.providers.get(&eff_prov) {
            if let Some(&ctx) = lookup_map_case_insensitive(&entry.model_context_limits, &eff_model) {
                if ctx >= 512 {
                    return ctx;
                }
            }
            let norm = normalize_model_id(&eff_model);
            if let Some(&ctx) = lookup_map_case_insensitive(&entry.model_context_limits, &norm) {
                if ctx >= 512 {
                    return ctx;
                }
            }
        }
        context_limit(&eff_model, &eff_prov)
    }

    /// Resolves the discovered max output/completion token limit for `(provider_id, model)`, if known.
    pub fn output_limit_for(&self, provider_id: &str, model: &str) -> Option<u64> {
        let (eff_prov, eff_model) = split_provider_model_hint(model, provider_id);
        if let Some(lim) = lookup_discovered_limits(&eff_model, &eff_prov) {
            if lim.max_output_tokens.is_some() {
                return lim.max_output_tokens;
            }
        }
        if let Some(entry) = self.providers.get(&eff_prov) {
            if let Some(&out) = lookup_map_case_insensitive(&entry.model_output_limits, &eff_model) {
                if out >= 256 {
                    return Some(out);
                }
            }
            let norm = normalize_model_id(&eff_model);
            if let Some(&out) = lookup_map_case_insensitive(&entry.model_output_limits, &norm) {
                if out >= 256 {
                    return Some(out);
                }
            }
        }
        output_limit(&eff_model, &eff_prov)
    }

    /// Returns the dynamically fetched API model list (`cached_models`) if available,
    /// otherwise falls back to `popular_models(id)`.
    pub fn available_models(&self, id: &str) -> Vec<String> {
        let info = provider(id);
        if let Some(entry) = self.providers.get(info.id) {
            if !entry.cached_models.is_empty() {
                return entry.cached_models.clone();
            }
        }
        popular_models(info.id)
            .iter()
            .map(|&s| s.to_string())
            .collect()
    }

    pub fn api_key(&self) -> Option<String> {
        self.api_key_for(&self.active)
    }

    pub fn api_key_for(&self, id: &str) -> Option<String> {
        let info = PROVIDERS.iter().find(|p| p.id == id)?;
        let configured = self
            .providers
            .get(info.id)
            .map(|entry| entry.api_key.trim().to_string())
            .filter(|key| !key.is_empty() && !key.starts_with(FERNET_PREFIX))
            .or_else(|| try_detect_cli_or_env_token(info.id).map(|(k, _)| k));
        if configured.is_some() {
            return configured;
        }
        if info.id == "ollama" {
            return Some("ollama".to_string());
        }
        if info.id == "local" {
            return Some("sk-local".to_string());
        }
        None
    }

    pub fn has_configured_key(&self, id: &str) -> bool {
        let Some(info) = PROVIDERS.iter().find(|p| p.id == id) else {
            return false;
        };
        if is_local_provider(info.id) {
            return true;
        }
        self.providers
            .get(info.id)
            .is_some_and(|e| !e.api_key.trim().is_empty())
            || try_detect_cli_or_env_token(info.id).is_some()
    }

    pub fn model(&self) -> String {
        self.model_for(&self.active)
    }

    pub fn model_for(&self, id: &str) -> String {
        let info = provider(id);
        self.providers
            .get(info.id)
            .map(|entry| entry.model.trim().to_string())
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| info.default_model.to_string())
    }

    pub fn base_url(&self) -> String {
        self.base_url_for(&self.active)
    }

    pub fn base_url_for(&self, id: &str) -> String {
        let Some(info) = PROVIDERS.iter().find(|p| p.id == id) else {
            return String::new();
        };
        self.providers
            .get(info.id)
            .map(|entry| normalize_custom_base_url(&entry.base_url))
            .filter(|url| !url.is_empty())
            .or_else(|| {
                if info.id == "local" {
                    try_detect_local_env_base_url().map(|(url, _)| url)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| info.base_url.to_string())
    }

    /// Resolves `(provider_id, model_id)` for a conversation-scoped model string.
    /// Supports both `"provider:model"` (e.g. `"gemini:gemini-2.5-pro"`) and bare model IDs
    /// (e.g. `"gemini-2.5-pro"`, `"deepseek-chat"`, `"claude-sonnet-4-6"`, `"gpt-4.1"`).
    pub fn resolve_provider_and_model(&self, raw_spec: &str) -> (String, String) {
        let trimmed = raw_spec.trim();
        if trimmed.is_empty() {
            return (self.active.clone(), self.model());
        }
        if let Some((prefix, rest)) = trimmed.split_once(':') {
            let p_trim = prefix.trim();
            let m_trim = rest.trim();
            if !m_trim.is_empty()
                && PROVIDERS
                    .iter()
                    .any(|p| p.id.eq_ignore_ascii_case(p_trim))
            {
                let pid = provider(p_trim).id.to_string();
                return (pid, m_trim.to_string());
            }
        }
        if is_local_provider(&self.active)
            && (self.model_for(&self.active).eq_ignore_ascii_case(trimmed)
                || self
                    .available_models(&self.active)
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(trimmed)))
        {
            return (self.active.clone(), trimmed.to_string());
        }
        let lower = trimmed.to_ascii_lowercase();
        let inferred_provider = if trimmed.contains('/') {
            if self.active == "opencode"
                || self
                    .available_models("opencode")
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(trimmed))
            {
                "opencode"
            } else {
                "openrouter"
            }
        } else if lower.starts_with("gemini") {
            "gemini"
        } else if lower.starts_with("claude") {
            "claude"
        } else if lower.starts_with("gpt-")
            || lower.starts_with("o1")
            || lower.starts_with("o3")
            || lower.starts_with("o4")
            || lower.starts_with("chatgpt-")
            || lower.starts_with("codex-")
        {
            "chatgpt"
        } else if lower.starts_with("deepseek") {
            "deepseek"
        } else if (lower.starts_with("qwen4")
            || lower.starts_with("qwen-max")
            || lower.starts_with("qwen-plus")
            || lower.starts_with("qwen-turbo")
            || lower.starts_with("qwen-long")
            || lower.starts_with("qwen-flash")
            || lower.starts_with("qwen3.5")
            || lower.starts_with("qwen3.6")
            || lower.starts_with("qwen3.7")
            || lower.starts_with("qwen3.8")
            || lower.starts_with("qwq"))
            && !lower.contains(':')
        {
            "qwen"
        } else if lower.starts_with("kimi") || lower.starts_with("moonshot") {
            "kimi"
        } else if lower.starts_with("mimo") {
            "mimo"
        } else if let Some(found) = PROVIDERS.iter().find(|p| {
            popular_models(p.id)
                .iter()
                .any(|m| m.eq_ignore_ascii_case(trimmed))
                || self
                    .available_models(p.id)
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(trimmed))
                || self.model_for(p.id).eq_ignore_ascii_case(trimmed)
        }) {
            found.id
        } else {
            self.active.as_str()
        };
        (inferred_provider.to_string(), trimmed.to_string())
    }

    /// Formats a `(provider_id, model_id)` pair for per-conversation persistence (`meta.json`).
    /// Keeps the bare model ID when `resolve_provider_and_model` unambiguously resolves back to
    /// `provider_id`, or prefixes with `"{provider_id}:"` when needed to disambiguate.
    pub fn format_conversation_model_spec(&self, provider_id: &str, model_id: &str) -> String {
        let m = model_id.trim();
        let p = provider(provider_id).id;
        let (resolved_p, clean_m) = self.resolve_provider_and_model(m);
        if resolved_p == p {
            clean_m
        } else {
            format!("{p}:{clean_m}")
        }
    }

    /// Returns a cloned `LlmConfig` scoped to a specific conversation's model without mutating
    /// other conversations or the global `config.json` on disk.
    pub fn with_conversation_model(&self, conv_model_spec: Option<&str>) -> Self {
        let mut scoped = self.clone();
        if let Some(spec) = conv_model_spec.map(str::trim).filter(|s| !s.is_empty()) {
            let (prov_id, model_id) = self.resolve_provider_and_model(spec);
            scoped.active = prov_id.clone();
            scoped.entry_mut(&prov_id).model = model_id;
        }
        scoped
    }
}

// ── Live Runtime Model Context & Output Limits Registry ────────────────────────────────────────

static MODEL_LIMITS_REGISTRY: std::sync::OnceLock<
    std::sync::RwLock<std::collections::HashMap<(String, String), ModelLimits>>,
> = std::sync::OnceLock::new();

fn limits_registry(
) -> &'static std::sync::RwLock<std::collections::HashMap<(String, String), ModelLimits>> {
    MODEL_LIMITS_REGISTRY
        .get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()))
}

fn lookup_map_case_insensitive<'a>(
    map: &'a BTreeMap<String, u64>,
    key: &str,
) -> Option<&'a u64> {
    if let Some(v) = map.get(key) {
        return Some(v);
    }
    map.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

fn split_provider_model_hint(model: &str, fallback_provider: &str) -> (String, String) {
    let trimmed = model.trim();
    if let Some((prefix, rest)) = trimmed.split_once(':') {
        let p_trim = prefix.trim();
        let m_trim = rest.trim();
        if !m_trim.is_empty()
            && PROVIDERS
                .iter()
                .any(|p| p.id.eq_ignore_ascii_case(p_trim))
        {
            return (p_trim.to_ascii_lowercase(), m_trim.to_string());
        }
    }
    (
        fallback_provider.trim().to_ascii_lowercase(),
        trimmed.to_string(),
    )
}

/// Records dynamically discovered context & output limits for `(provider_id, model)`.
/// Local/Ollama limits stay strictly provider-scoped so a custom local `--context` (e.g. Strata
/// 64K or Ollama 32K) never pollutes cloud models, and cloud catalog limits never override a
/// local runtime's actual loaded context window.
pub fn record_model_limits(provider_id: &str, model: &str, limits: ModelLimits) {
    if limits.context_window < 512 || limits.context_window > 20_000_000 {
        return;
    }
    let prov = provider_id.trim().to_ascii_lowercase();
    let raw_model = model.trim().to_ascii_lowercase();
    if raw_model.is_empty() {
        return;
    }
    let clean_out = limits
        .max_output_tokens
        .filter(|&v| v >= 256 && v <= limits.context_window);
    let clean = ModelLimits {
        context_window: limits.context_window,
        max_output_tokens: clean_out,
    };
    let norm_model = normalize_model_id(&raw_model);
    if let Ok(mut reg) = limits_registry().write() {
        reg.insert((prov.clone(), raw_model.clone()), clean);
        if !norm_model.is_empty() && norm_model != raw_model {
            reg.entry((prov.clone(), norm_model.clone()))
                .and_modify(|existing| {
                    existing.context_window = clean.context_window;
                    if clean.max_output_tokens.is_some() {
                        existing.max_output_tokens = clean.max_output_tokens;
                    }
                })
                .or_insert(clean);
        }
        // Populate global cloud catalog fallback (never from local/ollama runtimes).
        if !prov.is_empty() && !is_local_provider(&prov) && !norm_model.is_empty() {
            reg.entry((String::new(), norm_model))
                .and_modify(|existing| {
                    if existing.context_window == 0 {
                        existing.context_window = clean.context_window;
                    }
                    if existing.max_output_tokens.is_none() && clean.max_output_tokens.is_some() {
                        existing.max_output_tokens = clean.max_output_tokens;
                    }
                })
                .or_insert(clean);
        }
    }
}

/// Records an authoritative runtime context window (e.g. learned from `/props`, `/api/ps`,
/// `/api/v0/models`, or an HTTP 400 error message), preserving any previously known output cap.
pub fn record_runtime_context_limit(provider_id: &str, model: &str, context_window: u64) {
    if !(512..=20_000_000).contains(&context_window) {
        return;
    }
    let prev_out = lookup_discovered_limits(model, provider_id)
        .and_then(|l| l.max_output_tokens)
        .map(|o| o.min(context_window));
    record_model_limits(
        provider_id,
        model,
        ModelLimits {
            context_window,
            max_output_tokens: prev_out,
        },
    );
}

/// Bulk-records discovered model limits for a provider.
pub fn record_provider_model_limits_batch(
    provider_id: &str,
    limits: &BTreeMap<String, ModelLimits>,
) {
    for (model_id, lim) in limits {
        record_model_limits(provider_id, model_id, *lim);
    }
}

/// Looks up live-discovered limits for `(model, provider)` from the runtime registry.
/// Returns `None` when no provider/software metadata has been discovered yet.
pub fn lookup_discovered_limits(model: &str, provider: &str) -> Option<ModelLimits> {
    let (prov, eff_model) = split_provider_model_hint(model, provider);
    let raw_model = eff_model.trim().to_ascii_lowercase();
    if raw_model.is_empty() {
        return None;
    }
    let norm_model = normalize_model_id(&raw_model);
    let reg = limits_registry().read().ok()?;
    if let Some(&lim) = reg.get(&(prov.clone(), raw_model.clone())) {
        return Some(lim);
    }
    if !norm_model.is_empty() {
        if let Some(&lim) = reg.get(&(prov.clone(), norm_model.clone())) {
            return Some(lim);
        }
        // Only fall back to the shared cloud catalog for non-local providers; local runtimes
        // (Strata, Ollama, LM Studio, llama.cpp) configure their own context window per instance.
        if !is_local_provider(&prov) {
            if let Some(&lim) = reg.get(&(String::new(), norm_model)) {
                return Some(lim);
            }
        }
    }
    None
}

/// Context window for a model name, preferring live metadata discovered from the active
/// software/provider before falling back to model-family defaults and provider fallbacks.
pub fn context_limit(model: &str, provider: &str) -> u64 {
    let (eff_prov, eff_model) = split_provider_model_hint(model, provider);
    if let Some(lim) = lookup_discovered_limits(&eff_model, &eff_prov) {
        return lim.context_window;
    }
    let name = eff_model.to_ascii_lowercase();
    let rules: &[(&str, u64)] = &[
        ("deepseek-v4.1", 1_048_576),
        ("deepseek-flash", 1_048_576),
        ("deepseek-v4", 1_048_576),
        ("deepseek", 128_000),
        ("kimi", 131_072),
        ("moonshot", 131_072),
        ("mimo", 131_072),
        ("gemini-1.5", 1_048_576),
        ("gemini", 1_048_576),
        ("gpt-4.1", 1_047_576),
        ("gpt-5", 400_000),
        ("gpt-4o", 128_000),
        ("o3", 200_000),
        ("o4", 200_000),
        ("claude", 200_000),
        ("qwen-long", 10_000_000),
        ("qwen4", 1_048_576),
        ("qwen-4", 1_048_576),
        ("qwen3.8", 1_048_576),
        ("qwen3.7", 1_048_576),
        ("qwen3.6", 1_048_576),
        ("qwen3.5-plus", 1_048_576),
        ("qwen3.5-flash", 1_048_576),
        ("qwen3-coder", 262_144),
        ("qwen3.5", 262_144),
        ("qwen3", 262_144),
        ("qwen", 131_072),
        ("llama", 128_000),
        ("mistral", 128_000),
        ("command", 128_000),
    ];
    for (needle, limit) in rules {
        if name.contains(needle) {
            return *limit;
        }
    }
    match eff_prov.as_str() {
        "gemini" => 1_048_576,
        "qwen" => 1_048_576,
        "claude" => 200_000,
        "chatgpt" => 1_047_576,
        "openrouter" => 200_000,
        "opencode" => 262_144,
        "ollama" | "local" => 128_000,
        _ => 128_000,
    }
}

/// Returns the live-discovered max output token limit for `(model, provider)`, if available.
pub fn output_limit(model: &str, provider: &str) -> Option<u64> {
    lookup_discovered_limits(model, provider).and_then(|l| l.max_output_tokens)
}

/// Estimates a generous, model-aware max output token ceiling (covering both reasoning and final
/// response tokens) when calculating request budgets. Always prefers live-discovered output caps.
pub fn estimated_max_output_tokens(model: &str, provider: &str, effort: &str) -> u64 {
    let ctx = context_limit(model, provider);
    if let Some(out) = output_limit(model, provider) {
        return out.min(ctx);
    }
    let name = model.to_ascii_lowercase();
    let thinking = !matches!(effort, "none");
    let cap = if name.contains("qwen4") || name.contains("qwen-4") || name.contains("qwen3.8") || name.contains("qwen3.7") {
        if thinking { 262_144 } else { 131_072 }
    } else if name.contains("qwen3") {
        if thinking { 65_536 } else { 32_768 }
    } else if name.contains("deepseek-reasoner") || name.contains("deepseek-r1") || name.contains("deepseek-v4") {
        65_536
    } else if name.contains("claude") {
        if thinking { 64_000 } else { 16_384 }
    } else if name.contains("gemini-2.5") || name.contains("gemini-3") {
        65_536
    } else if name.contains("gpt-5") || name.starts_with("o3") || name.starts_with("o4") {
        100_000
    } else if matches!(effort, "high" | "max") {
        65_536
    } else {
        16_384
    };
    cap.min(ctx)
}

/// Canonical, comparable form of a model id as returned by providers.
///
/// Providers echo back many shapes for the *same* model: `openai/gpt-4.1`,
/// `gpt-4.1-2025-04-14`, `anthropic/claude-sonnet-4-6:beta`, `GPT-4.1`. Matching the raw
/// string is what made the price list wrong after selecting a model, so every id is
/// normalized (lowercase, vendor prefix and date/qualifier suffixes removed) before pricing.
pub fn normalize_model_id(model: &str) -> String {
    let mut name = model.trim().to_ascii_lowercase();
    if let Some((prefix, rest)) = name.split_once(':') {
        if !rest.is_empty() && PROVIDERS.iter().any(|p| p.id == prefix.trim()) {
            name = rest.trim().to_string();
        }
    }
    // Strip routing prefixes: "openrouter/anthropic/claude-3.5", "models/gemini-2.5-pro", ...
    for prefix in [
        "openrouter/",
        "openai/",
        "anthropic/",
        "google/",
        "meta-llama/",
        "mistralai/",
        "deepseek/",
        "qwen/",
        "moonshotai/",
        "models/",
        "model/",
    ] {
        while let Some(stripped) = name.strip_prefix(prefix) {
            name = stripped.to_string();
        }
    }
    // Drop OpenRouter-style suffixes: ":free", ":beta", ":nitro", ":online".
    if let Some((head, _)) = name.split_once(':') {
        // Ollama tags ("qwen2.5-coder:14b") are meaningful, provider qualifiers are not.
        let tail_is_qualifier = ["free", "beta", "nitro", "online", "extended", "thinking"]
            .iter()
            .any(|q| name.ends_with(q));
        if tail_is_qualifier {
            name = head.to_string();
        }
    }
    // Drop dated snapshots: "-2025-04-14", "-2024-08-06", "-0613".
    let mut cut: Option<usize> = None;
    for (index, _) in name.match_indices('-') {
        let rest = &name[index + 1..];
        let segment = rest.split('-').next().unwrap_or("");
        let all_digits = !segment.is_empty() && segment.chars().all(|c| c.is_ascii_digit());
        // 4/6/8-digit snapshots, alone at the end or followed by the rest of a date.
        if all_digits && matches!(segment.len(), 4 | 6 | 8) {
            let at_end = segment.len() == rest.len();
            if at_end || rest.as_bytes().get(segment.len()) == Some(&b'-') {
                cut = Some(index);
                break;
            }
        }
    }
    if let Some(index) = cut {
        name.truncate(index);
    }
    name.trim_end_matches('-').to_string()
}

/// Human-friendly display label for a model ID, keeping current generation names accurate.
pub fn display_model_name(model: &str, provider: &str) -> String {
    let raw = model.trim();
    if raw.is_empty() {
        return provider.to_string();
    }
    let norm = normalize_model_id(raw);
    if provider == "ollama" || norm == "ollama" {
        return if norm == "ollama" {
            "Ollama (Local)".to_string()
        } else {
            format!("{raw} (Local)")
        };
    }
    if provider == "local" || norm == "local" {
        return if norm == "local" {
            "Local (URL)".to_string()
        } else {
            format!("{raw} (Local)")
        };
    }
    if norm.contains("claude-opus") || norm.contains("opus-5") || norm.contains("opus-4") {
        return "Claude Opus 5.5".to_string();
    }
    if norm.contains("claude-sonnet") || norm.contains("sonnet-5") || norm.contains("sonnet-4") {
        return "Claude Sonnet 5.5".to_string();
    }
    if norm.contains("claude-haiku") || norm.contains("haiku-5") || norm.contains("haiku-4") {
        return "Claude Haiku 5.5".to_string();
    }
    if norm.contains("deepseek-reasoner") || norm.contains("deepseek-r1") || norm.contains("deepseek-r2") {
        return "DeepSeek R2 / Reasoner".to_string();
    }
    if norm.contains("deepseek-v4")
        || norm.contains("deepseek-flash")
        || norm == "deepseek-chat"
        || norm == "deepseek-v3"
        || (provider == "deepseek" && norm.starts_with("deepseek"))
    {
        return "DeepSeek V4.1".to_string();
    }
    if norm.contains("gemini-3") && norm.contains("pro") {
        return "Gemini 3 Pro".to_string();
    }
    if norm.contains("gemini-2.5-pro") {
        return "Gemini 2.5 Pro".to_string();
    }
    if norm.contains("gemini-2.5-flash") {
        return "Gemini 2.5 Flash".to_string();
    }
    if norm == "gpt-5" || norm.starts_with("gpt-5-") {
        return "GPT-5".to_string();
    }
    if norm == "gpt-4.1" {
        return "GPT-4.1".to_string();
    }
    if norm.contains("qwen4-max") {
        return "Qwen 4 Max".to_string();
    }
    if norm.contains("qwen4-35b") {
        return "Qwen 4 35B-A3B".to_string();
    }
    if norm.contains("qwen3-coder") {
        return "Qwen 3 Coder".to_string();
    }
    raw.to_string()
}

/// Returns `(input_usd_per_1m, cached_usd_per_1m, output_usd_per_1m)` for a given model & provider.
///
/// The model id is normalized first so aliases (`openai/gpt-4.1`, `gpt-4.1-2025-04-14`) hit the
/// right price row instead of falling back to the generic default.
pub fn model_rates(model: &str, provider: &str) -> (f64, f64, f64) {
    let name = normalize_model_id(model);
    if is_local_provider(provider)
        || name.starts_with("llama")
        || name.starts_with("qwen2.5-coder:")
        || name.starts_with("codellama")
        || name.contains(":latest")
    {
        return (0.0, 0.0, 0.0);
    }
    // Ordered from the most specific to the most generic family.
    let table: &[(&[&str], (f64, f64, f64))] = &[
        (
            &["claude-opus-5", "opus-5", "claude-opus", "opus-4"],
            (15.0, 1.50, 75.0),
        ),
        (&["claude-3-opus"], (15.0, 1.50, 75.0)),
        (
            &["claude-haiku-5", "haiku-5", "claude-haiku", "haiku"],
            (0.80, 0.08, 4.00),
        ),
        (
            &[
                "claude-sonnet-5",
                "sonnet-5",
                "claude-sonnet-4",
                "claude-sonnet",
                "claude-3.7-sonnet",
                "claude-3-5-sonnet",
            ],
            (3.00, 0.30, 15.00),
        ),
        (&["claude"], (3.00, 0.30, 15.00)),
        (
            &["deepseek-reasoner", "deepseek-r1", "deepseek-r2"],
            (0.55, 0.14, 2.19),
        ),
        (
            &["deepseek-v4.1", "deepseek-v4", "deepseek-flash", "deepseek"],
            (0.27, 0.07, 1.10),
        ),
        (
            &["gemini-3-pro", "gemini-2.5-pro", "gemini-1.5-pro", "gemini-pro"],
            (1.25, 0.31, 10.0),
        ),
        (
            &["gemini-2.5-flash-lite", "gemini-2.0-flash-lite"],
            (0.075, 0.02, 0.30),
        ),
        (&["gemini"], (0.15, 0.04, 0.60)),
        (
            &["o4-mini", "o3-mini", "gpt-5-mini", "gpt-4.1-mini", "gpt-4o-mini"],
            (0.40, 0.10, 1.60),
        ),
        (&["o1", "o3", "o4"], (2.00, 0.50, 8.00)),
        (&["gpt-5"], (1.25, 0.13, 10.00)),
        (&["gpt-4.1", "gpt-4o"], (2.00, 0.50, 8.00)),
        (&["qwen4-max"], (1.41, 0.14, 4.24)),
        (&["qwen4-35b"], (0.06, 0.003, 0.36)),
        (&["qwen"], (0.30, 0.08, 1.20)),
    ];
    for (needles, rates) in table {
        if needles.iter().any(|needle| name.contains(needle)) {
            return *rates;
        }
    }
    // Unknown proprietary model: keep a conservative estimate rather than "free".
    if provider == "chatgpt" || provider == "claude" || provider == "gemini" || provider == "openrouter" {
        (0.50, 0.12, 1.50)
    } else {
        (0.25, 0.06, 0.80)
    }
}

/// Estimates USD cost for token usage based on model/provider rates per 1M tokens.
pub fn estimate_cost(
    model: &str,
    provider: &str,
    prompt_tokens: u64,
    cached_tokens: u64,
    completion_tokens: u64,
) -> f64 {
    let (in_rate, cache_rate, out_rate) = model_rates(model, provider);
    let uncached_prompt = prompt_tokens.saturating_sub(cached_tokens);
    (uncached_prompt as f64 * in_rate
        + cached_tokens as f64 * cache_rate
        + completion_tokens as f64 * out_rate)
        / 1_000_000.0
}

/// Best-effort detection of the provider behind a base URL (used to price routed calls).
pub fn provider_for_base_url(base_url: &str) -> Option<&'static str> {
    let url = base_url.to_ascii_lowercase();
    if let Some(found) = [
        ("openrouter", "openrouter"),
        ("deepseek", "deepseek"),
        ("dashscope", "qwen"),
        ("aliyuncs.com", "qwen"),
        ("generativelanguage", "gemini"),
        ("anthropic.com", "claude"),
        ("openai.com", "chatgpt"),
        ("opencode", "opencode"),
        ("11434", "ollama"),
        ("ollama", "ollama"),
    ]
    .iter()
    .find(|(needle, _)| url.contains(needle))
    .map(|(_, id)| *id)
    {
        return Some(found);
    }
    if is_local_base_url(&url) {
        return Some("local");
    }
    None
}

pub const FERNET_PREFIX: &str = "gAAAAA";

pub(crate) fn restrict_permissions(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Some(username) = std::env::var_os("USERNAME")
            .and_then(|u| u.into_string().ok())
            .filter(|u| !u.trim().is_empty())
        {
            let grant_arg = format!("{}:F", username.trim());
            let _ = std::process::Command::new("icacls")
                .arg(path)
                .args(["/inheritance:r", "/grant:r", &grant_arg, "/Q"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(0x0800_0000)
                .status();
        }
    }
}

fn machine_entropy_salt() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "mashflow-user".to_string());
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "mashflow-host".to_string());
    format!("mashflow-v2:{user}@{host}")
}

fn derive_machine_bound_secret(raw_key: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(raw_key.trim().as_bytes());
    hasher.update(b":");
    hasher.update(machine_entropy_salt().as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn ensure_secret_key() -> String {
    let path = store::data_dir().join("secret-key.txt");
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let generated = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let tmp = path.with_extension("txt.tmp");
    if let Ok(mut f) = fs::File::create(&tmp) {
        use std::io::Write;
        if f.write_all(generated.as_bytes()).is_ok() {
            let _ = f.sync_all();
            drop(f);
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, &generated);
                let _ = fs::remove_file(&tmp);
            }
            restrict_permissions(&path);
        }
    }
    generated
}

fn encrypt_with(secret_key: &str, plain: &str) -> Option<String> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(secret_key.as_bytes());
    let key = base64::engine::general_purpose::URL_SAFE.encode(digest);
    Some(fernet::Fernet::new(&key)?.encrypt(plain.as_bytes()))
}

/// Decrypts a Fernet token the way the previous harness stored secrets:
/// key = base64(sha256(secret-key text)).
fn decrypt_with(secret_key: &str, token: &str) -> Option<String> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(secret_key.as_bytes());
    let key = base64::engine::general_purpose::URL_SAFE.encode(digest);
    let bytes = fernet::Fernet::new(&key)?.decrypt(token).ok()?;
    String::from_utf8(bytes).ok()
}

pub fn encrypt_secret(value: &str) -> String {
    if value.is_empty() || value.starts_with(FERNET_PREFIX) {
        return value.to_string();
    }
    let secret = ensure_secret_key();
    let bound = derive_machine_bound_secret(secret.trim());
    encrypt_with(&bound, value)
        .or_else(|| encrypt_with(secret.trim(), value))
        .unwrap_or_else(|| value.to_string())
}

/// Plain values pass through; encrypted ones are opened with machine-bound key first,
/// then legacy `secret-key.txt` for backward compatibility.
pub fn reveal_secret(value: &str) -> Option<String> {
    if !value.starts_with(FERNET_PREFIX) {
        return Some(value.to_string());
    }
    let secret = fs::read_to_string(store::data_dir().join("secret-key.txt")).ok()?;
    let bound = derive_machine_bound_secret(secret.trim());
    let decrypted = [bound.as_str(), secret.trim(), secret.as_str()]
        .into_iter()
        .find_map(|candidate| decrypt_with(candidate, value));
    decrypted
}


// ── Provider Circuit Breaker & Persistent Model Catalog Cache (Improvements 44 & 79) ──

#[derive(Clone, Debug, Default)]
pub struct ProviderCircuitState {
    pub consecutive_failures: u32,
    pub opened_until_epoch_ms: u64,
}

static CIRCUIT_BREAKERS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, ProviderCircuitState>>,
> = std::sync::OnceLock::new();

fn circuit_map() -> &'static std::sync::Mutex<std::collections::HashMap<String, ProviderCircuitState>> {
    CIRCUIT_BREAKERS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn record_provider_success(provider_id: &str) {
    if let Ok(mut map) = circuit_map().lock() {
        map.remove(provider_id);
    }
}

pub fn record_provider_failure(provider_id: &str) {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if let Ok(mut map) = circuit_map().lock() {
        let entry = map.entry(provider_id.to_string()).or_default();
        entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
        if entry.consecutive_failures >= 3 {
            // Open circuit for 30s (exponential up to 120s)
            let backoff_ms = (30_000u64.saturating_mul(1 << (entry.consecutive_failures - 3).min(2))).min(120_000);
            entry.opened_until_epoch_ms = now_ms.saturating_add(backoff_ms);
        }
    }
}

pub fn is_provider_circuit_open(provider_id: &str) -> bool {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if let Ok(map) = circuit_map().lock() {
        if let Some(st) = map.get(provider_id) {
            return st.opened_until_epoch_ms > now_ms;
        }
    }
    false
}

/// Saves a fetched model catalog to `<data_dir>/cache/model_catalogs/<provider_id>.json` (Improvement 79).
pub fn save_cached_model_catalog(provider_id: &str, models: &[String]) {
    let safe_id: String = provider_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe_id.is_empty() {
        return;
    }
    let dir = store::data_dir().join("cache").join("model_catalogs");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(format!("{safe_id}.json"));
    let doc = serde_json::json!({
        "fetched_at": chrono::Utc::now().timestamp(),
        "models": models,
    });
    if let Ok(text) = serde_json::to_string(&doc) {
        let _ = fs::write(path, text);
    }
}

/// Loads a cached model catalog if it is younger than `max_age_secs`.
pub fn load_cached_model_catalog(provider_id: &str, max_age_secs: i64) -> Option<Vec<String>> {
    let safe_id: String = provider_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let path = store::data_dir()
        .join("cache")
        .join("model_catalogs")
        .join(format!("{safe_id}.json"));
    let text = fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&text).ok()?;
    let fetched_at = val.get("fetched_at").and_then(Value::as_i64)?;
    if chrono::Utc::now().timestamp().saturating_sub(fetched_at) > max_age_secs {
        return None;
    }
    let arr = val.get("models").and_then(Value::as_array)?;
    Some(
        arr.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
    )
}

fn import_from_conversations() -> Option<LlmConfig> {
    let root = store::data_dir().join("dev_conversations");
    let mut dirs: Vec<_> = fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .collect();
    dirs.sort_by_key(|entry| {
        std::cmp::Reverse(entry.metadata().and_then(|m| m.modified()).ok())
    });
    let mut config = LlmConfig::default();
    let mut imported_any = false;
    for dir in dirs.into_iter().take(8) {
        let Ok(text) = fs::read_to_string(dir.path().join("base_state.json")) else {
            continue;
        };
        let Ok(state) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let Some(llm) = state.get("agent").and_then(|agent| agent.get("llm")) else {
            continue;
        };
        let base_url = llm.get("base_url").and_then(Value::as_str).unwrap_or("");
        let raw_key = llm.get("api_key").and_then(Value::as_str).unwrap_or("");
        let key = reveal_secret(raw_key).unwrap_or_default();
        let Some(id) = provider_for_base_url(base_url) else {
            continue;
        };
        if key.trim().is_empty() || key.starts_with('*') || key.contains("REDACTED") {
            continue;
        }
        let model = llm
            .get("model")
            .and_then(Value::as_str)
            .map(|m| m.rsplit('/').next().unwrap_or(m).to_string())
            .unwrap_or_default();
        let known_model = provider(id).default_model;
        let entry = config.entry_mut(id);
        if entry.api_key.is_empty() {
            entry.api_key = key;
            entry.model = if model.is_empty() {
                known_model.to_string()
            } else {
                model
            };
            if !imported_any {
                config.active = id.to_string();
                imported_any = true;
            }
        }
    }
    imported_any.then_some(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_limit_follows_the_model_name() {
        assert_eq!(context_limit("deepseek-v4.1-flash", "deepseek"), 1_048_576);
        assert_eq!(context_limit("deepseek/deepseek-v4-pro", "openrouter"), 1_048_576);
        assert_eq!(context_limit("deepseek-flash", "deepseek"), 1_048_576);
        assert_eq!(context_limit("deepseek-chat", "deepseek"), 128_000);
        assert_eq!(context_limit("gemini-2.5-flash", "gemini"), 1_048_576);
        assert_eq!(context_limit("gpt-4.1", "chatgpt"), 1_047_576);
        assert_eq!(context_limit("qwen3-coder", "opencode"), 262_144);
        assert_eq!(context_limit("unknown-model", "openrouter"), 200_000);
        assert_eq!(context_limit("unknown-model", "deepseek"), 128_000);
    }

    #[test]
    fn model_ids_are_normalized_before_pricing() {
        // Same model, five different shapes returned by providers/aliases.
        for alias in [
            "gpt-4.1",
            "openai/gpt-4.1",
            "GPT-4.1",
            "gpt-4.1-2025-04-14",
            " gpt-4.1 ",
        ] {
            assert_eq!(normalize_model_id(alias), "gpt-4.1", "alias {alias}");
        }
        assert_eq!(
            normalize_model_id("anthropic/claude-sonnet-4-6"),
            "claude-sonnet-4-6"
        );
        assert_eq!(
            normalize_model_id("google/gemini-2.5-pro:free"),
            "gemini-2.5-pro"
        );
        // Ollama tags stay untouched (the tag *is* part of the model identity).
        assert_eq!(normalize_model_id("qwen2.5-coder:14b"), "qwen2.5-coder:14b");
    }

    #[test]
    fn selecting_a_model_changes_the_price_row() {
        // Regression: every alias used to fall back to the generic default rate, so the
        // displayed price did not change when the user selected another model.
        let opus = model_rates("claude-opus-5-5", "chatgpt");
        let sonnet = model_rates("claude-sonnet-5-5", "chatgpt");
        let haiku = model_rates("claude-haiku-5-5", "chatgpt");
        let deepseek = model_rates("deepseek-v4.1", "deepseek");
        let gpt = model_rates("openai/gpt-4.1-2025-04-14", "chatgpt");
        assert!(opus.2 > sonnet.2, "opus 5.5 must be pricier than sonnet 5.5");
        assert!(sonnet.2 > haiku.2, "sonnet 5.5 must be pricier than haiku 5.5");
        assert!(gpt.2 > haiku.2, "gpt-4.1 must be pricier than haiku");
        assert_eq!(deepseek, (0.27, 0.07, 1.10));
        assert_ne!(opus, gpt);
        assert_eq!(
            display_model_name("claude-opus-5-5", "anthropic"),
            "Claude Opus 5.5"
        );
        assert_eq!(
            display_model_name("deepseek-v4.1", "deepseek"),
            "DeepSeek V4.1"
        );
        assert_eq!(
            display_model_name("deepseek-flash", "deepseek"),
            "DeepSeek V4.1"
        );
    }

    #[test]
    fn local_models_are_free() {
        assert_eq!(model_rates("qwen2.5-coder:14b", "ollama"), (0.0, 0.0, 0.0));
        assert_eq!(model_rates("llama3.3:latest", "ollama"), (0.0, 0.0, 0.0));
        assert_eq!(model_rates("codellama", "ollama"), (0.0, 0.0, 0.0));
        assert_eq!(model_rates("mashstar", "local"), (0.0, 0.0, 0.0));
        assert_eq!(model_rates("claude-sonnet-4-6", "local"), (0.0, 0.0, 0.0));
    }

    #[test]
    fn local_provider_supports_arbitrary_local_urls_and_defaults() {
        let mut cfg = LlmConfig::default();
        assert_eq!(provider("local").id, "local");
        assert_eq!(provider("local").label, "Local");
        assert_eq!(cfg.base_url_for("local"), "http://127.0.0.1:8420/v1");
        assert_eq!(cfg.model_for("local"), "mashstar");
        assert_eq!(cfg.api_key_for("local").as_deref(), Some("sk-local"));
        assert!(cfg.has_configured_key("local"));
        assert!(is_local_provider("local"));
        assert!(is_local_provider("ollama"));
        assert!(!is_local_provider("deepseek"));

        // Custom URL normalization for arbitrary local endpoints
        assert_eq!(
            normalize_custom_base_url("http://127.0.0.1:8420/v1/"),
            "http://127.0.0.1:8420/v1"
        );
        assert_eq!(
            normalize_custom_base_url("127.0.0.1:8420/v1/chat/completions"),
            "http://127.0.0.1:8420/v1"
        );
        assert_eq!(
            normalize_custom_base_url("http://192.168.1.42:1234/v1/models"),
            "http://192.168.1.42:1234/v1"
        );
        assert_eq!(
            local_health_url("http://127.0.0.1:8420/v1"),
            "http://127.0.0.1:8420/health"
        );

        assert!(is_local_base_url("http://127.0.0.1:8420/v1"));
        assert!(is_local_base_url("http://localhost:8080/v1"));
        assert!(is_local_base_url("http://192.168.1.20:8420/v1"));
        assert!(is_local_base_url("http://10.0.0.5:8000/v1"));
        assert!(is_local_base_url("http://172.16.0.10:8000/v1"));
        assert!(!is_local_base_url("https://api.openai.com/v1"));
        assert!(!is_local_base_url("https://api.deepseek.com/v1"));

        assert_eq!(provider_for_base_url("http://127.0.0.1:8420/v1"), Some("local"));
        assert_eq!(provider_for_base_url("http://127.0.0.1:11434/v1"), Some("ollama"));

        cfg.entry_mut("local").base_url = "127.0.0.1:9000/v1/".into();
        cfg.entry_mut("local").api_key = "sk-custom-local".into();
        assert_eq!(cfg.base_url_for("local"), "http://127.0.0.1:9000/v1");
        assert_eq!(cfg.api_key_for("local").as_deref(), Some("sk-custom-local"));
        assert_eq!(
            cfg.resolve_provider_and_model("local:mashstar"),
            ("local".to_string(), "mashstar".to_string())
        );
    }

    #[test]
    fn cost_uses_cached_tokens_rate() {
        let (in_rate, cache_rate, out_rate) = model_rates("claude-opus-4-6", "chatgpt");
        let with_cache = estimate_cost("claude-opus-4-6", "chatgpt", 1_000_000, 1_000_000, 0);
        let without_cache = estimate_cost("claude-opus-4-6", "chatgpt", 1_000_000, 0, 0);
        assert!((with_cache - cache_rate).abs() < 1e-9);
        assert!((without_cache - in_rate).abs() < 1e-9);
        assert!((out_rate - 75.0).abs() < 1e-9);
    }

    #[test]
    fn decrypts_tokens_made_with_the_derived_key() {
        let secret = "0123456789abcdef";
        let token = encrypt_with(secret, "sk-test").unwrap();
        assert!(token.starts_with(FERNET_PREFIX));
        assert_eq!(decrypt_with(secret, &token).as_deref(), Some("sk-test"));
        assert_eq!(decrypt_with("other-key", &token), None);
    }

    #[test]
    fn plain_values_pass_through() {
        assert_eq!(reveal_secret("sk-plain").as_deref(), Some("sk-plain"));
    }

    #[test]
    fn default_config_populates_all_providers() {
        let cfg = LlmConfig::default();
        for p in PROVIDERS {
            assert!(cfg.providers.contains_key(p.id));
            assert_eq!(cfg.model_for(p.id), p.default_model);
        }
    }

    #[test]
    fn oauth_endpoints_use_web_account_signin_urls() {
        let (gemini_url, _) = provider_auth_url("gemini");
        assert_eq!(gemini_url, "https://accounts.google.com/o/oauth2/v2/auth");
        let (claude_url, _) = provider_auth_url("claude");
        assert_eq!(claude_url, "https://claude.ai/oauth/authorize");
        let (gpt_url, _) = provider_auth_url("chatgpt");
        assert_eq!(gpt_url, "https://auth.openai.com/oauth/authorize");
        let (or_url, _) = provider_auth_url("openrouter");
        assert_eq!(or_url, "https://openrouter.ai/auth");

        assert!(supports_browser_oauth("gemini"));
        assert!(supports_browser_oauth("claude"));
        assert!(supports_browser_oauth("chatgpt"));
        assert!(supports_browser_oauth("openrouter"));

        assert!(looks_like_claude_oauth_code(
            "AbCdEfGhIjKlMnOpQrStUvWxYz012345#9876543210fedcba"
        ));
        assert!(!looks_like_claude_oauth_code("sk-ant-api03-123456#abcdef"));
    }

    #[test]
    fn is_local_base_url_uses_ip_parsing_and_rejects_spoofed_domains() {
        assert!(!is_local_base_url("https://10.attacker.com/v1"));
        assert!(!is_local_base_url("http://192.168.evil.example/v1"));
        assert!(!is_local_base_url("https://172.16.attacker.com/v1"));
        assert!(is_local_base_url("http://127.0.0.2:8080/v1"));
        assert!(is_local_base_url("http://127.0.0.1:8420/v1"));
        assert!(is_local_base_url("http://[::1]:11434/v1"));
        assert!(is_local_base_url("http://localhost:8000/v1"));
        assert!(is_local_base_url("http://mybox.local:8080/v1"));
    }

    #[test]
    fn unknown_provider_never_leaks_deepseek_api_key_or_base_url() {
        let mut cfg = LlmConfig::default();
        cfg.entry_mut("deepseek").api_key = "sk-deepseek-secret-key-1234567890".into();
        assert_eq!(
            cfg.api_key_for("deepseek").as_deref(),
            Some("sk-deepseek-secret-key-1234567890")
        );
        assert_eq!(cfg.api_key_for("groq"), None);
        assert_eq!(cfg.api_key_for("openai"), None);
        assert!(!cfg.has_configured_key("groq"));
        assert_eq!(cfg.base_url_for("groq"), "");
    }

    #[test]
    fn resolve_provider_and_model_preserves_local_provider_with_slash_model() {
        let mut cfg = LlmConfig::default();
        cfg.active = "local".to_string();
        cfg.entry_mut("local").model = "Qwen/Qwen2.5-Coder-14B".to_string();
        assert_eq!(
            cfg.resolve_provider_and_model("Qwen/Qwen2.5-Coder-14B"),
            ("local".to_string(), "Qwen/Qwen2.5-Coder-14B".to_string())
        );

        cfg.entry_mut("local").model = "mashstar".to_string();
        cfg.entry_mut("local").cached_models = vec!["Qwen/Qwen2.5-Coder-14B".to_string()];
        assert_eq!(
            cfg.resolve_provider_and_model("Qwen/Qwen2.5-Coder-14B"),
            ("local".to_string(), "Qwen/Qwen2.5-Coder-14B".to_string())
        );
    }

    #[test]
    fn oauth_html_escape_escapes_special_characters() {
        assert_eq!(
            html_escape("<script>alert(\"x\" & 'y')</script>"),
            "&lt;script&gt;alert(&quot;x&quot; &amp; &#x27;y&#x27;)&lt;/script&gt;"
        );
    }

    #[test]
    fn qwen_provider_and_dynamic_model_limits_isolate_local_from_cloud() {
        let mut cfg = LlmConfig::default();
        assert_eq!(provider("qwen").id, "qwen");
        assert_eq!(provider("qwen").default_model, "qwen4-max");
        assert_eq!(
            provider_for_base_url("https://dashscope-intl.aliyuncs.com/compatible-mode/v1"),
            Some("qwen")
        );
        assert_eq!(
            provider_for_base_url("https://dashscope.aliyuncs.com/compatible-mode/v1"),
            Some("qwen")
        );
        assert_eq!(context_limit("qwen4-max", "qwen"), 1_048_576);
        assert_eq!(context_limit("qwen-long", "qwen"), 10_000_000);
        assert_eq!(context_limit("qwen3-coder", "opencode"), 262_144);

        // Record a local Strata server limit for a unique test model name so global registry tests stay isolated
        let local_model = "test-strata-qwen4-35b-a3b-ctx";
        let mut local_limits = BTreeMap::new();
        local_limits.insert(
            local_model.to_string(),
            ModelLimits {
                context_window: 65_536,
                max_output_tokens: Some(32_768),
            },
        );
        cfg.apply_model_limits("local", &local_limits);

        // Local provider sees the real server limit (65K), NOT Qwen cloud's 1M default!
        assert_eq!(cfg.context_limit_for("local", local_model), 65_536);
        assert_eq!(cfg.output_limit_for("local", local_model), Some(32_768));
        // Cloud Qwen provider must NOT be polluted by the local 65K limit
        assert_eq!(cfg.context_limit_for("qwen", local_model), 1_048_576);

        // Runtime HTTP 400 auto-learning overrides the limit immediately
        let learned_model = "test-runtime-learned-strata-model";
        record_runtime_context_limit("local", learned_model, 49_152);
        assert_eq!(context_limit(learned_model, "local"), 49_152);
    }
}
