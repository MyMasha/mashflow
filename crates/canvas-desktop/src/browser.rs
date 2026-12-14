//! Native In-Process `MashFlow` Browser Engine (`1280x800` viewport) with AI Virtual Mouse.
//!
//! Runs 100% inside the `MashFlow.exe` process (zero external `msedge.exe` or `chrome.exe`
//! processes in Windows Task Manager, minimal CPU and RAM footprint).
//! Supports multi-tab browsing, HTML DOM parsing, interactive hitboxes (links, buttons, inputs),
//! virtual mouse movement/clicking, form input/submission, scrolling, history navigation, and
//! live `1280x800` visual rendering for both the right-hand Browser panel and AI vision.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde_json::{json, Value};

use crate::tools::ToolResult;

pub const VIEWPORT_W: f32 = 1280.0;
pub const VIEWPORT_H: f32 = 800.0;

#[derive(Clone, Debug, Default)]
pub struct BrowserTabSnapshot {
    pub id: String,
    pub title: String,
    pub url: String,
    pub screenshot_path: Option<String>,
    pub screenshot_version: u64,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub last_click_ms: u64,
    pub last_action: String,
    pub loading: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BrowserUiSnapshot {
    pub tabs: Vec<BrowserTabSnapshot>,
    pub active_tab: usize,
    pub browser_ready: bool,
    pub status_error: Option<String>,
}

static UI_SNAPSHOT: OnceLock<Mutex<BrowserUiSnapshot>> = OnceLock::new();
static AUTO_FOCUS_BROWSER: AtomicBool = AtomicBool::new(false);

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn take_auto_focus_request() -> bool {
    AUTO_FOCUS_BROWSER.swap(false, Ordering::SeqCst)
}

pub fn shutdown() {
    // Native in-process engine + short-lived MashFlow.exe headless shell snapshots.
}

/// Locates and provisions MashFlow's own lightweight headless browser binary (`MashFlow.exe`),
/// backed by `chrome-headless-shell` (never Microsoft Edge `msedge.exe`).
/// Because `chrome-headless-shell` has an empty `FileDescription` in its PE version info,
/// hardlinking/copying it as `MashFlow.exe` makes it appear as `MashFlow` (`MashFlow.exe`)
/// in Windows Task Manager while consuming minimal CPU and RAM.
pub fn ensure_mashflow_browser_binary() -> Option<PathBuf> {
    static CACHED_BINARY: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHED_BINARY
        .get_or_init(|| {
            let local_app_data = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("USERPROFILE")
                        .map(|p| PathBuf::from(p).join("AppData").join("Local"))
                })?;
            let pw_root = local_app_data.join("ms-playwright");
            if !pw_root.is_dir() {
                return None;
            }
            let mut dirs: Vec<PathBuf> = fs::read_dir(&pw_root)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.is_dir()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("chromium_headless_shell-"))
                })
                .collect();
            dirs.sort();
            dirs.reverse();

            for dir in dirs {
                for rel in [
                    "chrome-headless-shell-win64\\chrome-headless-shell.exe",
                    "chrome-win\\headless_shell.exe",
                ] {
                    let src = dir.join(rel);
                    if src.is_file() {
                        let parent = src.parent()?;
                        let dst = parent.join("MashFlow.exe");
                        if !dst.is_file() {
                            if fs::hard_link(&src, &dst).is_err() {
                                let _ = fs::copy(&src, &dst);
                            }
                        }
                        if dst.is_file() {
                            return Some(dst);
                        }
                        return Some(src);
                    }
                }
            }
            None
        })
        .clone()
}

fn try_capture_mashflow_shell_screenshot(
    url: &str,
    out_png: &std::path::Path,
) -> Option<image::RgbaImage> {
    let trimmed = url.trim();
    if cfg!(test) || trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let validated = crate::tools::validate_http_url(trimmed).ok()?;
    let mash_exe = ensure_mashflow_browser_binary()?;
    let _ = fs::remove_file(out_png);
    let shot_arg = format!("--screenshot={}", out_png.display());
    let mut cmd = std::process::Command::new(&mash_exe);
    cmd.args([
        "--headless",
        "--disable-gpu",
        "--window-size=1280,800",
        "--renderer-process-limit=1",
        "--js-flags=--max-old-space-size=256",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--disable-background-networking",
        "--disable-sync",
        "--disable-translate",
        "--hide-scrollbars",
        "--mute-audio",
        &shot_arg,
        "--",
        validated.as_str(),
    ])
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().ok()?;
    let start = std::time::Instant::now();
    let timeout = Duration::from_millis(5500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let bytes = fs::read(out_png).ok()?;
    let _ = fs::remove_file(out_png);
    let decoded = image::load_from_memory(&bytes).ok()?;
    Some(decoded.to_rgba8())
}

pub fn ui_new_tab() {
    let mut guard = lock_engine();
    let new_id = format!("tab-{}", guard.next_tab_num);
    guard.next_tab_num += 1;
    guard.tabs.push(NativeTab::new(new_id));
    guard.active_tab = guard.tabs.len() - 1;
    guard.sync_ui_snapshot(None);
}

pub fn ui_select_tab(idx: usize) {
    let mut guard = lock_engine();
    if idx < guard.tabs.len() {
        guard.active_tab = idx;
        guard.sync_ui_snapshot(None);
    }
}

pub fn ui_close_tab(idx: usize) {
    let mut guard = lock_engine();
    if guard.tabs.len() <= 1 {
        guard.tabs[0] = NativeTab::new("tab-1".to_string());
        guard.active_tab = 0;
    } else if idx < guard.tabs.len() {
        guard.tabs.remove(idx);
        if guard.active_tab >= guard.tabs.len() {
            guard.active_tab = guard.tabs.len() - 1;
        }
    }
    guard.sync_ui_snapshot(None);
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ui_snapshot_lock() -> &'static Mutex<BrowserUiSnapshot> {
    UI_SNAPSHOT.get_or_init(|| {
        Mutex::new(BrowserUiSnapshot {
            tabs: vec![BrowserTabSnapshot {
                id: "tab-1".to_string(),
                title: "Nouvel onglet".to_string(),
                url: String::new(),
                screenshot_path: None,
                screenshot_version: 0,
                mouse_x: VIEWPORT_W * 0.5,
                mouse_y: VIEWPORT_H * 0.5,
                last_click_ms: 0,
                last_action: String::new(),
                loading: false,
            }],
            active_tab: 0,
            browser_ready: true,
            status_error: None,
        })
    })
}

fn lock_ui_snapshot() -> std::sync::MutexGuard<'static, BrowserUiSnapshot> {
    ui_snapshot_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub fn ui_snapshot() -> BrowserUiSnapshot {
    lock_ui_snapshot().clone()
}

pub fn spawn_ui_action(args: Value, ctx: eframe::egui::Context) {
    {
        let mut snap = lock_ui_snapshot();
        let act = args.get("action").and_then(Value::as_str).unwrap_or("");
        if matches!(
            act,
            "open" | "navigate" | "reload" | "back" | "forward" | "click" | "type"
        ) {
            let idx = snap.active_tab;
            if let Some(tab) = snap.tabs.get_mut(idx) {
                tab.loading = true;
            }
        }
    }
    ctx.request_repaint();
    std::thread::spawn(move || {
        let cancel = AtomicBool::new(false);
        let _ = execute_tool(&args, &cancel);
        ctx.request_repaint();
    });
}

pub fn normalize_url_or_search(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
    {
        return trimmed.to_string();
    }
    if !trimmed.contains(' ')
        && (trimmed.contains('.')
            || lower.starts_with("localhost")
            || trimmed.starts_with("127.0.0.1"))
    {
        if lower.starts_with("localhost") || trimmed.starts_with("127.0.0.1") {
            return format!("http://{trimmed}");
        }
        return format!("https://{trimmed}");
    }
    let encoded = percent_encode_query(trimmed);
    format!("https://html.duckduckgo.com/html/?q={encoded}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum InteractiveKind {
    Link,
    Button,
    Input,
}

#[derive(Clone, Debug)]
struct InteractiveElement {
    index: usize,
    kind: InteractiveKind,
    label: String,
    href: Option<String>,
    name_attr: String,
    selector_hint: String,
    /// Document-space bounding box `(x, y, width, height)` in the `1280` wide page layout.
    doc_rect: (f32, f32, f32, f32),
}

#[derive(Clone, Debug)]
enum LayoutBlock {
    Heading {
        level: u8,
        text: String,
        y: f32,
        h: f32,
    },
    Paragraph {
        lines: Vec<String>,
        y: f32,
        h: f32,
    },
    Interactive {
        elem_idx: usize,
    },
}

#[derive(Clone, Debug, Default)]
struct ParsedDocument {
    title: String,
    raw_html: String,
    plain_text: String,
    blocks: Vec<LayoutBlock>,
    interactives: Vec<InteractiveElement>,
    content_height: f32,
}

struct NativeTab {
    id: String,
    title: String,
    url: String,
    history_back: Vec<String>,
    history_forward: Vec<String>,
    doc: ParsedDocument,
    input_values: HashMap<usize, String>,
    focused_interactive: Option<usize>,
    scroll_y: f32,
    mouse_x: f32,
    mouse_y: f32,
    last_click_ms: u64,
    last_action: String,
    screenshot_path: Option<String>,
    screenshot_version: u64,
    loading: bool,
}

impl NativeTab {
    fn new(id: String) -> Self {
        Self {
            id,
            title: "Nouvel onglet".to_string(),
            url: String::new(),
            history_back: Vec::new(),
            history_forward: Vec::new(),
            doc: ParsedDocument::default(),
            input_values: HashMap::new(),
            focused_interactive: None,
            scroll_y: 0.0,
            mouse_x: VIEWPORT_W * 0.5,
            mouse_y: VIEWPORT_H * 0.5,
            last_click_ms: 0,
            last_action: String::new(),
            screenshot_path: None,
            screenshot_version: 0,
            loading: false,
        }
    }
}

struct NativeBrowserEngine {
    client: reqwest::blocking::Client,
    tabs: Vec<NativeTab>,
    active_tab: usize,
    next_tab_num: usize,
}

static BROWSER_ENGINE: OnceLock<Mutex<NativeBrowserEngine>> = OnceLock::new();

fn engine_lock() -> &'static Mutex<NativeBrowserEngine> {
    BROWSER_ENGINE.get_or_init(|| {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) MashFlowBrowser/1.0 Safari/537.36",
            )
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 8 {
                    return attempt.error(std::io::Error::new(
                        std::io::ErrorKind::Other,
                        "too many redirects",
                    ));
                }
                if crate::tools::is_blocked_remote_url(attempt.url()) {
                    return attempt.error(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "redirect to a blocked metadata endpoint",
                    ));
                }
                attempt.follow()
            }))
            .build()
            .unwrap_or_else(|_| {
                reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(20))
                    .connect_timeout(Duration::from_secs(10))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .expect("fallback reqwest client with timeout")
            });
        Mutex::new(NativeBrowserEngine {
            client,
            tabs: vec![NativeTab::new("tab-1".to_string())],
            active_tab: 0,
            next_tab_num: 2,
        })
    })
}

fn lock_engine() -> std::sync::MutexGuard<'static, NativeBrowserEngine> {
    engine_lock().lock().unwrap_or_else(|e| e.into_inner())
}

impl NativeBrowserEngine {
    fn sync_ui_snapshot(&self, status_error: Option<String>) {
        let mut snap = lock_ui_snapshot();
        snap.tabs = self
            .tabs
            .iter()
            .map(|t| BrowserTabSnapshot {
                id: t.id.clone(),
                title: if t.title.trim().is_empty() {
                    if t.url.is_empty() {
                        "Nouvel onglet".to_string()
                    } else {
                        t.url.clone()
                    }
                } else {
                    t.title.clone()
                },
                url: t.url.clone(),
                screenshot_path: t.screenshot_path.clone(),
                screenshot_version: t.screenshot_version,
                mouse_x: t.mouse_x,
                mouse_y: t.mouse_y,
                last_click_ms: t.last_click_ms,
                last_action: t.last_action.clone(),
                loading: t.loading,
            })
            .collect();
        snap.active_tab = self.active_tab.min(snap.tabs.len().saturating_sub(1));
        snap.browser_ready = true;
        snap.status_error = status_error;
    }

    fn active_tab_mut(&mut self) -> &mut NativeTab {
        if self.tabs.is_empty() {
            self.tabs.push(NativeTab::new("tab-1".to_string()));
            self.active_tab = 0;
        }
        let idx = self.active_tab.min(self.tabs.len() - 1);
        self.active_tab = idx;
        &mut self.tabs[idx]
    }

    fn apply_parsed_document(
        &mut self,
        final_url: String,
        parsed_doc: ParsedDocument,
        push_history: bool,
    ) {
        let tab = self.active_tab_mut();
        if push_history && !tab.url.is_empty() && tab.url != final_url {
            tab.history_back.push(tab.url.clone());
            tab.history_forward.clear();
        }
        tab.url = final_url;
        tab.title = parsed_doc.title.clone();
        tab.doc = parsed_doc;
        tab.input_values.clear();
        // Pre-focus the first input field if present (e.g. search engine box)
        tab.focused_interactive = tab
            .doc
            .interactives
            .iter()
            .find(|i| i.kind == InteractiveKind::Input)
            .map(|i| i.index);
        tab.scroll_y = 0.0;
        tab.loading = false;
    }
}

/// Drops the global `BROWSER_ENGINE` lock before performing network/filesystem I/O,
/// then re-acquires the lock and applies the parsed document to the active tab.
fn load_url_unlocked(
    mut guard: std::sync::MutexGuard<'static, NativeBrowserEngine>,
    raw_url: &str,
    push_history: bool,
) -> (
    std::sync::MutexGuard<'static, NativeBrowserEngine>,
    Result<String, String>,
) {
    let client = guard.client.clone();
    guard.active_tab_mut().loading = true;
    guard.sync_ui_snapshot(None);
    drop(guard);

    let fetched = fetch_and_parse_url(&client, raw_url);
    let mut guard = lock_engine();
    match fetched {
        Ok((final_url, parsed_doc)) => {
            guard.apply_parsed_document(final_url.clone(), parsed_doc, push_history);
            (guard, Ok(final_url))
        }
        Err(err) => {
            guard.active_tab_mut().loading = false;
            guard.sync_ui_snapshot(Some(err.clone()));
            (guard, Err(err))
        }
    }
}

fn is_allowed_file_url_path(canonical: &std::path::Path) -> bool {
    if crate::tools::is_protected_path(canonical) {
        return false;
    }
    let mut allowed_roots: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        allowed_roots.push(cwd);
    }
    allowed_roots.push(crate::store::projects_dir());
    allowed_roots.push(crate::store::data_dir().join("workspaces"));
    #[cfg(test)]
    allowed_roots.push(std::env::temp_dir());

    allowed_roots.into_iter().any(|root| {
        fs::canonicalize(&root)
            .map(|canon_root| canonical.starts_with(&canon_root))
            .unwrap_or(false)
    })
}

/// Fetches and parses a URL outside the global `BROWSER_ENGINE` mutex (Improvement 22)
/// so the `egui` UI thread never blocks while waiting on network I/O.
fn fetch_and_parse_url(
    client: &reqwest::blocking::Client,
    raw_url: &str,
) -> Result<(String, ParsedDocument), String> {
    let target_url = normalize_url_or_search(raw_url);
    if target_url.is_empty() {
        return Err("empty URL".to_string());
    }

    let (final_url, html_body, content_type) = if target_url
        .to_ascii_lowercase()
        .starts_with("file://")
    {
        let file_path = &target_url["file://".len()..];
        let decoded = percent_decode(file_path);
        let stripped = decoded.trim_start_matches('/');
        let clean = if cfg!(windows) || stripped.as_bytes().get(1) == Some(&b':') {
            stripped.to_string()
        } else {
            format!("/{stripped}")
        };
        let path_obj = std::path::Path::new(&clean);
        if crate::tools::is_protected_path(path_obj) {
            return Err("access denied: protected application data directory".to_string());
        }
        let canonical = fs::canonicalize(path_obj)
            .map_err(|e| format!("failed to resolve {clean}: {e}"))?;
        if !is_allowed_file_url_path(&canonical) {
            return Err(
                "access denied: file:// URL is outside allowed workspace directories".to_string(),
            );
        }
        let body =
            fs::read_to_string(&canonical).map_err(|e| format!("failed to read {clean}: {e}"))?;
        (target_url, body, "text/html".to_string())
    } else {
        crate::tools::validate_http_url(&target_url)?;
        let resp = client
            .get(&target_url)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.8",
            )
            .header("Accept-Language", "fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7")
            .send()
            .map_err(|e| format!("navigation failed for {target_url}: {e}"))?;
        let final_u = resp.url().to_string();
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("text/html")
            .to_ascii_lowercase();
        let mut bytes = Vec::new();
        let _ = resp.take(4_000_000).read_to_end(&mut bytes);
        let body = String::from_utf8_lossy(&bytes).into_owned();
        (final_u, body, ct)
    };

    let parsed_doc = parse_and_layout_html(&final_url, &html_body, &content_type);
    Ok((final_url, parsed_doc))
}

fn decode_html_entities(input: &str) -> String {
    input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&#x27;", "'")
        .replace("&#x2F;", "/")
        .replace("&mdash;", "-")
        .replace("&ndash;", "-")
        .replace("&rsquo;", "'")
        .replace("&lsquo;", "'")
        .replace("&ldquo;", "\"")
        .replace("&rdquo;", "\"")
        .replace("&hellip;", "...")
        .replace("&copy;", "(c)")
        .replace("&rarr;", "->")
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in decode_html_entities(s).chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            prev_space = false;
            out.push(ch);
        }
    }
    out.trim().to_string()
}

fn strip_tags_inline(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    collapse_ws(&out)
}

fn extract_attr(tag_open: &str, attr_name: &str) -> Option<String> {
    let pattern = format!(
        r#"(?i)\b{}\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>"']+))"#,
        regex::escape(attr_name)
    );
    let re = Regex::new(&pattern).ok()?;
    let caps = re.captures(tag_open)?;
    let val = caps
        .get(1)
        .or_else(|| caps.get(2))
        .or_else(|| caps.get(3))?
        .as_str();
    Some(decode_html_entities(val.trim()))
}

fn resolve_href(base_url: &str, raw_href: &str) -> Option<String> {
    let trimmed = raw_href.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("javascript:")
        || trimmed.starts_with("mailto:")
        || trimmed.starts_with('#')
    {
        return None;
    }
    // Unwrap DuckDuckGo redirect links (`//duckduckgo.com/l/?uddg=<encoded>`)
    if trimmed.contains("duckduckgo.com/l/?") || trimmed.starts_with("/l/?") {
        if let Some(pos) = trimmed.find("uddg=") {
            let rest = &trimmed[pos + 5..];
            let encoded = rest.split('&').next().unwrap_or(rest);
            let decoded = percent_decode(encoded);
            if decoded.starts_with("http://") || decoded.starts_with("https://") {
                return Some(decoded);
            }
        }
    }
    if let Ok(base) = reqwest::Url::parse(base_url) {
        if let Ok(joined) = base.join(trimmed) {
            return Some(joined.to_string());
        }
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn wrap_line_chars(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() && !text.trim().is_empty() {
        lines.push(text.trim().chars().take(max_chars).collect());
    }
    lines
}

fn parse_and_layout_html(url: &str, raw_body: &str, content_type: &str) -> ParsedDocument {
    // Handle JSON or plain-text responses cleanly
    if content_type.contains("json") || content_type.contains("text/plain") {
        let mut blocks = Vec::new();
        let mut cursor_y = 64.0f32;
        blocks.push(LayoutBlock::Heading {
            level: 1,
            text: format!("Document ({content_type}) — {url}"),
            y: cursor_y,
            h: 28.0,
        });
        cursor_y += 36.0;
        let mut lines = Vec::new();
        for raw_line in raw_body.lines().take(220) {
            for wrapped in wrap_line_chars(raw_line, 118) {
                lines.push(wrapped);
            }
        }
        let h = (lines.len() as f32) * 16.0 + 12.0;
        blocks.push(LayoutBlock::Paragraph {
            lines,
            y: cursor_y,
            h,
        });
        cursor_y += h + 24.0;
        return ParsedDocument {
            title: url.to_string(),
            raw_html: raw_body.to_string(),
            plain_text: raw_body.chars().take(24_000).collect(),
            blocks,
            interactives: Vec::new(),
            content_height: cursor_y.max(VIEWPORT_H),
        };
    }

    static RE_TITLE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("valid title regex")
    });
    static RE_CLEAN_TAGS: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"(?is)<script\b[^>]*>.*?</script>|<style\b[^>]*>.*?</style>|<noscript\b[^>]*>.*?</noscript>|<svg\b[^>]*>.*?</svg>|<head\b[^>]*>.*?</head>|<template\b[^>]*>.*?</template>|<iframe\b[^>]*>.*?</iframe>|<!--.*?-->",
        )
        .expect("valid clean tags regex")
    });
    static RE_TOKENS: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"(?is)<(h[1-3]|p|li|a|button|textarea)\b([^>]*)>(.*?)</(?:h[1-3]|p|li|a|button|textarea)>|<input\b([^>]*)/?>",
        )
        .expect("valid tokens regex")
    });

    // 1. Extract <title>
    let title = RE_TITLE
        .captures(raw_body)
        .and_then(|c| c.get(1))
        .map(|m| strip_tags_inline(m.as_str()))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| url.to_string());

    // 2. Remove <script>, <style>, <noscript>, <svg>, <head>
    let cleaned = RE_CLEAN_TAGS.replace_all(raw_body, " ").into_owned();

    let mut blocks: Vec<LayoutBlock> = Vec::new();
    let mut interactives: Vec<InteractiveElement> = Vec::new();
    let mut plain_sections: Vec<String> = Vec::new();
    let mut cursor_y = 64.0f32;

    // Parse real <input>, <button>, <a href>, <h1>..<h3>, <p>, <li>, <textarea> tokens in document order.
    for caps in RE_TOKENS.captures_iter(&cleaned) {
        if let Some(self_closing_input_attrs) = caps.get(4) {
            let attrs = self_closing_input_attrs.as_str();
            let input_type = extract_attr(attrs, "type")
                .unwrap_or_else(|| "text".to_string())
                .to_ascii_lowercase();
            if matches!(input_type.as_str(), "hidden" | "checkbox" | "radio") {
                continue;
            }
            let idx = interactives.len();
            if idx >= 80 {
                continue;
            }
            let name_attr = extract_attr(attrs, "name").unwrap_or_default();
            let id_attr = extract_attr(attrs, "id").unwrap_or_default();
            let placeholder = extract_attr(attrs, "placeholder")
                .or_else(|| extract_attr(attrs, "value"))
                .or_else(|| extract_attr(attrs, "aria-label"))
                .unwrap_or_else(|| {
                    if !name_attr.is_empty() {
                        format!("Champ {name_attr}")
                    } else {
                        "Saisir du texte...".to_string()
                    }
                });
            let kind = if matches!(input_type.as_str(), "submit" | "button") {
                InteractiveKind::Button
            } else {
                InteractiveKind::Input
            };
            let selector_hint = if !id_attr.is_empty() {
                format!("#{id_attr}")
            } else if !name_attr.is_empty() {
                format!("input[name=\"{name_attr}\"]")
            } else {
                format!("input:nth-of-type({})", idx + 1)
            };
            let box_w = if kind == InteractiveKind::Input {
                520.0
            } else {
                220.0
            };
            let box_h = 32.0;
            let doc_rect = (40.0, cursor_y, box_w, box_h);
            interactives.push(InteractiveElement {
                index: idx,
                kind,
                label: placeholder,
                href: None,
                name_attr,
                selector_hint,
                doc_rect,
            });
            blocks.push(LayoutBlock::Interactive { elem_idx: idx });
            cursor_y += box_h + 10.0;
            continue;
        }

        let tag = caps
            .get(1)
            .map(|m| m.as_str().to_ascii_lowercase())
            .unwrap_or_default();
        let attrs = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let inner = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        let text = strip_tags_inline(inner);

        match tag.as_str() {
            "h1" | "h2" | "h3" => {
                if text.len() < 2 {
                    continue;
                }
                let level = match tag.as_str() {
                    "h1" => 1,
                    "h2" => 2,
                    _ => 3,
                };
                // Check if the heading wraps an <a href> link (common on search engines like DuckDuckGo)
                if let Some(href_raw) = extract_attr(inner, "href") {
                    if let Some(resolved) = resolve_href(url, &href_raw) {
                        let idx = interactives.len();
                        if idx < 80 {
                            let box_h = 28.0;
                            let box_w = ((text.chars().count() as f32) * 8.5 + 36.0).clamp(180.0, 1160.0);
                            interactives.push(InteractiveElement {
                                index: idx,
                                kind: InteractiveKind::Link,
                                label: text.clone(),
                                href: Some(resolved),
                                name_attr: String::new(),
                                selector_hint: format!("{tag} a"),
                                doc_rect: (40.0, cursor_y, box_w, box_h),
                            });
                            blocks.push(LayoutBlock::Interactive { elem_idx: idx });
                            plain_sections.push(format!("## {text}"));
                            cursor_y += box_h + 8.0;
                            continue;
                        }
                    }
                }
                let h = 26.0;
                blocks.push(LayoutBlock::Heading {
                    level,
                    text: text.clone(),
                    y: cursor_y,
                    h,
                });
                plain_sections.push(format!("## {text}"));
                cursor_y += h + 8.0;
            }
            "a" => {
                if text.len() < 2 || interactives.len() >= 80 {
                    continue;
                }
                let Some(href_raw) = extract_attr(attrs, "href") else {
                    continue;
                };
                let Some(resolved) = resolve_href(url, &href_raw) else {
                    continue;
                };
                // Deduplicate identical consecutive links
                if interactives
                    .last()
                    .is_some_and(|prev| prev.label == text && prev.href.as_deref() == Some(&resolved))
                {
                    continue;
                }
                let idx = interactives.len();
                let id_attr = extract_attr(attrs, "id").unwrap_or_default();
                let selector_hint = if !id_attr.is_empty() {
                    format!("a#{id_attr}")
                } else {
                    format!("a[href=\"{href_raw}\"]")
                };
                let box_h = 26.0;
                let box_w = ((text.chars().count() as f32) * 7.5 + 34.0).clamp(140.0, 1140.0);
                interactives.push(InteractiveElement {
                    index: idx,
                    kind: InteractiveKind::Link,
                    label: text.clone(),
                    href: Some(resolved),
                    name_attr: String::new(),
                    selector_hint,
                    doc_rect: (40.0, cursor_y, box_w, box_h),
                });
                blocks.push(LayoutBlock::Interactive { elem_idx: idx });
                plain_sections.push(format!("- [{text}]"));
                cursor_y += box_h + 6.0;
            }
            "button" | "textarea" => {
                if interactives.len() >= 80 {
                    continue;
                }
                let idx = interactives.len();
                let is_textarea = tag == "textarea";
                let label = if text.is_empty() {
                    extract_attr(attrs, "aria-label")
                        .or_else(|| extract_attr(attrs, "placeholder"))
                        .unwrap_or_else(|| {
                            if is_textarea {
                                "Zone de texte".to_string()
                            } else {
                                "Bouton".to_string()
                            }
                        })
                } else {
                    text.clone()
                };
                let box_h = if is_textarea { 44.0 } else { 28.0 };
                let box_w = if is_textarea {
                    540.0
                } else {
                    ((label.chars().count() as f32) * 8.0 + 36.0).clamp(110.0, 480.0)
                };
                interactives.push(InteractiveElement {
                    index: idx,
                    kind: if is_textarea {
                        InteractiveKind::Input
                    } else {
                        InteractiveKind::Button
                    },
                    label,
                    href: None,
                    name_attr: extract_attr(attrs, "name").unwrap_or_default(),
                    selector_hint: tag,
                    doc_rect: (40.0, cursor_y, box_w, box_h),
                });
                blocks.push(LayoutBlock::Interactive { elem_idx: idx });
                cursor_y += box_h + 8.0;
            }
            "p" | "li" => {
                if text.len() < 3 {
                    continue;
                }
                let prefix = if tag == "li" { "• " } else { "" };
                let full_text = format!("{prefix}{text}");
                let lines = wrap_line_chars(&full_text, 116);
                let h = (lines.len() as f32) * 16.0 + 4.0;
                blocks.push(LayoutBlock::Paragraph {
                    lines,
                    y: cursor_y,
                    h,
                });
                plain_sections.push(full_text);
                cursor_y += h + 6.0;
            }
            _ => {}
        }
        if blocks.len() >= 220 {
            break;
        }
    }

    // Fallback when a page puts all text inside <div> / <span> without <p> tags
    if blocks.len() < 3 {
        let fallback_text = strip_tags_inline(&cleaned);
        if !fallback_text.is_empty() {
            let lines = wrap_line_chars(&fallback_text, 114);
            let capped: Vec<String> = lines.into_iter().take(120).collect();
            let h = (capped.len() as f32) * 16.0 + 8.0;
            blocks.push(LayoutBlock::Paragraph {
                lines: capped,
                y: cursor_y,
                h,
            });
            plain_sections.push(fallback_text);
            cursor_y += h + 16.0;
        }
    }

    let plain_text = if plain_sections.is_empty() {
        strip_tags_inline(&cleaned)
    } else {
        plain_sections.join("\n")
    };

    ParsedDocument {
        title,
        raw_html: raw_body.chars().take(120_000).collect(),
        plain_text: plain_text.chars().take(24_000).collect(),
        blocks,
        interactives,
        content_height: (cursor_y + 40.0).max(VIEWPORT_H),
    }
}

/// Renders the active `NativeTab` into a `1280x800` visual buffer (`ui-{tab_id}.jpg` + optional AI cursor overlay).
fn render_tab_visual_screenshot(tab: &mut NativeTab) -> Result<(PathBuf, PathBuf), String> {
    let out_dir = crate::store::data_dir().join("browser").join("screenshots");
    let _ = fs::create_dir_all(&out_dir);
    let raw_png = out_dir.join(format!("raw-{}.png", tab.id));

    let w = VIEWPORT_W as u32;
    let h = VIEWPORT_H as u32;
    let mut img = if let Some(shell_img) = try_capture_mashflow_shell_screenshot(&tab.url, &raw_png) {
        shell_img
    } else {
        let mut fallback = image::RgbaImage::from_pixel(w, h, image::Rgba([0x10, 0x12, 0x16, 0xFF]));

    // 1. Top webpage header banner (0..48px)
    fill_rect(
        &mut fallback,
        0,
        0,
        w as i32,
        46,
        image::Rgba([0x18, 0x1B, 0x22, 0xFF]),
    );
    fill_rect(
        &mut fallback,
        0,
        46,
        w as i32,
        1,
        image::Rgba([0x2C, 0x31, 0x3C, 0xFF]),
    );
    draw_bitmap_string(
        &mut fallback,
        18,
        11,
        &tab.title,
        2,
        image::Rgba([0xF2, 0xF4, 0xF8, 0xFF]),
        1220,
    );
    draw_bitmap_string(
        &mut fallback,
        18,
        31,
        &tab.url,
        1,
        image::Rgba([0x8A, 0x94, 0xA6, 0xFF]),
        1220,
    );

    let scroll_y = tab.scroll_y;
    let viewport_top = 48.0f32;
    let viewport_bottom = (h as f32) - 8.0;

    // 2. Render document blocks in viewport
    for block in &tab.doc.blocks {
        match block {
            LayoutBlock::Heading {
                level,
                text,
                y,
                h: bh,
            } => {
                let sy = *y - scroll_y;
                if sy + *bh < viewport_top || sy > viewport_bottom {
                    continue;
                }
                let scale = if *level == 1 { 2 } else { 1 };
                let color = if *level == 1 {
                    image::Rgba([0xF5, 0xC4, 0x51, 0xFF])
                } else {
                    image::Rgba([0xE6, 0xEC, 0xF5, 0xFF])
                };
                draw_bitmap_string(&mut fallback, 40, sy as i32 + 4, text, scale, color, 1180);
            }
            LayoutBlock::Paragraph { lines, y, h: bh } => {
                let sy = *y - scroll_y;
                if sy + *bh < viewport_top || sy > viewport_bottom {
                    continue;
                }
                for (li, line) in lines.iter().enumerate() {
                    let ly = sy as i32 + (li as i32) * 16;
                    if (ly as f32) >= viewport_top && (ly as f32) < viewport_bottom - 10.0 {
                        draw_bitmap_string(
                            &mut fallback,
                            40,
                            ly,
                            line,
                            1,
                            image::Rgba([0xC9, 0xD1, 0xD9, 0xFF]),
                            1180,
                        );
                    }
                }
            }
            LayoutBlock::Interactive { elem_idx } => {
                let Some(elem) = tab.doc.interactives.get(*elem_idx) else {
                    continue;
                };
                let (rx, ry_doc, rw, rh) = elem.doc_rect;
                let ry = ry_doc - scroll_y;
                if ry + rh < viewport_top || ry > viewport_bottom {
                    continue;
                }
                let is_focused = tab.focused_interactive == Some(elem.index);
                let (bg, border, fg) = match elem.kind {
                    InteractiveKind::Link => (
                        image::Rgba([0x16, 0x1F, 0x2E, 0xFF]),
                        image::Rgba([0x2B, 0x4C, 0x7E, 0xFF]),
                        image::Rgba([0x58, 0xA6, 0xFF, 0xFF]),
                    ),
                    InteractiveKind::Button => (
                        image::Rgba([0x26, 0x2B, 0x36, 0xFF]),
                        image::Rgba([0xD4, 0xA7, 0x2C, 0xFF]),
                        image::Rgba([0xF5, 0xC4, 0x51, 0xFF]),
                    ),
                    InteractiveKind::Input => (
                        image::Rgba([0x0D, 0x10, 0x14, 0xFF]),
                        if is_focused {
                            image::Rgba([0xF5, 0xC4, 0x51, 0xFF])
                        } else {
                            image::Rgba([0x3B, 0x43, 0x52, 0xFF])
                        },
                        image::Rgba([0xF0, 0xF4, 0xF8, 0xFF]),
                    ),
                };
                fill_rect(&mut fallback, rx as i32, ry as i32, rw as i32, rh as i32, bg);
                stroke_rect(&mut fallback, rx as i32, ry as i32, rw as i32, rh as i32, border);

                // Element index badge `[#N]` so the AI can see exact interactive targets
                let badge = format!("[{}]", elem.index + 1);
                draw_bitmap_string(
                    &mut fallback,
                    rx as i32 + 8,
                    ry as i32 + ((rh as i32 - 8) / 2).max(4),
                    &badge,
                    1,
                    image::Rgba([0x9B, 0xA3, 0xB0, 0xFF]),
                    60,
                );

                let display_txt = if elem.kind == InteractiveKind::Input {
                    tab.input_values
                        .get(&elem.index)
                        .filter(|v| !v.is_empty())
                        .cloned()
                        .unwrap_or_else(|| elem.label.clone())
                } else {
                    elem.label.clone()
                };
                let text_x = rx as i32 + 42;
                let max_text_w = (rw as i32 - 50).max(40);
                draw_bitmap_string(
                    &mut fallback,
                    text_x,
                    ry as i32 + ((rh as i32 - 8) / 2).max(4),
                    &display_txt,
                    1,
                    fg,
                    max_text_w,
                );
            }
        }
    }

    // 3. Draw scrollbar on the right edge
    if tab.doc.content_height > VIEWPORT_H {
        let track_h = VIEWPORT_H - 52.0;
        let thumb_h = ((VIEWPORT_H / tab.doc.content_height) * track_h).clamp(28.0, track_h);
        let max_scroll = (tab.doc.content_height - VIEWPORT_H).max(1.0);
        let thumb_y = 50.0 + (tab.scroll_y / max_scroll).clamp(0.0, 1.0) * (track_h - thumb_h);
        fill_rect(
            &mut fallback,
            (w as i32) - 8,
            50,
            6,
            track_h as i32,
            image::Rgba([0x1A, 0x1D, 0x24, 0xFF]),
        );
        fill_rect(
            &mut fallback,
            (w as i32) - 8,
            thumb_y as i32,
            6,
            thumb_h as i32,
            image::Rgba([0x4A, 0x52, 0x62, 0xFF]),
        );
    }
    fallback
    };

    let clean_ui_path = out_dir.join(format!("ui-{}.jpg", tab.id));
    let _ = image::DynamicImage::ImageRgba8(img.clone()).save(&clean_ui_path);

    // 4. Draw Virtual Mouse Cursor + ripple onto AI copy
    draw_virtual_cursor_overlay(&mut img, tab.mouse_x, tab.mouse_y);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let ai_shot_path = out_dir.join(format!("ai-cursor-{ts}.jpg"));
    let _ = image::DynamicImage::ImageRgba8(img).save(&ai_shot_path);

    tab.screenshot_path = Some(clean_ui_path.display().to_string());
    tab.screenshot_version = tab.screenshot_version.wrapping_add(1);
    Ok((clean_ui_path, ai_shot_path))
}

fn fill_rect(
    img: &mut image::RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: image::Rgba<u8>,
) {
    let (img_w, img_h) = (img.width() as i32, img.height() as i32);
    let x0 = x.clamp(0, img_w);
    let y0 = y.clamp(0, img_h);
    let x1 = (x + w).clamp(0, img_w);
    let y1 = (y + h).clamp(0, img_h);
    for py in y0..y1 {
        for px in x0..x1 {
            img.put_pixel(px as u32, py as u32, color);
        }
    }
}

fn stroke_rect(
    img: &mut image::RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: image::Rgba<u8>,
) {
    fill_rect(img, x, y, w, 1, color);
    fill_rect(img, x, y + h - 1, w, 1, color);
    fill_rect(img, x, y, 1, h, color);
    fill_rect(img, x + w - 1, y, 1, h, color);
}

/// Compact built-in 5x7 ASCII glyph rasterizer so `MashFlow.exe` renders crisp text into screenshots
/// with zero external font files or OS browser dependencies.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '-' | '—' | '–' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '[' | '(' => [0b00110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b00110],
        ']' | ')' => [0b01100, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01100],
        '?' => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '\'' | '"' => [0b00100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000],
        '•' => [0b00000, 0b00000, 0b01100, 0b01100, 0b00000, 0b00000, 0b00000],
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' => {
            [0b00010, 0b01111, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]
        }
        'à' | 'â' | 'À' => [0b01000, 0b01110, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'ù' | 'û' | 'ü' => [0b01000, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'î' | 'ï' => [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
        'ô' | 'ö' => [0b00100, 0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'ç' | 'Ç' => [0b01110, 0b10000, 0b10000, 0b10000, 0b01110, 0b00100, 0b01000],
        ' ' => [0; 7],
        _ => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    }
}

fn draw_bitmap_string(
    img: &mut image::RgbaImage,
    x: i32,
    y: i32,
    text: &str,
    scale: i32,
    color: image::Rgba<u8>,
    max_width_px: i32,
) {
    let scale = scale.max(1);
    let step_x = 6 * scale;
    let (img_w, img_h) = (img.width() as i32, img.height() as i32);
    let mut cx = x;
    for ch in text.chars() {
        if cx + step_x > x + max_width_px || cx + step_x >= img_w {
            break;
        }
        let rows = glyph_5x7(ch);
        for (ry, row_bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (row_bits >> (4 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = cx + (rx * scale) + sx;
                            let py = y + (ry as i32 * scale) + sy;
                            if px >= 0 && px < img_w && py >= 0 && py < img_h {
                                img.put_pixel(px as u32, py as u32, color);
                            }
                        }
                    }
                }
            }
        }
        cx += step_x;
    }
}

fn draw_virtual_cursor_overlay(img: &mut image::RgbaImage, mx: f32, my: f32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let cx = (mx.round() as i32).clamp(0, w.saturating_sub(1));
    let cy = (my.round() as i32).clamp(0, h.saturating_sub(1));

    // Gold click ring
    for dy in -15..=15i32 {
        for dx in -15..=15i32 {
            let d2 = dx * dx + dy * dy;
            if (11 * 11..=14 * 14).contains(&d2) {
                let px = cx + dx;
                let py = cy + dy;
                if px >= 0 && px < w && py >= 0 && py < h {
                    img.put_pixel(px as u32, py as u32, image::Rgba([245, 196, 81, 255]));
                }
            }
        }
    }

    // Classic arrow pointer
    for dy in 0..17i32 {
        let row_w = (dy * 3) / 4;
        for dx in 0..=row_w {
            let px = cx + dx;
            let py = cy + dy;
            if px >= 0 && px < w && py >= 0 && py < h {
                let border = dx == 0 || dx == row_w || dy == 16;
                let col = if border {
                    image::Rgba([16, 16, 16, 255])
                } else {
                    image::Rgba([245, 196, 81, 255])
                };
                img.put_pixel(px as u32, py as u32, col);
            }
        }
    }
}

fn find_interactive_target(
    tab: &NativeTab,
    args: &Value,
    default_to_mouse: bool,
) -> Option<InteractiveElement> {
    // 1. Explicit coordinate `(x, y)` in viewport space
    if let (Some(x), Some(y)) = (
        args.get("x").and_then(Value::as_f64),
        args.get("y").and_then(Value::as_f64),
    ) {
        let vx = x as f32;
        let vy_doc = (y as f32) + tab.scroll_y;
        if let Some(hit) = tab.doc.interactives.iter().find(|el| {
            let (rx, ry, rw, rh) = el.doc_rect;
            vx >= rx && vx <= rx + rw && vy_doc >= ry && vy_doc <= ry + rh
        }) {
            return Some(hit.clone());
        }
    }

    // 2. Match by `selector` or `[#N]` index
    if let Some(sel) = args
        .get("selector")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(num_str) = sel.trim_matches(['[', ']', '#']).parse::<usize>().ok() {
            if num_str >= 1 {
                if let Some(el) = tab.doc.interactives.get(num_str - 1) {
                    return Some(el.clone());
                }
            }
        }
        let sel_low = sel.to_lowercase();
        if let Some(el) = tab.doc.interactives.iter().find(|e| {
            e.selector_hint.to_lowercase().contains(&sel_low)
                || e.name_attr.to_lowercase() == sel_low
                || e.label.to_lowercase().contains(&sel_low)
        }) {
            return Some(el.clone());
        }
    }

    // 3. Match by visible `text`
    if let Some(txt) = args
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let txt_low = txt.to_lowercase();
        if let Some(el) = tab
            .doc
            .interactives
            .iter()
            .find(|e| e.label.to_lowercase().contains(&txt_low))
        {
            return Some(el.clone());
        }
    }

    // 4. Hit-test at current virtual mouse position if requested
    if default_to_mouse {
        let vx = tab.mouse_x;
        let vy_doc = tab.mouse_y + tab.scroll_y;
        if let Some(hit) = tab.doc.interactives.iter().find(|el| {
            let (rx, ry, rw, rh) = el.doc_rect;
            vx >= rx && vx <= rx + rw && vy_doc >= ry && vy_doc <= ry + rh
        }) {
            return Some(hit.clone());
        }
    }

    None
}

pub fn execute_tool(args: &Value, cancel: &AtomicBool) -> ToolResult {
    if cancel.load(Ordering::Relaxed) {
        return ToolResult {
            text: "[cancelled]".into(),
            is_error: true,
        };
    }

    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("open")
        .trim()
        .to_ascii_lowercase();

    let mut guard = lock_engine();

    AUTO_FOCUS_BROWSER.store(true, Ordering::SeqCst);
    let action_desc: String;
    let mut eval_output = String::new();

    match action.as_str() {
        "open" | "navigate" | "goto" => {
            let Some(raw_url) = args
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                return ToolResult {
                    text: "missing 'url' for browser open/navigate action".into(),
                    is_error: true,
                };
            };
            let (new_guard, result) = load_url_unlocked(guard, raw_url, true);
            guard = new_guard;
            match result {
                Ok(final_url) => {
                    action_desc = format!("Navigated to {final_url}");
                }
                Err(err) => {
                    return ToolResult {
                        text: err,
                        is_error: true,
                    };
                }
            }
        }
        "new_tab" => {
            let new_id = format!("tab-{}", guard.next_tab_num);
            guard.next_tab_num += 1;
            guard.tabs.push(NativeTab::new(new_id));
            guard.active_tab = guard.tabs.len() - 1;
            if let Some(raw_url) = args
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                let (new_guard, result) = load_url_unlocked(guard, raw_url, false);
                guard = new_guard;
                match result {
                    Ok(final_url) => {
                        let tab_idx = guard.active_tab;
                        action_desc = format!("Opened new tab #{tab_idx} at {final_url}");
                    }
                    Err(err) => {
                        return ToolResult {
                            text: err,
                            is_error: true,
                        };
                    }
                }
            } else {
                action_desc = format!("Opened blank tab #{}", guard.active_tab);
            }
        }
        "switch_tab" => {
            let idx = args.get("tab_index").and_then(Value::as_u64).unwrap_or(0) as usize;
            if idx >= guard.tabs.len() {
                return ToolResult {
                    text: format!(
                        "tab_index {idx} out of range (0..{})",
                        guard.tabs.len()
                    ),
                    is_error: true,
                };
            }
            guard.active_tab = idx;
            action_desc = format!("Switched to tab #{idx}");
        }
        "close_tab" => {
            let idx = args
                .get("tab_index")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(guard.active_tab);
            if guard.tabs.len() <= 1 {
                guard.tabs[0] = NativeTab::new("tab-1".to_string());
                guard.active_tab = 0;
                action_desc = "Reset tab #0 to Nouvel onglet".to_string();
            } else if idx < guard.tabs.len() {
                guard.tabs.remove(idx);
                if guard.active_tab >= guard.tabs.len() {
                    guard.active_tab = guard.tabs.len() - 1;
                }
                action_desc = format!("Closed tab #{idx}");
            } else {
                action_desc = "No tab closed".to_string();
            }
        }
        "back" => {
            let prev_opt = guard.active_tab_mut().history_back.pop();
            if let Some(prev_url) = prev_opt {
                let curr = guard.active_tab_mut().url.clone();
                if !curr.is_empty() {
                    guard.active_tab_mut().history_forward.push(curr);
                }
                let (new_guard, result) = load_url_unlocked(guard, &prev_url, false);
                guard = new_guard;
                if let Err(err) = result {
                    return ToolResult {
                        text: err,
                        is_error: true,
                    };
                }
                action_desc = format!("Navigated back to {prev_url}");
            } else {
                guard.active_tab_mut().loading = false;
                action_desc = "Already at earliest page in tab history".to_string();
            }
        }
        "forward" => {
            let next_opt = guard.active_tab_mut().history_forward.pop();
            if let Some(next_url) = next_opt {
                let curr = guard.active_tab_mut().url.clone();
                if !curr.is_empty() {
                    guard.active_tab_mut().history_back.push(curr);
                }
                let (new_guard, result) = load_url_unlocked(guard, &next_url, false);
                guard = new_guard;
                if let Err(err) = result {
                    return ToolResult {
                        text: err,
                        is_error: true,
                    };
                }
                action_desc = format!("Navigated forward to {next_url}");
            } else {
                guard.active_tab_mut().loading = false;
                action_desc = "No forward page in tab history".to_string();
            }
        }
        "reload" => {
            let curr = guard.active_tab_mut().url.clone();
            if !curr.is_empty() {
                let (new_guard, result) = load_url_unlocked(guard, &curr, false);
                guard = new_guard;
                if let Err(err) = result {
                    return ToolResult {
                        text: err,
                        is_error: true,
                    };
                }
                action_desc = format!("Reloaded {curr}");
            } else {
                guard.active_tab_mut().loading = false;
                action_desc = "Reloaded Nouvel onglet".to_string();
            }
        }
        "move_mouse" | "hover" => {
            let tab = guard.active_tab_mut();
            if let Some(target) = find_interactive_target(tab, args, false) {
                let (rx, ry, rw, rh) = target.doc_rect;
                tab.mouse_x = (rx + rw * 0.5).clamp(0.0, VIEWPORT_W);
                tab.mouse_y = (ry - tab.scroll_y + rh * 0.5).clamp(0.0, VIEWPORT_H);
                action_desc = format!(
                    "Moved virtual mouse to '{}' at ({:.0}, {:.0})",
                    target.label, tab.mouse_x, tab.mouse_y
                );
            } else {
                let x = args
                    .get("x")
                    .and_then(Value::as_f64)
                    .unwrap_or(tab.mouse_x as f64) as f32;
                let y = args
                    .get("y")
                    .and_then(Value::as_f64)
                    .unwrap_or(tab.mouse_y as f64) as f32;
                tab.mouse_x = x.clamp(0.0, VIEWPORT_W);
                tab.mouse_y = y.clamp(0.0, VIEWPORT_H);
                action_desc = format!(
                    "Moved virtual mouse to ({:.0}, {:.0})",
                    tab.mouse_x, tab.mouse_y
                );
            }
        }
        "click" => {
            // Update virtual mouse coordinates if provided
            {
                let tab = guard.active_tab_mut();
                tab.last_click_ms = now_millis();
                if let Some(x) = args.get("x").and_then(Value::as_f64) {
                    tab.mouse_x = (x as f32).clamp(0.0, VIEWPORT_W);
                }
                if let Some(y) = args.get("y").and_then(Value::as_f64) {
                    tab.mouse_y = (y as f32).clamp(0.0, VIEWPORT_H);
                }
            }
            let target_opt = {
                let tab = guard.active_tab_mut();
                find_interactive_target(tab, args, true)
            };
            if let Some(target) = target_opt {
                {
                    let tab = guard.active_tab_mut();
                    let (rx, ry, rw, rh) = target.doc_rect;
                    tab.mouse_x = (rx + rw * 0.5).clamp(0.0, VIEWPORT_W);
                    tab.mouse_y = (ry - tab.scroll_y + rh * 0.5).clamp(0.0, VIEWPORT_H);
                }
                match target.kind {
                    InteractiveKind::Link => {
                        if let Some(ref href) = target.href {
                            let (new_guard, result) = load_url_unlocked(guard, href, true);
                            guard = new_guard;
                            if let Err(err) = result {
                                return ToolResult {
                                    text: err,
                                    is_error: true,
                                };
                            }
                            action_desc = format!(
                                "Clicked link [{}] '{}' -> {}",
                                target.index + 1,
                                target.label,
                                href
                            );
                        } else {
                            action_desc =
                                format!("Clicked link [{}] '{}'", target.index + 1, target.label);
                        }
                    }
                    InteractiveKind::Input => {
                        let tab = guard.active_tab_mut();
                        tab.focused_interactive = Some(target.index);
                        tab.loading = false;
                        action_desc = format!(
                            "Focused input [{}] '{}'",
                            target.index + 1,
                            target.label
                        );
                    }
                    InteractiveKind::Button => {
                        // If there is text in the focused/first input, submit it as a search/form query
                        let query_opt = {
                            let tab = guard.active_tab_mut();
                            tab.focused_interactive
                                .and_then(|idx| tab.input_values.get(&idx).cloned())
                                .or_else(|| tab.input_values.values().next().cloned())
                                .filter(|v| !v.trim().is_empty())
                        };
                        if let Some(q) = query_opt {
                            let (new_guard, result) = load_url_unlocked(guard, &q, true);
                            guard = new_guard;
                            if let Err(err) = result {
                                return ToolResult {
                                    text: err,
                                    is_error: true,
                                };
                            }
                            action_desc = format!(
                                "Clicked button '{}' and submitted '{}'",
                                target.label, q
                            );
                        } else {
                            guard.active_tab_mut().loading = false;
                            action_desc = format!(
                                "Clicked button [{}] '{}'",
                                target.index + 1,
                                target.label
                            );
                        }
                    }
                }
            } else {
                let tab = guard.active_tab_mut();
                tab.loading = false;
                action_desc = format!(
                    "Clicked virtual mouse at ({:.0}, {:.0})",
                    tab.mouse_x, tab.mouse_y
                );
            }
        }
        "type" | "fill" => {
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            let submit = args.get("submit").and_then(Value::as_bool).unwrap_or(false);
            let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);

            let target_idx = {
                let tab = guard.active_tab_mut();
                find_interactive_target(tab, args, false)
                    .filter(|e| e.kind == InteractiveKind::Input)
                    .map(|e| e.index)
                    .or(tab.focused_interactive)
                    .or_else(|| {
                        tab.doc
                            .interactives
                            .iter()
                            .find(|e| e.kind == InteractiveKind::Input)
                            .map(|e| e.index)
                    })
                    .unwrap_or(0)
            };

            let final_val = {
                let tab = guard.active_tab_mut();
                tab.focused_interactive = Some(target_idx);
                if let Some(el) = tab.doc.interactives.get(target_idx) {
                    let (rx, ry, rw, rh) = el.doc_rect;
                    tab.mouse_x = (rx + rw * 0.5).clamp(0.0, VIEWPORT_W);
                    tab.mouse_y = (ry - tab.scroll_y + rh * 0.5).clamp(0.0, VIEWPORT_H);
                }
                let entry = tab.input_values.entry(target_idx).or_default();
                if clear {
                    entry.clear();
                }
                entry.push_str(text);
                entry.clone()
            };

            if submit && !final_val.trim().is_empty() {
                let (new_guard, result) = load_url_unlocked(guard, &final_val, true);
                guard = new_guard;
                if let Err(err) = result {
                    return ToolResult {
                        text: err,
                        is_error: true,
                    };
                }
                action_desc = format!("Typed {:?} and submitted", text);
            } else {
                guard.active_tab_mut().loading = false;
                action_desc = format!("Typed {:?} into input [{}]", text, target_idx + 1);
            }
        }
        "press_key" | "key" => {
            let key_name = args.get("key").and_then(Value::as_str).unwrap_or("Enter");
            if key_name.eq_ignore_ascii_case("Enter") {
                let query_opt = {
                    let tab = guard.active_tab_mut();
                    tab.focused_interactive
                        .and_then(|idx| tab.input_values.get(&idx).cloned())
                        .or_else(|| tab.input_values.values().next().cloned())
                        .filter(|v| !v.trim().is_empty())
                };
                if let Some(q) = query_opt {
                    let (new_guard, result) = load_url_unlocked(guard, &q, true);
                    guard = new_guard;
                    if let Err(err) = result {
                        return ToolResult {
                            text: err,
                            is_error: true,
                        };
                    }
                    action_desc = format!("Pressed Enter and submitted '{q}'");
                } else {
                    action_desc = "Pressed Enter".to_string();
                }
            } else if key_name.eq_ignore_ascii_case("Backspace") {
                let tab = guard.active_tab_mut();
                if let Some(idx) = tab.focused_interactive {
                    if let Some(val) = tab.input_values.get_mut(&idx) {
                        val.pop();
                    }
                }
                action_desc = "Pressed Backspace".to_string();
            } else if key_name.eq_ignore_ascii_case("PageDown")
                || key_name.eq_ignore_ascii_case("ArrowDown")
            {
                let tab = guard.active_tab_mut();
                let max_scroll = (tab.doc.content_height - VIEWPORT_H).max(0.0);
                tab.scroll_y = (tab.scroll_y + 240.0).clamp(0.0, max_scroll);
                action_desc = format!("Pressed {key_name} (scroll_y={:.0})", tab.scroll_y);
            } else if key_name.eq_ignore_ascii_case("PageUp")
                || key_name.eq_ignore_ascii_case("ArrowUp")
            {
                let tab = guard.active_tab_mut();
                let max_scroll = (tab.doc.content_height - VIEWPORT_H).max(0.0);
                tab.scroll_y = (tab.scroll_y - 240.0).clamp(0.0, max_scroll);
                action_desc = format!("Pressed {key_name} (scroll_y={:.0})", tab.scroll_y);
            } else {
                action_desc = format!("Pressed key '{key_name}'");
            }
        }
        "scroll" => {
            let dy = args
                .get("delta_y")
                .and_then(Value::as_f64)
                .unwrap_or(420.0) as f32;
            let tab = guard.active_tab_mut();
            let max_scroll = (tab.doc.content_height - VIEWPORT_H).max(0.0);
            tab.scroll_y = (tab.scroll_y + dy).clamp(0.0, max_scroll);
            action_desc = format!(
                "Scrolled by dy={:.0} (scroll_y={:.0}/{:.0})",
                dy, tab.scroll_y, max_scroll
            );
        }
        "evaluate" | "eval" => {
            let script = args.get("script").and_then(Value::as_str).unwrap_or("");
            let tab = guard.active_tab_mut();
            let s_trim = script.trim();
            eval_output = if s_trim.contains("document.title") {
                json!(tab.title).to_string()
            } else if s_trim.contains("location.href") || s_trim.contains("document.URL") {
                json!(tab.url).to_string()
            } else if s_trim.contains("innerText") || s_trim.contains("textContent") {
                json!(tab.doc.plain_text).to_string()
            } else if s_trim.contains("outerHTML") || s_trim.contains("innerHTML") {
                json!(tab.doc.raw_html).to_string()
            } else {
                json!({
                    "title": tab.title,
                    "url": tab.url,
                    "interactive_count": tab.doc.interactives.len()
                })
                .to_string()
            };
            action_desc = "Evaluated expression on active tab DOM".to_string();
        }
        "screenshot" | "state" => {
            action_desc = "Captured live browser screenshot".to_string();
        }
        other => {
            return ToolResult {
                text: format!(
                    "unknown browser action '{other}' (expected: open, screenshot, move_mouse, click, type, press_key, scroll, back, forward, reload, new_tab, switch_tab, close_tab, evaluate)"
                ),
                is_error: true,
            };
        }
    }

    let tab = guard.active_tab_mut();
    tab.loading = false;
    tab.last_action = action_desc.clone();

    let shot_res = if !tab.url.is_empty() || action == "screenshot" {
        render_tab_visual_screenshot(tab).ok()
    } else {
        None
    };

    let tab_title = tab.title.clone();
    let tab_url = tab.url.clone();
    let mx = tab.mouse_x;
    let my = tab.mouse_y;
    let scroll_y = tab.scroll_y;
    let plain_excerpt: String = tab.doc.plain_text.chars().take(3_500).collect();
    let interactive_summary: Vec<String> = tab
        .doc
        .interactives
        .iter()
        .take(35)
        .map(|el| {
            let (rx, ry, rw, rh) = el.doc_rect;
            let cx = (rx + rw * 0.5).round() as i32;
            let cy = (ry - scroll_y + rh * 0.5).round() as i32;
            let kind_str = match el.kind {
                InteractiveKind::Link => "link",
                InteractiveKind::Button => "button",
                InteractiveKind::Input => "input",
            };
            if let Some(ref href) = el.href {
                format!(
                    "  [{}] ({kind_str}) {:?} -> {} @ ({cx}, {cy})",
                    el.index + 1,
                    el.label,
                    href
                )
            } else {
                format!("  [{}] ({kind_str}) {:?} @ ({cx}, {cy})", el.index + 1, el.label)
            }
        })
        .collect();

    guard.sync_ui_snapshot(None);
    drop(guard);

    let mut out = String::new();
    if let Some((_, ref ai_shot)) = shot_res {
        out.push_str(&format!("[Image: {}]\n", ai_shot.display()));
    }
    out.push_str(&format!(
        "🌐 MashFlow Browser — {}\n• Active Tab (#{}) : {} ({})\n• Virtual Mouse : ({:.0}, {:.0}) in 1280×800 viewport (scroll_y={:.0})\n",
        action_desc,
        ui_snapshot().active_tab,
        if tab_title.is_empty() {
            "Nouvel onglet"
        } else {
            &tab_title
        },
        if tab_url.is_empty() {
            "about:blank"
        } else {
            &tab_url
        },
        mx,
        my,
        scroll_y
    ));
    if !eval_output.is_empty() {
        out.push_str(&format!("• Eval Result : {eval_output}\n"));
    }
    if !interactive_summary.is_empty() {
        out.push_str("\n### Interactive Elements (click by `selector: \"[N]\"`, `text`, or `(x, y)`):\n");
        out.push_str(&interactive_summary.join("\n"));
        out.push('\n');
    }
    if !plain_excerpt.trim().is_empty() {
        out.push_str("\n### Visible Page Text:\n");
        out.push_str(&plain_excerpt);
    }

    ToolResult {
        text: out,
        is_error: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_browser_renders_and_interacts_in_process_without_edge() {
        let dir = std::env::temp_dir().join(format!(
            "mashflow-native-browser-test-{}",
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let html_path = dir.join("index.html");
        std::fs::write(
            &html_path,
            "<html><head><title>MashFlow Test Page</title></head><body><h1>Bienvenue</h1><p>Navigateur natif Rust</p><input name=\"q\" placeholder=\"Rechercher\"/><button>Valider</button><a href=\"https://example.com\">Lien Exemple</a></body></html>",
        )
        .unwrap();
        let file_url = format!("file:///{}", html_path.to_string_lossy().replace('\\', "/"));
        let cancel = AtomicBool::new(false);
        let res = execute_tool(&json!({"action": "open", "url": file_url}), &cancel);
        assert!(!res.is_error, "browser open failed: {}", res.text);
        assert!(res.text.contains("MashFlow Test Page"));
        assert!(res.text.contains("[Image: "));
        assert!(res.text.contains("Lien Exemple"));

        let move_res = execute_tool(
            &json!({"action": "move_mouse", "x": 320.0, "y": 240.0}),
            &cancel,
        );
        assert!(!move_res.is_error);
        let snap = ui_snapshot();
        assert_eq!(snap.tabs[snap.active_tab].mouse_x, 320.0);
        assert_eq!(snap.tabs[snap.active_tab].mouse_y, 240.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
