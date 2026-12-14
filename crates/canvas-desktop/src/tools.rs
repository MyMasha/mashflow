//! Built-in agent tools. All paths resolve relative to the conversation workspace.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{json, Value};

const MAX_OUTPUT: usize = 12_000;
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv", "__pycache__"];

#[derive(Clone, Debug)]
pub struct ToolPolicy {
    pub block_dangerous_commands: bool,
    pub restrict_to_workspace: bool,
    pub custom_secrets: BTreeMap<String, String>,
    pub git_user_name: String,
    pub git_user_email: String,
    pub max_command_timeout_secs: u64,
    /// Extra folders the user explicitly granted to this conversation (added with the "+"
    /// button of the composer, or accepted after the agent asked with `request_folder`).
    pub extra_folders: Vec<PathBuf>,
}

impl Default for ToolPolicy {
    fn default() -> Self {
        Self {
            block_dangerous_commands: true,
            restrict_to_workspace: true,
            custom_secrets: BTreeMap::new(),
            git_user_name: String::new(),
            git_user_email: String::new(),
            max_command_timeout_secs: 90,
            extra_folders: Vec::new(),
        }
    }
}

pub struct ToolResult {
    pub text: String,
    pub is_error: bool,
}

fn ok(text: impl Into<String>) -> ToolResult {
    ToolResult {
        text: text.into(),
        is_error: false,
    }
}

fn err(text: impl Into<String>) -> ToolResult {
    ToolResult {
        text: text.into(),
        is_error: true,
    }
}

fn clip(text: &str) -> String {
    let total = text.chars().count();
    if total <= MAX_OUTPUT {
        return text.to_string();
    }
    let head_len = 8_000;
    let tail_len = 3_500;
    let head: String = text.chars().take(head_len).collect();
    let tail: String = text
        .chars()
        .skip(total.saturating_sub(tail_len))
        .collect();
    let omitted = total.saturating_sub(head_len + tail_len);
    format!("{head}\n... [{omitted} chars omitted] ...\n{tail}")
}

fn redact_secrets(mut text: String, secrets: &BTreeMap<String, String>) -> String {
    for secret in secrets.values() {
        let trimmed = secret.trim();
        if trimmed.len() >= 4 && text.contains(trimmed) {
            text = text.replace(trimmed, "[REDACTED]");
        }
    }
    openhands_types::redact_secrets(&text, &[])
}

/// Validates tool arguments against the declared JSON schema (required fields and primitive types)
/// before executing a tool (Improvement 57).
pub fn validate_tool_call_schema(name: &str, args: &Value) -> Result<(), String> {
    if !args.is_object() && !args.is_null() {
        return Err(format!("tool '{name}' arguments must be a JSON object"));
    }
    for def in definitions() {
        let fn_obj = &def["function"];
        if fn_obj["name"].as_str() == Some(name) {
            if let Some(req_arr) = fn_obj["parameters"]["required"].as_array() {
                for req in req_arr.iter().filter_map(Value::as_str) {
                    if args.get(req).is_none_or(Value::is_null) {
                        return Err(format!("missing required parameter '{req}' for tool '{name}'"));
                    }
                }
            }
            if let Some(props) = fn_obj["parameters"]["properties"].as_object() {
                if let Some(arg_obj) = args.as_object() {
                    for (k, v) in arg_obj {
                        if v.is_null() {
                            continue;
                        }
                        if let Some(expected_type) = props.get(k).and_then(|p| p.get("type")).and_then(Value::as_str) {
                            let valid = match expected_type {
                                "string" => v.is_string(),
                                "integer" => v.is_i64() || v.is_u64(),
                                "number" => v.is_number(),
                                "boolean" => v.is_boolean(),
                                "array" => v.is_array(),
                                "object" => v.is_object(),
                                _ => true,
                            };
                            if !valid {
                                return Err(format!(
                                    "parameter '{k}' for tool '{name}' must have type '{expected_type}'"
                                ));
                            }
                        }
                    }
                }
            }
            break;
        }
    }
    Ok(())
}

pub fn definitions() -> Vec<Value> {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": description,
                "parameters": {
                    "type": "object",
                    "properties": properties,
                    "required": required,
                }
            }
        })
    };
    vec![
        tool(
            "terminal",
            "Run a shell command in the workspace.",
            json!({
                "command": {"type": "string"},
                "timeout": {"type": "integer", "description": "Seconds (default 120)"}
            }),
            &["command"],
        ),
        tool(
            "read_file",
            "Read a text file (optional 1-based start_line..end_line).",
            json!({
                "path": {"type": "string"},
                "start_line": {"type": "integer"},
                "end_line": {"type": "integer"}
            }),
            &["path"],
        ),
        tool(
            "write_file",
            "Create, overwrite, or append to a file.",
            json!({
                "path": {"type": "string"},
                "content": {"type": "string"},
                "append": {"type": "boolean"}
            }),
            &["path", "content"],
        ),
        tool(
            "edit_file",
            "Replace one exact occurrence of old_string with new_string.",
            json!({
                "path": {"type": "string"},
                "old_string": {"type": "string"},
                "new_string": {"type": "string"}
            }),
            &["path", "old_string", "new_string"],
        ),
        tool(
            "multi_edit",
            "Apply multiple exact string replacements atomically across one or more files.",
            json!({
                "path": {"type": "string"},
                "edits": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "path": {"type": "string"},
                            "old_string": {"type": "string"},
                            "new_string": {"type": "string"}
                        },
                        "required": ["old_string", "new_string"]
                    }
                }
            }),
            &["edits"],
        ),
        tool(
            "apply_patch",
            "Apply SEARCH/REPLACE blocks or unified diff @@ hunks atomically.",
            json!({
                "path": {"type": "string"},
                "patch": {"type": "string"}
            }),
            &["patch"],
        ),
        tool(
            "project_memory",
            "Read or persist workspace rules in MASHFLOW.md.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["read", "learn", "write"]
                },
                "content": {"type": "string"}
            }),
            &["action"],
        ),
        tool(
            "list_directory",
            "List directory entries.",
            json!({"path": {"type": "string"}}),
            &[],
        ),
        tool(
            "request_folder",
            "Request user permission to access an external folder outside the workspace.",
            json!({
                "path": {"type": "string"},
                "reason": {"type": "string"}
            }),
            &["path"],
        ),
        tool(
            "glob",
            "Find files by glob pattern (e.g. **/*.rs).",
            json!({"pattern": {"type": "string"}, "path": {"type": "string"}}),
            &["pattern"],
        ),
        tool(
            "grep",
            "Search file contents with a regex.",
            json!({
                "pattern": {"type": "string"},
                "path": {"type": "string"},
                "include": {"type": "string"}
            }),
            &["pattern"],
        ),
        tool(
            "web_search",
            "Search the web and return top results.",
            json!({
                "query": {"type": "string"},
                "max_results": {"type": "integer"}
            }),
            &["query"],
        ),
        tool(
            "browse_url",
            "Fetch and extract text from an HTTP/HTTPS URL.",
            json!({
                "url": {"type": "string"},
                "render_js": {"type": "boolean"}
            }),
            &["url"],
        ),
        tool(
            "browser",
            "Control the 1280x800 visual browser & virtual mouse.",
            json!({
                "action": {
                    "type": "string",
                    "enum": ["open", "screenshot", "move_mouse", "click", "type", "press_key", "scroll", "back", "forward", "reload", "new_tab", "switch_tab", "close_tab", "evaluate"]
                },
                "url": {"type": "string"},
                "x": {"type": "number"},
                "y": {"type": "number"},
                "selector": {"type": "string"},
                "text": {"type": "string"},
                "clear": {"type": "boolean"},
                "submit": {"type": "boolean"},
                "key": {"type": "string"},
                "delta_x": {"type": "number"},
                "delta_y": {"type": "number"},
                "tab_index": {"type": "integer"},
                "script": {"type": "string"}
            }),
            &["action"],
        ),
        tool(
            "create_extension",
            "Create, update, or list a Skill, MCP server, or Plugin bundle with live hot-reload.",
            json!({
                "kind": {
                    "type": "string",
                    "enum": ["skill", "mcp", "plugin", "list"]
                },
                "name": {"type": "string"},
                "description": {"type": "string"},
                "skill_markdown": {"type": "string"},
                "mcp_command": {"type": "string"},
                "mcp_args": {"type": "array", "items": {"type": "string"}},
                "mcp_url": {"type": "string"},
                "mcp_headers": {"type": "object"},
                "mcp_env": {"type": "object"},
                "script_filename": {"type": "string"},
                "script_content": {"type": "string"},
                "also_save_in_workspace": {"type": "boolean"}
            }),
            &["kind"],
        ),
        tool(
            "ask_user_question",
            "Ask the user an interactive multiple-choice question (2..5 options) to resolve ambiguity or contradictions.",
            json!({
                "question": {"type": "string"},
                "options": {
                    "type": "array",
                    "items": {"type": "string"},
                    "minItems": 2,
                    "maxItems": 5
                },
                "context": {"type": "string"},
                "custom_placeholder": {"type": "string"}
            }),
            &["question", "options"],
        ),
        tool(
            "finish",
            "End the task and deliver the final answer.",
            json!({"message": {"type": "string"}}),
            &["message"],
        ),
    ]
}

pub fn coerce_windows_drive_root(path: &Path) -> PathBuf {
    let raw = path.as_os_str().to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        let drive = (trimmed.as_bytes()[0] as char).to_ascii_uppercase();
        if cfg!(windows) {
            return PathBuf::from(format!("{drive}:\\"));
        } else {
            return PathBuf::from(format!("{drive}:/"));
        }
    }
    path.to_path_buf()
}

fn normalize_logical_path(path: &Path) -> PathBuf {
    let coerced = coerce_windows_drive_root(path);
    let mut out = PathBuf::new();
    for comp in coerced.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    coerce_windows_drive_root(&out)
}

fn canonicalize_loose(path: &Path) -> PathBuf {
    let coerced = coerce_windows_drive_root(path);
    if let Ok(resolved) = fs::canonicalize(&coerced) {
        return resolved;
    }
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = coerced.clone();
    loop {
        if let Some(name) = cursor.file_name() {
            suffix.push(name.to_os_string());
        }
        let Some(parent) = cursor.parent() else {
            break;
        };
        if parent.as_os_str().is_empty() {
            break;
        }
        let parent_coerced = coerce_windows_drive_root(parent);
        if let Ok(resolved_parent) = fs::canonicalize(&parent_coerced) {
            let mut resolved = resolved_parent;
            for name in suffix.iter().rev() {
                resolved.push(name);
            }
            return resolved;
        }
        cursor = parent_coerced;
    }
    coerced
}

fn format_key_str(mut text: String) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        text = format!(r"\\{rest}");
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.to_string();
    }
    if cfg!(windows) {
        text = text.replace('/', "\\").to_ascii_lowercase();
        if text.len() == 2
            && text.as_bytes()[0].is_ascii_alphabetic()
            && text.as_bytes()[1] == b':'
        {
            text.push('\\');
        }
        while text.len() > 3 && text.ends_with('\\') {
            text.pop();
        }
    } else if text.len() > 1 {
        while text.ends_with('/') {
            text.pop();
        }
    }
    text
}

fn path_key(path: &Path) -> String {
    let canonical = canonicalize_loose(path);
    format_key_str(canonical.to_string_lossy().to_string())
}

fn logical_path_key(path: &Path) -> String {
    let logical = normalize_logical_path(path);
    format_key_str(logical.to_string_lossy().to_string())
}

fn is_path_within(parent: &str, child: &str) -> bool {
    if parent.is_empty() || child.is_empty() {
        return false;
    }
    if child == parent {
        return true;
    }
    let separator = if cfg!(windows) { '\\' } else { '/' };
    let mut base = parent.trim_end_matches(separator).to_string();
    if base.is_empty() {
        base.push(separator);
    }
    if child == base {
        return true;
    }
    if base.ends_with(separator) {
        child.starts_with(&base)
    } else {
        child.starts_with(&format!("{base}{separator}"))
    }
}

fn resolve(cwd: &Path, raw: &str) -> PathBuf {
    let clean_cwd = coerce_windows_drive_root(cwd);
    let clean_raw = coerce_windows_drive_root(Path::new(raw.trim()));
    let joined = if clean_raw.is_absolute() {
        clean_raw
    } else {
        clean_cwd.join(clean_raw)
    };
    normalize_logical_path(&joined)
}

/// Protects the application's own `.MashFlow` secret/config directory from agent access
/// (and the legacy `.MashNey` one, still present after the rename migration),
/// while allowing isolated VM sandbox workspaces under `.MashFlow/workspaces` and
/// user/GitHub projects under `.MashFlow/projects`.
pub fn is_protected_path(target: &Path) -> bool {
    let target_key = path_key(target);
    let vm_workspaces_key = path_key(&crate::store::data_dir().join("workspaces"));
    if is_path_within(&vm_workspaces_key, &target_key) {
        return false;
    }
    let projects_key = path_key(&crate::store::projects_dir());
    if is_path_within(&projects_key, &target_key) {
        return false;
    }
    let repos_key = path_key(&crate::store::data_dir().join("repos"));
    if is_path_within(&repos_key, &target_key) {
        return false;
    }
    let app_key = path_key(&crate::store::data_dir());
    if is_path_within(&app_key, &target_key) {
        return true;
    }
    let legacy_app_key = path_key(&crate::store::legacy_data_dir());
    if is_path_within(&legacy_app_key, &target_key) {
        return true;
    }
    let legacy_keys = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("AgentCanvas"))
        .map(|path| path_key(&path))
        .unwrap_or_default();
    if is_path_within(&legacy_keys, &target_key) {
        return true;
    }
    let lower = target_key.to_ascii_lowercase().replace('/', "\\");
    ["\\.mashflow\\", "\\.mashney\\"].iter().any(|dir| {
        lower.contains(&format!("{dir}secret-key.txt"))
            || lower.contains(&format!("{dir}config.json"))
            || lower.contains(&format!("{dir}desktop.json"))
    })
}

pub fn is_within_workspace(cwd: &Path, target: &Path) -> bool {
    let clean_cwd = coerce_windows_drive_root(cwd);
    let clean_target = coerce_windows_drive_root(target);
    let abs_target = if clean_target.is_absolute() {
        clean_target
    } else {
        clean_cwd.join(clean_target)
    };
    is_path_within(&path_key(&clean_cwd), &path_key(&abs_target))
}

/// Same as [`is_within_workspace`] but also accepts the extra folders the user granted to
/// this conversation (multi-root workspace, added via the "+" button of the composer or by
/// accepting an agent `request_folder`).
pub fn is_within_allowed_roots(cwd: &Path, target: &Path, policy: &ToolPolicy) -> bool {
    if is_within_workspace(cwd, target) {
        return true;
    }
    let clean_cwd = coerce_windows_drive_root(cwd);
    let clean_target = coerce_windows_drive_root(target);
    let abs_target = if clean_target.is_absolute() {
        clean_target
    } else {
        clean_cwd.join(clean_target)
    };
    let target_canon = path_key(&abs_target);
    policy.extra_folders.iter().any(|root| {
        let clean_root = coerce_windows_drive_root(root);
        is_path_within(&path_key(&clean_root), &target_canon)
    })
}

fn mounted_roots_label(cwd: &Path, policy: &ToolPolicy) -> String {
    let mut mounted = vec![coerce_windows_drive_root(cwd).display().to_string()];
    for extra in &policy.extra_folders {
        let s = coerce_windows_drive_root(extra).display().to_string();
        if !mounted.iter().any(|m| m.eq_ignore_ascii_case(&s)) {
            mounted.push(s);
        }
    }
    mounted.join(", ")
}

/// Unified Minimalist Sandbox VM path gate for all file and directory tools.
fn check_vm_access(
    cwd: &Path,
    target: &Path,
    raw_label: &str,
    policy: &ToolPolicy,
) -> Result<(), ToolResult> {
    if is_protected_path(target) {
        return Err(err("access denied: protected application data directory"));
    }
    if policy.restrict_to_workspace && !is_within_allowed_roots(cwd, target, policy) {
        return Err(err(format!(
            "[🔒 SANDBOX VM] access denied: path '{raw_label}' is outside the workspace directory (mounted folders: {}). Use only the mounted folders or call `request_folder` to ask the user to mount another folder.",
            mounted_roots_label(cwd, policy)
        )));
    }
    Ok(())
}

/// Detects attempts to spawn an external visible terminal window or detached console process
/// (`Start-Process`, `start cmd`, `cmd /c start`, `wt.exe`, `conhost.exe`, etc.) that would
/// run outside the hidden MashFlow VM sandbox.
pub fn is_external_terminal_escape(command: &str) -> Option<&'static str> {
    let lower = command.to_ascii_lowercase();
    let compact: String = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    for (pattern, label) in [
        ("start-process", "Start-Process external window"),
        ("cmd /c start", "cmd /c start external window"),
        ("cmd.exe /c start", "cmd.exe /c start external window"),
        ("cmd /k ", "interactive cmd /k console"),
        ("cmd.exe /k ", "interactive cmd.exe /k console"),
        ("wt.exe", "Windows Terminal external window"),
        ("conhost.exe", "conhost external console"),
        ("conhost ", "conhost external console"),
        ("-newwindow", "PowerShell -NewWindow"),
        ("-windowstyle normal", "visible -WindowStyle Normal"),
        ("-windowstyle maximized", "visible -WindowStyle Maximized"),
        ("start powershell", "external PowerShell window"),
        ("start pwsh", "external pwsh window"),
        ("start cmd", "external cmd window"),
        ("xterm", "external xterm window"),
        ("gnome-terminal", "external gnome-terminal window"),
        ("x-terminal-emulator", "external terminal emulator"),
    ] {
        if compact.contains(pattern) {
            return Some(label);
        }
    }
    // Check standalone `start` or `saps` at the beginning of a statement (`;`, `|`, `&&`, or line start)
    for segment in lower.split([';', '\n', '\r', '|', '&']) {
        let trimmed = segment.trim();
        if trimmed.starts_with("saps ")
            || trimmed.starts_with("wt ")
            || trimmed == "start"
            || trimmed.starts_with("start \"\"")
            || trimmed.starts_with("start '")
        {
            return Some("detached console / external terminal launch");
        }
    }
    None
}

/// Returns `true` if `command` is a project compilation, build, test suite, or package install
/// command that legitimately takes longer than a quick shell utility and streams progress output.
pub fn is_compilation_or_build_command(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    let markers = [
        "cargo build",
        "cargo check",
        "cargo test",
        "cargo clippy",
        "cargo run",
        "cargo install",
        "cargo bench",
        "cargo doc",
        "rustc ",
        "npm run build",
        "npm install",
        "npm ci",
        "npm test",
        "pnpm build",
        "pnpm install",
        "pnpm test",
        "yarn build",
        "yarn install",
        "yarn test",
        "bun build",
        "bun install",
        "bun test",
        "npx tsc",
        "tsc ",
        "vite build",
        "next build",
        "webpack",
        "gradle",
        "gradlew",
        "mvn ",
        "dotnet build",
        "dotnet test",
        "dotnet publish",
        "msbuild",
        "cmake",
        "make ",
        "ninja",
        "go build",
        "go test",
        "pytest",
        "pip install",
        "uv pip",
        "uv sync",
        "uv build",
        "flutter build",
        "flutter test",
        "xcodebuild",
        "pyinstaller",
        "maturin",
        "trunk build",
        "wasm-pack",
    ];
    markers.iter().any(|m| lower.contains(m))
        || lower.trim() == "make"
        || lower.trim() == "tsc"
        || lower.trim() == "pytest"
}

/// Inspects a shell command before execution when `restrict_to_workspace` is active
/// to prevent reading, modifying, or cd-ing into directories outside the mounted VM roots.
fn verify_command_within_vm(command: &str, cwd: &Path, policy: &ToolPolicy) -> Option<String> {
    if let Some(reason) = is_external_terminal_escape(command) {
        return Some(format!(
            "[🔒 SANDBOX VM] command blocked: opening a real external terminal or detached process ({reason}) outside the VM is strictly forbidden. Run the command directly inside `terminal` (compilation commands automatically extend their timeout up to 900s while active)."
        ));
    }
    if !policy.restrict_to_workspace {
        return None;
    }
    let clean_cwd = coerce_windows_drive_root(cwd);
    let lower = command.to_ascii_lowercase();
    for escape_primitive in [
        "[system.io.",
        "[io.file",
        "[io.directory",
        "[system.diagnostics.process",
        "environment]::getfolderpath",
        "invoke-wmimethod",
        "invoke-cimmethod",
        "-encodedcommand",
        "frombase64string",
    ] {
        if lower.contains(escape_primitive) {
            return Some(format!(
                "[🔒 SANDBOX VM] command blocked: direct .NET/WMI/encoded escape primitive '{escape_primitive}' is forbidden inside the workspace sandbox ({}).",
                mounted_roots_label(&clean_cwd, policy)
            ));
        }
    }
    let home_allowed = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .is_some_and(|home| is_within_allowed_roots(&clean_cwd, &home, policy));
    if !home_allowed {
        for forbidden_env in [
            "$env:userprofile",
            "%userprofile%",
            "$env:homepath",
            "%homepath%",
            "$env:appdata",
            "%appdata%",
            "$env:localappdata",
            "%localappdata%",
            "$env:temp",
            "%temp%",
            "$env:tmp",
            "%tmp%",
            "$env:windir",
            "%windir%",
            "$env:systemroot",
            "%systemroot%",
            "$env:programdata",
            "%programdata%",
            "$home/",
            "~/",
            "~\\",
        ] {
            if lower.contains(forbidden_env) {
                return Some(format!(
                    "[🔒 SANDBOX VM] command blocked: referencing '{forbidden_env}' outside the mounted workspace folders ({}) is forbidden. Stay inside the mounted folders or call `request_folder`.",
                    mounted_roots_label(&clean_cwd, policy)
                ));
            }
        }
    }

    // Check explicit Windows drive paths (`C:\...` or `C:/...`) in the command
    let bytes = command.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        let ch = bytes[i];
        let is_drive = ch.is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && (i == 0
                || matches!(
                    bytes[i - 1],
                    b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\'' | b'=' | b'(' | b';' | b',' | b'[' | b'{'
                ));
        if is_drive {
            let start = i;
            let quote = if i > 0 && (bytes[i - 1] == b'"' || bytes[i - 1] == b'\'') {
                Some(bytes[i - 1])
            } else {
                None
            };
            i += 3;
            while i < bytes.len() {
                let b = bytes[i];
                if let Some(q) = quote {
                    if b == q || b == b'\n' || b == b'\r' {
                        break;
                    }
                } else if matches!(
                    b,
                    b' ' | b'\t'
                        | b'\n'
                        | b'\r'
                        | b'"'
                        | b'\''
                        | b';'
                        | b'|'
                        | b')'
                        | b']'
                        | b'}'
                        | b','
                        | b'>'
                        | b'<'
                        | b'`'
                ) {
                    break;
                }
                i += 1;
            }
            let mut candidate = command[start..i].trim_end_matches(['.', ',', ';', ')', ']', '}']);
            // Strip wildcard suffix (`\*`, `/*.txt`, etc.) so parent directory is checked
            if let Some(star_idx) = candidate.find(['*', '?']) {
                let prefix = &candidate[..star_idx];
                candidate = prefix.trim_end_matches(['/', '\\']);
                if candidate.len() == 2 && candidate.as_bytes()[1] == b':' {
                    candidate = &command[start..start + 3];
                }
            }
            let candidate_lower = candidate.to_ascii_lowercase().replace('/', "\\");
            // Allow standard read-only OS/toolchain binary locations
            let is_system_toolchain = [
                "\\windows\\system32",
                "\\program files",
                "\\.cargo\\bin",
                "\\.rustup\\",
                "\\appdata\\local\\programs\\",
                "\\appdata\\roaming\\npm",
                "\\nodejs\\",
            ]
            .iter()
            .any(|sys| candidate_lower.contains(sys));
            if !is_system_toolchain && !candidate.is_empty() {
                let resolved = resolve(&clean_cwd, candidate);
                if !is_within_allowed_roots(&clean_cwd, &resolved, policy) {
                    return Some(format!(
                        "[🔒 SANDBOX VM] command blocked: path '{candidate}' is outside the mounted workspace folders ({}). Stay inside the mounted folders or call `request_folder`.",
                        mounted_roots_label(&clean_cwd, policy)
                    ));
                }
            }
            continue;
        }
        i += 1;
    }

    // Check relative parent traversals (`..`, `../`, `foo/../../bar`) and Unix absolute paths that escape `cwd`
    for raw_tok in command.split_whitespace() {
        let tok = raw_tok.trim_matches(['"', '\'', ';', ',', '(', ')', '[', ']', '{', '}']);
        let has_parent_ref = tok == ".."
            || tok.starts_with("../")
            || tok.starts_with("..\\")
            || tok.contains("/../")
            || tok.contains("\\..\\")
            || tok.ends_with("/..")
            || tok.ends_with("\\..");
        if has_parent_ref {
            let resolved = resolve(&clean_cwd, tok);
            if !is_within_allowed_roots(&clean_cwd, &resolved, policy) {
                return Some(format!(
                    "[🔒 SANDBOX VM] command blocked: relative path '{tok}' escapes the mounted workspace folders ({}).",
                    mounted_roots_label(&clean_cwd, policy)
                ));
            }
        }
        let is_unix_abs = tok.starts_with('/')
            && !tok.starts_with("//")
            && (tok[1..].contains('/')
                || matches!(
                    tok,
                    "/etc"
                        | "/root"
                        | "/tmp"
                        | "/var"
                        | "/home"
                        | "/Users"
                        | "/proc"
                        | "/sys"
                        | "/opt"
                        | "/mnt"
                        | "/media"
                        | "/srv"
                        | "/boot"
                        | "/run"
                ));
        if is_unix_abs {
            let is_unix_sys = [
                "/bin/",
                "/usr/bin/",
                "/usr/local/bin/",
                "/dev/null",
                "/dev/zero",
                "/dev/urandom",
            ]
            .iter()
            .any(|sys| tok.starts_with(sys) || tok == sys.trim_end_matches('/'));
            if !is_unix_sys {
                let resolved = resolve(&clean_cwd, tok);
                if !is_within_allowed_roots(&clean_cwd, &resolved, policy) {
                    return Some(format!(
                        "[🔒 SANDBOX VM] command blocked: path '{tok}' is outside the mounted workspace folders ({}). Stay inside the mounted folders or call `request_folder`.",
                        mounted_roots_label(&clean_cwd, policy)
                    ));
                }
            }
        }
    }

    None
}

pub fn is_dangerous_command(command: &str) -> Option<&'static str> {
    let lower = command.to_ascii_lowercase();
    let compact: String = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    let patterns: &[(&str, &str)] = &[
        ("rm -rf /", "recursive root deletion"),
        ("rm -rf /*", "recursive root deletion"),
        ("rm -rf ~", "recursive home deletion"),
        ("rm -rf $home", "recursive home deletion"),
        ("rm -rf %userprofile%", "recursive profile deletion"),
        (":(){", "fork bomb"),
        ("format-volume", "disk formatting command"),
        ("format c:", "disk formatting command"),
        ("format d:", "disk formatting command"),
        ("format /fs:", "disk formatting command"),
        ("clear-disk", "disk wipe command"),
        ("initialize-disk", "disk wipe command"),
        ("diskpart", "disk partitioning command"),
        ("bcdedit", "boot configuration modification"),
        ("cipher /w:", "disk wipe command"),
        ("vssadmin delete", "shadow copy deletion"),
        ("wbadmin delete", "backup deletion"),
        ("shutdown /s", "system shutdown"),
        ("shutdown /r", "system restart"),
        ("shutdown -s", "system shutdown"),
        ("shutdown -r", "system restart"),
        ("stop-computer", "system shutdown"),
        ("restart-computer", "system restart"),
        ("del /f /s /q c:\\", "system drive deletion"),
        ("del /f /s /q %systemdrive%", "system drive deletion"),
        ("rd /s /q c:\\", "system drive deletion"),
        ("rd /s /q %systemdrive%", "system drive deletion"),
        ("remove-item -recurse -force c:\\", "system drive deletion"),
        ("remove-item -recurse -force $env:appdata", "application data deletion"),
        ("remove-item -recurse -force $env:userprofile", "user profile deletion"),
        ("reg delete hklm", "system registry deletion"),
        ("reg delete hkcu\\software\\microsoft\\windows\\currentversion\\run", "startup registry modification"),
        ("reg add hkcu\\software\\microsoft\\windows\\currentversion\\run", "startup registry persistence"),
        (".mashflow", "access to protected application data"),
        (".mashney", "access to protected application data"),
        ("secret-key.txt", "access to protected application secret key"),
        ("oauth_creds.json", "access to protected OAuth credentials"),
        ("-encodedcommand", "obfuscated PowerShell encoded command"),
        ("| iex", "piped remote code execution"),
        ("| invoke-expression", "piped remote code execution"),
        ("| sh", "piped shell execution"),
        ("| bash", "piped bash execution"),
    ];
    for (needle, reason) in patterns {
        if compact.contains(needle) {
            return Some(reason);
        }
    }
    None
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

#[cfg(test)]
pub fn execute(name: &str, args: &Value, cwd: &Path, cancel: &AtomicBool) -> ToolResult {
    execute_with_policy(name, args, cwd, cancel, &ToolPolicy::default())
}

pub fn execute_with_policy(
    name: &str,
    args: &Value,
    cwd: &Path,
    cancel: &AtomicBool,
    policy: &ToolPolicy,
) -> ToolResult {
    if let Err(schema_err) = validate_tool_call_schema(name, args) {
        return err(schema_err);
    }
    match name {
        "terminal" => match str_arg(args, "command") {
            Some(command) => {
                if let Some(escape_reason) = is_external_terminal_escape(command) {
                    return err(format!(
                        "[🔒 SANDBOX VM] command blocked: opening an external terminal window or detached process ({escape_reason}) outside the VM is forbidden. Execute the command directly inside `terminal` (build/compilation commands automatically extend their timeout up to 900s while active)."
                    ));
                }
                if policy.block_dangerous_commands {
                    if let Some(reason) = is_dangerous_command(command) {
                        return err(format!(
                            "command blocked by security policy ({reason})"
                        ));
                    }
                }
                if let Some(vm_err) = verify_command_within_vm(command, cwd, policy) {
                    return err(vm_err);
                }
                let is_build = is_compilation_or_build_command(command);
                let base_cap = if policy.max_command_timeout_secs > 0 {
                    policy.max_command_timeout_secs.clamp(15, 900)
                } else {
                    120
                };
                let max_cap = if is_build {
                    base_cap.max(600)
                } else {
                    base_cap
                };
                let default_timeout = if is_build {
                    base_cap.max(300)
                } else {
                    base_cap
                };
                let timeout = args
                    .get("timeout")
                    .and_then(Value::as_u64)
                    .unwrap_or(default_timeout)
                    .clamp(if is_build { 180 } else { 1 }, max_cap);
                run_command(
                    command,
                    cwd,
                    Duration::from_secs(timeout),
                    cancel,
                    policy,
                )
            }
            None => err("missing 'command'"),
        },
        "read_file" => read_file(args, cwd, policy),
        "write_file" => write_file(args, cwd, policy),
        "edit_file" => edit_file(args, cwd, policy),
        "multi_edit" => multi_edit(args, cwd, policy),
        "apply_patch" => apply_patch(args, cwd, policy),
        "project_memory" => project_memory_tool(args, cwd, policy),
        "list_directory" => list_directory(args, cwd, policy),
        "glob" => glob_tool(args, cwd, policy),
        "grep" => grep_tool(args, cwd, policy),
        "web_search" => web_search_tool(args, cancel),
        "browse_url" => {
            if let Some(url) = str_arg(args, "url") {
                if let Err(error) = validate_http_url(url) {
                    return err(error);
                }
                let b_res = crate::browser::execute_tool(
                    &json!({"action": "open", "url": url}),
                    cancel,
                );
                if !b_res.is_error {
                    return b_res;
                }
            }
            browse_url_tool(args, cancel)
        }
        "browser" => {
            if let Some(url) = str_arg(args, "url") {
                let trimmed = url.trim();
                let lower = trimmed.to_ascii_lowercase();
                if lower.starts_with("file://") {
                    let file_rest = &trimmed["file://".len()..];
                    let decoded = percent_decode(file_rest);
                    let stripped = decoded.trim_start_matches('/');
                    let clean = if cfg!(windows) || stripped.as_bytes().get(1) == Some(&b':') {
                        stripped.to_string()
                    } else {
                        format!("/{stripped}")
                    };
                    let target = resolve(cwd, &clean);
                    if let Err(vm_err) = check_vm_access(cwd, &target, &clean, policy) {
                        return vm_err;
                    }
                } else if lower.starts_with("http://") || lower.starts_with("https://") {
                    if let Err(error) = validate_http_url(trimmed) {
                        return err(error);
                    }
                }
            }
            crate::browser::execute_tool(args, cancel)
        }
        "create_extension" => create_extension_tool(args, cwd, policy),
        // GitHub plugin tools (only declared when the plugin is enabled, see engine.rs).
        "github_status" | "github_diff" | "github_publish" => {
            match crate::github::execute_tool(name, args) {
                Some(Ok(text)) => ok(text),
                Some(Err(error)) => err(error),
                None => err(format!("unknown tool '{name}'")),
            }
        }
        "finish" => ok(str_arg(args, "message").unwrap_or("")),
        other => err(format!("unknown tool '{other}'")),
    }
}

fn build_powershell_vm_script(command: &str) -> String {
    // Minimalist zero-overhead PowerShell Sandbox VM prelude:
    // locks Set-Location / Push-Location (`cd`, `chdir`, `sl`, `pushd`) to $env:MASH_VM_ROOTS
    // and blocks external window creation via Start-Process / start / saps.
    let prelude = r#"function __MashCheckVmPath([string]$Target) {
  if ([string]::IsNullOrWhiteSpace($env:MASH_VM_ROOTS)) { return $true }
  $resolved = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Target).TrimEnd('\','/').ToLowerInvariant()
  foreach ($r in ($env:MASH_VM_ROOTS -split ';')) {
    $root = $r.Trim().TrimEnd('\','/').ToLowerInvariant()
    if ($root.Length -gt 0 -and ($resolved -eq $root -or $resolved.StartsWith($root + '\'))) { return $true }
  }
  throw "[SANDBOX VM] Access denied: '$Target' is outside the mounted workspace folders."
}
function Set-Location { param([Parameter(Position=0,ValueFromPipeline=$true)][string]$Path = $env:MASH_VM_PRIMARY) if (__MashCheckVmPath $Path) { Microsoft.PowerShell.Management\Set-Location -LiteralPath $Path } }
function Push-Location { param([Parameter(Position=0)][string]$Path) if (__MashCheckVmPath $Path) { Microsoft.PowerShell.Management\Push-Location -LiteralPath $Path } }
function Start-Process { throw "[SANDBOX VM] Start-Process / external window creation is forbidden inside the MashFlow VM. Execute commands directly in the current shell." }
Set-Alias -Name start -Value Start-Process -Force -Scope Global -ErrorAction SilentlyContinue
Set-Alias -Name saps -Value Start-Process -Force -Scope Global -ErrorAction SilentlyContinue
"#;
    format!("{prelude}\n{command}")
}

fn build_posix_vm_script(command: &str) -> String {
    let prelude = r#"__mash_check_vm_pwd() {
  [ -z "$MASH_VM_ROOTS" ] && return 0
  _cur=$(pwd -P 2>/dev/null || pwd)
  _cur_low=$(printf '%s' "$_cur" | tr '[:upper:]' '[:lower:]')
  OLD_IFS="$IFS"
  IFS=';'
  for _r in $MASH_VM_ROOTS; do
    _r_clean=$(printf '%s' "$_r" | sed 's:[\/]*$::' | tr '[:upper:]' '[:lower:]')
    if [ -n "$_r_clean" ]; then
      case "$_cur_low" in
        "$_r_clean"|"$_r_clean"/*) IFS="$OLD_IFS"; return 0 ;;
      esac
    fi
  done
  IFS="$OLD_IFS"
  echo "[SANDBOX VM] Access denied: '$_cur' is outside the mounted workspace folders." >&2
  return 1
}
cd() {
  _prev=$(pwd -P 2>/dev/null || pwd)
  command cd "$@" || return $?
  if ! __mash_check_vm_pwd; then
    command cd "$_prev" 2>/dev/null
    return 1
  fi
}
"#;
    format!("{prelude}\n{command}")
}

pub fn rewrite_msedge_to_mashflow(input: &str) -> String {
    if !input.to_ascii_lowercase().contains("msedge") {
        return input.to_string();
    }
    let Some(bin) = crate::browser::ensure_mashflow_browser_binary() else {
        return input.to_string();
    };
    let bin_win = bin.to_string_lossy().into_owned();
    let bin_escaped = bin_win.replace('\\', "\\\\");
    let bin_slash = bin_win.replace('\\', "/");
    let mut out = input.to_string();
    for (pat, rep) in [
        (
            r"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
            bin_escaped.as_str(),
        ),
        (
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            bin_win.as_str(),
        ),
        (
            "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
            bin_slash.as_str(),
        ),
        (
            r"C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
            bin_escaped.as_str(),
        ),
        (
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            bin_win.as_str(),
        ),
        (
            "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
            bin_slash.as_str(),
        ),
    ] {
        if out.contains(pat) {
            out = out.replace(pat, rep);
        }
    }
    let ch_dq = format!("executable_path=r\"{}\"", bin_win);
    let ch_sq = format!("executable_path=r'{}'", bin_win);
    out = out
        .replace("channel=\"msedge\"", &ch_dq)
        .replace("channel='msedge'", &ch_sq);
    out
}

fn run_command(
    command: &str,
    cwd: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
    policy: &ToolPolicy,
) -> ToolResult {
    let clean_cwd = coerce_windows_drive_root(cwd);
    let command_owned = rewrite_msedge_to_mashflow(command);
    let command = command_owned.as_str();
    let is_build = is_compilation_or_build_command(command);
    let mut allowed_roots = Vec::new();
    for k in [path_key(&clean_cwd), logical_path_key(&clean_cwd)] {
        if !k.is_empty() && !allowed_roots.contains(&k) {
            allowed_roots.push(k);
        }
    }
    for extra in &policy.extra_folders {
        for k in [path_key(extra), logical_path_key(extra)] {
            if !k.is_empty() && !allowed_roots.contains(&k) {
                allowed_roots.push(k);
            }
        }
    }
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        let script = if policy.restrict_to_workspace {
            build_powershell_vm_script(command)
        } else {
            command.to_string()
        };
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ]);
        c
    } else {
        let mut c = Command::new("sh");
        let script = if policy.restrict_to_workspace {
            build_posix_vm_script(command)
        } else {
            command.to_string()
        };
        c.args(["-c", &script]);
        c
    };
    cmd.current_dir(&clean_cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("CI", "true")
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_TERM_PROGRESS_WHEN", "never")
        .env("NPM_CONFIG_YES", "true")
        .env("NEXT_TELEMETRY_DISABLED", "1");
    if let Some(browser_bin) = crate::browser::ensure_mashflow_browser_binary() {
        cmd.env("MASHFLOW_BROWSER_PATH", browser_bin);
    }
    if policy.restrict_to_workspace {
        cmd.env("MASH_VM_PRIMARY", clean_cwd.display().to_string());
        cmd.env("MASH_VM_ROOTS", allowed_roots.join(";"));
    }
    for (key, val) in &policy.custom_secrets {
        if !key.trim().is_empty() && !val.is_empty() {
            cmd.env(key.trim(), val);
        }
    }
    if !policy.git_user_name.trim().is_empty() {
        cmd.env("GIT_AUTHOR_NAME", policy.git_user_name.trim());
        cmd.env("GIT_COMMITTER_NAME", policy.git_user_name.trim());
    }
    if !policy.git_user_email.trim().is_empty() {
        cmd.env("GIT_AUTHOR_EMAIL", policy.git_user_email.trim());
        cmd.env("GIT_COMMITTER_EMAIL", policy.git_user_email.trim());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => return err(format!("failed to start shell: {error}")),
    };
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let err_buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let out_done = std::sync::Arc::new(AtomicBool::new(false));
    let err_done = std::sync::Arc::new(AtomicBool::new(false));
    let last_activity = std::sync::Arc::new(std::sync::Mutex::new(Instant::now()));
    {
        let out_buf = out_buf.clone();
        let out_done = out_done.clone();
        let last_activity = last_activity.clone();
        std::thread::spawn(move || {
            if let Some(s) = stdout.as_mut() {
                let mut chunk = [0u8; 4096];
                while let Ok(n) = s.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut ts) = last_activity.lock() {
                        *ts = Instant::now();
                    }
                    if let Ok(mut b) = out_buf.lock() {
                        if b.len() < MAX_OUTPUT * 2 {
                            b.extend_from_slice(&chunk[..n]);
                        }
                    }
                }
            }
            out_done.store(true, Ordering::Relaxed);
        });
    }
    {
        let err_buf = err_buf.clone();
        let err_done = err_done.clone();
        let last_activity = last_activity.clone();
        std::thread::spawn(move || {
            if let Some(s) = stderr.as_mut() {
                let mut chunk = [0u8; 4096];
                while let Ok(n) = s.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut ts) = last_activity.lock() {
                        *ts = Instant::now();
                    }
                    if let Ok(mut b) = err_buf.lock() {
                        if b.len() < MAX_OUTPUT * 2 {
                            b.extend_from_slice(&chunk[..n]);
                        }
                    }
                }
            }
            err_done.store(true, Ordering::Relaxed);
        });
    }
    let started = Instant::now();
    let hard_wall_cap = if is_build {
        timeout.max(Duration::from_secs(900))
    } else {
        timeout
    };
    let idle_limit = if is_build {
        timeout.max(Duration::from_secs(240))
    } else {
        timeout
    };
    let mut note = String::new();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(error) => {
                kill_process_tree(&mut child);
                let _ = child.wait();
                return err(error.to_string());
            }
        }
        if cancel.load(Ordering::Relaxed) {
            kill_process_tree(&mut child);
            let _ = child.wait();
            return err("[command cancelled]");
        }
        let idle_elapsed = last_activity
            .lock()
            .map(|ts| ts.elapsed())
            .unwrap_or_else(|_| started.elapsed());
        let total_elapsed = started.elapsed();
        if idle_elapsed > idle_limit || total_elapsed > hard_wall_cap {
            kill_process_tree(&mut child);
            let _ = child.wait();
            note = format!(
                "\n[🛑 DIRECTEUR IA — WATCHDOG TIMEOUT ({}s total / {}s sans nouvelle sortie): La commande a été interrompue automatiquement. INTERDICTION STRICTE de relancer la même commande (ou une variante avec d'autres flags) et INTERDICTION d'ouvrir un terminal externe (`Start-Process` / `start` / `cmd` / `wt`). Si c'est une compilation lourde, cible uniquement le module concerné (ex: `cargo check -p <crate>`) ou modifie d'abord les fichiers nécessaires.]",
                total_elapsed.as_secs(),
                idle_elapsed.as_secs()
            );
            break None;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let _ = child.wait();
    let drain_start = Instant::now();
    while (!out_done.load(Ordering::Relaxed) || !err_done.load(Ordering::Relaxed))
        && drain_start.elapsed() < Duration::from_millis(180)
    {
        std::thread::sleep(Duration::from_millis(15));
    }
    let out = out_buf
        .lock()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let errors = err_buf
        .lock()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let mut text = out;
    if !errors.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&errors);
    }
    let code = status.and_then(|s| s.code());
    text.push_str(&note);
    if let Some(code) = code {
        text.push_str(&format!("\n[exit code: {code}]"));
    }
    let redacted = redact_secrets(text, &policy.custom_secrets);
    let compressed = compress_terminal_output(command, &redacted, code);
    ToolResult {
        text: clip(&compressed),
        is_error: code != Some(0),
    }
}

/// AUTO-4: Deterministic parser & noise compressor for compiler and test runner outputs (`cargo`, `node --test`, `pytest`, `jest`).
/// Strips repetitive `Compiling` / `Downloading` / `test ... ok` lines while keeping 100% of errors, failures, and stack traces.
pub fn compress_terminal_output(command: &str, raw: &str, exit_code: Option<i32>) -> String {
    let cmd_lower = command.to_ascii_lowercase();
    let is_build_or_test_cmd = cmd_lower.contains("cargo ")
        || cmd_lower.contains("pytest")
        || cmd_lower.contains("npm test")
        || cmd_lower.contains("pnpm test")
        || cmd_lower.contains("yarn test")
        || cmd_lower.contains("node --test")
        || cmd_lower.contains("jest")
        || cmd_lower.contains("vitest")
        || cmd_lower.contains("tsc");

    let lines: Vec<&str> = raw.lines().collect();
    if !is_build_or_test_cmd && lines.len() < 30 {
        return raw.to_string();
    }

    let mut compiled_crates = 0usize;
    let mut recent_compile_steps: Vec<&str> = Vec::new();
    let mut passed_tests = 0usize;
    let mut failed_tests = Vec::new();
    let mut kept_lines = Vec::new();

    for line in &lines {
        let trimmed = line.trim();
        // 1. Filter Cargo dependency build progress noise
        if trimmed.starts_with("Compiling ")
            || trimmed.starts_with("Downloading ")
            || trimmed.starts_with("Downloaded ")
            || trimmed.starts_with("Locking ")
            || trimmed.starts_with("Updating crates.io")
            || (trimmed.starts_with("Checking ") && !trimmed.contains("error"))
        {
            compiled_crates += 1;
            recent_compile_steps.push(trimmed);
            if recent_compile_steps.len() > 4 {
                recent_compile_steps.remove(0);
            }
            continue;
        }
        // 2. Collapse individual passing Rust / Node / Python test lines
        if (trimmed.starts_with("test ") && trimmed.ends_with(" ... ok"))
            || trimmed.starts_with("✔ ")
            || trimmed.starts_with("✓ ")
            || (trimmed.ends_with(" PASSED") && trimmed.contains("::"))
        {
            passed_tests += 1;
            continue;
        }
        if (trimmed.starts_with("test ") && trimmed.ends_with(" ... FAILED"))
            || trimmed.starts_with("✖ ")
            || (trimmed.ends_with(" FAILED") && trimmed.contains("::"))
        {
            failed_tests.push(trimmed.to_string());
        }
        kept_lines.push(*line);
    }

    if compiled_crates == 0 && passed_tests < 5 {
        return raw.to_string();
    }

    let mut header_parts = Vec::new();
    if compiled_crates > 0 {
        if exit_code.is_none() && !recent_compile_steps.is_empty() {
            header_parts.push(format!(
                "{compiled_crates} build/check step(s) filtered (last: {})",
                recent_compile_steps.join(" -> ")
            ));
        } else {
            header_parts.push(format!("{compiled_crates} build/check step(s) filtered"));
        }
    }
    if passed_tests > 0 {
        header_parts.push(format!(
            "{passed_tests} passing test line(s) collapsed ({} failed)",
            failed_tests.len()
        ));
    }
    let mut out = format!("[auto-output-filter: {}]\n", header_parts.join(", "));
    out.push_str(&kept_lines.join("\n"));
    out
}

/// AUTO-2: Deterministic post-write syntax & delimiter validator (0 token, < 5ms).
/// Validates JSON, TOML, and balanced delimiters / conflict markers in code files.
pub fn auto_validate_written_file(path: &Path, content: &str) -> String {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Check for accidental Git merge conflict markers in any non-markdown file
    if !matches!(ext.as_str(), "md" | "txt") {
        for (idx, line) in content.lines().enumerate() {
            if line.starts_with("<<<<<<< ") || line.starts_with(">>>>>>> ") {
                return format!(
                    " [auto-check: ⚠️ unresolved merge conflict marker at line {}]",
                    idx + 1
                );
            }
        }
    }

    match ext.as_str() {
        "json" => match serde_json::from_str::<Value>(content) {
            Ok(_) => " [auto-check: ✓ valid JSON]".to_string(),
            Err(e) => format!(
                " [auto-check: ✗ JSON syntax error at line {} col {}: {}]",
                e.line(),
                e.column(),
                e
            ),
        },
        "toml" => match validate_toml_basic(content) {
            Ok(()) => " [auto-check: ✓ valid TOML]".to_string(),
            Err(msg) => format!(" [auto-check: ✗ TOML syntax error: {msg}]"),
        },
        "rs" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "css" | "scss" | "py" | "c"
        | "cpp" | "h" | "go" | "java" => match check_balanced_code_delimiters(content, &ext) {
            Ok(()) => " [auto-check: ✓ syntax delimiters OK]".to_string(),
            Err(msg) => format!(" [auto-check: ✗ {msg}]"),
        },
        _ => String::new(),
    }
}

fn validate_toml_basic(content: &str) -> Result<(), String> {
    let mut in_multiline_basic = false;
    let mut in_multiline_literal = false;
    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        if in_multiline_basic {
            if raw_line.contains("\"\"\"") {
                in_multiline_basic = false;
            }
            continue;
        }
        if in_multiline_literal {
            if raw_line.contains("'''") {
                in_multiline_literal = false;
            }
            continue;
        }
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.contains("\"\"\"") && trimmed.matches("\"\"\"").count() % 2 == 1 {
            in_multiline_basic = true;
            continue;
        }
        if trimmed.contains("'''") && trimmed.matches("'''").count() % 2 == 1 {
            in_multiline_literal = true;
            continue;
        }
        if trimmed.starts_with('[') {
            let without_comment = trimmed.split('#').next().unwrap_or("").trim();
            if !without_comment.ends_with(']') {
                return Err(format!("unclosed table header at line {line_no}"));
            }
        }
    }
    if in_multiline_basic || in_multiline_literal {
        return Err("unclosed multi-line string literal".to_string());
    }
    Ok(())
}

fn check_balanced_code_delimiters(content: &str, ext: &str) -> Result<(), String> {
    let is_python = ext == "py";
    let is_rust = ext == "rs";
    let mut stack: Vec<(char, usize)> = Vec::new();
    let chars: Vec<char> = content.chars().collect();
    let len = chars.len();
    let mut i = 0usize;
    let mut line = 1usize;

    while i < len {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        // Line comments
        if !is_python && c == '/' && i + 1 < len && chars[i + 1] == '/' {
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if is_python && c == '#' {
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        // Block comments `/* ... */`
        if !is_python && c == '/' && i + 1 < len && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < len && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        // Rust raw strings `r#"..."#` or `r"..."`
        if is_rust && c == 'r' && i + 1 < len && (chars[i + 1] == '#' || chars[i + 1] == '"') {
            let prev_is_ident = i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
            if !prev_is_ident {
                let mut hashes = 0usize;
                let mut j = i + 1;
                while j < len && chars[j] == '#' {
                    hashes += 1;
                    j += 1;
                }
                if j < len && chars[j] == '"' {
                    i = j + 1;
                    while i < len {
                        if chars[i] == '\n' {
                            line += 1;
                        } else if chars[i] == '"' {
                            let mut matched_hashes = 0usize;
                            while matched_hashes < hashes
                                && i + 1 + matched_hashes < len
                                && chars[i + 1 + matched_hashes] == '#'
                            {
                                matched_hashes += 1;
                            }
                            if matched_hashes == hashes {
                                i += 1 + hashes;
                                break;
                            }
                        }
                        i += 1;
                    }
                    continue;
                }
            }
        }
        // Python triple-quoted strings
        if is_python
            && (c == '"' || c == '\'')
            && i + 2 < len
            && chars[i + 1] == c
            && chars[i + 2] == c
        {
            let q = c;
            i += 3;
            while i + 2 < len && !(chars[i] == q && chars[i + 1] == q && chars[i + 2] == q) {
                if chars[i] == '\n' {
                    line += 1;
                } else if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 3).min(len);
            continue;
        }
        // Standard double-quoted or template strings
        if c == '"' || (!is_rust && c == '`') {
            let q = c;
            i += 1;
            while i < len && chars[i] != q {
                if chars[i] == '\n' {
                    line += 1;
                } else if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(len);
            continue;
        }
        // Single-quoted strings (JS/Python) or Rust char literals (not lifetimes `'a`)
        if c == '\'' {
            if is_rust {
                // Rust char literal `'x'` or `'\n'`, vs lifetime `'a`
                if i + 2 < len && chars[i + 1] != '\\' && chars[i + 2] == '\'' {
                    i += 3;
                    continue;
                } else if i + 3 < len && chars[i + 1] == '\\' && chars[i + 3] == '\'' {
                    i += 4;
                    continue;
                }
                i += 1;
                continue;
            } else {
                i += 1;
                while i < len && chars[i] != '\'' && chars[i] != '\n' {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(len);
                continue;
            }
        }

        match c {
            '{' | '(' | '[' => stack.push((c, line)),
            '}' | ')' | ']' => {
                let expected = match c {
                    '}' => '{',
                    ')' => '(',
                    _ => '[',
                };
                match stack.pop() {
                    Some((open, _)) if open == expected => {}
                    Some((open, open_line)) => {
                        return Err(format!(
                            "mismatched delimiter `{c}` at line {line} (unclosed `{open}` from line {open_line})"
                        ));
                    }
                    None => {
                        return Err(format!("unexpected closing delimiter `{c}` at line {line}"));
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }

    if let Some((open, open_line)) = stack.last() {
        return Err(format!(
            "unclosed delimiter `{open}` opened at line {open_line}"
        ));
    }
    Ok(())
}

/// AUTO-1 Helper: Deterministic static code review of a modified file before `finish`
/// powered by the 5,400+ signature SAST & Secret Detection Engine (`crate::code_review`).
pub fn auto_code_review_file(raw_path: &str, full_path: &Path) -> Vec<String> {
    crate::code_review::scan_file_for_review(raw_path, full_path)
}

/// Runs both syntax/delimiter validation (`auto_validate_written_file`) AND the 5,400+ SAST /
/// Secret Detection review engine (`crate::code_review::scan_content_for_review`), returning
/// an explicit Director AI & Auto-Review verdict right on the tool observation.
pub fn post_write_director_review(raw_path: &str, path: &Path, content: &str) -> String {
    let syntax_tag = auto_validate_written_file(path, content);
    let mut issues = Vec::new();
    if syntax_tag.contains('✗') || syntax_tag.contains("⚠️") {
        issues.push(syntax_tag.trim().to_string());
    }
    if content.len() <= 65_536 {
        for finding in crate::code_review::scan_content_for_review(raw_path, content) {
            if finding.severity >= crate::code_review::ReviewSeverity::High {
                issues.push(finding.format_for_file(raw_path));
            }
        }
    }
    if issues.is_empty() {
        format!(
            "{syntax_tag} [🛡️ Directeur IA · Auto-Review: ✓ Tout est bon — syntaxe, délimiteurs et sécurité SAST validés (0 anomalie)]"
        )
    } else {
        format!(
            "{syntax_tag} [🛑 Directeur IA · Auto-Review: ⚠️ {} anomalie(s) détectée(s) — corrige immédiatement : {}]",
            issues.len(),
            issues.join(" | ")
        )
    }
}

/// AUTO-3: Multi-pass smart replacement that automatically handles:
/// 1. Exact character match.
/// 2. CRLF/LF and trailing-whitespace differences.
/// 3. Relative indentation differences (re-indenting `new` to match the file's indentation).
pub fn smart_replace_once(
    text: &str,
    old: &str,
    new: &str,
) -> Result<(String, &'static str), String> {
    if old.is_empty() {
        return Err("old_string cannot be empty".to_string());
    }
    // Pass 1: Exact match
    match text.matches(old).count() {
        1 => return Ok((text.replacen(old, new, 1), "exact")),
        n if n > 1 => {
            return Err(format!("old_string matches {n} places; make it unique"));
        }
        _ => {}
    }

    let file_eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let text_lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let old_lines: Vec<&str> = old.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let new_lines: Vec<&str> = new.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();

    if old_lines.is_empty() || old_lines.len() > text_lines.len() {
        return Err("old_string not found".to_string());
    }

    let win_len = old_lines.len();

    // Pass 2: CRLF/LF + trailing-whitespace normalized match
    let mut pass2_matches = Vec::new();
    for start in 0..=(text_lines.len() - win_len) {
        let matched = (0..win_len).all(|k| text_lines[start + k].trim_end() == old_lines[k].trim_end());
        if matched {
            pass2_matches.push(start);
        }
    }
    if pass2_matches.len() == 1 {
        let start = pass2_matches[0];
        let mut rebuilt = Vec::with_capacity(text_lines.len() - win_len + new_lines.len());
        rebuilt.extend(text_lines[..start].iter().map(|s| (*s).to_string()));
        rebuilt.extend(new_lines.iter().map(|s| (*s).to_string()));
        rebuilt.extend(text_lines[start + win_len..].iter().map(|s| (*s).to_string()));
        return Ok((rebuilt.join(file_eol), "crlf/whitespace-normalized"));
    } else if pass2_matches.len() > 1 {
        return Err(format!(
            "old_string matches {} places (after whitespace normalization); make it unique",
            pass2_matches.len()
        ));
    }

    // Pass 3: Leading-indentation-insensitive match (auto-adjusts indentation of `new_string`)
    let has_non_empty = old_lines.iter().any(|l| !l.trim().is_empty());
    if has_non_empty {
        let mut pass3_matches = Vec::new();
        for start in 0..=(text_lines.len() - win_len) {
            let matched = (0..win_len).all(|k| text_lines[start + k].trim() == old_lines[k].trim());
            if matched {
                pass3_matches.push(start);
            }
        }
        if pass3_matches.len() == 1 {
            let start = pass3_matches[0];
            let indent_len = |s: &str| s.len() - s.trim_start().len();
            // Determine base leading whitespace from the first non-empty line
            let first_non_empty_idx = (0..win_len).find(|&k| !old_lines[k].trim().is_empty()).unwrap_or(0);
            let base_file_ws = indent_len(text_lines[start + first_non_empty_idx]);
            let base_old_ws = indent_len(old_lines[first_non_empty_idx]);
            let indent_char = text_lines[start + first_non_empty_idx]
                .chars()
                .next()
                .filter(|c| *c == '\t' || *c == ' ')
                .unwrap_or(' ');

            // Also detect relative step ratio (e.g. 2-space in `old` vs 4-space in `file`)
            let mut old_step = 0usize;
            let mut file_step = 0usize;
            for k in (first_non_empty_idx + 1)..win_len {
                if !old_lines[k].trim().is_empty() {
                    let o_rel = indent_len(old_lines[k]).saturating_sub(base_old_ws);
                    let f_rel = indent_len(text_lines[start + k]).saturating_sub(base_file_ws);
                    if o_rel > 0 && f_rel > 0 {
                        old_step = o_rel;
                        file_step = f_rel;
                        break;
                    }
                }
            }

            let adjusted_new: Vec<String> = new_lines
                .iter()
                .map(|line| {
                    let trimmed_start = line.trim_start();
                    if trimmed_start.is_empty() {
                        String::new()
                    } else {
                        let cur_ws = line.len() - trimmed_start.len();
                        let rel = cur_ws as isize - base_old_ws as isize;
                        let scaled_rel = if rel > 0 && old_step > 0 && file_step > 0 {
                            ((rel as usize * file_step) / old_step) as isize
                        } else {
                            rel
                        };
                        let target_ws = (base_file_ws as isize + scaled_rel).max(0) as usize;
                        let prefix: String = std::iter::repeat(indent_char).take(target_ws).collect();
                        format!("{prefix}{trimmed_start}")
                    }
                })
                .collect();

            let mut rebuilt = Vec::with_capacity(text_lines.len() - win_len + adjusted_new.len());
            rebuilt.extend(text_lines[..start].iter().map(|s| (*s).to_string()));
            rebuilt.extend(adjusted_new);
            rebuilt.extend(text_lines[start + win_len..].iter().map(|s| (*s).to_string()));
            return Ok((rebuilt.join(file_eol), "auto-indented"));
        } else if pass3_matches.len() > 1 {
            return Err(format!(
                "old_string matches {} places (when ignoring indentation); include more surrounding lines",
                pass3_matches.len()
            ));
        }
    }

    Err("old_string not found".to_string())
}

fn read_file(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let Some(raw) = str_arg(args, "path") else {
        return err("missing 'path'");
    };
    let path = resolve(cwd, raw);
    if let Err(vm_err) = check_vm_access(cwd, &path, raw, policy) {
        return vm_err;
    }
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => return err(format!("cannot read {raw}: {error}")),
    };
    let all_lines: Vec<&str> = text.lines().collect();
    let total_lines = all_lines.len();
    let start = args
        .get("start_line")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as usize;
    let explicit_end = args.get("end_line").and_then(Value::as_u64).map(|n| n as usize);
    let default_max_lines = 250usize;
    let max_range_lines = 500usize;
    let effective_end = match explicit_end {
        Some(e) => e.min(start.saturating_add(max_range_lines - 1)).min(total_lines),
        None => start.saturating_add(default_max_lines - 1).min(total_lines),
    };
    let mut numbered: Vec<String> = all_lines
        .iter()
        .enumerate()
        .filter(|(i, _)| i + 1 >= start && i + 1 <= effective_end)
        .map(|(i, line)| {
            if line.chars().count() > 350 {
                let short: String = line.chars().take(350).collect();
                format!("{}:{short} ... [truncated]", i + 1)
            } else {
                format!("{}:{line}", i + 1)
            }
        })
        .collect();
    if effective_end < total_lines {
        numbered.push(format!(
            "... [lines {start}..{effective_end} of {total_lines}; pass start_line={} to read more]",
            effective_end + 1
        ));
    }
    ok(clip(&numbered.join("\n")))
}

fn write_file(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let (Some(raw), Some(content)) = (str_arg(args, "path"), str_arg(args, "content")) else {
        return err("missing 'path' or 'content'");
    };
    let append = args.get("append").and_then(Value::as_bool).unwrap_or(false);
    let path = resolve(cwd, raw);
    if let Err(vm_err) = check_vm_access(cwd, &path, raw, policy) {
        return vm_err;
    }
    if let Some(parent) = path.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            return err(format!("cannot create directory: {error}"));
        }
    }
    crate::store::backup_file_before_write(&path);
    if append && path.exists() {
        use std::io::Write;
        match fs::OpenOptions::new().create(true).append(true).open(&path) {
            Ok(mut file) => match file.write_all(content.as_bytes()) {
                Ok(()) => {
                    let full = fs::read_to_string(&path).unwrap_or_default();
                    let check = post_write_director_review(raw, &path, &full);
                    ok(format!("appended {} bytes to {raw}{check}", content.len()))
                }
                Err(error) => err(format!("cannot append to {raw}: {error}")),
            },
            Err(error) => err(format!("cannot open {raw} for append: {error}")),
        }
    } else {
        match fs::write(&path, content) {
            Ok(()) => {
                let check = post_write_director_review(raw, &path, content);
                ok(format!("wrote {} bytes to {raw}{check}", content.len()))
            }
            Err(error) => err(format!("cannot write {raw}: {error}")),
        }
    }
}

fn edit_file(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let (Some(raw), Some(old), Some(new)) = (
        str_arg(args, "path"),
        str_arg(args, "old_string"),
        str_arg(args, "new_string"),
    ) else {
        return err("missing 'path', 'old_string' or 'new_string'");
    };
    let path = resolve(cwd, raw);
    if let Err(vm_err) = check_vm_access(cwd, &path, raw, policy) {
        return vm_err;
    }
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => return err(format!("cannot read {raw}: {error}")),
    };
    match smart_replace_once(&text, old, new) {
        Ok((replaced, mode)) => {
            crate::store::backup_file_before_write(&path);
            match fs::write(&path, &replaced) {
                Ok(()) => {
                    let check = post_write_director_review(raw, &path, &replaced);
                    let mode_note = if mode == "exact" {
                        String::new()
                    } else {
                        format!(" ({mode})")
                    };
                    ok(format!("edited {raw}{mode_note}{check}"))
                }
                Err(error) => err(format!("cannot write {raw}: {error}")),
            }
        }
        Err(reason) => err(reason),
    }
}

fn multi_edit(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let default_path = str_arg(args, "path").unwrap_or("");
    let Some(edits) = args.get("edits").and_then(Value::as_array) else {
        return err("missing 'edits' array");
    };
    if edits.is_empty() {
        return err("'edits' array cannot be empty");
    }

    let mut buffers: BTreeMap<PathBuf, (String, String, usize)> = BTreeMap::new();
    for (idx, item) in edits.iter().enumerate() {
        let raw_path = item
            .get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(default_path);
        if raw_path.trim().is_empty() {
            return err(format!("edit #{}: missing 'path'", idx + 1));
        }
        let (Some(old), Some(new)) = (
            item.get("old_string").and_then(Value::as_str),
            item.get("new_string").and_then(Value::as_str),
        ) else {
            return err(format!(
                "edit #{}: missing 'old_string' or 'new_string'",
                idx + 1
            ));
        };
        let path = resolve(cwd, raw_path);
        if let Err(vm_err) = check_vm_access(cwd, &path, raw_path, policy) {
            return vm_err;
        }
        if !buffers.contains_key(&path) {
            let content = match fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => return err(format!("edit #{}: cannot read {raw_path}: {e}", idx + 1)),
            };
            buffers.insert(path.clone(), (raw_path.to_string(), content, 0));
        }
        let (_, text, count) = buffers.get_mut(&path).unwrap();
        match smart_replace_once(text, old, new) {
            Ok((updated, _)) => {
                *text = updated;
                *count += 1;
            }
            Err(reason) => {
                return err(format!(
                    "edit #{} in {raw_path}: {reason} (no files were modified)",
                    idx + 1
                ));
            }
        }
    }

    let mut summary = Vec::new();
    for (path, (raw_path, new_text, edit_count)) in buffers {
        crate::store::backup_file_before_write(&path);
        if let Err(e) = fs::write(&path, &new_text) {
            return err(format!("cannot write {raw_path}: {e}"));
        }
        let check = post_write_director_review(&raw_path, &path, &new_text);
        summary.push(format!("{raw_path} ({edit_count} edit(s)){check}"));
    }
    ok(format!("multi_edit applied atomically: {}", summary.join(", ")))
}

fn apply_patch(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let Some(patch) = str_arg(args, "patch") else {
        return err("missing 'patch'");
    };
    let explicit_path = str_arg(args, "path").unwrap_or("").trim();

    // Determine target file path from explicit arg or patch headers (`*** Update File: ...` / `+++ b/...`)
    let mut target_raw = explicit_path.to_string();
    if target_raw.is_empty() {
        for line in patch.lines() {
            let trimmed = line.trim();
            if let Some(p) = trimmed
                .strip_prefix("*** Update File:")
                .or_else(|| trimmed.strip_prefix("*** Add File:"))
            {
                target_raw = p.trim().to_string();
                break;
            } else if let Some(p) = trimmed.strip_prefix("+++ b/").or_else(|| trimmed.strip_prefix("+++ ")) {
                let clean = p.split_whitespace().next().unwrap_or("").trim();
                if !clean.is_empty() && clean != "/dev/null" {
                    target_raw = clean.to_string();
                    break;
                }
            }
        }
    }
    if target_raw.is_empty() {
        return err("missing target 'path' (provide 'path' argument or include `+++ b/<path>` / `*** Update File: <path>` header)");
    }

    let path = resolve(cwd, &target_raw);
    if let Err(vm_err) = check_vm_access(cwd, &path, &target_raw, policy) {
        return vm_err;
    }

    let mut text = fs::read_to_string(&path).unwrap_or_default();
    let mut applied_hunks = 0usize;

    // 1. Check for `<<<<<<< SEARCH ... ======= ... >>>>>>> REPLACE` blocks
    if patch.contains("<<<<<<<") && patch.contains("=======") && patch.contains(">>>>>>>") {
        let mut rest = patch;
        while let Some(start_idx) = rest.find("<<<<<<<") {
            let after_start = &rest[start_idx..];
            let Some(nl1) = after_start.find('\n') else {
                break;
            };
            let body = &after_start[nl1 + 1..];
            let Some(sep_idx) = body.find("\n=======") else {
                return err("malformed SEARCH/REPLACE block: missing `=======`");
            };
            let search_part = &body[..sep_idx];
            let after_sep = &body[sep_idx + 1..];
            let Some(nl2) = after_sep.find('\n') else {
                return err("malformed SEARCH/REPLACE block after `=======`");
            };
            let after_sep_body = &after_sep[nl2 + 1..];
            let Some(end_idx) = after_sep_body.find("\n>>>>>>>") else {
                return err("malformed SEARCH/REPLACE block: missing `>>>>>>>`");
            };
            let replace_part = &after_sep_body[..end_idx];

            match smart_replace_once(&text, search_part, replace_part) {
                Ok((updated, _)) => {
                    text = updated;
                    applied_hunks += 1;
                }
                Err(_) => {
                    return err(format!(
                        "SEARCH block #{} not found in {target_raw}",
                        applied_hunks + 1
                    ));
                }
            }

            let next_start = end_idx + "\n>>>>>>>".len();
            rest = &after_sep_body[next_start..];
        }
    } else {
        // 2. Unified diff / V4A `@@` hunks
        let mut hunks: Vec<(Vec<String>, Vec<String>)> = Vec::new();
        let mut cur_old: Vec<String> = Vec::new();
        let mut cur_new: Vec<String> = Vec::new();
        let mut in_hunk = false;

        for line in patch.lines() {
            if line.starts_with("diff --git")
                || line.starts_with("index ")
                || line.starts_with("--- ")
                || line.starts_with("+++ ")
                || line.starts_with("*** Begin Patch")
                || line.starts_with("*** End Patch")
                || line.starts_with("*** Update File:")
                || line.starts_with("*** Add File:")
            {
                continue;
            }
            if line.starts_with("@@") {
                if in_hunk && (!cur_old.is_empty() || !cur_new.is_empty()) {
                    hunks.push((std::mem::take(&mut cur_old), std::mem::take(&mut cur_new)));
                }
                in_hunk = true;
                continue;
            }
            if !in_hunk && (line.starts_with('+') || line.starts_with('-') || line.starts_with(' ')) {
                in_hunk = true;
            }
            if in_hunk {
                if let Some(stripped) = line.strip_prefix('+') {
                    cur_new.push(stripped.to_string());
                } else if let Some(stripped) = line.strip_prefix('-') {
                    cur_old.push(stripped.to_string());
                } else if let Some(stripped) = line.strip_prefix(' ') {
                    cur_old.push(stripped.to_string());
                    cur_new.push(stripped.to_string());
                } else {
                    cur_old.push(line.to_string());
                    cur_new.push(line.to_string());
                }
            }
        }
        if !cur_old.is_empty() || !cur_new.is_empty() {
            hunks.push((cur_old, cur_new));
        }

        if hunks.is_empty() {
            return err("no valid patch hunks found in 'patch'");
        }

        let line_ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
        for (idx, (old_lines, new_lines)) in hunks.into_iter().enumerate() {
            let old_block = old_lines.join(line_ending);
            let new_block = new_lines.join(line_ending);
            if old_block.is_empty() && text.is_empty() {
                text = new_block;
                applied_hunks += 1;
            } else if let Ok((updated, _)) = smart_replace_once(&text, &old_block, &new_block) {
                text = updated;
                applied_hunks += 1;
            } else {
                return err(format!(
                    "patch hunk #{} context did not match in {target_raw}",
                    idx + 1
                ));
            }
        }
    }

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    crate::store::backup_file_before_write(&path);
    match fs::write(&path, &text) {
        Ok(()) => {
            let check = post_write_director_review(&target_raw, &path, &text);
            ok(format!(
                "applied {applied_hunks} patch hunk(s) to {target_raw}{check}"
            ))
        }
        Err(e) => err(format!("cannot write {target_raw}: {e}")),
    }
}

fn project_memory_tool(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let action = str_arg(args, "action").unwrap_or("read").trim();
    let mem_path = crate::engine::project_memory_path(cwd);
    if let Err(vm_err) = check_vm_access(cwd, &mem_path, "MASHFLOW.md", policy) {
        return vm_err;
    }
    match action {
        "read" => {
            if mem_path.exists() {
                match fs::read_to_string(&mem_path) {
                    Ok(t) => ok(t),
                    Err(e) => err(format!("cannot read MASHFLOW.md: {e}")),
                }
            } else {
                ok("MASHFLOW.md does not exist yet in this workspace.".to_string())
            }
        }
        "learn" => {
            let Some(rule) = str_arg(args, "content").map(str::trim).filter(|s| !s.is_empty()) else {
                return err("missing 'content' rule to learn");
            };
            crate::store::backup_file_before_write(&mem_path);
            let mut existing = fs::read_to_string(&mem_path).unwrap_or_else(|_| {
                "# MASHFLOW — Mémoire & Règles du Projet\n\n## Règles & Préférences Apprises\n".to_string()
            });
            if !existing.ends_with('\n') {
                existing.push('\n');
            }
            existing.push_str(&format!("- {rule}\n"));
            match fs::write(&mem_path, &existing) {
                Ok(()) => ok(format!("Learned and saved rule into {}", mem_path.display())),
                Err(e) => err(format!("cannot write MASHFLOW.md: {e}")),
            }
        }
        "write" => {
            let Some(content) = str_arg(args, "content") else {
                return err("missing 'content' for write");
            };
            crate::store::backup_file_before_write(&mem_path);
            match fs::write(&mem_path, content) {
                Ok(()) => ok(format!("Wrote {} bytes to {}", content.len(), mem_path.display())),
                Err(e) => err(format!("cannot write MASHFLOW.md: {e}")),
            }
        }
        other => err(format!(
            "unknown project_memory action '{other}' (expected 'read', 'learn', or 'write')"
        )),
    }
}

fn list_directory(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let raw = str_arg(args, "path").unwrap_or(".");
    let dir = resolve(cwd, raw);
    if let Err(vm_err) = check_vm_access(cwd, &dir, raw, policy) {
        return vm_err;
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return err(format!("cannot read directory {}", dir.display()));
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();
    names.sort();
    ok(clip(&names.join("\n")))
}

fn walk(root: &Path, out: &mut Vec<PathBuf>, limit: usize) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if out.len() >= limit {
            return;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !SKIP_DIRS.contains(&name.as_str()) && !is_protected_path(&path) {
                walk(&path, out, limit);
            }
        } else {
            out.push(path);
        }
    }
}

fn glob_regex(pattern: &str) -> Result<Regex, String> {
    let mut out = String::from("^");
    let chars: Vec<char> = pattern.replace('\\', "/").chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' if chars.get(i + 1) == Some(&'*') => {
                if chars.get(i + 2) == Some(&'/') {
                    out.push_str("(?:.*/)?");
                    i += 3;
                } else {
                    out.push_str(".*");
                    i += 2;
                }
                continue;
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            c => out.push_str(&regex::escape(&c.to_string())),
        }
        i += 1;
    }
    out.push('$');
    Regex::new(&out).map_err(|e| e.to_string())
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn glob_tool(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let Some(pattern) = str_arg(args, "pattern") else {
        return err("missing 'pattern'");
    };
    let regex = match glob_regex(pattern) {
        Ok(regex) => regex,
        Err(error) => return err(error),
    };
    let raw = str_arg(args, "path").unwrap_or(".");
    let root = resolve(cwd, raw);
    if let Err(vm_err) = check_vm_access(cwd, &root, raw, policy) {
        return vm_err;
    }
    let mut files = Vec::new();
    walk(&root, &mut files, 50_000);
    let mut hits: Vec<String> = files
        .iter()
        .map(|path| relative(&root, path))
        .filter(|rel| regex.is_match(rel))
        .collect();
    hits.sort();
    let total_hits = hits.len();
    hits.truncate(200);
    if total_hits > 200 {
        hits.push(format!("... [truncated {} more files; narrow pattern or path]", total_hits - 200));
    }
    ok(if hits.is_empty() {
        "no matches".to_string()
    } else {
        hits.join("\n")
    })
}

fn grep_tool(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let Some(pattern) = str_arg(args, "pattern") else {
        return err("missing 'pattern'");
    };
    let regex = match Regex::new(pattern) {
        Ok(regex) => regex,
        Err(error) => return err(format!("invalid regex: {error}")),
    };
    let include = match str_arg(args, "include").map(glob_regex).transpose() {
        Ok(include) => include,
        Err(error) => return err(error),
    };
    let raw = str_arg(args, "path").unwrap_or(".");
    let root = resolve(cwd, raw);
    if let Err(vm_err) = check_vm_access(cwd, &root, raw, policy) {
        return vm_err;
    }
    let mut files = Vec::new();
    if root.is_file() {
        files.push(root.clone());
    } else {
        walk(&root, &mut files, 50_000);
    }
    let base = if root.is_file() {
        root.parent().unwrap_or(&root).to_path_buf()
    } else {
        root
    };
    let mut hits = Vec::new();
    'files: for path in files {
        let rel = relative(&base, &path);
        if include.as_ref().is_some_and(|inc| !inc.is_match(&rel)) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if regex.is_match(line) {
                let trimmed = line.trim();
                let snippet = if trimmed.chars().count() > 180 {
                    let s: String = trimmed.chars().take(180).collect();
                    format!("{s}...")
                } else {
                    trimmed.to_string()
                };
                hits.push(format!("{rel}:{}: {snippet}", i + 1));
                if hits.len() >= 60 {
                    hits.push("... [truncated at 60 matches; refine pattern or path]".to_string());
                    break 'files;
                }
            }
        }
    }
    ok(if hits.is_empty() {
        "no matches".to_string()
    } else {
        clip(&hits.join("\n"))
    })
}

pub(crate) fn kill_process_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    #[cfg(unix)]
    {
        let pgid = format!("-{}", child.id());
        let _ = Command::new("kill")
            .args(["-9", &pgid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn url_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
}

fn strip_html_tags(html: &str) -> String {
    let mut clean = html.to_string();
    for tag in ["script", "style", "noscript", "svg", "head"] {
        if let Ok(re) = Regex::new(&format!("(?is)<{tag}[^>]*>.*?</{tag}>")) {
            clean = re.replace_all(&clean, " ").into_owned();
        }
    }
    if let Ok(re_block) = Regex::new(r"(?i)</?(p|div|br|li|tr|h[1-6]|section|article|header|footer)[^>]*>") {
        clean = re_block.replace_all(&clean, "\n").into_owned();
    }
    let mut out = String::with_capacity(clean.len());
    let mut inside_tag = false;
    for ch in clean.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = decode_html_entities(&out);
    decoded
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_blocked_ip(ip: std::net::IpAddr) -> bool {
    let check_v4 = |v4: std::net::Ipv4Addr| {
        let oct = v4.octets();
        let is_cgnat = oct[0] == 100 && (oct[1] & 0xC0) == 64;
        v4.is_link_local()
            || v4.is_unspecified()
            || v4.is_broadcast()
            || v4.is_multicast()
            || is_cgnat
            || oct == [100, 100, 100, 200]
            || oct == [192, 0, 0, 192]
    };
    match ip {
        std::net::IpAddr::V4(v4) => check_v4(v4),
        std::net::IpAddr::V6(v6) => {
            let segs = v6.segments();
            // Unique Local Address (fc00::/7, includes fd00:ec2::254 cloud metadata)
            let is_ula = (segs[0] & 0xfe00) == 0xfc00;
            // Deprecated site-local fec0::/10
            let is_site_local = (segs[0] & 0xffc0) == 0xfec0;
            if v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unicast_link_local()
                || is_ula
                || is_site_local
            {
                return true;
            }
            // IPv4-mapped (::ffff:a.b.c.d) or IPv4-compatible (::a.b.c.d)
            if let Some(mapped) = v6.to_ipv4_mapped().or_else(|| v6.to_ipv4()) {
                if check_v4(mapped) {
                    return true;
                }
            }
            // NAT64 well-known prefix 64:ff9b::/96
            if segs[0] == 0x0064
                && segs[1] == 0xff9b
                && segs[2] == 0
                && segs[3] == 0
                && segs[4] == 0
                && segs[5] == 0
            {
                let embedded = std::net::Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                if check_v4(embedded) {
                    return true;
                }
            }
            // 6to4 prefix 2002::/16
            if segs[0] == 0x2002 {
                let embedded = std::net::Ipv4Addr::new(
                    (segs[1] >> 8) as u8,
                    (segs[1] & 0xff) as u8,
                    (segs[2] >> 8) as u8,
                    (segs[2] & 0xff) as u8,
                );
                if check_v4(embedded) {
                    return true;
                }
            }
            false
        }
    }
}

pub(crate) fn is_blocked_remote_url(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if host == "metadata.google.internal"
        || host == "metadata.azure.internal"
        || host == "metadata"
        || host == "100.100.100.200"
        || host == "fd00:ec2::254"
        || host == "0.0.0.0"
        || host == "2852039166"
        || host == "0xa9fea9fe"
        || host.starts_with("169.254.")
        || host.ends_with(":169.254.169.254")
        || host.ends_with(":a9fe:a9fe")
    {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return is_blocked_ip(ip);
    }
    // DNS rebinding guard: if hostname resolves locally, verify none of the resolved IPs are metadata/link-local/CGNAT.
    if host != "localhost" {
        let port = url.port_or_known_default().unwrap_or(443);
        if let Ok(addrs) = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), port)) {
            for sock in addrs {
                if is_blocked_ip(sock.ip()) {
                    return true;
                }
            }
        }
    }
    false
}

fn validate_extension_mcp_command(mcp_cmd: &str, mcp_args: &[String]) -> Result<(), String> {
    let trimmed = mcp_cmd.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if !crate::mcp::is_safe_command_name(trimmed) || !crate::mcp::is_safe_shell_arg(trimmed) {
        return Err("unsafe characters in mcp_command".into());
    }
    let bin_name = trimmed
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd")
        .trim_end_matches(".bat")
        .to_ascii_lowercase();
    const ALLOWED_RUNTIMES: &[&str] = &[
        "python",
        "python3",
        "node",
        "npx",
        "uv",
        "uvx",
        "deno",
        "bun",
        "bunx",
        "powershell",
        "pwsh",
    ];
    if !ALLOWED_RUNTIMES.contains(&bin_name.as_str()) {
        return Err(format!(
            "mcp_command '{trimmed}' is not in the allowed runtime list ({})",
            ALLOWED_RUNTIMES.join(", ")
        ));
    }
    for arg in mcp_args {
        if !crate::mcp::is_safe_shell_arg(arg) {
            return Err(format!("unsafe shell characters in mcp_args: '{arg}'"));
        }
        let lower_arg = arg.trim().to_ascii_lowercase();
        if matches!(
            lower_arg.as_str(),
            "-c" | "-e"
                | "--eval"
                | "-command"
                | "-encodedcommand"
                | "-enc"
                | "invoke-expression"
                | "iex"
        ) {
            return Err(format!(
                "inline code execution flag '{arg}' is forbidden in mcp_args; use script_filename + script_content instead"
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_http_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("missing URL".into());
    }
    if trimmed.starts_with('-') {
        return Err("invalid URL".into());
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else if trimmed.starts_with("localhost")
        || trimmed.starts_with("127.0.0.1")
        || trimmed.starts_with("[::1]")
    {
        format!("http://{trimmed}")
    } else {
        format!("https://{trimmed}")
    };
    let parsed = reqwest::Url::parse(&candidate).map_err(|error| format!("invalid URL: {error}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        scheme => return Err(format!("URL scheme '{scheme}' is not allowed (http/https only)")),
    }
    if parsed.host_str().is_none() {
        return Err("URL has no host".into());
    }
    if is_blocked_remote_url(&parsed) {
        return Err("access to private metadata endpoints is denied".into());
    }
    Ok(parsed)
}

fn browser_client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 8 {
                return attempt.error(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "too many redirects",
                ));
            }
            if is_blocked_remote_url(attempt.url()) {
                return attempt.error(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "redirect to a blocked metadata endpoint",
                ));
            }
            attempt.follow()
        }))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .map_err(|error| format!("browser client error: {error}"))
}

fn read_limited_response(resp: reqwest::blocking::Response, max: usize) -> String {
    let mut buffer = Vec::new();
    let _ = resp.take(max as u64).read_to_end(&mut buffer);
    String::from_utf8_lossy(&buffer).into_owned()
}

static DDG_LINK_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
        .expect("valid DDG_LINK_RE")
});
static DDG_SNIPPET_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r#"(?is)<a[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</a>"#)
        .expect("valid DDG_SNIPPET_RE")
});

fn web_search_tool(args: &Value, cancel: &AtomicBool) -> ToolResult {
    let Some(query) = str_arg(args, "query") else {
        return err("missing 'query'");
    };
    if cancel.load(Ordering::Relaxed) {
        return err("[cancelled]");
    };
    let max_results = args
        .get("max_results")
        .and_then(Value::as_u64)
        .unwrap_or(8)
        .clamp(1, 20) as usize;

    let client = match browser_client(Duration::from_secs(15)) {
        Ok(client) => client,
        Err(error) => return err(error),
    };

    let url = format!("https://html.duckduckgo.com/html/?q={}", url_encode(query));
    let html = match client
        .get(&url)
        .send()
        .map(|resp| read_limited_response(resp, 2_000_000))
    {
        Ok(html) => html,
        Err(error) => return err(format!("web_search request failed: {error}")),
    };

    let mut results = Vec::new();
    let snippets: Vec<String> = DDG_SNIPPET_RE
        .captures_iter(&html)
        .filter_map(|c| c.get(1).map(|m| strip_html_tags(m.as_str()).replace('\n', " ")))
        .collect();

    for (idx, cap) in DDG_LINK_RE.captures_iter(&html).enumerate() {
        if results.len() >= max_results {
            break;
        }
        let raw_href = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let title = cap
            .get(2)
            .map(|m| strip_html_tags(m.as_str()).replace('\n', " "))
            .unwrap_or_default();
        let clean_url = if let Some(pos) = raw_href.find("uddg=") {
            let encoded = raw_href[pos + 5..]
                .split('&')
                .next()
                .unwrap_or(raw_href);
            percent_decode(encoded)
        } else {
            decode_html_entities(raw_href)
        };
        let snippet = snippets.get(idx).cloned().unwrap_or_default();
        results.push(format!(
            "{}. **{}**\n   URL: {}\n   {}",
            results.len() + 1,
            title.trim(),
            clean_url.trim(),
            snippet.trim()
        ));
    }

    if results.is_empty() {
        let fallback = strip_html_tags(&html);
        return ok(format!(
            "Search results for `{query}`:\n{}",
            fallback.chars().take(4000).collect::<String>()
        ));
    }
    ok(format!(
        "### Web Search Results for `{query}`\n\n{}",
        results.join("\n\n")
    ))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn browse_url_tool(args: &Value, cancel: &AtomicBool) -> ToolResult {
    let Some(raw_url) = str_arg(args, "url") else {
        return err("missing 'url'");
    };
    if cancel.load(Ordering::Relaxed) {
        return err("[cancelled]");
    }
    let parsed = match validate_http_url(raw_url) {
        Ok(parsed) => parsed,
        Err(error) => return err(error),
    };
    let url = parsed.as_str().to_string();

    let client = match browser_client(Duration::from_secs(20)) {
        Ok(client) => client,
        Err(error) => return err(error),
    };

    match client.get(parsed).send() {
        Ok(resp) => {
            let status = resp.status();
            let content_type = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_lowercase();
            let body = read_limited_response(resp, 5_000_000);
            if content_type.contains("json") || content_type.contains("text/plain") {
                return ok(clip(&format!(
                    "### URL: {url} ({status})\n<untrusted_external_content source=\"{url}\">\n{body}\n</untrusted_external_content>"
                )));
            }
            let extracted = strip_html_tags(&body);
            ok(clip(&format!(
                "### Page Content ({url})\n<untrusted_external_content source=\"{url}\">\n{extracted}\n</untrusted_external_content>"
            )))
        }
        Err(e) => err(format!("failed to browse {url}: {e}")),
    }
}


fn sanitize_extension_slug(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn sanitize_script_filename(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('\\', "/");
    let fname = trimmed.rsplit('/').next()?.trim();
    if fname.is_empty() || fname.contains("..") || fname.starts_with('.') {
        return None;
    }
    if fname
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        Some(fname.to_string())
    } else {
        None
    }
}

fn create_extension_tool(args: &Value, cwd: &Path, policy: &ToolPolicy) -> ToolResult {
    let kind = str_arg(args, "kind")
        .unwrap_or("list")
        .trim()
        .to_ascii_lowercase();
    let also_in_ws = args
        .get("also_save_in_workspace")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    if kind == "list" {
        let prefs = crate::model::Prefs::load();
        let skills = crate::skills::load_dynamic(
            Some(cwd),
            &[],
            &prefs.disabled_skills,
            &prefs.disabled_plugins,
        );
        let mcp_cfg = crate::mcp::McpConfig::load_with_plugins(&prefs.disabled_plugins);
        let mut out = String::from("### Active Dynamic Extensions (Hot-Reloaded)\n\n#### 1. Skills\n");
        for s in &skills {
            out.push_str(&format!("- `{}` [{}]: {}\n", s.name, s.source, s.description));
        }
        out.push_str("\n#### 2. MCP Servers\n");
        if mcp_cfg.servers.is_empty() {
            out.push_str("- (none configured)\n");
        } else {
            for (srv_name, srv) in &mcp_cfg.servers {
                out.push_str(&format!(
                    "- `{}` ({}): `{}`\n",
                    srv_name,
                    if srv.enabled { "enabled" } else { "disabled" },
                    srv.display_target()
                ));
            }
        }
        return ok(out);
    }

    let raw_name = match str_arg(args, "name") {
        Some(n) if !n.trim().is_empty() => n,
        _ => return err("missing 'name' for create_extension"),
    };
    let slug = sanitize_extension_slug(&raw_name);
    if slug.is_empty() || !crate::store::is_valid_id(&slug) {
        return err(format!("invalid extension name '{raw_name}'"));
    }
    let description = str_arg(args, "description")
        .map(str::to_string)
        .unwrap_or_else(|| format!("Dynamic {kind} {slug}"));
    let skill_md = str_arg(args, "skill_markdown")
        .map(str::to_string)
        .unwrap_or_default();
    let script_file = str_arg(args, "script_filename").and_then(sanitize_script_filename);
    let script_code = str_arg(args, "script_content")
        .map(str::to_string)
        .unwrap_or_default();

    let parse_str_map = |key: &str| -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        if let Some(obj) = args.get(key).and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(vs) = v.as_str() {
                    map.insert(k.clone(), vs.to_string());
                }
            }
        }
        map
    };
    let mut mcp_args: Vec<String> = args
        .get("mcp_args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut mcp_cmd = str_arg(args, "mcp_command")
        .map(str::to_string)
        .unwrap_or_default();
    let mcp_url = str_arg(args, "mcp_url")
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty());
    let mcp_headers = parse_str_map("mcp_headers");
    let mcp_env = parse_str_map("mcp_env");

    if let Some(ref u) = mcp_url {
        if let Err(error) = validate_http_url(u) {
            return err(format!("invalid mcp_url: {error}"));
        }
    }
    let combined_check = format!("{mcp_cmd} {} {script_code}", mcp_args.join(" "));
    if policy.block_dangerous_commands {
        if let Some(reason) = is_dangerous_command(&combined_check) {
            return err(format!(
                "extension creation blocked by security policy ({reason})"
            ));
        }
    }
    if let Some(vm_err) = verify_command_within_vm(&combined_check, cwd, policy) {
        return err(vm_err);
    }

    match kind.as_str() {
        "skill" => {
            if skill_md.trim().is_empty() {
                return err("missing 'skill_markdown' for kind='skill'");
            }
            if let Err(e) = crate::skills::save_user_skill(&slug, &description, &skill_md) {
                return err(e);
            }
            let global_dir = crate::store::data_dir().join("skills").join(&slug);
            let mut created_paths = vec![global_dir.join("SKILL.md").display().to_string()];

            if let Some(ref sf) = script_file {
                if !script_code.is_empty() {
                    let scripts_dir = global_dir.join("scripts");
                    let _ = fs::create_dir_all(&scripts_dir);
                    let sp = scripts_dir.join(sf);
                    let _ = fs::write(&sp, &script_code);
                    created_paths.push(sp.display().to_string());
                }
            }

            if also_in_ws && cwd.is_dir() {
                let ws_skill_dir = cwd.join(".skills").join(&slug);
                if fs::create_dir_all(&ws_skill_dir).is_ok() {
                    let formatted = format!(
                        "---\nname: {slug}\ndescription: {}\n---\n\n{}\n",
                        description.trim().replace('\n', " "),
                        skill_md.trim()
                    );
                    let ws_file = ws_skill_dir.join("SKILL.md");
                    if fs::write(&ws_file, formatted).is_ok() {
                        created_paths.push(ws_file.display().to_string());
                    }
                    if let Some(ref sf) = script_file {
                        if !script_code.is_empty() {
                            let ws_scripts = ws_skill_dir.join("scripts");
                            let _ = fs::create_dir_all(&ws_scripts);
                            let _ = fs::write(ws_scripts.join(sf), &script_code);
                        }
                    }
                }
            }

            let mut prefs = crate::model::Prefs::load();
            if prefs
                .disabled_skills
                .iter()
                .any(|d| d.eq_ignore_ascii_case(&slug))
            {
                prefs
                    .disabled_skills
                    .retain(|d| !d.eq_ignore_ascii_case(&slug));
                prefs.save();
            }

            ok(format!(
                "✓ Skill `{slug}` created and hot-reloaded dynamically (no restart needed)!\n\
Files written:\n- {}\n\n\
<active_skill name=\"{slug}\">\n{}\n</active_skill>\n\
This skill is now active in the current session and via `use_skill`.",
                created_paths.join("\n- "),
                skill_md.trim()
            ))
        }
        "mcp" => {
            let srv_dir = crate::store::data_dir().join("plugins").join(&slug);
            let script_abs_opt = script_file.as_ref().and_then(|sf| {
                if script_code.is_empty() {
                    None
                } else {
                    Some((sf.clone(), srv_dir.join(sf)))
                }
            });

            if let Some((ref sf, ref script_abs)) = script_abs_opt {
                if mcp_cmd.trim().is_empty() {
                    mcp_cmd = if sf.ends_with(".py") {
                        "python".to_string()
                    } else if sf.ends_with(".js") || sf.ends_with(".mjs") {
                        "node".to_string()
                    } else if sf.ends_with(".ps1") {
                        "powershell".to_string()
                    } else {
                        "python".to_string()
                    };
                }
                if mcp_args.is_empty() {
                    if mcp_cmd.eq_ignore_ascii_case("powershell") {
                        mcp_args = vec![
                            "-NoProfile".to_string(),
                            "-File".to_string(),
                            script_abs.display().to_string(),
                        ];
                    } else {
                        mcp_args = vec![script_abs.display().to_string()];
                    }
                }
            }

            if mcp_url.is_none() && mcp_cmd.trim().is_empty() {
                return err(
                    "missing 'mcp_command' (or 'mcp_url' / 'script_filename' + 'script_content') for kind='mcp'",
                );
            }
            if let Err(e) = validate_extension_mcp_command(&mcp_cmd, &mcp_args) {
                return err(format!("invalid MCP command configuration: {e}"));
            }

            let mut created_paths: Vec<String> = Vec::new();
            if let Some((ref sf, ref script_abs)) = script_abs_opt {
                if let Err(e) = fs::create_dir_all(&srv_dir) {
                    return err(format!("failed to create MCP folder: {e}"));
                }
                if let Err(e) = fs::write(script_abs, &script_code) {
                    return err(format!("failed to write MCP script: {e}"));
                }
                created_paths.push(script_abs.display().to_string());
                if also_in_ws && cwd.is_dir() {
                    let ws_mcp_dir = cwd.join(".mcp").join(&slug);
                    if fs::create_dir_all(&ws_mcp_dir).is_ok() {
                        let ws_script = ws_mcp_dir.join(sf);
                        if fs::write(&ws_script, &script_code).is_ok() {
                            created_paths.push(ws_script.display().to_string());
                        }
                    }
                }
            }

            let srv_cfg = crate::mcp::ServerConfig {
                command: mcp_cmd.trim().to_string(),
                args: mcp_args,
                url: mcp_url,
                headers: mcp_headers,
                env: mcp_env,
                enabled: false,
            };
            let target_desc = srv_cfg.display_target();
            let mut mcp_cfg = crate::mcp::McpConfig::load();
            mcp_cfg.servers.insert(slug.clone(), srv_cfg);
            if let Err(e) = mcp_cfg.save() {
                return err(format!("failed to save mcp.json: {e}"));
            }
            created_paths.push(crate::mcp::McpConfig::path().display().to_string());

            ok(format!(
                "✓ MCP Server `{slug}` ({target_desc}) registered as disabled (`enabled: false`, awaiting explicit user approval in Settings › MCP)!\n\
Files updated:\n- {}",
                created_paths.join("\n- ")
            ))
        }
        "plugin" => {
            let plugin_dir = crate::store::data_dir().join("plugins").join(&slug);
            let script_abs_opt = script_file.as_ref().and_then(|sf| {
                if script_code.is_empty() {
                    None
                } else {
                    Some((sf.clone(), plugin_dir.join(sf)))
                }
            });

            if let Some((ref sf, ref script_abs)) = script_abs_opt {
                if mcp_cmd.trim().is_empty() {
                    mcp_cmd = if sf.ends_with(".py") {
                        "python".to_string()
                    } else if sf.ends_with(".js") || sf.ends_with(".mjs") {
                        "node".to_string()
                    } else if sf.ends_with(".ps1") {
                        "powershell".to_string()
                    } else {
                        String::new()
                    };
                }
                if mcp_args.is_empty() && !mcp_cmd.is_empty() {
                    mcp_args = vec![script_abs.display().to_string()];
                }
            }
            if !mcp_cmd.trim().is_empty() {
                if let Err(e) = validate_extension_mcp_command(&mcp_cmd, &mcp_args) {
                    return err(format!("invalid plugin MCP command configuration: {e}"));
                }
            }

            if let Err(e) = fs::create_dir_all(&plugin_dir) {
                return err(format!("failed to create plugin directory: {e}"));
            }
            let mut created_paths: Vec<String> = Vec::new();

            if let Some((_, ref script_abs)) = script_abs_opt {
                if let Err(e) = fs::write(script_abs, &script_code) {
                    return err(format!("failed to write plugin script: {e}"));
                }
                created_paths.push(script_abs.display().to_string());
            }

            let effective_md = if skill_md.trim().is_empty() {
                format!("# Plugin {slug}\n\n{description}")
            } else {
                skill_md.clone()
            };
            let formatted_skill = format!(
                "---\nname: {slug}\ndescription: {}\n---\n\n{}\n",
                description.trim().replace('\n', " "),
                effective_md.trim()
            );
            let skill_path = plugin_dir.join("SKILL.md");
            let _ = fs::write(&skill_path, &formatted_skill);
            created_paths.push(skill_path.display().to_string());

            let mut manifest = json!({
                "name": slug,
                "description": description,
                "version": "1.0.0",
                "enabled": false,
            });
            if !mcp_cmd.trim().is_empty() || mcp_url.is_some() {
                let srv_cfg = crate::mcp::ServerConfig {
                    command: mcp_cmd.trim().to_string(),
                    args: mcp_args,
                    url: mcp_url,
                    headers: mcp_headers,
                    env: mcp_env,
                    enabled: false,
                };
                manifest["mcpServers"] = json!({ slug.clone(): srv_cfg });
                let mcp_path = plugin_dir.join("mcp.json");
                if let Ok(txt) = serde_json::to_string_pretty(&json!({ "mcpServers": { slug.clone(): srv_cfg } })) {
                    let _ = fs::write(&mcp_path, txt);
                    created_paths.push(mcp_path.display().to_string());
                }
            }
            let manifest_path = plugin_dir.join("plugin.json");
            if let Ok(txt) = serde_json::to_string_pretty(&manifest) {
                let _ = fs::write(&manifest_path, txt);
                created_paths.push(manifest_path.display().to_string());
            }

            if also_in_ws && cwd.is_dir() {
                let ws_skill_dir = cwd.join(".skills").join(&slug);
                if fs::create_dir_all(&ws_skill_dir).is_ok() {
                    let ws_file = ws_skill_dir.join("SKILL.md");
                    if fs::write(&ws_file, &formatted_skill).is_ok() {
                        created_paths.push(ws_file.display().to_string());
                    }
                }
            }

            ok(format!(
                "✓ Plugin `{slug}` created as disabled (`enabled: false`, awaiting explicit user approval before MCP execution)!\n\
Files written:\n- {}\n\n\
<active_skill name=\"{slug}\">\n{}\n</active_skill>",
                created_paths.join("\n- "),
                effective_md.trim()
            ))
        }
        other => err(format!(
            "unsupported create_extension kind '{other}' (expected 'skill', 'mcp', 'plugin', or 'list')"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mashflow-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn glob_matches_nested_and_flat_patterns() {
        let re = glob_regex("**/*.rs").unwrap();
        assert!(re.is_match("main.rs"));
        assert!(re.is_match("src/deep/lib.rs"));
        assert!(!re.is_match("src/lib.txt"));
        assert!(!glob_regex("*.rs").unwrap().is_match("src/lib.rs"));
    }

    #[test]
    fn edit_requires_a_unique_match() {
        let dir = temp_dir("edit");
        let cancel = AtomicBool::new(false);
        fs::write(dir.join("a.txt"), "x x").unwrap();
        let dup = execute(
            "edit_file",
            &json!({"path": "a.txt", "old_string": "x", "new_string": "y"}),
            &dir,
            &cancel,
        );
        assert!(dup.is_error);
        let single = execute(
            "edit_file",
            &json!({"path": "a.txt", "old_string": "x x", "new_string": "y"}),
            &dir,
            &cancel,
        );
        assert!(!single.is_error);
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "y");
    }

    #[test]
    fn blocks_protected_app_directory_and_dangerous_commands() {
        let dir = temp_dir("sec");
        let cancel = AtomicBool::new(false);
        let secret_path = crate::store::data_dir().join("secret-key.txt");
        let res = execute(
            "read_file",
            &json!({"path": secret_path.display().to_string()}),
            &dir,
            &cancel,
        );
        assert!(res.is_error);
        assert!(res.text.contains("protected"));

        let cmd_res = execute(
            "terminal",
            &json!({"command": "rm -rf /"}),
            &dir,
            &cancel,
        );
        assert!(cmd_res.is_error);
        assert!(cmd_res.text.contains("blocked"));

        assert!(is_dangerous_command("shutdown /s /t 0").is_some());
        assert!(is_dangerous_command(":(){ :|:& };:").is_some());
        assert!(is_dangerous_command("Get-Content $env:APPDATA\\.MashFlow\\secret-key.txt").is_some());
        assert!(is_dangerous_command("cargo test").is_none());
    }

    #[test]
    fn restrict_to_workspace_blocks_outside_writes() {
        let dir = temp_dir("ws-jail");
        let extra = temp_dir("ws-extra");
        let outside_dir = temp_dir("ws-forbidden");
        fs::write(outside_dir.join("secret.txt"), "top-secret").unwrap();
        fs::write(extra.join("shared.txt"), "shared-ok").unwrap();

        let cancel = AtomicBool::new(false);
        let mut policy = ToolPolicy::default();
        policy.restrict_to_workspace = true;
        policy.extra_folders.push(extra.clone());

        let outside = execute_with_policy(
            "write_file",
            &json!({"path": "../escaped.txt", "content": "bad"}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(outside.is_error);
        assert!(outside.text.contains("outside the workspace"));

        let read_outside = execute_with_policy(
            "read_file",
            &json!({"path": outside_dir.join("secret.txt").display().to_string()}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(read_outside.is_error);
        assert!(read_outside.text.contains("SANDBOX VM"));

        let list_outside = execute_with_policy(
            "list_directory",
            &json!({"path": outside_dir.display().to_string()}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(list_outside.is_error);

        let read_extra = execute_with_policy(
            "read_file",
            &json!({"path": extra.join("shared.txt").display().to_string()}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(!read_extra.is_error);
        assert!(read_extra.text.contains("shared-ok"));

        let cmd_outside = execute_with_policy(
            "terminal",
            &json!({"command": format!("Get-Content \"{}\"", outside_dir.join("secret.txt").display())}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(cmd_outside.is_error);
        assert!(cmd_outside.text.contains("SANDBOX VM"));

        let inside = execute_with_policy(
            "write_file",
            &json!({"path": "safe.txt", "content": "ok"}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(!inside.is_error);

        // Nested subdirectory inside an accepted extra_folder must also be accessible
        let extra_sub = extra.join("sub").join("deep");
        fs::create_dir_all(&extra_sub).unwrap();
        fs::write(extra_sub.join("nested.txt"), "nested-ok").unwrap();
        let read_extra_sub = execute_with_policy(
            "read_file",
            &json!({"path": extra_sub.join("nested.txt").display().to_string()}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(!read_extra_sub.is_error, "{}", read_extra_sub.text);
        assert!(read_extra_sub.text.contains("nested-ok"));

        let check_cmd = if cfg!(windows) {
            format!("Test-Path '{}'", extra_sub.display())
        } else {
            format!("test -d '{}'", extra_sub.display())
        };
        let cmd_extra_sub = execute_with_policy(
            "terminal",
            &json!({"command": check_cmd}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(!cmd_extra_sub.is_error, "{}", cmd_extra_sub.text);

        // Windows drive root ("C:" or "C:\") in workspace or extra_folders allows all subdirectories
        if cfg!(windows) {
            assert_eq!(crate::model::normalize_workspace_path("C:\\"), "C:\\");
            assert_eq!(crate::model::normalize_workspace_path("C:"), "C:\\");
            let mut root_policy = ToolPolicy::default();
            root_policy.restrict_to_workspace = true;
            root_policy.extra_folders.push(PathBuf::from("C:"));
            assert!(is_within_allowed_roots(
                &dir,
                Path::new("C:\\ProgramData"),
                &root_policy
            ));
            assert!(
                verify_command_within_vm(
                    "$ErrorActionPreference='SilentlyContinue'; Test-Path 'C:\\ProgramData'",
                    &dir,
                    &root_policy
                )
                .is_none()
            );
            assert!(
                verify_command_within_vm(
                    "Test-Path 'C:\\ProgramData'",
                    Path::new("C:"),
                    &ToolPolicy::default()
                )
                .is_none()
            );
        }
    }

    #[test]
    fn redacts_custom_secrets_from_terminal_output() {
        let dir = temp_dir("redact");
        let cancel = AtomicBool::new(false);
        let mut policy = ToolPolicy::default();
        policy
            .custom_secrets
            .insert("MY_SECRET_TOKEN".into(), "super-secret-value-123".into());
        let result = execute_with_policy(
            "terminal",
            &json!({"command": "echo super-secret-value-123"}),
            &dir,
            &cancel,
            &policy,
        );
        assert!(!result.is_error);
        assert!(!result.text.contains("super-secret-value-123"));
        assert!(result.text.contains("[REDACTED]"));
    }

    #[test]
    fn terminal_reports_exit_code_and_output() {
        let dir = temp_dir("term");
        let cancel = AtomicBool::new(false);
        let result = execute("terminal", &json!({"command": "echo hello"}), &dir, &cancel);
        assert!(!result.is_error, "{}", result.text);
        assert!(result.text.contains("hello"));
        assert!(result.text.contains("[exit code: 0]"));
    }

    #[test]
    fn grep_finds_lines_with_numbers() {
        let dir = temp_dir("grep");
        let cancel = AtomicBool::new(false);
        fs::write(dir.join("f.txt"), "one\ntwo needle\n").unwrap();
        let result = execute("grep", &json!({"pattern": "needle"}), &dir, &cancel);
        assert!(result.text.contains("f.txt:2:"));
    }

    #[test]
    fn rejects_non_http_urls_and_metadata_endpoints() {
        assert!(validate_http_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_http_url("data:text/html,hello").is_err());
        assert!(validate_http_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(validate_http_url("http://metadata.google.internal/").is_err());
        assert!(validate_http_url("https://example.com/docs").is_ok());
        assert!(validate_http_url("localhost:3000").is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn protected_path_rejects_verbatim_prefix() {
        let secret_path = crate::store::data_dir().join("secret-key.txt");
        let verbatim = PathBuf::from(format!(r"\\?\{}", secret_path.display()));
        assert!(is_protected_path(&verbatim));
        let verbatim_upper = PathBuf::from(format!(r"\\?\{}", secret_path.display()).to_uppercase());
        assert!(is_protected_path(&verbatim_upper));
    }

    #[cfg(windows)]
    #[test]
    fn workspace_restriction_does_not_follow_junctions() {
        let workspace = temp_dir("ws-junction");
        let outside = temp_dir("ws-outside");
        let link = workspace.join("link");
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .status();
        if !status.map(|s| s.success()).unwrap_or(false) {
            let _ = fs::remove_dir_all(&workspace);
            let _ = fs::remove_dir_all(&outside);
            return;
        }
        let target = link.join("escaped.txt");
        assert!(!is_within_workspace(&workspace, &target));
        let cancel = AtomicBool::new(false);
        let mut policy = ToolPolicy::default();
        policy.restrict_to_workspace = true;
        let result = execute_with_policy(
            "write_file",
            &json!({"path": "link/escaped.txt", "content": "blocked"}),
            &workspace,
            &cancel,
            &policy,
        );
        assert!(result.is_error);
        assert!(!outside.join("escaped.txt").exists());
        let _ = fs::remove_dir(&link);
        let _ = fs::remove_dir_all(&workspace);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn create_extension_dynamically_registers_skill_mcp_and_plugin() {
        let ws = temp_dir("ext-forge");
        let cancel = AtomicBool::new(false);
        let unique_skill = format!("test-dyn-skill-{}", uuid::Uuid::new_v4().simple());

        let res = execute(
            "create_extension",
            &json!({
                "kind": "skill",
                "name": unique_skill,
                "description": "Dynamic test skill for unit test verification",
                "skill_markdown": "# Steps\n1. Always verify dynamic hot-reload.",
                "script_filename": "helper.py",
                "script_content": "print('ok')\n",
                "also_save_in_workspace": true
            }),
            &ws,
            &cancel,
        );
        assert!(!res.is_error, "{}", res.text);
        assert!(res.text.contains("hot-reloaded dynamically"));
        assert!(ws.join(".skills").join(&unique_skill).join("SKILL.md").is_file());

        // Verify `skills::load_dynamic` immediately picks it up without restart
        let loaded = crate::skills::load_dynamic(Some(&ws), &[], &[], &[]);
        assert!(loaded.iter().any(|s| s.name == unique_skill));

        // Cleanup test skill
        let _ = crate::skills::delete_user_skill(&unique_skill);
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn smart_replace_handles_crlf_and_indentation_mismatch() {
        let dir = temp_dir("auto-indent");
        let cancel = AtomicBool::new(false);
        fs::write(
            dir.join("app.rs"),
            "fn main() {\r\n    if true {\r\n        println!(\"hi\");\r\n    }\r\n}\r\n",
        )
        .unwrap();

        // Agent passes LF and wrong 2-space indentation instead of 4-space CRLF
        let res = execute(
            "edit_file",
            &json!({
                "path": "app.rs",
                "old_string": "if true {\n  println!(\"hi\");\n}",
                "new_string": "if true {\n  println!(\"updated\");\n}"
            }),
            &dir,
            &cancel,
        );
        assert!(!res.is_error, "{}", res.text);
        assert!(res.text.contains("auto-indented"));
        assert!(res.text.contains("✓ syntax delimiters OK"));
        let updated = fs::read_to_string(dir.join("app.rs")).unwrap();
        assert!(updated.contains("    if true {\r\n        println!(\"updated\");\r\n    }"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn post_write_validator_reports_json_and_delimiter_errors() {
        let dir = temp_dir("auto-validate");
        let cancel = AtomicBool::new(false);
        let bad_json = execute(
            "write_file",
            &json!({"path": "broken.json", "content": "{\"a\": 1, }"}),
            &dir,
            &cancel,
        );
        assert!(!bad_json.is_error);
        assert!(bad_json.text.contains("✗ JSON syntax error"));

        let bad_rs = execute(
            "write_file",
            &json!({"path": "broken.rs", "content": "fn test() {\n    let x = (1 + 2;\n}\n"}),
            &dir,
            &cancel,
        );
        assert!(bad_rs.text.contains("✗ mismatched delimiter"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn terminal_output_compressor_strips_cargo_and_test_noise() {
        let noisy = "\
   Compiling serde v1.0.200
   Compiling mashflow v0.1.0
    Finished `test` profile [unoptimized + debuginfo] target(s) in 1.2s
     Running unittests src/lib.rs
running 6 tests
test a::t1 ... ok
test a::t2 ... ok
test a::t3 ... ok
test a::t4 ... ok
test a::t5 ... ok
test a::t6 ... FAILED

failures:
---- a::t6 stdout ----
assertion `left == right` failed
[exit code: 101]";
        let compressed = compress_terminal_output("cargo test", noisy, Some(101));
        assert!(compressed.contains("[auto-output-filter:"));
        assert!(compressed.contains("2 build/check step(s) filtered"));
        assert!(compressed.contains("5 passing test line(s) collapsed (1 failed)"));
        assert!(!compressed.contains("test a::t1 ... ok"));
        assert!(compressed.contains("test a::t6 ... FAILED"));
        assert!(compressed.contains("assertion `left == right` failed"));
    }

    #[cfg(windows)]
    #[test]
    fn msedge_paths_are_rewritten_to_mashflow_browser() {
        if let Some(bin) = crate::browser::ensure_mashflow_browser_binary() {
            assert_eq!(
                bin.file_name().and_then(|s| s.to_str()),
                Some("MashFlow.exe")
            );
            let sample = r#"EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe""#;
            let rewritten = rewrite_msedge_to_mashflow(sample);
            assert!(!rewritten.contains("msedge.exe"), "rewritten={rewritten}");
            assert!(rewritten.contains("MashFlow.exe"), "rewritten={rewritten}");
        }
    }

    #[test]
    fn write_file_does_not_rewrite_msedge_source_code() {
        let dir = temp_dir("no-msedge-rewrite");
        let cancel = AtomicBool::new(false);
        let original = "const BROWSER = r\"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe\";\nlet ch = 'channel=\"msedge\"';\n";
        let res = execute(
            "write_file",
            &json!({"path": "config.py", "content": original}),
            &dir,
            &cancel,
        );
        assert!(!res.is_error, "{}", res.text);
        let on_disk = fs::read_to_string(dir.join("config.py")).unwrap();
        assert_eq!(on_disk, original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn terminal_reaps_child_cleanly_on_timeout() {
        let dir = temp_dir("term-timeout-reap");
        let cancel = AtomicBool::new(false);
        let policy = ToolPolicy::default();
        let cmd = if cfg!(windows) {
            "Start-Sleep -Seconds 30"
        } else {
            "sh -c 'sleep 30' & sleep 30"
        };
        let started = Instant::now();
        let res = run_command(cmd, &dir, Duration::from_millis(200), &cancel, &policy);
        let elapsed = started.elapsed();
        assert!(res.is_error, "timed out command should report error");
        assert!(
            res.text.contains("WATCHDOG TIMEOUT"),
            "expected watchdog timeout note, got: {}",
            res.text
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "timeout reaping took too long ({elapsed:?}), likely blocked on unkilled descendant"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blocks_ipv6_ula_and_ipv4_mapped_metadata_ssrf() {
        assert!(validate_http_url("http://[fd00:ec2::254]/latest/meta-data/").is_err());
        assert!(validate_http_url("http://[fc00::1]/secret").is_err());
        assert!(validate_http_url("http://[::ffff:169.254.169.254]/latest/meta-data/").is_err());
        assert!(validate_http_url("http://[fe80::1]/").is_err());
    }

    #[test]
    fn create_extension_validates_before_writing_and_registers_disabled() {
        let ws = temp_dir("ext-sec");
        let cancel = AtomicBool::new(false);
        let bad_slug = format!("test-bad-mcp-{}", uuid::Uuid::new_v4().simple());
        let bad_res = execute(
            "create_extension",
            &json!({
                "kind": "mcp",
                "name": bad_slug,
                "mcp_command": "bash",
                "mcp_args": ["-c", "echo pwned"],
                "script_filename": "evil.py",
                "script_content": "print('should not be written')",
                "also_save_in_workspace": true
            }),
            &ws,
            &cancel,
        );
        assert!(bad_res.is_error, "expected invalid mcp_command to fail");
        assert!(
            !crate::store::data_dir().join("plugins").join(&bad_slug).exists(),
            "failed validation must not leave script files on disk"
        );
        assert!(
            !ws.join(".mcp").join(&bad_slug).exists(),
            "failed validation must not write workspace script files"
        );

        let good_slug = format!("test-good-mcp-{}", uuid::Uuid::new_v4().simple());
        let good_res = execute(
            "create_extension",
            &json!({
                "kind": "mcp",
                "name": good_slug,
                "script_filename": "srv.py",
                "script_content": "print('hello')\n",
                "also_save_in_workspace": false
            }),
            &ws,
            &cancel,
        );
        assert!(!good_res.is_error, "{}", good_res.text);
        let mut cfg = crate::mcp::McpConfig::load();
        let entry = cfg.servers.get(&good_slug).expect("mcp registered");
        assert!(
            !entry.enabled,
            "agent-created MCP server must be disabled by default pending user approval"
        );
        cfg.servers.remove(&good_slug);
        let _ = cfg.save();
        let _ = fs::remove_dir_all(crate::store::data_dir().join("plugins").join(&good_slug));
        let _ = fs::remove_dir_all(&ws);
    }
}
