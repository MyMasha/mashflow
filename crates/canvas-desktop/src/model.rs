//! Data model, demo fixtures, config persistence and small formatters.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub fn normalize_workspace_path(raw: &str) -> String {
    let raw_trimmed = raw.trim();
    if raw_trimmed.is_empty() {
        return String::new();
    }
    let trimmed = raw_trimmed.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return if cfg!(windows) {
            "\\".to_string()
        } else {
            "/".to_string()
        };
    }
    if trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        let drive = (trimmed.as_bytes()[0] as char).to_ascii_uppercase();
        return if cfg!(windows) {
            format!("{drive}:\\")
        } else {
            format!("{drive}:/")
        };
    }
    let normalized = if cfg!(windows) {
        trimmed.replace('/', "\\")
    } else {
        trimmed.to_string()
    };
    let lower = normalized.to_ascii_lowercase().replace('/', "\\");
    for marker in ["\\documents\\mashflow-projects\\", "\\documents\\mashflow-projects"] {
        if let Some(idx) = lower.find(marker) {
            let suffix = normalized[idx + marker.len()..].trim_matches(['/', '\\']);
            let target = if suffix.is_empty() {
                crate::store::data_dir().join("projects")
            } else {
                crate::store::data_dir().join("projects").join(suffix)
            };
            let target_str = target.to_string_lossy().into_owned();
            return if cfg!(windows) {
                target_str.replace('/', "\\")
            } else {
                target_str
            };
        }
    }
    normalized
}

pub fn is_internal_sandbox_workspace(path: &str) -> bool {
    let lower = path.to_ascii_lowercase().replace('/', "\\");
    lower.contains("\\.mashflow\\workspaces\\")
        || lower.ends_with("\\.mashflow\\workspaces")
        || lower.contains("\\.mashney\\workspaces\\")
        || lower.ends_with("\\.mashney\\workspaces")
}

pub fn workspace_label(path: &str) -> String {
    let norm = normalize_workspace_path(path);
    if norm.len() == 3 && norm.as_bytes()[0].is_ascii_alphabetic() && norm.as_bytes()[1] == b':' {
        let drive = (norm.as_bytes()[0] as char).to_ascii_uppercase();
        return format!("Disque ({drive}:)");
    }
    norm.split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .next_back()
        .unwrap_or(&norm)
        .to_string()
}

/// Cleans raw Markdown prefixes/wrappers (`# `, `**`, `__`, `` ` ``, `> `) from conversation titles
/// so sidebar cards and headers never show raw Markdown syntax like `"**Objectif**"` or `"# Objectif"`.
pub fn clean_display_title(raw: &str) -> String {
    let mut s = raw.trim();
    loop {
        let prev = s;
        s = s.trim_start_matches('#').trim_start();
        if let Some(rest) = s.strip_prefix("> ") {
            s = rest.trim_start();
        }
        if let Some(rest) = s.strip_prefix("- ") {
            s = rest.trim_start();
        }
        for marker in ["***", "**", "__", "*", "_", "`"] {
            if let Some(rest) = s.strip_prefix(marker) {
                s = rest.trim_start();
            }
            if let Some(rest) = s.strip_suffix(marker) {
                s = rest.trim_end();
            }
        }
        if s == prev {
            break;
        }
    }
    if s.is_empty() {
        raw.trim().to_string()
    } else {
        s.to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub selected_repository: Option<String>,
    pub selected_branch: Option<String>,
    pub git_provider: Option<String>,
    pub workspace_working_dir: Option<String>,
    pub selected_workspace: Option<String>,
    pub execution_status: Option<String>,
    pub sandbox_status: Option<String>,
    pub updated_at: String,
    pub created_at: String,
    pub tags: BTreeMap<String, String>,
    pub llm_model: Option<String>,
    pub agent_kind: Option<String>,
    pub acp_server: Option<String>,
    pub parent_id: Option<String>,
}

impl Conversation {
    pub fn is_archived_status(&self) -> bool {
        matches!(self.sandbox_status.as_deref(), Some("MISSING" | "ERROR"))
    }
    pub fn status_dot(&self) -> DotStatus {
        match self.execution_status.as_deref() {
            Some("running") | Some("waiting_for_confirmation") => DotStatus::Working,
            Some("paused") => DotStatus::Paused,
            Some("error") | Some("stuck") => DotStatus::Error,
            Some("finished") => DotStatus::Finished,
            Some("idle") => DotStatus::Idle,
            _ => DotStatus::Idle,
        }
    }
    pub fn normalized_workspace(&self) -> Option<String> {
        let raw = self
            .selected_workspace
            .as_deref()
            .or(self.workspace_working_dir.as_deref())
            .unwrap_or("");
        let norm = normalize_workspace_path(raw);
        if norm.is_empty() || is_internal_sandbox_workspace(&norm) {
            None
        } else {
            Some(norm)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotStatus {
    Working,
    Idle,
    Paused,
    Error,
    Finished,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_path: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentProfile {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub model: String,
    pub system_prompt: String,
    pub max_iterations: usize,
    pub disabled_tools: Vec<String>,
}

fn default_true() -> bool {
    true
}
fn default_max_iterations() -> usize {
    0
}
fn default_keep_tail() -> usize {
    6
}
fn default_max_tool_chars() -> usize {
    600
}
fn default_max_events() -> usize {
    36
}
fn default_router_provider() -> String {
    "gemini".into()
}
fn default_router_model() -> String {
    "gemini-2.5-flash".into()
}
fn default_router_preference() -> String {
    "balance".into()
}
fn default_router_deep_provider() -> String {
    "anthropic".into()
}
fn default_router_deep_model() -> String {
    "claude-opus-5-5".into()
}
fn default_router_threshold() -> usize {
    180
}
fn default_git_name() -> String {
    "openhands".into()
}
fn default_git_email() -> String {
    "openhands@all-hands.dev".into()
}
fn default_language() -> String {
    "auto".into()
}
fn default_agent_mode() -> String {
    "code".into()
}
fn default_reasoning_effort() -> String {
    "auto".into()
}
fn default_sidebar_max_days() -> u32 {
    5
}
fn default_sidebar_max_projects() -> usize {
    12
}
fn default_live_voice_model() -> String {
    "gradium/phonon-40m-multilingual".into()
}
fn default_live_stt_model() -> String {
    "kyutai/stt-1b-en_fr".into()
}
fn default_live_reasoning_model() -> String {
    "LiquidAI/LFM3-1.7B".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub collapsed: bool,
    #[serde(default = "default_true")]
    pub grouped: bool,
    #[serde(default)]
    pub project_sidebar_v2: bool,
    pub show_archived: bool,
    pub pinned: Vec<String>,
    #[serde(default)]
    pub pinned_projects: Vec<String>,
    pub archived: Vec<String>,
    #[serde(default)]
    pub workspace_paths: Vec<String>,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
    #[serde(default)]
    pub disabled_skills: Vec<String>,
    #[serde(default)]
    pub disabled_plugins: Vec<String>,
    #[serde(default)]
    pub send_mode: String,
    #[serde(default = "default_agent_mode")]
    pub agent_mode: String,
    #[serde(default = "default_reasoning_effort")]
    pub reasoning_effort: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_true")]
    pub show_onboarding: bool,
    #[serde(default)]
    pub onboarding_dismissed: bool,
    #[serde(default = "default_true")]
    pub sound_notifications: bool,
    #[serde(default = "default_true")]
    pub auto_title: bool,
    #[serde(default = "default_git_name")]
    pub git_user_name: String,
    #[serde(default = "default_git_email")]
    pub git_user_email: String,
    #[serde(default)]
    pub agent_profiles: Vec<AgentProfile>,
    #[serde(default)]
    pub active_profile_id: String,
    #[serde(default = "default_max_iterations")]
    pub max_iterations: usize,
    #[serde(default)]
    pub router_enabled: bool,
    #[serde(default = "default_router_preference")]
    pub router_preference: String,
    #[serde(default = "default_true")]
    pub router_auto_skills: bool,
    #[serde(default)]
    pub router_classifier_provider: String,
    #[serde(default)]
    pub router_classifier_model: String,
    #[serde(default = "default_router_provider")]
    pub router_fast_provider: String,
    #[serde(default = "default_router_model")]
    pub router_fast_model: String,
    #[serde(default)]
    pub router_balanced_provider: String,
    #[serde(default)]
    pub router_balanced_model: String,
    #[serde(default = "default_router_deep_provider")]
    pub router_deep_provider: String,
    #[serde(default = "default_router_deep_model")]
    pub router_deep_model: String,
    #[serde(default)]
    pub router_vision_provider: String,
    #[serde(default)]
    pub router_vision_model: String,
    #[serde(default = "default_router_threshold")]
    pub router_threshold_chars: usize,
    #[serde(default = "default_true")]
    pub condenser_enabled: bool,
    #[serde(default = "default_true")]
    pub condenser_use_llm: bool,
    #[serde(default = "default_keep_tail")]
    pub condenser_keep_tail: usize,
    #[serde(default = "default_max_tool_chars")]
    pub condenser_max_tool_chars: usize,
    #[serde(default = "default_max_events")]
    pub condenser_max_events: usize,
    #[serde(default = "default_true")]
    pub adaptive_prompt_enabled: bool,
    #[serde(default)]
    pub custom_system_prompt: String,
    #[serde(default)]
    pub global_instructions: String,
    #[serde(default = "default_true")]
    pub block_dangerous_commands: bool,
    #[serde(default = "default_true")]
    pub restrict_to_workspace: bool,
    #[serde(default)]
    pub sandbox_vm_v1: bool,
    #[serde(default)]
    pub critic_enabled: bool,
    #[serde(default = "default_true")]
    pub iterative_refinement: bool,
    #[serde(default = "default_true")]
    pub auto_resume_interrupted: bool,
    #[serde(default)]
    pub crash_recovery_prompt: String,
    #[serde(default)]
    pub custom_secrets: BTreeMap<String, String>,
    /// Explicit user choice for the right side panel (Browser/Tools). Defaults to `false`:
    /// the panel must never open on its own, only when the user opens it or when the AI
    /// actually uses the browser.
    #[serde(default)]
    pub right_panel_open: bool,
    /// Maximum age in days for conversations shown in the left sidebar (`0` = unlimited).
    #[serde(default = "default_sidebar_max_days")]
    pub sidebar_max_days: u32,
    /// Maximum number of unpinned projects shown inline in the left sidebar (`0` = all).
    #[serde(default = "default_sidebar_max_projects")]
    pub sidebar_max_projects: usize,
    /// Whether the 3D SDF Flowy mascot overlay in the bottom-right corner is enabled (default `true`).
    /// Can be disabled in Settings -> Appearance to avoid anti-cheat kicks in games.
    #[serde(default = "default_true")]
    pub flowy_enabled: bool,
    /// Selected TTS voice model in Live AI Mode (`gradium/phonon-40m-multilingual`, etc.).
    #[serde(default = "default_live_voice_model")]
    pub live_voice_model: String,
    /// Selected STT transcription model in Live AI Mode (`kyutai/stt-1b-en_fr`, `Qwen/Qwen3-ASR-1.7B`, etc.).
    #[serde(default = "default_live_stt_model")]
    pub live_stt_model: String,
    /// Selected Reasoning model in Live AI Mode (`LiquidAI/LFM3-1.7B`, `deepseek-chat`, `deepseek-reasoner`, `active`).
    #[serde(default = "default_live_reasoning_model")]
    pub live_reasoning_model: String,
    /// Whether Live AI Mode automatically loops (`Listening` -> `Transcribing` -> `Reasoning` -> `Speaking` -> `Listening`).
    #[serde(default = "default_true")]
    pub live_continuous_loop: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            collapsed: false,
            grouped: true,
            project_sidebar_v2: true,
            show_archived: false,
            pinned: Vec::new(),
            pinned_projects: Vec::new(),
            archived: Vec::new(),
            workspace_paths: Vec::new(),
            disabled_tools: Vec::new(),
            disabled_skills: Vec::new(),
            disabled_plugins: Vec::new(),
            send_mode: "queue".into(),
            agent_mode: default_agent_mode(),
            reasoning_effort: default_reasoning_effort(),
            language: default_language(),
            show_onboarding: true,
            onboarding_dismissed: false,
            sound_notifications: true,
            auto_title: true,
            git_user_name: default_git_name(),
            git_user_email: default_git_email(),
            agent_profiles: Vec::new(),
            active_profile_id: String::new(),
            max_iterations: default_max_iterations(),
            router_enabled: false,
            router_preference: default_router_preference(),
            router_auto_skills: true,
            router_classifier_provider: String::new(),
            router_classifier_model: String::new(),
            router_fast_provider: default_router_provider(),
            router_fast_model: default_router_model(),
            router_balanced_provider: String::new(),
            router_balanced_model: String::new(),
            router_deep_provider: default_router_deep_provider(),
            router_deep_model: default_router_deep_model(),
            router_vision_provider: String::new(),
            router_vision_model: String::new(),
            router_threshold_chars: default_router_threshold(),
            condenser_enabled: true,
            condenser_use_llm: false,
            condenser_keep_tail: default_keep_tail(),
            condenser_max_tool_chars: default_max_tool_chars(),
            condenser_max_events: default_max_events(),
            adaptive_prompt_enabled: true,
            custom_system_prompt: String::new(),
            global_instructions: String::new(),
            block_dangerous_commands: true,
            restrict_to_workspace: true,
            sandbox_vm_v1: true,
            critic_enabled: false,
            iterative_refinement: true,
            auto_resume_interrupted: true,
            crash_recovery_prompt: String::new(),
            custom_secrets: BTreeMap::new(),
            right_panel_open: false,
            sidebar_max_days: default_sidebar_max_days(),
            sidebar_max_projects: default_sidebar_max_projects(),
            flowy_enabled: true,
            live_voice_model: default_live_voice_model(),
            live_stt_model: default_live_stt_model(),
            live_reasoning_model: default_live_reasoning_model(),
            live_continuous_loop: true,
        }
    }
}

impl Prefs {
    pub fn load() -> Self {
        let candidates = [prefs_path(), legacy_prefs_path()];
        let Some(text) = candidates
            .into_iter()
            .flatten()
            .find_map(|path| std::fs::read_to_string(path).ok())
        else {
            let default = Self::default();
            default.save();
            return default;
        };
        let mut prefs: Self = serde_json::from_str(&text).unwrap_or_default();
        let mut dirty = false;
        if !prefs.project_sidebar_v2 {
            prefs.grouped = true;
            prefs.project_sidebar_v2 = true;
            dirty = true;
        }
        if !prefs.sandbox_vm_v1 {
            prefs.restrict_to_workspace = true;
            prefs.sandbox_vm_v1 = true;
            dirty = true;
        }
        if prefs.condenser_keep_tail == 0 || prefs.condenser_keep_tail == 24 {
            prefs.condenser_keep_tail = default_keep_tail();
            dirty = true;
        }
        if prefs.condenser_max_tool_chars == 0 || prefs.condenser_max_tool_chars == 2_000 {
            prefs.condenser_max_tool_chars = default_max_tool_chars();
            dirty = true;
        }
        if prefs.condenser_max_events == 0 || prefs.condenser_max_events == 120 {
            prefs.condenser_max_events = default_max_events();
            dirty = true;
        }
        if prefs.router_preference.trim().is_empty() {
            prefs.router_preference = default_router_preference();
        }
        if prefs.router_deep_provider.trim().is_empty() {
            prefs.router_deep_provider = default_router_deep_provider();
        }
        if prefs.router_deep_model.trim().is_empty() {
            prefs.router_deep_model = default_router_deep_model();
        }
        if prefs.agent_mode.trim().is_empty() {
            prefs.agent_mode = default_agent_mode();
        }
        if prefs.reasoning_effort.trim().is_empty() {
            prefs.reasoning_effort = default_reasoning_effort();
            dirty = true;
        }
        for value in prefs.custom_secrets.values_mut() {
            if !value.is_empty() {
                if !value.starts_with(crate::providers::FERNET_PREFIX) {
                    dirty = true;
                }
                if let Some(plain) = crate::providers::reveal_secret(value) {
                    *value = plain;
                } else {
                    value.clear();
                    dirty = true;
                }
            }
        }
        // Normalize workspace paths
        let mut norm_paths = Vec::new();
        for p in &prefs.workspace_paths {
            let norm = normalize_workspace_path(p);
            if !norm.is_empty()
                && !norm_paths
                    .iter()
                    .any(|existing: &String| existing.eq_ignore_ascii_case(&norm))
            {
                norm_paths.push(norm);
            }
        }
        if norm_paths != prefs.workspace_paths {
            prefs.workspace_paths = norm_paths;
            dirty = true;
        }
        if dirty {
            prefs.save();
        }
        prefs
    }

    pub fn save(&self) {
        let Some(path) = prefs_path() else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut encrypted = self.clone();
        for value in encrypted.custom_secrets.values_mut() {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                *value = crate::providers::encrypt_secret(trimmed);
            }
        }
        if let Ok(text) = serde_json::to_string_pretty(&encrypted) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &text).is_ok() {
                if std::fs::rename(&tmp, &path).is_err() {
                    let _ = std::fs::write(&path, &text);
                    let _ = std::fs::remove_file(&tmp);
                }
                crate::providers::restrict_permissions(&path);
            }
        }
    }
}

fn prefs_path() -> Option<PathBuf> {
    Some(crate::store::data_dir().join("desktop.json"))
}

fn legacy_prefs_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
    Some(base.join("AgentCanvas").join("desktop.json"))
}

// ── API shapes ───────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ApiConversation {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub selected_repository: Option<String>,
    #[serde(default)]
    pub selected_branch: Option<String>,
    #[serde(default)]
    pub git_provider: Option<String>,
    #[serde(default)]
    pub selected_workspace: Option<String>,
    #[serde(default)]
    pub workspace: Option<ApiWorkspaceRef>,
    #[serde(default)]
    pub execution_status: Option<String>,
    #[serde(default)]
    pub sandbox_status: Option<String>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub tags: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub llm_model: Option<String>,
    #[serde(default)]
    pub agent_kind: Option<String>,
    #[serde(default)]
    pub acp_server: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ApiWorkspaceRef {
    #[serde(default)]
    pub working_dir: Option<String>,
}

impl From<ApiConversation> for Conversation {
    fn from(value: ApiConversation) -> Self {
        Self {
            id: value.id,
            title: value.title.unwrap_or_default(),
            selected_repository: value.selected_repository,
            selected_branch: value.selected_branch,
            git_provider: value.git_provider,
            workspace_working_dir: value
                .workspace
                .and_then(|w| w.working_dir)
                .or_else(|| value.selected_workspace.clone()),
            selected_workspace: value.selected_workspace,
            execution_status: value.execution_status,
            sandbox_status: value.sandbox_status,
            updated_at: value.updated_at,
            created_at: value.created_at,
            tags: value.tags.unwrap_or_default(),
            llm_model: value.llm_model,
            agent_kind: value.agent_kind,
            acp_server: value.acp_server,
            parent_id: None,
        }
    }
}

// ── formatting ───────────────────────────────────────────────────────────────

pub fn relative_time(iso: &str) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(iso) else {
        return String::new();
    };
    let seconds = (Utc::now() - parsed.with_timezone(&Utc))
        .num_seconds()
        .max(0);
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h", seconds / 3600)
    } else {
        format!("{}d", seconds / 86_400)
    }
}

/// Returns `true` when `iso` is within `max_days` from now (or when `max_days == 0`).
pub fn is_within_days(iso: &str, max_days: u32) -> bool {
    if max_days == 0 {
        return true;
    }
    let Ok(parsed) = DateTime::parse_from_rfc3339(iso) else {
        return true;
    };
    let max_secs = (max_days as i64) * 86_400;
    let age_secs = (Utc::now() - parsed.with_timezone(&Utc))
        .num_seconds()
        .max(0);
    age_secs <= max_secs
}

// ── chat events ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ChatKind {
    #[default]
    User,
    Assistant,
    Action,
    Observation,
    Error,
    Reasoning,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ChatEvent {
    pub id: String,
    pub timestamp: String,
    pub kind: ChatKind,
    pub title: String,
    pub text: String,
    pub tool_call_id: String,
    pub action_id: String,
    pub observation: Option<String>,
    pub is_error: bool,
}

fn content_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| {
                let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "text" => item.get("text").and_then(Value::as_str).map(str::to_string),
                    "image_url" | "image" => Some("[image]".into()),
                    _ => item.get("text").and_then(Value::as_str).map(str::to_string),
                }
            })
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn action_detail(action: &Value) -> String {
    if let Some(edits) = action.get("edits").and_then(Value::as_array) {
        let default_path = action.get("path").and_then(Value::as_str).unwrap_or("");
        let mut paths: Vec<String> = Vec::new();
        let mut sections: Vec<String> = Vec::new();
        for (idx, item) in edits.iter().enumerate() {
            let p = item
                .get("path")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default_path);
            if !p.is_empty() && !paths.iter().any(|existing| existing == p) {
                paths.push(p.to_string());
            }
            let old_s = item.get("old_string").and_then(Value::as_str).unwrap_or("");
            let new_s = item.get("new_string").and_then(Value::as_str).unwrap_or("");
            let label = if p.is_empty() {
                format!("Edit #{}", idx + 1)
            } else {
                format!("Edit #{} ({p})", idx + 1)
            };
            sections.push(format!("{label}:\n--- old\n{old_s}\n+++ new\n{new_s}"));
        }
        let header = if !paths.is_empty() {
            paths.join(", ")
        } else if !default_path.is_empty() {
            default_path.to_string()
        } else {
            format!("{} edit(s)", edits.len())
        };
        if sections.is_empty() {
            return header;
        }
        return format!("{header}\n\n{}", sections.join("\n\n"));
    }
    for key in [
        "command",
        "path",
        "file_path",
        "question",
        "query",
        "url",
        "content",
        "code",
        "patch",
    ] {
        if let Some(value) = action.get(key) {
            if let Some(text) = value.as_str() {
                if !text.trim().is_empty() {
                    return text.to_string();
                }
            }
        }
    }
    action.to_string()
}

/// Converts raw Agent Server events into renderable chat entries.
pub(crate) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut clipped: String = text.chars().take(max).collect();
        clipped.push('…');
        clipped
    }
}

/// Upper bound for a single rendered message block. A tool may legally return 200k
/// characters; laying that out on every repaint is what made big conversations unresponsive.
const MAX_RENDERED_TEXT: usize = 40_000;

fn cap_rendered(text: String) -> String {
    let total = text.chars().count();
    if total <= MAX_RENDERED_TEXT {
        return text;
    }
    let mut out: String = text.chars().take(MAX_RENDERED_TEXT).collect();
    out.push_str(&format!(
        "\n\n… [affichage tronqué — {total} caractères au total]"
    ));
    out
}

/// Extracts the human-readable message from verbose provider error dumps.
pub fn prettify_error(text: &str) -> String {
    let Some(start) = text.find("\"message\"") else {
        return text.to_string();
    };
    let rest = &text[start + 9..];
    let Some(open) = rest.find('"') else {
        return text.to_string();
    };
    let mut out = String::new();
    let mut chars = rest[open + 1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            },
            other => out.push(other),
        }
    }
    if out.trim().is_empty() {
        text.to_string()
    } else {
        out
    }
}

pub fn parse_chat_events(items: Vec<Value>) -> Vec<ChatEvent> {
    let mut out = parse_chat_events_raw(items);
    pair_action_observations(&mut out);
    out
}

/// Strips internal system/director XML blocks (`<director_ai_mandate>`, `<rappel_directeur_prioritaire>`,
/// `<crash_recovery_directive>`, `<compressed_session_state>`) so they never leak into the visible chat UI.
pub fn strip_internal_system_tags(raw: &str) -> String {
    let mut current = raw.to_string();
    for (open_tag, close_tag) in [
        ("<director_ai_mandate>", "</director_ai_mandate>"),
        ("<rappel_directeur_prioritaire>", "</rappel_directeur_prioritaire>"),
        ("<crash_recovery_directive>", "</crash_recovery_directive>"),
        ("<compressed_session_state>", "</compressed_session_state>"),
    ] {
        while let Some(start) = current.find(open_tag) {
            let after_open = &current[start + open_tag.len()..];
            if let Some(end_rel) = after_open.find(close_tag) {
                let end = start + open_tag.len() + end_rel + close_tag.len();
                current.replace_range(start..end, "");
            } else {
                current.truncate(start);
                break;
            }
        }
    }
    current.trim().to_string()
}

/// Extracts any `<think>...</think>` blocks from `raw`, returning `(extracted_reasoning, cleaned_text)`.
pub fn extract_inline_think(raw: &str) -> (String, String) {
    let mut reasoning_parts: Vec<String> = Vec::new();
    let mut cleaned = String::with_capacity(raw.len());
    let mut rest = raw;
    // Many local servers (Strata, llama.cpp, vLLM, Ollama) inject `<think>\n` into the
    // generation prompt template for Qwen3/Qwen4/DeepSeek-R1, so the model's output begins
    // directly with thinking text and emits only the closing `</think>` tag.
    if !rest.contains("<think>") {
        if let Some(close_idx) = rest.find("</think>") {
            let block = rest[..close_idx].trim();
            if !block.is_empty() {
                reasoning_parts.push(block.to_string());
            }
            rest = rest[close_idx + 8..].trim_start_matches(['\r', '\n']);
            return (reasoning_parts.join("\n\n"), rest.trim().to_string());
        }
    }
    while let Some(open_idx) = rest.find("<think>") {
        cleaned.push_str(&rest[..open_idx]);
        let after_open = &rest[open_idx + 7..];
        if let Some(close_idx) = after_open.find("</think>") {
            let block = after_open[..close_idx].trim();
            if !block.is_empty() {
                reasoning_parts.push(block.to_string());
            }
            rest = after_open[close_idx + 8..].trim_start_matches(['\r', '\n']);
        } else {
            let block = after_open.trim();
            if !block.is_empty() {
                reasoning_parts.push(block.to_string());
            }
            rest = "";
            break;
        }
    }
    cleaned.push_str(rest);
    (reasoning_parts.join("\n\n"), cleaned.trim().to_string())
}

pub fn parse_chat_events_raw(items: Vec<Value>) -> Vec<ChatEvent> {
    let mut out = Vec::new();
    for value in items {
        let Some(id) = value.get("id").and_then(Value::as_str) else {
            continue;
        };
        if id.starts_with("condensed-") {
            continue;
        }
        let timestamp = value
            .get("timestamp")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(message) = value.get("llm_message") {
            if value
                .get("is_auto_recovery")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || value
                    .get("is_director_intervention")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            {
                continue;
            }
            let role = message.get("role").and_then(Value::as_str).unwrap_or("");
            let raw_text = strip_internal_system_tags(&content_text(
                message.get("content").unwrap_or(&Value::Null),
            ));
            let (inline_reasoning, text) = if role == "user" {
                (String::new(), raw_text)
            } else {
                extract_inline_think(&raw_text)
            };
            let explicit_reasoning = value
                .get("reasoning_content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let combined_reasoning = if !explicit_reasoning.is_empty() && !inline_reasoning.is_empty()
                && !explicit_reasoning.contains(&inline_reasoning)
            {
                format!("{explicit_reasoning}\n\n{inline_reasoning}")
            } else if !explicit_reasoning.is_empty() {
                explicit_reasoning.to_string()
            } else {
                inline_reasoning
            };
            if !combined_reasoning.trim().is_empty() {
                out.push(ChatEvent {
                    id: format!("{id}-reasoning"),
                    timestamp: timestamp.clone(),
                    kind: ChatKind::Reasoning,
                    title: "Réflexion".into(),
                    text: truncate(&combined_reasoning, 24_000),
                    tool_call_id: String::new(),
                    action_id: String::new(),
                    observation: None,
                    is_error: false,
                });
            }
            if !text.trim().is_empty() {
                out.push(ChatEvent {
                    id: id.to_string(),
                    timestamp,
                    kind: if role == "user" {
                        ChatKind::User
                    } else {
                        ChatKind::Assistant
                    },
                    title: if role == "user" {
                        String::new()
                    } else {
                        "Assistant".into()
                    },
                    text,
                    tool_call_id: String::new(),
                    action_id: String::new(),
                    observation: None,
                    is_error: false,
                });
            }
            continue;
        }
        if let Some(error) = value.get("error") {
            let text = error
                .as_str()
                .map(str::to_string)
                .or_else(|| {
                    error
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| error.to_string());
            out.push(ChatEvent {
                id: id.to_string(),
                timestamp,
                kind: ChatKind::Error,
                title: "Error".into(),
                text: prettify_error(&text),
                tool_call_id: String::new(),
                action_id: String::new(),
                observation: None,
                is_error: true,
            });
            continue;
        }
        if let Some(detail) = value.get("detail") {
            let text = detail
                .as_str()
                .map(str::to_string)
                .or_else(|| {
                    detail
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| detail.to_string());
            let code = value.get("code").and_then(Value::as_str).unwrap_or("");
            out.push(ChatEvent {
                id: id.to_string(),
                timestamp,
                kind: ChatKind::Error,
                title: if code.is_empty() {
                    "Error".into()
                } else {
                    code.to_string()
                },
                text: prettify_error(&text),
                tool_call_id: String::new(),
                action_id: String::new(),
                observation: None,
                is_error: true,
            });
            continue;
        }
        if let Some(action) = value.get("action") {
            let tool = value
                .get("tool_name")
                .and_then(Value::as_str)
                .or_else(|| value.pointer("/tool_call/name").and_then(Value::as_str))
                .unwrap_or("action");
            let kind = action
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("ActionEvent");
            let detail = action_detail(action);
            let tool_call_id = value
                .get("tool_call_id")
                .and_then(Value::as_str)
                .or_else(|| value.pointer("/tool_call/id").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            let raw_thought = value
                .get("thought")
                .and_then(Value::as_array)
                .map(|items| content_text(&Value::Array(items.clone())))
                .unwrap_or_default();
            let (inline_reasoning, thought) = extract_inline_think(&raw_thought);
            let explicit_reasoning = value
                .get("reasoning_content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let combined_reasoning = if !explicit_reasoning.is_empty() && !inline_reasoning.is_empty()
                && !explicit_reasoning.contains(&inline_reasoning)
            {
                format!("{explicit_reasoning}\n\n{inline_reasoning}")
            } else if !explicit_reasoning.is_empty() {
                explicit_reasoning.to_string()
            } else {
                inline_reasoning
            };
            if !combined_reasoning.trim().is_empty() {
                out.push(ChatEvent {
                    id: format!("{id}-reasoning"),
                    timestamp: timestamp.clone(),
                    kind: ChatKind::Reasoning,
                    title: "Réflexion".into(),
                    text: truncate(&combined_reasoning, 24_000),
                    tool_call_id: String::new(),
                    action_id: String::new(),
                    observation: None,
                    is_error: false,
                });
            }
            if !thought.trim().is_empty() {
                out.push(ChatEvent {
                    id: format!("{id}-thought"),
                    timestamp: timestamp.clone(),
                    kind: ChatKind::Assistant,
                    title: "Assistant".into(),
                    text: truncate(&thought, 12_000),
                    tool_call_id: String::new(),
                    action_id: String::new(),
                    observation: None,
                    is_error: false,
                });
            }
            let first_line = detail
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("");
            let summary = if !first_line.is_empty() && !first_line.starts_with('{') {
                format!("{tool} · {}", truncate(first_line, 68))
            } else {
                format!("{tool} · {kind}")
            };
            out.push(ChatEvent {
                id: id.to_string(),
                timestamp,
                kind: ChatKind::Action,
                title: summary,
                text: cap_rendered(detail),
                tool_call_id,
                action_id: String::new(),
                observation: None,
                is_error: false,
            });
            continue;
        }
        if let Some(observation) = value.get("observation") {
            let kind = observation
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("Observation");
            let tool_name = value
                .get("tool_name")
                .and_then(Value::as_str)
                .unwrap_or(kind);
            let tool_call_id = value
                .get("tool_call_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let action_id = value
                .get("action_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let is_error = observation
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let text = content_text(observation.get("content").unwrap_or(&Value::Null));
            let text = if text.trim().is_empty() {
                observation
                    .get("output")
                    .or_else(|| observation.get("terminal_output"))
                    .or_else(|| observation.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            } else {
                text
            };
            out.push(ChatEvent {
                id: id.to_string(),
                timestamp,
                kind: ChatKind::Observation,
                title: format!("{tool_name} · {kind}"),
                text: cap_rendered(prettify_error(&text)),
                tool_call_id,
                action_id,
                observation: None,
                is_error,
            });
        }
    }
    out
}

/// Pairs every `ChatKind::Observation` with its corresponding `ChatKind::Action` (by `action_id`,
/// `tool_call_id`, or first unpaired preceding `Action`), and converts any orphan `Observation`
/// into a collapsible `Action` card so no command output is ever left uncollapsed or headerless.
///
/// This runs on every new event of a live conversation, so it is written as a single linear
/// pass (lookup tables + moving cursor) instead of repeated `Vec::remove`/deep clones: large
/// conversations used to freeze the UI when opening or streaming.
pub fn pair_action_observations(events: &mut Vec<ChatEvent>) {
    if !events.iter().any(|event| event.kind == ChatKind::Observation) {
        return;
    }
    let mut paired: Vec<ChatEvent> = Vec::with_capacity(events.len());
    let mut by_action_id: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut by_tool_call: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    // Indices (in `paired`) of every Action card, in chronological order.
    let mut actions: Vec<usize> = Vec::new();
    // First Action card that still expects an observation; only ever moves forward.
    let mut open_cursor = 0usize;

    for mut event in std::mem::take(events) {
        if event.kind != ChatKind::Observation {
            if event.kind == ChatKind::Action {
                let idx = paired.len();
                if !event.id.is_empty() {
                    by_action_id.insert(event.id.clone(), idx);
                }
                if !event.tool_call_id.is_empty() {
                    by_tool_call.insert(event.tool_call_id.clone(), idx);
                }
                actions.push(idx);
            }
            paired.push(event);
            continue;
        }

        while open_cursor < actions.len() && paired[actions[open_cursor]].observation.is_some() {
            open_cursor += 1;
        }
        let first_open = actions.get(open_cursor).copied();
        let target = if !event.action_id.is_empty() {
            by_action_id.get(&event.action_id).copied()
        } else {
            None
        }
        .or_else(|| {
            if event.tool_call_id.is_empty() {
                None
            } else {
                by_tool_call.get(&event.tool_call_id).copied()
            }
        })
        .or(first_open);

        match target {
            Some(idx) => {
                paired[idx].observation = Some(std::mem::take(&mut event.text));
                paired[idx].is_error = event.is_error;
                // `idx` is filled now: the cursor may have to jump over it.
                if Some(idx) == first_open {
                    open_cursor += 1;
                }
            }
            None => {
                // Orphan observation: turn it into a collapsible Action card so it always
                // has a header and a collapse button.
                let idx = paired.len();
                let text = std::mem::take(&mut event.text);
                event.kind = ChatKind::Action;
                event.observation = Some(text);
                if !event.id.is_empty() {
                    by_action_id.insert(event.id.clone(), idx);
                }
                if !event.tool_call_id.is_empty() {
                    by_tool_call.insert(event.tool_call_id.clone(), idx);
                }
                actions.push(idx);
                paired.push(event);
            }
        }
    }
    *events = paired;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: &str, kind: ChatKind) -> ChatEvent {
        ChatEvent {
            id: id.to_string(),
            kind,
            ..Default::default()
        }
    }

    #[test]
    fn pairs_observations_with_their_actions_and_keeps_order() {
        let mut action = event("a1", ChatKind::Action);
        action.tool_call_id = "call-1".into();
        let mut observation = event("o1", ChatKind::Observation);
        observation.tool_call_id = "call-1".into();
        observation.text = "output".into();
        let mut events = vec![
            event("u1", ChatKind::User),
            action,
            observation,
            event("m1", ChatKind::Assistant),
        ];

        pair_action_observations(&mut events);

        assert_eq!(events.len(), 3, "the observation becomes part of its action");
        assert_eq!(events[1].kind, ChatKind::Action);
        assert_eq!(events[1].observation.as_deref(), Some("output"));
        assert_eq!(events[2].kind, ChatKind::Assistant);
    }

    #[test]
    fn pairs_by_action_id_before_tool_call_id() {
        let first = event("act-1", ChatKind::Action);
        let second = event("act-2", ChatKind::Action);
        let mut observation = event("obs", ChatKind::Observation);
        observation.action_id = "act-2".into();
        observation.text = "second output".into();
        let mut events = vec![first, second, observation];

        pair_action_observations(&mut events);

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].observation, None);
        assert_eq!(events[1].observation.as_deref(), Some("second output"));
    }

    #[test]
    fn orphan_observation_becomes_a_collapsible_action() {
        let mut observation = event("orphan", ChatKind::Observation);
        observation.text = "stray output".into();
        let mut events = vec![observation];

        pair_action_observations(&mut events);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, ChatKind::Action);
        assert_eq!(events[0].observation.as_deref(), Some("stray output"));
        assert!(events[0].text.is_empty());
    }

    #[test]
    fn every_observation_is_consumed_without_dropping_events() {
        let mut events: Vec<ChatEvent> = (0..200)
            .map(|index| {
                if index % 2 == 0 {
                    event(&format!("action-{index}"), ChatKind::Action)
                } else {
                    let mut observation =
                        event(&format!("observation-{index}"), ChatKind::Observation);
                    observation.tool_call_id = format!("call-{}", index - 1);
                    observation
                }
            })
            .collect();
        let actions = events.len() / 2;

        pair_action_observations(&mut events);

        assert_eq!(events.len(), actions);
        assert!(events.iter().all(|item| item.kind == ChatKind::Action));
        assert!(events.iter().all(|item| item.observation.is_some()));
    }

    #[test]
    fn terminal_output_rendering_is_capped() {
        let huge = "x".repeat(MAX_RENDERED_TEXT + 500);
        let capped = cap_rendered(huge);
        assert!(capped.chars().count() < MAX_RENDERED_TEXT + 200);
        assert!(capped.contains("affichage tronqu"));
    }

    #[test]
    fn strips_director_mandate_and_formats_multi_edit_path() {
        let raw_events = vec![
            serde_json::json!({
                "id": "condensed-legacy123",
                "kind": "MessageEvent",
                "llm_message": {
                    "role": "assistant",
                    "content": [{"type": "text", "text": "<compressed_session_state>old</compressed_session_state>\n<director_ai_mandate>secret</director_ai_mandate>"}]
                }
            }),
            serde_json::json!({
                "id": "msg-1",
                "kind": "MessageEvent",
                "llm_message": {
                    "role": "assistant",
                    "content": [{"type": "text", "text": "Voici le build.\n<director_ai_mandate>[DIRECTEUR]</director_ai_mandate>"}]
                }
            }),
            serde_json::json!({
                "id": "act-multi",
                "kind": "ActionEvent",
                "tool_name": "multi_edit",
                "action": {
                    "kind": "MultiEditAction",
                    "edits": [
                        {
                            "path": "launcher\\src\\main.rs",
                            "old_string": "let a = 1;",
                            "new_string": "let a = 2;"
                        }
                    ]
                }
            }),
        ];
        let parsed = parse_chat_events(raw_events);
        assert_eq!(parsed.len(), 2, "condensed-* legacy events must be skipped");
        assert_eq!(parsed[0].text, "Voici le build.");
        assert!(!parsed[0].text.contains("director_ai_mandate"));
        assert_eq!(parsed[1].title, "multi_edit · launcher\\src\\main.rs");
    }
}


