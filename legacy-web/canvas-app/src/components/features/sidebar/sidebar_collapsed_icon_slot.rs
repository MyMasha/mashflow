//! Port of `sidebar-collapsed-icon-slot.tsx`.

use leptos::prelude::*;

use super::sidebar_layout::{
    sidebar_collapsed_icon_bg_class_name, sidebar_collapsed_icon_glyph_class_name,
    SIDEBAR_COLLAPSED_ICON_SLOT_CLASS,
};
use crate::cn;

#[component]
pub fn SidebarCollapsedIconSlot(
    #[prop(into)] active: Signal<bool>,
    #[prop(optional, into)] class: String,
    children: Children,
) -> impl IntoView {
    view! {
        <span class=cn!(SIDEBAR_COLLAPSED_ICON_SLOT_CLASS, class)>
            <span aria-hidden="true" class=move || sidebar_collapsed_icon_bg_class_name(active.get())></span>
            <span class=move || sidebar_collapsed_icon_glyph_class_name(active.get())>{children()}</span>
        </span>
    }
}
