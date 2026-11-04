//! Port of `components/shared/filters/enum-filter-dropdown.tsx` and
//! `utils/scroll-fade-state.ts`.

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::cn;
use crate::hooks::dom::use_click_outside;
use crate::i18n::t;
use crate::icons::{SvgProps, LUCIDE_CHECK, LUCIDE_CHEVRON_DOWN};
use crate::utils::classes::{dropdown_filter_trigger, dropdown_menu_list, dropdown_menu_row};

#[component]
pub fn EnumFilterDropdown(
    #[prop(into)] test_id: String,
    #[prop(into)] value: Signal<String>,
    on_change: Callback<String>,
    options: Vec<String>,
    /// option → label (already translated lazily via the closure).
    label_for: Callback<String, String>,
    #[prop(optional, into)] aria_label: Option<Signal<String>>,
    #[prop(optional, into)] class: String,
    #[prop(optional, into)] trigger_class: String,
    #[prop(optional)] full_width: bool,
    #[prop(default = true)] emphasize_non_default: bool,
) -> impl IntoView {
    let open = RwSignal::new(false);
    let container = NodeRef::<leptos::html::Div>::new();
    use_click_outside(move || container.get_untracked().map(|c| c.unchecked_into()), None, move || open.set(false));
    let aria = move || aria_label.map(|a| a.get()).unwrap_or_else(|| t("CONVERSATION_PANEL$FILTER_LABEL"));
    let default_option = options.first().cloned();
    let menu_test_id = format!("{test_id}-menu");
    let options_stored = StoredValue::new(options);
    let option_test_prefix = test_id.clone();
    view! {
        <div node_ref=container class=cn!("relative shrink-0", if full_width { "w-full" } else { "w-auto" }, class) data-testid=test_id>
            <button
                type="button"
                data-testid="dropdown-trigger"
                aria-haspopup="menu"
                aria-expanded=move || open.get().to_string()
                aria-label=aria
                on:click=move |_| open.update(|o| *o = !*o)
                class=move || cn!(
                    dropdown_filter_trigger(),
                    (full_width, "w-full justify-between"),
                    (emphasize_non_default && default_option.as_ref().is_some_and(|d| *d != value.get()), "border-contrast/60 bg-contrast/10"),
                    trigger_class.clone()
                )
            >
                <span class="whitespace-nowrap">{move || label_for.run(value.get())}</span>
                {move || LUCIDE_CHEVRON_DOWN.view_with(SvgProps {
                    class: cn!("h-4 w-4 shrink-0 text-tertiary-alt transition-transform", (open.get(), "rotate-180")),
                    attrs: vec![("aria-hidden".into(), "true".into())],
                    ..Default::default()
                })}
            </button>
            <Show when=move || open.get()>
                <div
                    role="menu"
                    data-testid=menu_test_id.clone()
                    aria-label=aria
                    class=cn!(
                        "absolute right-0 top-full z-50 mt-1 min-w-full w-max",
                        "max-h-60 overflow-auto rounded-md bg-tertiary p-1 context-menu-box-shadow",
                        dropdown_menu_list()
                    )
                >
                    {
                        let prefix = option_test_prefix.clone();
                        options_stored.get_value().into_iter().map(move |option| {
                            let o = option.clone();
                            let o2 = option.clone();
                            let o3 = option.clone();
                            view! {
                                <button
                                    type="button"
                                    role="menuitemradio"
                                    aria-checked=move || (value.get() == o).to_string()
                                    data-testid=format!("{prefix}-{option}")
                                    on:click=move |_| {
                                        on_change.run(o2.clone());
                                        open.set(false);
                                    }
                                    class=move || cn!(dropdown_menu_row(), (value.get() == o3, "bg-interactive-selected"))
                                >
                                    <span class="min-w-0 flex-1 truncate">{label_for.run(option.clone())}</span>
                                    {
                                        let o4 = option.clone();
                                        move || (value.get() == o4).then(|| LUCIDE_CHECK.view_with(SvgProps {
                                            class: "h-4 w-4 shrink-0".into(),
                                            attrs: vec![("aria-hidden".into(), "true".into())],
                                            ..Default::default()
                                        }))
                                    }
                                </button>
                            }
                        }).collect_view()
                    }
                </div>
            </Show>
        </div>
    }
}

const SCROLL_EDGE_THRESHOLD_PX: f64 = 1.0;

/// `readVerticalScrollEdgeState` → (top, bottom).
pub fn read_vertical_scroll_edge_state(el: &web_sys::Element) -> (bool, bool) {
    let max = (el.scroll_height() - el.client_height()) as f64;
    let overflow = max > SCROLL_EDGE_THRESHOLD_PX;
    let top = el.scroll_top() as f64;
    (overflow && top > SCROLL_EDGE_THRESHOLD_PX, overflow && top < max - SCROLL_EDGE_THRESHOLD_PX)
}

/// `readScrollFadeState` → (left, right).
pub fn read_scroll_fade_state(el: &web_sys::Element) -> (bool, bool) {
    let max = (el.scroll_width() - el.client_width()) as f64;
    let overflow = max > SCROLL_EDGE_THRESHOLD_PX;
    let left = el.scroll_left() as f64;
    (overflow && left > SCROLL_EDGE_THRESHOLD_PX, overflow && left < max - SCROLL_EDGE_THRESHOLD_PX)
}
