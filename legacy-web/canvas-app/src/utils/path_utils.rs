//! Port of `src/utils/path-utils.ts`.

use std::sync::OnceLock;

use regex_lite::Regex;

use crate::api::agent_server_config::DEFAULT_WORKING_DIR;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap())
}

pub fn strip_workspace_prefix(path: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    match re(&R, r"^/workspace/[^/]+/(.*)$").captures(path) {
        Some(c) => c[1].to_string(),
        None => path.to_string(),
    }
}

fn normalize_workspace_root(root: &str) -> String {
    let trimmed = root.trim().replace('\\', "/");
    let trimmed = trimmed.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    static DRIVE: OnceLock<Regex> = OnceLock::new();
    if trimmed.starts_with('/') || re(&DRIVE, r"^[A-Za-z]:(/|$)").is_match(trimmed) {
        return trimmed.to_string();
    }
    format!("/{trimmed}")
}

fn strip_line_suffix(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r":(\d+)(-\d+)?$").replace(s, "").to_string()
}

fn strip_dot_slash(s: &str) -> String {
    s.strip_prefix("./").unwrap_or(s).to_string()
}

pub fn to_files_tab_path(path: &str, working_dir: Option<&str>) -> String {
    let result = path.trim().replace('\\', "/");
    if result.is_empty() {
        return String::new();
    }
    let result = strip_line_suffix(&result);
    let roots: Vec<&str> = [working_dir, Some(DEFAULT_WORKING_DIR)]
        .into_iter()
        .flatten()
        .filter(|v| !v.trim().is_empty())
        .collect();
    for root in roots {
        let normalized = normalize_workspace_root(root);
        if normalized.is_empty() {
            continue;
        }
        if result == normalized {
            return String::new();
        }
        if let Some(rest) = result.strip_prefix(&format!("{normalized}/")) {
            return rest.to_string();
        }
    }
    if !result.starts_with('/') {
        return strip_dot_slash(&result);
    }
    strip_dot_slash(&strip_workspace_prefix(&result))
}

pub fn looks_like_workspace_file_path(text: &str) -> bool {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.chars().any(char::is_whitespace)
        || lower.starts_with("http://")
        || lower.starts_with("https://")
    {
        return false;
    }
    let path = strip_dot_slash(&trimmed.replace('\\', "/"));
    let path = strip_line_suffix(&path);
    static MIME: OnceLock<Regex> = OnceLock::new();
    if re(&MIME, r"(?i)^(application|audio|image|text|video|font|multipart|message|model)/[\w.+-]+$").is_match(&path) {
        return false;
    }
    static VERSION: OnceLock<Regex> = OnceLock::new();
    if re(&VERSION, r"(?i)^v?\d+(\.\d+){1,3}([-+][\w.]+)?$").is_match(&path) {
        return false;
    }
    let last = if path.contains('/') {
        path.rsplit('/').next().unwrap_or("").to_string()
    } else {
        path.clone()
    };
    static EXT: OnceLock<Regex> = OnceLock::new();
    re(
        &EXT,
        r"(?i)\.(md|txt|ts|tsx|js|jsx|mjs|cjs|py|json|html?|css|scss|ya?ml|toml|rs|go|java|kt|swift|c|cc|cpp|h|hpp|sh|bash|zsh|sql|xml|svg|pdf|env|rb|php|vue|svelte|lock|ini|cfg|docx?|xlsx?|pptx?|odt|rtf)$",
    )
    .is_match(&last)
}

pub fn get_path_basename(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = trimmed.trim_end_matches(['/', '\\']);
    static DRIVE: OnceLock<Regex> = OnceLock::new();
    if normalized.is_empty() || re(&DRIVE, r"^[A-Za-z]:$").is_match(normalized) {
        return String::new();
    }
    match normalized.rfind(['/', '\\']) {
        Some(i) => normalized[i + 1..].to_string(),
        None => normalized.to_string(),
    }
}
