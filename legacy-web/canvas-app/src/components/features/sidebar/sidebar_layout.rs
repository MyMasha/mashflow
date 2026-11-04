//! Port of `src/components/features/sidebar/sidebar-layout.ts`.

use crate::cn;

/// Nav rows and side nav links — hover color/background snap instantly.
pub const NAV_INTERACTIVE_TRANSITION_CLASS: &str = "transition-none motion-reduce:transition-none";

/// Expanded sidebar icon column beside labels (matches 36px nav rows).
pub const SIDEBAR_ICON_SLOT_CLASS: &str =
    "flex h-9 w-4.5 shrink-0 items-center justify-center";

/// Collapsed rail: 36px-tall hit target; width follows the row (full rail).
pub const SIDEBAR_COLLAPSED_ICON_SLOT_CLASS: &str =
    "relative h-9 min-h-9 max-h-9 w-full shrink-0";

pub fn sidebar_header_row_class_name(collapsed: bool) -> String {
    cn!(
        "flex h-10 min-h-10 shrink-0 items-center w-full",
        if collapsed { "px-0" } else { "gap-2 pl-2.5 pr-2.5" }
    )
}

pub const SIDEBAR_ROW_ACTIVE_CLASS: &str = "bg-tertiary text-contrast font-normal";
pub const SIDEBAR_ROW_IDLE_CLASS: &str =
    "text-muted hover:text-contrast hover:bg-surface-raised";

pub fn sidebar_nav_list_class_name(collapsed: bool) -> String {
    cn!(
        "flex flex-col gap-0.5 w-full shrink-0 items-stretch",
        (!collapsed).then_some("pr-2.5")
    )
}

pub fn sidebar_nav_row_class_name(indent: bool, collapsed: bool) -> String {
    cn!(
        "flex h-9 min-h-9 min-w-0 items-center rounded-md",
        NAV_INTERACTIVE_TRANSITION_CLASS,
        "text-sm leading-5 w-full",
        if collapsed {
            "group gap-0 px-0 overflow-visible bg-transparent hover:bg-transparent"
        } else {
            "gap-2 px-2.5 overflow-hidden"
        },
        (indent && !collapsed).then_some("pl-7")
    )
}

pub fn sidebar_collapsed_icon_bg_class_name(active: bool) -> String {
    cn!(
        "pointer-events-none absolute inset-0 z-0 rounded-md",
        NAV_INTERACTIVE_TRANSITION_CLASS,
        if active {
            "bg-tertiary"
        } else {
            "bg-transparent group-hover:bg-surface-raised"
        }
    )
}

/// Matches expanded row `px-2.5` + 18px icon column alignment.
pub fn sidebar_collapsed_icon_glyph_class_name(active: bool) -> String {
    cn!(
        "relative z-[1] flex h-full w-full items-center justify-start pl-2.5 [&_svg]:shrink-0",
        if active {
            "text-contrast font-normal"
        } else {
            "text-muted group-hover:text-contrast"
        }
    )
}

pub fn sidebar_nav_label_class_name(collapsed: bool) -> &'static str {
    if collapsed {
        "sr-only"
    } else {
        "min-w-0 truncate"
    }
}

pub const SIDEBAR_ICON_BUTTON_CLASS: &str = "inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition-none motion-reduce:transition-none cursor-pointer";

pub const SIDEBAR_COLLAPSED_LOGO_WRAPPER_CLASS: &str =
    "relative hidden md:block shrink-0 overflow-visible relative h-9 min-h-9 max-h-9 w-full shrink-0";

pub const SIDEBAR_COLLAPSE_TOGGLE_OVERLAY_CLASS: &str = "absolute left-1/2 top-1/2 hidden h-7 w-7 -translate-x-1/2 -translate-y-1/2 md:inline-flex items-center justify-center rounded-md transition-none motion-reduce:transition-none cursor-pointer text-muted hover:text-contrast hover:bg-surface-raised";
