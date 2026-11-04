//! Port of `components/features/home/home-chat-launcher.tsx` for the local
//! backend. Persisted agent settings drive conversation creation; the
//! workspace picker returns a stored local workspace.

use leptos::prelude::*;

use super::home_header_title::HomeHeaderTitle;
use super::open_launcher_button::OpenLauncherButton;
use super::open_workspace_dialog::OpenWorkspaceDialog;
use crate::api::backend_registry::active_store::use_active_backend;
use crate::api::conversation::service;
use crate::components::features::chat::chat_input::CustomChatInput;
use crate::components::toast::{self, ToastContent, ToastOptions, ToastType};
use crate::context::navigation::use_navigate_fn;
use crate::hooks::conversations::LocalWorkspace;
use crate::i18n::{t, t_untracked};
use crate::icons::{SvgProps, LUCIDE_FOLDER, LUCIDE_X};
use crate::utils::classes::{form_control_transition, FORM_CONTROL_BORDER, FORM_CONTROL_SURFACE};
use crate::utils::path_utils::get_path_basename;
use crate::cn;

#[component]
pub fn HomeChatLauncher() -> impl IntoView {
    let active = use_active_backend();
    let is_local = active.backend.is_local();
    let pending_workspace = RwSignal::new(None::<LocalWorkspace>);
    let is_dialog_open = RwSignal::new(false);
    let is_creating = RwSignal::new(false);
    let navigate = use_navigate_fn();

    let submit = Callback::new(move |message: String| {
        if is_creating.get_untracked() {
            return;
        }
        is_creating.set(true);
        let toast_id = toast::show(
            ToastType::Loading,
            ToastContent::Text(t_untracked("HOME$CREATING_CONVERSATION")),
            ToastOptions::default(),
        );
        let working_dir = pending_workspace
            .get_untracked()
            .map(|workspace| workspace.path);
        let navigate = navigate.clone();
        leptos::task::spawn_local(async move {
            match service::create_local_conversation(Some(message), working_dir).await {
                Ok(conversation_id) => {
                    toast::dismiss(Some(&toast_id));
                    navigate(&format!("/conversations/{conversation_id}"), false);
                }
                Err(error) => {
                    toast::dismiss(Some(&toast_id));
                    toast::display_api_error_toast(&error, &t_untracked("ERROR$GENERIC"));
                }
            }
            is_creating.set(false);
        });
    });

    let placeholder = Signal::derive(|| t("HOME$DESCRIBE_ENGINEERING_TASK"));
    let selected_name = move || {
        pending_workspace
            .get()
            .map(|workspace| get_path_basename(&workspace.path))
            .unwrap_or_default()
    };

    view! {
        <div
            data-testid="home-chat-launcher"
            class="flex w-full flex-col items-center pt-[max(4rem,28vh)] pb-10"
        >
            <div class="flex w-full max-w-200 flex-col gap-4 md:px-4">
                <div class="flex w-full justify-center">
                    <HomeHeaderTitle />
                </div>

                <div class="w-full">
                    <CustomChatInput
                        placeholder=placeholder
                        disabled=Signal::derive(move || is_creating.get())
                        is_pending=Signal::derive(move || is_creating.get())
                        on_submit=submit
                    />
                </div>

                <div class="flex items-center justify-start gap-2">
                    {move || {
                        if let Some(_workspace) = pending_workspace.get() {
                            view! {
                                <button
                                    type="button"
                                    data-testid="home-git-control-bar-preview"
                                    on:click=move |_| is_dialog_open.set(true)
                                    class=cn!(
                                        "flex flex-row items-center gap-2 rounded-full px-2.5 py-1 text-contrast",
                                        FORM_CONTROL_BORDER, FORM_CONTROL_SURFACE, form_control_transition(),
                                        "cursor-pointer hover:bg-surface-raised"
                                    )
                                >
                                    <span class="flex h-4 w-4 shrink-0 items-center justify-center">
                                        {LUCIDE_FOLDER.view_with(SvgProps {
                                            class: "h-4 w-4".into(),
                                            stroke_width: Some("2".into()),
                                            attrs: vec![("aria-hidden".into(), "true".into())],
                                            ..Default::default()
                                        })}
                                    </span>
                                    <span class="max-w-52 truncate text-sm font-normal leading-5">
                                        {selected_name()}
                                    </span>
                                    <span
                                        role="button"
                                        tabindex="0"
                                        aria-label=move || t("HOME$CLEAR_HOST_WORKSPACE")
                                        on:click=move |event: web_sys::MouseEvent| {
                                            event.stop_propagation();
                                            pending_workspace.set(None);
                                        }
                                        class="flex size-4 shrink-0 cursor-pointer items-center justify-center rounded text-muted hover:text-contrast"
                                    >
                                        {LUCIDE_X.view_with(SvgProps { size: Some("14".into()), ..Default::default() })}
                                    </span>
                                </button>
                            }
                            .into_any()
                        } else if is_local {
                            view! {
                                <OpenLauncherButton
                                    local=true
                                    on_click=Callback::new(move |_| is_dialog_open.set(true))
                                    disabled=Signal::derive(move || is_creating.get())
                                />
                            }
                            .into_any()
                        } else {
                            ().into_any()
                        }
                    }}
                </div>

                <div class="mt-8 flex w-full flex-col gap-8"></div>
            </div>

            <OpenWorkspaceDialog
                is_open=Signal::derive(move || is_dialog_open.get())
                on_close=Callback::new(move |_| is_dialog_open.set(false))
                on_confirm=Callback::new(move |workspace: LocalWorkspace| {
                    pending_workspace.set(Some(workspace));
                    is_dialog_open.set(false);
                })
            />
        </div>
    }
}



