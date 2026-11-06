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
        label: "Ollama / Local",
        base_url: "http://127.0.0.1:11434/v1",
        default_model: "qwen2.5-coder:14b",
        env_key: "OLLAMA_API_KEY",
    },
];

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

/// Official web sign-in / key creation link for each provider icon card.
/// Returns `(auth_url, label_fr)`.
pub fn provider_auth_url(id: &str) -> (&'static str, &'static str) {
    match id {
        "gemini" => (
            "https://aistudio.google.com/apikey",
            "Se connecter via Compte Google (AI Studio)",
        ),
        "claude" => (
            "https://console.anthropic.com/settings/keys",
            "Se connecter via Anthropic / Claude Code",
        ),
        "chatgpt" => (
            "https://platform.openai.com/api-keys",
            "Se connecter via Compte OpenAI (ChatGPT)",
        ),
        "deepseek" => (
            "https://platform.deepseek.com/api_keys",
            "Se connecter via Compte DeepSeek",
        ),
        "kimi" => (
            "https://platform.moonshot.ai/console/api-keys",
            "Se connecter via Moonshot AI (Kimi Global / CN)",
        ),
        "mimo" => (
            "https://api.xiaomimimo.com",
            "Se connecter via Xiaomi MiMo",
        ),
        "openrouter" => (
            "https://openrouter.ai/keys",
            "Se connecter via OpenRouter (Google / GitHub)",
        ),
        "opencode" => ("https://opencode.ai", "Se connecter via OpenCode"),
        "ollama" => ("https://ollama.com/download", "Installer Ollama Local"),
        _ => ("https://openrouter.ai/keys", "Portail Fournisseur"),
    }
}

/// Detects an API key or CLI session token from environment variables or local CLI configs
/// (`~/.claude/`, `~/.codex/`, `~/.gemini/`). Returns `(key, source_description)`.
pub fn try_detect_cli_or_env_token(id: &str) -> Option<(String, String)> {
    let info = provider(id);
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
            for rel in [".gemini/settings.json", ".config/gemini/config.json"] {
                let p = home.join(rel);
                if let Ok(text) = fs::read_to_string(&p) {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        for ptr in ["/apiKey", "/api_key", "/geminiApiKey"] {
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
                        for ptr in ["/OPENAI_API_KEY", "/api_key", "/apiKey", "/tokens/access_token"] {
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
            "anthropic/claude-opus-5-5",
            "anthropic/claude-sonnet-5-5",
            "google/gemini-2.5-pro",
            "google/gemini-2.5-flash",
            "openai/gpt-5",
            "openai/gpt-4.1",
            "qwen/qwen3-coder",
        ],
        "claude" => &[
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
            "gemini-2.5-pro",
            "gemini-2.5-flash",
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
            "qwen2.5-coder:14b",
            "qwen2.5-coder:7b",
            "deepseek-r1:14b",
            "llama3.3:latest",
            "codellama:latest",
        ],
        _ => &["deepseek-v4.1"],
    }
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
                return config;
            }
        }
        let mut config = import_from_conversations().unwrap_or_default();
        config.ensure_defaults();
        config.save();
        config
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
                }
            });
            if entry.model.trim().is_empty() {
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
            if fs::write(&path, text).is_ok() {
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
            })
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
        let info = provider(id);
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
        None
    }

    pub fn has_configured_key(&self, id: &str) -> bool {
        let info = provider(id);
        if info.id == "ollama" {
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
        let info = provider(id);
        self.providers
            .get(info.id)
            .map(|entry| entry.base_url.trim().to_string())
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| info.base_url.to_string())
    }
}

/// Context window for a model name, with a provider fallback.
pub fn context_limit(model: &str, provider: &str) -> u64 {
    let name = model.to_ascii_lowercase();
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
        ("qwen3-coder", 262_144),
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
    match provider {
        "gemini" => 1_048_576,
        "claude" => 200_000,
        "chatgpt" => 1_047_576,
        "openrouter" => 200_000,
        "opencode" => 262_144,
        "ollama" => 128_000,
        _ => 128_000,
    }
}

/// Canonical, comparable form of a model id as returned by providers.
///
/// Providers echo back many shapes for the *same* model: `openai/gpt-4.1`,
/// `gpt-4.1-2025-04-14`, `anthropic/claude-sonnet-4-6:beta`, `GPT-4.1`. Matching the raw
/// string is what made the price list wrong after selecting a model, so every id is
/// normalized (lowercase, vendor prefix and date/qualifier suffixes removed) before pricing.
pub fn normalize_model_id(model: &str) -> String {
    let mut name = model.trim().to_ascii_lowercase();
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
    if provider == "ollama"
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
        (&["gemini-2.5-pro", "gemini-1.5-pro", "gemini-pro"], (1.25, 0.31, 5.00)),
        (&["gemini"], (0.50, 0.12, 1.50)),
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
    [
        ("openrouter", "openrouter"),
        ("deepseek", "deepseek"),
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
    if fs::write(&path, &generated).is_ok() {
        restrict_permissions(&path);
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
    encrypt_with(secret.trim(), value).unwrap_or_else(|| value.to_string())
}

/// Plain values pass through; encrypted ones are opened with `secret-key.txt`.
pub fn reveal_secret(value: &str) -> Option<String> {
    if !value.starts_with(FERNET_PREFIX) {
        return Some(value.to_string());
    }
    let secret = fs::read_to_string(store::data_dir().join("secret-key.txt")).ok()?;
    let res = [secret.trim(), secret.as_str()]
        .into_iter()
        .find_map(|candidate| decrypt_with(candidate, value));
    res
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
}
