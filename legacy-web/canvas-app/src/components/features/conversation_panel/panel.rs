//! Port of `src/components/features/conversation-panel/conversation-panel.tsx`
//! (chronological + grouped-by-folder layouts). Drag-to-reorder folders and
//! the tags editor are the remaining gaps.

use std::collections::{HashMap, HashSet};

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::groups::{ConversationGroupFolderList, ConversationPanelPinnedSection};
use super::helpers::*;
use super::menus::{ConversationActiveTagFilters, ConversationLayoutsMenu};
use super::new_thread::ConversationPanelNewThreadPicker;
use super::row::PanelRowContext;
use super::card::ConversationCardSkeleton;
use super::row::ConversationRow;
use crate::api::conversation::types::AppConversation;
use crate::api::conversation::service;
use crate::components::shared::modals::ConfirmModalLayout;
use crate::context::navigation::{use_navigate_fn, use_navigation};
use crate::hooks::dom::use_click_outside;
use crate::hooks::conversations::{
    use_delete_conversation, use_paginated_conversations, use_resolved_workspaces,
    use_unified_pause_conversation, use_update_conversation,
};
use crate::i18n::{t, t_with, t_with_untracked, t_untracked};
use crate::components::toast::{self};
use crate::stores::conversation_panel::{self as prefs};
use crate::utils::format::is_execution_active;
use crate::cn;

fn now_ms() -> f64 {
    js_sys::Date::now()
}

#[component]
pub fn ConversationPanel() -> impl IntoView {
    let nav = use_navigation();
    let navigate = StoredValue::new(use_navigate_fn());
    let conversations = use_paginated_conversations(20);
    let resolved_workspaces = use_resolved_workspaces();
    let preferences = Memo::new(move |_| prefs::preferences().get());

    let active_backend = crate::api::backend_registry::active_store::use_active_backend();
    let backend_id = StoredValue::new(active_backend.backend.id.clone());
    let pinned_ids = Memo::new(move |_| prefs::pinned_ids(&backend_id.get_value()));
    let archived_ids = Memo::new(move |_| prefs::archived_ids(&backend_id.get_value()));
    let pinned_set: Signal<Vec<String>> = Signal::derive(move || pinned_ids.get());
    let archived_set: Signal<Vec<String>> = Signal::derive(move || archived_ids.get());
    let active_conversation_id = Signal::derive(move || nav.conversation_id.get());

    let all_loaded = Memo::new(move |_| {
        let pages = conversations.pages();
        let items: Vec<AppConversation> = pages.into_iter().flat_map(|p| p.items).collect();
        unique_by_id(items)
    });
    let page_by_id = Memo::new(move |_| {
        let mut map: HashMap<String, usize> = HashMap::new();
        for (index, page) in conversations.pages().into_iter().enumerate() {
            for conversation in page.items {
                map.entry(conversation.id).or_insert(index);
            }
        }
        map
    });

    let visible_conversations = Memo::new(move |_| {
        let archived: HashSet<String> = archived_ids.get().into_iter().collect();
        let show_archived = preferences.get().show_archived_conversations;
        all_loaded
            .get()
            .into_iter()
            .filter(|c| show_archived || !archived.contains(&c.id))
            .collect::<Vec<_>>()
    });
    let automation_facets = Memo::new(move |_| collect_automation_name_facets(&visible_conversations.get()));
    let tag_facets = Memo::new(move |_| collect_tag_facets(&visible_conversations.get()));
    let automation_filtered = Memo::new(move |_| {
        let p = preferences.get();
        apply_automation_conversation_filter(
            &visible_conversations.get(),
            &p.automation_filter_mode,
            &p.selected_automation_names,
            &automation_facets.get(),
        )
    });
    let tag_filtered = Memo::new(move |_| {
        let p = preferences.get();
        apply_tag_conversation_filter(
            &automation_filtered.get(),
            &p.selected_tag_facets,
            &tag_facets.get(),
        )
    });
    let pinned_conversations = Memo::new(move |_| {
        resolve_pinned_conversations(&pinned_ids.get(), &visible_conversations.get())
    });
    let scoped = Memo::new(move |_| {
        let p = preferences.get();
        let mut items = tag_filtered.get();
        if p.thread_scope == "relevant" {
            items.retain(|c| is_execution_active(c.execution_status.as_deref()));
        }
        filter_out_pinned_conversations(&items, &pinned_ids.get())
    });
    let partition = Memo::new(move |_| {
        let p = preferences.get();
        let cutoff = if prefs::is_older_conversation_cutoff(&p.older_conversation_cutoff) {
            p.older_conversation_cutoff.clone()
        } else {
            prefs::DEFAULT_OLDER_CONVERSATION_CUTOFF.to_string()
        };
        partition_by_cutoff(
            &scoped.get(),
            prefs::older_conversation_cutoff_ms(&cutoff),
            now_ms(),
        )
    });
    let sorted = Memo::new(move |_| {
        let (recent, older) = partition.get();
        let p = preferences.get();
        let visible = if p.show_older_conversations {
            let mut v = recent;
            v.extend(older);
            v
        } else {
            recent
        };
        sort_conversations_by_field(&visible, &p.conversation_sort)
    });
    let all_workspaces = Memo::new(move |_| {
        let p = preferences.get();
        if p.organize_mode != "grouped" || !crate::api::backend_registry::active_store::use_active_backend().backend.is_local() {
            return Vec::new();
        }
        let mut by_path: Vec<KnownWorkspace> = Vec::new();
        let normalize = |path: &str| path.trim().trim_end_matches('/').to_string();
        for ws in resolved_workspaces.get().workspaces {
            let key = normalize(&ws.path);
            if !key.is_empty() && !by_path.iter().any(|w| w.path == key) {
                by_path.push(KnownWorkspace { name: ws.name, path: key });
            }
        }
        for c in visible_conversations.get() {
            if let Some(path) = c.selected_workspace {
                let key = normalize(&path);
                if !key.is_empty() && !by_path.iter().any(|w| w.path == key) {
                    let label = key.split('/').filter(|s| !s.is_empty()).last().unwrap_or(&key).to_string();
                    by_path.push(KnownWorkspace { name: label, path: key });
                }
            }
        }
        by_path
    });
    let groups = Memo::new(move |_| {
        let p = preferences.get();
        if p.organize_mode != "grouped" {
            return Vec::new();
        }
        let (recent, older) = partition.get();
        let mut source = recent;
        if p.show_older_conversations {
            source.extend(older);
        }
        group_conversations(
            &source,
            crate::api::backend_registry::active_store::use_active_backend().backend.is_local(),
            &p.conversation_sort,
            &t("CONVERSATION_PANEL$NO_WORKSPACE"),
            &t("CONVERSATION_PANEL$NO_REPOSITORY"),
            &all_workspaces.get(),
        )
    });
    let ordered_groups = Memo::new(move |_| {
        let p = preferences.get();
        apply_group_folder_order(&groups.get(), |g| g.id.as_str(), &p.group_folder_order)
    });
    let discovery_ids = Memo::new(move |_| {
        Some(get_group_discovery_conversation_ids(
            &scoped.get(),
            &page_by_id.get(),
            true,
            active_conversation_id.get_untracked().as_deref(),
        ))
    });

    let collapsed_groups = RwSignal::new(HashSet::<String>::new());
    let expanded_group_previews = RwSignal::new(HashSet::<String>::new());
    let expanded_pinned = RwSignal::new(false);
    let list_scrolled = RwSignal::new(false);
    let filter_menu_open = RwSignal::new(false);
    let filter_menu_ref = NodeRef::<leptos::html::Div>::new();
    use_click_outside(crate::hooks::dom::node_el(filter_menu_ref), None, move || {
        filter_menu_open.set(false)
    });

    let confirm_delete = RwSignal::new(None::<(String, String)>);
    let confirm_archive = RwSignal::new(None::<(String, String)>);
    let confirm_stop = RwSignal::new(None::<String>);
    let confirm_delete_all = RwSignal::new(false);
    let creating = RwSignal::new(false);

    let delete_mutation = use_delete_conversation();
    let pause_mutation = use_unified_pause_conversation();
    let update_mutation = use_update_conversation();

    let on_delete = Callback::new(move |value: (String, String)| confirm_delete.set(Some(value)));
    let on_archive = Callback::new(move |value: (String, String)| confirm_archive.set(Some(value)));
    let on_unarchive = Callback::new(move |id: String| {
        prefs::remove_archived_conversation(&backend_id.get_value(), &id);
    });
    let on_stop = Callback::new(move |id: String| confirm_stop.set(Some(id)));
    let on_rename = Callback::new(move |(id, title): (String, String)| {
        update_mutation.mutate_with(
            crate::hooks::conversations::UpdateTitle { conversation_id: id, new_title: title },
            |_| toast::display_success_toast(&t_untracked("CONVERSATION$TITLE_UPDATED")),
            |_| {},
        );
    });
    let on_toggle_pin = Callback::new(move |id: String| {
        prefs::toggle_pin(&backend_id.get_value(), &id);
    });
    let panel_ctx = PanelRowContext {
        active_conversation_id,
        pinned_ids: pinned_set,
        archived_ids: archived_set,
        show_repository_metadata: Signal::derive(move || preferences.get().show_repo_branch_metadata),
        show_llm_profiles: Signal::derive(move || preferences.get().show_llm_profiles),
        show_tags: Signal::derive(move || preferences.get().show_tags_metadata),
        on_delete,
        on_archive,
        on_unarchive,
        on_stop,
        on_rename,
        on_toggle_pin,
    };
    provide_context(panel_ctx);

    let launch_group = Callback::new(move |launch: ConversationGroupLaunch| {
        if creating.get_untracked() {
            return;
        }
        creating.set(true);
        let navigate = navigate.get_value();
        leptos::task::spawn_local(async move {
            match service::create_local_conversation(None, launch.working_dir).await {
                Ok(id) => navigate(&format!("/conversations/{id}"), false),
                Err(error) => toast::display_api_error_toast(&error, &t_untracked("ERROR$GENERIC")),
            }
            creating.set(false);
        });
    });

    // Prune pins that no longer exist in the loaded pages.
    Effect::new(move |_| {
        let data = conversations.data();
        if let Some(data) = data {
            let ids: Vec<String> = data.pages.into_iter().flat_map(|p| p.items.into_iter().map(|c| c.id)).collect();
            prefs::prune_missing_pinned(&backend_id.get_value(), &ids);
        }
    });

    let show_initial_skeleton = move || conversations.is_loading() || conversations.data().is_none();
    let toggle_all_groups = move || {
        let ids: Vec<String> = ordered_groups.get().into_iter().map(|g| g.id).collect();
        if ids.is_empty() {
            return;
        }
        let all_collapsed = ids.iter().all(|id| collapsed_groups.get_untracked().contains(id));
        collapsed_groups.update(|set| {
            if all_collapsed {
                for id in &ids { set.remove(id); }
            } else {
                for id in &ids { set.insert(id.clone()); }
            }
        });
    };
    let all_groups_collapsed = move || {
        let ids: Vec<String> = ordered_groups.get().into_iter().map(|g| g.id).collect();
        !ids.is_empty() && ids.iter().all(|id| collapsed_groups.get().contains(id))
    };

    view! {
        <div data-testid="conversation-panel" class="flex h-full min-h-0 w-full flex-col">
            <div class=move || cn!(
                "-ml-2.5 w-[calc(100%+0.625rem)] max-w-none box-border border-b",
                if list_scrolled.get() { "border-border" } else { "border-transparent" }
            )>
                <div class="flex min-w-0 flex-nowrap items-center gap-x-2 py-2 pl-4 pr-2.5 text-muted">
                    {move || {
                        let has_groups = preferences.get().organize_mode == "grouped" && !ordered_groups.get().is_empty();
                        if has_groups {
                            view! {
                                <button
                                    type="button"
                                    data-testid="conversations-header-toggle"
                                    aria-expanded=move || (!all_groups_collapsed()).to_string()
                                    on:click=move |_| toggle_all_groups()
                                    class=cn!(
                                        "min-w-0 cursor-pointer truncate text-left text-sm font-medium",
                                        "text-muted transition-colors hover:text-white",
                                        "focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-border"
                                    )
                                >
                                    {move || t("SIDEBAR$CONVERSATIONS")}
                                </button>
                            }.into_any()
                        } else {
                            view! {
                                <span class="min-w-0 truncate text-sm font-medium text-muted">
                                    {move || t("SIDEBAR$CONVERSATIONS")}
                                </span>
                            }.into_any()
                        }
                    }}
                    <div class="ml-auto flex shrink-0 items-center gap-0.5">
                        <ConversationPanelNewThreadPicker />
                        <ConversationLayoutsMenu
                            menu_open=filter_menu_open
                            menu_ref=filter_menu_ref
                            local_backend=Signal::derive(move || crate::api::backend_registry::active_store::use_active_backend().backend.is_local())
                            tag_facets=Signal::derive(move || tag_facets.get())
                            automation_name_facets=Signal::derive(move || automation_facets.get())
                            total_conversations_count=Signal::derive(move || all_loaded.get().len())
                            on_request_delete_all=Callback::new(move |_| confirm_delete_all.set(true))
                        />
                    </div>
                </div>
            </div>

            <ConversationActiveTagFilters />

            <div
                data-testid="conversation-panel-list-scroll"
                on:scroll=move |event: web_sys::Event| {
                    if let Some(target) = event.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                        list_scrolled.set(target.scroll_top() > 0);
                    }
                }
                class="flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden overscroll-contain custom-scrollbar-always conversation-panel-list-scroll"
            >
                {move || {
                    let p = preferences.get();
                    let _ = pinned_ids.get();
                    let _ = archived_ids.get();
                    if show_initial_skeleton() {
                        return view! { <ConversationCardSkeleton /> }.into_any();
                    }

                    let pinned = pinned_conversations.get();
                    let groups_now = ordered_groups.get();
                    let empty_flat = sorted.get().is_empty();
                    let empty_groups = groups_now.is_empty();
                    let list_empty = if p.organize_mode == "grouped" { empty_groups } else { empty_flat };
                    if list_empty && pinned.is_empty() {
                        let empty_key = if p.automation_filter_mode != "all" && !automation_filtered.get().is_empty() {
                            "CONVERSATION_PANEL$NO_AUTOMATION_MATCHES"
                        } else if !p.selected_tag_facets.is_empty() && !automation_filtered.get().is_empty() {
                            "CONVERSATION_PANEL$NO_TAG_MATCHES"
                        } else {
                            "CONVERSATION$NO_CONVERSATIONS"
                        };
                        return view! {
                            <div data-testid="conversation-panel-empty-state" class="flex min-h-0 flex-1 flex-col items-center justify-center px-4 py-8">
                                <p class="text-xs text-muted">{t(empty_key)}</p>
                            </div>
                        }.into_any();
                    }

                    let mut parts: Vec<AnyView> = Vec::new();
                    if !pinned.is_empty() {
                        let preview_expanded = expanded_pinned.get();
                        parts.push(view! {
                            <ConversationPanelPinnedSection
                                pinned_conversations=pinned
                                preview_expanded=preview_expanded
                                active_conversation_id=active_conversation_id
                                show_divider=p.organize_mode == "chronological"
                                on_toggle_preview=Callback::new(move |_| expanded_pinned.update(|v| *v = !*v))
                            />
                        }.into_any());
                    }

                    if p.organize_mode == "grouped" && !groups_now.is_empty() {
                        parts.push(view! {
                            <ConversationGroupFolderList
                                groups=groups_now
                                collapsed=collapsed_groups
                                previews=expanded_group_previews
                                discovery_ids=Signal::derive(move || discovery_ids.get())
                                active_conversation_id=active_conversation_id
                                is_creating=Signal::derive(move || creating.get())
                                on_launch=launch_group
                            />
                        }.into_any());
                    } else if p.organize_mode == "chronological" {
                        let items = sorted.get();
                        parts.push(view! {
                            <div class="space-y-0.5">
                                {items.into_iter().map(|conversation| view! {
                                    <ConversationRow conversation=conversation />
                                }).collect_view()}
                            </div>
                        }.into_any());
                    }

                    let (recent, older) = partition.get();
                    let older_hidden = !older.is_empty() && !p.show_older_conversations;
                    if conversations.has_next_page() && !older_hidden {
                        parts.push(view! {
                            {if conversations.is_fetching_next_page() {
                                view! { <div class="py-1"><ConversationCardSkeleton /></div> }.into_any()
                            } else {
                                view! {
                                    <div class="flex justify-center py-4">
                                        <button
                                            type="button"
                                            data-testid="load-more-conversations"
                                            on:click=move |_| conversations.fetch_next_page()
                                            class="text-xs text-muted hover:text-contrast"
                                        >
                                            {move || t("CONVERSATION$LOAD_MORE")}
                                        </button>
                                    </div>
                                }.into_any()
                            }}
                        }.into_any());
                    }
                    let _ = recent;
                    view! { <>{parts}</> }.into_any()
                }}
            </div>

            {move || confirm_delete.get().map(|(id, title)| {
                let id_for_confirm = id.clone();
                let navigate = navigate.get_value();
                let backend_id = backend_id.get_value();
                view! {
                    <ConfirmDeleteModal
                        conversation_title=Some(title)
                        on_confirm=Callback::new(move |_| {
                            let id = id_for_confirm.clone();
                            let current = active_conversation_id.get_untracked();
                            let backend_id = backend_id.clone();
                            let navigate = navigate.clone();
                            delete_mutation.mutate_with(id.clone(), move |_| {
                                prefs::remove_archived_conversation(&backend_id, &id);
                                if current.as_deref() == Some(id.as_str()) {
                                    navigate("/conversations", false);
                                }
                            }, |_| {});
                            confirm_delete.set(None);
                        })
                        on_cancel=Callback::new(move |_| confirm_delete.set(None))
                    />
                }
            })}

            {move || confirm_archive.get().map(|(id, title)| {
                let id_for_confirm = id.clone();
                let navigate = navigate.get_value();
                let backend_id = backend_id.get_value();
                view! {
                    <ConfirmArchiveModal
                        conversation_title=Some(title)
                        on_confirm=Callback::new(move |_| {
                            prefs::archive_conversation(&backend_id, &id_for_confirm);
                            prefs::unpin_conversation(&backend_id, &id_for_confirm);
                            if active_conversation_id.get_untracked().as_deref() == Some(id_for_confirm.as_str()) {
                                navigate("/conversations", false);
                            }
                            confirm_archive.set(None);
                        })
                        on_cancel=Callback::new(move |_| confirm_archive.set(None))
                    />
                }
            })}

            {move || confirm_stop.get().map(|id| view! {
                <ConfirmStopModal
                    on_confirm=Callback::new(move |_| {
                        pause_mutation.mutate(id.clone());
                        confirm_stop.set(None);
                    })
                    on_cancel=Callback::new(move |_| confirm_stop.set(None))
                />
            })}

            {move || confirm_delete_all.get().then(|| {
                let ids: Vec<String> = all_loaded.get().into_iter().map(|c| c.id).collect();
                let count = ids.len();
                view! {
                    <ConfirmDeleteAllModal
                        count=count
                        on_confirm=Callback::new(move |_| {
                            let ids = ids.clone();
                            leptos::task::spawn_local(async move {
                                for id in ids {
                                    let _ = delete_mutation.mutate_async(id).await;
                                }
                            });
                            confirm_delete_all.set(false);
                        })
                        on_cancel=Callback::new(move |_| confirm_delete_all.set(false))
                    />
                }
            })}
        </div>
    }
}

#[component]
fn ConfirmDeleteModal(
    conversation_title: Option<String>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    let title = t("CONVERSATION$CONFIRM_DELETE");
    let description = match conversation_title {
        Some(title) if !title.is_empty() => {
            t_with("CONVERSATION$DELETE_WARNING_WITH_TITLE", &[("title", title)])
        }
        _ => t("CONVERSATION$DELETE_WARNING"),
    };
    view! {
        <ConfirmModalLayout
            title=Signal::derive(move || title.clone())
            description=ViewFn::from(move || description.clone())
            confirm_label=Signal::derive(|| t("ACTION$CONFIRM_DELETE"))
            on_confirm=on_confirm
            on_cancel=on_cancel
        />
    }
}

#[component]
fn ConfirmArchiveModal(
    conversation_title: Option<String>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    let description = match conversation_title {
        Some(title) if !title.is_empty() => {
            t_with("CONVERSATION$ARCHIVE_WARNING_WITH_TITLE", &[("title", title)])
        }
        _ => t("CONVERSATION$ARCHIVE_WARNING"),
    };
    view! {
        <ConfirmModalLayout
            title=Signal::derive(|| t("CONVERSATION$CONFIRM_ARCHIVE"))
            description=ViewFn::from(move || description.clone())
            confirm_label=Signal::derive(|| t("ACTION$CONFIRM_ARCHIVE"))
            on_confirm=on_confirm
            on_cancel=on_cancel
        />
    }
}

#[component]
fn ConfirmStopModal(on_confirm: Callback<()>, on_cancel: Callback<()>) -> impl IntoView {
    view! {
        <ConfirmModalLayout
            title=Signal::derive(|| t("CONVERSATION$CONFIRM_CLOSE_CONVERSATION"))
            description=ViewFn::from(|| t("CONVERSATION$CLOSE_CONVERSATION_WARNING"))
            confirm_label=Signal::derive(|| t("ACTION$CONFIRM_CLOSE"))
            on_confirm=on_confirm
            on_cancel=on_cancel
        />
    }
}

#[component]
fn ConfirmDeleteAllModal(count: usize, on_confirm: Callback<()>, on_cancel: Callback<()>) -> impl IntoView {
    let description = t_with_untracked("CONVERSATION$CONFIRM_DELETE_ALL_DESC", &[("count", count.to_string())]);
    view! {
        <ConfirmModalLayout
            title=Signal::derive(|| t("CONVERSATION$CONFIRM_DELETE_ALL_TITLE"))
            description=ViewFn::from(move || description.clone())
            confirm_label=Signal::derive(|| t("ACTION$CONFIRM_DELETE"))
            on_confirm=on_confirm
            on_cancel=on_cancel
        />
    }
}








