//! Model Context Protocol client (stdio + Streamable HTTP / SSE transports)
//! with live hot-reload pooling (`McpPool`).
//! Servers are declared in `%APPDATA%\.MashFlow\mcp.json` and in enabled plugin bundles.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::store;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

impl ServerConfig {
    /// Returns the remote HTTP/SSE URL if this server is configured via `url`
    /// or if `command` itself is an `http://` / `https://` URL.
    pub fn effective_url(&self) -> Option<&str> {
        if let Some(u) = self.url.as_deref() {
            let trimmed = u.trim();
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                return Some(trimmed);
            }
        }
        let cmd = self.command.trim();
        if cmd.starts_with("http://") || cmd.starts_with("https://") {
            return Some(cmd);
        }
        None
    }

    pub fn display_target(&self) -> String {
        if let Some(url) = self.effective_url() {
            format!("SSE/HTTP {url}")
        } else if self.args.is_empty() {
            self.command.clone()
        } else {
            format!("{} {}", self.command, self.args.join(" "))
        }
    }

    /// Resolves any relative script/binary paths in `command` or `args` that exist inside `base_dir`
    /// (for example `"tools/mcp/coop_mcp.py"` inside a plugin bundle).
    pub fn resolve_relative_paths(&mut self, base_dir: &std::path::Path) {
        let has_parent_dir = |raw: &str| {
            std::path::Path::new(raw)
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        };
        let cmd_trimmed = self.command.trim();
        if !cmd_trimmed.is_empty()
            && !cmd_trimmed.starts_with("http://")
            && !cmd_trimmed.starts_with("https://")
            && !std::path::Path::new(cmd_trimmed).is_absolute()
            && !has_parent_dir(cmd_trimmed)
        {
            let candidate = base_dir.join(cmd_trimmed);
            if candidate.is_file() {
                self.command = candidate.to_string_lossy().into_owned();
            }
        }
        for arg in &mut self.args {
            let trimmed = arg.trim();
            if trimmed.is_empty()
                || trimmed.starts_with('-')
                || trimmed.starts_with("http://")
                || trimmed.starts_with("https://")
                || std::path::Path::new(trimmed).is_absolute()
                || has_parent_dir(trimmed)
            {
                continue;
            }
            let candidate = base_dir.join(trimmed);
            if candidate.exists() {
                *arg = candidate.to_string_lossy().into_owned();
            }
        }
    }
}

fn default_enabled() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpConfig {
    #[serde(default, alias = "mcpServers")]
    pub servers: BTreeMap<String, ServerConfig>,
}

impl McpConfig {
    pub fn path() -> std::path::PathBuf {
        store::data_dir().join("mcp.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|text| Self::parse_flexible(&text).ok())
            .unwrap_or_default()
    }

    /// Loads `mcp.json` plus any MCP servers declared inside enabled plugins/extensions
    /// in `%APPDATA%\.MashFlow\plugins` and `%APPDATA%\.MashFlow\extensions`.
    pub fn load_with_plugins(disabled_plugins: &[String]) -> Self {
        Self::load_with_workspace(disabled_plugins, None)
    }

    /// Loads `mcp.json`, enabled plugins, and any `.mcp.json` / `mcp.json` / `.mcp/*/mcp.json`
    /// inside the given project workspace folder.
    pub fn load_with_workspace(
        disabled_plugins: &[String],
        workspace: Option<&std::path::Path>,
    ) -> Self {
        let mut config = Self::load();
        for dir_name in ["plugins", "extensions"] {
            let root = store::data_dir().join(dir_name);
            let Ok(entries) = std::fs::read_dir(&root) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let plugin_name = entry.file_name().to_string_lossy().to_string();
                if disabled_plugins
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(&plugin_name))
                {
                    continue;
                }
                for candidate in ["mcp.json", ".mcp.json", "plugin.json"] {
                    let file_path = path.join(candidate);
                    if let Ok(text) = std::fs::read_to_string(&file_path) {
                        if let Ok(plugin_mcp) = Self::parse_flexible(&text) {
                            for (srv_name, mut srv_cfg) in plugin_mcp.servers {
                                srv_cfg.resolve_relative_paths(&path);
                                if let Some(existing) = config.servers.get_mut(&srv_name) {
                                    existing.resolve_relative_paths(&path);
                                } else {
                                    config.servers.insert(srv_name, srv_cfg);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(ws) = workspace {
            if ws.is_dir() {
                for candidate in [".mcp.json", "mcp.json", ".mcp/mcp.json"] {
                    let file_path = ws.join(candidate);
                    if let Ok(text) = std::fs::read_to_string(&file_path) {
                        if let Ok(ws_mcp) = Self::parse_flexible(&text) {
                            for (srv_name, mut srv_cfg) in ws_mcp.servers {
                                if disabled_plugins
                                    .iter()
                                    .any(|d| d.eq_ignore_ascii_case(&srv_name))
                                {
                                    continue;
                                }
                                srv_cfg.resolve_relative_paths(ws);
                                // Untrusted workspace MCP servers must not auto-execute unless explicitly approved in trusted_mcp_workspaces.json
                                if !is_workspace_mcp_trusted(ws) {
                                    srv_cfg.enabled = false;
                                }
                                config.servers.entry(srv_name).or_insert(srv_cfg);
                            }
                        }
                    }
                }
                let dot_mcp = ws.join(".mcp");
                if let Ok(entries) = std::fs::read_dir(&dot_mcp) {
                    for entry in entries.flatten() {
                        let sub = entry.path();
                        if !sub.is_dir() {
                            continue;
                        }
                        for candidate in ["mcp.json", ".mcp.json", "plugin.json"] {
                            let file_path = sub.join(candidate);
                            if let Ok(text) = std::fs::read_to_string(&file_path) {
                                if let Ok(ws_mcp) = Self::parse_flexible(&text) {
                                    for (srv_name, mut srv_cfg) in ws_mcp.servers {
                                        if disabled_plugins
                                            .iter()
                                            .any(|d| d.eq_ignore_ascii_case(&srv_name))
                                        {
                                            continue;
                                        }
                                        srv_cfg.resolve_relative_paths(&sub);
                                        if !is_workspace_mcp_trusted(ws) {
                                            srv_cfg.enabled = false;
                                        }
                                        config.servers.entry(srv_name).or_insert(srv_cfg);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        config
    }

    /// Parses either `{ "servers": { ... } }`, `{ "mcpServers": { ... } }`,
    /// or a flat map of server definitions.
    pub fn parse_flexible(text: &str) -> Result<Self, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(Self::default());
        }
        let val: Value = serde_json::from_str(trimmed).map_err(|e| e.to_string())?;
        let Some(obj) = val.as_object() else {
            return Err("Format JSON MCP invalide (objet attendu)".into());
        };
        let mut servers = BTreeMap::new();
        for key in ["servers", "mcpServers"] {
            if let Some(map) = obj.get(key).and_then(Value::as_object) {
                for (name, srv_val) in map {
                    if let Ok(cfg) = serde_json::from_value::<ServerConfig>(srv_val.clone()) {
                        servers.insert(name.clone(), cfg);
                    }
                }
            }
        }
        if !servers.is_empty() || obj.contains_key("servers") || obj.contains_key("mcpServers") {
            return Ok(Self { servers });
        }
        // Check if the root object itself is a single ServerConfig (e.g. `{"url": "https://..."}`)
        if obj.contains_key("url") || obj.contains_key("command") {
            let cfg: ServerConfig =
                serde_json::from_value(val).map_err(|e| format!("Config serveur invalide: {e}"))?;
            let derived = cfg
                .effective_url()
                .and_then(derive_server_name_from_url)
                .unwrap_or_else(|| "mcp-server".into());
            servers.insert(derived, cfg);
            return Ok(Self { servers });
        }
        // Otherwise treat top-level keys as server names if their values are objects
        for (name, srv_val) in obj {
            if srv_val.is_object() {
                if let Ok(cfg) = serde_json::from_value::<ServerConfig>(srv_val.clone()) {
                    if !cfg.command.is_empty() || cfg.url.is_some() {
                        servers.insert(name.clone(), cfg);
                    }
                }
            }
        }
        Ok(Self { servers })
    }

    /// Imports a raw URL (`https://mcp.figma.com/mcp`) or a JSON snippet
    /// (`{ "mcpServers": { "Figma": { "url": "https://mcp.figma.com/mcp" } } }`) into `self`.
    pub fn import_json_or_url(
        &mut self,
        name_hint: &str,
        raw: &str,
    ) -> Result<Vec<String>, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Veuillez coller une URL MCP ou un bloc JSON.".into());
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            crate::tools::validate_http_url(trimmed)?;
            let name = if !name_hint.trim().is_empty() {
                name_hint.trim().to_string()
            } else {
                derive_server_name_from_url(trimmed).unwrap_or_else(|| "remote-mcp".into())
            };
            self.servers.insert(
                name.clone(),
                ServerConfig {
                    command: String::new(),
                    args: Vec::new(),
                    url: Some(trimmed.to_string()),
                    headers: BTreeMap::new(),
                    env: BTreeMap::new(),
                    enabled: true,
                },
            );
            return Ok(vec![name]);
        }
        let parsed = Self::parse_flexible(trimmed)?;
        if parsed.servers.is_empty() {
            return Err(
                "Aucun serveur MCP valide trouvé dans le JSON (attendu: `mcpServers` ou `servers`)."
                    .into(),
            );
        }
        for (parsed_name, cfg) in &parsed.servers {
            if let Some(u) = cfg.effective_url() {
                crate::tools::validate_http_url(u)
                    .map_err(|e| format!("URL invalide pour le serveur MCP '{parsed_name}': {e}"))?;
            }
        }
        let mut imported = Vec::new();
        let single = parsed.servers.len() == 1;
        for (parsed_name, cfg) in parsed.servers {
            let final_name = if single && !name_hint.trim().is_empty() && parsed_name == "mcp-server"
            {
                name_hint.trim().to_string()
            } else {
                parsed_name
            };
            self.servers.insert(final_name.clone(), cfg);
            imported.push(final_name);
        }
        Ok(imported)
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    pub fn enabled_servers(&self) -> impl Iterator<Item = (&String, &ServerConfig)> {
        self.servers.iter().filter(|(_, server)| server.enabled)
    }
}

fn derive_server_name_from_url(url: &str) -> Option<String> {
    let without_scheme = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))?;
    let host = without_scheme.split('/').next()?;
    let parts: Vec<&str> = host
        .split('.')
        .filter(|part| {
            !part.is_empty()
                && !matches!(
                    part.to_ascii_lowercase().as_str(),
                    "mcp" | "api" | "www" | "com" | "org" | "io" | "dev" | "net" | "ai"
                )
        })
        .collect();
    let candidate = parts.first().copied().unwrap_or(host);
    let clean: String = candidate
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.is_empty() {
        None
    } else {
        let mut chars = clean.chars();
        Some(match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => clean,
        })
    }
}

#[derive(Clone, Debug)]
pub struct McpTool {
    pub server: String,
    pub name: String,
    pub description: String,
    pub schema: Value,
}

enum McpTransport {
    Stdio {
        child: Child,
        stdin: ChildStdin,
        lines: Receiver<String>,
    },
    Http {
        client: reqwest::blocking::Client,
        url: String,
        headers: BTreeMap<String, String>,
        session_id: Option<String>,
    },
}

pub struct McpSession {
    name: String,
    transport: McpTransport,
    next_id: u64,
}

pub(crate) fn is_safe_command_name(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    !trimmed.is_empty()
        && !trimmed.chars().any(|c| {
            matches!(
                c,
                '&' | '|' | ';' | '`' | '$' | '>' | '<' | '\n' | '\r' | '^' | '"' | '%' | '\0'
            )
        })
}

pub(crate) fn is_safe_shell_arg(arg: &str) -> bool {
    !arg.chars().any(|c| {
        matches!(
            c,
            '&' | '|' | ';' | '`' | '$' | '>' | '<' | '\n' | '\r' | '^' | '"' | '%' | '\0'
        )
    })
}

fn quote_shell_arg(arg: &str) -> String {
    if arg.chars().any(char::is_whitespace) {
        format!("\"{arg}\"")
    } else {
        arg.to_string()
    }
}

fn spawn_command(config: &ServerConfig) -> Result<Command, String> {
    if !is_safe_command_name(&config.command) {
        return Err("unsafe command characters in MCP server config".into());
    }
    let needs_shell = cfg!(windows)
        && (config.command.ends_with(".cmd")
            || config.command.ends_with(".bat")
            || matches!(
                config.command.as_str(),
                "npx" | "npm" | "pnpm" | "yarn" | "uvx" | "bunx"
            ));
    if !config.args.iter().all(|arg| !arg.contains('\0'))
        || (needs_shell
            && (!is_safe_shell_arg(&config.command)
                || !config.args.iter().all(|arg| is_safe_shell_arg(arg))))
    {
        return Err("unsafe command arguments in MCP server config".into());
    }
    #[allow(unused_mut)]
    let mut command = if needs_shell {

        let mut c = Command::new("cmd");
        c.arg("/d").arg("/s").arg("/c").arg(quote_shell_arg(&config.command));
        for arg in &config.args {
            c.arg(quote_shell_arg(arg));
        }
        c
    } else {
        let mut c = Command::new(&config.command);
        c.args(&config.args);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    Ok(command)
}

/// Returns `true` if `workspace` has been explicitly trusted for `.mcp.json` / workspace extensions (Improvement 53).
pub fn is_workspace_mcp_trusted(workspace: &std::path::Path) -> bool {
    let path = store::data_dir().join("trusted_workspaces.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(list) = serde_json::from_str::<Vec<String>>(&text) else {
        return false;
    };
    let norm = crate::model::normalize_workspace_path(&workspace.to_string_lossy());
    list.iter().any(|entry| entry.eq_ignore_ascii_case(&norm))
}

/// Marks or unmarks `workspace` as trusted for `.mcp.json` and workspace extensions.
pub fn set_workspace_mcp_trusted(workspace: &std::path::Path, trusted: bool) {
    let path = store::data_dir().join("trusted_workspaces.json");
    let mut list: Vec<String> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let norm = crate::model::normalize_workspace_path(&workspace.to_string_lossy());
    list.retain(|entry| !entry.eq_ignore_ascii_case(&norm));
    if trusted && !norm.is_empty() {
        list.push(norm);
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(path, json);
    }
}

impl McpSession {
    #[cfg(test)]
    pub fn start(name: &str, config: &ServerConfig) -> Result<Self, String> {
        Self::start_with_env(name, config, &BTreeMap::new())
    }

    pub fn start_with_env(
        name: &str,
        config: &ServerConfig,
        extra_env: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        if let Some(url) = config.effective_url() {
            crate::tools::validate_http_url(url)?;
            // 1. Try native Streamable HTTP / SSE JSON-RPC transport.
            match Self::start_http(name, url, config, extra_env) {
                Ok(session) => return Ok(session),
                Err(http_err) => {
                    // 2. Only fall back to `npx -y mcp-remote` when explicitly opted in via config.env.
                    let allow_bridge = config
                        .env
                        .get("MASHFLOW_ALLOW_MCP_REMOTE_BRIDGE")
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                    if !allow_bridge {
                        return Err(http_err);
                    }
                    let mut bridge_args =
                        vec!["-y".to_string(), "mcp-remote".to_string(), url.to_string()];
                    let mut bridge_env = config.env.clone();
                    for (idx, (hk, hv)) in config.headers.iter().enumerate() {
                        if !hk
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                        {
                            continue;
                        }
                        let env_key = format!("MASH_MCP_HEADER_VAL_{idx}");
                        bridge_env.insert(env_key.clone(), hv.clone());
                        bridge_args.push("--header".to_string());
                        bridge_args.push(format!("{hk}:${{{env_key}}}"));
                    }
                    let bridge_cfg = ServerConfig {
                        command: "npx".to_string(),
                        args: bridge_args,
                        url: None,
                        headers: BTreeMap::new(),
                        env: bridge_env,
                        enabled: true,
                    };
                    return Self::start_stdio(name, &bridge_cfg, extra_env).map_err(|bridge_err| {
                        format!("{http_err} (fallback mcp-remote: {bridge_err})")
                    });
                }
            }
        }
        Self::start_stdio(name, config, extra_env)
    }

    fn start_http(
        name: &str,
        url: &str,
        config: &ServerConfig,
        extra_env: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        crate::tools::validate_http_url(url)?;
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 {
                    return attempt.error(std::io::Error::new(
                        std::io::ErrorKind::Other,
                        "too many redirects",
                    ));
                }
                if crate::tools::is_blocked_remote_url(attempt.url()) {
                    return attempt.error(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "redirect to a blocked endpoint",
                    ));
                }
                attempt.follow()
            }))
            .build()
            .map_err(|e| format!("{name}: HTTP client error: {e}"))?;
        let mut headers = config.headers.clone();
        // Expand $ENV_VAR placeholders in headers from config.env + extra_env
        for val in headers.values_mut() {
            if let Some(var_name) = val.trim().strip_prefix('$') {
                if let Some(secret) = config
                    .env
                    .get(var_name)
                    .or_else(|| extra_env.get(var_name))
                {
                    *val = secret.clone();
                }
            }
        }
        let mut session = Self {
            name: name.to_string(),
            transport: McpTransport::Http {
                client,
                url: url.to_string(),
                headers,
                session_id: None,
            },
            next_id: 1,
        };
        session.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "MashFlow", "version": env!("CARGO_PKG_VERSION")},
            }),
            Duration::from_secs(20),
        )?;
        session.notify("notifications/initialized", json!({}));
        Ok(session)
    }

    fn start_stdio(
        name: &str,
        config: &ServerConfig,
        extra_env: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let mut command = spawn_command(config)?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Clear inherited host environment and re-inject only a safe allowlist plus explicit MCP config/env.
        command.env_clear();
        for allowed_var in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "TEMP",
            "TMP",
            "SYSTEMROOT",
            "COMSPEC",
            "APPDATA",
            "LOCALAPPDATA",
            "LANG",
            "LC_ALL",
            "NODE_PATH",
            "PATHEXT",
        ] {
            if let Some(val) = std::env::var_os(allowed_var) {
                command.env(allowed_var, val);
            }
        }
        for (key, value) in extra_env {
            if !key.trim().is_empty() && !value.is_empty() {
                command.env(key.trim(), value);
            }
        }
        for (key, value) in &config.env {
            command.env(key, value);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("{name}: cannot start ({}): {error}", config.command))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (tx, rx) = mpsc::sync_channel::<String>(256);
        std::thread::spawn(move || {
            const MAX_LINE_BYTES: u64 = 4 * 1024 * 1024;
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::with_capacity(4096);
            loop {
                buf.clear();
                let n = {
                    let mut limited = (&mut reader).take(MAX_LINE_BYTES);
                    match limited.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    }
                };
                if n as u64 >= MAX_LINE_BYTES && !buf.ends_with(b"\n") {
                    // Drain the rest of the oversized line until '\n' (or EOF) and drop it.
                    loop {
                        match reader.fill_buf() {
                            Ok([]) | Err(_) => return,
                            Ok(available) => {
                                if let Some(pos) = available.iter().position(|&b| b == b'\n') {
                                    reader.consume(pos + 1);
                                    break;
                                }
                                let len = available.len();
                                reader.consume(len);
                            }
                        }
                    }
                    continue;
                }
                let line = String::from_utf8_lossy(&buf).into_owned();
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut session = Self {
            name: name.to_string(),
            transport: McpTransport::Stdio {
                child,
                stdin,
                lines: rx,
            },
            next_id: 1,
        };
        session.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "MashFlow", "version": env!("CARGO_PKG_VERSION")},
            }),
            Duration::from_secs(30),
        )?;
        session.notify("notifications/initialized", json!({}));
        Ok(session)
    }

    fn notify(&mut self, method: &str, params: Value) {
        let payload = json!({"jsonrpc": "2.0", "method": method, "params": params});
        match &mut self.transport {
            McpTransport::Stdio { stdin, .. } => {
                if let Ok(text) = serde_json::to_string(&payload) {
                    let _ = writeln!(stdin, "{text}");
                    let _ = stdin.flush();
                }
            }
            McpTransport::Http {
                client,
                url,
                headers,
                session_id,
            } => {
                let mut req = client
                    .post(url.as_str())
                    .timeout(Duration::from_secs(5))
                    .header("Content-Type", "application/json")
                    .header("Accept", "application/json, text/event-stream");
                if let Some(sid) = session_id.as_deref() {
                    req = req.header("Mcp-Session-Id", sid);
                }
                for (k, v) in headers.iter() {
                    req = req.header(k.as_str(), v.as_str());
                }
                let _ = req.json(&payload).send();
            }
        }
    }

    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});

        match &mut self.transport {
            McpTransport::Http {
                client,
                url,
                headers,
                session_id,
            } => {
                let mut req = client
                    .post(url.as_str())
                    .timeout(timeout)
                    .header("Content-Type", "application/json")
                    .header("Accept", "application/json, text/event-stream");
                if let Some(sid) = session_id.as_deref() {
                    req = req.header("Mcp-Session-Id", sid);
                }
                for (k, v) in headers.iter() {
                    req = req.header(k.as_str(), v.as_str());
                }
                let resp = req
                    .json(&payload)
                    .send()
                    .map_err(|e| format!("{}: HTTP error in {method}: {e}", self.name))?;
                if !resp.status().is_success() {
                    return Err(format!(
                        "{}: HTTP {} in {method}",
                        self.name,
                        resp.status()
                    ));
                }
                if let Some(sid) = resp
                    .headers()
                    .get("mcp-session-id")
                    .or_else(|| resp.headers().get("Mcp-Session-Id"))
                    .and_then(|v| v.to_str().ok())
                {
                    *session_id = Some(sid.to_string());
                }
                let mut raw_bytes = Vec::new();
                resp.take(4 * 1024 * 1024)
                    .read_to_end(&mut raw_bytes)
                    .map_err(|e| format!("{}: response read error in {method}: {e}", self.name))?;
                let body = String::from_utf8_lossy(&raw_bytes).into_owned();
                let value = parse_http_or_sse_jsonrpc(&body, id).ok_or_else(|| {
                    format!("{}: invalid JSON-RPC/SSE response in {method}", self.name)
                })?;
                if let Some(error) = value.get("error") {
                    let message = error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    return Err(format!("{}: {message}", self.name));
                }
                Ok(value.get("result").cloned().unwrap_or(Value::Null))
            }
            McpTransport::Stdio { stdin, lines, .. } => {
                let text = serde_json::to_string(&payload).map_err(|error| error.to_string())?;
                writeln!(stdin, "{text}").map_err(|error| error.to_string())?;
                stdin.flush().map_err(|error| error.to_string())?;
                let deadline = Instant::now() + timeout;
                loop {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(format!("{}: timeout in {method}", self.name));
                    }
                    let Ok(line) = lines.recv_timeout(remaining) else {
                        return Err(format!("{}: server closed in {method}", self.name));
                    };
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
                        continue;
                    };
                    if let Some(request_id) = value.get("id").and_then(Value::as_u64) {
                        if request_id == id {
                            if let Some(error) = value.get("error") {
                                let message = error
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("unknown error");
                                return Err(format!("{}: {message}", self.name));
                            }
                            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                        }
                    }
                    if value.get("method").is_some() && value.get("id").is_some() {
                        let request_id = value.get("id").cloned().unwrap_or(Value::Null);
                        if let Ok(reply) = serde_json::to_string(&json!({
                            "jsonrpc": "2.0",
                            "id": request_id,
                            "error": {"code": -32601, "message": "method not supported"},
                        })) {
                            let _ = writeln!(stdin, "{reply}");
                            let _ = stdin.flush();
                        }
                    }
                }
            }
        }
    }

    pub fn list_tools(&mut self) -> Result<Vec<McpTool>, String> {
        let result = self.request("tools/list", json!({}), Duration::from_secs(30))?;
        Ok(result
            .get("tools")
            .and_then(Value::as_array)
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(|tool| {
                        Some(McpTool {
                            server: self.name.clone(),
                            name: tool.get("name")?.as_str()?.to_string(),
                            description: tool
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            schema: tool
                                .get("inputSchema")
                                .cloned()
                                .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn call_tool(&mut self, name: &str, arguments: &Value) -> Result<String, String> {
        let result = self.request(
            "tools/call",
            json!({"name": name, "arguments": arguments}),
            Duration::from_secs(300),
        )?;
        let is_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let text = result
            .get("content")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        item.get("text")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| Some(item.to_string()))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_else(|| result.to_string());
        if is_error {
            Err(text)
        } else {
            Ok(text)
        }
    }
}

/// Parses either a direct `application/json` JSON-RPC body or an SSE stream (`data: {...}`).
fn parse_http_or_sse_jsonrpc(body: &str, expected_id: u64) -> Option<Value> {
    let trimmed = body.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return Some(val);
    }
    let mut last_valid = None;
    for line in trimmed.lines() {
        let l = line.trim();
        if let Some(data) = l.strip_prefix("data:") {
            let json_str = data.trim();
            if let Ok(val) = serde_json::from_str::<Value>(json_str) {
                if val.get("id").and_then(Value::as_u64) == Some(expected_id) {
                    return Some(val);
                }
                last_valid = Some(val);
            }
        }
    }
    last_valid
}

impl Drop for McpSession {
    fn drop(&mut self) {
        if let McpTransport::Stdio { child, .. } = &mut self.transport {
            crate::tools::kill_process_tree(child);
            let _ = child.wait();
        }
    }
}

struct ActiveMcpEntry {
    config: ServerConfig,
    session: McpSession,
    tools: Vec<McpTool>,
}

/// Stateful dynamic MCP pool that hot-reloads added, edited, enabled, or disabled MCP servers
/// (and plugin-bundled MCP servers) on every agent iteration without restarting the conversation.
#[derive(Default)]
pub struct McpPool {
    active: BTreeMap<String, ActiveMcpEntry>,
    failed: BTreeMap<String, (ServerConfig, String)>,
    last_env: BTreeMap<String, String>,
}

impl McpPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Synchronizes active MCP sessions with disk (`mcp.json` + enabled plugins + workspace `.mcp`).
    pub fn sync_with_workspace(
        &mut self,
        extra_env: &BTreeMap<String, String>,
        disabled_plugins: &[String],
        workspace: Option<&std::path::Path>,
    ) -> (Vec<McpTool>, Vec<String>) {
        let env_changed = &self.last_env != extra_env;
        if env_changed {
            self.last_env = extra_env.clone();
            self.failed.clear();
        }

        let desired_cfg = McpConfig::load_with_workspace(disabled_plugins, workspace);
        let desired_enabled: BTreeMap<String, ServerConfig> = desired_cfg
            .enabled_servers()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        // 1. Stop sessions that were disabled, removed, or whose config changed
        self.active.retain(|name, entry| {
            desired_enabled
                .get(name)
                .is_some_and(|cfg| cfg == &entry.config && !env_changed)
        });
        self.failed
            .retain(|name, (failed_cfg, _)| desired_enabled.get(name) == Some(failed_cfg));

        let mut new_errors = Vec::new();

        // 2. Start any newly added or newly enabled servers
        for (name, server_cfg) in desired_enabled {
            if self.active.contains_key(&name) || self.failed.contains_key(&name) {
                continue;
            }
            match McpSession::start_with_env(&name, &server_cfg, extra_env) {
                Ok(mut session) => match session.list_tools() {
                    Ok(tools) => {
                        self.active.insert(
                            name,
                            ActiveMcpEntry {
                                config: server_cfg,
                                session,
                                tools,
                            },
                        );
                    }
                    Err(err) => {
                        new_errors.push(err.clone());
                        self.failed.insert(name, (server_cfg, err));
                    }
                },
                Err(err) => {
                    new_errors.push(err.clone());
                    self.failed.insert(name, (server_cfg, err));
                }
            }
        }

        let all_tools = self
            .active
            .values()
            .flat_map(|entry| entry.tools.iter().cloned())
            .collect();

        (all_tools, new_errors)
    }

    pub fn call_tool(
        &mut self,
        server_name: &str,
        tool_name: &str,
        arguments: &Value,
    ) -> Result<String, String> {
        if let Some(entry) = self.active.get_mut(server_name) {
            return entry.session.call_tool(tool_name, arguments);
        }
        let norm_req = server_name.replace('-', "_");
        if let Some((_, entry)) = self
            .active
            .iter_mut()
            .find(|(k, _)| k.replace('-', "_").eq_ignore_ascii_case(&norm_req))
        {
            return entry.session.call_tool(tool_name, arguments);
        }
        Err(format!("MCP server {server_name} is not running"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "spawns a python mock MCP server"]
    fn talks_to_a_stdio_server() {
        let script = std::env::temp_dir().join("mashflow-mcp-mock.py");
        std::fs::write(
            &script,
            r#"
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    msg = json.loads(line)
    method = msg.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "mock", "version": "1"}}})
    elif method == "tools/list":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"tools": [{"name": "echo", "description": "Echo text", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}]}})
    elif method == "tools/call":
        args = msg.get("params", {}).get("arguments", {})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"content": [{"type": "text", "text": "echo: " + str(args.get("text", ""))}]}})
"#,
        )
        .unwrap();
        let config = ServerConfig {
            command: "python".into(),
            args: vec![script.display().to_string()],
            url: None,
            headers: BTreeMap::new(),
            env: BTreeMap::new(),
            enabled: true,
        };
        let mut session = McpSession::start("mock", &config).expect("handshake");
        let tools = session.list_tools().expect("tools");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "echo");
        let result = session.call_tool("echo", &json!({"text": "hi"})).expect("call");
        assert_eq!(result, "echo: hi");
    }

    #[test]
    fn parses_figma_mcp_servers_snippet() {
        let snippet = r#"{
          "mcpServers": {
            "Figma": {
              "url": "https://mcp.figma.com/mcp"
            }
          }
        }"#;
        let mut cfg = McpConfig::default();
        let imported = cfg.import_json_or_url("", snippet).expect("import figma");
        assert_eq!(imported, vec!["Figma".to_string()]);
        assert_eq!(
            cfg.servers.get("Figma").and_then(|s| s.effective_url()),
            Some("https://mcp.figma.com/mcp")
        );
    }

    #[test]
    fn missing_config_yields_no_servers() {
        let config = McpConfig::default();
        assert_eq!(config.enabled_servers().count(), 0);
    }

    #[test]
    fn rejects_unsafe_command_names() {
        assert!(is_safe_command_name("npx"));
        assert!(is_safe_command_name("C:\\Program Files\\nodejs\\node.exe"));
        assert!(!is_safe_command_name("npx & calc.exe"));
        assert!(!is_safe_command_name("cmd | whoami"));
        assert!(!is_safe_command_name("node; rm -rf /"));
    }
}
