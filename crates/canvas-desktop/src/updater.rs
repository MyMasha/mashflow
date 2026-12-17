//! Native GitHub Releases Auto-Updater for MashFlow targeting `https://github.com/MyMasha/mashflow`.
//!
//! Works out of the box with zero GitHub token on the public repository by querying
//! `/releases/latest` (with a zero-rate-limit `github.com/.../releases/latest` web redirect
//! fallback) and downloading the compiled Windows `.exe` installer directly from GitHub's
//! public release CDN (`browser_download_url`), verifying size, SHA-256 digest, and PE headers.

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
const GITHUB_WEB_BASE: &str = "https://github.com";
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
        // Ignore legacy 1.26.3 alias so real 1.x versions are preferred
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
    /// Automatically check GitHub Releases on `MyMasha/mashflow` at startup and every 30 min.
    pub auto_check: bool,
    /// Automatically download and install updates as soon as they are detected.
    pub auto_install: bool,
    /// Target GitHub repository (`owner/repo`). Defaults to `MyMasha/mashflow`.
    pub repo: String,
    /// Legacy branch setting kept for backwards-compatible deserialization of existing `updater.json`.
    pub branch: String,
    /// Last semantic version installed (`1.0.0`, etc.).
    pub installed_version: String,
    /// Last release tag / commit identifier installed by the updater.
    pub installed_commit_sha: String,
    /// Last asset digest / blob SHA installed by the updater.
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
    /// Prebuilt `.exe` installer or executable attached to a GitHub Release.
    ReleaseAsset {
        repo: String,
        #[serde(default)]
        tag_name: String,
        asset_api_url: String,
        browser_download_url: String,
        name: String,
        size: u64,
        is_installer: bool,
        #[serde(default)]
        expected_sha256: Option<String>,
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
    // Always sync `installed_version` to the running binary's compiled version.
    cfg.installed_version = CURRENT_VERSION.to_string();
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

/// Returns candidate tokens. For the public default repository (`MyMasha/mashflow`), unauthenticated
/// access (`None`) is attempted FIRST so stale/unrelated user tokens never interfere, falling back
/// to configured tokens if the anonymous IP hits GitHub's 60 req/hr API rate limit.
fn candidate_tokens(gh: &crate::github::GitHubSettings, public_first: bool) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = Vec::new();
    if public_first {
        out.push(None);
    }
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
    if !public_first {
        out.push(None);
    }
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

fn extract_sha256_from_text(text: &str) -> Option<String> {
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("sha256") && !lower.contains("sha-256") {
            continue;
        }
        for token in line.split(|c: char| !c.is_ascii_hexdigit()) {
            if token.len() == 64 {
                return Some(token.to_ascii_lowercase());
            }
        }
    }
    None
}

#[derive(Clone, Debug)]
struct ParsedRelease {
    tag_name: String,
    version_str: String,
    version_tuple: (u32, u32, u32),
    title: String,
    published_at: String,
    author: String,
    artifact: UpdateArtifact,
}

/// Extracts the Windows `.exe` installer (or standalone executable) from a single GitHub Release JSON.
/// Returns `None` if the release is a draft, prerelease, or has no `.exe` asset attached yet.
fn extract_release_exe(repo: &str, rel_json: &Value) -> Option<ParsedRelease> {
    if rel_json.get("draft").and_then(Value::as_bool) == Some(true)
        || rel_json.get("prerelease").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }

    let raw_tag = rel_json
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let tag_clean = raw_tag
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();
    let tag_tuple = if tag_clean.is_empty() {
        (0, 0, 0)
    } else {
        parse_semver(&tag_clean)
    };

    let assets = rel_json.get("assets").and_then(Value::as_array)?;
    let body_sha = rel_json
        .get("body")
        .and_then(Value::as_str)
        .and_then(extract_sha256_from_text);

    // Prefer `MashFlow-Setup-*.exe` installer over any raw `.exe`.
    let mut best_asset: Option<(bool, (u32, u32, u32), UpdateArtifact)> = None;
    for asset in assets {
        let name = asset
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".exe") {
            continue;
        }
        let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
        if size < 100_000 {
            continue;
        }
        let is_installer = lower.contains("setup") || lower.contains("install");
        let extracted = extract_setup_version(&name);
        let asset_ver_tuple = if extracted > (0, 0, 1) {
            extracted
        } else if tag_tuple > (0, 0, 0) {
            tag_tuple
        } else {
            continue;
        };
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
        if browser_download_url.is_empty() && asset_api_url.is_empty() {
            continue;
        }
        let expected_sha256 = asset
            .get("digest")
            .and_then(Value::as_str)
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
            .map(|h| h.to_ascii_lowercase())
            .or_else(|| body_sha.clone());

        let art = UpdateArtifact::ReleaseAsset {
            repo: repo.to_string(),
            tag_name: raw_tag.clone(),
            asset_api_url,
            browser_download_url,
            name,
            size,
            is_installer,
            expected_sha256,
        };
        let replace = match &best_asset {
            None => true,
            Some((prev_inst, prev_ver, _)) => {
                (is_installer && !prev_inst)
                    || (is_installer == *prev_inst && asset_ver_tuple > *prev_ver)
            }
        };
        if replace {
            best_asset = Some((is_installer, asset_ver_tuple, art));
        }
    }

    let (_, version_tuple, artifact) = best_asset?;
    let version_str = format!(
        "{}.{}.{}",
        version_tuple.0, version_tuple.1, version_tuple.2
    );
    let title = rel_json
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            rel_json
                .get("body")
                .and_then(Value::as_str)
                .and_then(|b| b.lines().find(|l| !l.trim().is_empty()))
                .map(|l| l.trim().trim_start_matches('#').trim().to_string())
        })
        .unwrap_or_else(|| format!("Release {raw_tag}"));
    let published_at = rel_json
        .get("published_at")
        .or_else(|| rel_json.get("created_at"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let author = rel_json
        .pointer("/author/login")
        .and_then(Value::as_str)
        .unwrap_or("MyMasha")
        .to_string();

    Some(ParsedRelease {
        tag_name: if raw_tag.is_empty() {
            format!("v{version_str}")
        } else {
            raw_tag
        },
        version_str,
        version_tuple,
        title,
        published_at,
        author,
        artifact,
    })
}

/// Parses a release tag (e.g. `v1.0.2`) from a GitHub web redirect URL (`.../releases/tag/v1.0.2`).
fn parse_tag_from_redirect_url(final_url: &str) -> Option<String> {
    let idx = final_url.find("/releases/tag/")?;
    let rest = &final_url[idx + "/releases/tag/".len()..];
    let tag = rest
        .split(['?', '#', '/'])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(tag.to_string())
}

/// Zero-API-rate-limit public fallback: resolves `https://github.com/{repo}/releases/latest`
/// redirect -> `/releases/tag/vX.Y.Z` and verifies `MashFlow-Setup-X.Y.Z.exe` via HTTP HEAD.
fn check_latest_release_via_web_redirect(
    client: &reqwest::blocking::Client,
    web_base: &str,
    repo: &str,
) -> Result<ParsedRelease, String> {
    let redirect_url = format!("{}/{repo}/releases/latest", web_base.trim_end_matches('/'));
    let resp = client
        .head(&redirect_url)
        .send()
        .or_else(|_| client.get(&redirect_url).send())
        .map_err(|e| format!("Erreur réseau vers GitHub Releases : {e}"))?;
    let final_url = resp.url().as_str().to_string();
    let tag = parse_tag_from_redirect_url(&final_url).ok_or_else(|| {
        format!("Impossible de déterminer la dernière release publique pour {repo}.")
    })?;
    let ver_tuple = parse_semver(&tag);
    let ver_str = format!("{}.{}.{}", ver_tuple.0, ver_tuple.1, ver_tuple.2);
    let name = format!("MashFlow-Setup-{ver_str}.exe");
    let dl_url = format!(
        "{}/{repo}/releases/download/{tag}/{name}",
        web_base.trim_end_matches('/')
    );
    let head = client
        .head(&dl_url)
        .send()
        .map_err(|e| format!("Impossible de vérifier l'installateur {name} : {e}"))?;
    if !head.status().is_success() {
        return Err(format!(
            "Aucun installateur {name} trouvé sur la release publique {tag}."
        ));
    }
    let size = head
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);

    Ok(ParsedRelease {
        tag_name: tag.clone(),
        version_str: ver_str.clone(),
        version_tuple: ver_tuple,
        title: format!("MashFlow v{ver_str}"),
        published_at: String::new(),
        author: "MyMasha".to_string(),
        artifact: UpdateArtifact::ReleaseAsset {
            repo: repo.to_string(),
            tag_name: tag,
            asset_api_url: String::new(),
            browser_download_url: dl_url,
            name,
            size,
            is_installer: true,
            expected_sha256: None,
        },
    })
}

/// Checks public GitHub Releases on `https://github.com/MyMasha/mashflow` for updates.
/// Works without any GitHub token and respects GitHub's official `Latest` release tag.
pub fn check_for_update(
    settings: &UpdaterSettings,
    gh: &crate::github::GitHubSettings,
) -> Result<UpdateCheckResult, String> {
    check_for_update_with_endpoints(settings, gh, GITHUB_API_BASE, GITHUB_WEB_BASE)
}

fn check_for_update_with_endpoints(
    settings: &UpdaterSettings,
    gh: &crate::github::GitHubSettings,
    api_base: &str,
    web_base: &str,
) -> Result<UpdateCheckResult, String> {
    let repo = if settings.repo.trim().is_empty() {
        DEFAULT_UPDATE_REPO
    } else {
        settings.repo.trim()
    };
    if !crate::github::is_valid_full_name(repo) {
        return Err(format!("Nom de dépôt de mise à jour invalide : « {repo} »."));
    }

    let client = http_client(20)?;
    let public_first = repo.eq_ignore_ascii_case(DEFAULT_UPDATE_REPO);
    let tokens = candidate_tokens(gh, public_first);
    let api_root = api_base.trim_end_matches('/');

    // 1. Query GitHub's official `/releases/latest` first (works anonymously on public repos
    //    and guarantees we follow the latest public release, never an older legacy higher-semver tag).
    let latest_url = format!("{api_root}/repos/{repo}/releases/latest");
    let mut parsed: Option<ParsedRelease> = None;
    let mut api_error: Option<String> = None;

    match get_json_with_tokens(&client, &latest_url, &tokens) {
        Ok((rel_json, working_token)) => {
            if let Some(found) = extract_release_exe(repo, &rel_json) {
                parsed = Some(found);
            } else {
                // Latest release exists but has no `.exe` attached yet (e.g. CI still building):
                // check the most recent published releases chronologically as fallback.
                let list_url = format!("{api_root}/repos/{repo}/releases?per_page=5");
                let list_tok = vec![working_token];
                if let Ok((list_json, _)) = get_json_with_tokens(&client, &list_url, &list_tok) {
                    if let Some(arr) = list_json.as_array() {
                        for item in arr {
                            if let Some(found) = extract_release_exe(repo, item) {
                                parsed = Some(found);
                                break;
                            }
                        }
                    }
                }
            }
        }
        Err(err) => {
            api_error = Some(err);
        }
    }

    // 2. Zero-rate-limit public web redirect fallback when the GitHub REST API fails
    //    (e.g. unauthenticated 60 req/hr IP rate limit on shared networks).
    if parsed.is_none() {
        match check_latest_release_via_web_redirect(&client, web_base, repo) {
            Ok(found) => {
                parsed = Some(found);
            }
            Err(web_err) => {
                if let Some(e) = api_error {
                    return Err(format!(
                        "Impossible de vérifier les releases publiques de {repo} ({e} ; {web_err})."
                    ));
                }
                return Err(format!(
                    "Aucune release Windows (.exe) trouvée sur {repo} ({web_err})."
                ));
            }
        }
    }

    let rel = parsed.ok_or_else(|| {
        format!("Aucune release Windows (.exe) disponible sur https://github.com/{repo}/releases.")
    })?;

    let current_ver_tuple = parse_semver(CURRENT_VERSION);
    let update_available = rel.version_tuple > current_ver_tuple;

    Ok(UpdateCheckResult {
        repo: repo.to_string(),
        branch: "releases".to_string(),
        remote_version: rel.version_str,
        remote_sha: rel.tag_name.clone(),
        short_sha: rel.tag_name,
        commit_message: rel.title,
        commit_date: rel.published_at,
        author: rel.author,
        update_available,
        artifact: rel.artifact,
    })
}

/// Downloads and applies the update from the latest public GitHub Release on `MyMasha/mashflow`,
/// then spawns the Windows installer (or executable swap) so `MashFlow` restarts updated.
pub fn download_and_apply_update(
    info: &UpdateCheckResult,
    mut settings: UpdaterSettings,
    gh: &crate::github::GitHubSettings,
) -> Result<String, String> {
    // Re-check live before downloading so we always grab the freshest published ReleaseAsset.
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

    let public_first = info.repo.eq_ignore_ascii_case(DEFAULT_UPDATE_REPO);
    let tokens = candidate_tokens(gh, public_first);
    let update_dir = crate::store::data_dir().join("updates");
    fs::create_dir_all(&update_dir).map_err(|e| format!("Dossier de mise à jour : {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&update_dir, fs::Permissions::from_mode(0o700));
    }

    match &info.artifact {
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
            if let Some(sha) = expected_sha256 {
                settings.installed_blob_sha = sha.clone();
            }
            settings.last_checked_at = chrono::Utc::now().to_rfc3339();
            let _ = save_settings(&settings);

            if *is_installer {
                spawn_installer_and_relaunch(&dest_path)?;
            } else {
                swap_running_exe_and_relaunch(&dest_path)?;
            }
            Ok(format!(
                "Mise à jour v{} téléchargée ({:.1} Mo). Installation et redémarrage de MashFlow…",
                info.remote_version,
                bytes.len() as f64 / (1024.0 * 1024.0)
            ))
        }
    }
}

/// Downloads a GitHub Release `.exe` asset, prioritizing the public CDN `browser_download_url`
/// (zero token, zero API rate limit) before falling back to the authenticated REST `asset_api_url`.
fn download_release_asset(
    client: &reqwest::blocking::Client,
    asset_api_url: &str,
    browser_download_url: &str,
    tokens: &[Option<String>],
) -> Result<Vec<u8>, String> {
    // 1. Direct public CDN download (works anonymously for all public GitHub Releases)
    if !browser_download_url.is_empty() {
        if let Ok(resp) = client
            .get(browser_download_url)
            .header("Accept", "application/octet-stream")
            .send()
        {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes() {
                    if bytes.len() > 4 && &bytes[0..2] == b"MZ" {
                        return Ok(bytes.to_vec());
                    }
                }
            }
        }
    }

    // 2. Fallback via GitHub REST asset API (supports private forks/mirrors with tokens)
    if !asset_api_url.is_empty() {
        for tok_opt in tokens {
            let mut req = client
                .get(asset_api_url)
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

    #[test]
    fn extract_release_exe_prefers_setup_installer_and_reads_sha256_digest() {
        let sha = "a".repeat(64);
        let rel = serde_json::json!({
            "tag_name": "v1.0.1",
            "name": "MashFlow — PC v1.0.1",
            "draft": false,
            "prerelease": false,
            "published_at": "2026-12-18T10:00:00Z",
            "author": {"login": "ProjectMasha"},
            "assets": [
                {
                    "name": "MashFlow-Mobile-1.0.18.apk",
                    "size": 314732,
                    "browser_download_url": "https://github.com/MyMasha/mashflow/releases/download/v1.0.1/MashFlow-Mobile-1.0.18.apk"
                },
                {
                    "name": "MashFlow.exe",
                    "size": 9000000,
                    "browser_download_url": "https://github.com/MyMasha/mashflow/releases/download/v1.0.1/MashFlow.exe"
                },
                {
                    "name": "MashFlow-Setup-1.0.1.exe",
                    "size": 8984144,
                    "digest": format!("sha256:{sha}"),
                    "url": "https://api.github.com/repos/MyMasha/mashflow/releases/assets/42",
                    "browser_download_url": "https://github.com/MyMasha/mashflow/releases/download/v1.0.1/MashFlow-Setup-1.0.1.exe"
                }
            ]
        });
        let parsed = extract_release_exe("MyMasha/mashflow", &rel).expect("must extract setup exe");
        assert_eq!(parsed.tag_name, "v1.0.1");
        assert_eq!(parsed.version_str, "1.0.1");
        assert_eq!(parsed.version_tuple, (1, 0, 1));
        match parsed.artifact {
            UpdateArtifact::ReleaseAsset {
                name,
                is_installer,
                expected_sha256,
                browser_download_url,
                ..
            } => {
                assert_eq!(name, "MashFlow-Setup-1.0.1.exe");
                assert!(is_installer);
                assert_eq!(expected_sha256.as_deref(), Some(sha.as_str()));
                assert!(browser_download_url.ends_with("/MashFlow-Setup-1.0.1.exe"));
            }
        }
    }

    #[test]
    fn public_releases_latest_check_works_without_token_and_downloads_via_cdn() {
        use sha2::{Digest, Sha256};
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // Build a minimal valid PE payload (> 100 KB) to test direct CDN download + SHA-256 + PE check
        let mut fake_pe = vec![0u8; 105_000];
        fake_pe[0] = b'M';
        fake_pe[1] = b'Z';
        let pe_off: u32 = 0x80;
        fake_pe[0x3C..0x40].copy_from_slice(&pe_off.to_le_bytes());
        fake_pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        fake_pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes()); // x86_64
        fake_pe[0x86..0x88].copy_from_slice(&3u16.to_le_bytes()); // 3 sections
        fake_pe[0x98..0x9A].copy_from_slice(&0x020Bu16.to_le_bytes()); // PE32+
        let mut hasher = Sha256::new();
        hasher.update(&fake_pe);
        let pe_sha: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        let pe_len = fake_pe.len();

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        let pe_bytes_srv = fake_pe.clone();
        let pe_sha_srv = pe_sha.clone();
        let server = std::thread::spawn(move || {
            for round in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                // Public checks & CDN downloads must never require an Authorization header!
                assert!(
                    !req.to_ascii_lowercase().contains("authorization:"),
                    "public release request must not send Authorization header: {first}"
                );
                if round == 0 && first.starts_with("GET /repos/MyMasha/mashflow/releases/latest ") {
                    let body = format!(
                        r#"{{"tag_name":"v1.0.0","name":"MashFlow v1.0.0","draft":false,"prerelease":false,"assets":[{{"name":"MashFlow-Setup-1.0.0.exe","size":{pe_len},"digest":"sha256:{pe_sha_srv}","browser_download_url":"http://127.0.0.1:{port}/dl/MashFlow-Setup-1.0.0.exe"}}]}}"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else if round == 1
                    && first.starts_with("GET /repos/MyMasha/mashflow/releases/latest ")
                {
                    let body = format!(
                        r#"{{"tag_name":"v1.0.1","name":"MashFlow v1.0.1","draft":false,"prerelease":false,"assets":[{{"name":"MashFlow-Setup-1.0.1.exe","size":{pe_len},"digest":"sha256:{pe_sha_srv}","browser_download_url":"http://127.0.0.1:{port}/dl/MashFlow-Setup-1.0.1.exe"}}]}}"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else if first.starts_with("GET /dl/MashFlow-Setup-1.0.1.exe ") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        pe_bytes_srv.len()
                    );
                    let _ = stream.write_all(hdr.as_bytes());
                    let _ = stream.write_all(&pe_bytes_srv);
                }
                let _ = stream.flush();
            }
        });

        let base = format!("http://127.0.0.1:{port}");
        let settings = UpdaterSettings::default();
        let empty_gh = crate::github::GitHubSettings::default();

        // 1. Running v1.0.0 against latest v1.0.0 -> up to date (never downgrades to old v1.0.32!)
        let r0 = check_for_update_with_endpoints(&settings, &empty_gh, &base, &base)
            .expect("v1.0.0 check");
        assert_eq!(r0.remote_version, "1.0.0");
        assert_eq!(r0.short_sha, "v1.0.0");
        assert!(!r0.update_available);

        // 2. Latest release bumped to v1.0.1 -> update available + direct anonymous CDN download succeeds
        let r1 = check_for_update_with_endpoints(&settings, &empty_gh, &base, &base)
            .expect("v1.0.1 check");
        assert_eq!(r1.remote_version, "1.0.1");
        assert!(r1.update_available);
        let UpdateArtifact::ReleaseAsset {
            asset_api_url,
            browser_download_url,
            expected_sha256,
            ..
        } = r1.artifact;
        let client = http_client(10).unwrap();
        let downloaded =
            download_release_asset(&client, &asset_api_url, &browser_download_url, &[None])
                .expect("public CDN download");
        assert_eq!(downloaded.len(), pe_len);
        verify_sha256(&downloaded, expected_sha256.as_deref().unwrap()).expect("sha256 ok");
        validate_pe_executable(&downloaded).expect("PE ok");

        let _ = server.join();
    }

    #[test]
    fn web_redirect_fallback_resolves_latest_release_when_api_is_rate_limited() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind redirect mock");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let resp = if first.starts_with("GET /repos/MyMasha/mashflow/releases/latest ") {
                    let body = r#"{"message":"API rate limit exceeded"}"#;
                    format!(
                        "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else if first.contains("/MyMasha/mashflow/releases/latest ") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/MyMasha/mashflow/releases/tag/v1.0.2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if first.contains("/MyMasha/mashflow/releases/tag/v1.0.2 ") {
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else if first.contains("/MyMasha/mashflow/releases/download/v1.0.2/MashFlow-Setup-1.0.2.exe ") {
                    "HTTP/1.1 200 OK\r\nContent-Length: 9123456\r\nConnection: close\r\n\r\n"
                        .to_string()
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                };
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        let base = format!("http://127.0.0.1:{port}");
        let settings = UpdaterSettings::default();
        let empty_gh = crate::github::GitHubSettings::default();
        let res = check_for_update_with_endpoints(&settings, &empty_gh, &base, &base)
            .expect("web redirect fallback must succeed on API rate limit");
        assert_eq!(res.remote_version, "1.0.2");
        assert_eq!(res.short_sha, "v1.0.2");
        assert!(res.update_available);
        match res.artifact {
            UpdateArtifact::ReleaseAsset {
                name,
                size,
                browser_download_url,
                ..
            } => {
                assert_eq!(name, "MashFlow-Setup-1.0.2.exe");
                assert_eq!(size, 9_123_456);
                assert!(browser_download_url.ends_with("/releases/download/v1.0.2/MashFlow-Setup-1.0.2.exe"));
            }
        }
        let _ = server.join();
    }
}
