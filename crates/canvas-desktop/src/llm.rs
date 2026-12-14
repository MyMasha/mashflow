//! OpenAI-compatible chat-completions client (blocking, used from engine threads).

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub tokens_per_sec: f32,
}

fn parse_usage(value: &Value) -> Option<Usage> {
    let usage = value.get("usage")?;
    if usage.is_null() {
        return None;
    }
    let prompt_tokens = usage.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0);
    let completion_tokens = usage
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if prompt_tokens == 0 && completion_tokens == 0 {
        return None;
    }
    let cached_tokens = usage
        .pointer("/prompt_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .or_else(|| usage.get("prompt_cache_hit_tokens").and_then(Value::as_u64))
        .unwrap_or(0);
    let total_tokens = usage
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(prompt_tokens + completion_tokens);
    Some(Usage {
        prompt_tokens,
        cached_tokens,
        completion_tokens,
        total_tokens,
        tokens_per_sec: 0.0,
    })
}

#[derive(Clone, Debug, Default)]
pub struct Completion {
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<Usage>,
    /// Model id the provider *actually* served (it may differ from the requested alias,
    /// e.g. `gpt-4.1-2025-04-14` for `gpt-4.1`). Used for accurate pricing.
    pub model: Option<String>,
}

/// Extracts the served model id from a completion payload or stream chunk.
fn response_model(value: &Value) -> Option<String> {
    value
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn error_text(status: reqwest::StatusCode, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body).ok().and_then(|value| {
        let error = value
            .get("error")
            .or_else(|| value.get(0).and_then(|v| v.get("error")))?;
        error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
            .map(str::to_string)
    });
    match detail {
        Some(detail) => format!("{status}: {detail}"),
        None => format!("{status}: {}", body.chars().take(400).collect::<String>()),
    }
}

pub fn normalize_reasoning_effort(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" | "router" | "routeur" | "smart" | "dynamic" => "auto",
        "none" | "off" | "0" | "disabled" | "speed" | "fast" | "rapide" => "none",
        "low" | "minimal" | "light" => "low",
        "medium" | "med" | "balanced" | "normal" => "medium",
        "high" | "deep" => "high",
        "max" | "maximum" | "xhigh" | "best" => "max",
        _ => "auto",
    }
}

#[derive(Default, PartialEq, Eq)]
enum ThinkMode {
    #[default]
    Undecided,
    InThink,
    InText,
}

#[derive(Default)]
struct ThinkStreamState {
    mode: ThinkMode,
    buf: String,
}

impl ThinkStreamState {
    fn push_content(
        &mut self,
        chunk: &str,
        want_reasoning: bool,
        text: &mut String,
        reasoning: &mut String,
        on_text: &mut dyn FnMut(&str),
        on_reasoning: &mut dyn FnMut(&str),
    ) {
        if chunk.is_empty() {
            return;
        }
        match self.mode {
            ThinkMode::Undecided => {
                self.buf.push_str(chunk);
                let trimmed = self.buf.trim_start();
                if trimmed.is_empty() {
                    return;
                }
                if let Some(after) = trimmed.strip_prefix("<think>") {
                    let after_clean = after.trim_start_matches(['\r', '\n']).to_string();
                    self.buf.clear();
                    self.mode = ThinkMode::InThink;
                    if !after_clean.is_empty() {
                        self.push_content(
                            &after_clean,
                            want_reasoning,
                            text,
                            reasoning,
                            on_text,
                            on_reasoning,
                        );
                    }
                } else if "<think>".starts_with(trimmed) {
                    // Wait for more characters to decide if `<think>` opens
                } else {
                    let out = std::mem::take(&mut self.buf);
                    self.mode = ThinkMode::InText;
                    text.push_str(&out);
                    on_text(&out);
                }
            }
            ThinkMode::InThink => {
                self.buf.push_str(chunk);
                if let Some(close_idx) = self.buf.find("</think>") {
                    let thought_part = self.buf[..close_idx].to_string();
                    let after_part = self.buf[close_idx + 8..]
                        .trim_start_matches(['\r', '\n'])
                        .to_string();
                    self.buf.clear();
                    self.mode = ThinkMode::InText;
                    if !thought_part.is_empty() && want_reasoning {
                        reasoning.push_str(&thought_part);
                        on_reasoning(&thought_part);
                    }
                    if !after_part.is_empty() {
                        text.push_str(&after_part);
                        on_text(&after_part);
                    }
                } else if self.buf.len() > 12 {
                    let target = self.buf.len() - 8;
                    let mut safe_end = 0;
                    for (idx, _) in self.buf.char_indices() {
                        if idx <= target {
                            safe_end = idx;
                        } else {
                            break;
                        }
                    }
                    if safe_end > 0 {
                        let flushed: String = self.buf.drain(..safe_end).collect();
                        if want_reasoning {
                            reasoning.push_str(&flushed);
                            on_reasoning(&flushed);
                        }
                    }
                }
            }
            ThinkMode::InText => {
                text.push_str(chunk);
                on_text(chunk);
            }
        }
    }

    fn finish(
        &mut self,
        want_reasoning: bool,
        text: &mut String,
        reasoning: &mut String,
        on_text: &mut dyn FnMut(&str),
        on_reasoning: &mut dyn FnMut(&str),
    ) {
        if self.buf.is_empty() {
            return;
        }
        let rem = std::mem::take(&mut self.buf);
        match self.mode {
            ThinkMode::InThink => {
                if want_reasoning {
                    reasoning.push_str(&rem);
                    on_reasoning(&rem);
                }
            }
            ThinkMode::Undecided | ThinkMode::InText => {
                text.push_str(&rem);
                on_text(&rem);
            }
        }
    }
}

fn prepare_messages_for_wire(messages: &[Value], use_deepseek_reasoner: bool) -> Vec<Value> {
    let last_user_idx = messages
        .iter()
        .rposition(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        .unwrap_or(0);
    let mut out: Vec<Value> = Vec::with_capacity(messages.len());
    for (idx, msg) in messages.iter().enumerate() {
        let mut m = msg.clone();
        let role = m.get("role").and_then(Value::as_str).unwrap_or("").to_string();
        if use_deepseek_reasoner {
            if role == "assistant" {
                let rc = if idx > last_user_idx {
                    let raw = m
                        .get("reasoning_content")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if raw.chars().count() > 2_000 {
                        raw.chars().take(2_000).collect::<String>()
                    } else {
                        raw.to_string()
                    }
                } else {
                    String::new()
                };
                m["reasoning_content"] = json!(rc);
                if m.get("content").is_none() || m["content"].is_null() {
                    m["content"] = json!("");
                }
            }
            if role == "user" {
                if let Some(prev) = out.last_mut() {
                    if prev.get("role").and_then(Value::as_str) == Some("user") {
                        if let (Some(p_str), Some(c_str)) = (
                            prev.get("content").and_then(Value::as_str).map(str::to_string),
                            m.get("content").and_then(Value::as_str),
                        ) {
                            prev["content"] = json!(format!("{p_str}\n\n{c_str}"));
                            continue;
                        }
                    }
                }
            }
        } else if role == "assistant" {
            if let Some(obj) = m.as_object_mut() {
                obj.remove("reasoning_content");
            }
        }
        out.push(m);
    }
    out
}

#[allow(dead_code)]
fn apply_delta(
    delta: &Value,
    text: &mut String,
    reasoning: &mut String,
    calls: &mut Vec<(String, String, String)>,
    on_text: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) {
    let mut think_state = ThinkStreamState {
        mode: ThinkMode::InText,
        buf: String::new(),
    };
    apply_delta_with_think(
        delta,
        true,
        &mut think_state,
        text,
        reasoning,
        calls,
        on_text,
        on_reasoning,
    );
}

fn apply_delta_with_think(
    delta: &Value,
    want_reasoning: bool,
    think_state: &mut ThinkStreamState,
    text: &mut String,
    reasoning: &mut String,
    calls: &mut Vec<(String, String, String)>,
    on_text: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) {
    if let Some(reasoning_chunk) = delta
        .get("reasoning_content")
        .or_else(|| delta.get("reasoning"))
        .or_else(|| delta.get("thinking"))
        .and_then(Value::as_str)
    {
        if !reasoning_chunk.is_empty() && want_reasoning {
            reasoning.push_str(reasoning_chunk);
            on_reasoning(reasoning_chunk);
        }
    }
    if let Some(chunk) = delta.get("content").and_then(Value::as_str) {
        if !chunk.is_empty() {
            think_state.push_content(
                chunk,
                want_reasoning,
                text,
                reasoning,
                on_text,
                on_reasoning,
            );
        }
    }
    if let Some(items) = delta.get("tool_calls").and_then(Value::as_array) {
        for item in items {
            let index = item.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            while calls.len() <= index {
                calls.push((String::new(), String::new(), String::new()));
            }
            let slot = &mut calls[index];
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                if !id.is_empty() {
                    slot.0 = id.to_string();
                }
            }
            if let Some(function) = item.get("function") {
                if let Some(name) = function.get("name").and_then(Value::as_str) {
                    if !name.is_empty() {
                        slot.1 = name.to_string();
                    }
                }
                if let Some(arguments) = function.get("arguments").and_then(Value::as_str) {
                    slot.2.push_str(arguments);
                }
            }
        }
    }
}

/// Streams a chat completion against an explicit `base_url`, invoking `on_text` for every content chunk.
pub fn complete_streaming_with_url(
    base_url: &str,
    api_key: &str,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    cancel: &AtomicBool,
    on_text: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) -> Result<Completion, String> {
    let effort = crate::model::Prefs::load().reasoning_effort;
    complete_streaming_with_effort(
        base_url,
        api_key,
        model,
        messages,
        tools,
        &effort,
        cancel,
        on_text,
        on_reasoning,
    )
}

/// Returns `true` when `base_url` has no path component after the host/port
/// (for example `http://127.0.0.1:8420`, without `/v1`).
fn has_no_url_path(base_url: &str) -> bool {
    let trimmed = base_url.trim().trim_end_matches('/');
    let after_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    !after_scheme.contains('/')
}

/// Normalizes a model identifier so it matches the wire format expected by `base_url`
/// (whether the model ID came from OpenRouter `vendor/model`, `models.dev`, LiteLLM, or the native `/v1/models` endpoint).
pub fn normalize_wire_model_for_endpoint(base_url: &str, model: &str, effort: &str) -> String {
    let base_lower = base_url.to_ascii_lowercase();
    let is_openrouter = base_lower.contains("openrouter.ai");
    let is_deepseek = base_lower.contains("api.deepseek.com");
    let is_anthropic = base_lower.contains("api.anthropic.com");
    let trimmed = model.trim();

    // Local/LAN servers (MashStarAI, Ollama, llama.cpp, LM Studio, vLLM, etc.) may serve arbitrary
    // model identifiers including `:tags` or `org/model` — send them verbatim without cloud rewriting.
    if crate::providers::is_local_base_url(base_url) {
        return trimmed.to_string();
    }

    if is_openrouter {
        if trimmed.contains('/') {
            return trimmed.to_string();
        }
        let lower = trimmed.to_ascii_lowercase();
        let vendor = if lower.starts_with("claude-") {
            Some("anthropic")
        } else if lower.starts_with("gpt-")
            || lower.starts_with("chatgpt-")
            || lower.starts_with("o1")
            || lower.starts_with("o3")
            || lower.starts_with("o4")
            || lower.starts_with("codex")
        {
            Some("openai")
        } else if lower.starts_with("gemini-") {
            Some("google")
        } else if lower.starts_with("deepseek-") {
            Some("deepseek")
        } else if lower.starts_with("kimi-") || lower.starts_with("moonshot-") {
            Some("moonshotai")
        } else if lower.starts_with("mimo-") {
            Some("xiaomi")
        } else {
            None
        };
        return match vendor {
            Some(v) => format!("{v}/{trimmed}"),
            None => trimmed.to_string(),
        };
    }

    // For direct provider endpoints, strip any `<vendor>/` prefix and `:variant` tag from OpenRouter
    let mut clean = trimmed;
    for prefix in [
        "openrouter/",
        "anthropic/",
        "openai/",
        "google/",
        "gemini/",
        "deepseek/",
        "moonshotai/",
        "moonshot/",
        "xiaomi/",
    ] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            clean = rest;
        }
    }
    if !base_lower.contains("11434") {
        if let Some((base_id, _tag)) = clean.split_once(':') {
            clean = base_id;
        }
    }
    let lower = clean.to_ascii_lowercase();

    if is_deepseek {
        if matches!(
            lower.as_str(),
            "deepseek-r1" | "deepseek-reasoner" | "deepseek-r1-0528"
        ) || (matches!(
            lower.as_str(),
            "deepseek-v4.1" | "deepseek-v4" | "deepseek-flash" | "deepseek-chat" | "deepseek-v3"
        ) && effort == "max")
        {
            return "deepseek-reasoner".to_string();
        }
        if matches!(
            lower.as_str(),
            "deepseek-v4.1"
                | "deepseek-v4"
                | "deepseek-flash"
                | "deepseek-chat"
                | "deepseek-v3"
                | "deepseek-v3-0324"
                | "deepseek-v3.2"
        ) {
            return "deepseek-chat".to_string();
        }
    }

    if is_anthropic {
        return match lower.as_str() {
            "claude-sonnet-4.5" => "claude-sonnet-4-5".to_string(),
            "claude-opus-4.5" => "claude-opus-4-5".to_string(),
            "claude-haiku-4.5" => "claude-haiku-4-5".to_string(),
            "claude-opus-4.1" => "claude-opus-4-1".to_string(),
            "claude-3.7-sonnet" => "claude-3-7-sonnet-latest".to_string(),
            "claude-3.5-sonnet" => "claude-3-5-sonnet-latest".to_string(),
            "claude-3.5-haiku" => "claude-3-5-haiku-latest".to_string(),
            _ => clean.to_string(),
        };
    }

    clean.to_string()
}

fn shared_streaming_client() -> Result<reqwest::blocking::Client, String> {
    static CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c.clone());
    }
    let built = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(600))
        .pool_max_idle_per_host(8)
        .pool_idle_timeout(Duration::from_secs(90))
        .tcp_keepalive(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let _ = CLIENT.set(built.clone());
    Ok(built)
}

/// Computes exponential backoff with deterministic pseudo-jitter and optional `Retry-After` header override (Improvement 42).
pub fn compute_retry_backoff_ms(attempt: u64, retry_after_secs: Option<u64>) -> u64 {
    if let Some(secs) = retry_after_secs {
        return (secs.clamp(1, 60)) * 1_000;
    }
    let base_ms = 1_200u64.saturating_mul(1u64 << attempt.min(4));
    let jitter_ms = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.subsec_nanos() as u64) % 600)
        .unwrap_or(250))
    .min(600);
    (base_ms + jitter_ms).min(20_000)
}

/// Streams a chat completion with an explicit reasoning effort (`"none" | "low" | "medium" | "high" | "max"`).
pub fn complete_streaming_with_effort(
    base_url: &str,
    api_key: &str,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    reasoning_effort: &str,
    cancel: &AtomicBool,
    on_text: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) -> Result<Completion, String> {
    use std::io::Read;

    let normalized_effort = normalize_reasoning_effort(reasoning_effort);
    let effort = if normalized_effort == "auto" {
        crate::engine::route_reasoning_effort_from_messages(messages)
    } else {
        normalized_effort
    };
    let want_reasoning = effort != "none";
    let client = shared_streaming_client()?;
    let base_lower = base_url.to_ascii_lowercase();
    let is_deepseek = base_lower.contains("api.deepseek.com");
    let is_openrouter = base_lower.contains("openrouter.ai");
    let is_anthropic = base_lower.contains("api.anthropic.com");
    let is_gemini = base_lower.contains("generativelanguage.googleapis.com");
    let is_openai = base_lower.contains("api.openai.com");
    let model_lower = model.trim().to_ascii_lowercase();
    let use_ephemeral_cache = (is_openrouter || is_anthropic)
        && (model_lower.starts_with("anthropic/") || model_lower.contains("claude"));

    let wire_model_owned = normalize_wire_model_for_endpoint(base_url, model, effort);
    let mut wire_model = wire_model_owned.as_str();
    let use_ds_reasoner = is_deepseek && wire_model.eq_ignore_ascii_case("deepseek-reasoner");
    let mut wire_messages = prepare_messages_for_wire(messages, use_ds_reasoner);
    let mut wire_tools = tools.to_vec();

    if is_gemini {
        let mut effective_key = api_key.trim().to_string();
        if effective_key.is_empty() {
            if let Some((detected_tok, _)) = crate::providers::try_detect_cli_or_env_token("gemini")
            {
                effective_key = detected_tok.trim().to_string();
            }
        }
        if effective_key.is_empty() {
            if let Ok((oauth_tok, _)) = crate::providers::start_browser_oauth_flow("gemini") {
                effective_key = oauth_tok.trim().to_string();
                let mut cfg = crate::providers::LlmConfig::load();
                cfg.entry_mut("gemini").api_key = effective_key.clone();
                cfg.save();
            }
        }
        if effective_key.starts_with("ya29.") {
            let (fresh_tok, project_id) =
                crate::providers::ensure_fresh_gemini_oauth_session(&effective_key);
            return complete_gemini_code_assist_streaming(
                &client,
                &fresh_tok,
                &project_id,
                wire_model,
                &wire_messages,
                &wire_tools,
                effort,
                cancel,
                on_text,
                on_reasoning,
            );
        }
    }
    if use_ephemeral_cache {
        if let Some(first) = wire_messages.first_mut() {
            if first.get("role").and_then(Value::as_str) == Some("system") {
                if let Some(s) = first.get("content").and_then(Value::as_str) {
                    first["content"] = json!([{
                        "type": "text",
                        "text": s,
                        "cache_control": {"type": "ephemeral"}
                    }]);
                }
            }
        }
        if let Some(last_tool) = wire_tools.last_mut() {
            if let Some(obj) = last_tool.as_object_mut() {
                obj.insert("cache_control".into(), json!({"type": "ephemeral"}));
            }
        }
    }
    let mut body = json!({
        "model": wire_model,
        "messages": wire_messages,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
    if is_deepseek {
        if wire_model.eq_ignore_ascii_case("deepseek-reasoner") {
            let max_tok = match effort {
                "low" | "none" => 8_192,
                "medium" => 12_288,
                "high" => 16_384,
                _ => 32_768,
            };
            body["max_tokens"] = json!(max_tok);
        } else {
            body["max_tokens"] = json!(8192);
        }
    } else if is_openrouter {
        if matches!(effort, "high" | "max") {
            body["reasoning"] = json!({"effort": "high"});
        }
    } else if is_gemini && (model_lower.contains("gemini-2.5") || model_lower.contains("gemini-3")) {
        if matches!(effort, "high" | "max") {
            body["reasoning_effort"] = json!("high");
        }
    } else if is_openai
        && (model_lower.starts_with("o1")
            || model_lower.starts_with("o3")
            || model_lower.starts_with("o4")
            || model_lower.contains("gpt-5"))
    {
        if want_reasoning {
            let oa_effort = match effort {
                "low" => "low",
                "medium" => "medium",
                _ => "high",
            };
            body["reasoning_effort"] = json!(oa_effort);
        } else if model_lower.contains("gpt-5") {
            body["reasoning_effort"] = json!("minimal");
        }
    }
    if !wire_tools.is_empty() {
        body["tools"] = Value::Array(wire_tools);
    }
    let clean_base = {
        let norm = crate::providers::normalize_custom_base_url(base_url);
        if norm.is_empty() {
            base_url.trim().trim_end_matches('/').to_string()
        } else {
            norm
        }
    };
    let is_local = crate::providers::is_local_base_url(&clean_base);
    let mut url = format!("{clean_base}/chat/completions");
    let mut tried_v1_fallback = false;
    let mut last_error = String::new();
    let mut downgraded_400 = false;
    let mut retry_after_hint: Option<u64> = None;
    for attempt in 0..4u64 {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        if attempt > 0 && !downgraded_400 {
            let delay_ms = compute_retry_backoff_ms(attempt, retry_after_hint.take());
            let deadline = Instant::now() + Duration::from_millis(delay_ms);
            while Instant::now() < deadline {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                let rem = deadline.saturating_duration_since(Instant::now());
                sleep(rem.min(Duration::from_millis(100)));
            }
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
        }
        downgraded_400 = false;
        let req_url = url.clone();
        let req_key = api_key.trim().to_string();
        let req_body = body.clone();
        let req_client = client.clone();
        let (chunk_tx, chunk_rx) =
            std::sync::mpsc::sync_channel::<Result<Vec<u8>, (bool, Option<u64>, String)>>(256);
        std::thread::spawn(move || {
            let mut req = req_client.post(&req_url);
            if !req_key.is_empty() {
                req = req.bearer_auth(&req_key);
                if req_url.to_ascii_lowercase().contains("api.anthropic.com") {
                    req = req.header("anthropic-version", "2023-06-01");
                    if req_key.starts_with("sk-ant-oat") {
                        req = req.header("anthropic-beta", "oauth-2025-04-20,prompt-caching-2024-07-31");
                    } else {
                        req = req.header("anthropic-beta", "prompt-caching-2024-07-31");
                        req = req.header("x-api-key", &req_key);
                    }
                }
            }
            let mut response = match req.json(&req_body).send() {
                Ok(resp) => resp,
                Err(error) => {
                    let _ = chunk_tx.send(Err((true, None, error.to_string())));
                    return;
                }
            };
            let status = response.status();
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            if status.as_u16() == 429 || status.as_u16() == 529 || status.is_server_error() {
                let _ = chunk_tx.send(Err((true, retry_after, format!("{status}"))));
                return;
            }
            if !status.is_success() {
                let text = response.text().unwrap_or_default();
                let _ = chunk_tx.send(Err((false, None, error_text(status, &text))));
                return;
            }
            let mut buf = [0u8; 4096];
            loop {
                match response.read(&mut buf) {
                    Ok(0) => {
                        let _ = chunk_tx.send(Ok(Vec::new()));
                        break;
                    }
                    Ok(n) => {
                        if chunk_tx.send(Ok(buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = chunk_tx.send(Err((false, None, e.to_string())));
                        break;
                    }
                }
            }
        });

        // Per-attempt state: a retry starts from a clean slate, so nothing accumulated by a
        // failed attempt can leak into the next one.
        let req_started = Instant::now();
        let mut last_activity_at = Instant::now();
        let mut first_token_at: Option<Instant> = None;
        let mut line_buf: Vec<u8> = Vec::new();
        let mut raw = Vec::new();
        let mut text = String::new();
        let mut reasoning = String::new();
        let mut think_state = ThinkStreamState::default();
        let mut calls: Vec<(String, String, String)> = Vec::new();
        let mut saw_stream = false;
        let mut saw_done = false;
        let mut usage: Option<Usage> = None;
        let mut served_model: Option<String> = None;
        let mut last_finish_reason = String::new();
        let mut retry_needed = false;

        let mut process_sse_line = |line: &str, saw_stream_flag: &mut bool| {
            let Some(data) = line.strip_prefix("data:") else {
                return;
            };
            let data = data.trim();
            if data == "[DONE]" {
                saw_done = true;
                return;
            }
            let Ok(value) = serde_json::from_str::<Value>(data) else {
                return;
            };
            if served_model.is_none() {
                served_model = response_model(&value);
            }
            if let Some(parsed) = parse_usage(&value) {
                usage = Some(parsed);
            }
            if let Some(fr) = value
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("finish_reason"))
                .and_then(Value::as_str)
            {
                if !fr.is_empty() {
                    last_finish_reason = fr.to_string();
                }
            }
            let Some(delta) = value
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("delta"))
            else {
                return;
            };
            if first_token_at.is_none() {
                first_token_at = Some(Instant::now());
            }
            *saw_stream_flag = true;
            apply_delta_with_think(
                delta,
                want_reasoning,
                &mut think_state,
                &mut text,
                &mut reasoning,
                &mut calls,
                on_text,
                on_reasoning,
            );
        };

        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let incoming = match chunk_rx.recv_timeout(Duration::from_millis(25)) {
                Ok(msg) => {
                    last_activity_at = Instant::now();
                    msg
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if last_activity_at.elapsed() >= Duration::from_secs(60) {
                        last_error = "LLM stream stalled (60s inactivity watchdog)".to_string();
                        if !saw_stream && attempt + 1 < 4 {
                            retry_needed = true;
                            break;
                        }
                        return Err(last_error);
                    }
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let bytes = match incoming {
                Ok(bytes) if bytes.is_empty() => break,
                Ok(bytes) => bytes,
                Err((true, ra, retry_err)) => {
                    retry_after_hint = ra;
                    last_error = retry_err;
                    retry_needed = true;
                    break;
                }
                Err((false, _ra, fatal_err)) => {
                    if !tried_v1_fallback
                        && is_local
                        && has_no_url_path(&clean_base)
                        && fatal_err.starts_with("404 ")
                    {
                        url = format!("{clean_base}/v1/chat/completions");
                        tried_v1_fallback = true;
                        last_error = fatal_err;
                        retry_needed = true;
                        downgraded_400 = true;
                        break;
                    }
                    if attempt == 0 {
                        if is_deepseek && wire_model.eq_ignore_ascii_case("deepseek-reasoner") {
                            wire_model = "deepseek-chat";
                            body["model"] = json!("deepseek-chat");
                            body["max_tokens"] = json!(8192);
                            body["messages"] =
                                Value::Array(prepare_messages_for_wire(messages, false));
                            last_error = fatal_err;
                            retry_needed = true;
                            downgraded_400 = true;
                            break;
                        } else if body.get("reasoning_effort").is_some()
                            || body.get("reasoning").is_some()
                        {
                            if let Some(obj) = body.as_object_mut() {
                                obj.remove("reasoning_effort");
                                obj.remove("reasoning");
                            }
                            last_error = fatal_err;
                            retry_needed = true;
                            downgraded_400 = true;
                            break;
                        } else if is_local && body.get("stream_options").is_some() {
                            if let Some(obj) = body.as_object_mut() {
                                obj.remove("stream_options");
                            }
                            last_error = fatal_err;
                            retry_needed = true;
                            downgraded_400 = true;
                            break;
                        }
                    }
                    return Err(fatal_err);
                }
            };
            if raw.len() < 8 * 1024 * 1024 {
                raw.extend_from_slice(&bytes);
            }
            line_buf.extend_from_slice(&bytes);
            // Cap single SSE line buffer at 4 MiB to prevent OOM on malformed streams without '\n' (Bug 1.3)
            if line_buf.len() > 4 * 1024 * 1024 && !line_buf.contains(&b'\n') {
                return Err("SSE stream exceeded maximum line length (4 MiB without newline)".into());
            }
            while let Some(position) = line_buf.iter().position(|&b| b == b'\n') {
                let line = String::from_utf8_lossy(&line_buf[..position])
                    .trim_end()
                    .to_string();
                line_buf.drain(..=position);
                process_sse_line(&line, &mut saw_stream);
            }
        }
        // Flush any trailing SSE line without a final newline at EOF.
        if !retry_needed && !line_buf.is_empty() {
            let remainder = String::from_utf8_lossy(&line_buf).trim_end().to_string();
            line_buf.clear();
            if !remainder.is_empty() {
                process_sse_line(&remainder, &mut saw_stream);
            }
        }
        drop(process_sse_line);
        if retry_needed {
            // Transient provider error (429/5xx) or parameter fallback: rebuild state cleanly.
            continue;
        }
        if !saw_stream {
            // Provider ignored streaming; parse the full body as one response.
            let value: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
            let mut comp = parse_completion(&value)?;
            if !want_reasoning {
                comp.reasoning.clear();
            }
            return Ok(comp);
        }
        think_state.finish(
            want_reasoning,
            &mut text,
            &mut reasoning,
            on_text,
            on_reasoning,
        );
        // Also extract any remaining inline `<think>...</think>` blocks if they occurred mid-text
        if text.contains("<think>") {
            let (inline_r, cleaned_t) = crate::model::extract_inline_think(&text);
            if !inline_r.is_empty() && want_reasoning {
                if !reasoning.is_empty() && !reasoning.ends_with('\n') {
                    reasoning.push_str("\n\n");
                }
                reasoning.push_str(&inline_r);
                on_reasoning(&inline_r);
            }
            text = cleaned_t;
        }
        if !want_reasoning {
            reasoning.clear();
        }
        for (_id, name, arguments) in &mut calls {
            if name.is_empty() || arguments.trim().is_empty() {
                continue;
            }
            if serde_json::from_str::<Value>(arguments).is_err() {
                if last_finish_reason == "length" || arguments.len() >= 16_000 {
                    continue_truncated_tool_arguments(
                        &client,
                        base_url,
                        api_key,
                        wire_model,
                        messages,
                        name,
                        arguments,
                        cancel,
                    );
                }
                if serde_json::from_str::<Value>(arguments).is_err() {
                    return Err(format!(
                        "Stream truncated: tool '{}' arguments JSON is incomplete or invalid (finish_reason={})",
                        name,
                        if last_finish_reason.is_empty() {
                            "none"
                        } else {
                            last_finish_reason.as_str()
                        }
                    ));
                }
            }
        }
        // Reject prematurely truncated streams that reached EOF with neither finish_reason nor [DONE]
        if last_finish_reason.is_empty()
            && !saw_done
            && (!text.trim().is_empty() || !reasoning.trim().is_empty() || !calls.is_empty())
        {
            return Err(
                "Stream truncated unexpectedly: EOF reached without finish_reason or [DONE]".into(),
            );
        }
        let tool_calls: Vec<ToolCall> = calls
            .into_iter()
            .filter(|(_, name, _)| !name.is_empty())
            .map(|(id, name, arguments)| ToolCall {
                id,
                name,
                arguments,
            })
            .collect();
        if text.trim().is_empty() && tool_calls.is_empty() && !reasoning.trim().is_empty() {
            text = reasoning.clone();
        }
        let gen_secs = first_token_at
            .map(|t| t.elapsed().as_secs_f32())
            .unwrap_or_else(|| req_started.elapsed().as_secs_f32())
            .max(0.08);
        let est_out_tokens = {
            let tool_chars: usize = tool_calls
                .iter()
                .map(|tc| tc.name.chars().count() + tc.arguments.chars().count())
                .sum();
            // Count characters, not bytes: accented/UTF-8 text used to inflate the token
            // estimate (and therefore the displayed tk/s) by up to 50%.
            let out_chars = text.chars().count() + reasoning.chars().count() + tool_chars;
            (out_chars / 4).max(1) as u64
        };
        if let Some(ref mut u) = usage {
            let out_tk = if u.completion_tokens > 0 {
                u.completion_tokens
            } else {
                est_out_tokens
            };
            u.tokens_per_sec = (out_tk as f32) / gen_secs;
        } else {
            usage = Some(Usage {
                prompt_tokens: 0,
                cached_tokens: 0,
                completion_tokens: est_out_tokens,
                total_tokens: est_out_tokens,
                tokens_per_sec: (est_out_tokens as f32) / gen_secs,
            });
        }
        let final_model = match served_model.as_deref() {
            Some("deepseek-chat" | "deepseek-v3" | "deepseek-reasoner" | "deepseek-r1")
                if matches!(
                    model_lower.as_str(),
                    "deepseek-v4.1" | "deepseek-v4" | "deepseek-flash" | "deepseek-chat"
                ) =>
            {
                Some(model.trim().to_string())
            }
            _ => served_model,
        };
        return Ok(Completion {
            text,
            reasoning,
            tool_calls,
            usage,
            model: final_model,
        });
    }
    Err(last_error)
}

fn sanitize_gemini_schema(schema: &Value) -> Value {
    match schema {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if matches!(
                    k.as_str(),
                    "additionalProperties"
                        | "patternProperties"
                        | "$schema"
                        | "$id"
                        | "$ref"
                        | "$defs"
                        | "definitions"
                        | "examples"
                        | "default"
                        | "minLength"
                        | "maxLength"
                        | "minimum"
                        | "maximum"
                        | "exclusiveMinimum"
                        | "exclusiveMaximum"
                        | "multipleOf"
                        | "pattern"
                        | "format"
                        | "minItems"
                        | "maxItems"
                        | "uniqueItems"
                        | "minProperties"
                        | "maxProperties"
                        | "anyOf"
                        | "oneOf"
                        | "allOf"
                        | "not"
                        | "title"
                ) {
                    continue;
                }
                if k == "type" {
                    if let Some(arr) = v.as_array() {
                        let first_non_null = arr
                            .iter()
                            .filter_map(Value::as_str)
                            .find(|s| *s != "null")
                            .unwrap_or("string");
                        out.insert(k.clone(), json!(first_non_null));
                        continue;
                    }
                }
                out.insert(k.clone(), sanitize_gemini_schema(v));
            }
            if !out.contains_key("type") && out.contains_key("properties") {
                out.insert("type".to_string(), json!("object"));
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(sanitize_gemini_schema).collect()),
        other => other.clone(),
    }
}

fn normalize_gemini_code_assist_model(model: &str) -> String {
    let trimmed = model.trim();
    let stripped = trimmed
        .strip_prefix("models/")
        .or_else(|| trimmed.strip_prefix("google/"))
        .or_else(|| trimmed.strip_prefix("gemini/"))
        .unwrap_or(trimmed)
        .trim();
    let lower = stripped.to_ascii_lowercase();
    if lower.is_empty()
        || lower.contains("argon")
        || lower.contains("learnlm")
        || !lower.starts_with("gemini-")
    {
        return "gemini-2.5-pro".to_string();
    }
    stripped.to_string()
}

#[allow(clippy::too_many_arguments)]
fn complete_gemini_code_assist_streaming(
    client: &reqwest::blocking::Client,
    access_token: &str,
    project_id: &str,
    model: &str,
    wire_messages: &[Value],
    wire_tools: &[Value],
    effort: &str,
    cancel: &AtomicBool,
    on_text: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) -> Result<Completion, String> {
    use std::io::Read;

    let primary_model = normalize_gemini_code_assist_model(model);
    let mut candidate_models = vec![primary_model.clone()];
    for fb in ["gemini-2.5-flash", "gemini-2.5-pro", "gemini-2.0-flash"] {
        if !candidate_models
            .iter()
            .any(|m| m.eq_ignore_ascii_case(fb))
        {
            candidate_models.push(fb.to_string());
        }
    }

    let mut system_parts: Vec<Value> = Vec::new();
    let mut contents: Vec<Value> = Vec::new();
    let mut tc_id_to_name: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    let push_or_merge_turn = |contents: &mut Vec<Value>, role: &str, mut parts: Vec<Value>| {
        if parts.is_empty() {
            parts.push(json!({"text": " "}));
        }
        if let Some(last) = contents.last_mut() {
            if last.get("role").and_then(Value::as_str) == Some(role) {
                if let Some(existing_parts) = last.get_mut("parts").and_then(Value::as_array_mut) {
                    existing_parts.extend(parts);
                    return;
                }
            }
        }
        contents.push(json!({
            "role": role,
            "parts": parts,
        }));
    };

    for msg in wire_messages {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
        if role == "system" {
            if let Some(s) = msg.get("content").and_then(Value::as_str) {
                if !s.trim().is_empty() {
                    system_parts.push(json!({"text": s}));
                }
            }
            continue;
        }
        if role == "tool" {
            let tc_id = msg
                .get("tool_call_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let name = msg
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
                .or_else(|| tc_id_to_name.get(tc_id).cloned())
                .unwrap_or_else(|| {
                    if !tc_id.is_empty() {
                        tc_id.to_string()
                    } else {
                        "tool".to_string()
                    }
                });
            let content_str = msg.get("content").and_then(Value::as_str).unwrap_or("");
            push_or_merge_turn(
                &mut contents,
                "user",
                vec![json!({
                    "functionResponse": {
                        "name": name,
                        "response": { "result": content_str }
                    }
                })],
            );
            continue;
        }
        let gemini_role = if role == "assistant" { "model" } else { "user" };
        let mut parts: Vec<Value> = Vec::new();
        if let Some(s) = msg.get("content").and_then(Value::as_str) {
            if !s.is_empty() {
                parts.push(json!({"text": s}));
            }
        } else if let Some(arr) = msg.get("content").and_then(Value::as_array) {
            for item in arr {
                if let Some(t) = item.get("text").and_then(Value::as_str) {
                    if !t.is_empty() {
                        parts.push(json!({"text": t}));
                    }
                }
            }
        }
        if let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array) {
            for tc in tcs {
                let tc_id = tc.get("id").and_then(Value::as_str).unwrap_or("");
                if let Some(func) = tc.get("function") {
                    let fname = func.get("name").and_then(Value::as_str).unwrap_or("");
                    let fargs_str = func
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("{}");
                    let fargs: Value =
                        serde_json::from_str(fargs_str).unwrap_or_else(|_| json!({}));
                    if !fname.is_empty() {
                        if !tc_id.is_empty() {
                            tc_id_to_name.insert(tc_id.to_string(), fname.to_string());
                        }
                        parts.push(json!({
                            "functionCall": {
                                "name": fname,
                                "args": fargs,
                            }
                        }));
                    }
                }
            }
        }
        push_or_merge_turn(&mut contents, gemini_role, parts);
    }

    if contents.is_empty() {
        contents.push(json!({
            "role": "user",
            "parts": [{"text": "Hello"}]
        }));
    } else if contents.first().and_then(|c| c.get("role")).and_then(Value::as_str) == Some("model")
    {
        contents.insert(
            0,
            json!({
                "role": "user",
                "parts": [{"text": "Continue"}]
            }),
        );
    }

    let mut req_inner = json!({
        "contents": contents,
        "generationConfig": {
            "temperature": 0.2,
        }
    });
    if matches!(effort, "medium" | "high" | "max") {
        req_inner["generationConfig"]["thinkingConfig"] = json!({
            "includeThoughts": true
        });
    }
    if !system_parts.is_empty() {
        req_inner["systemInstruction"] = json!({
            "parts": system_parts
        });
    }
    if !wire_tools.is_empty() {
        let mut func_decls: Vec<Value> = Vec::new();
        for t in wire_tools {
            if let Some(f) = t.get("function") {
                let name = f.get("name").and_then(Value::as_str).unwrap_or("");
                if name.is_empty() {
                    continue;
                }
                let desc = f.get("description").and_then(Value::as_str).unwrap_or("");
                let mut decl = json!({
                    "name": name,
                    "description": desc,
                });
                if let Some(params) = f.get("parameters") {
                    decl["parameters"] = sanitize_gemini_schema(params);
                }
                func_decls.push(decl);
            }
        }
        if !func_decls.is_empty() {
            req_inner["tools"] = json!([{
                "functionDeclarations": func_decls
            }]);
        }
    }

    let mut cur_token = access_token.trim().to_string();
    let mut cur_project = if project_id.trim().is_empty()
        || project_id.trim().eq_ignore_ascii_case("rising-fact-p41fc")
    {
        "bamboo-precept-lgxtn".to_string()
    } else {
        project_id.trim().to_string()
    };
    let mut refreshed_auth = false;
    let mut reauthed_browser = false;
    let mut last_err = String::new();
    let mut active_response = None;
    let mut served_model_id = primary_model.clone();

    let stream_endpoints = [
        "https://daily-cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse",
        "https://cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse",
    ];

    let mut idx = 0;
    while idx < candidate_models.len() {
        let candidate_model = &candidate_models[idx];
        let envelope = json!({
            "project": cur_project,
            "model": candidate_model,
            "userAgent": "antigravity",
            "requestType": "agent",
            "requestId": format!("req-{}", uuid::Uuid::new_v4().simple()),
            "request": req_inner,
        });

        let mut got_response = None;
        let mut status_code = 0u16;
        let mut err_body = String::new();

        for endpoint in stream_endpoints {
            let resp_res = client
                .post(endpoint)
                .bearer_auth(&cur_token)
                .header("Content-Type", "application/json")
                .header("Accept", "text/event-stream")
                .header("User-Agent", crate::providers::ANTIGRAVITY_USER_AGENT)
                .json(&envelope)
                .send();

            let response = match resp_res {
                Ok(r) => r,
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };

            let status = response.status();
            if status.is_success() {
                got_response = Some(response);
                break;
            }
            status_code = status.as_u16();
            err_body = response.text().unwrap_or_default();
            last_err = error_text(status, &err_body);
            // If it's an auth/license error (401/403), don't waste time hitting the second endpoint with the same token
            if status_code == 401 || status_code == 403 {
                break;
            }
        }

        if let Some(response) = got_response {
            served_model_id = candidate_model.clone();
            active_response = Some(response);
            break;
        }

        let is_license_3501 = status_code == 403
            && (err_body.contains("3501")
                || err_body.to_ascii_lowercase().contains("valid license"));

        if (status_code == 401 || status_code == 403) && !refreshed_auth {
            refreshed_auth = true;
            if let Some((new_tok, new_proj)) = crate::providers::force_refresh_gemini_oauth_token()
            {
                cur_token = new_tok;
                if !new_proj.is_empty() {
                    cur_project = new_proj;
                }
                continue;
            } else {
                let rediscovered =
                    crate::providers::discover_or_onboard_gemini_project(client, &cur_token);
                if !rediscovered.is_empty() && rediscovered != cur_project {
                    cur_project = rediscovered;
                    continue;
                }
            }
        }

        if (status_code == 401 || is_license_3501) && !reauthed_browser {
            reauthed_browser = true;
            if let Ok((new_tok, _)) = crate::providers::start_browser_oauth_flow("gemini") {
                let mut cfg = crate::providers::LlmConfig::load();
                cfg.entry_mut("gemini").api_key = new_tok.clone();
                cfg.save();
                let (fresh_tok, fresh_proj) =
                    crate::providers::ensure_fresh_gemini_oauth_session(&new_tok);
                cur_token = fresh_tok;
                if !fresh_proj.is_empty() {
                    cur_project = fresh_proj;
                }
                continue;
            }
        }

        idx += 1;
    }

    let Some(mut response) = active_response else {
        return Err(last_err);
    };

    let req_started = Instant::now();
    let mut last_activity_at = Instant::now();
    let mut first_token_at: Option<Instant> = None;
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: Vec<ToolCall> = Vec::new();
    let mut usage: Option<Usage> = None;
    let mut line_buf: Vec<u8> = Vec::new();

    let (chunk_tx, chunk_rx) = std::sync::mpsc::sync_channel::<Result<Vec<u8>, String>>(256);
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match response.read(&mut buf) {
                Ok(0) => {
                    let _ = chunk_tx.send(Ok(Vec::new()));
                    break;
                }
                Ok(n) => {
                    if chunk_tx.send(Ok(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = chunk_tx.send(Err(e.to_string()));
                    break;
                }
            }
        }
    });

    let mut process_gemini_line = |raw_line: &str| {
        let trimmed = raw_line.trim();
        let Some(data_str) = trimmed.strip_prefix("data:") else {
            return;
        };
        let data_str = data_str.trim();
        if data_str.is_empty() || data_str == "[DONE]" {
            return;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data_str) else {
            return;
        };
        let inner = chunk.get("response").unwrap_or(&chunk);
        if let Some(cands) = inner.get("candidates").and_then(Value::as_array) {
            for cand in cands {
                if let Some(parts) = cand
                    .pointer("/content/parts")
                    .and_then(Value::as_array)
                {
                    for part in parts {
                        if first_token_at.is_none() {
                            first_token_at = Some(Instant::now());
                        }
                        let is_thought =
                            part.get("thought").and_then(Value::as_bool) == Some(true);
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            if !t.is_empty() {
                                if is_thought {
                                    reasoning.push_str(t);
                                    on_reasoning(t);
                                } else {
                                    text.push_str(t);
                                    on_text(t);
                                }
                            }
                        }
                        if let Some(fc) = part.get("functionCall") {
                            let name = fc
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            if !name.is_empty() {
                                let args = fc
                                    .get("args")
                                    .map(|a| a.to_string())
                                    .unwrap_or_else(|| "{}".to_string());
                                tool_calls.push(ToolCall {
                                    id: format!("call_{}", tool_calls.len() + 1),
                                    name,
                                    arguments: args,
                                });
                            }
                        }
                    }
                }
            }
        }
        if let Some(um) = inner.get("usageMetadata") {
            let p_tok = um
                .get("promptTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let c_tok = um
                .get("candidatesTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let tot_tok = um
                .get("totalTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(p_tok + c_tok);
            usage = Some(Usage {
                prompt_tokens: p_tok,
                cached_tokens: um
                    .get("cachedContentTokenCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                completion_tokens: c_tok,
                total_tokens: tot_tok,
                tokens_per_sec: 0.0,
            });
        }
    };

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let incoming = match chunk_rx.recv_timeout(Duration::from_millis(25)) {
            Ok(msg) => {
                last_activity_at = Instant::now();
                msg
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if last_activity_at.elapsed() >= Duration::from_secs(60) {
                    return Err("Gemini SSE stream stalled (60s inactivity watchdog)".into());
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let bytes = match incoming {
            Ok(b) if b.is_empty() => break,
            Ok(b) => b,
            Err(e) => return Err(e),
        };
        line_buf.extend_from_slice(&bytes);
        if line_buf.len() > 4 * 1024 * 1024 && !line_buf.contains(&b'\n') {
            return Err("Gemini SSE stream exceeded maximum line length (4 MiB without newline)".into());
        }
        while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = line_buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            process_gemini_line(&line);
        }
    }
    if !line_buf.is_empty() {
        let remainder = String::from_utf8_lossy(&line_buf);
        process_gemini_line(&remainder);
        line_buf.clear();
    }
    drop(process_gemini_line);

    let gen_secs = first_token_at
        .map(|t| t.elapsed().as_secs_f32())
        .unwrap_or_else(|| req_started.elapsed().as_secs_f32())
        .max(0.08);
    let est_out_tokens = ((text.chars().count() + reasoning.chars().count()) / 4).max(1) as u64;
    if let Some(ref mut u) = usage {
        let out_tk = if u.completion_tokens > 0 {
            u.completion_tokens
        } else {
            est_out_tokens
        };
        u.tokens_per_sec = (out_tk as f32) / gen_secs;
    } else {
        usage = Some(Usage {
            prompt_tokens: 0,
            cached_tokens: 0,
            completion_tokens: est_out_tokens,
            total_tokens: est_out_tokens,
            tokens_per_sec: (est_out_tokens as f32) / gen_secs,
        });
    }

    Ok(Completion {
        text,
        reasoning,
        tool_calls,
        usage,
        model: Some(served_model_id),
    })
}

/// Tests connectivity and authentication with a provider endpoint, returning latency in ms.
pub fn test_connection(base_url: &str, api_key: &str, model: &str) -> Result<u128, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    if base_url
        .to_ascii_lowercase()
        .contains("generativelanguage.googleapis.com")
        && api_key.trim().starts_with("ya29.")
    {
        let started = Instant::now();
        let (mut fresh_tok, _proj) = crate::providers::ensure_fresh_gemini_oauth_session(api_key);
        let send_load = |tok: &str| {
            client
                .post("https://daily-cloudcode-pa.googleapis.com/v1internal:loadCodeAssist")
                .bearer_auth(tok.trim())
                .header("Content-Type", "application/json")
                .header("User-Agent", crate::providers::ANTIGRAVITY_USER_AGENT)
                .json(&json!({
                    "metadata": {
                        "ideType": "ANTIGRAVITY",
                        "platform": "PLATFORM_UNSPECIFIED",
                        "pluginType": "GEMINI"
                    }
                }))
                .send()
        };
        let mut resp = send_load(&fresh_tok).map_err(|e| e.to_string())?;
        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            if let Some((new_tok, _)) = crate::providers::force_refresh_gemini_oauth_token() {
                fresh_tok = new_tok;
                resp = send_load(&fresh_tok).map_err(|e| e.to_string())?;
            }
        }
        let status = resp.status();
        if status.is_success() {
            return Ok(started.elapsed().as_millis());
        }
        let text = resp.text().unwrap_or_default();
        return Err(error_text(status, &text));
    }
    let clean_base = {
        let norm = crate::providers::normalize_custom_base_url(base_url);
        if norm.is_empty() {
            base_url.trim().trim_end_matches('/').to_string()
        } else {
            norm
        }
    };
    let wire_model = if clean_base.to_ascii_lowercase().contains("api.deepseek.com")
        && matches!(
            model.trim().to_ascii_lowercase().as_str(),
            "deepseek-v4.1" | "deepseek-v4" | "deepseek-flash"
        ) {
        "deepseek-chat"
    } else {
        model
    };
    let body = json!({
        "model": wire_model,
        "messages": [{"role": "user", "content": "ping"}],
        "max_tokens": 4,
        "stream": false,
    });
    let send_once = |target_url: &str| {
        let mut req = client.post(target_url);
        if !api_key.trim().is_empty() {
            let trimmed = api_key.trim();
            req = req.bearer_auth(trimmed);
            if target_url.to_ascii_lowercase().contains("api.anthropic.com") {
                req = req.header("anthropic-version", "2023-06-01");
                if trimmed.starts_with("sk-ant-oat") {
                    req = req.header("anthropic-beta", "oauth-2025-04-20");
                } else {
                    req = req.header("x-api-key", trimmed);
                }
            }
        }
        req.json(&body).send().map_err(|e| e.to_string())
    };
    let started = Instant::now();
    let url = format!("{clean_base}/chat/completions");
    let mut response = send_once(&url)?;
    if response.status().as_u16() == 404
        && crate::providers::is_local_base_url(&clean_base)
        && has_no_url_path(&clean_base)
    {
        let v1_url = format!("{clean_base}/v1/chat/completions");
        response = send_once(&v1_url)?;
    }
    let status = response.status();
    if !status.is_success() {
        let text = response.text().unwrap_or_default();
        return Err(error_text(status, &text));
    }
    Ok(started.elapsed().as_millis())
}

/// Builds the blocking HTTP client used for the auxiliary (non-streaming) calls.
fn auxiliary_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| e.to_string())
}

/// Sends one `/chat/completions` request and returns the assistant text together with
/// the provider `finish_reason` so callers can detect truncated answers.
fn chat_completion_request(
    client: &reqwest::blocking::Client,
    base_url: &str,
    api_key: &str,
    body: &Value,
) -> Result<(String, String), String> {
    if base_url
        .to_ascii_lowercase()
        .contains("generativelanguage.googleapis.com")
    {
        let mut effective_key = api_key.trim().to_string();
        if effective_key.is_empty() {
            if let Some((detected_tok, _)) = crate::providers::try_detect_cli_or_env_token("gemini")
            {
                effective_key = detected_tok.trim().to_string();
            }
        }
        if effective_key.starts_with("ya29.") {
            let (fresh_tok, project_id) =
                crate::providers::ensure_fresh_gemini_oauth_session(&effective_key);
            let model = body
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("gemini-2.5-flash");
            let messages = body
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let cancel = AtomicBool::new(false);
            let mut noop_text = |_s: &str| {};
            let mut noop_reas = |_s: &str| {};
            let comp = complete_gemini_code_assist_streaming(
                client,
                &fresh_tok,
                &project_id,
                model,
                &messages,
                &[],
                "none",
                &cancel,
                &mut noop_text,
                &mut noop_reas,
            )?;
            return Ok((comp.text, "stop".to_string()));
        }
    }
    let clean_base = {
        let norm = crate::providers::normalize_custom_base_url(base_url);
        if norm.is_empty() {
            base_url.trim().trim_end_matches('/').to_string()
        } else {
            norm
        }
    };
    let send_once = |target_url: &str| {
        let mut req = client.post(target_url);
        if !api_key.trim().is_empty() {
            let trimmed = api_key.trim();
            req = req.bearer_auth(trimmed);
            if target_url.to_ascii_lowercase().contains("api.anthropic.com") {
                req = req.header("anthropic-version", "2023-06-01");
                if trimmed.starts_with("sk-ant-oat") {
                    req = req.header("anthropic-beta", "oauth-2025-04-20");
                } else {
                    req = req.header("x-api-key", trimmed);
                }
            }
        }
        req.json(body).send().map_err(|e| e.to_string())
    };
    let url = format!("{clean_base}/chat/completions");
    let mut response = send_once(&url)?;
    if response.status().as_u16() == 404
        && crate::providers::is_local_base_url(&clean_base)
        && has_no_url_path(&clean_base)
    {
        let v1_url = format!("{clean_base}/v1/chat/completions");
        response = send_once(&v1_url)?;
    }
    let status = response.status();
    if !status.is_success() {
        let text = response.text().unwrap_or_default();
        return Err(error_text(status, &text));
    }
    let value: Value = response.json().map_err(|e| e.to_string())?;
    let completion = parse_completion(&value)?;
    let finish_reason = value
        .get("choices")
        .and_then(|choices| choices.get(0))
        .and_then(|choice| choice.get("finish_reason"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok((completion.text, finish_reason))
}

/// Performs a single non-streaming completion for auxiliary tasks (Router, Prompt Enhancer, Context Condenser).
/// Pass `max_tokens = 0` for unlimited output tokens (e.g., Context Condenser).
pub fn complete_once(
    base_url: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user_prompt: &str,
    max_tokens: u32,
) -> Result<String, String> {
    let client = auxiliary_client(180)?;
    let mut body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user_prompt}
        ],
        "stream": false,
    });
    if max_tokens > 0 {
        body["max_tokens"] = json!(max_tokens);
    }
    let (text, _) = chat_completion_request(&client, base_url, api_key, &body)?;
    Ok(text.trim().to_string())
}

/// Same as [`complete_once`], but never returns a truncated answer: when the provider stops
/// because the output-token budget was exhausted (`finish_reason == "length"`), the model is
/// asked to continue exactly where it stopped and the chunks are concatenated.
/// Pass `max_tokens = 0` to let the provider use its own default budget.
pub fn complete_once_long(
    base_url: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user_prompt: &str,
    max_tokens: u32,
) -> Result<String, String> {
    /// Upper bound on continuation round-trips (each one adds a fresh token budget).
    const MAX_CONTINUATIONS: usize = 6;
    let client = auxiliary_client(300)?;
    let mut messages = vec![
        json!({"role": "system", "content": system}),
        json!({"role": "user", "content": user_prompt}),
    ];
    let mut out = String::new();
    for attempt in 0..=MAX_CONTINUATIONS {
        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": false,
        });
        if max_tokens > 0 {
            body["max_tokens"] = json!(max_tokens);
        }
        let (chunk, finish_reason) = chat_completion_request(&client, base_url, api_key, &body)?;
        out.push_str(&chunk);
        if finish_reason != "length" || attempt == MAX_CONTINUATIONS {
            break;
        }
        messages.push(json!({"role": "assistant", "content": chunk}));
        messages.push(json!({
            "role": "user",
            "content": "Ta réponse précédente a été coupée par la limite de tokens. Continue EXACTEMENT là où tu t'es arrêté, sans répéter le début ni ajouter d'introduction."
        }));
    }
    Ok(out.trim().to_string())
}

/// Seamlessly continues a tool call JSON string that was cut off by a provider output-token limit
/// (e.g. `EOF while parsing a string at line 1 column 24545` during a large `WriteFileAction`).
fn continue_truncated_tool_arguments(
    client: &reqwest::blocking::Client,
    base_url: &str,
    api_key: &str,
    wire_model: &str,
    base_messages: &[Value],
    tool_name: &str,
    arguments: &mut String,
    cancel: &AtomicBool,
) {
    const MAX_TOOL_CONTINUATIONS: usize = 10;
    let is_deepseek = base_url.to_ascii_lowercase().contains("api.deepseek.com");
    for _ in 0..MAX_TOOL_CONTINUATIONS {
        if cancel.load(Ordering::Relaxed) || serde_json::from_str::<Value>(arguments).is_ok() {
            break;
        }
        let tail_chars: String = arguments
            .chars()
            .rev()
            .take(640)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut cont_msgs: Vec<Value> = base_messages.iter().rev().take(6).rev().cloned().collect();
        // Sanitize any trailing assistant tool_calls without tool responses in the context slice
        cont_msgs.retain(|m| m.get("tool_calls").is_none() && m.get("role").and_then(Value::as_str) != Some("tool"));
        cont_msgs.push(json!({
            "role": "user",
            "content": format!(
                "Ton appel d'outil `{tool_name}` a été coupé par la limite de tokens au milieu du JSON.\n\
                 Voici les derniers caractères exacts déjà générés :\n\
                 <tail>{tail_chars}</tail>\n\n\
                 Renvoie UNIQUEMENT la suite exacte des caractères JSON bruts à concaténer immédiatement après `<tail>` pour terminer l'objet JSON (sans répéter `<tail>`, sans balises markdown ```json, sans commentaire)."
            )
        }));
        let mut body = json!({
            "model": wire_model,
            "messages": cont_msgs,
            "stream": false,
        });
        if is_deepseek {
            body["max_tokens"] = if wire_model.eq_ignore_ascii_case("deepseek-reasoner") {
                json!(64000)
            } else {
                json!(8192)
            };
        }
        let Ok((raw_chunk, finish_reason)) = chat_completion_request(client, base_url, api_key, &body) else {
            break;
        };
        let mut chunk = raw_chunk.as_str();
        if let Some(stripped) = chunk.trim().strip_prefix("```json") {
            chunk = stripped.trim_end().strip_suffix("```").unwrap_or(stripped);
        } else if let Some(stripped) = chunk.trim().strip_prefix("```") {
            chunk = stripped.trim_end().strip_suffix("```").unwrap_or(stripped);
        }
        if chunk.is_empty() {
            break;
        }
        arguments.push_str(chunk);
        if serde_json::from_str::<Value>(arguments).is_ok() || finish_reason != "length" {
            break;
        }
    }
}

/// Repairs a JSON object string that was truncated mid-stream (e.g. `EOF while parsing a string
/// at line 1 column 24545`), closing any unclosed escape sequence, string literal, array or object
/// so `serde_json::from_str::<Value>` succeeds without losing the already-generated content.
pub fn repair_truncated_json_arguments(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "{}".to_string();
    }
    if serde_json::from_str::<Value>(trimmed).is_ok() {
        return trimmed.to_string();
    }

    let mut out = String::with_capacity(trimmed.len() + 16);
    let mut in_string = false;
    let mut escaped = false;
    let mut stack: Vec<char> = Vec::new();

    for ch in trimmed.chars() {
        out.push(ch);
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else {
            match ch {
                '"' => in_string = true,
                '{' => stack.push('}'),
                '[' => stack.push(']'),
                '}' | ']' => {
                    if stack.last() == Some(&ch) {
                        stack.pop();
                    }
                }
                _ => {}
            }
        }
    }

    // If truncated right after a backslash inside a string (e.g. `\n` cut after `\`), drop the dangling `\`
    if in_string && escaped {
        out.pop();
    }
    if in_string {
        out.push('"');
    }

    // Clean up any trailing comma or colon outside a string before closing braces/brackets
    let trimmed_len = out.trim_end().len();
    out.truncate(trimmed_len);
    if out.ends_with(',') {
        out.pop();
    } else if out.ends_with(':') {
        out.push_str("null");
    }

    while let Some(closer) = stack.pop() {
        out.push(closer);
    }

    if serde_json::from_str::<Value>(&out).is_ok() {
        return out;
    }

    // Fallback: extract `"path"` and `"content"` for WriteFileAction if raw was heavily malformed
    if let Some(path_idx) = trimmed.find("\"path\"") {
        let after_path = &trimmed[path_idx + 6..];
        if let Some(q1) = after_path.find('"') {
            let rest = &after_path[q1 + 1..];
            if let Some(q2) = rest.find('"') {
                let path_val = &rest[..q2];
                let content_val = if let Some(c_idx) = trimmed.find("\"content\"") {
                    let after_c = &trimmed[c_idx + 9..];
                    if let Some(cq1) = after_c.find('"') {
                        after_c[cq1 + 1..].trim_end_matches(['"', '}', '\\'])
                    } else {
                        ""
                    }
                } else {
                    ""
                };
                return json!({
                    "path": path_val,
                    "content": content_val,
                })
                .to_string();
            }
        }
    }

    "{}".to_string()
}

fn parse_completion(value: &Value) -> Result<Completion, String> {
    let message = value
        .get("choices")
        .and_then(|choices| choices.get(0))
        .and_then(|choice| choice.get("message"))
        .ok_or_else(|| "empty response from model".to_string())?;
    let raw_text = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let (inline_reasoning, mut text) = crate::model::extract_inline_think(&raw_text);
    let explicit_reasoning = message
        .get("reasoning_content")
        .or_else(|| message.get("reasoning"))
        .or_else(|| message.get("thinking"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let reasoning = if !explicit_reasoning.is_empty() && !inline_reasoning.is_empty() {
        format!("{explicit_reasoning}\n\n{inline_reasoning}")
    } else if !explicit_reasoning.is_empty() {
        explicit_reasoning
    } else {
        inline_reasoning
    };
    let tool_calls: Vec<ToolCall> = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .filter_map(|call| {
                    let function = call.get("function")?;
                    let raw_args = function
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("{}")
                        .to_string();
                    let arguments = if serde_json::from_str::<Value>(&raw_args).is_ok() {
                        raw_args
                    } else {
                        repair_truncated_json_arguments(&raw_args)
                    };
                    Some(ToolCall {
                        id: call
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        name: function.get("name")?.as_str()?.to_string(),
                        arguments,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if text.trim().is_empty() && tool_calls.is_empty() && !reasoning.trim().is_empty() {
        text = reasoning.clone();
    }
    Ok(Completion {
        text,
        reasoning,
        tool_calls,
        usage: parse_usage(value),
        model: response_model(value),
    })
}

/// Fetches the live model list from a provider's `/v1/models` (or `/v1beta/models`) API endpoint:
/// - Claude (Anthropic): `GET https://api.anthropic.com/v1/models`
/// - GPT (OpenAI):       `GET https://api.openai.com/v1/models`
/// - Gemini (Google):    `GET https://generativelanguage.googleapis.com/v1beta/models` (with fallback to `/v1beta/openai/models`)
/// - DeepSeek:           `GET https://api.deepseek.com/v1/models`
/// - Kimi (Moonshot AI): `GET https://api.moonshot.ai/v1/models` + automatic fallback `GET https://api.moonshot.cn/v1/models`
/// - MiMo (Xiaomi):      `GET https://api.xiaomimimo.com/v1/models`
///
/// Returns `(models, resolved_base_url_override)` where `resolved_base_url_override` is `Some`
/// when Kimi automatically switched between Global (`.ai`) and China (`.cn`) endpoints.
pub fn fetch_provider_models(
    provider_id: &str,
    base_url: &str,
    api_key: &str,
) -> Result<(Vec<String>, Option<String>), String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let trimmed_base = base_url.trim().trim_end_matches('/');
    let trimmed_key = api_key.trim();

    if provider_id == "gemini" {
        let mut oauth_tok = if trimmed_key.starts_with("ya29.") {
            Some(trimmed_key.to_string())
        } else {
            None
        };
        if oauth_tok.is_none() && trimmed_key.is_empty() {
            if let Some((det, _)) = crate::providers::try_detect_cli_or_env_token("gemini") {
                if det.trim().starts_with("ya29.") {
                    oauth_tok = Some(det.trim().to_string());
                }
            }
        }
        if let Some(raw_tok) = oauth_tok {
            let (fresh_tok, project_id) =
                crate::providers::ensure_fresh_gemini_oauth_session(&raw_tok);
            let mut models: Vec<String> = Vec::new();
            for url in [
                "https://daily-cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels",
                "https://cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels",
            ] {
                for body in [json!({ "project": project_id }), json!({})] {
                    if let Ok(resp) = client
                        .post(url)
                        .bearer_auth(fresh_tok.trim())
                        .header("Content-Type", "application/json")
                        .header(
                            "User-Agent",
                            "antigravity/cli/2.17.0 (aidev_client; os_type=windows; arch=amd64)",
                        )
                        .json(&body)
                        .send()
                    {
                        if resp.status().is_success() {
                            if let Ok(val) = resp.json::<Value>() {
                                if let Some(obj) = val.get("models").and_then(Value::as_object) {
                                    for k in obj.keys() {
                                        let clean =
                                            k.trim().strip_prefix("models/").unwrap_or(k.trim());
                                        if clean.starts_with("gemini-") && !clean.contains("argon")
                                        {
                                            models.push(clean.to_string());
                                        }
                                    }
                                } else {
                                    models.extend(parse_models_response("gemini", &val));
                                }
                            }
                        }
                    }
                    if !models.is_empty() {
                        break;
                    }
                }
                if !models.is_empty() {
                    break;
                }
            }
            // Also merge with the live public catalog (`openrouter.ai` / `models.dev` / `litellm`)
            // so the latest Gemini 3.x / 2.5 models are always present!
            if let Ok(mut catalog) = fetch_public_catalog_all_providers_with_client(&client) {
                if let Some(cat_models) = catalog.remove("gemini") {
                    for cm in cat_models {
                        if !models.iter().any(|m| m.eq_ignore_ascii_case(&cm)) {
                            models.push(cm);
                        }
                    }
                }
            }
            for &default_m in crate::providers::popular_models("gemini") {
                if !models.iter().any(|m| m.eq_ignore_ascii_case(default_m)) {
                    models.push(default_m.to_string());
                }
            }
            return Ok((filter_and_sort_model_ids("gemini", models), None));
        }
    }

    let mut endpoints: Vec<(String, Option<String>)> = match provider_id {
        "claude" => vec![("https://api.anthropic.com/v1/models".to_string(), None)],
        "chatgpt" => vec![("https://api.openai.com/v1/models".to_string(), None)],
        "gemini" => vec![
            (
                "https://generativelanguage.googleapis.com/v1beta/models".to_string(),
                None,
            ),
            (
                "https://generativelanguage.googleapis.com/v1beta/openai/models".to_string(),
                None,
            ),
        ],
        "deepseek" => vec![
            ("https://api.deepseek.com/v1/models".to_string(), None),
            ("https://api.deepseek.com/models".to_string(), None),
        ],
        "kimi" => {
            if trimmed_base.contains("moonshot.cn") {
                vec![
                    (
                        "https://api.moonshot.cn/v1/models".to_string(),
                        Some("https://api.moonshot.cn/v1".to_string()),
                    ),
                    (
                        "https://api.moonshot.ai/v1/models".to_string(),
                        Some("https://api.moonshot.ai/v1".to_string()),
                    ),
                ]
            } else {
                vec![
                    (
                        "https://api.moonshot.ai/v1/models".to_string(),
                        Some("https://api.moonshot.ai/v1".to_string()),
                    ),
                    (
                        "https://api.moonshot.cn/v1/models".to_string(),
                        Some("https://api.moonshot.cn/v1".to_string()),
                    ),
                ]
            }
        }
        "mimo" => vec![("https://api.xiaomimimo.com/v1/models".to_string(), None)],
        "openrouter" => vec![("https://openrouter.ai/api/v1/models".to_string(), None)],
        "ollama" => {
            let clean = crate::providers::normalize_custom_base_url(trimmed_base);
            let base = if clean.is_empty() {
                "http://127.0.0.1:11434/v1".to_string()
            } else {
                clean
            };
            let host = base
                .strip_suffix("/v1")
                .unwrap_or(&base)
                .trim_end_matches('/');
            vec![
                (format!("{base}/models"), None),
                (format!("{host}/api/tags"), None),
            ]
        }
        "local" => {
            let clean = crate::providers::normalize_custom_base_url(trimmed_base);
            let base = if clean.is_empty() {
                "http://127.0.0.1:8420/v1".to_string()
            } else {
                clean
            };
            let host_root = base
                .strip_suffix("/v1")
                .unwrap_or(&base)
                .trim_end_matches('/');
            if has_no_url_path(&base) {
                let v1_base = format!("{base}/v1");
                vec![
                    (format!("{v1_base}/models"), Some(v1_base)),
                    (format!("{base}/models"), None),
                    (format!("{base}/api/tags"), None),
                ]
            } else {
                vec![
                    (format!("{base}/models"), None),
                    (format!("{host_root}/v1/models"), None),
                    (format!("{host_root}/api/tags"), None),
                ]
            }
        }
        _ => {
            if !trimmed_base.is_empty() {
                vec![(format!("{trimmed_base}/models"), None)]
            } else {
                return Err("Aucune URL d'API configurée pour ce fournisseur".to_string());
            }
        }
    };

    // If the user configured a custom base_url for a standard provider, try `{trimmed_base}/models` first
    if !trimmed_base.is_empty() && !crate::providers::is_local_provider(provider_id) {
        let custom_models_url = format!("{trimmed_base}/models");
        if !endpoints.iter().any(|(u, _)| u.eq_ignore_ascii_case(&custom_models_url))
            && provider_id != "gemini"
        {
            endpoints.insert(0, (custom_models_url, None));
        }
    }

    let mut last_err = "Impossible de récupérer la liste des modèles".to_string();

    // 1. Try direct provider endpoint when API key is provided (or for keyless openrouter/local/ollama)
    let try_direct = !trimmed_key.is_empty()
        || provider_id == "openrouter"
        || crate::providers::is_local_provider(provider_id);
    if try_direct {
        for (raw_url, base_override) in endpoints {
            let is_google_v1beta =
                raw_url.contains("generativelanguage.googleapis.com/v1beta/models");
            let is_google_oauth = trimmed_key.starts_with("ya29.");
            let is_anthropic = raw_url.contains("api.anthropic.com");

            let url = if is_google_v1beta
                && !trimmed_key.is_empty()
                && !is_google_oauth
                && !raw_url.contains("?key=")
            {
                format!("{raw_url}?key={trimmed_key}")
            } else {
                raw_url.clone()
            };

            let mut req = client
                .get(&url)
                .header("Accept", "application/json")
                .header("User-Agent", "MashFlow-Desktop/1.0");

            if !trimmed_key.is_empty() && trimmed_key != "ollama" {
                if is_google_v1beta {
                    if is_google_oauth {
                        req = req.bearer_auth(trimmed_key);
                    } else {
                        req = req.header("x-goog-api-key", trimmed_key);
                    }
                } else if is_anthropic {
                    req = req
                        .header("anthropic-version", "2023-06-01")
                        .bearer_auth(trimmed_key);
                    if trimmed_key.starts_with("sk-ant-oat") {
                        req = req.header("anthropic-beta", "oauth-2025-04-20");
                    } else {
                        req = req.header("x-api-key", trimmed_key);
                    }
                } else {
                    req = req.bearer_auth(trimmed_key);
                }
            }

            match req.send() {
                Ok(resp) => {
                    let status = resp.status();
                    let body_text = resp.text().unwrap_or_default();
                    if !status.is_success() {
                        last_err = error_text(status, &body_text);
                        continue;
                    }
                    let Ok(value) = serde_json::from_str::<Value>(&body_text) else {
                        last_err = "Réponse JSON invalide depuis /models".to_string();
                        continue;
                    };
                    let mut models = parse_models_response(provider_id, &value);
                    if !models.is_empty() {
                        if !crate::providers::is_local_provider(provider_id) {
                            for &flagship in crate::providers::popular_models(provider_id) {
                                if !models.iter().any(|m| m.eq_ignore_ascii_case(flagship)) {
                                    models.push(flagship.to_string());
                                }
                            }
                            models = filter_and_sort_model_ids(provider_id, models);
                        }
                        return Ok((models, base_override));
                    }
                    last_err = "Aucun modèle compatible trouvé dans la réponse API".to_string();
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
        }
    }

    // 2. Keyless public catalog fallback (`openrouter.ai/api/v1/models` -> `models.dev/api.json` -> `litellm`)
    if !crate::providers::is_local_provider(provider_id) {
        if let Ok(mut catalog) = fetch_public_catalog_all_providers_with_client(&client) {
            if let Some(mut models) = catalog.remove(provider_id) {
                for &flagship in crate::providers::popular_models(provider_id) {
                    if !models.iter().any(|m| m.eq_ignore_ascii_case(flagship)) {
                        models.push(flagship.to_string());
                    }
                }
                models = filter_and_sort_model_ids(provider_id, models);
                if !models.is_empty() {
                    return Ok((models, None));
                }
            }
        }
    }

    Err(last_err)
}

/// Fetches the live model catalog for all supported providers (`claude`, `chatgpt`, `gemini`,
/// `deepseek`, `kimi`, `mimo`, `openrouter`) from public, keyless endpoints:
/// 1. `https://openrouter.ai/api/v1/models` (filtering `^(anthropic|openai|google|deepseek|moonshotai|xiaomi)/`)
/// 2. `https://models.dev/api.json`
/// 3. `https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json`
pub fn fetch_public_catalog_all_providers(
) -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    fetch_public_catalog_all_providers_with_client(&client)
}

fn fetch_public_catalog_all_providers_with_client(
    client: &reqwest::blocking::Client,
) -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    let mut merged: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let mut last_err = "Impossible de récupérer le catalogue public des modèles".to_string();

    // Source 1: OpenRouter (`https://openrouter.ai/api/v1/models`)
    if let Ok(resp) = client
        .get("https://openrouter.ai/api/v1/models")
        .header("Accept", "application/json")
        .header("User-Agent", "MashFlow-Desktop/1.0")
        .send()
    {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<Value>() {
                let by_prov = parse_openrouter_catalog_by_provider(&val);
                merge_catalog_maps(&mut merged, by_prov);
            }
        } else {
            last_err = format!("OpenRouter HTTP {}", resp.status());
        }
    }

    // Source 2: models.dev (`https://models.dev/api.json`) — enriches native IDs or acts as fallback
    if merged.len() < 6 {
        if let Ok(resp) = client
            .get("https://models.dev/api.json")
            .header("Accept", "application/json")
            .header("User-Agent", "MashFlow-Desktop/1.0")
            .send()
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>() {
                    let by_prov = parse_models_dev_catalog_by_provider(&val);
                    merge_catalog_maps(&mut merged, by_prov);
                }
            } else {
                last_err = format!("models.dev HTTP {}", resp.status());
            }
        }
    }

    // Source 3: LiteLLM (`https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json`)
    if merged.is_empty() {
        if let Ok(resp) = client
            .get("https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json")
            .header("Accept", "application/json")
            .header("User-Agent", "MashFlow-Desktop/1.0")
            .send()
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>() {
                    let by_prov = parse_litellm_catalog_by_provider(&val);
                    merge_catalog_maps(&mut merged, by_prov);
                }
            } else {
                last_err = format!("LiteLLM HTTP {}", resp.status());
            }
        }
    }

    if merged.is_empty() {
        return Err(last_err);
    }

    for (prov_id, list) in &mut merged {
        *list = filter_and_sort_model_ids(prov_id, std::mem::take(list));
    }

    Ok(merged)
}

fn merge_catalog_maps(
    target: &mut std::collections::BTreeMap<String, Vec<String>>,
    source: std::collections::BTreeMap<String, Vec<String>>,
) {
    for (prov, ids) in source {
        let entry = target.entry(prov).or_default();
        for id in ids {
            if !entry.iter().any(|existing| existing.eq_ignore_ascii_case(&id)) {
                entry.push(id);
            }
        }
    }
}

/// Parses `https://openrouter.ai/api/v1/models` using the exact prefix filter:
/// `.data[].id | select(test("^(anthropic|openai|google|deepseek|moonshotai|xiaomi)/"))`
pub fn parse_openrouter_catalog_by_provider(
    value: &Value,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut map: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let Some(arr) = value.get("data").and_then(Value::as_array) else {
        return map;
    };

    let vendor_map = [
        ("anthropic/", "claude"),
        ("openai/", "chatgpt"),
        ("google/", "gemini"),
        ("deepseek/", "deepseek"),
        ("moonshotai/", "kimi"),
        ("xiaomi/", "mimo"),
    ];

    for item in arr {
        let Some(raw_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let id = raw_id.trim();
        for (prefix, prov_id) in vendor_map {
            if let Some(stripped) = id.strip_prefix(prefix) {
                // Keep the full `vendor/model` ID for OpenRouter
                let or_list = map.entry("openrouter".to_string()).or_default();
                if !or_list.iter().any(|e| e.eq_ignore_ascii_case(id)) {
                    or_list.push(id.to_string());
                }
                // Strip any OpenRouter `:free` / `:thinking` / `:extended` router tag for the native provider list
                let native_id = stripped.split(':').next().unwrap_or(stripped).trim();
                if !native_id.is_empty() {
                    let p_list = map.entry(prov_id.to_string()).or_default();
                    if !p_list.iter().any(|e| e.eq_ignore_ascii_case(native_id)) {
                        p_list.push(native_id.to_string());
                    }
                }
                break;
            }
        }
    }

    for (prov_id, list) in &mut map {
        *list = filter_and_sort_model_ids(prov_id, std::mem::take(list));
    }
    map
}

/// Parses `https://models.dev/api.json` into per-provider model lists.
pub fn parse_models_dev_catalog_by_provider(
    value: &Value,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut map: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let Some(root) = value.as_object() else {
        return map;
    };

    let key_map = [
        ("anthropic", "claude"),
        ("openai", "chatgpt"),
        ("google", "gemini"),
        ("deepseek", "deepseek"),
        ("moonshotai", "kimi"),
        ("moonshot", "kimi"),
        ("kimi", "kimi"),
        ("xiaomi", "mimo"),
        ("mimo", "mimo"),
    ];

    for (src_key, prov_id) in key_map {
        let Some(prov_obj) = root.get(src_key) else {
            continue;
        };
        let Some(models_val) = prov_obj.get("models") else {
            continue;
        };
        let p_list = map.entry(prov_id.to_string()).or_default();
        if let Some(models_obj) = models_val.as_object() {
            for (k, v) in models_obj {
                let id_str = v
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(k.as_str())
                    .trim();
                let clean = id_str
                    .strip_prefix(&format!("{src_key}/"))
                    .or_else(|| id_str.strip_prefix("models/"))
                    .unwrap_or(id_str)
                    .trim();
                if !clean.is_empty() && !p_list.iter().any(|e| e.eq_ignore_ascii_case(clean)) {
                    p_list.push(clean.to_string());
                }
            }
        } else if let Some(models_arr) = models_val.as_array() {
            for v in models_arr {
                if let Some(id_str) = v.get("id").or_else(|| v.get("name")).and_then(Value::as_str)
                {
                    let clean = id_str
                        .trim()
                        .strip_prefix(&format!("{src_key}/"))
                        .or_else(|| id_str.trim().strip_prefix("models/"))
                        .unwrap_or(id_str.trim());
                    if !clean.is_empty() && !p_list.iter().any(|e| e.eq_ignore_ascii_case(clean)) {
                        p_list.push(clean.to_string());
                    }
                }
            }
        }
    }

    for (prov_id, list) in &mut map {
        *list = filter_and_sort_model_ids(prov_id, std::mem::take(list));
    }
    map
}

/// Parses `https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json`
/// into per-provider chat model lists.
pub fn parse_litellm_catalog_by_provider(
    value: &Value,
) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut map: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let Some(root) = value.as_object() else {
        return map;
    };

    for (raw_key, spec) in root {
        if raw_key == "sample_spec" {
            continue;
        }
        if let Some(mode) = spec.get("mode").and_then(Value::as_str) {
            if mode != "chat" {
                continue;
            }
        }
        let litellm_prov = spec
            .get("litellm_provider")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();

        let target_prov = if raw_key.starts_with("anthropic/") || litellm_prov == "anthropic" {
            Some("claude")
        } else if raw_key.starts_with("openai/") || litellm_prov == "openai" {
            Some("chatgpt")
        } else if raw_key.starts_with("gemini/")
            || raw_key.starts_with("google/")
            || litellm_prov == "gemini"
        {
            Some("gemini")
        } else if raw_key.starts_with("deepseek/") || litellm_prov == "deepseek" {
            Some("deepseek")
        } else if raw_key.starts_with("moonshot/")
            || raw_key.starts_with("moonshotai/")
            || litellm_prov == "moonshot"
        {
            Some("kimi")
        } else if raw_key.starts_with("xiaomi/") || litellm_prov == "xiaomi" {
            Some("mimo")
        } else {
            None
        };

        if let Some(prov_id) = target_prov {
            let clean = raw_key
                .rsplit('/')
                .next()
                .unwrap_or(raw_key.as_str())
                .trim();
            if !clean.is_empty() && !clean.contains(':') {
                let p_list = map.entry(prov_id.to_string()).or_default();
                if !p_list.iter().any(|e| e.eq_ignore_ascii_case(clean)) {
                    p_list.push(clean.to_string());
                }
            }
        }
    }

    for (prov_id, list) in &mut map {
        *list = filter_and_sort_model_ids(prov_id, std::mem::take(list));
    }
    map
}

/// Parses the JSON payload from `/v1/models`, `/v1beta/models` (Gemini), or `/api/tags` (Ollama)
/// into a clean, deduplicated, chat-ready list of model IDs.
pub fn parse_models_response(provider_id: &str, value: &Value) -> Vec<String> {
    let mut raw_ids: Vec<String> = Vec::new();

    // 1. Standard OpenAI / Anthropic / DeepSeek / Kimi / MiMo / OpenRouter `{ "data": [ { "id": "..." } ] }`
    if let Some(arr) = value.get("data").and_then(Value::as_array) {
        for item in arr {
            if let Some(id_str) = item
                .get("id")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
            {
                let clean = id_str
                    .trim()
                    .strip_prefix("models/")
                    .unwrap_or(id_str.trim())
                    .to_string();
                if !clean.is_empty() {
                    raw_ids.push(clean);
                }
            }
        }
    }

    // 2. Google Gemini `/v1beta/models` (`{ "models": [ { "name": "models/gemini-2.5-pro", "supportedGenerationMethods": [...] } ] }`)
    //    or Ollama `/api/tags` (`{ "models": [ { "name": "qwen2.5-coder:14b" } ] }`)
    if let Some(arr) = value.get("models").and_then(Value::as_array) {
        for item in arr {
            if let Some(methods) = item
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
            {
                let supports_generate = methods
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|m| m == "generateContent" || m == "streamGenerateContent");
                if !methods.is_empty() && !supports_generate {
                    continue;
                }
            }
            if let Some(name_str) = item
                .get("name")
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)
            {
                let clean = name_str
                    .trim()
                    .strip_prefix("models/")
                    .unwrap_or(name_str.trim())
                    .to_string();
                if !clean.is_empty() {
                    raw_ids.push(clean);
                }
            }
        }
    }

    filter_and_sort_model_ids(provider_id, raw_ids)
}

fn filter_and_sort_model_ids(provider_id: &str, raw_ids: Vec<String>) -> Vec<String> {
    // Filter out non-chat / utility models (embeddings, TTS, Whisper, moderation, image/video gen)
    let skip_substrings = [
        "embedding",
        "whisper",
        "tts-",
        "-tts",
        "dall-e",
        "moderation",
        "babbage",
        "davinci",
        "curie",
        "ada-",
        "aqa",
        "imagen",
        "veo-",
        "sora",
        "transcribe",
        "realtime",
        "audio-preview",
        "search-preview",
        "computer-use",
        "argon",
        "learnlm",
    ];

    let openrouter_allowed_prefixes = [
        "anthropic/",
        "openai/",
        "google/",
        "deepseek/",
        "moonshotai/",
        "xiaomi/",
    ];

    let mut filtered: Vec<String> = Vec::new();
    for id in raw_ids {
        let lower = id.to_ascii_lowercase();
        if skip_substrings.iter().any(|needle| lower.contains(needle)) {
            continue;
        }
        if provider_id == "openrouter"
            && !openrouter_allowed_prefixes
                .iter()
                .any(|prefix| lower.starts_with(prefix))
        {
            continue;
        }
        if provider_id == "chatgpt" {
            // Keep chat/reasoning families for OpenAI
            let is_chat = lower.starts_with("gpt-")
                || lower.starts_with("chatgpt-")
                || lower.starts_with("o1")
                || lower.starts_with("o3")
                || lower.starts_with("o4")
                || lower.starts_with("codex");
            if !is_chat {
                continue;
            }
        }
        if !filtered.iter().any(|existing| existing.eq_ignore_ascii_case(&id)) {
            filtered.push(id);
        }
    }

    // Prioritize popular/flagship models at the top while keeping every model returned by the API
    let popular = crate::providers::popular_models(provider_id);
    filtered.sort_by(|a, b| {
        let pos_a = popular
            .iter()
            .position(|&p| p.eq_ignore_ascii_case(a))
            .unwrap_or(usize::MAX);
        let pos_b = popular
            .iter()
            .position(|&p| p.eq_ignore_ascii_case(b))
            .unwrap_or(usize::MAX);
        pos_a.cmp(&pos_b).then_with(|| a.cmp(b))
    });

    filtered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_six_provider_models_api_formats() {
        // 1. Claude (Anthropic): https://api.anthropic.com/v1/models
        let claude_json = json!({
            "data": [
                {"id": "claude-sonnet-4-5", "type": "model"},
                {"id": "claude-opus-4-5", "type": "model"},
                {"id": "claude-3-7-sonnet-20250219", "type": "model"}
            ]
        });
        let claude_models = parse_models_response("claude", &claude_json);
        assert_eq!(
            claude_models,
            vec![
                "claude-sonnet-4-5",
                "claude-opus-4-5",
                "claude-3-7-sonnet-20250219"
            ]
        );

        // 2. GPT (OpenAI): https://api.openai.com/v1/models (filters out whisper/embeddings)
        let openai_json = json!({
            "object": "list",
            "data": [
                {"id": "whisper-1", "object": "model"},
                {"id": "text-embedding-3-large", "object": "model"},
                {"id": "gpt-4.1", "object": "model"},
                {"id": "o3", "object": "model"}
            ]
        });
        let openai_models = parse_models_response("chatgpt", &openai_json);
        assert_eq!(openai_models, vec!["gpt-4.1", "o3"]);

        // 3. Gemini (Google): https://generativelanguage.googleapis.com/v1beta/models
        let gemini_json = json!({
            "models": [
                {
                    "name": "models/text-embedding-004",
                    "supportedGenerationMethods": ["embedContent"]
                },
                {
                    "name": "models/gemini-2.5-pro",
                    "supportedGenerationMethods": ["generateContent", "countTokens"]
                },
                {
                    "name": "models/gemini-2.5-flash",
                    "supportedGenerationMethods": ["generateContent"]
                }
            ]
        });
        let gemini_models = parse_models_response("gemini", &gemini_json);
        assert_eq!(gemini_models, vec!["gemini-2.5-pro", "gemini-2.5-flash"]);

        // 4. DeepSeek: https://api.deepseek.com/v1/models
        let deepseek_json = json!({
            "data": [
                {"id": "deepseek-chat"},
                {"id": "deepseek-reasoner"}
            ]
        });
        assert_eq!(
            parse_models_response("deepseek", &deepseek_json),
            vec!["deepseek-chat", "deepseek-reasoner"]
        );

        // 5. Kimi (Moonshot AI): https://api.moonshot.ai/v1/models & https://api.moonshot.cn/v1/models
        let kimi_json = json!({
            "data": [
                {"id": "kimi-k2-0711-preview"},
                {"id": "moonshot-v1-128k"}
            ]
        });
        assert_eq!(
            parse_models_response("kimi", &kimi_json),
            vec!["kimi-k2-0711-preview", "moonshot-v1-128k"]
        );

        // 6. MiMo (Xiaomi): https://api.xiaomimimo.com/v1/models
        let mimo_json = json!({
            "data": [
                {"id": "mimo-7b-rl"},
                {"id": "mimo-vl-7b-rl"}
            ]
        });
        assert_eq!(
            parse_models_response("mimo", &mimo_json),
            vec!["mimo-7b-rl", "mimo-vl-7b-rl"]
        );
    }

    #[test]
    fn parses_openrouter_models_dev_and_litellm_public_catalogs() {
        // 1. OpenRouter `.data[].id | select(test("^(anthropic|openai|google|deepseek|moonshotai|xiaomi)/"))`
        let openrouter_json = json!({
            "data": [
                {"id": "anthropic/claude-sonnet-4.5"},
                {"id": "openai/gpt-4.1"},
                {"id": "google/gemini-2.5-pro"},
                {"id": "deepseek/deepseek-r1:free"},
                {"id": "moonshotai/kimi-k2"},
                {"id": "xiaomi/mimo-7b-rl"},
                {"id": "meta-llama/llama-3.3-70b-instruct"}
            ]
        });
        let catalog = parse_openrouter_catalog_by_provider(&openrouter_json);
        assert_eq!(catalog.get("claude").unwrap(), &vec!["claude-sonnet-4.5"]);
        assert_eq!(catalog.get("chatgpt").unwrap(), &vec!["gpt-4.1"]);
        assert_eq!(catalog.get("gemini").unwrap(), &vec!["gemini-2.5-pro"]);
        assert_eq!(catalog.get("deepseek").unwrap(), &vec!["deepseek-r1"]);
        assert_eq!(catalog.get("kimi").unwrap(), &vec!["kimi-k2"]);
        assert_eq!(catalog.get("mimo").unwrap(), &vec!["mimo-7b-rl"]);
        // meta-llama is excluded from openrouter per `^(anthropic|openai|google|deepseek|moonshotai|xiaomi)/`
        let or_models = catalog.get("openrouter").unwrap();
        assert_eq!(or_models.len(), 6);
        assert!(!or_models.iter().any(|m| m.starts_with("meta-llama/")));

        // 2. models.dev (`https://models.dev/api.json`)
        let models_dev_json = json!({
            "anthropic": {
                "models": {
                    "claude-sonnet-4-5": {"id": "claude-sonnet-4-5"}
                }
            },
            "openai": {
                "models": {
                    "gpt-4.1": {"id": "gpt-4.1"}
                }
            },
            "xiaomi": {
                "models": {
                    "mimo-7b-rl": {"id": "mimo-7b-rl"}
                }
            }
        });
        let md_catalog = parse_models_dev_catalog_by_provider(&models_dev_json);
        assert_eq!(md_catalog.get("claude").unwrap(), &vec!["claude-sonnet-4-5"]);
        assert_eq!(md_catalog.get("chatgpt").unwrap(), &vec!["gpt-4.1"]);
        assert_eq!(md_catalog.get("mimo").unwrap(), &vec!["mimo-7b-rl"]);

        // 3. LiteLLM (`model_prices_and_context_window.json`)
        let litellm_json = json!({
            "sample_spec": {"litellm_provider": "openai", "mode": "chat"},
            "claude-sonnet-4-5": {"litellm_provider": "anthropic", "mode": "chat"},
            "text-embedding-3-small": {"litellm_provider": "openai", "mode": "embedding"},
            "gpt-4.1": {"litellm_provider": "openai", "mode": "chat"},
            "gemini/gemini-2.5-pro": {"litellm_provider": "gemini", "mode": "chat"},
            "deepseek/deepseek-chat": {"litellm_provider": "deepseek", "mode": "chat"},
            "moonshot/kimi-k2-0711-preview": {"litellm_provider": "moonshot", "mode": "chat"}
        });
        let ll_catalog = parse_litellm_catalog_by_provider(&litellm_json);
        assert_eq!(ll_catalog.get("claude").unwrap(), &vec!["claude-sonnet-4-5"]);
        assert_eq!(ll_catalog.get("chatgpt").unwrap(), &vec!["gpt-4.1"]);
        assert_eq!(ll_catalog.get("gemini").unwrap(), &vec!["gemini-2.5-pro"]);
        assert_eq!(ll_catalog.get("deepseek").unwrap(), &vec!["deepseek-chat"]);
        assert_eq!(ll_catalog.get("kimi").unwrap(), &vec!["kimi-k2-0711-preview"]);
    }

    #[test]
    fn splits_streamed_think_tags_into_reasoning_and_text() {
        let mut state = ThinkStreamState::default();
        let mut text = String::new();
        let mut reasoning = String::new();
        let mut seen_text = String::new();
        let mut seen_reasoning = String::new();
        for chunk in ["<th", "ink>\nAnalyzing ", "the code carefully", "</thi", "nk>\nFinal answer!"] {
            state.push_content(
                chunk,
                true,
                &mut text,
                &mut reasoning,
                &mut |t| seen_text.push_str(t),
                &mut |r| seen_reasoning.push_str(r),
            );
        }
        state.finish(
            true,
            &mut text,
            &mut reasoning,
            &mut |t| seen_text.push_str(t),
            &mut |r| seen_reasoning.push_str(r),
        );
        assert_eq!(reasoning, "Analyzing the code carefully");
        assert_eq!(seen_reasoning, "Analyzing the code carefully");
        assert_eq!(text, "Final answer!");
        assert_eq!(seen_text, "Final answer!");
    }

    #[test]
    fn normalizes_reasoning_efforts() {
        assert_eq!(normalize_reasoning_effort("auto"), "auto");
        assert_eq!(normalize_reasoning_effort("router"), "auto");
        assert_eq!(normalize_reasoning_effort("none"), "none");
        assert_eq!(normalize_reasoning_effort("speed"), "none");
        assert_eq!(normalize_reasoning_effort("low"), "low");
        assert_eq!(normalize_reasoning_effort("medium"), "medium");
        assert_eq!(normalize_reasoning_effort("high"), "high");
        assert_eq!(normalize_reasoning_effort("max"), "max");
    }

    #[test]
    fn accumulates_streamed_text_and_tool_arguments() {
        let mut text = String::new();
        let mut reasoning = String::new();
        let mut calls: Vec<(String, String, String)> = Vec::new();
        let mut seen = String::new();
        {
            let mut on_text = |chunk: &str| seen.push_str(chunk);
            apply_delta(
                &json!({"content": "Hel"}),
                &mut text,
                &mut reasoning,
                &mut calls,
                &mut on_text,
                &mut |_| {},
            );
            apply_delta(
                &json!({"content": "lo"}),
                &mut text,
                &mut reasoning,
                &mut calls,
                &mut on_text,
                &mut |_| {},
            );
            apply_delta(
                &json!({"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "terminal", "arguments": "{\"comm"}}]}),
                &mut text,
                &mut reasoning,
                &mut calls,
                &mut on_text,
                &mut |_| {},
            );
            apply_delta(
                &json!({"tool_calls": [{"index": 0, "function": {"arguments": "and\":\"ls\"}"}}]}),
                &mut text,
                &mut reasoning,
                &mut calls,
                &mut on_text,
                &mut |_| {},
            );
        }
        assert_eq!(text, "Hello");
        assert_eq!(seen, "Hello");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, "terminal");
        assert_eq!(calls[0].2, "{\"command\":\"ls\"}");
    }

    #[test]
    fn parses_text_and_tool_calls() {
        let value = json!({"choices":[{"message":{
            "content":"ok",
            "tool_calls":[{"id":"c1","type":"function","function":{"name":"terminal","arguments":"{\"command\":\"ls\"}"}}]
        }}]});
        let completion = parse_completion(&value).unwrap();
        assert_eq!(completion.text, "ok");
        assert_eq!(completion.tool_calls.len(), 1);
        assert_eq!(completion.tool_calls[0].name, "terminal");
    }

    #[test]
    fn rejects_response_without_choices() {
        assert!(parse_completion(&json!({})).is_err());
    }

    #[test]
    fn repairs_truncated_large_write_file_json_arguments() {
        // Simulates a 25,000+ char WriteFileAction JSON argument cut mid-string at column 24545
        let big_code = "fn main() {\n    println!(\"hello world\");\n}\n".repeat(650);
        let full_json = json!({
            "path": "src/generated_large_module.rs",
            "content": big_code,
        })
        .to_string();
        assert!(full_json.len() > 24_545);
        let truncated = &full_json[..24_545];
        assert!(serde_json::from_str::<Value>(truncated).is_err());

        let repaired = repair_truncated_json_arguments(truncated);
        let parsed: Value =
            serde_json::from_str(&repaired).expect("repaired JSON must parse without EOF error");
        assert_eq!(
            parsed.get("path").and_then(Value::as_str),
            Some("src/generated_large_module.rs")
        );
        assert!(parsed
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .len()
            > 20_000);
    }

    #[test]
    fn preserves_local_model_ids_and_parses_local_models_response() {
        assert_eq!(
            normalize_wire_model_for_endpoint("http://127.0.0.1:8420/v1", "mashstar", "medium"),
            "mashstar"
        );
        assert_eq!(
            normalize_wire_model_for_endpoint(
                "http://127.0.0.1:8420/v1",
                "qwen2.5-coder:14b",
                "high"
            ),
            "qwen2.5-coder:14b"
        );
        assert_eq!(
            normalize_wire_model_for_endpoint(
                "http://192.168.1.25:8080/v1",
                "openai/gpt-oss-20b",
                "auto"
            ),
            "openai/gpt-oss-20b"
        );
        assert!(has_no_url_path("http://127.0.0.1:8420"));
        assert!(has_no_url_path("http://127.0.0.1:8420/"));
        assert!(!has_no_url_path("http://127.0.0.1:8420/v1"));

        let local_json = json!({
            "object": "list",
            "data": [
                {"id": "mashstar", "object": "model"},
                {"id": "qwen2.5-coder:14b", "object": "model"}
            ]
        });
        assert_eq!(
            parse_models_response("local", &local_json),
            vec!["mashstar", "qwen2.5-coder:14b"]
        );
    }

    #[test]
    fn local_provider_fetches_models_and_tests_connection_with_or_without_v1() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for _ in 0..5 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let (status, body) = if first_line.starts_with("GET /v1/models ") {
                    (
                        "200 OK",
                        r#"{"object":"list","data":[{"id":"mashstar","object":"model"}]}"#,
                    )
                } else if first_line.starts_with("POST /v1/chat/completions ") {
                    (
                        "200 OK",
                        r#"{"choices":[{"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}"#,
                    )
                } else {
                    ("404 Not Found", r#"{"error":{"message":"not found"}}"#)
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        // 1. Explicit OpenAI `/v1` URL (like MashStarAI `http://127.0.0.1:8420/v1`)
        let v1_url = format!("http://127.0.0.1:{port}/v1");
        let (models_v1, override_v1) =
            fetch_provider_models("local", &v1_url, "sk-local").expect("fetch /v1/models");
        assert_eq!(models_v1, vec!["mashstar"]);
        assert_eq!(override_v1, None);
        assert!(test_connection(&v1_url, "sk-local", "mashstar").is_ok());

        // 2. Bare origin URL without `/v1` (like `http://127.0.0.1:8420`) auto-discovers `/v1`
        let bare_url = format!("http://127.0.0.1:{port}");
        let (models_bare, override_bare) =
            fetch_provider_models("local", &bare_url, "sk-local").expect("fetch bare -> /v1/models");
        assert_eq!(models_bare, vec!["mashstar"]);
        assert_eq!(override_bare.as_deref(), Some(v1_url.as_str()));
        assert!(test_connection(&bare_url, "sk-local", "mashstar").is_ok());

        let _ = server.join();
    }
}
