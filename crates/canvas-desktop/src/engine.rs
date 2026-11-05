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

pub fn spawn_with_prefs(
    id: String,
    workspace: PathBuf,
    config: LlmConfig,
    prefs: Prefs,
    cancel: Arc<AtomicBool>,
    notify: impl Fn(EngineMsg) + Send + Sync + 'static,
) {
    std::thread::spawn(move || {
        let workspace = tools::coerce_windows_drive_root(&workspace);
        store::set_status(&id, "running");
        notify(EngineMsg::Changed(id.clone()));
        let status = match agent_loop(&id, &workspace, &config, &prefs, &cancel, &notify) {
            Ok(()) => "finished",
            Err(error) if error == "cancelled" => {
                // If force_stop in the UI already handled cancellation (or started a new run), exit quietly.
                if store::read_conversation(&id)
                    .and_then(|c| c.execution_status)
                    .as_deref()
                    == Some("interrupted")
                {
                    store::set_status(&id, "interrupted");
                }
                return;
            }
            Err(error) => {
                let _ = store::append_event(
                    &id,
                    json!({"kind": "AgentErrorEvent", "source": "agent", "error": error}),
                );
                "error"
            }
        };
        store::set_status(&id, status);
        notify(EngineMsg::Changed(id.clone()));
        notify(EngineMsg::Done(id));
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

/// Available Reasoning Effort levels `(id, label, desc_en, desc_fr)` from `"none"` to `"max"`.
pub const REASONING_EFFORTS: &[(&str, &str, &str, &str)] = &[
    (
        "none",
        "none",
        "No reasoning — instant direct response",
        "Pas de réflexion — réponse directe instantanée",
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

pub fn reasoning_effort_system_prompt(effort: &str) -> &'static str {
    match crate::llm::normalize_reasoning_effort(effort) {
        "none" => "\
<reasoning_effort level=\"none\">
Effort de réflexion : NONE. N'émets aucun bloc `<think>...</think>`. Appelle tes outils ou réponds directement.
</reasoning_effort>",
        "low" => "\
<reasoning_effort level=\"low\">
Effort de réflexion : LOW. Reste ultra-concis : n'émets pas de bloc `<think>` avant les appels d'outils simples (`read_file`, `glob`, `grep`, `update_tasks`).
</reasoning_effort>",
        "medium" => "\
<reasoning_effort level=\"medium\">
Effort de réflexion : MEDIUM. Sois efficace en tokens : n'émets pas de long monologue `<think>` avant des lectures de fichiers routinières ; réserve une courte réflexion (`<think>...</think>`, 1 à 3 phrases max) uniquement aux décisions d'architecture ou de débogage.
</reasoning_effort>",
        "max" => "\
<reasoning_effort level=\"max\">
Effort de réflexion : MAX. Analyse rigoureusement l'architecture, les cas limites et la cause racine avant les étapes complexes. Si le modèle ne génère pas de `reasoning_content` natif, place ta réflexion entre `<think>` et `</think>`.
</reasoning_effort>",
        _ => "\
<reasoning_effort level=\"high\">
Effort de réflexion : HIGH. Raisonne avec précision sur la cause racine et la vérification, tout en restant concis lors des appels d'outils d'exploration pour économiser les tokens.
</reasoning_effort>",
    }
}

/// Builds the specialized prompt injected when the user runs `/forge`, `/create-skill`, `/create-mcp`, or `/create-plugin`.
pub fn build_extension_creation_prompt(target_kind: &str, user_request: &str) -> String {
    let kind_label = match target_kind {
        "skill" => "SKILL (Playbook `SKILL.md` + scripts optionnels)",
        "mcp" => "SERVEUR MCP (JSON-RPC 2.0 stdio ou HTTP/SSE)",
        "plugin" => "PLUGIN COMPLET (`SKILL.md` + Serveur MCP + `plugin.json`)",
        _ => "EXTENSION DYNAMIQUE (Skill, Serveur MCP ou Plugin complet selon le besoin)",
    };
    let forced_kind_hint = match target_kind {
        "skill" | "mcp" | "plugin" => format!("Utilise `kind: \"{target_kind}\"` dans ton appel à `create_extension`."),
        _ => "Choisis automatiquement `kind: \"skill\"`, `\"mcp\"` ou `\"plugin\"` dans `create_extension` selon ce qui répond le mieux à la demande.".to_string(),
    };
    format!(
        "<extension_forge_directive>\n\
[⚡ FORGE DYNAMIQUE D'EXTENSIONS IA — HOT-RELOAD SANS RELANCER L'APPLICATION]\n\
Cible demandée : **{kind_label}**\n\
Demande de l'utilisateur : {user_request}\n\n\
Protocole d'exécution obligatoire :\n\
1. **Conception de Production** :\n\
   - Pour un **Skill (`kind: \"skill\"`)** : Rédige un `skill_markdown` ultra-complet, structuré et actionnable (règles d'architecture, étapes de vérification, patterns de code, cas limites) + un script utilitaire (`script_filename` / `script_content`) si pertinent.\n\
   - Pour un **Serveur MCP (`kind: \"mcp\"`)** : Si c'est un serveur local sur mesure, écris un script serveur MCP JSON-RPC 2.0 complet et autonome dans `script_content` (ex: `server.py` en Python standard `sys.stdin`/`sys.stdout` gérant `initialize`, `notifications/initialized`, `tools/list` et `tools/call` sans dépendance externe lourde) OU configure `mcp_command` / `mcp_args` / `mcp_url`.\n\
   - Pour un **Plugin (`kind: \"plugin\"`)** : Combine à la fois le playbook `skill_markdown` ET le serveur MCP (`script_filename` + `script_content` ou `mcp_command` / `mcp_url`) dans un seul appel `create_extension`.\n\
2. **Enregistrement & Hot-Reload Immédiat (`create_extension`)** :\n\
   - Appelle l'outil natif **`create_extension`** ({forced_kind_hint}).\n\
   - N'essaie JAMAIS d'écrire manuellement dans `%APPDATA%\\.MashFlow` avec `write_file` (protégé par la Sandbox VM) : passe exclusivement par `create_extension` qui enregistre l'extension globalement ET la synchronise dans le workspace (`.skills/` ou `.mcp/`).\n\
3. **Vérification & Utilisation à Chaud (0 redémarrage)** :\n\
   - Dès l'étape suivant `create_extension`, le moteur hot-reload automatiquement les Skills et `McpPool`.\n\
   - Si tu as créé un serveur MCP ou un Plugin avec MCP, appelle immédiatement un de ses nouveaux outils `mcp__<slug>__<tool>` (ou `create_extension` avec `kind: \"list\"`) pour prouver qu'il fonctionne en direct sans relancer l'application, puis appelle `finish` avec un résumé clair.\n\
</extension_forge_directive>"
    )
}

/// Returns the specialized System Prompt directive tailored to the active `agent_mode` (#9).
pub fn mode_system_prompt(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "architect" | "architecte" | "plan" => "\
<agent_mode_directive mode=\"architect\">
Tu opères en **MODE ARCHITECTE (Conception & Planification Système)**.
Règles de comportement obligatoires :
1. **Cartographie & Analyse d'abord** : Inspecte les fichiers clés (`glob`, `grep`, `read_file`) pour comprendre l'architecture existante, les contrats d'interface et les dépendances avant toute proposition.
2. **Plan d'Architecture Structuré** : Présente un plan technique clair (composants impactés, flux de données, cas limites, compromis de performance/sécurité, étapes d'implémentation ordonnées).
3. **Modifications Chirurgicales** : Si l'utilisateur demande uniquement un plan ou une analyse, n'édite pas le code sans validation ; s'il demande d'implémenter avec rigueur architecturale, applique le plan étape par étape avec une séparation stricte des responsabilités.
4. **Mémoire Projet** : Documente les décisions d'architecture structurantes dans `MASHFLOW.md` via `project_memory` si pertinent.
</agent_mode_directive>",
        "debug" | "debugger" | "fix" => "\
<agent_mode_directive mode=\"debug\">
Tu opères en **MODE DEBUG (Investigation & Analyse de Cause Racine — RCA)**.
Règles de comportement obligatoires :
1. **Zéro supposition aveugle** : Ne devine jamais. Localise les logs, stack traces et chemins d'exécution exacts avec `grep` et `read_file`.
2. **Hypothèse & Reproduction** : Formule la cause racine précise (état invalide, concurrence, off-by-one, typage, cycle de vie) et vérifie-la.
3. **Correctif Minimal & Atomique** : Utilise `edit_file` ou `multi_edit` pour corriger la cause racine exacte sans introduire de régression ni de refactoring superflu.
4. **Preuve de Résolution** : Exécute systématiquement la compilation ou le test pertinent via `terminal` pour prouver que le bug a disparu avant d'appeler `finish`.
</agent_mode_directive>",
        "autonomous" | "autonome" | "goal" => "\
<agent_mode_directive mode=\"autonomous\">
Tu opères en **MODE AUTONOME / GOAL (Exécution End-to-End & Swarm Multi-Agents)**.
Règles de comportement obligatoires :
1. **Autonomie Totale** : Ne t'arrête JAMAIS à mi-chemin pour poser des questions triviales. Prends les meilleures décisions d'ingénierie et exécute la tâche à 100% jusqu'au bout.
2. **Parallélisation Illimitée par Sous-Agents (`spawn_subagent`)** : Pour les recherches larges ou tâches indépendantes, délègue à autant de sous-agents nommés que nécessaire en parallèle via `spawn_subagent` (`tasks: [...]`, sans aucune limite : 1, 10, 50 ou 100+ sous-agents).
3. **Éditions Atomiques Multi-Fichiers** : Privilégie `multi_edit` et `apply_patch` pour coordonner les modifications sur plusieurs fichiers.
4. **Boucle d'Auto-Vérification Stricte** : Tant que la compilation ou les tests échouent, analyse l'erreur, corrige-la et relance la vérification jusqu'à obtenir un état 100% fonctionnel avant d'appeler `finish`.
</agent_mode_directive>",
        "fast" | "rapide" | "ask" => "\
<agent_mode_directive mode=\"fast\">
Tu opères en **MODE RAPIDE (Exécution Éclair & Concision Maximale)**.
Règles de comportement obligatoires :
1. **Minimum d'étapes** : Va droit au but en un minimum absolu d'appels d'outils.
2. **Zéro détour** : Si la réponse est connue ou ne nécessite qu'une lecture ciblée (`read_file` / `grep`), réponds immédiatement de façon claire, directe et synthétique.
3. **Modifications directes** : Pour une micro-modification, applique-la en un seul `edit_file` ou `multi_edit` puis appelle `finish` immédiatement.
</agent_mode_directive>",
        _ => "\
<agent_mode_directive mode=\"code\">
Tu opères en **MODE CODE (Ingénieur Logiciel Full-Stack Senior)**.
Règles de comportement obligatoires :
1. **Code de Production** : Écris du code propre, idiomatique, complet (aucun `TODO` ou stub inachevé) et respectant le style existant du projet.
2. **Outils Atomiques** : Utilise `read_file` / `grep` pour vérifier le contexte exact, puis `edit_file`, `multi_edit` ou `apply_patch` pour des modifications propres et sans effet de bord.
3. **Vérification** : Vérifie que tes modifications compilent et fonctionnent proprement avant d'appeler `finish`.
</agent_mode_directive>",
    }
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
    for filename in [PROJECT_MEMORY_FILE, LEGACY_PROJECT_MEMORY_FILE, "AGENTS.md", "CLAUDE.md"] {
        let path = workspace.join(filename);
        if path.is_file() {
            if let Ok(content) = std::fs::read_to_string(&path) {
                let trimmed = content.trim();
                if !trimmed.is_empty() {
                    let clipped: String = trimmed.chars().take(3_500).collect();
                    sections.push(format!("### {filename}\n{clipped}"));
                }
            }
        }
    }
    // Never inject the same memory twice when both file names exist.
    if sections.len() > 1
        && sections[0].starts_with(&format!("### {PROJECT_MEMORY_FILE}"))
        && sections[1].starts_with(&format!("### {LEGACY_PROJECT_MEMORY_FILE}"))
    {
        sections.swap_remove(1);
    }
    if sections.is_empty() {
        String::new()
    } else {
        format!(
            "\n\n<project_memory>\nPersistent project instructions & learned rules from workspace:\n{}\n</project_memory>",
            sections.join("\n\n")
        )
    }
}

/// Initializes `<workspace>/MASHFLOW.md` with detected stack, structure, and conventions (#7 `/init`).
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
    let content = format!(
        "# MASHFLOW — Mémoire & Instructions du Projet\n\n\
## 1. Aperçu Technique\n\
- **Dossier Workspace** : `{}`\n\
- **Stack détectée** : {}\n\
- **Branche Git** : `{}`\n\
- **Structure racine** : {}\n\n\
## 2. Conventions & Architecture\n\
- Préserver le style et l'architecture existante des fichiers modifiés.\n\
- Privilégier les modifications atomiques (`edit_file`, `multi_edit`, `apply_patch`).\n\n\
## 3. Règles & Préférences Apprises (`/learn`)\n\
- Toujours répondre dans la langue de l'utilisateur.\n",
        workspace.display(),
        stack,
        branch,
        if top_entries.is_empty() {
            "(vide)".to_string()
        } else {
            top_entries.join(", ")
        }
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
        let workspace = tools::coerce_windows_drive_root(&workspace);
        let (base_url, api_key, model) = resolve_tier_endpoint(&config, &prefs, "balanced");
        let sub_provider = crate::providers::provider_for_base_url(&base_url).unwrap_or("");
        let sub_tool_defs: Vec<Value> = tools::definitions()
            .into_iter()
            .filter(|t| {
                let n = t["function"]["name"].as_str().unwrap_or("");
                n != "spawn_subagent" && n != "ask_user_question"
            })
            .collect();

        let sub_effort = prefs.reasoning_effort.clone();
        let sys = format!(
            "You are `{name}`, a specialized autonomous sub-agent (`{role}`) spawned in MashFlow.\n\
Workspace: {}\n\n{}\n\n{}\n\n\
Execute the follow-up instruction thoroughly using the available tools, then call `finish` with a concise, high-signal report.",
            workspace.display(),
            mode_system_prompt(&mode),
            reasoning_effort_system_prompt(&sub_effort)
        );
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
        policy.extra_folders = store::read_extra_folders(&conv_id)
            .into_iter()
            .chain(store::read_extra_folders(&sub_id))
            .map(PathBuf::from)
            .collect();

        let mut final_output = String::new();
        let mut had_err = false;
        let mut step = 0usize;

        loop {
            if cancel.load(Ordering::Relaxed) {
                had_err = true;
                final_output = "[Cancelled]".to_string();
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
                break;
            }
            let mut streamed_text = String::new();
            let mut streamed_reason = String::new();
            let comp = {
                let mut on_text = |chunk: &str| {
                    streamed_text.push_str(chunk);
                    notify(EngineMsg::Stream(sub_id.clone(), chunk.to_string()));
                };
                let mut on_reason = |chunk: &str| {
                    streamed_reason.push_str(chunk);
                    notify(EngineMsg::Reasoning(sub_id.clone(), chunk.to_string()));
                };
                match llm::complete_streaming_with_effort(
                    &base_url,
                    &api_key,
                    &model,
                    &msgs,
                    &sub_tool_defs,
                    &sub_effort,
                    &cancel,
                    &mut on_text,
                    &mut on_reason,
                ) {
                    Ok(c) => c,
                    Err(e) => {
                        had_err = true;
                        final_output = format!("Sub-agent LLM error: {e}");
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
                        break;
                    }
                }
            };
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
                final_output = comp.text;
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
                    final_output = parsed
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
                            text: final_output.trim().to_string(),
                            timestamp: subagent_now_hm(),
                        }),
                    );
                    let _ = store::append_event(
                        &sub_id,
                        json!({
                            "kind": "MessageEvent",
                            "source": "agent",
                            "llm_message": {"role": "assistant", "content": text_block(&final_output)},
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

                let res = tools::execute_with_policy(
                    &tc.name,
                    &parsed,
                    &workspace,
                    &cancel,
                    &policy,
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
                notify(EngineMsg::Changed(conv_id.clone()));

                msgs.push(json!({
                    "role": "tool",
                    "tool_call_id": cid,
                    "content": res.text,
                }));
            }
            step += 1;
            if finished_now || step >= 20 {
                if !finished_now && final_output.trim().is_empty() {
                    final_output = comp.text.clone();
                }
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
        notify(EngineMsg::Done(sub_id));
        notify(EngineMsg::Changed(conv_id));
    });
}

fn spawn_subagent_tool_definition() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "spawn_subagent",
            "description": "Spawn any number of specialized autonomous sub-agents in parallel (no limit: 1, 10, 50, or 100+ sub-agents) to research, audit, debug, test, or implement independent subtasks concurrently. Give each sub-agent a human-readable `name` and `role`. Each sub-agent runs with its own isolated context and live chat in the sidebar, and returns its report.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Human-readable name for the sub-agent (e.g. 'Camille', 'Lucas — Audit UI', 'Agent #1')"},
                    "role": {"type": "string", "description": "Role title if spawning a single sub-agent (e.g. 'Codebase Explorer', 'Bug Hunter', 'Test Runner')"},
                    "prompt": {"type": "string", "description": "Detailed task instructions if spawning a single sub-agent"},
                    "mode": {"type": "string", "description": "Optional agent mode: 'code', 'architect', 'debug', 'autonomous', or 'fast'"},
                    "tasks": {
                        "type": "array",
                        "description": "Unlimited list of parallel sub-agent tasks to execute simultaneously (can contain 1 to 100+ sub-agents without any limit)",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": {"type": "string", "description": "Human-readable name for this sub-agent (e.g. 'Camille', 'Lucas', 'Agent #42')"},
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
                "\n\n## Active Agent Profile ({})\n{}",
                profile.name,
                profile.system_prompt.trim()
            ));
        }
    }

    prompt.push_str(&load_project_memory(workspace));

    if !prefs.global_instructions.trim().is_empty() {
        prompt.push_str(&format!(
            "\n\n## Global Instructions\n{}",
            prefs.global_instructions.trim()
        ));
    }

    if prefs.critic_enabled {
        prompt.push_str(
            "\n\n## Verification & Self-Critique\nBefore calling the `finish` tool, verify your changes by running relevant tests, build checks, or file inspections. Summarize the verification evidence in your final response.",
        );
    }

    if prefs.iterative_refinement {
        prompt.push_str(
            "\n\n## Iterative Refinement\nIf a command or test fails, analyze the root cause, refine your implementation, and re-verify before finishing.",
        );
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
        "You are MashFlow, a staff-level autonomous software engineering agent.\nYour goal is to solve the user's request with precision, safety, and minimal wasted iterations. Always respond in the user's language.\nWhen the task is complete, call the `finish` tool with a clear, structured summary.".to_string()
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
- OS: {os} (Shell: {shell})\n\
- Active Workspace: {dir}\n\
- Detected Stack: {stack}\n\
- Git Branch: {branch}\n\
- Active Agent Mode: {mode}\n\
- Reasoning Effort: {effort}\n\
</environment>\n\n\
<tool_routing_policy>\n\
Follow this tool selection hierarchy:\n\
1. Exploration & Reading: Prefer `glob`, `grep`, and `read_file` (with targeted `start_line`/`end_line`) over raw shell commands. Batch multiple tool calls in a single turn whenever possible.\n\
2. Code Modification: Use `edit_file` for single replacements, `multi_edit` or `apply_patch` for multi-hunk/multi-file atomic edits, and `write_file` when creating new files.\n\
3. Parallel Sub-Agents (`spawn_subagent`): Use `spawn_subagent` only when tasks genuinely benefit from parallelization across distinct modules or when requested by the user; do not spawn sub-agents to re-read files you have already inspected directly.\n\
4. Project Memory (`project_memory`): Use `project_memory` (action: `read` / `learn` / `write`) to persist learned project conventions in `MASHNAIS.md`.",
        mode_system_prompt(&prefs.agent_mode),
        reasoning_effort_system_prompt(&prefs.reasoning_effort),
        dir = workspace.display(),
        mode = prefs.agent_mode,
        effort = crate::llm::normalize_reasoning_effort(&prefs.reasoning_effort),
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
        out.push_str("\n5. Connected MCP Servers (prioritize these for their domain):");
        for (srv, list) in by_server {
            out.push_str(&format!(
                "\n   - Server `{srv}` ({} tools: {})",
                list.len(),
                list.join(", ")
            ));
        }
        out.push_str("\n6. Terminal (`terminal`): Reserved for builds, tests, package managers, and git operations.");
    } else {
        out.push_str("\n5. Terminal (`terminal`): Use for builds, tests, package managers, and git operations.");
    }
    out.push_str("\n6. Visual Codex Browser & Virtual Mouse (`browser`): Use `browser` (actions: `open`, `screenshot`, `move_mouse`, `click`, `type`, `press_key`, `scroll`, `back`, `forward`, `reload`, `new_tab`) whenever you need to open websites, inspect web UI, take screenshots, or navigate interactively with the virtual mouse cursor at `(x, y)` coordinates (1280x800 viewport) or CSS `selector` / `text`. NEVER launch or reference Microsoft Edge (`msedge.exe`); if a script needs a headless browser executable path, always use `$env:MASHFLOW_BROWSER_PATH` (`os.environ.get('MASHFLOW_BROWSER_PATH')`, which points to `MashFlow.exe`).");
    out.push_str("\n7. Dynamic Extension Forge (`create_extension`): Use `create_extension` (`kind`: `\"skill\"` | `\"mcp\"` | `\"plugin\"` | `\"list\"`) whenever the user asks to create or add a Skill, an MCP server, or a Plugin. Everything created with `create_extension` is hot-reloaded immediately into the current session on the very next step without restarting the app or the AI (`use_skill` and `mcp__<server>__<tool>` become immediately callable).");
    out.push_str("\n8. Interactive User Question & Contradiction Arbitration (`ask_user_question`): Whenever the user contradicts an earlier instruction/prohibition later in the conversation (causing a conflict with the Director AI) or when a critical requirement is ambiguous, call `ask_user_question` with `question` and 2 to 5 AI-selected `options` (the UI automatically adds 1 free-form user prompt option, making 3 to 6 propositions in total, retracts the To-Do list while displaying the pop-up in its place, and returns the user's answer).");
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

    out.push_str(&load_project_memory(workspace));

    out.push_str(&crate::skills::adaptive_skills_section(
        skills,
        active_skill_names,
    ));

    out.push_str("\n\n<verification_and_security>");
    if prefs.restrict_to_workspace {
        out.push_str(&format!(
            "\n- WORKSPACE RESTRICTION: Do not create or modify any file outside `{}`.",
            workspace.display()
        ));
    }
    if prefs.block_dangerous_commands {
        out.push_str("\n- SHELL SAFETY: Never execute destructive commands (`rm -rf /`, disk formatting, unapproved `git reset --hard`) or expose secret keys.");
    }
    if prefs.critic_enabled || force_critic {
        out.push_str("\n- MANDATORY SELF-VERIFICATION: Before calling `finish` after modifying code, run relevant build/test checks, verify edge cases, and confirm no broken imports or unfinished stubs remain.");
    }
    if prefs.iterative_refinement {
        out.push_str("\n- ITERATIVE REFINEMENT: If a tool call or build fails, diagnose the exact root cause, fix it, and re-verify before concluding.");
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
                for (id, _, _) in &calls {
                    let output = results
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| "(no output)".to_string());
                    if index + 4 >= events.len() && output.contains("[Image: ") {
                        for line in output.lines() {
                            if line.trim().starts_with("[Image: ") && line.trim().ends_with(']') {
                                latest_tool_images.push(line.trim().to_string());
                            }
                        }
                    }
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": output}));
                }
                if !latest_tool_images.is_empty() {
                    let img_text = format!(
                        "[Visual Browser Screenshot]\n{}",
                        latest_tool_images.join("\n")
                    );
                    let content_val = build_user_content_with_images(&img_text);
                    if content_val.is_array() {
                        messages.push(json!({"role": "user", "content": content_val}));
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
        let keep_tail = keep_full_tail.clamp(4, 10);
        let max_chars = old_tool_output_chars.clamp(200, 1_500);
        let msg_len = messages.len();
        let boundary = msg_len.saturating_sub(keep_tail);
        let immediate_tail = msg_len.saturating_sub(3);
        for (idx, message) in messages.iter_mut().enumerate() {
            if message.get("role").and_then(Value::as_str) != Some("tool") {
                continue;
            }
            let cap = if idx < boundary {
                max_chars
            } else if idx < immediate_tail {
                12_000
            } else {
                32_000
            };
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
Tu es le module de condensation de mémoire (« Context Condenser ») d'un agent de programmation autonome.
Ta mission est de compresser la tranche d'historique fournie en un État de Session Technique ultra-dense et sans perte d'information critique.

Règles strictes :
1. Zéro blabla : style télégraphique, structuré et factuel.
2. Préservation absolue des identifiants : conserve TOUJOURS les chemins de fichiers exacts, les noms de fonctions/structs/classes, les commandes exactes et les messages d'erreur précis.
3. Anti-boucle : si une approche a échoué, note explicitement POURQUOI afin que l'agent ne la répète pas.
4. Fusion incrémentale : si un <compressed_session_state> existe déjà, fusionne-le avec les nouveaux événements.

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
Tu es un Architecte de Prompts (« Prompt Enhancer ») spécialisé dans le pilotage d'agents de développement logiciel autonomes.
Ton rôle est de réécrire et d'enrichir le prompt brut de l'utilisateur (<raw_prompt>) en tenant compte du contexte du projet (<workspace_context>) pour maximiser la qualité d'exécution de l'agent dès le premier essai.

Principes directeurs :
1. Fidélité absolue à l'intention : ne dénature jamais ce que veut l'utilisateur.
2. Explicitation de l'implicite : transforme les objectifs vagues en critères techniques concrets (UI/UX, gestion des cas limites, compatibilité, sécurité, validation).
3. Adaptation à la taille : garde une demande simple courte (3-6 lignes) ; structure une demande complexe avec des étapes claires et critères de validation.
4. Conservation de la langue et des contraintes négatives : rédige dans la MÊME langue que l'utilisateur et mets en gras toute interdiction explicite.
5. Sortie pure : réponds UNIQUEMENT avec le prompt amélioré, sans texte d'introduction ni balises autour.";

pub const ROUTER_SYSTEM_PROMPT: &str = "\
Tu es le Routeur Cognitif (« Model & Skill Router ») d'un harnais d'agent de programmation.
Analyse la requête, la préférence de routage de l'utilisateur et les compétences disponibles pour choisir le palier de modèle optimal (`target_tier`) et les skills à activer.

Paliers (`target_tier`) :
- \"fast\" : questions simples, explications rapides, traduction, commandes git basiques, micro-modifications triviales.
- \"balanced\" : développement de fonctionnalités standard, édition de 1 à 4 fichiers, UI, tests unitaires, débogage localisé.
- \"deep_reasoning\" : refactoring multi-fichiers complexe, architecture système, audit de sécurité, bugs subtils, ou si `last_turn_failed` est true.
- \"vision\" : dès que `has_images` est true ou analyse visuelle requise.

Adapte ton choix selon `user_preference` :
- \"price\" : privilégie \"fast\" sauf si tâche complexe ou échec précédent.
- \"fast\" : privilégie \"fast\" ou \"balanced\" pour minimiser la latence.
- \"balance\" : compromis optimal coût / vitesse / qualité.
- \"perf\" : privilégie \"balanced\" et \"deep_reasoning\" pour une qualité maximale.

Réponds UNIQUEMENT avec un objet JSON strict valide :
{
  \"target_tier\": \"fast\" | \"balanced\" | \"deep_reasoning\" | \"vision\",
  \"recommended_max_iterations\": 15,
  \"enable_critic_verification\": true,
  \"activated_skills\": [],
  \"routing_reason\": \"Explication courte\"
}";

pub const CRASH_RECOVERY_PROMPT: &str = "\
<crash_recovery_directive>
[AUTO-RECOVERY / REPRISE AUTOMATIQUE APRÈS FERMETURE OU CRASH]
L'application a été fermée ou a subi un arrêt inattendu pendant que tu exécutais cette tâche.

Protocole de reprise autonome obligatoire :
1. Vérification de l'état réel (`State Audit`) : Avant toute modification, inspecte l'état actuel du disque (`git status`, `read_file` sur les derniers fichiers ciblés) pour vérifier quelles actions ont réellement abouti avant l'interruption.
2. Idempotence & Intégrité : Ne réapplique pas aveuglément une modification déjà présente et répare tout fichier éventuellement laissé dans un état partiel.
3. Reprise des outils interrompus : Si une commande (`terminal`) ou un appel d'outil a été interrompu par la fermeture, relance-le proprement si nécessaire.
4. Continuité totale : Poursuis et termine l'objectif initial de l'utilisateur en totale autonomie, sans lui demander de confirmation intermédiaire, puis appelle `finish` avec un résumé complet.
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
        (
            prefs.router_classifier_provider.trim(),
            prefs.router_classifier_model.trim(),
        ),
        (
            prefs.router_fast_provider.trim(),
            prefs.router_fast_model.trim(),
        ),
        (config.active.as_str(), ""),
    ] {
        let prov = candidate.0;
        if prov.is_empty() {
            continue;
        }
        if prov == "ollama" || config.has_configured_key(prov) {
            let base = config.base_url_for(prov);
            let key = config
                .api_key_for(prov)
                .unwrap_or_else(|| "ollama".to_string());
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

        let mut summary = if prefs.condenser_use_llm {
            if let Some((base_url, api_key, model)) = helper_endpoint_for(config, prefs) {
                let mut transcript = String::new();
                for ev in old_slice {
                    match kind(ev) {
                        "MessageEvent" => {
                            if let Some(msg) = ev.get("llm_message") {
                                let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
                                let text: String = message_text(msg.get("content").unwrap_or(&Value::Null))
                                    .chars()
                                    .take(600)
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
                                    .take(300)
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
                                .take(1200)
                                .collect();
                            transcript.push_str(&format!("[tool_result]: {obs}\n"));
                        }
                        _ => {}
                    }
                }
                // max_tokens = 0 => unlimited output tokens for the Context Condenser
                match llm::complete_once(
                    &base_url,
                    &api_key,
                    &model,
                    CONDENSER_SYSTEM_PROMPT,
                    &transcript,
                    0,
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

        let director = store::load_director_state(id);
        let dir_block = format_director_system_block(&director);
        if !dir_block.is_empty() {
            summary.push_str("\n\n");
            summary.push_str(&dir_block);
        }

        let removed = store::replace_old_events_with_summary(id, keep, &summary)?;
        let compacted = store::compact_conversation(id, keep, max_tool_chars)?;
        return Ok((removed + compacted, used_llm));
    }

    let compacted = store::compact_conversation(id, keep, max_tool_chars)?;
    Ok((compacted, false))
}

pub const DIRECTOR_OBSERVER_PROMPT: &str = "\
Tu es le **Directeur IA (Superviseur & Gardien de la Mémoire)** d'un agent de développement (notamment de jeux vidéo et d'applications).
Ta mission est d'observer les messages de l'utilisateur dans l'ordre chronologique et d'extraire l'état exact et le plus récent des règles à faire respecter par l'agent principal :
1. `current_objective` : L'objectif actuel le plus récent de l'utilisateur (si l'utilisateur a changé d'avis ou donné une nouvelle étape, retiens la plus récente).
2. `prohibitions` : TOUTES les interdictions ACTIVES données par l'utilisateur (« ne fais pas X », « interdit de toucher à Y », « n'utilise jamais Z », « ne ferme pas mon app »). IMPORTANT : Si un message plus récent de l'utilisateur lève ou remplace clairement une ancienne interdiction, SUPPRIME l'ancienne interdiction de cette liste pour éviter tout blocage contradictoire.
3. `obligations` : TOUTES les obligations et contraintes techniques actives (« tu dois toujours... », « obligatoire... », « garde le style... »), mises à jour selon les consignes les plus récentes (supprime celles qui ont été remplacées par un nouveau choix de l'utilisateur).
4. `forbidden_paths` : Les noms de fichiers ou dossiers précis que l'utilisateur a formellement interdit de modifier ou supprimer (retire tout fichier que l'utilisateur demande désormais de modifier dans un message plus récent).
5. `active_conflict` : Si le dernier message de l'utilisateur semble contredire une interdiction ou obligation précédente de manière ambiguë (conflit entre une ancienne règle du Directeur et la nouvelle demande), décris brièvement ce conflit (ou laisse `\"\"` s'il n'y a pas d'ambiguïté).
6. `conflict_options` : Si `active_conflict` est non vide, propose entre 2 et 5 choix clairs pour que l'agent pose la question à l'utilisateur via `ask_user_question`.

Réponds UNIQUEMENT avec un objet JSON strict valide :
{
  \"current_objective\": \"...\",
  \"prohibitions\": [\"...\"],
  \"obligations\": [\"...\"],
  \"forbidden_paths\": [\"...\"],
  \"active_conflict\": \"\",
  \"conflict_options\": []
}";

pub const DIRECTOR_AUDIT_PROMPT: &str = "\
Tu es le **Directeur IA (Superviseur d'Exécution)**.
Vérifie si l'agent principal a respecté les INTERDICTIONS ABSOLUES et les OBLIGATIONS ACTIVES de l'utilisateur lors de ses dernières actions et dans sa réponse finale.
- Si tout est respecté, réponds : {\"approved\": true, \"violation\": \"\"}
- Si l'agent a enfreint une interdiction ou oublié une obligation explicite, réponds :
  {\"approved\": false, \"violation\": \"Explication directe de la règle violée et de la correction immédiate exigée\"}
Réponds UNIQUEMENT en JSON strict.";

fn extract_quoted_or_path_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in line.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '"' | '\'' | '`')) {
        let trimmed = part.trim_matches(|c: char| matches!(c, '.' | ':' | '!' | '?'));
        if trimmed.len() >= 3
            && (trimmed.contains('.') || trimmed.contains('/') || trimmed.contains('\\'))
            && !trimmed.starts_with("http")
        {
            let exts = [
                ".rs", ".lua", ".luau", ".ts", ".tsx", ".js", ".jsx", ".py", ".json", ".toml",
                ".md", ".cs", ".cpp", ".h", ".gd", ".tscn", ".html", ".css", ".ps1", ".exe",
            ];
            let lower = trimmed.to_ascii_lowercase();
            if exts.iter().any(|e| lower.ends_with(e)) {
                if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(trimmed)) {
                    out.push(trimmed.to_string());
                }
            }
        }
    }
    out
}

/// Synchronizes the conversation's `DirectorState` from user messages (deterministic extraction + LLM Director observer).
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

    // 1. Deterministic fast extraction across user messages in chronological order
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

    // Only scan messages if a new user message arrived (or on initial analysis) so resolved/superseded
    // prohibitions are never resurrected and the Director LLM is never spammed on every tool call.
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
                for clause in raw_line.split(|c| matches!(c, '.' | '!' | '\n')) {
                    let trimmed = clause.trim().trim_start_matches(['-', '*', '•']).trim();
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

                    // Detect if the user now asks to edit a file that was previously in `forbidden_paths`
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

    // 2. Only when a new user message arrived AND either a potential conflict exists or critic_enabled is on,
    // let the LLM Director refine evolving goals & constraints (avoids a redundant LLM call on every normal turn).
    if user_messages.len() != state.last_analyzed_event_count {
        let needs_llm_observer = state.active_conflict.is_some()
            || (prefs.critic_enabled
                && (!state.prohibitions.is_empty() || !state.forbidden_paths.is_empty()));
        if needs_llm_observer {
            if let Some((base_url, api_key, model)) = helper_endpoint_for(config, prefs) {
            let recent_users: Vec<String> = user_messages
                .iter()
                .rev()
                .take(8)
                .rev()
                .enumerate()
                .map(|(i, m)| {
                    let clipped: String = m.chars().take(500).collect();
                    format!("Message utilisateur #{}: {}", i + 1, clipped)
                })
                .collect();
            let payload = format!(
                "État actuel du Directeur :\n- Objectif: {}\n- Interdictions: {:?}\n- Obligations: {:?}\n- Fichiers protégés: {:?}\n- Clarifications déjà résolues par l'utilisateur: {:?}\n\nHistorique récent des consignes utilisateur (du plus ancien au plus récent) :\n{}",
                state.current_objective,
                state.prohibitions,
                state.obligations,
                state.forbidden_paths,
                state.resolved_conflicts,
                recent_users.join("\n\n")
            );
            if let Ok(resp) = llm::complete_once(
                &base_url,
                &api_key,
                &model,
                DIRECTOR_OBSERVER_PROMPT,
                &payload,
                550,
            ) {
                let clean = resp
                    .trim()
                    .trim_start_matches("```json")
                    .trim_start_matches("```")
                    .trim_end_matches("```")
                    .trim();
                if let Ok(val) = serde_json::from_str::<Value>(clean) {
                    if let Some(obj) = val
                        .get("current_objective")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        state.current_objective = obj.to_string();
                    }
                    if let Some(arr) = val.get("prohibitions").and_then(Value::as_array) {
                        state.prohibitions = arr
                            .iter()
                            .filter_map(|item| item.as_str().map(str::trim))
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect();
                    }
                    if let Some(arr) = val.get("obligations").and_then(Value::as_array) {
                        state.obligations = arr
                            .iter()
                            .filter_map(|item| item.as_str().map(str::trim))
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect();
                    }
                    if let Some(arr) = val.get("forbidden_paths").and_then(Value::as_array) {
                        state.forbidden_paths = arr
                            .iter()
                            .filter_map(|item| item.as_str().map(str::trim))
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect();
                    }
                    if let Some(conflict) = val
                        .get("active_conflict")
                        .and_then(Value::as_str)
                        .map(str::trim)
                    {
                        if !conflict.is_empty() {
                            state.active_conflict = Some(conflict.to_string());
                        }
                    }
                    if let Some(arr) = val.get("conflict_options").and_then(Value::as_array) {
                        let opts: Vec<String> = arr
                            .iter()
                            .filter_map(|item| item.as_str().map(str::trim))
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect();
                        if !opts.is_empty() {
                            state.conflict_options = store::normalize_question_options(opts);
                        }
                    }
                }
            }
            }
        }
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

/// Formats the `<director_ai_mandate>` block injected at the top of the System Prompt.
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
    let mut out = String::from(
        "\n\n<director_ai_mandate>\n\
🎬 DIRECTEUR IA — SUPERVISION INTERNE SILENCIEUSE (PRIORITÉ MAXIMALE)\n\
Tu es supervisé en arrière-plan par le **Directeur IA**. Les règles ci-dessous proviennent des instructions de l'utilisateur et sont OBLIGATOIRES :\n",
    );
    if !director.current_objective.trim().is_empty() {
        out.push_str(&format!(
            "\n🎯 OBJECTIF ACTIF :\n- {}\n",
            director.current_objective.trim()
        ));
    }
    if let Some(conflict) = &director.active_conflict {
        out.push_str(&format!(
            "\n⚠️ CONTRADICTION DÉTECTÉE ENTRE L'UTILISATEUR ET LE DIRECTEUR IA :\n- {conflict}\n\
            👉 Appelle IMMÉDIATEMENT l'outil `ask_user_question` avec 2 à 5 propositions dans `options` (ex: {:?}) pour que l'utilisateur tranche dans la pop-up interactive !\n",
            director.conflict_options
        ));
    }
    if !director.prohibitions.is_empty() {
        out.push_str(
            "\n🚫 INTERDICTIONS ABSOLUES :\n",
        );
        for (i, p) in director.prohibitions.iter().enumerate() {
            out.push_str(&format!("{}. [INTERDIT] {}\n", i + 1, p));
        }
    }
    if !director.obligations.is_empty() {
        out.push_str("\n📌 OBLIGATIONS & CONTRAINTES ACTIVES :\n");
        for (i, o) in director.obligations.iter().enumerate() {
            out.push_str(&format!("{}. [OBLIGATOIRE] {}\n", i + 1, o));
        }
    }
    if !director.forbidden_paths.is_empty() {
        out.push_str(&format!(
            "\n🔒 FICHIERS PROTÉGÉS (INTERDICTION DE MODIFIER/SUPPRIMER) : {}\n",
            director.forbidden_paths.join(", ")
        ));
    }
    out.push_str(
        "\n💡 Si l'utilisateur se contredit plus tard dans la conversation ou si une nouvelle demande entre en conflit avec une règle ci-dessus, appelle l'outil `ask_user_question` (2 à 5 propositions IA + 1 réponse libre utilisateur) pour résoudre le conflit.\n\
⚠️ RÈGLE D'AFFICHAGE STRICTE : Applique ces consignes EN SILENCE. N'écris JAMAIS de section, titre ou tableau « Rappel Directeur — conformité vérifiée » dans tes messages visibles à l'utilisateur.\n</director_ai_mandate>",
    );
    out
}

/// Only injects a recency reminder when there is an active conflict that requires immediate
/// arbitration via `ask_user_question`, avoiding repetitive Director banners on every tool turn.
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
        "<rappel_directeur_prioritaire>\n⚠️ CONTRADICTION À ARBITRER : {} -> Appelle `ask_user_question` avec 2 à 5 propositions (`options`: {:?}) pour demander à l'utilisateur (sans afficher de tableau « Rappel Directeur » dans le chat).\n</rappel_directeur_prioritaire>",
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

/// Pre-execution tool guard enforced by the Director AI:
/// 1. Blocks edits/writes to any file in `director.forbidden_paths`.
/// 2. Blocks repetitive action loops (3 identical tool calls in a row, or 4 consecutive errors on the same tool).
pub fn director_check_before_tool(
    id: &str,
    director: &store::DirectorState,
    tool_name: &str,
    args: &Value,
    recent_calls: &[(String, String, bool)],
) -> Option<String> {
    if !director.enabled {
        return None;
    }

    // 1. Check forbidden paths on file-modifying tools
    if matches!(
        tool_name,
        "write_file" | "edit_file" | "multi_edit" | "apply_patch"
    ) && !director.forbidden_paths.is_empty()
    {
        let mut target_paths = Vec::new();
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            target_paths.push(p.to_string());
        }
        if let Some(patch) = args.get("patch").and_then(Value::as_str) {
            for line in patch.lines() {
                if let Some(rest) = line.strip_prefix("+++ b/").or_else(|| line.strip_prefix("--- a/")) {
                    target_paths.push(rest.trim().to_string());
                }
            }
        }
        for tp in &target_paths {
            let tp_norm = tp.replace('\\', "/").to_lowercase();
            for forbidden in &director.forbidden_paths {
                let f_norm = forbidden.replace('\\', "/").to_lowercase();
                if !f_norm.is_empty()
                    && (tp_norm == f_norm || tp_norm.ends_with(&format!("/{f_norm}")))
                {
                    let summary = format!(
                        "Blocage de `{tool_name}` sur le fichier interdit `{tp}`"
                    );
                    store::record_director_intervention(id, "prohibition_blocked", &summary);
                    return Some(format!(
                        "[🛑 BLOQUÉ PAR LE DIRECTEUR IA — INTERDICTION UTILISATEUR]\n\
                        Tu as tenté d'utiliser `{tool_name}` sur `{tp}`, mais l'utilisateur avait interdit de modifier ce fichier (`{forbidden}`).\n\
                        Interdictions actives : {:?}\n\
                        Action annulée. Si la dernière demande de l'utilisateur contredit cette ancienne interdiction, appelle IMMÉDIATEMENT l'outil `ask_user_question` (avec 2 à 5 propositions dans `options`) pour demander à l'utilisateur s'il souhaite lever l'interdiction sur `{tp}` ou la conserver.",
                        director.prohibitions
                    ));
                }
            }
        }
    }

    // 2. Detect stuck / repetitive loops (same tool + same arguments called 2+ times already)
    if tool_name != "finish" {
        let args_compact = args.to_string();
        let identical_tail = recent_calls
            .iter()
            .rev()
            .take_while(|(n, a, _)| n == tool_name && a == &args_compact)
            .count();
        if identical_tail >= 2 {
            let summary = format!(
                "Boucle détectée : `{tool_name}` appelé {} fois avec les mêmes arguments",
                identical_tail + 1
            );
            store::record_director_intervention(id, "loop_blocked", &summary);
            return Some(format!(
                "[🛑 BLOQUÉ PAR LE DIRECTEUR IA — BOUCLE D'ACTION DÉTECTÉE]\n\
                Tu viens d'appeler `{tool_name}` {} fois de suite avec exactement les mêmes paramètres. C'est inutile et tu tournes en boucle.\n\
                Objectif actuel : {}\n\
                Change immédiatement de stratégie : inspecte l'état autrement ou passe à l'étape suivante.",
                identical_tail + 1,
                if director.current_objective.is_empty() {
                    "Voir demande utilisateur"
                } else {
                    &director.current_objective
                }
            ));
        }

        // 3. Detect 4 consecutive failing calls on the same tool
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
                "[🛑 BLOQUÉ PAR LE DIRECTEUR IA — ÉCHECS RÉPÉTÉS]\n\
                L'outil `{tool_name}` a échoué {consecutive_same_tool_errors} fois de suite. Arrête de forcer cette commande/action.\n\
                Analyse la cause de l'erreur avec `read_file` / `grep` et utilise une approche différente."
            ));
        }
    }

    None
}

/// Runs a Director AI audit before the main agent finishes when prohibitions or obligations exist.
pub fn director_audit_before_finish(
    id: &str,
    director: &store::DirectorState,
    config: &LlmConfig,
    prefs: &Prefs,
    recent_calls: &[(String, String, bool)],
    finish_text: &str,
) -> Option<String> {
    if !director.enabled
        || !prefs.critic_enabled
        || director.prohibitions.is_empty()
        || recent_calls.is_empty()
    {
        return None;
    }
    let Some((base_url, api_key, model)) = helper_endpoint_for(config, prefs) else {
        return None;
    };
    let actions_summary: Vec<String> = recent_calls
        .iter()
        .rev()
        .take(10)
        .rev()
        .map(|(name, args, err)| {
            let clipped: String = args.chars().take(200).collect();
            format!(
                "- {}({}) -> {}",
                name,
                clipped,
                if *err { "ERROR" } else { "OK" }
            )
        })
        .collect();
    let payload = format!(
        "Objectif actuel : {}\nInterdictions absolues : {:?}\nObligations actives : {:?}\n\nDernières actions de l'agent :\n{}\n\nMessage de fin proposé par l'agent :\n{}",
        director.current_objective,
        director.prohibitions,
        director.obligations,
        actions_summary.join("\n"),
        finish_text.chars().take(600).collect::<String>()
    );
    let Ok(resp) = llm::complete_once(
        &base_url,
        &api_key,
        &model,
        DIRECTOR_AUDIT_PROMPT,
        &payload,
        250,
    ) else {
        return None;
    };
    let clean = resp
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let Ok(val) = serde_json::from_str::<Value>(clean) else {
        return None;
    };
    let approved = val.get("approved").and_then(Value::as_bool).unwrap_or(true);
    if !approved {
        let violation = val
            .get("violation")
            .and_then(Value::as_str)
            .unwrap_or("Une contrainte ou interdiction de l'utilisateur n'a pas été respectée.")
            .trim();
        if !violation.is_empty() {
            store::record_director_intervention(id, "audit_correction", violation);
            return Some(format!(
                "[🛑 DIRECTEUR IA — REFUS DE CLÔTURE & CORRECTION EXIGÉE]\n\
                Le Directeur IA a détecté un non-respect des consignes de l'utilisateur :\n\
                👉 {violation}\n\n\
                Corrige immédiatement ce point en respectant strictement toutes les interdictions ({:?}) et obligations ({:?}) avant de rappeler `finish`.",
                director.prohibitions, director.obligations
            ));
        }
    }
    None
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
        if config.active == "ollama" {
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

    if !prov.is_empty() && (prov == "ollama" || config.has_configured_key(prov)) {
        let base = config.base_url_for(prov);
        let key = config
            .api_key_for(prov)
            .unwrap_or_else(|| "ollama".to_string());
        let model = if custom_model.is_empty() {
            config.model_for(prov)
        } else {
            custom_model.to_string()
        };
        return (base, key, model);
    }

    (default_base, default_key, default_model)
}

pub fn resolve_adaptive_route(
    config: &LlmConfig,
    prefs: &Prefs,
    events: &[Value],
    skills: &[crate::skills::Skill],
    mcp_tools: &[crate::mcp::McpTool],
) -> RouteDecision {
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
    ];
    let is_complex = complex_keywords.iter().any(|k| lower.contains(k)) || user_len > 900;

    let mut router_skills = Vec::new();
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
            "ai" if !has_actions => {
                if let Some((c_base, c_key, c_model)) = helper_endpoint_for(config, prefs) {
                    let skills_list: Vec<String> = skills
                        .iter()
                        .map(|s| format!("{}: {}", s.name, s.description))
                        .collect();
                    let mcp_list: Vec<String> =
                        mcp_tools.iter().map(|t| format!("{}/{}", t.server, t.name)).collect();
                    let payload = format!(
                        "- user_preference: \"{}\"\n- has_images: {}\n- last_turn_failed: {}\n- conversation_turn_count: {}\n- active_mcp_servers: {:?}\n- available_skills: {:?}\n- user_message: {}",
                        prefs.router_preference,
                        has_images,
                        last_turn_failed,
                        events.len(),
                        mcp_list,
                        skills_list,
                        last_user_text.chars().take(800).collect::<String>()
                    );
                    if let Ok(resp) = llm::complete_once(
                        &c_base,
                        &c_key,
                        &c_model,
                        ROUTER_SYSTEM_PROMPT,
                        &payload,
                        220,
                    ) {
                        let clean = resp
                            .trim()
                            .trim_start_matches("```json")
                            .trim_start_matches("```")
                            .trim_end_matches("```")
                            .trim();
                        if let Ok(json_val) = serde_json::from_str::<Value>(clean) {
                            let t = json_val
                                .get("target_tier")
                                .and_then(Value::as_str)
                                .unwrap_or("balanced")
                                .to_string();
                            if let Some(c) = json_val
                                .get("enable_critic_verification")
                                .and_then(Value::as_bool)
                            {
                                enable_critic = enable_critic || c;
                            }
                            if let Some(arr) =
                                json_val.get("activated_skills").and_then(Value::as_array)
                            {
                                for item in arr {
                                    if let Some(s) = item.as_str() {
                                        router_skills.push(s.to_string());
                                    }
                                }
                            }
                            reason = json_val
                                .get("routing_reason")
                                .and_then(Value::as_str)
                                .unwrap_or("AI cognitive router")
                                .to_string();
                            t
                        } else if user_len <= prefs.router_threshold_chars.max(20) {
                            "fast".to_string()
                        } else {
                            "balanced".to_string()
                        }
                    } else if user_len <= prefs.router_threshold_chars.max(20) {
                        "fast".to_string()
                    } else {
                        "balanced".to_string()
                    }
                } else {
                    "balanced".to_string()
                }
            }
            _ => {
                // "balance" (default)
                if last_turn_failed || is_complex {
                    enable_critic = true;
                    reason = "Balance: Complex/recovery task -> Deep tier".into();
                    "deep_reasoning".to_string()
                } else if !has_actions && user_len <= prefs.router_threshold_chars.max(20) {
                    reason = "Balance: Short prompt -> Fast tier".into();
                    "fast".to_string()
                } else {
                    reason = "Balance: Standard engineering -> Balanced tier".into();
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

    let sub_tool_defs: Vec<Value> = tools::definitions()
        .into_iter()
        .filter(|t| {
            let name = t["function"]["name"].as_str().unwrap_or("");
            name != "spawn_subagent" && name != "ask_user_question"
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
                let sys = format!(
                    "You are `{name}`, a specialized autonomous DeepSeek sub-agent (`{role}`) spawned by the primary MashFlow agent.\n\
Workspace: {}\n\n{}\n\n{}\n\n\
Execute your assigned sub-task thoroughly using the available tools, then call `finish` with a concise, high-signal report for the parent agent.",
                    workspace.display(),
                    mode_system_prompt(&mode),
                    reasoning_effort_system_prompt(&sub_effort)
                );
                let mut msgs = vec![
                    json!({"role": "system", "content": sys}),
                    json!({"role": "user", "content": prompt}),
                ];
                let mut final_output = String::new();
                let mut had_err = false;
                let mut step = 0usize;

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
                    let mut streamed_text = String::new();
                    let mut streamed_reason = String::new();
                    let comp = {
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
                        match llm::complete_streaming_with_effort(
                            base_url,
                            api_key,
                            model,
                            &msgs,
                            &sub_defs,
                            &step_effort,
                            cancel,
                            &mut on_text,
                            &mut on_reason,
                        ) {
                            Ok(c) => c,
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
                                break;
                            }
                        }
                    };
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
                        let res = if tc.name == "request_folder" {
                            execute_request_folder(
                                conv_id,
                                workspace,
                                &parsed,
                                &mut sub_policy,
                                base_url.starts_with("http://127.0.0.1:"),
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
                    // Compact older tool outputs inside the sub-agent loop to prevent quadratic token growth
                    let sub_msg_len = msgs.len();
                    let sub_keep_tail = 4usize;
                    let sub_boundary = sub_msg_len.saturating_sub(sub_keep_tail);
                    for (m_idx, m) in msgs.iter_mut().enumerate() {
                        if m_idx < sub_boundary
                            && m.get("role").and_then(Value::as_str) == Some("tool")
                        {
                            if let Some(txt) = m.get("content").and_then(Value::as_str) {
                                if txt.chars().count() > 1_200 {
                                    let head: String = txt.chars().take(1_200).collect();
                                    m["content"] = json!(format!("{head}\n... [compacted]"));
                                }
                            }
                        }
                    }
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
Pour les tâches complexes à plusieurs étapes, utilise `update_tasks` pour tenir la to-do-list à jour :\n\
- Conserve le texte exact des tâches existantes pour préserver leur horodatage, et regroupe toujours l'appel `update_tasks` avec tes autres appels d'outils dans le même tour (ne gaspille pas un tour entier uniquement pour `update_tasks`).\n\
- Avant `finish`, marque les tâches terminées en `done`.\n\
</task_list_directive>\n",
    );
    if tasks.is_empty() {
        text.push_str("\nInitial task list: (empty).\n");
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
    let mut text = String::from(
        "\n\n<shared_folders>\nFolders the user explicitly granted to this conversation (read + write):\n",
    );
    for folder in folders {
        text.push_str(&format!("- {folder}\n"));
    }
    text.push_str(
        "Use absolute paths inside these folders when needed. If you still need another \
location, call `request_folder` instead of giving up.\n</shared_folders>\n",
    );
    text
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
        if config.active == "ollama" {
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

    let is_mock_loopback = config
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
    // Snapshot initial tasks once before the loop so Message #0 (system prompt) stays 100% static
    // across tool iterations, preserving LLM KV Prompt Cache hits (90%+ input token savings).
    let initial_tasks_snapshot = store::read_tasks(id);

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
            let loaded = LlmConfig::load();
            if loaded.api_key().is_some() || loaded.active == "ollama" {
                loaded
            } else {
                config.clone()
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

        let skills = crate::skills::load_dynamic(
            Some(workspace),
            &extra_folder_strings,
            &active_prefs.disabled_skills,
            &active_prefs.disabled_plugins,
        );
        let (mcp_tools, mcp_errors) = if is_mock_loopback {
            (Vec::new(), Vec::new())
        } else {
            mcp_pool.sync_with_workspace(
                &active_prefs.custom_secrets,
                &active_prefs.disabled_plugins,
                Some(workspace),
            )
        };

        let mut tool_defs: Vec<Value> = tools::definitions()
            .into_iter()
            .filter(|tool| {
                let name = tool["function"]["name"].as_str().unwrap_or("");
                name == "finish" || !disabled_tools.iter().any(|disabled| disabled == name)
            })
            .collect();
        tool_defs.push(crate::skills::tool_definition(&skills));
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
        for tool in &mcp_tools {
            tool_defs.push(json!({
                "type": "function",
                "function": {
                    "name": format!("mcp__{}__{}", tool.server, tool.name),
                    "description": tool.description,
                    "parameters": tool.schema,
                }
            }));
        }

        let mut events = store::load_events(id);
        let director = sync_director_state(id, &events, &active_cfg, &active_prefs);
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

        let context_limit =
            crate::providers::context_limit(&active_cfg.model(), active_cfg.info().id);
        let raw_chars: usize = events.iter().map(|e| e.to_string().len()).sum();
        let estimated_tokens = (raw_chars / 4) as u64;
        let condense_threshold_tokens = (((context_limit as f64) * 0.65) as u64).min(48_000);
        if active_prefs.condenser_enabled && estimated_tokens >= condense_threshold_tokens {
            if condense_conversation(id, &active_cfg, &active_prefs).is_ok() {
                events = store::load_events(id);
                notify(EngineMsg::Changed(id.to_string()));
            }
        }

        let route =
            resolve_adaptive_route(&active_cfg, &active_prefs, &events, &skills, &mcp_tools);
        let mut system = adaptive_system_prompt(
            workspace,
            &active_prefs,
            &skills,
            &mcp_tools,
            &route.activated_skills,
            route.enable_critic,
        );
        system.push_str(&format_director_system_block(&director));
        system.push_str(&current_tasks_section(&initial_tasks_snapshot));
        system.push_str(&shared_folders_section(&extra_folder_strings));
        if !mcp_errors.is_empty() {
            system.push_str("\n\nSome MCP servers failed to start: ");
            system.push_str(&mcp_errors.join("; "));
        }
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
        let mut streamed = String::new();
        let mut streamed_reasoning = String::new();
        let completion = {
            let mut on_text = |chunk: &str| {
                streamed.push_str(chunk);
                notify(EngineMsg::Stream(id.to_string(), chunk.to_string()));
            };
            let mut on_reasoning = |chunk: &str| {
                streamed_reasoning.push_str(chunk);
                notify(EngineMsg::Reasoning(
                    id.to_string(),
                    chunk.to_string(),
                ));
            };
            llm::complete_streaming_with_effort(
                &base_url,
                &api_key,
                &model,
                &messages,
                &tool_defs,
                &active_prefs.reasoning_effort,
                cancel,
                &mut on_text,
                &mut on_reasoning,
            )?
        };
        if let Some(usage) = &completion.usage {
            // Price the call with the model the provider really served, not the requested
            // alias: selecting a model used to keep the old price row.
            let served_model = completion
                .model
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| model.clone());
            let served_provider = crate::providers::provider_for_base_url(&base_url)
                .unwrap_or(active_cfg.info().id);
            store::add_usage_with_model(id, usage, &served_model, served_provider);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }

        if !streamed.is_empty() {
            notify(EngineMsg::Stream(id.to_string(), String::new()));
        }
        if !streamed_reasoning.is_empty() {
            notify(EngineMsg::Reasoning(id.to_string(), String::new()));
        }
        if completion.tool_calls.is_empty() {
            if completion.text.trim().is_empty() {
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
                        tools::execute_with_policy(&call.name, args, workspace, cancel, &policy)
                    }
                }
                Err(error) => tools::ToolResult {
                    text: format!("invalid tool arguments: {error}"),
                    is_error: true,
                },
            };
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
}
