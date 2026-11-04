//! Partial port of `src/components/features/backends/backend-selector.tsx`:
//! renders the active backend trigger and the settings affordance. The
//! dropdown menu, add/manage modals and health probes land with the backend
//! management milestone.

use leptos::prelude::*;

use super::backend_status_dot::BackendStatusDot;
use crate::api::backend_registry::active_store::{is_no_backend, use_active_backend};
use crate::components::shared::navigation_link::NavigationLink;
use crate::components::shared::tooltip::StyledTooltip;
use crate::context::navigation::use_navigation;
use crate::i18n::t;
use crate::icons::{SvgProps, LUCIDE_CHEVRON_DOWN, LUCIDE_SETTINGS};
use crate::utils::classes::form_control_transition;

#[component]
pub fn BackendSelector(
    #[prop(optional)] sidebar_collapsed: bool,
    #[prop(optional)] hide_trigger: bool,
) -> impl IntoView {
    let active = use_active_backend();
    let nav = use_navigation();
    let backend = active.backend.clone();
    let no_backend = is_no_backend(&backend);
    let is_cloud = backend.is_cloud();
    let settings_active = Memo::new(move |_| {
        let path = nav.current_path.get();
        path == "/settings" || path.starts_with("/settings/")
    });
    let label = if no_backend {
        t("BACKEND$NO_BACKEND_AVAILABLE")
    } else {
        backend.name.clone()
    };
    let settings_label = t("SIDEBAR$SETTINGS");
    let settings_class = move || {
        crate::cn!(
            "inline-flex items-center justify-center shrink-0 w-9 h-9 rounded-md cursor-pointer",
            form_control_transition(),
            if settings_active.get() {
                "bg-tertiary text-contrast font-normal"
            } else {
                "text-muted hover:text-contrast hover:bg-surface-raised"
            }
        )
    };
    let placeholder_label = label.clone();
    view! {
        <div class="flex items-center gap-2 w-full">
            {(!hide_trigger).then(|| {
                let label = placeholder_label.clone();
                let status = if no_backend { None } else { None };
                view! {
                    <div class="flex-1 min-w-0">
                        <div
                            data-testid="backend-selector"
                            class=crate::cn!(
                                "bg-tertiary border border-border-input rounded p-2",
                                "flex items-center gap-2",
                                form_control_transition(),
                                "transition-none",
                                "group w-full gap-2 px-3 text-muted hover:text-contrast",
                                "h-10 px-2 py-0 bg-transparent border-transparent hover:bg-surface-raised focus-within:bg-surface-raised focus-within:border-transparent focus-within:ring-0"
                            )
                        >
                            <span class="flex items-center shrink-0">
                                <BackendStatusDot is_connected=Signal::derive(move || status) unavailable=no_backend />
                            </span>
                            <span class="min-w-0 flex-1 truncate text-sm text-contrast">{label}</span>
                            {LUCIDE_CHEVRON_DOWN.view_with(SvgProps {
                                class: "h-4 w-4 shrink-0 text-muted".into(),
                                size: Some("16".into()),
                                ..Default::default()
                            })}
                        </div>
                    </div>
                }
                .into_any()
            })}
            {(!hide_trigger).then(|| {
                if is_cloud {
                    let host = backend.host.trim_end_matches('/').to_string();
                    view! {
                        <StyledTooltip
                            content=ViewFn::from({
                                let settings_label = settings_label.clone();
                                move || settings_label.clone()
                            })
                            placement=if sidebar_collapsed { "left" } else { "top" }
                            offset=10.0
                        >
                            <a
                                href=format!("{host}/settings")
                                target="_blank"
                                rel="noopener noreferrer"
                                data-testid="backend-selector-settings-link"
                                aria-label=settings_label.clone()
                                class=settings_class
                            >
                                {LUCIDE_SETTINGS.view_with(SvgProps { size: Some("16".into()), ..Default::default() })}
                            </a>
                        </StyledTooltip>
                    }
                    .into_any()
                } else {
                    view! {
                        <StyledTooltip
                            content=ViewFn::from({
                                let settings_label = settings_label.clone();
                                move || settings_label.clone()
                            })
                            placement=if sidebar_collapsed { "left" } else { "top" }
                            offset=10.0
                        >
                            <NavigationLink
                                to="/settings"
                                test_id="backend-selector-settings-link"
                                aria_label=settings_label.clone()
                                class=Signal::derive(settings_class)
                            >
                                {LUCIDE_SETTINGS.view_with(SvgProps { size: Some("16".into()), ..Default::default() })}
                            </NavigationLink>
                        </StyledTooltip>
                    }
                    .into_any()
                }
            })}
        </div>
    }
}

/// Collapsed-rail backend button (opens nothing yet; the popover milestone
/// replaces it with the real `BackendSelector`).
#[component]
pub fn CollapsedBackendButton() -> impl IntoView {
    let active = use_active_backend();
    let no_backend = is_no_backend(&active.backend);
    let label = t("BACKEND$MANAGE");
    let aria_label = label.clone();
    view! {
        <button
            type="button"
            data-testid="collapsed-backend-selector-link"
            aria-label=aria_label
            class=crate::components::features::sidebar::sidebar_layout::sidebar_nav_row_class_name(false, true)
        >
            <crate::components::features::sidebar::sidebar_collapsed_icon_slot::SidebarCollapsedIconSlot active=Signal::derive(|| false)>
                <span class="relative inline-flex size-4.5 shrink-0 items-center justify-center">
                    <BackendStatusDot
                        is_connected=Signal::derive(|| None::<bool>)
                        unavailable=no_backend
                        class="absolute -left-0.5 -top-0.5 z-[1] pointer-events-none"
                    />
                    {crate::icons::LUCIDE_SERVER.view_with(SvgProps { size: Some("18".into()), ..Default::default() })}
                </span>
            </crate::components::features::sidebar::sidebar_collapsed_icon_slot::SidebarCollapsedIconSlot>
            <span class=crate::components::features::sidebar::sidebar_layout::sidebar_nav_label_class_name(true)>{label}</span>
        </button>
    }
}



