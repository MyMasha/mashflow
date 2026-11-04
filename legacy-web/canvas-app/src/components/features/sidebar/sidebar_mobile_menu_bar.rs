//! Ports of `sidebar-mobile-menu-bar.tsx` and `sidebar-mobile-menu-toggle.tsx`.

use leptos::prelude::*;

use super::sidebar_mobile_nav::use_sidebar_mobile_nav;
use crate::context::navigation::use_navigation;
use crate::i18n::t;
use crate::icons::{SvgProps, BLOCK_DRAWER_LEFT, LUCIDE_CHEVRON_LEFT};
use crate::utils::classes::{MOBILE_TOP_BAR_ICON, mobile_top_bar_icon_button};
use crate::utils::mobile_section_nav::{get_mobile_top_bar_state, MobileTopBarMode};

#[component]
pub fn SidebarMobileMenuToggle() -> impl IntoView {
    let mobile = use_sidebar_mobile_nav();
    let label = move || {
        if mobile.is_open.get() {
            t("SIDEBAR$CLOSE_MENU")
        } else {
            t("SIDEBAR$OPEN_MENU")
        }
    };
    view! {
        <button
            type="button"
            data-testid="sidebar-mobile-menu-toggle"
            aria-expanded=move || mobile.is_open.get().to_string()
            aria-label=label
            on:click=move |_| mobile.toggle()
            class=mobile_top_bar_icon_button()
        >
            {BLOCK_DRAWER_LEFT.view_with(SvgProps {
                class: MOBILE_TOP_BAR_ICON.to_string(),
                attrs: vec![("aria-hidden".into(), "true".into())],
                ..Default::default()
            })}
        </button>
    }
}

#[component]
pub fn SidebarMobileMenuBar() -> impl IntoView {
    let nav = use_navigation();
    let top_bar = Memo::new(move |_| get_mobile_top_bar_state(&nav.current_path.get()));
    let navigate = crate::context::navigation::use_navigate_fn();
    view! {
        <header
            class="flex md:hidden h-12 shrink-0 items-center gap-2 px-2.5"
            aria-label=move || t("SIDEBAR$NAVIGATION_LABEL")
        >
            <SidebarMobileMenuToggle />
            {move || {
                let state = top_bar.get();
                if state.mode == MobileTopBarMode::Back {
                    if let Some(back_to) = state.back_to {
                        let label = t(state.back_label_key.unwrap_or("COMMON$BACK"));
                        let back_to_click = back_to.clone();
                        let navigate = navigate.clone();
                        return view! {
                            <button
                                type="button"
                                data-testid="sidebar-mobile-back-button"
                                on:click=move |_| navigate(&back_to_click, false)
                                aria-label=label
                                class=mobile_top_bar_icon_button()
                            >
                                {LUCIDE_CHEVRON_LEFT.view_with(SvgProps {
                                    class: MOBILE_TOP_BAR_ICON.to_string(),
                                    size: Some("20".into()),
                                    attrs: vec![("aria-hidden".into(), "true".into())],
                                    ..Default::default()
                                })}
                            </button>
                        }
                        .into_any();
                    }
                }
                ().into_any()
            }}
        </header>
    }
}

