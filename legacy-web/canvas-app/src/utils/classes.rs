//! Shared class-name constants: ports of `form-control-classes.ts`,
//! `dropdown-classes.ts`, `modal-classes.ts`, `extension-module-card-classes.ts`,
//! `git-control-bar-classes.ts`, `settings-like-page-layout-classes.ts`,
//! `settings-list-classes.ts`, `table-row-classes.ts`,
//! `hover-reveal-classes.ts`, `mobile-top-bar-icon-button-classes.ts`.
//! Values built with `cn(...)` in TS are computed once with the same merge.

use std::sync::OnceLock;

use crate::cn;

macro_rules! class_fn {
    ($name:ident, $value:expr) => {
        pub fn $name() -> &'static str {
            static V: OnceLock<String> = OnceLock::new();
            V.get_or_init(|| $value).as_str()
        }
    };
}

// ── form-control-classes.ts ─────────────────────────────────────────────────
pub const FORM_CONTROL_HEIGHT: &str = "h-9 min-h-9";
pub const FORM_CONTROL_RADIUS: &str = "rounded-lg";
pub const FORM_CONTROL_BORDER: &str = "border border-border";
pub const FORM_CONTROL_SURFACE: &str = "bg-base-secondary";
pub const FORM_CONTROL_TRANSITION_DURATION: &str = "duration-75";
pub const FORM_CONTROL_HEROUI_TRANSITION_DURATION: &str = "!duration-75";
pub const FORM_CONTROL_MOTION_REDUCE: &str = "motion-reduce:transition-none";
pub const FORM_CONTROL_TRANSITION_PROPERTIES: &str = "transition-[background-color,border-color,box-shadow,opacity]";
pub const FORM_CONTROL_MUTED_HOVER: &str = "hover:text-contrast hover:bg-contrast/10";
pub const FORM_CONTROL_FOCUS: &str = "focus:border-contrast/40 focus:ring-1 focus:ring-contrast/20 focus:outline-none";
pub const FORM_CONTROL_FOCUS_WITHIN: &str = "focus-within:border-contrast/40 focus-within:ring-1 focus-within:ring-contrast/20";
pub const FORM_CONTROL_DISABLED: &str = "disabled:cursor-not-allowed disabled:opacity-60";
pub const FORM_CONTROL_SWITCH_DESCRIPTION: &str = "pl-12";

class_fn!(form_control_transition, cn!(FORM_CONTROL_TRANSITION_PROPERTIES, FORM_CONTROL_TRANSITION_DURATION, FORM_CONTROL_MOTION_REDUCE));
class_fn!(form_control_heroui_wrapper_transition, cn!("!transition-[background-color,border-color,box-shadow,opacity]", FORM_CONTROL_HEROUI_TRANSITION_DURATION, FORM_CONTROL_MOTION_REDUCE));
class_fn!(form_control_transform_transition, cn!("transition-[transform]", FORM_CONTROL_TRANSITION_DURATION, FORM_CONTROL_MOTION_REDUCE));
class_fn!(chat_input_pill_button, cn!(
    "inline-flex items-center gap-1 rounded-[100px] border border-transparent px-1.5",
    "text-sm font-normal leading-5 text-muted whitespace-nowrap min-w-0 cursor-pointer",
    form_control_transition(),
    FORM_CONTROL_MUTED_HOVER
));
class_fn!(chat_input_icon_button, cn!(
    "flex items-center justify-center rounded-full text-muted cursor-pointer",
    form_control_transition(),
    FORM_CONTROL_MUTED_HOVER
));
class_fn!(form_control_field, cn!(
    FORM_CONTROL_HEIGHT,
    FORM_CONTROL_RADIUS,
    FORM_CONTROL_BORDER,
    FORM_CONTROL_SURFACE,
    form_control_transition(),
    FORM_CONTROL_FOCUS,
    FORM_CONTROL_DISABLED,
    "w-full min-w-0 px-3 text-sm text-contrast placeholder:text-tertiary-alt"
));
class_fn!(form_control_settings_field, cn!(form_control_field(), "placeholder:italic", form_control_heroui_wrapper_transition()));
class_fn!(form_control_multiline_field, cn!(
    FORM_CONTROL_RADIUS,
    FORM_CONTROL_BORDER,
    FORM_CONTROL_SURFACE,
    form_control_transition(),
    FORM_CONTROL_FOCUS,
    FORM_CONTROL_DISABLED,
    "w-full min-w-0 px-3 py-2 text-sm text-contrast placeholder:text-tertiary-alt"
));
class_fn!(form_control_shell, cn!(
    FORM_CONTROL_HEIGHT,
    "relative flex min-w-0 items-center",
    FORM_CONTROL_RADIUS,
    FORM_CONTROL_BORDER,
    FORM_CONTROL_SURFACE,
    form_control_transition(),
    FORM_CONTROL_FOCUS_WITHIN
));
class_fn!(form_control_inline_input, cn!(
    "min-w-0 flex-1 border-0 bg-transparent px-3 text-sm outline-none",
    "placeholder:text-tertiary-alt",
    "[&::-webkit-search-cancel-button]:hidden"
));
class_fn!(form_control_button, cn!(
    FORM_CONTROL_HEIGHT,
    "inline-flex w-fit cursor-pointer items-center justify-center gap-2 px-3",
    FORM_CONTROL_RADIUS,
    form_control_transition(),
    "text-sm font-normal disabled:cursor-not-allowed disabled:opacity-30"
));
class_fn!(form_control_filter_trigger, cn!(form_control_button(), FORM_CONTROL_BORDER, FORM_CONTROL_SURFACE, "shrink-0 text-contrast"));
class_fn!(form_control_back_nav_button, cn!(
    FORM_CONTROL_HEIGHT,
    "inline-flex items-center gap-2 self-start px-2",
    FORM_CONTROL_RADIUS,
    FORM_CONTROL_BORDER,
    "text-sm font-normal leading-5 text-muted cursor-pointer",
    form_control_transition(),
    "hover:bg-tertiary hover:text-contrast"
));

// ── dropdown-classes.ts ─────────────────────────────────────────────────────
pub const DROPDOWN_INSTANT_COLOR: &str = "transition-none";
pub const DROPDOWN_MENU_LIST_GAP: &str = "gap-0.5";
pub const DROPDOWN_MENU_ROW_GAP: &str = "gap-2";

class_fn!(dropdown_menu_list, cn!("flex flex-col", DROPDOWN_MENU_LIST_GAP));
class_fn!(dropdown_trigger_shell, cn!(
    "bg-tertiary border border-border-input rounded p-2",
    "flex items-center gap-2",
    form_control_shell(),
    DROPDOWN_INSTANT_COLOR,
    "group w-full gap-2 px-3 text-muted hover:text-contrast"
));
class_fn!(dropdown_menu_row, cn!(
    "group flex w-full cursor-pointer items-center rounded px-2 py-2 text-left text-sm font-normal text-contrast",
    DROPDOWN_MENU_ROW_GAP,
    "hover:bg-interactive-hover disabled:cursor-not-allowed disabled:opacity-60",
    DROPDOWN_INSTANT_COLOR
));
class_fn!(dropdown_menu_row_foreground, cn!(
    "group flex w-full cursor-pointer items-center rounded px-2 py-2 text-start text-sm font-normal",
    DROPDOWN_MENU_ROW_GAP,
    "text-foreground hover:bg-interactive-hover",
    "disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent",
    DROPDOWN_INSTANT_COLOR
));
class_fn!(dropdown_menu_row_icon, cn!(
    "shrink-0 text-muted group-hover:text-contrast group-focus-visible:text-contrast",
    DROPDOWN_INSTANT_COLOR
));
class_fn!(dropdown_menu_row_icon_wrapper, cn!(
    "flex size-4 shrink-0 items-center justify-center [&_svg]:text-current",
    dropdown_menu_row_icon()
));
class_fn!(dropdown_filter_trigger, cn!(
    "inline-flex cursor-pointer items-center gap-1.5 rounded-lg border px-3 py-2 text-sm font-medium",
    "border-border bg-base-secondary text-contrast",
    "focus-visible:border-contrast/40 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-contrast/20",
    DROPDOWN_INSTANT_COLOR
));
class_fn!(switch_profile_menu_list_scroll, cn!(dropdown_menu_list(), "overflow-y-auto custom-scrollbar-always", "max-h-[13.875rem]"));
class_fn!(dropdown_menu_viewport_scroll, cn!("overflow-y-auto custom-scrollbar", "max-h-[min(60vh,calc(100dvh-5rem))]"));
class_fn!(dropdown_footer_action, cn!(
    "group flex w-full items-center rounded-md px-2 py-2 text-sm font-normal text-contrast",
    DROPDOWN_MENU_ROW_GAP,
    "hover:bg-interactive-hover",
    DROPDOWN_INSTANT_COLOR
));

// ── modal-classes.ts ────────────────────────────────────────────────────────
class_fn!(modal_title, cn!("text-xl leading-6 -tracking-[0.01em] font-medium text-modal-title"));
class_fn!(modal_title_sm, cn!("text-sm font-medium text-modal-title"));
class_fn!(modal_title_lg, cn!("text-lg font-medium text-modal-title"));

// ── extension-module-card-classes.ts ────────────────────────────────────────
pub const EXTENSION_MODULE_CARD_SURFACE: &str = "rounded-xl bg-base-secondary";
pub const EXTENSION_MODULE_CARD_INTERACTIVE: &str = "extension-module-card-interactive";
pub const EXTENSION_MODULE_CARD_PILL: &str = "inline-flex max-w-full shrink-0 items-center whitespace-nowrap rounded-full bg-[rgba(255,255,255,0.04)] px-2 py-0.5 text-[11px] leading-4 text-tertiary-light";
pub const EXTENSION_MODULE_CARD_GRID_CONTAINER: &str = "@container min-w-0 w-full";
pub const EXTENSION_MODULE_CARD_GRID: &str = "grid min-w-0 grid-cols-1 gap-3 @min-[600px]:grid-cols-2";
pub const EXTENSION_MODULE_EMPTY_STATE: &str = "rounded-xl border border-border p-8 text-center";

// ── git-control-bar-classes.ts ──────────────────────────────────────────────
pub const GIT_CONTROL_BAR_ACTION_BUTTON_BASE: &str = "flex flex-row gap-1 items-center justify-center rounded-[100px]";
pub const GIT_CONTROL_BAR_ACTION_LABEL: &str = "font-normal text-sm leading-5 truncate";

pub fn git_control_bar_action_button(is_enabled: bool) -> String {
    cn!(
        GIT_CONTROL_BAR_ACTION_BUTTON_BASE,
        if is_enabled {
            "bg-surface hover:bg-tertiary cursor-pointer text-contrast"
        } else {
            "bg-surface cursor-not-allowed opacity-50 text-muted"
        }
    )
}

pub fn git_control_bar_action_icon_color(is_enabled: bool) -> &'static str {
    if is_enabled {
        "var(--oh-contrast)"
    } else {
        "var(--oh-muted)"
    }
}

// ── settings-like-page-layout-classes.ts ────────────────────────────────────
pub const SETTINGS_LIKE_MAIN_SCROLL: &str = "flex min-h-0 min-w-0 flex-1 flex-col overflow-x-hidden overflow-y-auto [scrollbar-gutter:stable] custom-scrollbar-always px-4 pt-8 pb-12 lg:px-0 lg:pr-3.5";
pub const SETTINGS_LAYOUT_MAIN_SCROLL: &str = "flex min-h-0 min-w-0 flex-1 flex-col overflow-x-hidden overflow-y-auto [scrollbar-gutter:stable] custom-scrollbar-always px-4 pt-8 pb-12 lg:px-0 lg:pt-0 lg:pr-3.5";

// ── settings-list-classes.ts ────────────────────────────────────────────────
pub const SETTINGS_LIST_ROW_HEIGHT: &str = "h-12 min-h-12";
pub const SETTINGS_LIST_DIVIDER: &str = "divide-y divide-border";
pub const SETTINGS_LIST_ROW_HOVER: &str = "hover:bg-interactive-hover-low";
class_fn!(settings_list_container, cn!(FORM_CONTROL_BORDER, FORM_CONTROL_RADIUS, FORM_CONTROL_SURFACE, "overflow-hidden"));
class_fn!(settings_list_scroll_container, cn!(settings_list_container(), "overflow-auto max-h-[min(70vh,39rem)]"));
class_fn!(settings_list_row, cn!(SETTINGS_LIST_ROW_HEIGHT, "flex items-center px-3", form_control_transition(), SETTINGS_LIST_ROW_HOVER));
class_fn!(settings_list_table_row, cn!(SETTINGS_LIST_ROW_HOVER, form_control_transition(), "border-t border-border first:border-t-0"));
class_fn!(settings_list_table_head, cn!(FORM_CONTROL_SURFACE, "sticky top-0 z-10 border-b border-border"));
class_fn!(settings_list_table_header_cell, cn!(SETTINGS_LIST_ROW_HEIGHT, "px-3 text-left text-sm font-medium align-middle"));
class_fn!(settings_list_table_cell, cn!(SETTINGS_LIST_ROW_HEIGHT, "px-3 text-sm align-middle min-w-0"));
class_fn!(settings_list_icon_action_button, cn!(
    "inline-flex cursor-pointer items-center justify-center rounded-md p-1 text-muted",
    form_control_transition(),
    "hover:bg-interactive-hover-low hover:text-contrast"
));

// ── table-row-classes.ts ────────────────────────────────────────────────────
pub const TABLE_CONTAINER: &str = "overflow-hidden rounded-md border border-border bg-base-secondary";
pub const TABLE_CELL: &str = "px-3 align-middle";
pub const TABLE_ROW_INTERACTIVE: &str = "h-11 border-t border-border transition-colors hover:bg-interactive-hover-low outline-none focus:outline-none focus-visible:outline-none focus-visible:bg-interactive-hover-low cursor-pointer";

// ── hover-reveal-classes.ts ─────────────────────────────────────────────────
const FINE_HOVER_ACTION_CLASSES: &[&str] = &[
    "[@media(hover:hover)_and_(pointer:fine)]:pointer-events-none",
    "[@media(hover:hover)_and_(pointer:fine)]:invisible",
    "[@media(hover:hover)_and_(pointer:fine)]:opacity-0",
    "[@media(hover:hover)_and_(pointer:fine)]:group-hover:pointer-events-auto",
    "[@media(hover:hover)_and_(pointer:fine)]:group-hover:visible",
    "[@media(hover:hover)_and_(pointer:fine)]:group-hover:opacity-100",
    "[@media(hover:hover)_and_(pointer:fine)]:group-focus-within:pointer-events-auto",
    "[@media(hover:hover)_and_(pointer:fine)]:group-focus-within:visible",
    "[@media(hover:hover)_and_(pointer:fine)]:group-focus-within:opacity-100",
];
const FINE_HOVER_YIELD_CLASSES: &[&str] = &[
    "[@media(hover:hover)_and_(pointer:fine)]:opacity-100",
    "[@media(hover:hover)_and_(pointer:fine)]:group-hover:opacity-0",
    "[@media(hover:hover)_and_(pointer:fine)]:group-focus-within:opacity-0",
];
const FINE_HOVER_RESERVE_CLASSES: &[&str] = &[
    "[@media(hover:hover)_and_(pointer:fine)]:min-w-0",
    "[@media(hover:hover)_and_(pointer:fine)]:group-hover:min-w-[3.75rem]",
    "[@media(hover:hover)_and_(pointer:fine)]:group-focus-within:min-w-[3.75rem]",
];
const FINE_HOVER_PINNED_TIMESTAMP_CLASSES: &[&str] = &[
    "[@media(hover:hover)_and_(pointer:fine)]:flex",
    "[@media(hover:hover)_and_(pointer:fine)]:group-hover:hidden",
    "[@media(hover:hover)_and_(pointer:fine)]:group-focus-within:hidden",
];

fn with_list(first: &str, rest: &[&str]) -> String {
    let mut s = first.to_string();
    for r in rest {
        s.push(' ');
        s.push_str(r);
    }
    cn!(s)
}

pub fn hover_reveal_action(force_visible: bool) -> String {
    if force_visible {
        return "pointer-events-auto visible opacity-100".into();
    }
    with_list("pointer-events-auto visible opacity-100", FINE_HOVER_ACTION_CLASSES)
}

pub fn hover_reveal_yield(force_hidden: bool) -> String {
    if force_hidden {
        return "opacity-0".into();
    }
    with_list("opacity-0", FINE_HOVER_YIELD_CLASSES)
}

pub fn hover_reveal_reserve(force_reserved: bool) -> String {
    if force_reserved {
        return "min-w-[3.75rem]".into();
    }
    with_list("min-w-[3.75rem]", FINE_HOVER_RESERVE_CLASSES)
}

pub fn hover_reveal_pinned_timestamp(force_hidden: bool) -> String {
    if force_hidden {
        return "hidden".into();
    }
    with_list("hidden", FINE_HOVER_PINNED_TIMESTAMP_CLASSES)
}

// ── mobile-top-bar-icon-button-classes.ts ───────────────────────────────────
class_fn!(mobile_top_bar_icon_button, cn!(
    "inline-flex shrink-0 cursor-pointer items-center justify-center rounded-md p-1",
    "text-muted",
    form_control_transition(),
    FORM_CONTROL_MUTED_HOVER
));
pub const MOBILE_TOP_BAR_ICON: &str = "size-5 shrink-0";
