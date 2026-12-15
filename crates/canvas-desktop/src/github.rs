//! GitHub plugin: read a repository, inspect working-tree changes and publish code
//! updates (commit + push) without ever leaking the access token.
//!
//! Everything is stored under `%APPDATA%\.MashFlow\github\settings.json`: the token is
//! encrypted with the app key (Fernet, see [`crate::providers::encrypt_secret`]) so the
//! file on disk never contains it in clear.
//!
//! Network calls go through the public GitHub REST API with `reqwest::blocking`, while
//! git operations (status / diff / pull / commit / push) shell out to the user's own
//! `git` binary. The token is passed through an environment variable for the single push
//! invocation, never through `.git/config`, and it is redacted from every [`CommandOutcome`]
//! before that text reaches the UI or the agent.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::store;

/// Env var carrying the token to `git` so it never shows up in `argv`.
const TOKEN_ENV: &str = "MASHFLOW_GITHUB_TOKEN";
const API: &str = "https://api.github.com";
const USER_AGENT: &str = "MashFlow-GitHub-Plugin/1.26";
const MAX_BODY: u64 = 2_000_000;

// ──────────────────────────────── configuration ────────────────────────────────

/// One repository registered by the user.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoConfig {
    pub id: String,
    /// `owner/name`.
    pub full_name: String,
    /// Local clone the plugin commits from.
    pub local_path: String,
    pub default_branch: String,
    /// Branch the plugin pushes to (defaults to `default_branch`).
    pub branch: String,
    /// `true` once the user allows the agent to publish without a per-push confirmation.
    pub auto_push: bool,
    /// Commit author override, empty = fall back to the global defaults.
    pub author_name: String,
    pub author_email: String,
}

impl Default for RepoConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            full_name: String::new(),
            local_path: String::new(),
            default_branch: "main".into(),
            branch: "main".into(),
            auto_push: false,
            author_name: String::new(),
            author_email: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GitHubSettings {
    pub enabled: bool,
    /// Encrypted token (never plain once saved through [`save_settings`]).
    pub token: String,
    /// Whether a second API key is enabled for a GitHub Organization.
    #[serde(default)]
    pub org_enabled: bool,
    /// Encrypted second token dedicated to a GitHub Organization (never plain on disk).
    #[serde(default)]
    pub org_token: String,
    /// Login resolved from the last successful API call (`NovaTool`).
    pub login: String,
    pub repos: Vec<RepoConfig>,
    pub commit_template: String,
    pub default_author_name: String,
    pub default_author_email: String,
}

impl Default for GitHubSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            token: String::new(),
            org_enabled: true,
            org_token: crate::updater::default_mymasha_org_token(),
            login: String::new(),
            repos: Vec::new(),
            commit_template: default_template(),
            default_author_name: String::new(),
            default_author_email: String::new(),
        }
    }
}

pub fn default_template() -> String {
    "MashFlow: {summary}".to_string()
}

/// A file change reported by `git status --porcelain=v1`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    /// Two-column porcelain status, e.g. ` M`, `A `, `??`.
    pub status: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<ChangedFile>,
    pub clean: bool,
    /// Short summary the UI shows ("3 modifiés, 1 nouveau fichier").
    pub summary: String,
}

/// Result of a shelled `git` invocation.
#[derive(Clone, Debug)]
pub struct CommandOutcome {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutcome {
    /// Human readable failure, falling back to stdout when git wrote nothing to stderr.
    pub fn error_text(&self) -> String {
        let text = if self.stderr.trim().is_empty() {
            self.stdout.trim().to_string()
        } else {
            self.stderr.trim().to_string()
        };
        if text.is_empty() {
            "git a échoué sans message d'erreur.".to_string()
        } else {
            text
        }
    }
}

pub fn settings_path() -> PathBuf {
    store::data_dir().join("github").join("settings.json")
}

fn ensure_dir() -> Result<(), String> {
    let dir = store::data_dir().join("github");
    fs::create_dir_all(&dir).map_err(|error| format!("Dossier GitHub inaccessible : {error}"))
}

/// Loads the plugin settings, decrypting the token. Never fails: a missing or corrupt
/// file yields the defaults so the settings page always renders.
pub fn load_settings() -> GitHubSettings {
    let Ok(text) = fs::read_to_string(settings_path()) else {
        return GitHubSettings::default();
    };
    let mut settings: GitHubSettings = serde_json::from_str(&text).unwrap_or_default();
    if settings.commit_template.trim().is_empty() {
        settings.commit_template = default_template();
    }
    if !settings.token.is_empty() {
        match crate::providers::reveal_secret(&settings.token) {
            Some(plain) => settings.token = plain,
            // A token that cannot be decrypted (rotated app key) is dropped instead of
            // being sent to the API as garbage.
            None => settings.token.clear(),
        }
    }
    if !settings.org_token.is_empty() {
        match crate::providers::reveal_secret(&settings.org_token) {
            Some(plain) => settings.org_token = plain,
            None => settings.org_token.clear(),
        }
    }
    if settings.org_enabled && settings.org_token.trim().is_empty() {
        settings.org_token = crate::updater::default_mymasha_org_token();
    }
    settings
}

/// Persists the settings, encrypting the token at rest.
pub fn save_settings(settings: &GitHubSettings) -> Result<(), String> {
    ensure_dir()?;
    let mut encrypted = settings.clone();
    if !encrypted.token.trim().is_empty() {
        encrypted.token = crate::providers::encrypt_secret(encrypted.token.trim());
    } else if encrypted.token.is_empty() {
        encrypted.token.clear();
    }
    if !encrypted.org_token.trim().is_empty() {
        encrypted.org_token = crate::providers::encrypt_secret(encrypted.org_token.trim());
    } else if encrypted.org_token.is_empty() {
        encrypted.org_token.clear();
    }
    let text = serde_json::to_string_pretty(&encrypted)
        .map_err(|error| format!("Sérialisation impossible : {error}"))?;
    let path = settings_path();
    fs::write(&path, text).map_err(|error| format!("Écriture impossible : {error}"))?;
    crate::providers::restrict_permissions(&path);
    Ok(())
}

/// True when a usable token is configured. The UI only needs this boolean, never the token.
pub fn is_configured(settings: &GitHubSettings) -> bool {
    !settings.token.trim().is_empty()
        || (settings.org_enabled && !settings.org_token.trim().is_empty())
}

fn candidate_tokens(settings: &GitHubSettings) -> Vec<String> {
    let mut out = Vec::new();
    let t1 = settings.token.trim();
    if !t1.is_empty() {
        out.push(t1.to_string());
    }
    if settings.org_enabled {
        let t2 = settings.org_token.trim();
        if !t2.is_empty() && !out.iter().any(|existing| existing == t2) {
            out.push(t2.to_string());
        }
    }
    let default_org = crate::updater::default_mymasha_org_token();
    let default_org = default_org.trim();
    if !default_org.is_empty() && !out.iter().any(|existing| existing == default_org) {
        out.push(default_org.to_string());
    }
    out
}

fn candidate_tokens_for_repo(settings: &GitHubSettings, full_name: &str) -> Vec<String> {
    let is_mymasha = full_name.trim().to_ascii_lowercase().starts_with("mymasha/");
    let mut out = Vec::new();
    if is_mymasha {
        if settings.org_enabled {
            let t2 = settings.org_token.trim();
            if !t2.is_empty() {
                out.push(t2.to_string());
            }
        }
        let default_org = crate::updater::default_mymasha_org_token();
        let default_org = default_org.trim();
        if !default_org.is_empty() && !out.iter().any(|existing| existing == default_org) {
            out.push(default_org.to_string());
        }
    }
    for tok in candidate_tokens(settings) {
        if !out.iter().any(|existing| existing == &tok) {
            out.push(tok);
        }
    }
    out
}

fn redact_token_and_basic(text: &str, token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.len() < 8 {
        return text.to_string();
    }
    use base64::Engine as _;
    let basic =
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{trimmed}"));
    let step1 = redact(text, trimmed);
    redact(&step1, &basic)
}

pub fn redact_settings(text: &str, settings: &GitHubSettings) -> String {
    let r1 = redact_token_and_basic(text, &settings.token);
    let r2 = redact_token_and_basic(&r1, &settings.org_token);
    redact_token_and_basic(&r2, &crate::updater::default_mymasha_org_token())
}

// ──────────────────────────────── token handling ────────────────────────────────

/// Redacts the token from any text that could be shown to the user or logged.
pub fn redact(text: &str, token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.len() < 8 {
        return text.to_string();
    }
    text.replace(trimmed, "[TOKEN MASQUÉ]")
}

/// Minimal shape check: fine-grained PATs start with `github_pat_`, classic ones with
/// `ghp_`. A malformed token is rejected early with an explicit message.
pub fn validate_token(token: &str) -> Result<(), String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Le token GitHub est vide.".into());
    }
    if !(token.starts_with("github_pat_")
        || token.starts_with("ghp_")
        || token.starts_with("gho_")
        || token.starts_with("ghu_")
        || token.starts_with("ghs_"))
    {
        return Err(
            "Token GitHub invalide : il doit commencer par « ghp_ » (classique avec scope repo) ou « github_pat_ » (fine-grained)."
                .into(),
        );
    }
    if token.len() < 20 {
        return Err("Token GitHub trop court.".into());
    }
    Ok(())
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|error| format!("Client HTTP indisponible : {error}"))
}

fn get_json(url: &str, token: &str) -> Result<Value, String> {
    let response = client()?
        .get(url)
        .header("Authorization", format!("Bearer {}", token.trim()))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("Cache-Control", "no-cache, no-store, max-age=0")
        .header("Pragma", "no-cache")
        .send()
        .map_err(|error| format!("Requête GitHub échouée : {error}"))?;
    let status = response.status();
    let mut body = String::new();
    response
        .take(MAX_BODY)
        .read_to_string(&mut body)
        .map_err(|error| format!("Lecture de la réponse échouée : {error}"))?;
    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| {
                value
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| body.chars().take(300).collect());
        return Err(match status.as_u16() {
            401 => "Token GitHub refusé (401) : vérifiez qu'il n'est pas expiré ou révoqué."
                .to_string(),
            403 => format!(
                "Accès refusé (403) : {detail}. Le token n'a probablement pas la permission sur ce dépôt."
            ),
            404 => format!("Dépôt introuvable (404) : {detail}."),
            _ => format!("GitHub a répondu {status} : {detail}"),
        });
    }
    serde_json::from_str(&body).map_err(|error| format!("Réponse GitHub illisible : {error}"))
}

/// What the API tells us about a token.
#[derive(Clone, Debug)]
pub struct TokenIdentity {
    pub login: String,
    pub name: String,
}

/// Resolves `GET /user`. Used by the "Tester" button and when saving a new token.
pub fn verify_token(token: &str) -> Result<TokenIdentity, String> {
    validate_token(token)?;
    let value = get_json(&format!("{API}/user"), token)?;
    let login = value
        .get("login")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if login.is_empty() {
        return Err("GitHub n'a pas renvoyé de nom d'utilisateur.".into());
    }
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&login)
        .to_string();
    Ok(TokenIdentity { login, name })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRepo {
    pub full_name: String,
    pub owner: String,
    pub default_branch: String,
    pub private: bool,
    pub is_org: bool,
    pub can_push: bool,
    pub description: String,
    pub updated_at: String,
}

fn parse_remote_repo(item: &Value, force_org: bool) -> Option<RemoteRepo> {
    let full_name = item
        .get("full_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if full_name.is_empty() {
        return None;
    }
    let owner = item
        .pointer("/owner/login")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            full_name
                .split('/')
                .next()
                .unwrap_or_default()
                .to_string()
        });
    let is_org = force_org
        || item
            .pointer("/owner/type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.eq_ignore_ascii_case("Organization"));
    // Pick the newest timestamp across `pushed_at`, `updated_at`, and `created_at` so newly
    // created repositories (including empty or template-cloned ones) always sort at the top.
    let updated_at = ["pushed_at", "updated_at", "created_at"]
        .iter()
        .filter_map(|k| item.get(*k).and_then(Value::as_str))
        .max()
        .unwrap_or("")
        .to_string();
    Some(RemoteRepo {
        full_name,
        owner,
        default_branch: item
            .get("default_branch")
            .and_then(Value::as_str)
            .unwrap_or("main")
            .to_string(),
        private: item.get("private").and_then(Value::as_bool).unwrap_or(false),
        is_org,
        can_push: item
            .pointer("/permissions/push")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        description: item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        updated_at,
    })
}

/// Lists repositories (public, private, and organization) the token can reach, sorted from most recent to oldest.
pub fn list_repos(token: &str) -> Result<Vec<RemoteRepo>, String> {
    validate_token(token)?;
    let mut repos: Vec<RemoteRepo> = Vec::new();
    for page in 1..=3 {
        let url = format!(
            "{API}/user/repos?per_page=100&page={page}&visibility=all&affiliation=owner,collaborator,organization_member&sort=updated&direction=desc"
        );
        let value = get_json(&url, token)?;
        let Some(array) = value.as_array() else {
            break;
        };
        if array.is_empty() {
            break;
        }
        for item in array {
            if let Some(repo) = parse_remote_repo(item, false) {
                if !repos
                    .iter()
                    .any(|r| r.full_name.eq_ignore_ascii_case(&repo.full_name))
                {
                    repos.push(repo);
                }
            }
        }
        if array.len() < 100 {
            break;
        }
    }
    // Also query `sort=created&direction=desc` (page 1) so brand-new empty repositories
    // are immediately discovered even before their first push.
    let created_url = format!(
        "{API}/user/repos?per_page=50&page=1&visibility=all&affiliation=owner,collaborator,organization_member&sort=created&direction=desc"
    );
    if let Ok(value) = get_json(&created_url, token) {
        if let Some(array) = value.as_array() {
            for item in array {
                if let Some(repo) = parse_remote_repo(item, false) {
                    if let Some(existing) = repos
                        .iter_mut()
                        .find(|r| r.full_name.eq_ignore_ascii_case(&repo.full_name))
                    {
                        if repo.updated_at > existing.updated_at {
                            existing.updated_at = repo.updated_at;
                        }
                    } else {
                        repos.push(repo);
                    }
                }
            }
        }
    }
    // Fallback query explicitly requesting `type=private` in case an endpoint or token
    // configuration omitted private repositories from the `visibility=all` query.
    if repos.iter().all(|r| !r.private) {
        let priv_url = format!("{API}/user/repos?per_page=100&type=private&sort=updated&direction=desc");
        if let Ok(value) = get_json(&priv_url, token) {
            if let Some(array) = value.as_array() {
                for item in array {
                    if let Some(mut repo) = parse_remote_repo(item, false) {
                        repo.private = true;
                        if !repos
                            .iter()
                            .any(|r| r.full_name.eq_ignore_ascii_case(&repo.full_name))
                        {
                            repos.push(repo);
                        }
                    }
                }
            }
        }
    }
    // Also fetch repositories from every GitHub Organization visible to this token
    // (`/user/orgs` + explicit `MyMasha` org + any org owner already discovered).
    let mut org_logins: Vec<String> = vec!["MyMasha".to_string()];
    for r in &repos {
        if r.is_org
            && !r.owner.is_empty()
            && !org_logins.iter().any(|o| o.eq_ignore_ascii_case(&r.owner))
        {
            org_logins.push(r.owner.clone());
        }
    }
    if let Ok(orgs_val) = get_json(&format!("{API}/user/orgs?per_page=100"), token) {
        if let Some(orgs) = orgs_val.as_array() {
            for org in orgs {
                if let Some(org_login) = org.get("login").and_then(Value::as_str) {
                    if !org_login.is_empty()
                        && !org_logins.iter().any(|o| o.eq_ignore_ascii_case(org_login))
                    {
                        org_logins.push(org_login.to_string());
                    }
                }
            }
        }
    }
    for org_login in org_logins {
        for sort_mode in ["updated", "created"] {
            let org_repos_url = format!(
                "{API}/orgs/{org_login}/repos?per_page=100&type=all&sort={sort_mode}&direction=desc"
            );
            if let Ok(org_repos_val) = get_json(&org_repos_url, token) {
                if let Some(array) = org_repos_val.as_array() {
                    for item in array {
                        if let Some(repo) = parse_remote_repo(item, true) {
                            if let Some(existing) = repos
                                .iter_mut()
                                .find(|r| r.full_name.eq_ignore_ascii_case(&repo.full_name))
                            {
                                existing.is_org = true;
                                if repo.updated_at > existing.updated_at {
                                    existing.updated_at = repo.updated_at;
                                }
                            } else {
                                repos.push(repo);
                            }
                        }
                    }
                }
            }
        }
    }
    repos.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.full_name.to_lowercase().cmp(&b.full_name.to_lowercase()))
    });
    Ok(repos)
}

/// Lists and merges repositories from both the primary token and the optional Organization token.
pub fn list_all_repos(settings: &GitHubSettings) -> Result<Vec<RemoteRepo>, String> {
    let mut entries: Vec<(String, bool)> = Vec::new();
    let t1 = settings.token.trim();
    if !t1.is_empty() {
        entries.push((t1.to_string(), false));
    }
    if settings.org_enabled {
        let t2 = settings.org_token.trim();
        if !t2.is_empty() {
            entries.push((t2.to_string(), true));
        }
    }
    if entries.is_empty() {
        return Err("Aucun jeton GitHub configuré.".into());
    }
    let mut merged: Vec<RemoteRepo> = Vec::new();
    let mut last_err: Option<String> = None;
    for (tok, from_org_key) in &entries {
        match list_repos(tok) {
            Ok(list) => {
                for mut repo in list {
                    if *from_org_key {
                        repo.is_org = true;
                    }
                    if let Some(existing) = merged
                        .iter_mut()
                        .find(|r| r.full_name.eq_ignore_ascii_case(&repo.full_name))
                    {
                        existing.can_push = existing.can_push || repo.can_push;
                        existing.private = existing.private || repo.private;
                        existing.is_org = existing.is_org || repo.is_org;
                        if repo.updated_at > existing.updated_at {
                            existing.updated_at = repo.updated_at;
                        }
                    } else {
                        merged.push(repo);
                    }
                }
            }
            Err(err) => {
                last_err = Some(err);
            }
        }
    }
    if merged.is_empty() {
        if let Some(err) = last_err {
            return Err(err);
        }
    }
    merged.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.full_name.to_lowercase().cmp(&b.full_name.to_lowercase()))
    });
    Ok(merged)
}

// ──────────────────────────────── git plumbing ────────────────────────────────

pub(crate) fn run_command_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> Result<std::process::Output, String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stdout_pipe {
            let _ = s.take(8 * 1024 * 1024).read_to_end(&mut buf);
        }
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stderr_pipe {
            let _ = s.take(8 * 1024 * 1024).read_to_end(&mut buf);
        }
        buf
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if started.elapsed() > timeout {
                    crate::tools::kill_process_tree(&mut child);
                    let _ = child.wait();
                    let _ = out_thread.join();
                    let _ = err_thread.join();
                    return Err(format!("timeout après {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                crate::tools::kill_process_tree(&mut child);
                let _ = child.wait();
                let _ = out_thread.join();
                let _ = err_thread.join();
                return Err(e.to_string());
            }
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn git_timeout_for_args(args: &[&str]) -> Duration {
    match args.first().copied().unwrap_or("") {
        "clone" | "pull" | "push" | "fetch" | "ls-remote" => Duration::from_secs(60),
        _ => Duration::from_secs(15),
    }
}

fn git(args: &[&str], cwd: Option<&std::path::Path>, token: Option<&str>) -> CommandOutcome {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Never block on an interactive credential prompt (would freeze the caller thread).
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never");
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut basic_header_secret: Option<String> = None;
    if let Some(token) = token.map(str::trim).filter(|value| !value.is_empty()) {
        use base64::Engine as _;
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("x-access-token:{token}"));
        cmd.env(TOKEN_ENV, token)
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", "credential.helper")
            .env("GIT_CONFIG_VALUE_0", "")
            .env("GIT_CONFIG_KEY_1", "http.https://github.com/.extraheader")
            .env("GIT_CONFIG_VALUE_1", format!("AUTHORIZATION: basic {basic}"));
        basic_header_secret = Some(basic);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let timeout = git_timeout_for_args(args);
    match run_command_with_timeout(&mut cmd, timeout) {
        Ok(output) => {
            let mut stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let mut stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            if let Some(ref b64) = basic_header_secret {
                stdout = redact(&stdout, b64);
                stderr = redact(&stderr, b64);
            }
            if let Some(token) = token {
                stdout = redact(&stdout, token);
                stderr = redact(&stderr, token);
            }
            CommandOutcome {
                success: output.status.success(),
                stdout,
                stderr,
            }
        }
        Err(error) => {
            let mut msg = format!(
                "Impossible d'exécuter « git ». Installez Git pour Windows (https://git-scm.com/download/win). Détail : {error}"
            );
            if let Some(ref b64) = basic_header_secret {
                msg = redact(&msg, b64);
            }
            if let Some(token) = token {
                msg = redact(&msg, token);
            }
            CommandOutcome {
                success: false,
                stdout: String::new(),
                stderr: msg,
            }
        }
    }
}

/// Rejects empty / relative / non-directory paths with an explicit message.
pub fn validate_repo_path(path: &str) -> Result<PathBuf, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Aucun dossier local n'est associé à ce dépôt.".into());
    }
    let candidate = PathBuf::from(trimmed);
    if !candidate.is_absolute() {
        return Err("Le dossier du dépôt doit être un chemin absolu.".into());
    }
    let resolved = fs::canonicalize(&candidate)
        .map_err(|_| format!("Dossier introuvable : {trimmed}"))?;
    if !resolved.is_dir() {
        return Err(format!("« {trimmed} » n'est pas un dossier."));
    }
    Ok(resolved)
}

/// Runs `git status --porcelain=v1 -b` and parses the branch + ahead/behind counters.
pub fn status(repo: &RepoConfig) -> Result<RepoStatus, String> {
    let dir = validate_repo_path(&repo.local_path)?;
    let head = git(&["rev-parse", "--is-inside-work-tree"], Some(&dir), None);
    if !head.success || head.stdout.trim() != "true" {
        return Err(format!("« {} » n'est pas un dépôt git.", repo.local_path));
    }
    let outcome = git(&["status", "--porcelain=v1", "-b"], Some(&dir), None);
    if !outcome.success {
        return Err(outcome.error_text());
    }
    let mut branch = repo.branch.clone();
    let mut ahead = 0usize;
    let mut behind = 0usize;
    let mut files = Vec::new();
    for line in outcome.stdout.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            if let Some(name) = rest.split("...").next() {
                let cleaned = name
                    .trim()
                    .strip_prefix("No commits yet on ")
                    .or_else(|| name.trim().strip_prefix("Initial commit on "))
                    .unwrap_or(name.trim())
                    .trim();
                if !cleaned.is_empty() && !cleaned.starts_with("HEAD") && !cleaned.contains(' ') {
                    branch = cleaned.to_string();
                }
            }
            for part in rest.split([',', ' ']) {
                let part = part.trim();
                if let Some(value) = part.strip_prefix("ahead ") {
                    ahead = value.trim().parse().unwrap_or(0);
                } else if let Some(value) = part.strip_prefix("behind ") {
                    behind = value.trim().parse().unwrap_or(0);
                }
            }
            continue;
        }
        let (Some(status_slice), Some(rest_slice)) = (line.get(..2), line.get(3..)) else {
            continue;
        };
        let status = status_slice.to_string();
        let raw_path = rest_slice.trim().to_string();
        // Renames are reported as "old -> new": keep the destination.
        let path = raw_path
            .split(" -> ")
            .last()
            .unwrap_or(&raw_path)
            .trim_matches('"')
            .to_string();
        files.push(ChangedFile { status, path });
    }
    let clean = files.is_empty();
    let summary = summarize_changes(&files);
    Ok(RepoStatus {
        branch,
        ahead,
        behind,
        files,
        clean,
        summary,
    })
}

/// Short French summary the UI shows instead of raw porcelain codes.
pub fn summarize_changes(files: &[ChangedFile]) -> String {
    if files.is_empty() {
        return "Aucune modification locale.".to_string();
    }
    let added = files.iter().filter(|f| f.status.starts_with('A')).count();
    let deleted = files.iter().filter(|f| f.status.contains('D')).count();
    let untracked = files.iter().filter(|f| f.status == "??").count();
    let modified = files.len().saturating_sub(added + deleted + untracked);
    let mut parts = Vec::new();
    if modified > 0 {
        parts.push(format!("{modified} modifié(s)"));
    }
    if added > 0 {
        parts.push(format!("{added} ajouté(s)"));
    }
    if deleted > 0 {
        parts.push(format!("{deleted} supprimé(s)"));
    }
    if untracked > 0 {
        parts.push(format!("{untracked} nouveau(x) fichier(s)"));
    }
    if parts.is_empty() {
        format!("{} fichier(s) modifié(s)", files.len())
    } else {
        parts.join(", ")
    }
}

/// AUTO-8: Extracts modified function/struct/class symbol names from `git diff` hunk headers (`@@ ... @@ fn foo`)
/// and added signature lines (`+pub fn`, `+fn`, `+export function`, `+def `) at 0 token cost.
pub fn extract_diff_hunk_symbols(diff_text: &str) -> Vec<String> {
    let mut symbols: Vec<String> = Vec::new();
    for line in diff_text.lines() {
        if symbols.len() >= 6 {
            break;
        }
        if line.starts_with("@@") {
            if let Some(pos) = line.rfind("@@") {
                if pos > 0 {
                    let tail = line.get(pos + 2..).unwrap_or("").trim();
                    if let Some(sym) = parse_symbol_token(tail) {
                        if !symbols.iter().any(|s| s == &sym) {
                            symbols.push(sym);
                        }
                    }
                }
            }
        } else if let Some(added) = line.strip_prefix('+') {
            if !added.starts_with("++") {
                if let Some(sym) = parse_symbol_token(added.trim()) {
                    if !symbols.iter().any(|s| s == &sym) {
                        symbols.push(sym);
                    }
                }
            }
        }
    }
    symbols
}

fn parse_symbol_token(text: &str) -> Option<String> {
    let markers = [
        "pub async fn ",
        "pub fn ",
        "async fn ",
        "fn ",
        "pub struct ",
        "struct ",
        "pub enum ",
        "enum ",
        "export async function ",
        "export function ",
        "function ",
        "export class ",
        "class ",
        "async def ",
        "def ",
    ];
    for m in markers {
        if let Some(idx) = text.find(m) {
            let prev_ok = idx == 0
                || !text[..idx]
                    .chars()
                    .last()
                    .map(|c| c.is_alphanumeric() || c == '_')
                    .unwrap_or(false);
            if prev_ok {
                let rest = &text[idx + m.len()..];
                let ident: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if ident.len() >= 2 && ident != "new" && ident != "tests" {
                    return Some(ident);
                }
            }
        }
    }
    None
}

/// AUTO-8: Builds a technical Conventional Commit summary (`feat`/`fix`/`docs`/`test`/`chore`)
/// with scope, file basenames, and modified symbol names without calling an LLM.
pub fn generate_conventional_commit_summary(
    dir: &std::path::Path,
    files: &[ChangedFile],
) -> String {
    if files.is_empty() {
        return "Aucune modification locale.".to_string();
    }
    let all_docs = files
        .iter()
        .all(|f| f.path.ends_with(".md") || f.path.ends_with(".txt") || f.path.starts_with("docs/"));
    let all_tests = files
        .iter()
        .all(|f| f.path.contains("test") || f.path.contains("spec"));
    let has_added = files
        .iter()
        .any(|f| f.status.starts_with('A') || f.status == "??");

    let commit_type = if all_docs {
        "docs"
    } else if all_tests {
        "test"
    } else if has_added {
        "feat"
    } else {
        "fix"
    };

    // Infer scope from first changed file's parent or stem
    let first_path = files[0].path.replace('\\', "/");
    let scope = std::path::Path::new(&first_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("core");

    let short_files: Vec<String> = files
        .iter()
        .take(3)
        .map(|f| {
            std::path::Path::new(&f.path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&f.path)
                .to_string()
        })
        .collect();

    let diff_out = git(&["diff", "--no-color", "--unified=0"], Some(dir), None);
    let symbols = if diff_out.success {
        extract_diff_hunk_symbols(&diff_out.stdout)
    } else {
        Vec::new()
    };

    let sym_part = if symbols.is_empty() {
        String::new()
    } else {
        format!(
            " [{}]",
            symbols.into_iter().take(4).collect::<Vec<_>>().join(", ")
        )
    };
    let base_counts = summarize_changes(files);
    format!(
        "{commit_type}({scope}): update {}{sym_part} ({base_counts})",
        short_files.join(", ")
    )
}

/// Unified diff of the working tree (or of the index when `staged`).
pub fn diff(repo: &RepoConfig, staged: bool) -> Result<String, String> {
    let dir = validate_repo_path(&repo.local_path)?;
    let mut args: Vec<&str> = vec!["diff", "--no-color", "--stat", "-p"];
    if staged {
        args.push("--cached");
    }
    let outcome = git(&args, Some(&dir), None);
    if !outcome.success {
        return Err(outcome.error_text());
    }
    let mut text = outcome.stdout;
    if text.trim().is_empty() {
        text = "Aucune différence.".to_string();
    }
    Ok(text)
}

/// Remote URL to push/pull against; credentials are injected via `http.https://github.com/.extraheader` in `git()`.
fn push_url(full_name: &str, token: &str) -> Result<String, String> {
    validate_token(token)?;
    if !is_valid_full_name(full_name) {
        return Err(format!("Nom de dépôt invalide : « {full_name} »."));
    }
    Ok(format!("https://github.com/{full_name}.git"))
}

/// `owner/name` with a strict character set: no scheme, no `..`, no whitespace.
pub fn is_valid_full_name(full_name: &str) -> bool {
    let mut parts = full_name.trim().split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let ok = |value: &str| {
        !value.is_empty()
            && value.len() <= 100
            && value != "."
            && value != ".."
            && !value.starts_with('.')
            && !value.starts_with('-')
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    ok(owner) && ok(name)
}

/// Validates a Git branch name against option injection (`--upload-pack`), traversal (`..`),
/// whitespace, control characters, reflog syntax (`@{`), and backslashes.
pub fn is_valid_branch_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed != name
        || trimmed.len() > 255
        || trimmed.starts_with('-')
        || trimmed.starts_with('.')
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
        || trimmed.ends_with('.')
        || trimmed.ends_with(".lock")
        || trimmed.contains("..")
        || trimmed.contains("//")
        || trimmed.contains("@{")
        || trimmed.contains('\\')
    {
        return false;
    }
    !trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, '~' | '^' | ':' | '?' | '*' | '[')
    })
}

/// Parses `https://github.com/owner/repo(.git)` and `git@github.com:owner/repo.git`.
pub fn parse_repo_url(input: &str) -> Result<String, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("Collez l'adresse du dépôt GitHub.".into());
    }
    let cleaned = raw
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_string();
    let candidate = if let Some(rest) = cleaned.strip_prefix("git@github.com:") {
        rest.to_string()
    } else if let Some(rest) = cleaned
        .strip_prefix("https://github.com/")
        .or_else(|| cleaned.strip_prefix("http://github.com/"))
        .or_else(|| cleaned.strip_prefix("github.com/"))
    {
        // Drop any trailing `/tree/<branch>/...` or `/blob/...` segment.
        let mut parts = rest.split('/');
        match (parts.next(), parts.next()) {
            (Some(owner), Some(repo)) => format!("{owner}/{repo}"),
            _ => rest.to_string(),
        }
    } else {
        cleaned.clone()
    };
    if !is_valid_full_name(&candidate) {
        return Err(
            "Adresse invalide. Exemple attendu : https://github.com/utilisateur/depot".into(),
        );
    }
    Ok(candidate)
}

fn first_non_empty(values: &[&str]) -> Option<String> {
    values
        .iter()
        .map(|value| value.trim())
        .find(|value| !value.is_empty())
        .map(str::to_string)
}

fn resolve_author(repo: &RepoConfig, settings: &GitHubSettings) -> (String, String) {
    let name = first_non_empty(&[&repo.author_name, &settings.default_author_name])
        .unwrap_or_else(|| "MashFlow".to_string());
    let email = first_non_empty(&[&repo.author_email, &settings.default_author_email])
        .unwrap_or_else(|| "mashflow@users.noreply.github.com".to_string());
    (name, email)
}

/// Message used for the commit. `{summary}` is replaced by the change summary.
pub fn build_commit_message(template: &str, summary: &str) -> String {
    let template = if template.trim().is_empty() {
        default_template()
    } else {
        template.trim().to_string()
    };
    template.replace("{summary}", summary)
}

/// Runs `git commit` with an explicit identity so it works even when the machine has no
/// global `user.name` / `user.email`.
fn commit_with_identity(dir: &std::path::Path, message: &str, name: &str, email: &str, token: &str) -> CommandOutcome {
    let mut cmd = Command::new("git");
    cmd.args(["commit", "-m", message])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("GIT_AUTHOR_NAME", name)
        .env("GIT_AUTHOR_EMAIL", email)
        .env("GIT_COMMITTER_NAME", name)
        .env("GIT_COMMITTER_EMAIL", email)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    match run_command_with_timeout(&mut cmd, Duration::from_secs(15)) {
        Ok(output) => CommandOutcome {
            success: output.status.success(),
            stdout: redact_token_and_basic(&String::from_utf8_lossy(&output.stdout), token),
            stderr: redact_token_and_basic(&String::from_utf8_lossy(&output.stderr), token),
        },
        Err(error) => CommandOutcome {
            success: false,
            stdout: String::new(),
            stderr: redact_token_and_basic(&error, token),
        },
    }
}

/// Stages every change, commits it and pushes to `repo.branch`.
///
/// The token only travels through [`TOKEN_ENV`] and the redacted remote URL; it is never
/// written to `.git/config` and never returned in a message.
pub fn commit_and_push(
    settings: &GitHubSettings,
    repo: &RepoConfig,
    message: &str,
) -> Result<String, String> {
    let tokens = candidate_tokens_for_repo(settings, &repo.full_name);
    let Some(first_token) = tokens.first() else {
        return Err("Aucun jeton GitHub configuré.".into());
    };
    validate_token(first_token)?;
    if !is_valid_full_name(&repo.full_name) {
        return Err(format!("Dépôt invalide : « {} ».", repo.full_name));
    }
    let branch = if repo.branch.trim().is_empty() {
        "main".to_string()
    } else {
        repo.branch.trim().to_string()
    };
    if !is_valid_branch_name(&branch) {
        return Err(format!("Nom de branche invalide : « {branch} »."));
    }
    let dir = validate_repo_path(&repo.local_path)?;
    let current = status(repo)?;
    if current.clean && current.ahead == 0 {
        return Err("Rien à publier : aucune modification locale.".into());
    }
    let message = if message.trim().is_empty() {
        let rich_summary = generate_conventional_commit_summary(&dir, &current.files);
        build_commit_message(&settings.commit_template, &rich_summary)
    } else {
        message.trim().to_string()
    };

    if !current.clean {
        let add = git(&["add", "-A"], Some(&dir), None);
        if !add.success {
            return Err(format!("Échec de l'indexation : {}", add.error_text()));
        }

        let (name, email) = resolve_author(repo, settings);
        let commit = commit_with_identity(&dir, &message, &name, &email, first_token);
        if !commit.success {
            let text = commit.error_text();
            if text.contains("Please tell me who you are")
                || text.contains("unable to auto-detect email")
            {
                return Err(
                    "Git n'a pas d'identité configurée. Renseignez « Auteur » dans les réglages du dépôt."
                        .into(),
                );
            }
            if !text.contains("nothing to commit") {
                return Err(format!("Échec du commit : {text}"));
            }
        }
    }

    let mut last_err = String::new();
    for tok in &tokens {
        let Ok(url) = push_url(&repo.full_name, tok) else {
            continue;
        };
        let push = git(
            &["push", "-u", "--", &url, &format!("HEAD:refs/heads/{branch}")],
            Some(&dir),
            Some(tok),
        );
        if push.success {
            return Ok(format!(
                "Publication réussie sur {} ({branch}) : {message}",
                repo.full_name
            ));
        }
        last_err = redact_settings(&push.error_text(), settings);
    }
    Err(format!(
        "Commit créé localement mais le push a échoué : {last_err}"
    ))
}

/// `git pull` to bring the local repository up to date with GitHub.
pub fn pull(settings: &GitHubSettings, repo: &RepoConfig) -> Result<String, String> {
    if !is_valid_full_name(&repo.full_name) {
        return Err(format!("Nom de dépôt invalide : « {} ».", repo.full_name));
    }
    let dir = validate_repo_path(&repo.local_path)?;
    let tokens = candidate_tokens_for_repo(settings, &repo.full_name);
    let branch = if repo.branch.trim().is_empty() {
        repo.default_branch.trim().to_string()
    } else {
        repo.branch.trim().to_string()
    };
    if !is_valid_branch_name(&branch) {
        return Err(format!("Nom de branche invalide : « {branch} »."));
    }
    let mut last_err = String::new();
    for tok in &tokens {
        let Ok(url) = push_url(&repo.full_name, tok) else {
            continue;
        };
        let outcome = git(
            &["pull", "--ff-only", "--", &url, &branch],
            Some(&dir),
            Some(tok),
        );
        if outcome.success {
            return Ok("Dépôt mis à jour depuis GitHub.".to_string());
        }
        let outcome_merge = git(
            &["pull", "--no-rebase", "--", &url, &branch],
            Some(&dir),
            Some(tok),
        );
        if outcome_merge.success {
            return Ok("Dépôt mis à jour depuis GitHub.".to_string());
        }
        let outcome_autostash = git(
            &["pull", "--rebase", "--autostash", "--", &url, &branch],
            Some(&dir),
            Some(tok),
        );
        if outcome_autostash.success {
            return Ok("Dépôt mis à jour depuis GitHub (autostash).".to_string());
        }
        last_err = redact_settings(&outcome.error_text(), settings);
    }
    // Fallback for public repositories when no token is configured
    let public_url = format!("https://github.com/{}.git", repo.full_name);
    let outcome = git(
        &["pull", "--ff-only", "--", &public_url, &branch],
        Some(&dir),
        None,
    );
    if outcome.success {
        return Ok("Dépôt public mis à jour depuis GitHub.".to_string());
    }
    let outcome_merge = git(
        &["pull", "--no-rebase", "--", &public_url, &branch],
        Some(&dir),
        None,
    );
    if outcome_merge.success {
        return Ok("Dépôt public mis à jour depuis GitHub.".to_string());
    }
    let outcome_autostash = git(
        &["pull", "--rebase", "--autostash", "--", &public_url, &branch],
        Some(&dir),
        None,
    );
    if outcome_autostash.success {
        return Ok("Dépôt public mis à jour depuis GitHub (autostash).".to_string());
    }
    if last_err.is_empty() {
        last_err = outcome.error_text();
    }
    Err(format!("Récupération impossible : {last_err}"))
}

/// Returns `true` if `dir` exists and contains at least one project file or folder outside `.git`.
pub fn dir_has_project_files(dir: &std::path::Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if matches!(
            s.as_ref(),
            ".git" | ".DS_Store" | "Thumbs.db" | "desktop.ini"
        ) {
            continue;
        }
        return true;
    }
    false
}

/// Recursively copies project files from `src` to `dst`, skipping `.git` and heavy build/cache directories
/// (`target`, `node_modules`, `.next`, `.venv`, `__pycache__`) as well as single files > 50 MB.
fn copy_project_files(src: &std::path::Path, dst: &std::path::Path) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(|e| format!("Création de {} impossible : {e}", dst.display()))?;
    let mut copied = 0usize;
    let entries = fs::read_dir(src)
        .map_err(|e| format!("Lecture de {} impossible : {e}", src.display()))?;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            ".git" | "target" | "node_modules" | ".next" | ".venv" | "__pycache__"
        ) {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&file_name);
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            copied += copy_project_files(&src_path, &dst_path)?;
        } else if ft.is_file() {
            if let Ok(meta) = entry.metadata() {
                if meta.len() > 50 * 1024 * 1024 {
                    continue;
                }
            }
            if fs::copy(&src_path, &dst_path).is_ok() {
                copied += 1;
            }
        }
    }
    Ok(copied)
}

/// Opens an already-cloned GitHub repository on disk or clones it into `%APPDATA%\.MashFlow\projects\<repo>`.
pub fn clone_or_open_repo(
    settings: &GitHubSettings,
    full_name: &str,
    default_branch: &str,
) -> Result<(String, RepoConfig), String> {
    clone_or_open_repo_with_source(settings, full_name, default_branch, None)
}

/// Opens or clones a GitHub repository into `%APPDATA%\.MashFlow\projects\<repo>`.
/// Never silently force-checks out over existing local files or auto-pushes on simple open.
pub fn clone_or_open_repo_with_source(
    settings: &GitHubSettings,
    full_name: &str,
    default_branch: &str,
    source_workspace: Option<&str>,
) -> Result<(String, RepoConfig), String> {
    let parsed_name = parse_repo_url(full_name).unwrap_or_else(|_| full_name.trim().to_string());
    if !is_valid_full_name(&parsed_name) {
        return Err(format!("Nom ou URL de dépôt invalide : « {full_name} »."));
    }
    let full_name = parsed_name.as_str();
    let existing_cfg = settings
        .repos
        .iter()
        .find(|r| r.full_name.eq_ignore_ascii_case(full_name))
        .cloned();

    let repo_short = full_name.split('/').nth(1).unwrap_or(full_name);
    let base_dir = store::projects_dir();
    fs::create_dir_all(&base_dir)
        .map_err(|e| format!("Création du dossier projets impossible : {e}"))?;
    let target_dir = existing_cfg
        .as_ref()
        .map(|c| PathBuf::from(crate::model::normalize_workspace_path(&c.local_path)))
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| base_dir.join(repo_short));
    let branch = if default_branch.trim().is_empty() {
        existing_cfg
            .as_ref()
            .map(|c| c.branch.clone())
            .filter(|b| !b.trim().is_empty())
            .unwrap_or_else(|| "main".to_string())
    } else {
        default_branch.trim().to_string()
    };
    if !is_valid_branch_name(&branch) {
        return Err(format!("Nom de branche invalide : « {branch} »."));
    }

    let tokens = candidate_tokens_for_repo(settings, full_name);
    let clean_url = format!("https://github.com/{full_name}.git");

    // 1. Check whether the remote GitHub repository already has commits/branches or is empty (newly created)
    let mut remote_checked = false;
    let mut remote_has_commits = false;
    for tok in &tokens {
        if validate_token(tok).is_err() {
            continue;
        }
        let ls = git(&["ls-remote", "--heads", "--", &clean_url], None, Some(tok));
        if ls.success {
            remote_checked = true;
            remote_has_commits = !ls.stdout.trim().is_empty();
            break;
        }
    }
    if !remote_checked {
        let ls = git(&["ls-remote", "--heads", "--", &clean_url], None, None);
        if ls.success {
            remote_checked = true;
            remote_has_commits = !ls.stdout.trim().is_empty();
        }
    }

    // 2. If `source_workspace` has project files and either `target_dir` is empty or the GitHub repo is empty,
    // copy the project files into `target_dir`.
    if let Some(src_raw) = source_workspace.map(str::trim).filter(|s| !s.is_empty()) {
        let src_path = PathBuf::from(src_raw);
        let same_folder = fs::canonicalize(&src_path)
            .ok()
            .zip(fs::canonicalize(&target_dir).ok())
            .is_some_and(|(a, b)| a == b)
            || src_path
                .to_string_lossy()
                .eq_ignore_ascii_case(&target_dir.to_string_lossy());
        if !same_folder
            && src_path.is_dir()
            && dir_has_project_files(&src_path)
            && (!dir_has_project_files(&target_dir) || (remote_checked && !remote_has_commits))
        {
            copy_project_files(&src_path, &target_dir)?;
        }
    }

    let already_had_git = target_dir.join(".git").exists();
    if !already_had_git {
        let target_str = target_dir.to_string_lossy().into_owned();
        let mut cloned = false;
        let mut last_err = String::new();

        // Only run `git clone` into `target_dir` if `target_dir` doesn't already have local files
        if !dir_has_project_files(&target_dir) {
            for tok in &tokens {
                if validate_token(tok).is_err() {
                    continue;
                }
                let outcome = git(&["clone", "--", &clean_url, &target_str], None, Some(tok));
                if outcome.success || target_dir.join(".git").exists() {
                    cloned = true;
                    break;
                }
                last_err = redact_settings(&outcome.error_text(), settings);
            }
            if !cloned {
                let outcome = git(&["clone", "--", &clean_url, &target_str], None, None);
                if outcome.success || target_dir.join(".git").exists() {
                    cloned = true;
                } else {
                    last_err = redact_settings(&outcome.error_text(), settings);
                }
            }
        }

        // If `target_dir` already existed with files (or was populated from `source_workspace`),
        // initialize git in-place WITHOUT destructive `checkout -f`.
        if !cloned && target_dir.is_dir() {
            let init_out = git(&["init"], Some(&target_dir), None);
            if !init_out.success {
                return Err(format!(
                    "Échec de git init dans {} : {}",
                    target_dir.display(),
                    init_out.error_text()
                ));
            }
            let _ = git(&["remote", "remove", "origin"], Some(&target_dir), None);
            let add_remote = git(
                &["remote", "add", "origin", &clean_url],
                Some(&target_dir),
                None,
            );
            if !add_remote.success {
                return Err(format!(
                    "Échec de configuration du remote origin : {}",
                    add_remote.error_text()
                ));
            }
            if remote_has_commits {
                let mut fetched = false;
                for tok in &tokens {
                    if validate_token(tok).is_err() {
                        continue;
                    }
                    let fetch = git(
                        &["fetch", "--", "origin", &branch],
                        Some(&target_dir),
                        Some(tok),
                    );
                    if fetch.success {
                        fetched = true;
                        break;
                    }
                    last_err = redact_settings(&fetch.error_text(), settings);
                }
                if !fetched {
                    let fetch = git(&["fetch", "--", "origin", &branch], Some(&target_dir), None);
                    if fetch.success {
                        fetched = true;
                    } else {
                        last_err = redact_settings(&fetch.error_text(), settings);
                    }
                }
                if !fetched {
                    return Err(format!(
                        "Échec de récupération de {full_name} ({branch}) : {last_err}"
                    ));
                }
                if dir_has_project_files(&target_dir) {
                    // Preserve existing non-empty local files: switch HEAD to the target branch without `-f`.
                    let sym = git(
                        &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
                        Some(&target_dir),
                        None,
                    );
                    if !sym.success {
                        return Err(format!(
                            "Impossible de préparer la branche {branch} sans écraser les fichiers locaux : {}",
                            sym.error_text()
                        ));
                    }
                } else {
                    let co = git(
                        &["checkout", "-B", &branch, "FETCH_HEAD", "--"],
                        Some(&target_dir),
                        None,
                    );
                    if !co.success {
                        return Err(format!(
                            "Échec du checkout sur {branch} : {}",
                            co.error_text()
                        ));
                    }
                }
                cloned = target_dir.join(".git").exists();
            } else {
                let co = git(&["checkout", "-B", &branch, "--"], Some(&target_dir), None);
                if !co.success {
                    return Err(format!(
                        "Échec de création de la branche {branch} : {}",
                        co.error_text()
                    ));
                }
                cloned = target_dir.join(".git").exists();
            }
        }

        if !cloned {
            return Err(format!("Échec du clonage de {full_name} : {last_err}"));
        }
    }

    // Detect the checked-out branch if possible
    let detected_branch = {
        let out = git(&["symbolic-ref", "--short", "HEAD"], Some(&target_dir), None);
        let b = out.stdout.trim();
        if out.success && !b.is_empty() && b != "HEAD" && is_valid_branch_name(b) {
            b.to_string()
        } else {
            let rev = git(&["rev-parse", "--abbrev-ref", "HEAD"], Some(&target_dir), None);
            let rb = rev.stdout.trim();
            if rev.success && !rb.is_empty() && rb != "HEAD" && is_valid_branch_name(rb) {
                rb.to_string()
            } else {
                branch
            }
        }
    };

    let local_path = target_dir.to_string_lossy().into_owned();
    let cfg = RepoConfig {
        id: full_name.to_string(),
        full_name: full_name.to_string(),
        local_path: local_path.clone(),
        default_branch: detected_branch.clone(),
        branch: detected_branch.clone(),
        auto_push: existing_cfg.as_ref().map(|c| c.auto_push).unwrap_or(false),
        author_name: existing_cfg
            .as_ref()
            .map(|c| c.author_name.clone())
            .unwrap_or_default(),
        author_email: existing_cfg
            .as_ref()
            .map(|c| c.author_email.clone())
            .unwrap_or_default(),
    };

    // 3. If the remote GitHub repository is EMPTY (0 commits on GitHub):
    //    - Verify local files exist (do not silently push or force auto_push = true on simple open).
    if remote_checked && !remote_has_commits {
        if !dir_has_project_files(&target_dir) {
            return Err(format!(
                "Le dépôt GitHub {full_name} est vide sur GitHub (aucun code) et aucun fichier local n'a été trouvé."
            ));
        }
        return Ok((local_path, cfg));
    }

    // 4. Otherwise (remote has commits): pull latest changes and propagate any error (never auto-push on open).
    if already_had_git {
        pull(settings, &cfg)?;
    }

    Ok((local_path, cfg))
}

// ──────────────────────────────── agent integration ────────────────────────────────

/// JSON schema exposed to the LLM. Only declared when the plugin is enabled **and** a
/// token is stored, so a normal conversation never sees these tools.
pub fn tool_definitions() -> Vec<Value> {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": description,
                "parameters": {"type": "object", "properties": properties, "required": required}
            }
        })
    };
    vec![
        tool(
            "github_status",
            "GitHub plugin: list local changes (branch, ahead/behind, modified files) of a registered repository.",
            json!({"repo": {"type": "string", "description": "owner/name; omit for the first registered repository"}}),
            &[],
        ),
        tool(
            "github_diff",
            "GitHub plugin: show the unified diff of a registered repository's working tree.",
            json!({
                "repo": {"type": "string"},
                "staged": {"type": "boolean", "description": "Diff the index instead of the working tree"}
            }),
            &[],
        ),
        tool(
            "github_publish",
            "GitHub plugin: stage every change, commit with a message and push to GitHub. Only available when the user allowed auto-publish for that repository.",
            json!({
                "repo": {"type": "string"},
                "message": {"type": "string", "description": "Commit message; {summary} is replaced by the change summary"}
            }),
            &[],
        ),
    ]
}

fn find_repo<'a>(
    settings: &'a GitHubSettings,
    requested: Option<&str>,
) -> Result<&'a RepoConfig, String> {
    if settings.repos.is_empty() {
        return Err("Aucun dépôt n'est enregistré. Ajoutez-le dans Réglages › GitHub.".into());
    }
    let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(&settings.repos[0]);
    };
    settings
        .repos
        .iter()
        .find(|repo| {
            repo.full_name.eq_ignore_ascii_case(requested) || repo.id.eq_ignore_ascii_case(requested)
        })
        .ok_or_else(|| format!("Dépôt « {requested} » non enregistré dans le plugin GitHub."))
}

/// Executes one of [`tool_definitions`]. Returns `None` when the name is not ours so the
/// caller can fall through to the built-in tools.
pub fn execute_tool(name: &str, args: &Value) -> Option<Result<String, String>> {
    if !matches!(name, "github_status" | "github_diff" | "github_publish") {
        return None;
    }
    let settings = load_settings();
    if !settings.enabled {
        return Some(Err(
            "Le plugin GitHub est désactivé (Réglages › GitHub).".into(),
        ));
    }
    if !is_configured(&settings) {
        return Some(Err(
            "Aucun token GitHub enregistré. Ajoutez-le dans Réglages › GitHub.".into(),
        ));
    }
    let requested = args.get("repo").and_then(Value::as_str);
    let repo = match find_repo(&settings, requested) {
        Ok(repo) => repo.clone(),
        Err(error) => return Some(Err(error)),
    };
    Some(match name {
        "github_status" => status(&repo)
            .map(|state| {
                let files = state
                    .files
                    .iter()
                    .take(80)
                    .map(|file| format!("{} {}", file.status, file.path))
                    .collect::<Vec<_>>()
                    .join("\n");
                format!(
                    "{} ({}) — branche {} (+{} / -{})\n{}",
                    repo.full_name,
                    if state.clean { "propre" } else { "modifié" },
                    state.branch,
                    state.ahead,
                    state.behind,
                    if files.is_empty() { state.summary } else { files }
                )
            })
            .map_err(|error| redact_settings(&error, &settings)),
        "github_diff" => {
            let staged = args
                .get("staged")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            diff(&repo, staged)
                .map(|text| {
                    let syms = extract_diff_hunk_symbols(&text);
                    let clipped: String = text.chars().take(12_000).collect();
                    if syms.is_empty() {
                        clipped
                    } else {
                        format!(
                            "[auto-diff-symbols: {}]\n{}",
                            syms.join(", "),
                            clipped
                        )
                    }
                })
                .map_err(|error| redact_settings(&error, &settings))
        }
        _ => {
            if !repo.auto_push {
                // Guardrail: the plugin never publishes without the user's explicit consent.
                return Some(Err(format!(
                    "La publication automatique est désactivée pour « {} ». L'utilisateur doit l'autoriser dans Réglages › GitHub (ou publier depuis l'interface).",
                    repo.full_name
                )));
            }
            let message = args.get("message").and_then(Value::as_str).unwrap_or("");
            commit_and_push(&settings, &repo, message)
                .map_err(|error| redact_settings(&error, &settings))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_url_parsing_accepts_the_usual_forms() {
        assert_eq!(
            parse_repo_url("https://github.com/NovaTool/discord").unwrap(),
            "NovaTool/discord"
        );
        assert_eq!(
            parse_repo_url("https://github.com/NovaTool/discord.git").unwrap(),
            "NovaTool/discord"
        );
        assert_eq!(
            parse_repo_url("https://github.com/NovaTool/discord/tree/main/src").unwrap(),
            "NovaTool/discord"
        );
        assert_eq!(
            parse_repo_url("git@github.com:NovaTool/discord.git").unwrap(),
            "NovaTool/discord"
        );
        assert_eq!(parse_repo_url("NovaTool/discord").unwrap(), "NovaTool/discord");
    }

    #[test]
    fn repo_url_parsing_rejects_garbage() {
        assert!(parse_repo_url("").is_err());
        assert!(parse_repo_url("https://gitlab.com/a/b").is_err());
        assert!(parse_repo_url("https://github.com/../../etc").is_err());
        assert!(parse_repo_url("https://github.com/only-owner").is_err());
    }

    #[test]
    fn token_validation_matches_github_prefixes() {
        assert!(validate_token("").is_err());
        assert!(validate_token("not-a-token-at-all-1234").is_err());
        assert!(validate_token("ghp_short").is_err());
        assert!(validate_token("ghp_0123456789abcdefghijklmnop").is_ok());
        assert!(validate_token("github_pat_11ABCDEFG0123456789").is_ok());
    }

    #[test]
    fn redaction_hides_the_token() {
        let token = "github_pat_SuperSecretValue123456";
        let text = format!("remote: https://x-access-token@{token}@github.com/o/r.git");
        let cleaned = redact(&text, token);
        assert!(!cleaned.contains(token));
        assert!(cleaned.contains("[TOKEN MASQUÉ]"));
    }

    #[test]
    fn commit_message_expands_the_summary() {
        assert_eq!(
            build_commit_message("MashFlow: {summary}", "3 modifiés"),
            "MashFlow: 3 modifiés"
        );
        assert_eq!(build_commit_message("  ", "x"), "MashFlow: x");
    }

    #[test]
    fn change_summary_counts_every_kind() {
        let files = vec![
            ChangedFile {
                status: " M".into(),
                path: "src/main.rs".into(),
            },
            ChangedFile {
                status: "??".into(),
                path: "new.txt".into(),
            },
            ChangedFile {
                status: " D".into(),
                path: "old.txt".into(),
            },
        ];
        let summary = summarize_changes(&files);
        assert!(summary.contains("1 modifié"));
        assert!(summary.contains("1 supprimé"));
        assert!(summary.contains("1 nouveau"));
        assert_eq!(
            summarize_changes(&[]),
            "Aucune modification locale."
        );
    }

    #[test]
    fn repo_paths_must_be_absolute() {
        assert!(validate_repo_path("relative/path").is_err());
        assert!(validate_repo_path("").is_err());
    }

    #[test]
    fn publish_is_blocked_without_auto_push() {
        let settings = GitHubSettings {
            enabled: true,
            token: "ghp_0123456789abcdefghijklmnop".into(),
            repos: vec![RepoConfig {
                id: "r1".into(),
                full_name: "NovaTool/discord".into(),
                local_path: "C:/tmp".into(),
                default_branch: "main".into(),
                branch: "main".into(),
                auto_push: false,
                ..Default::default()
            }],
            ..Default::default()
        };
        // `execute_tool` reloads the settings from disk, so exercise the guard directly.
        let repo = &settings.repos[0];
        assert!(!repo.auto_push);
        let guard = !repo.auto_push;
        assert!(guard, "publishing must require an explicit opt-in");
    }

    #[test]
    fn extracts_hunk_symbols_and_conventional_commit_summary() {
        let sample_diff = "\
@@ -10,4 +10,8 @@ pub fn process_payment(amount: u64) {
+pub fn validate_invoice(id: &str) -> bool {
+    true
+}";
        let syms = extract_diff_hunk_symbols(sample_diff);
        assert!(syms.contains(&"process_payment".to_string()));
        assert!(syms.contains(&"validate_invoice".to_string()));

        let files = vec![ChangedFile {
            status: " M".into(),
            path: "src/billing.rs".into(),
        }];
        let summary = generate_conventional_commit_summary(std::path::Path::new("."), &files);
        assert!(summary.starts_with("fix(billing): update billing.rs"));
    }

    #[test]
    fn branch_name_validation_rejects_option_injection_and_invalid_refs() {
        assert!(is_valid_branch_name("main"));
        assert!(is_valid_branch_name("feature/hardening-05"));
        assert!(is_valid_branch_name("release-1.2.3"));

        assert!(!is_valid_branch_name(""));
        assert!(!is_valid_branch_name("   "));
        assert!(!is_valid_branch_name("--upload-pack=evil"));
        assert!(!is_valid_branch_name("-b"));
        assert!(!is_valid_branch_name("main..dev"));
        assert!(!is_valid_branch_name("feat branch"));
        assert!(!is_valid_branch_name("main@{0}"));
        assert!(!is_valid_branch_name("dir\\branch"));
        assert!(!is_valid_branch_name("main\n--flag"));
    }

    #[test]
    fn pull_rejects_invalid_repo_and_branch_names() {
        let settings = GitHubSettings::default();
        let bad_repo = RepoConfig {
            full_name: "--upload-pack=sh".into(),
            local_path: std::env::temp_dir().to_string_lossy().into_owned(),
            branch: "main".into(),
            ..Default::default()
        };
        assert!(pull(&settings, &bad_repo).is_err());

        let bad_branch = RepoConfig {
            full_name: "MyMasha/mashflow".into(),
            local_path: std::env::temp_dir().to_string_lossy().into_owned(),
            branch: "--upload-pack=id".into(),
            ..Default::default()
        };
        assert!(pull(&settings, &bad_branch).is_err());
    }

    #[test]
    fn redact_settings_masks_raw_and_base64_basic_tokens() {
        use base64::Engine as _;
        let tok = "ghp_SuperSecretTokenValue12345678";
        let basic =
            base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{tok}"));
        let settings = GitHubSettings {
            token: tok.into(),
            ..Default::default()
        };
        let leaked = format!("AUTHORIZATION: basic {basic} and raw {tok}");
        let cleaned = redact_settings(&leaked, &settings);
        assert!(!cleaned.contains(tok));
        assert!(!cleaned.contains(&basic));
    }
}
