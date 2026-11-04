//! Port of `src/components/features/backends/backend-status-dot.tsx`.

use leptos::prelude::*;

use crate::cn;

#[component]
pub fn BackendStatusDot(
    /// `none` until the first probe resolves; `Some(false)` = unavailable.
    #[prop(into)]
    is_connected: Signal<Option<bool>>,
    #[prop(optional, into)] class: String,
    #[prop(optional)] unavailable: bool,
) -> impl IntoView {
    let color = move || {
        if unavailable {
            return "bg-text-tertiary";
        }
        match is_connected.get() {
            Some(true) => "bg-status-success",
            Some(false) => "bg-red-500",
            None => "bg-interactive-selected",
        }
    };
    let label = move || {
        if unavailable {
            return "No Backend Available";
        }
        match is_connected.get() {
            Some(true) => "Connected",
            Some(false) => "Disconnected",
            None => "Checking connection",
        }
    };
    let status = move || {
        if unavailable {
            return "unavailable";
        }
        match is_connected.get() {
            Some(true) => "connected",
            Some(false) => "disconnected",
            None => "checking",
        }
    };
    view! {
        <span
            data-testid="backend-status-dot"
            data-status=status
            aria-label=label
            title=label
            role="status"
            class=move || {
                cn!("inline-block w-2 h-2 rounded-full shrink-0", color(), class)
            }
        ></span>
    }
}
