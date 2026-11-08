//! Local data store under `%APPDATA%\.MashFlow`: conversations live in the same
//! on-disk layout the previous harness wrote (`dev_conversations/<id>/meta.json`
//! and `events/event-NNNNN-<uuid>.json`), so existing history stays readable.
//!
//! The folder used to be called `.MashNey`; it is migrated automatically on first
//! launch so no conversation, preference or API key is lost when renaming the app.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::{Local, SecondsFormat, Utc};
use serde_json::{json, Value};

use crate::model::{normalize_workspace_path, Conversation};

/// Current folder name of the application data.
pub const DATA_DIR_NAME: &str = ".MashFlow";
/// Folder name used by previous releases (kept for the one-time migration).
pub const LEGACY_DATA_DIR_NAME: &str = ".MashNey";

static CUSTOM_DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Allows Android/iOS FFI (`context.getFilesDir()`) or embedded hosts to inject the sandboxed app data directory (Improvement 33).
pub fn set_custom_data_dir(path: PathBuf) {
    let _ = CUSTOM_DATA_DIR.set(path);
}

/// Atomically writes text to `path` via a sibling `.tmp` file + `sync_all()` + `rename` (Improvement 72).
pub fn atomic_write_str(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp)?;
        f.write_all(content.as_bytes())?;
        let _ = f.sync_all();
    }
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, content)?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

fn home_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Root of the local data folder (`%APPDATA%\.MashFlow`).
pub fn data_dir() -> PathBuf {
    if let Some(custom) = CUSTOM_DATA_DIR.get() {
        return custom.clone();
    }
    home_dir().join(DATA_DIR_NAME)
}

/// Directory under `%APPDATA%\.MashFlow\projects` where cloned GitHub repositories
/// and local MashFlow projects live so everything stays inside `.MashFlow`.
pub fn projects_dir() -> PathBuf {
    let dir = data_dir().join("projects");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Folder of the previous release, if it still exists.
pub fn legacy_data_dir() -> PathBuf {
    home_dir().join(LEGACY_DATA_DIR_NAME)
}


/// Number of conversations recovered from the legacy folder during this launch.
static MIGRATED_CONVERSATIONS: AtomicUsize = AtomicUsize::new(0);

/// Returns (and resets) how many conversations were recovered from `.MashNey`, so the UI
/// can tell the user their history was not lost by the rename.
pub fn take_migrated_conversations() -> usize {
    MIGRATED_CONVERSATIONS.swap(0, Ordering::Relaxed)
}

/// Root entries of the legacy folder that must follow the user into `.MashFlow`.
/// `secret-key.txt` comes first: it decrypts `config.json`, so copying one without the
/// other would make the stored API keys unreadable.
const LEGACY_FILES: &[&str] = &[
    "secret-key.txt",
    "config.json",
    "desktop.json",
    "mcp.json",
    "chat_drafts.json",
    "automations.db",
];
const LEGACY_DIRS: &[&str] = &[
    "dev_conversations",
    "skills",
    "plugins",
    "extensions",
    "workspaces",
    "projects",
];

/// Migrates any repositories previously created under `<USERPROFILE>\Documents\MashFlow-Projects`
/// into `%APPDATA%\.MashFlow\projects` and removes the old `MashFlow-Projects` folder once empty.
fn migrate_documents_projects() {
    let Some(old_root) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .map(|p| p.join("Documents").join("MashFlow-Projects"))
    else {
        return;
    };
    if !old_root.is_dir() {
        return;
    }
    let dest_root = data_dir().join("projects");
    if fs::create_dir_all(&dest_root).is_err() {
        return;
    }
    if let Ok(entries) = fs::read_dir(&old_root) {
        for entry in entries.flatten() {
            let from = entry.path();
            let dest = dest_root.join(entry.file_name());
            if from.is_dir() {
                if !dest.exists() && fs::rename(&from, &dest).is_ok() {
                    continue;
                }
                merge_dir(&from, &dest);
                let _ = fs::remove_dir_all(&from);
            } else if from.is_file() {
                copy_file_if_missing(&from, &dest);
                let _ = fs::remove_file(&from);
            }
        }
    }
    let _ = fs::remove_dir(&old_root);
}

/// Merges the legacy `.MashNey` folder into `.MashFlow` and migrates `Documents\MashFlow-Projects`.
///
/// Deliberately **idempotent and merge-only**: it runs on every launch, never overwrites or
/// deletes anything already present in the new folder, and tolerates locked files (the old
/// binary may still be running). This is what makes the rename safe: a previous release only
/// migrated once and bailed out as soon as `.MashFlow` existed, which made the whole
/// conversation history disappear.
fn migrate_legacy_data_dir() -> usize {
    migrate_documents_projects();
    let target = data_dir();
    let legacy = legacy_data_dir();
    if !legacy.is_dir() {
        return 0;
    }
    // Fast path: nothing in the new folder yet — a rename is instant and lossless.
    if !target.exists() && fs::rename(&legacy, &target).is_ok() {
        return count_conversations(&target.join("dev_conversations"));
    }
    let before = count_conversations(&target.join("dev_conversations"));
    for name in LEGACY_FILES {
        copy_file_if_missing(&legacy.join(name), &target.join(name));
    }
    for name in LEGACY_DIRS {
        let from = legacy.join(name);
        if from.is_dir() {
            merge_dir(&from, &target.join(name));
        }
    }
    let after = count_conversations(&target.join("dev_conversations"));
    after.saturating_sub(before)
}

fn count_conversations(dir: &std::path::Path) -> usize {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_dir())
                .count()
        })
        .unwrap_or(0)
}

/// Copies a file only when the destination does not exist yet (never overwrites).
fn copy_file_if_missing(from: &std::path::Path, to: &std::path::Path) {
    if !from.is_file() || to.exists() {
        return;
    }
    if let Some(parent) = to.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::copy(from, to);
}

/// Recursively merges two directories without ever overwriting an existing destination file.
/// A locked source file (old app still running) is simply skipped and retried next launch.
fn merge_dir(from: &std::path::Path, to: &std::path::Path) {
    if fs::create_dir_all(to).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(from) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let source = entry.path();
        let destination = to.join(entry.file_name());
        if source.is_dir() {
            merge_dir(&source, &destination);
        } else {
            copy_file_if_missing(&source, &destination);
        }
    }
}

/// Merges the legacy `desktop.json` into the current preferences file.
///
/// A plain "copy if missing" was not enough: the new folder can already contain a
/// freshly-written *default* `desktop.json` (first launch), which then masked the user's real
/// preferences — projects, pinned conversations, language — still living in the legacy file.
fn merge_legacy_prefs() {
    let legacy_path = legacy_data_dir().join("desktop.json");
    let current_path = data_dir().join("desktop.json");
    if !legacy_path.is_file() {
        return;
    }
    if !current_path.exists() {
        let _ = fs::copy(&legacy_path, &current_path);
        return;
    }
    let Ok(legacy_text) = fs::read_to_string(&legacy_path) else {
        return;
    };
    let Ok(current_text) = fs::read_to_string(&current_path) else {
        return;
    };
    let Ok(legacy) = serde_json::from_str::<Value>(&legacy_text) else {
        return;
    };
    let Ok(mut current) = serde_json::from_str::<Value>(&current_text) else {
        return;
    };
    let defaults = serde_json::to_value(crate::model::Prefs::default()).unwrap_or(Value::Null);
    if merge_prefs_values(&mut current, &legacy, &defaults) {
        if let Ok(text) = serde_json::to_string_pretty(&current) {
            let _ = fs::write(&current_path, text);
        }
    }
}

/// Field-by-field merge of two preferences objects. Returns `true` when `current` changed.
///
/// - a key missing from `current` is taken from `legacy`;
/// - lists (projects, pinned, archived, …) are unioned so nothing is dropped;
/// - a scalar is taken from `legacy` only when `current` still holds the default value, so an
///   explicit choice made in the new app always wins.
pub(crate) fn merge_prefs_values(current: &mut Value, legacy: &Value, defaults: &Value) -> bool {
    let Some(legacy_object) = legacy.as_object() else {
        return false;
    };
    if !current.is_object() {
        return false;
    }
    let mut changed = false;
    for (key, legacy_value) in legacy_object {
        let default_value = defaults.get(key);
        let legacy_is_default = default_value.map(|value| value == legacy_value).unwrap_or(true);
        match current.get_mut(key) {
            None => {
                current[key] = legacy_value.clone();
                changed = true;
            }
            Some(slot) => {
                if slot.is_array() {
                    let mut merged = slot.as_array().cloned().unwrap_or_default();
                    let before = merged.len();
                    if let Some(items) = legacy_value.as_array() {
                        for item in items {
                            if !merged.contains(item) {
                                merged.push(item.clone());
                            }
                        }
                    }
                    if merged.len() != before {
                        *slot = Value::Array(merged);
                        changed = true;
                    }
                } else {
                    let current_is_default = default_value
                        .map(|value| value == &*slot)
                        .unwrap_or(false);
                    if current_is_default && !legacy_is_default {
                        *slot = legacy_value.clone();
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

/// Validates that an identifier cannot escape its parent directory.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Ensures the `.MashFlow` directory structure, SQLite database and default files exist
/// so a brand-new user has a complete working environment on first launch.
pub fn ensure_initialized() {
    import_legacy_once();
    let root = data_dir();
    for sub in [
        "dev_conversations",
        "skills",
        "plugins",
        "extensions",
        "workspaces",
        "attachments",
    ] {
        let _ = fs::create_dir_all(root.join(sub));
    }
    let mcp_path = root.join("mcp.json");
    if !mcp_path.exists() {
        let _ = fs::write(&mcp_path, "{\n  \"servers\": {}\n}\n");
    }
    let _ = automations_connection();
}

/// Marker proving the legacy folder has been imported: the import must run **once**,
/// otherwise anything the user deletes in MashFlow would come back from `.MashNey` on the
/// next launch.
fn legacy_import_marker() -> PathBuf {
    data_dir().join(".legacy-import-done")
}

/// One-shot import of the previous release folder (conversations + preferences).
///
/// The marker is only written once nothing is left behind: if the old binary was still
/// running and locked files, the count does not match and the import is retried next launch.
fn import_legacy_once() {
    if legacy_import_marker().exists() {
        return;
    }
    let migrated = migrate_legacy_data_dir();
    if migrated > 0 {
        MIGRATED_CONVERSATIONS.fetch_add(migrated, Ordering::Relaxed);
    }
    merge_legacy_prefs();

    let legacy = legacy_data_dir();
    let complete = !legacy.is_dir()
        || count_conversations(&conversations_dir())
            >= count_conversations(&legacy.join("dev_conversations"));
    if complete {
        let _ = fs::create_dir_all(data_dir());
        let _ = fs::write(legacy_import_marker(), "1");
    }
}

fn conversations_dir() -> PathBuf {
    data_dir().join("dev_conversations")
}

/// Unsent composer drafts, keyed by conversation id (`""` = Home composer).
/// Persisted on disk so a prompt that was never sent survives screen changes and restarts.
pub fn load_chat_drafts() -> std::collections::HashMap<String, String> {
    let path = data_dir().join("chat_drafts.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_chat_drafts(drafts: &std::collections::HashMap<String, String>) {
    let path = data_dir().join("chat_drafts.json");
    if drafts.is_empty() {
        let _ = fs::remove_file(path);
        return;
    }
    if let Ok(text) = serde_json::to_string(drafts) {
        let tmp = data_dir().join("chat_drafts.json.tmp");
        if fs::write(&tmp, &text).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, &text);
                let _ = fs::remove_file(&tmp);
            }
            crate::providers::restrict_permissions(&path);
        }
    }
}

/// Directory of one conversation, resolved across the rename.
///
/// The canonical location is `.MashFlow/dev_conversations/<id>`. When a conversation only
/// exists in the legacy `.MashNey` folder — e.g. the file copy could not complete because the
/// previous release still had the files open — it is read (and written) from there instead of
/// being reported as missing. This is the safety net that guarantees the history never looks
/// empty after the rename.
fn conversation_dir(id: &str) -> PathBuf {
    let primary = conversations_dir().join(id);
    if primary.exists() {
        return primary;
    }
    let legacy = legacy_data_dir().join("dev_conversations").join(id);
    if legacy.is_dir() {
        return legacy;
    }
    primary
}

fn conversation_dirs_of(root: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

pub fn now_utc() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Event timestamp in the format the previous harness used (local, no zone).
pub fn event_timestamp() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S%.6f").to_string()
}

fn read_meta(id: &str) -> Option<Value> {
    if !is_valid_id(id) {
        return None;
    }
    let text = fs::read_to_string(conversation_dir(id).join("meta.json")).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_meta(id: &str, meta: &Value) -> std::io::Result<()> {
    if !is_valid_id(id) {
        return Err(std::io::Error::other("invalid conversation id"));
    }
    let text = serde_json::to_string_pretty(meta).map_err(std::io::Error::other)?;
    let dir = conversation_dir(id);
    let path = dir.join("meta.json");
    let tmp = dir.join(format!("meta.{}.tmp", uuid::Uuid::new_v4().simple()));
    fs::write(&tmp, &text)?;
    if fs::rename(&tmp, &path).is_err() {
        let res = fs::write(&path, &text);
        let _ = fs::remove_file(&tmp);
        res?;
    }
    crate::providers::restrict_permissions(&path);
    Ok(())
}

fn conversation_from_meta(id: String, meta: &Value) -> Conversation {
    let workspace_dir = meta
        .get("workspace")
        .and_then(|w| str_field(w, "working_dir"))
        .map(normalize_workspace_path)
        .filter(|s| !s.is_empty());
    Conversation {
        id,
        title: str_field(meta, "title").unwrap_or("Untitled").to_string(),
        workspace_working_dir: workspace_dir.clone(),
        selected_workspace: workspace_dir,
        execution_status: str_field(meta, "execution_status")
            .map(str::to_string)
            .or_else(|| Some("finished".into())),
        created_at: str_field(meta, "created_at").unwrap_or_default().to_string(),
        updated_at: str_field(meta, "updated_at")
            .or_else(|| str_field(meta, "created_at"))
            .unwrap_or_default()
            .to_string(),
        llm_model: str_field(meta, "llm_model")
            .or_else(|| meta.get("usage").and_then(|u| str_field(u, "lastModel")))
            .map(str::to_string),
        parent_id: str_field(meta, "parent_id").map(str::to_string),
        ..Default::default()
    }
}

pub fn read_conversation(id: &str) -> Option<Conversation> {
    read_meta(id).map(|meta| conversation_from_meta(id.to_string(), &meta))
}

/// Reads every conversation folder that has a `meta.json`, newest first.
///
/// Conversations still living in the legacy `.MashNey` folder are included too (deduplicated
/// by id, the new folder wins), so the history is never shown empty after the rename even if
/// the file copy could not finish.
pub fn list_conversations() -> Vec<Conversation> {
    let mut conversations: Vec<Conversation> = conversation_dirs_of(&conversations_dir())
        .iter()
        .filter_map(|dir| {
            dir.file_name()
                .and_then(|name| name.to_str())
                .and_then(read_conversation)
        })
        .collect();
    let legacy_root = legacy_data_dir().join("dev_conversations");
    if legacy_root.is_dir() {
        for dir in conversation_dirs_of(&legacy_root) {
            let Some(id) = dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if conversations.iter().any(|conversation| conversation.id == id) {
                continue;
            }
            if let Some(conversation) = read_conversation(id) {
                conversations.push(conversation);
            }
        }
    }
    conversations.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    conversations
}

/// Raw events of one conversation in sequence order, skipping the first `skip`.

/// Number of event files stored for a conversation.
pub fn count_events(id: &str) -> usize {
    event_files(id).len()
}

/// Loads a half-open range `[start, end)` of the conversation events.
pub fn load_events_range(id: &str, start: usize, end: usize) -> Vec<Value> {
    event_files(id)
        .iter()
        .skip(start)
        .take(end.saturating_sub(start))
        .filter_map(|path| fs::read_to_string(path).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .collect()
}
pub fn load_events_from(id: &str, skip: usize) -> Vec<Value> {
    event_files(id)
        .iter()
        .skip(skip)
        .filter_map(|path| fs::read_to_string(path).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .collect()
}

pub fn load_events(id: &str) -> Vec<Value> {
    load_events_from(id, 0)
}

fn next_sequence(id: &str) -> usize {
    if !is_valid_id(id) {
        return 0;
    }
    fs::read_dir(conversation_dir(id).join("events"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with("event-"))
                .map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.strip_prefix("event-")
                        .and_then(|rest| rest.split('-').next())
                        .and_then(|digits| digits.parse::<usize>().ok())
                        .map(|n| n + 1)
                        .unwrap_or(1)
                })
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

fn event_write_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

/// Persists one event; the caller supplies the JSON body, `id`/`timestamp` are
/// filled in when missing. Returns the event id.
pub fn append_event(id: &str, mut event: Value) -> std::io::Result<String> {
    if !is_valid_id(id) || !conversation_dir(id).is_dir() {
        return Err(std::io::Error::other("conversation no longer exists"));
    }
    let _guard = event_write_lock().lock().unwrap_or_else(|e| e.into_inner());
    let dir = conversation_dir(id).join("events");
    fs::create_dir_all(&dir)?;
    let event_id = event
        .get("id")
        .and_then(Value::as_str)
        .filter(|eid| is_valid_id(eid))
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    event["id"] = json!(event_id);
    if event.get("timestamp").is_none() {
        event["timestamp"] = json!(event_timestamp());
    }
    let name = format!("event-{:05}-{event_id}.json", next_sequence(id));
    let text = serde_json::to_string(&event).map_err(std::io::Error::other)?;
    let target = dir.join(name);
    fs::write(&target, text)?;
    crate::providers::restrict_permissions(&target);
    touch(id);
    Ok(event_id)
}

fn touch(id: &str) {
    if let Some(mut meta) = read_meta(id) {
        meta["updated_at"] = json!(now_utc());
        let _ = write_meta(id, &meta);
    }
}

#[derive(Clone, Debug, Default)]
pub struct UsageTotals {
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub last_prompt_tokens: u64,
    pub last_cached_tokens: u64,
    pub last_completion_tokens: u64,
    pub calls: u64,
    pub last_tokens_per_sec: f32,
    /// Per-model breakdown, so the cost uses the price of the model that actually answered
    /// each call (the router and provider aliases may switch models mid-conversation).
    pub models: Vec<ModelUsage>,
    /// Model reported by the provider for the most recent call.
    pub last_model: String,
    /// Provider used for the most recent call.
    pub last_provider: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelUsage {
    pub model: String,
    pub provider: String,
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub calls: u64,
}

impl ModelUsage {
    /// USD cost of this model's tokens, using its own price row.
    pub fn cost_usd(&self) -> f64 {
        crate::providers::estimate_cost(
            &self.model,
            &self.provider,
            self.prompt_tokens,
            self.cached_tokens,
            self.completion_tokens,
        )
    }
}

impl UsageTotals {
    /// Total USD cost computed from the real per-model usage.
    ///
    /// Falls back to the flat totals with the last known model when an old conversation
    /// has no breakdown yet, so a number is always displayed.
    pub fn cost_usd(&self) -> f64 {
        if !self.models.is_empty() {
            return self.models.iter().map(ModelUsage::cost_usd).sum();
        }
        if self.calls == 0 {
            return 0.0;
        }
        crate::providers::estimate_cost(
            &self.last_model,
            &self.last_provider,
            self.prompt_tokens,
            self.cached_tokens,
            self.completion_tokens,
        )
    }
}

/// Records token usage, attributing it to the model & provider that really served the call.
pub fn add_usage_with_model(
    id: &str,
    usage: &crate::llm::Usage,
    model: &str,
    provider: &str,
) {
    let Some(mut meta) = read_meta(id) else {
        return;
    };
    let current = meta.get("usage").cloned().unwrap_or_else(|| json!({}));
    let field = |name: &str| current.get(name).and_then(Value::as_u64).unwrap_or(0);
    let prev_tks = current
        .get("lastTokensPerSec")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let new_tks = if usage.tokens_per_sec > 0.1 {
        usage.tokens_per_sec
    } else {
        prev_tks
    };
    let (new_last_prompt, new_last_cached, new_last_completion) = if usage.prompt_tokens > 0 {
        (
            usage.prompt_tokens,
            usage.cached_tokens,
            usage.completion_tokens,
        )
    } else {
        (
            field("lastPromptTokens"),
            field("lastCachedTokens"),
            field("lastCompletionTokens"),
        )
    };
    let prev_last_model = current
        .get("lastModel")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let prev_last_provider = current
        .get("lastProvider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let resolved_model = if model.trim().is_empty() {
        prev_last_model.clone()
    } else {
        model.trim().to_string()
    };
    let resolved_provider = if provider.trim().is_empty() {
        prev_last_provider.clone()
    } else {
        provider.trim().to_string()
    };

    // Per-model accumulation (keyed by "provider::model").
    let mut models: Vec<Value> = current
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !resolved_model.is_empty() && usage.total_tokens > 0 {
        let key = format!("{}::{}", resolved_provider, resolved_model);
        let existing = models.iter_mut().find(|entry| {
            let entry_key = format!(
                "{}::{}",
                entry.get("provider").and_then(Value::as_str).unwrap_or(""),
                entry.get("model").and_then(Value::as_str).unwrap_or("")
            );
            entry_key == key
        });
        match existing {
            Some(entry) => {
                let add = |entry: &mut Value, name: &str, delta: u64| {
                    let previous = entry.get(name).and_then(Value::as_u64).unwrap_or(0);
                    entry[name] = json!(previous + delta);
                };
                add(entry, "promptTokens", usage.prompt_tokens);
                add(entry, "cachedTokens", usage.cached_tokens);
                add(entry, "completionTokens", usage.completion_tokens);
                add(entry, "calls", 1);
            }
            None => models.push(json!({
                "model": resolved_model,
                "provider": resolved_provider,
                "promptTokens": usage.prompt_tokens,
                "cachedTokens": usage.cached_tokens,
                "completionTokens": usage.completion_tokens,
                "calls": 1,
            })),
        }
    }

    meta["usage"] = json!({
        "promptTokens": field("promptTokens") + usage.prompt_tokens,
        "cachedTokens": field("cachedTokens") + usage.cached_tokens,
        "completionTokens": field("completionTokens") + usage.completion_tokens,
        "totalTokens": field("totalTokens") + usage.total_tokens,
        "lastPromptTokens": new_last_prompt,
        "lastCachedTokens": new_last_cached,
        "lastCompletionTokens": new_last_completion,
        "calls": field("calls") + 1,
        "lastTokensPerSec": new_tks,
        "lastModel": resolved_model,
        "lastProvider": resolved_provider,
        "models": models,
    });
    meta["updated_at"] = json!(now_utc());
    let _ = write_meta(id, &meta);
}

pub fn read_usage(id: &str) -> UsageTotals {
    let Some(meta) = read_meta(id) else {
        return UsageTotals::default();
    };
    let Some(usage) = meta.get("usage") else {
        return UsageTotals::default();
    };
    let field = |name: &str| usage.get(name).and_then(Value::as_u64).unwrap_or(0);
    let last_tks = usage
        .get("lastTokensPerSec")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let models = usage
        .get("models")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let model = entry.get("model").and_then(Value::as_str)?.to_string();
                    let field = |name: &str| {
                        entry.get(name).and_then(Value::as_u64).unwrap_or(0)
                    };
                    Some(ModelUsage {
                        model,
                        provider: entry
                            .get("provider")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        prompt_tokens: field("promptTokens"),
                        cached_tokens: field("cachedTokens"),
                        completion_tokens: field("completionTokens"),
                        calls: field("calls"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    UsageTotals {
        prompt_tokens: field("promptTokens"),
        cached_tokens: field("cachedTokens"),
        completion_tokens: field("completionTokens"),
        total_tokens: field("totalTokens"),
        last_prompt_tokens: field("lastPromptTokens"),
        last_cached_tokens: field("lastCachedTokens"),
        last_completion_tokens: field("lastCompletionTokens"),
        calls: field("calls"),
        last_tokens_per_sec: last_tks,
        models,
        last_model: usage
            .get("lastModel")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        last_provider: usage
            .get("lastProvider")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DirectorIntervention {
    pub timestamp: String,
    pub kind: String,
    pub summary: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DirectorState {
    pub enabled: bool,
    pub current_objective: String,
    pub prohibitions: Vec<String>,
    pub obligations: Vec<String>,
    pub forbidden_paths: Vec<String>,
    pub command_timeout_secs: u64,
    pub last_analyzed_event_count: usize,
    pub interventions: Vec<DirectorIntervention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_conflict: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflict_options: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resolved_conflicts: Vec<String>,
}

impl Default for DirectorState {
    fn default() -> Self {
        Self {
            enabled: true,
            current_objective: String::new(),
            prohibitions: Vec::new(),
            obligations: Vec::new(),
            forbidden_paths: Vec::new(),
            command_timeout_secs: 90,
            last_analyzed_event_count: 0,
            interventions: Vec::new(),
            active_conflict: None,
            conflict_options: Vec::new(),
            resolved_conflicts: Vec::new(),
        }
    }
}

/// Applies the user's explicit answer from `ask_user_question` to `DirectorState` so any
/// prior contradiction or file prohibition is reconciled in favor of the user's choice.
pub fn apply_user_resolution_to_director(id: &str, question: &str, answer: &str) {
    let mut state = load_director_state(id);
    let clean_ans = answer.trim();
    if clean_ans.is_empty() {
        return;
    }
    state.active_conflict = None;
    state.conflict_options.clear();
    let lower_ans = clean_ans.to_lowercase();
    let keeps_old_restriction = lower_ans.contains("conserver l'interdiction")
        || lower_ans.contains("garder l'interdiction")
        || lower_ans.contains("keep prohibition")
        || lower_ans.contains("ne pas modifier");
    if !keeps_old_restriction {
        let combined = format!("{} {}", question.to_lowercase(), lower_ans);
        state
            .forbidden_paths
            .retain(|fp| !combined.contains(&fp.to_lowercase()));
        state.prohibitions.retain(|rule| {
            let r_low = rule.to_lowercase();
            // Remove any prohibition whose core subject is explicitly overridden by the user's answer
            !state.forbidden_paths.is_empty() || !combined.contains(&r_low)
        });
    }
    state.current_objective = clean_ans.chars().take(260).collect();
    let resolution = format!(
        "Clarification utilisateur ({}) : {}",
        question.chars().take(90).collect::<String>(),
        clean_ans.chars().take(160).collect::<String>()
    );
    if !state.resolved_conflicts.contains(&resolution) {
        state.resolved_conflicts.push(resolution.clone());
        if state.resolved_conflicts.len() > 15 {
            state.resolved_conflicts.remove(0);
        }
    }
    if !state
        .obligations
        .iter()
        .any(|o| o.eq_ignore_ascii_case(&resolution))
    {
        state.obligations.push(resolution);
    }
    save_director_state(id, &state);
}

pub fn load_director_state(id: &str) -> DirectorState {
    if !is_valid_id(id) {
        return DirectorState::default();
    }
    let path = conversation_dir(id).join("director.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<DirectorState>(&s).ok())
        .unwrap_or_default()
}

pub fn save_director_state(id: &str, state: &DirectorState) {
    if !is_valid_id(id) {
        return;
    }
    let dir = conversation_dir(id);
    if !dir.is_dir() {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let _ = fs::write(dir.join("director.json"), text);
    }
}

pub fn record_director_intervention(id: &str, kind: &str, summary: &str) {
    let mut state = load_director_state(id);
    state.interventions.push(DirectorIntervention {
        timestamp: event_timestamp(),
        kind: kind.to_string(),
        summary: summary.to_string(),
    });
    if state.interventions.len() > 30 {
        let drop_n = state.interventions.len() - 30;
        state.interventions.drain(0..drop_n);
    }
    save_director_state(id, &state);
}


#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TaskItem {
    pub text: String,
    pub status: String,
    /// When the task was first added (RFC 3339, local time).
    ///
    /// Preserved across updates: `set_tasks` matches incoming tasks on their text so an
    /// agent that re-posts the whole list never resets the creation date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// When the task first reached `done`. Cleared if the task is reopened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

pub fn read_tasks(id: &str) -> Vec<TaskItem> {
    read_meta(id)
        .and_then(|meta| meta.get("tasks").cloned())
        .and_then(|value| serde_json::from_value::<Vec<TaskItem>>(value).ok())
        .unwrap_or_default()
}

pub fn set_tasks(id: &str, tasks: &[TaskItem]) -> std::io::Result<()> {
    let Some(mut meta) = read_meta(id) else {
        return Err(std::io::Error::other("conversation not found"));
    };
    // Keep the history of the list: the agent re-posts the whole list on every update, so
    // the creation date of an existing task and the moment it was finished must survive.
    // Without this the UI showed "added just now" for tasks created minutes ago.
    let previous = read_tasks(id);
    let now = Local::now().to_rfc3339_opts(SecondsFormat::Secs, false);
    let merged: Vec<TaskItem> = tasks
        .iter()
        .map(|task| {
            let existing = previous
                .iter()
                .find(|old| old.text.trim() == task.text.trim());
            let created_at = task
                .created_at
                .clone()
                .or_else(|| existing.and_then(|old| old.created_at.clone()))
                .or_else(|| Some(now.clone()));
            let finished_at = if task.status == "done" {
                task.finished_at
                    .clone()
                    .or_else(|| {
                        existing
                            .filter(|old| old.status == "done")
                            .and_then(|old| old.finished_at.clone())
                    })
                    .or_else(|| Some(now.clone()))
            } else {
                None
            };
            TaskItem {
                text: task.text.clone(),
                status: task.status.clone(),
                created_at,
                finished_at,
            }
        })
        .collect();
    meta["tasks"] = serde_json::to_value(&merged).map_err(std::io::Error::other)?;
    let _ = write_meta(id, &meta);
    Ok(())
}

/// Extra folders the agent is allowed to touch in this conversation (outside the main
/// workspace). They are added either by the user (the "+" button of the composer) or when
/// the user accepts a folder requested by the agent mid-run.
pub fn read_extra_folders(id: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in read_meta(id)
        .and_then(|meta| meta.get("extra_folders").cloned())
        .and_then(|value| serde_json::from_value::<Vec<String>>(value).ok())
        .unwrap_or_default()
    {
        let norm = normalize_workspace_path(&raw);
        if !norm.is_empty()
            && !out
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&norm))
        {
            out.push(norm);
        }
    }
    out
}

pub fn add_extra_folder(id: &str, path: &str) -> std::io::Result<()> {
    let normalized = normalize_workspace_path(path);
    if normalized.is_empty() {
        return Err(std::io::Error::other("empty folder path"));
    }
    let Some(mut meta) = read_meta(id) else {
        return Err(std::io::Error::other("conversation not found"));
    };
    let mut folders = read_extra_folders(id);
    if !folders
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&normalized))
    {
        folders.push(normalized.clone());
    }
    meta["extra_folders"] = serde_json::to_value(&folders).map_err(std::io::Error::other)?;
    // Also clear any pending folder requests covered by the newly granted root
    let granted_path = std::path::Path::new(&normalized);
    let remaining_requests: Vec<FolderRequest> = meta
        .get("folder_requests")
        .cloned()
        .and_then(|v| serde_json::from_value::<Vec<FolderRequest>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|mut req| {
            req.path = normalize_workspace_path(&req.path);
            req
        })
        .filter(|req| {
            !req.path.is_empty()
                && !req.path.eq_ignore_ascii_case(&normalized)
                && !crate::tools::is_within_workspace(
                    granted_path,
                    std::path::Path::new(&req.path),
                )
        })
        .collect();
    meta["folder_requests"] =
        serde_json::to_value(&remaining_requests).map_err(std::io::Error::other)?;
    write_meta(id, &meta)
}

pub fn remove_extra_folder(id: &str, path: &str) -> std::io::Result<()> {
    let normalized = normalize_workspace_path(path);
    let Some(mut meta) = read_meta(id) else {
        return Err(std::io::Error::other("conversation not found"));
    };
    let folders: Vec<String> = read_extra_folders(id)
        .into_iter()
        .filter(|existing| !existing.eq_ignore_ascii_case(&normalized))
        .collect();
    meta["extra_folders"] = serde_json::to_value(&folders).map_err(std::io::Error::other)?;
    write_meta(id, &meta)
}

/// A folder access request emitted by the agent (`request_folder` tool) and awaiting the
/// user's decision.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FolderRequest {
    pub path: String,
    pub reason: String,
}

pub fn read_folder_requests(id: &str) -> Vec<FolderRequest> {
    let granted = read_extra_folders(id);
    let ws = read_conversation(id).and_then(|c| c.normalized_workspace());
    let mut out: Vec<FolderRequest> = Vec::new();
    for mut req in read_meta(id)
        .and_then(|meta| meta.get("folder_requests").cloned())
        .and_then(|value| serde_json::from_value::<Vec<FolderRequest>>(value).ok())
        .unwrap_or_default()
    {
        req.path = normalize_workspace_path(&req.path);
        if req.path.is_empty() {
            continue;
        }
        let req_path = std::path::Path::new(&req.path);
        let already_granted = granted.iter().any(|root| {
            root.eq_ignore_ascii_case(&req.path)
                || crate::tools::is_within_workspace(std::path::Path::new(root), req_path)
        }) || ws.as_ref().is_some_and(|w| {
            w.eq_ignore_ascii_case(&req.path)
                || crate::tools::is_within_workspace(std::path::Path::new(w), req_path)
        });
        if !already_granted
            && !out
                .iter()
                .any(|existing| existing.path.eq_ignore_ascii_case(&req.path))
        {
            out.push(req);
        }
    }
    out
}

pub fn push_folder_request(id: &str, request: FolderRequest) -> std::io::Result<()> {
    let normalized = normalize_workspace_path(&request.path);
    if normalized.is_empty() {
        return Err(std::io::Error::other("empty folder path"));
    }
    let Some(mut meta) = read_meta(id) else {
        return Err(std::io::Error::other("conversation not found"));
    };
    let mut requests = read_folder_requests(id);
    if !requests
        .iter()
        .any(|existing| existing.path.eq_ignore_ascii_case(&normalized))
    {
        requests.push(FolderRequest {
            path: normalized,
            reason: request.reason,
        });
    }
    meta["folder_requests"] = serde_json::to_value(&requests).map_err(std::io::Error::other)?;
    write_meta(id, &meta)
}

pub fn clear_folder_request(id: &str, path: &str) -> std::io::Result<()> {
    let normalized = normalize_workspace_path(path);
    let Some(mut meta) = read_meta(id) else {
        return Err(std::io::Error::other("conversation not found"));
    };
    let requests: Vec<FolderRequest> = read_folder_requests(id)
        .into_iter()
        .filter(|existing| !existing.path.eq_ignore_ascii_case(&normalized))
        .collect();
    meta["folder_requests"] = serde_json::to_value(&requests).map_err(std::io::Error::other)?;
    write_meta(id, &meta)
}

/// Interactive multiple-choice + free-form question asked by the AI (or Director AI)
/// when the user contradicts an earlier rule or when clarification is needed.
///
/// Always contains between 2 and 5 AI-selected propositions (`options`), plus 1 free-form
/// user prompt proposition in the UI (total: minimum 3, maximum 6 propositions).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UserQuestion {
    pub id: String,
    pub question: String,
    /// Between 2 and 5 AI-selected options. The UI adds 1 free-form user prompt option (total 3..=6).
    pub options: Vec<String>,
    /// Optional context or Director AI contradiction explanation.
    pub context: String,
    /// Optional placeholder for the user's free-form input row.
    pub custom_placeholder: String,
    /// Filled once the user clicks an AI option or submits their custom prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// Enforces the strict contract: between 2 and 5 AI-selected options (`2..=5`), so that with
/// the 1 free-form user input row in the UI there are always between 3 and 6 propositions in total.
pub fn normalize_question_options(raw: Vec<String>) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if !trimmed.is_empty()
            && !cleaned
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            cleaned.push(trimmed.to_string());
        }
    }
    if cleaned.is_empty() {
        cleaned.push("Appliquer la nouvelle consigne (remplacer l'ancienne règle)".to_string());
        cleaned.push("Conserver l'ancienne consigne du Directeur IA".to_string());
    } else if cleaned.len() == 1 {
        cleaned.push("Conserver le comportement / la consigne précédente".to_string());
    }
    if cleaned.len() > 5 {
        cleaned.truncate(5);
    }
    cleaned
}

/// Returns the active unanswered question for the UI (`answer.is_none()`).
pub fn read_pending_question(id: &str) -> Option<UserQuestion> {
    read_question_state(id).filter(|q| q.answer.is_none() && !q.question.trim().is_empty())
}

/// Returns the stored question state (including once `answer` is populated so the waiting agent loop can read it).
pub fn read_question_state(id: &str) -> Option<UserQuestion> {
    read_meta(id)
        .and_then(|meta| meta.get("pending_question").cloned())
        .and_then(|value| serde_json::from_value::<UserQuestion>(value).ok())
        .map(|mut q| {
            q.options = normalize_question_options(q.options);
            q
        })
}

pub fn set_pending_question(id: &str, mut question: UserQuestion) -> std::io::Result<UserQuestion> {
    let Some(mut meta) = read_meta(id) else {
        return Err(std::io::Error::other("conversation not found"));
    };
    if question.id.trim().is_empty() {
        question.id = format!("q_{}", uuid::Uuid::new_v4().simple());
    }
    question.question = question.question.trim().to_string();
    question.options = normalize_question_options(question.options);
    question.answer = None;
    meta["pending_question"] = serde_json::to_value(&question).map_err(std::io::Error::other)?;
    write_meta(id, &meta)?;
    Ok(question)
}

pub fn answer_pending_question(id: &str, answer: &str) -> std::io::Result<Option<UserQuestion>> {
    let trimmed = answer.trim();
    if trimmed.is_empty() {
        return Err(std::io::Error::other("empty answer"));
    }
    let Some(mut meta) = read_meta(id) else {
        return Err(std::io::Error::other("conversation not found"));
    };
    let Some(mut question) = meta
        .get("pending_question")
        .cloned()
        .and_then(|v| serde_json::from_value::<UserQuestion>(v).ok())
    else {
        return Ok(None);
    };
    question.options = normalize_question_options(question.options);
    question.answer = Some(trimmed.to_string());
    meta["pending_question"] = serde_json::to_value(&question).map_err(std::io::Error::other)?;
    write_meta(id, &meta)?;
    apply_user_resolution_to_director(id, &question.question, trimmed);
    Ok(Some(question))
}

pub fn clear_pending_question(id: &str) -> std::io::Result<()> {
    let Some(mut meta) = read_meta(id) else {
        return Ok(());
    };
    if let Some(obj) = meta.as_object_mut() {
        obj.remove("pending_question");
    }
    write_meta(id, &meta)
}
pub fn create_conversation(title: &str, working_dir: Option<&str>) -> std::io::Result<Conversation> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    fs::create_dir_all(conversation_dir(&id).join("events"))?;
    let now = now_utc();
    let norm_dir = working_dir.map(normalize_workspace_path).unwrap_or_default();
    let meta = json!({
        "title": title,
        "created_at": now,
        "updated_at": now,
        "execution_status": "idle",
        "workspace": {
            "working_dir": norm_dir,
            "kind": "LocalWorkspace",
        },
    });
    write_meta(&id, &meta)?;
    Ok(conversation_from_meta(id, &meta))
}

/// Creates a real first-class conversation in `dev_conversations/<id>` for a spawned sub-agent,
/// linked to its parent conversation (`parent_id`) and inheriting its workspace and granted folders.
pub fn create_subagent_conversation(
    parent_id: &str,
    name: &str,
    role: &str,
    working_dir: Option<&str>,
    llm_model: &str,
) -> std::io::Result<Conversation> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    fs::create_dir_all(conversation_dir(&id).join("events"))?;
    let now = now_utc();
    let norm_dir = working_dir.map(normalize_workspace_path).unwrap_or_default();
    let extra_folders = read_extra_folders(parent_id);
    let title = if name.trim().is_empty() {
        format!("🤖 {role}")
    } else {
        format!("🤖 {}", name.trim())
    };
    let meta = json!({
        "title": title,
        "parent_id": parent_id,
        "subagent_name": name.trim(),
        "subagent_role": role.trim(),
        "llm_model": llm_model,
        "created_at": now,
        "updated_at": now,
        "execution_status": "running",
        "extra_folders": extra_folders,
        "workspace": {
            "working_dir": norm_dir,
            "kind": "LocalWorkspace",
        },
    });
    write_meta(&id, &meta)?;
    Ok(conversation_from_meta(id, &meta))
}

pub fn set_status(id: &str, status: &str) {
    if let Some(mut meta) = read_meta(id) {
        meta["execution_status"] = json!(status);
        meta["updated_at"] = json!(now_utc());
        let _ = write_meta(id, &meta);
    }
}

pub fn rename_conversation(id: &str, title: &str) -> std::io::Result<()> {
    let mut meta = read_meta(id).ok_or_else(|| std::io::Error::other("conversation not found"))?;
    meta["title"] = json!(title);
    write_meta(id, &meta)
}

pub fn set_conversation_workspace(id: &str, working_dir: Option<&str>) -> std::io::Result<()> {
    let mut meta = read_meta(id).ok_or_else(|| std::io::Error::other("conversation not found"))?;
    let norm = working_dir.map(normalize_workspace_path).unwrap_or_default();
    meta["workspace"] = json!({
        "working_dir": norm,
        "kind": "LocalWorkspace",
    });
    meta["updated_at"] = json!(now_utc());
    if !norm.is_empty() {
        let mut folders = read_extra_folders(id);
        if !folders
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&norm))
        {
            folders.push(norm.clone());
        }
        if let Ok(val) = serde_json::to_value(&folders) {
            meta["extra_folders"] = val;
        }
        let granted_path = std::path::Path::new(&norm);
        let remaining_requests: Vec<FolderRequest> = meta
            .get("folder_requests")
            .cloned()
            .and_then(|v| serde_json::from_value::<Vec<FolderRequest>>(v).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|mut req| {
                req.path = normalize_workspace_path(&req.path);
                req
            })
            .filter(|req| {
                !req.path.is_empty()
                    && !req.path.eq_ignore_ascii_case(&norm)
                    && !crate::tools::is_within_workspace(
                        granted_path,
                        std::path::Path::new(&req.path),
                    )
            })
            .collect();
        if let Ok(val) = serde_json::to_value(&remaining_requests) {
            meta["folder_requests"] = val;
        }
    }
    write_meta(id, &meta)?;

    // Propagate workspace and folder permissions to any spawned sub-agent conversations of `id`
    for dir in conversation_dirs_of(&conversations_dir()) {
        let Some(sub_id) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if sub_id == id {
            continue;
        }
        let Some(mut sub_meta) = read_meta(sub_id) else {
            continue;
        };
        if sub_meta.get("parent_id").and_then(Value::as_str) == Some(id) {
            sub_meta["workspace"] = json!({
                "working_dir": norm,
                "kind": "LocalWorkspace",
            });
            if !norm.is_empty() {
                let mut sub_folders = read_extra_folders(sub_id);
                if !sub_folders
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&norm))
                {
                    sub_folders.push(norm.clone());
                }
                if let Ok(val) = serde_json::to_value(&sub_folders) {
                    sub_meta["extra_folders"] = val;
                }
            }
            let _ = write_meta(sub_id, &sub_meta);
        }
    }
    Ok(())
}

/// Records the model a conversation is actually chatting with.
///
/// The context ring and the price estimate must follow the model of the *conversation*, not
/// the global default: switching model from the composer only changed the global entry, so a
/// conversation kept showing the context window of the previous model.
pub fn set_conversation_model(id: &str, model: &str) -> std::io::Result<()> {
    let mut meta = read_meta(id).ok_or_else(|| std::io::Error::other("conversation not found"))?;
    meta["llm_model"] = json!(model);
    write_meta(id, &meta)
}

pub fn delete_conversation(id: &str) -> std::io::Result<()> {
    if !is_valid_id(id) {
        return Err(std::io::Error::other("invalid conversation id"));
    }
    let primary = conversations_dir().join(id);
    let mut result = Ok(());
    if primary.exists() {
        result = fs::remove_dir_all(&primary);
    }
    // Symmetric delete: while the legacy folder is still around, a conversation removed in
    // MashFlow must not reappear from `.MashNey` on the next listing.
    let legacy = legacy_data_dir().join("dev_conversations").join(id);
    if legacy.exists() {
        let _ = fs::remove_dir_all(&legacy);
    }
    result
}

/// Compacts older tool observations in a conversation to free up context tokens.
pub fn compact_conversation(
    id: &str,
    keep_tail: usize,
    max_tool_chars: usize,
) -> Result<usize, String> {
    if !is_valid_id(id) {
        return Err("invalid conversation id".into());
    }
    let files = event_files(id);
    let boundary = files.len().saturating_sub(keep_tail.max(2));
    let mut compacted = 0usize;
    let limit = max_tool_chars.max(200);
    for path in files.iter().take(boundary) {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let Ok(mut event) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let kind = event.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind != "ObservationEvent" {
            continue;
        }
        let mut modified = false;
        if let Some(items) = event
            .get_mut("observation")
            .and_then(|o| o.get_mut("content"))
            .and_then(Value::as_array_mut)
        {
            for item in items.iter_mut() {
                if let Some(s) = item.get("text").and_then(Value::as_str) {
                    if s.chars().count() > limit {
                        let head: String = s.chars().take(limit).collect();
                        item["text"] = json!(format!("{head}\n... [compacted]"));
                        modified = true;
                    }
                }
            }
        }
        if modified {
            if let Ok(new_text) = serde_json::to_string(&event) {
                let _ = fs::write(path, new_text);
                compacted += 1;
            }
        }
    }
    if let Some(mut meta) = read_meta(id) {
        if let Some(usage) = meta.get_mut("usage") {
            usage["lastPromptTokens"] = json!(0);
        }
        meta["updated_at"] = json!(now_utc());
        let _ = write_meta(id, &meta);
    }
    Ok(compacted)
}

/// Stores a `<compressed_session_state>` summary in `meta.json` for older events before `keep_tail`
/// WITHOUT deleting any `event-XXXXX.json` files from disk, so the user's conversation history
/// and Time-Travel Rewind remain 100% intact.
pub fn replace_old_events_with_summary(
    id: &str,
    keep_tail: usize,
    summary: &str,
) -> Result<usize, String> {
    if !is_valid_id(id) {
        return Err("invalid conversation id".into());
    }
    let files = event_files(id);
    // Clean up any legacy `event-00000-condensed-*.json` injected by earlier versions
    for path in &files {
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("event-00000-condensed-"))
        {
            let _ = fs::remove_file(path);
        }
    }
    let min_keep = keep_tail.max(4);
    if files.len() <= min_keep + 1 {
        return Ok(0);
    }
    let mut cut = files.len().saturating_sub(min_keep);
    // Ensure we don't slice right before an ObservationEvent (keep Action + Observation paired)
    while cut < files.len() {
        let is_obs = fs::read_to_string(&files[cut])
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.get("kind").and_then(Value::as_str).map(|s| s == "ObservationEvent"))
            .unwrap_or(false);
        if is_obs {
            cut += 1;
        } else {
            break;
        }
    }
    if cut <= 1 {
        return Ok(0);
    }
    if let Some(mut meta) = read_meta(id) {
        meta["condensed_summary"] = json!(summary);
        meta["condensed_up_to"] = json!(cut);
        if let Some(usage) = meta.get_mut("usage") {
            usage["lastPromptTokens"] = json!(0);
            usage["lastCachedTokens"] = json!(0);
        }
        meta["updated_at"] = json!(now_utc());
        let _ = write_meta(id, &meta);
    }
    Ok(cut)
}

/// Reads `(condensed_up_to, condensed_summary)` from `meta.json` if the conversation was condensed.
pub fn read_condensed_state(id: &str) -> Option<(usize, String)> {
    let meta = read_meta(id)?;
    let up_to = meta.get("condensed_up_to")?.as_u64()? as usize;
    let summary = meta.get("condensed_summary")?.as_str()?.trim().to_string();
    if up_to > 0 && !summary.is_empty() {
        Some((up_to, summary))
    } else {
        None
    }
}

#[derive(Clone, Debug)]
pub struct Automation {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub enabled: bool,
}

fn automations_connection() -> Option<rusqlite::Connection> {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("automations.db");
    let conn = rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS automations (
            id CHAR(32) NOT NULL PRIMARY KEY,
            user_id CHAR(32) NOT NULL DEFAULT '00000000000000000000000000000000',
            org_id CHAR(32) NOT NULL DEFAULT '00000000000000000000000000000000',
            name VARCHAR(500) NOT NULL,
            \"trigger\" JSON NOT NULL DEFAULT '{\"type\":\"manual\"}',
            tarball_path TEXT NOT NULL DEFAULT '',
            setup_script_path TEXT,
            entrypoint TEXT NOT NULL DEFAULT '',
            timeout INTEGER,
            enabled BOOLEAN DEFAULT 1 NOT NULL,
            deleted_at DATETIME,
            last_triggered_at DATETIME,
            last_polled_at DATETIME,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP NOT NULL,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP NOT NULL,
            prompt TEXT,
            model VARCHAR(64),
            keep_alive BOOLEAN,
            telemetry_distinct_id VARCHAR(256),
            preset_metadata JSON,
            disabled_reason TEXT,
            disabled_detail JSON,
            disabled_at DATETIME,
            agent_profile_id CHAR(32),
            state VARCHAR(20) DEFAULT 'ACTIVE' NOT NULL,
            observability_associations JSON
        );",
    );
    Some(conn)
}

pub fn list_automations() -> Vec<Automation> {
    let Some(conn) = automations_connection() else {
        return Vec::new();
    };
    let Ok(mut statement) = conn.prepare(
        "SELECT id, name, COALESCE(prompt, ''), enabled FROM automations \
         WHERE deleted_at IS NULL ORDER BY created_at DESC",
    ) else {
        return Vec::new();
    };
    statement
        .query_map([], |row| {
            Ok(Automation {
                id: row.get(0)?,
                name: row.get(1)?,
                prompt: row.get(2)?,
                enabled: row.get(3)?,
            })
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

pub fn create_automation(name: &str, prompt: &str, model: &str) -> Result<(), String> {
    let conn = automations_connection().ok_or("automations database unavailable")?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let local_org = "00000000000000000000000000000000";
    conn.execute(
        "INSERT INTO automations (id, user_id, org_id, name, \"trigger\", tarball_path, entrypoint, enabled, prompt, model, state) \
         VALUES (?1, ?2, ?3, ?4, '{\"type\":\"manual\"}', '', '', 1, ?5, ?6, 'ACTIVE')",
        rusqlite::params![id, local_org, local_org, name, prompt, model],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// Returns an isolated per-conversation Sandbox VM folder (`%APPDATA%\.MashFlow\workspaces\<id>`)
/// when the user has not selected a project folder, so the agent is NEVER given access to `USERPROFILE`.
pub fn vm_sandbox_dir(id: &str) -> PathBuf {
    let safe_id = if is_valid_id(id) { id } else { "default" };
    let dir = data_dir().join("workspaces").join(safe_id);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn set_automation_enabled(id: &str, enabled: bool) -> Result<(), String> {
    let conn = automations_connection().ok_or("automations database unavailable")?;
    conn.execute(
        "UPDATE automations SET enabled = ?2, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        rusqlite::params![id, enabled],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn delete_automation(id: &str) -> Result<(), String> {
    let conn = automations_connection().ok_or("automations database unavailable")?;
    conn.execute(
        "UPDATE automations SET deleted_at = CURRENT_TIMESTAMP WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// Skills, plugins and extensions shipped in the data folder.
pub fn installed_folder(folder: &str) -> Vec<String> {
    if !is_valid_id(folder) {
        return Vec::new();
    }
    let mut names: Vec<String> = fs::read_dir(data_dir().join(folder))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| !name.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn event_files(id: &str) -> Vec<PathBuf> {
    if !is_valid_id(id) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(conversation_dir(id).join("events")) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("event-") && name.ends_with(".json"))
        })
        .collect();
    files.sort_by_key(|path| {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let seq = name
            .strip_prefix("event-")
            .and_then(|rest| rest.split('-').next())
            .and_then(|digits| digits.parse::<usize>().ok())
            .unwrap_or(0);
        (seq, name)
    });
    files
}

fn position_of(id: &str, event_id: &str) -> Option<usize> {
    if !is_valid_id(id) || !is_valid_id(event_id) {
        return None;
    }
    let suffix = format!("-{event_id}.json");
    event_files(id).iter().position(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(&suffix))
    })
}

/// Removes every event after `event_id` (inclusive of it staying), keeping history before it.
pub fn truncate_after(id: &str, event_id: &str) -> Result<usize, String> {
    let files = event_files(id);
    let position = position_of(id, event_id).ok_or("event not found")?;
    let mut removed = 0;
    for path in files.iter().skip(position + 1) {
        fs::remove_file(path).map_err(|error| error.to_string())?;
        removed += 1;
    }
    if let Some(mut meta) = read_meta(id) {
        if let Some(usage) = meta.get_mut("usage") {
            usage["lastPromptTokens"] = json!(0);
        }
        meta["execution_status"] = json!("paused");
        meta["updated_at"] = json!(now_utc());
        let _ = write_meta(id, &meta);
    }
    Ok(removed)
}

static ACTIVE_CHECKPOINT: std::sync::OnceLock<std::sync::Mutex<Option<(String, String)>>> =
    std::sync::OnceLock::new();

fn active_checkpoint_lock() -> &'static std::sync::Mutex<Option<(String, String)>> {
    ACTIVE_CHECKPOINT.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn set_active_checkpoint(conv_id: &str, event_id: &str) {
    if let Ok(mut guard) = active_checkpoint_lock().lock() {
        *guard = Some((conv_id.to_string(), event_id.to_string()));
    }
}

pub fn clear_active_checkpoint() {
    if let Ok(mut guard) = active_checkpoint_lock().lock() {
        *guard = None;
    }
}

/// Automatically snapshots `target` before `write_file`, `edit_file`, `multi_edit`, or `apply_patch` modifies it.
pub fn backup_file_before_write(target: &std::path::Path) {
    let Some((conv_id, event_id)) = active_checkpoint_lock().lock().ok().and_then(|g| g.clone())
    else {
        return;
    };
    if !is_valid_id(&conv_id) || !is_valid_id(&event_id) {
        return;
    }
    let ckpt_dir = conversation_dir(&conv_id).join("checkpoints").join(&event_id);
    if fs::create_dir_all(&ckpt_dir).is_err() {
        return;
    }
    let manifest_path = ckpt_dir.join("manifest.json");
    let mut entries: Vec<Value> = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let target_str = target.to_string_lossy().to_string();
    let already_saved = entries.iter().any(|e| {
        e.get("path")
            .and_then(Value::as_str)
            .is_some_and(|p| p.eq_ignore_ascii_case(&target_str))
    });
    if already_saved {
        return;
    }

    let existed = target.exists() && target.is_file();
    let backup_file = if existed {
        let name = format!("file_{}.bak", entries.len());
        if fs::copy(target, ckpt_dir.join(&name)).is_err() {
            return;
        }
        name
    } else {
        String::new()
    };

    entries.push(json!({
        "path": target_str,
        "existed": existed,
        "backup_file": backup_file,
    }));
    if let Ok(serialized) = serde_json::to_string_pretty(&entries) {
        let _ = fs::write(&manifest_path, serialized);
    }
}

fn restore_checkpoint_dir(ckpt_dir: &std::path::Path) -> usize {
    let manifest_path = ckpt_dir.join("manifest.json");
    let Ok(raw) = fs::read_to_string(&manifest_path) else {
        return 0;
    };
    let Ok(entries) = serde_json::from_str::<Vec<Value>>(&raw) else {
        return 0;
    };
    let mut restored = 0usize;
    for entry in entries.iter().rev() {
        let Some(path_str) = entry.get("path").and_then(Value::as_str) else {
            continue;
        };
        let existed = entry.get("existed").and_then(Value::as_bool).unwrap_or(false);
        let backup_file = entry.get("backup_file").and_then(Value::as_str).unwrap_or("");
        let target = std::path::Path::new(path_str);
        if crate::tools::is_protected_path(target) {
            continue;
        }
        if existed && !backup_file.is_empty() {
            let Some(safe_bak) = std::path::Path::new(backup_file)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty() && *s != "." && *s != "..")
            else {
                continue;
            };
            let bak = ckpt_dir.join(safe_bak);
            if bak.exists() {
                if let Some(parent) = target.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if fs::copy(&bak, target).is_ok() {
                    restored += 1;
                }
            }
        } else if !existed && target.exists() && target.is_file() {
            if fs::remove_file(target).is_ok() {
                restored += 1;
            }
        }
    }
    let _ = fs::remove_dir_all(ckpt_dir);
    restored
}

/// Restores all file checkpoints created by events strictly after `event_id` (in reverse chronological order),
/// then truncates the conversation events after `event_id`.
pub fn restore_checkpoints_and_truncate_after(id: &str, event_id: &str) -> Result<(usize, usize), String> {
    let files = event_files(id);
    let position = position_of(id, event_id).ok_or("event not found")?;
    let mut restored_files = 0usize;
    for path in files.iter().skip(position + 1).rev() {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            // event-NNNNN-<uuid>
            if let Some(ev_id) = stem.splitn(3, '-').nth(2) {
                let ckpt_dir = conversation_dir(id).join("checkpoints").join(ev_id);
                if ckpt_dir.is_dir() {
                    restored_files += restore_checkpoint_dir(&ckpt_dir);
                }
            }
        }
    }
    let removed_events = truncate_after(id, event_id)?;
    Ok((removed_events, restored_files))
}

/// Rewinds a conversation to `event_id`.
/// When `event_id` is a user message, removes that message and all subsequent events
/// (restoring file checkpoints from `position` onwards when `restore_files` is true)
/// and returns the user message text so it can be restored into the composer input box.
pub fn rewind_conversation(
    id: &str,
    event_id: &str,
    restore_files: bool,
) -> Result<(usize, usize, Option<String>), String> {
    let files = event_files(id);
    let position = position_of(id, event_id).ok_or("event not found")?;

    let mut rewound_user_text: Option<String> = None;
    let mut is_user_event = false;
    if let Ok(raw) = fs::read_to_string(&files[position]) {
        if let Ok(ev) = serde_json::from_str::<Value>(&raw) {
            let src_user = ev.get("source").and_then(Value::as_str) == Some("user");
            let role_user =
                ev.pointer("/llm_message/role").and_then(Value::as_str) == Some("user");
            if src_user || role_user {
                is_user_event = true;
                let text = match ev.pointer("/llm_message/content") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(arr)) => arr
                        .iter()
                        .filter_map(|item| item.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                if !text.trim().is_empty() {
                    rewound_user_text = Some(text);
                }
            }
        }
    }

    let remove_from = if is_user_event {
        position
    } else {
        position + 1
    };

    let mut restored_files = 0usize;
    if restore_files {
        for path in files.iter().skip(remove_from).rev() {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if let Some(ev_id) = stem.splitn(3, '-').nth(2) {
                    let ckpt_dir = conversation_dir(id).join("checkpoints").join(ev_id);
                    if ckpt_dir.is_dir() {
                        restored_files += restore_checkpoint_dir(&ckpt_dir);
                    }
                }
            }
        }
    } else {
        for path in files.iter().skip(remove_from) {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if let Some(ev_id) = stem.splitn(3, '-').nth(2) {
                    let ckpt_dir = conversation_dir(id).join("checkpoints").join(ev_id);
                    if ckpt_dir.is_dir() {
                        let _ = fs::remove_dir_all(&ckpt_dir);
                    }
                }
            }
        }
    }

    let mut removed_events = 0usize;
    for path in files.iter().skip(remove_from) {
        if fs::remove_file(path).is_ok() {
            removed_events += 1;
        }
    }

    if remove_from == 0 {
        let _ = set_tasks(id, &[]);
    }
    let _ = clear_pending_question(id);

    if let Some(mut meta) = read_meta(id) {
        if let Some(usage) = meta.get_mut("usage") {
            usage["lastPromptTokens"] = json!(0);
        }
        meta["execution_status"] = json!("paused");
        meta["updated_at"] = json!(now_utc());
        let _ = write_meta(id, &meta);
    }

    Ok((removed_events, restored_files, rewound_user_text))
}

/// Reverts a single file either from the most recent checkpoint in `id` (or specific `action_id`) or via `git checkout --`.
pub fn revert_single_file(
    id: &str,
    workspace: Option<&str>,
    file_path: &str,
    action_id: Option<&str>,
) -> Result<String, String> {
    let resolved = if let Some(ws) = workspace.filter(|w| !w.trim().is_empty()) {
        let p = std::path::Path::new(file_path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::path::Path::new(ws).join(p)
        }
    } else {
        std::path::PathBuf::from(file_path)
    };
    if crate::tools::is_protected_path(&resolved) {
        return Err("access denied: protected application data directory".into());
    }
    if let Some(ws) = workspace.filter(|w| !w.trim().is_empty()) {
        if !crate::tools::is_within_workspace(std::path::Path::new(ws), &resolved) {
            return Err("access denied: file is outside the workspace directory".into());
        }
    }
    let resolved_norm = resolved.to_string_lossy().replace('/', "\\").to_lowercase();
    let file_norm = file_path.replace('/', "\\").to_lowercase();

    // 1. Check specific action_id checkpoint first, then scan conversation checkpoints newest-first
    if is_valid_id(id) {
        let mut candidate_dirs = Vec::new();
        let ckpts_root = conversation_dir(id).join("checkpoints");
        if let Some(aid) = action_id.filter(|a| is_valid_id(a)) {
            let d = ckpts_root.join(aid);
            if d.is_dir() {
                candidate_dirs.push(d);
            }
        }
        for ev_file in event_files(id).into_iter().rev() {
            if let Some(stem) = ev_file.file_stem().and_then(|s| s.to_str()) {
                if let Some(ev_id) = stem.splitn(3, '-').nth(2) {
                    let d = ckpts_root.join(ev_id);
                    if d.is_dir() && !candidate_dirs.contains(&d) {
                        candidate_dirs.push(d);
                    }
                }
            }
        }
        for dir in candidate_dirs {
            let manifest_path = dir.join("manifest.json");
            let Ok(raw) = fs::read_to_string(&manifest_path) else {
                continue;
            };
            let Ok(entries) = serde_json::from_str::<Vec<Value>>(&raw) else {
                continue;
            };
            for entry in &entries {
                let Some(p_str) = entry.get("path").and_then(Value::as_str) else {
                    continue;
                };
                let p_norm = p_str.replace('/', "\\").to_lowercase();
                if p_norm == resolved_norm || p_norm.ends_with(&format!("\\{file_norm}")) {
                    let existed = entry.get("existed").and_then(Value::as_bool).unwrap_or(false);
                    let backup_file = entry.get("backup_file").and_then(Value::as_str).unwrap_or("");
                    let target = std::path::Path::new(p_str);
                    if crate::tools::is_protected_path(target) {
                        return Err("access denied: protected application data directory".into());
                    }
                    if let Some(ws) = workspace.filter(|w| !w.trim().is_empty()) {
                        if !crate::tools::is_within_workspace(std::path::Path::new(ws), target) {
                            return Err("access denied: checkpoint target is outside workspace".into());
                        }
                    }
                    if existed && !backup_file.is_empty() {
                        let Some(safe_bak) = std::path::Path::new(backup_file)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .filter(|s| !s.is_empty() && *s != "." && *s != "..")
                        else {
                            continue;
                        };
                        let bak = dir.join(safe_bak);
                        if bak.exists() {
                            fs::copy(&bak, target).map_err(|e| e.to_string())?;
                            return Ok(format!("Restored {} from checkpoint", file_path));
                        }
                    } else if !existed && target.exists() {
                        fs::remove_file(target).map_err(|e| e.to_string())?;
                        return Ok(format!("Removed newly created file {}", file_path));
                    }
                }
            }
        }
    }

    // 2. Fallback to `git checkout -- <file_path>` in workspace
    if let Some(ws) = workspace.filter(|w| !w.trim().is_empty()) {
        let mut cmd = std::process::Command::new("git");
        cmd.current_dir(ws).args(["checkout", "--", file_path]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                return Ok(format!("Reverted {} via git checkout", file_path));
            }
        }
    }

    Err(format!(
        "No checkpoint or git history found to revert '{}'",
        file_path
    ))
}

/// Copies the conversation up to `event_id` into a new conversation.
pub fn fork_conversation(id: &str, event_id: &str) -> Result<Conversation, String> {
    let meta = read_meta(id).ok_or("conversation not found")?;
    let files = event_files(id);
    let position = position_of(id, event_id).ok_or("event not found")?;
    let new_id = uuid::Uuid::new_v4().simple().to_string();
    let events_dir = conversation_dir(&new_id).join("events");
    fs::create_dir_all(&events_dir).map_err(|error| error.to_string())?;
    for path in files.iter().take(position + 1) {
        if let Some(name) = path.file_name() {
            fs::copy(path, events_dir.join(name)).map_err(|error| error.to_string())?;
        }
    }
    let now = now_utc();
    let mut new_meta = meta.clone();
    let title = str_field(&meta, "title").unwrap_or("Conversation");
    new_meta["title"] = json!(format!("{title} (fork)"));
    new_meta["created_at"] = json!(now);
    new_meta["updated_at"] = json!(now);
    new_meta["execution_status"] = json!("idle");
    if let Some(map) = new_meta.as_object_mut() {
        map.remove("usage");
    }
    write_meta(&new_id, &new_meta).map_err(|error| error.to_string())?;
    read_conversation(&new_id).ok_or_else(|| "fork could not be created".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_can_be_paged_from_the_end() {
        let conversation = create_conversation("Paging", None).unwrap();
        let id = conversation.id.clone();
        for _ in 0..5 {
            append_event(&id, json!({"kind": "MessageEvent", "source": "user"})).unwrap();
        }
        assert_eq!(count_events(&id), 5);
        let tail = load_events_range(&id, 3, 5);
        assert_eq!(tail.len(), 2);
        let all = load_events_range(&id, 0, 5);
        assert_eq!(all[3]["id"], tail[0]["id"]);
        let _ = delete_conversation(&id);
    }
    #[test]
    fn lists_existing_conversations_when_data_folder_is_present() {
        if !conversations_dir().is_dir() || conversation_dirs_of(&conversations_dir()).is_empty() {
            return;
        }
        let conversations = list_conversations();
        assert!(!conversations.is_empty());
        assert!(!conversations[0].title.is_empty());
    }

    #[test]
    fn rejects_path_traversal_ids() {
        assert!(!is_valid_id(""));
        assert!(!is_valid_id("../secret"));
        assert!(!is_valid_id("..\\secret"));
        assert!(!is_valid_id("a/b"));
        assert!(!is_valid_id("a.b"));
        assert!(is_valid_id("f47ac10b-58cc-4372-a567-0e02b2c3d479"));
        assert!(read_conversation("../config").is_none());
        assert!(delete_conversation("../config").is_err());
    }

    #[test]
    fn fork_and_rewind_close_the_history_at_an_event() {
        let conversation = create_conversation("Fork source", None).unwrap();
        let id = conversation.id.clone();
        let first = append_event(&id, json!({"kind": "MessageEvent", "source": "user"})).unwrap();
        let second = append_event(&id, json!({"kind": "MessageEvent", "source": "user"})).unwrap();
        append_event(&id, json!({"kind": "MessageEvent", "source": "agent"})).unwrap();

        let fork = fork_conversation(&id, &second).unwrap();
        assert!(fork.title.ends_with("(fork)"));
        assert_eq!(load_events(&fork.id).len(), 2);

        let removed = truncate_after(&id, &second).unwrap();
        assert_eq!(removed, 1);
        assert_eq!(load_events(&id).len(), 2);
        assert_eq!(load_events(&id)[0]["id"], json!(first));

        // Appending after truncate should not collide sequence numbers
        let third = append_event(&id, json!({"kind": "MessageEvent", "source": "user"})).unwrap();
        assert_eq!(load_events(&id).len(), 3);
        assert_eq!(load_events(&id)[2]["id"], json!(third));

        let _ = delete_conversation(&fork.id);
        let _ = delete_conversation(&id);
    }

    #[test]
    fn conversation_roundtrip_create_append_rename_move_delete() {
        let conversation = create_conversation("Roundtrip", Some("C:\\tmp")).unwrap();
        let id = conversation.id.clone();
        append_event(&id, json!({"kind": "MessageEvent", "source": "user"})).unwrap();
        append_event(&id, json!({"kind": "MessageEvent", "source": "agent"})).unwrap();
        assert_eq!(load_events(&id).len(), 2);
        assert_eq!(load_events_from(&id, 1).len(), 1);
        rename_conversation(&id, "Renamed").unwrap();
        assert_eq!(read_conversation(&id).unwrap().title, "Renamed");
        set_conversation_workspace(&id, Some("C:\\NewProject")).unwrap();
        assert_eq!(
            read_conversation(&id).unwrap().workspace_working_dir.as_deref(),
            Some("C:\\NewProject")
        );
        set_status(&id, "running");
        assert_eq!(
            read_conversation(&id).unwrap().execution_status.as_deref(),
            Some("running")
        );
        delete_conversation(&id).unwrap();
        assert!(read_conversation(&id).is_none());
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mashflow-migrate-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn merge_copies_missing_files_and_never_overwrites() {
        let legacy = temp_dir("legacy");
        let target = temp_dir("target");
        fs::create_dir_all(legacy.join("dev_conversations/conv-a/events")).unwrap();
        fs::write(legacy.join("dev_conversations/conv-a/meta.json"), "{\"title\":\"old\"}")
            .unwrap();
        fs::write(
            legacy.join("dev_conversations/conv-a/events/event-00001-x.json"),
            "{}",
        )
        .unwrap();
        fs::write(legacy.join("desktop.json"), "{\"collapsed\":false}").unwrap();
        // The target already has its own prefs: they must win.
        fs::write(target.join("desktop.json"), "{\"collapsed\":true}").unwrap();

        merge_dir(&legacy, &target);

        assert_eq!(count_conversations(&target.join("dev_conversations")), 1);
        assert_eq!(
            fs::read_to_string(target.join("dev_conversations/conv-a/meta.json")).unwrap(),
            "{\"title\":\"old\"}"
        );
        for name in ["dev_conversations", "skills"] {
            let from = legacy.join(name);
            if from.is_dir() {
                merge_dir(&from, &target.join(name));
            }
        }
        // Safety net of the real migration: secret key + config follow only when absent.
        fs::write(legacy.join("config.json"), "{\"active\":\"deepseek\"}").unwrap();
        fs::write(legacy.join("secret-key.txt"), "legacy-secret").unwrap();
        copy_file_if_missing(&legacy.join("secret-key.txt"), &target.join("secret-key.txt"));
        copy_file_if_missing(&legacy.join("config.json"), &target.join("config.json"));
        assert_eq!(
            fs::read_to_string(target.join("secret-key.txt")).unwrap(),
            "legacy-secret"
        );
        assert_eq!(
            fs::read_to_string(target.join("config.json")).unwrap(),
            "{\"active\":\"deepseek\"}"
        );
        // A second pass must be a no-op (idempotent, safe on every launch).
        merge_dir(&legacy, &target);
        assert_eq!(
            fs::read_to_string(target.join("desktop.json")).unwrap(),
            "{\"collapsed\":true}"
        );

        let _ = fs::remove_dir_all(&legacy);
        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn merge_keeps_the_newer_conversation_of_the_target() {
        let legacy = temp_dir("legacy2");
        let target = temp_dir("target2");
        fs::create_dir_all(legacy.join("dev_conversations/conv-x")).unwrap();
        fs::create_dir_all(target.join("dev_conversations/conv-x")).unwrap();
        fs::write(legacy.join("dev_conversations/conv-x/meta.json"), "old").unwrap();
        fs::write(target.join("dev_conversations/conv-x/meta.json"), "new").unwrap();

        merge_dir(
            &legacy.join("dev_conversations"),
            &target.join("dev_conversations"),
        );

        assert_eq!(
            fs::read_to_string(target.join("dev_conversations/conv-x/meta.json")).unwrap(),
            "new"
        );
        assert_eq!(count_conversations(&target.join("dev_conversations")), 1);

        let _ = fs::remove_dir_all(&legacy);
        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn conversation_dir_falls_back_to_the_legacy_folder() {
        // A conversation that only exists in the legacy folder must never be reported as
        // missing (that is what made the whole history look empty after the rename).
        let primary = conversations_dir().join("legacy-only-probe");
        let legacy = legacy_data_dir().join("dev_conversations/legacy-only-probe");
        if primary.exists() {
            return;
        }
        let Ok(_) = fs::create_dir_all(&legacy) else {
            return;
        };
        fs::write(legacy.join("meta.json"), "{\"title\":\"Legacy\"}").unwrap();
        fs::write(
            legacy.join("meta.json"),
            "{\"title\":\"Legacy\",\"updated_at\":\"2026-01-01T00:00:00Z\"}",
        )
        .unwrap();

        assert_eq!(conversation_dir("legacy-only-probe"), legacy);
        assert!(read_conversation("legacy-only-probe").is_some());

        let _ = fs::remove_dir_all(&legacy);
    }

    fn prefs_defaults() -> Value {
        serde_json::to_value(crate::model::Prefs::default()).unwrap()
    }

    #[test]
    fn prefs_merge_restores_lists_and_user_choices() {
        // Regression: the new folder already contained a *default* desktop.json, so the
        // user's projects / pinned conversations / language stayed invisible forever.
        let defaults = prefs_defaults();
        let mut current = defaults.clone();
        let mut legacy = defaults.clone();
        legacy["workspacePaths"] = json!(["C:\\proj\\a", "C:\\proj\\b"]);
        legacy["pinned"] = json!(["conv-1"]);
        legacy["archived"] = json!(["conv-2"]);
        let default_lang = defaults["language"].clone();
        let other_lang = if default_lang == json!("en") {
            json!("fr")
        } else {
            json!("en")
        };
        legacy["language"] = other_lang.clone();

        assert!(merge_prefs_values(&mut current, &legacy, &defaults));

        assert_eq!(current["workspacePaths"].as_array().unwrap().len(), 2);
        assert_eq!(current["pinned"].as_array().unwrap().len(), 1);
        assert_eq!(current["archived"].as_array().unwrap().len(), 1);
        assert_eq!(current["language"], other_lang);
    }

    #[test]
    fn prefs_merge_never_overrides_an_explicit_choice() {
        let defaults = prefs_defaults();
        let mut current = defaults.clone();
        let default_lang = defaults["language"].clone();
        let explicit = if default_lang == json!("en") {
            json!("fr")
        } else {
            json!("en")
        };
        current["language"] = explicit.clone();
        let mut legacy = defaults.clone();
        legacy["language"] = default_lang.clone();

        merge_prefs_values(&mut current, &legacy, &defaults);

        assert_eq!(current["language"], explicit);
    }

    #[test]
    fn prefs_merge_unions_lists_without_duplicates() {
        let defaults = prefs_defaults();
        let mut current = defaults.clone();
        current["workspacePaths"] = json!(["C:\\proj\\a"]);
        let mut legacy = defaults.clone();
        legacy["workspacePaths"] = json!(["C:\\proj\\a", "C:\\proj\\b"]);

        assert!(merge_prefs_values(&mut current, &legacy, &defaults));

        let paths = current["workspacePaths"].as_array().unwrap();
        assert_eq!(paths.len(), 2, "duplicates must not be added");
        assert!(paths.contains(&json!("C:\\proj\\b")));
    }

    #[test]
    fn question_options_and_director_conflict_resolution_lifecycle() {
        // 1. normalize_question_options enforces 2..=5 AI options (so 3..=6 propositions total with the user prompt)
        let too_few = normalize_question_options(vec!["Only one".to_string()]);
        assert_eq!(too_few.len(), 2);

        let too_many = normalize_question_options(vec![
            "Opt 1".to_string(),
            "Opt 2".to_string(),
            "Opt 3".to_string(),
            "Opt 4".to_string(),
            "Opt 5".to_string(),
            "Opt 6".to_string(),
            "Opt 7".to_string(),
        ]);
        assert_eq!(too_many.len(), 5);

        // 2. Director conflict resolution when user answers a pending question
        let conv = create_conversation("Test Question", None).unwrap();
        let conv_id = conv.id;
        let mut director = DirectorState {
            forbidden_paths: vec!["main.py".to_string()],
            prohibitions: vec!["Ne touche pas à main.py".to_string()],
            active_conflict: Some("Contradiction sur main.py".to_string()),
            conflict_options: vec![
                "Autoriser la modification de main.py".to_string(),
                "Garder l'interdiction sur main.py".to_string(),
            ],
            ..Default::default()
        };
        save_director_state(&conv_id, &director);

        let q = set_pending_question(
            &conv_id,
            UserQuestion {
                id: "q-1".to_string(),
                question: "Voulez-vous lever l'interdiction sur main.py ?".to_string(),
                context: "Contradiction détectée par le Directeur IA".to_string(),
                options: director.conflict_options.clone(),
                custom_placeholder: String::new(),
                answer: None,
            },
        )
        .unwrap();
        assert_eq!(q.options.len(), 2);
        assert!(read_pending_question(&conv_id).is_some());

        let answered = answer_pending_question(
            &conv_id,
            "Oui, appliquer la nouvelle demande et modifier main.py",
        )
        .unwrap()
        .unwrap();
        assert!(read_pending_question(&conv_id).is_none());
        assert_eq!(
            answered.answer.as_deref(),
            Some("Oui, appliquer la nouvelle demande et modifier main.py")
        );

        director = load_director_state(&conv_id);
        assert!(
            director.active_conflict.is_none(),
            "active_conflict must be cleared after user answers"
        );
        assert!(
            director.forbidden_paths.is_empty(),
            "forbidden_paths for main.py must be lifted when user chooses the new instruction"
        );
        assert!(!director.resolved_conflicts.is_empty());

        let _ = fs::remove_dir_all(conversation_dir(&conv_id));
    }

    #[test]
    fn moving_conversation_updates_permissions_and_subagents() {
        let conv = create_conversation("Move Drag Drop Test", None).unwrap();
        let conv_id = conv.id;
        let sub = create_subagent_conversation(&conv_id, "Agent-01", "Tester", None, "deepseek-chat").unwrap();
        let sub_id = sub.id;

        let target_ws = std::env::temp_dir()
            .join(format!("mashflow-move-ws-{}", uuid::Uuid::new_v4().simple()));
        let sub_dir = target_ws.join("src");
        let _ = fs::create_dir_all(&sub_dir);
        let target_ws_str = normalize_workspace_path(&target_ws.to_string_lossy());
        let sub_dir_str = normalize_workspace_path(&sub_dir.to_string_lossy());

        push_folder_request(
            &conv_id,
            FolderRequest {
                path: sub_dir_str.clone(),
                reason: "Besoin de lire src".to_string(),
            },
        )
        .unwrap();
        assert_eq!(read_folder_requests(&conv_id).len(), 1);

        set_conversation_workspace(&conv_id, Some(&target_ws_str)).unwrap();

        let updated = read_conversation(&conv_id).unwrap();
        assert_eq!(
            updated.normalized_workspace().as_deref(),
            Some(target_ws_str.as_str())
        );
        let extra = read_extra_folders(&conv_id);
        assert!(extra.iter().any(|p| p.eq_ignore_ascii_case(&target_ws_str)));
        assert!(read_folder_requests(&conv_id).is_empty());

        let updated_sub = read_conversation(&sub_id).unwrap();
        assert_eq!(
            updated_sub.normalized_workspace().as_deref(),
            Some(target_ws_str.as_str())
        );

        let _ = fs::remove_dir_all(&target_ws);
        let _ = fs::remove_dir_all(conversation_dir(&conv_id));
        let _ = fs::remove_dir_all(conversation_dir(&sub_id));
    }
}
