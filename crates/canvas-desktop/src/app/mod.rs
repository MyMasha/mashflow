//! Native desktop shell (egui) for OpenHands Agent Canvas.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use serde_json::json;

use crate::i18n::I18n;
use crate::engine::{self, EngineMsg};
use crate::providers::{self, LlmConfig};
use crate::store;
use crate::model::{
    parse_chat_events,
    relative_time, ChatEvent, ChatKind, Conversation, DotStatus, Prefs, Workspace,
};
use crate::theme::{self, *};

const SIDEBAR_W: f32 = 262.0;
const SIDEBAR_COLLAPSED_W: f32 = 56.0;
const NAV_ROW_H: f32 = 36.0;
const CARD_H: f32 = 38.0;
const TITLEBAR_H: f32 = 34.0;

#[derive(Clone, Copy, Debug)]
struct TitleDragAnchor {
    press_local: egui::Pos2,
    screen_cursor: egui::Pos2,
    start_pos: egui::Pos2,
    last_sent_pos: egui::Pos2,
    ratio_x: f32,
    grab_y: f32,
    monitor_min: egui::Pos2,
    monitor_size: egui::Vec2,
    is_moving: bool,
}

#[derive(Clone, Copy, Debug)]
struct WindowResizeAnchor {
    cursor: egui::CursorIcon,
}

/// A choice made in the composer "+" menu. Executed on the following frame so a native
/// dialog never opens in the middle of a paint pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ComposerMenuAction {
    AttachFiles,
    AddFolder,
}

/// Draft-map key holding the prompt typed on the Home screen (no conversation yet).
const HOME_DRAFT_KEY: &str = "home";

/// Conversation composer metrics: the text area grows with the prompt between
/// `INPUT_MIN_LINES` and `INPUT_MAX_LINES` rows (beyond that it scrolls).
const INPUT_FONT_SIZE: f32 = 15.0;
const INPUT_LINE_H: f32 = 20.0;
const INPUT_MIN_LINES: f32 = 2.0;
const INPUT_MAX_LINES: f32 = 9.0;
/// Fixed part of the conversation composer: workspace chip row (34) + frame margins (28)
/// + gap above the action row (6) + action row (30) + breathing room (14).
const COMPOSER_CHROME_H: f32 = 112.0;
/// Home composer metrics (16px text, no workspace chip).
const HOME_INPUT_FONT_SIZE: f32 = 16.0;
const HOME_INPUT_LINE_H: f32 = 22.0;
const HOME_INPUT_MAX_LINES: f32 = 10.0;

#[derive(Clone, Copy)]
enum HomePillIcon {
    Plugin,
    Tools,
}

#[derive(Clone, Copy)]
struct SuggestedAutomation {
    name: &'static str,
    description: &'static str,
    icon: AutomationIcon,
    prompt: &'static str,
}

#[derive(Clone, Copy)]
enum AutomationIcon {
    Github,
    Sparkle,
    Branch,
    Slack,
}

const SUGGESTED_AUTOMATIONS: &[SuggestedAutomation] = &[
    SuggestedAutomation {
        name: "GitHub code review",
        description: "Review requested pull-request heads and post a concise code review.",
        icon: AutomationIcon::Github,
        prompt: "Review my open pull requests and post a concise code review.",
    },
    SuggestedAutomation {
        name: "Custom automation",
        description:
            "Create a custom automation from a prompt, plugin-powered prompt, or schedule.",
        icon: AutomationIcon::Sparkle,
        prompt: "Create a custom automation for my workflow.",
    },
    SuggestedAutomation {
        name: "GitHub Issue to PR",
        description: "Implement ready GitHub issues, address feedback, and open a pull request.",
        icon: AutomationIcon::Branch,
        prompt: "Implement the next open GitHub issue and open a pull request.",
    },
    SuggestedAutomation {
        name: "Slack channel monitor",
        description: "Watch Slack channels and summarize important messages for your team.",
        icon: AutomationIcon::Slack,
        prompt: "Monitor a Slack channel and summarize important messages for my team.",
    },
];

/// Short, human readable rendering of a stored RFC 3339 timestamp.
///
/// Task dates are stored with seconds and the local offset; the panel only has room for
/// "14:32" (today) or "12/03 14:32" (older). Unparseable values are shown truncated instead
/// of being dropped, so a corrupted date never hides the row.
fn short_time(raw: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(raw) {
        Ok(dt) => {
            let when = dt.with_timezone(&chrono::Local);
            if when.date_naive() == chrono::Local::now().date_naive() {
                when.format("%H:%M").to_string()
            } else {
                when.format("%d/%m %H:%M").to_string()
            }
        }
        Err(_) => raw.chars().take(5).collect(),
    }
}

/// Size of the monitor the window lives on.
///
/// `egui::Context` has no `screen_rect()` in this version, and in fullscreen the content rect
/// *is* the monitor rect, so that is the most reliable source for re-placing the window.
fn monitor_size(ctx: &egui::Context) -> egui::Vec2 {
    ctx.input(|i| {
        i.viewport()
            .monitor_size
            .or(i.viewport().inner_rect.map(|rect| rect.size()))
            .unwrap_or_else(|| i.content_rect().size())
    })
}

/// Cursor position in logical screen points (`GetCursorPos` divided by `pixels_per_point`).
///
/// Reading the OS cursor position directly avoids coordinate feedback loops when moving or
/// resizing the borderless window and never blocks the Win32 message pump.
fn os_cursor_points(ctx: &egui::Context) -> Option<egui::Pos2> {
    #[cfg(windows)]
    {
        let mut pt = windows::Win32::Foundation::POINT { x: 0, y: 0 };
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() } {
            let ppp = ctx.pixels_per_point().max(0.5);
            return Some(egui::pos2(pt.x as f32 / ppp, pt.y as f32 / ppp));
        }
    }
    let origin = ctx
        .input(|i| {
            i.viewport()
                .outer_rect
                .or(i.viewport().inner_rect)
                .map(|r| r.min)
        })
        .unwrap_or(egui::Pos2::ZERO);
    ctx.input(|i| i.pointer.latest_pos().or_else(|| i.pointer.interact_pos()))
        .map(|p| egui::pos2(origin.x + p.x, origin.y + p.y))
}

/// Queries the OS hardware mouse button state directly (`GetAsyncKeyState`), so releasing the
/// mouse button outside the window client area is detected immediately with zero delay.
fn os_primary_mouse_down(ctx: &egui::Context) -> bool {
    #[cfg(windows)]
    {
        let _ = ctx;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
        };
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 };
        let vk = if swapped { VK_RBUTTON.0 } else { VK_LBUTTON.0 };
        let state = unsafe { GetAsyncKeyState(vk as i32) };
        (state as u16 & 0x8000) != 0
    }
    #[cfg(not(windows))]
    {
        ctx.input(|i| i.pointer.primary_down())
    }
}

fn format_number(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

fn deliver(tx: &Sender<Msg>, ctx: &egui::Context, msg: Msg) {
    let _ = tx.send(msg);
    ctx.request_repaint();
}

#[derive(Clone, Debug, PartialEq)]
enum Screen {
    Home,
    Conversation(String),
    History,
    Customize,
    Automations,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum EnhanceTarget {
    Home,
    Conversation(String),
}

#[derive(Clone, Debug)]
enum Backend {
    Connecting,
    Local,
}

#[derive(Clone)]
#[allow(dead_code)]
pub(super) enum ConfirmKind {
    Rewind { id: String, event_id: String },
    Delete { id: String, title: String },
    Archive { id: String, title: String },
    Stop { id: String },
    DeleteAutomation { id: String, name: String },
    RevertFile {
        conv_id: String,
        workspace: String,
        file_path: String,
        action_id: Option<String>,
    },
    RemoveGitHubToken { is_org: bool },
    RemoveGitHubRepo { id: String, full_name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FolderPickTarget {
    Workspace,
    AgentShare,
    GitHubRepoLocalPath,
}

#[derive(Clone)]
pub(super) enum TextureEntry {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ExplorerTreeKey {
    pub root: String,
    pub current_dir: String,
    pub expanded: Vec<String>,
    pub filter: String,
    pub nonce: u64,
}

pub(super) struct InitialStatePayload {
    pub conversations: Vec<Conversation>,
    pub chat_drafts: std::collections::HashMap<String, String>,
    pub migrated_conversations: usize,
    pub empty_github_repos: Vec<(String, String)>,
    pub crash_recovery_ready: Vec<(String, String, Option<String>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RightPanelTab {
    Browser,
    Overview,
    Subagents,
    Review,
    Files,
    Terminal,
}


mod composer;
mod conversation;
mod home;
mod modals;
mod panels;
mod screens;
mod sidebar;

pub(crate) use panels::*;

#[derive(Clone)]
enum Popup {
    Filter(egui::Pos2),
    NewThread(egui::Pos2),
    Context { id: String, pos: egui::Pos2 },
    Inspector(egui::Pos2),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProjectSubmenu {
    ThisComputer,
    GitHub,
}

#[derive(Clone)]
pub(super) struct Toast {
    pub id: u64,
    pub title: Option<String>,
    pub text: String,
    pub created: Instant,
    pub duration: f32,
    pub error: bool,
    pub conversation_id: Option<String>,
}

#[derive(Clone)]
pub(super) struct NotificationItem {
    pub id: u64,
    pub title: String,
    pub text: String,
    pub timestamp: String,
    pub error: bool,
    pub conversation_id: Option<String>,
    pub unread: bool,
}


#[derive(Clone, Debug)]
pub(super) struct LiveTurn {
    pub user_text: String,
    pub reasoning: String,
    pub reply: String,
    pub model_used: String,
}

enum Msg {
    Engine(EngineMsg),
    Speech(crate::speech::SpeechUpdate),
    LiveVoice(crate::speech::LiveVoiceEvent),
    LiveTtsFinished(u64),
    Git(Vec<(String, String)>),
    GitDiff(String, String),
    ConnectionTest(Result<u128, String>),
    PromptEnhanced(EnhanceTarget, Result<String, String>),
    ContextCondensed(String, Result<(usize, bool), String>),
    SkillImported(Result<Vec<String>, String>),
    BtwAnswer {
        generation: u64,
        result: Result<String, String>,
    },
    /// Async cold-start payload (PERF-07): legacy migration, conversation listing, crash recovery prep.
    InitialStateLoaded(Box<InitialStatePayload>),
    /// Async file explorer tree listing (PERF-03).
    ExplorerTreeLoaded {
        key: ExplorerTreeKey,
        result: Result<Vec<ExplorerEntry>, String>,
    },
    /// Async image decoding + resizing (PERF-04).
    TextureDecoded {
        key: String,
        result: Result<(usize, usize, Vec<u8>), String>,
    },
    /// Async directory mtime lookup for project sorting (PERF-14).
    DirMtimesLoaded(Vec<(String, String)>),
    /// Async single-file revert result (PERF-18).
    FileReverted {
        file_path: String,
        result: Result<String, String>,
    },
    /// Async conversation fork result (PERF-18).
    ConversationForked(Result<Conversation, String>),
    /// Async clipboard PNG encoding result (PERF-18).
    ClipboardImageSaved {
        composer_key: String,
        result: Result<String, String>,
    },
    /// GitHub plugin: token verification result (`login`, display name).
    GitHubVerified(Result<(String, String), String>),
    /// GitHub plugin: repositories available to the stored token.
    GitHubRepos(Result<Vec<crate::github::RemoteRepo>, String>),
    /// GitHub plugin: result of a publish / pull action.
    GitHubAction(Result<String, String>),
    /// GitHub plugin: repository cloned or opened locally from the project selector.
    GitHubRepoCloned(Result<(String, crate::github::RepoConfig), String>),
    /// Background file picker result for the chat composer.
    FilesPickedForComposer(Vec<std::path::PathBuf>),
    /// Background file picker result for the File Explorer upload button.
    FilesPickedForExplorer {
        root_path: std::path::PathBuf,
        cur_dir: String,
        files: Vec<std::path::PathBuf>,
    },
    /// Auto-updater check result for `https://github.com/MyMasha/mashflow` (`main`).
    UpdateChecked {
        manual: bool,
        result: Result<crate::updater::UpdateCheckResult, String>,
    },
    /// Auto-updater download & installation result.
    UpdateApplied(Result<String, String>),
    /// Live API model list + discovered context/output limits fetched from the active server/API.
    ProviderModelsFetched {
        provider_id: String,
        silent: bool,
        result: Result<
            (
                Vec<String>,
                Option<String>,
                std::collections::BTreeMap<String, crate::providers::ModelLimits>,
            ),
            String,
        >,
    },
    /// Keyless public catalog (`openrouter.ai/api/v1/models` + `models.dev/api.json` + `litellm`) for all providers.
    PublicCatalogFetched(Result<std::collections::BTreeMap<String, Vec<String>>, String>),
    /// Non-blocking Git branch list loaded for a project workspace.
    ProjectBranchesLoaded {
        workspace: String,
        active: String,
        branches: Vec<String>,
    },
    /// Non-blocking `git checkout` / `git checkout -b` completion result.
    GitBranchSwitched {
        workspace: String,
        target: String,
        result: Result<(String, Vec<String>), String>,
    },
    /// Interactive OAuth 2.0 + PKCE browser sign-in completion result (`(token, source_label)`).
    ProviderOAuthCompleted {
        provider_id: String,
        result: Result<(String, String), String>,
    },
}

pub struct DesktopApp {
    prefs: Prefs,
    ctx: egui::Context,
    i18n: I18n,
    screen: Screen,
    nav_back: Vec<Screen>,
    nav_forward: Vec<Screen>,
    backend: Backend,
    conversations: Vec<Conversation>,
    workspaces: Vec<Workspace>,
    loading: bool,
    composer: String,
    is_creating: bool,
    selected_workspace: Option<Workspace>,

    workspace_dialog: bool,
    onboarding_open: bool,
    welcome_modal_open: bool,
    settings_provider: String,
    settings_model: String,
    settings_base_url: String,
    settings_show_key: bool,
    settings_draft: LlmConfig,
    connection_status: Option<(bool, String)>,
    testing_connection: bool,
    /// Providers currently fetching their model list from `/v1/models` in the background.
    fetching_models_for: std::collections::HashSet<String>,
    /// Provider currently waiting for an interactive OAuth 2.0 browser callback.
    oauth_in_progress_for: Option<String>,
    /// Which composer currently has an in-flight "Enhance" request (Home or a conversation),
    /// so the result lands in the right field even if the user navigated away meanwhile.
    enhancing_target: Option<EnhanceTarget>,
    condensing_context: bool,
    confirm: Option<ConfirmKind>,
    rename: Option<(String, String)>,
    rename_text: String,

    popup: Option<Popup>,
    popup_rect: Option<egui::Rect>,
    popup_just_opened: bool,
    toasts: Vec<Toast>,
    notifications: Vec<NotificationItem>,
    notifications_open: bool,
    notifications_just_opened: bool,
    next_toast_id: u64,
    command_menu_open: bool,
    command_query: String,
    command_focus: bool,
    history_query: String,
    history_project_filter: String,
    history_status_filter: String,
    events: Vec<ChatEvent>,
    markdown_cache: CommonMarkCache,
    events_for: Option<String>,
    /// Number of observations currently folded into `events`. This is the only thing that
    /// makes [`crate::model::pair_action_observations`] change its result, so it lets us skip
    /// the (O(n) with allocations) re-pairing pass on every streamed frame of a big chat.
    events_obs_count: usize,
    events_error: Option<String>,
    chat_input: String,
    /// Unsent prompt drafts, keyed by conversation id. `None` key is the Home composer
    /// (stored under `HOME_DRAFT_KEY`). Keeps a never-sent prompt alive when the user
    /// navigates to Settings / History / another conversation and comes back.
    chat_drafts: std::collections::HashMap<String, String>,
    sending: bool,
    llm: LlmConfig,
    engines: std::collections::HashMap<String, Arc<AtomicBool>>,
    raw_loaded: usize,
    stream_text: String,
    stream_reasoning: String,
    stream_texts: std::collections::HashMap<String, String>,
    stream_reasonings: std::collections::HashMap<String, String>,
    scroll_at_bottom: bool,
    scroll_to_bottom_request: bool,
    image_cache: std::collections::HashMap<String, TextureEntry>,
    image_order: std::collections::VecDeque<String>,
    /// Attached images, keyed like [`Self::chat_drafts`] (`HOME_DRAFT_KEY` = Home composer),
    /// so images attached in one conversation never leak into another screen.
    composer_images: std::collections::HashMap<String, Vec<String>>,
    /// Last time we pulled an image/file list from the OS clipboard by ourselves,
    /// used to ignore duplicated paste events sent by the platform.
    last_clipboard_paste: Option<Instant>,
    hovered_image_path: Option<String>,
    selected_image_path: Option<String>,
    speech_help_open: bool,
    git_open: bool,
    git_files: Vec<(String, String)>,
    git_diff: Option<(String, String)>,
    automations: Vec<store::Automation>,
    automation_dialog: bool,
    automation_name: String,
    automation_prompt: String,
    about_open: bool,
    settings_section: usize,
    plugins_dialog: bool,
    tools_dialog: bool,
    plugin_query: String,
    plugin_selection: Vec<String>,
    listening: bool,
    listening_home: bool,
    speech_cancel: Arc<AtomicBool>,
    speech_base_text: String,
    /// Live AI Mode ("Mode en Direct avec l'IA") studio state.
    live_mode_open: bool,
    live_running: bool,
    live_phase: crate::speech::LiveVoicePhase,
    live_audio_level: f32,
    live_cancel: Arc<AtomicBool>,
    live_skip_turn: Arc<AtomicBool>,
    live_tts_cancel: Option<Arc<AtomicBool>>,
    live_tts_gen: u64,
    live_tts_playing: bool,
    live_turns: Vec<LiveTurn>,
    live_pending_user: Option<String>,
    live_error: Option<String>,
    live_text_input: String,
    context_open: bool,
    right_panel_tab: RightPanelTab,
    left_sidebar_width: f32,
    right_panel_width: f32,
    /// Set when a drag on the title bar first restores a maximized/fullscreen window;
    /// the OS move loop is started on the next frame.
    pending_title_drag: bool,
    /// Saved screen-space anchor when grabbing the title bar,
    /// so moving and restoring the window tracks the OS cursor without blocking.
    title_drag_anchor: Option<TitleDragAnchor>,
    /// Active non-blocking window border/corner resize state.
    active_resize: Option<WindowResizeAnchor>,
    /// Last known unmaximized window width (in logical points), used to position the restored
    /// window accurately under the pointer before entering the OS move loop.
    last_unmaximized_width: f32,
    browser_url_input: String,
    browser_url_synced: String,
    browser_type_input: String,
    browser_tex_version: u64,
    browser_more_tools_open: bool,
    slash_selected_idx: usize,
    btw_open: bool,
    btw_loading: bool,
    btw_question: String,
    btw_answer: Option<Result<String, String>>,
    btw_cancel: Option<Arc<AtomicBool>>,
    btw_gen: u64,
    stream_started_at: std::collections::HashMap<String, Instant>,
    stream_char_counts: std::collections::HashMap<String, usize>,
    stream_text_chars: std::collections::HashMap<String, usize>,
    stream_reasoning_chars: std::collections::HashMap<String, usize>,
    /// Sliding-window samples `(captured_at, output_chars)` used to display a *live*
    /// generation speed instead of a cumulative average over the whole stream.
    stream_rate_samples: std::collections::HashMap<String, std::collections::VecDeque<(Instant, usize)>>,
    /// Last live speed measured while streaming (`None` = no measurement yet).
    live_tokens_per_sec: Option<f32>,
    last_tokens_per_sec: f32,
    usage: store::UsageTotals,
    /// Memoized result of [`Self::context_tokens`] (recomputed only when the event list changes).
    /// Memoized context estimate, tagged with the model it was computed for.
    context_tokens_cache: Option<(String, u64)>,
    pending_messages: std::collections::HashMap<String, String>,
    queued_prompts: std::collections::HashMap<String, Vec<String>>,
    chat_search_open: bool,
    chat_search_focus_req: bool,
    rename_focus_req: bool,
    tasks: Vec<store::TaskItem>,
    tasks_collapsed: bool,
    /// Active question asked by the AI or Director AI (2..=5 AI options + 1 free-form user prompt).
    pending_question: Option<store::UserQuestion>,
    /// Free-form user input for the last proposition of `pending_question`.
    question_custom_input: String,
    /// Remembers whether the To-Do list was collapsed (`true`) or visible (`false`) before
    /// `pending_question` retracted it, so it can be restored when the user answers.
    tasks_collapsed_before_question: Option<bool>,
    /// Timestamp when the current `pending_question` pop-up appeared (for entrance animation).
    question_anim_start: Instant,
    /// Folders the agent asked for and that await the user's decision.
    folder_requests: Vec<store::FolderRequest>,
    /// Folders already granted to the open conversation (outside the main workspace).
    extra_folders: Vec<String>,
    /// Last time the task list was re-read from disk while an agent was running.
    tasks_refreshed_at: Instant,
    events_offset: usize,
    load_older_request: bool,
    scroll_anchor: Option<String>,
    scroll_anchor_active: bool,
    chat_search_query: String,
    chat_search_filter_only: bool,
    /// Viewport culling height cache & precomputed search matches (PERF-05).
    event_heights: std::collections::HashMap<String, f32>,
    event_heights_width: f32,
    events_version: u64,
    cached_search_key: (u64, String),
    cached_search_matches: std::collections::HashSet<String>,
    mode_menu_open: Option<egui::Pos2>,
    /// Anchor of the composer "+" menu (attachments / folder grants).
    composer_menu_open: Option<egui::Pos2>,
    /// Action chosen in the composer "+" menu. It is stored for the *next* frame because the
    /// dialog must not open inside the menu's paint closure: the popup steals the focus, the
    /// menu is rebuilt right after and the picked result used to be thrown away.
    composer_menu_action: Option<ComposerMenuAction>,
    /// In-app fallback dialog for adding a folder to the agent (used when the native
    /// picker is unavailable), holding the path being typed.
    folder_path_dialog: Option<String>,
    /// Native folder picker currently open in the background (see `folder_picker`).
    folder_pick: Option<crate::folder_picker::FolderPicker>,
    /// Destination for the active native folder picker (UI-CODE-16).
    folder_pick_target: FolderPickTarget,
    expanded_events: std::collections::HashSet<String>,
    workspace_pick: Option<String>,
    workspace_menu_open: bool,
    settings_api_key: String,
    last_exchanged_claude_code: Option<String>,
    new_profile_name: String,
    new_secret_key: String,
    new_secret_value: String,
    new_mcp_name: String,
    new_mcp_command: String,
    new_mcp_args: String,
    new_skill_name: String,
    new_skill_desc: String,
    new_skill_body: String,
    skill_github_url: String,
    importing_skill: bool,
    /// GitHub plugin settings loaded from `%APPDATA%\.MashFlow\github\settings.json`.
    github: crate::github::GitHubSettings,
    /// Token being typed (never stored in a visible field once saved).
    github_token_input: String,
    /// Second token being typed for a GitHub Organization.
    github_org_token_input: String,
    github_busy: bool,
    /// `owner/name` chosen in the remote repository picker.
    github_pick_repo: String,
    github_remotes: Vec<crate::github::RemoteRepo>,
    /// Folder typed for the new repository entry.
    github_local_path: String,
    github_new_repo: String,
    skill_dialog_open: bool,
    debug_open_conversation: Option<String>,
    screenshot_path: Option<String>,
    screenshot_frames: u32,
    screenshot_requested: bool,

    collapsed_folders: HashSet<String>,
    expanded_folders: HashSet<String>,
    collapsed_subagents: HashSet<String>,
    expanded_subagents: HashSet<String>,
    /// Cached project-folder mtimes (120s TTL, fetched asynchronously off UI thread - PERF-14).
    dir_mtime_cache: std::collections::HashMap<String, (Instant, String)>,
    dir_mtime_inflight: HashSet<String>,
    conversations_version: u64,
    cached_project_groups: Option<(u64, Vec<(String, String, Vec<Conversation>, String)>)>,
    cached_history_key: (u64, String, String, String),
    cached_history_list: Vec<Conversation>,
    /// Cached customize disk reads (TTL 5 s + invalidation on mutation - PERF-12).
    mcp_config_cache: Option<(Instant, crate::mcp::McpConfig)>,
    plugins_folder_cache: Option<(Instant, Vec<String>)>,
    extensions_folder_cache: Option<(Instant, Vec<String>)>,
    /// Anti-spam cooldown for `create_conversation` (UI-CODE-09).
    last_conversation_created_at: Option<Instant>,

    /// File Explorer (`RightPanelTab::Files`) state:
    explorer_current_dir: String,
    expanded_explorer_dirs: HashSet<String>,
    explorer_filter: String,
    explorer_filter_dirty_at: Option<Instant>,
    explorer_tree_cache: Option<Result<Vec<ExplorerEntry>, String>>,
    explorer_tree_key: Option<ExplorerTreeKey>,
    explorer_tree_inflight_key: Option<ExplorerTreeKey>,
    explorer_refresh_nonce: u64,
    explorer_upload_picking: bool,
    explorer_preview: Option<ExplorerPreview>,
    explorer_drag_source: Option<String>,
    explorer_new_item_mode: Option<(bool, String)>,
    explorer_error: Option<String>,
    explorer_last_workspace: Option<String>,
    last_composer_rect: Option<egui::Rect>,
    model_menu_open: Option<egui::Pos2>,
    effort_menu_open: Option<egui::Pos2>,
    project_menu_open: Option<egui::Pos2>,
    project_menu_just_opened: bool,
    project_menu_search: String,
    project_submenu: Option<ProjectSubmenu>,
    project_submenu_search: String,
    branch_menu_open: Option<egui::Pos2>,
    branch_menu_just_opened: bool,
    branch_menu_search: String,
    active_git_branch: String,
    project_git_branches: Vec<String>,
    branch_last_workspace: Option<String>,
    github_connect_modal_open: bool,
    github_repos_fetched_once: bool,
    github_fetch_silent: bool,
    github_last_poll: Instant,
    /// Filter tab in the GitHub project submenu: 0 = All, 1 = Private, 2 = Organization, 3 = Public.
    github_repo_filter: u8,
    /// Auto-updater persistent settings (`https://github.com/MyMasha/mashflow`, branch `main`).
    updater: crate::updater::UpdaterSettings,
    updater_checking: bool,
    updater_installing: bool,
    updater_last_check: Option<crate::updater::UpdateCheckResult>,
    updater_error: Option<String>,
    updater_last_poll: Instant,
    live_reasoning_expanded: bool,
    collapsed_reasoning: std::collections::HashSet<String>,
    /// Smoothly morphs the composer card from the middle of `Screen::Home` down to the bottom of `Screen::Conversation`.
    composer_morph_from: Option<(egui::Rect, Instant)>,
    /// Smoothly morphs the composer card from the bottom of `Screen::Conversation` up to the center of `Screen::Home`.
    home_enter_from: Option<(egui::Rect, Instant)>,
    /// Timestamp of the last screen transition (`Home`, `Conversation`, `Customize`, `Automations`, `Settings`, `History`).
    screen_anim_start: Instant,
    /// Timestamp of the last right panel tab transition (`Browser`, `Overview`, `Review`, `Files`, `Terminal`).
    right_tab_anim_start: Instant,
    /// Entrance timestamps for newly arrived conversation events (`User`, `Assistant`, `Action`, `Reasoning`).
    event_spawn_times: std::collections::HashMap<String, Instant>,
    /// Currently selected sub-agent id in the sidebar chat inspector.
    selected_subagent_id: Option<String>,
    /// Filter query for searching across 100+ sub-agents in the sidebar.
    subagents_filter: String,
    /// Draft text being typed in the sub-agent bottom composer card.
    subagent_input: String,
    /// Whether the right-hand `Running`/`Completed` sub-agents list column is open.
    subagents_list_open: bool,
    /// Whether all completed sub-agents are shown instead of paginating after 8.
    subagents_show_all: bool,
    /// Expanded collapsible blocks (`"user_..."` / `"work_..."`) in the sub-agent chat transcript.
    expanded_subagent_blocks: std::collections::HashSet<String>,
    /// Conversation id currently being dragged in the left sidebar to move it to a project folder.
    dragging_conversation_id: Option<String>,
    /// Target project workspace hovered during sidebar drag-and-drop (`Some(Some(path))` = project, `Some(None)` = unassigned).
    drag_hovered_project: Option<Option<String>>,
    /// 3D SDF Flowy mascot widget anchored in the bottom-right corner.
    flowy: crate::flowy::FlowyWidget,
    show_3d_mascot: bool,
    /// Model selected on `Screen::Home` for the next conversation to be created (`(provider_id, model_id)`).
    home_draft_model: Option<(String, String)>,

    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

/// Fast in-process `.git/HEAD` + `.git/refs/heads` + `.git/packed-refs` reader (`< 0.05 ms`, zero process spawn).
fn read_git_head_and_branches_fast(repo_dir: &std::path::Path) -> Option<(String, Vec<String>)> {
    let git_dir = repo_dir.join(".git");
    let head_str = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let active = head_str
        .trim()
        .strip_prefix("ref: refs/heads/")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "main".to_string());

    let mut branches: Vec<String> = vec![active.clone()];
    let heads_dir = git_dir.join("refs").join("heads");
    if let Ok(entries) = std::fs::read_dir(&heads_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                let b = name.trim();
                if !b.is_empty() && !branches.iter().any(|x| x == b) {
                    branches.push(b.to_string());
                }
            }
        }
    }
    let remotes_dir = git_dir.join("refs").join("remotes").join("origin");
    if let Ok(entries) = std::fs::read_dir(&remotes_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                let b = name.trim();
                if !b.is_empty() && b != "HEAD" && !branches.iter().any(|x| x == b) {
                    branches.push(b.to_string());
                }
            }
        }
    }
    if let Ok(packed) = std::fs::read_to_string(git_dir.join("packed-refs")) {
        for line in packed.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('^') {
                continue;
            }
            if let Some(ref_part) = trimmed.split_whitespace().nth(1) {
                let clean = ref_part
                    .strip_prefix("refs/heads/")
                    .or_else(|| ref_part.strip_prefix("refs/remotes/origin/"));
                if let Some(b) = clean {
                    let b = b.trim();
                    if !b.is_empty() && b != "HEAD" && !branches.iter().any(|x| x == b) {
                        branches.push(b.to_string());
                    }
                }
            }
        }
    }
    Some((active, branches))
}

/// Runs `git` commands on a background worker thread so the UI thread never blocks.
fn collect_git_branches_blocking(
    path: &std::path::Path,
    fallback_active: &str,
) -> (String, Vec<String>) {
    let mut active = fallback_active.to_string();
    let mut branches: Vec<String> = Vec::new();

    if let Some((fast_active, fast_branches)) = read_git_head_and_branches_fast(path) {
        active = fast_active;
        branches = fast_branches;
    }

    let mut head_cmd = std::process::Command::new("git");
    head_cmd
        .current_dir(path)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        head_cmd.creation_flags(0x0800_0000);
    }
    if let Ok(out) = head_cmd.output() {
        if out.status.success() {
            let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !b.is_empty() && b != "HEAD" {
                active = b;
            }
        }
    }

    let mut list_cmd = std::process::Command::new("git");
    list_cmd
        .current_dir(path)
        .args(["branch", "-a", "--format=%(refname:short)"])
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        list_cmd.creation_flags(0x0800_0000);
    }
    if let Ok(out) = list_cmd.output() {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let raw = line.trim();
                if raw.is_empty() || raw.contains("HEAD") || raw == "origin" {
                    continue;
                }
                let clean = raw.strip_prefix("origin/").unwrap_or(raw).trim().to_string();
                if !clean.is_empty() && !branches.iter().any(|b| b == &clean) {
                    branches.push(clean);
                }
            }
        }
    }

    if active.is_empty() {
        active = "main".to_string();
    }
    if !branches.iter().any(|b| b == &active) {
        branches.insert(0, active.clone());
    }
    if branches.is_empty() {
        branches.push("main".to_string());
    }
    (active, branches)
}

impl DesktopApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let prefs = Prefs::load();
        let i18n = I18n::with_preference(&prefs.language);
        let llm = LlmConfig::load();
        // Remembered user choice (false on a fresh install): the side panel only opens
        // because the user opened it, never "by default".
        let right_panel_open = prefs.right_panel_open;
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            prefs,
            ctx: ctx.clone(),
            i18n,
            screen: Screen::Home,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            backend: Backend::Connecting,
            conversations: Vec::new(),
            workspaces: Vec::new(),
            loading: true,
            composer: String::new(),
            is_creating: false,
            selected_workspace: None,
            workspace_dialog: false,
            onboarding_open: false,
            welcome_modal_open: false,
            confirm: None,
            rename: None,
            rename_text: String::new(),
            popup: None,
            popup_rect: None,
            popup_just_opened: false,
            toasts: Vec::new(),
            notifications: Vec::new(),
            notifications_open: false,
            notifications_just_opened: false,
            next_toast_id: 1,
            command_menu_open: false,
            command_query: String::new(),
            command_focus: false,
            history_query: String::new(),
            history_project_filter: String::new(),
            history_status_filter: "all".into(),
            events: Vec::new(),
            markdown_cache: CommonMarkCache::default(),
            events_for: None,
            events_obs_count: 0,
            events_error: None,
            chat_input: String::new(),
            chat_drafts: std::collections::HashMap::new(),
            sending: false,
            llm,
            engines: std::collections::HashMap::new(),
            raw_loaded: 0,
            stream_text: String::new(),
            stream_reasoning: String::new(),
            stream_texts: std::collections::HashMap::new(),
            stream_reasonings: std::collections::HashMap::new(),
            scroll_at_bottom: true,
            scroll_to_bottom_request: false,
            image_cache: std::collections::HashMap::new(),
            image_order: std::collections::VecDeque::new(),
            composer_images: std::collections::HashMap::new(),
            last_clipboard_paste: None,
            hovered_image_path: None,
            selected_image_path: None,
            speech_help_open: false,
            git_open: false,
            git_files: Vec::new(),
            git_diff: None,
            automations: Vec::new(),
            automation_dialog: false,
            automation_name: String::new(),
            automation_prompt: String::new(),
            about_open: false,
            settings_section: 0,
            plugins_dialog: false,
            tools_dialog: false,
            plugin_query: String::new(),
            plugin_selection: Vec::new(),
            listening: false,
            listening_home: false,
            speech_cancel: Arc::new(AtomicBool::new(false)),
            speech_base_text: String::new(),
            live_mode_open: std::env::var("AGENT_CANVAS_OPEN_SCREEN").as_deref() == Ok("live"),
            live_running: false,
            live_phase: crate::speech::LiveVoicePhase::Idle,
            live_audio_level: 0.0,
            live_cancel: Arc::new(AtomicBool::new(false)),
            live_skip_turn: Arc::new(AtomicBool::new(false)),
            live_tts_cancel: None,
            live_tts_gen: 0,
            live_tts_playing: false,
            live_turns: Vec::new(),
            live_pending_user: None,
            live_error: None,
            live_text_input: String::new(),
            // Closed by default: the side panel is opened by the user, or automatically
            // when the AI really uses the browser (see `take_auto_focus_request`).
            context_open: right_panel_open,
            right_panel_tab: RightPanelTab::Overview,
            left_sidebar_width: SIDEBAR_W,
            right_panel_width: 620.0,
            pending_title_drag: false,
            title_drag_anchor: None,
            active_resize: None,
            last_unmaximized_width: 0.0,
            browser_url_input: String::new(),
            browser_url_synced: String::new(),
            browser_type_input: String::new(),
            browser_tex_version: 0,
            browser_more_tools_open: false,
            slash_selected_idx: 0,
            btw_open: false,
            btw_loading: false,
            btw_question: String::new(),
            btw_answer: None,
            btw_cancel: None,
            btw_gen: 0,
            stream_started_at: std::collections::HashMap::new(),
            stream_char_counts: std::collections::HashMap::new(),
            stream_text_chars: std::collections::HashMap::new(),
            stream_reasoning_chars: std::collections::HashMap::new(),
            stream_rate_samples: std::collections::HashMap::new(),
            live_tokens_per_sec: None,
            last_tokens_per_sec: 0.0,
            usage: store::UsageTotals::default(),
            context_tokens_cache: None,
            pending_messages: std::collections::HashMap::new(),
            expanded_events: std::collections::HashSet::new(),
            workspace_pick: None,
            workspace_menu_open: false,
            settings_api_key: String::new(),
            last_exchanged_claude_code: None,
            settings_provider: String::new(),
            settings_model: String::new(),
            settings_base_url: String::new(),
            settings_show_key: false,
            settings_draft: LlmConfig::default(),
            connection_status: None,
            testing_connection: false,
            fetching_models_for: std::collections::HashSet::new(),
            oauth_in_progress_for: None,
            enhancing_target: None,
            condensing_context: false,
            new_profile_name: String::new(),
            new_secret_key: String::new(),
            new_secret_value: String::new(),
            new_mcp_name: String::new(),
            new_mcp_command: String::new(),
            new_mcp_args: String::new(),
            new_skill_name: String::new(),
            new_skill_desc: String::new(),
            new_skill_body: String::new(),
            skill_github_url: String::new(),
            importing_skill: false,
            github: crate::github::load_settings(),
            github_token_input: String::new(),
            github_org_token_input: String::new(),
            github_busy: false,
            github_pick_repo: String::new(),
            github_remotes: Vec::new(),
            github_local_path: String::new(),
            github_new_repo: String::new(),
            skill_dialog_open: false,
            debug_open_conversation: std::env::var("AGENT_CANVAS_OPEN_CONVERSATION").ok(),
            screenshot_path: std::env::var("AGENT_CANVAS_SCREENSHOT").ok(),
            screenshot_frames: 0,
            screenshot_requested: false,
            collapsed_folders: HashSet::new(),
            expanded_folders: HashSet::new(),
            collapsed_subagents: HashSet::new(),
            expanded_subagents: HashSet::new(),
            dir_mtime_cache: std::collections::HashMap::new(),
            dir_mtime_inflight: HashSet::new(),
            conversations_version: 1,
            cached_project_groups: None,
            cached_history_key: (0, String::new(), String::new(), String::new()),
            cached_history_list: Vec::new(),
            mcp_config_cache: None,
            plugins_folder_cache: None,
            extensions_folder_cache: None,
            last_conversation_created_at: None,
            explorer_current_dir: String::new(),
            expanded_explorer_dirs: HashSet::new(),
            explorer_filter: String::new(),
            explorer_filter_dirty_at: None,
            explorer_tree_cache: None,
            explorer_tree_key: None,
            explorer_tree_inflight_key: None,
            explorer_refresh_nonce: 0,
            explorer_upload_picking: false,
            explorer_preview: None,
            explorer_drag_source: None,
            explorer_new_item_mode: None,
            explorer_error: None,
            explorer_last_workspace: None,
            last_composer_rect: None,
            model_menu_open: None,
            effort_menu_open: None,
            project_menu_open: None,
            project_menu_just_opened: false,
            project_menu_search: String::new(),
            project_submenu: None,
            project_submenu_search: String::new(),
            branch_menu_open: None,
            branch_menu_just_opened: false,
            branch_menu_search: String::new(),
            active_git_branch: "main".to_string(),
            project_git_branches: vec!["main".to_string()],
            branch_last_workspace: None,
            github_connect_modal_open: false,
            github_repos_fetched_once: false,
            github_fetch_silent: false,
            github_last_poll: Instant::now(),
            github_repo_filter: 0,
            updater: crate::updater::load_settings(),
            updater_checking: false,
            updater_installing: false,
            updater_last_check: None,
            updater_error: None,
            updater_last_poll: Instant::now(),
            live_reasoning_expanded: false,
            collapsed_reasoning: std::collections::HashSet::new(),
            composer_morph_from: None,
            home_enter_from: None,
            screen_anim_start: Instant::now(),
            right_tab_anim_start: Instant::now(),
            event_spawn_times: std::collections::HashMap::new(),
            selected_subagent_id: None,
            subagents_filter: String::new(),
            subagent_input: String::new(),
            subagents_list_open: true,
            subagents_show_all: false,
            expanded_subagent_blocks: std::collections::HashSet::new(),
            dragging_conversation_id: None,
            drag_hovered_project: None,
            queued_prompts: std::collections::HashMap::new(),
            chat_search_open: false,
            chat_search_focus_req: false,
            rename_focus_req: false,
            tasks: Vec::new(),
            tasks_collapsed: false,
            pending_question: None,
            question_custom_input: String::new(),
            tasks_collapsed_before_question: None,
            question_anim_start: Instant::now(),
            folder_requests: Vec::new(),
            extra_folders: Vec::new(),
            tasks_refreshed_at: Instant::now(),
            events_offset: 0,
            load_older_request: false,
            scroll_anchor: None,
            scroll_anchor_active: false,
            chat_search_query: String::new(),
            chat_search_filter_only: false,
            event_heights: std::collections::HashMap::new(),
            event_heights_width: 0.0,
            events_version: 1,
            cached_search_key: (0, String::new()),
            cached_search_matches: std::collections::HashSet::new(),
            mode_menu_open: None,
            composer_menu_open: None,
            composer_menu_action: None,
            folder_path_dialog: None,
            folder_pick: None,
            folder_pick_target: FolderPickTarget::AgentShare,
            home_draft_model: None,
            flowy: crate::flowy::FlowyWidget::new(),
            show_3d_mascot: std::env::var("MASHFLOW_SHOW_3D_MASCOT").as_deref() == Ok("1"),
            tx,
            rx,
        };
        app.start_initial();
        match std::env::var("AGENT_CANVAS_OPEN_SCREEN").as_deref() {
            Ok("customize") => app.screen = Screen::Customize,
            Ok("history") => app.screen = Screen::History,
            Ok("automations") => {
                app.screen = Screen::Automations;
                app.refresh_automations();
            }
            Ok("settings") => {
                app.open_settings();
            }
            Ok("mcp") => {
                app.open_settings();
                app.settings_section = 8;
            }
            Ok("plugins") => app.plugins_dialog = true,
            Ok("tools") => app.tools_dialog = true,
            Ok("workspace") => app.workspace_dialog = true,
            _ => {}
        }
        if std::env::var("AGENT_CANVAS_OPEN_COMMAND_MENU")
            .ok()
            .as_deref()
            == Some("1")
        {
            app.open_command_menu();
        }
        if std::env::var("AGENT_CANVAS_OPEN_ONBOARDING")
            .ok()
            .as_deref()
            == Some("1")
        {
            app.onboarding_open = true;
        }
        app
    }

    pub(super) fn current_project_dir(&self) -> Option<String> {
        if let Screen::Conversation(ref id) = self.screen {
            if let Some(conv) = self.conversations.iter().find(|c| &c.id == id) {
                if let Some(w) = conv.normalized_workspace() {
                    let t = w.trim();
                    if !t.is_empty() && !crate::model::is_internal_sandbox_workspace(t) {
                        return Some(t.to_string());
                    }
                }
                if let Some(ref w) = conv.selected_repository {
                    let t = w.trim();
                    if !t.is_empty() && !crate::model::is_internal_sandbox_workspace(t) {
                        return Some(t.to_string());
                    }
                }
            }
        }
        if let Some(ref w) = self.selected_workspace {
            let t = w.path.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
        if let Some(first) = self
            .workspaces
            .iter()
            .find(|w| !crate::model::is_internal_sandbox_workspace(&w.path))
        {
            return Some(first.path.clone());
        }
        std::env::current_dir()
            .ok()
            .map(|p| p.to_string_lossy().to_string())
    }

    pub(super) fn sync_git_branch_if_needed(&mut self) {
        let cur = self.current_project_dir();
        if cur != self.branch_last_workspace {
            self.branch_last_workspace = cur;
            self.refresh_project_branches();
        }
    }

    pub(super) fn refresh_project_branches(&mut self) {
        let Some(dir) = self.current_project_dir() else {
            self.active_git_branch = "main".to_string();
            self.project_git_branches = vec!["main".to_string()];
            return;
        };
        let path = std::path::PathBuf::from(&dir);
        // 1. Instant (<0.05ms) in-process read of `.git/HEAD` and `.git/refs/heads`
        if let Some((fast_active, fast_branches)) = read_git_head_and_branches_fast(&path) {
            self.active_git_branch = fast_active;
            self.project_git_branches = fast_branches;
        }
        // 2. Non-blocking background thread for full `git branch -a` (remote refs, worktrees, etc.)
        let fallback_active = self.active_git_branch.clone();
        let workspace = dir;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            if !path.is_dir() {
                return;
            }
            let (active, branches) = collect_git_branches_blocking(&path, &fallback_active);
            deliver(
                &tx,
                &ctx,
                Msg::ProjectBranchesLoaded {
                    workspace,
                    active,
                    branches,
                },
            );
        });
    }

    pub(super) fn switch_or_create_git_branch(&mut self, branch: &str, create: bool) {
        let target = branch.trim().to_string();
        if target.is_empty() {
            return;
        }
        // Optimistic UI update (0 ms latency when clicking a branch in the menu!)
        self.active_git_branch = target.clone();
        if !self.project_git_branches.iter().any(|b| b == &target) {
            self.project_git_branches.insert(0, target.clone());
        }
        let Some(dir) = self.current_project_dir() else {
            return;
        };
        let path = std::path::PathBuf::from(&dir);
        let workspace = dir;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            if !path.is_dir() {
                return;
            }
            let mut cmd = std::process::Command::new("git");
            cmd.current_dir(&path).stdin(std::process::Stdio::null());
            if create {
                cmd.args(["checkout", "-b", &target]);
            } else {
                cmd.args(["checkout", &target]);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let result = match cmd.output() {
                Ok(out) if out.status.success() => {
                    let (active, branches) = collect_git_branches_blocking(&path, &target);
                    Ok((active, branches))
                }
                Ok(out) => {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if err.contains("not a git repository") {
                        Ok((target.clone(), vec![target.clone()]))
                    } else {
                        Err(err.lines().next().unwrap_or("erreur git").to_string())
                    }
                }
                Err(e) => Err(e.to_string()),
            };
            deliver(
                &tx,
                &ctx,
                Msg::GitBranchSwitched {
                    workspace,
                    target,
                    result,
                },
            );
        });
    }

    fn t(&self, key: &str) -> String {
        self.i18n.t(key)
    }

    fn tr(&self, en: &str, fr: &str) -> String {
        if self.i18n.lang() == "fr" {
            fr.to_string()
        } else {
            en.to_string()
        }
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.push_toast(None, text.into(), error, None);
    }

    pub(super) fn push_toast(
        &mut self,
        title: Option<String>,
        text: String,
        error: bool,
        conversation_id: Option<String>,
    ) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.toasts
            .retain(|t| t.created.elapsed().as_secs_f32() <= t.duration);
        if let Some(last) = self.toasts.last_mut() {
            if last.text == trimmed
                && last.title == title
                && last.error == error
                && last.created.elapsed().as_secs_f32() < 1.8
            {
                last.created = Instant::now();
                return;
            }
        }
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        let duration = if error || conversation_id.is_some() {
            5.8
        } else {
            4.2
        };
        if self.toasts.len() >= 4 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast {
            id,
            title: title.clone(),
            text: trimmed.clone(),
            created: Instant::now(),
            duration,
            error,
            conversation_id: conversation_id.clone(),
        });
        let notif_title = title.unwrap_or_else(|| {
            if error {
                self.tr("Error", "Erreur")
            } else {
                self.tr("Notification", "Notification")
            }
        });
        self.notifications.insert(
            0,
            NotificationItem {
                id,
                title: notif_title,
                text: trimmed,
                timestamp: chrono::Local::now().format("%H:%M").to_string(),
                error,
                conversation_id,
                unread: !self.notifications_open,
            },
        );
        if self.notifications.len() > 40 {
            self.notifications.truncate(40);
        }
    }

    /// Updates the live generation speed with a sliding window (≈1.5 s) over the characters
    /// produced by the stream. A cumulative average since stream start was displayed before,
    /// which made the tk/s value drift far away from the real speed.
    fn update_stream_rate(&mut self, id: &str, total_chars: usize) {
        const WINDOW: Duration = Duration::from_millis(1500);
        let now = Instant::now();
        let samples = self.stream_rate_samples.entry(id.to_string()).or_default();
        samples.push_back((now, total_chars));
        while samples.len() > 2
            && now.duration_since(samples.front().map(|s| s.0).unwrap_or(now)) > WINDOW
        {
            samples.pop_front();
        }
        let rate = windowed_token_rate(samples, self.last_tokens_per_sec);
        // Ignore absurd spikes coming from bursty/chunked delivery.
        if rate.is_finite() && rate <= 5000.0 {
            self.last_tokens_per_sec = rate.max(0.0);
        }
        // While streaming, the sampled rate is authoritative.
        self.live_tokens_per_sec = Some(self.last_tokens_per_sec);
    }

    /// Speed to display: the live one while streaming, otherwise the last value reported
    /// by the provider (`usage`), and `None` when nothing is known yet.
    fn display_tokens_per_sec(&self) -> Option<f32> {
        let streaming = !self.engines.is_empty() || !self.stream_text.is_empty();
        if streaming {
            return match self.live_tokens_per_sec {
                Some(rate) if rate > 0.1 => Some(rate),
                _ => None,
            };
        }
        if self.usage.last_tokens_per_sec > 0.1 {
            return Some(self.usage.last_tokens_per_sec);
        }
        if self.last_tokens_per_sec > 0.1 {
            return Some(self.last_tokens_per_sec);
        }
        None
    }

    /// `"42.3 tk/s"` or `"—"` when no measurement is available.
    fn tokens_per_sec_label(&self) -> String {
        match self.display_tokens_per_sec() {
            Some(rate) => format!("{rate:.1} tk/s"),
            None => "—".to_string(),
        }
    }

    /// Re-reads the task list of the open conversation while the agent runs, so the
    /// to-do panel follows the `update_tasks` tool live instead of every few steps.
    fn refresh_tasks_if_running(&mut self) {
        let Screen::Conversation(id) = self.screen.clone() else {
            return;
        };
        if !self.engines.contains_key(&id) {
            return;
        }
        if self.tasks_refreshed_at.elapsed() < Duration::from_millis(300) {
            return;
        }
        self.tasks_refreshed_at = Instant::now();
        let fresh = store::read_tasks(&id);
        if fresh != self.tasks {
            self.tasks = fresh;
        }
        self.sync_pending_question(&id);
    }

    /// Synchronises the pending AI question state from disk and manages the automatic
    /// retraction and restoration of the To-Do list (`self.tasks_collapsed`).
    fn sync_pending_question(&mut self, id: &str) {
        let fresh = store::read_pending_question(id);
        match (&self.pending_question, &fresh) {
            (None, Some(_)) => {
                // Save whether the To-Do list was visible (!collapsed) or hidden (collapsed)
                // before the question pop-up arrived, then retract the To-Do list so the
                // question pop-up takes its place.
                self.tasks_collapsed_before_question = Some(self.tasks_collapsed);
                self.tasks_collapsed = true;
                self.question_custom_input.clear();
                self.question_anim_start = Instant::now();
            }
            (Some(old), Some(new)) if old.id != new.id || old.question != new.question => {
                if self.tasks_collapsed_before_question.is_none() {
                    self.tasks_collapsed_before_question = Some(self.tasks_collapsed);
                }
                self.tasks_collapsed = true;
                self.question_custom_input.clear();
                self.question_anim_start = Instant::now();
            }
            (Some(_), None) => {
                // Question was answered/cleared: restore the To-Do list to its exact prior state
                // (re-display if it was displayed, leave hidden if it was hidden).
                if let Some(was_collapsed) = self.tasks_collapsed_before_question.take() {
                    self.tasks_collapsed = was_collapsed;
                }
                self.question_custom_input.clear();
            }
            _ => {}
        }
        self.pending_question = fresh;
    }

    /// Submits the user's answer to the active `UserQuestion` (either an AI-proposed option
    /// or the free-form user prompt), dismisses the question pop-up, restores the To-Do list
    /// state, and resumes the agent loop.
    fn submit_question_answer(&mut self, id: &str, answer: String) {
        let trimmed = answer.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let _ = store::answer_pending_question(id, &trimmed);
        self.pending_question = None;
        self.question_custom_input.clear();
        if let Some(was_collapsed) = self.tasks_collapsed_before_question.take() {
            self.tasks_collapsed = was_collapsed;
        }
        if !self.engines.contains_key(id) {
            self.send_message(id.to_string(), trimmed);
        }
    }

    pub(super) fn bump_conversations_version(&mut self) {
        self.conversations_version = self.conversations_version.wrapping_add(1);
        self.cached_project_groups = None;
    }

    pub(super) fn invalidate_customize_cache(&mut self) {
        self.mcp_config_cache = None;
        self.plugins_folder_cache = None;
        self.extensions_folder_cache = None;
    }

    pub(super) fn cached_mcp_config(&mut self) -> crate::mcp::McpConfig {
        if let Some((at, ref cfg)) = self.mcp_config_cache {
            if at.elapsed() < Duration::from_secs(5) {
                return cfg.clone();
            }
        }
        let cfg = crate::mcp::McpConfig::load_with_plugins(&self.prefs.disabled_plugins);
        self.mcp_config_cache = Some((Instant::now(), cfg.clone()));
        cfg
    }

    pub(super) fn cached_installed_plugins(&mut self) -> Vec<String> {
        if let Some((at, ref list)) = self.plugins_folder_cache {
            if at.elapsed() < Duration::from_secs(5) {
                return list.clone();
            }
        }
        let list = store::installed_folder("plugins");
        self.plugins_folder_cache = Some((Instant::now(), list.clone()));
        list
    }

    pub(super) fn cached_installed_extensions(&mut self) -> Vec<String> {
        if let Some((at, ref list)) = self.extensions_folder_cache {
            if at.elapsed() < Duration::from_secs(5) {
                return list.clone();
            }
        }
        let list = store::installed_folder("extensions");
        self.extensions_folder_cache = Some((Instant::now(), list.clone()));
        list
    }

    pub(super) fn cancel_btw(&mut self) {
        if let Some(cancel) = self.btw_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.btw_gen = self.btw_gen.wrapping_add(1);
        self.btw_loading = false;
    }

    pub(super) fn stop_live_tts(&mut self) {
        if let Some(cancel) = self.live_tts_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.live_tts_gen = self.live_tts_gen.wrapping_add(1);
        self.live_tts_playing = false;
    }

    pub(super) fn stop_live_mode(&mut self) {
        self.live_cancel.store(true, Ordering::Relaxed);
        self.live_running = false;
        self.live_phase = crate::speech::LiveVoicePhase::Idle;
        self.live_audio_level = 0.0;
        self.stop_live_tts();
    }

    pub(super) fn spawn_revert_single_file(
        &mut self,
        conv_id: String,
        workspace: String,
        file_path: String,
        action_id: Option<String>,
    ) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let ws_opt = (!workspace.trim().is_empty()).then_some(workspace.as_str());
            let result = store::revert_single_file(
                &conv_id,
                ws_opt,
                &file_path,
                action_id.as_deref(),
            );
            deliver(&tx, &ctx, Msg::FileReverted { file_path, result });
        });
    }

    pub(super) fn spawn_fork_conversation(&mut self, conv_id: String, up_to_event_id: String) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = store::fork_conversation(&conv_id, &up_to_event_id);
            deliver(&tx, &ctx, Msg::ConversationForked(result));
        });
    }

    fn save_prefs(&mut self) {
        self.prefs.save();
        self.bump_conversations_version();
        self.invalidate_customize_cache();
    }

    /// Opens/closes the right side panel (Browser & Tools).
    ///
    /// `persist` records an explicit user choice so the panel reopens the way the user left
    /// it. Automatic openings (the AI using the browser) pass `false`: they show the panel
    /// for that moment without turning it into the new default.
    fn set_right_panel_open(&mut self, open: bool, persist: bool) {
        let was_open = self.context_open;
        self.context_open = open;
        if open && !was_open {
            self.right_panel_tab = RightPanelTab::Overview;
            self.right_tab_anim_start = Instant::now();
        }
        if persist && self.prefs.right_panel_open != open {
            self.prefs.right_panel_open = open;
            self.save_prefs();
        }
    }

    /// Draft-map key of the screen currently displayed (only screens owning a composer).
    fn current_draft_key(&self) -> Option<String> {
        match &self.screen {
            Screen::Conversation(id) => Some(id.clone()),
            Screen::Home => Some(HOME_DRAFT_KEY.to_string()),
            _ => None,
        }
    }

    /// Stores (or drops) one draft and flushes the map to disk.
    fn set_draft(&mut self, key: &str, text: String) {
        let changed = if text.trim().is_empty() {
            self.chat_drafts.remove(key).is_some()
        } else if self.chat_drafts.get(key) != Some(&text) {
            self.chat_drafts.insert(key.to_string(), text);
            true
        } else {
            false
        };
        if changed {
            store::save_chat_drafts(&self.chat_drafts);
        }
    }

    /// Saves the prompt currently typed on the active screen before leaving it, so an
    /// unsent prompt is never lost when opening Settings, History or another conversation.
    fn stash_current_draft(&mut self) {
        let Some(key) = self.current_draft_key() else {
            return;
        };
        let text = match &self.screen {
            Screen::Conversation(_) => self.chat_input.clone(),
            _ => self.composer.clone(),
        };
        self.set_draft(&key, text);
    }

    fn navigate_to(&mut self, next: Screen) {
        if self.screen != next {
            if next == Screen::Home && matches!(self.screen, Screen::Conversation(_)) {
                self.home_enter_from = self.last_composer_rect.map(|r| (r, Instant::now()));
            }
            self.screen_anim_start = Instant::now();
            self.stash_current_draft();
            self.nav_back.push(self.screen.clone());
            if self.nav_back.len() > 40 {
                self.nav_back.remove(0);
            }
            self.nav_forward.clear();
            self.screen = next;
        }
    }

    fn go_back(&mut self) {
        if let Some(prev) = self.nav_back.pop() {
            if prev == Screen::Home && matches!(self.screen, Screen::Conversation(_)) {
                self.home_enter_from = self.last_composer_rect.map(|r| (r, Instant::now()));
            }
            self.screen_anim_start = Instant::now();
            self.stash_current_draft();
            self.nav_forward.push(self.screen.clone());
            match prev {
                Screen::Conversation(id) => self.load_conversation_view(id),
                other => self.screen = other,
            }
        }
    }

    fn go_forward(&mut self) {
        if let Some(next) = self.nav_forward.pop() {
            if next == Screen::Home && matches!(self.screen, Screen::Conversation(_)) {
                self.home_enter_from = self.last_composer_rect.map(|r| (r, Instant::now()));
            }
            self.screen_anim_start = Instant::now();
            self.stash_current_draft();
            self.nav_back.push(self.screen.clone());
            match next {
                Screen::Conversation(id) => self.load_conversation_view(id),
                other => self.screen = other,
            }
        }
    }

    fn sync_workspaces(&mut self) {
        let mut seen = HashSet::new();
        let mut list = Vec::new();
        for path in &self.prefs.workspace_paths {
            let norm = crate::model::normalize_workspace_path(path);
            if norm.is_empty()
                || crate::model::is_internal_sandbox_workspace(&norm)
                || !seen.insert(norm.to_lowercase())
            {
                continue;
            }
            list.push(Workspace {
                id: norm.clone(),
                name: crate::model::workspace_label(&norm),
                path: norm,
                parent_path: None,
            });
        }
        for conv in &self.conversations {
            if let Some(norm) = conv.normalized_workspace() {
                if seen.insert(norm.to_lowercase()) {
                    list.push(Workspace {
                        id: norm.clone(),
                        name: crate::model::workspace_label(&norm),
                        path: norm,
                        parent_path: None,
                    });
                }
            }
        }
        list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.workspaces = list;
        self.bump_conversations_version();
    }

    fn add_project_folder(&mut self, raw_path: &str) {
        let norm = crate::model::normalize_workspace_path(raw_path);
        if norm.is_empty() {
            return;
        }
        self.prefs
            .workspace_paths
            .retain(|p| !crate::model::normalize_workspace_path(p).eq_ignore_ascii_case(&norm));
        self.prefs.workspace_paths.insert(0, norm);
        self.save_prefs();
        self.sync_workspaces();
    }

    /// Returns all local projects ordered from most recent to oldest:
    /// 1) `prefs.workspace_paths` in MRU order (with pinned projects prioritized if any),
    /// 2) registered GitHub local clones (`github.repos`),
    /// 3) conversation workspaces sorted by `updated_at` desc,
    /// 4) auto-discovered git repositories in `%APPDATA%\.MashFlow\projects` and sibling folders.
    pub(super) fn ordered_local_projects(&self) -> Vec<Workspace> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut push_path = |raw: &str| {
            let norm = crate::model::normalize_workspace_path(raw);
            if norm.is_empty()
                || crate::model::is_internal_sandbox_workspace(&norm)
                || !seen.insert(norm.to_lowercase())
            {
                return;
            }
            out.push(Workspace {
                id: norm.clone(),
                name: crate::model::workspace_label(&norm),
                path: norm,
                parent_path: None,
            });
        };
        for p in &self.prefs.pinned_projects {
            push_path(p);
        }
        for p in &self.prefs.workspace_paths {
            push_path(p);
        }
        for repo in &self.github.repos {
            if !repo.local_path.trim().is_empty()
                && std::path::Path::new(&repo.local_path).is_dir()
            {
                push_path(&repo.local_path);
            }
        }
        let mut conv_list = self.visible_conversations();
        conv_list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        for conv in conv_list {
            if let Some(norm) = conv.normalized_workspace() {
                push_path(&norm);
            }
        }
        // Auto-discover newly created local repositories in `%APPDATA%\.MashFlow\projects`
        // and sibling git repositories in parent folders of existing workspaces.
        let mut scan_roots: Vec<std::path::PathBuf> = Vec::new();
        let base_dir = crate::store::projects_dir();
        if base_dir.is_dir() {
            scan_roots.push(base_dir);
        }
        for p in self.prefs.workspace_paths.iter().take(3) {
            if let Some(parent) = std::path::Path::new(p).parent() {
                if parent.parent().is_some()
                    && parent.is_dir()
                    && !scan_roots.iter().any(|r| r == parent)
                {
                    scan_roots.push(parent.to_path_buf());
                }
            }
        }
        for root in scan_roots {
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten().take(40) {
                    let path = entry.path();
                    if path.is_dir() && path.join(".git").exists() {
                        push_path(&path.to_string_lossy());
                    }
                }
            }
        }
        out
    }

    fn open_project_menu(&mut self, pos: egui::Pos2, initial_submenu: Option<ProjectSubmenu>) {
        if self.project_menu_open.is_some() && initial_submenu.is_none() {
            self.project_menu_open = None;
            self.project_submenu = None;
            return;
        }
        self.project_menu_open = Some(pos);
        self.project_menu_just_opened = true;
        self.project_menu_search.clear();
        self.project_submenu = initial_submenu;
        self.project_submenu_search.clear();
        if crate::github::is_configured(&self.github) {
            let force_refresh = self.github_remotes.is_empty()
                || self.github_last_poll.elapsed() >= Duration::from_secs(3);
            self.ensure_github_repos_loaded_ex(force_refresh, true);
        }
    }

    pub(super) fn ensure_github_repos_loaded(&mut self, force: bool) {
        self.ensure_github_repos_loaded_ex(force, !force);
    }

    pub(super) fn ensure_github_repos_loaded_ex(&mut self, force: bool, silent: bool) {
        if !crate::github::is_configured(&self.github) || self.github_busy {
            return;
        }
        if !force && (self.github_repos_fetched_once || !self.github_remotes.is_empty()) {
            return;
        }
        self.github_repos_fetched_once = true;
        self.github_busy = true;
        self.github_fetch_silent = silent;
        self.github_last_poll = Instant::now();
        let settings = self.github.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = crate::github::list_all_repos(&settings);
            deliver(&tx, &ctx, Msg::GitHubRepos(result));
        });
    }

    pub(super) fn select_project_workspace(&mut self, path: Option<String>) {
        match path {
            Some(raw) => {
                let norm = crate::model::normalize_workspace_path(&raw);
                if norm.is_empty() {
                    return;
                }
                self.add_project_folder(&norm);
                self.collapsed_folders.remove(&norm.to_lowercase());
                self.workspace_pick = Some(norm.clone());
                self.selected_workspace = Some(Workspace {
                    id: norm.clone(),
                    name: crate::model::workspace_label(&norm),
                    path: norm.clone(),
                    parent_path: None,
                });
                if let Screen::Conversation(conv_id) = self.screen.clone() {
                    self.move_conversation_to_project(conv_id, Some(norm));
                }
            }
            None => {
                self.workspace_pick = None;
                self.selected_workspace = None;
                if let Screen::Conversation(conv_id) = self.screen.clone() {
                    self.move_conversation_to_project(conv_id, None);
                }
            }
        }
    }

    /// Finds a non-empty local project directory to seed an empty GitHub repository (such as `MyMasha/mashcraft`)
    /// when `/github pull`, `/github clone`, or `/github push` is invoked inside a conversation.
    fn find_source_workspace_for_github_sync(&self, target_repo_short: &str) -> Option<String> {
        let short_lower = target_repo_short.trim().to_ascii_lowercase();
        let is_valid_source = |p_str: &str| -> bool {
            let trimmed = p_str.trim();
            if trimmed.is_empty() {
                return false;
            }
            let p = std::path::Path::new(trimmed);
            if !p.is_dir() {
                return false;
            }
            let norm = crate::model::normalize_workspace_path(trimmed).to_ascii_lowercase();
            let base = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if (!short_lower.is_empty() && base == short_lower)
                || norm.contains("mashflow-projects")
                || norm.contains("\\.mashflow\\projects\\")
                || base == "mashflow"
            {
                return false;
            }
            crate::github::dir_has_project_files(p)
        };

        // 1. Current conversation or selected workspace if it has project files
        if let Some(cur) = self.current_project_dir() {
            if is_valid_source(&cur) {
                return Some(cur);
            }
        }

        // 2. Scan current conversation events (or recent conversations) for a local directory path
        //    such as `C:\Users\rawsq\Downloads\horizon-main`
        let extract_dir_from_text = |text: &str| -> Option<String> {
            for token in text.split(|c: char| {
                matches!(
                    c,
                    ' ' | '\t' | '\r' | '\n' | '`' | '"' | '\'' | '(' | ')' | '[' | ']' | '<' | '>' | ';' | ','
                )
            }) {
                let clean = token.trim_end_matches(['.', ':', '\\', '/']);
                let looks_like_abs_path = (clean.len() > 3
                    && clean.as_bytes().get(1) == Some(&b':')
                    && matches!(clean.as_bytes().get(2), Some(b'\\' | b'/')))
                    || clean.starts_with("/home/")
                    || clean.starts_with("/Users/");
                if looks_like_abs_path && is_valid_source(clean) {
                    return Some(clean.to_string());
                }
            }
            None
        };

        for ev in self.events.iter().rev() {
            if let Some(found) = extract_dir_from_text(&ev.text) {
                return Some(found);
            }
        }
        if let Screen::Conversation(ref conv_id) = self.screen {
            let disk_events = crate::store::load_events(conv_id);
            for ev in disk_events.iter().rev() {
                let raw = ev.to_string();
                if let Some(found) = extract_dir_from_text(&raw) {
                    return Some(found);
                }
            }
        }
        for conv in &self.conversations {
            if let Some(ws) = conv.normalized_workspace() {
                if is_valid_source(&ws) {
                    return Some(ws);
                }
            }
            for ev in crate::store::load_events(&conv.id).iter().rev().take(30) {
                let raw = ev.to_string();
                if let Some(found) = extract_dir_from_text(&raw) {
                    return Some(found);
                }
            }
        }

        // 3. Local projects list (`ordered_local_projects` / `self.workspaces`)
        for w in self.ordered_local_projects() {
            if is_valid_source(&w.path) {
                return Some(w.path);
            }
        }
        for w in &self.workspaces {
            if is_valid_source(&w.path) {
                return Some(w.path.clone());
            }
        }

        None
    }

    pub(super) fn select_or_clone_github_repo(&mut self, repo: crate::github::RemoteRepo) {
        let short_name = repo
            .full_name
            .split('/')
            .nth(1)
            .unwrap_or(&repo.full_name)
            .to_string();

        // Capture the conversation's source project directory BEFORE switching workspaces
        // so if the target GitHub repo is empty (e.g. `MyMasha/mashcraft`), we copy and push
        // the local project files into the GitHub repo!
        let source_ws = self.find_source_workspace_for_github_sync(&short_name);

        let existing_local: Option<String> = self
            .github
            .repos
            .iter()
            .find(|r| r.full_name.eq_ignore_ascii_case(&repo.full_name))
            .map(|r| crate::model::normalize_workspace_path(&r.local_path))
            .filter(|p| std::path::Path::new(p).is_dir())
            .or_else(|| {
                self.ordered_local_projects()
                    .into_iter()
                    .find(|w| {
                        w.name.eq_ignore_ascii_case(&short_name)
                            && std::path::Path::new(&w.path).is_dir()
                    })
                    .map(|w| w.path)
            })
            .or_else(|| {
                let p = crate::store::projects_dir().join(&short_name);
                p.is_dir().then(|| p.to_string_lossy().into_owned())
            });

        let existing_has_files = existing_local
            .as_deref()
            .is_some_and(|p| crate::github::dir_has_project_files(std::path::Path::new(p)));

        if let Some(ref path) = existing_local {
            if !self
                .github
                .repos
                .iter()
                .any(|r| r.full_name.eq_ignore_ascii_case(&repo.full_name))
            {
                let default_br = if repo.default_branch.trim().is_empty() {
                    "main".to_string()
                } else {
                    repo.default_branch.trim().to_string()
                };
                self.github.repos.push(crate::github::RepoConfig {
                    id: repo.full_name.clone(),
                    full_name: repo.full_name.clone(),
                    local_path: path.clone(),
                    default_branch: default_br.clone(),
                    branch: default_br,
                    auto_push: false,
                    author_name: String::new(),
                    author_email: String::new(),
                });
                let _ = crate::github::save_settings(&self.github);
            }
            if existing_has_files {
                self.select_project_workspace(Some(path.clone()));
            }
        }

        // Never abort on `self.github_busy` here: background repo list polling sets `github_busy = true`
        // while `/github` is open, and must never block an explicit `/github pull` or `/github clone`.
        self.github_busy = true;
        self.push_toast(
            Some(if existing_has_files {
                format!("GitHub Pull · {}", repo.full_name)
            } else if source_ws.is_some() {
                format!("GitHub Sync & Push · {}", repo.full_name)
            } else {
                format!("GitHub Clone · {}", repo.full_name)
            }),
            if existing_has_files {
                self.tr(
                    &format!("Pulling latest changes for {}…", repo.full_name),
                    &format!("Mise à jour locale (git pull) de {} en cours…", repo.full_name),
                )
            } else if let Some(ref src) = source_ws {
                self.tr(
                    &format!("Syncing local project from {src} and pushing to {}…", repo.full_name),
                    &format!(
                        "Synchronisation et envoi (git push) du code local ({src}) vers {}…",
                        repo.full_name
                    ),
                )
            } else {
                self.tr(
                    &format!("Cloning GitHub repository {}…", repo.full_name),
                    &format!(
                        "Clonage et synchronisation du dépôt {} dans .MashFlow/projects…",
                        repo.full_name
                    ),
                )
            },
            false,
            None,
        );
        let settings = self.github.clone();
        let full_name = repo.full_name.clone();
        let default_branch = repo.default_branch.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = crate::github::clone_or_open_repo_with_source(
                &settings,
                &full_name,
                &default_branch,
                source_ws.as_deref(),
            );
            deliver(&tx, &ctx, Msg::GitHubRepoCloned(res));
        });
    }

    pub(super) fn clone_github_url(&mut self, raw_url: &str) -> bool {
        let mut candidate = raw_url.trim().to_string();
        loop {
            let lower = candidate.to_ascii_lowercase();
            let mut stripped = false;
            for prefix in [
                "/github ",
                "/gh ",
                "/pull ",
                "/clone ",
                "/push ",
                "pull ",
                "clone ",
                "push ",
                "url ",
                "mes-repos ",
                "nos-repos ",
            ] {
                if lower.starts_with(prefix) {
                    candidate = candidate[prefix.len()..].trim().to_string();
                    stripped = true;
                    break;
                }
            }
            if !stripped {
                break;
            }
        }
        if !candidate.is_empty() && !candidate.contains('/') && !candidate.contains(':') {
            if let Some(found) = self
                .github_remotes
                .iter()
                .find(|r| {
                    r.full_name
                        .split('/')
                        .nth(1)
                        .unwrap_or(&r.full_name)
                        .eq_ignore_ascii_case(&candidate)
                })
                .cloned()
            {
                self.select_or_clone_github_repo(found);
                return true;
            }
            if let Some(cfg) = self.github.repos.iter().find(|r| {
                r.full_name
                    .split('/')
                    .nth(1)
                    .unwrap_or(&r.full_name)
                    .eq_ignore_ascii_case(&candidate)
            }) {
                candidate = cfg.full_name.clone();
            } else if !self.github.login.trim().is_empty() {
                candidate = format!("{}/{}", self.github.login.trim(), candidate);
            } else {
                candidate = format!("MyMasha/{candidate}");
            }
        }
        let norm = match crate::github::parse_repo_url(&candidate) {
            Ok(n) => n,
            Err(_) => {
                self.toast(
                    self.tr(
                        "Enter a valid GitHub URL or owner/repo (e.g. https://github.com/owner/repo).",
                        "Entrez une URL GitHub valide ou owner/repo (ex : https://github.com/owner/repo).",
                    ),
                    true,
                );
                return false;
            }
        };
        if let Some(existing_remote) = self
            .github_remotes
            .iter()
            .find(|r| r.full_name.eq_ignore_ascii_case(&norm))
            .cloned()
        {
            self.select_or_clone_github_repo(existing_remote);
            return true;
        }
        let owner = norm.split('/').next().unwrap_or_default().to_string();
        let repo = crate::github::RemoteRepo {
            full_name: norm,
            owner: owner.clone(),
            private: false,
            default_branch: "main".to_string(),
            description: String::new(),
            updated_at: String::new(),
            is_org: owner.eq_ignore_ascii_case("MyMasha"),
            can_push: true,
        };
        self.select_or_clone_github_repo(repo);
        true
    }

    pub(super) fn trigger_update_check(&mut self, manual: bool) {
        if self.updater_checking || self.updater_installing {
            return;
        }
        self.updater_checking = true;
        self.updater_error = None;
        self.updater_last_poll = Instant::now();
        let updater_cfg = self.updater.clone();
        let gh_cfg = self.github.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = crate::updater::check_for_update(&updater_cfg, &gh_cfg);
            deliver(&tx, &ctx, Msg::UpdateChecked { manual, result });
        });
    }

    pub(super) fn trigger_apply_update(&mut self) {
        if self.updater_installing {
            return;
        }
        let Some(info) = self.updater_last_check.clone() else {
            self.trigger_update_check(true);
            return;
        };
        self.updater_installing = true;
        self.updater_error = None;
        self.toast(
            self.tr(
                &format!(
                    "Downloading update {} from {}/{}…",
                    info.short_sha, info.repo, info.branch
                ),
                &format!(
                    "Téléchargement de la mise à jour {} depuis {}/{}…",
                    info.short_sha, info.repo, info.branch
                ),
            ),
            false,
        );
        let updater_cfg = self.updater.clone();
        let gh_cfg = self.github.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = crate::updater::download_and_apply_update(&info, updater_cfg, &gh_cfg);
            deliver(&tx, &ctx, Msg::UpdateApplied(result));
        });
    }

    pub(super) fn refresh_provider_models(&mut self, provider_id: &str, silent: bool) {
        let pid = provider_id.trim().to_string();
        if pid.is_empty() || self.fetching_models_for.contains(&pid) {
            return;
        }
        let mut api_key = if self.settings_provider == pid && !self.settings_api_key.trim().is_empty() {
            self.settings_api_key.trim().to_string()
        } else {
            self.llm
                .api_key_for(&pid)
                .or_else(|| self.settings_draft.api_key_for(&pid))
                .unwrap_or_default()
        };
        if api_key.is_empty() {
            if let Some((detected, _)) = crate::providers::try_detect_cli_or_env_token(&pid) {
                api_key = detected;
            }
        }
        let base_url = if self.settings_provider == pid && !self.settings_base_url.trim().is_empty() {
            crate::providers::normalize_custom_base_url(&self.settings_base_url)
        } else {
            self.llm.base_url_for(&pid)
        };
        self.fetching_models_for.insert(pid.clone());
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result =
                crate::llm::fetch_provider_models_with_limits(&pid, &base_url, &api_key);
            deliver(
                &tx,
                &ctx,
                Msg::ProviderModelsFetched {
                    provider_id: pid,
                    silent,
                    result,
                },
            );
        });
    }

    pub(super) fn trigger_connection_test(&mut self, provider_id: &str) {
        if self.testing_connection {
            return;
        }
        let pid = provider_id.trim().to_string();
        if pid.is_empty() {
            return;
        }
        let base_url = if self.settings_provider == pid && !self.settings_base_url.trim().is_empty() {
            crate::providers::normalize_custom_base_url(&self.settings_base_url)
        } else {
            self.llm.base_url_for(&pid)
        };
        let api_key = if self.settings_provider == pid && !self.settings_api_key.trim().is_empty() {
            self.settings_api_key.trim().to_string()
        } else {
            self.llm.api_key_for(&pid).unwrap_or_default()
        };
        let model = if self.settings_provider == pid && !self.settings_model.trim().is_empty() {
            self.settings_model.trim().to_string()
        } else {
            self.llm.model_for(&pid)
        };
        self.testing_connection = true;
        self.connection_status = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = crate::llm::test_connection(&base_url, &api_key, &model);
            deliver(&tx, &ctx, Msg::ConnectionTest(result));
        });
    }

    pub(super) fn trigger_provider_oauth(&mut self, provider_id: &str) {
        let pid = provider_id.trim().to_string();
        if pid.is_empty() {
            return;
        }
        if !crate::providers::supports_browser_oauth(&pid) {
            let (url, label) = crate::providers::provider_auth_url(&pid);
            crate::providers::open_browser_url(url);
            self.toast(
                format!("Ouverture de {label} dans votre navigateur…"),
                false,
            );
            return;
        }
        if self.oauth_in_progress_for.as_deref() == Some(pid.as_str()) {
            crate::providers::cancel_pending_oauth();
            self.oauth_in_progress_for = None;
            self.toast(
                self.tr("OAuth sign-in cancelled.", "Connexion OAuth annulée."),
                false,
            );
            return;
        }
        crate::providers::cancel_pending_oauth();
        self.oauth_in_progress_for = Some(pid.clone());
        let (_, label_fr) = crate::providers::provider_auth_url(&pid);
        self.toast(
            self.tr(
                &format!("Opening {label_fr} in your browser — complete sign-in to connect automatically…"),
                &format!("Ouverture de « {label_fr} » dans le navigateur — connectez-vous pour lier votre compte…"),
            ),
            false,
        );
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = crate::providers::start_browser_oauth_flow(&pid);
            deliver(
                &tx,
                &ctx,
                Msg::ProviderOAuthCompleted {
                    provider_id: pid,
                    result,
                },
            );
        });
    }

    pub(super) fn trigger_claude_code_exchange(&mut self, raw_code: &str) {
        let code = raw_code.trim().to_string();
        if code.is_empty() {
            return;
        }
        // UI-CODE-14: Prevent duplicate OAuth code exchange when both `changed()` and `lost_focus()` fire.
        if self.last_exchanged_claude_code.as_deref() == Some(code.as_str()) {
            return;
        }
        self.last_exchanged_claude_code = Some(code.clone());
        crate::providers::cancel_pending_oauth();
        self.oauth_in_progress_for = Some("claude".to_string());
        self.toast(
            self.tr(
                "Exchanging Claude OAuth code…",
                "Échange du code OAuth Claude en cours…",
            ),
            false,
        );
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = crate::providers::exchange_claude_oauth_code(&code);
            deliver(
                &tx,
                &ctx,
                Msg::ProviderOAuthCompleted {
                    provider_id: "claude".to_string(),
                    result,
                },
            );
        });
    }

    /// PERF-07: Offloads all blocking cold-start disk I/O (legacy migration, conversation list,
    /// model backfill, crash-recovery preparation) to a background thread so Frame 1 renders in < 100 ms.
    fn start_initial(&mut self) {
        self.loading = true;
        self.backend = Backend::Connecting;

        // Spawn network preloads immediately in parallel without waiting on disk scan
        if self.updater.auto_check {
            self.trigger_update_check(false);
        }
        {
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let res = crate::llm::fetch_public_catalog_all_providers();
                deliver(&tx, &ctx, Msg::PublicCatalogFetched(res));
            });
        }
        let active_p = self.llm.active.clone();
        self.refresh_provider_models(&active_p, true);
        for p in crate::providers::PROVIDERS {
            if p.id != active_p && self.llm.api_key_for(p.id).is_some() {
                self.refresh_provider_models(p.id, true);
            }
        }
        if crate::github::is_configured(&self.github) {
            self.ensure_github_repos_loaded(false);
        }

        let default_spec = self
            .llm
            .format_conversation_model_spec(&self.llm.active, &self.llm.model());
        let github_configured = crate::github::is_configured(&self.github);
        let github_repos = self.github.repos.clone();
        let should_resume = self.screenshot_path.is_none()
            && self.prefs.auto_resume_interrupted
            && (self.llm.api_key().is_some() || crate::providers::is_local_provider(&self.llm.active));
        let prefs_snapshot = self.prefs.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();

        std::thread::spawn(move || {
            store::ensure_initialized();
            crate::updater::cleanup_old_exe_backups();
            let chat_drafts = store::load_chat_drafts();
            let mut conversations = crate::store::list_conversations();
            for conv in &mut conversations {
                if conv
                    .llm_model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .is_none()
                {
                    conv.llm_model = Some(default_spec.clone());
                    let _ = crate::store::set_conversation_model(&conv.id, &default_spec);
                }
            }
            let migrated_conversations = crate::store::take_migrated_conversations();
            let empty_github_repos: Vec<(String, String)> = if github_configured {
                github_repos
                    .iter()
                    .filter(|r| {
                        let p = std::path::Path::new(&r.local_path);
                        p.is_dir() && !crate::github::dir_has_project_files(p)
                    })
                    .map(|r| (r.full_name.clone(), r.default_branch.clone()))
                    .collect()
            } else {
                Vec::new()
            };
            let mut crash_recovery_ready: Vec<(String, String, Option<String>)> = Vec::new();
            if should_resume {
                let mut interrupted: Vec<(String, String, Option<String>, String)> = conversations
                    .iter()
                    .filter(|c| {
                        matches!(
                            c.execution_status.as_deref(),
                            Some("running" | "interrupted")
                        )
                    })
                    .map(|c| {
                        (
                            c.id.clone(),
                            c.title.clone(),
                            c.normalized_workspace(),
                            c.updated_at.clone(),
                        )
                    })
                    .collect();
                interrupted.sort_by(|a, b| b.3.cmp(&a.3));
                for (id, title, ws_opt, _) in interrupted {
                    if engine::prepare_crash_recovery(&id, &prefs_snapshot).unwrap_or(false) {
                        crash_recovery_ready.push((id, title, ws_opt));
                    }
                }
            }
            deliver(
                &tx,
                &ctx,
                Msg::InitialStateLoaded(Box::new(InitialStatePayload {
                    conversations,
                    chat_drafts,
                    migrated_conversations,
                    empty_github_repos,
                    crash_recovery_ready,
                })),
            );
        });
    }

    fn apply_initial_state(&mut self, payload: InitialStatePayload) {
        self.conversations = payload.conversations;
        for (k, v) in payload.chat_drafts {
            if k == HOME_DRAFT_KEY {
                if self.composer.is_empty() {
                    self.composer = v;
                }
            } else {
                self.chat_drafts.entry(k).or_insert(v);
            }
        }
        self.sync_workspaces();
        if self.selected_workspace.is_none() {
            self.selected_workspace = self
                .ordered_local_projects()
                .into_iter()
                .find(|w| std::path::Path::new(&w.path).is_dir());
        }
        if crate::github::is_configured(&self.github) {
            for (full_name, branch) in payload.empty_github_repos {
                let owner = full_name
                    .split('/')
                    .next()
                    .unwrap_or_default()
                    .to_string();
                let is_org = owner.eq_ignore_ascii_case("MyMasha")
                    || (!self.github.login.trim().is_empty()
                        && !owner.eq_ignore_ascii_case(self.github.login.trim()));
                self.select_or_clone_github_repo(crate::github::RemoteRepo {
                    full_name,
                    owner,
                    default_branch: branch,
                    private: false,
                    is_org,
                    can_push: true,
                    description: String::new(),
                    updated_at: String::new(),
                });
            }
        }
        self.backend = Backend::Local;
        self.loading = false;
        if payload.migrated_conversations > 0 {
            let recovered = payload.migrated_conversations;
            self.toast(
                self.tr(
                    &format!("{recovered} conversation(s) restored from the previous version."),
                    &format!("{recovered} conversation(s) restaurée(s) depuis l'ancienne version."),
                ),
                false,
            );
        }
        if self.llm.api_key().is_none()
            && !crate::providers::is_local_provider(&self.llm.active)
            && !self.prefs.onboarding_dismissed
            && self.screenshot_path.is_none()
        {
            self.welcome_modal_open = true;
            self.settings_draft = self.llm.clone();
            self.settings_provider = self.llm.active.clone();
            let entry = self.settings_draft.entry_mut(&self.llm.active.clone()).clone();
            self.settings_api_key = entry.api_key;
            self.settings_model = entry.model;
            self.settings_base_url = entry.base_url;
        }
        if let Some(id) = self.debug_open_conversation.take() {
            if self.conversations.iter().any(|c| c.id == id) {
                self.show_conversation(id);
            }
        }
        if self.screenshot_path.is_none() && !payload.crash_recovery_ready.is_empty() {
            self.spawn_prepared_crash_recovery(payload.crash_recovery_ready);
        }
    }

    /// Spawns engine loops for conversations already prepared by `prepare_crash_recovery` on the init worker.
    fn spawn_prepared_crash_recovery(&mut self, ready: Vec<(String, String, Option<String>)>) {
        let mut first_resumed: Option<(String, String)> = None;
        for (id, title, ws_opt) in ready {
            if self.engines.contains_key(&id) {
                continue;
            }
            let workspace = ws_opt
                .map(std::path::PathBuf::from)
                .filter(|path| path.is_dir())
                .unwrap_or_else(|| store::vm_sandbox_dir(&id));
            let cancel = Arc::new(AtomicBool::new(false));
            self.engines.insert(id.clone(), cancel.clone());
            if let Some(conversation) = self.conversations.iter_mut().find(|c| c.id == id) {
                conversation.execution_status = Some("running".into());
            }
            let conv_llm = self.llm_for_conversation(&id);
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            engine::spawn_with_prefs(
                id.clone(),
                workspace,
                conv_llm,
                self.prefs.clone(),
                cancel,
                move |msg| {
                    deliver(&tx, &ctx, Msg::Engine(msg));
                },
            );
            if first_resumed.is_none() {
                first_resumed = Some((id, title));
            }
        }
        if let Some((id, title)) = first_resumed {
            if matches!(self.screen, Screen::Home) {
                self.show_conversation(id);
            }
            let msg = self.tr(
                &format!("Auto-resumed after close/crash: {title}"),
                &format!("Reprise auto après fermeture/crash : {title}"),
            );
            self.toast(msg, false);
        }
    }

    fn current_conversation(&self) -> Option<&Conversation> {
        match &self.screen {
            Screen::Conversation(id) => self.conversations.iter().find(|c| &c.id == id),
            _ => None,
        }
    }

    /// Returns `(provider_id, model_id)` scoped to the currently open conversation (or Home draft),
    /// without coupling different conversations together.
    pub(super) fn active_conversation_provider_and_model(&self) -> (String, String) {
        match &self.screen {
            Screen::Conversation(id) => {
                if let Some(spec) = self
                    .conversations
                    .iter()
                    .find(|c| &c.id == id)
                    .and_then(|c| c.llm_model.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    return self.llm.resolve_provider_and_model(spec);
                }
                (self.llm.active.clone(), self.llm.model())
            }
            Screen::Home => {
                if let Some((ref p, ref m)) = self.home_draft_model {
                    return (p.clone(), m.clone());
                }
                (self.llm.active.clone(), self.llm.model())
            }
            _ => (self.llm.active.clone(), self.llm.model()),
        }
    }

    /// Builds an `LlmConfig` scoped to the given conversation's own `llm_model`.
    pub(super) fn llm_for_conversation(&self, conv_id: &str) -> LlmConfig {
        let conv_model = self
            .conversations
            .iter()
            .find(|c| c.id == conv_id)
            .and_then(|c| c.llm_model.clone())
            .or_else(|| store::read_conversation(conv_id).and_then(|c| c.llm_model));
        self.llm.with_conversation_model(conv_model.as_deref())
    }

    pub(super) fn send_subagent_chat(&mut self, conv_id: String, sub_id: String) {
        let prompt = self.subagent_input.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        self.subagent_input.clear();
        let ws_opt = self
            .conversations
            .iter()
            .find(|c| c.id == conv_id || c.id == sub_id)
            .and_then(|c| c.normalized_workspace());
        let workspace = ws_opt
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| store::vm_sandbox_dir(&conv_id));
        let cancel = Arc::new(AtomicBool::new(false));
        self.engines.insert(sub_id.clone(), cancel.clone());
        let conv_llm = self.llm_for_conversation(&conv_id);
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        engine::spawn_subagent_followup(
            conv_id,
            sub_id,
            prompt,
            workspace,
            conv_llm,
            self.prefs.clone(),
            cancel,
            move |msg| {
                deliver(&tx, &ctx, Msg::Engine(msg));
            },
        );
    }

    fn model_name(&self) -> Option<String> {
        Some(self.active_conversation_provider_and_model().1)
    }

    /// UI-CODE-09: Returns true if a new conversation may be created (not already creating and
    /// outside the 400 ms anti-spam cooldown window).
    pub(crate) fn can_create_conversation(
        is_creating: bool,
        last_created: Option<Instant>,
        now: Instant,
    ) -> bool {
        if is_creating {
            return false;
        }
        if let Some(prev) = last_created {
            if now.saturating_duration_since(prev) < Duration::from_millis(400) {
                return false;
            }
        }
        true
    }

    fn create_conversation(&mut self, query: Option<String>, working_dir: Option<String>) {
        let now = Instant::now();
        if !Self::can_create_conversation(self.is_creating, self.last_conversation_created_at, now)
        {
            return;
        }
        self.is_creating = true;
        self.last_conversation_created_at = Some(now);
        let working_dir = working_dir
            .map(|w| crate::model::normalize_workspace_path(&w))
            .filter(|w| !w.is_empty());
        if let Some(ref dir) = working_dir {
            self.add_project_folder(dir);
        }
        let text = query.unwrap_or_default();
        let clean_title: String = text
            .lines()
            .find(|l| !l.trim().is_empty() && !l.trim().starts_with("[Image:"))
            .map(|l| l.trim().chars().take(60).collect())
            .unwrap_or_default();
        let title: String = if clean_title.is_empty() {
            if text.contains("[Image:") {
                "Image".into()
            } else {
                "New Conversation".into()
            }
        } else {
            clean_title
        };
        match store::create_conversation(&title, working_dir.as_deref()) {
            Ok(mut conversation) => {
                let (conv_prov, conv_model) = self
                    .home_draft_model
                    .take()
                    .unwrap_or_else(|| (self.llm.active.clone(), self.llm.model()));
                let model_spec = self.llm.format_conversation_model_spec(&conv_prov, &conv_model);
                conversation.llm_model = Some(model_spec.clone());
                let id = conversation.id.clone();
                let _ = store::set_conversation_model(&id, &model_spec);
                self.conversations.insert(0, conversation);
                self.sync_workspaces();
                self.composer.clear();
                self.show_conversation(id.clone());
                if !text.trim().is_empty() {
                    self.send_message(id, text);
                }
            }
            Err(error) => self.toast(error.to_string(), true),
        }
        self.is_creating = false;
    }

    /// Runs a composer "+" menu choice outside of the menu's paint closure.
    ///
    /// Native dialogs (`rfd`/COM) pump their own message loop: triggering them while the menu
    /// is being painted made the popup swallow the pending press, so "Add folder for the agent"
    /// looked completely dead. The choice is now stored for the next frame and executed here.
    fn run_composer_menu_action(&mut self, ctx: &egui::Context) {
        let Some(action) = self.composer_menu_action.take() else {
            return;
        };
        match action {
            ComposerMenuAction::AttachFiles => self.attach_file(),
            ComposerMenuAction::AddFolder => {
                // The Explorer window is opened on a worker thread: calling the blocking
                // dialog from inside `update()` deadlocked the winit message loop, so the
                // picker never showed up and the button looked dead.
                self.open_folder_picker(ctx, FolderPickTarget::AgentShare);
            }
        }
    }

    /// Opens the native "select a folder" window without blocking the UI.
    ///
    /// The result is collected by `poll_folder_picker` on a later frame.
    pub(super) fn open_folder_picker(&mut self, ctx: &egui::Context, target: FolderPickTarget) {
        if self.folder_pick.is_some() {
            return;
        }
        let title = match target {
            FolderPickTarget::AgentShare => self.tr(
                "Choose a folder to share with the agent",
                "Choisir un dossier à partager avec l'agent",
            ),
            FolderPickTarget::GitHubRepoLocalPath => self.tr(
                "Choose a local folder for the GitHub repository",
                "Choisir le dossier local du dépôt GitHub",
            ),
            FolderPickTarget::Workspace => self.tr("Choose a folder", "Choisir un dossier"),
        };
        // Hand the focus back to the app first so the picker opens above it instead of
        // being hidden behind a window the OS still considers "modal".
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.folder_pick_target = target;
        self.folder_pick = Some(crate::folder_picker::FolderPicker::spawn(title));
        ctx.request_repaint();
    }

    /// Collects the result of a background folder picker.
    fn poll_folder_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = self.folder_pick.as_ref() else {
            return;
        };
        let Some(result) = picker.poll() else {
            // Still open: keep repainting so the click is handled as soon as the user is done.
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
            return;
        };
        self.folder_pick = None;
        let target = self.folder_pick_target;
        match result {
            Some(path) if std::path::Path::new(&path).is_dir() => {
                let path = std::path::PathBuf::from(path);
                match target {
                    FolderPickTarget::AgentShare => {
                        self.add_folder_to_conversation(path);
                    }
                    FolderPickTarget::GitHubRepoLocalPath => {
                        let norm = crate::model::normalize_workspace_path(&path.to_string_lossy());
                        self.github_local_path = norm;
                    }
                    FolderPickTarget::Workspace => {
                        let norm = crate::model::normalize_workspace_path(&path.to_string_lossy());
                        self.add_project_folder(&norm);
                        self.workspace_pick = Some(norm.clone());
                        self.selected_workspace = Some(Workspace {
                            id: norm.clone(),
                            name: crate::model::workspace_label(&norm),
                            path: norm,
                            parent_path: None,
                        });
                    }
                }
            }
            Some(other) => {
                // The picker returned something unusable: keep it as a pre-filled suggestion.
                self.folder_path_dialog = Some(other);
                self.toast(
                    self.tr(
                        "That path is not a folder. Pick another one.",
                        "Ce chemin n'est pas un dossier. Choisissez-en un autre.",
                    ),
                    true,
                );
            }
            // Cancelled, or the native dialog is unavailable: always offer the manual entry
            // so the feature can never be a dead end.
            None => {
                if target == FolderPickTarget::AgentShare {
                    self.folder_path_dialog = Some(String::new());
                }
            }
        }
        ctx.request_repaint();
    }

    fn move_conversation_to_project(&mut self, id: String, workspace: Option<String>) {
        let norm = workspace
            .map(|w| crate::model::normalize_workspace_path(&w))
            .filter(|w| !w.is_empty());
        if let Some(ref dir) = norm {
            self.add_project_folder(dir);
            self.collapsed_folders.remove(&dir.to_lowercase());
        }
        match store::set_conversation_workspace(&id, norm.as_deref()) {
            Ok(()) => {
                let now_ts = store::now_utc();
                for conv in &mut self.conversations {
                    if conv.id == id || conv.parent_id.as_deref() == Some(id.as_str()) {
                        conv.selected_workspace = norm.clone();
                        conv.workspace_working_dir = norm.clone();
                        conv.selected_repository = norm.clone();
                        if conv.id == id {
                            conv.updated_at = now_ts.clone();
                        }
                    }
                }
                self.sync_workspaces();

                let updated_extra = store::read_extra_folders(&id);
                let updated_reqs = store::read_folder_requests(&id);
                let is_active = match &self.screen {
                    Screen::Conversation(cur) => {
                        cur == &id
                            || self.conversations.iter().any(|c| {
                                &c.id == cur && c.parent_id.as_deref() == Some(id.as_str())
                            })
                    }
                    _ => false,
                };
                if is_active {
                    self.selected_workspace = norm.as_ref().and_then(|p| {
                        self.workspaces
                            .iter()
                            .find(|w| w.path.eq_ignore_ascii_case(p))
                            .cloned()
                    });
                    self.extra_folders = updated_extra.clone();
                    self.folder_requests = updated_reqs;
                    self.explorer_last_workspace = None;
                    self.explorer_current_dir.clear();
                    self.expanded_explorer_dirs.clear();
                    self.explorer_preview = None;
                    self.explorer_error = None;
                    self.refresh_git();
                    self.invalidate_context_tokens();
                }

                let ws_path_buf = norm.as_ref().map(std::path::PathBuf::from);
                let skill_count = crate::skills::load_dynamic(
                    ws_path_buf.as_deref(),
                    &updated_extra,
                    &self.prefs.disabled_skills,
                    &self.prefs.disabled_plugins,
                )
                .len();
                let mcp_count = crate::mcp::McpConfig::load_with_workspace(
                    &self.prefs.disabled_plugins,
                    ws_path_buf.as_deref(),
                )
                .enabled_servers()
                .count();

                if let Some(ref dir) = norm {
                    let label = crate::model::workspace_label(dir);
                    self.toast(
                        self.tr(
                            &format!(
                                "Moved to \"{label}\" · Permissions, {skill_count} skills & {mcp_count} MCP synced."
                            ),
                            &format!(
                                "Déplacée vers « {label} » · Autorisations, {skill_count} skills & {mcp_count} MCP mis à jour."
                            ),
                        ),
                        false,
                    );
                } else {
                    self.toast(
                        self.tr(
                            "Removed from project · Permissions & skills updated.",
                            "Retirée du projet · Autorisations & skills mis à jour.",
                        ),
                        false,
                    );
                }
            }
            Err(error) => self.toast(error.to_string(), true),
        }
    }

    fn delete(&mut self, id: String) {
        if let Some(cancel) = self.engines.remove(&id) {
            cancel.store(true, Ordering::Relaxed);
        }
        self.pending_messages.remove(&id);
        self.stream_texts.remove(&id);
        self.stream_reasonings.remove(&id);
        self.chat_drafts.remove(&id);
        store::save_chat_drafts(&self.chat_drafts);
        match store::delete_conversation(&id) {
            Ok(()) => {
                self.conversations.retain(|c| c.id != id);
                self.sync_workspaces();
                if matches!(&self.screen, Screen::Conversation(current) if current == &id) {
                    self.navigate_to(Screen::Home);
                }
            }
            Err(error) => self.toast(error.to_string(), true),
        }
    }

    fn rename(&mut self, id: String, title: String) {
        if title.trim().is_empty() {
            return;
        }
        match store::rename_conversation(&id, title.trim()) {
            Ok(()) => {
                if let Some(conversation) = self.conversations.iter_mut().find(|c| c.id == id) {
                    conversation.title = title.trim().to_string();
                }
                self.bump_conversations_version();
            }
            Err(error) => self.toast(error.to_string(), true),
        }
    }

    fn pause(&mut self, id: String) {
        if let Some(cancel) = self.engines.remove(&id) {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(partial) = self.stream_texts.remove(&id) {
            if !partial.trim().is_empty() {
                let _ = store::append_event(
                    &id,
                    json!({
                        "kind": "MessageEvent",
                        "source": "agent",
                        "llm_message": {"role": "assistant", "content": [{"type": "text", "text": partial}]},
                    }),
                );
            }
        }
        self.stream_reasonings.remove(&id);
        self.stream_started_at.remove(&id);
        self.stream_char_counts.remove(&id);
        self.stream_text_chars.remove(&id);
        self.stream_reasoning_chars.remove(&id);
        if matches!(&self.screen, Screen::Conversation(curr) if curr == &id) {
            self.stream_text.clear();
            self.stream_reasoning.clear();
        }
        store::set_status(&id, "paused");
        if let Some(conversation) = self.conversations.iter_mut().find(|c| c.id == id) {
            conversation.execution_status = Some("paused".into());
        }
        self.bump_conversations_version();
        self.pull_new_events(&id);
    }

    fn load_older_events(&mut self, id: &str) {
        const PAGE: usize = 600;
        if self.events_offset == 0 {
            return;
        }
        let start = self.events_offset.saturating_sub(PAGE);
        let raw = store::load_events_range(id, start, self.events_offset);
        self.events_offset = start;
        let mut older = crate::model::parse_chat_events_raw(raw);
        older.extend(std::mem::take(&mut self.events));
        crate::model::pair_action_observations(&mut older);
        self.events = older;
        self.events_obs_count = 0;
        self.invalidate_context_tokens();
    }
    fn load_conversation_view(&mut self, id: String) {
        let previous = self.screen.clone();
        let same_conversation = matches!(&previous, Screen::Conversation(prev) if prev == &id);
        if !same_conversation {
            self.event_heights.clear();
            self.screen_anim_start = Instant::now();
            if previous == Screen::Home {
                self.composer_morph_from = self.last_composer_rect.map(|r| (r, Instant::now()));
            } else {
                self.composer_morph_from = None;
            }
            // Preserve the prompt typed on the screen we are leaving before switching.
            match &previous {
                Screen::Conversation(prev) => {
                    let draft = self.chat_input.clone();
                    self.set_draft(prev, draft);
                }
                Screen::Home => {
                    let draft = self.composer.clone();
                    self.set_draft(HOME_DRAFT_KEY, draft);
                }
                _ => {}
            }
        }
        self.screen = Screen::Conversation(id.clone());
        const PAGE: usize = 600;
        let total = store::count_events(&id);
        let start = total.saturating_sub(PAGE);
        let raw = store::load_events_range(&id, start, total);
        self.raw_loaded = total;
        self.events_offset = start;
        self.scroll_anchor = None;
        self.scroll_anchor_active = false;
        self.events = parse_chat_events(raw);
        if previous == Screen::Home && self.events.len() <= 2 {
            let now = Instant::now();
            for ev in &self.events {
                self.event_spawn_times.entry(ev.id.clone()).or_insert(now);
            }
        }
        self.events_obs_count = 0;
        self.usage = store::read_usage(&id);
        self.tasks = store::read_tasks(&id);
        if !same_conversation {
            self.pending_question = None;
            self.tasks_collapsed_before_question = None;
            self.question_custom_input.clear();
        }
        self.sync_pending_question(&id);
        self.folder_requests = store::read_folder_requests(&id);
        self.extra_folders = store::read_extra_folders(&id);
        self.events_for = Some(id.clone());
        self.events_error = None;
        self.stream_text = self.stream_texts.get(&id).cloned().unwrap_or_default();
        self.stream_reasoning = self.stream_reasonings.get(&id).cloned().unwrap_or_default();
        if !same_conversation {
            // Restore the unsent prompt of this conversation instead of wiping it.
            self.chat_input = self.chat_drafts.get(&id).cloned().unwrap_or_default();
        }
        self.invalidate_context_tokens();
        self.sending = false;
        if std::env::var("AGENT_CANVAS_OPEN_CONTEXT").as_deref() == Ok("1") {
            self.set_right_panel_open(true, false);
        }
        if std::env::var("AGENT_CANVAS_OPEN_GIT").as_deref() == Ok("1") {
            self.git_open = true;
            self.refresh_git();
        }
    }

    fn show_conversation(&mut self, id: String) {
        let next = Screen::Conversation(id.clone());
        if self.screen != next {
            self.nav_back.push(self.screen.clone());
            if self.nav_back.len() > 40 {
                self.nav_back.remove(0);
            }
            self.nav_forward.clear();
        }
        self.load_conversation_view(id);
    }

    /// Appends events written since the last read and refreshes list metadata.
    fn pull_new_events(&mut self, id: &str) {
        if matches!(&self.screen, Screen::Conversation(current) if current == id) {
            // `raw_loaded` is a *file index*, and it desynchronises for good as soon as an event
            // file is removed or a partially written one is skipped — after a Stop the counter
            // could sit above the real file count, so every later event was skipped and the new
            // prompt/reply stayed invisible until the app was restarted.
            let total = store::count_events(id);
            if total < self.raw_loaded {
                let start = total.saturating_sub(600);
                let raw = store::load_events_range(id, start, total);
                self.raw_loaded = total;
                self.events_offset = start;
                self.events = parse_chat_events(raw);
                self.events_obs_count = 0;
                self.invalidate_context_tokens();
            } else {
                let new = store::load_events_from(id, self.raw_loaded);
                // Always resync the index on the real file count, even when nothing could be read
                // (a partially written file must not freeze the tail of the conversation).
                self.raw_loaded = total;
                if !new.is_empty() {
                    let parsed = crate::model::parse_chat_events_raw(new);
                    let now = Instant::now();
                    for ev in &parsed {
                        self.event_spawn_times.entry(ev.id.clone()).or_insert(now);
                    }
                    self.events.extend(parsed);
                    if self.events.len() > 1_000 {
                        let drop_n = self.events.len() - 1_000;
                        self.events.drain(0..drop_n);
                        self.events_offset += drop_n;
                    }
                    if self.event_spawn_times.len() > 1_200 {
                        self.event_spawn_times.clear();
                    }

                    // Pair any newly arrived Observation events into their corresponding Action cards.
                    if self
                        .events
                        .iter()
                        .any(|event| event.kind == ChatKind::Observation)
                    {
                        crate::model::pair_action_observations(&mut self.events);
                    }
                    self.events_obs_count = 0;
                    self.invalidate_context_tokens();
                }
            }
            self.usage = store::read_usage(id);
            self.tasks = store::read_tasks(id);
            self.sync_pending_question(id);
            self.folder_requests = store::read_folder_requests(id);
            self.extra_folders = store::read_extra_folders(id);
        }
        if let Some(fresh) = store::read_conversation(id) {
            if let Some(conversation) = self.conversations.iter_mut().find(|c| c.id == id) {
                conversation.execution_status = fresh.execution_status;
                conversation.updated_at = fresh.updated_at;
                conversation.title = fresh.title;
                conversation.parent_id = fresh.parent_id;
            } else {
                self.conversations.insert(0, fresh);
            }
            self.bump_conversations_version();
        }
    }

    pub(super) fn toggle_speech(&mut self, is_home: bool) {
        if self.listening {
            self.speech_cancel.store(true, Ordering::Relaxed);
            return;
        }
        self.listening = true;
        self.listening_home = is_home;
        self.speech_base_text = if is_home {
            self.composer.clone()
        } else {
            self.chat_input.clone()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.speech_cancel = cancel.clone();
        let lang = self.tr("en", "fr");
        let llm_cfg = self.llm.clone();
        let stt_model = if self.prefs.live_stt_model.trim().is_empty() {
            "kyutai/stt-1b-en_fr".to_string()
        } else {
            self.prefs.live_stt_model.trim().to_string()
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.toast(
            self.tr(
                &format!("🎙️ Listening ({stt_model})... Speak now (click Mic again to transcribe)."),
                &format!("🎙️ Écoute en cours ({stt_model})... Parlez maintenant (cliquez sur le micro pour transcrire)."),
            ),
            false,
        );
        std::thread::spawn(move || {
            crate::speech::listen_streaming_with_model(
                cancel,
                &stt_model,
                &lang,
                Some(llm_cfg),
                move |update| {
                    deliver(&tx, &ctx, Msg::Speech(update));
                },
            );
        });
    }

    pub(super) fn open_live_mode(&mut self, auto_start: bool) {
        self.live_mode_open = true;
        if auto_start && !self.live_running {
            self.start_live_session();
        }
    }

    pub(super) fn active_live_workspace(&self) -> Option<std::path::PathBuf> {
        if let Screen::Conversation(ref id) = self.screen {
            if let Some(conv) = self.conversations.iter().find(|c| &c.id == id) {
                if let Some(ws) = conv.normalized_workspace() {
                    let p = std::path::PathBuf::from(ws);
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
        }
        if let Some(ref ws) = self.selected_workspace {
            if !ws.path.trim().is_empty() {
                let p = std::path::PathBuf::from(ws.path.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
    }

    pub(super) fn start_live_session(&mut self) {
        if self.live_running {
            return;
        }
        if self.listening {
            self.speech_cancel.store(true, Ordering::Relaxed);
            self.listening = false;
        }
        self.live_running = true;
        self.live_error = None;
        self.live_phase = crate::speech::LiveVoicePhase::Listening;
        let cancel = Arc::new(AtomicBool::new(false));
        let skip = Arc::new(AtomicBool::new(false));
        self.live_cancel = cancel.clone();
        self.live_skip_turn = skip.clone();

        let history: Vec<(String, String)> = self
            .live_turns
            .iter()
            .map(|t| (t.user_text.clone(), t.reply.clone()))
            .collect();
        let cfg = crate::speech::LiveVoiceConfig {
            voice_model: if self.prefs.live_voice_model.trim().is_empty() {
                "gradium/phonon-40m-multilingual".to_string()
            } else {
                self.prefs.live_voice_model.trim().to_string()
            },
            stt_model: if self.prefs.live_stt_model.trim().is_empty() {
                "kyutai/stt-1b-en_fr".to_string()
            } else {
                self.prefs.live_stt_model.trim().to_string()
            },
            reasoning_model: if self.prefs.live_reasoning_model.trim().is_empty() {
                "LiquidAI/LFM3-1.7B".to_string()
            } else {
                self.prefs.live_reasoning_model.trim().to_string()
            },
            continuous_loop: self.prefs.live_continuous_loop,
            lang: self.tr("en", "fr"),
            llm: self.llm.clone(),
            initial_history: history,
            workspace_dir: self.active_live_workspace(),
        };

        let tx = self.tx.clone();
        let ctx = self.ctx.clone();

        std::thread::spawn(move || {
            crate::speech::run_live_voice_session(cfg, cancel, skip, move |event| {
                deliver(&tx, &ctx, Msg::LiveVoice(event));
            });
        });
    }

    pub(super) fn stop_live_session(&mut self) {
        self.live_cancel.store(true, Ordering::Relaxed);
        self.live_skip_turn.store(true, Ordering::Relaxed);
        self.live_running = false;
        self.live_phase = crate::speech::LiveVoicePhase::Idle;
        self.live_audio_level = 0.0;
    }

    pub(super) fn send_live_text_turn(&mut self) {
        let user_text = self.live_text_input.trim().to_string();
        if user_text.is_empty() {
            return;
        }
        self.live_text_input.clear();
        if self.live_running {
            self.stop_live_session();
        }
        self.live_running = true;
        self.live_error = None;
        self.live_pending_user = Some(user_text.clone());
        self.live_phase = crate::speech::LiveVoicePhase::Reasoning;

        let cancel = Arc::new(AtomicBool::new(false));
        let skip = Arc::new(AtomicBool::new(false));
        self.live_cancel = cancel.clone();
        self.live_skip_turn = skip.clone();

        let voice_model = if self.prefs.live_voice_model.trim().is_empty() {
            "gradium/phonon-40m-multilingual".to_string()
        } else {
            self.prefs.live_voice_model.trim().to_string()
        };
        let reasoning_model = if self.prefs.live_reasoning_model.trim().is_empty() {
            "LiquidAI/LFM3-1.7B".to_string()
        } else {
            self.prefs.live_reasoning_model.trim().to_string()
        };
        let lang = self.tr("en", "fr");
        let history: Vec<(String, String)> = self
            .live_turns
            .iter()
            .map(|t| (t.user_text.clone(), t.reply.clone()))
            .collect();
        let workspace_dir = self.active_live_workspace();
        let llm_cfg = self.llm.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();

        std::thread::spawn(move || {
            deliver(
                &tx,
                &ctx,
                Msg::LiveVoice(crate::speech::LiveVoiceEvent::UserTranscript(
                    user_text.clone(),
                )),
            );
            deliver(
                &tx,
                &ctx,
                Msg::LiveVoice(crate::speech::LiveVoiceEvent::PhaseChanged(
                    crate::speech::LiveVoicePhase::Reasoning,
                )),
            );
            match crate::speech::query_live_reasoning_model_with_workspace(
                &history,
                &user_text,
                &reasoning_model,
                &lang,
                &llm_cfg,
                workspace_dir.as_deref(),
            ) {
                Ok((reasoning, reply, model_used)) => {
                    deliver(
                        &tx,
                        &ctx,
                        Msg::LiveVoice(crate::speech::LiveVoiceEvent::AssistantTurn {
                            reasoning,
                            reply: reply.clone(),
                            model_used,
                        }),
                    );
                    if !cancel.load(Ordering::Relaxed) {
                        deliver(
                            &tx,
                            &ctx,
                            Msg::LiveVoice(crate::speech::LiveVoiceEvent::PhaseChanged(
                                crate::speech::LiveVoicePhase::Speaking,
                            )),
                        );
                        let _ = crate::speech::speak_with_phonon_or_fallback(
                            &reply,
                            &voice_model,
                            &lang,
                            &cancel,
                            &skip,
                        );
                    }
                    deliver(
                        &tx,
                        &ctx,
                        Msg::LiveVoice(crate::speech::LiveVoiceEvent::Stopped),
                    );
                }
                Err(err) => {
                    deliver(
                        &tx,
                        &ctx,
                        Msg::LiveVoice(crate::speech::LiveVoiceEvent::Error(err)),
                    );
                }
            }
        });
    }

    /// PERF-04: Bounded LRU texture cache (`MAX_TEXTURES = 64`) storing `Loading`, `Ready`, or `Failed`.
    pub(super) fn cache_texture_entry(&mut self, key: String, entry: TextureEntry) {
        self.image_cache.insert(key.clone(), entry);
        self.image_order.retain(|existing| existing != &key);
        self.image_order.push_back(key);
        const MAX_TEXTURES: usize = 64;
        while self.image_order.len() > MAX_TEXTURES {
            if let Some(oldest) = self.image_order.pop_front() {
                self.image_cache.remove(&oldest);
            }
        }
    }

    pub(super) fn cache_texture(&mut self, key: String, texture: egui::TextureHandle) {
        self.cache_texture_entry(key, TextureEntry::Ready(texture));
    }

    pub(super) fn touch_texture(&mut self, key: &str) {
        if self.image_cache.contains_key(key) {
            self.image_order.retain(|existing| existing != key);
            self.image_order.push_back(key.to_string());
        }
    }

    /// PERF-04: Non-blocking image texture loader. Returns the cached `TextureHandle` immediately
    /// if ready, or spawns a background decode + resize (max 1024 px) worker on first request.
    /// Failed paths are negatively cached (`TextureEntry::Failed`) to avoid repeated disk reads.
    pub(super) fn texture_for(
        &mut self,
        _ctx: &egui::Context,
        path: &str,
    ) -> Option<egui::TextureHandle> {
        match self.image_cache.get(path) {
            Some(TextureEntry::Ready(texture)) => {
                let texture = texture.clone();
                self.touch_texture(path);
                return Some(texture);
            }
            Some(TextureEntry::Loading) | Some(TextureEntry::Failed) => {
                return None;
            }
            None => {}
        }
        let key = path.to_string();
        self.cache_texture_entry(key.clone(), TextureEntry::Loading);
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<(usize, usize, Vec<u8>), String> {
                let img = image::open(&key).map_err(|e| e.to_string())?;
                let resized = if img.width() > 1024 || img.height() > 1024 {
                    img.thumbnail(1024, 1024)
                } else {
                    img
                };
                let rgba = resized.to_rgba8();
                let w = rgba.width() as usize;
                let h = rgba.height() as usize;
                Ok((w, h, rgba.into_raw()))
            })();
            deliver(&tx, &ctx, Msg::TextureDecoded { key, result });
        });
        None
    }

    pub(super) fn copy_image_to_clipboard(&mut self, path: &str) {
        let Ok(dyn_img) = image::open(path) else {
            self.toast(
                self.tr(
                    "Could not read the image file.",
                    "Impossible de lire le fichier image.",
                ),
                true,
            );
            return;
        };
        let rgba = dyn_img.to_rgba8();
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        let raw_bytes = rgba.into_raw();
        let mut copied = false;
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let img_data = arboard::ImageData {
                width: w,
                height: h,
                bytes: std::borrow::Cow::Borrowed(&raw_bytes),
            };
            if clipboard.set_image(img_data).is_ok() {
                copied = true;
            }
        }
        let color_img = egui::ColorImage::from_rgba_unmultiplied([w, h], &raw_bytes);
        self.ctx.copy_image(color_img);
        self.selected_image_path = Some(path.to_string());
        if copied {
            self.toast(
                self.tr(
                    "Image copied to clipboard (Ctrl+C).",
                    "Image copiée dans le presse-papiers (Ctrl+C).",
                ),
                false,
            );
        } else {
            self.toast(
                self.tr("Image copied.", "Image copiée."),
                false,
            );
        }
    }

    /// True when the clipboard was already exploited for the current Ctrl+V gesture,
    /// so the same paste cannot be applied twice by two different code paths.
    fn clipboard_paste_is_recent(&self) -> bool {
        self.last_clipboard_paste
            .map(|at| at.elapsed() < Duration::from_millis(400))
            .unwrap_or(false)
    }

    fn attach_image_path(&mut self, path: impl Into<String>) {
        let trimmed = path.into().trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let key = self.composer_key();
        let list = self.composer_images.entry(key).or_default();
        if !list.contains(&trimmed) {
            list.push(trimmed);
        }
    }

    /// Key of the composer currently displayed (used for drafts and attached images).
    fn composer_key(&self) -> String {
        match &self.screen {
            Screen::Conversation(id) => id.clone(),
            _ => HOME_DRAFT_KEY.to_string(),
        }
    }

    /// Images attached to the composer currently displayed.
    fn current_images(&self) -> &[String] {
        self.composer_images
            .get(&self.composer_key())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn sync_composer_images_from_text(&mut self) {
        // `[Image: <path>]` tokens typed or pasted in a composer are lifted out of the text
        // and attached to *that* composer only (Home draft vs. the open conversation).
        let mut extracted: Vec<(String, String)> = Vec::new();
        let home_key = HOME_DRAFT_KEY.to_string();
        extract_image_tokens(&mut self.composer, &home_key, &mut extracted);
        if let Screen::Conversation(id) = &self.screen {
            let key = id.clone();
            extract_image_tokens(&mut self.chat_input, &key, &mut extracted);
        }
        for (key, path) in extracted {
            let list = self.composer_images.entry(key).or_default();
            if !list.contains(&path) {
                list.push(path);
            }
        }
    }

    fn take_composed_payload(&mut self, raw_text: &str) -> String {
        let key = self.composer_key();
        let images = self.composer_images.remove(&key).unwrap_or_default();
        let trimmed = raw_text.trim();
        if images.is_empty() {
            return trimmed.to_string();
        }
        let mut out = String::new();
        for img in images {
            out.push_str(&format!("[Image: {img}]\n"));
        }
        if !trimmed.is_empty() {
            out.push('\n');
            out.push_str(trimmed);
        }
        out.trim().to_string()
    }

    fn spawn_encode_clipboard_rgba(&self, w: u32, h: u32, raw: Vec<u8>) {
        let dir = self.attachments_dir();
        let composer_key = self.composer_key();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                let buffer = image::RgbaImage::from_raw(w, h, raw)
                    .ok_or_else(|| "Invalid RGBA image buffer".to_string())?;
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let name = format!(
                    "clipboard-{}.png",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0)
                );
                let path = dir.join(name);
                buffer.save(&path).map_err(|e| e.to_string())?;
                Ok(path.display().to_string())
            })();
            deliver(
                &tx,
                &ctx,
                Msg::ClipboardImageSaved {
                    composer_key,
                    result,
                },
            );
        });
    }

    fn save_and_attach_color_image(&mut self, color_image: &egui::ColorImage) -> bool {
        let [w, h] = color_image.size;
        if w == 0 || h == 0 {
            return false;
        }
        let mut raw = Vec::with_capacity(w * h * 4);
        for px in &color_image.pixels {
            raw.extend_from_slice(&px.to_array());
        }
        self.spawn_encode_clipboard_rgba(w as u32, h as u32, raw);
        true
    }

    fn paste_clipboard_image(&mut self) -> bool {
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            return false;
        };
        if let Ok(image) = clipboard.get_image() {
            let w = image.width as u32;
            let h = image.height as u32;
            if w > 0 && h > 0 {
                self.spawn_encode_clipboard_rgba(w, h, image.bytes.into_owned());
                return true;
            }
        }
        if let Ok(files) = clipboard.get().file_list() {
            if !files.is_empty() {
                self.attach_paths(files);
                self.toast(
                    self.tr(
                        "File(s) pasted from clipboard (Ctrl+V).",
                        "Fichier(s) collé(s) depuis le presse-papiers (Ctrl+V).",
                    ),
                    false,
                );
                return true;
            }
        }
        false
    }

    fn try_paste_arboard_image_or_files_on_paste(&mut self, paste_texts: &[String]) -> bool {
        // 1. Check if pasted text is directly a local image file path (e.g. "C:\...\img.png")
        for raw in paste_texts {
            let trimmed = raw.trim().trim_matches('"');
            let lower = trimmed.to_ascii_lowercase();
            let is_img_ext = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
                .iter()
                .any(|ext| lower.ends_with(ext));
            let path = std::path::Path::new(trimmed);
            if is_img_ext && path.is_file() {
                self.attach_paths(vec![path.to_path_buf()]);
                self.toast(
                    self.tr(
                        "Image attached from pasted path.",
                        "Image jointe depuis le chemin collé.",
                    ),
                    false,
                );
                return true;
            }
        }
        // 2. PERF-18: Test `looks_like_image_copy` BEFORE calling `clipboard.get_image()`,
        // and encode the already-fetched image on a worker thread (never reading twice).
        let looks_like_image_copy = paste_texts.iter().all(|t| {
            let s = t.trim();
            s.is_empty()
                || s.starts_with("http://")
                || s.starts_with("https://")
                || s.starts_with("data:image/")
                || s.ends_with(".png")
                || s.ends_with(".jpg")
                || s.ends_with(".jpeg")
                || s.ends_with(".webp")
                || s.ends_with(".gif")
        });
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            if looks_like_image_copy {
                if let Ok(image) = clipboard.get_image() {
                    let w = image.width as u32;
                    let h = image.height as u32;
                    if w > 0 && h > 0 {
                        self.spawn_encode_clipboard_rgba(w, h, image.bytes.into_owned());
                        return true;
                    }
                }
            }
            if let Ok(files) = clipboard.get().file_list() {
                if !files.is_empty() {
                    self.attach_paths(files);
                    return true;
                }
            }
        }
        false
    }

    fn draw_composer_image_strip(&mut self, ui: &mut egui::Ui, is_home: bool) {
        self.sync_composer_images_from_text();
        if self.current_images().is_empty() {
            return;
        }
        let images: Vec<String> = self.current_images().to_vec();
        let mut remove_path: Option<String> = None;
        let mut copy_path: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for path in &images {
                let is_selected = self.selected_image_path.as_deref() == Some(path.as_str());
                let (card_rect, card_resp) =
                    ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::click());
                let card_resp = card_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if card_resp.hovered() {
                    self.hovered_image_path = Some(path.clone());
                }

                // Remove (×) button at top-right corner
                let rm_rect = egui::Rect::from_center_size(
                    egui::pos2(card_rect.right() - 7.0, card_rect.top() + 7.0),
                    egui::vec2(16.0, 16.0),
                );
                let rm_resp = ui
                    .interact(
                        rm_rect,
                        egui::Id::new(("rm-composer-img", path)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(self.tr("Remove image", "Retirer l'image"));

                let is_hov = card_resp.hovered() || rm_resp.hovered();
                ui.painter().rect_filled(card_rect, 7.0, SURFACE_RAISED);
                if let Some(tex) = self.texture_for(ui.ctx(), path) {
                    egui::Image::new(&tex)
                        .corner_radius(7.0)
                        .paint_at(ui, card_rect);
                } else {
                    ui.painter().text(
                        card_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "🖼",
                        egui::FontId::proportional(18.0),
                        MUTED,
                    );
                }
                if is_hov || is_selected {
                    ui.painter().rect_stroke(
                        card_rect,
                        7.0,
                        egui::Stroke::new(1.5, GOLD),
                        egui::StrokeKind::Inside,
                    );
                }
                if is_hov {
                    ui.painter().circle_filled(
                        rm_rect.center(),
                        8.0,
                        if rm_resp.hovered() {
                            RED
                        } else {
                            egui::Color32::from_rgba_unmultiplied(0x14, 0x14, 0x14, 225)
                        },
                    );
                    theme::x(ui.painter(), rm_rect.center(), 6.0, egui::Color32::WHITE);
                }
                if rm_resp.clicked() {
                    remove_path = Some(path.clone());
                } else if card_resp.clicked() || card_resp.secondary_clicked() {
                    copy_path = Some(path.clone());
                }
                card_resp.on_hover_text(self.tr(
                    "Click or press Ctrl+C to copy image",
                    "Cliquer ou Ctrl+C pour copier l'image",
                ));
            }
        });
        ui.add_space(10.0);
        let margin_x = if is_home { 16.0 } else { 14.0 };
        let line_y = ui.cursor().top();
        let rect = ui.max_rect();
        ui.painter().hline(
            (rect.left() - margin_x + 1.0)..=(rect.right() + margin_x - 1.0),
            line_y,
            egui::Stroke::new(1.0, BORDER),
        );
        ui.add_space(10.0);

        if let Some(cp) = copy_path {
            self.copy_image_to_clipboard(&cp);
        }
        if let Some(rm) = remove_path {
            let key = self.composer_key();
            if let Some(list) = self.composer_images.get_mut(&key) {
                list.retain(|p| p != &rm);
            }
        }
    }
    fn attach_file(&mut self) {
        let title = self.tr("Select files to attach", "Sélectionner des fichiers à joindre");
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let paths = crate::folder_picker::pick_files_blocking(title);
            if !paths.is_empty() {
                deliver(&tx, &ctx, Msg::FilesPickedForComposer(paths));
            }
        });
    }

    /// Grants an extra folder to the current conversation (multi-root workspace), so the
    /// agent can read/write files located outside the main project directory.
    fn add_folder_to_conversation(&mut self, folder: std::path::PathBuf) {
        let path = crate::model::normalize_workspace_path(&folder.to_string_lossy());
        if path.is_empty() {
            return;
        }
        let Screen::Conversation(id) = self.screen.clone() else {
            // On Home there is no conversation yet: keep it as a project folder so the
            // next conversation starts with it.
            self.add_project_folder(&path);
            self.toast(
                self.tr(
                    &format!("Project folder added: {path}"),
                    &format!("Dossier de projet ajouté : {path}"),
                ),
                false,
            );
            return;
        };
        match store::add_extra_folder(&id, &path) {
            Ok(()) => {
                // Refresh the cached list, otherwise the folder is granted on disk but never
                // shows up in the "+" menu until the conversation is reopened.
                self.extra_folders = store::read_extra_folders(&id);
                self.toast(
                    self.tr(
                        &format!("Folder shared with the agent: {path}"),
                        &format!("Dossier partagé avec l'agent : {path}"),
                    ),
                    false,
                );
            }
            Err(error) => self.toast(error.to_string(), true),
        }
    }

    /// Grants a folder the agent asked for: it becomes readable/writable for this
    /// conversation and the pending request disappears.
    fn accept_folder_request(&mut self, id: &str, path: &str) {
        let norm_path = crate::model::normalize_workspace_path(path);
        match store::add_extra_folder(id, &norm_path) {
            Ok(()) => {
                let _ = store::clear_folder_request(id, &norm_path);
                self.extra_folders = store::read_extra_folders(id);
                self.folder_requests = store::read_folder_requests(id);
                self.toast(
                    self.tr(
                        &format!("Folder granted to the agent: {norm_path}"),
                        &format!("Dossier accordé à l'agent : {norm_path}"),
                    ),
                    false,
                );
                // If the agent had already finished/paused waiting for the user's approval,
                // automatically resume it so it can immediately use the granted folder.
                if !self.engines.contains_key(id) {
                    let resume_msg = self.tr(
                        &format!("Access to folder `{norm_path}` (and all its subdirectories) is now granted. Continue the task."),
                        &format!("L'accès au dossier `{norm_path}` (et à tous ses sous-dossiers) est maintenant accordé. Continue la tâche."),
                    );
                    self.send_message(id.to_string(), resume_msg);
                }
            }
            Err(error) => self.toast(error.to_string(), true),
        }
    }

    /// "+" menu of the composer: attach files, or hand a new folder to the agent.
    fn draw_composer_plus_menu(&mut self, ctx: &egui::Context, anchor: egui::Rect) {
        let open_t = ctx.animate_bool_with_time(
            egui::Id::new("composer-plus-open-anim"),
            self.composer_menu_open.is_some(),
            0.15,
        );
        if self.composer_menu_open.is_none() {
            return;
        }
        let mut close = false;
        let mut pick_files = false;
        let mut pick_folder = false;
        let mut insert_url = false;
        let mut paste_clip = false;
        let mut revoke: Option<String> = None;
        let granted = self.extra_folders.clone();
        let slide_y = (1.0 - theme::ease_out_cubic(open_t)) * 8.0;
        let area = egui::Area::new(egui::Id::new("composer-plus-menu"))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(anchor.left(), anchor.top() - 6.0 + slide_y))
            .order(egui::Order::Foreground)
            // Clicks inside the popup must be delivered to the popup, never to the composer
            // underneath, and the popup must be able to be dismissed by Escape.
            .interactable(true)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(10.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(228.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Add to context (+)",
                                "Ajouter au contexte (+)",
                            ))
                            .font(theme::semibold(11.0))
                            .color(DIM),
                        );
                        ui.add_space(6.0);
                        if menu_row(
                            ui,
                            &self.tr("Attach a file…", "Joindre un fichier…"),
                            false,
                        ) {
                            pick_files = true;
                        }
                        if menu_row(
                            ui,
                            &self.tr("Add a folder…", "Ajouter un dossier…"),
                            false,
                        ) {
                            pick_folder = true;
                        }
                        if menu_row(
                            ui,
                            &self.tr("Import a URL / web link…", "Importer une URL / lien web…"),
                            false,
                        ) {
                            insert_url = true;
                        }
                        if menu_row(
                            ui,
                            &self.tr("Capture / add an image…", "Capturer / ajouter une image…"),
                            false,
                        ) {
                            paste_clip = true;
                        }
                        if !granted.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "Folders shared with the agent",
                                    "Dossiers partagés avec l'agent",
                                ))
                                .size(10.5)
                                .color(DIM),
                            );
                            for folder in &granted {
                                ui.horizontal(|ui| {
                                    let name = std::path::Path::new(folder)
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| folder.clone());
                                    ui.label(
                                        egui::RichText::new(ellipsize(&name, 22))
                                            .size(11.5)
                                            .color(TEXT_SOFT),
                                    )
                                    .on_hover_text(folder);
                                    if ui
                                        .small_button("✕")
                                        .on_hover_text(self.tr(
                                            "Remove this folder from the agent",
                                            "Retirer ce dossier à l'agent",
                                        ))
                                        .clicked()
                                    {
                                        revoke = Some(folder.clone());
                                    }
                                });
                            }
                        }
                    });
            });
        let menu_rect = area.response.rect;
        // A click inside the popup is a *choice*: it must never be treated as an outside click.
        let click_in_menu = ctx.input(|i| {
            i.pointer
                .interact_pos()
                .is_some_and(|pos| menu_rect.expand(2.0).contains(pos))
        });
        // Clicking anywhere else closes the menu. The press that opened it is ignored because
        // it landed on the "+" button itself.
        if !close
            && !click_in_menu
            && ctx.input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|pos| !anchor.expand(4.0).contains(pos))
            })
        {
            close = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        // Deferred on purpose: opening a native dialog here would run inside the menu's paint
        // pass and the picker would be dismissed by the very next frame.
        if pick_files || pick_folder {
            self.composer_menu_action = Some(if pick_folder {
                ComposerMenuAction::AddFolder
            } else {
                ComposerMenuAction::AttachFiles
            });
            close = true;
            ctx.request_repaint();
        }
        if insert_url {
            self.append_attachment_text("https://");
            close = true;
            ctx.request_repaint();
        }
        if paste_clip {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(txt) = cb.get_text() {
                    if !txt.trim().is_empty() {
                        self.append_attachment_text(txt.trim());
                    }
                }
            }
            close = true;
            ctx.request_repaint();
        }
        if close {
            self.composer_menu_open = None;
        }
        if let Some(path) = revoke {
            if let Screen::Conversation(id) = self.screen.clone() {
                match store::remove_extra_folder(&id, &path) {
                    Ok(()) => {
                        self.extra_folders = store::read_extra_folders(&id);
                        self.toast(
                            self.tr(
                                &format!("Folder removed from the agent: {path}"),
                                &format!("Dossier retiré à l'agent : {path}"),
                            ),
                            false,
                        );
                    }
                    Err(error) => self.toast(error.to_string(), true),
                }
            }
            self.composer_menu_open = None;
        }
    }

    fn attachments_dir(&self) -> std::path::PathBuf {
        let sub = match &self.screen {
            Screen::Conversation(id) => id.clone(),
            _ => "drafts".to_string(),
        };
        store::data_dir().join("attachments").join(sub)
    }

    fn append_attachment_text(&mut self, text: &str) {
        let target = if matches!(self.screen, Screen::Conversation(_)) {
            &mut self.chat_input
        } else {
            &mut self.composer
        };
        if !target.trim().is_empty() {
            target.push_str("\n\n");
        }
        target.push_str(text);
    }

    fn active_explorer_workspace_root(&self) -> Option<std::path::PathBuf> {
        if let Some(conv) = self.current_conversation() {
            if let Some(ws) = conv.normalized_workspace() {
                let p = std::path::PathBuf::from(ws);
                if p.is_dir() {
                    return Some(p);
                }
            }
            let vm = store::vm_sandbox_dir(&conv.id);
            let _ = std::fs::create_dir_all(&vm);
            if vm.is_dir() {
                return Some(vm);
            }
        }
        if let Some(ws) = &self.selected_workspace {
            let p = std::path::PathBuf::from(&ws.path);
            if p.is_dir() {
                return Some(p);
            }
        }
        None
    }

    fn open_explorer_preview(&mut self, workspace_root: &std::path::Path, rel_path: &str) {
        match load_explorer_preview(workspace_root, rel_path) {
            Ok(preview) => {
                self.explorer_error = None;
                self.explorer_preview = Some(preview);
            }
            Err(err) => {
                self.explorer_error = Some(err.clone());
                self.explorer_preview = Some(ExplorerPreview {
                    rel_path: rel_path.to_string(),
                    name: rel_path.rsplit('/').next().unwrap_or(rel_path).to_string(),
                    kind: ExplorerFileKind::Binary,
                    size_bytes: 0,
                    modified_label: "—".to_string(),
                    raw_markdown: false,
                    content: ExplorerPreviewContent::Error(err),
                });
            }
        }
    }

    fn attach_paths(&mut self, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let ws_root = self.active_explorer_workspace_root();
        let target_rel_dir = if let Some(ref root) = ws_root {
            if self.context_open && self.right_panel_tab == RightPanelTab::Files {
                self.explorer_current_dir.clone()
            } else if root.join("uploads").is_dir() {
                "uploads".to_string()
            } else {
                self.explorer_current_dir.clone()
            }
        } else {
            String::new()
        };

        let mut imported_count = 0usize;
        let mut last_imported_rel: Option<String> = None;

        for path in paths {
            if path.is_dir() {
                let folder_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "folder".to_string());
                self.append_attachment_text(&format!("[Folder: {folder_name}]"));
                continue;
            }
            let mut workspace_rel_label: Option<String> = None;
            if let Some(ref root) = ws_root {
                match import_files_to_workspace_dir(
                    root,
                    &target_rel_dir,
                    std::slice::from_ref(&path),
                    EXPLORER_MAX_UPLOAD_BYTES,
                ) {
                    Ok(rels) => {
                        if let Some(first) = rels.into_iter().next() {
                            imported_count += 1;
                            last_imported_rel = Some(first.clone());
                            workspace_rel_label = Some(first);
                        }
                    }
                    Err(err) => {
                        self.explorer_error = Some(err.clone());
                        self.toast(err, true);
                    }
                }
            }

            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            let display_rel = workspace_rel_label.clone().unwrap_or_else(|| name.clone());
            let lower = name.to_ascii_lowercase();
            let is_image = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
                .iter()
                .any(|ext| lower.ends_with(ext));
            if is_image {
                let dir = self.attachments_dir();
                let _ = std::fs::create_dir_all(&dir);
                let destination = resolve_collision_free_destination(&dir, &name);
                if std::fs::copy(&path, &destination).is_ok() {
                    self.attach_image_path(destination.display().to_string());
                } else {
                    self.toast(
                        self.tr("Could not copy the image.", "Impossible de copier l'image."),
                        true,
                    );
                }
                continue;
            }
            let too_large = std::fs::metadata(&path)
                .map(|m| m.len() > 300_000)
                .unwrap_or(true);
            if too_large {
                self.append_attachment_text(&format!("[File: @{display_rel}]"));
                continue;
            }
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    self.append_attachment_text(&format!(
                        "[Attached: {display_rel}]\n```\n{text}\n```"
                    ));
                }
                Err(_) => self.append_attachment_text(&format!("[File: @{display_rel}]")),
            }
        }

        if imported_count > 0 {
            if let (Some(ref root), Some(ref rel)) = (&ws_root, &last_imported_rel) {
                if self.context_open && self.right_panel_tab == RightPanelTab::Files {
                    self.open_explorer_preview(root, rel);
                }
            }
            self.toast(
                self.tr(
                    &format!("{imported_count} file(s) imported into workspace."),
                    &format!("{imported_count} fichier(s) importé(s) dans l'explorateur et la session."),
                ),
                false,
            );
        }
    }

    fn send_mode(&self) -> &str {
        if self.prefs.send_mode.is_empty() {
            "queue"
        } else {
            &self.prefs.send_mode
        }
    }

    fn send_chat(&mut self) {
        self.sync_composer_images_from_text();
        let raw_text = self.chat_input.trim().to_string();
        if raw_text.is_empty() && self.current_images().is_empty() {
            return;
        }
        if self.current_images().is_empty() && self.try_execute_slash_command(&raw_text, false) {
            return;
        }
        let Screen::Conversation(id) = self.screen.clone() else {
            return;
        };
        if self.pending_question.is_some() && self.current_images().is_empty() {
            let payload = self.take_composed_payload(&raw_text);
            self.chat_input.clear();
            self.set_draft(&id, String::new());
            self.submit_question_answer(&id, payload);
            return;
        }
        if self.engines.contains_key(&id) {
            // Immediately force-stop the active run and take the new prompt directly without any popup
            self.pause(id.clone());
        }
        let payload = self.take_composed_payload(&raw_text);
        self.chat_input.clear();
        self.set_draft(&id, String::new());
        self.send_message(id, payload);
    }

    /// Adds the current `chat_input` to the visible prompt queue (`queued_prompts`) for the active conversation (#2).
    fn queue_chat_prompt(&mut self) {
        self.sync_composer_images_from_text();
        let raw_text = self.chat_input.trim().to_string();
        if raw_text.is_empty() && self.current_images().is_empty() {
            return;
        }
        if self.current_images().is_empty() && self.try_execute_slash_command(&raw_text, false) {
            return;
        }
        let Screen::Conversation(id) = self.screen.clone() else {
            return;
        };
        let payload = self.take_composed_payload(&raw_text);
        self.chat_input.clear();
        self.set_draft(&id, String::new());
        if self.pending_question.is_some() {
            self.submit_question_answer(&id, payload);
            return;
        }
        if !self.engines.contains_key(&id) {
            self.send_message(id, payload);
            return;
        }
        let queue = self.queued_prompts.entry(id).or_default();
        queue.push(payload);
        let n = queue.len();
        self.toast(
            self.tr(
                &format!("Added to queue (#{n} — will run automatically when current step finishes)"),
                &format!("Ajouté à la file d'attente (#{n} — sera envoyé dès la fin de la tâche)"),
            ),
            false,
        );
    }

    /// SECU-23: Escapes PowerShell single quotes (`'` -> `''`) and strips `\r`/`\n`
    /// so notification titles/bodies (including French apostrophes like `l'agent`) are safe.
    pub(crate) fn sanitize_ps_notification_text(raw: &str) -> String {
        raw.replace(['\r', '\n'], " ").replace('\'', "''")
    }

    /// Shows an interactive top-right completion notification (clickable to jump to the conversation)
    /// and plays a subtle completion sound on Windows when `sound_notifications` is enabled.
    fn trigger_completion_notification(&mut self, conv_id: &str, conv_title: &str, is_error: bool) {
        if self.screenshot_path.is_some() {
            return;
        }
        let has_question = store::read_pending_question(conv_id).is_some();
        let clean_title = crate::model::clean_display_title(conv_title);
        let title = if has_question {
            self.tr("Agent question pending", "Question de l'agent en attente")
        } else if is_error {
            self.tr("Task failed", "Erreur d'exécution")
        } else {
            self.tr("Task completed ✓", "Tâche terminée ✓")
        };
        let body = if clean_title.trim().is_empty() {
            if has_question {
                self.tr("Click to answer the agent.", "Cliquez pour répondre à l'agent.")
            } else if is_error {
                self.tr("The agent encountered an error.", "L'agent a rencontré une erreur.")
            } else {
                self.tr("The agent finished executing.", "L'agent a terminé son exécution.")
            }
        } else {
            clean_title.trim().chars().take(90).collect()
        };
        self.push_toast(
            Some(title.clone()),
            body.clone(),
            is_error,
            Some(conv_id.to_string()),
        );
        if !self.prefs.sound_notifications {
            return;
        }
        // SECU-23: Sanitize single quotes & CR/LF AND pass values via env vars ($env:MASH_TITLE / $env:MASH_BODY)
        // so untrusted text can never inject PowerShell code.
        let os_title = Self::sanitize_ps_notification_text(&format!("MashFlow — {title}"));
        let os_body = Self::sanitize_ps_notification_text(&body);
        std::thread::spawn(move || {
            let _ = (&os_title, &os_body);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let sound_call = if is_error {
                    "[System.Media.SystemSounds]::Hand.Play();"
                } else {
                    "[System.Media.SystemSounds]::Asterisk.Play();"
                };
                let ps_script = format!(
                    "{sound_call} \
try {{ \
  [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
  $t = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
  $n = $t.GetElementsByTagName('text'); \
  $n.Item(0).AppendChild($t.CreateTextNode($env:MASH_TITLE)) > $null; \
  $n.Item(1).AppendChild($t.CreateTextNode($env:MASH_BODY)) > $null; \
  $toast = [Windows.UI.Notifications.ToastNotification]::new($t); \
  [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Windows PowerShell').Show($toast); \
}} catch {{}}"
                );
                let _ = std::process::Command::new("powershell")
                    .env("MASH_TITLE", &os_title)
                    .env("MASH_BODY", &os_body)
                    .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &ps_script])
                    .creation_flags(0x0800_0000)
                    .spawn();
            }
        });
    }

    /// Persists a user message and starts the agent loop for it.
    fn send_message(&mut self, id: String, text: String) {
        // A new user prompt starts a new to-do cycle: a fully completed list belongs to the
        // previous request, so it is cleared instead of being shown as the current state.
        let previous_tasks = store::read_tasks(&id);
        if !previous_tasks.is_empty()
            && previous_tasks.iter().all(|task| task.status == "done")
        {
            let _ = store::set_tasks(&id, &[]);
            if matches!(&self.screen, Screen::Conversation(current) if current == &id) {
                self.tasks.clear();
            }
        }
        if self.prefs.auto_title {
            let needs_title = self
                .conversations
                .iter()
                .find(|c| c.id == id)
                .map(|c| {
                    let t = c.title.trim();
                    t.is_empty() || t == "New Conversation" || t == "Nouvelle conversation"
                })
                .unwrap_or(false);
            if needs_title {
                let first_line = text
                    .lines()
                    .find(|l| !l.trim().is_empty() && !l.trim().starts_with("[Image:") && !l.trim().starts_with("[File:"))
                    .unwrap_or(text.trim());
                let auto: String = first_line.trim().chars().take(56).collect();
                if !auto.is_empty() {
                    self.rename(id.clone(), auto);
                }
            }
        }
        let saved = store::append_event(
            &id,
            json!({
                "kind": "MessageEvent",
                "source": "user",
                "llm_message": {"role": "user", "content": [{"type": "text", "text": text}]},
            }),
        );
        if let Err(error) = saved {
            self.toast(error.to_string(), true);
            return;
        }
        self.pull_new_events(&id);
        let conv_llm = self.llm_for_conversation(&id);
        if conv_llm.api_key().is_none() && !crate::providers::is_local_provider(&conv_llm.active) {
            self.toast(
                self.tr(
                    "Add an API key in Settings to chat.",
                    "Ajoutez une cle API dans les parametres.",
                ),
                true,
            );
            self.settings_section = 0;
            self.open_settings();
            return;
        }
        let workspace = self
            .conversations
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.normalized_workspace())
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| store::vm_sandbox_dir(&id));
        let cancel = Arc::new(AtomicBool::new(false));
        self.engines.insert(id.clone(), cancel.clone());
        if let Some(conversation) = self.conversations.iter_mut().find(|c| c.id == id) {
            conversation.execution_status = Some("running".into());
        }
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        engine::spawn_with_prefs(
            id,
            workspace,
            conv_llm,
            self.prefs.clone(),
            cancel,
            move |msg| {
                deliver(&tx, &ctx, Msg::Engine(msg));
            },
        );
    }

    fn archive(&mut self, id: String) {
        if !self.prefs.archived.iter().any(|a| a == &id) {
            self.prefs.archived.push(id.clone());
        }
        self.prefs.pinned.retain(|p| p != &id);
        self.save_prefs();
        if matches!(&self.screen, Screen::Conversation(current) if current == &id) {
            self.navigate_to(Screen::Home);
        }
    }

    fn toggle_pin(&mut self, id: String) {
        if let Some(index) = self.prefs.pinned.iter().position(|p| p == &id) {
            self.prefs.pinned.remove(index);
            self.toast(
                self.tr("Removed from favorites.", "Retirée des favoris."),
                false,
            );
        } else {
            self.prefs.pinned.insert(0, id);
            self.toast(
                self.tr("Added to favorites ★", "Ajoutée aux favoris ★"),
                false,
            );
        }
        self.save_prefs();
    }

    fn is_project_pinned(&self, workspace_path: &str) -> bool {
        let norm = crate::model::normalize_workspace_path(workspace_path);
        !norm.is_empty()
            && self.prefs.pinned_projects.iter().any(|p| {
                crate::model::normalize_workspace_path(p).eq_ignore_ascii_case(&norm)
            })
    }

    fn toggle_pin_project(&mut self, workspace_path: Option<String>) {
        let Some(raw) = workspace_path else {
            self.toast(
                self.tr(
                    "Drag the conversation into a project folder first.",
                    "Glissez d'abord la conversation vers un dossier de projet.",
                ),
                true,
            );
            return;
        };
        let norm = crate::model::normalize_workspace_path(&raw);
        if norm.is_empty() {
            return;
        }
        let label = crate::model::workspace_label(&norm);
        if let Some(idx) = self.prefs.pinned_projects.iter().position(|p| {
            crate::model::normalize_workspace_path(p).eq_ignore_ascii_case(&norm)
        }) {
            self.prefs.pinned_projects.remove(idx);
            self.toast(
                self.tr(
                    &format!("Project \"{label}\" unpinned."),
                    &format!("Projet « {label} » désépinglé."),
                ),
                false,
            );
        } else {
            self.prefs.pinned_projects.insert(0, norm);
            self.toast(
                self.tr(
                    &format!("Project \"{label}\" pinned to top 📌"),
                    &format!("Projet « {label} » épinglé en haut 📌"),
                ),
                false,
            );
        }
        self.save_prefs();
    }

    fn poll(&mut self) {
        if self.updater.auto_check
            && !self.updater_checking
            && !self.updater_installing
            && self.updater_last_poll.elapsed() > Duration::from_secs(1800)
        {
            self.trigger_update_check(false);
        }
        // PERF-15: Poll GitHub every 300s (5 min) instead of 20s to eliminate constant background traffic.
        if crate::github::is_configured(&self.github)
            && !self.github_busy
            && self.github_last_poll.elapsed() > Duration::from_secs(300)
        {
            self.ensure_github_repos_loaded_ex(true, true);
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Engine(EngineMsg::Changed(id)) => {
                    self.pull_new_events(&id);
                    if matches!(&self.screen, Screen::Conversation(curr) if curr == &id)
                        && self.scroll_at_bottom
                    {
                        self.scroll_to_bottom_request = true;
                    }
                }
                Msg::Engine(EngineMsg::Stream(id, chunk)) => {
                    if !self.engines.contains_key(&id) && !crate::engine::is_subagent_id(&id) {
                        continue;
                    }
                    if chunk.is_empty() {
                        self.stream_texts.remove(&id);
                        self.stream_text_chars.remove(&id);
                        self.stream_started_at.remove(&id);
                        self.stream_char_counts.remove(&id);
                        if matches!(&self.screen, Screen::Conversation(curr) if curr == &id) {
                            self.stream_text.clear();
                        }
                        continue;
                    }
                    // PERF-15: O(1) incremental character counting instead of O(N²) full-string recount per chunk.
                    let chunk_chars = chunk.chars().count();
                    self.stream_texts
                        .entry(id.clone())
                        .or_default()
                        .push_str(&chunk);
                    let text_len = {
                        let e = self.stream_text_chars.entry(id.clone()).or_insert(0);
                        *e += chunk_chars;
                        *e
                    };
                    let reason_len = self.stream_reasoning_chars.get(&id).copied().unwrap_or(0);
                    let total_chars = text_len + reason_len;
                    self.stream_char_counts.insert(id.clone(), total_chars);
                    self.update_stream_rate(&id, total_chars);
                    if matches!(&self.screen, Screen::Conversation(curr) if curr == &id) {
                        self.stream_text.push_str(&chunk);
                        // Reasoning is finished as soon as final answer text begins streaming:
                        // collapse the live reasoning card and scroll to the bottom.
                        self.live_reasoning_expanded = false;
                        if self.scroll_at_bottom {
                            self.scroll_to_bottom_request = true;
                        }
                    }
                }
                Msg::Engine(EngineMsg::Reasoning(id, chunk)) => {
                    if !self.engines.contains_key(&id) && !crate::engine::is_subagent_id(&id) {
                        continue;
                    }
                    if chunk.is_empty() {
                        self.stream_reasonings.remove(&id);
                        self.stream_reasoning_chars.remove(&id);
                        if matches!(&self.screen, Screen::Conversation(curr) if curr == &id) {
                            self.stream_reasoning.clear();
                            self.live_reasoning_expanded = false;
                            if self.scroll_at_bottom {
                                self.scroll_to_bottom_request = true;
                            }
                        }
                        continue;
                    }
                    let chunk_chars = chunk.chars().count();
                    self.stream_reasonings
                        .entry(id.clone())
                        .or_default()
                        .push_str(&chunk);
                    let reason_len = {
                        let e = self.stream_reasoning_chars.entry(id.clone()).or_insert(0);
                        *e += chunk_chars;
                        *e
                    };
                    let stream_len = self.stream_text_chars.get(&id).copied().unwrap_or(0);
                    let total_chars = stream_len + reason_len;
                    self.stream_char_counts.insert(id.clone(), total_chars);
                    self.update_stream_rate(&id, total_chars);
                    if matches!(&self.screen, Screen::Conversation(curr) if curr == &id) {
                        self.stream_reasoning.push_str(&chunk);
                        if self.scroll_at_bottom {
                            self.scroll_to_bottom_request = true;
                        }
                    }
                }
                Msg::Speech(update) => match update {
                    crate::speech::SpeechUpdate::Partial(partial) => {
                        let combined = if self.speech_base_text.trim().is_empty() {
                            partial
                        } else if self.speech_base_text.ends_with(' ')
                            || self.speech_base_text.ends_with('\n')
                        {
                            format!("{}{}", self.speech_base_text, partial)
                        } else {
                            format!("{} {}", self.speech_base_text, partial)
                        };
                        if self.listening_home {
                            self.composer = combined.clone();
                            self.set_draft(HOME_DRAFT_KEY, combined);
                        } else {
                            self.chat_input = combined.clone();
                            if let Screen::Conversation(curr) = self.screen.clone() {
                                self.set_draft(&curr, combined);
                            }
                        }
                    }
                    crate::speech::SpeechUpdate::Transcribing => {
                        let stt_name = if self.prefs.live_stt_model.trim().is_empty() {
                            "kyutai/stt-1b-en_fr"
                        } else {
                            self.prefs.live_stt_model.trim()
                        };
                        self.toast(
                            self.tr(
                                &format!("⏳ Transcribing voice with {stt_name}…"),
                                &format!("⏳ Transcription vocale avec {stt_name} en cours…"),
                            ),
                            false,
                        );
                    }
                    crate::speech::SpeechUpdate::Finished(result) => {
                        self.listening = false;
                        match result {
                            Ok(text) => {
                                let combined = if self.speech_base_text.trim().is_empty() {
                                    text
                                } else if self.speech_base_text.ends_with(' ')
                                    || self.speech_base_text.ends_with('\n')
                                {
                                    format!("{}{}", self.speech_base_text, text)
                                } else {
                                    format!("{} {}", self.speech_base_text, text)
                                };
                                if self.listening_home {
                                    self.composer = combined.clone();
                                    self.set_draft(HOME_DRAFT_KEY, combined);
                                } else {
                                    self.chat_input = combined.clone();
                                    if let Screen::Conversation(curr) = self.screen.clone() {
                                        self.set_draft(&curr, combined);
                                    }
                                }
                                let stt_name = if self.prefs.live_stt_model.trim().is_empty() {
                                    "kyutai/stt-1b-en_fr"
                                } else {
                                    self.prefs.live_stt_model.trim()
                                };
                                self.toast(
                                    self.tr(
                                        &format!("✓ Voice transcribed ({stt_name})."),
                                        &format!("✓ Voix transcrite ({stt_name})."),
                                    ),
                                    false,
                                );
                            }
                            Err(error) => {
                                if error.contains("privacy policy")
                                    || error.contains("0x80045509")
                                {
                                    self.speech_help_open = true;
                                } else if error == "nothing was recognized" {
                                    self.toast(
                                        self.tr(
                                            "No speech detected. Check your microphone.",
                                            "Aucune voix détectée. Vérifiez votre microphone.",
                                        ),
                                        false,
                                    );
                                } else if error != "speech cancelled" {
                                    self.toast(error, true);
                                }
                            }
                        }
                    }
                },
                Msg::LiveVoice(ev) => match ev {
                    crate::speech::LiveVoiceEvent::PhaseChanged(phase) => {
                        self.live_phase = phase;
                        if phase == crate::speech::LiveVoicePhase::Idle {
                            self.live_audio_level = 0.0;
                        }
                    }
                    crate::speech::LiveVoiceEvent::AudioLevel(level) => {
                        self.live_audio_level = level;
                    }
                    crate::speech::LiveVoiceEvent::UserTranscript(user_text) => {
                        self.live_pending_user = Some(user_text);
                    }
                    crate::speech::LiveVoiceEvent::AssistantTurn {
                        reasoning,
                        reply,
                        model_used,
                    } => {
                        let user_text = self
                            .live_pending_user
                            .take()
                            .unwrap_or_else(|| "…".to_string());
                        self.live_turns.push(LiveTurn {
                            user_text,
                            reasoning,
                            reply,
                            model_used,
                        });
                        if self.live_turns.len() > 40 {
                            self.live_turns.remove(0);
                        }
                    }
                    crate::speech::LiveVoiceEvent::Error(err) => {
                        self.live_error = Some(err);
                        self.live_running = false;
                        self.live_phase = crate::speech::LiveVoicePhase::Idle;
                        self.live_audio_level = 0.0;
                    }
                    crate::speech::LiveVoiceEvent::Stopped => {
                        self.live_running = false;
                        self.live_phase = crate::speech::LiveVoicePhase::Idle;
                        self.live_audio_level = 0.0;
                    }
                },
                Msg::Git(files) => {
                    self.git_files = files;
                }
                Msg::GitDiff(path, diff) => {
                    self.git_diff = Some((path, diff));
                }
                Msg::ConnectionTest(result) => {
                    self.testing_connection = false;
                    match result {
                        Ok(ms) => {
                            let msg = self.tr(
                                &format!("Connection successful ({ms} ms)"),
                                &format!("Connexion reussie ({ms} ms)"),
                            );
                            self.connection_status = Some((true, msg.clone()));
                            self.toast(msg, false);
                        }
                        Err(err) => {
                            let msg = self.tr(
                                &format!("Connection failed: {err}"),
                                &format!("Echec de connexion : {err}"),
                            );
                            self.connection_status = Some((false, msg.clone()));
                            self.toast(msg, true);
                        }
                    }
                }
                Msg::GitHubVerified(result) => {
                    self.github_busy = false;
                    match result {
                        Ok((login, _scope)) => {
                            self.github.enabled = true;
                            self.github.login = login.clone();
                            let _ = crate::github::save_settings(&self.github);
                            self.github_connect_modal_open = false;
                            self.toast(
                                self.tr(
                                    &format!("GitHub connected as {login}."),
                                    &format!("GitHub connecté en tant que {login}."),
                                ),
                                false,
                            );
                            self.ensure_github_repos_loaded(true);
                            if self.updater.auto_check {
                                self.trigger_update_check(false);
                            }
                        }
                        Err(err) => {
                            // A rejected token must not keep pretending to be stored.
                            self.github_token_input.clear();
                            self.toast(
                                self.tr(
                                    &format!("GitHub token rejected: {err}"),
                                    &format!("Jeton GitHub refusé : {err}"),
                                ),
                                true,
                            );
                        }
                    }
                }
                Msg::GitHubRepos(result) => {
                    self.github_busy = false;
                    let was_silent = self.github_fetch_silent;
                    self.github_fetch_silent = false;
                    match result {
                        Ok(repos) => {
                            let prev_names: HashSet<String> = self
                                .github_remotes
                                .iter()
                                .map(|r| r.full_name.to_lowercase())
                                .collect();
                            let had_prev = !prev_names.is_empty();
                            let newly_discovered: Vec<String> = if had_prev {
                                repos
                                    .iter()
                                    .filter(|r| !prev_names.contains(&r.full_name.to_lowercase()))
                                    .map(|r| r.full_name.clone())
                                    .collect()
                            } else {
                                Vec::new()
                            };
                            self.github_remotes = repos;
                            if self.github_pick_repo.is_empty()
                                || !self
                                    .github_remotes
                                    .iter()
                                    .any(|r| r.full_name.eq_ignore_ascii_case(&self.github_pick_repo))
                            {
                                self.github_pick_repo = self
                                    .github_remotes
                                    .first()
                                    .map(|repo| repo.full_name.clone())
                                    .unwrap_or_default();
                            }
                            if !newly_discovered.is_empty() {
                                let preview = newly_discovered
                                    .iter()
                                    .take(2)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                self.toast(
                                    self.tr(
                                        &format!("New GitHub repository synced: {preview}"),
                                        &format!("Nouveau dépôt GitHub synchronisé : {preview}"),
                                    ),
                                    false,
                                );
                            } else if !was_silent {
                                let count = self.github_remotes.len();
                                self.toast(
                                    self.tr(
                                        &format!("{count} GitHub repository(ies) available."),
                                        &format!("{count} dépôt(s) GitHub disponible(s)."),
                                    ),
                                    false,
                                );
                            }
                        }
                        Err(err) => {
                            if !was_silent {
                                self.toast(err, true);
                            }
                        }
                    }
                }
                Msg::GitHubAction(result) => {
                    self.github_busy = false;
                    match result {
                        Ok(message) => self.toast(message, false),
                        Err(err) => self.toast(err, true),
                    }
                }
                Msg::GitHubRepoCloned(result) => {
                    self.github_busy = false;
                    match result {
                        Ok((local_path, cfg)) => {
                            let full_name = cfg.full_name.clone();
                            if let Some(existing) = self
                                .github
                                .repos
                                .iter_mut()
                                .find(|r| r.full_name.eq_ignore_ascii_case(&full_name))
                            {
                                existing.local_path = local_path.clone();
                                existing.branch = cfg.branch.clone();
                                existing.default_branch = cfg.default_branch.clone();
                            } else {
                                self.github.repos.push(cfg);
                            }
                            let _ = crate::github::save_settings(&self.github);
                            self.select_project_workspace(Some(local_path.clone()));
                            self.refresh_project_branches();
                            self.refresh_git();
                            self.push_toast(
                                Some(format!("Dépôt GitHub prêt ✓ · {full_name}")),
                                self.tr(
                                    &format!("Synced & active in workspace: {local_path}"),
                                    &format!("Cloné / mis à jour (git pull) et activé dans la conversation : {local_path}"),
                                ),
                                false,
                                None,
                            );
                        }
                        Err(err) => self.push_toast(
                            Some("Erreur GitHub Pull / Clone".to_string()),
                            err,
                            true,
                            None,
                        ),
                    }
                }
                Msg::PromptEnhanced(target, result) => {
                    self.enhancing_target = None;
                    match result {
                        Ok(enhanced) => {
                            match target {
                                EnhanceTarget::Home => self.composer = enhanced,
                                EnhanceTarget::Conversation(id) => {
                                    if matches!(&self.screen, Screen::Conversation(cur) if cur == &id) {
                                        self.chat_input = enhanced;
                                    } else {
                                        // User navigated away: keep the improved prompt as a draft
                                        // of that conversation instead of dropping it.
                                        self.set_draft(&id, enhanced);
                                    }
                                }
                            }
                            self.toast(
                                self.tr("Prompt enhanced with AI.", "Prompt amélioré par l'IA."),
                                false,
                            );
                        }
                        Err(err) => self.toast(err, true),
                    }
                }
                Msg::ContextCondensed(conv_id, result) => {
                    self.condensing_context = false;
                    match result {
                        Ok((removed, used_llm)) if removed > 0 => {
                            if matches!(&self.screen, Screen::Conversation(curr) if curr == &conv_id) {
                                self.load_conversation_view(conv_id);
                            }
                            let msg = if used_llm {
                                self.tr(
                                    &format!("Context condensed via AI ({removed} events compressed)"),
                                    &format!("Contexte condensé par l'IA ({removed} événements compressés)"),
                                )
                            } else {
                                self.tr(
                                    &format!("Context compacted ({removed} events)"),
                                    &format!("Contexte compacté ({removed} événements)"),
                                )
                            };
                            self.toast(msg, false);
                        }
                        Ok(_) => {
                            self.toast(
                                self.tr(
                                    "Context is already compact.",
                                    "Le contexte est déjà compact.",
                                ),
                                false,
                            );
                        }
                        Err(err) => self.toast(err, true),
                    }
                }
                Msg::SkillImported(result) => {
                    self.importing_skill = false;
                    match result {
                        Ok(names) => {
                            self.skill_github_url.clear();
                            let joined = names.join(", ");
                            self.toast(
                                self.tr(
                                    &format!("Imported {} skill(s): {joined}", names.len()),
                                    &format!("{} compétence(s) importée(s) : {joined}", names.len()),
                                ),
                                false,
                            );
                        }
                        Err(err) => self.toast(err, true),
                    }
                }
                Msg::BtwAnswer { generation, result } => {
                    if generation == self.btw_gen {
                        self.btw_loading = false;
                        self.btw_cancel = None;
                        self.btw_open = true;
                        self.btw_answer = Some(result);
                    }
                }
                Msg::LiveTtsFinished(generation) => {
                    if generation == self.live_tts_gen {
                        self.live_tts_playing = false;
                        self.live_tts_cancel = None;
                    }
                }
                Msg::InitialStateLoaded(payload) => {
                    self.apply_initial_state(*payload);
                }
                Msg::ExplorerTreeLoaded { key, result } => {
                    if self.explorer_tree_inflight_key.as_ref() == Some(&key) {
                        self.explorer_tree_inflight_key = None;
                    }
                    self.explorer_tree_key = Some(key);
                    self.explorer_tree_cache = Some(result);
                }
                Msg::TextureDecoded { key, result } => match result {
                    Ok((w, h, rgba)) => {
                        let color = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                        let tex = self
                            .ctx
                            .load_texture(&key, color, egui::TextureOptions::LINEAR);
                        self.cache_texture_entry(key, TextureEntry::Ready(tex));
                    }
                    Err(_) => {
                        self.cache_texture_entry(key, TextureEntry::Failed);
                    }
                },
                Msg::DirMtimesLoaded(items) => {
                    let now = Instant::now();
                    let mut changed = false;
                    for (path, ts) in items {
                        self.dir_mtime_inflight.remove(&path);
                        let prev = self.dir_mtime_cache.get(&path).map(|(_, s)| s.as_str());
                        if prev != Some(ts.as_str()) {
                            changed = true;
                        }
                        self.dir_mtime_cache.insert(path, (now, ts));
                    }
                    if changed {
                        self.bump_conversations_version();
                    }
                }
                Msg::FileReverted { file_path, result } => match result {
                    Ok(action) => {
                        self.toast(
                            self.tr(
                                &format!("Reverted {file_path} ({action})."),
                                &format!("{file_path} restauré ({action})."),
                            ),
                            false,
                        );
                        self.refresh_git();
                        self.explorer_refresh_nonce = self.explorer_refresh_nonce.wrapping_add(1);
                    }
                    Err(err) => self.toast(err, true),
                },
                Msg::ConversationForked(result) => match result {
                    Ok(forked) => {
                        let fid = forked.id.clone();
                        self.conversations.insert(0, forked);
                        self.sync_workspaces();
                        self.show_conversation(fid);
                        self.toast(
                            self.tr("Branched conversation created.", "Branche créée."),
                            false,
                        );
                    }
                    Err(err) => self.toast(err, true),
                },
                Msg::ClipboardImageSaved {
                    composer_key,
                    result,
                } => match result {
                    Ok(path) => {
                        let list = self.composer_images.entry(composer_key).or_default();
                        if !list.contains(&path) {
                            list.push(path);
                        }
                        self.toast(
                            self.tr(
                                "Image pasted from clipboard (Ctrl+V).",
                                "Image collée depuis le presse-papiers (Ctrl+V).",
                            ),
                            false,
                        );
                    }
                    Err(_) => {
                        self.toast(
                            self.tr(
                                "Could not save the pasted image.",
                                "Impossible d'enregistrer l'image collée.",
                            ),
                            true,
                        );
                    }
                },
                Msg::FilesPickedForComposer(paths) => {
                    if !paths.is_empty() {
                        self.attach_paths(paths);
                    }
                }
                Msg::UpdateChecked { manual, result } => {
                    self.updater_checking = false;
                    self.updater.last_checked_at = chrono::Utc::now().to_rfc3339();
                    let _ = crate::updater::save_settings(&self.updater);
                    match result {
                        Ok(info) => {
                            let avail = info.update_available;
                            let ver = info.remote_version.clone();
                            let msg_line = info.commit_message.clone();
                            self.updater_error = None;
                            self.updater_last_check = Some(info);
                            if avail {
                                if self.updater.auto_install {
                                    self.trigger_apply_update();
                                } else {
                                    self.toast(
                                        self.tr(
                                            &format!("Update v{ver} available (GitHub Release): {msg_line}"),
                                            &format!("Mise à jour v{ver} disponible (Release GitHub) : {msg_line}"),
                                        ),
                                        false,
                                    );
                                }
                            } else if manual {
                                let cur = crate::updater::CURRENT_VERSION;
                                self.toast(
                                    self.tr(
                                        &format!("MashFlow v{cur} is up to date (latest release: v{ver})."),
                                        &format!("MashFlow v{cur} est à jour (dernière release : v{ver})."),
                                    ),
                                    false,
                                );
                            }
                        }
                        Err(err) => {
                            self.updater_error = Some(err.clone());
                            if manual {
                                self.toast(err, true);
                            }
                        }
                    }
                }
                Msg::UpdateApplied(result) => {
                    self.updater_installing = false;
                    match result {
                        Ok(msg) => {
                            self.updater = crate::updater::load_settings();
                            if let Some(ref mut last) = self.updater_last_check {
                                last.update_available = false;
                            }
                            self.toast(msg, false);
                            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(err) => {
                            self.updater_error = Some(err.clone());
                            self.toast(err, true);
                        }
                    }
                }
                Msg::ProviderModelsFetched {
                    provider_id,
                    silent,
                    result,
                } => {
                    self.fetching_models_for.remove(&provider_id);
                    match result {
                        Ok((models, base_override, limits)) => {
                            let has_limits = !limits.is_empty();
                            if has_limits {
                                self.llm.apply_model_limits(&provider_id, &limits);
                                self.settings_draft.apply_model_limits(&provider_id, &limits);
                                self.invalidate_context_tokens();
                            }
                            if !models.is_empty() {
                                {
                                    let entry = self.llm.entry_mut(&provider_id);
                                    entry.cached_models = models.clone();
                                    if let Some(ref new_base) = base_override {
                                        entry.base_url = new_base.clone();
                                    }
                                    if entry.model.trim().is_empty()
                                        || !models.iter().any(|m| m == &entry.model)
                                    {
                                        entry.model = models[0].clone();
                                    }
                                }
                                {
                                    let draft_entry = self.settings_draft.entry_mut(&provider_id);
                                    draft_entry.cached_models = models.clone();
                                    if let Some(ref new_base) = base_override {
                                        draft_entry.base_url = new_base.clone();
                                    }
                                    if draft_entry.model.trim().is_empty()
                                        || !models.iter().any(|m| m == &draft_entry.model)
                                    {
                                        draft_entry.model = models[0].clone();
                                    }
                                }
                                if self.settings_provider == provider_id {
                                    if let Some(ref new_base) = base_override {
                                        self.settings_base_url = new_base.clone();
                                    }
                                    if self.settings_model.trim().is_empty()
                                        || !models.iter().any(|m| m == &self.settings_model)
                                    {
                                        self.settings_model = models[0].clone();
                                    }
                                }
                                self.invalidate_context_tokens();
                                let _ = self.llm.save();
                                if !silent {
                                    let p_name = crate::providers::provider(&provider_id).label;
                                    let active_model_for_p = self.llm.model_for(&provider_id);
                                    let ctx_lim = self
                                        .llm
                                        .context_limit_for(&provider_id, &active_model_for_p);
                                    let ctx_label = if ctx_lim >= 1_000_000 {
                                        format!("{}M ctx", ctx_lim / 1_000_000)
                                    } else {
                                        format!("{}K ctx", (ctx_lim + 500) / 1_000)
                                    };
                                    self.toast(
                                        self.tr(
                                            &format!(
                                                "{} models fetched via API ({p_name} · {ctx_label}) ✓",
                                                models.len()
                                            ),
                                            &format!(
                                                "{} modèles récupérés via l'API ({p_name} · {ctx_label}) ✓",
                                                models.len()
                                            ),
                                        ),
                                        false,
                                    );
                                }
                            } else if has_limits {
                                let _ = self.llm.save();
                            }
                        }
                        Err(err) => {
                            if !silent {
                                self.toast(err, true);
                            }
                        }
                    }
                }
                Msg::PublicCatalogFetched(Ok(catalog)) => {
                    let mut changed = false;
                    for (provider_id, models) in catalog {
                        if models.is_empty() {
                            continue;
                        }
                        // Persist discovered public-catalog context/output limits for cloud providers
                        // (never overwrite local/ollama live-probed limits with cloud catalog defaults).
                        if !crate::providers::is_local_provider(&provider_id) {
                            let mut discovered = std::collections::BTreeMap::new();
                            for m in &models {
                                if let Some(lim) =
                                    crate::providers::lookup_discovered_limits(m, &provider_id)
                                {
                                    discovered.insert(m.clone(), lim);
                                }
                            }
                            if !discovered.is_empty() {
                                self.llm.apply_model_limits(&provider_id, &discovered);
                                self.settings_draft.apply_model_limits(&provider_id, &discovered);
                                changed = true;
                            }
                        }
                        {
                            let entry = self.llm.entry_mut(&provider_id);
                            if entry.cached_models.is_empty() {
                                entry.cached_models = models.clone();
                                if entry.model.trim().is_empty()
                                    || !models.iter().any(|m| m == &entry.model)
                                {
                                    entry.model = models[0].clone();
                                }
                                changed = true;
                            }
                        }
                        {
                            let draft_entry = self.settings_draft.entry_mut(&provider_id);
                            if draft_entry.cached_models.is_empty() {
                                draft_entry.cached_models = models.clone();
                                if draft_entry.model.trim().is_empty()
                                    || !models.iter().any(|m| m == &draft_entry.model)
                                {
                                    draft_entry.model = models[0].clone();
                                }
                            }
                        }
                        if self.settings_provider == provider_id
                            && (self.settings_model.trim().is_empty()
                                || !models.iter().any(|m| m == &self.settings_model))
                        {
                            self.settings_model = models[0].clone();
                        }
                    }
                    if changed {
                        self.invalidate_context_tokens();
                        let _ = self.llm.save();
                    }
                }
                Msg::PublicCatalogFetched(Err(_)) => {}
                Msg::ProjectBranchesLoaded {
                    workspace,
                    active,
                    branches,
                } => {
                    if self.current_project_dir().as_deref() == Some(workspace.as_str()) {
                        if !active.is_empty() {
                            self.active_git_branch = active;
                        }
                        if !branches.is_empty() {
                            self.project_git_branches = branches;
                        }
                    }
                }
                Msg::GitBranchSwitched {
                    workspace,
                    target,
                    result,
                } => {
                    let is_current_ws =
                        self.current_project_dir().as_deref() == Some(workspace.as_str());
                    match result {
                        Ok((active, branches)) => {
                            if is_current_ws {
                                self.active_git_branch = active;
                                if !branches.is_empty() {
                                    self.project_git_branches = branches;
                                }
                            }
                            self.toast(format!("Branche active : {target}"), false);
                        }
                        Err(err) => {
                            if is_current_ws {
                                self.refresh_project_branches();
                            }
                            self.toast(
                                format!("Impossible de basculer sur {target} : {err}"),
                                true,
                            );
                        }
                    }
                }
                Msg::ProviderOAuthCompleted {
                    provider_id,
                    result,
                } => {
                    if self.oauth_in_progress_for.as_deref() == Some(provider_id.as_str()) {
                        self.oauth_in_progress_for = None;
                    }
                    match result {
                        Ok((token, source)) => {
                            self.llm.entry_mut(&provider_id).api_key = token.clone();
                            self.llm.save();
                            self.settings_draft = self.llm.clone();
                            if self.llm.active == provider_id
                                || self.settings_provider == provider_id
                            {
                                self.settings_api_key = token;
                            }
                            self.toast(
                                self.tr(
                                    &format!("Connected via {source} ✓"),
                                    &format!("Compte connecté via {source} ✓"),
                                ),
                                false,
                            );
                            self.refresh_provider_models(&provider_id, false);
                        }
                        Err(err) => {
                            if !err.contains("annulée") {
                                self.toast(err, true);
                            }
                        }
                    }
                }
                Msg::FilesPickedForExplorer {
                    root_path,
                    cur_dir,
                    files,
                } => {
                    self.explorer_upload_picking = false;
                    if !files.is_empty() {
                        match import_files_to_workspace_dir(
                            &root_path,
                            &cur_dir,
                            &files,
                            EXPLORER_MAX_UPLOAD_BYTES,
                        ) {
                            Ok(rels) => {
                                self.explorer_error = None;
                                self.explorer_refresh_nonce =
                                    self.explorer_refresh_nonce.wrapping_add(1);
                                if let Some(last) = rels.last() {
                                    self.open_explorer_preview(&root_path, last);
                                }
                                for r in &rels {
                                    self.append_attachment_text(&format!("[File: @{r}]"));
                                }
                                self.toast(
                                    self.tr(
                                        &format!("{} file(s) uploaded.", rels.len()),
                                        &format!(
                                            "{} fichier(s) importé(s) sans collision.",
                                            rels.len()
                                        ),
                                    ),
                                    false,
                                );
                            }
                            Err(err) => {
                                self.explorer_error = Some(err);
                            }
                        }
                    }
                }
                Msg::Engine(EngineMsg::Done(id)) => {
                    self.engines.remove(&id);
                    self.stream_texts.remove(&id);
                    self.stream_reasonings.remove(&id);
                    self.stream_started_at.remove(&id);
                    self.stream_char_counts.remove(&id);
                    self.stream_text_chars.remove(&id);
                    self.stream_reasoning_chars.remove(&id);
                    self.stream_rate_samples.remove(&id);
                    self.live_tokens_per_sec = None;
                    if matches!(&self.screen, Screen::Conversation(curr) if curr == &id) {
                        self.stream_text.clear();
                        self.stream_reasoning.clear();
                        self.live_reasoning_expanded = false;
                        if self.scroll_at_bottom {
                            self.scroll_to_bottom_request = true;
                        }
                    }
                    self.pull_new_events(&id);
                    // Freeze the speed on the value actually reported by the provider.
                    self.last_tokens_per_sec = if self.usage.last_tokens_per_sec > 0.1 {
                        self.usage.last_tokens_per_sec
                    } else {
                        0.0
                    };
                    if self.right_panel_tab == RightPanelTab::Review {
                        self.refresh_git();
                    }
                    let next_queued = self
                        .queued_prompts
                        .get_mut(&id)
                        .and_then(|q| if q.is_empty() { None } else { Some(q.remove(0)) });
                    if let Some(next_text) = next_queued {
                        self.send_message(id.clone(), next_text);
                    } else if let Some(text) = self.pending_messages.remove(&id) {
                        self.send_message(id.clone(), text);
                    } else {
                        let conv_info = self
                            .conversations
                            .iter()
                            .find(|c| c.id == id)
                            .map(|c| {
                                (
                                    c.title.clone(),
                                    c.execution_status.as_deref() == Some("error"),
                                    c.execution_status.as_deref() == Some("paused"),
                                    c.parent_id.is_some(),
                                )
                            });
                        if let Some((conv_title, is_err, is_paused, is_subagent)) = conv_info {
                            if !is_subagent && (!is_paused || store::read_pending_question(&id).is_some()) {
                                self.trigger_completion_notification(&id, &conv_title, is_err);
                            }
                        }
                    }
                }
            }
        }
    }

    fn visible_conversations(&self) -> Vec<Conversation> {
        let max_days = self.prefs.sidebar_max_days;
        let active_id = match &self.screen {
            Screen::Conversation(id) => Some(id.as_str()),
            _ => None,
        };
        self.conversations
            .iter()
            .filter(|c| c.parent_id.is_none())
            .filter(|c| self.prefs.show_archived || !self.prefs.archived.iter().any(|a| a == &c.id))
            .filter(|c| {
                if max_days == 0 {
                    return true;
                }
                if active_id == Some(c.id.as_str())
                    || self.engines.contains_key(&c.id)
                    || self.prefs.pinned.iter().any(|p| p == &c.id)
                {
                    return true;
                }
                crate::model::is_within_days(&c.updated_at, max_days)
            })
            .cloned()
            .collect()
    }

    /// PERF-14: Returns the cached modification time of a project folder without blocking the UI.
    /// Any stale/missing paths are batched into a single background `std::fs::metadata` worker.
    fn dir_mtime_cached_or_queue(&mut self, path: &str, pending_fetch: &mut Vec<String>) -> String {
        if let Some((computed_at, ts)) = self.dir_mtime_cache.get(path) {
            if computed_at.elapsed() < Duration::from_secs(120) {
                return ts.clone();
            }
        }
        if !self.dir_mtime_inflight.contains(path) {
            self.dir_mtime_inflight.insert(path.to_string());
            pending_fetch.push(path.to_string());
        }
        self.dir_mtime_cache
            .get(path)
            .map(|(_, ts)| ts.clone())
            .unwrap_or_default()
    }

    fn spawn_dir_mtime_worker(&self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let results: Vec<(String, String)> = paths
                .into_iter()
                .map(|path| {
                    let ts = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .map(|mtime| chrono::DateTime::<chrono::Utc>::from(mtime).to_rfc3339())
                        .unwrap_or_default();
                    (path, ts)
                })
                .collect();
            deliver(&tx, &ctx, Msg::DirMtimesLoaded(results));
        });
    }

    /// Returns `(group_key, project_name, conversations, project_path)` for all projects,
    /// sorted with the most recently modified/active projects at the top.
    /// PERF-14: Memoized behind `conversations_version` (invalidated when conversations, prefs,
    /// workspaces, or async `dir_mtime` results change).
    fn project_groups(&mut self) -> Vec<(String, String, Vec<Conversation>, String)> {
        if let Some((ver, ref cached)) = self.cached_project_groups {
            if ver == self.conversations_version {
                return cached.clone();
            }
        }
        let mut map: BTreeMap<String, (String, Vec<Conversation>, String)> = BTreeMap::new();
        for ws in &self.workspaces {
            let norm = crate::model::normalize_workspace_path(&ws.path);
            if norm.is_empty() {
                continue;
            }
            let key = norm.to_lowercase();
            let label = crate::model::workspace_label(&norm);
            map.entry(key).or_insert_with(|| (label, Vec::new(), norm));
        }
        for conversation in self.visible_conversations() {
            if let Some(norm) = conversation.normalized_workspace() {
                let key = norm.to_lowercase();
                let label = crate::model::workspace_label(&norm);
                let entry = map
                    .entry(key)
                    .or_insert_with(|| (label, Vec::new(), norm.clone()));
                entry.1.push(conversation);
            }
        }
        let mut pending_mtimes: Vec<String> = Vec::new();
        let mut decorated: Vec<(
            String,
            String,
            Vec<Conversation>,
            String,
            String,
            usize,
            usize,
        )> = map
            .into_iter()
            .map(|(key, (label, mut list, path))| {
                list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                let chat_ts = list
                    .first()
                    .map(|c| c.updated_at.clone())
                    .unwrap_or_default();
                let fs_ts = self.dir_mtime_cached_or_queue(&path, &mut pending_mtimes);
                let recency_ts = if chat_ts >= fs_ts { chat_ts } else { fs_ts };
                let pin_idx = self
                    .prefs
                    .pinned_projects
                    .iter()
                    .position(|p| {
                        crate::model::normalize_workspace_path(p).eq_ignore_ascii_case(&path)
                    })
                    .unwrap_or(usize::MAX);
                let order_idx = self
                    .prefs
                    .workspace_paths
                    .iter()
                    .position(|p| {
                        crate::model::normalize_workspace_path(p).eq_ignore_ascii_case(&path)
                    })
                    .unwrap_or(usize::MAX);
                (key, label, list, path, recency_ts, order_idx, pin_idx)
            })
            .collect();
        self.spawn_dir_mtime_worker(pending_mtimes);
        decorated.sort_by(|a, b| {
            a.6.cmp(&b.6)
                .then_with(|| b.4.cmp(&a.4))
                .then_with(|| a.5.cmp(&b.5))
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });
        let out: Vec<(String, String, Vec<Conversation>, String)> = decorated
            .into_iter()
            .map(|(key, label, list, path, _, _, _)| (key, label, list, path))
            .collect();
        self.cached_project_groups = Some((self.conversations_version, out.clone()));
        out
    }

    /// PERF-14: Memoized filtered history list keyed by `(conversations_version, query, project, status)`.
    pub(super) fn filtered_history_conversations(&mut self) -> Vec<Conversation> {
        let key = (
            self.conversations_version,
            self.history_query.clone(),
            self.history_project_filter.clone(),
            self.history_status_filter.clone(),
        );
        if self.cached_history_key == key {
            return self.cached_history_list.clone();
        }
        let q = self.history_query.trim().to_lowercase();
        let proj_filter = self.history_project_filter.clone();
        let status_filter = self.history_status_filter.clone();
        let mut list: Vec<Conversation> = self
            .conversations
            .iter()
            .filter(|c| c.parent_id.is_none())
            .filter(|c| {
                if !q.is_empty() {
                    let in_title = c.title.to_lowercase().contains(&q);
                    let in_ws = c
                        .normalized_workspace()
                        .map(|w| w.to_lowercase().contains(&q))
                        .unwrap_or(false);
                    if !in_title && !in_ws {
                        return false;
                    }
                }
                if !proj_filter.is_empty() {
                    let norm = c.normalized_workspace().unwrap_or_default();
                    if !norm.eq_ignore_ascii_case(&proj_filter) {
                        return false;
                    }
                }
                match status_filter.as_str() {
                    "running" => {
                        self.engines.contains_key(&c.id)
                            || c.execution_status.as_deref() == Some("running")
                    }
                    "finished" => c.execution_status.as_deref() == Some("finished"),
                    "error" => matches!(
                        c.execution_status.as_deref(),
                        Some("error" | "stuck")
                    ),
                    "pinned" => self.prefs.pinned.iter().any(|p| p == &c.id),
                    _ => true,
                }
            })
            .cloned()
            .collect();
        list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        self.cached_history_key = key;
        self.cached_history_list = list.clone();
        list
    }

    /// Returns visible conversations that are not assigned to any project folder.
    fn unassigned_conversations(&self) -> Vec<Conversation> {
        let mut list: Vec<Conversation> = self
            .visible_conversations()
            .into_iter()
            .filter(|c| c.normalized_workspace().is_none())
            .collect();
        list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        list
    }

    fn conversations_by_recent(&self) -> Vec<Conversation> {
        let mut list = self.visible_conversations();
        list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        list
    }

    fn pinned(&self) -> Vec<Conversation> {
        self.prefs
            .pinned
            .iter()
            .filter_map(|id| self.conversations.iter().find(|c| &c.id == id).cloned())
            .filter(|c| self.prefs.show_archived || !self.prefs.archived.iter().any(|a| a == &c.id))
            .collect()
    }

}

enum CommandAction {
    NewChat,
    History,
    Conversation(String),
    Settings,
    Customize,
    Automate,
    ToggleSidebar,
}

enum Action {
    Grouped(bool),
    ShowArchived(bool),
    NewThread(Option<String>),
    AddProjectFolder,
    Rename(String),
    TogglePin(String),
    TogglePinProject(Option<String>),
    Delete(String, String),
    OpenPanelTab(RightPanelTab),
    OpenCustomize,
    OpenAutomations,
}

fn palette_row(ui: &mut egui::Ui, label: &str) -> bool {
    palette_row_with_detail(ui, label, "")
}

fn palette_row_with_detail(ui: &mut egui::Ui, label: &str, detail: &str) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(rect, 5.0, SURFACE_RAISED);
    }
    ui.painter().with_clip_rect(rect).text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.0),
        if response.hovered() { TEXT } else { TEXT_SOFT },
    );
    if !detail.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            detail,
            egui::FontId::proportional(11.0),
            DIM,
        );
    }
    response.clicked()
}
fn draw_status_dot(
    painter: &egui::Painter,
    center: egui::Pos2,
    status: DotStatus,
    sandbox_status: Option<&str>,
) {
    if sandbox_status == Some("MISSING") {
        painter.circle_filled(center, 3.0, MUTED);
        return;
    }
    match status {
        DotStatus::Finished => theme::check(painter, center, 11.0, GREEN),
        DotStatus::Working | DotStatus::Idle => {
            painter.circle_filled(center, 3.0, GREEN);
        }
        DotStatus::Paused => {
            painter.circle_filled(center, 3.0, MUTED);
        }
        DotStatus::Error => {
            painter.circle_filled(center, 3.0, RED);
        }
    }
}

/// Height (in points) needed to render `text` wrapped at `wrap_width` with `font`.
/// Used to grow the prompt composer instead of clipping long prompts.
/// Characters → output tokens estimate (≈4 chars per token).
fn estimate_tokens(chars: usize) -> f32 {
    chars as f32 / 4.0
}

/// Removes every `[Image: <path>]` token from `text` and records it under `key` so the
/// path becomes a real attachment of the composer that contained it.
fn extract_image_tokens(text: &mut String, key: &str, out: &mut Vec<(String, String)>) {
    const TOKEN: &str = "[Image: ";
    if !text.contains(TOKEN) {
        return;
    }
    let mut cur = text.as_str();
    let mut rebuilt = String::with_capacity(cur.len());
    while let Some(start) = cur.find(TOKEN) {
        rebuilt.push_str(&cur[..start]);
        let after_start = &cur[start + TOKEN.len()..];
        match after_start.find(']') {
            Some(end) => {
                let path = after_start[..end].trim().to_string();
                if !path.is_empty() {
                    out.push((key.to_string(), path));
                }
                cur = &after_start[end + 1..];
            }
            None => {
                rebuilt.push_str(&cur[start..]);
                cur = "";
                break;
            }
        }
    }
    rebuilt.push_str(cur);
    *text = rebuilt.trim_matches('\n').trim().to_string();
}

/// Speed in tokens/second computed from a sliding window of `(captured_at, total_chars)`
/// samples. Returns `fallback` while the window holds a single sample.
fn windowed_token_rate(
    samples: &std::collections::VecDeque<(Instant, usize)>,
    fallback: f32,
) -> f32 {
    if samples.len() < 2 {
        return fallback;
    }
    let (Some(first), Some(last)) = (samples.front(), samples.back()) else {
        return fallback;
    };
    let dt = last.0.saturating_duration_since(first.0).as_secs_f32();
    if dt <= 0.05 {
        return fallback;
    }
    let chars = last.1.saturating_sub(first.1);
    estimate_tokens(chars) / dt
}

fn wrapped_text_height(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    wrap_width: f32,
) -> f32 {
    if text.is_empty() || wrap_width <= 1.0 {
        return 0.0;
    }
    ui.painter()
        .layout(
            text.to_string(),
            font,
            egui::Color32::PLACEHOLDER,
            wrap_width,
        )
        .size()
        .y
}

fn truncate_text_to_px(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    max_width: f32,
) -> Arc<egui::Galley> {
    let available = max_width.max(0.0);
    let clean: String = text.lines().next().unwrap_or(text).to_string();
    let full_galley = painter.layout_no_wrap(clean.clone(), font.clone(), color);
    if full_galley.size().x <= available {
        return full_galley;
    }
    let chars: Vec<char> = clean.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = painter.layout_no_wrap("…".to_string(), font.clone(), color);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let candidate = if mid == 0 {
            "…".to_string()
        } else {
            let prefix: String = chars[..mid].iter().collect();
            format!("{}…", prefix.trim_end())
        };
        let gal = painter.layout_no_wrap(candidate, font.clone(), color);
        if gal.size().x <= available {
            best = gal;
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    best
}

pub(super) fn truncate_str_to_px(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    max_width: f32,
) -> String {
    let available = max_width.max(0.0);
    let clean: String = text.lines().next().unwrap_or(text).to_string();
    let full = painter.layout_no_wrap(clean.clone(), font.clone(), egui::Color32::WHITE);
    if full.size().x <= available {
        return clean;
    }
    let chars: Vec<char> = clean.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = "…".to_string();
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let candidate = if mid == 0 {
            "…".to_string()
        } else {
            let prefix: String = chars[..mid].iter().collect();
            format!("{}…", prefix.trim_end())
        };
        let gal = painter.layout_no_wrap(candidate.clone(), font.clone(), egui::Color32::WHITE);
        if gal.size().x <= available {
            best = candidate;
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    best
}

pub(super) fn open_external_url(url: &str) {
    crate::providers::open_browser_url(url);
}

fn ellipsize(text: &str, max: usize) -> String {

    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}
/// UI-CODE-02: Paints a clickable modal dimming backdrop at `Order::Middle` (alpha 160).
/// Returns `true` when the user clicks outside the modal window (on the backdrop).
pub(super) fn draw_modal_backdrop(ctx: &egui::Context, id: &str) -> bool {
    let screen_rect = ctx.content_rect();
    let mut clicked = false;
    egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Middle)
        .fixed_pos(screen_rect.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen_rect.size(), egui::Sense::click());
            ui.painter().rect_filled(
                rect,
                0.0,
                egui::Color32::from_rgba_unmultiplied(0, 0, 0, 160),
            );
            if resp.clicked() {
                clicked = true;
            }
        });
    clicked
}

fn menu_row(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(rect, 5.0, SURFACE_RAISED);
    }
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if response.hovered() { TEXT } else { TEXT_SOFT },
    );
    if selected {
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "✓",
            egui::FontId::proportional(12.0),
            TEXT,
        );
    }
    response.clicked()
}

impl eframe::App for DesktopApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let prev_hovered_image = self.hovered_image_path.take();

        // On Windows 10/11, a maximized borderless window (`with_decorations(false)`) overhangs
        // the monitor edges by `SM_CXSIZEFRAME + SM_CXPADDEDBORDER` (~7-8px on all 4 sides).
        // Insetting `root` by that exact OS metric keeps the title bar, left sidebar, bottom
        // footer/workspace chip, and right panel 100% inside the visible monitor bounds.
        #[cfg(windows)]
        let mut maximized_inset_ui: Option<egui::Ui> = {
            let (maxed, fullscreen) = ctx.input(|i| {
                (
                    i.viewport().maximized.unwrap_or(false),
                    i.viewport().fullscreen.unwrap_or(false),
                )
            });
            if maxed && !fullscreen {
                use windows::Win32::UI::WindowsAndMessaging::{
                    GetSystemMetrics, SM_CXPADDEDBORDER, SM_CXSIZEFRAME,
                };
                let px =
                    unsafe { GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER) };
                let pad = ((px as f32) / ctx.pixels_per_point().max(0.5)).clamp(4.0, 12.0);
                let full_r = root.max_rect();
                root.painter().rect_filled(full_r, 0.0, BASE);
                let safe_r = full_r.shrink(pad);
                let mut child = root.new_child(
                    egui::UiBuilder::new()
                        .max_rect(safe_r)
                        .layout(*root.layout()),
                );
                child.shrink_clip_rect(safe_r);
                Some(child)
            } else {
                None
            }
        };
        #[cfg(windows)]
        let root: &mut egui::Ui = match maximized_inset_ui.as_mut() {
            Some(u) => u,
            None => root,
        };

        self.draw_resize_zones(&ctx);
        self.draw_titlebar(root);
        let dropped: Vec<std::path::PathBuf> = ctx
            .input(|i| i.raw.dropped_files.iter().map(|file| file.path().to_path_buf())
            .filter(|path| !path.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.attach_paths(dropped);
        }

        // Handle Ctrl+V for images & files (egui-winit intercepts Ctrl+V into PasteImage/Paste,
        // or emits Key::V release if only CF_HDROP file list is on clipboard)
        let pasted_images: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|ev| match ev {
                    egui::Event::PasteImage(img) => Some(img.clone()),
                    _ => None,
                })
                .collect()
        });
        // Ctrl+V must attach the image exactly once. egui-winit emits `PasteImage` for the
        // clipboard bitmap, and on several platforms it *also* emits `Paste("")` in the very
        // same frame; `paste_clipboard_image()` then read the bitmap a second time. One paste
        // gesture = one attempt, and this frame no longer falls back to the OS clipboard.
        let mut handled_paste = false;
        if !pasted_images.is_empty() {
            self.last_clipboard_paste = Some(Instant::now());
            for color_img in &pasted_images {
                if self.save_and_attach_color_image(color_img) {
                    handled_paste = true;
                    break;
                }
            }
            ctx.input_mut(|i| {
                i.events
                    .retain(|ev| !matches!(ev, egui::Event::PasteImage(_)));
            });
        }
        let paste_texts: Vec<String> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|ev| match ev {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                })
                .collect()
        });
        if !paste_texts.is_empty() {
            if self.try_paste_arboard_image_or_files_on_paste(&paste_texts) {
                ctx.input_mut(|i| {
                    i.events.retain(|ev| !matches!(ev, egui::Event::Paste(_)));
                });
            }
        } else if !handled_paste {            // Some platforms only expose a clipboard *file list* (CF_HDROP) without emitting
            // any Paste/PasteImage event: fall back to reading the clipboard ourselves.
            // Only the key *press* may trigger this — the key *release* arrives one frame
            // later and used to attach the very same image/file list a second time.
            let ctrl_v_pressed = ctx.input(|i| {
                (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::V)
            });
            if ctrl_v_pressed && !self.clipboard_paste_is_recent() {
                self.last_clipboard_paste = Some(Instant::now());
                self.paste_clipboard_image();
            }
        }

        // Handle Ctrl+C for hovered or selected images
        let ctrl_c_triggered = ctx.input(|i| {
            i.events.iter().any(|ev| matches!(ev, egui::Event::Copy))
                || (i.modifiers.command && i.key_pressed(egui::Key::C))
        });
        if ctrl_c_triggered {
            if let Some(img_path) = prev_hovered_image.clone().or_else(|| {
                let any_focused = ctx.memory(|m| m.focused().is_some());
                if !any_focused {
                    self.selected_image_path.clone()
                } else {
                    None
                }
            }) {
                self.copy_image_to_clipboard(&img_path);
            }
        }

        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.open_command_menu();
        }
        self.poll();
        self.refresh_tasks_if_running();
        self.popup_just_opened = false;
        // UI-CODE-01: Global Escape handler in strict Z-index order (popups/menus -> search/btw ->
        // all modals -> pause running agent ONLY as last resort, NEVER returning early before painting).
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.notifications_open {
                self.notifications_open = false;
            } else if self.project_menu_open.is_some() {
                self.project_menu_open = None;
                self.project_submenu = None;
            } else if self.branch_menu_open.is_some() {
                self.branch_menu_open = None;
            } else if self.model_menu_open.is_some() {
                self.model_menu_open = None;
            } else if self.effort_menu_open.is_some() {
                self.effort_menu_open = None;
            } else if self.mode_menu_open.is_some() {
                self.mode_menu_open = None;
            } else if self.composer_menu_open.is_some() {
                self.composer_menu_open = None;
            } else if self.workspace_menu_open {
                self.workspace_menu_open = false;
            } else if self.popup.is_some() {
                self.popup = None;
            } else if self.chat_search_open {
                self.chat_search_open = false;
                self.chat_search_query.clear();
            } else if self.btw_open {
                self.cancel_btw();
                self.btw_open = false;
            } else if self.command_menu_open {
                self.command_menu_open = false;
            } else if self.onboarding_open {
                self.onboarding_open = false;
            } else if self.welcome_modal_open {
                self.welcome_modal_open = false;
            } else if self.folder_path_dialog.is_some() {
                self.folder_path_dialog = None;
            } else if self.live_mode_open {
                self.stop_live_mode();
                self.live_mode_open = false;
            } else if self.confirm.is_some() {
                self.confirm = None;
            } else if self.rename.is_some() {
                self.rename = None;
            } else if self.workspace_dialog {
                self.workspace_dialog = false;
                self.workspace_menu_open = false;
            } else if self.plugins_dialog {
                self.plugins_dialog = false;
            } else if self.tools_dialog {
                self.tools_dialog = false;
            } else if self.speech_help_open {
                self.speech_help_open = false;
            } else if self.about_open {
                self.about_open = false;
            } else if self.automation_dialog {
                self.automation_dialog = false;
            } else if self.skill_dialog_open {
                self.skill_dialog_open = false;
            } else if self.github_connect_modal_open {
                self.github_connect_modal_open = false;
            } else if let Screen::Conversation(id) = self.screen.clone() {
                if self.engines.contains_key(&id) {
                    self.pause(id);
                    self.toast(
                        self.tr("Stopping conversation.", "Arrêt de la conversation."),
                        false,
                    );
                }
            }
        }
        let target_left_w = if self.prefs.collapsed {
            SIDEBAR_COLLAPSED_W
        } else {
            self.left_sidebar_width.clamp(170.0, 440.0)
        };
        let left_w = ctx.animate_value_with_time(
            egui::Id::new("left-sidebar-anim-w"),
            target_left_w,
            0.18,
        );
        egui::Panel::left("sidebar")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(left_w)
            .frame(egui::Frame::NONE.fill(BASE))
            .show(root, |ui| {
                self.draw_sidebar(ui);
                let full = ui.max_rect();
                let handle_rect = egui::Rect::from_min_max(
                    egui::pos2(full.right() - 4.0, full.top()),
                    egui::pos2(full.right() + 3.0, full.bottom()),
                );
                let handle_resp = ui
                    .interact(
                        handle_rect,
                        egui::Id::new("left-sidebar-resize-handle"),
                        egui::Sense::drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if handle_resp.hovered() || handle_resp.dragged() {
                    ui.painter().vline(
                        full.right() - 1.0,
                        full.y_range(),
                        egui::Stroke::new(2.0, GOLD),
                    );
                }
                if handle_resp.dragged() {
                    let dx = handle_resp.drag_delta().x;
                    if self.prefs.collapsed {
                        if dx > 12.0 {
                            self.prefs.collapsed = false;
                            self.left_sidebar_width = 200.0;
                            self.save_prefs();
                        }
                    } else {
                        let next = self.left_sidebar_width + dx;
                        if next < 115.0 {
                            self.prefs.collapsed = true;
                            self.save_prefs();
                        } else {
                            self.left_sidebar_width = next.clamp(170.0, 440.0);
                        }
                    }
                }
            });
        if crate::browser::take_auto_focus_request() {
            // The AI is really driving the browser: show the panel for this moment only.
            self.set_right_panel_open(true, false);
            self.right_panel_tab = RightPanelTab::Browser;
        }
        let right_applicable = matches!(self.screen, Screen::Home | Screen::Conversation(_));
        let max_allowed_right_w = (root.available_rect_before_wrap().width() - 320.0).max(260.0);
        if self.context_open && right_applicable {
            self.right_panel_width = self.right_panel_width.clamp(250.0, max_allowed_right_w);
        }
        let target_right_w = if self.context_open && right_applicable {
            self.right_panel_width.clamp(250.0, max_allowed_right_w)
        } else {
            0.0
        };
        let right_anim_w = ctx.animate_value_with_time(
            egui::Id::new("right-panel-anim-w"),
            target_right_w,
            0.20,
        );
        if right_applicable && (self.context_open || right_anim_w > 2.0) {
            self.draw_context_panel(root, right_anim_w, max_allowed_right_w);
        }
        if self.git_open && matches!(self.screen, Screen::Conversation(_)) {
            self.draw_git_panel(root);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BASE))
            .show(root, |ui| {
                let is_secondary_screen = matches!(
                    self.screen,
                    Screen::History | Screen::Customize | Screen::Automations | Screen::Settings
                );
                if is_secondary_screen {
                    let raw_t =
                        (self.screen_anim_start.elapsed().as_secs_f32() / 0.20).clamp(0.0, 1.0);
                    if raw_t < 1.0 {
                        ui.ctx().request_repaint();
                    }
                    let slide_y = (1.0 - theme::ease_out_cubic(raw_t)) * 12.0;
                    if slide_y > 0.1 {
                        ui.add_space(slide_y);
                    }
                }
                self.sync_git_branch_if_needed();
                match self.screen.clone() {
                    Screen::Home => self.draw_home(ui),
                    Screen::History => self.draw_history(ui),
                    Screen::Conversation(_) => self.draw_conversation(ui),
                    Screen::Customize => self.draw_customize(ui),
                    Screen::Automations => self.draw_automations(ui),
                    Screen::Settings => self.draw_settings(ui),
                }
            });
        self.draw_popups(&ctx);
        self.draw_project_selector_menu(&ctx);
        self.draw_branch_selector_menu(&ctx);
        self.draw_github_connect_modal(&ctx);
        self.draw_dialogs(&ctx);
        self.draw_live_ai_modal(&ctx);
        self.draw_folder_path_dialog(&ctx);
        // Collects the background Explorer picker (never blocks the frame).
        self.poll_folder_picker(&ctx);
        // Executed once the frame is fully painted: a native dialog opened earlier would
        // freeze the in-progress paint and swallow the selection.
        self.run_composer_menu_action(&ctx);
        self.draw_welcome_modal(&ctx);
        self.draw_onboarding_dialog(&ctx);
        self.draw_command_menu(&ctx);
        self.draw_toast(&ctx);
        self.show_3d_mascot = self.prefs.flowy_enabled;
        if self.show_3d_mascot {
            let active_conv_id = match &self.screen {
                Screen::Conversation(id) => Some(id.clone()),
                _ => self.engines.keys().next().cloned(),
            };
            let is_running = active_conv_id
                .as_ref()
                .map(|id| self.engines.contains_key(id))
                .unwrap_or(!self.engines.is_empty());
            let conv_status = active_conv_id
                .as_ref()
                .and_then(|id| self.conversations.iter().find(|c| &c.id == id))
                .and_then(|c| c.execution_status.clone());
            let running_subagents = active_conv_id
                .as_ref()
                .map(|id| {
                    crate::engine::list_subagent_summaries(id)
                        .iter()
                        .filter(|s| s.status == "running")
                        .count()
                })
                .unwrap_or(0);
            self.flowy.sync_from_harness(
                is_running,
                conv_status.as_deref(),
                active_conv_id.as_deref(),
                &self.stream_reasoning,
                &self.stream_text,
                &self.events,
                running_subagents,
                self.enhancing_target.is_some() || self.condensing_context,
                self.pending_question.is_some(),
            );
            self.flowy.show(&ctx);
        } else {
            self.flowy.hide();
        }
        let hovered_files_count = ctx.input(|i| i.raw.hovered_files.len());
        let dragging_into_chat = hovered_files_count > 0 || self.explorer_drag_source.is_some();
        if dragging_into_chat {
            ctx.request_repaint();
            let screen_rect = ctx.content_rect();
            let drop_rect = self.last_composer_rect.unwrap_or_else(|| {
                egui::Rect::from_center_size(screen_rect.center(), egui::vec2(560.0, 118.0))
            });
            let pointer_inside = ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|pos| drop_rect.expand(16.0).contains(pos));
            let inside_t = theme::animate_hover(
                &ctx,
                egui::Id::new("drag-drop-pointer-inside"),
                pointer_inside,
            );
            let bob_y = (ctx.input(|i| i.time) * 5.0).sin() as f32 * 3.0;
            egui::Area::new(egui::Id::new("os-drag-drop-overlay"))
                .fixed_pos(drop_rect.min)
                .order(egui::Order::Foreground)
                .interactable(false)
                .show(&ctx, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(drop_rect.size(), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        14.0,
                        egui::Color32::from_rgba_unmultiplied(0x26, 0x26, 0x26, 246),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        14.0,
                        egui::Stroke::new(
                            1.5,
                            theme::lerp_color(BORDER_STRONG, TEXT_SOFT, inside_t),
                        ),
                        egui::StrokeKind::Inside,
                    );
                    let arrow_center =
                        egui::pos2(rect.center().x, rect.center().y - 10.0 + bob_y);
                    ui.painter().circle_filled(
                        arrow_center,
                        18.0 + 1.5 * inside_t,
                        egui::Color32::from_rgba_unmultiplied(0x36, 0x36, 0x36, 240),
                    );
                    theme::arrow_down(
                        ui.painter(),
                        arrow_center,
                        9.0,
                        TEXT,
                    );
                    let msg = if hovered_files_count > 1 {
                        self.tr(
                            &format!("Drop {} files into chat", hovered_files_count),
                            &format!("Déposer {} fichiers dans le chat", hovered_files_count),
                        )
                    } else {
                        self.tr(
                            "Drop file into chat",
                            "Déposer le fichier dans le chat",
                        )
                    };
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.center().y + 20.0),
                        egui::Align2::CENTER_CENTER,
                        msg,
                        theme::semibold(12.5),
                        TEXT_SOFT,
                    );
                });
        }
        if self.loading || self.is_creating || matches!(self.backend, Backend::Connecting) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.is_creating {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        if !self.engines.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.listening || self.live_running || self.live_mode_open {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        self.apply_resize_cursor(&ctx);
        if let Some(path) = self.screenshot_path.clone() {
            self.screenshot_frames += 1;
            if self.screenshot_frames == 60 && !self.screenshot_requested {
                self.screenshot_requested = true;
                let close_ctx = ctx.clone();
                ctx.request_screenshot(move |image| {
                    let (w, h) = (image.size[0] as u32, image.size[1] as u32);
                    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
                    for pixel in &image.pixels {
                        bytes.extend_from_slice(&pixel.to_array());
                    }
                    if let Some(buffer) = image::RgbaImage::from_raw(w, h, bytes) {
                        let _ = buffer.save(&path);
                    }
                    close_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
}

impl Drop for DesktopApp {
    fn drop(&mut self) {
        // Keep the prompt being typed (never sent) across restarts.
        self.stash_current_draft();
        store::save_chat_drafts(&self.chat_drafts);
        self.live_cancel.store(true, Ordering::Relaxed);
        self.speech_cancel.store(true, Ordering::Relaxed);
        crate::browser::shutdown();
        for (id, cancel) in &self.engines {
            if self.prefs.auto_resume_interrupted {
                store::set_status(id, "interrupted");
            }
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn windowed_rate_needs_two_samples() {
        let mut samples = VecDeque::new();
        samples.push_back((Instant::now(), 400usize));
        assert_eq!(windowed_token_rate(&samples, 7.0), 7.0);
    }

    #[test]
    fn windowed_rate_uses_the_sample_delta_not_the_total() {
        // 400 new characters in 1 second => 100 tokens / 1s = 100 tk/s.
        let start = Instant::now();
        let mut samples = VecDeque::new();
        samples.push_back((start, 1_000usize));
        samples.push_back((start + Duration::from_secs(1), 1_400usize));
        let rate = windowed_token_rate(&samples, 0.0);
        assert!((rate - 100.0).abs() < 1.0, "unexpected rate: {rate}");
    }

    #[test]
    fn windowed_rate_handles_a_stalled_stream() {
        let start = Instant::now();
        let mut samples = VecDeque::new();
        samples.push_back((start, 800usize));
        samples.push_back((start + Duration::from_secs(2), 800usize));
        assert_eq!(windowed_token_rate(&samples, 42.0), 0.0);
    }

    #[test]
    fn token_estimate_counts_characters_not_bytes() {
        // Four accented characters are four tokens-worth of input, not eight bytes.
        let accented = "\u{e9}\u{e9}\u{e9}\u{e9}";
        assert_eq!(estimate_tokens(accented.chars().count()), 1.0);
        assert_eq!(estimate_tokens(accented.len()), 2.0);
    }

    #[test]
    fn image_tokens_are_lifted_out_of_the_prompt() {
        let mut text = String::from("look [Image: C:\\tmp\\a.png] at this");
        let mut out = Vec::new();

        extract_image_tokens(&mut text, "conv-1", &mut out);

        assert_eq!(text, "look  at this");
        assert_eq!(
            out,
            vec![("conv-1".to_string(), "C:\\tmp\\a.png".to_string())]
        );
    }

    #[test]
    fn image_tokens_keep_an_unterminated_bracket() {
        let mut text = String::from("see [Image: broken");
        let mut out = Vec::new();

        extract_image_tokens(&mut text, "home", &mut out);

        assert_eq!(text, "see [Image: broken");
        assert!(out.is_empty());
    }

    #[test]
    fn explorer_rejects_directory_traversal_and_absolute_paths() {
        let tmp = std::env::temp_dir().join(format!(
            "mashflow-explorer-sec-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(tmp.join("core")).unwrap();
        std::fs::write(tmp.join("core/main.py"), "print('ok')\n").unwrap();

        // Valid relative paths succeed
        assert!(validate_explorer_path(&tmp, "").is_ok());
        assert!(validate_explorer_path(&tmp, "core/main.py").is_ok());

        // Traversal attempts must be rejected with 403 Forbidden
        for bad in [
            "../",
            "..",
            "../secret.txt",
            "core/../../secret.txt",
            "..\\secret.txt",
            "/etc/passwd",
            "C:\\Windows\\System32\\cmd.exe",
        ] {
            let err = validate_explorer_path(&tmp, bad).unwrap_err();
            assert!(
                err.starts_with("403 Forbidden"),
                "expected 403 for {bad}, got: {err}"
            );
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn explorer_uploads_one_then_three_files_without_collision_and_previews_all_types() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let ws = std::env::temp_dir().join(format!("mashflow-explorer-ws-{stamp}"));
        let ext_src = std::env::temp_dir().join(format!("mashflow-explorer-src-{stamp}"));
        std::fs::create_dir_all(ws.join("uploads")).unwrap();
        std::fs::create_dir_all(&ext_src).unwrap();

        let src_py = ext_src.join("rapport été.py");
        let src_md = ext_src.join("guide.md");
        let src_pdf = ext_src.join("spec.pdf");
        std::fs::write(&src_py, "def hello():\n    return 42\n").unwrap();
        std::fs::write(&src_md, "# Titre\n\nContenu **markdown**.\n").unwrap();
        std::fs::write(&src_pdf, b"%PDF-1.7\n1 0 obj\n<< /Type /Page >>\nendobj\n").unwrap();

        // 1. Upload 1 file
        let one = import_files_to_workspace_dir(
            &ws,
            "uploads",
            std::slice::from_ref(&src_py),
            EXPLORER_MAX_UPLOAD_BYTES,
        )
        .unwrap();
        assert_eq!(one, vec!["uploads/rapport été.py".to_string()]);

        // 2. Upload 3 files simultaneously (including duplicate name to test collision-free naming)
        let three = import_files_to_workspace_dir(
            &ws,
            "uploads",
            &[src_py.clone(), src_md.clone(), src_pdf.clone()],
            EXPLORER_MAX_UPLOAD_BYTES,
        )
        .unwrap();
        assert_eq!(
            three,
            vec![
                "uploads/rapport été-1.py".to_string(),
                "uploads/guide.md".to_string(),
                "uploads/spec.pdf".to_string(),
            ]
        );

        // 3. Tree listing & navigation
        let mut expanded = std::collections::HashSet::new();
        expanded.insert("uploads".to_string());
        let tree = list_explorer_tree(&ws, "", &expanded, "").unwrap();
        assert!(tree.iter().any(|e| e.is_dir && e.rel_path == "uploads"));
        assert!(tree.iter().any(|e| e.rel_path == "uploads/rapport été.py"));
        assert!(tree.iter().any(|e| e.rel_path == "uploads/rapport été-1.py"));
        assert!(tree.iter().any(|e| e.rel_path == "uploads/guide.md"));
        assert!(tree.iter().any(|e| e.rel_path == "uploads/spec.pdf"));

        // 4. Preview each supported file type (code, markdown, pdf, binary)
        let prev_code = load_explorer_preview(&ws, "uploads/rapport été.py").unwrap();
        assert_eq!(prev_code.kind, ExplorerFileKind::Code("python".into()));
        assert!(matches!(
            prev_code.content,
            ExplorerPreviewContent::Text { line_count: 2, .. }
        ));

        let prev_md = load_explorer_preview(&ws, "uploads/guide.md").unwrap();
        assert_eq!(prev_md.kind, ExplorerFileKind::Markdown);

        let prev_pdf = load_explorer_preview(&ws, "uploads/spec.pdf").unwrap();
        assert_eq!(prev_pdf.kind, ExplorerFileKind::Pdf);
        assert!(matches!(
            prev_pdf.content,
            ExplorerPreviewContent::Pdf {
                page_estimate: 1,
                ..
            }
        ));

        // 5. Internal drag & drop move between folders
        std::fs::create_dir_all(ws.join("archive")).unwrap();
        let moved_rel = move_explorer_entry(&ws, "uploads/guide.md", "archive").unwrap();
        assert_eq!(moved_rel, "archive/guide.md");
        assert!(ws.join("archive/guide.md").is_file());

        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&ext_src);
    }

    #[test]
    fn resize_zone_hit_test_and_sandbox_workspace_filter_work() {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 720.0),
        ));
        ctx.begin_pass(raw);
        assert_eq!(
            DesktopApp::hit_test_resize_zone(&ctx, egui::pos2(2.0, 2.0)).map(|(d, _)| d),
            Some(egui::viewport::ResizeDirection::NorthWest)
        );
        assert_eq!(
            DesktopApp::hit_test_resize_zone(&ctx, egui::pos2(640.0, 3.0)).map(|(d, _)| d),
            Some(egui::viewport::ResizeDirection::North)
        );
        assert_eq!(
            DesktopApp::hit_test_resize_zone(&ctx, egui::pos2(1277.0, 360.0)).map(|(d, _)| d),
            Some(egui::viewport::ResizeDirection::East)
        );
        assert_eq!(
            DesktopApp::hit_test_resize_zone(&ctx, egui::pos2(1277.0, 717.0)).map(|(d, _)| d),
            Some(egui::viewport::ResizeDirection::SouthEast)
        );
        // Inside the titlebar away from the 7px resize border => None (so titlebar drag only happens here)
        assert_eq!(
            DesktopApp::hit_test_resize_zone(&ctx, egui::pos2(500.0, 20.0)),
            None
        );
        let mut out = ctx.end_pass();
        out.textures_delta.clear();

        // Internal VM sandbox paths are filtered out from user project workspace names
        assert!(crate::model::is_internal_sandbox_workspace(
            "C:\\Users\\rawsq\\.MashFlow\\workspaces\\0b546aaa5830424ab9b36cb360e819ad"
        ));
        assert!(!crate::model::is_internal_sandbox_workspace(
            "C:\\Users\\rawsq\\Documents\\OpenHands-main"
        ));
    }

    #[test]
    fn powershell_notification_escaping_handles_french_apostrophes_and_newlines() {
        assert_eq!(
            DesktopApp::sanitize_ps_notification_text("Question de l'agent en attente"),
            "Question de l''agent en attente"
        );
        assert_eq!(
            DesktopApp::sanitize_ps_notification_text("Erreur d'exécution\r\nL'agent a échoué"),
            "Erreur d''exécution  L''agent a échoué"
        );
        // Attempted PowerShell quote-break injection stays safely doubled and single-line
        let payload = "foo'); calc.exe; #\nbar";
        let sanitized = DesktopApp::sanitize_ps_notification_text(payload);
        assert!(!sanitized.contains('\n'));
        assert!(!sanitized.contains('\r'));
        assert_eq!(sanitized, "foo''); calc.exe; # bar");
    }

    #[test]
    fn conversation_create_cooldown_blocks_rapid_spam() {
        let t0 = Instant::now();
        // First creation allowed
        assert!(DesktopApp::can_create_conversation(false, None, t0));
        // Blocked while is_creating is true
        assert!(!DesktopApp::can_create_conversation(true, None, t0));
        // Blocked within 400 ms cooldown after creation
        assert!(!DesktopApp::can_create_conversation(
            false,
            Some(t0),
            t0 + Duration::from_millis(50)
        ));
        assert!(!DesktopApp::can_create_conversation(
            false,
            Some(t0),
            t0 + Duration::from_millis(399)
        ));
        // Allowed once 400 ms have elapsed
        assert!(DesktopApp::can_create_conversation(
            false,
            Some(t0),
            t0 + Duration::from_millis(400)
        ));
        assert!(DesktopApp::can_create_conversation(
            false,
            Some(t0),
            t0 + Duration::from_millis(500)
        ));
    }
}

