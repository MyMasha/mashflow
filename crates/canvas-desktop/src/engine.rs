//! Agent loop: rebuilds the chat history from stored events, calls the model,
//! runs tools, and persists every step as an event in the local store.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::llm::{self, ToolCall};
use crate::model::Prefs;
use crate::providers::LlmConfig;
use crate::store;
use crate::tools::{self, ToolPolicy};

#[cfg(test)]
const KEEP_FULL_TAIL: usize = 24;
#[cfg(test)]
const OLD_TOOL_OUTPUT_CHARS: usize = 2_000;

pub enum EngineMsg {
    /// New events were persisted for this conversation.
    Changed(String),
    /// Partial assistant text being streamed `(conversation_id, text)`.
    Stream(String, String),
    /// Partial reasoning text being streamed `(conversation_id, reasoning)`.
    Reasoning(String, String),
    /// The run ended (finished, paused or failed).
    Done(String),
}

#[cfg(test)]
pub fn spawn(
    id: String,
    workspace: PathBuf,
    config: LlmConfig,
    disabled_tools: Vec<String>,
    cancel: Arc<AtomicBool>,
    notify: impl Fn(EngineMsg) + Send + Sync + 'static,
) {
    let mut prefs = Prefs::default();
    prefs.disabled_tools = disabled_tools;
    spawn_with_prefs(id, workspace, config, prefs, cancel, notify);
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct RuntimeHealthSnapshot {
    pub turns_completed: u64,
    pub turns_failed: u64,
    pub tool_calls_executed: u64,
}

pub struct RuntimeHealth {
    turns_completed: std::sync::atomic::AtomicU64,
    turns_failed: std::sync::atomic::AtomicU64,
    tool_calls_executed: std::sync::atomic::AtomicU64,
}

impl RuntimeHealth {
    pub const fn new() -> Self {
        Self {
            turns_completed: std::sync::atomic::AtomicU64::new(0),
            turns_failed: std::sync::atomic::AtomicU64::new(0),
            tool_calls_executed: std::sync::atomic::AtomicU64::new(0),
        }
    }

    pub fn record_turn_completed(&self) {
        self.turns_completed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_turn_failed(&self) {
        self.turns_failed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_tool_call(&self) {
        self.tool_calls_executed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> RuntimeHealthSnapshot {
        RuntimeHealthSnapshot {
            turns_completed: self.turns_completed.load(Ordering::Relaxed),
            turns_failed: self.turns_failed.load(Ordering::Relaxed),
            tool_calls_executed: self.tool_calls_executed.load(Ordering::Relaxed),
        }
    }
}

pub static RUNTIME_HEALTH: RuntimeHealth = RuntimeHealth::new();

pub fn runtime_health_snapshot() -> RuntimeHealthSnapshot {
    RUNTIME_HEALTH.snapshot()
}

fn extract_panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic payload".to_string()
    }
}

pub fn spawn_with_prefs(
    id: String,
    workspace: PathBuf,
    config: LlmConfig,
    prefs: Prefs,
    cancel: Arc<AtomicBool>,
    notify: impl Fn(EngineMsg) + Send + Sync + 'static,
) {
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let workspace = tools::coerce_windows_drive_root(&workspace);
            store::set_status(&id, "running");
            notify(EngineMsg::Changed(id.clone()));
            let status = match agent_loop(&id, &workspace, &config, &prefs, &cancel, &notify) {
                Ok(()) => {
                    RUNTIME_HEALTH.record_turn_completed();
                    "finished"
                }
                Err(error) if error == "cancelled" => {
                    let disk_status = store::read_conversation(&id)
                        .and_then(|c| c.execution_status);
                    if matches!(
                        disk_status.as_deref(),
                        Some("running" | "waiting_for_confirmation" | "interrupted")
                    ) {
                        store::set_status(&id, "interrupted");
                        notify(EngineMsg::Changed(id.clone()));
                        notify(EngineMsg::Done(id.clone()));
                    }
                    return;
                }
                Err(error) => {
                    RUNTIME_HEALTH.record_turn_failed();
                    let _ = store::append_event(
                        &id,
                        json!({"kind": "AgentErrorEvent", "source": "agent", "error": error}),
                    );
                    "error"
                }
            };
            store::set_status(&id, status);
            notify(EngineMsg::Changed(id.clone()));
            notify(EngineMsg::Done(id.clone()));
        }));
        if let Err(payload) = result {
            store::clear_active_checkpoint();
            RUNTIME_HEALTH.record_turn_failed();
            let panic_msg = extract_panic_message(payload.as_ref());
            let _ = store::append_event(
                &id,
                json!({
                    "kind": "AgentErrorEvent",
                    "source": "agent",
                    "error": format!("Internal agent thread panic: {panic_msg}")
                }),
            );
            store::set_status(&id, "error");
            notify(EngineMsg::Changed(id.clone()));
            notify(EngineMsg::Done(id));
        }
    });
}


pub fn system_prompt(workspace: &Path) -> String {
    format!(
        "You are an autonomous software engineering agent running on {os}. \
Work inside the workspace directory: {dir}. Use the provided tools to inspect, edit and \
run code; prefer small verified steps and check results. Shell commands run in {shell}. \
When the task is complete, call the `finish` tool with a concise summary for the user. \
Answer in the user's language.",
        os = if cfg!(windows) { "Windows" } else { "Unix" },
        dir = workspace.display(),
        shell = if cfg!(windows) { "PowerShell" } else { "sh" },
    )
}

pub fn detect_workspace_stack(workspace: &Path) -> String {
    let mut stacks = Vec::new();
    let checks = [
        ("Cargo.toml", "Rust (Cargo)"),
        ("package.json", "Node.js / JavaScript"),
        ("tsconfig.json", "TypeScript"),
        ("pyproject.toml", "Python (pyproject)"),
        ("requirements.txt", "Python"),
        ("go.mod", "Go"),
        ("CMakeLists.txt", "C/C++ (CMake)"),
        ("pom.xml", "Java (Maven)"),
        ("Dockerfile", "Docker"),
    ];
    for (file, label) in checks {
        if workspace.join(file).exists() {
            stacks.push(label);
        }
    }
    if stacks.is_empty() {
        "General / Polyglot".to_string()
    } else {
        stacks.join(", ")
    }
}

pub fn detect_git_branch(workspace: &Path) -> String {
    let head_path = workspace.join(".git").join("HEAD");
    if let Ok(text) = std::fs::read_to_string(head_path) {
        let trimmed = text.trim();
        if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
            return branch.to_string();
        }
        return trimmed.chars().take(8).collect();
    }
    "none".to_string()
}

/// Available Agent Modes `(id, label, description)` (#9).
pub const AGENT_MODES: &[(&str, &str, &str)] = &[
    (
        "code",
        "Code",
        "Ingénieur Full-Stack — édition précise, multi_edit, tests & vérification",
    ),
    (
        "architect",
        "Architecte",
        "Conception système, planification étape par étape, revue d'architecture",
    ),
    (
        "debug",
        "Debug",
        "Chasse aux bugs, analyse de cause racine (RCA), reproduction & correctif chirurgical",
    ),
    (
        "autonomous",
        "Autonome",
        "Exécution complète de bout en bout sans s'arrêter, sous-agents parallèles & auto-vérification",
    ),
    (
        "fast",
        "Rapide",
        "Réponse éclair, explications directes et micro-actions ultra-rapides",
    ),
];

/// Available Reasoning Effort levels `(id, label, desc_en, desc_fr)` from `"auto"` / `"none"` to `"max"`.
pub const REASONING_EFFORTS: &[(&str, &str, &str, &str)] = &[
    (
        "auto",
        "auto",
        "Auto Router — dynamically adapts from Speed (none) to Max reasoning",
        "Routeur Auto — adapte automatiquement de Speed (sans réflexion) à Réflexion Max",
    ),
    (
        "none",
        "none",
        "Speed — no reasoning, instant direct response",
        "Speed — sans réflexion, réponse directe instantanée",
    ),
    (
        "low",
        "low",
        "Light reasoning — quick & concise thinking",
        "Réflexion légère — raisonnement rapide et concis",
    ),
    (
        "medium",
        "medium",
        "Medium reasoning — balanced analysis",
        "Réflexion moyenne — analyse équilibrée",
    ),
    (
        "high",
        "high",
        "High reasoning — deep step-by-step thinking",
        "Réflexion approfondie — raisonnement détaillé étape par étape",
    ),
    (
        "max",
        "max",
        "Max reasoning — best possible reflection for this model",
        "Réflexion maximale — meilleure réflexion pour ce modèle",
    ),
];

/// Dynamically routes the optimal reasoning effort (`"none"` -> `"low"` -> `"medium"` -> `"high"` -> `"max"`)
/// for a given user prompt and execution context when the Reasoning Router (`"auto"`) is active.
pub fn route_reasoning_effort_for_prompt(
    prompt: &str,
    agent_mode: &str,
    recent_error_count: usize,
    action_count: usize,
) -> &'static str {
    let mode = agent_mode.trim().to_ascii_lowercase();
    if mode == "fast" {
        return if recent_error_count > 0 { "low" } else { "none" };
    }
    let trimmed = prompt.trim();
    let lower = trimmed.to_lowercase();
    let char_count = trimmed.chars().count();
    let word_count = trimmed.split_whitespace().count();

    // Explicit speed / instant request in the prompt
    if lower.contains("sans réflexion")
        || lower.contains("sans reflexion")
        || lower.contains("réponse rapide")
        || lower.contains("reponse rapide")
        || lower.contains("quick answer")
    {
        return "none";
    }

    // Explicit max / deep reflection request in the prompt
    if lower.contains("réflexion max")
        || lower.contains("reflexion max")
        || lower.contains("ultrathink")
        || lower.contains("think deeply")
        || lower.contains("analyse en profondeur")
    {
        return "max";
    }

    let mut score: i32 = 0;

    // Agent mode influence
    match mode.as_str() {
        "architect" | "autonomous" => score += 3,
        "debug" => score += 2,
        _ => {}
    }

    // Error recovery escalation: if recent commands/tools failed, increase reasoning depth
    if recent_error_count >= 2 {
        score += 4;
    } else if recent_error_count == 1 {
        score += 2;
    }

    // Multi-step deep agent loop
    if action_count >= 8 {
        score += 2;
    } else if action_count >= 4 {
        score += 1;
    }

    // Prompt length & structure
    if char_count > 1200 || word_count > 180 {
        score += 3;
    } else if char_count > 400 || word_count > 65 {
        score += 2;
    } else if char_count > 120 || word_count > 20 {
        score += 1;
    }

    // Code blocks, stack traces, diffs, or multiple file references
    if trimmed.contains("```")
        || lower.contains("panicked at")
        || lower.contains("traceback")
        || lower.contains("error[e")
        || lower.contains("exception")
        || lower.contains("segfault")
        || lower.contains("deadlock")
    {
        score += 2;
    }

    // High-complexity architectural / algorithmic / security / refactoring keywords
    let max_keywords = [
        "architecture",
        "refactor",
        "concurren",
        "async",
        "security",
        "sécurité",
        "vulnerability",
        "optimis",
        "performance",
        "algorithm",
        "migration",
        "root cause",
        "cause racine",
        "race condition",
        "multi-agent",
        "compilateur",
        "compiler",
        "audit complet",
        "full audit",
        "système complet",
    ];
    let high_hits = max_keywords.iter().filter(|kw| lower.contains(**kw)).count();
    if high_hits >= 2 {
        score += 4;
    } else if high_hits == 1 {
        score += 2;
    }

    // Medium-complexity implementation / bugfix keywords
    let coding_keywords = [
        "implémente",
        "implement",
        "corrige",
        "fix",
        "bug",
        "erreur",
        "error",
        "ajoute",
        "add",
        "modifie",
        "update",
        "test",
        "cargo",
        "npm",
        "fonction",
        "function",
        "struct",
        "class",
        "api",
        "routeur",
        "router",
        "ui",
        "bouton",
        "button",
    ];
    let code_hits = coding_keywords
        .iter()
        .filter(|kw| lower.contains(**kw))
        .count();
    if code_hits >= 3 {
        score += 2;
    } else if code_hits >= 1 {
        score += 1;
    }

    // Simple greeting / trivial conversational query -> Speed ("none")
    let trivial_greetings = [
        "salut",
        "bonjour",
        "hello",
        "hi",
        "hey",
        "merci",
        "thanks",
        "ok",
        "oui",
        "non",
        "test",
        "ça va",
        "ca va",
    ];
    if score == 0
        && word_count <= 8
        && (trivial_greetings
            .iter()
            .any(|g| lower == *g || lower.starts_with(&format!("{g} ")))
            || !trimmed.contains('?'))
    {
        return "none";
    }

    match score {
        s if s <= 0 => "none",
        1 => "low",
        2..=3 => "medium",
        4..=5 => "high",
        _ => "max",
    }
}

/// Inspects an OpenAI-formatted messages slice to dynamically choose the reasoning effort
/// when `"auto"` is passed directly to `llm::complete_streaming_with_effort`.
pub fn route_reasoning_effort_from_messages(messages: &[Value]) -> &'static str {
    let mut last_user_prompt = "";
    let mut recent_errors = 0usize;
    let mut tool_steps = 0usize;
    for msg in messages.iter().rev() {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("");
        if role == "user" && last_user_prompt.is_empty() {
            if let Some(s) = msg.get("content").and_then(Value::as_str) {
                last_user_prompt = s;
            }
        } else if role == "tool" {
            tool_steps += 1;
            if tool_steps <= 4 {
                if let Some(s) = msg.get("content").and_then(Value::as_str) {
                    let lower = s.to_ascii_lowercase();
                    if lower.contains("error")
                        || lower.contains("failed")
                        || lower.contains("exit code: 1")
                    {
                        recent_errors += 1;
                    }
                }
            }
        }
    }
    route_reasoning_effort_for_prompt(last_user_prompt, "code", recent_errors, tool_steps)
}

/// Resolves the active reasoning effort for an agent turn.
/// If `configured_effort` is `"auto"`, dynamically routes between `"none"` (Speed),
/// `"low"`, `"medium"`, `"high"`, and `"max"` (Max Reasoning) based on the conversation state.
pub fn route_reasoning_effort(
    configured_effort: &str,
    events: &[Value],
    agent_mode: &str,
) -> &'static str {
    let norm = crate::llm::normalize_reasoning_effort(configured_effort);
    if norm != "auto" {
        return norm;
    }
    let last_user = events
        .iter()
        .rev()
        .find_map(|ev| {
            if ev.get("kind").and_then(Value::as_str) == Some("MessageEvent")
                && ev.get("source").and_then(Value::as_str) == Some("user")
            {
                ev.get("llm_message")
                    .and_then(|m| m.get("content"))
                    .map(message_text)
                    .filter(|s| !s.trim().is_empty())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let mut recent_errors = 0usize;
    let mut action_count = 0usize;
    for ev in events.iter().rev() {
        let kind = ev.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind == "ActionEvent" {
            action_count += 1;
        } else if kind == "ObservationEvent" && action_count <= 4 {
            let is_err = ev.get("is_error").and_then(Value::as_bool).unwrap_or(false);
            let content = ev.get("content").and_then(Value::as_str).unwrap_or("");
            let lower = content.to_ascii_lowercase();
            if is_err
                || lower.contains("error[")
                || lower.contains("failed")
                || lower.contains("panicked at")
            {
                recent_errors += 1;
            }
        } else if kind == "MessageEvent"
            && ev.get("source").and_then(Value::as_str) == Some("user")
            && action_count > 0
        {
            break;
        }
    }
    route_reasoning_effort_for_prompt(&last_user, agent_mode, recent_errors, action_count)
}

pub fn reasoning_effort_system_prompt(effort: &str) -> &'static str {
    let resolved = match crate::llm::normalize_reasoning_effort(effort) {
        "auto" => "high",
        other => other,
    };
    match resolved {
        "none" => "<reasoning_effort level=\"none\">\nEffort: NONE (Speed). N'émets aucun bloc `<think>`. Appelle tes outils ou réponds directement sans préambule.\n</reasoning_effort>",
        "low" => "<reasoning_effort level=\"low\">\nEffort: LOW. Zéro `<think>` avant les outils d'exploration (`read_file`, `glob`, `grep`, `update_tasks`).\n</reasoning_effort>",
        "medium" => "<reasoning_effort level=\"medium\">\nEffort: MEDIUM. Pas de `<think>` avant les lectures routinières ; 1 à 2 phrases max uniquement pour l'architecture ou le debug (si pas de canal `reasoning_content` natif).\n</reasoning_effort>",
        "max" => "<reasoning_effort level=\"max\">\nEffort: MAX. Analyse cause racine, architecture et cas limites avant les étapes critiques (utilise `<think>...</think>` uniquement si le modèle n'a pas de `reasoning_content` natif).\n</reasoning_effort>",
        _ => "<reasoning_effort level=\"high\">\nEffort: HIGH. Raisonne avec précision sur la cause racine et la vérification, sans monologue avant les outils de lecture.\n</reasoning_effort>",
    }
}

/// Builds the specialized prompt injected when the user runs `/forge`, `/create-skill`, `/create-mcp`, or `/create-plugin`.
pub fn build_extension_creation_prompt(target_kind: &str, user_request: &str) -> String {
    let (kind_label, spec_line, forced_kind_hint) = match target_kind {
        "skill" => (
            "SKILL (`SKILL.md` + script optionnel)",
            "Rédige un `skill_markdown` complet et actionnable (+ `script_filename`/`script_content` si pertinent).",
            "Utilise `kind: \"skill\"` dans `create_extension`.",
        ),
        "mcp" => (
            "SERVEUR MCP (JSON-RPC 2.0 stdio ou HTTP/SSE)",
            "Fournis un serveur MCP JSON-RPC 2.0 autonome dans `script_content` (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`) OU configure `mcp_command`/`mcp_args`/`mcp_url`.",
            "Utilise `kind: \"mcp\"` dans `create_extension`.",
        ),
        "plugin" => (
            "PLUGIN COMPLET (`SKILL.md` + Serveur MCP + `plugin.json`)",
            "Combine `skill_markdown` ET serveur MCP (`script_filename` + `script_content` ou `mcp_command`/`mcp_url`) en un seul appel.",
            "Utilise `kind: \"plugin\"` dans `create_extension`.",
        ),
        _ => (
            "EXTENSION DYNAMIQUE (Skill, MCP ou Plugin)",
            "Choisis `kind: \"skill\"` (`skill_markdown`), `\"mcp\"` (serveur JSON-RPC 2.0 ou commande/URL) ou `\"plugin\"` (les deux).",
            "Choisis automatiquement `kind: \"skill\"`, `\"mcp\"` ou `\"plugin\"` dans `create_extension`.",
        ),
    };
    format!(
        "<extension_forge_directive>\n\
Cible : **{kind_label}** | Demande : {user_request}\n\
1. Conception : {spec_line}\n\
2. Enregistrement (`create_extension`) : {forced_kind_hint} N'écris jamais manuellement dans `.MashFlow` avec `write_file`.\n\
3. Vérification Hot-Reload : Teste immédiatement le nouvel outil `mcp__<slug>__<tool>` (ou `create_extension` `kind: \"list\"`) puis appelle `finish`.\n\
</extension_forge_directive>"
    )
}

/// Returns the specialized System Prompt directive tailored to the active `agent_mode` (#9).
pub fn mode_system_prompt(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "architect" | "architecte" | "plan" => "\
<agent_mode_directive mode=\"architect\">
MODE ARCHITECTE : 1) Cartographie d'abord les contrats et dépendances (`glob`, `grep`, `read_file`). 2) Présente un plan structuré (composants, flux, cas limites, sécurité). 3) N'édite le code que si demandé, avec séparation stricte des responsabilités.
</agent_mode_directive>",
        "debug" | "debugger" | "fix" => "\
<agent_mode_directive mode=\"debug\">
MODE DEBUG (RCA) : 1) Zéro supposition : localise l'erreur exacte via `grep`/`read_file`. 2) Identifie la cause racine précise. 3) Applique un correctif minimal (`edit_file`/`multi_edit`) et prouve la résolution via `terminal` avant `finish`.
</agent_mode_directive>",
        "autonomous" | "autonome" | "goal" => "\
<agent_mode_directive mode=\"autonomous\">
MODE AUTONOME : 1) Exécute la tâche à 100% de bout en bout sans t'arrêter pour des questions triviales. 2) Parallélise les sous-tâches indépendantes via `spawn_subagent`. 3) Coordonne les éditions avec `multi_edit`/`apply_patch` et boucle sur les tests jusqu'à 0 erreur avant `finish`.
</agent_mode_directive>",
        "fast" | "rapide" | "ask" => "\
<agent_mode_directive mode=\"fast\">
MODE RAPIDE : Minimum absolu d'appels d'outils. Va droit au but, applique toute micro-modification en un seul `edit_file`/`multi_edit` et appelle `finish` immédiatement.
</agent_mode_directive>",
        _ => "\
<agent_mode_directive mode=\"code\">
MODE CODE : Écris du code de production complet et idiomatique (aucun `TODO`/stub). Inspecte le contexte exact (`read_file`/`grep`), édite proprement (`edit_file`/`multi_edit`/`apply_patch`) et vérifie la compilation/tests avant `finish`.
</agent_mode_directive>",
    }
}

/// Unified, provider-agnostic system prompt for sub-agents (never exposes parent-only tools like `spawn_subagent`).
pub fn subagent_system_prompt(
    name: &str,
    role: &str,
    workspace: &Path,
    mode: &str,
    effort: &str,
) -> String {
    let sub_mode = if mode.trim().eq_ignore_ascii_case("autonomous") {
        "code"
    } else {
        mode
    };
    format!(
        "You are `{name}`, an autonomous MashFlow sub-agent (role: `{role}`).\n\
Workspace: {}\n\n{}\n\n{}\n\n\
Execute your assigned sub-task directly using your tools (do not attempt `spawn_subagent`, `ask_user_question`, `create_extension`, or `project_memory`), then call `finish` with a concise, factual report.",
        workspace.display(),
        mode_system_prompt(sub_mode),
        reasoning_effort_system_prompt(effort)
    )
}

/// Canonical name of the project memory file written by MashFlow.
pub const PROJECT_MEMORY_FILE: &str = "MASHFLOW.md";
/// Name used by previous releases (still read so old memories are not lost).
pub const LEGACY_PROJECT_MEMORY_FILE: &str = "MASHNAIS.md";

/// Path of the project memory file: the new `MASHFLOW.md`, or the legacy `MASHNAIS.md`
/// when only that one exists (so existing workspaces keep their learned rules).
pub fn project_memory_path(workspace: &Path) -> PathBuf {
    let current = workspace.join(PROJECT_MEMORY_FILE);
    if current.exists() {
        return current;
    }
    let legacy = workspace.join(LEGACY_PROJECT_MEMORY_FILE);
    if legacy.exists() {
        return legacy;
    }
    current
}

/// Loads persistent project memory from `<workspace>/MASHFLOW.md` (or the legacy
/// `MASHNAIS.md`), `AGENTS.md`, or `CLAUDE.md` (#7).
pub fn load_project_memory(workspace: &Path) -> String {
    let mut sections = Vec::new();
    let mut seen_bodies = HashSet::new();
    let mut total_chars = 0usize;
    for filename in [PROJECT_MEMORY_FILE, LEGACY_PROJECT_MEMORY_FILE, "AGENTS.md", "CLAUDE.md"] {
        if total_chars >= 3_200 {
            break;
        }
        let path = workspace.join(filename);
        if path.is_file() {
            if let Ok(content) = std::fs::read_to_string(&path) {
                let trimmed = content.trim();
                if !trimmed.is_empty() && seen_bodies.insert(trimmed.to_string()) {
                    let remaining = (3_200usize).saturating_sub(total_chars).min(1_800);
                    let clipped: String = trimmed.chars().take(remaining).collect();
                    total_chars += clipped.chars().count();
                    sections.push(format!("### {filename}\n{clipped}"));
                }
            }
        }
    }
    if sections.is_empty() {
        String::new()
    } else {
        format!(
            "\n\n<project_memory>\n{}\n</project_memory>",
            sections.join("\n\n")
        )
    }
}

/// AUTO-7: Generates a compact, deterministic Repository Symbol Map (`<repo_symbol_map>`)
/// with file paths and 1-indexed line numbers of key public/exported functions, structs, and classes.
/// Saves 3 to 6 initial exploration turns (`list_directory`, `glob`, `grep`, `read_file`) at 0 LLM cost.
pub fn build_workspace_repo_map(workspace: &Path, max_chars: usize) -> String {
    if !workspace.is_dir() || max_chars == 0 {
        return String::new();
    }
    const IGNORED_DIRS: &[&str] = &[
        ".git",
        "target",
        "node_modules",
        "dist",
        "build",
        ".next",
        ".nuxt",
        "out",
        "coverage",
        ".venv",
        "venv",
        "__pycache__",
        ".MashFlow",
        ".mashflow",
        ".idea",
        ".vscode",
    ];
    const CODE_EXTS: &[&str] = &["rs", "js", "mjs", "ts", "tsx", "jsx", "py", "go"];

    let mut files = Vec::new();
    let mut stack = vec![(workspace.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 4 || files.len() >= 24 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || IGNORED_DIRS.iter().any(|d| name.eq_ignore_ascii_case(d)) {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                stack.push((path, depth + 1));
            } else if path.is_file() {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if CODE_EXTS.contains(&ext.as_str()) {
                    files.push(path);
                    if files.len() >= 24 {
                        break;
                    }
                }
            }
        }
    }
    files.sort();

    let mut lines_out = Vec::new();
    let mut used_chars = 0usize;
    for file_path in files {
        if used_chars >= max_chars {
            break;
        }
        let rel = file_path
            .strip_prefix(workspace)
            .unwrap_or(&file_path)
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(content) = std::fs::read_to_string(&file_path) else {
            continue;
        };
        let mut symbols = Vec::new();
        for (idx, raw_line) in content.lines().enumerate() {
            if symbols.len() >= 10 {
                break;
            }
            let trimmed = raw_line.trim();
            if let Some(sym) = extract_code_symbol_signature(trimmed) {
                symbols.push(format!("{sym}@L{}", idx + 1));
            }
        }
        let entry_line = if symbols.is_empty() {
            let line_count = content.lines().count();
            format!("- `{rel}` ({line_count}L)")
        } else {
            format!("- `{rel}`: {}", symbols.join(", "))
        };
        if used_chars + entry_line.len() + 1 > max_chars {
            break;
        }
        used_chars += entry_line.len() + 1;
        lines_out.push(entry_line);
    }

    lines_out.join("\n")
}

fn extract_code_symbol_signature(trimmed: &str) -> Option<String> {
    let prefixes = [
        ("pub async fn ", "fn "),
        ("pub fn ", "fn "),
        ("pub struct ", "struct "),
        ("pub enum ", "enum "),
        ("pub trait ", "trait "),
        ("export async function ", "fn "),
        ("export default function ", "fn "),
        ("export function ", "fn "),
        ("export class ", "class "),
        ("async def ", "def "),
        ("def ", "def "),
        ("class ", "class "),
        ("func ", "func "),
    ];
    for (pat, label) in prefixes {
        if let Some(rest) = trimmed.strip_prefix(pat) {
            let ident: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !ident.is_empty() && ident != "new" && ident != "default" {
                return Some(format!("{label}{ident}"));
            }
        }
    }
    None
}

/// Initializes `<workspace>/MASHFLOW.md` with detected stack, structure, symbol map, and conventions (#7 `/init`).
pub fn init_project_memory(workspace: &Path) -> Result<PathBuf, String> {
    let path = workspace.join(PROJECT_MEMORY_FILE);
    let stack = detect_workspace_stack(workspace);
    let branch = detect_git_branch(workspace);
    let mut top_entries = Vec::new();
    if let Ok(rd) = std::fs::read_dir(workspace) {
        for entry in rd.filter_map(Result::ok).take(30) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with('.') {
                top_entries.push(if entry.path().is_dir() {
                    format!("`{name}/`")
                } else {
                    format!("`{name}`")
                });
            }
        }
    }
    top_entries.sort();
    let repo_map = build_workspace_repo_map(workspace, 1_400);
    let repo_map_section = if repo_map.is_empty() {
        String::new()
    } else {
        format!("\n## 2. Index Automatique des Fichiers & Symboles\n{repo_map}\n")
    };
    let content = format!(
        "# MASHFLOW — Mémoire & Instructions du Projet\n\n\
## 1. Aperçu Technique\n\
- **Dossier Workspace** : `{}`\n\
- **Stack détectée** : {}\n\
- **Branche Git** : `{}`\n\
- **Structure racine** : {}\n\
{}\n\
## 3. Conventions & Architecture\n\
- Préserver le style et l'architecture existante des fichiers modifiés.\n\
- Privilégier les modifications atomiques (`edit_file`, `multi_edit`, `apply_patch`).\n\n\
## 4. Règles & Préférences Apprises (`/learn`)\n\
- Toujours répondre dans la langue de l'utilisateur.\n",
        workspace.display(),
        stack,
        branch,
        if top_entries.is_empty() {
            "(vide)".to_string()
        } else {
            top_entries.join(", ")
        },
        repo_map_section
    );
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Appends a persistent rule to `<workspace>/MASHFLOW.md` (#7 `/learn`).
pub fn append_project_memory(workspace: &Path, rule: &str) -> Result<PathBuf, String> {
    let path = project_memory_path(workspace);
    if !path.exists() {
        let _ = init_project_memory(workspace);
    }
    let mut text = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        "# MASHFLOW — Mémoire & Instructions du Projet\n\n## Règles & Préférences Apprises (`/learn`)\n"
            .to_string()
    });
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("- {}\n", rule.trim()));
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct SubagentChatEntry {
    pub kind: String,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub timestamp: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SubagentStatus {
    pub id: String,
    pub conv_id: String,
    #[serde(default)]
    pub name: String,
    pub role: String,
    pub mode: String,
    pub status: String,
    pub last_step: String,
    #[serde(default)]
    pub messages: Vec<SubagentChatEntry>,
}

/// Lightweight summary of a sub-agent without cloning its `messages` history on every GUI frame.
#[derive(Clone, Debug)]
pub struct SubagentSummary {
    pub id: String,
    pub conv_id: String,
    pub name: String,
    pub role: String,
    pub mode: String,
    pub status: String,
    pub last_step: String,
    pub message_count: usize,
}

const SUBAGENT_NAMES_POOL: &[&str] = &[
    "Camille", "Lucas", "Léa", "Hugo", "Chloé", "Nathan", "Emma", "Gabriel", "Jade", "Arthur",
    "Louise", "Jules", "Alice", "Raphaël", "Lina", "Maël", "Mila", "Louis", "Ambre", "Noah",
    "Rose", "Adam", "Anna", "Léo", "Elena", "Paul", "Inès", "Sacha", "Sarah", "Victor", "Zoé",
    "Théo", "Clara", "Maxime", "Eva", "Tom", "Manon", "Yanis", "Juliette", "Enzo",
];

pub fn default_subagent_name(index: usize, explicit_name: &str, role: &str) -> String {
    let trimmed = explicit_name.trim();
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    let base = SUBAGENT_NAMES_POOL[index % SUBAGENT_NAMES_POOL.len()];
    let role_trim = role.trim();
    if role_trim.is_empty() || role_trim.eq_ignore_ascii_case("Sub-Agent") {
        format!("{base} #{}", index + 1)
    } else {
        format!("{base} #{} · {role_trim}", index + 1)
    }
}

fn subagent_now_hm() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

struct SubagentStore {
    list: Vec<SubagentStatus>,
    loaded_convs: HashSet<String>,
}

static SUBAGENTS: std::sync::OnceLock<std::sync::Mutex<SubagentStore>> =
    std::sync::OnceLock::new();

fn subagents_lock() -> &'static std::sync::Mutex<SubagentStore> {
    SUBAGENTS.get_or_init(|| {
        std::sync::Mutex::new(SubagentStore {
            list: Vec::new(),
            loaded_convs: HashSet::new(),
        })
    })
}

fn subagents_disk_path(conv_id: &str) -> PathBuf {
    store::data_dir()
        .join("dev_conversations")
        .join(conv_id)
        .join("subagents.json")
}

fn persist_conv_subagents_locked(list: &[SubagentStatus], conv_id: &str) {
    let path = subagents_disk_path(conv_id);
    if let Some(parent) = path.parent() {
        if parent.is_dir() {
            let conv_items: Vec<&SubagentStatus> =
                list.iter().filter(|s| s.conv_id == conv_id).collect();
            if let Ok(json_text) = serde_json::to_string_pretty(&conv_items) {
                let _ = std::fs::write(&path, json_text);
            }
        }
    }
}

fn ensure_conv_subagents_loaded(store: &mut SubagentStore, conv_id: &str) {
    if store.loaded_convs.contains(conv_id) {
        return;
    }
    store.loaded_convs.insert(conv_id.to_string());
    let path = subagents_disk_path(conv_id);
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(saved) = serde_json::from_str::<Vec<SubagentStatus>>(&raw) {
            for item in saved {
                if !store.list.iter().any(|existing| existing.id == item.id) {
                    store.list.push(item);
                }
            }
        }
    }
}

pub fn list_subagents(conv_id: &str) -> Vec<SubagentStatus> {
    subagents_lock()
        .lock()
        .map(|mut store| {
            ensure_conv_subagents_loaded(&mut store, conv_id);
            store
                .list
                .iter()
                .filter(|s| s.conv_id == conv_id)
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

pub fn list_subagent_summaries(conv_id: &str) -> Vec<SubagentSummary> {
    subagents_lock()
        .lock()
        .map(|mut store| {
            ensure_conv_subagents_loaded(&mut store, conv_id);
            store
                .list
                .iter()
                .filter(|s| s.conv_id == conv_id)
                .map(|s| SubagentSummary {
                    id: s.id.clone(),
                    conv_id: s.conv_id.clone(),
                    name: s.name.clone(),
                    role: s.role.clone(),
                    mode: s.mode.clone(),
                    status: s.status.clone(),
                    last_step: s.last_step.clone(),
                    message_count: s.messages.len(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn get_subagent(conv_id: &str, sub_id: &str) -> Option<SubagentStatus> {
    subagents_lock()
        .lock()
        .ok()
        .and_then(|mut store| {
            ensure_conv_subagents_loaded(&mut store, conv_id);
            store
                .list
                .iter()
                .find(|s| s.id == sub_id)
                .cloned()
        })
}

pub fn upsert_subagent(mut status: SubagentStatus) {
    if status.name.trim().is_empty() {
        status.name = default_subagent_name(0, "", &status.role);
    }
    for m in &mut status.messages {
        if m.text.chars().count() > 4_000 {
            let head: String = m.text.chars().take(4_000).collect();
            m.text = format!("{head}\n... [truncated]");
        }
    }
    if let Ok(mut store) = subagents_lock().lock() {
        ensure_conv_subagents_loaded(&mut store, &status.conv_id);
        let conv_id = status.conv_id.clone();
        if let Some(existing) = store.list.iter_mut().find(|s| s.id == status.id) {
            if status.messages.is_empty() && !existing.messages.is_empty() {
                status.messages = existing.messages.clone();
            }
            *existing = status;
        } else {
            store.list.push(status);
        }
        persist_conv_subagents_locked(&store.list, &conv_id);
    }
}

pub fn record_subagent_event(
    sub_id: &str,
    status: Option<&str>,
    last_step: Option<String>,
    entry: Option<SubagentChatEntry>,
) {
    if let Ok(mut store) = subagents_lock().lock() {
        let mut conv_id_to_save = None;
        if let Some(existing) = store.list.iter_mut().find(|s| s.id == sub_id) {
            if let Some(st) = status {
                existing.status = st.to_string();
            }
            if let Some(step) = last_step {
                existing.last_step = step;
            }
            if let Some(mut e) = entry {
                if e.text.chars().count() > 4_000 {
                    let head: String = e.text.chars().take(4_000).collect();
                    e.text = format!("{head}\n... [truncated]");
                }
                existing.messages.push(e);
                if existing.messages.len() > 80 {
                    let drain_n = existing.messages.len() - 80;
                    existing.messages.drain(1..=drain_n);
                }
            }
            conv_id_to_save = Some(existing.conv_id.clone());
        }
        if let Some(cid) = conv_id_to_save {
            persist_conv_subagents_locked(&store.list, &cid);
        }
    }
}

pub fn is_subagent_id(id: &str) -> bool {
    subagents_lock()
        .lock()
        .map(|store| store.list.iter().any(|s| s.id == id))
        .unwrap_or(false)
}

/// Sends a direct follow-up message to an existing sub-agent from the Sub-Agents panel composer
/// and executes its turn asynchronously in the background.
pub fn spawn_subagent_followup(
    conv_id: String,
    sub_id: String,
    prompt: String,
    workspace: PathBuf,
    config: LlmConfig,
    prefs: Prefs,
    cancel: Arc<AtomicBool>,
    notify: impl Fn(EngineMsg) + Send + Sync + 'static,
) {
    let existing = get_subagent(&conv_id, &sub_id);
    let name = existing
        .as_ref()
        .map(|s| s.name.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Sub-Agent".to_string());
    let role = existing
        .as_ref()
        .map(|s| s.role.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Sub-Agent".to_string());
    let mode = existing
        .as_ref()
        .map(|s| s.mode.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "code".to_string());
    let prior_entries = existing.map(|s| s.messages).unwrap_or_default();

    let _ = store::append_event(
        &sub_id,
        json!({
            "kind": "MessageEvent",
            "source": "user",
            "llm_message": {"role": "user", "content": text_block(&prompt)},
        }),
    );
    store::set_status(&sub_id, "running");
    record_subagent_event(
        &sub_id,
        Some("running"),
        Some("Démarrage...".to_string()),
        Some(SubagentChatEntry {
            kind: "user".to_string(),
            title: "Message from Parent Agent".to_string(),
            text: prompt.clone(),
            timestamp: subagent_now_hm(),
        }),
    );
    notify(EngineMsg::Changed(sub_id.clone()));
    notify(EngineMsg::Changed(conv_id.clone()));

    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let workspace = tools::coerce_windows_drive_root(&workspace);
            let (base_url, api_key, model) = resolve_tier_endpoint(&config, &prefs, "balanced");
            let sub_provider = crate::providers::provider_for_base_url(&base_url).unwrap_or("");
            let disabled_tools = prefs.disabled_tools.clone();
            let sub_tool_defs: Vec<Value> = tools::definitions()
                .into_iter()
                .filter(|t| {
                    let n = t["function"]["name"].as_str().unwrap_or("");
                    n != "spawn_subagent"
                        && n != "ask_user_question"
                        && n != "create_extension"
                        && n != "project_memory"
                        && !disabled_tools.iter().any(|d| d.eq_ignore_ascii_case(n))
                })
                .collect();

            let sub_effort = prefs.reasoning_effort.clone();
            let sys = subagent_system_prompt(&name, &role, &workspace, &mode, &sub_effort);
            let mut msgs = vec![json!({"role": "system", "content": sys})];
            for entry in prior_entries.iter().rev().take(12).rev() {
                match entry.kind.as_str() {
                    "user" => msgs.push(json!({"role": "user", "content": entry.text})),
                    "assistant" => msgs.push(json!({"role": "assistant", "content": entry.text})),
                    _ => {}
                }
            }
            msgs.push(json!({"role": "user", "content": prompt}));

            let mut policy = ToolPolicy::default();
            policy.block_dangerous_commands = prefs.block_dangerous_commands;
            policy.restrict_to_workspace = prefs.restrict_to_workspace;
            policy.custom_secrets = prefs.custom_secrets.clone();
            policy.git_user_name = prefs.git_user_name.clone();
            policy.git_user_email = prefs.git_user_email.clone();
            policy.max_command_timeout_secs =
                store::load_director_state(&conv_id).command_timeout_secs;
            policy.extra_folders = store::read_extra_folders(&conv_id)
                .into_iter()
                .chain(store::read_extra_folders(&sub_id))
                .map(PathBuf::from)
                .collect();

            let mut had_err = false;
            let mut step = 0usize;
            let mut sub_recent_calls: Vec<(String, String, bool)> = Vec::new();
            let sub_director = store::load_director_state(&conv_id);

            loop {
                if cancel.load(Ordering::Relaxed) {
                    record_subagent_event(
                        &sub_id,
                        Some("error"),
                        Some("Interrompu".to_string()),
                        Some(SubagentChatEntry {
                            kind: "error".to_string(),
                            title: "Exécution interrompue".to_string(),
                            text: "[Cancelled]".to_string(),
                            timestamp: subagent_now_hm(),
                        }),
                    );
                    had_err = true;
                    break;
                }
                let sub_prov_id = if sub_provider.is_empty() {
                    config.info().id
                } else {
                    sub_provider
                };
                llm::ensure_model_limits_probed(sub_prov_id, &base_url, &api_key, &model);
                let sub_ctx_limit = config.context_limit_for(sub_prov_id, &model);
                let sub_input_budget = compute_safe_input_budget(sub_ctx_limit, &sub_effort);
                fit_messages_to_context_budget(&mut msgs, &sub_tool_defs, sub_input_budget);

                let mut streamed_text = String::new();
                let mut streamed_reason = String::new();
                let mut overflow_recovered = false;
                let comp = loop {
                    streamed_text.clear();
                    streamed_reason.clear();
                    let res = {
                        let mut on_text = |chunk: &str| {
                            streamed_text.push_str(chunk);
                            notify(EngineMsg::Stream(sub_id.clone(), chunk.to_string()));
                        };
                        let mut on_reason = |chunk: &str| {
                            streamed_reason.push_str(chunk);
                            notify(EngineMsg::Reasoning(sub_id.clone(), chunk.to_string()));
                        };
                        llm::complete_streaming_with_effort(
                            &base_url,
                            &api_key,
                            &model,
                            &msgs,
                            &sub_tool_defs,
                            &sub_effort,
                            &cancel,
                            &mut on_text,
                            &mut on_reason,
                        )
                    };
                    match res {
                        Ok(c) => break c,
                        Err(e)
                            if !overflow_recovered
                                && e != "cancelled"
                                && llm::is_context_overflow_error(&e) =>
                        {
                            overflow_recovered = true;
                            if let Some(learned) = llm::extract_context_limit_from_error(&e) {
                                crate::providers::record_runtime_context_limit(
                                    sub_prov_id,
                                    &model,
                                    learned,
                                );
                            }
                            let known_ctx = llm::extract_context_limit_from_error(&e)
                                .unwrap_or(sub_ctx_limit);
                            let cur_est = llm::estimate_request_tokens(&msgs, &sub_tool_defs);
                            let retry_budget = compute_safe_input_budget(known_ctx, "low")
                                .min((cur_est.saturating_mul(65)) / 100)
                                .max(1_024);
                            fit_messages_to_context_budget(&mut msgs, &sub_tool_defs, retry_budget);
                            if !streamed_text.is_empty() {
                                notify(EngineMsg::Stream(sub_id.clone(), String::new()));
                            }
                            if !streamed_reason.is_empty() {
                                notify(EngineMsg::Reasoning(sub_id.clone(), String::new()));
                            }
                            continue;
                        }
                        Err(e) => {
                            had_err = true;
                            let err_text = format!("Sub-agent LLM error: {e}");
                            record_subagent_event(
                                &sub_id,
                                Some("error"),
                                Some("Erreur LLM".to_string()),
                                Some(SubagentChatEntry {
                                    kind: "error".to_string(),
                                    title: "Erreur LLM".to_string(),
                                    text: err_text,
                                    timestamp: subagent_now_hm(),
                                }),
                            );
                            break llm::Completion::default();
                        }
                    }
                };
                if had_err {
                    break;
                }
                if !streamed_text.is_empty() {
                    notify(EngineMsg::Stream(sub_id.clone(), String::new()));
                }
                if !streamed_reason.is_empty() {
                    notify(EngineMsg::Reasoning(sub_id.clone(), String::new()));
                }
                if let Some(u) = &comp.usage {
                    let served_model = comp
                        .model
                        .clone()
                        .filter(|m| !m.trim().is_empty())
                        .unwrap_or_else(|| model.clone());
                    store::add_usage_with_model(&conv_id, u, &served_model, sub_provider);
                    store::add_usage_with_model(&sub_id, u, &served_model, sub_provider);
                }
                if !comp.reasoning.trim().is_empty() {
                    record_subagent_event(
                        &sub_id,
                        Some("running"),
                        Some("Réflexion...".to_string()),
                        Some(SubagentChatEntry {
                            kind: "reasoning".to_string(),
                            title: "Réflexion".to_string(),
                            text: comp.reasoning.trim().to_string(),
                            timestamp: subagent_now_hm(),
                        }),
                    );
                }
                if comp.tool_calls.is_empty() {
                    if !comp.text.trim().is_empty() {
                        record_subagent_event(
                            &sub_id,
                            Some("running"),
                            Some("Réponse finale...".to_string()),
                            Some(SubagentChatEntry {
                                kind: "assistant".to_string(),
                                title: "Rapport".to_string(),
                                text: comp.text.trim().to_string(),
                                timestamp: subagent_now_hm(),
                            }),
                        );
                        let _ = store::append_event(
                            &sub_id,
                            json!({
                                "kind": "MessageEvent",
                                "source": "agent",
                                "llm_message": {"role": "assistant", "content": text_block(&comp.text)},
                            }),
                        );
                    }
                    break;
                }
                let tc_json: Vec<Value> = comp
                    .tool_calls
                    .iter()
                    .enumerate()
                    .map(|(i, tc)| {
                        let cid = if tc.id.is_empty() {
                            format!("subf_{step}_{i}")
                        } else {
                            tc.id.clone()
                        };
                        let args_fixed = if serde_json::from_str::<Value>(&tc.arguments).is_ok() {
                            tc.arguments.clone()
                        } else {
                            llm::repair_truncated_json_arguments(&tc.arguments)
                        };
                        json!({
                            "id": cid,
                            "type": "function",
                            "function": {"name": tc.name, "arguments": args_fixed}
                        })
                    })
                    .collect();
                msgs.push(json!({
                    "role": "assistant",
                    "content": if comp.text.trim().is_empty() { Value::Null } else { json!(comp.text) },
                    "reasoning_content": comp.reasoning,
                    "tool_calls": tc_json,
                }));

                let mut finished_now = false;
                for (i, tc) in comp.tool_calls.iter().enumerate() {
                    let cid = if tc.id.is_empty() {
                        format!("subf_{step}_{i}")
                    } else {
                        tc.id.clone()
                    };
                    let fixed_args_str = if serde_json::from_str::<Value>(&tc.arguments).is_ok() {
                        tc.arguments.clone()
                    } else {
                        llm::repair_truncated_json_arguments(&tc.arguments)
                    };
                    let parsed =
                        serde_json::from_str::<Value>(&fixed_args_str).unwrap_or_else(|_| json!({}));
                    if tc.name == "finish" {
                        let finish_output = parsed
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or(&comp.text)
                            .to_string();
                        record_subagent_event(
                            &sub_id,
                            Some("running"),
                            Some("Finalisation...".to_string()),
                            Some(SubagentChatEntry {
                                kind: "assistant".to_string(),
                                title: "Conclusion".to_string(),
                                text: finish_output.trim().to_string(),
                                timestamp: subagent_now_hm(),
                            }),
                        );
                        let _ = store::append_event(
                            &sub_id,
                            json!({
                                "kind": "MessageEvent",
                                "source": "agent",
                                "llm_message": {"role": "assistant", "content": text_block(&finish_output)},
                            }),
                        );
                        finished_now = true;
                        break;
                    }
                    record_subagent_event(
                        &sub_id,
                        Some("running"),
                        Some(format!("Outil : {}", tc.name)),
                        Some(SubagentChatEntry {
                            kind: "action".to_string(),
                            title: format!("Outil · {}", tc.name),
                            text: fixed_args_str.clone(),
                            timestamp: subagent_now_hm(),
                        }),
                    );
                    notify(EngineMsg::Changed(sub_id.clone()));
                    notify(EngineMsg::Changed(conv_id.clone()));

                    let res = if let Some(block_msg) = director_check_before_tool(
                        &conv_id,
                        &sub_director,
                        &tc.name,
                        &parsed,
                        &sub_recent_calls,
                    ) {
                        tools::ToolResult {
                            text: block_msg,
                            is_error: true,
                        }
                    } else {
                        tools::execute_with_policy(
                            &tc.name,
                            &parsed,
                            &workspace,
                            &cancel,
                            &policy,
                        )
                    };
                    sub_recent_calls.push((tc.name.clone(), parsed.to_string(), res.is_error));
                    record_subagent_event(
                        &sub_id,
                        Some("running"),
                        Some(format!("Résultat : {}", tc.name)),
                        Some(SubagentChatEntry {
                            kind: if res.is_error {
                                "error".to_string()
                            } else {
                                "observation".to_string()
                            },
                            title: format!("Résultat · {}", tc.name),
                            text: res.text.clone(),
                            timestamp: subagent_now_hm(),
                        }),
                    );
                    notify(EngineMsg::Changed(sub_id.clone()));
                    notify(EngineMsg::Changed(conv_id.clone()));

                    msgs.push(json!({
                        "role": "tool",
                        "tool_call_id": cid,
                        "content": res.text,
                    }));
                }
                compact_subagent_messages(&mut msgs);
                step += 1;
                if finished_now || step >= 20 {
                    break;
                }
            }

            let final_status = if had_err { "error" } else { "finished" };
            store::set_status(&sub_id, final_status);
            record_subagent_event(
                &sub_id,
                Some(final_status),
                Some(if had_err {
                    "Erreur".to_string()
                } else {
                    "Terminé ✓".to_string()
                }),
                None,
            );
            notify(EngineMsg::Changed(sub_id.clone()));
            notify(EngineMsg::Done(sub_id.clone()));
            notify(EngineMsg::Changed(conv_id.clone()));
        }));
        if let Err(payload) = result {
            let panic_msg = extract_panic_message(payload.as_ref());
            let err_text = format!("Internal sub-agent thread panic: {panic_msg}");
            let _ = store::append_event(
                &sub_id,
                json!({
                    "kind": "AgentErrorEvent",
                    "source": "agent",
                    "error": err_text,
                }),
            );
            store::set_status(&sub_id, "error");
            record_subagent_event(
                &sub_id,
                Some("error"),
                Some("Erreur interne".to_string()),
                Some(SubagentChatEntry {
                    kind: "error".to_string(),
                    title: "Erreur interne".to_string(),
                    text: err_text,
                    timestamp: subagent_now_hm(),
                }),
            );
            notify(EngineMsg::Changed(sub_id.clone()));
            notify(EngineMsg::Done(sub_id));
            notify(EngineMsg::Changed(conv_id));
        }
    });
}

fn compact_subagent_messages(msgs: &mut [Value]) {
    const SUB_EPOCH_STRIDE: usize = 4;
    let sub_msg_len = msgs.len();
    let sub_boundary = (sub_msg_len.saturating_sub(4) / SUB_EPOCH_STRIDE) * SUB_EPOCH_STRIDE;
    for (m_idx, m) in msgs.iter_mut().enumerate() {
        if m_idx < sub_boundary {
            let role = m.get("role").and_then(Value::as_str).unwrap_or("");
            if role == "tool" {
                if let Some(txt) = m.get("content").and_then(Value::as_str) {
                    if txt.chars().count() > 600 {
                        let head: String = txt.chars().take(600).collect();
                        m["content"] = json!(format!("{head}\n... [compacted]"));
                    }
                }
            } else if role == "assistant" {
                if let Some(obj) = m.as_object_mut() {
                    obj.remove("reasoning_content");
                }
            }
        }
    }
}

fn spawn_subagent_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "spawn_subagent",
            "description": "Spawn focused autonomous sub-agents in parallel for independent subtasks (research, audit, debugging, or parallel module edits). Give each sub-agent a `name` and `role`.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "role": {"type": "string"},
                    "prompt": {"type": "string"},
                    "mode": {"type": "string"},
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": {"type": "string"},
                                "role": {"type": "string"},
                                "prompt": {"type": "string"},
                                "mode": {"type": "string"}
                            },
                            "required": ["role", "prompt"]
                        }
                    }
                }
            }
        }
    })
}

pub fn system_prompt_with_prefs(workspace: &Path, prefs: &Prefs) -> String {
    let mut prompt = if prefs.custom_system_prompt.trim().is_empty() {
        system_prompt(workspace)
    } else {
        let raw = prefs
            .custom_system_prompt
            .replace("{workspace}", &workspace.display().to_string())
            .replace("{dir}", &workspace.display().to_string());
        if raw.contains(&workspace.display().to_string()) {
            raw
        } else {
            format!("{raw}\n\nWorkspace directory: {}", workspace.display())
        }
    };

    prompt.push_str("\n\n");
    prompt.push_str(mode_system_prompt(&prefs.agent_mode));
    prompt.push_str("\n\n");
    prompt.push_str(reasoning_effort_system_prompt(&prefs.reasoning_effort));

    if let Some(profile) = prefs
        .agent_profiles
        .iter()
        .find(|p| p.id == prefs.active_profile_id)
    {
        if !profile.system_prompt.trim().is_empty() {
            prompt.push_str(&format!(
                "\n\n<active_profile name=\"{}\">\n{}\n</active_profile>",
                profile.name,
                profile.system_prompt.trim()
            ));
        }
    }

    prompt.push_str(&load_project_memory(workspace));

    if !prefs.global_instructions.trim().is_empty() {
        prompt.push_str(&format!(
            "\n\n<user_preferences>\n{}\n</user_preferences>",
            prefs.global_instructions.trim()
        ));
    }

    prompt
}

/// Builds the 5-layer Adaptive System Prompt tailored to the workspace, active MCP servers, matched skills, and security guardrails.
pub fn adaptive_system_prompt(
    workspace: &Path,
    prefs: &Prefs,
    skills: &[crate::skills::Skill],
    mcp_tools: &[crate::mcp::McpTool],
    active_skill_names: &[String],
    force_critic: bool,
) -> String {
    if !prefs.adaptive_prompt_enabled {
        let mut fallback = system_prompt_with_prefs(workspace, prefs);
        fallback.push_str(&crate::skills::prompt_section(skills));
        return fallback;
    }

    let os = if cfg!(windows) { "Windows" } else { "Unix" };
    let shell = if cfg!(windows) { "PowerShell" } else { "sh" };
    let stack = detect_workspace_stack(workspace);
    let branch = detect_git_branch(workspace);

    let core_identity = if prefs.custom_system_prompt.trim().is_empty() {
        "You are MashFlow, an autonomous software engineering agent. Solve the user's request with precision, safety, and minimal iterations. Always respond in the user's language and call `finish` when done.".to_string()
    } else {
        prefs
            .custom_system_prompt
            .replace("{workspace}", &workspace.display().to_string())
            .replace("{dir}", &workspace.display().to_string())
    };

    let mut out = format!(
        "<identity>\n{core_identity}\n</identity>\n\n\
{}\n\n\
{}\n\n\
<environment>\n\
- OS: {os} (Shell: {shell}) | Workspace: {dir} | Stack: {stack} | Branch: {branch}\n\
</environment>\n\n\
<tool_routing_policy>\n\
1. Explore: Use `<repo_symbol_map>`, `glob`, `grep`, and `read_file` (`start_line`/`end_line`); batch tool calls in one turn.\n\
2. Edit: Use `edit_file`, `multi_edit`, `apply_patch`, or `write_file` (syntax & delimiter checks run automatically after each write; do not re-read files just to verify syntax).\n\
3. Sub-Agents (`spawn_subagent`): Use only for genuinely parallel subtasks across distinct modules.\n\
4. Memory & Extensions: `project_memory` (`MASHFLOW.md`), `create_extension` (Skill/MCP/Plugin), `ask_user_question` (2..5 `options` when ambiguous).\n\
5. Execution & UI: `terminal` for build/test/git (NEVER open an external terminal window via `Start-Process`/`start`/`cmd /c start`/`wt.exe`, and NEVER repeat the same compilation command with minor flag changes if no source file was edited in between); `browser` for web UI (`$env:MASHFLOW_BROWSER_PATH` / `MashFlow.exe`, never `msedge.exe`).",
        mode_system_prompt(&prefs.agent_mode),
        reasoning_effort_system_prompt(&prefs.reasoning_effort),
        dir = workspace.display(),
    );

    if !mcp_tools.is_empty() {
        let mut by_server: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        for t in mcp_tools {
            by_server
                .entry(t.server.clone())
                .or_default()
                .push(format!("mcp__{}__{}", t.server, t.name));
        }
        out.push_str("\n6. Connected MCP Servers:");
        for (srv, list) in by_server {
            let preview: Vec<&str> = list.iter().take(6).map(String::as_str).collect();
            let suffix = if list.len() > 6 { ", ..." } else { "" };
            out.push_str(&format!(
                "\n   - `{srv}` ({}): {}{suffix}",
                list.len(),
                preview.join(", ")
            ));
        }
    }
    out.push_str("\n</tool_routing_policy>");

    if let Some(profile) = prefs
        .agent_profiles
        .iter()
        .find(|p| p.id == prefs.active_profile_id)
    {
        if !profile.system_prompt.trim().is_empty() {
            out.push_str(&format!(
                "\n\n<active_profile name=\"{}\">\n{}\n</active_profile>",
                profile.name,
                profile.system_prompt.trim()
            ));
        }
    }

    let project_mem = load_project_memory(workspace);
    out.push_str(&project_mem);
    if !project_mem.contains("Index Automatique des Fichiers & Symboles") {
        let repo_map = build_workspace_repo_map(workspace, 450);
        if !repo_map.is_empty() {
            out.push_str(&format!(
                "\n\n<repo_symbol_map>\n{repo_map}\n</repo_symbol_map>"
            ));
        }
    }

    out.push_str(&crate::skills::adaptive_skills_section(
        skills,
        active_skill_names,
    ));

    out.push_str("\n\n<verification_and_security>");
    if prefs.restrict_to_workspace {
        out.push_str(&format!(
            "\n- WORKSPACE SANDBOX: Stay strictly inside `{}` and never spawn an external terminal outside the VM.",
            workspace.display()
        ));
    }
    if prefs.block_dangerous_commands {
        out.push_str("\n- SAFETY: Never run destructive commands or hardcode secrets (automated 5,000+ rule SAST review runs before `finish`).");
    }
    if prefs.critic_enabled || force_critic || prefs.iterative_refinement {
        out.push_str("\n- VERIFICATION: Run build/test checks once after code edits; do not re-run identical or slightly tweaked build commands without modifying code first.");
    }
    out.push_str("\n</verification_and_security>");

    if !prefs.global_instructions.trim().is_empty() {
        out.push_str(&format!(
            "\n\n<user_preferences>\n{}\n</user_preferences>",
            prefs.global_instructions.trim()
        ));
    }

    out
}

fn message_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn kind(event: &Value) -> &str {
    event.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn call_id(event: &Value) -> Option<String> {
    event
        .get("tool_call")
        .and_then(|call| call.get("id"))
        .or_else(|| event.get("tool_call_id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// Converts stored events into OpenAI chat messages using default condenser parameters.
#[cfg(test)]
pub fn build_messages(events: &[Value], system: &str) -> Vec<Value> {
    build_messages_with_options(events, system, true, KEEP_FULL_TAIL, OLD_TOOL_OUTPUT_CHARS)
}

/// Converts stored events into OpenAI chat messages with configurable condenser settings.
pub fn build_messages_with_options(
    events: &[Value],
    system: &str,
    condenser_enabled: bool,
    keep_full_tail: usize,
    old_tool_output_chars: usize,
) -> Vec<Value> {
    let mut results: HashMap<String, String> = HashMap::new();
    for event in events {
        match kind(event) {
            "ObservationEvent" => {
                if let Some(id) = call_id(event) {
                    let content = event
                        .get("observation")
                        .and_then(|o| o.get("content"))
                        .map(message_text)
                        .unwrap_or_default();
                    results.insert(id, content);
                }
            }
            "AgentErrorEvent" => {
                if let (Some(id), Some(error)) =
                    (call_id(event), event.get("error").and_then(Value::as_str))
                {
                    results.insert(id, error.to_string());
                }
            }
            _ => {}
        }
    }

    // Only inject the base64 visual screenshot for the single most recent browser action
    // in the tail, preventing 3-4 duplicate 1280x800 PNG payloads from stacking in context.
    let last_image_event_idx = events.iter().rposition(|ev| {
        kind(ev) == "ActionEvent"
            && call_id(ev)
                .and_then(|cid| results.get(&cid))
                .is_some_and(|out| out.contains("[Image: "))
    });

    let mut messages = vec![json!({"role": "system", "content": system})];
    let mut handled: HashSet<String> = HashSet::new();
    for (index, event) in events.iter().enumerate() {
        match kind(event) {
            "MessageEvent" => {
                let Some(message) = event.get("llm_message") else {
                    continue;
                };
                let text = message_text(message.get("content").unwrap_or(&Value::Null));
                if text.trim().is_empty() {
                    continue;
                }
                let role = if message.get("role").and_then(Value::as_str) == Some("user") {
                    "user"
                } else {
                    "assistant"
                };
                let content_val = if role == "user" && text.contains("[Image: ") {
                    build_user_content_with_images(&text)
                } else {
                    json!(text)
                };
                let mut msg = json!({"role": role, "content": content_val});
                if role == "assistant" {
                    if let Some(rc) = event.get("reasoning_content").and_then(Value::as_str) {
                        msg["reasoning_content"] = json!(rc);
                    }
                }
                messages.push(msg);
            }
            "ActionEvent" => {
                let event_id = event.get("id").and_then(Value::as_str).unwrap_or("");
                if handled.contains(event_id) {
                    continue;
                }
                let response_id = event
                    .get("llm_response_id")
                    .and_then(Value::as_str)
                    .filter(|r| !r.is_empty());
                let group: Vec<&Value> = events[index..]
                    .iter()
                    .filter(|candidate| {
                        kind(candidate) == "ActionEvent"
                            && match response_id {
                                Some(r) => {
                                    candidate.get("llm_response_id").and_then(Value::as_str)
                                        == Some(r)
                                }
                                None => std::ptr::eq(*candidate, event),
                            }
                    })
                    .collect();
                let mut calls = Vec::new();
                for action in &group {
                    if let Some(id) = action.get("id").and_then(Value::as_str) {
                        handled.insert(id.to_string());
                    }
                    let (Some(call), Some(id)) = (action.get("tool_call"), call_id(action)) else {
                        continue;
                    };
                    let name = call.get("name").and_then(Value::as_str).unwrap_or("");
                    let arguments = call.get("arguments").and_then(Value::as_str).unwrap_or("{}");
                    calls.push((id, name.to_string(), arguments.to_string()));
                }
                if calls.is_empty() {
                    continue;
                }
                let thought = event
                    .get("thought")
                    .map(message_text)
                    .filter(|text| !text.trim().is_empty());
                let mut assistant_msg = json!({
                    "role": "assistant",
                    "content": thought,
                    "tool_calls": calls.iter().map(|(id, name, arguments)| json!({
                        "id": id,
                        "type": "function",
                        "function": {"name": name, "arguments": arguments},
                    })).collect::<Vec<_>>(),
                });
                if let Some(rc) = event.get("reasoning_content").and_then(Value::as_str) {
                    assistant_msg["reasoning_content"] = json!(rc);
                }
                messages.push(assistant_msg);
                let mut latest_tool_images = Vec::new();
                let is_latest_image_turn =
                    Some(index) == last_image_event_idx && index + 4 >= events.len();
                for (id, _, _) in &calls {
                    let output = results
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| "(no output)".to_string());
                    if is_latest_image_turn && output.contains("[Image: ") {
                        for line in output.lines() {
                            if line.trim().starts_with("[Image: ") && line.trim().ends_with(']') {
                                latest_tool_images.push(line.trim().to_string());
                            }
                        }
                    }
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": output}));
                }
                if !latest_tool_images.is_empty() {
                    if let Some(last_img) = latest_tool_images.last() {
                        let img_text = format!("[Visual Browser Screenshot]\n{last_img}");
                        let content_val = build_user_content_with_images(&img_text);
                        if content_val.is_array() {
                            messages.push(json!({"role": "user", "content": content_val}));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let last_user_idx = messages
        .iter()
        .rposition(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        .unwrap_or(0);
    for (idx, message) in messages.iter_mut().enumerate() {
        if idx < last_user_idx && message.get("role").and_then(Value::as_str) == Some("assistant") {
            if let Some(obj) = message.as_object_mut() {
                obj.remove("reasoning_content");
            }
        }
    }

    if condenser_enabled {
        // Epoch-aligned compaction boundary (`CACHE_EPOCH_STRIDE = 8`) so historical tool messages
        // do NOT change truncation size on every single step, preserving LLM KV Prompt Cache hits.
        const CACHE_EPOCH_STRIDE: usize = 8;
        let keep_tail = keep_full_tail.clamp(4, 10);
        let max_chars = old_tool_output_chars.clamp(200, 1_200);
        let msg_len = messages.len();
        let boundary = (msg_len.saturating_sub(keep_tail) / CACHE_EPOCH_STRIDE) * CACHE_EPOCH_STRIDE;
        for (idx, message) in messages.iter_mut().enumerate() {
            if message.get("role").and_then(Value::as_str) != Some("tool") {
                continue;
            }
            let cap = if idx < boundary { max_chars } else { 12_000 };
            if let Some(text) = message.get("content").and_then(Value::as_str) {
                let total = text.chars().count();
                if total > cap {
                    let head_len = (cap * 7) / 10;
                    let tail_len = cap.saturating_sub(head_len);
                    let head: String = text.chars().take(head_len).collect();
                    let tail: String = text.chars().skip(total.saturating_sub(tail_len)).collect();
                    message["content"] = json!(format!(
                        "{head}\n... [{} chars compacted] ...\n{tail}",
                        total.saturating_sub(cap)
                    ));
                }
            }
        }
    }
    messages
}

/// Computes a safe input token budget given a model's active context window and reasoning effort,
/// reserving generous output headroom so extended thinking does not slam into the context cap.
pub fn compute_safe_input_budget(context_limit: u64, effort: &str) -> u64 {
    if context_limit == 0 {
        return 96_000;
    }
    // 8% safety margin for tokenizer differences between char-based estimates and model BPEs.
    let usable = (context_limit.saturating_mul(92)) / 100;
    let norm = llm::normalize_reasoning_effort(effort);
    let reserve = match norm {
        "max" | "high" => (usable / 3).clamp(1_024, 65_536),
        "medium" => (usable / 4).clamp(1_024, 32_768),
        _ => (usable / 5).clamp(512, 16_384),
    };
    usable.saturating_sub(reserve).max(512)
}

fn compact_middle_text(text: &str, max_chars: usize) -> Option<String> {
    let total = text.chars().count();
    if total <= max_chars || max_chars < 64 {
        return None;
    }
    let head_len = (max_chars * 65) / 100;
    let tail_len = max_chars.saturating_sub(head_len);
    let head: String = text.chars().take(head_len).collect();
    let tail: String = text.chars().skip(total.saturating_sub(tail_len)).collect();
    Some(format!(
        "{head}\n... [{} chars compacted for context window] ...\n{tail}",
        total.saturating_sub(max_chars)
    ))
}

fn compact_message_content(msg: &mut Value, max_chars: usize) -> bool {
    if let Some(text) = msg.get("content").and_then(Value::as_str) {
        if let Some(compacted) = compact_middle_text(text, max_chars) {
            msg["content"] = json!(compacted);
            return true;
        }
    } else if let Some(parts) = msg.get_mut("content").and_then(Value::as_array_mut) {
        let mut changed = false;
        for part in parts.iter_mut() {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if let Some(compacted) = compact_middle_text(text, max_chars) {
                    part["text"] = json!(compacted);
                    changed = true;
                }
            }
        }
        return changed;
    }
    false
}

/// Partition `messages[1..]` into atomic turn groups so an `assistant` message with
/// `tool_calls` is never separated from its following `role == "tool"` responses.
fn partition_turn_groups(messages: &[Value]) -> Vec<std::ops::Range<usize>> {
    let mut groups = Vec::new();
    let mut i = 1usize;
    while i < messages.len() {
        let role = messages[i].get("role").and_then(Value::as_str).unwrap_or("");
        let has_tools = role == "assistant"
            && messages[i]
                .get("tool_calls")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty());
        let mut end = i + 1;
        if has_tools {
            while end < messages.len()
                && messages[end].get("role").and_then(Value::as_str) == Some("tool")
            {
                end += 1;
            }
        } else if role == "tool" {
            while end < messages.len()
                && messages[end].get("role").and_then(Value::as_str) == Some("tool")
            {
                end += 1;
            }
        }
        groups.push(i..end);
        i = end;
    }
    groups
}

fn summarize_dropped_group(messages: &[Value], range: &std::ops::Range<usize>) -> String {
    let mut parts = Vec::new();
    for msg in &messages[range.clone()] {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("");
        if let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array) {
            let names: Vec<&str> = tcs
                .iter()
                .filter_map(|tc| tc["function"]["name"].as_str())
                .collect();
            if !names.is_empty() {
                parts.push(format!("tools({})", names.join(",")));
                continue;
            }
        }
        if role == "tool" {
            continue;
        }
        let snippet: String = msg
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(60)
            .collect();
        if !snippet.is_empty() {
            parts.push(format!("{role}: {snippet}"));
        }
    }
    parts.join(" -> ")
}

/// Purely in-memory tiered context compaction that guarantees `messages + tools` fit within
/// `max_input_tokens` without ever touching on-disk conversation events or splitting tool-call pairs.
/// Returns the number of compaction adjustments performed (0 when already within budget).
pub fn fit_messages_to_context_budget(
    messages: &mut Vec<Value>,
    tools: &[Value],
    max_input_tokens: u64,
) -> usize {
    if messages.is_empty()
        || max_input_tokens == 0
        || llm::estimate_request_tokens(messages, tools) <= max_input_tokens
    {
        return 0;
    }
    let mut actions = 0usize;

    // Tier 1: Strip historical reasoning_content and tighten older tool outputs outside recent tail.
    let len = messages.len();
    let tail_start = len.saturating_sub(6).max(1);
    for (idx, msg) in messages.iter_mut().enumerate() {
        if idx < len.saturating_sub(2) {
            if let Some(obj) = msg.as_object_mut() {
                if obj.remove("reasoning_content").is_some() {
                    actions += 1;
                }
            }
        }
        if idx < tail_start && msg.get("role").and_then(Value::as_str) == Some("tool") {
            if compact_message_content(msg, 500) {
                actions += 1;
            }
        }
    }
    if llm::estimate_request_tokens(messages, tools) <= max_input_tokens {
        return actions;
    }

    // Tier 2: Compact older middle assistant/user messages and moderately trim recent huge tool outputs.
    let mid_end = len.saturating_sub(4).max(2);
    for (idx, msg) in messages.iter_mut().enumerate() {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("");
        if role == "tool" {
            let cap = if idx < tail_start { 220 } else { 3_500 };
            if compact_message_content(msg, cap) {
                actions += 1;
            }
        } else if idx >= 2 && idx < mid_end && matches!(role, "assistant" | "user") {
            if compact_message_content(msg, 600) {
                actions += 1;
            }
        }
    }
    if llm::estimate_request_tokens(messages, tools) <= max_input_tokens {
        return actions;
    }

    // Tier 3: Drop oldest middle atomic turn groups (preserving system prompt, first user goal,
    // recent tail, and assistant(tool_calls) <-> tool pairing).
    let groups = partition_turn_groups(messages);
    if groups.len() > 2 {
        let mut keep_tail_groups = groups.len().saturating_sub(1).min(4).max(1);
        let mut dropped_notes: Vec<String> = Vec::new();
        let drop_start = 1usize; // group 0 is preserved as initial goal
        let mut drop_end = 1usize;

        while drop_end + keep_tail_groups < groups.len() {
            let note = summarize_dropped_group(messages, &groups[drop_end]);
            if !note.is_empty() && dropped_notes.len() < 12 {
                dropped_notes.push(note);
            }
            drop_end += 1;

            // Rebuild candidate slice to measure estimated tokens.
            let mut candidate: Vec<Value> = Vec::with_capacity(messages.len());
            candidate.push(messages[0].clone());
            for g in &groups[..drop_start] {
                candidate.extend(messages[g.clone()].iter().cloned());
            }
            for g in &groups[drop_end..] {
                candidate.extend(messages[g.clone()].iter().cloned());
            }
            if llm::estimate_request_tokens(&candidate, tools) <= max_input_tokens {
                break;
            }
            if drop_end + keep_tail_groups >= groups.len() && keep_tail_groups > 1 {
                keep_tail_groups -= 1;
            }
        }

        if drop_end > drop_start {
            let summary = format!(
                "[Context window compaction: {} earlier turn(s) omitted in-memory so the model has room to reason and finish cleanly. Earlier activity: {}]",
                drop_end - drop_start,
                if dropped_notes.is_empty() {
                    "earlier conversation steps".to_string()
                } else {
                    dropped_notes.join(" | ")
                }
            );
            let mut rebuilt: Vec<Value> = Vec::with_capacity(messages.len());
            rebuilt.push(messages[0].clone());
            for g in &groups[..drop_start] {
                rebuilt.extend(messages[g.clone()].iter().cloned());
            }
            let prev_role = rebuilt
                .last()
                .and_then(|m| m.get("role"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let next_role = groups
                .get(drop_end)
                .and_then(|g| messages.get(g.start))
                .and_then(|m| m.get("role"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if prev_role == "user" && next_role == "user" {
                rebuilt.push(json!({"role": "assistant", "content": summary}));
            } else if prev_role == "user" && next_role == "assistant" {
                rebuilt.push(json!({"role": "assistant", "content": summary}));
                rebuilt.push(json!({"role": "user", "content": "Continue using the remaining recent context below."}));
            } else if prev_role != "user" && next_role != "user" {
                rebuilt.push(json!({"role": "user", "content": summary}));
            } else {
                // prev != user, next == user: keep clean alternation by annotating the next user message later,
                // or insert summary into system prompt if needed.
                if let Some(sys) = rebuilt[0].get("content").and_then(Value::as_str) {
                    rebuilt[0]["content"] = json!(format!("{sys}\n\n{summary}"));
                }
            }
            for g in &groups[drop_end..] {
                rebuilt.extend(messages[g.clone()].iter().cloned());
            }
            *messages = rebuilt;
            actions += drop_end - drop_start;
        }
    }
    if llm::estimate_request_tokens(messages, tools) <= max_input_tokens {
        return actions;
    }

    // Tier 4: Emergency trim for small local context windows (e.g., 4K-8K) where even a single
    // large tool result or system prompt exceeds budget.
    for msg in messages.iter_mut() {
        if let Some(obj) = msg.as_object_mut() {
            if obj.remove("reasoning_content").is_some() {
                actions += 1;
            }
        }
    }
    let tool_char_budget = ((max_input_tokens.saturating_mul(3)) / 4).clamp(400, 1_500) as usize;
    for msg in messages.iter_mut().skip(1) {
        if msg.get("role").and_then(Value::as_str) == Some("tool")
            && compact_message_content(msg, tool_char_budget)
        {
            actions += 1;
        }
    }
    if llm::estimate_request_tokens(messages, tools) > max_input_tokens {
        let msg_char_budget = ((max_input_tokens.saturating_mul(3)) / 3).clamp(600, 4_000) as usize;
        for msg in messages.iter_mut().skip(1) {
            if compact_message_content(msg, msg_char_budget) {
                actions += 1;
            }
        }
    }
    if llm::estimate_request_tokens(messages, tools) > max_input_tokens {
        let sys_char_budget = ((max_input_tokens.saturating_mul(2)) / 1).clamp(800, 12_000) as usize;
        if let Some(sys) = messages.first_mut() {
            if compact_message_content(sys, sys_char_budget) {
                actions += 1;
            }
        }
    }
    actions
}

fn supported_image(bytes: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    use image::ImageFormat;
    let format = image::guess_format(bytes).ok()?;
    let mime = match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Gif => "image/gif",
        ImageFormat::WebP => "image/webp",
        _ => {
            let decoded = image::load_from_memory(bytes).ok()?;
            let mut buffer = std::io::Cursor::new(Vec::new());
            decoded.write_to(&mut buffer, ImageFormat::Png).ok()?;
            return Some(("image/png", buffer.into_inner()));
        }
    };
    Some((mime, bytes.to_vec()))
}

fn build_user_content_with_images(text: &str) -> Value {
    use base64::Engine;
    let mut image_blocks = Vec::new();
    for line in text.lines() {
        if let Some(path_str) = line
            .trim()
            .strip_prefix("[Image: ")
            .and_then(|s| s.strip_suffix(']'))
        {
        let path = Path::new(path_str.trim());
            if tools::is_protected_path(path)
                || path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            if bytes.len() > 12_000_000 {
                continue;
            }
            let Some((mime, data)) = supported_image(&bytes) else {
                continue;
            };
            let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
            image_blocks.push(json!({
                "type": "image_url",
                "image_url": {
                    "url": format!("data:{mime};base64,{b64}")
                }
            }));
        }
    }
    if image_blocks.is_empty() {
        json!(text)
    } else {
        let mut parts = vec![json!({"type": "text", "text": text})];
        parts.extend(image_blocks);
        Value::Array(parts)
    }
}
fn pascal(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        })
        .collect()
}

fn text_block(text: &str) -> Value {
    json!([{"type": "text", "text": text}])
}

fn call_mcp_pool(
    pool: &mut crate::mcp::McpPool,
    qualified: &str,
    args: &Value,
) -> tools::ToolResult {
    if let Some(rest) = qualified.strip_prefix("mcp__") {
        if let Some((server_name, tool_name)) = rest.split_once("__") {
            return match pool.call_tool(server_name, tool_name, args) {
                Ok(text) => tools::ToolResult {
                    text,
                    is_error: false,
                },
                Err(error) => tools::ToolResult {
                    text: error,
                    is_error: true,
                },
            };
        }
    }
    tools::ToolResult {
        text: format!("unknown MCP tool '{qualified}'"),
        is_error: true,
    }
}

pub const CONDENSER_SYSTEM_PROMPT: &str = "\
Compresse l'historique fourni en un `<compressed_session_state>` technique ultra-dense (style télégraphique, zéro blabla).
Conserve TOUJOURS : chemins exacts, symboles/fonctions, commandes, erreurs précises et approches échouées (pour éviter toute boucle). Fusionne avec tout `<compressed_session_state>` existant.

Format de sortie obligatoire :
<compressed_session_state>
## 1. Objectif Principal & Contraintes Utilisateur
- But final : ...
- Contraintes : ...

## 2. Architecture & Découvertes Clés du Codebase
- chemin/fichier : rôle et symboles clés

## 3. Journal des Modifications Effectuées (État Réel du Disque)
- [CRÉÉ | MODIFIÉ | SUPPRIMÉ] chemin/fichier : résumé exact des changements

## 4. Tentatives Échouées & Pièges Résolus (À NE PAS RÉPÉTER)
- Approche tentée -> Cause de l'erreur -> Solution

## 5. État des Tests / Compilation
- Dernière commande : ... -> SUCCÈS / ÉCHEC

## 6. Prochaine Action Immédiate
- Action précise à exécuter maintenant
</compressed_session_state>";

pub const ENHANCER_SYSTEM_PROMPT: &str = "\
Tu es le Prompt Enhancer de MashFlow. Réécris `<raw_prompt>` à l'aide de `<workspace_context>` pour maximiser la réussite au premier essai :
1. Garde 100% de l'intention, la MÊME langue et mets en **gras** toute interdiction.
2. N'invente JAMAIS de chemins de fichiers absents de `<workspace_context>`.
3. Explicite les cas limites, la sécurité et la validation (3-6 lignes si simple, étapes claires si complexe).
4. Réponds UNIQUEMENT avec le prompt amélioré, sans préambule ni balises.";

pub const CRASH_RECOVERY_PROMPT: &str = "\
<crash_recovery_directive>
[AUTO-RECOVERY APRÈS ARRÊT INATTENDU]
1. Inspecte l'état réel du disque (`git status`, `read_file`) avant toute écriture pour ne pas dupliquer ou corrompre un fichier partiel.
2. Relance toute commande interrompue, termine l'objectif en autonomie et appelle `finish`.
</crash_recovery_directive>";

/// Repairs any dangling `ActionEvent` (missing `ObservationEvent`) left behind by an app close or crash
/// and appends the autonomous continuation prompt (`CRASH_RECOVERY_PROMPT`) so the agent can seamlessly resume.
pub fn prepare_crash_recovery(id: &str, prefs: &Prefs) -> Result<bool, String> {
    let events = store::load_events(id);
    if events.is_empty() {
        return Ok(false);
    }

    let mut observed_call_ids = std::collections::HashSet::new();
    for event in &events {
        if kind(event) == "ObservationEvent" {
            if let Some(cid) = event.get("tool_call_id").and_then(Value::as_str) {
                observed_call_ids.insert(cid.to_string());
            }
        }
    }

    let mut repaired_any = false;
    for event in &events {
        if kind(event) == "ActionEvent" {
            let call_id = event
                .get("tool_call_id")
                .and_then(Value::as_str)
                .or_else(|| event.pointer("/tool_call/id").and_then(Value::as_str))
                .unwrap_or("");
            if !call_id.is_empty() && !observed_call_ids.contains(call_id) {
                let tool_name = event
                    .get("tool_name")
                    .and_then(Value::as_str)
                    .or_else(|| event.pointer("/tool_call/name").and_then(Value::as_str))
                    .unwrap_or("tool");
                let action_id = event.get("id").and_then(Value::as_str).unwrap_or("");
                let msg = format!(
                    "[INTERRUPTED BY APP CLOSE / CRASH] Tool `{tool_name}` was interrupted when the application closed or crashed. Inspect workspace files (`read_file` / `git status`) before retrying to verify whether partial changes were written."
                );
                store::append_event(
                    id,
                    json!({
                        "kind": "ObservationEvent",
                        "source": "environment",
                        "tool_name": tool_name,
                        "tool_call_id": call_id,
                        "observation": {
                            "kind": format!("{}Observation", pascal(tool_name)),
                            "content": text_block(&msg),
                            "is_error": true,
                        },
                        "action_id": action_id,
                    }),
                )
                .map_err(|e| e.to_string())?;
                observed_call_ids.insert(call_id.to_string());
                repaired_any = true;
            }
        }
    }

    let already_has_trailing_recovery = events
        .last()
        .map(|last| {
            last.get("is_auto_recovery")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .unwrap_or(false);

    if !already_has_trailing_recovery || repaired_any {
        let prompt_text = if prefs.crash_recovery_prompt.trim().is_empty() {
            CRASH_RECOVERY_PROMPT
        } else {
            prefs.crash_recovery_prompt.trim()
        };
        store::append_event(
            id,
            json!({
                "kind": "MessageEvent",
                "source": "user",
                "is_auto_recovery": true,
                "llm_message": {
                    "role": "user",
                    "content": text_block(prompt_text),
                },
            }),
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(true)
}

fn helper_endpoint_for(config: &LlmConfig, prefs: &Prefs) -> Option<(String, String, String)> {
    for candidate in [
        (config.active.as_str(), ""),
        (
            prefs.router_classifier_provider.trim(),
            prefs.router_classifier_model.trim(),
        ),
        (
            prefs.router_fast_provider.trim(),
            prefs.router_fast_model.trim(),
        ),
    ] {
        let prov = candidate.0;
        if prov.is_empty() {
            continue;
        }
        if crate::providers::is_local_provider(prov) || config.has_configured_key(prov) {
            let base = config.base_url_for(prov);
            let key = config.api_key_for(prov).unwrap_or_else(|| {
                if prov == "local" {
                    "sk-local".to_string()
                } else {
                    "ollama".to_string()
                }
            });
            let model = if candidate.1.is_empty() {
                config.model_for(prov)
            } else {
                candidate.1.to_string()
            };
            return Some((base, key, model));
        }
    }
    None
}

/// Rewrites and enriches a raw user prompt using the Prompt Enhancer meta-prompt.
pub fn enhance_user_prompt(
    config: &LlmConfig,
    prefs: &Prefs,
    raw_prompt: &str,
    workspace: Option<&Path>,
) -> Result<String, String> {
    let trimmed = raw_prompt.trim();
    if trimmed.is_empty() {
        return Err("Prompt is empty.".into());
    }
    let Some((base_url, api_key, model)) = helper_endpoint_for(config, prefs) else {
        return Err("No configured LLM API key found. Open Settings -> LLM first.".into());
    };
    let ws_context = if let Some(ws) = workspace {
        let stack = detect_workspace_stack(ws);
        let branch = detect_git_branch(ws);
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(ws) {
            for entry in entries.filter_map(Result::ok).take(25) {
                files.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        format!(
            "Workspace: {}\nStack: {stack}\nGit branch: {branch}\nTop-level files: {}",
            ws.display(),
            files.join(", ")
        )
    } else {
        "No specific project folder selected.".to_string()
    };

    let user_payload = format!(
        "<workspace_context>\n{ws_context}\n</workspace_context>\n\n<raw_prompt>\n{trimmed}\n</raw_prompt>"
    );
    // `max_tokens = 0` + `complete_once_long` => the enhanced prompt is never cut in the middle:
    // if the provider truncates the answer we transparently ask it to continue.
    let enhanced = llm::complete_once_long(
        &base_url,
        &api_key,
        &model,
        ENHANCER_SYSTEM_PROMPT,
        &user_payload,
        0,
    )?;
    let enhanced = strip_markdown_fence(&enhanced);
    if enhanced.trim().is_empty() {
        Ok(trimmed.to_string())
    } else {
        Ok(enhanced)
    }
}

/// Removes a wrapping ```markdown fence some models add around the enhanced prompt.
fn strip_markdown_fence(text: &str) -> String {
    let trimmed = text.trim();
    if !trimmed.starts_with("```") {
        return trimmed.to_string();
    }
    let body = match trimmed.find('\n') {
        Some(pos) => &trimmed[pos + 1..],
        None => return trimmed.to_string(),
    };
    let body = body.trim_end();
    match body.strip_suffix("```") {
        Some(inner) => inner.trim().to_string(),
        None => trimmed.to_string(),
    }
}

/// Builds a deterministic `<compressed_session_state>` summary from older events when offline or as fallback.
pub fn build_deterministic_session_state(events: &[Value]) -> String {
    let mut user_goals = Vec::new();
    let mut modified_files = Vec::new();
    let mut inspected_files = Vec::new();
    let mut errors_seen = Vec::new();
    let mut last_commands = Vec::new();

    for event in events {
        match kind(event) {
            "MessageEvent" => {
                if let Some(msg) = event.get("llm_message") {
                    if msg.get("role").and_then(Value::as_str) == Some("user") {
                        let text = message_text(msg.get("content").unwrap_or(&Value::Null));
                        let first_line = text.lines().next().unwrap_or("").trim();
                        if !first_line.is_empty() && user_goals.len() < 5 {
                            user_goals.push(first_line.chars().take(180).collect::<String>());
                        }
                    }
                }
            }
            "ActionEvent" => {
                if let Some(call) = event.get("tool_call") {
                    let name = call.get("name").and_then(Value::as_str).unwrap_or("");
                    let args_str = call.get("arguments").and_then(Value::as_str).unwrap_or("{}");
                    if let Ok(args) = serde_json::from_str::<Value>(args_str) {
                        match name {
                            "write_file" | "edit_file" => {
                                if let Some(p) = args.get("path").and_then(Value::as_str) {
                                    let entry = format!("[MODIFIÉ] `{p}` (via `{name}`)");
                                    if !modified_files.contains(&entry) {
                                        modified_files.push(entry);
                                    }
                                }
                            }
                            "read_file" => {
                                if let Some(p) = args.get("path").and_then(Value::as_str) {
                                    let entry = format!("`{p}`");
                                    if !inspected_files.contains(&entry) && inspected_files.len() < 12 {
                                        inspected_files.push(entry);
                                    }
                                }
                            }
                            "terminal" => {
                                if let Some(cmd) = args.get("command").and_then(Value::as_str) {
                                    last_commands.push(cmd.chars().take(120).collect::<String>());
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            "AgentErrorEvent" => {
                if let Some(err) = event.get("error").and_then(Value::as_str) {
                    if errors_seen.len() < 5 {
                        errors_seen.push(err.chars().take(160).collect::<String>());
                    }
                }
            }
            _ => {}
        }
    }

    format!(
        "<compressed_session_state>\n\
## 1. Objectif Principal & Contraintes Utilisateur\n\
{}\n\n\
## 2. Architecture & Découvertes Clés du Codebase\n\
- Fichiers inspectés : {}\n\n\
## 3. Journal des Modifications Effectuées (État Réel du Disque)\n\
{}\n\n\
## 4. Tentatives Échouées & Pièges Résolus (À NE PAS RÉPÉTER)\n\
{}\n\n\
## 5. État des Tests / Compilation\n\
- Dernières commandes exécutées : {}\n\n\
## 6. Prochaine Action Immédiate\n\
- Poursuivre à partir des messages récents ci-dessous.\n\
</compressed_session_state>",
        if user_goals.is_empty() {
            "- Voir messages récents".to_string()
        } else {
            user_goals
                .iter()
                .map(|g| format!("- {g}"))
                .collect::<Vec<_>>()
                .join("\n")
        },
        if inspected_files.is_empty() {
            "Aucun".to_string()
        } else {
            inspected_files.join(", ")
        },
        if modified_files.is_empty() {
            "- Aucune modification de fichier dans la tranche condensée".to_string()
        } else {
            modified_files
                .iter()
                .map(|m| format!("- {m}"))
                .collect::<Vec<_>>()
                .join("\n")
        },
        if errors_seen.is_empty() {
            "- Aucune erreur critique enregistrée".to_string()
        } else {
            errors_seen
                .iter()
                .map(|e| format!("- {e}"))
                .collect::<Vec<_>>()
                .join("\n")
        },
        if last_commands.is_empty() {
            "Aucune".to_string()
        } else {
            last_commands
                .iter()
                .rev()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(" | ")
        }
    )
}

/// Compresses a conversation using the Context Condenser LLM prompt (with deterministic `<compressed_session_state>` fallback).
pub fn condense_conversation(
    id: &str,
    config: &LlmConfig,
    prefs: &Prefs,
) -> Result<(usize, bool), String> {
    let keep = prefs.condenser_keep_tail.max(6);
    let max_tool_chars = prefs.condenser_max_tool_chars.max(500);
    let events = store::load_events(id);

    if events.len() > keep + 2 {
        let cut = events.len().saturating_sub(keep);
        let old_slice = &events[..cut];
        let mut used_llm = false;

        let summary = if prefs.condenser_use_llm {
            if let Some((base_url, api_key, model)) = helper_endpoint_for(config, prefs) {
                let mut transcript = String::new();
                for ev in old_slice {
                    if transcript.len() >= 16_000 {
                        break;
                    }
                    match kind(ev) {
                        "MessageEvent" => {
                            if let Some(msg) = ev.get("llm_message") {
                                let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
                                let text: String = message_text(msg.get("content").unwrap_or(&Value::Null))
                                    .chars()
                                    .take(400)
                                    .collect();
                                transcript.push_str(&format!("[{role}]: {text}\n"));
                            }
                        }
                        "ActionEvent" => {
                            if let Some(call) = ev.get("tool_call") {
                                let name = call.get("name").and_then(Value::as_str).unwrap_or("");
                                let args: String = call
                                    .get("arguments")
                                    .and_then(Value::as_str)
                                    .unwrap_or("{}")
                                    .chars()
                                    .take(200)
                                    .collect();
                                transcript.push_str(&format!("[tool_call {name}]: {args}\n"));
                            }
                        }
                        "ObservationEvent" => {
                            let obs: String = ev
                                .get("observation")
                                .and_then(|o| o.get("content"))
                                .map(message_text)
                                .unwrap_or_default()
                                .chars()
                                .take(400)
                                .collect();
                            transcript.push_str(&format!("[tool_result]: {obs}\n"));
                        }
                        _ => {}
                    }
                }
                match llm::complete_once(
                    &base_url,
                    &api_key,
                    &model,
                    CONDENSER_SYSTEM_PROMPT,
                    &transcript,
                    1024,
                ) {
                    Ok(s) if !s.trim().is_empty() => {
                        used_llm = true;
                        s
                    }
                    _ => build_deterministic_session_state(old_slice),
                }
            } else {
                build_deterministic_session_state(old_slice)
            }
        } else {
            build_deterministic_session_state(old_slice)
        };

        let removed = store::replace_old_events_with_summary(id, keep, &summary)?;
        let compacted = store::compact_conversation(id, keep, max_tool_chars)?;
        return Ok((removed + compacted, used_llm));
    }

    let compacted = store::compact_conversation(id, keep, max_tool_chars)?;
    Ok((compacted, false))
}

fn extract_quoted_or_path_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in line.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '"' | '\'' | '`')) {
        let trimmed = part.trim_matches(|c: char| matches!(c, '.' | ':' | '!' | '?'));
        if trimmed.len() >= 3
            && (trimmed.contains('.') || trimmed.contains('/') || trimmed.contains('\\'))
            && !trimmed.starts_with("http")
            && !trimmed.starts_with("//")
        {
            let exts = [
                ".rs", ".lua", ".luau", ".ts", ".tsx", ".js", ".jsx", ".py", ".json", ".toml",
                ".md", ".cs", ".cpp", ".h", ".gd", ".tscn", ".html", ".css", ".ps1", ".exe",
                ".sh", ".yml", ".yaml", ".lock",
            ];
            let lower = trimmed.to_ascii_lowercase();
            let is_dir_token = (trimmed.contains('/') || trimmed.contains('\\'))
                && trimmed.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '\\' | '_' | '-' | '.'));
            if exts.iter().any(|e| lower.ends_with(e)) || is_dir_token {
                let norm = trimmed.trim_end_matches(['/', '\\']);
                if norm.len() >= 2 && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(norm)) {
                    out.push(norm.to_string());
                }
            }
        }
    }
    out
}

/// Synchronizes the conversation's `DirectorState` from user messages (100% deterministic script extraction, 0 LLM calls).
pub fn sync_director_state(
    id: &str,
    events: &[Value],
    config: &LlmConfig,
    prefs: &Prefs,
) -> store::DirectorState {
    let mut state = store::load_director_state(id);
    if !state.enabled {
        return state;
    }

    let mut user_messages: Vec<String> = Vec::new();
    for ev in events {
        if kind(ev) == "MessageEvent" {
            if ev.get("is_auto_recovery").and_then(Value::as_bool).unwrap_or(false)
                || ev.get("is_director_intervention").and_then(Value::as_bool).unwrap_or(false)
            {
                continue;
            }
            if let Some(msg) = ev.get("llm_message") {
                if msg.get("role").and_then(Value::as_str) == Some("user") {
                    let text = message_text(msg.get("content").unwrap_or(&Value::Null));
                    let clean = text.trim();
                    if !clean.is_empty() && !clean.starts_with("<crash_recovery_directive>") {
                        user_messages.push(clean.to_string());
                    }
                }
            }
        }
    }

    if user_messages.is_empty() {
        return state;
    }

    if let Some(last_msg) = user_messages.last() {
        let first_meaningful = last_msg
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("[Image:"))
            .unwrap_or("");
        if !first_meaningful.is_empty() {
            state.current_objective = first_meaningful.chars().take(260).collect();
        }
    }

    let prohibition_markers = [
        "interdit",
        "je t'interdis",
        "ne fais pas",
        "ne fait pas",
        "fais pas",
        "fait pas",
        "ne fais jamais",
        "ne touche pas",
        "touche pas",
        "ne touche jamais",
        "ne modifie pas",
        "modifie pas",
        "ne supprime pas",
        "supprime pas",
        "n'utilise pas",
        "utilise pas",
        "n'utilise jamais",
        "n'ajoute pas",
        "ajoute pas",
        "ne change pas",
        "change pas",
        "ne casse pas",
        "casse pas",
        "ne ferme pas",
        "ferme pas",
        "ne remplace pas",
        "remplace pas",
        "je veux pas",
        "je ne veux pas",
        "pas dans un truc a part",
        "pas dans un truc à part",
        "évite de",
        "evite de",
        "arrête de",
        "arrete de",
        "sans toucher",
        "sans modifier",
        "sans supprimer",
        "surtout pas",
        "do not ",
        "don't ",
        "never ",
        "forbidden",
    ];
    let file_forbid_markers = [
        "ne touche pas",
        "touche pas",
        "ne touche jamais",
        "ne modifie pas",
        "modifie pas",
        "ne supprime pas",
        "supprime pas",
        "sans toucher",
        "sans modifier",
        "do not touch",
        "don't touch",
        "do not edit",
        "do not modify",
    ];
    let obligation_markers = [
        "obligatoire",
        "obligation",
        "tu dois",
        "il faut absolument",
        "garde toujours",
        "garde ",
        "conserve toujours",
        "conserve ",
        "laisse ",
        "impératif",
        "imperatif",
        "respecte",
        "toujours utiliser",
        "selon les prompt",
        "must always",
        "mandatory",
    ];
    let lift_markers = [
        "tu peux maintenant",
        "autorise",
        "lève l'interdiction",
        "leve l'interdiction",
        "finalement tu peux",
        "remet",
        "revenir",
        "comme avant",
        "au lieu de",
        "finalement",
        "en fait",
    ];

    let edit_action_markers = [
        "modifie",
        "modifier",
        "change",
        "changer",
        "ajoute",
        "ajouter",
        "corrige",
        "corriger",
        "remet",
        "refais",
        "dans ",
        "edit ",
        "update ",
        "fix ",
    ];

    if user_messages.len() != state.last_analyzed_event_count {
        let msgs_to_scan: &[String] = if state.last_analyzed_event_count == 0 {
            &user_messages
        } else {
            &user_messages[user_messages.len().saturating_sub(1)..]
        };

        state.active_conflict = None;
        state.conflict_options.clear();

        for msg in msgs_to_scan {
            for raw_line in msg.lines() {
                let normalized_clauses = raw_line
                    .replace(". ", "\n")
                    .replace("! ", "\n")
                    .replace("? ", "\n")
                    .replace(';', "\n");
                for clause in normalized_clauses.lines() {
                    let trimmed = clause
                        .trim()
                        .trim_start_matches(['-', '*', '•'])
                        .trim_end_matches(['.', '!', '?'])
                        .trim();
                    if trimmed.len() < 5 {
                        continue;
                    }
                    let lower = trimmed.to_lowercase();
                    let is_prohibition = prohibition_markers.iter().any(|m| lower.contains(m));

                    if lift_markers.iter().any(|m| lower.contains(m)) {
                        for token in extract_quoted_or_path_tokens(trimmed) {
                            state
                                .forbidden_paths
                                .retain(|p| !p.eq_ignore_ascii_case(&token));
                        }
                    }

                    if !is_prohibition && edit_action_markers.iter().any(|m| lower.contains(m)) {
                        for token in extract_quoted_or_path_tokens(trimmed) {
                            if state
                                .forbidden_paths
                                .iter()
                                .any(|p| p.eq_ignore_ascii_case(&token))
                            {
                                state.active_conflict = Some(format!(
                                    "Contradiction détectée : une consigne précédente interdisait de modifier `{token}`, mais la nouvelle demande (« {trimmed} ») demande d'intervenir dessus."
                                ));
                                state.conflict_options = store::normalize_question_options(vec![
                                    format!("Autoriser la modification de `{token}` et appliquer la nouvelle demande"),
                                    format!("Conserver l'interdiction sur `{token}` et chercher une alternative ailleurs"),
                                    format!("Modifier uniquement la partie concernée dans `{token}` sans toucher au reste"),
                                ]);
                            }
                        }
                    }

                    if is_prohibition {
                        let rule: String = trimmed.chars().take(220).collect();
                        if !state
                            .prohibitions
                            .iter()
                            .any(|r| r.eq_ignore_ascii_case(&rule))
                        {
                            state.prohibitions.push(rule);
                        }
                        if file_forbid_markers.iter().any(|m| lower.contains(m)) {
                            for path_tok in extract_quoted_or_path_tokens(trimmed) {
                                if !state
                                    .forbidden_paths
                                    .iter()
                                    .any(|p| p.eq_ignore_ascii_case(&path_tok))
                                {
                                    state.forbidden_paths.push(path_tok);
                                }
                            }
                        }
                    } else if obligation_markers.iter().any(|m| lower.contains(m)) {
                        let rule: String = trimmed.chars().take(220).collect();
                        if !state
                            .obligations
                            .iter()
                            .any(|r| r.eq_ignore_ascii_case(&rule))
                        {
                            state.obligations.push(rule);
                        }
                    }
                }
            }
        }
    }

    if user_messages.len() != state.last_analyzed_event_count {
        let _ = (config, prefs);
        if state.prohibitions.len() > 25 {
            let drain_n = state.prohibitions.len() - 25;
            state.prohibitions.drain(0..drain_n);
        }
        if state.obligations.len() > 25 {
            let drain_n = state.obligations.len() - 25;
            state.obligations.drain(0..drain_n);
        }
        state.last_analyzed_event_count = user_messages.len();
        store::save_director_state(id, &state);
    }

    state
}

/// Deterministic script that resolves any `director.active_conflict` directly via the native UI modal
/// BEFORE calling the LLM, saving 100% of an LLM turn (`ask_user_question` tool call round-trip).
pub fn resolve_director_conflict_via_script(
    id: &str,
    director: &mut store::DirectorState,
    is_mock_loopback: bool,
    cancel: &Arc<AtomicBool>,
    notify: &(impl Fn(EngineMsg) + Sync),
) {
    if !director.enabled || is_mock_loopback {
        return;
    }
    let Some(conflict) = director.active_conflict.clone() else {
        return;
    };
    let options = if director.conflict_options.is_empty() {
        store::normalize_question_options(vec![
            "Autoriser la modification et appliquer la nouvelle demande".to_string(),
            "Conserver l'interdiction précédente et chercher une alternative".to_string(),
        ])
    } else {
        store::normalize_question_options(director.conflict_options.clone())
    };
    let question = store::UserQuestion {
        id: format!("q_dir_{}", uuid::Uuid::new_v4().simple()),
        question: conflict.clone(),
        options,
        context: "Arbitrage automatique du Directeur (script déterministe)".to_string(),
        custom_placeholder: "Ou précise ta consigne...".to_string(),
        answer: None,
    };
    if store::set_pending_question(id, question).is_ok() {
        store::set_status(id, "waiting_for_confirmation");
        notify(EngineMsg::Changed(id.to_string()));
        let initial_events = store::count_events(id);
        while !cancel.load(Ordering::Relaxed) {
            if let Some(current_q) = store::read_question_state(id) {
                if let Some(ans) = current_q.answer {
                    if !ans.trim().is_empty() {
                        break;
                    }
                }
            } else {
                break;
            }
            let now_events = store::count_events(id);
            if now_events > initial_events {
                let tail = store::load_events_range(id, initial_events, now_events);
                if let Some(ans_msg) = tail.iter().rev().find_map(|ev| {
                    if kind(ev) == "MessageEvent" {
                        let msg = ev.get("llm_message")?;
                        if msg.get("role").and_then(Value::as_str) == Some("user") {
                            return Some(message_text(msg.get("content").unwrap_or(&Value::Null)));
                        }
                    }
                    None
                }) {
                    let clean_ans = ans_msg.trim().to_string();
                    if !clean_ans.is_empty() {
                        let _ = store::answer_pending_question(id, &clean_ans);
                        break;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let _ = store::clear_pending_question(id);
        store::set_status(id, "running");
        *director = store::load_director_state(id);
        if director.active_conflict.is_some() {
            director.active_conflict = None;
            director.conflict_options.clear();
            store::save_director_state(id, director);
        }
        notify(EngineMsg::Changed(id.to_string()));
    }
}

/// Formats the compact `<director_ai_mandate>` block injected at the top of the System Prompt.
pub fn format_director_system_block(director: &store::DirectorState) -> String {
    if !director.enabled
        || (director.current_objective.trim().is_empty()
            && director.prohibitions.is_empty()
            && director.obligations.is_empty()
            && director.forbidden_paths.is_empty()
            && director.active_conflict.is_none())
    {
        return String::new();
    }
    let mut out = String::from("\n\n<director_ai_mandate>\n[DIRECTEUR — RÈGLES UTILISATEUR ACTIVES (SILENCIEUX)]\n");
    if !director.current_objective.trim().is_empty() {
        out.push_str(&format!("Objectif: {}\n", director.current_objective.trim()));
    }
    if !director.prohibitions.is_empty() {
        out.push_str(&format!("Interdictions: {}\n", director.prohibitions.join(" | ")));
    }
    if !director.obligations.is_empty() {
        out.push_str(&format!("Obligations: {}\n", director.obligations.join(" | ")));
    }
    if !director.forbidden_paths.is_empty() {
        out.push_str(&format!("Fichiers protégés (lecture seule): {}\n", director.forbidden_paths.join(", ")));
    }
    out.push_str("Respecte ces contraintes en silence sans afficher de section « Rappel Directeur ».\n</director_ai_mandate>");
    out
}

/// Only injects a recency reminder when there is an unresolved conflict in mock/non-interactive mode.
pub fn inject_director_recency_anchor(
    messages: &mut Vec<Value>,
    director: &store::DirectorState,
) {
    if !director.enabled {
        return;
    }
    let Some(conflict) = &director.active_conflict else {
        return;
    };

    let reminder = format!(
        "<rappel_directeur_prioritaire>\nCONTRADICTION À ARBITRER : {} -> Appelle `ask_user_question` (`options`: {:?}).\n</rappel_directeur_prioritaire>",
        conflict, director.conflict_options
    );

    if let Some(last) = messages.last_mut() {
        let role = last.get("role").and_then(Value::as_str).unwrap_or("");
        if role == "tool" || role == "user" {
            if let Some(text) = last.get("content").and_then(Value::as_str).map(str::to_string) {
                last["content"] = json!(format!("{text}\n\n{reminder}"));
                return;
            }
        }
    }
    messages.push(json!({
        "role": "system",
        "content": reminder,
    }));
}

fn path_matches_forbidden(tp: &str, forbidden: &str) -> bool {
    let tp_norm = tp.replace('\\', "/").trim_matches('/').to_lowercase();
    let f_norm = forbidden.replace('\\', "/").trim_matches('/').to_lowercase();
    !f_norm.is_empty()
        && (tp_norm == f_norm
            || tp_norm.ends_with(&format!("/{f_norm}"))
            || tp_norm.starts_with(&format!("{f_norm}/"))
            || tp_norm.contains(&format!("/{f_norm}/")))
}

/// Normalizes a `terminal` command string into a canonical signature so minor variations
/// (`-q`, `--quiet`, `--release`, `--workspace`, `--all-targets`, `2>&1`, `| head`, `cd ... &&`, timeout tweaks)
/// produce the exact same signature for loop and redundant-build detection.
pub fn normalize_terminal_command_signature(cmd: &str) -> String {
    let mut s = cmd.trim().to_lowercase();
    // Strip trailing pipes used only to truncate/format output (`| head`, `| tail`, `| select-object`, `| out-string`, `| more`)
    for pipe_pat in [
        "| select-object",
        "| out-string",
        "| measure-object",
        "| head",
        "| tail",
        "| more",
        "| cat",
    ] {
        if let Some(idx) = s.find(pipe_pat) {
            s.truncate(idx);
        }
    }
    // Strip leading `cd <dir> &&` or `set-location <dir>;`
    loop {
        let trimmed = s.trim_start();
        if let Some(rest) = trimmed.strip_prefix("cd ") {
            if let Some(idx) = rest.find("&&").or_else(|| rest.find(';')) {
                let sep_len = if rest[idx..].starts_with("&&") { 2 } else { 1 };
                s = rest[idx + sep_len..].to_string();
                continue;
            }
        }
        if let Some(rest) = trimmed.strip_prefix("set-location ") {
            if let Some(idx) = rest.find(';') {
                s = rest[idx + 1..].to_string();
                continue;
            }
        }
        break;
    }

    let mut tokens = Vec::new();
    let mut skip_next = false;
    for raw_tok in s.split_whitespace() {
        if skip_next {
            skip_next = false;
            continue;
        }
        let tok = raw_tok.trim_matches(|c: char| c == ';' || c == '"' || c == '\'');
        if tok.is_empty() {
            continue;
        }
        // Ignore stderr/stdout redirections
        if matches!(
            tok,
            "2>&1" | "2>nul" | "2>/dev/null" | ">/dev/null" | ">nul" | "1>&2"
        ) {
            continue;
        }
        // Ignore flags that take a value right after them (`-j 4`, `--jobs 4`, `--color never`, `--message-format short`)
        if matches!(tok, "-j" | "--jobs" | "--color" | "--message-format") {
            skip_next = true;
            continue;
        }
        // Ignore cosmetic / build-mode flags that LLMs toggle when retrying a slow or failing build
        if matches!(
            tok,
            "-q"
                | "--quiet"
                | "-v"
                | "-vv"
                | "--verbose"
                | "--release"
                | "--debug"
                | "--workspace"
                | "--all"
                | "--all-targets"
                | "--all-features"
                | "--no-fail-fast"
                | "--offline"
                | "--locked"
                | "--frozen"
                | "--timings"
                | "--silent"
                | "--no-audit"
                | "--no-fund"
                | "--pretty"
        ) || tok.starts_with("--color=")
            || tok.starts_with("--message-format=")
            || tok.starts_with("--jobs=")
            || (tok.starts_with("-j") && tok[2..].chars().all(|c| c.is_ascii_digit()) && tok.len() > 2)
        {
            continue;
        }
        tokens.push(tok.to_string());
    }
    tokens.join(" ")
}

fn extract_terminal_cmd_from_args_json(args_json: &str) -> Option<String> {
    serde_json::from_str::<Value>(args_json)
        .ok()
        .and_then(|v| v.get("command").and_then(Value::as_str).map(str::to_string))
}

/// 100% deterministic Pre-Execution Tool Guard script enforced by the Director:
/// 1. Unconditionally blocks any attempt to spawn an external terminal window (`Start-Process`, `start`, `cmd /c start`, `wt.exe`, etc.) outside the hidden VM.
/// 2. Blocks edits/writes/patches/deletions to any file or folder in `director.forbidden_paths` (including `multi_edit.edits` and `terminal`).
/// 3. Blocks prohibited tools/commands extracted from `director.prohibitions` (e.g., browser forbidden, app termination forbidden, `git push` forbidden).
/// 4. Blocks redundant build/compilation commands when no source file was edited since the last compilation, and blocks repetitive action loops.
pub fn director_check_before_tool(
    id: &str,
    director: &store::DirectorState,
    tool_name: &str,
    args: &Value,
    recent_calls: &[(String, String, bool)],
) -> Option<String> {
    // 0. Always block external terminal escapes (`Start-Process`, `start`, `cmd /c start`, `wt.exe`, etc.) even if Director is disabled
    if tool_name == "terminal" {
        let cmd = args.get("command").and_then(Value::as_str).unwrap_or("");
        if let Some(escape_pat) = tools::is_external_terminal_escape(cmd) {
            let summary = format!(
                "Blocage d'ouverture de terminal externe hors VM (`{escape_pat}`)"
            );
            store::record_director_intervention(id, "prohibition_blocked", &summary);
            return Some(format!(
                "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — TERMINAL EXTERNE INTERDIT]\n\
                La commande tente d'ouvrir un terminal réel en dehors de la VM MashFlow (`{escape_pat}`).\n\
                Toutes les commandes doivent s'exécuter directement dans la VM intégrée via `terminal` (sans `Start-Process`, `start`, `cmd /c start` ni `wt.exe`)."
            ));
        }
    }

    if !director.enabled {
        return None;
    }

    // 1. Check forbidden paths on file-modifying tools (`write_file`, `edit_file`, `multi_edit`, `apply_patch`)
    if matches!(
        tool_name,
        "write_file" | "edit_file" | "multi_edit" | "apply_patch"
    ) && !director.forbidden_paths.is_empty()
    {
        let mut target_paths = Vec::new();
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            target_paths.push(p.to_string());
        }
        if let Some(arr) = args.get("edits").and_then(Value::as_array) {
            for item in arr {
                if let Some(p) = item.get("path").and_then(Value::as_str) {
                    target_paths.push(p.to_string());
                }
            }
        }
        if let Some(patch) = args.get("patch").and_then(Value::as_str) {
            for line in patch.lines() {
                if let Some(rest) = line.strip_prefix("+++ b/").or_else(|| line.strip_prefix("--- a/")) {
                    target_paths.push(rest.trim().to_string());
                }
            }
        }
        for tp in &target_paths {
            for forbidden in &director.forbidden_paths {
                if path_matches_forbidden(tp, forbidden) {
                    let summary = format!("Blocage de `{tool_name}` sur le chemin interdit `{tp}`");
                    store::record_director_intervention(id, "prohibition_blocked", &summary);
                    return Some(format!(
                        "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — CHEMIN PROTÉGÉ]\n\
                        Modification de `{tp}` annulée (protégé par `{forbidden}`). Cherche une alternative hors de `{forbidden}`."
                    ));
                }
            }
        }
    }

    // 2. Check deterministic tool & terminal prohibitions from `director.prohibitions` and `director.forbidden_paths`
    let joined_prohibitions = director.prohibitions.join(" | ").to_lowercase();
    if matches!(tool_name, "browser" | "browse_url")
        && (joined_prohibitions.contains("navigateur")
            || joined_prohibitions.contains("browser"))
    {
        let summary = format!("Blocage de `{tool_name}` (navigateur interdit par l'utilisateur)");
        store::record_director_intervention(id, "prohibition_blocked", &summary);
        return Some(
            "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — OUTIL INTERDIT]\nL'utilisateur a interdit d'utiliser le navigateur (`browser`/`browse_url`). Utilise les outils locaux (`read_file`, `grep`, `terminal`).".to_string(),
        );
    }

    if tool_name == "terminal" {
        let cmd = args.get("command").and_then(Value::as_str).unwrap_or("");
        let cmd_lower = cmd.to_lowercase();

        // Check if terminal tries to write/delete a forbidden path
        let is_mutating_shell = ["rm ", "del ", "remove-item", "set-content", "out-file", "sed -i", " >", ">>", "mv ", "move-item"]
            .iter()
            .any(|m| cmd_lower.contains(m));
        if is_mutating_shell {
            for forbidden in &director.forbidden_paths {
                let f_low = forbidden.replace('\\', "/").to_lowercase();
                if !f_low.is_empty() && cmd_lower.replace('\\', "/").contains(&f_low) {
                    let summary = format!("Blocage `terminal` touchant le chemin protégé `{forbidden}`");
                    store::record_director_intervention(id, "prohibition_blocked", &summary);
                    return Some(format!(
                        "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — CHEMIN PROTÉGÉ]\nLa commande `terminal` tente de modifier/supprimer `{forbidden}`, ce qui est interdit."
                    ));
                }
            }
        }

        // Check if user forbade closing/killing processes
        if (joined_prohibitions.contains("ferme pas")
            || joined_prohibitions.contains("ne ferme")
            || joined_prohibitions.contains("tue pas")
            || joined_prohibitions.contains("don't close")
            || joined_prohibitions.contains("do not kill"))
            && ["taskkill", "stop-process", "pkill", "killall", "kill -9"]
                .iter()
                .any(|k| cmd_lower.contains(k))
        {
            let summary = "Blocage `terminal` (arrêt de processus interdit par l'utilisateur)".to_string();
            store::record_director_intervention(id, "prohibition_blocked", &summary);
            return Some(
                "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — ACTION INTERDITE]\nL'utilisateur a interdit de fermer ou tuer des applications/processus.".to_string(),
            );
        }

        // Check if user forbade git push or cargo clean
        if joined_prohibitions.contains("git push") && cmd_lower.contains("git push") {
            store::record_director_intervention(id, "prohibition_blocked", "Blocage `git push`");
            return Some("[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR]\n`git push` est interdit par les consignes de cette conversation.".to_string());
        }
        if joined_prohibitions.contains("cargo clean") && cmd_lower.contains("cargo clean") {
            store::record_director_intervention(id, "prohibition_blocked", "Blocage `cargo clean`");
            return Some("[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR]\n`cargo clean` est interdit par les consignes de cette conversation.".to_string());
        }

        // 2b. Anti-duplicate compilation guard:
        // If `cmd` is a compilation/build command (`cargo build`, `cargo check`, `npm run build`, `tsc`, etc.)
        // and the same normalized build command (or a failing build of the same toolchain) was already executed
        // since the last file modification (`write_file`, `edit_file`, `multi_edit`, `apply_patch`), block it immediately!
        if tools::is_compilation_or_build_command(cmd) {
            let norm_cmd = normalize_terminal_command_signature(cmd);
            let cmd_tool_head = norm_cmd.split_whitespace().next().unwrap_or("");
            for (prev_tool, prev_args, prev_err) in recent_calls.iter().rev() {
                if matches!(
                    prev_tool.as_str(),
                    "write_file" | "edit_file" | "multi_edit" | "apply_patch"
                ) {
                    break;
                }
                if prev_tool == "terminal" {
                    if let Some(prev_cmd) = extract_terminal_cmd_from_args_json(prev_args) {
                        let prev_norm = normalize_terminal_command_signature(&prev_cmd);
                        // If a non-build shell command ran (e.g. `cargo add`, `npm install`, `git checkout`), it may have changed dependencies/files
                        if !tools::is_compilation_or_build_command(&prev_cmd) {
                            let prev_low = prev_cmd.to_lowercase();
                            if ["cargo add", "cargo remove", "npm i", "npm install", "pnpm add", "yarn add", "git checkout", "git stash", "git pull"]
                                .iter()
                                .any(|m| prev_low.contains(m))
                            {
                                break;
                            }
                            continue;
                        }
                        let prev_tool_head = prev_norm.split_whitespace().next().unwrap_or("");
                        let same_normalized = !norm_cmd.is_empty() && norm_cmd == prev_norm;
                        let same_failing_toolchain = *prev_err
                            && !cmd_tool_head.is_empty()
                            && cmd_tool_head == prev_tool_head;
                        if same_normalized || same_failing_toolchain {
                            let summary = format!(
                                "Compilation redondante bloquée sans modification de fichier : `{cmd}` (après `{prev_cmd}`)"
                            );
                            store::record_director_intervention(id, "loop_blocked", &summary);
                            return Some(format!(
                                "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — COMPILATION REDONDANTE SANS MODIFICATION]\n\
                                La commande de compilation `{cmd}` (ou `{prev_cmd}`) a déjà été exécutée alors qu'aucun fichier source n'a été modifié depuis (`edit_file`, `write_file`, `multi_edit`, `apply_patch`).\n\
                                - Ne relance JAMAIS une compilation plusieurs fois avec peu ou pas de changement (`--release`, `-q`, `2>&1`, `timeout`, etc.).\n\
                                - N'ouvre JAMAIS de terminal externe (`Start-Process` / `start`).\n\
                                - Exploite le résultat déjà reçu et modifie le code source avec `edit_file` / `write_file` avant de recompiler, ou termine ta réponse si la compilation a réussi."
                            ));
                        }
                    }
                }
            }
        }
    }

    // 3. Detect stuck / repetitive loops (same tool + same arguments or normalized terminal command called 2+ times consecutively, or 3+ times in the last 10 calls)
    if tool_name != "finish" {
        let args_compact = args.to_string();
        let current_norm_cmd = if tool_name == "terminal" {
            args.get("command")
                .and_then(Value::as_str)
                .map(normalize_terminal_command_signature)
        } else {
            None
        };
        let matches_call = |(n, a, _): &(String, String, bool)| -> bool {
            if n != tool_name {
                return false;
            }
            if a == &args_compact {
                return true;
            }
            if let (Some(cur_sig), Some(prev_cmd)) =
                (&current_norm_cmd, extract_terminal_cmd_from_args_json(a))
            {
                if !cur_sig.is_empty() && &normalize_terminal_command_signature(&prev_cmd) == cur_sig {
                    return true;
                }
            }
            false
        };

        let identical_tail = recent_calls
            .iter()
            .rev()
            .take_while(|entry| matches_call(entry))
            .count();
        if identical_tail >= 2 {
            let summary = format!(
                "Boucle détectée : `{tool_name}` appelé {} fois avec les mêmes arguments",
                identical_tail + 1
            );
            store::record_director_intervention(id, "loop_blocked", &summary);
            return Some(format!(
                "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — BOUCLE DÉTECTÉE]\n\
                `{tool_name}` a déjà été appelé {} fois de suite avec les mêmes paramètres (ou une commande quasi-identique). Change immédiatement d'approche.",
                identical_tail + 1
            ));
        }

        let window_occurrences = recent_calls
            .iter()
            .rev()
            .take(10)
            .filter(|entry| matches_call(entry))
            .count();
        if window_occurrences >= 3 {
            let summary = format!(
                "Boucle oscillante détectée : `{tool_name}` appelé {} fois dans les 10 dernières étapes",
                window_occurrences + 1
            );
            store::record_director_intervention(id, "loop_blocked", &summary);
            return Some(format!(
                "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — BOUCLE OSCILLANTE DÉTECTÉE]\n\
                `{tool_name}` a été appelé {} fois avec les mêmes paramètres dans la fenêtre récente (oscillation A <-> B). Change immédiatement de stratégie.",
                window_occurrences + 1
            ));
        }

        // 4. Detect 4 consecutive failing calls on the same tool
        let consecutive_same_tool_errors = recent_calls
            .iter()
            .rev()
            .take_while(|(n, _, is_err)| n == tool_name && *is_err)
            .count();
        if consecutive_same_tool_errors >= 4 {
            let summary = format!(
                "Blocage après {consecutive_same_tool_errors} échecs consécutifs sur `{tool_name}`"
            );
            store::record_director_intervention(id, "loop_blocked", &summary);
            return Some(format!(
                "[🛑 BLOQUÉ PAR LE SCRIPT DIRECTEUR — ÉCHECS RÉPÉTÉS]\n\
                L'outil `{tool_name}` a échoué {consecutive_same_tool_errors} fois de suite. Inspecte la cause avec `read_file`/`grep` et change de méthode."
            ));
        }
    }

    None
}

/// AUTO-1 & AUTO-5: 100% deterministic Pre-Finish Code Review, Director Compliance & Task Auto-Completion Script (0 tokens, < 5ms).
/// Automatically checks:
/// 1. Syntax / delimiter balance, JSON/TOML validity, merge conflicts (`<<<<<<<`), and 5,200+ SAST/secret rules on all modified files.
/// 2. Any violation of `director.forbidden_paths`.
/// 3. Whether the most recent `terminal` build/test command failed (`is_error == true`) without a subsequent fix.
/// 4. If all checks pass, automatically marks any remaining `pending`/`in_progress` tasks as `done` in `store` so the agent never wastes a turn calling `update_tasks`.
pub fn director_audit_before_finish(
    id: &str,
    workspace: &Path,
    director: &store::DirectorState,
    config: &LlmConfig,
    prefs: &Prefs,
    recent_calls: &[(String, String, bool)],
    finish_text: &str,
) -> Option<String> {
    let _ = (config, prefs, finish_text);
    if recent_calls.is_empty() {
        auto_complete_remaining_tasks(id);
        return None;
    }

    let mut touched_files: Vec<String> = Vec::new();
    let mut last_terminal_failed: Option<String> = None;

    for (tool_name, raw_args, is_err) in recent_calls {
        if matches!(
            tool_name.as_str(),
            "write_file" | "edit_file" | "multi_edit" | "apply_patch"
        ) && !*is_err
        {
            last_terminal_failed = None;
            if let Ok(val) = serde_json::from_str::<Value>(raw_args) {
                if let Some(p) = val
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !touched_files.iter().any(|x| x == p) {
                        touched_files.push(p.to_string());
                    }
                }
                if let Some(arr) = val.get("edits").and_then(Value::as_array) {
                    for item in arr {
                        if let Some(p) = item
                            .get("path")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            if !touched_files.iter().any(|x| x == p) {
                                touched_files.push(p.to_string());
                            }
                        }
                    }
                }
            }
        } else if tool_name == "terminal" {
            if let Ok(val) = serde_json::from_str::<Value>(raw_args) {
                let cmd = val.get("command").and_then(Value::as_str).unwrap_or("");
                let cmd_lower = cmd.to_ascii_lowercase();
                let is_build_or_test = cmd_lower.contains("cargo ")
                    || cmd_lower.contains("pytest")
                    || cmd_lower.contains("npm test")
                    || cmd_lower.contains("node --test")
                    || cmd_lower.contains("jest")
                    || cmd_lower.contains("vitest")
                    || cmd_lower.contains("tsc");
                if is_build_or_test {
                    if *is_err {
                        last_terminal_failed = Some(cmd.chars().take(120).collect());
                    } else {
                        last_terminal_failed = None;
                    }
                }
            }
        }
    }

    let mut violations: Vec<String> = Vec::new();

    // 1. Check Director forbidden_paths on touched files
    if director.enabled && !director.forbidden_paths.is_empty() {
        for tp in &touched_files {
            for forbidden in &director.forbidden_paths {
                if path_matches_forbidden(tp, forbidden) {
                    violations.push(format!(
                        "Le fichier interdit `{tp}` (protégé par `{forbidden}`) a été modifié."
                    ));
                }
            }
        }
    }

    // 2. Run automated static code review on every touched file
    for raw_path in &touched_files {
        let resolved = if Path::new(raw_path).is_absolute() {
            PathBuf::from(raw_path)
        } else {
            workspace.join(raw_path)
        };
        for issue in tools::auto_code_review_file(raw_path, &resolved) {
            violations.push(issue);
        }
    }

    // 3. Check if the last build/test command failed and was never fixed
    if let Some(failed_cmd) = last_terminal_failed {
        violations.push(format!(
            "La dernière commande de build/test (`{failed_cmd}`) a échoué (exit code != 0) et aucune correction n'a été appliquée depuis."
        ));
    }

    if violations.is_empty() {
        auto_complete_remaining_tasks(id);
        return None;
    }

    let summary = violations.join(" | ");
    store::record_director_intervention(id, "audit_correction", &summary);
    Some(format!(
        "[🛑 AUTO-CODE-REVIEW & DIRECTEUR IA — REFUS DE CLÔTURE]\n\
        Le scanner automatique pré-clôture a détecté {} anomalie(s) dans les fichiers modifiés :\n{}\n\n\
        Corrige immédiatement ces points avant de rappeler `finish`.",
        violations.len(),
        violations
            .iter()
            .map(|v| format!("- {v}"))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

fn auto_complete_remaining_tasks(id: &str) {
    let mut tasks = store::read_tasks(id);
    if !tasks.is_empty() && tasks.iter().any(|t| t.status != "done") {
        for t in &mut tasks {
            t.status = "done".to_string();
        }
        let _ = store::set_tasks(id, &tasks);
    }
}

#[derive(Clone, Debug)]
pub struct RouteDecision {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub tier: String,
    pub activated_skills: Vec<String>,
    pub enable_critic: bool,
    pub reason: String,
}

fn resolve_tier_endpoint(
    config: &LlmConfig,
    prefs: &Prefs,
    tier: &str,
) -> (String, String, String) {
    let default_base = config.base_url();
    let default_key = config.api_key().unwrap_or_else(|| {
        if config.active == "local" {
            "sk-local".to_string()
        } else if config.active == "ollama" {
            "ollama".to_string()
        } else {
            String::new()
        }
    });
    let default_model = config.model();

    let (prov, custom_model) = match tier {
        "fast" => (
            prefs.router_fast_provider.trim(),
            prefs.router_fast_model.trim(),
        ),
        "deep_reasoning" => (
            prefs.router_deep_provider.trim(),
            prefs.router_deep_model.trim(),
        ),
        "vision" => (
            prefs.router_vision_provider.trim(),
            prefs.router_vision_model.trim(),
        ),
        _ => (
            prefs.router_balanced_provider.trim(),
            prefs.router_balanced_model.trim(),
        ),
    };

    if !prov.is_empty()
        && !crate::providers::is_provider_circuit_open(prov)
        && (crate::providers::is_local_provider(prov) || config.has_configured_key(prov))
    {
        let base = config.base_url_for(prov);
        let key = config.api_key_for(prov).unwrap_or_else(|| {
            if prov == "local" {
                "sk-local".to_string()
            } else {
                "ollama".to_string()
            }
        });
        let model = if custom_model.is_empty() {
            config.model_for(prov)
        } else {
            custom_model.to_string()
        };
        return (base, key, model);
    }

    // Circuit-breaker failover: if the active provider's circuit is open, select the first healthy configured provider.
    if crate::providers::is_provider_circuit_open(&config.active) {
        for fallback in crate::providers::PROVIDERS {
            if fallback.id != config.active
                && !crate::providers::is_provider_circuit_open(fallback.id)
                && config.has_configured_key(fallback.id)
            {
                let base = config.base_url_for(fallback.id);
                let key = config.api_key_for(fallback.id).unwrap_or_default();
                let model = config.model_for(fallback.id);
                return (base, key, model);
            }
        }
    }

    (default_base, default_key, default_model)
}

/// AUTO-6: Deterministic local Cognitive Router (0 LLM calls, < 0.2ms latency).
pub fn resolve_adaptive_route(
    config: &LlmConfig,
    prefs: &Prefs,
    events: &[Value],
    skills: &[crate::skills::Skill],
    mcp_tools: &[crate::mcp::McpTool],
) -> RouteDecision {
    let _ = mcp_tools;
    let last_user_text = events
        .iter()
        .rev()
        .find_map(|e| {
            let msg = e.get("llm_message")?;
            if msg.get("role").and_then(Value::as_str) == Some("user") {
                Some(message_text(msg.get("content").unwrap_or(&Value::Null)))
            } else {
                None
            }
        })
        .unwrap_or_default();

    let has_images = last_user_text.contains("[Image: ");
    let last_turn_failed = events
        .iter()
        .rev()
        .take(4)
        .any(|e| kind(e) == "AgentErrorEvent");
    let has_actions = events.iter().any(|e| kind(e) == "ActionEvent");
    let user_len = last_user_text.chars().count();
    let lower = last_user_text.to_lowercase();
    let complex_keywords = [
        "architect",
        "refactor",
        "security",
        "sécurité",
        "audit",
        "concurren",
        "deadlock",
        "multi-file",
        "complet",
        "refonte",
        "traceback",
        "panic!",
        "segmentation fault",
    ];
    let referenced_files = extract_quoted_or_path_tokens(&last_user_text).len();
    let has_stack_or_code = last_user_text.contains("```")
        || lower.contains("error[")
        || lower.contains("syntaxerror")
        || lower.contains("typeerror");
    let is_complex = complex_keywords.iter().any(|k| lower.contains(k))
        || user_len > 900
        || referenced_files >= 3
        || (has_stack_or_code && user_len > 350);

    let router_skills = Vec::new();
    let mut enable_critic = prefs.critic_enabled
        || matches!(
            prefs.agent_mode.as_str(),
            "architect" | "debug" | "autonomous"
        );
    let mut reason = String::from("Primary model");

    let chosen_tier = if prefs.agent_mode == "fast" && prefs.router_enabled {
        reason = "Mode Rapide -> Fast tier".into();
        "fast".to_string()
    } else if !prefs.router_enabled {
        "balanced".to_string()
    } else if has_images {
        reason = "Image detected -> Vision tier".into();
        "vision".to_string()
    } else {
        match prefs.router_preference.as_str() {
            "fast" => {
                reason = "Preference: Fast (low latency)".into();
                "fast".to_string()
            }
            "price" => {
                if last_turn_failed {
                    reason = "Preference: Price (escalated after error)".into();
                    "balanced".to_string()
                } else {
                    reason = "Preference: Price (cost saver)".into();
                    "fast".to_string()
                }
            }
            "perf" => {
                enable_critic = true;
                if is_complex || last_turn_failed || has_actions {
                    reason = "Preference: Perf (deep reasoning)".into();
                    "deep_reasoning".to_string()
                } else {
                    reason = "Preference: Perf (balanced code)".into();
                    "balanced".to_string()
                }
            }
            _ => {
                // "balance" or "ai": deterministic local multi-signal heuristic (0 tokens, 0 latency)
                if last_turn_failed || is_complex {
                    enable_critic = true;
                    reason = "Heuristic router: Complex/recovery task -> Deep tier".into();
                    "deep_reasoning".to_string()
                } else if !has_actions
                    && !has_stack_or_code
                    && referenced_files == 0
                    && user_len <= prefs.router_threshold_chars.max(20)
                {
                    reason = "Heuristic router: Short query -> Fast tier".into();
                    "fast".to_string()
                } else {
                    reason = "Heuristic router: Standard engineering -> Balanced tier".into();
                    "balanced".to_string()
                }
            }
        }
    };

    let mut matched_skills = if prefs.router_auto_skills {
        crate::skills::match_skills_for_prompt(skills, &last_user_text, &router_skills)
    } else {
        router_skills
    };
    // Any skill dynamically created during this conversation via `create_extension` stays active immediately.
    for ev in events {
        if kind(ev) == "ActionEvent"
            && ev.get("tool_name").and_then(Value::as_str) == Some("create_extension")
        {
            if let Some(raw_name) = ev
                .pointer("/action/name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Some(found) = crate::skills::find(skills, raw_name) {
                    if !matched_skills
                        .iter()
                        .any(|m| m.eq_ignore_ascii_case(&found.name))
                    {
                        matched_skills.push(found.name.clone());
                    }
                }
            }
        }
    }

    let (base_url, api_key, model) = resolve_tier_endpoint(config, prefs, &chosen_tier);
    RouteDecision {
        base_url,
        api_key,
        model,
        tier: chosen_tier,
        activated_skills: matched_skills,
        enable_critic,
        reason,
    }
}

fn execute_spawn_subagent(
    conv_id: &str,
    workspace: &Path,
    base_url: &str,
    api_key: &str,
    model: &str,
    args: &Value,
    policy: &ToolPolicy,
    cancel: &Arc<AtomicBool>,
    notify: &(impl Fn(EngineMsg) + Sync),
) -> tools::ToolResult {
    let mut raw_tasks: Vec<(String, String, String, String)> = Vec::new();
    if let Some(arr) = args.get("tasks").and_then(Value::as_array) {
        for item in arr.iter() {
            let explicit_name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let role = item
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("Sub-Agent")
                .trim()
                .to_string();
            let prompt = item
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let mode = item
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("code")
                .trim()
                .to_string();
            if !prompt.is_empty() {
                raw_tasks.push((explicit_name, role, prompt, mode));
            }
        }
    }
    if raw_tasks.is_empty() {
        let explicit_name = args
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let role = args
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("Sub-Agent")
            .trim()
            .to_string();
        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mode = args
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("code")
            .trim()
            .to_string();
        if !prompt.is_empty() {
            raw_tasks.push((explicit_name, role, prompt, mode));
        }
    }
    if raw_tasks.is_empty() {
        return tools::ToolResult {
            text: "spawn_subagent requires either ('role' and 'prompt') or a non-empty 'tasks' array".to_string(),
            is_error: true,
        };
    }

    let disabled_tools = Prefs::load().disabled_tools;
    let sub_tool_defs: Vec<Value> = tools::definitions()
        .into_iter()
        .filter(|t| {
            let name = t["function"]["name"].as_str().unwrap_or("");
            name != "spawn_subagent"
                && name != "ask_user_question"
                && name != "create_extension"
                && name != "project_memory"
                && !disabled_tools.iter().any(|d| d.eq_ignore_ascii_case(name))
        })
        .collect();

    let base_idx = list_subagents(conv_id).len();
    let ws_str = workspace.to_string_lossy().to_string();
    let mut prepared_tasks: Vec<(String, String, String, String, String)> =
        Vec::with_capacity(raw_tasks.len());
    for (idx, (explicit_name, role, prompt, mode)) in raw_tasks.into_iter().enumerate() {
        let seq = base_idx + idx;
        let name = default_subagent_name(seq, &explicit_name, &role);
        let sub_id = match store::create_subagent_conversation(
            conv_id,
            &name,
            &role,
            Some(&ws_str),
            model,
        ) {
            Ok(conv) => conv.id,
            Err(_) => format!("sub_{}_{}", seq + 1, uuid::Uuid::new_v4().simple()),
        };
        let _ = store::append_event(
            &sub_id,
            json!({
                "kind": "MessageEvent",
                "source": "user",
                "llm_message": {"role": "user", "content": text_block(&prompt)},
            }),
        );
        store::set_status(&sub_id, "running");
        upsert_subagent(SubagentStatus {
            id: sub_id.clone(),
            conv_id: conv_id.to_string(),
            name: name.clone(),
            role: role.clone(),
            mode: mode.clone(),
            status: "running".to_string(),
            last_step: "Démarrage...".to_string(),
            messages: vec![SubagentChatEntry {
                kind: "user".to_string(),
                title: "Mission assignée".to_string(),
                text: prompt.clone(),
                timestamp: subagent_now_hm(),
            }],
        });
        notify(EngineMsg::Changed(sub_id.clone()));
        prepared_tasks.push((sub_id, name, role, prompt, mode));
    }
    notify(EngineMsg::Changed(conv_id.to_string()));

    // Resolved once: the sub-agent threads have no access to the config object.
    let sub_provider = crate::providers::provider_for_base_url(base_url).unwrap_or("");
    let mut reports: Vec<(String, String, String, bool)> =
        Vec::with_capacity(prepared_tasks.len());

    // Execute all sub-agents in parallel as full, unrestricted DeepSeek chat instances
    // (no batch cap, no step limit).
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(prepared_tasks.len());
        for (sub_id, name, role, prompt, mode) in prepared_tasks {
            let sub_defs = sub_tool_defs.clone();
            handles.push(s.spawn(move || {
                let sub_effort = Prefs::load().reasoning_effort;
                let sys = subagent_system_prompt(&name, &role, workspace, &mode, &sub_effort);
                let mut msgs = vec![
                    json!({"role": "system", "content": sys}),
                    json!({"role": "user", "content": prompt}),
                ];
                let mut final_output = String::new();
                let mut had_err = false;
                let mut step = 0usize;
                let mut sub_recent_calls: Vec<(String, String, bool)> = Vec::new();
                let sub_director = store::load_director_state(conv_id);

                loop {
                    if cancel.load(Ordering::Relaxed) {
                        had_err = true;
                        final_output = "[Cancelled]".to_string();
                        let _ = store::append_event(
                            &sub_id,
                            json!({
                                "kind": "AgentErrorEvent",
                                "source": "agent",
                                "error": final_output,
                            }),
                        );
                        record_subagent_event(
                            &sub_id,
                            Some("error"),
                            Some("Interrompu".to_string()),
                            Some(SubagentChatEntry {
                                kind: "error".to_string(),
                                title: "Exécution interrompue".to_string(),
                                text: final_output.clone(),
                                timestamp: subagent_now_hm(),
                            }),
                        );
                        notify(EngineMsg::Changed(sub_id.clone()));
                        notify(EngineMsg::Changed(conv_id.to_string()));
                        break;
                    }
                    let step_effort = Prefs::load().reasoning_effort;
                    let sub_prov_id = if sub_provider.is_empty() {
                        "local"
                    } else {
                        sub_provider
                    };
                    if !sub_provider.is_empty() {
                        llm::ensure_model_limits_probed(sub_prov_id, base_url, api_key, model);
                    }
                    let sub_ctx_limit = crate::providers::context_limit(model, sub_prov_id);
                    let sub_input_budget = compute_safe_input_budget(sub_ctx_limit, &step_effort);
                    fit_messages_to_context_budget(&mut msgs, &sub_defs, sub_input_budget);

                    let mut streamed_text = String::new();
                    let mut streamed_reason = String::new();
                    let mut overflow_recovered = false;
                    let comp = loop {
                        streamed_text.clear();
                        streamed_reason.clear();
                        let res = {
                            let mut on_text = |chunk: &str| {
                                streamed_text.push_str(chunk);
                                notify(EngineMsg::Stream(sub_id.clone(), chunk.to_string()));
                            };
                            let mut on_reason = |chunk: &str| {
                                streamed_reason.push_str(chunk);
                                notify(EngineMsg::Reasoning(
                                    sub_id.clone(),
                                    chunk.to_string(),
                                ));
                            };
                            llm::complete_streaming_with_effort(
                                base_url,
                                api_key,
                                model,
                                &msgs,
                                &sub_defs,
                                &step_effort,
                                cancel,
                                &mut on_text,
                                &mut on_reason,
                            )
                        };
                        match res {
                            Ok(c) => break c,
                            Err(e)
                                if !overflow_recovered
                                    && e != "cancelled"
                                    && llm::is_context_overflow_error(&e) =>
                            {
                                overflow_recovered = true;
                                if let Some(learned) = llm::extract_context_limit_from_error(&e) {
                                    crate::providers::record_runtime_context_limit(
                                        sub_prov_id,
                                        model,
                                        learned,
                                    );
                                }
                                let known_ctx = llm::extract_context_limit_from_error(&e)
                                    .unwrap_or(sub_ctx_limit);
                                let cur_est = llm::estimate_request_tokens(&msgs, &sub_defs);
                                let retry_budget = compute_safe_input_budget(known_ctx, "low")
                                    .min((cur_est.saturating_mul(65)) / 100)
                                    .max(1_024);
                                fit_messages_to_context_budget(&mut msgs, &sub_defs, retry_budget);
                                if !streamed_text.is_empty() {
                                    notify(EngineMsg::Stream(sub_id.clone(), String::new()));
                                }
                                if !streamed_reason.is_empty() {
                                    notify(EngineMsg::Reasoning(sub_id.clone(), String::new()));
                                }
                                continue;
                            }
                            Err(e) => {
                                had_err = true;
                                final_output = format!("Sub-agent LLM error: {e}");
                                if !streamed_text.is_empty() {
                                    notify(EngineMsg::Stream(sub_id.clone(), String::new()));
                                }
                                if !streamed_reason.is_empty() {
                                    notify(EngineMsg::Reasoning(sub_id.clone(), String::new()));
                                }
                                let _ = store::append_event(
                                    &sub_id,
                                    json!({
                                        "kind": "AgentErrorEvent",
                                        "source": "agent",
                                        "error": final_output,
                                    }),
                                );
                                record_subagent_event(
                                    &sub_id,
                                    Some("error"),
                                    Some("Erreur LLM".to_string()),
                                    Some(SubagentChatEntry {
                                        kind: "error".to_string(),
                                        title: "Erreur LLM".to_string(),
                                        text: final_output.clone(),
                                        timestamp: subagent_now_hm(),
                                    }),
                                );
                                notify(EngineMsg::Changed(sub_id.clone()));
                                notify(EngineMsg::Changed(conv_id.to_string()));
                                break llm::Completion::default();
                            }
                        }
                    };
                    if had_err {
                        break;
                    }
                    if !streamed_text.is_empty() {
                        notify(EngineMsg::Stream(sub_id.clone(), String::new()));
                    }
                    if !streamed_reason.is_empty() {
                        notify(EngineMsg::Reasoning(sub_id.clone(), String::new()));
                    }
                    if let Some(u) = &comp.usage {
                        let served_model = comp
                            .model
                            .clone()
                            .filter(|m| !m.trim().is_empty())
                            .unwrap_or_else(|| model.to_string());
                        store::add_usage_with_model(conv_id, u, &served_model, sub_provider);
                        store::add_usage_with_model(&sub_id, u, &served_model, sub_provider);
                    }
                    if !comp.reasoning.trim().is_empty() {
                        record_subagent_event(
                            &sub_id,
                            Some("running"),
                            Some("Réflexion...".to_string()),
                            Some(SubagentChatEntry {
                                kind: "reasoning".to_string(),
                                title: "Réflexion".to_string(),
                                text: comp.reasoning.trim().to_string(),
                                timestamp: subagent_now_hm(),
                            }),
                        );
                    }
                    if !comp.text.trim().is_empty() {
                        record_subagent_event(
                            &sub_id,
                            Some("running"),
                            Some(if comp.tool_calls.is_empty() {
                                "Réponse finale...".to_string()
                            } else {
                                "Analyse en cours...".to_string()
                            }),
                            Some(SubagentChatEntry {
                                kind: "assistant".to_string(),
                                title: if comp.tool_calls.is_empty() {
                                    "Rapport".to_string()
                                } else {
                                    "Réflexion".to_string()
                                },
                                text: comp.text.trim().to_string(),
                                timestamp: subagent_now_hm(),
                            }),
                        );
                    }
                    if comp.tool_calls.is_empty() {
                        if !comp.text.trim().is_empty() {
                            let mut msg_ev = json!({
                                "kind": "MessageEvent",
                                "source": "agent",
                                "llm_message": {"role": "assistant", "content": text_block(&comp.text)},
                            });
                            if !comp.reasoning.trim().is_empty() {
                                msg_ev["reasoning_content"] = json!(comp.reasoning);
                            }
                            let _ = store::append_event(&sub_id, msg_ev);
                        }
                        notify(EngineMsg::Changed(sub_id.clone()));
                        notify(EngineMsg::Changed(conv_id.to_string()));
                        final_output = comp.text;
                        break;
                    }
                    let tc_json: Vec<Value> = comp
                        .tool_calls
                        .iter()
                        .enumerate()
                        .map(|(i, tc)| {
                            let cid = if tc.id.is_empty() {
                                format!("subcall_{step}_{i}")
                            } else {
                                tc.id.clone()
                            };
                            let args_fixed = if serde_json::from_str::<Value>(&tc.arguments).is_ok()
                            {
                                tc.arguments.clone()
                            } else {
                                llm::repair_truncated_json_arguments(&tc.arguments)
                            };
                            json!({
                                "id": cid,
                                "type": "function",
                                "function": {"name": tc.name, "arguments": args_fixed}
                            })
                        })
                        .collect();
                    msgs.push(json!({
                        "role": "assistant",
                        "content": if comp.text.trim().is_empty() { Value::Null } else { json!(comp.text) },
                        "reasoning_content": comp.reasoning,
                        "tool_calls": tc_json,
                    }));

                    let sub_resp_id = uuid::Uuid::new_v4().to_string();
                    let mut finished_now = false;
                    for (i, tc) in comp.tool_calls.iter().enumerate() {
                        let cid = if tc.id.is_empty() {
                            format!("subcall_{step}_{i}")
                        } else {
                            tc.id.clone()
                        };
                        let fixed_args_str =
                            if serde_json::from_str::<Value>(&tc.arguments).is_ok() {
                                tc.arguments.clone()
                            } else {
                                llm::repair_truncated_json_arguments(&tc.arguments)
                            };
                        let parsed = serde_json::from_str::<Value>(&fixed_args_str)
                            .unwrap_or_else(|_| json!({}));
                        let mut action_obj = parsed.as_object().cloned().unwrap_or_default();
                        action_obj.insert(
                            "kind".into(),
                            json!(format!("{}Action", pascal(&tc.name))),
                        );
                        let mut action_ev = json!({
                            "kind": "ActionEvent",
                            "source": "agent",
                            "action": Value::Object(action_obj),
                            "tool_name": tc.name,
                            "tool_call_id": cid,
                            "tool_call": {
                                "id": cid,
                                "name": tc.name,
                                "arguments": fixed_args_str,
                                "origin": "completion",
                            },
                            "llm_response_id": sub_resp_id,
                        });
                        if i == 0 {
                            if !comp.text.trim().is_empty() {
                                action_ev["thought"] = text_block(&comp.text);
                            }
                            if !comp.reasoning.trim().is_empty() {
                                action_ev["reasoning_content"] = json!(comp.reasoning);
                            }
                        }
                        let action_event_id = store::append_event(&sub_id, action_ev)
                            .unwrap_or_else(|_| uuid::Uuid::new_v4().to_string());
                        notify(EngineMsg::Changed(sub_id.clone()));

                        if tc.name == "finish" {
                            final_output = parsed
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or(&comp.text)
                                .to_string();
                            let _ = store::append_event(
                                &sub_id,
                                json!({
                                    "kind": "ObservationEvent",
                                    "source": "environment",
                                    "action_id": action_event_id,
                                    "tool_name": "finish",
                                    "tool_call_id": cid,
                                    "observation": {
                                        "kind": "FinishObservation",
                                        "content": text_block(&final_output),
                                        "is_error": false,
                                    },
                                }),
                            );
                            record_subagent_event(
                                &sub_id,
                                Some("running"),
                                Some("Finalisation...".to_string()),
                                Some(SubagentChatEntry {
                                    kind: "assistant".to_string(),
                                    title: "Conclusion".to_string(),
                                    text: final_output.trim().to_string(),
                                    timestamp: subagent_now_hm(),
                                }),
                            );
                            notify(EngineMsg::Changed(sub_id.clone()));
                            notify(EngineMsg::Changed(conv_id.to_string()));
                            finished_now = true;
                            break;
                        }
                        record_subagent_event(
                            &sub_id,
                            Some("running"),
                            Some(format!("Outil : {}", tc.name)),
                            Some(SubagentChatEntry {
                                kind: "action".to_string(),
                                title: format!("Outil · {}", tc.name),
                                text: fixed_args_str.clone(),
                                timestamp: subagent_now_hm(),
                            }),
                        );
                        notify(EngineMsg::Changed(conv_id.to_string()));

                        let mut sub_policy = policy.clone();
                        for extra in store::read_extra_folders(conv_id)
                            .into_iter()
                            .chain(store::read_extra_folders(&sub_id))
                        {
                            let p = std::path::PathBuf::from(&extra);
                            if !sub_policy.extra_folders.iter().any(|existing| {
                                existing.to_string_lossy().eq_ignore_ascii_case(&extra)
                            }) {
                                sub_policy.extra_folders.push(p);
                            }
                        }
                        let res = if let Some(block_reason) = director_check_before_tool(
                            conv_id,
                            &sub_director,
                            &tc.name,
                            &parsed,
                            &sub_recent_calls,
                        ) {
                            tools::ToolResult {
                                text: block_reason,
                                is_error: true,
                            }
                        } else if tc.name == "request_folder" {
                            execute_request_folder(
                                conv_id,
                                workspace,
                                &parsed,
                                &mut sub_policy,
                                base_url.starts_with("http://127.0.0.1:")
                                    && !crate::providers::is_local_provider(sub_provider),
                                cancel,
                                notify,
                            )
                        } else {
                            tools::execute_with_policy(
                                &tc.name,
                                &parsed,
                                workspace,
                                cancel,
                                &sub_policy,
                            )
                        };
                        sub_recent_calls.push((tc.name.clone(), parsed.to_string(), res.is_error));
                        if sub_recent_calls.len() > 24 {
                            sub_recent_calls.remove(0);
                        }
                        let _ = store::append_event(
                            &sub_id,
                            json!({
                                "kind": "ObservationEvent",
                                "source": "environment",
                                "action_id": action_event_id,
                                "tool_name": tc.name,
                                "tool_call_id": cid,
                                "observation": {
                                    "kind": format!("{}Observation", pascal(&tc.name)),
                                    "content": text_block(&res.text),
                                    "is_error": res.is_error,
                                },
                            }),
                        );
                        record_subagent_event(
                            &sub_id,
                            Some("running"),
                            Some(format!("Résultat : {}", tc.name)),
                            Some(SubagentChatEntry {
                                kind: if res.is_error {
                                    "error".to_string()
                                } else {
                                    "observation".to_string()
                                },
                                title: format!("Résultat · {}", tc.name),
                                text: res.text.clone(),
                                timestamp: subagent_now_hm(),
                            }),
                        );
                        notify(EngineMsg::Changed(sub_id.clone()));
                        notify(EngineMsg::Changed(conv_id.to_string()));

                        msgs.push(json!({
                            "role": "tool",
                            "tool_call_id": cid,
                            "content": res.text,
                        }));
                    }
                    compact_subagent_messages(&mut msgs);
                    step += 1;
                    if finished_now || step >= 20 {
                        if !finished_now && final_output.trim().is_empty() {
                            final_output = comp.text.clone();
                        }
                        break;
                    }
                }

                if final_output.trim().is_empty() {
                    final_output = "(Sub-agent completed without explicit summary)".to_string();
                }
                let final_status = if had_err { "error" } else { "finished" };
                store::set_status(&sub_id, final_status);
                record_subagent_event(
                    &sub_id,
                    Some(final_status),
                    Some(if had_err {
                        "Erreur".to_string()
                    } else {
                        "Terminé ✓".to_string()
                    }),
                    None,
                );
                notify(EngineMsg::Changed(sub_id.clone()));
                notify(EngineMsg::Done(sub_id.clone()));
                notify(EngineMsg::Changed(conv_id.to_string()));
                (name, role, final_output, had_err)
            }));
        }
        for h in handles {
            if let Ok(rep) = h.join() {
                reports.push(rep);
            }
        }
    });
    notify(EngineMsg::Changed(conv_id.to_string()));

    let mut out = format!("### Parallel Sub-Agents Report ({} agent(s))\n", reports.len());
    let mut any_err = false;
    for (idx, (name, role, text, is_err)) in reports.into_iter().enumerate() {
        if is_err {
            any_err = true;
        }
        let trimmed = text.trim();
        let report_body = if trimmed.chars().count() > 4_000 {
            let head: String = trimmed.chars().take(4_000).collect();
            format!("{head}\n... [sub-agent report truncated at 4000 chars]")
        } else {
            trimmed.to_string()
        };
        out.push_str(&format!(
            "\n#### {}. {} ({}) [{}]\n{}\n",
            idx + 1,
            name,
            role,
            if is_err { "ERROR" } else { "OK" },
            report_body
        ));
    }
    tools::ToolResult {
        text: out,
        is_error: any_err,
    }
}


fn task_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "update_tasks",
            "description": "Create or update the task list of this conversation so the user can follow progress. Send the full list every time.",
            "parameters": {
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": {"type": "string"},
                                "status": {"type": "string", "enum": ["pending", "in_progress", "done"]}
                            },
                            "required": ["text", "status"]
                        }
                    }
                },
                "required": ["tasks"]
            }
        }
    })
}

fn current_tasks_section(tasks: &[store::TaskItem]) -> String {
    let mut text = String::from(
        "\n\n<task_list_directive>\n\
Pour les tâches complexes multi-étapes, utilise `update_tasks` groupé avec tes autres appels d'outils (conserve le texte exact des tâches existantes). Les tâches restantes sont automatiquement marquées `done` lors de `finish`.\n\
</task_list_directive>",
    );
    if tasks.is_empty() {
        return text;
    }
    text.push_str("\nInitial task list:\n");
    for task in tasks {
        let mark = match task.status.as_str() {
            "done" => "[x]",
            "in_progress" => "[~]",
            _ => "[ ]",
        };
        text.push_str(&format!("- {mark} {}\n", task.text));
    }
    text
}

/// Tells the agent which extra folders the user granted to this conversation, so it can
/// use them directly instead of asking again.
fn shared_folders_section(folders: &[String]) -> String {
    if folders.is_empty() {
        return String::new();
    }
    format!(
        "\n\n<shared_folders>\nGranted extra folders (read+write): {}\nUse `request_folder` if another external path is needed.\n</shared_folders>\n",
        folders.join(", ")
    )
}

fn execute_request_folder(
    id: &str,
    workspace: &Path,
    args: &Value,
    policy: &mut ToolPolicy,
    is_mock_loopback: bool,
    cancel: &Arc<AtomicBool>,
    notify: &(impl Fn(EngineMsg) + Sync),
) -> tools::ToolResult {
    let raw_path = args.get("path").and_then(Value::as_str).unwrap_or("").trim();
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if raw_path.is_empty() {
        return tools::ToolResult {
            text: "request_folder requires a 'path'".to_string(),
            is_error: true,
        };
    }
    let candidate = {
        let norm = crate::model::normalize_workspace_path(raw_path);
        let p = std::path::PathBuf::from(&norm);
        if p.is_absolute() {
            p
        } else {
            tools::coerce_windows_drive_root(workspace).join(p)
        }
    };
    let path = crate::model::normalize_workspace_path(&candidate.to_string_lossy());
    let path_ref = std::path::Path::new(&path);
    if !path_ref.is_dir() {
        return tools::ToolResult {
            text: format!(
                "folder '{path}' does not exist or is not a directory. Ask the user for the correct absolute path."
            ),
            is_error: true,
        };
    }
    policy.extra_folders = store::read_extra_folders(id)
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect();
    if tools::is_within_allowed_roots(workspace, path_ref, policy) {
        let _ = store::clear_folder_request(id, &path);
        notify(EngineMsg::Changed(id.to_string()));
        return tools::ToolResult {
            text: format!(
                "Access to '{path}' (and all its subdirectories) is already granted and active. You can use all file, directory, and terminal tools inside '{path}' immediately."
            ),
            is_error: false,
        };
    }
    match store::push_folder_request(
        id,
        store::FolderRequest {
            path: path.clone(),
            reason: reason.to_string(),
        },
    ) {
        Ok(()) => {
            if is_mock_loopback {
                notify(EngineMsg::Changed(id.to_string()));
                return tools::ToolResult {
                    text: format!("Folder access requested for '{path}'."),
                    is_error: false,
                };
            }
            store::set_status(id, "waiting_for_confirmation");
            notify(EngineMsg::Changed(id.to_string()));
            loop {
                if cancel.load(Ordering::Relaxed) {
                    store::set_status(id, "running");
                    return tools::ToolResult {
                        text: "[Cancelled while waiting for folder approval]".to_string(),
                        is_error: true,
                    };
                }
                policy.extra_folders = store::read_extra_folders(id)
                    .into_iter()
                    .map(std::path::PathBuf::from)
                    .collect();
                if tools::is_within_allowed_roots(workspace, path_ref, policy) {
                    let _ = store::clear_folder_request(id, &path);
                    store::set_status(id, "running");
                    notify(EngineMsg::Changed(id.to_string()));
                    return tools::ToolResult {
                        text: format!(
                            "User ACCEPTED access to '{path}'. This folder and all its subdirectories are now mounted and accessible for all file, directory, and terminal tools. Proceed immediately."
                        ),
                        is_error: false,
                    };
                }
                let still_pending = store::read_folder_requests(id)
                    .iter()
                    .any(|req| req.path.eq_ignore_ascii_case(&path));
                if !still_pending {
                    store::set_status(id, "running");
                    notify(EngineMsg::Changed(id.to_string()));
                    return tools::ToolResult {
                        text: format!(
                            "User DECLINED access to '{path}'. Do not attempt to access '{path}' again."
                        ),
                        is_error: true,
                    };
                }
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
        }
        Err(error) => tools::ToolResult {
            text: error.to_string(),
            is_error: true,
        },
    }
}

fn agent_loop(
    id: &str,
    workspace: &Path,
    config: &LlmConfig,
    prefs: &Prefs,
    cancel: &Arc<AtomicBool>,
    notify: &(impl Fn(EngineMsg) + Sync),
) -> Result<(), String> {
    let primary_key = config.api_key().or_else(|| {
        if config.active == "local" {
            Some("sk-local".to_string())
        } else if config.active == "ollama" {
            Some("ollama".to_string())
        } else {
            None
        }
    });
    if primary_key.is_none() {
        return Err(format!(
            "No API key for {}. Open Settings -> LLM and add one.",
            config.info().label
        ));
    }

    let is_mock_loopback = !crate::providers::is_local_provider(&config.active)
        && config
            .providers
            .get(&config.active)
            .map(|e| e.base_url.starts_with("http://127.0.0.1:"))
            .unwrap_or(false);

    let mut mcp_pool = crate::mcp::McpPool::new();
    let persist = |event: Value| -> Result<String, String> {
        let event_id = store::append_event(id, event).map_err(|e| e.to_string())?;
        notify(EngineMsg::Changed(id.to_string()));
        Ok(event_id)
    };

    let mut iteration = 0usize;
    let mut recent_calls: Vec<(String, String, bool)> = Vec::new();
    let mut director_audited_once = false;
    // Snapshot initial state once before the loop so Message #0 (system prompt) stays 100% static
    // across tool iterations, preserving LLM KV Prompt Cache hits (90%+ input token savings).
    let initial_tasks_snapshot = store::read_tasks(id);
    let initial_folders_snapshot = store::read_extra_folders(id);
    let mut cached_system_prompt: Option<String> = None;
    let mut cached_extensions: Option<(
        Vec<crate::skills::Skill>,
        Vec<crate::mcp::McpTool>,
        Vec<String>,
    )> = None;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }

        // Dynamic hot-reload of preferences, LLM config, skills, plugins, and MCP servers
        // on every turn without restarting the app or stopping the conversation.
        let active_prefs = if is_mock_loopback {
            prefs.clone()
        } else {
            Prefs::load()
        };
        let active_cfg = if is_mock_loopback {
            config.clone()
        } else {
            let mut loaded = LlmConfig::load();
            if loaded.api_key().is_none() && !crate::providers::is_local_provider(&loaded.active) {
                loaded = config.clone();
            }
            let conv_model = store::read_conversation(id)
                .and_then(|c| c.llm_model)
                .filter(|m| !m.trim().is_empty());
            if conv_model.is_some() {
                loaded.with_conversation_model(conv_model.as_deref())
            } else {
                loaded.active = config.active.clone();
                loaded.entry_mut(&config.active).model = config.model();
                loaded
            }
        };

        let max_iterations = active_prefs.max_iterations;
        if max_iterations > 0 && iteration >= max_iterations {
            return Err(format!(
                "Reached maximum agent iterations ({max_iterations}). You can increase this limit (up to 1,000,000 or Infinite) in Settings -> Agent."
            ));
        }
        iteration += 1;

        let live_workspace_buf = store::read_conversation(id)
            .and_then(|c| c.normalized_workspace())
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_dir())
            .map(|p| tools::coerce_windows_drive_root(&p))
            .unwrap_or_else(|| workspace.to_path_buf());
        let workspace = live_workspace_buf.as_path();

        let extra_folder_strings = store::read_extra_folders(id);
        let mut disabled_tools = active_prefs.disabled_tools.clone();
        if let Some(profile) = active_prefs
            .agent_profiles
            .iter()
            .find(|p| p.id == active_prefs.active_profile_id)
        {
            for tool in &profile.disabled_tools {
                if !disabled_tools.contains(tool) {
                    disabled_tools.push(tool.clone());
                }
            }
        }

        let (skills, mcp_tools, mcp_errors) = &*cached_extensions.get_or_insert_with(|| {
            let loaded_skills = crate::skills::load_dynamic(
                Some(workspace),
                &extra_folder_strings,
                &active_prefs.disabled_skills,
                &active_prefs.disabled_plugins,
            );
            let (loaded_mcp_tools, loaded_mcp_errors) = if is_mock_loopback {
                (Vec::new(), Vec::new())
            } else {
                mcp_pool.sync_with_workspace(
                    &active_prefs.custom_secrets,
                    &active_prefs.disabled_plugins,
                    Some(workspace),
                )
            };
            (loaded_skills, loaded_mcp_tools, loaded_mcp_errors)
        });

        let events = store::load_events(id);

        let mut director = sync_director_state(id, &events, &active_cfg, &active_prefs);
        resolve_director_conflict_via_script(
            id,
            &mut director,
            is_mock_loopback,
            cancel,
            notify,
        );
        let mut policy = ToolPolicy {
            block_dangerous_commands: active_prefs.block_dangerous_commands,
            restrict_to_workspace: active_prefs.restrict_to_workspace,
            custom_secrets: active_prefs.custom_secrets.clone(),
            git_user_name: active_prefs.git_user_name.clone(),
            git_user_email: active_prefs.git_user_email.clone(),
            max_command_timeout_secs: director.command_timeout_secs.clamp(15, 300),
            extra_folders: extra_folder_strings
                .iter()
                .map(std::path::PathBuf::from)
                .collect(),
        };

        // Note: Context compaction is performed purely in-memory inside `build_messages_with_options`
        // so that on-disk conversation event files (`events/event-XXXXX.json`) are NEVER deleted or truncated.

        let wants_extension_forge = active_prefs.agent_mode == "autonomous"
            || events.iter().any(|ev| {
                let s = ev.to_string().to_ascii_lowercase();
                s.contains("create_extension")
                    || s.contains("skill")
                    || s.contains("mcp")
                    || s.contains("plugin")
                    || s.contains("extension")
            });

        let mut tool_defs: Vec<Value> = tools::definitions()
            .into_iter()
            .filter(|tool| {
                let name = tool["function"]["name"].as_str().unwrap_or("");
                if name == "create_extension" && !wants_extension_forge {
                    return false;
                }
                name == "finish" || !disabled_tools.iter().any(|disabled| disabled == name)
            })
            .collect();
        tool_defs.push(crate::skills::tool_definition(skills));
        tool_defs.push(task_tool_definition());
        {
            let github = crate::github::load_settings();
            let github_plugin_disabled = active_prefs
                .disabled_plugins
                .iter()
                .any(|p| p.eq_ignore_ascii_case("github"));
            if github.enabled && !github_plugin_disabled && crate::github::is_configured(&github) {
                for tool in crate::github::tool_definitions() {
                    let name = tool["function"]["name"].as_str().unwrap_or("");
                    if !disabled_tools.iter().any(|disabled| disabled == name) {
                        tool_defs.push(tool);
                    }
                }
            }
        }
        if !disabled_tools.iter().any(|d| d == "spawn_subagent") {
            tool_defs.push(spawn_subagent_tool_definition());
        }
        for tool in mcp_tools {
            tool_defs.push(json!({
                "type": "function",
                "function": {
                    "name": format!("mcp__{}__{}", tool.server, tool.name),
                    "description": tool.description,
                    "parameters": tool.schema,
                }
            }));
        }

        let route =
            resolve_adaptive_route(&active_cfg, &active_prefs, &events, skills, mcp_tools);
        let routed_effort = route_reasoning_effort(
            &active_prefs.reasoning_effort,
            &events,
            &active_prefs.agent_mode,
        );
        let effective_effort = if route.tier == "fast"
            && !matches!(active_prefs.reasoning_effort.as_str(), "auto")
            && !matches!(routed_effort, "none" | "low")
        {
            "low"
        } else {
            routed_effort
        };
        let system = if let Some(ref s) = cached_system_prompt {
            s.clone()
        } else {
            let mut turn_prefs = active_prefs.clone();
            turn_prefs.reasoning_effort = effective_effort.to_string();
            let mut s = adaptive_system_prompt(
                workspace,
                &turn_prefs,
                skills,
                mcp_tools,
                &route.activated_skills,
                route.enable_critic,
            );
            s.push_str(&format_director_system_block(&director));
            s.push_str(&current_tasks_section(&initial_tasks_snapshot));
            s.push_str(&shared_folders_section(&initial_folders_snapshot));
            if !mcp_errors.is_empty() {
                s.push_str("\n\nSome MCP servers failed to start: ");
                s.push_str(&mcp_errors.join("; "));
            }
            if active_prefs.reasoning_effort != "auto" {
                cached_system_prompt = Some(s.clone());
            }
            s
        };
        let (base_url, api_key, model) = (route.base_url, route.api_key, route.model);
        let _ = (&route.tier, &route.reason);
        let mut messages = build_messages_with_options(
            &events,
            &system,
            active_prefs.condenser_enabled,
            active_prefs.condenser_keep_tail,
            active_prefs.condenser_max_tool_chars,
        );
        inject_director_recency_anchor(&mut messages, &director);
        let served_provider_hint = crate::providers::provider_for_base_url(&base_url)
            .unwrap_or(active_cfg.info().id);
        if !is_mock_loopback {
            llm::ensure_model_limits_probed(served_provider_hint, &base_url, &api_key, &model);
        }
        let mut ctx_limit = active_cfg.context_limit_for(served_provider_hint, &model);
        let safe_input_budget = compute_safe_input_budget(ctx_limit, effective_effort);
        fit_messages_to_context_budget(&mut messages, &tool_defs, safe_input_budget);

        let mut streamed = String::new();
        let mut streamed_reasoning = String::new();
        let mut pending_text_batch = String::new();
        let mut pending_reason_batch = String::new();
        let mut overflow_recovered = false;
        let mut completion = loop {
            streamed.clear();
            streamed_reasoning.clear();
            pending_text_batch.clear();
            pending_reason_batch.clear();
            let mut last_text_flush = std::time::Instant::now();
            let mut last_reason_flush = std::time::Instant::now();
            let attempt = {
                let mut on_text = |chunk: &str| {
                    streamed.push_str(chunk);
                    pending_text_batch.push_str(chunk);
                    if last_text_flush.elapsed() >= std::time::Duration::from_millis(16)
                        || pending_text_batch.len() >= 512
                    {
                        notify(EngineMsg::Stream(
                            id.to_string(),
                            std::mem::take(&mut pending_text_batch),
                        ));
                        last_text_flush = std::time::Instant::now();
                    }
                };
                let mut on_reasoning = |chunk: &str| {
                    streamed_reasoning.push_str(chunk);
                    pending_reason_batch.push_str(chunk);
                    if last_reason_flush.elapsed() >= std::time::Duration::from_millis(16)
                        || pending_reason_batch.len() >= 512
                    {
                        notify(EngineMsg::Reasoning(
                            id.to_string(),
                            std::mem::take(&mut pending_reason_batch),
                        ));
                        last_reason_flush = std::time::Instant::now();
                    }
                };
                llm::complete_streaming_with_effort(
                    &base_url,
                    &api_key,
                    &model,
                    &messages,
                    &tool_defs,
                    effective_effort,
                    cancel,
                    &mut on_text,
                    &mut on_reasoning,
                )
            };
            match attempt {
                Ok(c) => {
                    crate::providers::record_provider_success(served_provider_hint);
                    break c;
                }
                Err(e)
                    if !overflow_recovered
                        && e != "cancelled"
                        && llm::is_context_overflow_error(&e) =>
                {
                    overflow_recovered = true;
                    if let Some(learned) = llm::extract_context_limit_from_error(&e) {
                        crate::providers::record_runtime_context_limit(
                            served_provider_hint,
                            &model,
                            learned,
                        );
                        ctx_limit = learned;
                    }
                    let cur_est = llm::estimate_request_tokens(&messages, &tool_defs);
                    let retry_budget = compute_safe_input_budget(ctx_limit, "low")
                        .min((cur_est.saturating_mul(65)) / 100)
                        .max(1_024);
                    fit_messages_to_context_budget(&mut messages, &tool_defs, retry_budget);
                    if !streamed.is_empty() {
                        notify(EngineMsg::Stream(id.to_string(), String::new()));
                    }
                    if !streamed_reasoning.is_empty() {
                        notify(EngineMsg::Reasoning(id.to_string(), String::new()));
                    }
                    continue;
                }
                Err(e) => {
                    if e != "cancelled" {
                        crate::providers::record_provider_failure(served_provider_hint);
                    }
                    return Err(e);
                }
            }
        };
        if !pending_text_batch.is_empty() {
            notify(EngineMsg::Stream(id.to_string(), std::mem::take(&mut pending_text_batch)));
        }
        if !pending_reason_batch.is_empty() {
            notify(EngineMsg::Reasoning(id.to_string(), std::mem::take(&mut pending_reason_batch)));
        }
        if let Some(usage) = &completion.usage {
            // Price the call with the model the provider really served, not the requested
            // alias: selecting a model used to keep the old price row.
            let served_model = completion
                .model
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| model.clone());
            store::add_usage_with_model(id, usage, &served_model, served_provider_hint);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }

        // If extended reasoning still hit the context/output limit with no visible answer or tool
        // call even after llm.rs continuation rounds, compact the in-memory context aggressively
        // and run one clean low-overhead finalization pass so the model can emit its final answer
        // or tool call instead of silently dropping the turn.
        if completion.tool_calls.is_empty()
            && completion.text.trim().is_empty()
            && !completion.reasoning.trim().is_empty()
        {
            let mut recovery_msgs = messages.clone();
            let recovery_budget = ((safe_input_budget.saturating_mul(60)) / 100).max(1_024);
            fit_messages_to_context_budget(&mut recovery_msgs, &tool_defs, recovery_budget);
            let tail_chars_len = 2_400usize;
            let total_rc = completion.reasoning.chars().count();
            let reasoning_excerpt: String = if total_rc > tail_chars_len {
                completion
                    .reasoning
                    .chars()
                    .skip(total_rc - tail_chars_len)
                    .collect()
            } else {
                completion.reasoning.clone()
            };
            recovery_msgs.push(json!({
                "role": "user",
                "content": format!(
                    "Your previous extended thinking reached the model's token/context limit before producing a final output. Here is the end of your analysis:\n\n{}\n\nNow immediately provide your complete final answer (or invoke the required tool) directly, without repeating long internal reasoning.",
                    reasoning_excerpt.trim()
                ),
            }));
            let mut rec_pending_text = String::new();
            let mut rec_last_flush = std::time::Instant::now();
            let rec_res = {
                let mut on_text = |chunk: &str| {
                    streamed.push_str(chunk);
                    rec_pending_text.push_str(chunk);
                    if rec_last_flush.elapsed() >= std::time::Duration::from_millis(16)
                        || rec_pending_text.len() >= 512
                    {
                        notify(EngineMsg::Stream(
                            id.to_string(),
                            std::mem::take(&mut rec_pending_text),
                        ));
                        rec_last_flush = std::time::Instant::now();
                    }
                };
                let mut on_reasoning = |_chunk: &str| {};
                llm::complete_streaming_with_effort(
                    &base_url,
                    &api_key,
                    &model,
                    &recovery_msgs,
                    &tool_defs,
                    "none",
                    cancel,
                    &mut on_text,
                    &mut on_reasoning,
                )
            };
            if !rec_pending_text.is_empty() {
                notify(EngineMsg::Stream(id.to_string(), rec_pending_text));
            }
            if let Ok(rec) = rec_res {
                if let Some(u) = &rec.usage {
                    let served_model = rec
                        .model
                        .clone()
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or_else(|| model.clone());
                    store::add_usage_with_model(id, u, &served_model, served_provider_hint);
                }
                if !rec.text.trim().is_empty() {
                    completion.text = rec.text;
                    completion.truncated = rec.truncated;
                }
                if !rec.tool_calls.is_empty() {
                    completion.tool_calls = rec.tool_calls;
                }
                if !rec.reasoning.trim().is_empty() {
                    completion.reasoning.push_str("\n\n");
                    completion.reasoning.push_str(rec.reasoning.trim());
                }
            }
        }

        if !streamed.is_empty() {
            notify(EngineMsg::Stream(id.to_string(), String::new()));
        }
        if !streamed_reasoning.is_empty() {
            notify(EngineMsg::Reasoning(id.to_string(), String::new()));
        }

        if completion.tool_calls.is_empty() {
            if completion.text.trim().is_empty() {
                if !completion.reasoning.trim().is_empty() {
                    // Never dump truncated internal reasoning as plain assistant prose: keep it
                    // inside `reasoning_content` and tell the user clearly why output stopped.
                    let notice = format!(
                        "La réflexion du modèle a atteint sa limite de contexte/sortie ({ctx_limit} tokens détectés) avant d'écrire la réponse finale. La réflexion partielle est conservée ci-dessus ; vous pouvez envoyer « Continue » pour obtenir la réponse, réduire l'effort de réflexion, ou augmenter la fenêtre de contexte du serveur."
                    );
                    let event = json!({
                        "kind": "MessageEvent",
                        "source": "agent",
                        "llm_message": {"role": "assistant", "content": text_block(&notice)},
                        "reasoning_content": completion.reasoning,
                    });
                    persist(event)?;
                    return Ok(());
                }
                return Err("The model returned an empty response.".into());
            }
            let mut event = json!({
                "kind": "MessageEvent",
                "source": "agent",
                "llm_message": {"role": "assistant", "content": text_block(&completion.text)},
            });
            if !completion.reasoning.trim().is_empty() {
                event["reasoning_content"] = json!(completion.reasoning);
            }
            persist(event)?;
            if !director_audited_once {
                director_audited_once = true;
                if let Some(correction) = director_audit_before_finish(
                    id,
                    workspace,
                    &director,
                    &active_cfg,
                    &active_prefs,
                    &recent_calls,
                    &completion.text,
                ) {
                    persist(json!({
                        "kind": "MessageEvent",
                        "source": "user",
                        "is_director_intervention": true,
                        "llm_message": {"role": "user", "content": text_block(&correction)},
                    }))?;
                    continue;
                }
            }
            return Ok(());
        }

        let response_id = uuid::Uuid::new_v4().to_string();
        let mut prepared: Vec<(ToolCall, String)> = Vec::new();
        for (position, call) in completion.tool_calls.iter().enumerate() {
            let mut call = call.clone();
            if call.id.is_empty() {
                call.id = format!("call_{}", uuid::Uuid::new_v4().simple());
            }
            if serde_json::from_str::<Value>(&call.arguments).is_err() {
                call.arguments = llm::repair_truncated_json_arguments(&call.arguments);
            }
            let args: Value = serde_json::from_str(&call.arguments).unwrap_or(Value::Null);
            let mut action = args.as_object().cloned().unwrap_or_default();
            action.insert(
                "kind".into(),
                json!(format!("{}Action", pascal(&call.name))),
            );
            let mut event = json!({
                "kind": "ActionEvent",
                "source": "agent",
                "action": Value::Object(action),
                "tool_name": call.name,
                "tool_call_id": call.id,
                "tool_call": {
                    "id": call.id,
                    "name": call.name,
                    "arguments": call.arguments,
                    "origin": "completion",
                },
                "llm_response_id": response_id,
            });
            if position == 0 {
                if !completion.text.trim().is_empty() {
                    event["thought"] = text_block(&completion.text);
                }
                if !completion.reasoning.trim().is_empty() {
                    event["reasoning_content"] = json!(completion.reasoning);
                }
            }
            let event_id = persist(event)?;
            prepared.push((call, event_id));
        }

        let mut reload_extensions = false;
        for (call, action_id) in prepared {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            policy.extra_folders = store::read_extra_folders(id)
                .into_iter()
                .map(std::path::PathBuf::from)
                .collect();
            store::set_active_checkpoint(id, &action_id);
            let parsed_args = serde_json::from_str::<Value>(&call.arguments).or_else(|_| {
                let repaired = llm::repair_truncated_json_arguments(&call.arguments);
                serde_json::from_str::<Value>(&repaired)
            });
            let mut finish_blocked_by_director = false;
            let result = match &parsed_args {
                Ok(args) => {
                    if let Some(block_msg) = director_check_before_tool(
                        id,
                        &director,
                        &call.name,
                        args,
                        &recent_calls,
                    ) {
                        tools::ToolResult {
                            text: block_msg,
                            is_error: true,
                        }
                    } else if call.name == "finish" && !director_audited_once {
                        director_audited_once = true;
                        let msg_str = args.get("message").and_then(Value::as_str).unwrap_or("");
                        if let Some(correction) = director_audit_before_finish(
                            id,
                            workspace,
                            &director,
                            &active_cfg,
                            &active_prefs,
                            &recent_calls,
                            msg_str,
                        ) {
                            finish_blocked_by_director = true;
                            tools::ToolResult {
                                text: correction,
                                is_error: true,
                            }
                        } else {
                            tools::execute_with_policy(&call.name, args, workspace, cancel, &policy)
                        }
                    } else if call.name == "update_tasks" {
                        let tasks: Vec<store::TaskItem> = args
                            .get("tasks")
                            .cloned()
                            .and_then(|value| serde_json::from_value(value).ok())
                            .unwrap_or_default();
                        let done = tasks.iter().filter(|task| task.status == "done").count();
                        match store::set_tasks(id, &tasks) {
                            Ok(()) => {
                                // Refresh the UI immediately instead of waiting for the next
                                // observation event (the task panel used to lag behind).
                                notify(EngineMsg::Changed(id.to_string()));
                                tools::ToolResult {
                                    text: format!(
                                        "Task list updated: {done} of {} done.",
                                        tasks.len()
                                    ),
                                    is_error: false,
                                }
                            }
                            Err(error) => tools::ToolResult {
                                text: error.to_string(),
                                is_error: true,
                            },
                        }
                    } else if call.name == "use_skill" {
                        let requested = args.get("name").and_then(Value::as_str).unwrap_or("");
                        match crate::skills::find(&skills, requested) {
                            Some(skill) => tools::ToolResult {
                                text: format!("# Skill: {}\n\n{}", skill.name, skill.body),
                                is_error: false,
                            },
                            None => tools::ToolResult {
                                text: format!("unknown skill '{requested}'"),
                                is_error: true,
                            },
                        }
                    } else if matches!(
                        call.name.as_str(),
                        "ask_user_question" | "ask_question" | "ask_user"
                    ) {
                        let q_text = args
                            .get("question")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if q_text.is_empty() {
                            tools::ToolResult {
                                text: "ask_user_question requires a non-empty 'question' string.".to_string(),
                                is_error: true,
                            }
                        } else {
                            let raw_opts: Vec<String> = args
                                .get("options")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|v| v.as_str().map(str::to_string))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let context = args
                                .get("context")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            let custom_placeholder = args
                                .get("custom_placeholder")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            let question = store::UserQuestion {
                                id: format!("q_{}", uuid::Uuid::new_v4().simple()),
                                question: q_text.clone(),
                                options: store::normalize_question_options(raw_opts),
                                context,
                                custom_placeholder,
                                answer: None,
                            };
                            match store::set_pending_question(id, question) {
                                Ok(saved_q) => {
                                    store::set_status(id, "waiting_for_confirmation");
                                    notify(EngineMsg::Changed(id.to_string()));
                                    let initial_events = store::count_events(id);
                                    let mut user_answer: Option<String> = None;
                                    while !cancel.load(Ordering::Relaxed) {
                                        if let Some(current_q) = store::read_question_state(id) {
                                            if let Some(ans) = current_q.answer {
                                                if !ans.trim().is_empty() {
                                                    user_answer = Some(ans);
                                                    break;
                                                }
                                            }
                                        } else {
                                            // Pending question was dismissed
                                            user_answer = Some(
                                                "Question dismissed by the user; proceed with the most recent instruction.".to_string(),
                                            );
                                            break;
                                        }
                                        // If the user sent a regular chat message while the popup was open, accept it as the answer too
                                        let now_events = store::count_events(id);
                                        if now_events > initial_events {
                                            let tail = store::load_events_range(id, initial_events, now_events);
                                            if let Some(ans_msg) = tail.iter().rev().find_map(|ev| {
                                                if kind(ev) == "MessageEvent" {
                                                    let msg = ev.get("llm_message")?;
                                                    if msg.get("role").and_then(Value::as_str) == Some("user") {
                                                        return Some(message_text(msg.get("content").unwrap_or(&Value::Null)));
                                                    }
                                                }
                                                None
                                            }) {
                                                let clean_ans = ans_msg.trim().to_string();
                                                if !clean_ans.is_empty() {
                                                    let _ = store::answer_pending_question(id, &clean_ans);
                                                    user_answer = Some(clean_ans);
                                                    break;
                                                }
                                            }
                                        }
                                        std::thread::sleep( std::time::Duration::from_millis(60));
                                    }
                                    let _ = store::clear_pending_question(id);
                                    store::set_status(id, "running");
                                    notify(EngineMsg::Changed(id.to_string()));
                                    match user_answer {
                                        Some(ans) => tools::ToolResult {
                                            text: format!(
                                                "[USER ANSWER TO QUESTION \"{}\"]\nSelected / entered response: {}\n(Note: Any previous conflicting Director AI constraint has been updated to match this explicit user choice.)",
                                                saved_q.question, ans
                                            ),
                                            is_error: false,
                                        },
                                        None => tools::ToolResult {
                                            text: "[Cancelled while waiting for user answer]".to_string(),
                                            is_error: true,
                                        },
                                    }
                                }
                                Err(error) => tools::ToolResult {
                                    text: error.to_string(),
                                    is_error: true,
                                },
                            }
                        }
                    } else if call.name == "spawn_subagent" {
                        execute_spawn_subagent(
                            id,
                            workspace,
                            &base_url,
                            &api_key,
                            &model,
                            args,
                            &policy,
                            cancel,
                            notify,
                        )
                    } else if call.name == "request_folder" {
                        execute_request_folder(
                            id,
                            workspace,
                            args,
                            &mut policy,
                            is_mock_loopback,
                            cancel,
                            notify,
                        )
                    } else if call.name.starts_with("mcp__") {
                        call_mcp_pool(&mut mcp_pool, &call.name, args)
                    } else if disabled_tools.iter().any(|name| name == &call.name) {
                        tools::ToolResult {
                            text: format!("tool '{}' is disabled in settings", call.name),
                            is_error: true,
                        }
                    } else {
                        let out = tools::execute_with_policy(&call.name, args, workspace, cancel, &policy);
                        out
                    }
                }
                Err(error) => tools::ToolResult {
                    text: format!("invalid tool arguments: {error}"),
                    is_error: true,
                },
            };
            if call.name == "create_extension" {
                reload_extensions = true;
            }
            store::clear_active_checkpoint();
            if result.text.contains("WATCHDOG TIMEOUT") {
                store::record_director_intervention(
                    id,
                    "timeout_watchdog",
                    &format!("Commande `{}` bloquée après {}s et interrompue", call.name, policy.max_command_timeout_secs),
                );
            }
            if let Ok(args) = &parsed_args {
                recent_calls.push((call.name.clone(), args.to_string(), result.is_error));
            }
            persist(json!({
                "kind": "ObservationEvent",
                "source": "environment",
                "tool_name": call.name,
                "tool_call_id": call.id,
                "observation": {
                    "kind": format!("{}Observation", pascal(&call.name)),
                    "content": text_block(&result.text),
                    "is_error": result.is_error,
                },
                "action_id": action_id,
            }))?;
            if call.name == "finish" && !finish_blocked_by_director {
                if !result.text.trim().is_empty() {
                    persist(json!({
                        "kind": "MessageEvent",
                        "source": "agent",
                        "llm_message": {"role": "assistant", "content": text_block(&result.text)},
                    }))?;
                }
                return Ok(());
            }
        }
        if reload_extensions {
            cached_extensions = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(id: &str, response: &str, call: &str) -> Value {
        json!({
            "id": id, "kind": "ActionEvent", "llm_response_id": response,
            "thought": [{"type": "text", "text": "thinking"}],
            "tool_call": {"id": call, "name": "terminal", "arguments": "{\"command\":\"ls\"}"},
        })
    }

    fn observation(call: &str, text: &str) -> Value {
        json!({
            "id": format!("obs-{call}"), "kind": "ObservationEvent", "tool_call_id": call,
            "observation": {"content": [{"type": "text", "text": text}]},
        })
    }

    #[test]
    fn groups_parallel_calls_before_their_tool_results() {
        let events = vec![
            json!({"kind": "MessageEvent", "llm_message": {"role": "user", "content": [{"type": "text", "text": "go"}]}}),
            action("a1", "r1", "c1"),
            observation("c1", "one"),
            action("a2", "r1", "c2"),
            observation("c2", "two"),
        ];
        let messages = build_messages(&events, "sys");
        let roles: Vec<&str> = messages
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["system", "user", "assistant", "tool", "tool"]);
        assert_eq!(messages[2]["tool_calls"].as_array().unwrap().len(), 2);
        assert_eq!(messages[3]["content"], "one");
        assert_eq!(messages[4]["content"], "two");
    }

    #[test]
    fn missing_observation_gets_placeholder_output() {
        let messages = build_messages(&[action("a1", "r1", "c1")], "sys");
        assert_eq!(messages.last().unwrap()["content"], "(no output)");
    }

    #[test]
    fn pascal_cases_tool_names() {
        assert_eq!(pascal("read_file"), "ReadFile");
        assert_eq!(pascal("terminal"), "Terminal");
    }

    #[test]
    fn adaptive_prompt_includes_active_skills_and_mcp() {
        let prefs = Prefs::default();
        let skills = crate::skills::load();
        let mcp_tools = vec![crate::mcp::McpTool {
            server: "git".into(),
            name: "status".into(),
            description: "git status".into(),
            schema: json!({}),
        }];
        let active = vec!["debugging".to_string()];
        let prompt = adaptive_system_prompt(
            std::path::Path::new("."),
            &prefs,
            &skills,
            &mcp_tools,
            &active,
            true,
        );
        assert!(prompt.contains("<identity>"));
        assert!(prompt.contains("<environment>"));
        assert!(prompt.contains("<tool_routing_policy>"));
        assert!(prompt.contains("mcp__git__status"));
        assert!(prompt.contains("<active_skills>"));
        assert!(prompt.contains("### Skill: debugging"));
        assert!(prompt.contains("<available_skills_catalog>"));
        assert!(prompt.contains("<verification_and_security>"));
    }

    #[test]
    fn condenser_builds_six_section_session_state() {
        let events = vec![
            json!({"kind": "MessageEvent", "llm_message": {"role": "user", "content": [{"type": "text", "text": "Fix sidebar bug"}]}}),
            json!({"kind": "ActionEvent", "tool_call": {"id": "c1", "name": "edit_file", "arguments": "{\"path\":\"src/app.rs\"}"}}),
        ];
        let state = build_deterministic_session_state(&events);
        assert!(state.contains("<compressed_session_state>"));
        assert!(state.contains("## 1. Objectif Principal"));
        assert!(state.contains("Fix sidebar bug"));
        assert!(state.contains("src/app.rs"));
        assert!(state.contains("## 6. Prochaine Action Immédiate"));
    }

    #[test]
    fn router_respects_fast_perf_price_balance_preferences() {
        let config = LlmConfig::default();
        let skills = crate::skills::load();
        let events = vec![
            json!({"kind": "MessageEvent", "llm_message": {"role": "user", "content": [{"type": "text", "text": "Fix a bug in the UI sidebar"}]}}),
        ];
        let mut prefs = Prefs::default();
        prefs.router_enabled = true;

        prefs.router_preference = "fast".into();
        let r_fast = resolve_adaptive_route(&config, &prefs, &events, &skills, &[]);
        assert_eq!(r_fast.tier, "fast");
        assert!(r_fast.activated_skills.contains(&"debugging".to_string()));
        assert!(r_fast.activated_skills.contains(&"frontend-design".to_string()));

        prefs.router_preference = "price".into();
        let r_price = resolve_adaptive_route(&config, &prefs, &events, &skills, &[]);
        assert_eq!(r_price.tier, "fast");

        prefs.router_preference = "perf".into();
        let r_perf = resolve_adaptive_route(&config, &prefs, &events, &skills, &[]);
        assert!(r_perf.enable_critic);
    }

    #[test]
    fn crash_recovery_closes_dangling_action_and_appends_resume_prompt() {
        let conv = store::create_conversation("crash recovery test", None).unwrap();
        let id = conv.id.clone();
        store::append_event(
            &id,
            json!({
                "kind": "MessageEvent",
                "source": "user",
                "llm_message": {"role": "user", "content": [{"type": "text", "text": "Build feature X"}]},
            }),
        )
        .unwrap();
        store::append_event(
            &id,
            json!({
                "kind": "ActionEvent",
                "source": "agent",
                "tool_name": "edit_file",
                "tool_call_id": "call_crash_1",
                "tool_call": {"id": "call_crash_1", "name": "edit_file", "arguments": "{\"path\":\"src/lib.rs\"}"},
            }),
        )
        .unwrap();

        let prefs = Prefs::default();
        let recovered = prepare_crash_recovery(&id, &prefs).unwrap();
        assert!(recovered);

        let events = store::load_events(&id);
        let _ = store::delete_conversation(&id);

        assert_eq!(events.len(), 4);
        assert_eq!(kind(&events[2]), "ObservationEvent");
        assert_eq!(events[2]["tool_call_id"], "call_crash_1");
        assert_eq!(kind(&events[3]), "MessageEvent");
        assert_eq!(events[3]["is_auto_recovery"], true);
        let text = events[3]["llm_message"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(text.contains("<crash_recovery_directive>"));
    }

    #[test]
    #[ignore = "calls the real LLM provider configured in .MashFlow"]
    fn live_agent_writes_a_file_and_finishes() {
        let config = LlmConfig::load();
        assert!(config.api_key().is_some(), "no API key configured");
        let dir = std::env::temp_dir().join(format!("mashflow-live-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conversation =
            store::create_conversation("live test", Some(dir.to_str().unwrap())).unwrap();
        let id = conversation.id.clone();
        store::append_event(
            &id,
            json!({"kind": "MessageEvent", "source": "user", "llm_message": {"role": "user",
                "content": [{"type": "text", "text":
                "Use the write_file tool to create hello.txt containing exactly: pong. Then call finish."}]}}),
        )
        .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        spawn(
            id.clone(),
            dir.clone(),
            config,
            Vec::new(),
            Arc::new(AtomicBool::new(false)),
            move |msg| {
                let _ = tx.send(matches!(msg, EngineMsg::Done(_)));
            },
        );
        while !rx
            .recv_timeout(std::time::Duration::from_secs(180))
            .expect("agent timed out")
        {}
        let status = store::read_conversation(&id).unwrap().execution_status;
        let errors: Vec<String> = store::load_events(&id)
            .iter()
            .filter(|e| kind(e) == "AgentErrorEvent")
            .filter_map(|e| e.get("error").and_then(Value::as_str).map(str::to_string))
            .collect();
        let written = std::fs::read_to_string(dir.join("hello.txt")).unwrap_or_default();
        let event_count = store::load_events(&id).len();
        let _ = store::delete_conversation(&id);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(errors.is_empty(), "agent errors: {errors:?}");
        assert_eq!(status.as_deref(), Some("finished"));
        assert!(written.contains("pong"), "hello.txt was: {written:?}");
        assert!(event_count >= 4, "only {event_count} events");
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;

    #[test]
    fn detects_png_and_converts_bmp() {
        use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(2, 2, Rgba([255, 0, 0, 255])));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png).unwrap();
        let (mime, _) = supported_image(png.get_ref()).expect("png");
        assert_eq!(mime, "image/png");

        let mut bmp = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bmp, ImageFormat::Bmp).unwrap();
        let (mime, converted) = supported_image(bmp.get_ref()).expect("bmp");
        assert_eq!(mime, "image/png");
        assert!(image::guess_format(&converted).is_ok());
    }

    #[test]
    fn rejects_non_images() {
        assert!(supported_image(b"not an image").is_none());
    }

    #[test]
    fn supports_100_plus_named_subagents_with_chat_history() {
        let conv_id = format!("conv-100-subs-{}", uuid::Uuid::new_v4());
        for idx in 0..105 {
            let sub_id = format!("sub_{}_{}", idx + 1, conv_id);
            let name = default_subagent_name(idx, "", "Test Runner");
            upsert_subagent(SubagentStatus {
                id: sub_id.clone(),
                conv_id: conv_id.clone(),
                name: name.clone(),
                role: "Test Runner".to_string(),
                mode: "code".to_string(),
                status: "running".to_string(),
                last_step: "Démarrage...".to_string(),
                messages: vec![SubagentChatEntry {
                    kind: "user".to_string(),
                    title: "Mission assignée".to_string(),
                    text: format!("Exécuter la suite de tests #{idx}"),
                    timestamp: "12:00:00".to_string(),
                }],
            });
            record_subagent_event(
                &sub_id,
                Some("finished"),
                Some("Terminé ✓".to_string()),
                Some(SubagentChatEntry {
                    kind: "action".to_string(),
                    title: "Outil · terminal".to_string(),
                    text: "{\"command\":\"cargo test\"}".to_string(),
                    timestamp: "12:00:01".to_string(),
                }),
            );
        }
        let all = list_subagents(&conv_id);
        assert_eq!(all.len(), 105, "must support 100+ sub-agents with no cap");
        assert!(all[0].name.contains("Camille #1"));
        assert_eq!(all[0].messages.len(), 2);
        assert_eq!(all[0].messages[0].kind, "user");
        assert_eq!(all[0].messages[1].kind, "action");
        assert_eq!(all[104].status, "finished");
    }

    #[test]
    fn repo_symbol_map_and_pre_finish_auto_audit_work_deterministically() {
        let dir = std::env::temp_dir().join(format!("mashflow-auto-audit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub struct EngineState {}\npub fn compute_score() -> u32 {\n    42\n}\n",
        )
        .unwrap();

        // AUTO-7: Repo map extracts symbols with line numbers
        let map = build_workspace_repo_map(&dir, 1_000);
        assert!(map.contains("src/lib.rs"), "map={map}");
        assert!(map.contains("struct EngineState@L1"), "map={map}");
        assert!(map.contains("fn compute_score@L2"), "map={map}");

        // AUTO-1: Pre-finish audit catches broken syntax or failing tests with 0 LLM calls
        std::fs::write(dir.join("src/broken.json"), "{\"unclosed\": [1, 2}").unwrap();
        let conv = store::create_conversation("audit test", None).unwrap();
        let director = store::DirectorState::default();
        let cfg = LlmConfig::default();
        let prefs = Prefs::default();
        let recent_calls = vec![
            (
                "write_file".to_string(),
                "{\"path\":\"src/broken.json\"}".to_string(),
                false,
            ),
            (
                "terminal".to_string(),
                "{\"command\":\"cargo test\"}".to_string(),
                true,
            ),
        ];
        let rejection = director_audit_before_finish(
            &conv.id,
            &dir,
            &director,
            &cfg,
            &prefs,
            &recent_calls,
            "Terminé",
        );
        let _ = store::delete_conversation(&conv.id);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(rejection.is_some());
        let msg = rejection.unwrap();
        assert!(msg.contains("src/broken.json"));
        assert!(msg.contains("cargo test"));
    }

    #[test]
    fn director_script_enforces_prohibitions_folders_and_task_autocompletion() {
        let conv = store::create_conversation("director script test", None).unwrap();
        let cfg = LlmConfig::default();
        let prefs = Prefs::default();
        let events = vec![json!({
            "kind": "MessageEvent",
            "source": "user",
            "llm_message": {
                "role": "user",
                "content": [{"type": "text", "text": "Optimise le moteur. Ne touche pas à src/legacy/ ni à config.toml. N'utilise pas de navigateur. Ne ferme pas mon application."}]
            }
        })];
        let director = sync_director_state(&conv.id, &events, &cfg, &prefs);
        assert!(director.forbidden_paths.iter().any(|p| p == "src/legacy"));
        assert!(director.forbidden_paths.iter().any(|p| p == "config.toml"));

        // 1. Blocks multi_edit inside forbidden folder `src/legacy`
        let blocked_multi = director_check_before_tool(
            &conv.id,
            &director,
            "multi_edit",
            &json!({"edits": [{"path": "src/legacy/old.rs", "old_str": "a", "new_str": "b"}]}),
            &[],
        );
        assert!(blocked_multi.is_some());

        // 2. Blocks terminal deleting/modifying forbidden file
        let blocked_rm = director_check_before_tool(
            &conv.id,
            &director,
            "terminal",
            &json!({"command": "rm -f config.toml"}),
            &[],
        );
        assert!(blocked_rm.is_some());

        // 3. Blocks browser tool and process-killing commands from prohibitions
        assert!(director_check_before_tool(&conv.id, &director, "browser", &json!({}), &[]).is_some());
        assert!(director_check_before_tool(
            &conv.id,
            &director,
            "terminal",
            &json!({"command": "taskkill /F /IM app.exe"}),
            &[],
        )
        .is_some());

        // 4. Auto-completes remaining pending tasks on clean finish
        store::set_tasks(
            &conv.id,
            &[store::TaskItem {
                text: "Étape 1".into(),
                status: "in_progress".into(),
                created_at: None,
                finished_at: None,
            }],
        )
        .unwrap();
        let finish_check = director_audit_before_finish(
            &conv.id,
            std::path::Path::new("."),
            &director,
            &cfg,
            &prefs,
            &[],
            "Terminé",
        );
        assert!(finish_check.is_none());
        let tasks_after = store::read_tasks(&conv.id);
        let _ = store::delete_conversation(&conv.id);
        assert_eq!(tasks_after[0].status, "done");
    }

    #[test]
    fn director_blocks_external_terminals_and_redundant_compilations_without_file_edits() {
        let conv = store::create_conversation("vm build guard test", None).unwrap();
        let director = store::DirectorState::default();

        // 1. External terminal escapes (`Start-Process`, `start cmd`, `cmd /c start`, `wt.exe`) are strictly blocked
        for escape_cmd in [
            "Start-Process powershell -ArgumentList 'cargo build'",
            "start cmd /k cargo build",
            "cmd /c start cargo run",
            "wt.exe -d . cargo build",
            "saps cargo -ArgumentList 'build'",
        ] {
            assert!(
                tools::is_external_terminal_escape(escape_cmd).is_some(),
                "must detect external terminal escape: {escape_cmd}"
            );
            let blocked = director_check_before_tool(
                &conv.id,
                &director,
                "terminal",
                &json!({"command": escape_cmd}),
                &[],
            );
            assert!(
                blocked.is_some(),
                "director must block external terminal escape: {escape_cmd}"
            );
        }

        // 2. Normalized build signatures collapse cosmetic flag tweaks (`--release`, `-q`, `2>&1`, `--workspace`, `| Select-Object`)
        assert_eq!(
            normalize_terminal_command_signature("cargo build"),
            normalize_terminal_command_signature(
                "cd crates/app && cargo build --release -q --workspace --color=never 2>&1 | Select-Object -First 30"
            )
        );

        // 3. Repeating a build command (even with flag/timeout variations) without editing any file in between is blocked
        let recent_without_edit = vec![
            (
                "terminal".to_string(),
                "{\"command\":\"cargo build\",\"timeout\":180}".to_string(),
                false,
            ),
            (
                "read_file".to_string(),
                "{\"path\":\"src/main.rs\"}".to_string(),
                false,
            ),
        ];
        let redundant_build = director_check_before_tool(
            &conv.id,
            &director,
            "terminal",
            &json!({"command": "cargo build --release -q 2>&1", "timeout": 300}),
            &recent_without_edit,
        );
        assert!(
            redundant_build.is_some(),
            "must block repeated compilation with minor flag changes when no file was edited"
        );

        // 4. Once a source file is modified (`edit_file` / `write_file`), recompiling is allowed again
        let recent_with_edit = vec![
            (
                "terminal".to_string(),
                "{\"command\":\"cargo build\"}".to_string(),
                true,
            ),
            (
                "edit_file".to_string(),
                "{\"path\":\"src/main.rs\",\"old_str\":\"a\",\"new_str\":\"b\"}".to_string(),
                false,
            ),
        ];
        let allowed_after_edit = director_check_before_tool(
            &conv.id,
            &director,
            "terminal",
            &json!({"command": "cargo build"}),
            &recent_with_edit,
        );
        let _ = store::delete_conversation(&conv.id);
        assert!(
            allowed_after_edit.is_none(),
            "must allow recompilation after a file modification"
        );
    }

    #[test]
    fn routes_reasoning_effort_from_speed_to_max() {
        // 1. Trivial greeting or explicit fast request -> "none" (Speed)
        assert_eq!(
            route_reasoning_effort_for_prompt("salut ça va", "code", 0, 0),
            "none"
        );
        assert_eq!(
            route_reasoning_effort_for_prompt("Donne une réponse rapide sans réflexion", "code", 0, 0),
            "none"
        );
        // 2. Simple single-item coding change -> "low"
        assert_eq!(
            route_reasoning_effort_for_prompt("ajoute un commentaire ici", "code", 0, 0),
            "low"
        );
        // 3. Multi-keyword coding/UI task -> "medium"
        assert_eq!(
            route_reasoning_effort_for_prompt(
                "ajoute un bouton dans l'ui et corrige la fonction associée",
                "code",
                0,
                0
            ),
            "medium"
        );
        // 4. Complex bug with error recovery -> "high" or "max"
        assert!(matches!(
            route_reasoning_effort_for_prompt(
                "corrige le bug de concurrence async dans l'architecture du routeur",
                "debug",
                1,
                2
            ),
            "high" | "max"
        ));
        // 5. Explicit max or deep architectural audit with multiple errors -> "max"
        assert_eq!(
            route_reasoning_effort_for_prompt(
                "Fais un audit complet de l'architecture, refactor la concurrence et corrige la race condition",
                "architect",
                2,
                4
            ),
            "max"
        );
    }

    #[test]
    fn compute_safe_input_budget_reserves_more_headroom_for_high_effort() {
        let max_b = compute_safe_input_budget(65_536, "max");
        let low_b = compute_safe_input_budget(65_536, "low");
        assert!(max_b < low_b, "max effort must reserve more output headroom than low");
        assert!(max_b >= 35_000 && max_b <= 45_000);
        assert!(compute_safe_input_budget(4_096, "max") >= 1_500);
        assert!(compute_safe_input_budget(1_048_576, "max") > 850_000);
    }

    #[test]
    fn fit_messages_to_context_budget_preserves_system_goal_and_tool_pairs() {
        let mut messages = vec![
            json!({"role": "system", "content": "You are a helpful coding agent."}),
            json!({"role": "user", "content": "Fix the renderer bug in Renderer.java"}),
        ];
        for i in 0..10 {
            let cid = format!("call_{i}");
            messages.push(json!({
                "role": "assistant",
                "content": format!("Step {i} analysis {}", "a".repeat(400)),
                "reasoning_content": "r".repeat(600),
                "tool_calls": [{
                    "id": cid,
                    "type": "function",
                    "function": {"name": "read_file", "arguments": "{\"path\":\"Renderer.java\"}"}
                }]
            }));
            messages.push(json!({
                "role": "tool",
                "tool_call_id": cid,
                "content": format!("file chunk {i}: {}", "x".repeat(2500))
            }));
        }
        messages.push(json!({"role": "user", "content": "Now apply the exact patch."}));

        let tools = vec![json!({
            "type": "function",
            "function": {"name": "read_file", "description": "Read a file", "parameters": {"type": "object"}}
        })];
        let before = llm::estimate_request_tokens(&messages, &tools);
        assert!(before > 6_000, "fixture should start well above target budget");

        let actions = fit_messages_to_context_budget(&mut messages, &tools, 2_500);
        let after = llm::estimate_request_tokens(&messages, &tools);
        assert!(actions > 0);
        assert!(
            after <= 2_500,
            "compacted messages ({after} est tokens) must fit within budget 2500"
        );
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["role"], "user");
        assert!(messages[1]["content"].as_str().unwrap().contains("Renderer.java"));
        assert_eq!(messages.last().unwrap()["content"], "Now apply the exact patch.");

        // Invariant: every `role == "tool"` message must belong to the preceding assistant tool_calls
        let mut active_call_ids: Vec<String> = Vec::new();
        for msg in &messages {
            match msg["role"].as_str().unwrap_or("") {
                "assistant" => {
                    active_call_ids = msg
                        .get("tool_calls")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|tc| tc["id"].as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                }
                "tool" => {
                    let tid = msg["tool_call_id"].as_str().unwrap_or("");
                    assert!(
                        active_call_ids.iter().any(|id| id == tid),
                        "orphaned tool response `{tid}` after compaction"
                    );
                }
                _ => {
                    active_call_ids.clear();
                }
            }
        }
    }
}

