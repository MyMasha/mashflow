//! Ports of `advanced-conversation-options-modal.tsx` and
//! `hide-older-conversations-row.tsx`.

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::helpers::UNNAMED_AUTOMATION_FACET;
use super::menus::{toggle_switch_visual, MenuHeading, MenuRow, MenuSeparator};
use crate::cn;
use crate::components::shared::enum_filter_dropdown::{read_vertical_scroll_edge_state, EnumFilterDropdown};
use crate::components::shared::modals::*;
use crate::i18n::t;
use crate::icons::*;
use crate::stores::conversation_panel::{self as prefs, OLDER_CONVERSATION_CUTOFFS};
use crate::utils::classes::{dropdown_menu_row, dropdown_menu_row_icon};

fn cutoff_label_key(cutoff: &str) -> &'static str {
    match cutoff {
        "1h" => "CONVERSATION_PANEL$OLDER_OVER_ONE_HOUR",
        "1d" => "CONVERSATION_PANEL$OLDER_OVER_ONE_DAY",
        "30d" => "CONVERSATION_PANEL$OLDER_OVER_THIRTY_DAYS",
        _ => "CONVERSATION_PANEL$OLDER_OVER_ONE_WEEK",
    }
}

#[component]
pub fn HideOlderConversationsRow() -> impl IntoView {
    let p = Memo::new(move |_| prefs::preferences().get());
    let hide_older = move || !p.get().show_older_conversations;
    let toggle = move || prefs::preferences().update(|s| s.show_older_conversations = !s.show_older_conversations);
    view! {
        <div
            role="menuitemcheckbox"
            aria-checked=move || hide_older().to_string()
            data-testid="toggle-older-conversations"
            tabindex="0"
            on:click=move |_| toggle()
            on:keydown=move |e: web_sys::KeyboardEvent| {
                if e.key() == " " || e.key() == "Enter" {
                    e.prevent_default();
                    toggle();
                }
            }
            class=cn!("group", dropdown_menu_row(), "text-foreground")
        >
            {LUCIDE_EYE_OFF.view_with(SvgProps { class: cn!("h-3.5 w-3.5", dropdown_menu_row_icon()), attrs: vec![("aria-hidden".into(), "true".into())], ..Default::default() })}
            <span class="min-w-0 shrink truncate">{move || t("CONVERSATION_PANEL$HIDE_CONVERSATIONS")}</span>
            <div class="shrink-0" on:click=|e: web_sys::MouseEvent| e.stop_propagation() on:keydown=|e: web_sys::KeyboardEvent| e.stop_propagation()>
                <EnumFilterDropdown
                    test_id="older-conversation-cutoff"
                    value=Signal::derive(move || p.get().older_conversation_cutoff)
                    on_change=Callback::new(|v: String| prefs::set_older_conversation_cutoff(&v))
                    options=OLDER_CONVERSATION_CUTOFFS.iter().map(|s| s.to_string()).collect()
                    label_for=Callback::new(|v: String| t(cutoff_label_key(&v)))
                    aria_label=Signal::derive(|| t("CONVERSATION_PANEL$OLDER_CUTOFF_LABEL"))
                    emphasize_non_default=false
                    trigger_class=cn!("h-7 gap-1 rounded py-0 pl-2 pr-1.5 font-normal", "text-foreground [&_svg]:h-3 [&_svg]:w-3 [&_svg]:text-muted")
                />
            </div>
            {move || toggle_switch_visual(hide_older(), true, "ml-auto")}
        </div>
    }
}

#[component]
pub fn AdvancedConversationOptionsModal(
    open: RwSignal<bool>,
    #[prop(into)] local_backend: Signal<bool>,
    #[prop(into)] automation_name_facets: Signal<Vec<String>>,
) -> impl IntoView {
    let p = Memo::new(move |_| prefs::preferences().get());
    let scroll_ref = NodeRef::<leptos::html::Div>::new();
    let edges = RwSignal::new((false, false));
    let update_edges = move || {
        if let Some(el) = scroll_ref.get_untracked() {
            edges.set(read_vertical_scroll_edge_state(&el));
        }
    };
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        p.with(|s| s.automation_filter_mode.clone());
        let Some(el) = scroll_ref.get() else { return };
        update_edges();
        let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(update_edges);
        let observer = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()).unwrap();
        observer.observe(&el);
        if let Some(first) = el.first_element_child() {
            observer.observe(&first);
        }
        let keep = send_wrapper::SendWrapper::new((observer, cb));
        on_cleanup(move || keep.0.disconnect());
    });
    let close = Callback::new(move |_| open.set(false));
    let row = |icon: SvgIcon, key: &'static str, test_id: &'static str, selected: Signal<bool>, on: fn(), toggle: bool| {
        view! {
            <MenuRow icon=icon label=Signal::derive(move || t(key)) selected=selected test_id=test_id on_click=Callback::new(move |_| on()) toggle=toggle />
        }
    };
    view! {
        <Show when=move || open.get()>
            <ModalBackdrop on_close=close>
                <ModalBody width=ModalWidth::Md class=cn!("relative items-start overflow-hidden border border-border", MODAL_MAX_WIDTH_VIEWPORT) test_id="advanced-conversation-options-modal">
                    <ModalCloseButton on_close=close test_id="advanced-options-modal-close" />
                    <div class="flex w-full flex-col gap-2 pr-8">
                        <BaseModalTitle title=Signal::derive(|| t("CONVERSATION_PANEL$ADVANCED_OPTIONS")) />
                        <BaseModalDescription>{move || t("CONVERSATION_PANEL$ADVANCED_OPTIONS_DESCRIPTION")}</BaseModalDescription>
                    </div>
                    <div class="relative -mx-6 w-[calc(100%+3rem)] min-h-0">
                        <div
                            aria-hidden="true"
                            data-testid="advanced-options-scroll-edge-top"
                            data-visible=move || if edges.get().0 { "true" } else { "false" }
                            class=move || cn!("pointer-events-none absolute inset-x-0 top-0 z-10 h-px bg-border", if edges.get().0 { "opacity-100" } else { "opacity-0" })
                        ></div>
                        <div
                            node_ref=scroll_ref
                            role="menu"
                            aria-orientation="vertical"
                            aria-label=move || t("CONVERSATION_PANEL$ADVANCED_OPTIONS")
                            tabindex="-1"
                            data-testid="advanced-options-scroll"
                            class="custom-scrollbar-always flex max-h-[60vh] w-full flex-col overflow-y-auto px-6"
                            on:click=|e: web_sys::MouseEvent| e.stop_propagation()
                            on:scroll=move |_| update_edges()
                        >
                            <MenuHeading>{move || t("CONVERSATION_PANEL$ORGANIZE")}</MenuHeading>
                            <MenuRow
                                icon=LUCIDE_FOLDER
                                label=Signal::derive(move || if local_backend.get() { t("CONVERSATION_PANEL$BY_WORKSPACE") } else { t("CONVERSATION_PANEL$BY_REPOSITORY") })
                                selected=Signal::derive(move || p.get().organize_mode == "grouped")
                                test_id="organize-grouped"
                                on_click=Callback::new(|_| prefs::preferences().update(|s| s.organize_mode = "grouped".into()))
                            />
                            {row(LUCIDE_CLOCK_3, "CONVERSATION_PANEL$CHRONOLOGICAL", "organize-chronological", Signal::derive(move || p.get().organize_mode == "chronological"), || prefs::preferences().update(|s| s.organize_mode = "chronological".into()), false)}
                            <MenuSeparator />
                            <MenuHeading>{move || t("CONVERSATION_PANEL$SORT_BY")}</MenuHeading>
                            {row(LUCIDE_CALENDAR_ARROW_DOWN, "CONVERSATION_PANEL$SORT_CREATED", "sort-created", Signal::derive(move || p.get().conversation_sort == "created"), || prefs::preferences().update(|s| s.conversation_sort = "created".into()), false)}
                            {row(LUCIDE_CLOCK_ARROW_DOWN, "CONVERSATION_PANEL$SORT_UPDATED", "sort-updated", Signal::derive(move || p.get().conversation_sort == "updated"), || prefs::preferences().update(|s| s.conversation_sort = "updated".into()), false)}
                            <MenuSeparator />
                            <MenuHeading>{move || t("CONVERSATION_PANEL$THREADS")}</MenuHeading>
                            {row(LUCIDE_MESSAGE_CIRCLE, "CONVERSATION_PANEL$ALL_THREADS", "scope-all", Signal::derive(move || p.get().thread_scope == "all"), || prefs::preferences().update(|s| s.thread_scope = "all".into()), false)}
                            {row(LUCIDE_STAR, "CONVERSATION_PANEL$RELEVANT_THREADS", "scope-relevant", Signal::derive(move || p.get().thread_scope == "relevant"), || prefs::preferences().update(|s| s.thread_scope = "relevant".into()), false)}
                            <MenuSeparator />
                            <MenuHeading>{move || t("CONVERSATION_PANEL$SHOW")}</MenuHeading>
                            {row(LUCIDE_ARCHIVE, "CONVERSATION_PANEL$SHOW_ARCHIVED", "toggle-show-archived", Signal::derive(move || p.get().show_archived_conversations), || prefs::preferences().update(|s| s.show_archived_conversations = !s.show_archived_conversations), true)}
                            <HideOlderConversationsRow />
                            <MenuSeparator />
                            <MenuHeading>{move || t("CONVERSATION_PANEL$AUTOMATIONS")}</MenuHeading>
                            {row(LUCIDE_MESSAGE_CIRCLE, "CONVERSATION_PANEL$AUTOMATIONS_ALL", "automation-filter-all", Signal::derive(move || p.get().automation_filter_mode == "all"), || prefs::set_automation_filter_mode("all"), false)}
                            {row(LUCIDE_EYE_OFF, "CONVERSATION_PANEL$AUTOMATIONS_HIDE", "automation-filter-hide", Signal::derive(move || p.get().automation_filter_mode == "hide-automations"), || prefs::set_automation_filter_mode("hide-automations"), false)}
                            {row(AUTOMATIONS, "CONVERSATION_PANEL$AUTOMATIONS_ONLY", "automation-filter-only", Signal::derive(move || p.get().automation_filter_mode == "only-automations"), || prefs::set_automation_filter_mode("only-automations"), false)}
                            {move || (p.get().automation_filter_mode == "only-automations").then(|| {
                                automation_name_facets.get().into_iter().map(|facet| {
                                    let f = facet.clone();
                                    let f2 = facet.clone();
                                    let label = if facet == UNNAMED_AUTOMATION_FACET { t("CONVERSATION_PANEL$AUTOMATION_UNNAMED") } else { facet.clone() };
                                    view! {
                                        <MenuRow
                                            icon=LUCIDE_TAG
                                            label=label
                                            selected=Signal::derive(move || p.get().selected_automation_names.contains(&f))
                                            toggle=true
                                            test_id=format!("automation-name-row-{facet}")
                                            on_click=Callback::new(move |_| prefs::toggle_automation_name(&f2))
                                        />
                                    }
                                }).collect_view()
                            })}
                            <MenuSeparator />
                            <MenuHeading>{move || t("CONVERSATION_PANEL$METADATA")}</MenuHeading>
                            {row(LUCIDE_GIT_BRANCH, "CONVERSATION_PANEL$REPO_BRANCH", "toggle-repo-branch-metadata", Signal::derive(move || p.get().show_repo_branch_metadata), || prefs::preferences().update(|s| s.show_repo_branch_metadata = !s.show_repo_branch_metadata), true)}
                            {row(LUCIDE_BOT, "CONVERSATION_PANEL$LLM_MODEL", "toggle-llm-profiles", Signal::derive(move || p.get().show_llm_profiles), || prefs::preferences().update(|s| s.show_llm_profiles = !s.show_llm_profiles), true)}
                            {row(LUCIDE_TAG, "CONVERSATION_PANEL$TAG_CHIPS", "toggle-tags-metadata", Signal::derive(move || p.get().show_tags_metadata), || prefs::preferences().update(|s| s.show_tags_metadata = !s.show_tags_metadata), true)}
                            {row(LUCIDE_MOUSE_POINTER_CLICK, "CONVERSATION_PANEL$HOVER_METADATA", "toggle-hover-metadata", Signal::derive(move || p.get().show_hover_metadata), || prefs::preferences().update(|s| s.show_hover_metadata = !s.show_hover_metadata), true)}
                        </div>
                        <div
                            aria-hidden="true"
                            data-testid="advanced-options-scroll-edge-bottom"
                            data-visible=move || if edges.get().1 { "true" } else { "false" }
                            class=move || cn!("pointer-events-none absolute inset-x-0 bottom-0 z-10 h-px bg-border", if edges.get().1 { "opacity-100" } else { "opacity-0" })
                        ></div>
                    </div>
                    <div class="flex w-full justify-end" on:click=|e: web_sys::MouseEvent| e.stop_propagation()>
                        <BrandButton variant=BrandVariant::Primary test_id="advanced-options-close" on_click=Callback::new(move |_| open.set(false))>
                            {move || t("BUTTON$CLOSE")}
                        </BrandButton>
                    </div>
                </ModalBody>
            </ModalBackdrop>
        </Show>
    }
}
