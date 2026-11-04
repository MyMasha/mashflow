//! Ports of `ui/context-menu.tsx`, `ui/divider.tsx`,
//! `features/context-menu/context-menu-list-item.tsx`,
//! `conversation-name-context-menu-icon-text.tsx` and `ellipsis-button.tsx`.

use leptos::prelude::*;

use crate::cn;
use crate::icons::THREE_DOTS_VERTICAL;
use crate::utils::classes::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuTheme {
    #[default]
    Default,
    Naked,
    Popover,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuPosition {
    Top,
    Bottom,
    #[default]
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuSpacing {
    #[default]
    Default,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuAlignment {
    Left,
    Right,
    #[default]
    None,
}

/// `contextMenuVariants(...)` (cva) + `className`.
pub fn context_menu_class(theme: MenuTheme, compact: bool, position: MenuPosition, spacing: MenuSpacing, alignment: MenuAlignment, class: &str) -> String {
    let theme_cls = match theme {
        MenuTheme::Default => "absolute rounded-md border border-border-subtle bg-tertiary px-1 py-1 shadow-lg",
        MenuTheme::Naked => "relative",
        MenuTheme::Popover => "relative rounded-md border border-border-subtle bg-tertiary px-1 py-1 shadow-lg",
    };
    let size_cls = if compact { "py-1 px-1" } else { "" };
    let layout_cls = cn!("flex flex-col", DROPDOWN_MENU_LIST_GAP);
    let position_cls = match position {
        MenuPosition::Top => "bottom-full",
        MenuPosition::Bottom => "top-full",
        MenuPosition::None => "",
    };
    let spacing_cls = match spacing {
        MenuSpacing::Default => "mt-2",
        MenuSpacing::None => "",
    };
    let alignment_cls = match alignment {
        MenuAlignment::Left => "left-0",
        MenuAlignment::Right => "right-0",
        MenuAlignment::None => "",
    };
    let compound = if theme == MenuTheme::Naked { "shadow-none" } else { "" };
    // cva concatenates base + variants + compound classes, then cn merges.
    let variants = [
        "z-50 overflow-hidden text-foreground",
        theme_cls,
        size_cls,
        &layout_cls,
        position_cls,
        spacing_cls,
        alignment_cls,
        compound,
    ]
    .iter()
    .filter(|s| !s.is_empty())
    .copied()
    .collect::<Vec<_>>()
    .join(" ");
    cn!(variants, class)
}

fn position_attr(p: MenuPosition) -> Option<&'static str> {
    match p {
        MenuPosition::Top => Some("top"),
        MenuPosition::Bottom => Some("bottom"),
        MenuPosition::None => Some("none"),
    }
}

#[component]
pub fn ContextMenu(
    #[prop(optional)] node_ref: Option<NodeRef<leptos::html::Ul>>,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional, into)] class: String,
    #[prop(optional, into)] style: Option<Signal<String>>,
    #[prop(optional)] theme: MenuTheme,
    #[prop(optional)] compact: bool,
    #[prop(optional)] position: Option<MenuPosition>,
    #[prop(optional)] spacing: MenuSpacing,
    #[prop(optional)] alignment: MenuAlignment,
    #[prop(optional)] on_key_down: Option<Callback<web_sys::KeyboardEvent>>,
    children: Children,
) -> impl IntoView {
    let node_ref = node_ref.unwrap_or_default();
    let pos = position.unwrap_or(MenuPosition::None);
    let class = context_menu_class(theme, compact, pos, spacing, alignment, &class);
    view! {
        <ul
            node_ref=node_ref
            data-testid=test_id
            data-position=position.and_then(position_attr)
            style=move || style.map(|s| s.get())
            on:keydown=move |e| {
                if let Some(cb) = on_key_down {
                    cb.run(e);
                }
            }
            class=class
        >
            {children()}
        </ul>
    }
}

#[component]
pub fn ContextMenuListItem(
    #[prop(optional, into)] test_id: Option<String>,
    on_click: Callback<web_sys::MouseEvent>,
    #[prop(optional, into)] is_disabled: Signal<bool>,
    #[prop(optional, into)] class: String,
    children: Children,
) -> impl IntoView {
    view! {
        <button
            data-testid=test_id.unwrap_or_else(|| "context-menu-list-item".into())
            type="button"
            on:click=move |e| on_click.run(e)
            disabled=move || is_disabled.get()
            class=cn!(dropdown_menu_row_foreground(), "text-nowrap", class)
        >
            {children()}
        </button>
    }
}

#[component]
pub fn MenuIconText(icon: AnyView, #[prop(into)] text: Signal<String>, #[prop(optional, into)] class: String) -> impl IntoView {
    view! {
        <div class=cn!("flex min-w-0 w-full items-center", DROPDOWN_MENU_ROW_GAP, class)>
            <span class=dropdown_menu_row_icon_wrapper() aria-hidden="true">{icon}</span>
            <span class="min-w-0 flex-1 truncate">{move || text.get()}</span>
        </div>
    }
}

pub const MENU_DIVIDER_VERTICAL_CLASS: &str = "h-3";

/// `<Divider />` (`inset="none"`).
#[component]
pub fn Divider(#[prop(optional, into)] class: String, #[prop(optional, into)] test_id: Option<String>) -> impl IntoView {
    view! {
        <div
            data-testid=test_id
            role="separator"
            class=cn!("shrink-0 self-stretch min-w-full bg-border h-px bg-border h-px", class)
        ></div>
    }
}

/// `<Divider inset="menu" />`.
#[component]
pub fn MenuDivider(#[prop(optional, into)] class: String, #[prop(optional, into)] test_id: Option<String>) -> impl IntoView {
    view! {
        <div
            data-testid=test_id
            role="separator"
            class=cn!("relative min-w-full shrink-0 self-stretch", MENU_DIVIDER_VERTICAL_CLASS, class)
        >
            <div aria-hidden="true" class="absolute top-1/2 -left-1 -right-1 h-px -translate-y-1/2 bg-border"></div>
        </div>
    }
}

/// `<EllipsisButton />`.
#[component]
pub fn EllipsisButton(
    on_click: Callback<web_sys::MouseEvent>,
    #[prop(optional, into)] class: Signal<String>,
    #[prop(optional, into)] icon_class: Option<String>,
    #[prop(optional, into)] aria_label: Option<Signal<String>>,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional)] node_ref: Option<NodeRef<leptos::html::Button>>,
) -> impl IntoView {
    let node_ref = node_ref.unwrap_or_default();
    let icon_class = icon_class.unwrap_or_else(|| "w-4 h-4".into());
    view! {
        <button
            node_ref=node_ref
            data-testid=test_id.unwrap_or_else(|| "ellipsis-button".into())
            type="button"
            on:click=move |e| on_click.run(e)
            aria-label=move || aria_label.map(|l| l.get())
            class=move || cn!(
                "p-1 rounded-md cursor-pointer",
                form_control_transition(),
                "text-muted",
                FORM_CONTROL_MUTED_HOVER,
                "flex items-center justify-center",
                class.get()
            )
        >
            {THREE_DOTS_VERTICAL.view(icon_class.clone())}
        </button>
    }
}
