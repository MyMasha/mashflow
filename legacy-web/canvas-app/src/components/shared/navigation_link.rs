//! Port of `components/shared/navigation-link.tsx`.

use leptos::prelude::*;

use crate::context::navigation::{is_path_active, use_navigate_fn, use_navigation};
use crate::utils::base_path::build_agent_canvas_path;

fn is_modified(e: &web_sys::MouseEvent) -> bool {
    e.meta_key() || e.alt_key() || e.ctrl_key() || e.shift_key()
}

/// An in-app `<a>` that navigates through the router on plain left clicks.
/// Extra attributes (`attr:data-testid`, `attr:aria-label`, …) land on the `<a>`.
#[component]
pub fn NavigationLink(
    #[prop(into)] to: Signal<String>,
    #[prop(optional)] replace: bool,
    #[prop(optional)] end: bool,
    #[prop(optional, into)] class: Signal<String>,
    /// Class computed from the active state (`className={({isActive}) => …}`).
    #[prop(optional, into)]
    class_fn: Option<Callback<bool, String>>,
    #[prop(optional, into)] target: Option<String>,
    #[prop(optional, into)] rel: Option<String>,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional, into)] aria_label: Option<String>,
    /// Explicit `aria-current`; defaults to `"page"` when active.
    #[prop(optional, into)]
    aria_current: Option<Signal<Option<String>>>,
    #[prop(optional, into)] on_click: Option<Callback<web_sys::MouseEvent>>,
    children: Children,
) -> impl IntoView {
    let nav = use_navigation();
    let navigate = use_navigate_fn();
    let is_active = Memo::new(move |_| is_path_active(&nav.current_path.get(), &to.get(), end));
    let target_blank = target.as_deref() == Some("_blank");
    let handle_click = move |e: web_sys::MouseEvent| {
        if let Some(cb) = on_click {
            cb.run(e.clone());
        }
        if e.default_prevented() || e.button() != 0 || is_modified(&e) || target_blank {
            return;
        }
        e.prevent_default();
        navigate(&to.get_untracked(), replace);
    };
    let class_value = move || match class_fn {
        Some(f) => f.run(is_active.get()),
        None => class.get(),
    };
    let current = move || match aria_current {
        Some(explicit) => explicit.get().or_else(|| is_active.get().then(|| "page".to_string())),
        None => is_active.get().then(|| "page".to_string()),
    };
    view! {
        <a
            href=move || build_agent_canvas_path(&to.get())
            target=target
            rel=rel
            data-testid=test_id
            aria-label=aria_label
            on:click=handle_click
            class=class_value
            aria-current=current
        >
            {children()}
        </a>
    }
}
