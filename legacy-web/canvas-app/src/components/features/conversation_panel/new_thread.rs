//! Port of `conversation-panel-new-thread-picker.tsx` for local backends:
//! a flat workspace list that immediately starts a conversation.

use leptos::html;
use leptos::prelude::*;

use crate::api::conversation::service;
use crate::components::shared::loading_spinner::{LoadingSpinner, SpinnerSize};
use crate::components::toast::{self, ToastContent, ToastOptions, ToastType};
use crate::context::navigation::use_navigate_fn;
use crate::hooks::conversations::{use_resolved_workspaces, LocalWorkspace};
use crate::hooks::dom::{node_el, use_click_outside, use_close_on_escape};
use crate::i18n::{t, t_untracked};
use crate::icons::{SvgProps, LUCIDE_FOLDER, LUCIDE_FOLDER_PLUS};
use crate::utils::classes::*;
use crate::cn;

#[component]
pub fn ConversationPanelNewThreadPicker() -> impl IntoView {
    let open = RwSignal::new(false);
    let creating = RwSignal::new(false);
    let trigger_ref = NodeRef::<html::Button>::new();
    let wrapper_ref = NodeRef::<html::Div>::new();
    let resolved = use_resolved_workspaces();
    let navigate = use_navigate_fn();

    use_click_outside(node_el(wrapper_ref), None, move || open.set(false));
    use_close_on_escape(
        Signal::derive(move || open.get()),
        move || open.set(false),
        Some(std::rc::Rc::new(node_el(trigger_ref))),
    );

    let launch = Callback::new(move |working_dir: Option<String>| {
        if creating.get_untracked() {
            return;
        }
        open.set(false);
        creating.set(true);
        let toast_id = toast::show(
            ToastType::Loading,
            ToastContent::Text(t_untracked("HOME$CREATING_CONVERSATION")),
            ToastOptions::default(),
        );
        let navigate = navigate.clone();
        leptos::task::spawn_local(async move {
            match service::create_local_conversation(None, working_dir).await {
                Ok(id) => {
                    toast::dismiss(Some(&toast_id));
                    navigate(&format!("/conversations/{id}"), false);
                }
                Err(error) => {
                    toast::dismiss(Some(&toast_id));
                    toast::display_api_error_toast(&error, &t_untracked("ERROR$GENERIC"));
                }
            }
            creating.set(false);
        });
    });

    let label = t("CONVERSATION_PANEL$NEW_THREAD_FOLDER_ARIA");
    view! {
        <div node_ref=wrapper_ref class="relative shrink-0">
            <button
                node_ref=trigger_ref
                type="button"
                class=cn!(
                    "inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md",
                    "text-muted transition-colors hover:bg-surface-raised hover:text-contrast",
                    "focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-border",
                    "disabled:cursor-not-allowed disabled:opacity-50"
                )
                aria-label=label
                aria-expanded=move || open.get().to_string()
                aria-haspopup="menu"
                disabled=move || creating.get()
                data-testid="conversation-panel-new-thread-picker"
                on:click=move |_| open.update(|value| *value = !*value)
            >
                {LUCIDE_FOLDER_PLUS.view_with(SvgProps {
                    class: "h-4 w-4 shrink-0".into(),
                    stroke_width: Some("2".into()),
                    attrs: vec![("aria-hidden".into(), "true".into())],
                    ..Default::default()
                })}
            </button>
            <Show when=move || open.get()>
                <div
                    role="menu"
                    data-testid="conversation-panel-new-thread-popover"
                    class=cn!(
                        "absolute right-0 top-full z-50 mt-1 w-64 rounded-md border border-border-subtle",
                        "bg-tertiary px-1 py-1 shadow-lg",
                        dropdown_menu_list()
                    )
                >
                    <ul class="max-h-[40vh] overflow-y-auto sm:max-h-70">
                        <li>
                            <button
                                type="button"
                                disabled=move || creating.get()
                                data-testid="launch-no-workspace"
                                on:click=move |_| launch.run(None)
                                class=dropdown_menu_row()
                            >
                                <span class="text-[var(--oh-muted)]">{move || t("HOME$NO_WORKSPACE_OPTION")}</span>
                            </button>
                        </li>
                        {move || {
                            let data = resolved.get();
                            if data.is_loading {
                                return view! {
                                    <li class="flex items-center justify-center py-2">
                                        <LoadingSpinner size=SpinnerSize::Small />
                                    </li>
                                }
                                .into_any();
                            }
                            if data.workspaces.is_empty() {
                                return view! {
                                    <li class="px-2 py-1 text-xs text-muted">{t("HOME$NO_WORKSPACES")}</li>
                                }
                                .into_any();
                            }
                            data.workspaces
                                .into_iter()
                                .map(|workspace: LocalWorkspace| {
                                    let path = workspace.path.clone();
                                    let name = workspace.name.clone();
                                    view! {
                                        <li>
                                            <button
                                                type="button"
                                                disabled=move || creating.get()
                                                data-testid="launch-workspace"
                                                data-workspace-path=path.clone()
                                                on:click=move |_| launch.run(Some(path.clone()))
                                                class=dropdown_menu_row()
                                            >
                                                <span class=dropdown_menu_row_icon_wrapper() aria-hidden="true">
                                                    {LUCIDE_FOLDER.view_with(SvgProps { size: Some("14".into()), ..Default::default() })}
                                                </span>
                                                <span class="truncate">{name}</span>
                                            </button>
                                        </li>
                                    }
                                })
                                .collect_view()
                                .into_any()
                        }}
                    </ul>
                </div>
            </Show>
        </div>
    }
}

