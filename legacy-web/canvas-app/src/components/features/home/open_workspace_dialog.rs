//! Minimal port of `open-workspace-dialog.tsx` + `workspace-selection-form.tsx`:
//! lists the resolved local workspaces and returns the chosen one. The folder
//! browser / manage-workspaces flows land with the home workspace milestone.

use leptos::prelude::*;

use crate::components::shared::loading_spinner::{LoadingSpinner, SpinnerSize};
use crate::components::shared::modals::{BaseModalTitle, ModalBackdrop, ModalBody, ModalCloseButton, ModalWidth};
use crate::hooks::conversations::{use_resolved_workspaces, LocalWorkspace};
use crate::i18n::t;
use crate::icons::LUCIDE_FOLDER;
use crate::icons::SvgProps;
use crate::cn;

#[component]
pub fn OpenWorkspaceDialog(
    is_open: Signal<bool>,
    on_close: Callback<()>,
    on_confirm: Callback<LocalWorkspace>,
) -> impl IntoView {
    let resolved = use_resolved_workspaces();
    view! {
        <Show when=move || is_open.get() fallback=|| ()>
            <ModalBackdrop
                on_close=Callback::new(move |_| on_close.run(()))
                aria_label=t("HOME")
            >
                <ModalBody
                    width=ModalWidth::Sm
                    class="relative items-start border border-border !gap-4"
                >
                    <ModalCloseButton
                        on_close=Callback::new(move |_| on_close.run(()))
                        test_id="close-open-workspace-dialog"
                    />
                    <div class="w-full pr-6">
                        <BaseModalTitle title=Signal::derive(|| t("HOME")) />
                    </div>
                    <div class="w-full" data-testid="open-workspace-dialog-body">
                        <div class="flex w-full flex-col gap-2">
                            <span class="text-sm text-muted">
                                {move || t("HOME$WORKSPACE_PLACEHOLDER")}
                            </span>
                            {move || {
                                let data = resolved.get();
                                if data.is_loading {
                                    return view! {
                                        <div class="flex items-center justify-center py-6">
                                            <LoadingSpinner size=SpinnerSize::Small />
                                        </div>
                                    }
                                    .into_any();
                                }
                                if data.workspaces.is_empty() {
                                    return view! {
                                        <p class="py-4 text-sm text-muted">{t("HOME$NO_WORKSPACES")}</p>
                                    }
                                    .into_any();
                                }
                                data.workspaces
                                    .into_iter()
                                    .map(|workspace| {
                                        let selected = workspace.clone();
                                        let path = workspace.path.clone();
                                        let name = workspace.name.clone();
                                        view! {
                                            <button
                                                type="button"
                                                data-testid="workspace-option"
                                                on:click=move |_| on_confirm.run(selected.clone())
                                                class=cn!(
                                                    "group flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-2 text-left",
                                                    "hover:bg-interactive-hover transition-none"
                                                )
                                            >
                                                <span class="flex size-4 shrink-0 items-center justify-center text-muted group-hover:text-contrast">
                                                    {LUCIDE_FOLDER.view_with(SvgProps {
                                                        size: Some("16".into()),
                                                        ..Default::default()
                                                    })}
                                                </span>
                                                <span class="flex min-w-0 flex-col">
                                                    <span class="truncate text-sm text-contrast">{name}</span>
                                                    <span class="truncate text-xs text-muted">{path}</span>
                                                </span>
                                            </button>
                                        }
                                    })
                                    .collect_view()
                                    .into_any()
                            }}
                        </div>
                    </div>
                </ModalBody>
            </ModalBackdrop>
        </Show>
    }
}

