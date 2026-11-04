//! Port of `sidebar-nav-link.tsx`.

use leptos::prelude::*;

use super::sidebar_collapsed_icon_slot::SidebarCollapsedIconSlot;
use super::sidebar_layout::{
    sidebar_nav_label_class_name, sidebar_nav_row_class_name, SIDEBAR_ICON_SLOT_CLASS,
    SIDEBAR_ROW_ACTIVE_CLASS, SIDEBAR_ROW_IDLE_CLASS,
};
use crate::components::shared::tooltip::StyledTooltip;
use crate::context::navigation::{is_path_active, use_navigate_fn, use_navigation};
use crate::hooks::pinned_home::use_pinned_home_route;
use crate::i18n::t;
use crate::icons::{SvgProps, LUCIDE_PIN};
use crate::utils::base_path::build_agent_canvas_path;
use crate::utils::classes::hover_reveal_action;
use crate::cn;

#[component]
pub fn SidebarNavLink(
    #[prop(into)] to: String,
    #[prop(into)] label: String,
    #[prop(optional)] end: bool,
    #[prop(optional)] indent: bool,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional)] disabled: bool,
    #[prop(optional)] icon: Option<AnyView>,
    #[prop(optional)] collapsed: bool,
    #[prop(optional, into)] force_active: Option<Signal<bool>>,
    /// Renders the pin-as-home toggle when set (expanded rail only).
    #[prop(optional, into)] pin_test_id: Option<String>,
) -> impl IntoView {
    let nav = use_navigation();
    let navigate = use_navigate_fn();
    let pinned_home = use_pinned_home_route();
    let to_for_active = to.clone();
    let active = Memo::new(move |_| {
        force_active.is_some_and(|f| f.get()) || is_path_active(&nav.current_path.get(), &to_for_active, end)
    });
    let link_to = to.clone();
    let pin_path = to.clone();
    let handle_click = move |event: web_sys::MouseEvent| {
        if disabled {
            event.prevent_default();
            return;
        }
        if event.default_prevented()
            || event.button() != 0
            || event.meta_key()
            || event.alt_key()
            || event.ctrl_key()
            || event.shift_key()
        {
            return;
        }
        event.prevent_default();
        navigate(&link_to, false);
    };
    let has_pin = pin_test_id.is_some() && !collapsed;
    let class = move || {
        cn!(
            sidebar_nav_row_class_name(indent, collapsed),
            (!collapsed).then(|| {
                if active.get() {
                    SIDEBAR_ROW_ACTIVE_CLASS
                } else {
                    SIDEBAR_ROW_IDLE_CLASS
                }
            }),
            disabled.then_some("opacity-50"),
            disabled.then_some("pointer-events-none"),
            has_pin.then_some("pr-9")
        )
    };
    let aria_label = collapsed.then(|| label.clone());
    let aria_current = move || active.get().then_some("page");
    let tab_index = if disabled { -1 } else { 0 };
    let href = build_agent_canvas_path(&to);

    let icon_view = icon.map(|i| {
        if collapsed {
            view! {
                <SidebarCollapsedIconSlot active=Signal::derive(move || active.get())>{i}</SidebarCollapsedIconSlot>
            }
            .into_any()
        } else {
            view! { <span class=SIDEBAR_ICON_SLOT_CLASS>{i}</span> }.into_any()
        }
    });
    let inner = view! {
        {icon_view}
        <span class=sidebar_nav_label_class_name(collapsed)>{label.clone()}</span>
    };

    let link = view! {
        <a
            href=href
            data-testid=test_id
            tabindex=tab_index
            aria-label=aria_label
            aria-current=aria_current
            aria-disabled=disabled.then_some("true")
            on:click=handle_click
            class=class
        >
            {inner}
        </a>
    };

    if !collapsed {
        let Some(pin_test_id) = pin_test_id else {
            return link.into_any();
        };
        let is_pinned = Memo::new(move |_| pinned_home.pinned_route.get().as_deref() == Some(pin_path.as_str()));
        let pin_label = move || {
            if is_pinned.get() {
                t("SIDEBAR$UNPIN_AS_HOME")
            } else {
                t("SIDEBAR$PIN_AS_HOME")
            }
        };
        let toggle_path = to.clone();
        let pin_class = move || {
            cn!(
                "absolute right-1.5 top-1/2 -translate-y-1/2",
                "flex shrink-0 cursor-pointer items-center justify-center rounded-md p-1",
                "text-muted hover:bg-contrast/10 hover:text-contrast",
                hover_reveal_action(is_pinned.get())
            )
        };
        let pin_icon_class = move || {
            if is_pinned.get() {
                "h-3.5 w-3.5 fill-current"
            } else {
                "h-3.5 w-3.5"
            }
        };
        return view! {
            <div class="group relative">
                {link}
                <button
                    type="button"
                    data-testid=pin_test_id
                    aria-pressed=move || is_pinned.get().to_string()
                    aria-label=pin_label
                    on:click=move |event: web_sys::MouseEvent| {
                        event.prevent_default();
                        event.stop_propagation();
                        pinned_home.toggle_pinned_route(&toggle_path);
                    }
                    class=pin_class
                >
                    <span class=pin_icon_class>
                        {LUCIDE_PIN.view_with(SvgProps { ..Default::default() })}
                    </span>
                </button>
            </div>
        }
        .into_any();
    }

    let tooltip = view! {
        <StyledTooltip content=ViewFn::from({
            let label = label.clone();
            move || label.clone()
        }) placement="right">
            {link}
        </StyledTooltip>
    };
    tooltip.into_any()
}



