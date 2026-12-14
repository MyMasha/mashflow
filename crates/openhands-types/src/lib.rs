pub mod color_themes;

use std::fmt;
use std::ops::Deref;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

// ── UTF-8 Safe Slicing & Middle-Out Truncation (Improvements 15 & 70) ────────

/// Finds the largest valid UTF-8 char boundary `<= index`.
#[must_use]
pub fn floor_char_boundary_idx(s: &str, index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    let mut i = index;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Finds the smallest valid UTF-8 char boundary `>= index`.
#[must_use]
pub fn ceil_char_boundary_idx(s: &str, index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    let mut i = index;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// Safely slices `s[start..end]` by clamping to valid UTF-8 boundaries without ever panicking.
#[must_use]
pub fn safe_slice(s: &str, start: usize, end: usize) -> &str {
    let safe_start = ceil_char_boundary_idx(s, start.min(s.len()));
    let safe_end = floor_char_boundary_idx(s, end.min(s.len()));
    if safe_start >= safe_end {
        ""
    } else {
        &s[safe_start..safe_end]
    }
}

/// Safely returns at most `max_bytes` from the start of `s` at a valid UTF-8 boundary.
#[must_use]
pub fn safe_prefix(s: &str, max_bytes: usize) -> &str {
    let end = floor_char_boundary_idx(s, max_bytes);
    &s[..end]
}

/// Safely returns the suffix starting at `start_byte` (rounded up to a valid UTF-8 boundary).
#[must_use]
pub fn safe_suffix(s: &str, start_byte: usize) -> &str {
    let start = ceil_char_boundary_idx(s, start_byte);
    &s[start..]
}

/// Middle-out truncation (Improvement 15): preserves the first 40% (`head_bytes`) and last 60%
/// (`tail_bytes`) of tool/compiler outputs so both the command header and the final exit error/summary
/// remain intact in the LLM context window.
#[must_use]
pub fn truncate_middle_out(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    if max_bytes < 64 {
        return format!("{}…", safe_prefix(s, max_bytes));
    }
    let head_budget = (max_bytes * 2) / 5;
    let tail_budget = max_bytes.saturating_sub(head_budget);
    let head_end = floor_char_boundary_idx(s, head_budget);
    let tail_start = ceil_char_boundary_idx(s, s.len().saturating_sub(tail_budget));
    if head_end >= tail_start {
        return safe_prefix(s, max_bytes).to_string();
    }
    let omitted_bytes = tail_start.saturating_sub(head_end);
    let omitted_lines = s[head_end..tail_start].lines().count();
    format!(
        "{}\n\n... [{} lignes / {} octets omis au milieu] ...\n\n{}",
        &s[..head_end],
        omitted_lines,
        omitted_bytes,
        &s[tail_start..]
    )
}

// ── Strong Domain Newtypes backed by Arc<str> (Improvements 27 & 63) ─────────

macro_rules! define_arc_id {
    ($name:ident) => {
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Arc<str>);

        impl $name {
            #[must_use]
            pub fn new(raw: impl AsRef<str>) -> Self {
                Self(Arc::from(raw.as_ref()))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[must_use]
            pub fn is_empty(&self) -> bool {
                self.0.is_empty()
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self(Arc::from(""))
            }
        }

        impl Deref for $name {
            type Target = str;
            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self::new(s)
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(Arc::from(s))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({:?})", stringify!($name), &self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = String::deserialize(deserializer)?;
                Ok(Self::from(s))
            }
        }
    };
}

define_arc_id!(ConversationId);
define_arc_id!(EventId);
define_arc_id!(ToolCallId);
define_arc_id!(SubagentId);
define_arc_id!(ModelId);

// ── SecretApiKey with Zeroize-on-Drop & Redacted Debug (Improvement 64) ──────

/// Wrapper around sensitive API keys and OAuth/GitHub tokens that automatically zeroes its
/// heap memory on `Drop` and never prints its raw contents in `Debug` or `Display`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretApiKey(String);

impl SecretApiKey {
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl Drop for SecretApiKey {
    fn drop(&mut self) {
        // Zeroize the underlying buffer bytes with volatile writes + compiler fence
        // so the optimizer cannot eliminate the zeroization via Dead Store Elimination.
        // SAFETY: Filling with 0x00 ASCII NUL bytes preserves valid UTF-8 invariants.
        unsafe {
            for byte in self.0.as_bytes_mut() {
                std::ptr::write_volatile(byte as *mut u8, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

impl fmt::Debug for SecretApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("SecretApiKey(<empty>)")
        } else {
            f.write_str("SecretApiKey([REDACTED])")
        }
    }
}

impl fmt::Display for SecretApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("")
        } else {
            f.write_str("[REDACTED]")
        }
    }
}

impl Serialize for SecretApiKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for SecretApiKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self(s))
    }
}

// ── Automatic Secret Redactor for Logs & Tool Outputs (Improvement 90) ───────

const KNOWN_SECRET_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "sk-ant-",
    "sk-proj-",
    "sk-or-",
    "sk-",
    "ya29.",
    "GOCSPX-",
    "AIzaSy",
    "xoxb-",
    "xoxp-",
];

/// Masks sensitive tokens (GitHub PATs, OpenAI/Anthropic keys, Google OAuth secrets, PEM keys,
/// and any caller-supplied secret literals) in log lines or tool outputs.
#[must_use]
pub fn redact_secrets(input: &str, extra_secrets: &[&str]) -> String {
    let mut out = input.to_string();
    for secret in extra_secrets {
        let trimmed = secret.trim();
        if trimmed.len() >= 8 && out.contains(trimmed) {
            out = out.replace(trimmed, "[REDACTED_SECRET]");
        }
    }
    for prefix in KNOWN_SECRET_PREFIXES {
        let min_suffix_len = if *prefix == "sk-" { 16 } else { 6 };
        let allow_dots = *prefix == "ya29.";
        let mut search_from = 0;
        while let Some(rel_idx) = out[search_from..].find(prefix) {
            let start = search_from + rel_idx;
            let after_prefix = start + prefix.len();
            // Prevent false positives when a short prefix like `sk-` appears mid-word (e.g. `task-...`, `disk-...`).
            let preceded_by_word = out[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if preceded_by_word {
                search_from = after_prefix;
                continue;
            }
            let mut token_end = out[after_prefix..]
                .find(|c: char| {
                    !c.is_ascii_alphanumeric()
                        && c != '_'
                        && c != '-'
                        && !(allow_dots && c == '.')
                })
                .map_or(out.len(), |i| after_prefix + i);
            while allow_dots && token_end > after_prefix && out.as_bytes()[token_end - 1] == b'.' {
                token_end -= 1;
            }
            if token_end.saturating_sub(after_prefix) >= min_suffix_len {
                let replacement = format!("{prefix}[REDACTED]");
                out.replace_range(start..token_end, &replacement);
                search_from = start + replacement.len();
            } else {
                search_from = after_prefix;
            }
        }
    }
    out
}

// ── Structured Error Hierarchy (Improvement 61) & FFI Guard (Improvement 32) ──

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LlmError {
    RateLimited {
        provider: String,
        retry_after: Option<Duration>,
        message: String,
    },
    ContextLengthExceeded {
        provider: String,
        message: String,
    },
    AuthenticationFailed {
        provider: String,
        message: String,
    },
    StreamInterrupted {
        partial_text: String,
        reason: String,
    },
    ToolArgumentsTruncated {
        tool_name: String,
        raw_json: String,
        finish_reason: Option<String>,
    },
    Network {
        message: String,
    },
    Protocol {
        message: String,
    },
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RateLimited {
                provider,
                retry_after,
                message,
            } => {
                if let Some(d) = retry_after {
                    write!(f, "[{provider}] Rate limited (retry after {}s): {message}", d.as_secs())
                } else {
                    write!(f, "[{provider}] Rate limited: {message}")
                }
            }
            Self::ContextLengthExceeded { provider, message } => {
                write!(f, "[{provider}] Context window exceeded: {message}")
            }
            Self::AuthenticationFailed { provider, message } => {
                write!(f, "[{provider}] Authentication failed: {message}")
            }
            Self::StreamInterrupted { reason, .. } => {
                write!(f, "LLM stream interrupted: {reason}")
            }
            Self::ToolArgumentsTruncated {
                tool_name,
                finish_reason,
                ..
            } => {
                write!(
                    f,
                    "Tool '{tool_name}' arguments JSON was truncated or malformed (finish_reason={:?})",
                    finish_reason.as_deref().unwrap_or("unknown")
                )
            }
            Self::Network { message } => write!(f, "Network error: {message}"),
            Self::Protocol { message } => write!(f, "Protocol error: {message}"),
        }
    }
}

impl std::error::Error for LlmError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    SchemaValidation { tool_name: String, details: String },
    SandboxViolation { tool_name: String, reason: String },
    UntrustedWorkspaceExtension { path: String },
    SsrfBlocked { url: String, reason: String },
    Timeout { tool_name: String, elapsed_secs: u64 },
    ExecutionFailed { tool_name: String, message: String },
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SchemaValidation { tool_name, details } => {
                write!(f, "Schema validation failed for tool '{tool_name}': {details}")
            }
            Self::SandboxViolation { tool_name, reason } => {
                write!(f, "Sandbox policy blocked tool '{tool_name}': {reason}")
            }
            Self::UntrustedWorkspaceExtension { path } => {
                write!(f, "Workspace configuration '{path}' is not yet trusted by the user")
            }
            Self::SsrfBlocked { url, reason } => {
                write!(f, "SSRF protection blocked URL '{url}': {reason}")
            }
            Self::Timeout {
                tool_name,
                elapsed_secs,
            } => {
                write!(f, "Tool '{tool_name}' timed out after {elapsed_secs}s")
            }
            Self::ExecutionFailed { tool_name, message } => {
                write!(f, "Tool '{tool_name}' failed: {message}")
            }
        }
    }
}

impl std::error::Error for ToolError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FfiError {
    PanicCaught { message: String },
    InvalidArgument { details: String },
    EngineError { details: String },
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PanicCaught { message } => write!(f, "FFI boundary caught Rust panic: {message}"),
            Self::InvalidArgument { details } => write!(f, "Invalid FFI argument: {details}"),
            Self::EngineError { details } => write!(f, "Engine error: {details}"),
        }
    }
}

impl std::error::Error for FfiError {}

/// Wraps any FFI / JNI / UniFFI entry point with `std::panic::catch_unwind` (Improvement 32)
/// so a Rust panic never crosses the C/JNI ABI boundary or crashes the mobile host app.
///
/// # Errors
/// Returns `FfiError::PanicCaught` if `op` panics, or the `FfiError` returned by `op`.
pub fn ffi_catch_unwind<F, T>(op: F) -> Result<T, FfiError>
where
    F: FnOnce() -> Result<T, FfiError>,
{
    match catch_unwind(AssertUnwindSafe(op)) {
        Ok(res) => res,
        Err(payload) => {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic payload".to_string()
            };
            Err(FfiError::PanicCaught { message: msg })
        }
    }
}

#[cfg(test)]
mod foundation_tests {
    use super::*;

    #[test]
    fn utf8_safe_slicing_never_panics_on_multibyte_boundaries() {
        let s = "éà🔥🚀こんにちは";
        for start in 0..=s.len() + 3 {
            for end in 0..=s.len() + 3 {
                let sliced = safe_slice(s, start, end);
                assert!(s.contains(sliced));
            }
            let pref = safe_prefix(s, start);
            assert!(s.starts_with(pref));
            let suff = safe_suffix(s, start);
            assert!(s.ends_with(suff));
        }
    }

    #[test]
    fn middle_out_truncation_preserves_head_and_tail() {
        let input = format!("HEADER_LINE\n{}\nFOOTER_EXIT_CODE_1", "middle_line\n".repeat(100));
        let truncated = truncate_middle_out(&input, 200);
        assert!(truncated.starts_with("HEADER_LINE"));
        assert!(truncated.ends_with("FOOTER_EXIT_CODE_1"));
        assert!(truncated.contains("omis au milieu"));
    }

    #[test]
    fn secret_api_key_redacts_debug_and_display() {
        let key = SecretApiKey::new("ghp_1234567890abcdefghijklmnopqrstuvwxyz");
        assert_eq!(format!("{key:?}"), "SecretApiKey([REDACTED])");
        assert_eq!(format!("{key}"), "[REDACTED]");
        assert_eq!(key.expose_secret(), "ghp_1234567890abcdefghijklmnopqrstuvwxyz");
    }

    #[test]
    fn redact_secrets_masks_known_patterns_and_custom_keys() {
        let raw = "Auth token=ghp_1234567890abcdefghijklmnopqrstuvwxyz and custom=my_super_secret_key_99";
        let scrubbed = redact_secrets(raw, &["my_super_secret_key_99"]);
        assert!(!scrubbed.contains("1234567890abcdefghijklmnopqrstuvwxyz"));
        assert!(!scrubbed.contains("my_super_secret_key_99"));
        assert!(scrubbed.contains("ghp_[REDACTED]"));
        assert!(scrubbed.contains("[REDACTED_SECRET]"));
    }

    #[test]
    fn redact_secrets_masks_sk_openrouter_and_ya29_without_trivial_false_positives() {
        let raw = "openai=sk-1234567890abcdef1234567890 openrouter=sk-or-v1-abcdef1234567890 google=ya29.a0AfH6SMBx1234567890.xyz. short=sk-local word=task-1234567890abcdef123456";
        let scrubbed = redact_secrets(raw, &[]);
        assert!(scrubbed.contains("openai=sk-[REDACTED]"), "got: {scrubbed}");
        assert!(scrubbed.contains("openrouter=sk-or-[REDACTED]"), "got: {scrubbed}");
        assert!(scrubbed.contains("google=ya29.[REDACTED]."), "got: {scrubbed}");
        assert!(!scrubbed.contains("a0AfH6SMBx1234567890"));
        assert!(scrubbed.contains("short=sk-local"), "short sk-local must not be redacted: {scrubbed}");
        assert!(
            scrubbed.contains("word=task-1234567890abcdef123456"),
            "mid-word sk- must not be redacted: {scrubbed}"
        );
    }

    #[test]
    fn ffi_catch_unwind_converts_panic_into_error() {
        let res: Result<i32, FfiError> = ffi_catch_unwind(|| {
            panic!("simulated index out of bounds");
        });
        assert!(matches!(res, Err(FfiError::PanicCaught { .. })));
    }
}
