//! Ports of `conversation-group-folder-list.tsx`,
//! `conversation-group-folder-row.tsx` and
//! `conversation-panel-pinned-section.tsx` (folder reordering is pending).

use std::collections::HashSet;

use leptos::prelude::*;

use super::helpers::{get_group_conversation_preview, ConversationGroup, ConversationGroupLaunch};
use super::row::ConversationRow;
use crate::i18n::{t, t_with};
use crate::icons::{SvgProps, LUCIDE_FOLDER, LUCIDE_FOLDER_OPEN, LUCIDE_PIN, LUCIDE_PLUS};
use crate::cn;

fn safe_suffix(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '-' })
        .collect()
}

#[component]
pub fn ConversationGroupFolderList(
    groups: Vec<ConversationGroup>,
    collapsed: RwSignal<HashSet<String>>,
    previews: RwSignal<HashSet<String>>,
    #[prop(into)] discovery_ids: Signal<Option<HashSet<String>>>,
    #[prop(into)] active_conversation_id: Signal<Option<String>>,
    #[prop(into)] is_creating: Signal<bool>,
    on_launch: Callback<ConversationGroupLaunch>,
) -> impl IntoView {
    let _ = active_conversation_id;
    let label = t("SIDEBAR$CONVERSATIONS");
    view! {
        <nav aria-label=label class="space-y-1 md:space-y-0.5 pb-1">
            {groups.into_iter().map(|group| {
                let id = group.id.clone();
                let collapsed_now = collapsed.get_untracked().contains(&id);
                let expanded = !collapsed_now;
                let preview_expanded = previews.get_untracked().contains(&id);
                let discovery = discovery_ids.get_untracked();
                let active = active_conversation_id.get_untracked();
                let suffix = safe_suffix(&id);
                let launch = group.launch.clone();
                view! {
                    <ConversationGroupFolderRow
                        group=group
                        expanded=expanded
                        preview_expanded=preview_expanded
                        suffix=suffix
                        discovery_ids=discovery
                        active_conversation_id=active
                        is_creating=is_creating.get_untracked()
                        on_toggle=Callback::new({
                            let id = id.clone();
                            move |_| collapsed.update(|set| {
                                if set.contains(&id) { set.remove(&id); } else { set.insert(id.clone()); }
                            })
                        })
                        on_toggle_preview=Callback::new({
                            let id = id.clone();
                            move |_| previews.update(|set| {
                                if set.contains(&id) { set.remove(&id); } else { set.insert(id.clone()); }
                            })
                        })
                        on_launch=Callback::new(move |_| on_launch.run(launch.clone()))
                    />
                }
            }).collect_view()}
        </nav>
    }
}

#[component]
fn ConversationGroupFolderRow(
    group: ConversationGroup,
    expanded: bool,
    preview_expanded: bool,
    suffix: String,
    discovery_ids: Option<HashSet<String>>,
    active_conversation_id: Option<String>,
    is_creating: bool,
    on_toggle: Callback<()>,
    on_toggle_preview: Callback<()>,
    on_launch: Callback<()>,
) -> impl IntoView {
    let heading_id = format!("thread-folder-{suffix}");
    let content_id = format!("thread-folder-content-{suffix}");
    let label = group.label.clone();
    let toggle_label = if expanded {
        t_with("CONVERSATION_PANEL$COLLAPSE_FOLDER", &[("label", group.label.clone())])
    } else {
        t_with("CONVERSATION_PANEL$EXPAND_FOLDER", &[("label", group.label.clone())])
    };
    let add_label = t_with("CONVERSATION_PANEL$ADD_CONVERSATION_TO_GROUP", &[("label", group.label.clone())]);
    let preview = get_group_conversation_preview(
        &group.conversations,
        preview_expanded,
        active_conversation_id.as_deref(),
        discovery_ids.as_ref(),
    );
    let visible = preview.visible;
    let truncated = preview.is_preview_truncated;
    let showing_all = preview.is_showing_all;
    let more_label = if showing_all {
        t("CONVERSATION_PANEL$LESS")
    } else {
        t("CONVERSATION_PANEL$MORE")
    };
    view! {
        <section
            aria-labelledby=heading_id.clone()
            data-testid=format!("thread-folder-{suffix}")
            class="relative rounded-md"
        >
            <div>
                <div class=cn!(
                    "flex h-8 w-full min-w-0 items-center gap-0.5 rounded-md pl-2 pr-1 text-sm font-normal",
                    "text-muted transition-colors hover:bg-surface-raised hover:text-contrast"
                )>
                    <button
                        type="button"
                        id=heading_id.clone()
                        aria-expanded=expanded.to_string()
                        aria-controls=content_id.clone()
                        data-testid=format!("thread-folder-drag-{suffix}")
                        aria-label=toggle_label
                        on:click=move |_| on_toggle.run(())
                        class=cn!(
                            "group/folder flex min-h-8 min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-md py-1 text-left text-inherit outline-none",
                            "focus-visible:ring-1 focus-visible:ring-border"
                        )
                    >
                        <span class=if expanded {
                            "block group-hover/folder:hidden"
                        } else {
                            "hidden group-hover/folder:block"
                        }>
                            {LUCIDE_FOLDER_OPEN.view_with(SvgProps { class: "h-4 w-4 shrink-0".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                        </span>
                        <span class=if expanded {
                            "hidden group-hover/folder:block"
                        } else {
                            "block group-hover/folder:hidden"
                        }>
                            {LUCIDE_FOLDER.view_with(SvgProps { class: "h-4 w-4 shrink-0".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                        </span>
                        <span class="truncate">{label}</span>
                    </button>
                    <button
                        type="button"
                        disabled=is_creating
                        aria-label=add_label
                        data-testid=format!("add-conversation-to-group-{suffix}")
                        on:click=move |event: web_sys::MouseEvent| {
                            event.prevent_default();
                            event.stop_propagation();
                            on_launch.run(());
                        }
                        class=cn!(
                            "inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-md",
                            "text-inherit transition-colors hover:bg-contrast/10 hover:text-contrast",
                            "focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-border",
                            "disabled:cursor-not-allowed disabled:opacity-50"
                        )
                    >
                        {LUCIDE_PLUS.view_with(SvgProps { class: "h-3.5 w-3.5 shrink-0".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                    </button>
                </div>
                {expanded.then(|| view! {
                    <div id=content_id.clone() class="mt-0.5 space-y-0.5">
                        {visible.into_iter().map(|conversation| view! {
                            <ConversationRow conversation=conversation />
                        }).collect_view()}
                        {truncated.then(|| view! {
                            <div class="pl-2">
                                <button
                                    type="button"
                                    data-testid=format!("thread-folder-view-more-{suffix}")
                                    on:click=move |_| on_toggle_preview.run(())
                                    class="cursor-pointer text-xs text-text-dim hover:text-contrast"
                                >
                                    {more_label.clone()}
                                </button>
                            </div>
                        })}
                    </div>
                })}
            </div>
        </section>
    }
}

#[component]
pub fn ConversationPanelPinnedSection(
    pinned_conversations: Vec<crate::api::conversation::types::AppConversation>,
    preview_expanded: bool,
    #[prop(into)] active_conversation_id: Signal<Option<String>>,
    #[prop(default = false)] show_divider: bool,
    on_toggle_preview: Callback<()>,
) -> impl IntoView {
    let preview = get_group_conversation_preview(
        &pinned_conversations,
        preview_expanded,
        active_conversation_id.get_untracked().as_deref(),
        None,
    );
    let visible = preview.visible;
    let truncated = preview.is_preview_truncated;
    let showing_all = preview.is_showing_all;
    let more_label = if showing_all {
        t("CONVERSATION_PANEL$LESS")
    } else {
        t("CONVERSATION_PANEL$MORE")
    };
    view! {
        <section
            data-testid="conversation-panel-pinned-section"
            class=cn!(
                "pt-1",
                if show_divider { "mb-2 border-b border-border-subtle pb-2" } else { "pb-2" }
            )
        >
            <h3 class="flex items-center gap-1.5 py-1.5 pl-2 text-sm font-normal text-muted">
                {LUCIDE_PIN.view_with(SvgProps { class: "h-3.5 w-3.5 shrink-0".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                {move || t("CONVERSATION_PANEL$PINNED")}
            </h3>
            <div class="space-y-0.5">
                {visible.into_iter().map(|conversation| view! {
                    <ConversationRow conversation=conversation in_pinned_section=true />
                }).collect_view()}
            </div>
            {truncated.then(|| view! {
                <div class="pl-2 pt-0.5">
                    <button
                        type="button"
                        data-testid="conversation-panel-pinned-view-more"
                        on:click=move |_| on_toggle_preview.run(())
                        class="cursor-pointer text-xs text-text-dim hover:text-contrast"
                    >
                        {more_label.clone()}
                    </button>
                </div>
            })}
        </section>
    }
}



