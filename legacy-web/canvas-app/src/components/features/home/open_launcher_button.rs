//! Port of `components/features/home/open-launcher-button.tsx`.

use leptos::prelude::*;

use crate::i18n::t;
use crate::icons::{SvgProps, LUCIDE_FOLDER};
use crate::utils::classes::{form_control_transition, FORM_CONTROL_BORDER, FORM_CONTROL_SURFACE};
use crate::cn;

#[component]
pub fn OpenLauncherButton(
    /// `true` for the local "Open Workspace" label.
    local: bool,
    on_click: Callback<()>,
    #[prop(optional, into)] disabled: Signal<bool>,
) -> impl IntoView {
    let label = move || {
        if local {
            t("HOME$OPEN_WORKSPACE")
        } else {
            t("COMMON$OPEN_REPOSITORY")
        }
    };
    let test_id = if local {
        "open-workspace-button"
    } else {
        "open-repository-button"
    };
    view! {
        <button
            type="button"
            data-testid=test_id
            on:click=move |_| on_click.run(())
            disabled=move || disabled.get()
            class=move || {
                cn!(
                    "flex flex-row items-center gap-2 rounded-full px-2.5 py-1 text-contrast",
                    FORM_CONTROL_BORDER,
                    FORM_CONTROL_SURFACE,
                    form_control_transition(),
                    if disabled.get() {
                        "cursor-not-allowed opacity-50"
                    } else {
                        "cursor-pointer hover:bg-surface-raised"
                    }
                )
            }
        >
            <span class="flex h-4 w-4 shrink-0 items-center justify-center">
                {LUCIDE_FOLDER.view_with(SvgProps {
                    class: "h-4 w-4".into(),
                    stroke_width: Some("2".into()),
                    attrs: vec![("aria-hidden".into(), "true".into())],
                    ..Default::default()
                })}
            </span>
            <span class="text-sm font-normal leading-5">{label}</span>
        </button>
    }
}
