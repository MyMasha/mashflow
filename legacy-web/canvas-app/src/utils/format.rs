//! Ports of `format-model-name.ts`, `format-time-delta.ts` and status helpers.

use std::collections::BTreeSet;

pub const FREE_MODEL_BADGE_LABEL: &str = "Free";
pub const FREE_MODEL_SUFFIX: &str = " (free)";

pub fn free_openhands_model_label(model: &str) -> Option<&'static str> {
    match model {
        "openhands/deepseek-v4-flash" => Some("OpenHands DeepSeek V4 Flash"),
        _ => None,
    }
}

pub fn is_openhands_provider_model(model: Option<&str>) -> bool {
    model.is_some_and(|m| m.starts_with("openhands/"))
}

pub fn is_free_openhands_model(model: Option<&str>, free: &BTreeSet<String>) -> bool {
    model.is_some_and(|m| !m.is_empty() && free.contains(m))
}

fn append_free_suffix(display: &str, is_free: bool) -> String {
    if is_free {
        format!("{display}{FREE_MODEL_SUFFIX}")
    } else {
        display.to_string()
    }
}

pub fn format_model_name_for_display(model: Option<&str>, free: &BTreeSet<String>) -> Option<String> {
    let m = model.filter(|m| !m.is_empty())?;
    Some(append_free_suffix(m, is_free_openhands_model(Some(m), free)))
}

pub fn format_provider_model_name_for_display(provider: Option<&str>, model: Option<&str>, free: &BTreeSet<String>) -> Option<String> {
    let m = model.filter(|m| !m.is_empty())?;
    let full = match provider.filter(|p| !p.is_empty()) {
        Some(p) => format!("{p}/{m}"),
        None => m.to_string(),
    };
    Some(append_free_suffix(m, is_free_openhands_model(Some(&full), free)))
}

pub fn format_native_model_name(model: Option<&str>, free: &BTreeSet<String>) -> Option<String> {
    let m = model.filter(|m| !m.is_empty())?;
    let is_free = is_free_openhands_model(Some(m), free);
    let last = m.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(m);
    Some(append_free_suffix(last, is_free))
}

pub fn format_model_pill_label(model: Option<&str>, free: &BTreeSet<String>) -> Option<String> {
    let m = model.filter(|m| !m.is_empty())?;
    let display = free_openhands_model_label(m).unwrap_or(m);
    Some(append_free_suffix(display, is_free_openhands_model(Some(m), free)))
}

/// `parseDateAsUTC` → epoch ms.
pub fn parse_date_as_utc(date: &str) -> f64 {
    let bytes = date.as_bytes();
    let has_offset = bytes.len() >= 6 && {
        let tail = &date[date.len() - 6..];
        let t = tail.as_bytes();
        (t[0] == b'+' || t[0] == b'-') && t[1].is_ascii_digit() && t[2].is_ascii_digit() && t[3] == b':' && t[4].is_ascii_digit() && t[5].is_ascii_digit()
    };
    let has_timezone = date.contains('Z') || has_offset;
    let s = if has_timezone { date.to_string() } else { format!("{date}Z") };
    js_sys::Date::new(&s.into()).get_time()
}

/// `formatTimeDelta(date)`.
pub fn format_time_delta(date: &str) -> String {
    let delta = js_sys::Date::now() - parse_date_as_utc(date);
    let seconds = (delta / 1000.0).floor();
    let minutes = (seconds / 60.0).floor();
    let hours = (minutes / 60.0).floor();
    let days = (hours / 24.0).floor();
    let months = (days / 30.0).floor();
    let years = (months / 12.0).floor();
    let n = |v: f64| {
        if v.is_nan() {
            "NaN".to_string()
        } else {
            format!("{}", v as i64)
        }
    };
    if seconds.is_nan() {
        return "NaNy".into();
    }
    if seconds < 60.0 {
        format!("{}s", n(seconds))
    } else if minutes < 60.0 {
        format!("{}m", n(minutes))
    } else if hours < 24.0 {
        format!("{}h", n(hours))
    } else if days < 30.0 {
        format!("{}d", n(days))
    } else if months < 12.0 {
        format!("{}mo", n(months))
    } else {
        format!("{}y", n(years))
    }
}

// ── status.ts ───────────────────────────────────────────────────────────────

pub fn is_execution_active(status: Option<&str>) -> bool {
    matches!(status, Some("idle" | "running" | "waiting_for_confirmation" | "finished"))
}

pub fn is_execution_paused(status: Option<&str>) -> bool {
    status == Some("paused")
}

pub fn is_execution_errored(status: Option<&str>) -> bool {
    matches!(status, Some("error" | "stuck"))
}

pub fn is_archived_sandbox_status(status: Option<&str>) -> bool {
    matches!(status, Some("MISSING" | "ERROR"))
}

pub fn get_task_status_i18n_key(task_status: &str) -> &'static str {
    match task_status {
        "WAITING_FOR_SANDBOX" => "COMMON$WAITING_FOR_SANDBOX",
        "SETTING_UP_GIT_HOOKS" => "STATUS$SETTING_UP_GIT_HOOKS",
        "SETTING_UP_SKILLS" => "STATUS$SETTING_UP_SKILLS",
        "READY" => "CONVERSATION$READY",
        "ERROR" => "COMMON$ERROR",
        _ => "CONVERSATION$STARTING_CONVERSATION",
    }
}
