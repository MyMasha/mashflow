//! Command-line configuration — mirrors `parseArgs()` in `scripts/static-server.mjs`
//! plus `--mock`, which replaces the browser-side MSW worker.

use std::collections::BTreeMap;
use std::path::PathBuf;

pub const DEFAULT_BIND_HOST: &str = "127.0.0.1";

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub host: String,
    pub dir: PathBuf,
    /// prefix → upstream URL
    pub routes: BTreeMap<String, String>,
    pub reject_prefixes: Vec<String>,
    pub no_referrer_prefixes: Vec<String>,
    pub session_api_key: Option<String>,
    pub auth_required: bool,
    pub allow_lan_session_key: bool,
    pub runtime_services_info: Option<String>,
    pub lock_to_cloud: Option<String>,
    pub base_path: String,
    pub vscode_base_path: Option<String>,
    pub disable_telemetry: bool,
    /// Serve the Agent Server API from the in-process mock (port of `src/mocks`).
    pub mock: bool,
}

fn is_env_flag_enabled(value: Option<String>) -> bool {
    matches!(
        value.map(|v| v.trim().to_lowercase()).as_deref(),
        Some("1") | Some("true")
    )
}

pub fn normalize_base_path(value: &str) -> String {
    let raw = value.trim();
    if raw.is_empty() || raw == "/" {
        return "/".into();
    }
    let with_leading = if raw.starts_with('/') {
        raw.to_string()
    } else {
        format!("/{raw}")
    };
    with_leading.trim_end_matches('/').to_string()
}

pub const HELP: &str = r#"
Combined static file server + reverse proxy (Rust port of scripts/static-server.mjs).

USAGE:
  agent-canvas [options]

OPTIONS:
  -p, --port  <port>           Port to bind (default: 3001)
  -H, --host  <host>           Hostname to bind (default: 127.0.0.1 loopback).
                               Use 0.0.0.0 or :: to expose on the LAN; the
                               session key is then not injected unless you also
                               pass --allow-lan-session-key.
  -d, --dir, --dist <dir>      Directory to serve (default: dist)
  -r, --route <prefix=url>     Proxy <prefix> (and subpaths) to <url>;
                               may be repeated. WebSockets supported.
  --session-api-key <key>      Inject session API key into index.html.
  --auth-required              Inject the authRequired flag (public mode).
  --allow-lan-session-key      Permit --session-api-key when --host is not loopback.
  --runtime-services-info <json>
                               Inject runtime services JSON into index.html and
                               append it to proxied /server_info responses.
  --lock-to-cloud <cloud-url>  Lock backend setup to a single OpenHands Cloud URL.
  --disable-telemetry          Disable all product telemetry at runtime.
                               Equivalent to AGENT_CANVAS_DISABLE_TELEMETRY=1.
  --base-path <path>           Mount the SPA under <path> (default: /).
  --vscode-base-path <path>    Advertise the editor under <path>; needs a matching --route.
  --reject-prefix <prefix>     Return 503 for requests matching <prefix>.
  --no-referrer-prefix <p>     Send "Referrer-Policy: no-referrer" on proxied responses under <p>.
  --backend <url>              Proxy the Agent Server API (/api, /sockets, /server_info,
                               /alive, /health) to <url>.
  --mock                       Serve the API from the built-in mock Agent Server
                               (Rust port of the MSW handlers in src/mocks).
  -h, --help                   Show this help

ROUTING:
  • Routes are matched by longest prefix first (most-specific wins).
  • Reject prefixes are checked before SPA fallback — matching requests get 503.
  • Anything that does not match a route or reject prefix is served from --dir.
  • Unknown paths fall back to index.html (SPA mode), unless they look like an
    asset request (have a known file extension), in which case they 404.
"#;

pub enum Parsed {
    Run(Config),
    Help,
}

pub fn parse_args(argv: &[String]) -> Result<Parsed, String> {
    let mut config = Config {
        port: 3001,
        host: DEFAULT_BIND_HOST.into(),
        dir: PathBuf::from("dist"),
        routes: BTreeMap::new(),
        reject_prefixes: Vec::new(),
        no_referrer_prefixes: Vec::new(),
        session_api_key: None,
        auth_required: false,
        allow_lan_session_key: false,
        runtime_services_info: None,
        lock_to_cloud: None,
        base_path: "/".into(),
        vscode_base_path: None,
        disable_telemetry: is_env_flag_enabled(std::env::var("AGENT_CANVAS_DISABLE_TELEMETRY").ok()),
        mock: false,
    };

    let mut backend_configured = false;
    let mut i = 0;
    let next = |i: &mut usize| -> Option<String> {
        *i += 1;
        argv.get(*i).cloned()
    };
    while i < argv.len() {
        let flag = argv[i].as_str();
        match flag {
            "-p" | "--port" => {
                let v = next(&mut i).unwrap_or_default();
                config.port = v.parse().map_err(|_| format!("Invalid --port: {v}"))?;
            }
            "-H" | "--host" => config.host = next(&mut i).unwrap_or_default(),
            "-d" | "--dir" | "--dist" => config.dir = PathBuf::from(next(&mut i).unwrap_or_default()),
            "-r" | "--route" => {
                let value = next(&mut i).unwrap_or_default();
                let Some(eq) = value.find('=') else {
                    return Err(format!("Invalid --route (expected /prefix=url): {value}"));
                };
                let prefix = &value[..eq];
                let url = &value[eq + 1..];
                if !prefix.starts_with('/') {
                    return Err(format!("--route prefix must start with '/': {prefix}"));
                }
                config.routes.insert(prefix.into(), url.into());
            }
            "--session-api-key" => {
                config.session_api_key = next(&mut i).filter(|s| !s.is_empty());
            }
            "--runtime-services-info" => {
                config.runtime_services_info = next(&mut i).filter(|s| !s.is_empty());
            }
            "--lock-to-cloud" => config.lock_to_cloud = next(&mut i).filter(|s| !s.is_empty()),
            "--base-path" => config.base_path = normalize_base_path(&next(&mut i).unwrap_or_default()),
            "--vscode-base-path" => {
                let prefix = next(&mut i).unwrap_or_default();
                if !prefix.starts_with('/') {
                    return Err(format!(
                        "--vscode-base-path value must start with '/': {}",
                        if prefix.is_empty() { "(empty)" } else { &prefix }
                    ));
                }
                let trimmed = prefix.trim_end_matches('/');
                config.vscode_base_path = Some(if trimmed.is_empty() { "/".into() } else { trimmed.into() });
            }
            "--auth-required" => config.auth_required = true,
            "--disable-telemetry" => config.disable_telemetry = true,
            "--allow-lan-session-key" => config.allow_lan_session_key = true,
            "--reject-prefix" | "--no-referrer-prefix" => {
                let prefix = next(&mut i).unwrap_or_default();
                if !prefix.starts_with('/') {
                    return Err(format!(
                        "{flag} value must start with '/': {}",
                        if prefix.is_empty() { "(empty)" } else { &prefix }
                    ));
                }
                if flag == "--reject-prefix" {
                    config.reject_prefixes.push(prefix);
                } else {
                    config.no_referrer_prefixes.push(prefix);
                }
            }
            "--backend" => {
                let url = next(&mut i).filter(|s| !s.is_empty()).ok_or("--backend requires a URL")?;
                let url = url.trim_end_matches('/');
                for prefix in ["/api", "/sockets", "/server_info", "/alive", "/health"] {
                    config.routes.insert(prefix.into(), url.into());
                }
                backend_configured = true;
            }
            "--mock" => config.mock = true,
            "-h" | "--help" => return Ok(Parsed::Help),
            other => return Err(format!("Unknown flag: {other}")),
        }
        i += 1;
    }

    if backend_configured && config.mock {
        return Err("--backend and --mock are mutually exclusive.".into());
    }

    // --session-api-key and --auth-required are mutually exclusive.
    if config.session_api_key.is_some() && config.auth_required {
        return Err("ERROR: --session-api-key and --auth-required are mutually exclusive.\n  \
             Use --session-api-key for local mode (key auto-injected).\n  \
             Use --auth-required for public mode (user pastes key)."
            .into());
    }

    if let Some(vscode) = &config.vscode_base_path {
        if !config.routes.contains_key(vscode) {
            return Err(format!(
                "ERROR: --vscode-base-path {vscode} has no matching --route.\n  \
                 This server would advertise an editor it does not serve.\n  \
                 Add --route {vscode}=<editor-url>, or drop --vscode-base-path."
            ));
        }
    }

    Ok(Parsed::Run(config))
}

// ── bind-host.mjs ─────────────────────────────────────────────────────────────

pub fn is_loopback_bind(host: &str) -> bool {
    let normalized = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_lowercase();
    if normalized == "::1" || normalized == "localhost" {
        return true;
    }
    let parts: Vec<&str> = normalized.split('.').collect();
    parts.len() == 4
        && parts[0] == "127"
        && parts[1..]
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()))
}

pub struct SessionKeyPolicy {
    pub session_api_key: Option<String>,
    pub auth_required: bool,
}

pub fn apply_session_key_policy(config: &Config) -> SessionKeyPolicy {
    let loopback = is_loopback_bind(&config.host);
    if loopback || config.allow_lan_session_key || config.session_api_key.is_none() {
        return SessionKeyPolicy {
            session_api_key: config.session_api_key.clone(),
            auth_required: config.auth_required,
        };
    }
    eprintln!(
        "WARNING: bind host {} is not loopback; refusing to inject the session API key into HTML.\n  \
         The UI will use the API key entry screen (same as --public).\n  \
         Pass --host 127.0.0.1 (default) for local mode, or --allow-lan-session-key only if you accept LAN exposure.",
        config.host
    );
    SessionKeyPolicy {
        session_api_key: None,
        auth_required: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_detection_matches_bind_host_mjs() {
        assert!(is_loopback_bind("127.0.0.1"));
        assert!(is_loopback_bind("127.10.0.3"));
        assert!(is_loopback_bind("[::1]"));
        assert!(is_loopback_bind("LOCALHOST"));
        assert!(!is_loopback_bind("0.0.0.0"));
        assert!(!is_loopback_bind("192.168.1.2"));
    }

    #[test]
    fn base_path_is_normalized() {
        assert_eq!(normalize_base_path(""), "/");
        assert_eq!(normalize_base_path("canvas/"), "/canvas");
        assert_eq!(normalize_base_path("/a/b//"), "/a/b");
    }

    #[test]
    fn backend_flag_wires_agent_server_routes() {
        let args: Vec<String> = ["--backend", "http://127.0.0.1:18000/"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        match parse_args(&args).expect("parse") {
            Parsed::Run(config) => {
                for prefix in ["/api", "/sockets", "/server_info", "/alive", "/health"] {
                    assert_eq!(config.routes.get(prefix).map(String::as_str), Some("http://127.0.0.1:18000"));
                }
            }
            Parsed::Help => panic!("unexpected help"),
        }
        let args: Vec<String> = ["--backend", "http://127.0.0.1:18000", "--mock"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn session_key_and_auth_required_are_exclusive() {
        let args: Vec<String> = ["--session-api-key", "k", "--auth-required"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(parse_args(&args).is_err());
    }
}


