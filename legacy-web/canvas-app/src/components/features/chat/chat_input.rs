//! Port of the home composer (`custom-chat-input.tsx`, `chat-input-container.tsx`,
//! `chat-input-row.tsx`, `chat-input-field.tsx`, `chat-send-button.tsx`).
//! Attachments, dictation, the resize grip, slash commands, plugins/tools and
//! the LLM-profile pill land with their own milestones.

use std::rc::Rc;

use leptos::html;
use leptos::prelude::*;

use crate::i18n::t;
use crate::icons::{SvgProps, LUCIDE_ARROW_UP, LUCIDE_LOADER_2};
use crate::cn;

#[component]
pub fn CustomChatInput(
    #[prop(into)] placeholder: Signal<String>,
    #[prop(into)] disabled: Signal<bool>,
    #[prop(into)] is_pending: Signal<bool>,
    on_submit: Callback<String>,
    #[prop(optional, into)] class: String,
) -> impl IntoView {
    let input_ref = NodeRef::<html::Div>::new();
    let can_submit = RwSignal::new(false);

    let read_text = move || {
        input_ref
            .get_untracked()
            .map(|el| el.inner_text())
            .unwrap_or_default()
    };
    let sync_can_submit = move || can_submit.set(!read_text().trim().is_empty());

    let submit: Rc<dyn Fn()> = Rc::new(move || {
        if disabled.get_untracked() || is_pending.get_untracked() {
            return;
        }
        let text = read_text().trim().to_string();
        if text.is_empty() {
            return;
        }
        on_submit.run(text);
        if let Some(el) = input_ref.get_untracked() {
            el.set_inner_html("");
            let _ = el.focus();
        }
        can_submit.set(false);
    });

    Effect::new(move |_| {
        if let Some(el) = input_ref.get() {
            let _ = el.focus();
        }
    });

    let submit_for_keydown = submit.clone();
    let on_keydown = move |event: web_sys::KeyboardEvent| {
        if event.key() == "Enter" && !event.shift_key() && !event.is_composing() {
            if can_submit.get_untracked() {
                event.prevent_default();
                submit_for_keydown();
            }
        }
    };
    let on_input = move |_| sync_can_submit();
    let submit_for_click = submit.clone();
    let disabled_now = move || disabled.get() || is_pending.get();
    let send_disabled = move || disabled_now() || !can_submit.get();
    let send_label = t("CHAT_INTERFACE$TOOLTIP_SEND_MESSAGE");
    let send_class = move || {
        cn!(
            "flex items-center justify-center rounded-full border border-contrast size-8",
            if send_disabled() {
                "cursor-not-allowed border-muted"
            } else {
                "cursor-pointer hover:bg-contrast/10"
            }
        )
    };

    view! {
        <div class=cn!("w-full", class)>
            <div class="relative w-full">
                <div class="bg-surface box-border content-stretch flex flex-col items-start justify-center p-4 relative rounded-[15px] w-full">
                    <div class="relative w-full">
                        <div class="box-border content-stretch flex flex-row items-end justify-between p-0 relative shrink-0 w-full pb-4.5 gap-2">
                            <div class="basis-0 box-border content-stretch flex flex-row gap-4 grow items-end justify-start min-h-px min-w-px p-0 relative shrink-0">
                                <div
                                    class="box-border content-stretch flex flex-row items-center justify-start min-h-6 p-0 relative shrink-0 flex-1"
                                    data-name="Text & caret"
                                >
                                    <div class="basis-0 flex flex-col font-normal grow justify-center leading-[0] min-h-px min-w-px overflow-ellipsis overflow-hidden relative shrink-0 text-text-tertiary text-[16px] text-left">
                                        <div
                                            node_ref=input_ref
                                            class=move || {
                                                cn!(
                                                    "chat-input bg-transparent text-contrast text-[16px] font-normal leading-5 outline-none resize-none custom-scrollbar min-h-5 max-h-100 [text-overflow:inherit] [text-wrap-mode:inherit] [white-space-collapse:inherit] block whitespace-pre-wrap",
                                                    disabled.get().then_some("cursor-not-allowed opacity-50")
                                                )
                                            }
                                            contenteditable=move || (!disabled.get()).to_string()
                                            data-placeholder=move || placeholder.get()
                                            data-testid="chat-input"
                                            on:input=on_input
                                            on:keydown=on_keydown
                                        ></div>
                                    </div>
                                </div>
                            </div>
                        </div>
                    </div>
                    <div class="w-full min-w-0 flex items-center justify-between gap-2">
                        <div class="flex min-w-0 items-center gap-1"></div>
                        <div class="ml-auto flex shrink-0 items-center gap-2">
                            <button
                                type="button"
                                class=send_class
                                data-name="arrow-up-circle-fill"
                                data-testid="submit-button"
                                on:click=move |_| submit_for_click()
                                disabled=move || send_disabled()
                                aria-busy=move || is_pending.get().to_string()
                                aria-label=send_label.clone()
                            >
                                {move || {
                                    if is_pending.get() {
                                        view! {
                                            <span data-testid="submit-button-pending-icon">
                                                {LUCIDE_LOADER_2.view_with(SvgProps {
                                                    class: "size-4 animate-spin text-[var(--oh-muted)]".into(),
                                                    attrs: vec![("aria-hidden".into(), "true".into())],
                                                    ..Default::default()
                                                })}
                                            </span>
                                        }
                                        .into_any()
                                    } else {
                                        view! {
                                            {LUCIDE_ARROW_UP.view_with(SvgProps {
                                                class: "w-4 h-4".into(),
                                                color: Some(if send_disabled() {
                                                    "var(--oh-muted)".into()
                                                } else {
                                                    "white".into()
                                                }),
                                                ..Default::default()
                                            })}
                                        }
                                        .into_any()
                                    }
                                }}
                            </button>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    }
}


