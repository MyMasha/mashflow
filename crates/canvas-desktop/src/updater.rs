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
        #[serde(default)]
        expected_sha256: Option<String>,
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
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &body).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, &path).is_err() {
        fs::write(&path, body).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&tmp);
    }
    crate::providers::restrict_permissions(&path);
    Ok(())
}

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("Client HTTP : {e}"))
}

/// Resolves an optional organization token from the runtime environment (`MASHFLOW_GITHUB_ORG_TOKEN`,
/// `MASHFLOW_ORG_TOKEN`, `GH_TOKEN`, or `GITHUB_TOKEN`). Never embeds hardcoded credentials in the binary.
pub fn default_mymasha_org_token() -> String {
    [
        "MASHFLOW_GITHUB_ORG_TOKEN",
        "MASHFLOW_ORG_TOKEN",
        "GH_TOKEN",
        "GITHUB_TOKEN",
    ]
    .iter()
    .find_map(|key| {
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
    .unwrap_or_default()
}

/// Returns candidate tokens in priority order:
/// 1. Organization token (`org_token`)
/// 2. Personal token (`token`)
/// 3. Environment variable (`MASHFLOW_ORG_TOKEN` / `GH_TOKEN` / `GITHUB_TOKEN`)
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
    let env_tok = default_mymasha_org_token();
    if !env_tok.is_empty() {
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
    let current_ver_tuple = parse_semver(CURRENT_VERSION);

    // 2. Check GitHub Releases (`/releases?per_page=10` + `/releases/latest`) for the newest release
    //    that actually has a compiled `.exe` installer attached!
    let mut release_artifact: Option<UpdateArtifact> = None;
    let mut release_ver_tuple = (0u32, 0u32, 0u32);
    let mut release_ver_str = String::new();

    let inspect_release_json = |rel_json: &Value,
                                best_art: &mut Option<UpdateArtifact>,
                                best_tuple: &mut (u32, u32, u32),
                                best_str: &mut String| {
        let tag_str = rel_json
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .trim_start_matches('v')
            .trim_start_matches('V')
            .to_string();
        let tag_tuple = if tag_str.is_empty() {
            (0, 0, 0)
        } else {
            parse_semver(&tag_str)
        };
        if let Some(assets) = rel_json.get("assets").and_then(Value::as_array) {
            for asset in assets {
                let name = asset
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let lower = name.to_ascii_lowercase();
                if !lower.ends_with(".exe") {
                    continue;
                }
                let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
                if size < 100_000 {
                    continue;
                }
                let extracted = extract_setup_version(&name);
                let asset_ver_tuple = if extracted > (0, 0, 1) {
                    extracted
                } else {
                    tag_tuple
                };
                if asset_ver_tuple > *best_tuple {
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
                    let expected_sha256 = asset
                        .get("digest")
                        .and_then(Value::as_str)
                        .and_then(|d| d.strip_prefix("sha256:"))
                        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
                        .map(|h| h.to_ascii_lowercase());
                    let is_installer = lower.contains("setup") || lower.contains("install");
                    *best_tuple = asset_ver_tuple;
                    *best_str = format!(
                        "{}.{}.{}",
                        asset_ver_tuple.0, asset_ver_tuple.1, asset_ver_tuple.2
                    );
                    *best_art = Some(UpdateArtifact::ReleaseAsset {
                        repo: repo.to_string(),
                        asset_api_url,
                        browser_download_url,
                        name,
                        size,
                        is_installer,
                        expected_sha256,
                    });
                }
            }
        }
    };

    let releases_list_url = format!("{GITHUB_API_BASE}/repos/{repo}/releases?per_page=10");
    if let Ok((rel_list_json, _)) = get_json_with_tokens(&client, &releases_list_url, &single_tok) {
        if let Some(arr) = rel_list_json.as_array() {
            for rel_json in arr {
                inspect_release_json(
                    rel_json,
                    &mut release_artifact,
                    &mut release_ver_tuple,
                    &mut release_ver_str,
                );
            }
        }
    }
    if release_artifact.is_none() {
        let rel_url = format!("{GITHUB_API_BASE}/repos/{repo}/releases/latest");
        if let Ok((rel_json, _)) = get_json_with_tokens(&client, &rel_url, &single_tok) {
            inspect_release_json(
                &rel_json,
                &mut release_artifact,
                &mut release_ver_tuple,
                &mut release_ver_str,
            );
        }
    }

    // 3. Inspect the `main` branch tree for prebuilt installers/binaries in `release/desktop/`
    let mut tree_artifact: Option<UpdateArtifact> = None;
    let mut tree_ver_tuple = (0u32, 0u32, 0u32);
    let mut tree_ver_str = String::new();
    let mut source_tag_ver = CURRENT_VERSION.to_string();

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
                if let Some(ver_part) = path.strip_prefix("desktop-version-") {
                    if !ver_part.contains('/')
                        && parse_semver(ver_part) > parse_semver(&source_tag_ver)
                    {
                        source_tag_ver = ver_part.trim().to_string();
                    }
                }
                let lower = path.to_ascii_lowercase();
                if lower.ends_with(".exe") && lower.contains("mashflow-setup") && size >= 100_000 {
                    installer_candidates.push((path, sha, size));
                } else if (lower.ends_with("/mashflow.exe") || lower == "mashflow.exe")
                    && size >= 100_000
                {
                    exe_candidates.push((path, sha, size));
                }
            }

            // Sort installer candidates by highest version (`MashFlow-Setup-1.0.14.exe` > `1.0.13`)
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
                let ver_t = extract_setup_version(&path);
                if ver_t > (0, 0, 1) {
                    tree_ver_tuple = ver_t;
                    tree_ver_str = format!("{}.{}.{}", ver_t.0, ver_t.1, ver_t.2);
                }
                tree_artifact = Some(UpdateArtifact::GitBlob {
                    repo: repo.to_string(),
                    branch: branch.to_string(),
                    path,
                    blob_sha,
                    size,
                    is_installer: true,
                });
            } else if let Some((path, blob_sha, size)) = exe_candidates.into_iter().next() {
                tree_ver_tuple = parse_semver(&source_tag_ver);
                tree_ver_str = source_tag_ver.clone();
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

    // 4. Pick the artifact with the highest compiled binary version!
    // Never advertise a version whose `.exe` hasn't finished building on GitHub Actions yet.
    let (artifact, detected_remote_version, best_ver_tuple) =
        if let Some(rel_art) = release_artifact.filter(|_| release_ver_tuple >= tree_ver_tuple) {
            (
                rel_art,
                release_ver_str,
                release_ver_tuple,
            )
        } else if let Some(t_art) = tree_artifact {
            (t_art, tree_ver_str, tree_ver_tuple)
        } else {
            (
                UpdateArtifact::SourceBranch {
                    repo: repo.to_string(),
                    branch: branch.to_string(),
                    commit_sha: remote_sha.clone(),
                },
                CURRENT_VERSION.to_string(),
                current_ver_tuple,
            )
        };

    let update_available = best_ver_tuple > current_ver_tuple;

    Ok(UpdateCheckResult {
        repo: repo.to_string(),
        branch: branch.to_string(),
        remote_version: if detected_remote_version.is_empty() {
            CURRENT_VERSION.to_string()
        } else {
            detected_remote_version
        },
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
    // Re-check live before downloading so we always grab the freshest ReleaseAsset / GitBlob
    // and never use a stale cached artifact from before GitHub Actions finished building.
    let fresh_info = match check_for_update(&settings, gh) {
        Ok(fresh) if parse_semver(&fresh.remote_version) >= parse_semver(&info.remote_version) => {
            fresh
        }
        _ => info.clone(),
    };
    let info = &fresh_info;

    if parse_semver(&info.remote_version) <= parse_semver(CURRENT_VERSION) {
        return Err(format!(
            "Vous utilisez déjà la dernière version disponible (v{CURRENT_VERSION})."
        ));
    }

    let tokens = candidate_tokens(gh);
    let update_dir = crate::store::data_dir().join("updates");
    fs::create_dir_all(&update_dir).map_err(|e| format!("Dossier de mise à jour : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&update_dir, fs::Permissions::from_mode(0o700));
    }

    match &info.artifact {
        UpdateArtifact::GitBlob {
            repo,
            branch,
            path,
            blob_sha,
            size,
            is_installer,
        } => {
            if !crate::github::is_valid_full_name(repo) {
                return Err(format!("Nom de dépôt invalide : « {repo} »."));
            }
            if *is_installer {
                let blob_ver = extract_setup_version(path);
                if blob_ver > (0, 0, 1) && blob_ver <= parse_semver(CURRENT_VERSION) {
                    return Err(format!(
                        "L'installateur v{} est encore en cours de compilation sur GitHub Actions. Réessayez dans ~1 minute.",
                        info.remote_version
                    ));
                }
            }
            let client = http_client(180)?;
            let bytes = download_git_blob(&client, repo, branch, path, blob_sha, &tokens)?;
            if *size > 0 && bytes.len() as u64 != *size {
                return Err(format!(
                    "Intégrité du binaire compromise : taille reçue ({}) différente de la taille attendue ({size}).",
                    bytes.len()
                ));
            }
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
            size,
            is_installer,
            expected_sha256,
            ..
        } => {
            if *is_installer {
                let asset_ver = extract_setup_version(name);
                if asset_ver > (0, 0, 1) && asset_ver <= parse_semver(CURRENT_VERSION) {
                    return Err(format!(
                        "L'installateur v{} est encore en cours de compilation sur GitHub Actions. Réessayez dans ~1 minute.",
                        info.remote_version
                    ));
                }
            }
            let safe_name = std::path::Path::new(name)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty() && *s != "." && *s != "..")
                .ok_or_else(|| format!("Nom de fichier de mise à jour invalide : « {name} »"))?;
            let client = http_client(180)?;
            let bytes =
                download_release_asset(&client, asset_api_url, browser_download_url, &tokens)?;
            if *size > 0 && bytes.len() as u64 != *size {
                return Err(format!(
                    "Intégrité de l'installateur compromise : taille reçue ({}) différente de la taille attendue ({size}).",
                    bytes.len()
                ));
            }
            if let Some(expected) = expected_sha256 {
                verify_sha256(&bytes, expected)?;
            }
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
            if !crate::github::is_valid_branch_name(branch) {
                return Err(format!("Nom de branche invalide : « {branch} »."));
            }
            let src_dir = update_dir.join("repo-main");
            let auth_tok = tokens.iter().flatten().next().cloned().unwrap_or_default();
            let remote_url = format!("https://github.com/{repo}.git");
            let apply_git_auth = |cmd: &mut Command| {
                cmd.stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .env("GIT_TERMINAL_PROMPT", "0")
                    .env("GCM_INTERACTIVE", "never");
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
                let fetch_out =
                    crate::github::run_command_with_timeout(&mut fetch_cmd, Duration::from_secs(60))
                        .map_err(|e| format!("Échec de git fetch sur {repo}@{branch} : {e}"))?;
                if !fetch_out.status.success() {
                    return Err(format!(
                        "Échec de git fetch sur la branche {branch} depuis {repo}."
                    ));
                }

                let mut reset_cmd = Command::new("git");
                reset_cmd
                    .current_dir(&src_dir)
                    .args(["reset", "--hard", "FETCH_HEAD"])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .env("GIT_TERMINAL_PROMPT", "0")
                    .env("GCM_INTERACTIVE", "never");
                #[cfg(windows)]
                reset_cmd.creation_flags(CREATE_NO_WINDOW);
                let reset_out =
                    crate::github::run_command_with_timeout(&mut reset_cmd, Duration::from_secs(30))
                        .map_err(|e| format!("Échec de git reset --hard : {e}"))?;
                if !reset_out.status.success() {
                    return Err(format!(
                        "Échec de la réinitialisation locale sur {repo}@{branch}."
                    ));
                }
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
                let out = crate::github::run_command_with_timeout(
                    &mut clone_cmd,
                    Duration::from_secs(120),
                )
                .map_err(|e| format!("Impossible d'exécuter git clone : {e}"))?;
                if !out.status.success() {
                    return Err(format!(
                        "Échec du téléchargement de la branche {branch} depuis {repo}."
                    ));
                }
            }

            // Check if the cloned repo contains a newer prebuilt installer in `release/desktop`
            let rel_desk = src_dir.join("release").join("desktop");
            if let Ok(rd) = fs::read_dir(&rel_desk) {
                let mut installers: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                            && extract_setup_version(&p.to_string_lossy())
                                > parse_semver(CURRENT_VERSION)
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
                .args(["build", "--release", "-p", "canvas-desktop"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GCM_INTERACTIVE", "never");
            #[cfg(windows)]
            cargo_cmd.creation_flags(CREATE_NO_WINDOW);
            let build_out = crate::github::run_command_with_timeout(
                &mut cargo_cmd,
                Duration::from_secs(600),
            )
            .map_err(|e| {
                format!(
                    "Aucun installateur .exe précompilé sur {repo}@{branch} et Cargo n'est pas disponible ou a expiré ({e})."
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

fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual_hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !actual_hex.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(format!(
            "Somme de contrôle SHA-256 invalide (attendu : {}, calculé : {actual_hex}).",
            expected_hex.trim()
        ));
    }
    Ok(())
}

fn validate_pe_executable(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 100_000 || &bytes[0..2] != b"MZ" {
        return Err(
            "Le fichier téléchargé n'est pas un exécutable Windows valide (en-tête MZ manquant)."
                .to_string(),
        );
    }
    let pe_offset = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    let Some(pe_end) = pe_offset.checked_add(26) else {
        return Err(
            "Le fichier téléchargé n'est pas un exécutable PE valide (offset PE hors limites)."
                .to_string(),
        );
    };
    if pe_offset < 0x40 || pe_end > bytes.len() || &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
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
    let num_sections = u16::from_le_bytes([bytes[pe_offset + 6], bytes[pe_offset + 7]]);
    if num_sections == 0 || num_sections > 96 {
        return Err("En-tête COFF PE invalide (nombre de sections incohérent).".to_string());
    }
    let opt_magic = u16::from_le_bytes([bytes[pe_offset + 24], bytes[pe_offset + 25]]);
    if !matches!(opt_magic, 0x010B | 0x020B) {
        return Err(format!(
            "En-tête OptionalHeader PE invalide (0x{opt_magic:04X})."
        ));
    }
    Ok(())
}

/// Cleans up any leftover `MashFlow.old-*.exe` backup binaries from previous self-updates.
pub fn cleanup_old_exe_backups() {
    let Ok(current_exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = current_exe.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower.contains(".old-") && lower.ends_with(".exe") {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

fn spawn_installer_and_relaunch(installer_path: &std::path::Path) -> Result<(), String> {
    let pid = std::process::id();
    let current_exe = std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files\MashFlow\MashFlow.exe"));
    let default_installed_exe = std::env::var("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Programs").join("MashFlow").join("MashFlow.exe"))
        .unwrap_or_else(|_| current_exe.clone());

    // Target the directory of the currently running executable first so whichever MashFlow.exe
    // the user is running gets updated in-place!
    let target_dir = current_exe
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| {
            default_installed_exe
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\MashFlow"))
        });

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let backup_exe = current_exe.with_extension(format!("old-{stamp}.exe"));

    // Rename the currently running executable immediately so Windows unlocks `MashFlow.exe`
    // before Inno Setup even starts!
    let _ = fs::rename(&current_exe, &backup_exe);

    let esc = |p: &std::path::Path| p.display().to_string().replace('\'', "''");
    let dir_arg = format!("/DIR=\"{}\"", target_dir.display()).replace('\'', "''");

    let ps_script = format!(
        "Wait-Process -Id {pid} -Timeout 8 -ErrorAction SilentlyContinue; \
         Stop-Process -Id {pid} -Force -ErrorAction SilentlyContinue; \
         Start-Sleep -Milliseconds 350; \
         Start-Process -FilePath '{inst}' -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/FORCECLOSEAPPLICATIONS','{dir_arg}' -Wait; \
         $cur = '{cur}'; \
         $def = '{def}'; \
         $bak = '{bak}'; \
         if ((-not (Test-Path $cur)) -and (Test-Path $def)) {{ Copy-Item -Path $def -Destination $cur -Force -ErrorAction SilentlyContinue }}; \
         if ((Test-Path $cur) -and ($cur -ne $def) -and (Test-Path (Split-Path $def -Parent))) {{ Copy-Item -Path $cur -Destination $def -Force -ErrorAction SilentlyContinue }}; \
         if (-not (Test-Path $cur) -and (Test-Path $bak)) {{ Move-Item -Path $bak -Destination $cur -Force -ErrorAction SilentlyContinue }}; \
         if (Test-Path $cur) {{ Remove-Item -Path $bak -Force -ErrorAction SilentlyContinue; Start-Process -FilePath $cur }} \
         elseif (Test-Path $def) {{ Start-Process -FilePath $def }}",
        inst = esc(installer_path),
        dir_arg = dir_arg,
        cur = esc(&current_exe),
        def = esc(&default_installed_exe),
        bak = esc(&backup_exe),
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
    if let Err(e) = cmd.spawn() {
        let _ = fs::rename(&backup_exe, &current_exe);
        return Err(format!("Impossible de lancer l'installateur de mise à jour : {e}"));
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(250));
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
        std::thread::sleep(Duration::from_millis(250));
        std::process::exit(0);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn default_mymasha_org_token_resolves_from_env_and_defaults_empty() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let keys = [
            "MASHFLOW_GITHUB_ORG_TOKEN",
            "MASHFLOW_ORG_TOKEN",
            "GH_TOKEN",
            "GITHUB_TOKEN",
        ];
        let saved: Vec<(&str, Option<String>)> = keys
            .iter()
            .map(|&k| (k, std::env::var(k).ok()))
            .collect();

        for &k in &keys {
            std::env::remove_var(k);
        }
        assert_eq!(
            default_mymasha_org_token(),
            "",
            "must never embed a hardcoded credential when env vars are unset"
        );

        let synthetic = "ghp_testSyntheticTokenValue1234567890";
        std::env::set_var("MASHFLOW_GITHUB_ORG_TOKEN", synthetic);
        assert_eq!(default_mymasha_org_token(), synthetic);
        assert!(crate::github::validate_token(&default_mymasha_org_token()).is_ok());

        for (k, prev) in saved {
            if let Some(v) = prev {
                std::env::set_var(k, v);
            } else {
                std::env::remove_var(k);
            }
        }
    }

    #[test]
    fn validate_pe_executable_rejects_huge_e_lfanew_without_overflow() {
        let mut fake = vec![0u8; 105_000];
        fake[0] = b'M';
        fake[1] = b'Z';
        // Write 0xFFFF_FFF0 at 0x3C
        fake[0x3C..0x40].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert!(validate_pe_executable(&fake).is_err());

        // Also test u32::MAX (0xFFFF_FFFF) for checked_add overflow safety
        fake[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(validate_pe_executable(&fake).is_err());
    }
}
