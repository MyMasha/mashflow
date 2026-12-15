use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExplorerFileKind {
    Code(String),
    Markdown,
    Image,
    Pdf,
    Binary,
}

#[derive(Clone, Debug)]
pub(crate) enum ExplorerPreviewContent {
    Text {
        content: String,
        line_count: usize,
        truncated: bool,
    },
    Image {
        abs_path: String,
        dimensions: Option<(u32, u32)>,
    },
    Pdf {
        page_estimate: usize,
        summary: String,
        abs_path: String,
    },
    Binary {
        hex_preview: String,
    },
    Error(String),
}

#[derive(Clone, Debug)]
pub(crate) struct ExplorerPreview {
    pub rel_path: String,
    pub name: String,
    pub kind: ExplorerFileKind,
    pub size_bytes: u64,
    pub modified_label: String,
    pub raw_markdown: bool,
    pub content: ExplorerPreviewContent,
}

#[derive(Clone, Debug)]
pub(crate) struct ExplorerEntry {
    pub rel_path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_label: String,
    pub depth: usize,
}

/// Maximum single-file upload size into a project workspace (100 MB).
pub(crate) const EXPLORER_MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
/// Maximum bytes read for inline text/code preview (256 KB).
pub(crate) const EXPLORER_MAX_PREVIEW_BYTES: usize = 256 * 1024;

/// Strictly validates and resolves a workspace-relative path against `workspace_root`.
/// Rejects directory traversal (`..`), absolute paths, drive prefixes, and symlinks/junctions
/// escaping `workspace_root`. Never exposes system paths in error messages.
pub(crate) fn validate_explorer_path(
    workspace_root: &std::path::Path,
    rel_path: &str,
) -> Result<std::path::PathBuf, String> {
    let canonical_root = std::fs::canonicalize(workspace_root)
        .map_err(|_| "400 Bad Request: racine du projet introuvable ou inaccessible.".to_string())?;
    let trimmed = rel_path.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed == "." {
        return Ok(canonical_root);
    }
    if trimmed.starts_with('/')
        || trimmed.contains(':')
        || trimmed.contains('\0')
        || trimmed.split('/').any(|seg| seg == "..")
    {
        return Err(
            "403 Forbidden: traversée de répertoire ou chemin absolu interdit.".to_string(),
        );
    }
    let rel_candidate = std::path::Path::new(&trimmed);
    let mut joined = canonical_root.clone();
    for comp in rel_candidate.components() {
        match comp {
            std::path::Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s == ".." || s.contains(':') || s.contains('\0') {
                    return Err(
                        "403 Forbidden: segment de chemin non autorisé.".to_string(),
                    );
                }
                joined.push(part);
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => {
                return Err(
                    "403 Forbidden: traversée de répertoire (..) ou chemin absolu rejeté."
                        .to_string(),
                );
            }
        }
    }
    // Check the longest existing ancestor to ensure no symlink or junction escapes canonical_root.
    let mut probe = joined.as_path();
    while !probe.exists() {
        if let Some(parent) = probe.parent() {
            probe = parent;
        } else {
            break;
        }
    }
    if probe.exists() {
        let canonical_probe = std::fs::canonicalize(probe).map_err(|_| {
            "403 Forbidden: impossible de vérifier la cible du chemin.".to_string()
        })?;
        if !canonical_probe.starts_with(&canonical_root) {
            return Err(
                "403 Forbidden: lien symbolique ou cible hors de la racine du projet.".to_string(),
            );
        }
    }
    if let Ok(meta) = std::fs::symlink_metadata(&joined) {
        if meta.file_type().is_symlink() {
            let target_canon = std::fs::canonicalize(&joined).map_err(|_| {
                "403 Forbidden: lien symbolique invalide.".to_string()
            })?;
            if !target_canon.starts_with(&canonical_root) {
                return Err(
                    "403 Forbidden: lien symbolique pointant hors du projet.".to_string(),
                );
            }
        }
    }
    Ok(joined)
}

/// Converts a resolved path inside `workspace_root` back to a safe forward-slash relative path.
pub(crate) fn to_workspace_rel_path(
    workspace_root: &std::path::Path,
    target: &std::path::Path,
) -> Option<String> {
    let canon_root = std::fs::canonicalize(workspace_root).ok()?;
    let canon_target = std::fs::canonicalize(target).ok()?;
    let rel = canon_target.strip_prefix(&canon_root).ok()?;
    let out = rel
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    Some(out)
}

/// Formats a byte count into a human-readable string (`0 B`, `1.4 KB`, `3.2 MB`, `1.1 GB`).
pub(crate) fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Formats a `SystemTime` into a compact relative or date string.
pub(crate) fn format_modified_time(mtime: Option<std::time::SystemTime>) -> String {
    let Some(t) = mtime else {
        return "—".to_string();
    };
    let now = std::time::SystemTime::now();
    if let Ok(elapsed) = now.duration_since(t) {
        let secs = elapsed.as_secs();
        if secs < 60 {
            return "à l'instant".to_string();
        } else if secs < 3600 {
            return format!("il y a {}m", secs / 60);
        } else if secs < 86_400 {
            return format!("il y a {}h", secs / 3600);
        } else if secs < 86_400 * 30 {
            return format!("il y a {}j", secs / 86_400);
        }
    }
    if let Ok(dur) = t.duration_since(std::time::UNIX_EPOCH) {
        let days = dur.as_secs() / 86_400;
        let years = 1970 + days / 365;
        let rem_days = days % 365;
        let month = (rem_days / 30).clamp(1, 12);
        let day = (rem_days % 30).clamp(1, 28);
        return format!("{years:04}-{month:02}-{day:02}");
    }
    "—".to_string()
}

/// Classifies a filename by extension for preview and badge rendering.
pub(crate) fn classify_explorer_file(name: &str) -> (ExplorerFileKind, &'static str, egui::Color32) {
    let ext = std::path::Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "py" | "pyw" => (
            ExplorerFileKind::Code("python".into()),
            "PY",
            egui::Color32::from_rgb(0x5B, 0x9B, 0xD5),
        ),
        "rs" => (
            ExplorerFileKind::Code("rust".into()),
            "RS",
            egui::Color32::from_rgb(0xE0, 0x82, 0x56),
        ),
        "js" | "mjs" | "cjs" | "jsx" => (
            ExplorerFileKind::Code("javascript".into()),
            "JS",
            egui::Color32::from_rgb(0xE5, 0xC0, 0x5B),
        ),
        "ts" | "tsx" => (
            ExplorerFileKind::Code("typescript".into()),
            "TS",
            egui::Color32::from_rgb(0x4E, 0x94, 0xCE),
        ),
        "html" | "htm" | "jinja" | "j2" => (
            ExplorerFileKind::Code("html".into()),
            "HTML",
            egui::Color32::from_rgb(0xE0, 0x6C, 0x56),
        ),
        "css" | "scss" | "less" => (
            ExplorerFileKind::Code("css".into()),
            "CSS",
            egui::Color32::from_rgb(0x6D, 0x9E, 0xEB),
        ),
        "json" | "jsonl" | "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" => (
            ExplorerFileKind::Code(ext.clone()),
            "CFG",
            egui::Color32::from_rgb(0xA3, 0xBE, 0x8C),
        ),
        "md" | "markdown" | "mdx" => (
            ExplorerFileKind::Markdown,
            "MD",
            egui::Color32::from_rgb(0x88, 0xC0, 0xD0),
        ),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" => (
            ExplorerFileKind::Image,
            "IMG",
            egui::Color32::from_rgb(0xB4, 0x8E, 0xAD),
        ),
        "pdf" => (
            ExplorerFileKind::Pdf,
            "PDF",
            egui::Color32::from_rgb(0xE0, 0x6C, 0x75),
        ),
        "sh" | "bash" | "ps1" | "bat" | "cmd" => (
            ExplorerFileKind::Code("sh".into()),
            "SH",
            egui::Color32::from_rgb(0x98, 0xC3, 0x79),
        ),
        "sql" => (
            ExplorerFileKind::Code("sql".into()),
            "SQL",
            egui::Color32::from_rgb(0xD1, 0x9A, 0x66),
        ),
        "lua" | "luau" => (
            ExplorerFileKind::Code("lua".into()),
            "LUA",
            egui::Color32::from_rgb(0x56, 0xB6, 0xC2),
        ),
        "txt" | "log" | "csv" | "env" | "gitignore" | "dockerignore" | "xml" | "svg" => (
            ExplorerFileKind::Code("text".into()),
            "TXT",
            egui::Color32::from_rgb(0x9E, 0x9E, 0x9E),
        ),
        _ => {
            let lower = name.to_ascii_lowercase();
            if lower.starts_with(".env")
                || lower == ".gitignore"
                || lower == "dockerfile"
                || lower == "makefile"
                || lower == "requirements.txt"
            {
                (
                    ExplorerFileKind::Code("text".into()),
                    "TXT",
                    egui::Color32::from_rgb(0x9E, 0x9E, 0x9E),
                )
            } else {
                (
                    ExplorerFileKind::Binary,
                    "BIN",
                    egui::Color32::from_rgb(0x7C, 0x7C, 0x7C),
                )
            }
        }
    }
}

/// Copies/uploads one or more external files into `target_rel_dir` inside `workspace_root`
/// with collision-free naming (`name.ext`, `name-1.ext`, `name-2.ext`) and strict validation.
pub(crate) fn import_files_to_workspace_dir(
    workspace_root: &std::path::Path,
    target_rel_dir: &str,
    source_paths: &[std::path::PathBuf],
    max_file_size: u64,
) -> Result<Vec<String>, String> {
    let target_dir = validate_explorer_path(workspace_root, target_rel_dir)?;
    if !target_dir.exists() {
        std::fs::create_dir_all(&target_dir)
            .map_err(|_| "500 Internal Error: impossible de créer le dossier cible.".to_string())?;
    }
    if !target_dir.is_dir() {
        return Err("400 Bad Request: la cible n'est pas un dossier.".to_string());
    }
    let mut imported_rel_paths = Vec::new();
    for src in source_paths {
        if !src.exists() || src.is_dir() {
            continue;
        }
        let meta = std::fs::metadata(src)
            .map_err(|_| "400 Bad Request: impossible de lire les métadonnées du fichier.".to_string())?;
        if meta.len() > max_file_size {
            return Err(format!(
                "413 Payload Too Large: le fichier dépasse la limite autorisée ({}).",
                format_file_size(max_file_size)
            ));
        }
        let raw_name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "uploaded_file".to_string());
        let safe_name: String = raw_name
            .chars()
            .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'))
            .collect();
        let safe_name = if safe_name.trim().is_empty() || safe_name == "." || safe_name == ".." {
            "uploaded_file".to_string()
        } else {
            safe_name
        };
        let dst_path = resolve_collision_free_destination(&target_dir, &safe_name);
        // If the source is already the exact same file in the target folder, no copy needed
        let same_file = std::fs::canonicalize(src)
            .ok()
            .zip(std::fs::canonicalize(&dst_path).ok())
            .is_some_and(|(a, b)| a == b);
        if !same_file {
            std::fs::copy(src, &dst_path)
                .map_err(|_| "500 Internal Error: échec de la copie du fichier importé.".to_string())?;
        }
        if let Some(rel) = to_workspace_rel_path(workspace_root, &dst_path) {
            imported_rel_paths.push(rel);
        }
    }
    Ok(imported_rel_paths)
}

/// Computes a collision-free destination path (`stem.ext`, `stem-1.ext`, `stem-2.ext`, ...).
pub(crate) fn resolve_collision_free_destination(
    target_dir: &std::path::Path,
    file_name: &str,
) -> std::path::PathBuf {
    let candidate = target_dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let path_obj = std::path::Path::new(file_name);
    let (stem, ext) = match (path_obj.file_stem(), path_obj.extension()) {
        (Some(s), Some(e)) => (
            s.to_string_lossy().into_owned(),
            format!(".{}", e.to_string_lossy()),
        ),
        (Some(s), None) => (s.to_string_lossy().into_owned(), String::new()),
        _ => (file_name.to_string(), String::new()),
    };
    let mut counter = 1u32;
    loop {
        let next = target_dir.join(format!("{stem}-{counter}{ext}"));
        if !next.exists() {
            return next;
        }
        counter += 1;
    }
}

/// Moves a workspace file or folder into `dst_dir_rel` inside `workspace_root` safely.
pub(crate) fn move_explorer_entry(
    workspace_root: &std::path::Path,
    src_rel: &str,
    dst_dir_rel: &str,
) -> Result<String, String> {
    let src_path = validate_explorer_path(workspace_root, src_rel)?;
    let dst_dir = validate_explorer_path(workspace_root, dst_dir_rel)?;
    if !src_path.exists() {
        return Err("404 Not Found: élément source introuvable.".to_string());
    }
    if !dst_dir.is_dir() {
        return Err("400 Bad Request: la destination n'est pas un dossier.".to_string());
    }
    if src_path == dst_dir || dst_dir.starts_with(&src_path) {
        return Err(
            "400 Bad Request: impossible de déplacer un dossier dans lui-même.".to_string(),
        );
    }
    if src_path.parent() == Some(dst_dir.as_path()) {
        return to_workspace_rel_path(workspace_root, &src_path)
            .ok_or_else(|| "400 Bad Request: chemin relatif invalide.".to_string());
    }
    let name = src_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| "400 Bad Request: nom de fichier invalide.".to_string())?;
    let dst_path = resolve_collision_free_destination(&dst_dir, &name);
    if std::fs::rename(&src_path, &dst_path).is_err() {
        if src_path.is_file() {
            std::fs::copy(&src_path, &dst_path)
                .map_err(|_| "500 Internal Error: impossible de déplacer le fichier.".to_string())?;
            let _ = std::fs::remove_file(&src_path);
        } else {
            return Err("500 Internal Error: impossible de déplacer ce dossier.".to_string());
        }
    }
    to_workspace_rel_path(workspace_root, &dst_path)
        .ok_or_else(|| "500 Internal Error: chemin déplacé invalide.".to_string())
}

/// Loads a rich, safe preview of a file inside `workspace_root`.
pub(crate) fn load_explorer_preview(
    workspace_root: &std::path::Path,
    rel_path: &str,
) -> Result<ExplorerPreview, String> {
    let full_path = validate_explorer_path(workspace_root, rel_path)?;
    if !full_path.exists() || !full_path.is_file() {
        return Err("404 Not Found: fichier introuvable.".to_string());
    }
    let meta = std::fs::metadata(&full_path)
        .map_err(|_| "500 Internal Error: lecture des métadonnées impossible.".to_string())?;
    let size_bytes = meta.len();
    let modified_label = format_modified_time(meta.modified().ok());
    let name = full_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel_path.to_string());
    let clean_rel = to_workspace_rel_path(workspace_root, &full_path)
        .unwrap_or_else(|| rel_path.replace('\\', "/"));
    let (mut kind, _, _) = classify_explorer_file(&name);

    let content = match &kind {
        ExplorerFileKind::Image => {
            let dimensions = image::image_dimensions(&full_path).ok();
            ExplorerPreviewContent::Image {
                abs_path: full_path.to_string_lossy().into_owned(),
                dimensions,
            }
        }
        ExplorerFileKind::Pdf => {
            let bytes = std::fs::read(&full_path)
                .map(|mut b| {
                    b.truncate(EXPLORER_MAX_PREVIEW_BYTES);
                    b
                })
                .unwrap_or_default();
            let lossy = String::from_utf8_lossy(&bytes);
            let page_estimate = lossy.matches("/Type /Page").count().max(
                lossy
                    .matches("/Type/Page")
                    .count()
                    .saturating_sub(lossy.matches("/Type/Pages").count()),
            ).max(1);
            let header = bytes
                .iter()
                .take(16)
                .take_while(|&&b| b != b'\r' && b != b'\n')
                .map(|&b| b as char)
                .collect::<String>();
            let summary = format!(
                "En-tête : {}\nPages détectées : ~{}\nTaille : {}",
                if header.starts_with("%PDF") {
                    header
                } else {
                    "Document PDF".to_string()
                },
                page_estimate,
                format_file_size(size_bytes)
            );
            ExplorerPreviewContent::Pdf {
                page_estimate,
                summary,
                abs_path: full_path.to_string_lossy().into_owned(),
            }
        }
        ExplorerFileKind::Code(_) | ExplorerFileKind::Markdown => {
            use std::io::Read;
            let mut file = std::fs::File::open(&full_path)
                .map_err(|_| "500 Internal Error: impossible d'ouvrir le fichier.".to_string())?;
            let mut buf = vec![0u8; EXPLORER_MAX_PREVIEW_BYTES.min(size_bytes as usize + 1)];
            let n = file.read(&mut buf).unwrap_or(0);
            buf.truncate(n);
            let truncated = (size_bytes as usize) > n;
            if buf.iter().take(1024).any(|&b| b == 0) {
                kind = ExplorerFileKind::Binary;
                ExplorerPreviewContent::Binary {
                    hex_preview: format_hex_preview(&buf),
                }
            } else {
                let text = String::from_utf8_lossy(&buf).into_owned();
                let line_count = text.lines().count().max(1);
                ExplorerPreviewContent::Text {
                    content: text,
                    line_count,
                    truncated,
                }
            }
        }
        ExplorerFileKind::Binary => {
            use std::io::Read;
            let mut file = std::fs::File::open(&full_path)
                .map_err(|_| "500 Internal Error: impossible d'ouvrir le fichier.".to_string())?;
            let mut buf = vec![0u8; 4096.min(size_bytes as usize + 1)];
            let n = file.read(&mut buf).unwrap_or(0);
            buf.truncate(n);
            // If an unknown extension actually contains valid UTF-8 text without NUL bytes, preview it as text!
            if !buf.is_empty() && !buf.contains(&0) && std::str::from_utf8(&buf).is_ok() {
                kind = ExplorerFileKind::Code("text".into());
                let text = String::from_utf8_lossy(&buf).into_owned();
                let line_count = text.lines().count().max(1);
                ExplorerPreviewContent::Text {
                    content: text,
                    line_count,
                    truncated: (size_bytes as usize) > n,
                }
            } else {
                ExplorerPreviewContent::Binary {
                    hex_preview: format_hex_preview(&buf),
                }
            }
        }
    };

    Ok(ExplorerPreview {
        rel_path: clean_rel,
        name,
        kind,
        size_bytes,
        modified_label,
        raw_markdown: false,
        content,
    })
}

fn format_hex_preview(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (idx, chunk) in bytes.iter().take(256).collect::<Vec<_>>().chunks(16).enumerate() {
        out.push_str(&format!("{:04x}  ", idx * 16));
        for i in 0..16 {
            if let Some(&&b) = chunk.get(i) {
                out.push_str(&format!("{b:02x} "));
            } else {
                out.push_str("   ");
            }
        }
        out.push(' ');
        for &&b in chunk {
            let ch = if (0x20..=0x7e).contains(&b) {
                b as char
            } else {
                '.'
            };
            out.push(ch);
        }
        out.push('\n');
    }
    if out.is_empty() {
        "(Fichier vide — 0 octet)".to_string()
    } else {
        out
    }
}

/// Recursively lists the directory tree starting at `current_rel_dir` inside `workspace_root`,
/// expanding any directory present in `expanded_dirs` or matching `filter_query`.
pub(crate) fn list_explorer_tree(
    workspace_root: &std::path::Path,
    current_rel_dir: &str,
    expanded_dirs: &std::collections::HashSet<String>,
    filter_query: &str,
) -> Result<Vec<ExplorerEntry>, String> {
    let start_dir = validate_explorer_path(workspace_root, current_rel_dir)?;
    if !start_dir.exists() || !start_dir.is_dir() {
        return Err("404 Not Found: dossier courant introuvable.".to_string());
    }
    // PERF-03: Canonicalize workspace_root ONCE outside the loop so entries compute relative
    // paths via pure `strip_prefix` without calling `canonicalize` per file.
    let canon_root =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let filter_lower = filter_query.trim().to_lowercase();
    let mut out = Vec::new();
    let mut remaining_budget = 600usize;
    collect_explorer_entries(
        workspace_root,
        &canon_root,
        &start_dir,
        0,
        expanded_dirs,
        &filter_lower,
        &mut remaining_budget,
        &mut out,
    )?;
    Ok(out)
}

fn fast_rel_path(
    workspace_root: &std::path::Path,
    canon_root: &std::path::Path,
    path: &std::path::Path,
) -> Option<String> {
    let rel = path
        .strip_prefix(canon_root)
        .or_else(|_| path.strip_prefix(workspace_root))
        .ok()?;
    let rel_str = rel
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    if rel_str.is_empty() {
        None
    } else {
        Some(rel_str)
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_explorer_entries(
    workspace_root: &std::path::Path,
    canon_root: &std::path::Path,
    dir: &std::path::Path,
    depth: usize,
    expanded_dirs: &std::collections::HashSet<String>,
    filter_lower: &str,
    remaining_budget: &mut usize,
    out: &mut Vec<ExplorerEntry>,
) -> Result<(), String> {
    if depth > 8 || *remaining_budget == 0 {
        return Ok(());
    }
    let read = std::fs::read_dir(dir)
        .map_err(|_| "500 Internal Error: lecture du dossier impossible.".to_string())?;
    let mut entries: Vec<std::fs::DirEntry> = read.flatten().collect();
    entries.sort_by(|a, b| {
        let a_dir = a.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let b_dir = b.file_type().map(|t| t.is_dir()).unwrap_or(false);
        b_dir.cmp(&a_dir).then_with(|| {
            a.file_name()
                .to_string_lossy()
                .to_lowercase()
                .cmp(&b.file_name().to_string_lossy().to_lowercase())
        })
    });
    for entry in entries {
        if *remaining_budget == 0 {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".git" || name == "target" || name == "node_modules" {
            continue;
        }
        let Some(rel_path) = fast_rel_path(workspace_root, canon_root, &path) else {
            continue;
        };
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size_bytes = if is_dir {
            0
        } else {
            meta.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let modified_label = format_modified_time(meta.and_then(|m| m.modified().ok()));

        if !filter_lower.is_empty() {
            let matches_self = name.to_lowercase().contains(filter_lower)
                || rel_path.to_lowercase().contains(filter_lower);
            if is_dir {
                let mut child_entries = Vec::new();
                let _ = collect_explorer_entries(
                    workspace_root,
                    canon_root,
                    &path,
                    depth + 1,
                    expanded_dirs,
                    filter_lower,
                    remaining_budget,
                    &mut child_entries,
                );
                if (matches_self || !child_entries.is_empty()) && *remaining_budget > 0 {
                    *remaining_budget = remaining_budget.saturating_sub(1);
                    out.push(ExplorerEntry {
                        rel_path,
                        name,
                        is_dir: true,
                        size_bytes: 0,
                        modified_label,
                        depth,
                    });
                    out.extend(child_entries);
                }
            } else if matches_self && *remaining_budget > 0 {
                *remaining_budget = remaining_budget.saturating_sub(1);
                out.push(ExplorerEntry {
                    rel_path,
                    name,
                    is_dir: false,
                    size_bytes,
                    modified_label,
                    depth,
                });
            }
        } else {
            let is_expanded = expanded_dirs.contains(&rel_path);
            *remaining_budget = remaining_budget.saturating_sub(1);
            out.push(ExplorerEntry {
                rel_path: rel_path.clone(),
                name,
                is_dir,
                size_bytes,
                modified_label,
                depth,
            });
            if is_dir && is_expanded && *remaining_budget > 0 {
                let _ = collect_explorer_entries(
                    workspace_root,
                    canon_root,
                    &path,
                    depth + 1,
                    expanded_dirs,
                    filter_lower,
                    remaining_budget,
                    out,
                );
            }
        }
    }
    Ok(())
}


impl DesktopApp {
    pub(super) fn workspace_dir(&self) -> Option<std::path::PathBuf> {
        self.current_conversation()
            .and_then(|c| c.workspace_working_dir.clone())
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_dir())
    }

    pub(super) fn refresh_git(&mut self) {
        let Some(dir) = self.workspace_dir() else {
            self.git_files.clear();
            self.git_diff = None;
            return;
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut command = std::process::Command::new("git");
            command.current_dir(&dir).args(["status", "--porcelain=v1"]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0800_0000);
            }
            let output = command.output();
            let mut files = Vec::new();
            if let Ok(output) = output {
                for line in String::from_utf8_lossy(&output.stdout).lines() {
                    let chars: Vec<char> = line.chars().collect();
                    if chars.len() > 3 {
                        let status: String = chars[..2].iter().collect();
                        let path: String = chars[3..].iter().collect();
                        files.push((status.trim().to_string(), path.trim().to_string()));
                    }
                }
            }
            deliver(&tx, &ctx, Msg::Git(files));
        });
    }

    pub(super) fn load_diff(&mut self, path: String) {
        let Some(dir) = self.workspace_dir() else { return };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut command = std::process::Command::new("git");
            command.current_dir(&dir).args(["diff", "HEAD", "--", &path]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0800_0000);
            }
            let output = command.output();
            let mut text = output
                .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
                .unwrap_or_default();
            if text.trim().is_empty() {
                if let Ok(content) = std::fs::read_to_string(dir.join(&path)) {
                    text = content.lines().take(400).collect::<Vec<_>>().join("\n");
                }
            }
            if text.chars().count() > 40_000 {
                text = text.chars().take(40_000).collect();
            }
            deliver(&tx, &ctx, Msg::GitDiff(path, text));
        });
    }

    pub(super) fn context_limit(&self) -> u64 {
        // Use the model this conversation is really chatting with. Falling back to the global
        // default made the ring show the wrong window right after switching model.
        let conversation_model = self
            .current_conversation()
            .and_then(|conv| conv.llm_model.clone())
            .filter(|model| !model.trim().is_empty());
        match conversation_model {
            Some(model) => providers::context_limit(&model, self.llm.info().id),
            None => providers::context_limit(&self.llm.model(), self.llm.info().id),
        }
    }

    /// Drops the memoized context-token estimate; call it whenever the event list changes.
    pub(super) fn invalidate_context_tokens(&mut self) {
        self.context_tokens_cache = None;
        self.events_version = self.events_version.wrapping_add(1);
    }

    pub(super) fn context_tokens(&mut self) -> u64 {
        // The cache is keyed by the active model: switching model changes the window and the
        // ring must follow immediately instead of showing the previous model's numbers.
        let cache_key = self
            .current_conversation()
            .and_then(|conv| conv.llm_model.clone())
            .unwrap_or_default();
        if let Some((key, cached)) = self.context_tokens_cache.clone() {
            if key == cache_key {
                return cached;
            }
        }
        if self.events.is_empty() {
            return 0;
        }
        let limit = self.context_limit().max(1);
        let keep_tail = self.prefs.condenser_keep_tail.max(4);
        let max_tool_chars = self.prefs.condenser_max_tool_chars.max(200);
        let boundary = self.events.len().saturating_sub(keep_tail);
        let mut active_chars = 4800usize; // base system prompt + tool schemas estimate
        for (idx, ev) in self.events.iter().enumerate() {
            active_chars += ev.text.chars().count();
            if let Some(ref obs) = ev.observation {
                let obs_len = obs.chars().count();
                if self.prefs.condenser_enabled && idx < boundary {
                    active_chars += obs_len.min(max_tool_chars);
                } else {
                    active_chars += obs_len;
                }
            }
        }
        let estimated_active = (active_chars / 4) as u64;
        let value = if self.usage.last_prompt_tokens > 0 && self.usage.last_prompt_tokens <= limit {
            self.usage.last_prompt_tokens
        } else {
            estimated_active.min(limit)
        };
        self.context_tokens_cache = Some((cache_key, value));
        value
    }

    pub(super) fn format_session_dt(iso: &str) -> String {
        let months = [
            "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.",
            "nov.", "déc.",
        ];
        if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(iso) {
            let local = parsed.with_timezone(&chrono::Local);
            let m_idx = (local.format("%m").to_string().parse::<usize>().unwrap_or(1)).saturating_sub(1);
            let m_name = months.get(m_idx).copied().unwrap_or("oct.");
            return format!(
                "{} {} {}, {}",
                local.format("%d").to_string().trim_start_matches('0'),
                m_name,
                local.format("%Y"),
                local.format("%H:%M")
            );
        }
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M:%S%.f")
            .or_else(|_| chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M:%S"))
        {
            let local = naive.and_utc().with_timezone(&chrono::Local);
            let m_idx = (local.format("%m").to_string().parse::<usize>().unwrap_or(1)).saturating_sub(1);
            let m_name = months.get(m_idx).copied().unwrap_or("oct.");
            return format!(
                "{} {} {}, {}",
                local.format("%d").to_string().trim_start_matches('0'),
                m_name,
                local.format("%Y"),
                local.format("%H:%M")
            );
        }
        if iso.trim().is_empty() {
            "—".to_string()
        } else {
            iso.to_string()
        }
    }

    pub(super) fn draw_two_col_metric_row(
        ui: &mut egui::Ui,
        width: f32,
        left_label: &str,
        left_val: &str,
        right_label: &str,
        right_val: &str,
    ) {
        let row_h = 44.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::hover());
        let half = (width * 0.50).max(80.0);
        let left_clip = egui::Rect::from_min_max(
            rect.left_top(),
            egui::pos2(rect.left() + half - 10.0, rect.bottom()),
        );
        let right_clip = egui::Rect::from_min_max(
            egui::pos2(rect.left() + half + 6.0, rect.top()),
            rect.right_bottom(),
        );

        let lp = ui.painter().with_clip_rect(left_clip);
        lp.text(
            egui::pos2(left_clip.left(), rect.top() + 9.0),
            egui::Align2::LEFT_CENTER,
            left_label,
            egui::FontId::proportional(11.0),
            MUTED,
        );
        lp.text(
            egui::pos2(left_clip.left(), rect.top() + 27.0),
            egui::Align2::LEFT_CENTER,
            left_val,
            theme::semibold(12.5),
            TEXT,
        );

        let rp = ui.painter().with_clip_rect(right_clip);
        rp.text(
            egui::pos2(right_clip.left(), rect.top() + 9.0),
            egui::Align2::LEFT_CENTER,
            right_label,
            egui::FontId::proportional(11.0),
            MUTED,
        );
        rp.text(
            egui::pos2(right_clip.left(), rect.top() + 27.0),
            egui::Align2::LEFT_CENTER,
            right_val,
            theme::semibold(12.5),
            TEXT,
        );
    }

    pub(super) fn draw_context_panel(
        &mut self,
        root: &mut egui::Ui,
        anim_panel_w: f32,
        max_allowed_w: f32,
    ) {
        let limit = self.context_limit();
        let used = self.context_tokens();
        let fraction = (used as f32 / limit as f32).clamp(0.0, 1.0);
        let percent = (fraction * 100.0).round() as u32;
        let mut open = self.context_open;
        let current_conv = self.current_conversation().cloned();
        let sub_owner_id = current_conv.as_ref().map(|c| {
            c.parent_id
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .unwrap_or(c.id.as_str())
                .to_string()
        });
        let ws_dir = current_conv
            .as_ref()
            .and_then(|c| c.workspace_working_dir.clone());

        if self.right_panel_tab == RightPanelTab::Subagents && self.right_panel_width < 560.0 {
            self.right_panel_width = 600.0_f32.min(max_allowed_w);
        }
        self.right_panel_width = self.right_panel_width.clamp(250.0, max_allowed_w);
        let panel_w = anim_panel_w.max(240.0);

        egui::Panel::right("right-inspector-panel")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(anim_panel_w)
            .frame(
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgb(0x10, 0x10, 0x10))
                    .stroke(egui::Stroke::new(1.0, BORDER)),
            )
            .show(root, |outer_ui| {
                let panel_clip = outer_ui.max_rect();
                outer_ui.shrink_clip_rect(panel_clip);
                let full_panel_rect = egui::Rect::from_min_size(
                    panel_clip.left_top(),
                    egui::vec2(panel_w, panel_clip.height()),
                );
                let mut child_ui = outer_ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(full_panel_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child_ui.shrink_clip_rect(panel_clip);
                let ui = &mut child_ui;

                // ── Top Tab Bar (Codex Browser Tabs `[🌐 Nouvel onglet ×] +` + Contexte / Revue / Fichiers / Terminal) ──
                let (tab_bar_rect, _) =
                    ui.allocate_exact_size(egui::vec2(panel_w, 38.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    tab_bar_rect,
                    0.0,
                    egui::Color32::from_rgb(0x0D, 0x0D, 0x0D),
                );
                ui.painter().hline(
                    tab_bar_rect.x_range(),
                    tab_bar_rect.bottom(),
                    egui::Stroke::new(1.0, BORDER),
                );

                let browser_snap = crate::browser::ui_snapshot();
                let mut cursor_x = tab_bar_rect.left() + 8.0;

                // Browser tabs (Codex style: `[🌐 Nouvel onglet   ×]  +`)
                let max_browser_tabs_w = (panel_w - 340.0).clamp(100.0, 210.0);
                let tab_count = browser_snap.tabs.len().max(1);
                let each_tab_w = ((max_browser_tabs_w - 28.0) / tab_count as f32).clamp(86.0, 155.0);
                for (b_idx, b_tab) in browser_snap.tabs.iter().enumerate() {
                    if cursor_x + each_tab_w > tab_bar_rect.left() + max_browser_tabs_w {
                        break;
                    }
                    let is_active = self.right_panel_tab == RightPanelTab::Browser
                        && browser_snap.active_tab == b_idx;
                    let b_rect = egui::Rect::from_min_size(
                        egui::pos2(cursor_x, tab_bar_rect.center().y - 13.0),
                        egui::vec2(each_tab_w, 26.0),
                    );
                    let b_resp = ui
                        .interact(
                            b_rect,
                            egui::Id::new(("codex-browser-tab", &b_tab.id, b_idx)),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);

                    if is_active {
                        ui.painter().rect_filled(
                            b_rect,
                            6.0,
                            egui::Color32::from_rgb(0x1E, 0x1E, 0x1E),
                        );
                        ui.painter().rect_stroke(
                            b_rect,
                            6.0,
                            egui::Stroke::new(1.0, BORDER_STRONG),
                            egui::StrokeKind::Inside,
                        );
                    } else if b_resp.hovered() {
                        ui.painter().rect_filled(b_rect, 6.0, SURFACE);
                    }

                    // Globe icon on left of browser tab
                    let globe_c = egui::pos2(b_rect.left() + 13.0, b_rect.center().y);
                    let globe_col = if b_tab.loading {
                        GOLD
                    } else if is_active {
                        TEXT
                    } else {
                        MUTED
                    };
                    ui.painter()
                        .circle_stroke(globe_c, 5.2, egui::Stroke::new(1.2, globe_col));
                    ui.painter().hline(
                        (globe_c.x - 4.8)..=(globe_c.x + 4.8),
                        globe_c.y,
                        egui::Stroke::new(1.0, globe_col),
                    );
                    ui.painter().vline(
                        globe_c.x,
                        (globe_c.y - 4.8)..=(globe_c.y + 4.8),
                        egui::Stroke::new(1.0, globe_col),
                    );

                    // Truncated tab title
                    let title_clip = egui::Rect::from_min_max(
                        egui::pos2(b_rect.left() + 24.0, b_rect.top()),
                        egui::pos2(b_rect.right() - 22.0, b_rect.bottom()),
                    );
                    let display_title = if b_tab.title.trim().is_empty() {
                        self.tr("New tab", "Nouvel onglet")
                    } else {
                        b_tab.title.clone()
                    };
                    self.draw_truncated(
                        ui,
                        title_clip,
                        &display_title,
                        11.5,
                        if is_active || b_resp.hovered() { TEXT } else { MUTED },
                    );

                    // Close `×` button on browser tab
                    let x_rect = egui::Rect::from_center_size(
                        egui::pos2(b_rect.right() - 14.0, b_rect.center().y),
                        egui::vec2(28.0, 28.0),
                    );
                    let x_resp = ui
                        .interact(
                            x_rect,
                            egui::Id::new(("codex-browser-tab-close", &b_tab.id, b_idx)),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    theme::x(
                        ui.painter(),
                        x_rect.center(),
                        6.0,
                        if x_resp.hovered() { TEXT } else { MUTED },
                    );

                    if x_resp.clicked() {
                        crate::browser::ui_close_tab(b_idx);
                    } else if b_resp.clicked() {
                        crate::browser::ui_select_tab(b_idx);
                        self.right_panel_tab = RightPanelTab::Browser;
                    }
                    cursor_x = b_rect.right() + 4.0;
                }

                // `+` button to open a new browser tab
                let plus_rect = egui::Rect::from_center_size(
                    egui::pos2(cursor_x + 14.0, tab_bar_rect.center().y),
                    egui::vec2(28.0, 28.0),
                );
                let plus_resp = ui
                    .interact(
                        plus_rect,
                        egui::Id::new("codex-browser-new-tab-plus"),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(self.tr("New tab", "Nouvel onglet"));
                if plus_resp.hovered() {
                    ui.painter().rect_filled(plus_rect, 5.0, SURFACE);
                }
                theme::plus(
                    ui.painter(),
                    plus_rect,
                    if plus_resp.hovered() { TEXT } else { MUTED },
                    9.5,
                );
                if plus_resp.clicked() {
                    crate::browser::ui_new_tab();
                    self.right_panel_tab = RightPanelTab::Browser;
                    self.browser_url_input.clear();
                    self.browser_url_synced.clear();
                }
                cursor_x = plus_rect.right() + 8.0;

                // Subtle vertical separator between Browser tabs and Inspector tabs
                ui.painter().vline(
                    cursor_x - 4.0,
                    (tab_bar_rect.top() + 9.0)..=(tab_bar_rect.bottom() - 9.0),
                    egui::Stroke::new(1.0, BORDER),
                );

                let tab_subagents_count = sub_owner_id
                    .as_deref()
                    .map(|cid| crate::engine::list_subagent_summaries(cid).len())
                    .unwrap_or(0);
                let subagents_tab_label = if tab_subagents_count > 0 {
                    format!(
                        "{} ({tab_subagents_count})",
                        self.tr("Agents", "Sous-agents")
                    )
                } else {
                    self.tr("Agents", "Sous-agents")
                };
                let tabs = [
                    (RightPanelTab::Overview, self.tr("Context", "Contexte")),
                    (RightPanelTab::Subagents, subagents_tab_label),
                    (RightPanelTab::Review, self.tr("Review", "Revue")),
                    (RightPanelTab::Files, self.tr("Files", "Fichiers")),
                    (RightPanelTab::Terminal, "Terminal".to_string()),
                ];
                let right_icons_reserve =
                    if ws_dir.as_ref().is_some_and(|d| !d.trim().is_empty()) {
                        68.0
                    } else {
                        36.0
                    };
                // UI-CODE-18: Wrap right-panel tabs in a horizontal ScrollArea so Review/Files/Terminal
                // remain accessible at every panel width instead of disappearing behind `break;`.
                let tabs_area_rect = egui::Rect::from_min_max(
                    egui::pos2(cursor_x, tab_bar_rect.top()),
                    egui::pos2(
                        (tab_bar_rect.right() - right_icons_reserve).max(cursor_x + 40.0),
                        tab_bar_rect.bottom(),
                    ),
                );
                let mut tabs_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(tabs_area_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                egui::ScrollArea::horizontal()
                    .id_salt("right-panel-tabs-scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(&mut tabs_ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        for (tab, label) in tabs {
                            let active = self.right_panel_tab == tab;
                            let is_ctx_tab = tab == RightPanelTab::Overview;
                            let font = if active {
                                theme::semibold(11.0)
                            } else {
                                egui::FontId::proportional(11.0)
                            };
                            let galley = ui.painter().layout_no_wrap(
                                label.clone(),
                                font.clone(),
                                if active { TEXT } else { MUTED },
                            );
                            let pill_w = if is_ctx_tab {
                                galley.size().x + 28.0
                            } else {
                                galley.size().x + 14.0
                            };
                            let (pill_rect, resp) = ui.allocate_exact_size(
                                egui::vec2(pill_w, 28.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

                            if active {
                                ui.painter().rect_filled(
                                    pill_rect,
                                    6.0,
                                    egui::Color32::from_rgb(0x1E, 0x1E, 0x1E),
                                );
                                ui.painter().rect_stroke(
                                    pill_rect,
                                    6.0,
                                    egui::Stroke::new(1.0, BORDER_STRONG),
                                    egui::StrokeKind::Inside,
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(pill_rect, 6.0, SURFACE);
                            }

                            let mut text_x = pill_rect.left() + 7.0;
                            if is_ctx_tab {
                                let ring_c =
                                    egui::pos2(pill_rect.left() + 11.0, pill_rect.center().y);
                                theme::context_ring(
                                    ui.painter(),
                                    ring_c,
                                    5.0,
                                    fraction,
                                    if fraction >= 0.9 {
                                        RED
                                    } else if active {
                                        TEXT
                                    } else {
                                        MUTED
                                    },
                                );
                                text_x = pill_rect.left() + 20.0;
                            }
                            ui.painter().text(
                                egui::pos2(text_x, pill_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                &label,
                                font,
                                if active || resp.hovered() { TEXT } else { MUTED },
                            );

                            if resp.clicked() {
                                if self.right_panel_tab != tab {
                                    self.right_tab_anim_start = Instant::now();
                                }
                                self.right_panel_tab = tab;
                                if tab == RightPanelTab::Review {
                                    self.refresh_git();
                                }
                            }
                        }
                    });

                // Right side of tab bar: Folder icon + Close X (28x28 hitboxes - UI-CODE-22)
                let close_rect = egui::Rect::from_center_size(
                    egui::pos2(tab_bar_rect.right() - 18.0, tab_bar_rect.center().y),
                    egui::vec2(28.0, 28.0),
                );
                let close_resp = ui
                    .interact(
                        close_rect,
                        egui::Id::new("right-panel-close-x"),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                theme::x(
                    ui.painter(),
                    close_rect.center(),
                    8.5,
                    if close_resp.hovered() { TEXT } else { MUTED },
                );
                if close_resp.clicked() {
                    open = false;
                }

                if let Some(ref dir) = ws_dir.clone().filter(|d| !d.trim().is_empty()) {
                    let folder_btn = egui::Rect::from_center_size(
                        egui::pos2(tab_bar_rect.right() - 48.0, tab_bar_rect.center().y),
                        egui::vec2(28.0, 28.0),
                    );
                    let f_resp = ui
                        .interact(
                            folder_btn,
                            egui::Id::new("right-panel-open-ws"),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(dir);
                    theme::folder(
                        ui.painter(),
                        egui::Rect::from_center_size(folder_btn.center(), egui::vec2(14.0, 14.0)),
                        GOLD,
                        false,
                    );
                    if f_resp.clicked() {
                        let _ = std::process::Command::new("explorer").arg(dir).spawn();
                    }
                }

                // Body area constrained strictly to `panel_w` with smooth tab entrance glide
                let tab_raw_t = (self.right_tab_anim_start.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0);
                if tab_raw_t < 1.0 {
                    ui.ctx().request_repaint();
                }
                let tab_slide_y = (1.0 - theme::ease_out_cubic(tab_raw_t)) * 10.0;
                let body_rect = egui::Rect::from_min_max(
                    egui::pos2(full_panel_rect.left(), tab_bar_rect.bottom() + tab_slide_y),
                    full_panel_rect.right_bottom(),
                );
                let mut body_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );

                match self.right_panel_tab {
                    RightPanelTab::Browser => {
                        self.draw_browser_panel(&mut body_ui, panel_w);
                    }
                    RightPanelTab::Overview => {
                        let pad = 20.0;
                        let content_w = (panel_w - pad * 2.0).max(160.0);

                        let session_title = current_conv
                            .as_ref()
                            .map(|c| {
                                if c.title.trim().is_empty() {
                                    self.tr("Untitled session", "Session sans titre")
                                } else {
                                    c.title.clone()
                                }
                            })
                            .unwrap_or_else(|| "—".to_string());
                        let created_str = current_conv
                            .as_ref()
                            .map(|c| Self::format_session_dt(&c.created_at))
                            .unwrap_or_else(|| "—".to_string());
                        let updated_str = current_conv
                            .as_ref()
                            .map(|c| Self::format_session_dt(&c.updated_at))
                            .unwrap_or_else(|| "—".to_string());

                        let (active_prov_str, active_model) =
                            self.active_conversation_provider_and_model();
                        let active_provider = providers::provider(&active_prov_str).id;
                        let provider_label = providers::provider(active_provider).label.to_string();

                        // Filter to user & assistant messages only (matching reference Context sheet)
                        let raw_messages: Vec<ChatEvent> = self
                            .events
                            .iter()
                            .filter(|e| {
                                matches!(e.kind, ChatKind::User | ChatKind::Assistant)
                                    && !e.id.ends_with("-reasoning")
                                    && !e.text.trim().starts_with("<crash_recovery_directive>")
                                    && !e.text.trim().starts_with("<director_ai_intervention>")
                            })
                            .cloned()
                            .collect();
                        let user_msgs = raw_messages
                            .iter()
                            .filter(|e| matches!(e.kind, ChatKind::User))
                            .count();
                        let assistant_msgs = raw_messages
                            .iter()
                            .filter(|e| matches!(e.kind, ChatKind::Assistant))
                            .count();
                        let msg_count = user_msgs + assistant_msgs;

                        // Context breakdown character shares
                        let mut assistant_chars = 0usize;
                        let mut tool_chars = 0usize;
                        let mut other_chars = 0usize;
                        for ev in &self.events {
                            let c = ev.text.chars().count()
                                + ev.observation
                                    .as_ref()
                                    .map(|o| o.chars().count())
                                    .unwrap_or(0);
                            match ev.kind {
                                ChatKind::Assistant | ChatKind::Reasoning => assistant_chars += c,
                                ChatKind::Action | ChatKind::Observation => tool_chars += c,
                                ChatKind::User | ChatKind::Error => other_chars += c,
                            }
                        }
                        let total_chars = (assistant_chars + tool_chars + other_chars).max(1);
                        let assistant_pct = (assistant_chars as f32 / total_chars as f32) * 100.0;
                        let tool_pct = (tool_chars as f32 / total_chars as f32) * 100.0;
                        let other_pct = (100.0 - assistant_pct - tool_pct).max(0.0);

                        // Current Context Window token breakdown (consistent with Limite de contexte & Utilisation)
                        let ctx_prompt = used;
                        let ctx_cached = if self.usage.last_cached_tokens > 0 {
                            self.usage.last_cached_tokens.min(ctx_prompt)
                        } else if self.usage.prompt_tokens > 0 {
                            let ratio = (self.usage.cached_tokens as f64
                                / self.usage.prompt_tokens as f64)
                                .clamp(0.0, 0.995);
                            ((ctx_prompt as f64) * ratio).round() as u64
                        } else {
                            0
                        };
                        let ctx_input = ctx_prompt.saturating_sub(ctx_cached);
                        let ctx_output = if self.usage.last_completion_tokens > 0 {
                            self.usage.last_completion_tokens
                        } else if self.usage.calls > 0 {
                            (self.usage.completion_tokens / self.usage.calls).max(1)
                        } else {
                            self.usage.completion_tokens
                        };
                        let ctx_total = if ctx_prompt == 0 && ctx_output == 0 {
                            0
                        } else {
                            ctx_prompt + ctx_output
                        };
                        let ctx_percent = if limit > 0 {
                            ((ctx_total as f64 / limit as f64) * 100.0)
                                .round()
                                .clamp(0.0, 100.0) as u32
                        } else {
                            percent
                        };

                        // AI Cost: sum of the real per-model usage, each priced with the rate of
                        // the model that actually served the call. Pricing everything with the
                        // currently selected model was wrong as soon as the model changed (or when
                        // the router/provider alias answered with a different model).
                        let cost_prompt = if self.usage.prompt_tokens > 0 {
                            self.usage.prompt_tokens
                        } else {
                            ctx_prompt
                        };
                        let cost_cached = if self.usage.prompt_tokens > 0 {
                            self.usage.cached_tokens.min(cost_prompt)
                        } else {
                            ctx_cached
                        };
                        let cost_out = if self.usage.completion_tokens > 0 {
                            self.usage.completion_tokens
                        } else {
                            ctx_output
                        };
                        // Token counts shared with the "what-if" comparison table below.
                        let billable_in = cost_prompt.saturating_sub(cost_cached) as f64;
                        let cached_in = cost_cached as f64;
                        let out_t = cost_out as f64;
                        // Active/current model for display and pricing.
                        let billed_model = if !active_model.trim().is_empty() {
                            if active_model == "deepseek-chat" || active_model == "deepseek-v3" {
                                "deepseek-v4.1".to_string()
                            } else {
                                active_model.clone()
                            }
                        } else {
                            self.usage.last_model.clone()
                        };
                        let recorded_cost = self.usage.cost_usd();
                        let total_cost = if recorded_cost > 0.0 {
                            recorded_cost
                        } else {
                            providers::estimate_cost(
                                &billed_model,
                                active_provider,
                                cost_prompt,
                                cost_cached,
                                cost_out,
                            )
                        };

                        // Real measurement only: the live sliding-window rate while streaming,
                        // otherwise the speed reported by the provider for the last call.
                        // (A previous fallback *invented* a value from token counts, which is
                        // exactly why the displayed tk/s was wrong.)
                        let display_tks = self.tokens_per_sec_label();

                        egui::ScrollArea::vertical()
                            .id_salt("contexte-overview-scroll-v2")
                            .auto_shrink([false, false])
                            .show(&mut body_ui, |ui| {
                                ui.add_space(14.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(pad);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(content_w);

                                        // ── 1. 2-Column Metadata & Token Grid (Reference exact style) ──
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr("Session", "Session"),
                                            &session_title,
                                            &self.tr("Messages", "Messages"),
                                            &msg_count.to_string(),
                                        );
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr("Provider", "Fournisseur"),
                                            &provider_label,
                                            &self.tr("Model", "Modèle"),
                                            &billed_model,
                                        );
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr("Context limit", "Limite de contexte"),
                                            &format_number(limit),
                                            &self.tr("Total tokens", "Total des jetons"),
                                            &format_number(ctx_total),
                                        );
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr("Usage", "Utilisation"),
                                            &format!("{ctx_percent}%"),
                                            &self.tr("Input tokens", "Jetons d'entrée"),
                                            &format_number(ctx_input),
                                        );
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr("Output tokens", "Jetons de sortie"),
                                            &format_number(ctx_output),
                                            &self.tr("Speed (tk/s)", "Vitesse (tk/s)"),
                                            &display_tks,
                                        );
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr(
                                                "Cache tokens (read/write)",
                                                "Jetons de cache (lecture/écriture)",
                                            ),
                                            &format!("{} / 0", format_number(ctx_cached)),
                                            &self.tr("User messages", "Messages utilisateur"),
                                            &user_msgs.to_string(),
                                        );
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr("Assistant messages", "Messages de l'assistant"),
                                            &assistant_msgs.to_string(),
                                            &self.tr("Total cost", "Coût total"),
                                            &format!("{total_cost:.2} $US"),
                                        );
                                        Self::draw_two_col_metric_row(
                                            ui,
                                            content_w,
                                            &self.tr("Session created", "Session créée"),
                                            &created_str,
                                            &self.tr("Last activity", "Dernière activité"),
                                            &updated_str,
                                        );

                                        ui.add_space(16.0);

                                        // ── 2. Répartition du contexte (Segmented bar) ──
                                        let (dist_hdr, _) = ui.allocate_exact_size(
                                            egui::vec2(content_w, 20.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().text(
                                            egui::pos2(dist_hdr.left(), dist_hdr.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            self.tr("Context breakdown", "Répartition du contexte"),
                                            egui::FontId::proportional(11.5),
                                            MUTED,
                                        );

                                        ui.add_space(6.0);
                                        let (bar_rect, _) = ui.allocate_exact_size(
                                            egui::vec2(content_w, 6.0),
                                            egui::Sense::hover(),
                                        );
                                        let coral = egui::Color32::from_rgb(0xE2, 0x9B, 0x82);
                                        let amber = egui::Color32::from_rgb(0xE0, 0xB8, 0x5A);
                                        let grey_seg = egui::Color32::from_rgb(0x6E, 0x6E, 0x6E);
                                        ui.painter().rect_filled(bar_rect, 3.0, grey_seg);
                                        let w_assist =
                                            bar_rect.width() * (assistant_pct / 100.0).clamp(0.0, 1.0);
                                        let w_tools =
                                            bar_rect.width() * (tool_pct / 100.0).clamp(0.0, 1.0);
                                        if w_assist + w_tools > 0.0 {
                                            ui.painter().rect_filled(
                                                egui::Rect::from_min_size(
                                                    bar_rect.min,
                                                    egui::vec2(
                                                        (w_assist + w_tools).min(bar_rect.width()),
                                                        bar_rect.height(),
                                                    ),
                                                ),
                                                3.0,
                                                amber,
                                            );
                                        }
                                        if w_assist > 0.0 {
                                            ui.painter().rect_filled(
                                                egui::Rect::from_min_size(
                                                    bar_rect.min,
                                                    egui::vec2(w_assist, bar_rect.height()),
                                                ),
                                                3.0,
                                                coral,
                                            );
                                        }

                                        ui.add_space(6.0);
                                        let (leg_rect, _) = ui.allocate_exact_size(
                                            egui::vec2(content_w, 18.0),
                                            egui::Sense::hover(),
                                        );
                                        let mut lx = leg_rect.left();
                                        for (col, name, pct) in [
                                            (
                                                coral,
                                                self.tr("Assistant", "Assistant"),
                                                assistant_pct,
                                            ),
                                            (
                                                amber,
                                                self.tr("Tool calls", "Appels d'outils"),
                                                tool_pct,
                                            ),
                                            (grey_seg, self.tr("Other", "Autre"), other_pct),
                                        ] {
                                            ui.painter().circle_filled(
                                                egui::pos2(lx + 3.5, leg_rect.center().y),
                                                3.0,
                                                col,
                                            );
                                            let txt = format!("{name} {pct:.1}%");
                                            let gal = ui.painter().layout_no_wrap(
                                                txt,
                                                egui::FontId::proportional(11.0),
                                                MUTED,
                                            );
                                            let tw = gal.size().x;
                                            ui.painter().galley(
                                                egui::pos2(
                                                    lx + 10.0,
                                                    leg_rect.center().y - gal.size().y / 2.0,
                                                ),
                                                gal,
                                                MUTED,
                                            );
                                            lx += tw + 22.0;
                                        }

                                        ui.add_space(18.0);

                                        // ── 3. Prix selon l'IA (Reference dark table with In / Out / Total per model) ──
                                        let (price_hdr, _) = ui.allocate_exact_size(
                                            egui::vec2(content_w, 20.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().text(
                                            egui::pos2(price_hdr.left(), price_hdr.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            self.tr("Price by AI Model", "Prix selon l'IA"),
                                            egui::FontId::proportional(11.5),
                                            MUTED,
                                        );
                                        ui.add_space(4.0);

                                        let current_friendly =
                                            providers::display_model_name(&billed_model, active_provider);
                                        let current_tag = self.tr("Current", "Actuel");
                                        let current_label = format!("{current_friendly} ({current_tag})");
                                        let billed_norm = providers::normalize_model_id(&billed_model);

                                        let mut price_rows: Vec<(String, String, String, bool)> =
                                            vec![(
                                                current_label,
                                                billed_model.clone(),
                                                active_provider.to_string(),
                                                true,
                                            )];

                                        for used_m in &self.usage.models {
                                            let used_friendly = providers::display_model_name(
                                                &used_m.model,
                                                &used_m.provider,
                                            );
                                            let used_norm =
                                                providers::normalize_model_id(&used_m.model);
                                            if used_friendly != current_friendly
                                                && used_norm != billed_norm
                                                && !price_rows.iter().any(|(d, m, _, _)| {
                                                    d == &used_friendly
                                                        || providers::normalize_model_id(m)
                                                            == used_norm
                                                })
                                            {
                                                price_rows.push((
                                                    used_friendly,
                                                    used_m.model.clone(),
                                                    used_m.provider.clone(),
                                                    false,
                                                ));
                                            }
                                        }

                                        let recent_models = [
                                            ("Claude Opus 5.5", "claude-opus-5-5", "anthropic"),
                                            ("Claude Sonnet 5.5", "claude-sonnet-5-5", "anthropic"),
                                            ("Claude Haiku 5.5", "claude-haiku-5-5", "anthropic"),
                                            ("DeepSeek V4.1", "deepseek-v4.1", "deepseek"),
                                            (
                                                "DeepSeek R2 / Reasoner",
                                                "deepseek-reasoner",
                                                "deepseek",
                                            ),
                                            ("Gemini 2.5 Pro", "gemini-2.5-pro", "gemini"),
                                            ("Gemini 2.5 Flash", "gemini-2.5-flash", "gemini"),
                                            ("GPT-5", "gpt-5", "chatgpt"),
                                            ("GPT-4.1", "gpt-4.1", "chatgpt"),
                                            ("Qwen 3 Coder", "qwen3-coder", "opencode"),
                                            ("Ollama (Local)", "ollama", "ollama"),
                                            ("Local (URL)", "local", "local"),
                                        ];
                                        for (display, model_id, prov) in recent_models {
                                            let bench_norm = providers::normalize_model_id(model_id);
                                            if display == current_friendly
                                                || bench_norm == billed_norm
                                                || price_rows.iter().any(|(d, m, _, _)| {
                                                    d == display
                                                        || providers::normalize_model_id(m)
                                                            == bench_norm
                                                })
                                            {
                                                continue;
                                            }
                                            price_rows.push((
                                                display.to_string(),
                                                model_id.to_string(),
                                                prov.to_string(),
                                                false,
                                            ));
                                        }

                                        egui::Frame::NONE
                                            .fill(egui::Color32::from_rgb(0x13, 0x13, 0x13))
                                            .stroke(egui::Stroke::new(
                                                1.0,
                                                egui::Color32::from_rgb(0x24, 0x24, 0x24),
                                            ))
                                            .corner_radius(6.0)
                                            .show(ui, |ui| {
                                                let row_w = (content_w - 2.0).max(120.0);
                                                for (idx, (display, model_id, prov, is_current)) in
                                                    price_rows.iter().enumerate()
                                                {
                                                    let is_current = *is_current;
                                                    let (m_in_rate, m_cache_rate, m_out_rate) =
                                                        providers::model_rates(model_id, prov);
                                                    let m_in_cost = (billable_in * m_in_rate
                                                        + cached_in * m_cache_rate)
                                                        / 1_000_000.0;
                                                    let m_out_cost =
                                                        (out_t * m_out_rate) / 1_000_000.0;
                                                    let m_tot_cost = m_in_cost + m_out_cost;
                                                    let (r_rect, _) = ui.allocate_exact_size(
                                                        egui::vec2(row_w, 26.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    if idx > 0 {
                                                        ui.painter().hline(
                                                            r_rect.x_range(),
                                                            r_rect.top(),
                                                            egui::Stroke::new(
                                                                1.0,
                                                                egui::Color32::from_rgb(
                                                                    0x1E, 0x1E, 0x1E,
                                                                ),
                                                            ),
                                                        );
                                                    }
                                                    ui.painter().text(
                                                        egui::pos2(
                                                            r_rect.left() + 10.0,
                                                            r_rect.center().y,
                                                        ),
                                                        egui::Align2::LEFT_CENTER,
                                                        display,
                                                        if is_current {
                                                            theme::semibold(11.5)
                                                        } else {
                                                            egui::FontId::proportional(11.5)
                                                        },
                                                        if is_current { GOLD } else { TEXT_SOFT },
                                                    );
                                                    ui.painter().text(
                                                        egui::pos2(
                                                            r_rect.right() - 56.0,
                                                            r_rect.center().y,
                                                        ),
                                                        egui::Align2::RIGHT_CENTER,
                                                        format!(
                                                            "In: ${m_in_cost:.2} · Out: ${m_out_cost:.2}"
                                                        ),
                                                        egui::FontId::proportional(10.5),
                                                        MUTED,
                                                    );
                                                    ui.painter().text(
                                                        egui::pos2(
                                                            r_rect.right() - 10.0,
                                                            r_rect.center().y,
                                                        ),
                                                        egui::Align2::RIGHT_CENTER,
                                                        format!("${m_tot_cost:.2}"),
                                                        theme::semibold(11.0),
                                                        if is_current { GOLD } else { TEXT },
                                                    );
                                                }
                                            });

                                        ui.add_space(18.0);

                                        // ── 4. Messages bruts + ↓ Exporter la session (Reference exact style) ──
                                        let (raw_hdr, export_resp) = ui.allocate_exact_size(
                                            egui::vec2(content_w, 22.0),
                                            egui::Sense::click(),
                                        );
                                        ui.painter().text(
                                            egui::pos2(raw_hdr.left(), raw_hdr.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            self.tr("Raw messages", "Messages bruts"),
                                            egui::FontId::proportional(11.5),
                                            MUTED,
                                        );
                                        ui.painter().text(
                                            egui::pos2(raw_hdr.right(), raw_hdr.center().y),
                                            egui::Align2::RIGHT_CENTER,
                                            self.tr("↓ Export session", "↓ Exporter la session"),
                                            egui::FontId::proportional(11.5),
                                            if export_resp.hovered() { TEXT } else { MUTED },
                                        );
                                        if export_resp.clicked() {
                                            let mut dump = String::new();
                                            for ev in &self.events {
                                                dump.push_str(&format!(
                                                    "[{}] {} ({}): {}\n",
                                                    ev.timestamp, ev.title, ev.id, ev.text
                                                ));
                                            }
                                            ui.ctx().copy_text(dump);
                                            self.toast(
                                                self.tr(
                                                    "Session exported to clipboard.",
                                                    "Session exportée dans le presse-papiers.",
                                                ),
                                                false,
                                            );
                                        }

                                        ui.add_space(4.0);
                                        egui::Frame::NONE
                                            .fill(egui::Color32::from_rgb(0x13, 0x13, 0x13))
                                            .stroke(egui::Stroke::new(
                                                1.0,
                                                egui::Color32::from_rgb(0x24, 0x24, 0x24),
                                            ))
                                            .corner_radius(6.0)
                                            .show(ui, |ui| {
                                                let row_w = (content_w - 2.0).max(120.0);
                                                if raw_messages.is_empty() {
                                                    let (empty_r, _) = ui.allocate_exact_size(
                                                        egui::vec2(row_w, 32.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    ui.painter().text(
                                                        egui::pos2(
                                                            empty_r.left() + 12.0,
                                                            empty_r.center().y,
                                                        ),
                                                        egui::Align2::LEFT_CENTER,
                                                        self.tr("No messages.", "Aucun message."),
                                                        egui::FontId::proportional(11.5),
                                                        MUTED,
                                                    );
                                                }
                                                for (idx, ev) in raw_messages.iter().enumerate() {
                                                    let key = format!("raw_ev_{idx}_{}", ev.id);
                                                    let is_exp =
                                                        self.expanded_events.contains(&key);
                                                    let (r_rect, r_resp) = ui.allocate_exact_size(
                                                        egui::vec2(row_w, 28.0),
                                                        egui::Sense::click(),
                                                    );
                                                    let r_resp = r_resp.on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                    if r_resp.hovered() {
                                                        ui.painter().rect_filled(
                                                            r_rect,
                                                            0.0,
                                                            egui::Color32::from_rgb(
                                                                0x1B, 0x1B, 0x1B,
                                                            ),
                                                        );
                                                    }
                                                    if idx > 0 {
                                                        ui.painter().hline(
                                                            r_rect.x_range(),
                                                            r_rect.top(),
                                                            egui::Stroke::new(
                                                                1.0,
                                                                egui::Color32::from_rgb(
                                                                    0x1E, 0x1E, 0x1E,
                                                                ),
                                                            ),
                                                        );
                                                    }
                                                    let role_str = match ev.kind {
                                                        ChatKind::User => "user",
                                                        _ => "assistant",
                                                    };
                                                    let clean_id = ev
                                                        .id
                                                        .trim_end_matches("-thought")
                                                        .trim_end_matches("-reasoning");
                                                    let msg_id = if clean_id.is_empty() {
                                                        format!("msg_{idx:04}")
                                                    } else if clean_id.starts_with("msg_") {
                                                        clean_id.to_string()
                                                    } else {
                                                        format!("msg_{clean_id}")
                                                    };
                                                    let ts_label = if ev.timestamp.is_empty() {
                                                        updated_str.clone()
                                                    } else {
                                                        Self::format_session_dt(&ev.timestamp)
                                                    };

                                                    let left_clip = egui::Rect::from_min_max(
                                                        r_rect.left_top(),
                                                        egui::pos2(
                                                            (r_rect.right() - 125.0)
                                                                .max(r_rect.left() + 40.0),
                                                            r_rect.bottom(),
                                                        ),
                                                    );
                                                    let lp =
                                                        ui.painter().with_clip_rect(left_clip);
                                                    let role_gal = lp.layout_no_wrap(
                                                        role_str.to_string(),
                                                        theme::semibold(11.5),
                                                        TEXT,
                                                    );
                                                    let rw = role_gal.size().x;
                                                    lp.galley(
                                                        egui::pos2(
                                                            r_rect.left() + 10.0,
                                                            r_rect.center().y
                                                                - role_gal.size().y / 2.0,
                                                        ),
                                                        role_gal,
                                                        TEXT,
                                                    );
                                                    lp.text(
                                                        egui::pos2(
                                                            r_rect.left() + 10.0 + rw + 4.0,
                                                            r_rect.center().y,
                                                        ),
                                                        egui::Align2::LEFT_CENTER,
                                                        format!("· {msg_id}"),
                                                        egui::FontId::proportional(11.0),
                                                        MUTED,
                                                    );

                                                    ui.painter().text(
                                                        egui::pos2(
                                                            r_rect.right() - 22.0,
                                                            r_rect.center().y,
                                                        ),
                                                        egui::Align2::RIGHT_CENTER,
                                                        ts_label,
                                                        egui::FontId::proportional(10.5),
                                                        DIM,
                                                    );
                                                    theme::chevron(
                                                        ui.painter(),
                                                        egui::pos2(
                                                            r_rect.right() - 10.0,
                                                            r_rect.center().y,
                                                        ),
                                                        7.0,
                                                        MUTED,
                                                        if is_exp {
                                                            theme::Chevron::Down
                                                        } else {
                                                            theme::Chevron::Right
                                                        },
                                                    );

                                                    if r_resp.clicked() {
                                                        if is_exp {
                                                            self.expanded_events.remove(&key);
                                                        } else {
                                                            self.expanded_events.insert(key);
                                                        }
                                                    }

                                                    if is_exp {
                                                        ui.horizontal(|ui| {
                                                            ui.add_space(10.0);
                                                            ui.vertical(|ui| {
                                                                ui.set_max_width(
                                                                    (row_w - 20.0).max(80.0),
                                                                );
                                                                ui.add_space(4.0);
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(
                                                                            ev.text.trim(),
                                                                        )
                                                                        .size(11.0)
                                                                        .monospace()
                                                                        .color(TEXT_SOFT),
                                                                    )
                                                                    .wrap(),
                                                                );
                                                                ui.add_space(6.0);
                                                            });
                                                        });
                                                    }
                                                }
                                            });

                                        ui.add_space(24.0);
                                    });
                                });
                            });
                    }
                    RightPanelTab::Review => {
                        body_ui.add_space(10.0);
                        body_ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(
                                egui::RichText::new(self.tr("Git Changes", "Modifications Git"))
                                    .font(theme::semibold(13.0))
                                    .color(TEXT),
                            );
                            ui.add_space(12.0);
                            if ui.button(self.tr("Refresh", "Rafraîchir")).clicked() {
                                self.refresh_git();
                            }
                        });
                        body_ui.add_space(6.0);
                        let review_ws = ws_dir.clone().unwrap_or_default();
                        let review_conv_id = self.current_conversation().map(|c| c.id.clone());
                        if self.git_files.is_empty() {
                            body_ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "No uncommitted changes detected.",
                                        "Aucune modification détectée.",
                                    ))
                                    .size(12.0)
                                    .color(MUTED),
                                );
                            });
                        } else {
                            let mut clicked: Option<String> = None;
                            let mut revert_target: Option<String> = None;
                            let mut keep_target: Option<String> = None;
                            egui::ScrollArea::vertical()
                                .max_height(210.0)
                                .id_salt("review-git-files")
                                .show(&mut body_ui, |ui| {
                                    for (code, path) in self.git_files.clone() {
                                        ui.horizontal(|ui| {
                                            ui.add_space(8.0);
                                            let selected = self
                                                .git_diff
                                                .as_ref()
                                                .is_some_and(|(p, _)| p == &path);
                                            let label = format!("{code:>2}  {}", ellipsize(&path, 34));
                                            if ui
                                                .selectable_label(
                                                    selected,
                                                    egui::RichText::new(label)
                                                        .size(11.5)
                                                        .monospace(),
                                                )
                                                .on_hover_text(&path)
                                                .clicked()
                                            {
                                                clicked = Some(path.clone());
                                            }
                                            if ui
                                                .small_button(
                                                    egui::RichText::new("✓ Garder")
                                                        .size(10.5)
                                                        .color(GREEN),
                                                )
                                                .on_hover_text("Conserver cette modification")
                                                .clicked()
                                            {
                                                keep_target = Some(path.clone());
                                            }
                                            if ui
                                                .small_button(
                                                    egui::RichText::new("↩ Annuler")
                                                        .size(10.5)
                                                        .color(RED),
                                                )
                                                .on_hover_text("Annuler les modifications sur ce fichier (Checkpoint / Git)")
                                                .clicked()
                                            {
                                                revert_target = Some(path.clone());
                                            }
                                        });
                                    }
                                });
                            body_ui.separator();
                            if let Some((path, diff)) = self.git_diff.clone() {
                                body_ui.horizontal(|ui| {
                                    ui.add_space(12.0);
                                    ui.label(
                                        egui::RichText::new(&path).size(11.5).color(GOLD),
                                    );
                                    if ui
                                        .small_button(
                                            egui::RichText::new("✓ Garder").size(10.5).color(GREEN),
                                        )
                                        .clicked()
                                    {
                                        keep_target = Some(path.clone());
                                    }
                                    if ui
                                        .small_button(
                                            egui::RichText::new("↩ Annuler ce changement")
                                                .size(10.5)
                                                .color(RED),
                                        )
                                        .clicked()
                                    {
                                        revert_target = Some(path.clone());
                                    }
                                });
                                body_ui.add_space(4.0);
                                egui::ScrollArea::both()
                                    .id_salt("review-git-diff")
                                    .show(&mut body_ui, |ui| {
                                        for line in diff.lines() {
                                            let (fg, bg) = if line.starts_with("+++")
                                                || line.starts_with("---")
                                            {
                                                (MUTED, egui::Color32::TRANSPARENT)
                                            } else if line.starts_with('+') {
                                                (
                                                    GREEN,
                                                    egui::Color32::from_rgba_unmultiplied(
                                                        0x2E, 0xA0, 0x43, 28,
                                                    ),
                                                )
                                            } else if line.starts_with('-') {
                                                (
                                                    RED,
                                                    egui::Color32::from_rgba_unmultiplied(
                                                        0xF8, 0x51, 0x49, 28,
                                                    ),
                                                )
                                            } else if line.starts_with("@@") {
                                                (
                                                    GOLD,
                                                    egui::Color32::from_rgba_unmultiplied(
                                                        0xE0, 0xB8, 0x5A, 20,
                                                    ),
                                                )
                                            } else {
                                                (TEXT_SOFT, egui::Color32::TRANSPARENT)
                                            };
                                            egui::Frame::NONE.fill(bg).show(ui, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(line)
                                                            .size(11.0)
                                                            .monospace()
                                                            .color(fg),
                                                    )
                                                    .extend(),
                                                );
                                            });
                                        }
                                    });
                            }
                            if let Some(path) = clicked {
                                self.load_diff(path);
                            }
                            if let Some(path) = keep_target {
                                self.git_files.retain(|(_, p)| p != &path);
                                if self.git_diff.as_ref().is_some_and(|(p, _)| p == &path) {
                                    self.git_diff = None;
                                }
                                self.toast(format!("Modification conservée : {path} ✓"), false);
                            }
                            if let Some(path) = revert_target {
                                let cid = review_conv_id.as_deref().unwrap_or("").to_string();
                                self.confirm = Some(ConfirmKind::RevertFile {
                                    conv_id: cid,
                                    workspace: review_ws.clone(),
                                    file_path: path,
                                    action_id: None,
                                });
                            }
                        }
                    }
                    RightPanelTab::Subagents => {
                        let subagents = sub_owner_id
                            .as_deref()
                            .map(crate::engine::list_subagent_summaries)
                            .unwrap_or_default();
                        let running_count =
                            subagents.iter().filter(|s| s.status == "running").count();
                        if running_count > 0 {
                            body_ui
                                .ctx()
                                .request_repaint_after(Duration::from_millis(120));
                        }

                        if subagents.is_empty() {
                            body_ui.add_space(32.0);
                            body_ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "No sub-agents spawned in this conversation yet.",
                                        "Aucun sous-agent lancé dans cette conversation pour le moment.",
                                    ))
                                    .size(12.5)
                                    .color(MUTED),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "The main AI can spawn an unlimited number of named sub-agents (1 to 100+) in parallel.",
                                        "L'IA principale peut faire spawn un nombre illimité de sous-agents nommés (1 à 100+) en parallèle.",
                                    ))
                                    .size(11.0)
                                    .color(DIM),
                                );
                            });
                        } else {
                            if self
                                .selected_subagent_id
                                .as_ref()
                                .is_none_or(|id| !subagents.iter().any(|s| &s.id == id))
                            {
                                self.selected_subagent_id = current_conv
                                    .as_ref()
                                    .and_then(|c| {
                                        subagents
                                            .iter()
                                            .find(|s| s.id == c.id)
                                            .map(|s| s.id.clone())
                                    })
                                    .or_else(|| subagents.last().map(|s| s.id.clone()));
                            }

                            let selected_full = sub_owner_id
                                .as_deref()
                                .zip(self.selected_subagent_id.as_deref())
                                .and_then(|(cid, sid)| crate::engine::get_subagent(cid, sid));

                            let header_title = selected_full
                                .as_ref()
                                .map(|s| {
                                    let raw = if s.name.trim().is_empty() {
                                        &s.role
                                    } else {
                                        &s.name
                                    };
                                    crate::model::clean_display_title(raw)
                                })
                                .unwrap_or_else(|| self.tr("Sub-Agent", "Sous-agent"));

                            // ── 1. Sub-Agent Header Bar (`Title` on left, `Full View` + `☰` toggle on right) ──
                            let (sub_hdr_rect, _) = body_ui.allocate_exact_size(
                                egui::vec2(panel_w, 40.0),
                                egui::Sense::hover(),
                            );
                            body_ui.painter().hline(
                                sub_hdr_rect.x_range(),
                                sub_hdr_rect.bottom(),
                                egui::Stroke::new(1.0, BORDER),
                            );

                            // Right-hand list toggle button (`☰`)
                            let list_toggle_rect = egui::Rect::from_center_size(
                                egui::pos2(sub_hdr_rect.right() - 22.0, sub_hdr_rect.center().y),
                                egui::vec2(28.0, 26.0),
                            );
                            let list_toggle_resp = body_ui
                                .interact(
                                    list_toggle_rect,
                                    egui::Id::new("subagents-right-list-toggle"),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(self.tr(
                                    "Toggle sub-agents list",
                                    "Afficher / masquer la liste des sous-agents",
                                ));
                            if self.subagents_list_open || list_toggle_resp.hovered() {
                                body_ui.painter().rect_filled(
                                    list_toggle_rect,
                                    6.0,
                                    egui::Color32::from_rgb(0x22, 0x22, 0x26),
                                );
                                body_ui.painter().rect_stroke(
                                    list_toggle_rect,
                                    6.0,
                                    egui::Stroke::new(1.0, BORDER_STRONG),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let lt_c = list_toggle_rect.center();
                            let lt_col = if self.subagents_list_open || list_toggle_resp.hovered() {
                                TEXT
                            } else {
                                MUTED
                            };
                            for dy in [-4.0_f32, 0.0, 4.0] {
                                body_ui.painter().circle_filled(
                                    egui::pos2(lt_c.x - 5.5, lt_c.y + dy),
                                    1.1,
                                    lt_col,
                                );
                                body_ui.painter().hline(
                                    (lt_c.x - 2.5)..=(lt_c.x + 6.0),
                                    lt_c.y + dy,
                                    egui::Stroke::new(1.3, lt_col),
                                );
                            }
                            if list_toggle_resp.clicked() {
                                self.subagents_list_open = !self.subagents_list_open;
                            }

                            // `Full View` button just to the left of `☰`
                            let fv_rect = egui::Rect::from_min_size(
                                egui::pos2(
                                    list_toggle_rect.left() - 68.0,
                                    sub_hdr_rect.center().y - 13.0,
                                ),
                                egui::vec2(62.0, 26.0),
                            );
                            let fv_resp = body_ui
                                .interact(
                                    fv_rect,
                                    egui::Id::new("subagent-full-view-btn"),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(self.tr(
                                    "Open sub-agent in main view",
                                    "Ouvrir ce sous-agent dans la vue principale",
                                ));
                            if fv_resp.hovered() {
                                body_ui.painter().rect_filled(fv_rect, 6.0, SURFACE);
                            }
                            body_ui.painter().text(
                                fv_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Full View",
                                theme::semibold(11.8),
                                if fv_resp.hovered() { TEXT } else { TEXT_SOFT },
                            );
                            if fv_resp.clicked() {
                                if let Some(sel) = selected_full.as_ref() {
                                    if !self.conversations.iter().any(|c| c.id == sel.id) {
                                        if let Some(fresh) = store::read_conversation(&sel.id) {
                                            self.conversations.insert(0, fresh);
                                        }
                                    }
                                    self.show_conversation(sel.id.clone());
                                }
                            }

                            // Left title in Sub-Agent Header Bar
                            let hdr_title_clip = egui::Rect::from_min_max(
                                egui::pos2(sub_hdr_rect.left() + 16.0, sub_hdr_rect.top()),
                                egui::pos2(
                                    (fv_rect.left() - 8.0).max(sub_hdr_rect.left() + 80.0),
                                    sub_hdr_rect.bottom(),
                                ),
                            );
                            self.draw_truncated(
                                &mut body_ui,
                                hdr_title_clip,
                                &header_title,
                                13.5,
                                TEXT,
                            );

                            // ── 2. Two-Column Split Body (Left: Chat + Composer, Right: Running/Completed List) ──
                            let split_rect = body_ui.available_rect_before_wrap();
                            let show_right_list =
                                self.subagents_list_open && split_rect.width() >= 360.0;
                            let right_col_w = if show_right_list {
                                (split_rect.width() * 0.30).clamp(160.0, 198.0)
                            } else {
                                0.0
                            };
                            let left_col_w = (split_rect.width() - right_col_w).max(160.0);
                            let left_col_rect = egui::Rect::from_min_size(
                                split_rect.left_top(),
                                egui::vec2(left_col_w, split_rect.height()),
                            );
                            let right_col_rect = egui::Rect::from_min_size(
                                egui::pos2(left_col_rect.right(), split_rect.top()),
                                egui::vec2(right_col_w, split_rect.height()),
                            );
                            if show_right_list {
                                body_ui.painter().vline(
                                    left_col_rect.right(),
                                    split_rect.top()..=split_rect.bottom(),
                                    egui::Stroke::new(1.0, BORDER),
                                );
                            }

                            // ── 2A. Left Main Column: Turn-Grouped Transcript + Bottom Composer ──
                            let composer_area_h = 92.0;
                            let transcript_h =
                                (left_col_rect.height() - composer_area_h).max(80.0);
                            let transcript_rect = egui::Rect::from_min_size(
                                left_col_rect.left_top(),
                                egui::vec2(left_col_w, transcript_h),
                            );
                            let mut t_ui = body_ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(transcript_rect)
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                            );
                            t_ui.shrink_clip_rect(transcript_rect);

                            if let Some(selected) = selected_full.as_ref() {
                                let content_w = (left_col_w - 32.0).max(100.0);
                                egui::ScrollArea::vertical()
                                    .id_salt(("subagent-live-chat", &selected.id))
                                    .auto_shrink([false, false])
                                    .stick_to_bottom(true)
                                    .show(&mut t_ui, |ui| {
                                        ui.set_max_width(left_col_w - 6.0);
                                        ui.add_space(12.0);

                                        if selected.messages.is_empty() {
                                            ui.horizontal(|ui| {
                                                ui.add_space(16.0);
                                                ui.label(
                                                    egui::RichText::new(self.tr(
                                                        "Waiting for sub-agent actions...",
                                                        "En attente des actions du sous-agent...",
                                                    ))
                                                    .size(12.0)
                                                    .color(MUTED),
                                                );
                                            });
                                        }

                                        let parse_hms = |ts: &str| -> Option<u64> {
                                            let mut p = ts.trim().split(':');
                                            let h: u64 = p.next()?.parse().ok()?;
                                            let m: u64 = p.next()?.parse().ok()?;
                                            let s: u64 =
                                                p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                                            Some(h * 3600 + m * 60 + s)
                                        };

                                        let msgs = &selected.messages;
                                        let mut idx = 0usize;
                                        while idx < msgs.len() {
                                            let entry = &msgs[idx];
                                            if entry.kind == "user" {
                                                let blk_key =
                                                    format!("{}:user:{idx}", selected.id);
                                                let is_exp =
                                                    self.expanded_subagent_blocks.contains(&blk_key);
                                                ui.horizontal(|ui| {
                                                    ui.add_space(16.0);
                                                    let (row_r, row_resp) = ui.allocate_exact_size(
                                                        egui::vec2(content_w, 22.0),
                                                        egui::Sense::click(),
                                                    );
                                                    let row_resp = row_resp.on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                    let col = if row_resp.hovered() || is_exp {
                                                        TEXT
                                                    } else {
                                                        MUTED
                                                    };
                                                    let label_txt = "Message from Parent Agent";
                                                    let font = egui::FontId::proportional(12.5);
                                                    let galley = ui.painter().layout_no_wrap(
                                                        label_txt.to_string(),
                                                        font.clone(),
                                                        col,
                                                    );
                                                    let tw = galley.size().x;
                                                    ui.painter().text(
                                                        egui::pos2(row_r.left(), row_r.center().y),
                                                        egui::Align2::LEFT_CENTER,
                                                        label_txt,
                                                        font,
                                                        col,
                                                    );
                                                    let chev_c = egui::pos2(
                                                        row_r.left() + tw + 9.0,
                                                        row_r.center().y + 0.5,
                                                    );
                                                    let s = egui::Stroke::new(1.3, col);
                                                    if is_exp {
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x - 3.2,
                                                                    chev_c.y - 1.5,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x,
                                                                    chev_c.y + 1.8,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x,
                                                                    chev_c.y + 1.8,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x + 3.2,
                                                                    chev_c.y - 1.5,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                    } else {
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x - 1.5,
                                                                    chev_c.y - 3.2,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x + 1.8,
                                                                    chev_c.y,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x + 1.8,
                                                                    chev_c.y,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x - 1.5,
                                                                    chev_c.y + 3.2,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                    }
                                                    if row_resp.clicked() {
                                                        if is_exp {
                                                            self.expanded_subagent_blocks
                                                                .remove(&blk_key);
                                                        } else {
                                                            self.expanded_subagent_blocks
                                                                .insert(blk_key.clone());
                                                        }
                                                    }
                                                });
                                                if is_exp && !entry.text.trim().is_empty() {
                                                    ui.add_space(4.0);
                                                    ui.horizontal(|ui| {
                                                        ui.add_space(20.0);
                                                        egui::Frame::NONE
                                                            .fill(SURFACE)
                                                            .stroke(egui::Stroke::new(1.0, BORDER))
                                                            .corner_radius(6.0)
                                                            .inner_margin(8.0)
                                                            .show(ui, |ui| {
                                                                ui.set_width(
                                                                    (content_w - 20.0).max(80.0),
                                                                );
                                                                ui.set_max_width(
                                                                    (content_w - 20.0).max(80.0),
                                                                );
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(
                                                                            entry.text.trim(),
                                                                        )
                                                                        .size(12.0)
                                                                        .color(TEXT_SOFT),
                                                                    )
                                                                    .wrap(),
                                                                );
                                                            });
                                                    });
                                                }
                                                ui.add_space(6.0);
                                                idx += 1;
                                                continue;
                                            }

                                            let is_work_step = |m_idx: usize| -> bool {
                                                let m = &msgs[m_idx];
                                                matches!(
                                                    m.kind.as_str(),
                                                    "reasoning" | "action" | "observation"
                                                ) || (m.kind == "assistant"
                                                    && m_idx + 1 < msgs.len()
                                                    && msgs[m_idx + 1].kind != "user")
                                            };

                                            if is_work_step(idx) {
                                                let start_idx = idx;
                                                let mut end_idx = idx + 1;
                                                while end_idx < msgs.len() && is_work_step(end_idx)
                                                {
                                                    end_idx += 1;
                                                }
                                                let start_ts = if start_idx > 0
                                                    && !msgs[start_idx - 1].timestamp.is_empty()
                                                {
                                                    &msgs[start_idx - 1].timestamp
                                                } else {
                                                    &msgs[start_idx].timestamp
                                                };
                                                let end_ts = msgs[start_idx..end_idx]
                                                    .iter()
                                                    .rev()
                                                    .find(|m| !m.timestamp.is_empty())
                                                    .map(|m| m.timestamp.as_str())
                                                    .unwrap_or(start_ts);
                                                let step_count = end_idx - start_idx;
                                                let secs = match (
                                                    parse_hms(start_ts),
                                                    parse_hms(end_ts),
                                                ) {
                                                    (Some(s0), Some(s1)) if s1 > s0 => s1 - s0,
                                                    _ => (step_count as u64 * 4).max(3),
                                                };
                                                let is_tail_running = end_idx == msgs.len()
                                                    && selected.status == "running";
                                                let work_label = if is_tail_running {
                                                    format!("Working... ({})", selected.last_step)
                                                } else if secs >= 60 && secs % 60 == 0 {
                                                    format!("Worked for {}m", secs / 60)
                                                } else if secs >= 60 {
                                                    format!(
                                                        "Worked for {}m {}s",
                                                        secs / 60,
                                                        secs % 60
                                                    )
                                                } else {
                                                    format!("Worked for {secs}s")
                                                };

                                                let blk_key = format!(
                                                    "{}:work:{start_idx}",
                                                    selected.id
                                                );
                                                let is_exp =
                                                    self.expanded_subagent_blocks.contains(&blk_key);
                                                ui.horizontal(|ui| {
                                                    ui.add_space(16.0);
                                                    let (row_r, row_resp) = ui.allocate_exact_size(
                                                        egui::vec2(content_w, 22.0),
                                                        egui::Sense::click(),
                                                    );
                                                    let row_resp = row_resp.on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                    let col = if row_resp.hovered() || is_exp {
                                                        TEXT
                                                    } else {
                                                        MUTED
                                                    };
                                                    let font = egui::FontId::proportional(12.5);
                                                    let galley = ui.painter().layout_no_wrap(
                                                        work_label.clone(),
                                                        font.clone(),
                                                        col,
                                                    );
                                                    let tw = galley.size().x;
                                                    ui.painter().text(
                                                        egui::pos2(row_r.left(), row_r.center().y),
                                                        egui::Align2::LEFT_CENTER,
                                                        &work_label,
                                                        font,
                                                        col,
                                                    );
                                                    let chev_c = egui::pos2(
                                                        row_r.left() + tw + 9.0,
                                                        row_r.center().y + 0.5,
                                                    );
                                                    let s = egui::Stroke::new(1.3, col);
                                                    if is_exp {
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x - 3.2,
                                                                    chev_c.y - 1.5,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x,
                                                                    chev_c.y + 1.8,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x,
                                                                    chev_c.y + 1.8,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x + 3.2,
                                                                    chev_c.y - 1.5,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                    } else {
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x - 1.5,
                                                                    chev_c.y - 3.2,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x + 1.8,
                                                                    chev_c.y,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(
                                                                    chev_c.x + 1.8,
                                                                    chev_c.y,
                                                                ),
                                                                egui::pos2(
                                                                    chev_c.x - 1.5,
                                                                    chev_c.y + 3.2,
                                                                ),
                                                            ],
                                                            s,
                                                        );
                                                    }
                                                    if row_resp.clicked() {
                                                        if is_exp {
                                                            self.expanded_subagent_blocks
                                                                .remove(&blk_key);
                                                        } else {
                                                            self.expanded_subagent_blocks
                                                                .insert(blk_key.clone());
                                                        }
                                                    }
                                                });
                                                if is_exp {
                                                    ui.add_space(4.0);
                                                    for step_msg in &msgs[start_idx..end_idx] {
                                                        let (s_col, s_icon) =
                                                            match step_msg.kind.as_str() {
                                                                "action" => (GOLD, "🔧"),
                                                                "observation" => (GREEN, "📋"),
                                                                _ => (MUTED, "💭"),
                                                            };
                                                        ui.horizontal(|ui| {
                                                            ui.add_space(20.0);
                                                            egui::Frame::NONE
                                                                .fill(SURFACE)
                                                                .stroke(egui::Stroke::new(
                                                                    1.0, BORDER,
                                                                ))
                                                                .corner_radius(6.0)
                                                                .inner_margin(7.0)
                                                                .show(ui, |ui| {
                                                                    let step_w = (content_w - 20.0)
                                                                        .max(80.0);
                                                                    ui.set_width(step_w);
                                                                    ui.set_max_width(step_w);
                                                                    ui.label(
                                                                        egui::RichText::new(
                                                                            format!(
                                                                                "{s_icon} {}",
                                                                                step_msg.title
                                                                            ),
                                                                        )
                                                                        .font(theme::semibold(11.0))
                                                                        .color(s_col),
                                                                    );
                                                                    if !step_msg
                                                                        .text
                                                                        .trim()
                                                                        .is_empty()
                                                                    {
                                                                        let disp = ellipsize(
                                                                            step_msg.text.trim(),
                                                                            600,
                                                                        );
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                egui::RichText::new(
                                                                                    disp,
                                                                                )
                                                                                .size(11.0)
                                                                                .monospace()
                                                                                .color(TEXT_SOFT),
                                                                            )
                                                                            .wrap(),
                                                                        );
                                                                    }
                                                                });
                                                        });
                                                        ui.add_space(3.0);
                                                    }
                                                }
                                                ui.add_space(8.0);
                                                idx = end_idx;
                                                continue;
                                            }

                                            // Final Assistant Report or Error — rendered directly as clean wrapped Markdown
                                            if !entry.text.trim().is_empty() {
                                                ui.horizontal(|ui| {
                                                    ui.add_space(16.0);
                                                    ui.vertical(|ui| {
                                                        ui.set_width(content_w);
                                                        ui.set_max_width(content_w);
                                                        if entry.kind == "error" {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(
                                                                        entry.text.trim(),
                                                                    )
                                                                    .size(12.5)
                                                                    .color(RED),
                                                                )
                                                                .wrap(),
                                                            );
                                                        } else {
                                                            ui.style_mut()
                                                                .text_styles
                                                                .insert(
                                                                    egui::TextStyle::Body,
                                                                    egui::FontId::proportional(
                                                                        13.0,
                                                                    ),
                                                                );
                                                            CommonMarkViewer::new()
                                                                .max_image_width(Some(
                                                                    (content_w - 16.0).max(80.0)
                                                                        as usize,
                                                                ))
                                                                .show(
                                                                    ui,
                                                                    &mut self.markdown_cache,
                                                                    entry.text.trim(),
                                                                );
                                                        }
                                                    });
                                                });
                                                ui.add_space(14.0);
                                            }
                                            idx += 1;
                                        }

                                        // Live streaming text if sub-agent is currently generating
                                        if selected.status == "running" {
                                            if let Some(live_txt) = self
                                                .stream_texts
                                                .get(&selected.id)
                                                .cloned()
                                                .filter(|s| !s.trim().is_empty())
                                            {
                                                ui.horizontal(|ui| {
                                                    ui.add_space(16.0);
                                                    ui.vertical(|ui| {
                                                        ui.set_width(content_w);
                                                        ui.set_max_width(content_w);
                                                        CommonMarkViewer::new()
                                                            .max_image_width(Some(
                                                                (content_w - 16.0).max(80.0)
                                                                    as usize,
                                                            ))
                                                            .show(
                                                                ui,
                                                                &mut self.markdown_cache,
                                                                live_txt.trim(),
                                                            );
                                                    });
                                                });
                                            }
                                        }
                                        ui.add_space(12.0);
                                    });

                                // ── 2B. Bottom Sub-Agent Composer Card (Screenshot 2 1:1) ──
                                let comp_rect = egui::Rect::from_min_max(
                                    egui::pos2(
                                        left_col_rect.left() + 12.0,
                                        left_col_rect.bottom() - composer_area_h + 6.0,
                                    ),
                                    egui::pos2(
                                        left_col_rect.right() - 12.0,
                                        left_col_rect.bottom() - 10.0,
                                    ),
                                );
                                body_ui.painter().rect_filled(
                                    comp_rect,
                                    12.0,
                                    egui::Color32::from_rgb(0x15, 0x15, 0x17),
                                );
                                body_ui.painter().rect_stroke(
                                    comp_rect,
                                    12.0,
                                    egui::Stroke::new(1.0, BORDER_STRONG),
                                    egui::StrokeKind::Inside,
                                );

                                let input_rect = egui::Rect::from_min_max(
                                    egui::pos2(comp_rect.left() + 12.0, comp_rect.top() + 8.0),
                                    egui::pos2(comp_rect.right() - 12.0, comp_rect.top() + 38.0),
                                );
                                let mut c_ui = body_ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(input_rect)
                                        .layout(egui::Layout::top_down(egui::Align::Min)),
                                );
                                let sub_hint = self.tr(
                                    "Message subagent, @ to mention, / for actions",
                                    "Message subagent, @ to mention, / for actions",
                                );
                                let te_resp = c_ui.add(
                                    egui::TextEdit::singleline(&mut self.subagent_input)
                                        .id_salt(("subagent-composer-input", &selected.id))
                                        .frame(egui::Frame::NONE)
                                        .desired_width(input_rect.width())
                                        .font(egui::FontId::proportional(12.5))
                                        .text_color(TEXT)
                                        .hint_text(
                                            egui::RichText::new(sub_hint)
                                                .size(12.5)
                                                .color(MUTED),
                                        ),
                                );
                                let enter_send = te_resp.lost_focus()
                                    && body_ui.input(|i| {
                                        i.key_pressed(egui::Key::Enter) && !i.modifiers.shift
                                    });

                                // Bottom toolbar inside composer card: `+`, `👤 <role>`, `🎤`, `→`
                                let bar_y = comp_rect.bottom() - 17.0;
                                let plus_btn = egui::Rect::from_center_size(
                                    egui::pos2(comp_rect.left() + 18.0, bar_y),
                                    egui::vec2(28.0, 28.0),
                                );
                                let plus_r = body_ui
                                    .interact(
                                        plus_btn,
                                        egui::Id::new("subagent-composer-plus"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                theme::plus(
                                    body_ui.painter(),
                                    plus_btn,
                                    if plus_r.hovered() { TEXT } else { MUTED },
                                    9.5,
                                );
                                if plus_r.clicked() {
                                    let ctx_c = body_ui.ctx().clone();
                                    self.open_folder_picker(&ctx_c, FolderPickTarget::AgentShare);
                                }

                                // Sub-agent role badge (`👤 <role>`)
                                let role_slug = {
                                    let r = if selected.role.trim().is_empty() {
                                        "sub-agent"
                                    } else {
                                        selected.role.trim()
                                    };
                                    ellipsize(&r.to_lowercase().replace(' ', "-"), 22)
                                };
                                let p_center = egui::pos2(comp_rect.left() + 42.0, bar_y);
                                body_ui.painter().circle_stroke(
                                    egui::pos2(p_center.x, p_center.y - 2.6),
                                    2.4,
                                    egui::Stroke::new(1.1, MUTED),
                                );
                                body_ui.painter().line_segment(
                                    [
                                        egui::pos2(p_center.x - 4.0, p_center.y + 3.8),
                                        egui::pos2(p_center.x + 4.0, p_center.y + 3.8),
                                    ],
                                    egui::Stroke::new(1.1, MUTED),
                                );
                                body_ui.painter().text(
                                    egui::pos2(p_center.x + 9.0, bar_y),
                                    egui::Align2::LEFT_CENTER,
                                    role_slug,
                                    egui::FontId::proportional(11.5),
                                    MUTED,
                                );

                                // Mic button (`🎤`)
                                let mic_btn = egui::Rect::from_center_size(
                                    egui::pos2(comp_rect.right() - 48.0, bar_y),
                                    egui::vec2(28.0, 28.0),
                                );
                                let mic_r = body_ui
                                    .interact(
                                        mic_btn,
                                        egui::Id::new("subagent-composer-mic"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                theme::mic(
                                    body_ui.painter(),
                                    mic_btn.center(),
                                    12.0,
                                    if mic_r.hovered() { TEXT } else { MUTED },
                                );

                                // Circular Send button (`→`)
                                let send_btn = egui::Rect::from_center_size(
                                    egui::pos2(comp_rect.right() - 18.0, bar_y),
                                    egui::vec2(28.0, 28.0),
                                );
                                let send_r = body_ui
                                    .interact(
                                        send_btn,
                                        egui::Id::new("subagent-composer-send"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let can_send = !self.subagent_input.trim().is_empty();
                                body_ui.painter().circle_filled(
                                    send_btn.center(),
                                    11.0,
                                    if can_send {
                                        TEXT
                                    } else {
                                        egui::Color32::from_rgb(0x28, 0x28, 0x2D)
                                    },
                                );
                                let sc = send_btn.center();
                                let arrow_col = if can_send {
                                    egui::Color32::from_rgb(0x0E, 0x0E, 0x10)
                                } else {
                                    MUTED
                                };
                                let arrow_s = egui::Stroke::new(1.4, arrow_col);
                                body_ui.painter().line_segment(
                                    [
                                        egui::pos2(sc.x - 4.2, sc.y),
                                        egui::pos2(sc.x + 4.0, sc.y),
                                    ],
                                    arrow_s,
                                );
                                body_ui.painter().line_segment(
                                    [
                                        egui::pos2(sc.x + 1.0, sc.y - 3.2),
                                        egui::pos2(sc.x + 4.2, sc.y),
                                    ],
                                    arrow_s,
                                );
                                body_ui.painter().line_segment(
                                    [
                                        egui::pos2(sc.x + 1.0, sc.y + 3.2),
                                        egui::pos2(sc.x + 4.2, sc.y),
                                    ],
                                    arrow_s,
                                );
                                if (enter_send || send_r.clicked()) && can_send {
                                    if let Some(ref owner_cid) = sub_owner_id {
                                        self.send_subagent_chat(
                                            owner_cid.clone(),
                                            selected.id.clone(),
                                        );
                                    }
                                }
                            }

                            // ── 2C. Right Column: `Running` / `Completed` Sub-Agents Sidebar List ──
                            if show_right_list {
                                let mut r_ui = body_ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(right_col_rect)
                                        .layout(egui::Layout::top_down(egui::Align::Min)),
                                );
                                r_ui.shrink_clip_rect(right_col_rect);

                                let running_subs: Vec<&crate::engine::SubagentSummary> = subagents
                                    .iter()
                                    .filter(|s| s.status == "running")
                                    .collect();
                                let completed_subs: Vec<&crate::engine::SubagentSummary> =
                                    subagents
                                        .iter()
                                        .filter(|s| s.status != "running")
                                        .rev()
                                        .collect();

                                egui::ScrollArea::vertical()
                                    .id_salt("subagents-right-column-scroll")
                                    .auto_shrink([false, false])
                                    .show(&mut r_ui, |ui| {
                                        let row_w = (right_col_w - 14.0).max(90.0);

                                        if !running_subs.is_empty() {
                                            ui.add_space(10.0);
                                            ui.horizontal(|ui| {
                                                ui.add_space(12.0);
                                                ui.label(
                                                    egui::RichText::new("Running")
                                                        .font(theme::semibold(11.5))
                                                        .color(MUTED),
                                                );
                                            });
                                            ui.add_space(4.0);
                                            for sub in &running_subs {
                                                let is_sel = self.selected_subagent_id.as_deref()
                                                    == Some(sub.id.as_str());
                                                let disp = crate::model::clean_display_title(
                                                    if sub.name.trim().is_empty() {
                                                        &sub.role
                                                    } else {
                                                        &sub.name
                                                    },
                                                );
                                                ui.horizontal(|ui| {
                                                    ui.add_space(6.0);
                                                    let (r_rect, r_resp) = ui.allocate_exact_size(
                                                        egui::vec2(row_w, 28.0),
                                                        egui::Sense::click(),
                                                    );
                                                    let r_resp = r_resp.on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                    if is_sel {
                                                        ui.painter().rect_filled(
                                                            r_rect,
                                                            6.0,
                                                            egui::Color32::from_rgb(
                                                                0x22, 0x22, 0x26,
                                                            ),
                                                        );
                                                    } else if r_resp.hovered() {
                                                        ui.painter()
                                                            .rect_filled(r_rect, 6.0, SURFACE);
                                                    }
                                                    let ic = egui::pos2(
                                                        r_rect.left() + 12.0,
                                                        r_rect.center().y,
                                                    );
                                                    ui.painter().circle_stroke(
                                                        ic,
                                                        5.8,
                                                        egui::Stroke::new(1.2, GOLD),
                                                    );
                                                    ui.painter().circle_filled(ic, 2.2, GOLD);
                                                    let name_clip = egui::Rect::from_min_max(
                                                        egui::pos2(
                                                            r_rect.left() + 24.0,
                                                            r_rect.top(),
                                                        ),
                                                        egui::pos2(
                                                            r_rect.right() - 6.0,
                                                            r_rect.bottom(),
                                                        ),
                                                    );
                                                    self.draw_truncated(
                                                        ui,
                                                        name_clip,
                                                        &disp,
                                                        12.0,
                                                        if is_sel || r_resp.hovered() {
                                                            TEXT
                                                        } else {
                                                            TEXT_SOFT
                                                        },
                                                    );
                                                    if r_resp.clicked() {
                                                        self.selected_subagent_id =
                                                            Some(sub.id.clone());
                                                    }
                                                });
                                                ui.add_space(2.0);
                                            }
                                        }

                                        if !completed_subs.is_empty() {
                                            ui.add_space(10.0);
                                            ui.horizontal(|ui| {
                                                ui.add_space(12.0);
                                                ui.label(
                                                    egui::RichText::new("Completed")
                                                        .font(theme::semibold(11.5))
                                                        .color(MUTED),
                                                );
                                            });
                                            ui.add_space(4.0);
                                            let limit = if self.subagents_show_all {
                                                completed_subs.len()
                                            } else {
                                                8.min(completed_subs.len())
                                            };
                                            for sub in completed_subs.iter().take(limit) {
                                                let is_sel = self.selected_subagent_id.as_deref()
                                                    == Some(sub.id.as_str());
                                                let disp = crate::model::clean_display_title(
                                                    if sub.name.trim().is_empty() {
                                                        &sub.role
                                                    } else {
                                                        &sub.name
                                                    },
                                                );
                                                ui.horizontal(|ui| {
                                                    ui.add_space(6.0);
                                                    let (r_rect, r_resp) = ui.allocate_exact_size(
                                                        egui::vec2(row_w, 28.0),
                                                        egui::Sense::click(),
                                                    );
                                                    let r_resp = r_resp.on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                    if is_sel {
                                                        ui.painter().rect_filled(
                                                            r_rect,
                                                            6.0,
                                                            egui::Color32::from_rgb(
                                                                0x22, 0x22, 0x26,
                                                            ),
                                                        );
                                                    } else if r_resp.hovered() {
                                                        ui.painter()
                                                            .rect_filled(r_rect, 6.0, SURFACE);
                                                    }
                                                    let ic = egui::pos2(
                                                        r_rect.left() + 12.0,
                                                        r_rect.center().y,
                                                    );
                                                    let ic_col = if sub.status == "error" {
                                                        RED
                                                    } else if is_sel {
                                                        TEXT
                                                    } else {
                                                        MUTED
                                                    };
                                                    ui.painter().circle_stroke(
                                                        ic,
                                                        6.0,
                                                        egui::Stroke::new(1.15, ic_col),
                                                    );
                                                    if sub.status == "error" {
                                                        theme::x(ui.painter(), ic, 3.0, RED);
                                                    } else {
                                                        theme::check(ui.painter(), ic, 2.8, ic_col);
                                                    }
                                                    let name_clip = egui::Rect::from_min_max(
                                                        egui::pos2(
                                                            r_rect.left() + 24.0,
                                                            r_rect.top(),
                                                        ),
                                                        egui::pos2(
                                                            r_rect.right() - 6.0,
                                                            r_rect.bottom(),
                                                        ),
                                                    );
                                                    self.draw_truncated(
                                                        ui,
                                                        name_clip,
                                                        &disp,
                                                        12.0,
                                                        if is_sel || r_resp.hovered() {
                                                            TEXT
                                                        } else {
                                                            TEXT_SOFT
                                                        },
                                                    );
                                                    if r_resp.clicked() {
                                                        self.selected_subagent_id =
                                                            Some(sub.id.clone());
                                                    }
                                                });
                                                ui.add_space(2.0);
                                            }

                                            if completed_subs.len() > 8 {
                                                let more_count = completed_subs.len() - 8;
                                                let more_text = if self.subagents_show_all {
                                                    "Show fewer\nsubagents".to_string()
                                                } else {
                                                    format!("Show {more_count} more\nsubagents")
                                                };
                                                ui.add_space(4.0);
                                                ui.horizontal(|ui| {
                                                    ui.add_space(12.0);
                                                    let (m_rect, m_resp) = ui.allocate_exact_size(
                                                        egui::vec2(row_w - 6.0, 32.0),
                                                        egui::Sense::click(),
                                                    );
                                                    let m_resp = m_resp.on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                    ui.painter().text(
                                                        egui::pos2(m_rect.left(), m_rect.top() + 2.0),
                                                        egui::Align2::LEFT_TOP,
                                                        more_text,
                                                        egui::FontId::proportional(11.5),
                                                        if m_resp.hovered() {
                                                            TEXT
                                                        } else {
                                                            MUTED
                                                        },
                                                    );
                                                    if m_resp.clicked() {
                                                        self.subagents_show_all =
                                                            !self.subagents_show_all;
                                                    }
                                                });
                                            }
                                        }
                                        ui.add_space(12.0);
                                    });
                            }
                        }
                    }
                    RightPanelTab::Files => {
                        let cid = current_conv.as_ref().map(|c| c.id.clone());
                        self.draw_explorer_tab(&mut body_ui, ws_dir, cid);
                    }
                    RightPanelTab::Terminal => {
                        body_ui.add_space(10.0);
                        let subagents = current_conv
                            .as_ref()
                            .map(|c| crate::engine::list_subagents(&c.id))
                            .unwrap_or_default();
                        if !subagents.is_empty() {
                            body_ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} ({})",
                                        self.tr(
                                            "Active & Recent Sub-Agents",
                                            "Sous-Agents Actifs & Récents",
                                        ),
                                        subagents.len()
                                    ))
                                    .font(theme::semibold(13.0))
                                    .color(TEXT),
                                );
                            });
                            body_ui.add_space(4.0);
                            for sub in &subagents {
                                let disp_name = if sub.name.trim().is_empty() {
                                    &sub.role
                                } else {
                                    &sub.name
                                };
                                body_ui.horizontal(|ui| {
                                    ui.add_space(12.0);
                                    let card_resp = egui::Frame::NONE
                                        .fill(SURFACE_RAISED)
                                        .stroke(egui::Stroke::new(1.0, BORDER))
                                        .corner_radius(6.0)
                                        .inner_margin(8.0)
                                        .show(ui, |ui| {
                                            ui.set_max_width((panel_w - 40.0).max(120.0));
                                            ui.horizontal(|ui| {
                                                let col = if sub.status == "running" {
                                                    GOLD
                                                } else if sub.status == "done"
                                                    || sub.status == "finished"
                                                {
                                                    GREEN
                                                } else {
                                                    RED
                                                };
                                                ui.label(
                                                    egui::RichText::new(disp_name)
                                                        .font(theme::semibold(11.5))
                                                        .color(col),
                                                );
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "[{} · {}]",
                                                        sub.mode, sub.status
                                                    ))
                                                    .size(10.5)
                                                    .monospace()
                                                    .color(MUTED),
                                                );
                                            });
                                            if !sub.last_step.trim().is_empty() {
                                                ui.label(
                                                    egui::RichText::new(ellipsize(
                                                        sub.last_step.trim(),
                                                        90,
                                                    ))
                                                    .size(10.5)
                                                    .monospace()
                                                    .color(TEXT_SOFT),
                                                );
                                            }
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if card_resp.clicked() {
                                        self.selected_subagent_id = Some(sub.id.clone());
                                        self.right_panel_tab = RightPanelTab::Subagents;
                                        self.right_tab_anim_start = Instant::now();
                                    }
                                });
                                body_ui.add_space(4.0);
                            }
                            body_ui.add_space(6.0);
                        }
                        body_ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "Recent Terminal Commands",
                                    "Commandes Terminal Récentes",
                                ))
                                .font(theme::semibold(13.0))
                                .color(TEXT),
                            );
                        });
                        body_ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .id_salt("right-panel-terminal")
                            .auto_shrink([false, false])
                            .show(&mut body_ui, |ui| {
                                let mut any = false;
                                for ev in self.events.iter().rev() {
                                    if matches!(ev.kind, ChatKind::Action) {
                                        any = true;
                                        ui.horizontal(|ui| {
                                            ui.add_space(12.0);
                                            egui::Frame::NONE
                                                .fill(SURFACE_RAISED)
                                                .stroke(egui::Stroke::new(1.0, BORDER))
                                                .corner_radius(6.0)
                                                .inner_margin(8.0)
                                                .show(ui, |ui| {
                                                    ui.set_max_width(
                                                        (panel_w - 40.0).max(120.0),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(&ev.title)
                                                            .size(11.5)
                                                            .monospace()
                                                            .color(GOLD),
                                                    );
                                                    if !ev.text.trim().is_empty() {
                                                        ui.label(
                                                            egui::RichText::new(
                                                                ellipsize(ev.text.trim(), 120),
                                                            )
                                                            .size(11.0)
                                                            .monospace()
                                                            .color(TEXT_SOFT),
                                                        );
                                                    }
                                                });
                                        });
                                        ui.add_space(6.0);
                                    }
                                }
                                if !any {
                                    ui.horizontal(|ui| {
                                        ui.add_space(14.0);
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "No terminal commands executed yet.",
                                                "Aucune commande exécutée pour l'instant.",
                                            ))
                                            .size(12.0)
                                            .color(MUTED),
                                        );
                                    });
                                }
                            });
                    }
                }

                // ── Interactive Drag-Resize Handle on the Left Edge of the Right Panel ──
                let handle_rect = egui::Rect::from_min_max(
                    egui::pos2(full_panel_rect.left() - 3.0, full_panel_rect.top()),
                    egui::pos2(full_panel_rect.left() + 5.0, full_panel_rect.bottom()),
                );
                let handle_resp = ui
                    .interact(
                        handle_rect,
                        egui::Id::new("right-inspector-resize-handle"),
                        egui::Sense::drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if handle_resp.hovered() || handle_resp.dragged() {
                    ui.painter().vline(
                        full_panel_rect.left() + 1.0,
                        full_panel_rect.y_range(),
                        egui::Stroke::new(2.0, GOLD),
                    );
                }
                if handle_resp.dragged() {
                    let dx = handle_resp.drag_delta().x;
                    let next = self.right_panel_width - dx;
                    if next < 160.0 {
                        open = false;
                    } else {
                        self.right_panel_width = next.clamp(250.0, max_allowed_w);
                    }
                }
            });
        if self.context_open != open {
            // Dragging the handle below the minimum width is an explicit user close.
            self.set_right_panel_open(open, true);
        }
    }

    pub(super) fn draw_explorer_tab(
        &mut self,
        body_ui: &mut egui::Ui,
        ws_dir: Option<String>,
        conv_id: Option<String>,
    ) {
        let root_opt: Option<std::path::PathBuf> = ws_dir
            .filter(|d| !d.trim().is_empty())
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| {
                if let Some(ref cid) = conv_id {
                    let vm = store::vm_sandbox_dir(cid);
                    let _ = std::fs::create_dir_all(&vm);
                    if vm.is_dir() {
                        return Some(vm);
                    }
                }
                self.selected_workspace
                    .as_ref()
                    .map(|w| std::path::PathBuf::from(&w.path))
                    .filter(|p| p.is_dir())
            });

        let Some(root_path) = root_opt else {
            body_ui.add_space(24.0);
            body_ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("📁")
                        .size(28.0)
                        .color(GOLD),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "No project folder selected",
                        "Aucun dossier de projet sélectionné",
                    ))
                    .font(theme::semibold(13.5))
                    .color(TEXT),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "Select or attach a workspace folder to browse, preview, and upload files.",
                        "Sélectionnez ou associez un dossier de projet pour parcourir, prévisualiser et importer des fichiers.",
                    ))
                    .size(11.5)
                    .color(MUTED),
                );
                ui.add_space(12.0);
                if ui
                    .button(
                        egui::RichText::new(self.tr("📁 Select folder...", "📁 Choisir un dossier..."))
                            .size(12.0)
                            .color(GOLD),
                    )
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    self.open_folder_picker(&ctx, FolderPickTarget::Workspace);
                }
            });
            return;
        };

        let root_key = root_path.to_string_lossy().to_string();
        if self.explorer_last_workspace.as_deref() != Some(root_key.as_str()) {
            self.explorer_last_workspace = Some(root_key.clone());
            self.explorer_current_dir.clear();
            self.expanded_explorer_dirs.clear();
            self.explorer_preview = None;
            self.explorer_error = None;
            self.explorer_drag_source = None;
            self.explorer_tree_cache = None;
            self.explorer_tree_key = None;
            self.explorer_tree_inflight_key = None;
        }

        let workspace_name = crate::model::workspace_label(&root_path.to_string_lossy());
        let avail_w = body_ui.available_width();

        // ── 1. Top Toolbar: Navigation + Upload + New File/Folder + Refresh ──
        body_ui.add_space(8.0);
        body_ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.x = 6.0;

            let can_up = !self.explorer_current_dir.is_empty();
            if ui
                .add_enabled(
                    can_up,
                    egui::Button::new(
                        egui::RichText::new("←")
                            .size(12.5)
                            .color(if can_up { TEXT } else { DIM }),
                    )
                    .min_size(egui::vec2(28.0, 28.0))
                    .fill(SURFACE)
                    .corner_radius(6.0),
                )
                .on_hover_text(self.tr("Parent folder", "Dossier parent"))
                .clicked()
            {
                if let Some((parent, _)) = self.explorer_current_dir.rsplit_once('/') {
                    self.explorer_current_dir = parent.to_string();
                } else {
                    self.explorer_current_dir.clear();
                }
                self.explorer_error = None;
            }

            // Root (Home) button with vector home_icon
            let (home_rect, home_resp) =
                ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
            let home_resp = home_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr("Project root", "Racine du projet"));
            ui.painter().rect_filled(
                home_rect,
                6.0,
                if home_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                home_rect,
                6.0,
                egui::Stroke::new(1.0, if home_resp.hovered() { BORDER_STRONG } else { BORDER }),
                egui::StrokeKind::Inside,
            );
            theme::home_icon(
                ui.painter(),
                egui::Rect::from_center_size(home_rect.center(), egui::vec2(14.0, 14.0)),
                if home_resp.hovered() { GOLD } else { TEXT_SOFT },
            );
            if home_resp.clicked() {
                self.explorer_current_dir.clear();
                self.explorer_error = None;
            }

            // Upload / Import button with vector upload_icon (UI-CODE-15: disabled while OS dialog open)
            let up_picking = self.explorer_upload_picking;
            let up_lbl = if up_picking {
                self.tr("Picking…", "Sélection…")
            } else {
                self.tr("Upload", "Importer")
            };
            let up_col = if up_picking { MUTED } else { GOLD };
            let up_galley = ui
                .painter()
                .layout_no_wrap(up_lbl, theme::semibold(11.5), up_col);
            let (up_rect, up_resp) = ui.allocate_exact_size(
                egui::vec2(up_galley.size().x + 32.0, 28.0),
                if up_picking {
                    egui::Sense::hover()
                } else {
                    egui::Sense::click()
                },
            );
            let up_resp = up_resp
                .on_hover_cursor(if up_picking {
                    egui::CursorIcon::Progress
                } else {
                    egui::CursorIcon::PointingHand
                })
                .on_hover_text(self.tr(
                    "Import 1 or multiple files into the current folder (or drag & drop from OS)",
                    "Importer 1 ou plusieurs fichiers dans le dossier courant (ou glisser-déposer depuis l'OS)",
                ));
            ui.painter().rect_filled(
                up_rect,
                6.0,
                if !up_picking && up_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                up_rect,
                6.0,
                egui::Stroke::new(
                    1.0,
                    if !up_picking && up_resp.hovered() {
                        GOLD
                    } else {
                        BORDER_STRONG
                    },
                ),
                egui::StrokeKind::Inside,
            );
            theme::upload_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(up_rect.left() + 13.0, up_rect.center().y),
                    egui::vec2(13.0, 13.0),
                ),
                up_col,
            );
            ui.painter().galley(
                egui::pos2(
                    up_rect.left() + 23.0,
                    up_rect.center().y - up_galley.size().y / 2.0,
                ),
                up_galley,
                up_col,
            );
            if !up_picking && up_resp.clicked() {
                self.explorer_upload_picking = true;
                let title = self.tr(
                    "Select file(s) to upload",
                    "Sélectionner le(s) fichier(s) à importer",
                );
                let root_path_bg = root_path.clone();
                let cur_dir_bg = self.explorer_current_dir.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let files = crate::folder_picker::pick_files_blocking(title);
                    // Always deliver so `explorer_upload_picking` resets to false even when cancelled.
                    deliver(
                        &tx,
                        &ctx,
                        Msg::FilesPickedForExplorer {
                            root_path: root_path_bg,
                            cur_dir: cur_dir_bg,
                            files,
                        },
                    );
                });
            }

            // New File button with vector file_plus_icon
            let (nf_rect, nf_resp) =
                ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
            let nf_resp = nf_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr("New file", "Nouveau fichier"));
            ui.painter().rect_filled(
                nf_rect,
                6.0,
                if nf_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                nf_rect,
                6.0,
                egui::Stroke::new(1.0, if nf_resp.hovered() { BORDER_STRONG } else { BORDER }),
                egui::StrokeKind::Inside,
            );
            theme::file_plus_icon(
                ui.painter(),
                egui::Rect::from_center_size(nf_rect.center(), egui::vec2(14.0, 14.0)),
                if nf_resp.hovered() { GOLD } else { TEXT_SOFT },
            );
            if nf_resp.clicked() {
                self.explorer_new_item_mode = Some((false, String::new()));
            }

            // New Folder button with vector folder_plus
            let (nd_rect, nd_resp) =
                ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
            let nd_resp = nd_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr("New folder", "Nouveau dossier"));
            ui.painter().rect_filled(
                nd_rect,
                6.0,
                if nd_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                nd_rect,
                6.0,
                egui::Stroke::new(1.0, if nd_resp.hovered() { BORDER_STRONG } else { BORDER }),
                egui::StrokeKind::Inside,
            );
            theme::folder_plus(
                ui.painter(),
                egui::Rect::from_center_size(nd_rect.center(), egui::vec2(14.0, 14.0)),
                if nd_resp.hovered() { GOLD } else { TEXT_SOFT },
            );
            if nd_resp.clicked() {
                self.explorer_new_item_mode = Some((true, String::new()));
            }

            // Refresh button with vector refresh_icon
            let (rf_rect, rf_resp) =
                ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
            let rf_resp = rf_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr("Refresh explorer", "Rafraîchir l'explorateur"));
            ui.painter().rect_filled(
                rf_rect,
                6.0,
                if rf_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                rf_rect,
                6.0,
                egui::Stroke::new(1.0, if rf_resp.hovered() { BORDER_STRONG } else { BORDER }),
                egui::StrokeKind::Inside,
            );
            theme::refresh_icon(
                ui.painter(),
                egui::Rect::from_center_size(rf_rect.center(), egui::vec2(14.0, 14.0)),
                if rf_resp.hovered() { GOLD } else { TEXT_SOFT },
            );
            if rf_resp.clicked() {
                self.explorer_error = None;
                self.explorer_refresh_nonce = self.explorer_refresh_nonce.wrapping_add(1);
                if let Some(prev) = self.explorer_preview.as_ref().map(|p| p.rel_path.clone()) {
                    self.open_explorer_preview(&root_path, &prev);
                }
            }
        });

        // ── 2. Interactive Breadcrumb (Fil d'Ariane) — Custom vector pill (never orange-on-orange!) ──
        body_ui.add_space(6.0);
        body_ui.horizontal_wrapped(|ui| {
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            let root_active = self.explorer_current_dir.is_empty();
            let bc_font = theme::semibold(11.5);
            let ws_trunc =
                truncate_str_to_px(ui.painter(), &workspace_name, bc_font.clone(), 160.0);
            let ws_gal = ui.painter().layout_no_wrap(
                ws_trunc,
                bc_font,
                if root_active { TEXT } else { TEXT_SOFT },
            );
            let (root_bc_rect, root_bc_resp) = ui.allocate_exact_size(
                egui::vec2(ws_gal.size().x + 30.0, 23.0),
                egui::Sense::click(),
            );
            let root_bc_resp = root_bc_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr("Project root", "Racine du projet"));
            ui.painter().rect_filled(
                root_bc_rect,
                6.0,
                if root_active || root_bc_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                root_bc_rect,
                6.0,
                egui::Stroke::new(
                    1.0,
                    if root_active {
                        GOLD
                    } else if root_bc_resp.hovered() {
                        BORDER_STRONG
                    } else {
                        BORDER
                    },
                ),
                egui::StrokeKind::Inside,
            );
            theme::folder(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(root_bc_rect.left() + 12.0, root_bc_rect.center().y),
                    egui::vec2(12.5, 12.5),
                ),
                if root_active { GOLD } else { TEXT_SOFT },
                false,
            );
            ui.painter().galley(
                egui::pos2(
                    root_bc_rect.left() + 22.0,
                    root_bc_rect.center().y - ws_gal.size().y / 2.0,
                ),
                ws_gal,
                if root_active { TEXT } else { TEXT_SOFT },
            );
            if root_bc_resp.clicked() {
                self.explorer_current_dir.clear();
            }
            if !self.explorer_current_dir.is_empty() {
                let parts: Vec<String> = self
                    .explorer_current_dir
                    .split('/')
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
                let mut accum = String::new();
                for (idx, seg) in parts.iter().enumerate() {
                    if !accum.is_empty() {
                        accum.push('/');
                    }
                    accum.push_str(seg);
                    ui.label(egui::RichText::new("/").size(11.0).color(DIM));
                    let is_last = idx + 1 == parts.len();
                    let target_rel = accum.clone();
                    let seg_font = if is_last {
                        theme::semibold(11.5)
                    } else {
                        egui::FontId::proportional(11.5)
                    };
                    let seg_trunc =
                        truncate_str_to_px(ui.painter(), seg, seg_font.clone(), 120.0);
                    let seg_gal = ui.painter().layout_no_wrap(
                        seg_trunc,
                        seg_font,
                        if is_last { TEXT } else { TEXT_SOFT },
                    );
                    let (seg_rect, seg_resp) = ui.allocate_exact_size(
                        egui::vec2(seg_gal.size().x + 14.0, 23.0),
                        egui::Sense::click(),
                    );
                    let seg_resp = seg_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if is_last || seg_resp.hovered() {
                        ui.painter().rect_filled(seg_rect, 6.0, SURFACE_RAISED);
                        ui.painter().rect_stroke(
                            seg_rect,
                            6.0,
                            egui::Stroke::new(1.0, if is_last { GOLD } else { BORDER_STRONG }),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter().galley(
                        egui::pos2(
                            seg_rect.left() + 7.0,
                            seg_rect.center().y - seg_gal.size().y / 2.0,
                        ),
                        seg_gal,
                        if is_last { TEXT } else { TEXT_SOFT },
                    );
                    if seg_resp.clicked() {
                        self.explorer_current_dir = target_rel;
                    }
                }
            }
        });

        // ── 3. Instant Filter / Search Input ──
        body_ui.add_space(6.0);
        body_ui.horizontal(|ui| {
            ui.add_space(10.0);
            let filter_w = (avail_w - 22.0).max(120.0);
            egui::Frame::NONE
                .fill(SURFACE)
                .stroke(egui::Stroke::new(1.0, BORDER))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(filter_w - 16.0);
                    ui.horizontal(|ui| {
                        let (srch_r, _) =
                            ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        theme::search(ui.painter(), srch_r.center(), 13.0, MUTED);
                        ui.add_space(4.0);
                        let hint = self.tr(
                            "Filter files by name or path...",
                            "Filtrer les fichiers par nom ou chemin...",
                        );
                        let filter_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.explorer_filter)
                                .frame(egui::Frame::NONE)
                                .hint_text(egui::RichText::new(hint).size(11.5).color(DIM))
                                .desired_width((filter_w - 64.0).max(60.0))
                                .font(egui::FontId::proportional(11.5)),
                        );
                        if filter_resp.changed() {
                            self.explorer_filter_dirty_at = Some(Instant::now());
                        }
                        if !self.explorer_filter.is_empty()
                            && ui
                                .add(egui::Button::new("✕").min_size(egui::vec2(28.0, 28.0)))
                                .on_hover_text(self.tr("Clear filter", "Effacer le filtre"))
                                .clicked()
                        {
                            self.explorer_filter.clear();
                            self.explorer_filter_dirty_at = None;
                        }
                    });
                });
        });

        // ── 4. Inline New File / Folder Bar ──
        if let Some((is_folder, mut name_buf)) = self.explorer_new_item_mode.clone() {
            body_ui.add_space(6.0);
            let mut create_now = false;
            let mut cancel_now = false;
            body_ui.horizontal(|ui| {
                ui.add_space(10.0);
                egui::Frame::NONE
                    .fill(SURFACE_RAISED)
                    .stroke(egui::Stroke::new(1.0, GOLD))
                    .corner_radius(7.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (ni_r, _) =
                            ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        if is_folder {
                            theme::folder_plus(ui.painter(), ni_r, GOLD);
                        } else {
                            theme::file_plus_icon(ui.painter(), ni_r, GOLD);
                        }
                        let hint = if is_folder {
                            self.tr("Folder name...", "Nom du dossier...")
                        } else {
                            self.tr("File name (e.g. notes.md)...", "Nom du fichier (ex: notes.md)...")
                        };
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut name_buf)
                                .hint_text(egui::RichText::new(hint).size(11.5).color(DIM))
                                .desired_width((avail_w - 150.0).max(80.0))
                                .font(egui::FontId::proportional(11.5)),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            create_now = true;
                        }
                        if ui
                            .button(egui::RichText::new(self.tr("Create", "Créer")).size(11.0).color(GREEN))
                            .clicked()
                        {
                            create_now = true;
                        }
                        if ui
                            .button(egui::RichText::new("✕").size(11.0).color(MUTED))
                            .clicked()
                        {
                            cancel_now = true;
                        }
                    });
            });
            if cancel_now {
                self.explorer_new_item_mode = None;
            } else if create_now {
                let clean = name_buf.trim();
                let rel_target = if self.explorer_current_dir.is_empty() {
                    clean.to_string()
                } else {
                    format!("{}/{}", self.explorer_current_dir, clean)
                };
                match validate_explorer_path(&root_path, &rel_target) {
                    Ok(full_target) if !clean.is_empty() => {
                        let res = if is_folder {
                            std::fs::create_dir_all(&full_target)
                        } else {
                            if let Some(p) = full_target.parent() {
                                let _ = std::fs::create_dir_all(p);
                            }
                            std::fs::write(&full_target, "")
                        };
                        match res {
                            Ok(()) => {
                                self.explorer_new_item_mode = None;
                                self.explorer_error = None;
                                self.explorer_refresh_nonce =
                                    self.explorer_refresh_nonce.wrapping_add(1);
                                if !is_folder {
                                    self.open_explorer_preview(&root_path, &rel_target);
                                }
                            }
                            Err(_) => {
                                self.explorer_error = Some(
                                    "500 Internal Error: impossible de créer l'élément.".to_string(),
                                );
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(err) => {
                        self.explorer_error = Some(err);
                    }
                }
            } else {
                self.explorer_new_item_mode = Some((is_folder, name_buf));
            }
        }

        // ── 5. Error State Banner with Retry Button ──
        if let Some(err_msg) = self.explorer_error.clone() {
            body_ui.add_space(6.0);
            body_ui.horizontal(|ui| {
                ui.add_space(10.0);
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(0xE7, 0x6A, 0x5E, 28))
                    .stroke(egui::Stroke::new(1.0, RED))
                    .corner_radius(7.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width((avail_w - 36.0).max(120.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(format!("⚠ {err_msg}"))
                                    .size(11.5)
                                    .color(RED),
                            );
                            ui.add_space(8.0);
                            if ui
                                .button(
                                    egui::RichText::new(self.tr("↻ Retry", "↻ Réessayer"))
                                        .size(11.0)
                                        .color(TEXT),
                                )
                                .clicked()
                            {
                                self.explorer_error = None;
                                self.explorer_refresh_nonce =
                                    self.explorer_refresh_nonce.wrapping_add(1);
                                if validate_explorer_path(&root_path, &self.explorer_current_dir).is_err()
                                {
                                    self.explorer_current_dir.clear();
                                }
                            }
                        });
                    });
            });
        }

        body_ui.add_space(6.0);

        // ── 6. Tree Listing + Preview Split (PERF-03: async worker + 150ms filter debounce) ──
        let has_preview = self.explorer_preview.is_some();
        let avail_h = body_ui.available_height().max(160.0);
        let tree_max_h = if has_preview {
            (avail_h * 0.44).clamp(130.0, 320.0)
        } else {
            (avail_h - 8.0).max(120.0)
        };

        let mut expanded_sorted: Vec<String> = self.expanded_explorer_dirs.iter().cloned().collect();
        expanded_sorted.sort();
        let desired_key = ExplorerTreeKey {
            root: root_key.clone(),
            current_dir: self.explorer_current_dir.clone(),
            expanded: expanded_sorted,
            filter: self.explorer_filter.clone(),
            nonce: self.explorer_refresh_nonce,
        };
        let debounce_waiting = self
            .explorer_filter_dirty_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(150));
        if debounce_waiting {
            body_ui
                .ctx()
                .request_repaint_after(Duration::from_millis(50));
        } else {
            self.explorer_filter_dirty_at = None;
            if self.explorer_tree_key.as_ref() != Some(&desired_key)
                && self.explorer_tree_inflight_key.as_ref() != Some(&desired_key)
            {
                self.explorer_tree_inflight_key = Some(desired_key.clone());
                let ws_bg = root_path.clone();
                let cur_bg = self.explorer_current_dir.clone();
                let exp_bg = self.expanded_explorer_dirs.clone();
                let filt_bg = self.explorer_filter.clone();
                let key_bg = desired_key;
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = list_explorer_tree(&ws_bg, &cur_bg, &exp_bg, &filt_bg);
                    deliver(&tx, &ctx, Msg::ExplorerTreeLoaded { key: key_bg, result });
                });
            }
        }
        let tree_result: Result<Vec<ExplorerEntry>, String> = self
            .explorer_tree_cache
            .clone()
            .unwrap_or_else(|| Ok(Vec::new()));

        let mut drop_move_action: Option<(String, String)> = None;
        let mut valid_drop_hovered = false;
        let mut invalid_drop_hovered = false;
        let mut delete_rel_target: Option<String> = None;
        let mut open_preview_target: Option<String> = None;
        let mut mention_target: Option<String> = None;
        let mut insert_session_target: Option<String> = None;
        let mut navigate_dir_target: Option<String> = None;
        let mut toggle_expand_target: Option<String> = None;

        let active_drag = self.explorer_drag_source.clone();

        egui::ScrollArea::vertical()
            .id_salt("right-panel-files-tree")
            .max_height(tree_max_h)
            .auto_shrink([false, false])
            .show(body_ui, |ui| {
                // Optional ".." parent row when inside a subfolder (also acts as a drop target!)
                if !self.explorer_current_dir.is_empty() {
                    let parent_rel = self
                        .explorer_current_dir
                        .rsplit_once('/')
                        .map(|(p, _)| p.to_string())
                        .unwrap_or_default();
                    let row_w = (avail_w - 20.0).max(120.0);
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(row_w, 26.0), egui::Sense::click());
                    let is_hov = row_resp.hovered();
                    if is_hov {
                        ui.painter()
                            .rect_filled(row_rect.shrink2(egui::vec2(8.0, 1.0)), 5.0, SURFACE_RAISED);
                    }
                    if let Some(ref src) = active_drag {
                        if is_hov {
                            valid_drop_hovered = true;
                            ui.painter().rect_stroke(
                                row_rect.shrink2(egui::vec2(8.0, 1.0)),
                                5.0,
                                egui::Stroke::new(1.5, GOLD),
                                egui::StrokeKind::Inside,
                            );
                            if ui.input(|i| i.pointer.any_released()) {
                                drop_move_action = Some((src.clone(), parent_rel.clone()));
                            }
                        }
                    }
                    ui.painter().text(
                        egui::pos2(row_rect.left() + 18.0, row_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        "↩ .. (Dossier parent)",
                        egui::FontId::proportional(11.5),
                        MUTED,
                    );
                    if row_resp.clicked() {
                        navigate_dir_target = Some(parent_rel);
                    }
                }

                match tree_result {
                    Err(err) => {
                        self.explorer_error = Some(err);
                    }
                    Ok(entries) if entries.is_empty() => {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(if self.explorer_filter.trim().is_empty() {
                                    self.tr(
                                        "This folder is empty. Drag & drop files here or click Upload.",
                                        "Ce dossier est vide. Glissez-déposez des fichiers ici ou cliquez sur Importer.",
                                    )
                                } else {
                                    self.tr(
                                        "No files match your filter.",
                                        "Aucun fichier ne correspond à votre filtre.",
                                    )
                                })
                                .size(11.5)
                                .color(MUTED),
                            );
                        });
                    }
                    Ok(entries) => {
                        for entry in entries {
                            let indent = 12.0 + (entry.depth as f32) * 14.0;
                            let row_w = (avail_w - 8.0).max(120.0);
                            let selected = self
                                .explorer_preview
                                .as_ref()
                                .is_some_and(|p| p.rel_path == entry.rel_path);
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                egui::vec2(row_w, 27.0),
                                egui::Sense::click_and_drag(),
                            );
                            let inner_rect = row_rect.shrink2(egui::vec2(8.0, 1.0));
                            let is_hov = row_resp.hovered();
                            let hov_t = theme::animate_hover(
                                ui.ctx(),
                                egui::Id::new(("exp-row-hov", &entry.rel_path)),
                                is_hov,
                            );

                            if selected {
                                ui.painter().rect_filled(
                                    inner_rect,
                                    5.0,
                                    egui::Color32::from_rgba_unmultiplied(0xE0, 0xD2, 0x92, 26),
                                );
                                ui.painter().rect_stroke(
                                    inner_rect,
                                    5.0,
                                    egui::Stroke::new(1.0, GOLD),
                                    egui::StrokeKind::Inside,
                                );
                            } else if hov_t > 0.01 {
                                ui.painter().rect_filled(
                                    inner_rect,
                                    5.0,
                                    SURFACE_RAISED.gamma_multiply(hov_t),
                                );
                            }

                            // Handle internal Drag & Drop
                            if row_resp.drag_started() {
                                self.explorer_drag_source = Some(entry.rel_path.clone());
                            }
                            if let Some(ref drag_src) = active_drag {
                                if is_hov && drag_src != &entry.rel_path {
                                    if entry.is_dir && !entry.rel_path.starts_with(&format!("{drag_src}/")) {
                                        valid_drop_hovered = true;
                                        ui.painter().rect_stroke(
                                            inner_rect,
                                            5.0,
                                            egui::Stroke::new(1.5, GOLD),
                                            egui::StrokeKind::Inside,
                                        );
                                        if ui.input(|i| i.pointer.any_released()) {
                                            drop_move_action =
                                                Some((drag_src.clone(), entry.rel_path.clone()));
                                        }
                                    } else {
                                        invalid_drop_hovered = true;
                                    }
                                }
                            }

                            if entry.is_dir {
                                let expanded = self.expanded_explorer_dirs.contains(&entry.rel_path)
                                    || !self.explorer_filter.trim().is_empty();
                                theme::chevron(
                                    ui.painter(),
                                    egui::pos2(
                                        inner_rect.left() + indent + 4.0 + 1.5 * hov_t,
                                        inner_rect.center().y,
                                    ),
                                    6.5,
                                    if is_hov || expanded { GOLD } else { MUTED },
                                    if expanded {
                                        theme::Chevron::Down
                                    } else {
                                        theme::Chevron::Right
                                    },
                                );
                                theme::folder(
                                    ui.painter(),
                                    egui::Rect::from_center_size(
                                        egui::pos2(
                                            inner_rect.left() + indent + 18.0 + 1.5 * hov_t,
                                            inner_rect.center().y,
                                        ),
                                        egui::vec2(13.0, 13.0),
                                    ),
                                    GOLD,
                                    expanded,
                                );
                                let name_x = inner_rect.left() + indent + 30.0 + 2.0 * hov_t;
                                let right_reserve = if is_hov { 68.0 } else { 76.0 };
                                let max_name_w =
                                    (inner_rect.right() - right_reserve - name_x).max(48.0);
                                let dir_font = theme::semibold(12.0);
                                let dir_name_trunc = truncate_str_to_px(
                                    ui.painter(),
                                    &entry.name,
                                    dir_font.clone(),
                                    max_name_w,
                                );
                                ui.painter().text(
                                    egui::pos2(name_x, inner_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    dir_name_trunc,
                                    dir_font,
                                    TEXT,
                                );
                                // Right side: modified time or open button on hover
                                if is_hov {
                                    let open_rect = egui::Rect::from_center_size(
                                        egui::pos2(inner_rect.right() - 32.0, inner_rect.center().y),
                                        egui::vec2(52.0, 20.0),
                                    );
                                    let open_resp = ui
                                        .interact(
                                            open_rect,
                                            egui::Id::new(("exp-open-dir", &entry.rel_path)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_text(self.tr(
                                            "Enter folder",
                                            "Ouvrir ce dossier comme racine",
                                        ));
                                    ui.painter().rect_filled(open_rect, 4.0, SURFACE);
                                    ui.painter().text(
                                        open_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        self.tr("Open ↳", "Ouvrir ↳"),
                                        egui::FontId::proportional(10.5),
                                        GOLD,
                                    );
                                    if open_resp.clicked() {
                                        navigate_dir_target = Some(entry.rel_path.clone());
                                    }
                                } else {
                                    ui.painter().text(
                                        egui::pos2(inner_rect.right() - 10.0, inner_rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        &entry.modified_label,
                                        egui::FontId::proportional(10.5),
                                        DIM,
                                    );
                                }
                                if row_resp.double_clicked() {
                                    navigate_dir_target = Some(entry.rel_path.clone());
                                } else if row_resp.clicked() {
                                    toggle_expand_target = Some(entry.rel_path.clone());
                                }
                                row_resp.on_hover_text(&entry.rel_path);
                            } else {
                                let (_, badge, badge_col) = classify_explorer_file(&entry.name);
                                let badge_rect = egui::Rect::from_min_size(
                                    egui::pos2(
                                        inner_rect.left() + indent + 1.5 * hov_t,
                                        inner_rect.center().y - 8.0,
                                    ),
                                    egui::vec2(28.0, 16.0),
                                );
                                ui.painter().rect_filled(
                                    badge_rect,
                                    4.0,
                                    egui::Color32::from_rgba_unmultiplied(
                                        badge_col.r(),
                                        badge_col.g(),
                                        badge_col.b(),
                                        34,
                                    ),
                                );
                                ui.painter().text(
                                    badge_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    badge,
                                    egui::FontId::monospace(9.5),
                                    badge_col,
                                );

                                let name_x = badge_rect.right() + 7.0 + 0.5 * hov_t;
                                let right_reserve = if is_hov { 78.0 } else { 104.0 };
                                let max_name_w =
                                    (inner_rect.right() - right_reserve - name_x).max(48.0);
                                let file_font = egui::FontId::proportional(12.0);
                                let file_name_trunc = truncate_str_to_px(
                                    ui.painter(),
                                    &entry.name,
                                    file_font.clone(),
                                    max_name_w,
                                );
                                ui.painter().text(
                                    egui::pos2(name_x, inner_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    file_name_trunc,
                                    file_font,
                                    if selected {
                                        GOLD
                                    } else {
                                        theme::lerp_color(TEXT_SOFT, TEXT, hov_t)
                                    },
                                );

                                if is_hov && active_drag.is_none() {
                                    let del_rect = egui::Rect::from_center_size(
                                        egui::pos2(inner_rect.right() - 16.0, inner_rect.center().y),
                                        egui::vec2(28.0, 28.0),
                                    );
                                    let ins_rect = egui::Rect::from_center_size(
                                        egui::pos2(inner_rect.right() - 46.0, inner_rect.center().y),
                                        egui::vec2(28.0, 28.0),
                                    );
                                    let at_rect = egui::Rect::from_center_size(
                                        egui::pos2(inner_rect.right() - 76.0, inner_rect.center().y),
                                        egui::vec2(28.0, 28.0),
                                    );
                                    let at_resp = ui
                                        .interact(
                                            at_rect,
                                            egui::Id::new(("exp-at", &entry.rel_path)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_text(self.tr(
                                            "Mention @file in session",
                                            "Mentionner @fichier dans la session",
                                        ));
                                    let ins_resp = ui
                                        .interact(
                                            ins_rect,
                                            egui::Id::new(("exp-ins", &entry.rel_path)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_text(self.tr(
                                            "Attach file to session",
                                            "Joindre le contenu à la session",
                                        ));
                                    let del_resp = ui
                                        .interact(
                                            del_rect,
                                            egui::Id::new(("exp-del", &entry.rel_path)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_text(self.tr("Delete file", "Supprimer le fichier"));
                                    for r in [at_rect, ins_rect, del_rect] {
                                        ui.painter().rect_filled(r, 4.0, SURFACE);
                                    }
                                    ui.painter().text(
                                        at_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "@",
                                        theme::semibold(10.5),
                                        GOLD,
                                    );
                                    theme::upload_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            ins_rect.center(),
                                            egui::vec2(12.0, 12.0),
                                        ),
                                        TEXT_SOFT,
                                    );
                                    theme::trash_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            del_rect.center(),
                                            egui::vec2(12.0, 12.0),
                                        ),
                                        RED,
                                    );
                                    if at_resp.clicked() {
                                        mention_target = Some(entry.rel_path.clone());
                                    } else if ins_resp.clicked() {
                                        insert_session_target = Some(entry.rel_path.clone());
                                    } else if del_resp.clicked() {
                                        delete_rel_target = Some(entry.rel_path.clone());
                                    } else if row_resp.clicked() {
                                        open_preview_target = Some(entry.rel_path.clone());
                                    }
                                } else {
                                    let meta_str = format!(
                                        "{} · {}",
                                        format_file_size(entry.size_bytes),
                                        entry.modified_label
                                    );
                                    ui.painter().text(
                                        egui::pos2(inner_rect.right() - 10.0, inner_rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        meta_str,
                                        egui::FontId::proportional(10.5),
                                        DIM,
                                    );
                                    if row_resp.clicked() {
                                        open_preview_target = Some(entry.rel_path.clone());
                                    }
                                }
                                row_resp.on_hover_text(format!(
                                    "{} ({}, {})",
                                    entry.rel_path,
                                    format_file_size(entry.size_bytes),
                                    entry.modified_label
                                ));
                            }
                        }
                    }
                }
            });

        // Visual feedback while dragging an explorer item internally
        if let Some(ref drag_src) = self.explorer_drag_source.clone() {
            if valid_drop_hovered {
                body_ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            } else if invalid_drop_hovered {
                body_ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            } else {
                body_ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if let Some(pos) = body_ui.ctx().input(|i| i.pointer.hover_pos()) {
                egui::Area::new(egui::Id::new("explorer-internal-drag-ghost"))
                    .fixed_pos(pos + egui::vec2(12.0, 12.0))
                    .order(egui::Order::Tooltip)
                    .interactable(false)
                    .show(body_ui.ctx(), |ui| {
                        egui::Frame::NONE
                            .fill(SURFACE_RAISED)
                            .stroke(egui::Stroke::new(
                                1.0,
                                if invalid_drop_hovered { RED } else { GOLD },
                            ))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (dr_r, _) = ui.allocate_exact_size(
                                        egui::vec2(12.0, 12.0),
                                        egui::Sense::hover(),
                                    );
                                    theme::doc_icon(ui.painter(), dr_r.center(), 12.0, GOLD);
                                    ui.label(
                                        egui::RichText::new(drag_src)
                                            .size(11.0)
                                            .color(TEXT),
                                    );
                                });
                            });
                    });
            }
            if body_ui.ctx().input(|i| i.pointer.any_released()) {
                if drop_move_action.is_none() {
                    if let Some(pos) = body_ui
                        .ctx()
                        .input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()))
                    {
                        let dropped_on_chat = self
                            .last_composer_rect
                            .is_some_and(|r| r.expand(24.0).contains(pos))
                            || !body_ui.max_rect().contains(pos);
                        if dropped_on_chat {
                            insert_session_target = Some(drag_src.clone());
                        }
                    }
                }
                self.explorer_drag_source = None;
            }
        }

        // Execute deferred tree actions
        if let Some((src_rel, dst_dir_rel)) = drop_move_action {
            match move_explorer_entry(&root_path, &src_rel, &dst_dir_rel) {
                Ok(new_rel) => {
                    self.explorer_error = None;
                    self.explorer_refresh_nonce = self.explorer_refresh_nonce.wrapping_add(1);
                    if self
                        .explorer_preview
                        .as_ref()
                        .is_some_and(|p| p.rel_path == src_rel)
                    {
                        self.open_explorer_preview(&root_path, &new_rel);
                    }
                    self.toast(
                        format!("Déplacé vers {new_rel} ✓"),
                        false,
                    );
                }
                Err(err) => {
                    self.explorer_error = Some(err);
                }
            }
        }
        if let Some(dir_rel) = navigate_dir_target {
            if validate_explorer_path(&root_path, &dir_rel).is_ok() {
                self.explorer_current_dir = dir_rel;
                self.explorer_error = None;
            }
        }
        if let Some(dir_rel) = toggle_expand_target {
            if !self.expanded_explorer_dirs.remove(&dir_rel) {
                self.expanded_explorer_dirs.insert(dir_rel);
            }
        }
        if let Some(rel) = open_preview_target {
            self.open_explorer_preview(&root_path, &rel);
        }
        if let Some(rel) = mention_target {
            self.append_attachment_text(&format!("@{rel}"));
            self.toast(format!("Mention @{rel} ajoutée à la session."), false);
        }
        if let Some(rel) = insert_session_target {
            if let Ok(full) = validate_explorer_path(&root_path, &rel) {
                self.attach_paths(vec![full]);
            }
        }
        if let Some(rel) = delete_rel_target {
            match validate_explorer_path(&root_path, &rel) {
                Ok(full) => {
                    let res = if full.is_dir() {
                        std::fs::remove_dir_all(&full)
                    } else {
                        std::fs::remove_file(&full)
                    };
                    match res {
                        Ok(()) => {
                            self.explorer_refresh_nonce =
                                self.explorer_refresh_nonce.wrapping_add(1);
                            if self
                                .explorer_preview
                                .as_ref()
                                .is_some_and(|p| p.rel_path == rel)
                            {
                                self.explorer_preview = None;
                            }
                            self.toast(format!("Supprimé : {rel}"), false);
                        }
                        Err(_) => {
                            self.explorer_error =
                                Some("500 Internal Error: suppression impossible.".to_string());
                        }
                    }
                }
                Err(err) => {
                    self.explorer_error = Some(err);
                }
            }
        }

        // ── 7. Rich File Preview Pane (`self.explorer_preview`) ──
        if let Some(preview) = self.explorer_preview.clone() {
            body_ui.add_space(6.0);
            let div_y = body_ui.cursor().top();
            body_ui.painter().hline(
                body_ui.max_rect().x_range(),
                div_y,
                egui::Stroke::new(1.0, BORDER),
            );
            body_ui.add_space(6.0);

            let mut close_preview = false;
            let mut toggle_raw_md = false;
            let mut retry_preview = false;

            body_ui.horizontal_wrapped(|ui| {
                ui.add_space(10.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                let (_, badge, badge_col) = classify_explorer_file(&preview.name);
                ui.label(
                    egui::RichText::new(format!("[{badge}]"))
                        .monospace()
                        .size(11.0)
                        .color(badge_col),
                );
                ui.label(
                    egui::RichText::new(&preview.rel_path)
                        .font(theme::semibold(12.0))
                        .color(TEXT),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "({} · {})",
                        format_file_size(preview.size_bytes),
                        preview.modified_label
                    ))
                    .size(11.0)
                    .color(MUTED),
                );

                if preview.kind == ExplorerFileKind::Markdown {
                    let md_lbl = if preview.raw_markdown {
                        self.tr("Rendered", "Rendu")
                    } else {
                        self.tr("<> Raw", "<> Source")
                    };
                    if ui
                        .button(egui::RichText::new(md_lbl).size(11.0).color(GOLD))
                        .clicked()
                    {
                        toggle_raw_md = true;
                    }
                }

                if ui
                    .button(egui::RichText::new("@ Mention").size(11.0).color(GOLD))
                    .on_hover_text(self.tr(
                        "Insert @path in current session",
                        "Insérer @chemin dans la session courante",
                    ))
                    .clicked()
                {
                    self.append_attachment_text(&format!("@{}", preview.rel_path));
                    self.toast(
                        format!("@{} ajouté au prompt.", preview.rel_path),
                        false,
                    );
                }

                if ui
                    .button(
                        egui::RichText::new(self.tr("+ Insert", "+ Insérer"))
                            .size(11.0)
                            .color(TEXT_SOFT),
                    )
                    .on_hover_text(self.tr(
                        "Attach file content to current session",
                        "Joindre le contenu à la session courante",
                    ))
                    .clicked()
                {
                    match &preview.content {
                        ExplorerPreviewContent::Text { content, .. } => {
                            self.append_attachment_text(&format!(
                                "[Attached: {}]\n```\n{}\n```",
                                preview.rel_path, content
                            ));
                            self.toast("Contenu inséré dans la session ✓", false);
                        }
                        ExplorerPreviewContent::Image { abs_path, .. } => {
                            self.attach_image_path(abs_path.clone());
                            self.toast("Image jointe au prompt ✓", false);
                        }
                        _ => {
                            self.append_attachment_text(&format!("[File: @{}]", preview.rel_path));
                            self.toast("Référence fichier ajoutée à la session ✓", false);
                        }
                    }
                }

                if ui
                    .button(
                        egui::RichText::new(self.tr("Copy", "Copier"))
                            .size(11.0)
                            .color(TEXT_SOFT),
                    )
                    .clicked()
                {
                    if let ExplorerPreviewContent::Text { ref content, .. } = preview.content {
                        ui.ctx().copy_text(content.clone());
                    } else {
                        ui.ctx().copy_text(preview.rel_path.clone());
                    }
                    self.toast("Copié dans le presse-papiers ✓", false);
                }

                if ui
                    .button(egui::RichText::new("✕").size(11.0).color(MUTED))
                    .on_hover_text(self.tr("Close preview", "Fermer l'aperçu"))
                    .clicked()
                {
                    close_preview = true;
                }
            });

            body_ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .id_salt("right-panel-file-preview-body")
                .auto_shrink([false, false])
                .show(body_ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.set_width((avail_w - 24.0).max(120.0));
                            match &preview.content {
                                ExplorerPreviewContent::Text {
                                    content,
                                    line_count,
                                    truncated,
                                } => {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("{line_count} lignes"))
                                                .size(10.5)
                                                .color(DIM),
                                        );
                                        if *truncated {
                                            ui.add_space(8.0);
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "⚠ Large file: preview truncated to 256 KB",
                                                    "⚠ Fichier volumineux : aperçu limité aux 256 premiers KB",
                                                ))
                                                .size(10.5)
                                                .color(GOLD),
                                            );
                                        }
                                    });
                                    ui.add_space(4.0);
                                    if preview.kind == ExplorerFileKind::Markdown
                                        && !preview.raw_markdown
                                    {
                                        egui::Frame::NONE
                                            .fill(SURFACE)
                                            .stroke(egui::Stroke::new(1.0, BORDER))
                                            .corner_radius(8.0)
                                            .inner_margin(10.0)
                                            .show(ui, |ui| {
                                                CommonMarkViewer::new().show(
                                                    ui,
                                                    &mut self.markdown_cache,
                                                    content,
                                                );
                                            });
                                    } else {
                                        let lang = match &preview.kind {
                                            ExplorerFileKind::Code(l) => l.as_str(),
                                            ExplorerFileKind::Markdown => "markdown",
                                            _ => "text",
                                        };
                                        let fenced = format!("```{lang}\n{content}\n```");
                                        CommonMarkViewer::new().show(
                                            ui,
                                            &mut self.markdown_cache,
                                            &fenced,
                                        );
                                    }
                                }
                                ExplorerPreviewContent::Image {
                                    abs_path,
                                    dimensions,
                                } => {
                                    if let Some((w, h)) = dimensions {
                                        ui.label(
                                            egui::RichText::new(format!("Dimensions : {w} × {h} px"))
                                                .size(11.0)
                                                .color(MUTED),
                                        );
                                        ui.add_space(4.0);
                                    }
                                    let ctx = ui.ctx().clone();
                                    if let Some(tex) = self.texture_for(&ctx, abs_path) {
                                        let max_w = (avail_w - 36.0).max(120.0);
                                        let tex_size = tex.size_vec2();
                                        let scale = (max_w / tex_size.x.max(1.0)).min(1.0);
                                        let draw_size = egui::vec2(
                                            (tex_size.x * scale).max(48.0),
                                            (tex_size.y * scale).clamp(48.0, 340.0),
                                        );
                                        ui.add(
                                            egui::Image::new(&tex)
                                                .fit_to_exact_size(draw_size)
                                                .corner_radius(8.0),
                                        );
                                    } else {
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Unable to decode image preview.",
                                                "Impossible de décoder l'aperçu de l'image.",
                                            ))
                                            .size(11.5)
                                            .color(RED),
                                        );
                                    }
                                }
                                ExplorerPreviewContent::Pdf {
                                    page_estimate,
                                    summary,
                                    abs_path,
                                } => {
                                    egui::Frame::NONE
                                        .fill(SURFACE)
                                        .stroke(egui::Stroke::new(1.0, BORDER))
                                        .corner_radius(8.0)
                                        .inner_margin(12.0)
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "[PDF] Document PDF (~{page_estimate} page(s))"
                                                ))
                                                .font(theme::semibold(12.5))
                                                .color(TEXT),
                                            );
                                            ui.add_space(6.0);
                                            ui.label(
                                                egui::RichText::new(summary)
                                                    .size(11.5)
                                                    .monospace()
                                                    .color(TEXT_SOFT),
                                            );
                                            ui.add_space(8.0);
                                            if ui
                                                .button(
                                                    egui::RichText::new(self.tr(
                                                        "↗ Open PDF viewer",
                                                        "↗ Ouvrir le lecteur PDF",
                                                    ))
                                                    .size(11.5)
                                                    .color(GOLD),
                                                )
                                                .clicked()
                                            {
                                                let _ = std::process::Command::new("explorer")
                                                    .arg(abs_path)
                                                    .spawn();
                                            }
                                        });
                                }
                                ExplorerPreviewContent::Binary { hex_preview } => {
                                    egui::Frame::NONE
                                        .fill(SURFACE)
                                        .stroke(egui::Stroke::new(1.0, BORDER))
                                        .corner_radius(8.0)
                                        .inner_margin(10.0)
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "Binary / non-text file — hexadecimal header preview (first 256 bytes):",
                                                    "Fichier binaire / non textuel — aperçu hexadécimal (256 premiers octets) :",
                                                ))
                                                .size(11.0)
                                                .color(MUTED),
                                            );
                                            ui.add_space(6.0);
                                            ui.label(
                                                egui::RichText::new(hex_preview)
                                                    .size(11.0)
                                                    .monospace()
                                                    .color(TEXT_SOFT),
                                            );
                                        });
                                }
                                ExplorerPreviewContent::Error(err) => {
                                    ui.label(
                                        egui::RichText::new(format!("⚠ {err}"))
                                            .size(11.5)
                                            .color(RED),
                                    );
                                    ui.add_space(6.0);
                                    if ui
                                        .button(
                                            egui::RichText::new(self.tr("↻ Retry", "↻ Réessayer"))
                                                .size(11.5)
                                                .color(TEXT),
                                        )
                                        .clicked()
                                    {
                                        retry_preview = true;
                                    }
                                }
                            }
                        });
                    });
                });

            if close_preview {
                self.explorer_preview = None;
            } else if toggle_raw_md {
                if let Some(ref mut p) = self.explorer_preview {
                    p.raw_markdown = !p.raw_markdown;
                }
            } else if retry_preview {
                self.open_explorer_preview(&root_path, &preview.rel_path);
            }
        }
    }

    pub(super) fn draw_browser_panel(&mut self, ui: &mut egui::Ui, panel_w: f32) {
        let snap = crate::browser::ui_snapshot();
        let active_idx = snap.active_tab.min(snap.tabs.len().saturating_sub(1));
        let active_tab = snap
            .tabs
            .get(active_idx)
            .cloned()
            .unwrap_or_default();

        if active_tab.loading {
            self.ctx.request_repaint_after(Duration::from_millis(80));
        }

        // Sync URL bar when tab URL changes externally (e.g., AI navigation or link click)
        if active_tab.url != self.browser_url_synced {
            self.browser_url_synced = active_tab.url.clone();
            self.browser_url_input = active_tab.url.clone();
        }

        // ── 1. Browser Navigation Bar (Codex style: `[← → ↻]`  `( Rechercher ou saisir une URL )`  `[🖱 📸]`) ──
        let (nav_rect, _) = ui.allocate_exact_size(egui::vec2(panel_w, 42.0), egui::Sense::hover());
        ui.painter().rect_filled(
            nav_rect,
            0.0,
            egui::Color32::from_rgb(0x12, 0x12, 0x12),
        );
        ui.painter().hline(
            nav_rect.x_range(),
            nav_rect.bottom(),
            egui::Stroke::new(1.0, BORDER),
        );

        // Left pill container for Back, Forward, Reload
        let nav_pill = egui::Rect::from_min_size(
            egui::pos2(nav_rect.left() + 10.0, nav_rect.center().y - 14.0),
            egui::vec2(82.0, 28.0),
        );
        ui.painter().rect_filled(
            nav_pill,
            14.0,
            egui::Color32::from_rgb(0x1A, 0x1A, 0x1A),
        );
        ui.painter().rect_stroke(
            nav_pill,
            14.0,
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );

        let back_r = egui::Rect::from_center_size(
            egui::pos2(nav_pill.left() + 15.0, nav_pill.center().y),
            egui::vec2(28.0, 28.0),
        );
        let back_resp = ui
            .interact(back_r, egui::Id::new("browser-nav-back"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr("Back", "Précédent"));
        ui.painter().text(
            back_r.center(),
            egui::Align2::CENTER_CENTER,
            "←",
            egui::FontId::proportional(13.0),
            if back_resp.hovered() { TEXT } else { MUTED },
        );
        if back_resp.clicked() {
            crate::browser::spawn_ui_action(serde_json::json!({"action": "back"}), self.ctx.clone());
        }

        let fwd_r = egui::Rect::from_center_size(
            egui::pos2(nav_pill.center().x, nav_pill.center().y),
            egui::vec2(28.0, 28.0),
        );
        let fwd_resp = ui
            .interact(fwd_r, egui::Id::new("browser-nav-fwd"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr("Forward", "Suivant"));
        ui.painter().text(
            fwd_r.center(),
            egui::Align2::CENTER_CENTER,
            "→",
            egui::FontId::proportional(13.0),
            if fwd_resp.hovered() { TEXT } else { MUTED },
        );
        if fwd_resp.clicked() {
            crate::browser::spawn_ui_action(
                serde_json::json!({"action": "forward"}),
                self.ctx.clone(),
            );
        }

        let reload_r = egui::Rect::from_center_size(
            egui::pos2(nav_pill.right() - 15.0, nav_pill.center().y),
            egui::vec2(28.0, 28.0),
        );
        let reload_resp = ui
            .interact(
                reload_r,
                egui::Id::new("browser-nav-reload"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr("Reload", "Actualiser"));
        ui.painter().text(
            reload_r.center(),
            egui::Align2::CENTER_CENTER,
            if active_tab.loading { "⏳" } else { "↻" },
            egui::FontId::proportional(13.0),
            if active_tab.loading {
                GOLD
            } else if reload_resp.hovered() {
                TEXT
            } else {
                MUTED
            },
        );
        if reload_resp.clicked() {
            crate::browser::spawn_ui_action(
                serde_json::json!({"action": "reload"}),
                self.ctx.clone(),
            );
        }

        // Right-side buttons: Screenshot (`📸`) + Virtual Mouse status (`🖱`)
        let shot_btn = egui::Rect::from_center_size(
            egui::pos2(nav_rect.right() - 22.0, nav_rect.center().y),
            egui::vec2(28.0, 28.0),
        );
        let shot_resp = ui
            .interact(
                shot_btn,
                egui::Id::new("browser-take-shot-btn"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Capture screenshot & attach to chat",
                "Capturer l'écran et joindre au chat",
            ));
        ui.painter().rect_filled(
            shot_btn,
            14.0,
            if shot_resp.hovered() {
                SURFACE_RAISED
            } else {
                egui::Color32::from_rgb(0x1A, 0x1A, 0x1A)
            },
        );
        ui.painter().rect_stroke(
            shot_btn,
            14.0,
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            shot_btn.center(),
            egui::Align2::CENTER_CENTER,
            "📸",
            egui::FontId::proportional(12.0),
            if shot_resp.hovered() { GOLD } else { TEXT_SOFT },
        );
        if shot_resp.clicked() {
            if let Some(ref path) = active_tab.screenshot_path {
                self.attach_image_path(path.clone());
                self.copy_image_to_clipboard(path);
            } else {
                crate::browser::spawn_ui_action(
                    serde_json::json!({"action": "screenshot"}),
                    self.ctx.clone(),
                );
            }
        }

        let mouse_btn = egui::Rect::from_center_size(
            egui::pos2(nav_rect.right() - 56.0, nav_rect.center().y),
            egui::vec2(28.0, 28.0),
        );
        let mouse_resp = ui
            .interact(
                mouse_btn,
                egui::Id::new("browser-vmouse-badge"),
                egui::Sense::hover(),
            )
            .on_hover_text(format!(
                "Souris virtuelle IA : ({:.0}, {:.0})\n{}",
                active_tab.mouse_x,
                active_tab.mouse_y,
                if active_tab.last_action.is_empty() {
                    "Prête — l'IA et vous pouvez cliquer dans la page"
                } else {
                    &active_tab.last_action
                }
            ));
        ui.painter().rect_filled(
            mouse_btn,
            14.0,
            egui::Color32::from_rgb(0x1A, 0x1A, 0x1A),
        );
        ui.painter().rect_stroke(
            mouse_btn,
            14.0,
            egui::Stroke::new(
                1.0,
                if !active_tab.last_action.is_empty() {
                    GOLD
                } else {
                    BORDER
                },
            ),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            mouse_btn.center(),
            egui::Align2::CENTER_CENTER,
            "🖱",
            egui::FontId::proportional(12.0),
            if mouse_resp.hovered() || !active_tab.last_action.is_empty() {
                GOLD
            } else {
                MUTED
            },
        );

        // Centered pill URL / search input bar
        let url_bar_left = nav_pill.right() + 12.0;
        let url_bar_right = (mouse_btn.left() - 12.0).max(url_bar_left + 120.0);
        let url_pill = egui::Rect::from_min_max(
            egui::pos2(url_bar_left, nav_rect.center().y - 14.0),
            egui::pos2(url_bar_right, nav_rect.center().y + 14.0),
        );
        ui.painter().rect_filled(
            url_pill,
            14.0,
            egui::Color32::from_rgb(0x1C, 0x1C, 0x1C),
        );
        ui.painter().rect_stroke(
            url_pill,
            14.0,
            egui::Stroke::new(1.0, egui::Color32::from_rgb(0x2B, 0x2B, 0x2B)),
            egui::StrokeKind::Inside,
        );

        let url_inner = url_pill.shrink2(egui::vec2(14.0, 4.0));
        let mut url_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(url_inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let url_hint = self.tr(
            "Search or enter a URL",
            "Rechercher ou saisir une URL",
        );
        let url_edit = url_ui.add_sized(
            url_inner.size(),
            egui::TextEdit::singleline(&mut self.browser_url_input)
                .frame(egui::Frame::NONE)
                .font(egui::FontId::proportional(12.0))
                .text_color(TEXT)
                .hint_text(
                    egui::RichText::new(url_hint)
                    .size(12.0)
                    .color(MUTED),
                ),
        );
        if url_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let target = self.browser_url_input.trim().to_string();
            if !target.is_empty() {
                let normalized = crate::browser::normalize_url_or_search(&target);
                self.browser_url_input = normalized.clone();
                self.browser_url_synced = normalized.clone();
                crate::browser::spawn_ui_action(
                    serde_json::json!({"action": "open", "url": normalized}),
                    self.ctx.clone(),
                );
            }
        }

        // ── 2. Browser Body: Either Codex "Nouvel onglet" OR Live Webpage + Virtual Mouse ──
        let has_page = !active_tab.url.is_empty() || active_tab.screenshot_path.is_some();
        if !has_page && !active_tab.loading {
            // Codex "Nouvel onglet" Screen (1:1 with user's screenshot)
            egui::ScrollArea::vertical()
                .id_salt("codex-browser-new-tab-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(36.0);
                    let content_w = (panel_w - 64.0).clamp(240.0, 560.0);
                    let left_pad = ((panel_w - content_w) * 0.5).max(16.0);
                    ui.horizontal(|ui| {
                        ui.add_space(left_pad);
                        ui.vertical(|ui| {
                            ui.set_max_width(content_w);

                            // Section: Outils
                            ui.label(
                                egui::RichText::new(self.tr("Tools", "Outils"))
                                    .font(theme::semibold(12.5))
                                    .color(TEXT),
                            );
                            ui.add_space(10.0);

                            let gap = 12.0;
                            let card_w = ((content_w - gap) * 0.5).max(110.0);
                            let card_h = 38.0;
                            ui.horizontal(|ui| {
                                // Card 1: Terminal
                                let (t_rect, t_resp) = ui.allocate_exact_size(
                                    egui::vec2(card_w, card_h),
                                    egui::Sense::click(),
                                );
                                let t_resp =
                                    t_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    t_rect,
                                    8.0,
                                    if t_resp.hovered() {
                                        egui::Color32::from_rgb(0x22, 0x22, 0x22)
                                    } else {
                                        egui::Color32::from_rgb(0x1A, 0x1A, 0x1A)
                                    },
                                );
                                ui.painter().rect_stroke(
                                    t_rect,
                                    8.0,
                                    egui::Stroke::new(1.0, egui::Color32::from_rgb(0x28, 0x28, 0x28)),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    egui::pos2(t_rect.left() + 14.0, t_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    ">_   Terminal",
                                    egui::FontId::proportional(12.0),
                                    TEXT,
                                );
                                let kbd_rect = egui::Rect::from_center_size(
                                    egui::pos2(t_rect.right() - 46.0, t_rect.center().y),
                                    egui::vec2(38.0, 18.0),
                                );
                                ui.painter().rect_filled(
                                    kbd_rect,
                                    4.0,
                                    egui::Color32::from_rgb(0x26, 0x26, 0x26),
                                );
                                ui.painter().text(
                                    kbd_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Ctrl+`",
                                    egui::FontId::proportional(10.0),
                                    MUTED,
                                );
                                ui.painter().text(
                                    egui::pos2(t_rect.right() - 14.0, t_rect.center().y),
                                    egui::Align2::CENTER_CENTER,
                                    "⋯",
                                    egui::FontId::proportional(12.0),
                                    MUTED,
                                );
                                if t_resp.clicked() {
                                    self.right_panel_tab = RightPanelTab::Terminal;
                                }

                                ui.add_space(gap);

                                // Card 2: Plus d'outils...
                                let (m_rect, m_resp) = ui.allocate_exact_size(
                                    egui::vec2(card_w, card_h),
                                    egui::Sense::click(),
                                );
                                let m_resp =
                                    m_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    m_rect,
                                    8.0,
                                    if m_resp.hovered() || self.browser_more_tools_open {
                                        egui::Color32::from_rgb(0x22, 0x22, 0x22)
                                    } else {
                                        egui::Color32::from_rgb(0x1A, 0x1A, 0x1A)
                                    },
                                );
                                ui.painter().rect_stroke(
                                    m_rect,
                                    8.0,
                                    egui::Stroke::new(1.0, egui::Color32::from_rgb(0x28, 0x28, 0x28)),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    egui::pos2(m_rect.left() + 14.0, m_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr("⊞   More tools...", "⊞   Plus d'outils..."),
                                    egui::FontId::proportional(12.0),
                                    TEXT,
                                );
                                theme::chevron(
                                    ui.painter(),
                                    egui::pos2(m_rect.right() - 16.0, m_rect.center().y),
                                    8.0,
                                    MUTED,
                                    if self.browser_more_tools_open {
                                        theme::Chevron::Down
                                    } else {
                                        theme::Chevron::Right
                                    },
                                );
                                if m_resp.clicked() {
                                    self.browser_more_tools_open = !self.browser_more_tools_open;
                                }
                            });

                            if self.browser_more_tools_open {
                                ui.add_space(8.0);
                                egui::Frame::NONE
                                    .fill(egui::Color32::from_rgb(0x16, 0x16, 0x16))
                                    .stroke(egui::Stroke::new(1.0, BORDER))
                                    .corner_radius(8.0)
                                    .inner_margin(10.0)
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            if ui
                                                .button(self.tr(
                                                    "◐ Context & Tokens",
                                                    "◐ Contexte & Jetons",
                                                ))
                                                .clicked()
                                            {
                                                self.right_panel_tab = RightPanelTab::Overview;
                                            }
                                            if ui
                                                .button(self.tr("⎇ Git Review", "⎇ Revue Git"))
                                                .clicked()
                                            {
                                                self.refresh_git();
                                                self.right_panel_tab = RightPanelTab::Review;
                                            }
                                            if ui
                                                .button(self.tr(
                                                    "📁 Workspace Files",
                                                    "📁 Fichiers du projet",
                                                ))
                                                .clicked()
                                            {
                                                self.right_panel_tab = RightPanelTab::Files;
                                            }
                                        });
                                    });
                            }

                            ui.add_space(28.0);

                            // Section: Suggestions
                            ui.label(
                                egui::RichText::new(self.tr("Suggestions", "Suggestions"))
                                    .font(theme::semibold(12.5))
                                    .color(TEXT),
                            );
                            ui.add_space(18.0);

                            let suggestions = [
                                ("ChatGPT", "https://chatgpt.com", "۞"),
                                ("Google", "https://www.google.com", "G"),
                                ("DuckDuckGo", "https://duckduckgo.com", "🔍"),
                                ("GitHub", "https://github.com", "🐙"),
                                ("Localhost", "http://localhost:3000", "⚡"),
                            ];
                            ui.horizontal_wrapped(|ui| {
                                let total_sugg_w = suggestions.len() as f32 * 84.0;
                                let start_pad = ((content_w - total_sugg_w) * 0.5).max(0.0);
                                ui.add_space(start_pad);
                                for (name, url, icon) in suggestions {
                                    let (tile_r, tile_resp) = ui.allocate_exact_size(
                                        egui::vec2(76.0, 74.0),
                                        egui::Sense::click(),
                                    );
                                    let tile_resp = tile_resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(url);
                                    let circle_c =
                                        egui::pos2(tile_r.center().x, tile_r.top() + 22.0);
                                    ui.painter().circle_filled(
                                        circle_c,
                                        20.0,
                                        if tile_resp.hovered() {
                                            egui::Color32::from_rgb(0x28, 0x28, 0x28)
                                        } else {
                                            egui::Color32::from_rgb(0x1C, 0x1C, 0x1C)
                                        },
                                    );
                                    ui.painter().circle_stroke(
                                        circle_c,
                                        20.0,
                                        egui::Stroke::new(
                                            1.0,
                                            if tile_resp.hovered() { GOLD } else { BORDER },
                                        ),
                                    );
                                    ui.painter().text(
                                        circle_c,
                                        egui::Align2::CENTER_CENTER,
                                        icon,
                                        theme::semibold(15.0),
                                        if tile_resp.hovered() { GOLD } else { TEXT },
                                    );
                                    ui.painter().text(
                                        egui::pos2(tile_r.center().x, tile_r.bottom() - 10.0),
                                        egui::Align2::CENTER_CENTER,
                                        name,
                                        egui::FontId::proportional(11.5),
                                        if tile_resp.hovered() { TEXT } else { TEXT_SOFT },
                                    );
                                    if tile_resp.clicked() {
                                        self.browser_url_input = url.to_string();
                                        self.browser_url_synced = url.to_string();
                                        crate::browser::spawn_ui_action(
                                            serde_json::json!({
                                                "action": "open",
                                                "url": url
                                            }),
                                            self.ctx.clone(),
                                        );
                                    }
                                }
                            });
                        });
                    });
                });
            return;
        }

        // ── Live Rendered Webpage Viewport + Virtual Mouse (`Souris virtuelle`) ──
        let avail_h = ui.available_height();
        let bottom_bar_h = 40.0;
        let viewport_area_h = (avail_h - bottom_bar_h).max(160.0);

        let (vp_container, _) = ui.allocate_exact_size(
            egui::vec2(panel_w, viewport_area_h),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(
            vp_container,
            0.0,
            egui::Color32::from_rgb(0x0B, 0x0B, 0x0B),
        );

        // Fit 1280x800 aspect ratio (16:10) inside vp_container
        let aspect = crate::browser::VIEWPORT_W / crate::browser::VIEWPORT_H;
        let pad = 8.0;
        let max_w = (vp_container.width() - pad * 2.0).max(120.0);
        let max_h = (vp_container.height() - pad * 2.0).max(80.0);
        let (disp_w, disp_h) = if max_w / aspect <= max_h {
            (max_w, max_w / aspect)
        } else {
            (max_h * aspect, max_h)
        };
        let img_rect = egui::Rect::from_center_size(
            vp_container.center(),
            egui::vec2(disp_w, disp_h),
        );

        // PERF-04: Load or update screenshot texture asynchronously when version changes
        let tex_key = format!("browser_live_{}", active_tab.id);
        if let Some(ref shot_path) = active_tab.screenshot_path {
            let needs_decode = self.browser_tex_version != active_tab.screenshot_version
                || !self.image_cache.contains_key(&tex_key);
            if needs_decode {
                self.browser_tex_version = active_tab.screenshot_version;
                let key_bg = tex_key.clone();
                let path_bg = shot_path.clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                // Keep existing Ready texture visible while decoding the updated frame
                if !matches!(self.image_cache.get(&tex_key), Some(TextureEntry::Ready(_))) {
                    self.cache_texture_entry(tex_key.clone(), TextureEntry::Loading);
                }
                std::thread::spawn(move || {
                    let result = (|| -> Result<(usize, usize, Vec<u8>), String> {
                        let img = image::open(&path_bg).map_err(|e| e.to_string())?;
                        let resized = if img.width() > 1024 || img.height() > 1024 {
                            img.thumbnail(1024, 1024)
                        } else {
                            img
                        };
                        let rgba = resized.to_rgba8();
                        Ok((rgba.width() as usize, rgba.height() as usize, rgba.into_raw()))
                    })();
                    deliver(&tx, &ctx, Msg::TextureDecoded { key: key_bg, result });
                });
            }
        }

        if let Some(TextureEntry::Ready(tex)) = self.image_cache.get(&tex_key) {
            ui.painter().image(
                tex.id(),
                img_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            ui.painter().rect_filled(
                img_rect,
                6.0,
                egui::Color32::from_rgb(0x14, 0x14, 0x14),
            );
            ui.painter().text(
                img_rect.center(),
                egui::Align2::CENTER_CENTER,
                if active_tab.loading {
                    self.tr(
                        "⏳ Loading page in headless browser...",
                        "⏳ Chargement de la page dans le navigateur...",
                    )
                } else {
                    self.tr("Ready to browse", "Prêt à naviguer")
                },
                egui::FontId::proportional(13.0),
                MUTED,
            );
        }

        ui.painter().rect_stroke(
            img_rect,
            4.0,
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );

        // Interactive click & scroll on the live webpage viewport
        let vp_resp = ui
            .interact(
                img_rect,
                egui::Id::new(("browser-live-viewport", &active_tab.id)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);

        if vp_resp.hovered() {
            if let Some(pos) = vp_resp.hover_pos() {
                let hx = ((pos.x - img_rect.left()) / img_rect.width() * crate::browser::VIEWPORT_W)
                    .clamp(0.0, crate::browser::VIEWPORT_W);
                let hy = ((pos.y - img_rect.top()) / img_rect.height() * crate::browser::VIEWPORT_H)
                    .clamp(0.0, crate::browser::VIEWPORT_H);
                self.hovered_image_path = active_tab.screenshot_path.clone();

                // Draw subtle user hover coordinate guide
                ui.painter().circle_stroke(
                    pos,
                    5.0,
                    egui::Stroke::new(1.0, egui::Color32::from_white_alpha(90)),
                );
                let _ = (hx, hy);
            }
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 1.0 && !active_tab.loading {
                crate::browser::spawn_ui_action(
                    serde_json::json!({
                        "action": "scroll",
                        "delta_x": 0.0,
                        "delta_y": (-scroll_y * 3.0).clamp(-700.0, 700.0)
                    }),
                    self.ctx.clone(),
                );
            }
        }

        if vp_resp.clicked() && !active_tab.loading {
            if let Some(pos) = vp_resp.interact_pointer_pos() {
                let vx = ((pos.x - img_rect.left()) / img_rect.width() * crate::browser::VIEWPORT_W)
                    .clamp(0.0, crate::browser::VIEWPORT_W);
                let vy = ((pos.y - img_rect.top()) / img_rect.height() * crate::browser::VIEWPORT_H)
                    .clamp(0.0, crate::browser::VIEWPORT_H);
                crate::browser::spawn_ui_action(
                    serde_json::json!({
                        "action": "click",
                        "x": vx,
                        "y": vy
                    }),
                    self.ctx.clone(),
                );
            }
        }

        // ── Draw Virtual Mouse Cursor (`Souris virtuelle`) Overlay on Viewport ──
        let vmouse_screen = egui::pos2(
            img_rect.left()
                + (active_tab.mouse_x / crate::browser::VIEWPORT_W).clamp(0.0, 1.0)
                    * img_rect.width(),
            img_rect.top()
                + (active_tab.mouse_y / crate::browser::VIEWPORT_H).clamp(0.0, 1.0)
                    * img_rect.height(),
        );

        // Animated click ripple if clicked within the last 1.2s
        let elapsed_click = crate::browser::now_millis().saturating_sub(active_tab.last_click_ms);
        if elapsed_click < 1100 {
            let t = (elapsed_click as f32 / 1100.0).clamp(0.0, 1.0);
            let ripple_r = 8.0 + t * 26.0;
            let alpha = ((1.0 - t) * 220.0) as u8;
            ui.painter().circle_stroke(
                vmouse_screen,
                ripple_r,
                egui::Stroke::new(2.2, egui::Color32::from_rgba_unmultiplied(228, 178, 86, alpha)),
            );
            self.ctx.request_repaint_after(Duration::from_millis(30));
        }

        // Outer target ring around virtual mouse tip
        ui.painter().circle_stroke(
            vmouse_screen,
            9.0,
            egui::Stroke::new(1.5, GOLD),
        );
        ui.painter().circle_filled(
            vmouse_screen,
            2.5,
            GOLD,
        );

        // Vector pointer arrow for Virtual Mouse
        let tip = vmouse_screen;
        let arrow_pts = vec![
            tip,
            tip + egui::vec2(0.0, 16.0),
            tip + egui::vec2(4.5, 12.5),
            tip + egui::vec2(8.0, 19.0),
            tip + egui::vec2(10.5, 17.5),
            tip + egui::vec2(7.0, 11.2),
            tip + egui::vec2(12.0, 11.2),
        ];
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                tip,
                tip + egui::vec2(0.0, 15.5),
                tip + egui::vec2(11.5, 11.0),
            ],
            GOLD,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(0x10, 0x10, 0x10)),
        ));
        let _ = arrow_pts;

        // Floating pill badge next to Virtual Mouse
        let badge_text = if active_tab.last_action.is_empty() {
            format!("🖱 ({:.0}, {:.0})", active_tab.mouse_x, active_tab.mouse_y)
        } else {
            format!(
                "🖱 ({:.0}, {:.0}) · {}",
                active_tab.mouse_x,
                active_tab.mouse_y,
                ellipsize(&active_tab.last_action, 28)
            )
        };
        let badge_gal = ui.painter().layout_no_wrap(
            badge_text,
            theme::semibold(10.5),
            TEXT,
        );
        let badge_size = badge_gal.size() + egui::vec2(14.0, 8.0);
        let badge_min = egui::pos2(
            (tip.x + 14.0).min(img_rect.right() - badge_size.x - 4.0).max(img_rect.left() + 4.0),
            (tip.y + 14.0).min(img_rect.bottom() - badge_size.y - 4.0).max(img_rect.top() + 4.0),
        );
        let badge_rect = egui::Rect::from_min_size(badge_min, badge_size);
        ui.painter().rect_filled(
            badge_rect,
            6.0,
            egui::Color32::from_rgba_unmultiplied(18, 18, 18, 230),
        );
        ui.painter().rect_stroke(
            badge_rect,
            6.0,
            egui::Stroke::new(1.0, GOLD),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            egui::pos2(badge_rect.left() + 7.0, badge_rect.center().y - badge_gal.size().y * 0.5),
            badge_gal,
            TEXT,
        );

        // ── 3. Bottom Interactive Bar (Type text into focused element, Scroll, Keys) ──
        let (bot_rect, _) =
            ui.allocate_exact_size(egui::vec2(panel_w, bottom_bar_h), egui::Sense::hover());
        ui.painter().rect_filled(
            bot_rect,
            0.0,
            egui::Color32::from_rgb(0x12, 0x12, 0x12),
        );
        ui.painter().hline(
            bot_rect.x_range(),
            bot_rect.top(),
            egui::Stroke::new(1.0, BORDER),
        );

        let mut bot_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bot_rect.shrink2(egui::vec2(10.0, 6.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let type_hint = self.tr(
            "Type into focused web element...",
            "Saisir du texte dans la page...",
        );
        let input_w = (bot_ui.available_width() - 170.0).max(90.0);
        let type_resp = bot_ui.add_sized(
            egui::vec2(input_w, 24.0),
            egui::TextEdit::singleline(&mut self.browser_type_input)
                .font(egui::FontId::proportional(11.5))
                .hint_text(type_hint),
        );
        let send_type = (type_resp.lost_focus() && bot_ui.input(|i| i.key_pressed(egui::Key::Enter)))
            || bot_ui
                .button(self.tr("Type ↵", "Écrire ↵"))
                .on_hover_text(self.tr(
                    "Type text and press Enter in browser",
                    "Écrire ce texte et appuyer sur Entrée dans la page",
                ))
                .clicked();
        if send_type && !self.browser_type_input.is_empty() {
            let txt = std::mem::take(&mut self.browser_type_input);
            crate::browser::spawn_ui_action(
                serde_json::json!({
                    "action": "type",
                    "text": txt,
                    "submit": true
                }),
                self.ctx.clone(),
            );
        }
        if bot_ui
            .button("↑")
            .on_hover_text(self.tr("Scroll up", "Défiler vers le haut"))
            .clicked()
        {
            crate::browser::spawn_ui_action(
                serde_json::json!({"action": "scroll", "delta_y": -420.0}),
                self.ctx.clone(),
            );
        }
        if bot_ui
            .button("↓")
            .on_hover_text(self.tr("Scroll down", "Défiler vers le bas"))
            .clicked()
        {
            crate::browser::spawn_ui_action(
                serde_json::json!({"action": "scroll", "delta_y": 420.0}),
                self.ctx.clone(),
            );
        }
    }
    pub(super) fn draw_git_panel(&mut self, root: &mut egui::Ui) {
        if self.git_open {
            self.git_open = false;
            self.set_right_panel_open(true, true);
            self.right_panel_tab = RightPanelTab::Review;
        }
        let _ = root;
    }
}
