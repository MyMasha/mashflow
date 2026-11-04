//! Conversation card family: ports of `conversation-status-dot.tsx`,
//! `conversation-card/*` (header, title, footer, repo link, no-repository,
//! status badges, skeleton, preview, actions, context menu, card) and
//! `compact-conversation-row.tsx`.

use std::sync::Arc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::tags::{get_conversation_tag_icon, get_conversation_tag_label, ConversationTagChips, META_CHIP, META_CHIP_ICON, META_CHIP_ICON_SLOT};
use crate::api::backend_registry::active_store::use_active_backend;
use crate::api::conversation::adapter::get_display_conversation_tags;
use crate::api::conversation::types::Tags;
use crate::cn;
use crate::components::shared::agent_brand_icon::agent_brand_icon;
use crate::components::shared::navigation_link::NavigationLink;
use crate::components::shared::portal::Portal;
use crate::components::shared::tooltip::{HeroTooltip, COMPACT_PREVIEW_CONTENT_CLASS};
use crate::components::ui::menu::*;
use crate::constants::acp_providers::{get_acp_provider_display_name, label_for_acp_model, resolve_acp_provider_icon};
use crate::hooks::backend::backend_scoped_path;
use crate::hooks::dom::{use_click_outside, use_close_on_escape};
use crate::i18n::t;
use crate::icons::*;
use crate::stores::free_models::free_models;
use crate::utils::classes::*;
use crate::utils::format::{format_native_model_name, format_time_delta, is_archived_sandbox_status, is_execution_active, is_execution_paused};
use crate::utils::path_utils::get_path_basename;

/// Everything a card needs to render one conversation row.
#[derive(Clone, Debug, PartialEq)]
pub struct CardData {
    pub conversation_id: String,
    pub title: String,
    pub selected_repository: Option<String>,
    pub selected_branch: Option<String>,
    pub git_provider: Option<String>,
    pub last_updated_at: String,
    pub created_at: String,
    /// `Some(None)` = explicitly null status; `None` = prop omitted.
    pub execution_status: Option<Option<String>>,
    pub sandbox_status: Option<String>,
    pub workspace_working_dir: Option<String>,
    pub llm_model: Option<String>,
    pub agent_kind: Option<String>,
    pub acp_server: Option<String>,
    pub tags: Option<Tags>,
}

impl CardData {
    pub fn from_conversation(c: &crate::api::conversation::types::AppConversation) -> Self {
        Self {
            conversation_id: c.id.clone(),
            title: c.title.clone().unwrap_or_default(),
            selected_repository: c.selected_repository.clone(),
            selected_branch: c.selected_branch.clone(),
            git_provider: c.git_provider.clone(),
            last_updated_at: c.updated_at.clone(),
            created_at: c.created_at.clone(),
            execution_status: Some(c.execution_status.clone()),
            sandbox_status: c.sandbox_status.clone(),
            workspace_working_dir: c
                .selected_workspace
                .clone()
                .or_else(|| c.workspace.as_ref().and_then(|w| w.working_dir.clone())),
            llm_model: c.llm_model.clone(),
            agent_kind: c.agent_kind.clone(),
            acp_server: c.acp_server.clone(),
            tags: c.tags.clone(),
        }
    }

    fn status(&self) -> Option<&str> {
        self.execution_status.as_ref().and_then(|s| s.as_deref())
    }
}

// ── status dot ──────────────────────────────────────────────────────────────

fn visual_for(status: Option<&str>) -> &'static str {
    match status {
        Some("finished") => "check",
        Some("running") => "working",
        Some("idle" | "waiting_for_confirmation") => "active",
        Some("paused") => "paused",
        Some("error" | "stuck") => "error",
        _ => "unknown",
    }
}

fn label_key_for(visual: &str, archived: bool) -> &'static str {
    if archived {
        return "COMMON$ARCHIVED";
    }
    match visual {
        "check" => "COMMON$FINISHED",
        "working" | "active" => "COMMON$WORKING",
        "paused" => "COMMON$PAUSED",
        "error" => "COMMON$ERROR",
        _ => "COMMON$STOPPED",
    }
}

fn render_indicator(visual: &str) -> AnyView {
    match visual {
        "check" => view! {
            <svg data-testid="conversation-status-check" viewBox="0 0 12 12" class="w-2.5 h-2.5 stroke-status-success" fill="none" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2.5 6.5 5 9l4.5-5.5"></path>
            </svg>
        }
        .into_any(),
        "working" => view! { <span data-testid="conversation-status-working" class="w-1.5 h-1.5 rounded-full animate-pulse bg-status-success"></span> }.into_any(),
        "active" => view! { <span data-testid="conversation-status-active" class="w-1.5 h-1.5 rounded-full bg-status-success"></span> }.into_any(),
        "paused" => view! { <span data-testid="conversation-status-paused" class="w-1.5 h-1.5 rounded-full bg-muted"></span> }.into_any(),
        "error" => view! { <span data-testid="conversation-status-error" class="w-1.5 h-1.5 rounded-full bg-status-error"></span> }.into_any(),
        _ => view! { <span data-testid="conversation-status-unknown" class="w-1.5 h-1.5 rounded-full bg-tertiary"></span> }.into_any(),
    }
}

#[component]
pub fn ConversationStatusDot(
    #[prop(into)] execution_status: Option<String>,
    #[prop(into)] sandbox_status: Option<String>,
    #[prop(default = true)] show_tooltip: bool,
) -> impl IntoView {
    let archived = sandbox_status.as_deref() == Some("MISSING");
    let visual = if sandbox_status.as_deref() == Some("ERROR") {
        "error"
    } else if archived {
        "paused"
    } else {
        visual_for(execution_status.as_deref())
    };
    let indicator = if archived {
        RI_FA_FA_ARCHIVE
            .view_with(SvgProps {
                class: "shrink-0 text-muted opacity-60".into(),
                size: Some("10".into()),
                attrs: vec![
                    ("data-testid".into(), "conversation-status-archived".into()),
                    ("aria-hidden".into(), "true".into()),
                ],
                ..Default::default()
            })
            .into_any()
    } else {
        render_indicator(visual)
    };
    let dot = view! { <div class="w-2.5 h-2.5 flex items-center justify-center shrink-0">{indicator}</div> };
    if !show_tooltip {
        return dot.into_any();
    }
    let label_key = label_key_for(visual, archived);
    view! {
        <crate::components::shared::tooltip::StyledTooltip
            content=move || t(label_key)
            placement="right"
            show_arrow=true
            tooltip_class="bg-base text-contrast text-xs shadow-lg"
        >
            {dot}
        </crate::components::shared::tooltip::StyledTooltip>
    }
    .into_any()
}

#[component]
pub fn ConversationStatusBadges() -> impl IntoView {
    view! {
        <span data-testid="error-badge" class="flex items-center gap-1 px-1.5 py-0.5 bg-status-error text-white text-xs font-medium rounded-full">
            {CIRCLE_ERROR.view("text-white w-3 h-3")}
            <span>{move || t("COMMON$ERROR")}</span>
        </span>
    }
}

// ── title / header ──────────────────────────────────────────────────────────

#[component]
pub fn ConversationCardTitle(
    #[prop(into)] title: String,
    title_mode: Signal<&'static str>,
    on_save: Callback<String>,
    #[prop(optional)] is_archived: bool,
) -> impl IntoView {
    let input_ref = NodeRef::<leptos::html::Input>::new();
    Effect::new(move |_| {
        if let Some(input) = input_ref.get() {
            let _ = input.focus();
        }
    });
    let title_for_view = title.clone();
    move || {
        if title_mode.get() == "edit" {
            view! {
                <input
                    node_ref=input_ref
                    data-testid="conversation-card-title"
                    on:click=|e: web_sys::MouseEvent| {
                        e.prevent_default();
                        e.stop_propagation();
                    }
                    on:blur=move |e: web_sys::FocusEvent| {
                        let value = e
                            .current_target()
                            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                            .map(|i| i.value().trim().to_string())
                            .unwrap_or_default();
                        on_save.run(value);
                    }
                    on:keyup=|e: web_sys::KeyboardEvent| {
                        if e.is_composing() {
                            return;
                        }
                        if e.key() == "Enter" {
                            if let Some(i) = e.current_target().and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok()) {
                                let _ = i.blur();
                            }
                        }
                    }
                    type="text"
                    value=title_for_view.clone()
                    class="text-sm leading-6 font-semibold bg-transparent w-full"
                />
            }
            .into_any()
        } else {
            view! {
                <p data-testid="conversation-card-title" class=cn!("text-xs leading-6 font-semibold bg-transparent truncate overflow-hidden", (is_archived, "opacity-60"))>
                    {title_for_view.clone()}
                </p>
            }
            .into_any()
        }
    }
}

#[component]
pub fn ConversationCardHeader(
    #[prop(into)] title: String,
    title_mode: Signal<&'static str>,
    on_title_save: Callback<String>,
    execution_status: Option<Option<String>>,
    #[prop(into)] sandbox_status: Option<String>,
) -> impl IntoView {
    let archived = is_archived_sandbox_status(sandbox_status.as_deref());
    view! {
        <div class="flex items-center gap-2 flex-1 min-w-0 overflow-hidden">
            {execution_status.map(|s| view! {
                <div class="flex w-4.5 shrink-0 items-center justify-center">
                    <ConversationStatusDot execution_status=s sandbox_status=sandbox_status.clone() show_tooltip=false />
                </div>
            })}
            <ConversationCardTitle title=title title_mode=title_mode on_save=on_title_save is_archived=archived />
        </div>
    }
}

// ── footer pieces ───────────────────────────────────────────────────────────

fn provider_icon(provider: Option<&str>) -> Option<SvgIcon> {
    match provider? {
        "bitbucket" | "bitbucket_data_center" => Some(RI_FA6_FA_BITBUCKET),
        "github" => Some(RI_FA6_FA_GITHUB),
        "gitlab" => Some(RI_FA6_FA_GITLAB),
        _ => None,
    }
}

#[component]
pub fn ConversationRepoLink(repository: Option<String>, branch: Option<String>, git_provider: Option<String>) -> impl IntoView {
    let chip = cn!(META_CHIP, "shrink");
    let icon = provider_icon(git_provider.as_deref());
    let azure = git_provider.as_deref() == Some("azure_devops");
    view! {
        <div class="flex min-w-0 flex-1 items-center gap-1 overflow-hidden">
            {repository.clone().map(|repo| { let repo_title = repo.clone(); view! {
                <span data-testid="conversation-card-selected-repository" title=repo_title class=chip.clone()>
                    {(icon.is_some() || azure).then(|| view! {
                        <span class=META_CHIP_ICON_SLOT aria-hidden="true">
                            {match icon {
                                Some(i) => i.view(META_CHIP_ICON).into_any(),
                                None => BRAND_AZURE_DEVOPS_LOGO.view(META_CHIP_ICON).into_any(),
                            }}
                        </span>
                    })}
                    <span class="truncate leading-4">{repo}</span>
                </span>
            }})}
            {branch.clone().map(|b| { let branch_title = b.clone(); view! {
                <span data-testid="conversation-card-selected-branch" title=branch_title class=chip.clone()>
                    <span class=META_CHIP_ICON_SLOT aria-hidden="true">{RI_FA_FA_CODE_BRANCH.view(META_CHIP_ICON)}</span>
                    <span class="truncate leading-4">{b}</span>
                </span>
            }})}
        </div>
    }
}

#[component]
pub fn NoRepository(workspace_working_dir: Option<String>) -> impl IntoView {
    let folder = workspace_working_dir.as_deref().map(|d| get_path_basename(d).trim().to_string()).unwrap_or_default();
    if !folder.is_empty() {
        return view! {
            <span data-testid="conversation-card-workspace-folder" class=META_CHIP title=workspace_working_dir.clone()>
                <span class=META_CHIP_ICON_SLOT aria-hidden="true">{LUCIDE_FOLDER.view(META_CHIP_ICON)}</span>
                <span class="truncate leading-4">{folder}</span>
            </span>
        }
        .into_any();
    }
    view! {
        <span data-testid="conversation-card-no-repository" class=META_CHIP>
            <span class=META_CHIP_ICON_SLOT aria-hidden="true">{REPO_FORKED.view(META_CHIP_ICON)}</span>
            <span class="truncate leading-4">{move || t("COMMON$NO_REPOSITORY")}</span>
        </span>
    }
    .into_any()
}

#[component]
pub fn ConversationCardFooter(
    data: CardData,
    #[prop(default = true)] show_repository_metadata: bool,
    #[prop(default = true)] show_timestamp: bool,
    #[prop(optional)] show_agent_chip: bool,
    #[prop(optional)] show_tags: bool,
    #[prop(optional)] is_archived: bool,
) -> impl IntoView {
    let paused = is_execution_paused(data.status());
    let indent = data.execution_status.is_some().then_some("pl-6.5");
    let data_for_chip = data.clone();
    let chip = move || -> Option<(String, String, String)> {
        if !show_agent_chip {
            return None;
        }
        let d = &data_for_chip;
        if d.agent_kind.as_deref() == Some("acp") {
            let provider_name = get_acp_provider_display_name(d.acp_server.as_deref()).unwrap_or_else(|| t("CONVERSATION$ACP_AGENT_GENERIC"));
            let model_label = label_for_acp_model(d.acp_server.as_deref(), d.llm_model.as_deref());
            let text = model_label.clone().unwrap_or_else(|| provider_name.clone());
            let tooltip = match &model_label {
                Some(m) => format!("{provider_name} · {m}"),
                None => provider_name,
            };
            Some((resolve_acp_provider_icon(d.acp_server.as_deref()), text, tooltip))
        } else if let Some(model) = d.llm_model.clone().filter(|m| !m.is_empty()) {
            let text = format_native_model_name(Some(&model), &free_models()).unwrap_or_else(|| model.clone());
            Some(("openhands".into(), text, model))
        } else {
            None
        }
    };
    let display_tags = if show_tags { get_display_conversation_tags(data.tags.as_ref()) } else { vec![] };
    let ts = if data.last_updated_at.is_empty() { data.created_at.clone() } else { data.last_updated_at.clone() };
    view! {
        <div class=cn!("flex flex-col gap-0.5 mt-0.5 w-full min-w-0", (paused, "opacity-60"))>
            <div class=cn!("flex flex-row items-center gap-2 w-full min-w-0", (show_repository_metadata, indent))>
                {show_repository_metadata.then(|| {
                    if data.selected_repository.as_deref().is_some_and(|r| !r.is_empty()) {
                        view! { <ConversationRepoLink repository=data.selected_repository.clone() branch=data.selected_branch.clone() git_provider=data.git_provider.clone() /> }.into_any()
                    } else {
                        view! { <NoRepository workspace_working_dir=data.workspace_working_dir.clone() /> }.into_any()
                    }
                })}
                <div class="flex items-center gap-2 shrink-0 ml-auto">
                    {(show_timestamp && !ts.is_empty()).then(|| view! {
                        <p class="text-xs text-muted text-right">
                            <time>{move || format!("{} {}", format_time_delta(&ts), t("CONVERSATION$AGO"))}</time>
                        </p>
                    })}
                </div>
            </div>
            {move || chip().map(|(kind, text, tooltip)| view! {
                <div class=indent>
                    <span data-testid="conversation-card-agent-chip" class=META_CHIP title=tooltip>
                        <span class="inline-flex h-4 shrink-0 items-center justify-center [&_svg]:block" aria-hidden="true">
                            {agent_brand_icon(&kind, 12, "", None)}
                        </span>
                        <span class="truncate leading-4">{text}</span>
                    </span>
                </div>
            })}
            {is_archived.then(|| view! {
                <div class=indent>
                    <span data-testid="conversation-card-archived-chip" class=META_CHIP>{move || t("COMMON$ARCHIVED")}</span>
                </div>
            })}
            {(!display_tags.is_empty()).then(|| view! {
                <div class=indent>
                    <ConversationTagChips tags=Signal::stored(display_tags.clone()) />
                </div>
            })}
        </div>
    }
}

// ── skeleton ────────────────────────────────────────────────────────────────

#[component]
pub fn ConversationCardSkeleton(#[prop(optional)] compact: bool) -> impl IntoView {
    if compact {
        return view! {
            <div data-testid="conversation-card-skeleton-compact" class="skeleton-stagger flex flex-col items-center gap-1.5 py-1" aria-hidden="true">
                <div class="h-1.5 w-7 shrink-0 skeleton"></div>
                <div class="h-1.5 w-7 shrink-0 skeleton"></div>
                <div class="h-1.5 w-7 shrink-0 skeleton"></div>
            </div>
        }
        .into_any();
    }
    view! {
        <div data-testid="conversation-card-skeleton" class="skeleton-stagger flex flex-col gap-1.5 py-0.5" aria-hidden="true">
            <div class="h-6 min-h-6 w-full skeleton"></div>
            <div class="h-6 min-h-6 w-full skeleton"></div>
            <div class="h-6 min-h-6 w-full skeleton"></div>
        </div>
    }
    .into_any()
}

// ── preview (hover card) ────────────────────────────────────────────────────

fn preview_row(label: String, children: AnyView) -> impl IntoView {
    view! {
        <div class="flex items-start gap-2 text-xs leading-4">
            <span class="w-20 shrink-0 whitespace-normal break-words text-muted">{label}</span>
            <span class="min-w-0 flex-1 overflow-visible whitespace-normal break-words text-foreground">{children}</span>
        </div>
    }
}

fn preview_value(icon: Option<AnyView>, text: String, test_id: Option<&'static str>, tag_key: Option<String>) -> AnyView {
    view! {
        <span data-testid=test_id data-tag-key=tag_key class="inline-flex min-w-0 max-w-full items-start gap-1.5">
            {icon.map(|i| view! { <span class="inline-flex h-4 min-w-3 shrink-0 items-center justify-center [&_svg]:block">{i}</span> })}
            <span class="min-w-0 flex-1 whitespace-normal break-all">{text}</span>
        </span>
    }
    .into_any()
}

/// `new Date(createdAt).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })`.
pub fn locale_date_medium_time_short(iso: &str) -> String {
    let date = js_sys::Date::new(&iso.into());
    let opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&opts, &"dateStyle".into(), &"medium".into());
    let _ = js_sys::Reflect::set(&opts, &"timeStyle".into(), &"short".into());
    js_sys::Reflect::get(&date, &"toLocaleString".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call2(&date, &wasm_bindgen::JsValue::UNDEFINED, &opts).ok())
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

#[component]
pub fn ConversationCardPreview(data: CardData) -> impl IntoView {
    let created = (!data.created_at.is_empty()).then(|| locale_date_medium_time_short(&data.created_at));
    let preview_tags = get_display_conversation_tags(data.tags.as_ref());
    let provider = data.git_provider.clone();
    let icon = provider_icon(provider.as_deref());
    view! {
        <div data-testid="conversation-card-preview" class="flex w-70 max-w-[min(280px,90vw)] flex-col gap-3 overflow-visible p-3">
            <div class="flex items-start gap-2">
                {data.execution_status.clone().map(|s| view! {
                    <span class="inline-flex h-5 w-2.5 shrink-0 items-center justify-center">
                        <ConversationStatusDot execution_status=s sandbox_status=data.sandbox_status.clone() show_tooltip=false />
                    </span>
                })}
                <span class="break-words text-sm font-medium leading-5 text-contrast">{data.title.clone()}</span>
            </div>
            <dl class="flex flex-col gap-1.5">
                {if let Some(repo) = data.selected_repository.clone().filter(|r| !r.is_empty()) {
                    let repo_icon = match icon {
                        Some(i) => Some(i.view_with(SvgProps { size: Some("12".into()), ..Default::default() }).into_any()),
                        None if provider.as_deref() == Some("azure_devops") => Some(BRAND_AZURE_DEVOPS_LOGO.view("h-3 w-3").into_any()),
                        None => None,
                    };
                    view! {
                        {preview_row(t("CONVERSATION_PANEL$PREVIEW_REPO"), preview_value(repo_icon, repo, None, None))}
                        {data.selected_branch.clone().filter(|b| !b.is_empty()).map(|b| preview_row(
                            t("CONVERSATION_PANEL$PREVIEW_BRANCH"),
                            preview_value(Some(RI_FA_FA_CODE_BRANCH.view_with(SvgProps { size: Some("11".into()), ..Default::default() }).into_any()), b, None, None),
                        ))}
                    }
                    .into_any()
                } else if let Some(dir) = data.workspace_working_dir.clone().filter(|d| !d.is_empty()) {
                    preview_row(
                        t("CONVERSATION_PANEL$PREVIEW_DIRECTORY"),
                        preview_value(Some(LUCIDE_FOLDER.view_with(SvgProps { size: Some("12".into()), ..Default::default() }).into_any()), dir, None, None),
                    )
                    .into_any()
                } else {
                    ().into_any()
                }}
                {data.llm_model.clone().filter(|m| !m.is_empty()).map(|model| {
                    let kind = if data.agent_kind.as_deref() == Some("acp") { resolve_acp_provider_icon(data.acp_server.as_deref()) } else { "openhands".to_string() };
                    preview_row(t("CONVERSATION_PANEL$PREVIEW_MODEL"), preview_value(Some(agent_brand_icon(&kind, 12, "", None)), model, Some("conversation-card-preview-model"), None))
                })}
                {preview_tags.into_iter().map(|(k, v)| {
                    let icon = get_conversation_tag_icon(&k, &v).view_with(SvgProps {
                        class: "h-3 w-3".into(),
                        attrs: vec![("aria-hidden".into(), "true".into())],
                        ..Default::default()
                    });
                    let label = get_conversation_tag_label(&k);
                    let value = if v.is_empty() { "—".to_string() } else { v };
                    preview_row(label, preview_value(Some(icon.into_any()), value, Some("conversation-card-preview-tag-row"), Some(k)))
                }).collect_view()}
                {created.map(|c| preview_row(t("CONVERSATION$CREATED"), view! { {c} }.into_any()))}
            </dl>
        </div>
    }
}

// ── actions + context menu ──────────────────────────────────────────────────

#[derive(Clone, Copy)]
pub struct CardActions {
    pub on_delete: Option<Callback<web_sys::MouseEvent>>,
    pub on_archive: Option<Callback<web_sys::MouseEvent>>,
    pub on_unarchive: Option<Callback<web_sys::MouseEvent>>,
    pub on_stop: Option<Callback<web_sys::MouseEvent>>,
    pub on_edit: Option<Callback<web_sys::MouseEvent>>,
    pub on_edit_tags: Option<Callback<web_sys::MouseEvent>>,
    pub on_download_via_vscode: Option<Callback<web_sys::MouseEvent>>,
    pub on_download_conversation: Option<Callback<web_sys::MouseEvent>>,
    pub on_display_cost: Option<Callback<web_sys::MouseEvent>>,
    pub on_show_agent_tools: Option<Callback<web_sys::MouseEvent>>,
    pub on_show_skills: Option<Callback<web_sys::MouseEvent>>,
}

fn menu_item(test_id: &'static str, cb: Callback<web_sys::MouseEvent>, icon: AnyView, label_key: &'static str) -> AnyView {
    view! {
        <ContextMenuListItem test_id=test_id on_click=cb>
            <MenuIconText icon=icon text=Signal::derive(move || t(label_key)) />
        </ContextMenuListItem>
    }
    .into_any()
}

fn section(items: Vec<AnyView>, is_last: bool) -> AnyView {
    if items.is_empty() {
        return ().into_any();
    }
    view! {
        {items}
        {(!is_last).then(|| view! { <MenuDivider /> })}
    }
    .into_any()
}

#[component]
pub fn ConversationCardContextMenu(
    on_close: Callback<()>,
    actions: CardActions,
    /// Fixed position style when portaled.
    #[prop(optional, into)]
    floating_style: Option<Signal<String>>,
    #[prop(optional)] ignore_outside_click: Option<NodeRef<leptos::html::Button>>,
    #[prop(default = MenuPosition::Bottom)] position: MenuPosition,
) -> impl IntoView {
    let backend = use_active_backend().backend;
    let menu_ref = NodeRef::<leptos::html::Ul>::new();
    let ignore: Option<std::rc::Rc<dyn Fn() -> Option<web_sys::Element>>> =
        ignore_outside_click.map(|r| std::rc::Rc::new(move || r.get_untracked().map(|b| b.unchecked_into::<web_sys::Element>())) as std::rc::Rc<dyn Fn() -> Option<web_sys::Element>>);
    use_click_outside(
        move || menu_ref.get_untracked().map(|u| u.unchecked_into()),
        ignore,
        move || on_close.run(()),
    );
    let stop_key = if backend.is_cloud() { "COMMON$CLOSE_CONVERSATION_STOP_RUNTIME" } else { "COMMON$STOP_CONVERSATION" };
    let a = actions;
    let edit_section: Vec<AnyView> = [
        a.on_edit.map(|cb| menu_item("edit-button", cb, U_EDIT.view_with(SvgProps { width: Some("16".into()), height: Some("16".into()), ..Default::default() }).into_any(), "BUTTON$RENAME")),
        a.on_edit_tags.map(|cb| menu_item("edit-tags-button", cb, LUCIDE_TAGS.view_with(SvgProps { class: "h-4 w-4".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() }).into_any(), "CONVERSATION$EDIT_TAGS")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let tools_section: Vec<AnyView> = [
        a.on_show_agent_tools.map(|cb| menu_item("show-agent-tools-button", cb, U_TOOLS.view_with(SvgProps { width: Some("16".into()), height: Some("16".into()), ..Default::default() }).into_any(), "BUTTON$SHOW_AGENT_TOOLS_AND_METADATA")),
        a.on_show_skills.map(|cb| menu_item("show-skills-button", cb, SKILLS.view_with(SvgProps { class: "stroke-[1.75]".into(), width: Some("16".into()), height: Some("16".into()), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() }).into_any(), "CONVERSATION$SHOW_SKILLS")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let control_section: Vec<AnyView> = [
        a.on_stop.map(|cb| menu_item("stop-button", cb, U_CLOSE.view_with(SvgProps { width: Some("16".into()), height: Some("16".into()), ..Default::default() }).into_any(), stop_key)),
        a.on_download_via_vscode.map(|cb| menu_item("download-vscode-button", cb, U_DOWNLOAD.view_with(SvgProps { width: Some("16".into()), height: Some("16".into()), ..Default::default() }).into_any(), "BUTTON$DOWNLOAD_VIA_VSCODE")),
        a.on_download_conversation.map(|cb| menu_item("download-trajectory-button", cb, U_DOWNLOAD.view_with(SvgProps { width: Some("16".into()), height: Some("16".into()), ..Default::default() }).into_any(), "BUTTON$DOWNLOAD_CONVERSATION_DATA")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let info_section: Vec<AnyView> = [
        a.on_display_cost.map(|cb| menu_item("display-cost-button", cb, LUCIDE_GAUGE.view_with(SvgProps { size: Some("16".into()), ..Default::default() }).into_any(), "BUTTON$DISPLAY_COST")),
        a.on_archive.map(|cb| menu_item("archive-button", cb, LUCIDE_ARCHIVE.view_with(SvgProps { class: "h-4 w-4".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() }).into_any(), "COMMON$ARCHIVE_CONVERSATION")),
        a.on_unarchive.map(|cb| menu_item("unarchive-button", cb, LUCIDE_ARCHIVE_RESTORE.view_with(SvgProps { class: "h-4 w-4".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() }).into_any(), "COMMON$UNARCHIVE_CONVERSATION")),
        a.on_delete.map(|cb| menu_item("delete-button", cb, U_DELETE.view_with(SvgProps { width: Some("16".into()), height: Some("16".into()), ..Default::default() }).into_any(), "COMMON$DELETE_CONVERSATION")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let portaled = floating_style.is_some();
    view! {
        <ContextMenu
            node_ref=menu_ref
            test_id="context-menu"
            style=floating_style.unwrap_or_else(|| Signal::stored(String::new()))
            theme=if portaled { MenuTheme::Popover } else { MenuTheme::Default }
            position=if portaled { MenuPosition::None } else { position }
            alignment=if portaled { MenuAlignment::None } else { MenuAlignment::Right }
            spacing=if portaled { MenuSpacing::None } else { MenuSpacing::Default }
            class=if portaled { "mt-0 min-w-50 w-max max-w-[min(280px,100vw-16px)]" } else { "z-[200] mt-0" }
        >
            {section(edit_section, false)}
            {section(tools_section, false)}
            {section(control_section, false)}
            {section(info_section, true)}
        </ContextMenu>
    }
}

#[component]
pub fn ConversationCardActions(
    context_menu_open: Signal<bool>,
    on_context_menu_toggle: Callback<bool>,
    actions: CardActions,
    #[prop(into)] execution_status: Option<String>,
    #[prop(into)] conversation_id: Option<String>,
    #[prop(optional)] show_options: bool,
) -> impl IntoView {
    let paused = is_execution_paused(execution_status.as_deref());
    let active = is_execution_active(execution_status.as_deref());
    let anchor = NodeRef::<leptos::html::Button>::new();
    let bump = RwSignal::new(0u32);
    use_close_on_escape(
        context_menu_open,
        move || on_context_menu_toggle.run(false),
        Some(std::rc::Rc::new(move || anchor.get_untracked().map(|b| b.unchecked_into()))),
    );
    Effect::new(move |_| {
        if !context_menu_open.get() {
            return;
        }
        let handle = crate::utils::timers::request_animation_frame(move || {
            let _ = bump.try_update(|b| *b += 1);
        });
        on_cleanup(move || crate::utils::timers::cancel_animation_frame(handle));
        let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
            crate::utils::timers::request_animation_frame(move || {
                let _ = bump.try_update(|b| *b += 1);
            });
        });
        let window = web_sys::window().unwrap();
        let _ = window.add_event_listener_with_callback("resize", cb.as_ref().unchecked_ref());
        let _ = window.add_event_listener_with_callback_and_bool("scroll", cb.as_ref().unchecked_ref(), true);
        let keep = send_wrapper::SendWrapper::new(cb);
        on_cleanup(move || {
            let window = web_sys::window().unwrap();
            let _ = window.remove_event_listener_with_callback("resize", keep.as_ref().unchecked_ref());
            let _ = window.remove_event_listener_with_callback_and_bool("scroll", keep.as_ref().unchecked_ref(), true);
        });
    });
    let floating = Memo::new(move |_| {
        bump.track();
        if !context_menu_open.get() {
            return None;
        }
        let rect = anchor.get()?.get_bounding_client_rect();
        let window = web_sys::window().unwrap();
        let vw = window.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let vh = window.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let estimated = 320.0;
        let gutter = 8.0;
        let top = if rect.bottom() + estimated + gutter > vh {
            gutter.max(rect.top() - estimated - 4.0)
        } else {
            rect.bottom() + 4.0
        };
        let right = gutter.max(vw - rect.right());
        Some(format!("position: fixed; top: {top}px; right: {right}px; z-index: 100000;"))
    });
    let menu_actions = CardActions {
        on_stop: if active { actions.on_stop } else { None },
        on_download_via_vscode: if conversation_id.is_some() && show_options { actions.on_download_via_vscode } else { None },
        on_download_conversation: if conversation_id.is_some() { actions.on_download_conversation } else { None },
        ..actions
    };
    view! {
        <EllipsisButton
            node_ref=anchor
            on_click=Callback::new(move |e: web_sys::MouseEvent| {
                e.prevent_default();
                e.stop_propagation();
                on_context_menu_toggle.run(!context_menu_open.get_untracked());
            })
            aria_label=Signal::derive(|| t("COMMON$MORE_OPTIONS"))
            class=if paused { "opacity-60".to_string() } else { String::new() }
        />
        <Show when=move || context_menu_open.get() && floating.get().is_some()>
            <Portal>
                <ConversationCardContextMenu
                    ignore_outside_click=anchor
                    floating_style=Signal::derive(move || floating.get().unwrap_or_default())
                    on_close=Callback::new(move |_| on_context_menu_toggle.run(false))
                    actions=menu_actions
                    position=MenuPosition::Bottom
                />
            </Portal>
        </Show>
    }
}

// ── card ────────────────────────────────────────────────────────────────────

#[derive(Clone, Default)]
pub struct CardCallbacks {
    pub on_delete: Option<Callback<()>>,
    pub on_archive: Option<Callback<()>>,
    pub on_unarchive: Option<Callback<()>>,
    pub on_stop: Option<Callback<()>>,
    pub on_change_title: Option<Callback<String>>,
    pub on_edit_tags: Option<Callback<()>>,
    pub on_toggle_pin: Option<Callback<()>>,
    pub on_click: Option<Callback<()>>,
    pub on_context_menu_toggle: Option<Callback<bool>>,
}

fn wrap(cb: Option<Callback<()>>, toggle: Option<Callback<bool>>) -> Option<Callback<web_sys::MouseEvent>> {
    cb.map(|cb| {
        Callback::new(move |e: web_sys::MouseEvent| {
            e.prevent_default();
            e.stop_propagation();
            cb.run(());
            if let Some(t) = toggle {
                t.run(false);
            }
        })
    })
}

#[component]
pub fn ConversationCard(
    data: CardData,
    callbacks: CardCallbacks,
    #[prop(optional)] show_options: bool,
    #[prop(into)] context_menu_open: Signal<bool>,
    #[prop(into)] is_active: Signal<bool>,
    #[prop(default = true)] show_repository_metadata: bool,
    #[prop(optional)] show_llm_profiles: bool,
    #[prop(optional)] show_tags: bool,
    #[prop(optional)] is_archived: bool,
    #[prop(optional)] is_pinned: bool,
    #[prop(optional)] always_show_pin_icon: bool,
) -> impl IntoView {
    let title_mode = RwSignal::new("view");
    let display_tags = get_display_conversation_tags(data.tags.as_ref());
    let show_tag_chip_row = show_tags && !display_tags.is_empty();
    let toggle = callbacks.on_context_menu_toggle;
    let toggle_cb = toggle.unwrap_or_else(|| Callback::new(|_| {}));
    let title = data.title.clone();
    let on_change_title = callbacks.on_change_title;
    let on_title_save = Callback::new(move |new_title: String| {
        if !new_title.is_empty() && new_title != title {
            if let Some(cb) = on_change_title {
                cb.run(new_title);
            }
        }
        title_mode.set("view");
    });
    let conversation_id = data.conversation_id.clone();
    let download_id = conversation_id.clone();
    let download_mutation = crate::hooks::conversation::use_download_conversation();
    let actions = CardActions {
        on_delete: wrap(callbacks.on_delete, toggle),
        on_archive: wrap(callbacks.on_archive, toggle),
        on_unarchive: wrap(callbacks.on_unarchive, toggle),
        on_stop: wrap(callbacks.on_stop, toggle),
        on_edit: on_change_title.map(|_| {
            Callback::new(move |e: web_sys::MouseEvent| {
                e.prevent_default();
                e.stop_propagation();
                title_mode.set("edit");
                if let Some(t) = toggle {
                    t.run(false);
                }
            })
        }),
        on_edit_tags: wrap(callbacks.on_edit_tags, toggle),
        on_download_via_vscode: Some(Callback::new({
            let id = conversation_id.clone();
            move |e: web_sys::MouseEvent| {
                e.prevent_default();
                e.stop_propagation();
                crate::services::tracking::track("download_vscode_button_clicked");
                let id = id.clone();
                leptos::task::spawn_local(async move {
                    if let Ok(Some(url)) = crate::api::conversation::service::get_vscode_url_for(&id).await {
                        if let Some(u) = crate::utils::transform_vscode_url(Some(&url)) {
                            let _ = web_sys::window().unwrap().open_with_url_and_target(&u, "_blank");
                        }
                    }
                });
                if let Some(t) = toggle {
                    t.run(false);
                }
            }
        })),
        on_download_conversation: Some(Callback::new(move |e: web_sys::MouseEvent| {
            e.prevent_default();
            e.stop_propagation();
            let id = download_id.clone();
            leptos::task::spawn_local(async move {
                let _ = download_mutation.mutate_async(id).await;
                if let Some(t) = toggle {
                    t.run(false);
                }
            });
        })),
        on_display_cost: None,
        on_show_agent_tools: None,
        on_show_skills: None,
    };
    let has_context_menu = callbacks.on_delete.is_some()
        || callbacks.on_archive.is_some()
        || callbacks.on_unarchive.is_some()
        || on_change_title.is_some()
        || callbacks.on_edit_tags.is_some()
        || show_options;
    let has_hover_actions = has_context_menu || callbacks.on_toggle_pin.is_some();
    let persistent_pin = always_show_pin_icon && is_pinned && callbacks.on_toggle_pin.is_some();
    let should_render_footer = show_repository_metadata
        || is_archived
        || (show_llm_profiles && (data.agent_kind.as_deref() == Some("acp") || data.llm_model.as_deref().is_some_and(|m| !m.is_empty())))
        || show_tag_chip_row;
    let ts = if data.last_updated_at.is_empty() { data.created_at.clone() } else { data.last_updated_at.clone() };
    let has_ts = !ts.is_empty();
    let on_toggle_pin = callbacks.on_toggle_pin;
    let pin_test_id = format!("conversation-pin-toggle-{}", data.conversation_id);
    let pin_button = move || {
        on_toggle_pin.map(|cb| {
            view! {
                <button
                    type="button"
                    data-testid=pin_test_id.clone()
                    aria-pressed=is_pinned.to_string()
                    aria-label=move || if is_pinned { t("CONVERSATION_PANEL$UNPIN_CONVERSATION") } else { t("CONVERSATION_PANEL$PIN_CONVERSATION") }
                    on:click=move |e: web_sys::MouseEvent| {
                        e.prevent_default();
                        e.stop_propagation();
                        cb.run(());
                    }
                    class="flex shrink-0 cursor-pointer items-center justify-center rounded-md p-1 text-muted hover:bg-contrast/10 hover:text-contrast"
                >
                    {LUCIDE_PIN.view_with(SvgProps {
                        class: cn!("h-3.5 w-3.5", (is_pinned, "fill-current")),
                        attrs: vec![("aria-hidden".into(), "true".into())],
                        ..Default::default()
                    })}
                </button>
            }
        })
    };
    let status = data.status().map(str::to_string);
    let actions_view = {
        let status = status.clone();
        let id = data.conversation_id.clone();
        move || {
            view! {
                <ConversationCardActions
                    context_menu_open=context_menu_open
                    on_context_menu_toggle=toggle_cb
                    actions=actions
                    execution_status=status.clone()
                    conversation_id=Some(id.clone())
                    show_options=show_options
                />
            }
        }
    };
    let on_click = callbacks.on_click;
    let ts_for_view = ts.clone();
    let data_for_footer = data.clone();
    view! {
        <div
            data-testid="conversation-card"
            data-context-menu-open=move || context_menu_open.get().to_string()
            data-active=move || if is_active.get() { "true" } else { "false" }
            on:click=move |_| {
                if let Some(cb) = on_click {
                    cb.run(());
                }
            }
            class=move || cn!(
                "group relative h-auto w-full cursor-pointer rounded-md py-1 pl-2 pr-1 transition-colors",
                (!context_menu_open.get(), "hover:bg-surface"),
                (is_active.get() || context_menu_open.get(), "bg-surface")
            )
        >
            <div class="flex items-center w-full min-w-0">
                <div class="flex items-center gap-2 flex-1 min-w-0 overflow-hidden">
                    <ConversationCardHeader
                        title=data.title.clone()
                        title_mode=title_mode.into()
                        on_title_save=on_title_save
                        execution_status=data.execution_status.clone()
                        sandbox_status=data.sandbox_status.clone()
                    />
                    {(data.sandbox_status.as_deref() == Some("ERROR")).then(|| view! { <ConversationStatusBadges /> })}
                </div>
                <div
                    data-testid="conversation-card-trailing-slot"
                    class=move || cn!(
                        "relative ml-auto pl-2 flex items-center justify-end shrink-0",
                        if persistent_pin {
                            "min-w-[3.75rem]".to_string()
                        } else if has_hover_actions {
                            hover_reveal_reserve(context_menu_open.get())
                        } else {
                            String::new()
                        }
                    )
                >
                    {(!persistent_pin && has_ts).then(|| {
                        let ts = ts_for_view.clone();
                        view! {
                            <p class=move || cn!(
                                "text-xs text-muted text-right whitespace-nowrap transition-opacity -translate-x-1.5",
                                (has_hover_actions, hover_reveal_yield(context_menu_open.get()))
                            )>
                                <time>{format_time_delta(&ts)}</time>
                            </p>
                        }
                    })}
                    {has_hover_actions.then(|| {
                        let actions_view = actions_view.clone();
                        let actions_view2 = actions_view.clone();
                        let ts = ts_for_view.clone();
                        view! {
                            <div
                                data-testid="conversation-card-hover-actions"
                                class=move || cn!(
                                    "absolute right-0 top-1/2 flex -translate-y-1/2 items-center gap-0.5 transition-opacity",
                                    if persistent_pin { "pointer-events-auto visible opacity-100".to_string() } else { hover_reveal_action(context_menu_open.get()) }
                                )
                            >
                                {pin_button.clone()()}
                                {(persistent_pin && has_ts && has_context_menu).then(|| view! {
                                    <div class="relative shrink-0">
                                        <div class=move || hover_reveal_action(context_menu_open.get())>
                                            {actions_view()}
                                        </div>
                                        <p class=move || cn!(
                                            "pointer-events-none absolute inset-0 items-center justify-end",
                                            "text-xs text-muted whitespace-nowrap -translate-x-1.5",
                                            hover_reveal_pinned_timestamp(context_menu_open.get())
                                        )>
                                            <time>{format_time_delta(&ts)}</time>
                                        </p>
                                    </div>
                                })}
                                {(!persistent_pin && has_context_menu).then(actions_view2)}
                            </div>
                        }
                    })}
                </div>
            </div>
            {should_render_footer.then(|| view! {
                <ConversationCardFooter
                    data=data_for_footer.clone()
                    show_repository_metadata=show_repository_metadata
                    show_timestamp=false
                    show_agent_chip=show_llm_profiles
                    show_tags=show_tag_chip_row
                    is_archived=is_archived
                />
            })}
        </div>
    }
}

// ── compact row (collapsed rail) ────────────────────────────────────────────

#[component]
pub fn CompactConversationRow(
    data: CardData,
    #[prop(into)] is_active: Signal<bool>,
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(default = true)] show_repository_metadata: bool,
    #[prop(optional)] show_llm_profiles: bool,
    #[prop(optional)] show_tags: bool,
) -> impl IntoView {
    let preview_data = data.clone();
    let preview = move || {
        let d = preview_data.clone();
        let title = d.title.clone();
        view! {
            <div class="w-65 p-3">
                <div class="flex items-center gap-2 mb-1">
                    <ConversationStatusDot execution_status=d.status().map(str::to_string) sandbox_status=d.sandbox_status.clone() show_tooltip=false />
                    <span class="text-sm font-medium text-contrast truncate" title=title.clone()>
                        {if title.is_empty() { t("CONVERSATION$UNTITLED") } else { title.clone() }}
                    </span>
                </div>
                <ConversationCardFooter
                    data=d.clone()
                    show_repository_metadata=show_repository_metadata
                    show_agent_chip=show_llm_profiles
                    show_tags=show_tags
                />
            </div>
        }
    };
    let id = data.conversation_id.clone();
    let path = Signal::derive(move || backend_scoped_path(&format!("/conversations/{id}")));
    let label = if data.title.is_empty() { data.conversation_id.clone() } else { data.title.clone() };
    let row_id = data.conversation_id.clone();
    let row_status = data.status().map(str::to_string);
    let row_sandbox = data.sandbox_status.clone();
    view! {
        <HeroTooltip content=preview content_class=COMPACT_PREVIEW_CONTENT_CLASS placement="right" close_delay=100>
            <NavigationLink
                to=path
                on_click=Callback::new(move |_| {
                    if let Some(cb) = on_close {
                        cb.run(());
                    }
                })
                attr:data-testid="compact-conversation-row"
                attr:data-conversation-id=row_id
                attr:aria-label=label
                class_fn=Callback::new(move |nav_active: bool| cn!(
                    "flex items-center justify-center w-10 h-9 mx-auto rounded-md",
                    "transition-colors cursor-pointer",
                    if nav_active || is_active.get() { "bg-tertiary" } else { "hover:bg-surface-raised" }
                ))
            >
                <ConversationStatusDot execution_status=row_status sandbox_status=row_sandbox show_tooltip=false />
            </NavigationLink>
        </HeroTooltip>
    }
}

pub fn _unused(_: Arc<()>) {}

