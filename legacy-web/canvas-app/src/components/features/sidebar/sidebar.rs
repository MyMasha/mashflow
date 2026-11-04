//! Port of `sidebar.tsx` (desktop rail + mobile drawer).

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::sidebar_mobile_nav::{use_sidebar_mobile_nav, SidebarMobileNav};
use super::sidebar_rail_body::SidebarRailBody;
use crate::context::navigation::use_navigation;
use crate::hooks::dom::use_close_on_escape;
use crate::i18n::t;
use crate::stores::sidebar;
use crate::cn;

const MOBILE_DRAWER_TRANSITION_MS: u32 = 250;

#[component]
pub fn Sidebar() -> impl IntoView {
    let nav = use_navigation();
    let mobile: SidebarMobileNav = use_sidebar_mobile_nav();
    let collapsed = Memo::new(move |_| sidebar::collapsed());
    let collapsed_rail_hovered = RwSignal::new(false);
    let suppress_collapsed_expand = RwSignal::new(false);
    let mobile_drawer_mounted = RwSignal::new(false);
    let mobile_drawer_visible = RwSignal::new(false);

    // Close the drawer whenever the route changes.
    Effect::new(move |_| {
        nav.current_path.get();
        mobile.close();
    });

    // Mount/unmount the mobile drawer around its 250ms transition.
    Effect::new(move |_| {
        if mobile.is_open.get() {
            mobile_drawer_mounted.set(true);
            let visible = mobile_drawer_visible;
            request_animation_frame(move || visible.set(true));
        } else {
            mobile_drawer_visible.set(false);
            let mounted = mobile_drawer_mounted;
            let handle = window().set_timeout_with_callback_and_timeout_and_arguments_0(
                wasm_bindgen::closure::Closure::once_into_js(move || mounted.set(false))
                    .unchecked_ref(),
                MOBILE_DRAWER_TRANSITION_MS as i32,
            );
            let _ = handle;
        }
    });

    use_close_on_escape(
        Signal::derive(move || mobile.is_open.get()),
        move || mobile.close(),
        None,
    );

    let handle_collapse = move |_| {
        collapsed_rail_hovered.set(false);
        suppress_collapsed_expand.set(true);
        sidebar::set_collapsed(true);
        let suppress = suppress_collapsed_expand;
        let handle = window().set_timeout_with_callback_and_timeout_and_arguments_0(
            wasm_bindgen::closure::Closure::once_into_js(move || suppress.set(false))
                .unchecked_ref(),
            250,
        );
        let _ = handle;
    };
    let handle_expand = move |_| sidebar::set_collapsed(false);
    let show_collapsed_expand = move || {
        collapsed.get() && collapsed_rail_hovered.get() && !suppress_collapsed_expand.get()
    };

    let current_path = move || nav.current_path.get();
    let is_collapsed = move || collapsed.get();

    view! {
        <aside
            aria-label=move || t("SIDEBAR$NAVIGATION_LABEL")
            data-collapsed=move || collapsed.get().to_string()
            on:click=move |event: web_sys::MouseEvent| {
                if !collapsed.get() {
                    return;
                }
                if let Some(target) = event.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                    if target.closest("a,button,input,textarea,select,[role='button'],[role='link']").ok().flatten().is_some() {
                        return;
                    }
                }
                sidebar::set_collapsed(false);
            }
            on:mouseenter=move |_| {
                if collapsed.get() {
                    collapsed_rail_hovered.set(true);
                }
            }
            on:mouseleave=move |_| collapsed_rail_hovered.set(false)
            class=move || {
                cn!(
                    "max-md:hidden flex bg-base flex-col min-h-0 transition-[width,min-width] duration-200",
                    "md:border-r md:border-border md:h-full",
                    if is_collapsed() {
                        "md:w-15 md:min-w-15 md:px-2.5"
                    } else {
                        "md:w-75 md:min-w-75 pb-2 md:pl-2.5 md:pr-0"
                    },
                    (current_path() == "/").then_some("md:pb-3")
                )
            }
        >
            {move || {
                let collapsed_now = collapsed.get();
                let label = if collapsed_now {
                    t("SIDEBAR$EXPAND")
                } else {
                    t("SIDEBAR$COLLAPSE")
                };
                view! {
                    <SidebarRailBody
                        collapsed=collapsed_now
                        show_collapse_toggle=true
                        collapse_toggle_label=label
                        on_collapse=Callback::new(handle_collapse)
                        on_expand=Callback::new(handle_expand)
                        show_collapsed_expand_button=show_collapsed_expand()
                        current_path=current_path()
                    />
                }
            }}
        </aside>

        {move || {
            if !mobile_drawer_mounted.get() {
                return ().into_any();
            }
            let visible = mobile_drawer_visible;
            view! {
                <div>
                    <div
                        class=move || {
                            cn!(
                                "fixed inset-0 z-40 bg-black/50 md:hidden",
                                "transition-opacity ease-in-out motion-reduce:transition-none",
                                if visible.get() { "opacity-100" } else { "pointer-events-none opacity-0" }
                            )
                        }
                        style=format!("transition-duration: {}ms", MOBILE_DRAWER_TRANSITION_MS)
                        on:click=move |_| mobile.close()
                        aria-hidden=move || (!visible.get()).to_string()
                    ></div>
                    <aside
                        aria-label=move || t("SIDEBAR$NAVIGATION_LABEL")
                        data-testid="sidebar-mobile-drawer"
                        aria-hidden=move || (!visible.get()).to_string()
                        class=move || {
                            cn!(
                                "fixed inset-y-0 left-0 z-50 flex min-h-0 w-[min(300px,85vw)] flex-col bg-base",
                                "border-r border-border pb-2 pl-2.5 pr-0 md:hidden",
                                "transition-transform ease-in-out motion-reduce:transition-none",
                                if visible.get() { "translate-x-0" } else { "-translate-x-full" }
                            )
                        }
                        style=format!("transition-duration: {}ms", MOBILE_DRAWER_TRANSITION_MS)
                    >
                        {move || {
                            let label = t("SIDEBAR$COLLAPSE");
                            view! {
                                <SidebarRailBody
                                    collapsed=false
                                    show_collapse_toggle=false
                                    show_mobile_close_button=true
                                    on_close_mobile=Callback::new(move |_| mobile.close())
                                    collapse_toggle_label=label
                                    on_collapse=Callback::new(|_| {})
                                    on_expand=Callback::new(|_| {})
                                    show_collapsed_expand_button=false
                                    current_path=current_path()
                                    is_mobile_drawer=true
                                />
                            }
                        }}
                    </aside>
                </div>
            }
            .into_any()
        }}
    }
}

fn window() -> web_sys::Window {
    web_sys::window().expect("browser window")
}

fn request_animation_frame(f: impl FnOnce() + 'static) {
    let cb = wasm_bindgen::closure::Closure::once_into_js(f);
    let _ = window().request_animation_frame(cb.unchecked_ref());
}


