//! Port of `sidebar-rail-body.tsx` minus the sections whose own milestones
//! are still pending (command menu trigger, conversation list, onboarding
//! checklist, version tile, backend dropdown popover).

use leptos::prelude::*;

use super::openhands_logo_button::OpenHandsLogoButton;
use super::sidebar_collapsed_icon_slot::SidebarCollapsedIconSlot;
use super::sidebar_layout::{
    sidebar_header_row_class_name, sidebar_nav_label_class_name, sidebar_nav_list_class_name,
    sidebar_nav_row_class_name, SIDEBAR_COLLAPSE_TOGGLE_OVERLAY_CLASS,
    SIDEBAR_COLLAPSED_LOGO_WRAPPER_CLASS, SIDEBAR_ICON_BUTTON_CLASS, SIDEBAR_ICON_SLOT_CLASS,
};
use super::sidebar_nav_link::SidebarNavLink;
use crate::components::features::conversation_panel::panel::ConversationPanel;
use crate::api::agent_server_config::get_locked_cloud_host;
use crate::components::features::backends::backend_selector::{BackendSelector, CollapsedBackendButton};
use crate::components::shared::navigation_link::NavigationLink;
use crate::components::shared::tooltip::StyledTooltip;
use crate::context::navigation::use_navigation;
use crate::hooks::pinned_home::CUSTOMIZE_PATH;
use crate::i18n::t;
use crate::icons::{SvgProps, AUTOMATIONS, LUCIDE_CHEVRON_LEFT, LUCIDE_CHEVRON_RIGHT, LUCIDE_PLUS, LUCIDE_SETTINGS};
use crate::manifests::automation_interface::{
    automation_list_path, get_interface_copy, has_automation_interface,
};
use crate::cn;

const ICON_SIZE: &str = "18";
const SIDEBAR_LOGO_WIDTH: i32 = 34;
const SIDEBAR_LOGO_HEIGHT: i32 = 22;

#[component]
pub fn SidebarRailBody(
    collapsed: bool,
    show_collapse_toggle: bool,
    #[prop(optional)] show_mobile_close_button: bool,
    #[prop(optional)] on_close_mobile: Option<Callback<()>>,
    collapse_toggle_label: String,
    on_collapse: Callback<()>,
    on_expand: Callback<()>,
    show_collapsed_expand_button: bool,
    current_path: String,
    #[prop(optional)] is_mobile_drawer: bool,
) -> impl IntoView {
    let _ = &current_path;
    let nav = use_navigation();
    let automation_available = has_automation_interface();
    let extensions_active = move || {
        let path = nav.current_path.get();
        path == CUSTOMIZE_PATH
            || path.starts_with("/skills")
            || path == "/plugins"
            || path == "/apps"
            || path == "/mcp"
    };

    let settings_label = t("SIDEBAR$SETTINGS");
    let settings_active = move || {
        let path = nav.current_path.get();
        path == "/settings" || path.starts_with("/settings/")
    };
    let is_locked_to_cloud = get_locked_cloud_host().is_some();
    let backend = crate::api::backend_registry::active_store::use_active_backend()
        .backend
        .clone();
    let is_cloud = backend.is_cloud();
    let cloud_settings_url = if is_cloud {
        let host = backend.host.trim_end_matches('/').to_string();
        Some(format!("{host}/settings"))
    } else {
        None
    };

    view! {
        <div class="flex min-h-0 flex-1 flex-col">
            <div class=sidebar_header_row_class_name(collapsed)>
                <div class=cn!(
                    (collapsed && show_collapse_toggle).then_some(SIDEBAR_COLLAPSED_LOGO_WRAPPER_CLASS),
                    (!(collapsed && show_collapse_toggle)).then_some("flex min-w-0 shrink-0 items-center")
                )>
                    <div class=cn!(
                        (collapsed && show_collapse_toggle).then_some("flex h-full w-full items-center justify-start pl-2.5 transition-opacity duration-150"),
                        (collapsed && show_collapsed_expand_button).then_some("opacity-0")
                    )>
                        <OpenHandsLogoButton
                            logo_width=SIDEBAR_LOGO_WIDTH
                            logo_height=SIDEBAR_LOGO_HEIGHT
                            logo_class="max-w-none"
                            class=cn!(SIDEBAR_ICON_SLOT_CLASS, "overflow-visible")
                        />
                    </div>
                    {(collapsed && show_collapse_toggle).then(|| {
                        view! {
                            <button
                                type="button"
                                data-testid="sidebar-collapse-toggle"
                                aria-pressed="true"
                                aria-label=collapse_toggle_label.clone()
                                on:click=move |_| on_expand.run(())
                                class=cn!(
                                    SIDEBAR_COLLAPSE_TOGGLE_OVERLAY_CLASS,
                                    if show_collapsed_expand_button {
                                        "opacity-100 pointer-events-auto"
                                    } else {
                                        "opacity-0 pointer-events-none"
                                    }
                                )
                            >
                                {LUCIDE_CHEVRON_RIGHT.view_with(SvgProps { size: Some("14".into()), ..Default::default() })}
                            </button>
                        }
                    })}
                </div>
                {(!collapsed && show_collapse_toggle && !is_mobile_drawer).then(|| {
                    view! {
                        <button
                            type="button"
                            data-testid="sidebar-collapse-toggle"
                            aria-pressed="false"
                            aria-label=collapse_toggle_label.clone()
                            on:click=move |_| on_collapse.run(())
                            class=cn!(
                                "hidden md:inline-flex ml-auto",
                                SIDEBAR_ICON_BUTTON_CLASS,
                                "text-muted hover:text-contrast hover:bg-surface-raised"
                            )
                        >
                            {LUCIDE_CHEVRON_LEFT.view_with(SvgProps { size: Some("14".into()), ..Default::default() })}
                        </button>
                    }
                })}
                {(!collapsed && show_mobile_close_button).then(|| {
                    let label = t("SIDEBAR$CLOSE_MENU");
                    view! {
                        <button
                            type="button"
                            data-testid="sidebar-mobile-drawer-close"
                            aria-label=label
                            on:click=move |_| { if let Some(cb) = on_close_mobile { cb.run(()) } }
                            class=cn!(
                                "inline-flex ml-auto",
                                SIDEBAR_ICON_BUTTON_CLASS,
                                "text-muted hover:text-contrast hover:bg-surface-raised"
                            )
                        >
                            {LUCIDE_CHEVRON_LEFT.view_with(SvgProps { size: Some("14".into()), ..Default::default() })}
                        </button>
                    }
                })}
            </div>

            <nav class=sidebar_nav_list_class_name(collapsed)>
                <SidebarNavLink
                    to="/conversations"
                    end=true
                    label=t("SIDEBAR$NEW_CHAT")
                    test_id="sidebar-conversations-link"
                    collapsed=collapsed
                    icon=LUCIDE_PLUS.view_with(SvgProps { size: Some(ICON_SIZE.into()), ..Default::default() }).into_any()
                />
                <SidebarNavLink
                    to=CUSTOMIZE_PATH
                    label=t("NAV$CUSTOMIZE")
                    test_id="sidebar-skills-link"
                    collapsed=collapsed
                    force_active=Signal::derive(move || extensions_active())
                    pin_test_id="sidebar-pin-home-toggle-customize"
                    icon=extensions_icon()
                />
                {automation_available.then(|| {
                    let label = get_interface_copy().sidebar_label;
                    let path = automation_list_path();
                    view! {
                        <SidebarNavLink
                            to=path.clone()
                            label=label
                            test_id="sidebar-automations-link"
                            collapsed=collapsed
                            pin_test_id="sidebar-pin-home-toggle-automations"
                            icon=AUTOMATIONS.view_with(SvgProps {
                                class: "shrink-0".into(),
                                size: Some(ICON_SIZE.into()),
                                ..Default::default()
                            }).into_any()
                        />
                    }
                })}
            </nav>

            {(collapsed && show_collapse_toggle).then(|| {
                view! {
                    <nav class=cn!(sidebar_nav_list_class_name(collapsed), "mt-auto pb-2 cursor-pointer")>
                        <StyledTooltip
                            content=ViewFn::from({
                                let label = settings_label.clone();
                                move || label.clone()
                            })
                            placement="right"
                        >
                            {if let Some(url) = cloud_settings_url.clone() {
                                view! {
                                    <a
                                        href=url
                                        target=if is_locked_to_cloud { None } else { Some("_blank") }
                                        rel=if is_locked_to_cloud { None } else { Some("noopener noreferrer") }
                                        data-testid="collapsed-settings-link"
                                        aria-label=settings_label.clone()
                                        class=sidebar_nav_row_class_name(false, true)
                                    >
                                        <SidebarCollapsedIconSlot active=Signal::derive(|| false)>
                                            {LUCIDE_SETTINGS.view_with(SvgProps { size: Some(ICON_SIZE.into()), ..Default::default() })}
                                        </SidebarCollapsedIconSlot>
                                        <span class=sidebar_nav_label_class_name(true)>{settings_label.clone()}</span>
                                    </a>
                                }
                                .into_any()
                            } else {
                                view! {
                                    <NavigationLink
                                        to="/settings"
                                        test_id="collapsed-settings-link"
                                        aria_label=settings_label.clone()
                                        class=Signal::derive(move || sidebar_nav_row_class_name(false, true))
                                    >
                                        <SidebarCollapsedIconSlot active=Signal::derive(move || settings_active())>
                                            {LUCIDE_SETTINGS.view_with(SvgProps { size: Some(ICON_SIZE.into()), ..Default::default() })}
                                        </SidebarCollapsedIconSlot>
                                        <span class=sidebar_nav_label_class_name(true)>{settings_label.clone()}</span>
                                    </NavigationLink>
                                }
                                .into_any()
                            }}
                        </StyledTooltip>
                        <CollapsedBackendButton />
                    </nav>
                }
            })}

            {(!collapsed).then(|| {
                view! {
                    <div class="flex flex-col flex-1 min-h-0">
                        <div class="flex min-h-0 w-full flex-1 flex-col">
                            <ConversationPanel />
                        </div>
                    </div>
                    <div class="mt-auto flex flex-col items-stretch max-w-none box-border shrink-0 gap-2 -ml-2.5 w-[calc(100%+0.625rem)] border-t border-border pt-2 px-2.5">
                        <BackendSelector sidebar_collapsed=collapsed />
                    </div>
                }
            })}
        </div>
    }
}

fn extensions_icon() -> AnyView {
    view! {
        <svg
            xmlns="http://www.w3.org/2000/svg"
            width=ICON_SIZE
            height=ICON_SIZE
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <path d="M2.97 12.92A2 2 0 0 0 2 14.63v3.24a2 2 0 0 0 .97 1.71l3 1.8a2 2 0 0 0 2.06 0L12 19v-5.5l-5-3-4.03 2.42Z" />
            <path d="m7 16.5-4.74-2.85" />
            <path d="m7 16.5 5-3" />
            <path d="M7 16.5v5.17" />
            <path d="M12 13.5V19l3.97 2.38a2 2 0 0 0 2.06 0l3-1.8a2 2 0 0 0 .97-1.71v-3.24a2 2 0 0 0-.97-1.71L17 10.5l-5 3Z" />
            <path d="m17 16.5-5-3" />
            <path d="m17 16.5 4.74-2.85" />
            <path d="m17 16.5v5.17" />
            <path d="M7.97 4.42A2 2 0 0 0 7 6.13v4.37l5 3 5-3V6.13a2 2 0 0 0-.97-1.71l-3-1.8a2 2 0 0 0-2.06 0l-3 1.8Z" />
            <path d="M12 8 7.26 5.15" />
            <path d="m12 8 4.74-2.85" />
            <path d="M12 13.5V8" />
        </svg>
    }
    .into_any()
}







