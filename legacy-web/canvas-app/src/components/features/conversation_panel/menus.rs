//! Ports of `menu-heading.tsx`, `menu-row.tsx`, `menu-separator.tsx`,
//! `ui/toggle-switch.tsx`, `conversation-layouts-menu.tsx` and
//! `conversation-active-tag-filters.tsx`.

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::helpers::{format_tag_facet_label, UNNAMED_AUTOMATION_FACET};
use crate::cn;
use crate::components::ui::menu::MenuDivider;
use crate::i18n::t;
use crate::icons::*;
use crate::stores::conversation_panel::{self as prefs, PanelPreferences};
use crate::utils::classes::*;

const MENU_SECTION_HEADING_PADDING: &str = "px-2 pb-1 pt-1";
const MENU_SECTION_HEADING_TEXT: &str = "text-[11px] font-semibold uppercase tracking-wide text-muted";

#[component]
pub fn MenuHeading(#[prop(optional)] suffix: Option<AnyView>, children: Children) -> impl IntoView {
    match suffix {
        Some(s) => view! {
            <div role="presentation" class=cn!("flex items-baseline justify-between gap-2", MENU_SECTION_HEADING_PADDING)>
                <span class=cn!("min-w-0 truncate text-left", MENU_SECTION_HEADING_TEXT)>{children()}</span>
                {s}
            </div>
        }
        .into_any(),
        None => view! {
            <div role="presentation" class=cn!(MENU_SECTION_HEADING_PADDING, MENU_SECTION_HEADING_TEXT)>{children()}</div>
        }
        .into_any(),
    }
}

#[component]
pub fn MenuSeparator() -> impl IntoView {
    view! { <MenuDivider /> }
}

/// `ToggleSwitchVisual`.
pub fn toggle_switch_visual(enabled: bool, small: bool, class: &str) -> impl IntoView {
    let outer = cn!(
        "relative inline-flex shrink-0 items-center rounded-full",
        "transition-colors duration-200 ease-in-out motion-reduce:transition-none",
        if small { "h-3.5 w-6 p-0.75" } else { "h-5.5 w-10 border" },
        match (enabled, small) {
            (true, true) => "bg-contrast",
            (true, false) => "border-contrast bg-contrast",
            (false, true) => "bg-border",
            (false, false) => "border-border bg-surface-raised",
        },
        class
    );
    let inner = cn!(
        "inline-block rounded-full",
        "transition-transform duration-200 ease-in-out motion-reduce:transition-none",
        if small { "size-2" } else { "size-4" },
        match (enabled, small) {
            (true, true) => "translate-x-2.5 bg-base-secondary",
            (true, false) => "translate-x-5.25 bg-base-secondary",
            (false, true) => "translate-x-0 bg-muted",
            (false, false) => "translate-x-0.5 bg-muted",
        }
    );
    view! {
        <span aria-hidden="true" class=outer>
            <span class=inner></span>
        </span>
    }
}

/// `MenuRow` (variant radio unless `toggle`).
#[component]
pub fn MenuRow(
    icon: SvgIcon,
    #[prop(into)] label: Signal<String>,
    #[prop(optional, into)] sublabel: Option<String>,
    /// `None` = plain menuitem.
    #[prop(optional, into)]
    selected: Option<Signal<bool>>,
    on_click: Callback<()>,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(optional)] destructive: bool,
    #[prop(optional)] toggle: bool,
) -> impl IntoView {
    let role = match (selected.is_some(), toggle) {
        (false, _) => "menuitem",
        (true, true) => "menuitemcheckbox",
        (true, false) => "menuitemradio",
    };
    let icon_class = cn!(
        "h-3.5 w-3.5",
        dropdown_menu_row_icon(),
        (destructive, "text-danger group-hover:text-danger group-focus-visible:text-danger")
    );
    view! {
        <button
            type="button"
            role=role
            aria-checked=move || selected.map(|s| s.get().to_string())
            data-testid=test_id
            disabled=move || disabled.get()
            on:click=move |_| on_click.run(())
            class=cn!("group", dropdown_menu_row(), "disabled:opacity-50", if destructive { "text-danger" } else { "text-foreground" })
        >
            {icon.view_with(SvgProps { class: icon_class, attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
            <span class="min-w-0 flex-1">
                <span class="block truncate">{move || label.get()}</span>
                {sublabel.map(|s| view! { <span class="block truncate text-[10px] text-muted/70">{s}</span> })}
            </span>
            {move || match selected.map(|s| s.get()) {
                None => ().into_any(),
                Some(sel) if toggle => toggle_switch_visual(sel, true, "ml-auto").into_any(),
                Some(true) => LUCIDE_CHECK
                    .view_with(SvgProps { class: "ml-auto h-3.5 w-3.5 shrink-0 text-contrast".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })
                    .into_any(),
                Some(false) => ().into_any(),
            }}
        </button>
    }
}

// ── layouts menu ────────────────────────────────────────────────────────────

struct LayoutPreset {
    id: &'static str,
    icon: SvgIcon,
    label_key: Option<&'static str>,
    apply: fn(&mut PanelPreferences),
}

fn base_layout(p: &mut PanelPreferences) {
    let d = prefs::default_layout_settings();
    p.organize_mode = d.organize_mode;
    p.conversation_sort = d.conversation_sort;
    p.thread_scope = d.thread_scope;
    p.show_older_conversations = d.show_older_conversations;
    p.show_repo_branch_metadata = d.show_repo_branch_metadata;
    p.show_llm_profiles = d.show_llm_profiles;
    p.show_tags_metadata = d.show_tags_metadata;
    p.show_hover_metadata = d.show_hover_metadata;
}

const LAYOUT_PRESETS: &[LayoutPreset] = &[
    LayoutPreset {
        id: "by-workspace",
        icon: LUCIDE_FOLDER,
        label_key: None,
        apply: |p| {
            base_layout(p);
            p.organize_mode = "grouped".into();
        },
    },
    LayoutPreset {
        id: "recent-activity",
        icon: LUCIDE_CLOCK_3,
        label_key: Some("CONVERSATION_PANEL$LAYOUT_RECENT_ACTIVITY"),
        apply: base_layout,
    },
    LayoutPreset {
        id: "focused",
        icon: LUCIDE_STAR,
        label_key: Some("CONVERSATION_PANEL$LAYOUT_FOCUSED"),
        apply: |p| {
            base_layout(p);
            p.thread_scope = "relevant".into();
            p.show_older_conversations = false;
        },
    },
    LayoutPreset {
        id: "minimal",
        icon: LUCIDE_SHRINK,
        label_key: Some("CONVERSATION_PANEL$LAYOUT_MINIMAL"),
        apply: |p| {
            base_layout(p);
            p.thread_scope = "relevant".into();
            p.show_older_conversations = false;
            p.show_repo_branch_metadata = false;
            p.show_llm_profiles = false;
            p.show_tags_metadata = false;
            p.show_hover_metadata = false;
        },
    },
];

fn layout_slice(p: &PanelPreferences) -> (String, String, String, bool, bool, bool, bool, bool) {
    (
        p.organize_mode.clone(),
        p.conversation_sort.clone(),
        p.thread_scope.clone(),
        p.show_older_conversations,
        p.show_repo_branch_metadata,
        p.show_llm_profiles,
        p.show_tags_metadata,
        p.show_hover_metadata,
    )
}

/// `getActiveLayoutPreset(settings)`.
fn active_layout_preset(p: &PanelPreferences) -> Option<&'static str> {
    LAYOUT_PRESETS
        .iter()
        .find(|preset| {
            let mut probe = p.clone();
            (preset.apply)(&mut probe);
            layout_slice(&probe) == layout_slice(p)
        })
        .map(|preset| preset.id)
}

fn capitalize(label: String) -> String {
    let mut c = label.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => label,
    }
}

const MENU_ITEM_SELECTOR: &str = "[role=\"menuitem\"], [role=\"menuitemradio\"], [role=\"menuitemcheckbox\"]";

#[component]
pub fn ConversationLayoutsMenu(
    menu_open: RwSignal<bool>,
    menu_ref: NodeRef<leptos::html::Div>,
    #[prop(into)] local_backend: Signal<bool>,
    #[prop(into)] tag_facets: Signal<Vec<String>>,
    #[prop(into)] automation_name_facets: Signal<Vec<String>>,
    #[prop(into)] total_conversations_count: Signal<usize>,
    on_request_delete_all: Callback<()>,
) -> impl IntoView {
    let tag_section_expanded = RwSignal::new(false);
    let advanced_open = RwSignal::new(false);
    let trigger_ref = NodeRef::<leptos::html::Button>::new();
    let content_ref = NodeRef::<leptos::html::Div>::new();
    let preferences = Memo::new(move |_| prefs::preferences().get());
    let active_preset = Memo::new(move |_| active_layout_preset(&preferences.get()));

    // Focus the first item when opening; return focus to the trigger on close.
    Effect::new(move |was_open: Option<bool>| {
        let open = menu_open.get();
        if open {
            if let Some(content) = content_ref.get() {
                if let Ok(Some(first)) = content.query_selector(MENU_ITEM_SELECTOR) {
                    if let Ok(el) = first.dyn_into::<web_sys::HtmlElement>() {
                        let _ = el.focus();
                    }
                }
            }
        } else if was_open == Some(true) {
            if let Some(t) = trigger_ref.get_untracked() {
                let _ = t.focus();
            }
        }
        open
    });

    let on_key_down = move |event: web_sys::KeyboardEvent| {
        if event.key() == "Escape" {
            event.prevent_default();
            menu_open.set(false);
            return;
        }
        if event.key() != "ArrowDown" && event.key() != "ArrowUp" {
            return;
        }
        let Some(container) = content_ref.get_untracked() else { return };
        let Ok(list) = container.query_selector_all(MENU_ITEM_SELECTOR) else { return };
        let items: Vec<web_sys::HtmlButtonElement> = (0..list.length())
            .filter_map(|i| list.item(i))
            .filter_map(|n| n.dyn_into::<web_sys::HtmlButtonElement>().ok())
            .filter(|b| !b.disabled())
            .collect();
        if items.is_empty() {
            return;
        }
        let active = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element());
        let current = active.and_then(|a| items.iter().position(|i| i.unchecked_ref::<web_sys::Element>() == &a));
        let delta: i32 = if event.key() == "ArrowDown" { 1 } else { -1 };
        let start = current.unwrap_or(0) as i32;
        let next = (start + delta + items.len() as i32).rem_euclid(items.len() as i32) as usize;
        event.prevent_default();
        let _ = items[next].focus();
    };

    let grouped_label = move || {
        if local_backend.get() {
            t("CONVERSATION_PANEL$BY_WORKSPACE")
        } else {
            t("CONVERSATION_PANEL$BY_REPOSITORY")
        }
    };

    view! {
        <div node_ref=menu_ref class="relative shrink-0 pr-0.5">
            <button
                node_ref=trigger_ref
                type="button"
                data-testid="conversation-layouts-toggle"
                aria-label=move || t("CONVERSATION_PANEL$LAYOUTS_HEADING")
                aria-haspopup="menu"
                aria-expanded=move || menu_open.get().to_string()
                on:click=move |_| menu_open.update(|o| *o = !*o)
                class=cn!(
                    "relative inline-flex h-7 w-7 items-center justify-center rounded-md text-muted hover:text-contrast hover:bg-surface-raised",
                    DROPDOWN_INSTANT_COLOR
                )
            >
                {LUCIDE_LIST_FILTER.view_with(SvgProps {
                    class: "shrink-0".into(),
                    size: Some("14".into()),
                    stroke_width: Some("2".into()),
                    attrs: vec![("aria-hidden".into(), "true".into())],
                    ..Default::default()
                })}
            </button>
            <Show when=move || menu_open.get()>
                <div
                    node_ref=content_ref
                    role="menu"
                    aria-orientation="vertical"
                    aria-label=move || t("CONVERSATION_PANEL$LAYOUTS_HEADING")
                    tabindex="-1"
                    data-testid="conversation-layouts-menu"
                    on:keydown=on_key_down
                    class=cn!(
                        "absolute right-0 top-full z-50 mt-0 w-64 rounded-md border border-border-subtle bg-tertiary px-1 py-1 text-foreground shadow-lg",
                        dropdown_menu_list(),
                        dropdown_menu_viewport_scroll()
                    )
                >
                    <MenuHeading>{move || t("CONVERSATION_PANEL$LAYOUTS_HEADING")}</MenuHeading>
                    {LAYOUT_PRESETS.iter().map(|preset| {
                        let id = preset.id;
                        let apply = preset.apply;
                        let label_key = preset.label_key;
                        view! {
                            <MenuRow
                                icon=preset.icon
                                label=Signal::derive(move || match label_key { Some(k) => t(k), None => grouped_label() })
                                selected=Signal::derive(move || active_preset.get() == Some(id))
                                test_id=format!("layout-preset-{id}")
                                on_click=Callback::new(move |_| {
                                    prefs::preferences().update(apply);
                                    menu_open.set(false);
                                })
                            />
                        }
                    }).collect_view()}
                    <MenuSeparator />
                    <MenuRow
                        icon=LUCIDE_TAG
                        label=Signal::derive(|| t("CONVERSATION_PANEL$TAG_FILTERS"))
                        test_id="tag-filters-section"
                        on_click=Callback::new(move |_| tag_section_expanded.update(|e| *e = !*e))
                    />
                    {move || tag_section_expanded.get().then(|| {
                        let facets = tag_facets.get();
                        if facets.is_empty() {
                            view! {
                                <p data-testid="tag-filters-empty" class="px-2 py-1 text-[11px] text-muted/70">
                                    {t("CONVERSATION_PANEL$NO_VISIBLE_TAGS")}
                                </p>
                            }
                            .into_any()
                        } else {
                            facets.into_iter().map(|facet| {
                                let f = facet.clone();
                                let f2 = facet.clone();
                                view! {
                                    <MenuRow
                                        icon=LUCIDE_TAG
                                        label=format_tag_facet_label(&facet)
                                        selected=Signal::derive(move || preferences.get().selected_tag_facets.contains(&f))
                                        test_id=format!("tag-facet-row-{facet}")
                                        on_click=Callback::new(move |_| prefs::toggle_tag_facet(&f2))
                                    />
                                }
                            }).collect_view().into_any()
                        }
                    })}
                    <MenuSeparator />
                    <MenuRow
                        icon=LUCIDE_SLIDERS_HORIZONTAL
                        label=Signal::derive(move || {
                            if active_preset.get().is_some() {
                                t("CONVERSATION_PANEL$ADVANCED_OPTIONS")
                            } else {
                                format!("{} · {}", t("CONVERSATION_PANEL$ADVANCED_OPTIONS"), t("CONVERSATION_PANEL$ADVANCED_OPTIONS_CUSTOM"))
                            }
                        })
                        test_id="advanced-options-row"
                        on_click=Callback::new(move |_| {
                            menu_open.set(false);
                            advanced_open.set(true);
                        })
                    />
                    <MenuSeparator />
                    <MenuRow
                        test_id="delete-all-conversations"
                        icon=LUCIDE_TRASH_2
                        label=Signal::derive(|| capitalize(t("CONVERSATION$DELETE_ALL")))
                        disabled=Signal::derive(move || total_conversations_count.get() == 0)
                        destructive=true
                        on_click=Callback::new(move |_| {
                            if total_conversations_count.get_untracked() == 0 {
                                return;
                            }
                            on_request_delete_all.run(());
                            menu_open.set(false);
                        })
                    />
                </div>
            </Show>
            <super::advanced_options::AdvancedConversationOptionsModal
                open=advanced_open
                local_backend=local_backend
                automation_name_facets=automation_name_facets
            />
        </div>
    }
}

// ── active filter chips ─────────────────────────────────────────────────────

#[component]
pub fn ConversationActiveTagFilters() -> impl IntoView {
    let chip = "flex min-w-0 max-w-full cursor-pointer items-center gap-1 rounded-full bg-surface px-2 py-0.5 text-[10px] leading-4 text-contrast hover:bg-contrast/10";
    let state = Memo::new(move |_| {
        let p = prefs::preferences().get();
        (p.selected_tag_facets, p.selected_automation_names)
    });
    move || {
        let (facets, names) = state.get();
        if facets.is_empty() && names.is_empty() {
            return ().into_any();
        }
        view! {
            <div data-testid="conversation-active-tag-filters" class="flex min-w-0 items-start gap-1.5 border-b border-border px-4 py-1.5">
                {LUCIDE_TAG.view_with(SvgProps { class: "mt-1 h-3 w-3 shrink-0 text-muted".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                <div class="flex min-w-0 flex-1 flex-wrap items-center gap-1">
                    {facets.into_iter().map(|facet| {
                        let f = facet.clone();
                        view! {
                            <button type="button" data-testid=format!("active-tag-filter-{facet}") on:click=move |_| prefs::toggle_tag_facet(&f) class=chip>
                                <span class="truncate">{format_tag_facet_label(&facet)}</span>
                                {LUCIDE_X.view_with(SvgProps { class: "h-3 w-3 shrink-0".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                            </button>
                        }
                    }).collect_view()}
                    {names.into_iter().map(|name| {
                        let n = name.clone();
                        let label = if name == UNNAMED_AUTOMATION_FACET { t("CONVERSATION_PANEL$AUTOMATION_UNNAMED") } else { name.clone() };
                        view! {
                            <button type="button" data-testid=format!("active-automation-filter-{name}") on:click=move |_| prefs::toggle_automation_name(&n) class=chip>
                                {LUCIDE_WORKFLOW.view_with(SvgProps { class: "h-3 w-3 shrink-0".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                                <span class="truncate">{label}</span>
                                {LUCIDE_X.view_with(SvgProps { class: "h-3 w-3 shrink-0".into(), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
                            </button>
                        }
                    }).collect_view()}
                </div>
                <button type="button" data-testid="clear-tag-filters" on:click=|_| prefs::clear_filter_selections() class="shrink-0 cursor-pointer text-[10px] leading-5 text-muted hover:text-contrast">
                    {t("CONVERSATION_PANEL$CLEAR_FILTERS")}
                </button>
            </div>
        }
        .into_any()
    }
}
