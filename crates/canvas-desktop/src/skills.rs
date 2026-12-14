//! Prompt skills (Claude/Gemini style): built-in playbooks plus user skills
//! stored in `%APPDATA%\.MashFlow\skills`.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::store;

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
    pub builtin: bool,
    pub source: String,
    pub folder: Option<PathBuf>,
}

const BUILTIN: &[(&str, &str, &str)] = &[
    (
        "code-review",
        "Review a diff or files for correctness, security and regressions; report findings by severity with file:line.",
        "Review like a senior maintainer.\n1. Read the diff and the surrounding code, not only the changed lines.\n2. Look for: logic errors, edge cases, error handling, race conditions, resource leaks, security issues (injection, secrets, path traversal), and behavioral regressions.\n3. Check that tests cover the change; flag untested paths.\n4. Output findings ordered by severity (blocker, major, minor, nit). Each finding: file:line, what is wrong, why it matters, and a concrete fix.\n5. Do not rewrite the code unless asked; be specific and avoid generic advice.",
    ),
    (
        "debugging",
        "Systematically reproduce, isolate and fix a bug, then verify the fix.",
        "Debug methodically.\n1. Reproduce the failure and capture the exact error/stack.\n2. Read the relevant code paths before changing anything.\n3. Form one hypothesis at a time; add logging or a minimal test to confirm or reject it.\n4. Fix the root cause, not the symptom. Keep the change minimal.\n5. Re-run the reproduction and the existing tests. Report: cause, fix, verification.",
    ),
    (
        "testing",
        "Write focused automated tests that assert user-visible behavior.",
        "Write tests in Arrange/Act/Assert form.\n1. Cover the happy path, then the important edge cases (empty input, limits, errors).\n2. Assert behavior and contracts, not internal implementation details.\n3. Use clear test data and descriptive names.\n4. Avoid duplicate cases; prefer extending an existing test file when natural.\n5. Run the suite and make sure it fails before the fix and passes after it when applicable.",
    ),
    (
        "refactoring",
        "Refactor code in small safe steps while preserving behavior.",
        "Refactor safely.\n1. Ensure tests exist for the behavior you are about to change; add them if missing.\n2. Make one mechanical change at a time (rename, extract, inline, move).\n3. Keep public behavior unchanged unless explicitly requested.\n4. Run tests/build after each step.\n5. Summarize the structural change and any follow-ups.",
    ),
    (
        "documentation",
        "Write or update README, API docs and inline documentation.",
        "Write documentation for the reader.\n1. Start from what the user needs: purpose, install, quick start, configuration, examples.\n2. Show real, runnable examples; avoid filler.\n3. Document parameters, return values and failure modes for APIs.\n4. Keep structure consistent with the existing docs.\n5. Verify commands and paths actually exist.",
    ),
    (
        "security-audit",
        "Audit code for security issues: input validation, authz, secrets and unsafe execution.",
        "Security audit.\n1. Map entry points (HTTP handlers, commands, file access, deserialization).\n2. For each: is input validated and authorized? Are secrets kept out of logs and responses?\n3. Look for injection (shell, SQL, path traversal), unsafe deserialization, permissive CORS, and missing rate limits.\n4. Check dependency and credential handling.\n5. Report severity, exploit path and a concrete remediation per finding.",
    ),
    (
        "performance",
        "Measure first, find the bottleneck, then optimize without changing behavior.",
        "Optimize with evidence.\n1. Measure or profile before changing code; state the metric.\n2. Identify whether the cost is CPU, I/O, memory or rendering on the hot path.\n3. Apply the smallest fix that addresses the measured bottleneck (batching, caching, avoiding allocations, reducing work per frame).\n4. Re-measure and report before/after numbers.\n5. Do not micro-optimize cold paths.",
    ),
    (
        "frontend-design",
        "Build clean UI that follows the existing design system and stays accessible.",
        "Design and implement UI carefully.\n1. Inspect existing components and tokens; reuse them instead of inventing new styles.\n2. Establish hierarchy: spacing, type scale, contrast, consistent corner radii and borders.\n3. Make every interactive element keyboard-accessible with clear focus states and labels.\n4. Handle empty, loading and error states.\n5. Verify at different window sizes and with real content.",
    ),
    (
        "planning",
        "Break a large task into ordered, verifiable steps before implementing.",
        "Plan before coding.\n1. Restate the goal and constraints.\n2. Explore the code to find the real touch points.\n3. Produce ordered steps with the files involved and how each step is verified.\n4. Flag risky or destructive steps and ask before irreversible actions.\n5. Keep the plan updated as you learn.",
    ),
    (
        "data-analysis",
        "Explore a dataset, validate assumptions and summarize findings with numbers.",
        "Analyze data rigorously.\n1. Inspect schema, types, ranges and missing values first.\n2. State assumptions explicitly and verify them.\n3. Compute results with reproducible code; show the query or script used.\n4. Sanity-check totals and outliers.\n5. Summarize findings with concrete numbers and caveats.",
    ),
    (
        "browser",
        "Autonomous web browser & research agent: search the web with `web_search` and read/render live pages with `browse_url` (including headless JS DOM).",
        "Browse and research the web autonomously.\n1. Start with `web_search` using precise technical keywords (library name, version, exact error message or API symbol).\n2. Open the most authoritative URLs (official documentation, GitHub issues, RFCs, crates.io/npm/PyPI) using `browse_url`.\n3. If a page is a JavaScript SPA and returns little text, call `browse_url` with `\"render_js\": true` to render the DOM via the built-in MashFlow headless browser (`MashFlow.exe`).\n4. Cross-check version compatibility before applying solutions to the workspace.\n5. Always cite the exact source URLs you used when reporting findings to the user.",
    ),
];

fn detect_skill_source(path: &Path, text: &str) -> String {
    let lower = text.to_lowercase();
    if let Some(parent) = path.parent() {
        if parent.join("agents").join("openai.yaml").is_file()
            || parent.join("AGENTS.md").is_file()
            || lower.contains("codex")
        {
            return "codex".into();
        }
        if parent.join("GEMINI.md").is_file()
            || lower.contains("gemini")
            || lower.contains("antigravity")
        {
            return "gemini".into();
        }
        if parent.join("CLAUDE.md").is_file()
            || lower.contains("anthropic")
            || lower.contains("claude")
        {
            return "claude".into();
        }
    }
    let file_name = path
        .file_name()
        .map(|f| f.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if file_name == "agents.md" {
        "codex".into()
    } else if file_name == "gemini.md" {
        "gemini".into()
    } else if file_name == "claude.md" {
        "claude".into()
    } else if text.starts_with("---") {
        "claude / codex / gemini".into()
    } else {
        "custom".into()
    }
}

fn parse_user_skill(path: &Path) -> Option<Skill> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut name = path
        .file_stem()
        .and_then(|stem| {
            let s = stem.to_string_lossy().into_owned();
            if s.eq_ignore_ascii_case("skill")
                || s.eq_ignore_ascii_case("claude")
                || s.eq_ignore_ascii_case("agents")
                || s.eq_ignore_ascii_case("gemini")
            {
                path.parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            } else {
                Some(s)
            }
        })
        .unwrap_or_else(|| "skill".into());
    let mut description = String::new();
    let mut body = text.clone();
    if text.starts_with("---") {
        let mut lines = text.lines();
        let _ = lines.next();
        let mut in_multiline_desc = false;
        for line in lines {
            if line.trim() == "---" {
                body = text
                    .splitn(2, "---")
                    .nth(1)
                    .and_then(|rest| rest.split_once("---"))
                    .map(|(_, body)| body.trim_start().to_string())
                    .unwrap_or_else(|| text.clone());
                break;
            }
            if in_multiline_desc {
                if line.starts_with(' ') || line.starts_with('\t') {
                    let trimmed = line.trim().trim_matches(['"', '\'']);
                    if !trimmed.is_empty() {
                        if !description.is_empty() {
                            description.push(' ');
                        }
                        description.push_str(trimmed);
                    }
                    continue;
                } else if line.trim().is_empty() {
                    continue;
                } else {
                    in_multiline_desc = false;
                }
            }
            if let Some(value) = line.strip_prefix("name:") {
                let v = value.trim().trim_matches(['"', '\'']);
                if !v.is_empty() {
                    name = v.to_string();
                }
            } else if let Some(value) = line.strip_prefix("description:") {
                let v = value.trim().trim_matches(['"', '\'']).trim();
                if v.is_empty() || matches!(v, ">" | ">-" | ">+" | "|" | "|-" | "|+") {
                    description.clear();
                    in_multiline_desc = true;
                } else {
                    description = v.to_string();
                    in_multiline_desc = true;
                }
            }
        }
    }
    if description.is_empty() || matches!(description.trim(), ">" | ">-" | "|" | "|-") {
        description = body
            .lines()
            .map(str::trim)
            .find(|line| {
                !line.is_empty()
                    && !line.starts_with('#')
                    && !line.starts_with("```")
                    && !line.starts_with("---")
            })
            .or_else(|| body.lines().find(|line| !line.trim().is_empty()))
            .unwrap_or("")
            .trim_start_matches('#')
            .trim()
            .to_string();
    }
    let source = detect_skill_source(path, &text);
    let folder = path.parent().map(|p| p.to_path_buf());
    Some(Skill {
        name,
        description,
        body,
        builtin: false,
        source,
        folder,
    })
}

static SKILLS_CACHE: std::sync::Mutex<Option<(std::time::Instant, String, Vec<Skill>)>> =
    std::sync::Mutex::new(None);

pub fn invalidate_skills_cache() {
    if let Ok(mut guard) = SKILLS_CACHE.lock() {
        *guard = None;
    }
}

fn collect_skills_from_dir(root: &Path, source_override: Option<&str>, out: &mut Vec<Skill>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            for candidate in ["SKILL.md", "skill.md", "CLAUDE.md", "AGENTS.md", "GEMINI.md"] {
                if let Some(mut skill) = parse_user_skill(&path.join(candidate)) {
                    if let Some(src) = source_override {
                        skill.source = src.to_string();
                    }
                    if !out.iter().any(|s| s.name.eq_ignore_ascii_case(&skill.name)) {
                        out.push(skill);
                    }
                    break;
                }
            }
        } else if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if matches!(fname.as_str(), "readme.md" | "license.md" | "changelog.md") {
                continue;
            }
            if let Some(mut skill) = parse_user_skill(&path) {
                if let Some(src) = source_override {
                    skill.source = src.to_string();
                }
                if !out.iter().any(|s| s.name.eq_ignore_ascii_case(&skill.name)) {
                    out.push(skill);
                }
            }
        }
    }
}

#[cfg(test)]
pub fn load() -> Vec<Skill> {
    load_dynamic(None, &[], &[], &[])
}

/// Dynamically loads built-in skills, user skills (`%APPDATA%\.MashFlow\skills`),
/// skills bundled in enabled plugins/extensions (`plugins/*`, `extensions/*`),
/// and workspace-local skills (`.skills`, `skills`, `.claude/skills`, `.codex/skills`, `.gemini/skills`),
/// filtering out `disabled_skills`.
pub fn load_dynamic(
    workspace: Option<&Path>,
    extra_folders: &[String],
    disabled_skills: &[String],
    disabled_plugins: &[String],
) -> Vec<Skill> {
    let cache_key = format!(
        "{:?}|{:?}|{:?}",
        workspace.map(|p| p.to_string_lossy().into_owned()),
        extra_folders,
        disabled_plugins
    );
    let base_skills: Vec<Skill> = {
        let cached = SKILLS_CACHE.lock().ok().and_then(|guard| {
            guard.as_ref().and_then(|(ts, key, list)| {
                if key == &cache_key && ts.elapsed() < std::time::Duration::from_secs(4) {
                    Some(list.clone())
                } else {
                    None
                }
            })
        });
        if let Some(list) = cached {
            list
        } else {
            let loaded = load_dynamic_uncached(workspace, extra_folders, disabled_plugins);
            if let Ok(mut guard) = SKILLS_CACHE.lock() {
                *guard = Some((std::time::Instant::now(), cache_key, loaded.clone()));
            }
            loaded
        }
    };
    if disabled_skills.is_empty() {
        return base_skills;
    }
    base_skills
        .into_iter()
        .filter(|skill| {
            !disabled_skills
                .iter()
                .any(|d| d.eq_ignore_ascii_case(&skill.name))
        })
        .collect()
}

fn load_dynamic_uncached(
    workspace: Option<&Path>,
    extra_folders: &[String],
    disabled_plugins: &[String],
) -> Vec<Skill> {
    let mut skills: Vec<Skill> = BUILTIN
        .iter()
        .map(|(name, description, body)| Skill {
            name: name.to_string(),
            description: description.to_string(),
            body: body.to_string(),
            builtin: true,
            source: "built-in".into(),
            folder: None,
        })
        .collect();

    // 1. User global skills
    collect_skills_from_dir(&store::data_dir().join("skills"), None, &mut skills);

    // 2. Skills bundled inside enabled plugins & extensions
    for kind in ["plugins", "extensions"] {
        let root = store::data_dir().join(kind);
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.filter_map(Result::ok) {
                let plugin_dir = entry.path();
                if !plugin_dir.is_dir() {
                    continue;
                }
                let plugin_name = entry.file_name().to_string_lossy().to_string();
                if disabled_plugins
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(&plugin_name))
                {
                    continue;
                }
                let tag = format!("plugin:{plugin_name}");
                // Direct SKILL.md / CLAUDE.md / AGENTS.md inside the plugin root
                for candidate in ["SKILL.md", "skill.md", "CLAUDE.md", "AGENTS.md", "GEMINI.md"] {
                    if let Some(mut skill) = parse_user_skill(&plugin_dir.join(candidate)) {
                        skill.name = plugin_name.clone();
                        skill.source = tag.clone();
                        skill.folder = Some(plugin_dir.clone());
                        if let Some(existing) = skills
                            .iter_mut()
                            .find(|s| s.name.eq_ignore_ascii_case(&skill.name))
                        {
                            existing.source = tag.clone();
                            existing.folder = Some(plugin_dir.clone());
                        } else {
                            skills.push(skill);
                        }
                        break;
                    }
                }
                // Standard skill subfolders inside the plugin (.agents/skills, .claude/skills, skills, etc.)
                for sub in [
                    "skills",
                    ".skills",
                    ".agents/skills",
                    ".claude/skills",
                    ".codex/skills",
                    ".gemini/skills",
                ] {
                    let plugin_skills = plugin_dir.join(sub);
                    if plugin_skills.is_dir() {
                        collect_skills_from_dir(&plugin_skills, Some(&tag), &mut skills);
                    }
                }
            }
        }
    }

    // 3. Workspace-local skills (active workspace + extra mounted folders)
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(ws) = workspace {
        roots.push(ws.to_path_buf());
    }
    for folder in extra_folders {
        let p = PathBuf::from(folder);
        if p.is_dir() && !roots.contains(&p) {
            roots.push(p);
        }
    }
    for root in roots {
        for sub in [
            ".skills",
            "skills",
            ".agents/skills",
            ".claude/skills",
            ".codex/skills",
            ".gemini/skills",
        ] {
            let dir = root.join(sub);
            if dir.is_dir() {
                collect_skills_from_dir(&dir, Some("workspace"), &mut skills);
            }
        }
    }

    skills
}

fn sanitize_slug(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let entries = std::fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        if name_str == ".git" || name_str == "node_modules" || name_str == "target" {
            continue;
        }
        let target = dst.join(&file_name);
        if file_type.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if file_type.is_file() {
            std::fs::copy(&path, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn find_skill_entry_file(dir: &Path) -> Option<PathBuf> {
    for candidate in ["SKILL.md", "skill.md", "CLAUDE.md", "AGENTS.md", "GEMINI.md"] {
        let p = dir.join(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Imports one or multiple skills (Claude, Codex, or Gemini format) from a local directory or `.md` file.
pub fn import_from_local_path(src: &Path) -> Result<Vec<String>, String> {
    import_from_local_path_with_hint(src, None)
}

/// Imports one or multiple skills (and any bundled plugin / `.mcp.json` server) from a local directory or `.md` file,
/// using `name_hint` (such as a GitHub repository name) when a root playbook (`AGENTS.md` / `CLAUDE.md`) has no frontmatter `name:`.
pub fn import_from_local_path_with_hint(
    src: &Path,
    name_hint: Option<&str>,
) -> Result<Vec<String>, String> {
    let data = store::data_dir();
    let skills_root = data.join("skills");
    let plugins_root = data.join("plugins");
    let mcp_path = crate::mcp::McpConfig::path();
    import_into_roots(src, name_hint, &skills_root, &plugins_root, Some(&mcp_path))
}

pub fn import_into_roots(
    src: &Path,
    name_hint: Option<&str>,
    skills_root: &Path,
    plugins_root: &Path,
    mcp_config_path: Option<&Path>,
) -> Result<Vec<String>, String> {
    if !src.exists() {
        return Err(format!("Path does not exist: {}", src.display()));
    }
    std::fs::create_dir_all(skills_root).map_err(|e| e.to_string())?;
    let mut imported = Vec::new();
    let mut seen_slugs = std::collections::HashSet::new();

    if src.is_file() {
        let mut parsed = parse_user_skill(src)
            .ok_or_else(|| "Could not parse Markdown skill file.".to_string())?;
        if (parsed.name.is_empty()
            || parsed.name.eq_ignore_ascii_case("skill")
            || parsed.name.starts_with("mashflow_"))
            && name_hint.is_some()
        {
            parsed.name = name_hint.unwrap_or("imported-skill").to_string();
        }
        let slug = sanitize_slug(&parsed.name);
        let slug = if slug.is_empty() {
            "imported-skill".to_string()
        } else {
            slug
        };
        let dest_dir = skills_root.join(&slug);
        std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
        std::fs::copy(src, dest_dir.join("SKILL.md")).map_err(|e| e.to_string())?;
        imported.push(slug);
        invalidate_skills_cache();
        return Ok(imported);
    }

    let folder_fallback = name_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            src.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|n| !n.starts_with("mashflow_gh_skill_"))
        })
        .unwrap_or_else(|| "imported-skill".to_string());

    // 1. Detect if `src` is a full Plugin / MCP / Playbook bundle (e.g. `cranebeaker/coop-anything`)
    let has_mcp_or_manifest = ["mcp.json", ".mcp.json", "plugin.json"]
        .iter()
        .any(|f| src.join(f).is_file());
    let has_companion_dirs = ["playbook", "tools", "data", "games", ".agents"]
        .iter()
        .any(|d| src.join(d).is_dir());
    let is_plugin_bundle = has_mcp_or_manifest || has_companion_dirs;

    if is_plugin_bundle {
        let bundle_slug = sanitize_slug(&folder_fallback);
        let bundle_slug = if bundle_slug.is_empty() {
            "imported-plugin".to_string()
        } else {
            bundle_slug
        };
        let plugin_dest = plugins_root.join(&bundle_slug);
        copy_dir_recursive(src, &plugin_dest)?;

        // If the bundle declares MCP servers (.mcp.json / mcp.json / plugin.json), register them
        // with resolved absolute script paths inside `plugin_dest`.
        for candidate in ["mcp.json", ".mcp.json", "plugin.json"] {
            let mcp_file = plugin_dest.join(candidate);
            if let Ok(text) = std::fs::read_to_string(&mcp_file) {
                if let Ok(plugin_mcp) = crate::mcp::McpConfig::parse_flexible(&text) {
                    if !plugin_mcp.servers.is_empty() {
                        if let Some(mcp_path) = mcp_config_path {
                            let mut current_mcp = std::fs::read_to_string(mcp_path)
                                .ok()
                                .and_then(|t| crate::mcp::McpConfig::parse_flexible(&t).ok())
                                .unwrap_or_default();
                            for (srv_name, mut srv_cfg) in plugin_mcp.servers {
                                srv_cfg.resolve_relative_paths(&plugin_dest);
                                srv_cfg.enabled = false;
                                current_mcp.servers.insert(srv_name, srv_cfg);
                            }
                            if let Some(parent) = mcp_path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if let Ok(serialized) = serde_json::to_string_pretty(&current_mcp) {
                                let _ = std::fs::write(mcp_path, serialized);
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Check if `src` itself has a root skill entry file (SKILL.md / CLAUDE.md / AGENTS.md / GEMINI.md).
    // Note: Do NOT return early here — repositories like `coop-anything` have BOTH a root `AGENTS.md`
    // AND sub-skills inside `.agents/skills/*` and `.claude/skills/*`!
    let mut root_had_entry_file = false;
    if let Some(entry_file) = find_skill_entry_file(src) {
        if let Some(parsed) = parse_user_skill(&entry_file) {
            root_had_entry_file = true;
            let parent_dir_name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let raw_name = if parsed.name.is_empty()
                || parsed.name.eq_ignore_ascii_case("skill")
                || parsed.name.starts_with("mashflow_gh_skill_")
                || (!parent_dir_name.is_empty() && parsed.name == parent_dir_name)
            {
                folder_fallback.clone()
            } else {
                parsed.name.clone()
            };
            let slug = sanitize_slug(&raw_name);
            let slug = if slug.is_empty() {
                "imported-skill".to_string()
            } else {
                slug
            };
            let dest_dir = skills_root.join(&slug);
            if is_plugin_bundle {
                std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
                std::fs::copy(&entry_file, dest_dir.join("SKILL.md")).map_err(|e| e.to_string())?;
            } else {
                copy_dir_recursive(src, &dest_dir)?;
                if !dest_dir.join("SKILL.md").is_file() {
                    let _ = std::fs::copy(&entry_file, dest_dir.join("SKILL.md"));
                }
            }
            seen_slugs.insert(slug.clone());
            imported.push(slug);
        }
    }

    // 3. Scan child directories and known skill container folders (.agents/skills, .claude/skills, .codex/skills, .gemini/skills, .skills, skills)
    let mut dirs_to_scan = Vec::new();
    if !root_had_entry_file {
        dirs_to_scan.push(src.to_path_buf());
    }
    for sub in [
        ".agents/skills",
        ".agents",
        ".claude/skills",
        ".claude/commands",
        ".claude",
        ".codex/skills",
        ".codex",
        ".gemini/skills",
        ".gemini",
        ".skills",
        "skills",
    ] {
        let p = src.join(sub);
        if p.is_dir() && !dirs_to_scan.contains(&p) {
            dirs_to_scan.push(p);
        }
    }

    for scan_dir in dirs_to_scan {
        if let Ok(entries) = std::fs::read_dir(&scan_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(entry_file) = find_skill_entry_file(&path) {
                        if let Some(parsed) = parse_user_skill(&entry_file) {
                            let folder_name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| parsed.name.clone());
                            let raw_name = if parsed.name.is_empty()
                                || parsed.name.eq_ignore_ascii_case("skill")
                                || parsed.name.starts_with("mashflow_gh_skill_")
                            {
                                folder_name
                            } else {
                                parsed.name.clone()
                            };
                            let slug = sanitize_slug(&raw_name);
                            if !slug.is_empty() && seen_slugs.insert(slug.clone()) {
                                let dest_dir = skills_root.join(&slug);
                                if copy_dir_recursive(&path, &dest_dir).is_ok() {
                                    if !dest_dir.join("SKILL.md").is_file() {
                                        let _ = std::fs::copy(&entry_file, dest_dir.join("SKILL.md"));
                                    }
                                    imported.push(slug);
                                }
                            }
                        }
                    }
                } else if !root_had_entry_file
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                {
                    let fname = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    if matches!(
                        fname.as_str(),
                        "readme.md" | "license.md" | "changelog.md" | "directory.md" | "contributing.md"
                    ) {
                        continue;
                    }
                    if let Some(parsed) = parse_user_skill(&path) {
                        let slug = sanitize_slug(&parsed.name);
                        if !slug.is_empty() && seen_slugs.insert(slug.clone()) {
                            let dest_dir = skills_root.join(&slug);
                            let _ = std::fs::create_dir_all(&dest_dir);
                            if std::fs::copy(&path, dest_dir.join("SKILL.md")).is_ok() {
                                imported.push(slug);
                            }
                        }
                    }
                }
            }
        }
    }

    if imported.is_empty() {
        Err("Aucun skill (SKILL.md, CLAUDE.md, AGENTS.md, GEMINI.md) trouvé dans ce dossier.".into())
    } else {
        invalidate_skills_cache();
        Ok(imported)
    }
}

/// Imports Claude, Codex, or Gemini skills directly from a GitHub URL:
/// - Repo root: `https://github.com/owner/repo`
/// - Subfolder: `https://github.com/owner/repo/tree/branch/path/to/skill`
/// - File blob: `https://github.com/owner/repo/blob/branch/path/to/SKILL.md`
/// - Raw URL: `https://raw.githubusercontent.com/.../SKILL.md`
pub fn import_from_github(raw_url: &str) -> Result<Vec<String>, String> {
    let url = raw_url.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err("Veuillez entrer un lien GitHub.".into());
    }
    let lower_url = url.to_ascii_lowercase();
    let is_github = lower_url.starts_with("https://github.com/")
        || lower_url.starts_with("http://github.com/")
        || lower_url.starts_with("github.com/")
        || lower_url.starts_with("https://raw.githubusercontent.com/")
        || lower_url.starts_with("http://raw.githubusercontent.com/");
    if !is_github {
        return Err("Seuls les liens GitHub (github.com / raw.githubusercontent.com) sont acceptés."
            .into());
    }

    // 1. Direct raw markdown URL
    if url.contains("raw.githubusercontent.com") {
        return import_single_remote_markdown(url, None);
    }

    // 2. Parse github.com/<owner>/<repo>[/(tree|blob)/<branch>/<subpath>]
    let stripped = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("github.com/"))
        .ok_or_else(|| {
            "Lien invalide : utilisez un lien https://github.com/... ou raw.githubusercontent.com/..."
                .to_string()
        })?;

    let parts: Vec<&str> = stripped.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return Err("Lien GitHub incomplet (attendu: https://github.com/owner/repo).".into());
    }
    let owner = parts[0];
    let repo = parts[1].trim_end_matches(".git");
    if !crate::github::is_valid_full_name(&format!("{owner}/{repo}"))
        || owner.starts_with('-')
        || repo.starts_with('-')
    {
        return Err("Nom de dépôt GitHub invalide.".into());
    }
    let mut branch: Option<String> = None;
    let mut subpath = String::new();
    let mut is_blob = false;

    if parts.len() >= 4 && (parts[2] == "tree" || parts[2] == "blob") {
        is_blob = parts[2] == "blob";
        let raw_branch = parts[3];
        if raw_branch.is_empty()
            || raw_branch.starts_with('-')
            || raw_branch.starts_with('.')
            || raw_branch.contains("..")
            || raw_branch.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err("Nom de branche GitHub invalide.".into());
        }
        branch = Some(raw_branch.to_string());
        if parts.len() > 4 {
            subpath = parts[4..].join("/");
        }
    }
    if !subpath.is_empty()
        && (Path::new(&subpath).is_absolute()
            || subpath.contains(':')
            || subpath
                .split('/')
                .any(|segment| segment.is_empty() || segment == "." || segment == ".." || segment.contains('\\')))
    {
        return Err("Chemin de dépôt invalide.".into());
    }

    // Clone the repository (depth 1) into a temporary directory so full skill folders
    // (including `scripts/`, `references/`, `agents/openai.yaml`, `.agents/skills/*`, `.mcp.json`, etc.) are preserved!
    let temp_dir = std::env::temp_dir().join(format!(
        "mashflow_gh_skill_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);

    let clone_url = format!("https://github.com/{owner}/{repo}.git");
    let mut cmd = std::process::Command::new("git");
    cmd.arg("clone").arg("--depth").arg("1");
    if let Some(ref b) = branch {
        cmd.arg("--branch").arg(b);
    }
    cmd.arg("--").arg(&clone_url).arg(&temp_dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    if let Ok(output) = cmd.output() {
        if output.status.success() {
            let (target_path, hint) = if subpath.is_empty() {
                (temp_dir.clone(), Some(repo.to_string()))
            } else {
                let sub = temp_dir.join(&subpath);
                let target = if is_blob && sub.is_file() {
                    // If the blob is SKILL.md / CLAUDE.md / AGENTS.md / GEMINI.md inside a skill folder,
                    // import the parent skill folder so scripts/ & references/ are included too!
                    let fname = sub
                        .file_name()
                        .map(|n| n.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    if matches!(
                        fname.as_str(),
                        "skill.md" | "claude.md" | "agents.md" | "gemini.md"
                    ) {
                        sub.parent().map(|p| p.to_path_buf()).unwrap_or(sub)
                    } else {
                        sub
                    }
                } else {
                    sub
                };
                let sub_hint = target
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|n| !n.starts_with("mashflow_gh_skill_"))
                    .or_else(|| Some(repo.to_string()));
                (target, sub_hint)
            };
            let res = import_from_local_path_with_hint(&target_path, hint.as_deref());
            let _ = std::fs::remove_dir_all(&temp_dir);
            return res;
        }
    }
    let _ = std::fs::remove_dir_all(&temp_dir);

    // Fallback if git clone failed (e.g. branch name had slashes or git not installed):
    // Fetch directly via raw.githubusercontent.com
    let br = branch.unwrap_or_else(|| "main".to_string());
    if is_blob && !subpath.is_empty() {
        let raw = format!("https://raw.githubusercontent.com/{owner}/{repo}/{br}/{subpath}");
        let hint_name = Path::new(&subpath)
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string());
        return import_single_remote_markdown(&raw, hint_name.as_deref());
    }
    for candidate in ["SKILL.md", "skill.md", "CLAUDE.md", "AGENTS.md", "GEMINI.md"] {
        let raw = if subpath.is_empty() {
            format!("https://raw.githubusercontent.com/{owner}/{repo}/{br}/{candidate}")
        } else {
            format!("https://raw.githubusercontent.com/{owner}/{repo}/{br}/{subpath}/{candidate}")
        };
        let hint = if subpath.is_empty() {
            Some(repo)
        } else {
            Path::new(&subpath)
                .file_name()
                .and_then(|n| n.to_str())
                .or(Some(repo))
        };
        if let Ok(list) = import_single_remote_markdown(&raw, hint) {
            return Ok(list);
        }
    }

    Err("Impossible d'importer ce skill depuis GitHub. Vérifiez que le dépôt est public et contient un SKILL.md, CLAUDE.md, AGENTS.md ou GEMINI.md.".into())
}

fn import_single_remote_markdown(url: &str, name_hint: Option<&str>) -> Result<Vec<String>, String> {
    let validated = crate::tools::validate_http_url(url)?;
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "too many redirects",
                ));
            }
            if crate::tools::is_blocked_remote_url(attempt.url()) {
                return attempt.error(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "redirect to a blocked endpoint",
                ));
            }
            attempt.follow()
        }))
        .user_agent("MashFlow-Desktop/1.26")
        .build()
        .map_err(|e| format!("Client HTTP échoué : {e}"))?;
    let response = client
        .get(validated)
        .send()
        .map_err(|e| format!("Échec du téléchargement HTTP : {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Statut HTTP {} pour {url}", response.status()));
    }
    let mut text = String::new();
    response
        .take(1_048_576)
        .read_to_string(&mut text)
        .map_err(|e| format!("Lecture de la réponse échouée : {e}"))?;
    if text.trim().is_empty() {
        return Err("Le fichier distant est vide.".into());
    }
    let tmp_file = std::env::temp_dir().join(format!(
        "mashflow_remote_skill_{}.md",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::write(&tmp_file, &text).map_err(|e| e.to_string())?;
    let mut parsed = parse_user_skill(&tmp_file)
        .ok_or_else(|| "Format de skill invalide.".to_string())?;
    let _ = std::fs::remove_file(&tmp_file);
    if (parsed.name.is_empty() || parsed.name == "skill" || parsed.name.starts_with("mashflow_remote_skill"))
        && name_hint.is_some()
    {
        parsed.name = name_hint.unwrap_or("imported-skill").to_string();
    }
    let slug = sanitize_slug(&parsed.name);
    let slug = if slug.is_empty() {
        "imported-skill".to_string()
    } else {
        slug
    };
    let dest_dir = store::data_dir().join("skills").join(&slug);
    std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    std::fs::write(dest_dir.join("SKILL.md"), &text).map_err(|e| e.to_string())?;
    invalidate_skills_cache();
    Ok(vec![slug])
}

pub fn save_user_skill(name: &str, description: &str, body: &str) -> Result<(), String> {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if slug.is_empty() || !store::is_valid_id(&slug) {
        return Err("Invalid skill name.".into());
    }
    let dir = store::data_dir().join("skills").join(&slug);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let content = format!(
        "---\nname: {slug}\ndescription: {}\n---\n\n{}\n",
        description.trim().replace('\n', " "),
        body.trim()
    );
    std::fs::write(dir.join("SKILL.md"), content).map_err(|e| e.to_string())?;
    invalidate_skills_cache();
    Ok(())
}

pub fn delete_user_skill(name: &str) -> Result<(), String> {
    let slug = name.trim();
    if !store::is_valid_id(slug) {
        return Err("Invalid skill name.".into());
    }
    let mut removed_any = false;
    let root = store::data_dir().join("skills");
    let dir = root.join(slug);
    if dir.is_dir() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
        removed_any = true;
    }
    let file = root.join(format!("{slug}.md"));
    if file.is_file() {
        std::fs::remove_file(file).map_err(|e| e.to_string())?;
        removed_any = true;
    }
    // Also remove from `plugins` / `extensions` if it was installed as or inside a plugin bundle
    for kind in ["plugins", "extensions"] {
        let p_root = store::data_dir().join(kind);
        let direct_plugin = p_root.join(slug);
        if direct_plugin.is_dir() {
            let _ = std::fs::remove_dir_all(&direct_plugin);
            removed_any = true;
        }
        if let Ok(entries) = std::fs::read_dir(&p_root) {
            for entry in entries.flatten() {
                let p_dir = entry.path();
                if !p_dir.is_dir() {
                    continue;
                }
                for sub in [
                    "skills",
                    ".skills",
                    ".agents/skills",
                    ".claude/skills",
                    ".codex/skills",
                    ".gemini/skills",
                ] {
                    let sub_skill = p_dir.join(sub).join(slug);
                    if sub_skill.is_dir() {
                        let _ = std::fs::remove_dir_all(&sub_skill);
                        removed_any = true;
                    }
                }
            }
        }
    }
    if removed_any {
        invalidate_skills_cache();
        Ok(())
    } else {
        Err("Skill not found.".into())
    }
}

pub fn find<'a>(skills: &'a [Skill], name: &str) -> Option<&'a Skill> {
    skills
        .iter()
        .find(|skill| skill.name.eq_ignore_ascii_case(name.trim()))
}

pub fn prompt_section(skills: &[Skill]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "\n\nAvailable skills (playbooks). Before a task that matches one, call the `use_skill` tool with its name to load its instructions, then follow them:\n",
    );
    for skill in skills {
        text.push_str(&format!("- {}: {}\n", skill.name, skill.description));
    }
    text
}

/// Automatically detects relevant skill names from the user prompt and any router-selected skills.
pub fn match_skills_for_prompt(
    skills: &[Skill],
    user_prompt: &str,
    router_selected: &[String],
) -> Vec<String> {
    let mut matched: Vec<String> = Vec::new();
    let lower = user_prompt.to_lowercase();

    for name in router_selected {
        if let Some(s) = find(skills, name) {
            if !matched.contains(&s.name) {
                matched.push(s.name.clone());
            }
        }
    }

    // 1. Prioritize user/plugin custom skills first so installed domain skills (e.g. `coop-anything`)
    // are never crowded out by generic built-in keywords.
    for skill in skills {
        if matched.len() >= 5 {
            break;
        }
        if !skill.builtin && !matched.contains(&skill.name) {
            let name_low = skill.name.to_lowercase();
            let spaced_low = name_low.replace(['-', '_'], " ");
            if lower.contains(&name_low) || (spaced_low.len() >= 4 && lower.contains(&spaced_low)) {
                matched.push(skill.name.clone());
            }
        }
    }

    // Co-op Anything family auto-activation when the user asks about co-op / multiplayer / split-screen modding
    let coop_triggers = [
        "coop",
        "co-op",
        "multijoueur",
        "multiplayer",
        "split-screen",
        "splitscreen",
        "écran partagé",
        "ecran partage",
        "couchlink",
        "netcode",
    ];
    if coop_triggers.iter().any(|kw| lower.contains(kw)) {
        for primary in ["coop-anything", "coop-triage"] {
            if matched.len() < 5 {
                if let Some(s) = find(skills, primary) {
                    if !matched.contains(&s.name) {
                        matched.push(s.name.clone());
                    }
                }
            }
        }
        let sub_coop_map: &[(&str, &[&str])] = &[
            ("coop-networking", &["network", "réseau", "reseau", "socket", "steamnetworking", "enet", "p2p", "netcode"]),
            ("coop-reverse-engineer", &["reverse", "ghidra", "x64dbg", "hook", "minhook", "detour", "bepinex", "il2cpp"]),
            ("coop-build-from-zero", &["from zero", "de zéro", "de zero", "nouveau mod", "build mod"]),
            ("coop-console-emulator", &["emulator", "émulateur", "emulateur", "retroarch", "dolphin", "pcsx2", "rpcs3"]),
            ("coop-switch", &["switch", "ryujinx", "yuzu", "skyline", "exlaunch"]),
            ("coop-decomp-port", &["decomp", "décomp", "port pc", "recomp", "n64decomp"]),
            ("coop-sync-testing", &["desync", "désync", "sync test", "chaos", "fakeworld", "bots"]),
            ("coop-qa", &["qa", "playthrough", "test coop"]),
            ("coop-research", &["research", "directory", "existe", "existing mod"]),
            ("coop-revive", &["revive", "abandon", "fork", "reprendre"]),
            ("coop-contribute", &["contribute", "contribuer", "directory.yaml", "pull request"]),
        ];
        for (sub_skill, kws) in sub_coop_map {
            if matched.len() >= 5 {
                break;
            }
            if kws.iter().any(|k| lower.contains(k)) {
                if let Some(s) = find(skills, sub_skill) {
                    if !matched.contains(&s.name) {
                        matched.push(s.name.clone());
                    }
                }
            }
        }
    }

    // 2. Built-in skills
    let keyword_map: &[(&str, &[&str])] = &[
        (
            "security-audit",
            &["securit", "sécurit", "vuln", "exploit", "xss", "csrf", "injection", "audit"],
        ),
        (
            "code-review",
            &["review", "revue", "pr ", "diff", "check code", "vérifie le code"],
        ),
        (
            "debugging",
            &["bug", "debug", "erreur", "error", "crash", "panic", "fix", "corrige", "marche pas"],
        ),
        (
            "testing",
            &["test", "unit test", "assertion", "cargo test", "pytest", "jest"],
        ),
        (
            "refactoring",
            &["refactor", "clean up", "nettoie", "restructur", "modular"],
        ),
        (
            "frontend-design",
            &[
                "ui", "ux", "sidebar", "button", "bouton", "menu", "settings", "paramètre",
                "design", "layout", "css", "egui", "interface", "modal",
            ],
        ),
        (
            "performance",
            &["perf", "optim", "slow", "lent", "fps", "memory", "mémoire", "latence"],
        ),
        (
            "documentation",
            &["readme", "documentation", "docstring", "explique", "guide"],
        ),
        (
            "planning",
            &["plan", "architect", "roadmap", "étape", "step by step"],
        ),
        (
            "data-analysis",
            &["dataset", "csv", "sql", "stat", "analyse de données", "dataframe"],
        ),
        (
            "browser",
            &[
                "browser", "navigateur", "recherche", "search", "web", "internet", "url",
                "http://", "https://", "google", "duckduckgo", "documentation en ligne",
            ],
        ),
    ];

    for (skill_name, keywords) in keyword_map {
        if matched.len() >= 2 {
            break;
        }
        if keywords.iter().any(|kw| lower.contains(kw)) {
            if let Some(s) = find(skills, skill_name) {
                if !matched.contains(&s.name) {
                    matched.push(s.name.clone());
                }
            }
        }
    }

    matched.truncate(3);
    matched
}

/// Builds the 2-tier Adaptive Skills section (`<active_skills>` + `<available_skills_catalog>`).
pub fn adaptive_skills_section(skills: &[Skill], active_names: &[String]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let active_skills: Vec<&Skill> = skills
        .iter()
        .filter(|s| active_names.iter().any(|n| n.eq_ignore_ascii_case(&s.name)))
        .take(2)
        .collect();
    let inactive_skills: Vec<&Skill> = skills
        .iter()
        .filter(|s| !active_names.iter().any(|n| n.eq_ignore_ascii_case(&s.name)))
        .collect();

    if !active_skills.is_empty() {
        out.push_str("\n\n<active_skills>\n");
        for skill in active_skills {
            let dir_note = skill
                .folder
                .as_ref()
                .map(|p| format!("\nSkill dir: {}\n", p.display()))
                .unwrap_or_default();
            let raw_body = skill.body.trim();
            let body_cow = if raw_body.chars().count() > 1_200 {
                let snippet: String = raw_body.chars().take(1_200).collect();
                format!(
                    "{snippet}\n... [call `use_skill` with name=\"{}\" for full playbook]",
                    skill.name
                )
            } else {
                raw_body.to_string()
            };
            out.push_str(&format!(
                "### Skill: {} ({}){}\n{}\n",
                skill.name, skill.description, dir_note, body_cow
            ));
        }
        out.push_str("</active_skills>");
    }

    if !inactive_skills.is_empty() {
        let names: Vec<String> = inactive_skills
            .iter()
            .take(30)
            .map(|s| format!("`{}`", s.name))
            .collect();
        out.push_str(&format!(
            "\n\n<available_skills_catalog>\nOther skills (`use_skill` if needed): {}\n</available_skills_catalog>",
            names.join(", ")
        ));
    }

    out
}

pub fn tool_definition(skills: &[Skill]) -> Value {
    let mut name_prop = json!({
        "type": "string",
        "description": "Skill name from <available_skills_catalog>",
    });
    if skills.len() <= 20 {
        name_prop["enum"] = json!(skills.iter().map(|skill| skill.name.clone()).collect::<Vec<_>>());
    }
    json!({
        "type": "function",
        "function": {
            "name": "use_skill",
            "description": "Load full instructions of a skill playbook.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": name_prop
                },
                "required": ["name"],
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_skills_are_available() {
        let skills = load();
        assert!(skills.iter().any(|skill| skill.name == "code-review"));
        assert!(skills.iter().any(|skill| skill.name == "debugging"));
        assert!(find(&skills, "Code-Review").is_some());
        assert!(find(&skills, "missing").is_none());
    }

    #[test]
    fn imports_hybrid_repo_with_root_agents_subskills_and_mcp() {
        let base = std::env::temp_dir().join(format!(
            "mashflow_test_coop_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let repo_dir = base.join("mashflow_gh_skill_12345");
        let skills_out = base.join("skills");
        let plugins_out = base.join("plugins");
        let mcp_file = base.join("mcp.json");

        std::fs::create_dir_all(repo_dir.join(".agents/skills/coop-triage")).unwrap();
        std::fs::create_dir_all(repo_dir.join(".agents/skills/coop-networking")).unwrap();
        std::fs::create_dir_all(repo_dir.join(".claude/skills/coop-triage")).unwrap();
        std::fs::create_dir_all(repo_dir.join("playbook")).unwrap();
        std::fs::create_dir_all(repo_dir.join("tools/mcp")).unwrap();

        std::fs::write(
            repo_dir.join("AGENTS.md"),
            "# Co-op Anything — Agent Instructions\nShared knowledge for making single-player games co-op.\n",
        )
        .unwrap();
        std::fs::write(
            repo_dir.join(".agents/skills/coop-triage/SKILL.md"),
            "---\nname: coop-triage\ndescription: Pick the right co-op route.\n---\n# Triage\n",
        )
        .unwrap();
        std::fs::write(
            repo_dir.join(".claude/skills/coop-triage/SKILL.md"),
            "---\nname: coop-triage\ndescription: Pick the right co-op route.\n---\n# Triage\n",
        )
        .unwrap();
        std::fs::write(
            repo_dir.join(".agents/skills/coop-networking/SKILL.md"),
            "---\nname: coop-networking\ndescription: Add networking to a single-player game.\n---\n# Networking\n",
        )
        .unwrap();
        std::fs::write(repo_dir.join("tools/mcp/coop_mcp.py"), "print('ok')\n").unwrap();
        std::fs::write(
            repo_dir.join(".mcp.json"),
            r#"{"mcpServers":{"coop-anything":{"command":"python","args":["tools/mcp/coop_mcp.py"]}}}"#,
        )
        .unwrap();

        let imported = import_into_roots(
            &repo_dir,
            Some("coop-anything"),
            &skills_out,
            &plugins_out,
            Some(&mcp_file),
        )
        .expect("import hybrid repo");

        assert!(imported.contains(&"coop-anything".to_string()));
        assert!(imported.contains(&"coop-triage".to_string()));
        assert!(imported.contains(&"coop-networking".to_string()));
        assert_eq!(imported.len(), 3);
        assert!(plugins_out.join("coop-anything/tools/mcp/coop_mcp.py").is_file());

        let mcp_text = std::fs::read_to_string(&mcp_file).expect("mcp.json written");
        let parsed_mcp = crate::mcp::McpConfig::parse_flexible(&mcp_text).expect("valid mcp.json");
        let srv = parsed_mcp.servers.get("coop-anything").expect("coop-anything server");
        assert_eq!(srv.command, "python");
        assert!(srv.args[0].ends_with("coop_mcp.py"));
        assert!(std::path::Path::new(&srv.args[0]).is_absolute());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn copy_dir_recursive_ignores_symlinks() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!(
            "mashflow_test_symlink_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let src = base.join("src");
        let dst = base.join("dst");
        let outside = base.join("secret.txt");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(&outside, "TOP_SECRET_DATA").unwrap();
        std::fs::write(src.join("SKILL.md"), "# Safe Skill\n").unwrap();
        symlink(&outside, src.join("leaked.txt")).unwrap();

        copy_dir_recursive(&src, &dst).expect("copy_dir_recursive");
        assert!(dst.join("SKILL.md").is_file());
        assert!(
            !dst.join("leaked.txt").exists(),
            "symlink must not be copied into destination"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn import_single_remote_markdown_rejects_blocked_urls() {
        assert!(import_single_remote_markdown("http://169.254.169.254/latest/meta-data/", None).is_err());
        assert!(import_single_remote_markdown("file:///etc/passwd", None).is_err());
    }
}
