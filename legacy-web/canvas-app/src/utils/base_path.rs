//! Port of `src/utils/base-path.ts`.

use crate::utils::window_global;

const BASE_PATH_WINDOW_KEY: &str = "__AGENT_CANVAS_BASE_PATH__";

fn normalize_base_path(value: Option<&str>) -> String {
    let raw = value.map(str::trim).unwrap_or("");
    if raw.is_empty() || raw == "/" {
        return String::new();
    }
    let with_leading = if raw.starts_with('/') {
        raw.to_string()
    } else {
        format!("/{raw}")
    };
    with_leading.trim_end_matches('/').to_string()
}

pub fn get_agent_canvas_base_path() -> String {
    normalize_base_path(window_global::string(BASE_PATH_WINDOW_KEY).as_deref())
}

/// Whether `path` carries its own origin (absolute or protocol-relative URL).
fn has_own_origin(path: &str) -> bool {
    if path.starts_with("//") {
        return true;
    }
    let mut chars = path.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || c == '+' || c == '.' || c == '-') {
            return false;
        }
    }
    false
}

pub fn build_agent_canvas_path(path: &str) -> String {
    if has_own_origin(path) {
        return path.to_string();
    }
    let normalized = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let base = get_agent_canvas_base_path();
    if base.is_empty() {
        normalized
    } else {
        format!("{base}{normalized}")
    }
}

fn resolve_origin(origin: Option<&str>) -> String {
    match origin {
        Some(o) => o.trim_end_matches('/').to_string(),
        None => web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .unwrap_or_default(),
    }
}

fn strip_base_path(origin: &str) -> String {
    let base = get_agent_canvas_base_path();
    if base.is_empty() || !origin.ends_with(&base) {
        return origin.to_string();
    }
    origin[..origin.len() - base.len()].to_string()
}

pub fn get_agent_canvas_base_url(origin: Option<&str>) -> String {
    format!(
        "{}{}",
        strip_base_path(&resolve_origin(origin)),
        get_agent_canvas_base_path()
    )
}

pub fn build_agent_canvas_url(path: &str, origin: Option<&str>) -> String {
    if has_own_origin(path) {
        return path.to_string();
    }
    let root = strip_base_path(&resolve_origin(origin));
    if root.is_empty() {
        return build_agent_canvas_path(path);
    }
    format!("{root}{}", build_agent_canvas_path(path))
}
