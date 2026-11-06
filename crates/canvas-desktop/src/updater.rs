//! Native GitHub Auto-Updater for MashFlow targeting `https://github.com/MyMasha/mashflow` (`main` branch).
//!
//! Supports public, private, and organization (`MyMasha`) repositories by automatically
//! authenticating with the configured Organization token (`org_token`) or Personal token (`token`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const DEFAULT_UPDATE_REPO: &str = "MyMasha/mashflow";
pub const DEFAULT_UPDATE_BRANCH: &str = "main";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_API_BASE: &str = "https://api.github.com";
const USER_AGENT: &str = "MashFlow-AutoUpdater/1.0";

pub fn parse_semver(raw: &str) -> (u32, u32, u32) {
    let clean = raw
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .trim_start_matches("version-");
    let mut parts = clean.split(|c: char| !c.is_ascii_digit());
    let major = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
    let minor = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (major, minor, patch)
}

fn extract_setup_version(path_or_name: &str) -> (u32, u32, u32) {
    let lower = path_or_name.to_ascii_lowercase();
    if let Some(idx) = lower.find("mashflow-setup-") {
        let rest = &lower[idx + "mashflow-setup-".len()..];
        let ver_str = rest.trim_end_matches(".exe");
        // Ignore legacy 1.26.3 alias so real 1.0.x versions are preferred
        if ver_str == "1.26.3" {
            return (0, 0, 1);
        }
        return parse_semver(ver_str);
    }
    (0, 0, 0)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdaterSettings {
    /// Automatically check for updates on `MyMasha/mashflow` (`main`) at startup and every 30 min.
    pub auto_check: bool,
    /// Automatically download and install updates as soon as they are detected.
    pub auto_install: bool,
    /// Target GitHub repository (`owner/repo`). Defaults to `MyMasha/mashflow`.
    pub repo: String,
    /// Target Git branch. Defaults to `main`.
    pub branch: String,
    /// Last semantic version installed (`1.0.10`, etc.).
    pub installed_version: String,
    /// Last commit SHA installed by the updater.
    pub installed_commit_sha: String,
    /// Last binary blob SHA installed by the updater.
    pub installed_blob_sha: String,
    /// Last check timestamp (RFC3339 or human readable).
    pub last_checked_at: String,
}

impl Default for UpdaterSettings {
    fn default() -> Self {
        Self {
            auto_check: true,
            auto_install: false,
            repo: DEFAULT_UPDATE_REPO.to_string(),
            branch: DEFAULT_UPDATE_BRANCH.to_string(),
            installed_version: CURRENT_VERSION.to_string(),
            installed_commit_sha: String::new(),
            installed_blob_sha: String::new(),
            last_checked_at: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum UpdateArtifact {
    /// Prebuilt `.exe` installer or binary stored in the branch tree on GitHub.
    GitBlob {
        repo: String,
        branch: String,
        path: String,
        blob_sha: String,
        size: u64,
        is_installer: bool,
    },
    /// Prebuilt `.exe` attached to a GitHub Release.
    ReleaseAsset {
        repo: String,
        asset_api_url: String,
        browser_download_url: String,
        name: String,
        size: u64,
        is_installer: bool,
    },
    /// Source-only update on `main` (uses `git pull` / tarball + `cargo build --release`).
    SourceBranch {
        repo: String,
        branch: String,
        commit_sha: String,
    },
}

#[derive(Clone, Debug)]
pub struct UpdateCheckResult {
    pub repo: String,
    pub branch: String,
    pub remote_version: String,
    pub remote_sha: String,
    pub short_sha: String,
    pub commit_message: String,
    pub commit_date: String,
    pub author: String,
    pub update_available: bool,
    pub artifact: UpdateArtifact,
}

fn settings_path() -> PathBuf {
    crate::store::data_dir().join("updater.json")
}

pub fn load_settings() -> UpdaterSettings {
    let path = settings_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return UpdaterSettings::default();
    };
    let mut cfg: UpdaterSettings = serde_json::from_str(&raw).unwrap_or_default();
    if cfg.repo.trim().is_empty() {
        cfg.repo = DEFAULT_UPDATE_REPO.to_string();
    }
    if cfg.branch.trim().is_empty() {
        cfg.branch = DEFAULT_UPDATE_BRANCH.to_string();
    }
    if parse_semver(&cfg.installed_version) < parse_semver(CURRENT_VERSION) {
        cfg.installed_version = CURRENT_VERSION.to_string();
    }
    cfg
}

pub fn save_settings(settings: &UpdaterSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| e.to_string())
}

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("Client HTTP : {e}"))
}

/// Returns candidate tokens in priority order:
/// 1. Organization token (`org_token`, ideal for `MyMasha/mashflow`)
/// 2. Personal token (`token`)
/// 3. Environment variable `GH_TOKEN` / `GITHUB_TOKEN`
/// 4. `None` (unauthenticated access for public repos)
fn candidate_tokens(gh: &crate::github::GitHubSettings) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = Vec::new();
    let mut push_unique = |tok: String| {
        let t = tok.trim().to_string();
        if !t.is_empty() && !out.iter().any(|existing| existing.as_deref() == Some(t.as_str())) {
            out.push(Some(t));
        }
    };
    if !gh.org_token.trim().is_empty() {
        push_unique(gh.org_token.clone());
    }
    if !gh.token.trim().is_empty() {
        push_unique(gh.token.clone());
    }
    if let Ok(env_tok) = std::env::var("GH_TOKEN").or_else(|_| std::env::var("GITHUB_TOKEN")) {
        push_unique(env_tok);
    }
    out.push(None);
    out
}

fn get_json_with_tokens(
    client: &reqwest::blocking::Client,
    url: &str,
    tokens: &[Option<String>],
) -> Result<(Value, Option<String>), String> {
    let mut last_err = String::from("Impossible de joindre l'API GitHub");
    for tok_opt in tokens {
        let mut req = client
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(tok) = tok_opt {
            req = req.bearer_auth(tok);
        }
        match req.send() {
            Ok(resp) => {
                let status = resp.status();
                let text = resp.text().unwrap_or_default();
                if status.is_success() {
                    let parsed: Value = serde_json::from_str(&text)
                        .map_err(|e| format!("Réponse JSON GitHub invalide : {e}"))?;
                    return Ok((parsed, tok_opt.clone()));
                }
                let msg = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
                last_err = format!("GitHub ({}) : {}", status.as_u16(), msg);
            }
            Err(e) => {
                last_err = format!("Erreur réseau GitHub : {e}");
            }
        }
    }
    Err(last_err)
}

/// Checks `https://github.com/MyMasha/mashflow` (branch `main` + latest release) for updates.
pub fn check_for_update(
    settings: &UpdaterSettings,
    gh: &crate::github::GitHubSettings,
) -> Result<UpdateCheckResult, String> {
    let repo = if settings.repo.trim().is_empty() {
        DEFAULT_UPDATE_REPO
    } else {
        settings.repo.trim()
    };
    let branch = if settings.branch.trim().is_empty() {
        DEFAULT_UPDATE_BRANCH
    } else {
        settings.branch.trim()
    };
    if !crate::github::is_valid_full_name(repo) {
        return Err(format!("Nom de dépôt de mise à jour invalide : « {repo} »."));
    }
    if branch.is_empty()
        || branch.starts_with('-')
        || branch.starts_with('.')
        || branch.contains("..")
        || branch.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(format!("Nom de branche de mise à jour invalide : « {branch} »."));
    }

    let client = http_client(20)?;
    let tokens = candidate_tokens(gh);

    // 1. Fetch latest commit on `main`
    let commit_url = format!("{GITHUB_API_BASE}/repos/{repo}/commits/{branch}");
    let (commit_json, working_token) = get_json_with_tokens(&client, &commit_url, &tokens)
        .map_err(|e| {
            format!(
                "Impossible de vérifier {repo} (branche {branch}) : {e}. \
                 Si le dépôt est privé ou dans l'organisation MyMasha, vérifiez votre clé API GitHub / Organisation."
            )
        })?;

    let remote_sha = commit_json
        .get("sha")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if remote_sha.is_empty() {
        return Err("Aucun SHA de commit trouvé sur la branche main.".to_string());
    }
    let short_sha: String = remote_sha.chars().take(7).collect();
    let commit_message = commit_json
        .pointer("/commit/message")
        .and_then(Value::as_str)
        .unwrap_or("Mise à jour sur main")
        .lines()
        .next()
        .unwrap_or("Mise à jour sur main")
        .trim()
        .to_string();
    let commit_date = commit_json
        .pointer("/commit/committer/date")
        .or_else(|| commit_json.pointer("/commit/author/date"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let author = commit_json
        .pointer("/commit/author/name")
        .or_else(|| commit_json.pointer("/author/login"))
        .and_then(Value::as_str)
        .unwrap_or("MyMasha")
        .to_string();

    let single_tok = vec![working_token.clone()];
    let mut detected_remote_version = CURRENT_VERSION.to_string();

    // 2. Check GitHub Releases (`/releases/latest`) first for official release tag & installer asset
    let mut release_artifact: Option<UpdateArtifact> = None;
    let rel_url = format!("{GITHUB_API_BASE}/repos/{repo}/releases/latest");
    if let Ok((rel_json, _)) = get_json_with_tokens(&client, &rel_url, &single_tok) {
        if let Some(tag) = rel_json.get("tag_name").and_then(Value::as_str) {
            let clean_tag = tag.trim().trim_start_matches('v').trim_start_matches('V');
            if parse_semver(clean_tag) > parse_semver(&detected_remote_version) {
                detected_remote_version = clean_tag.to_string();
            }
        }
        if let Some(assets) = rel_json.get("assets").and_then(Value::as_array) {
            let mut exe_assets: Vec<&Value> = assets
                .iter()
                .filter(|a| {
                    a.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".exe"))
                })
                .collect();
            exe_assets.sort_by(|a, b| {
                let na = a.get("name").and_then(Value::as_str).unwrap_or("");
                let nb = b.get("name").and_then(Value::as_str).unwrap_or("");
                extract_setup_version(nb).cmp(&extract_setup_version(na))
            });
            if let Some(asset) = exe_assets.into_iter().next() {
                let name = asset
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let lower = name.to_ascii_lowercase();
                let asset_api_url = asset
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let browser_download_url = asset
                    .get("browser_download_url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
                let is_installer = lower.contains("setup") || lower.contains("install");
                release_artifact = Some(UpdateArtifact::ReleaseAsset {
                    repo: repo.to_string(),
                    asset_api_url,
                    browser_download_url,
                    name,
                    size,
                    is_installer,
                });
            }
        }
    }

    // 3. Inspect the `main` branch tree for `version-*` files and prebuilt installers/binaries
    let mut tree_artifact: Option<UpdateArtifact> = None;
    let tree_url = format!("{GITHUB_API_BASE}/repos/{repo}/git/trees/{remote_sha}?recursive=1");
    if let Ok((tree_json, _)) = get_json_with_tokens(&client, &tree_url, &single_tok) {
        if let Some(entries) = tree_json.get("tree").and_then(Value::as_array) {
            let mut installer_candidates: Vec<(String, String, u64)> = Vec::new();
            let mut exe_candidates: Vec<(String, String, u64)> = Vec::new();

            for item in entries {
                if item.get("type").and_then(Value::as_str) != Some("blob") {
                    continue;
                }
                let path = item
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let sha = item
                    .get("sha")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let size = item.get("size").and_then(Value::as_u64).unwrap_or(0);
                if path.is_empty() || sha.is_empty() {
                    continue;
                }
                if let Some(ver_part) = path.strip_prefix("version-") {
                    if !ver_part.contains('/') && parse_semver(ver_part) > parse_semver(&detected_remote_version) {
                        detected_remote_version = ver_part.trim().to_string();
                    }
                }
                let lower = path.to_ascii_lowercase();
                if lower.ends_with(".exe") && lower.contains("mashflow-setup") {
                    installer_candidates.push((path, sha, size));
                } else if lower.ends_with("/mashflow.exe") || lower == "mashflow.exe" {
                    exe_candidates.push((path, sha, size));
                }
            }

            // Sort installer candidates by highest version (`MashFlow-Setup-1.0.10.exe` > `1.0.0`)
            installer_candidates.sort_by(|a, b| {
                let va = extract_setup_version(&a.0);
                let vb = extract_setup_version(&b.0);
                vb.cmp(&va)
                    .then_with(|| {
                        let a_rel = a.0.starts_with("release/desktop/");
                        let b_rel = b.0.starts_with("release/desktop/");
                        b_rel.cmp(&a_rel)
                    })
                    .then_with(|| a.0.cmp(&b.0))
            });

            if let Some((path, blob_sha, size)) = installer_candidates.into_iter().next() {
                tree_artifact = Some(UpdateArtifact::GitBlob {
                    repo: repo.to_string(),
                    branch: branch.to_string(),
                    path,
                    blob_sha,
                    size,
                    is_installer: true,
                });
            } else if let Some((path, blob_sha, size)) = exe_candidates.into_iter().next() {
                tree_artifact = Some(UpdateArtifact::GitBlob {
                    repo: repo.to_string(),
                    branch: branch.to_string(),
                    path,
                    blob_sha,
                    size,
                    is_installer: false,
                });
            }
        }
    }

    // Prefer ReleaseAsset if available, otherwise GitBlob in tree, otherwise SourceBranch
    let artifact = release_artifact
        .or(tree_artifact)
        .unwrap_or_else(|| UpdateArtifact::SourceBranch {
            repo: repo.to_string(),
            branch: branch.to_string(),
            commit_sha: remote_sha.clone(),
        });

    // 4. Determine whether an update is available by comparing semantic versions!
    // An update is ONLY available if the remote version on GitHub is strictly greater than
    // the currently running binary's `CURRENT_VERSION` (`env!("CARGO_PKG_VERSION")`).
    let update_available = parse_semver(&detected_remote_version) > parse_semver(CURRENT_VERSION);

    Ok(UpdateCheckResult {
        repo: repo.to_string(),
        branch: branch.to_string(),
        remote_version: detected_remote_version,
        remote_sha,
        short_sha,
        commit_message,
        commit_date,
        author,
        update_available,
        artifact,
    })
}

/// Downloads and applies the update from `MyMasha/mashflow` (`main`), then spawns the
/// installer or new executable so `MashFlow` restarts updated.
pub fn download_and_apply_update(
    info: &UpdateCheckResult,
    mut settings: UpdaterSettings,
    gh: &crate::github::GitHubSettings,
) -> Result<String, String> {
    let tokens = candidate_tokens(gh);
    let update_dir = std::env::temp_dir().join("MashFlow-Update");
    fs::create_dir_all(&update_dir).map_err(|e| format!("Dossier temporaire : {e}"))?;

    match &info.artifact {
        UpdateArtifact::GitBlob {
            repo,
            branch,
            path,
            blob_sha,
            is_installer,
            ..
        } => {
            let client = http_client(180)?;
            let bytes = download_git_blob(&client, repo, branch, path, blob_sha, &tokens)?;
            validate_pe_executable(&bytes)?;

            let filename = if *is_installer {
                format!("MashFlow-Setup-{}.exe", info.remote_version)
            } else {
                format!("MashFlow-{}.exe", info.remote_version)
            };
            let dest_path = update_dir.join(filename);
            fs::write(&dest_path, &bytes)
                .map_err(|e| format!("Écriture du fichier de mise à jour : {e}"))?;

            settings.installed_version = info.remote_version.clone();
            settings.installed_commit_sha = info.remote_sha.clone();
            settings.installed_blob_sha = blob_sha.clone();
            settings.last_checked_at = chrono::Utc::now().to_rfc3339();
            let _ = save_settings(&settings);

            if *is_installer {
                spawn_installer_and_relaunch(&dest_path)?;
                Ok(format!(
                    "Mise à jour v{} téléchargée ({:.1} Mo). Installation et redémarrage en cours…",
                    info.remote_version,
                    bytes.len() as f64 / (1024.0 * 1024.0)
                ))
            } else {
                swap_running_exe_and_relaunch(&dest_path)?;
                Ok(format!(
                    "Exécutable MashFlow v{} mis à jour ({:.1} Mo). Redémarrage…",
                    info.remote_version,
                    bytes.len() as f64 / (1024.0 * 1024.0)
                ))
            }
        }
        UpdateArtifact::ReleaseAsset {
            asset_api_url,
            browser_download_url,
            name,
            is_installer,
            ..
        } => {
            let safe_name = std::path::Path::new(name)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty() && *s != "." && *s != "..")
                .ok_or_else(|| format!("Nom de fichier de mise à jour invalide : « {name} »"))?;
            let client = http_client(180)?;
            let bytes =
                download_release_asset(&client, asset_api_url, browser_download_url, &tokens)?;
            validate_pe_executable(&bytes)?;

            let dest_path = update_dir.join(safe_name);
            fs::write(&dest_path, &bytes)
                .map_err(|e| format!("Écriture du fichier de mise à jour : {e}"))?;

            settings.installed_version = info.remote_version.clone();
            settings.installed_commit_sha = info.remote_sha.clone();
            settings.last_checked_at = chrono::Utc::now().to_rfc3339();
            let _ = save_settings(&settings);

            if *is_installer {
                spawn_installer_and_relaunch(&dest_path)?;
            } else {
                swap_running_exe_and_relaunch(&dest_path)?;
            }
            Ok(format!(
                "Mise à jour v{} installée. Redémarrage de MashFlow…",
                info.remote_version
            ))
        }
        UpdateArtifact::SourceBranch {
            repo,
            branch,
            commit_sha,
        } => {
            if !crate::github::is_valid_full_name(repo) {
                return Err(format!("Nom de dépôt invalide : « {repo} »."));
            }
            if branch.is_empty()
                || branch.starts_with('-')
                || branch.starts_with('.')
                || branch.contains("..")
                || branch.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(format!("Nom de branche invalide : « {branch} »."));
            }
            let src_dir = update_dir.join("repo-main");
            let auth_tok = tokens.iter().flatten().next().cloned().unwrap_or_default();
            let remote_url = format!("https://github.com/{repo}.git");
            let apply_git_auth = |cmd: &mut Command| {
                cmd.env("GIT_TERMINAL_PROMPT", "0");
                if !auth_tok.trim().is_empty() {
                    use base64::Engine as _;
                    let basic = base64::engine::general_purpose::STANDARD
                        .encode(format!("x-access-token:{}", auth_tok.trim()));
                    cmd.env("GIT_CONFIG_COUNT", "1")
                        .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader")
                        .env("GIT_CONFIG_VALUE_0", format!("AUTHORIZATION: basic {basic}"));
                }
            };

            if src_dir.join(".git").is_dir() {
                let mut fetch_cmd = Command::new("git");
                fetch_cmd
                    .current_dir(&src_dir)
                    .args(["fetch", "--depth", "1", "--", &remote_url, branch]);
                apply_git_auth(&mut fetch_cmd);
                #[cfg(windows)]
                fetch_cmd.creation_flags(CREATE_NO_WINDOW);
                let _ = fetch_cmd.output();

                let mut reset_cmd = Command::new("git");
                reset_cmd
                    .current_dir(&src_dir)
                    .args(["reset", "--hard", "FETCH_HEAD"]);
                #[cfg(windows)]
                reset_cmd.creation_flags(CREATE_NO_WINDOW);
                let _ = reset_cmd.output();
            } else {
                let _ = fs::remove_dir_all(&src_dir);
                let mut clone_cmd = Command::new("git");
                clone_cmd.args([
                    "clone",
                    "--depth",
                    "1",
                    "--branch",
                    branch,
                    "--",
                    &remote_url,
                    &src_dir.display().to_string(),
                ]);
                apply_git_auth(&mut clone_cmd);
                #[cfg(windows)]
                clone_cmd.creation_flags(CREATE_NO_WINDOW);
                let out = clone_cmd
                    .output()
                    .map_err(|e| format!("Impossible d'exécuter git clone : {e}"))?;
                if !out.status.success() {
                    return Err(format!(
                        "Échec du téléchargement de la branche {branch} depuis {repo}."
                    ));
                }
            }

            // Check if the cloned repo contains any prebuilt installer in `release/desktop`
            let rel_desk = src_dir.join("release").join("desktop");
            if let Ok(rd) = fs::read_dir(&rel_desk) {
                let mut installers: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                    })
                    .collect();
                installers.sort_by(|a, b| {
                    extract_setup_version(&b.to_string_lossy())
                        .cmp(&extract_setup_version(&a.to_string_lossy()))
                });
                if let Some(best_inst) = installers.into_iter().next() {
                    settings.installed_version = info.remote_version.clone();
                    settings.installed_commit_sha = commit_sha.clone();
                    settings.last_checked_at = chrono::Utc::now().to_rfc3339();
                    let _ = save_settings(&settings);
                    spawn_installer_and_relaunch(&best_inst)?;
                    return Ok(format!(
                        "Mise à jour v{} installée depuis {repo}@{branch}. Redémarrage…",
                        info.remote_version
                    ));
                }
            }

            // Otherwise compile from source using cargo if available
            let mut cargo_cmd = Command::new("cargo");
            cargo_cmd
                .current_dir(&src_dir)
                .args(["build", "--release", "-p", "canvas-desktop"]);
            #[cfg(windows)]
            cargo_cmd.creation_flags(CREATE_NO_WINDOW);
            let build_out = cargo_cmd.output().map_err(|e| {
                format!(
                    "Aucun installateur .exe précompilé sur {repo}@{branch} et Cargo n'est pas disponible ({e})."
                )
            })?;
            if !build_out.status.success() {
                let stderr = String::from_utf8_lossy(&build_out.stderr);
                return Err(format!(
                    "Échec de la compilation de la mise à jour depuis {branch} : {}",
                    stderr.lines().last().unwrap_or("erreur cargo")
                ));
            }
            let built_exe = src_dir.join("target").join("release").join("MashFlow.exe");
            if !built_exe.is_file() {
                return Err("Binaire MashFlow.exe introuvable après compilation.".to_string());
            }

            settings.installed_commit_sha = commit_sha.clone();
            settings.last_checked_at = chrono::Utc::now().to_rfc3339();
            let _ = save_settings(&settings);
            swap_running_exe_and_relaunch(&built_exe)?;
            Ok(format!(
                "Mise à jour {} compilée et installée depuis {repo}@{branch}. Redémarrage…",
                info.short_sha
            ))
        }
    }
}

fn download_git_blob(
    client: &reqwest::blocking::Client,
    repo: &str,
    branch: &str,
    path: &str,
    blob_sha: &str,
    tokens: &[Option<String>],
) -> Result<Vec<u8>, String> {
    // 1. Try GitHub Git Blobs API with `Accept: application/vnd.github.raw`
    let blob_url = format!("{GITHUB_API_BASE}/repos/{repo}/git/blobs/{blob_sha}");
    for tok_opt in tokens {
        let mut req = client
            .get(&blob_url)
            .header("Accept", "application/vnd.github.raw")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(tok) = tok_opt {
            req = req.bearer_auth(tok);
        }
        if let Ok(resp) = req.send() {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes() {
                    if bytes.len() > 4 && &bytes[0..2] == b"MZ" {
                        return Ok(bytes.to_vec());
                    }
                    // In case GitHub returned JSON with base64 content
                    if let Ok(json_val) = serde_json::from_slice::<Value>(&bytes) {
                        if let Some(b64) = json_val.get("content").and_then(Value::as_str) {
                            let clean: String =
                                b64.chars().filter(|c| !c.is_whitespace()).collect();
                            use base64::Engine;
                            if let Ok(decoded) =
                                base64::engine::general_purpose::STANDARD.decode(clean)
                            {
                                if decoded.len() > 4 && &decoded[0..2] == b"MZ" {
                                    return Ok(decoded);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Fallback: raw contents API `/repos/{repo}/contents/{path}?ref={branch}`
    let contents_url = format!("{GITHUB_API_BASE}/repos/{repo}/contents/{path}?ref={branch}");
    for tok_opt in tokens {
        let mut req = client
            .get(&contents_url)
            .header("Accept", "application/vnd.github.raw")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(tok) = tok_opt {
            req = req.bearer_auth(tok);
        }
        if let Ok(resp) = req.send() {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes() {
                    if bytes.len() > 4 && &bytes[0..2] == b"MZ" {
                        return Ok(bytes.to_vec());
                    }
                }
            }
        }
    }

    Err(format!(
        "Impossible de télécharger le binaire {path} depuis {repo}@{branch}."
    ))
}

fn download_release_asset(
    client: &reqwest::blocking::Client,
    asset_api_url: &str,
    browser_download_url: &str,
    tokens: &[Option<String>],
) -> Result<Vec<u8>, String> {
    for url in [asset_api_url, browser_download_url] {
        if url.is_empty() {
            continue;
        }
        for tok_opt in tokens {
            let mut req = client
                .get(url)
                .header("Accept", "application/octet-stream")
                .header("X-GitHub-Api-Version", "2022-11-28");
            if let Some(tok) = tok_opt {
                req = req.bearer_auth(tok);
            }
            if let Ok(resp) = req.send() {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes() {
                        if bytes.len() > 4 && &bytes[0..2] == b"MZ" {
                            return Ok(bytes.to_vec());
                        }
                    }
                }
            }
        }
    }
    Err("Impossible de télécharger l'installateur depuis la release GitHub.".to_string())
}

fn validate_pe_executable(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 100_000 || &bytes[0..2] != b"MZ" {
        return Err(
            "Le fichier téléchargé n'est pas un exécutable Windows valide (en-tête MZ manquant)."
                .to_string(),
        );
    }
    let pe_offset = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    if pe_offset < 0x40 || pe_offset + 6 > bytes.len() || &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return Err(
            "Le fichier téléchargé n'est pas un exécutable PE valide (signature PE\\0\\0 absente)."
                .to_string(),
        );
    }
    let machine = u16::from_le_bytes([bytes[pe_offset + 4], bytes[pe_offset + 5]]);
    if !matches!(machine, 0x8664 | 0xAA64 | 0x014C) {
        return Err(format!(
            "Architecture PE non supportée (0x{machine:04X})."
        ));
    }
    Ok(())
}

fn spawn_installer_and_relaunch(installer_path: &std::path::Path) -> Result<(), String> {
    let current_exe = std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files\MashFlow\MashFlow.exe"));
    let installed_exe = std::env::var("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Programs").join("MashFlow").join("MashFlow.exe"))
        .unwrap_or_else(|_| current_exe.clone());
    let relaunch_exe = if installed_exe.exists() {
        installed_exe
    } else {
        current_exe
    };

    let ps_script = format!(
        "Start-Sleep -Milliseconds 650; \
         Start-Process -FilePath '{}' -ArgumentList '/SILENT','/SUPPRESSMSGBOXES','/NORESTART','/CLOSEAPPLICATIONS' -Wait; \
         if (Test-Path '{}') {{ Start-Process -FilePath '{}' }}",
        installer_path.display().to_string().replace('\'', "''"),
        relaunch_exe.display().to_string().replace('\'', "''"),
        relaunch_exe.display().to_string().replace('\'', "''"),
    );

    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        &ps_script,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .map_err(|e| format!("Impossible de lancer l'installateur de mise à jour : {e}"))?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(400));
        std::process::exit(0);
    });
    Ok(())
}

fn swap_running_exe_and_relaunch(new_exe_path: &std::path::Path) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let backup_exe = current_exe.with_extension(format!("old-{stamp}.exe"));

    // Rename the currently running executable so Windows unlocks its target path
    fs::rename(&current_exe, &backup_exe)
        .map_err(|e| format!("Impossible de renommer l'exécutable en cours : {e}"))?;
    if let Err(e) = fs::copy(new_exe_path, &current_exe) {
        let _ = fs::rename(&backup_exe, &current_exe);
        return Err(format!("Impossible de copier le nouvel exécutable : {e}"));
    }

    let _ = Command::new(&current_exe).spawn();
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(300));
        std::process::exit(0);
    });
    Ok(())
}
